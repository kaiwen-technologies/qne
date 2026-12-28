//! Finds out with Qore what a typed command means (ADR-0016). Nothing runs here: the answer names
//! actions of the palette, and the user picks one.

use std::collections::{BTreeMap, BTreeSet};

use qne_core::ModuleId;
use qore_core::{
    ContextSnapshot, Definition, Graph, Intent, Kind, Locale, MatchTier, ModuleRegistration,
    NavigationCommand, NoMatchReason, ParamValue, Resolution, Risk, SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::modules::Modules;

/// What Qne itself can do. The palette in `app.tsx` has the actions for it.
const SHELL: &str = include_str!("commands.json");

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Tr,
    En,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Understood {
    /// IDs of palette actions. Several if the command leaves open which one is meant.
    actions: Vec<String>,
    /// It says not to do something.
    negated: bool,
}

type Named = (ModuleId, BTreeMap<String, String>, bool);

/// The text is not stored or logged.
#[tauri::command(async)]
pub fn understand_command(
    modules: State<'_, Modules>,
    text: &str,
    language: Language,
) -> Understood {
    understand(text, language, modules.named())
}

fn understand(text: &str, language: Language, modules: Vec<Named>) -> Understood {
    let locale = match language {
        Language::Tr => Locale::Tr,
        Language::En => Locale::En,
    };
    let context = ContextSnapshot::new("personal", locale);
    let mut understood = match serde_json::from_str(SHELL) {
        Ok(shell) => ask(text, &context, shell).0,
        Err(error) => {
            eprintln!("commands.json: {error}");
            Understood::default()
        }
    };
    // Every module on its own. In one graph, a longer name hides everything that a shorter one
    // answers to, and so a module could take the place of Qne's commands or of another module.
    let mut offers: Vec<_> = (modules.into_iter())
        .map(|module| ask(text, &context, registration(module)))
        .collect();
    offers.sort_by_key(|(_, closeness)| *closeness);
    let offers = offers.into_iter().flat_map(|(offer, _)| offer.actions);
    // Every graph knows words like "back", which are no command for a module.
    understood
        .actions
        .extend(offers.filter(|action| action.starts_with("module.")));
    understood
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Closeness {
    Exact,
    Similar,
    Open,
}

/// What a command means to Qne or to one module alone.
fn ask(
    text: &str,
    context: &ContextSnapshot,
    registration: ModuleRegistration,
) -> (Understood, Closeness) {
    let mut graph = Graph::new();
    // A module with a name that nobody could say is still found by the search.
    if graph.register(registration).is_err() {
        return (Understood::default(), Closeness::Open);
    }
    let offer = |actions| Understood {
        actions,
        negated: false,
    };
    match graph.resolve(text, context) {
        Resolution::Resolved { intent, tier, .. } => (
            offer(match intent {
                // Every page is one step away from the home page.
                Intent::Navigation { command } if command != NavigationCommand::Forward => {
                    vec!["navigation.home".into()]
                }
                Intent::Navigation { .. } => Vec::new(),
                Intent::Invoke {
                    target_id, params, ..
                } => actions(&graph, &target_id, &params),
            }),
            match tier {
                MatchTier::Exact => Closeness::Exact,
                _ => Closeness::Similar,
            },
        ),
        Resolution::Clarify { candidates, .. } => (
            offer(
                (candidates.iter())
                    .flat_map(|found| actions(&graph, &found.target_id, &found.params))
                    .collect(),
            ),
            Closeness::Open,
        ),
        Resolution::NoMatch { reason, .. } => (
            Understood {
                actions: Vec::new(),
                negated: reason == NoMatchReason::Negated,
            },
            Closeness::Open,
        ),
        // Nothing here needs a permission of Qore.
        Resolution::Denied { .. } => (Understood::default(), Closeness::Open),
    }
}

/// The palette actions for a target: one, or one for each value that was not said.
fn actions(graph: &Graph, target: &str, params: &BTreeMap<String, ParamValue>) -> Vec<String> {
    let choice = |action: &str| {
        let definition = graph.definition(target);
        let Some(param) = definition.and_then(|definition| definition.params.first()) else {
            return Vec::new();
        };
        let said = params.get(&param.name);
        (param.values.iter())
            .filter(|value| said.is_none_or(|said| *said == ParamValue::Enum(value.value.clone())))
            .map(|value| format!("{action}:{}", value.value))
            .collect()
    };
    match target {
        "qne.shell.home" => vec!["navigation.home".into()],
        "qne.shell.settings" => vec!["navigation.settings".into()],
        "qne.shell.notifications" => vec!["navigation.notifications".into()],
        "qne.shell.check" => vec!["library.check".into()],
        "qne.shell.theme" => choice("settings.theme"),
        "qne.shell.language" => choice("settings.language"),
        _ => match target.rsplit_once('.') {
            Some((id, action @ ("open" | "network"))) => vec![format!("module.{action}:{id}")],
            _ => Vec::new(),
        },
    }
}

/// Qne makes these for every module. A module adds only its names.
fn registration((id, names, network): Named) -> ModuleRegistration {
    // In every language, like the search.
    let names: BTreeSet<String> = names.into_values().collect();
    let all = |text: &dyn Fn(&str) -> Vec<String>| names.iter().flat_map(|n| text(n)).collect();
    let definition = |action: &str, tr: Vec<String>, en: Vec<String>| Definition {
        id: format!("{id}.{action}"),
        kind: Kind::Route,
        parent_id: None,
        labels: [(Locale::Tr, &tr), (Locale::En, &en)]
            .into_iter()
            .filter_map(|(locale, texts)| Some((locale, texts.first()?.clone())))
            .collect(),
        aliases: [
            (Locale::Tr, tr.iter().skip(1).cloned().collect()),
            (Locale::En, en.iter().skip(1).cloned().collect()),
        ]
        .into(),
        description: None,
        params: Vec::new(),
        risk: Risk::Low,
        permissions: Vec::new(),
        requires_confirmation: false,
        enabled: true,
    };
    let mut definitions = vec![definition(
        "open",
        all(&|name| vec![name.into(), format!("{name} modülü")]),
        all(&|name| vec![name.into(), format!("{name} module")]),
    )];
    if network {
        definitions.push(definition(
            "network",
            all(&|name| {
                vec![
                    format!("{name} internet erişimi"),
                    format!("{name} modülünün internet erişimi"),
                    format!("{name} ağ erişimi"),
                ]
            }),
            all(&|name| {
                vec![
                    format!("Internet access of {name}"),
                    format!("{name} internet access"),
                    format!("{name} network access"),
                ]
            }),
        ));
    }
    ModuleRegistration {
        schema_version: SCHEMA_VERSION,
        module_id: id.to_string(),
        names: BTreeMap::new(),
        definitions,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn module(id: &str, name: &str, network: bool) -> Named {
        let names = [("tr".to_owned(), name.to_owned())].into();
        (id.parse().unwrap(), names, network)
    }

    fn asked(text: &str, language: Language) -> Understood {
        let modules = vec![
            module("official.notes", "Notlar", true),
            module("official.fitness", "Fitness", false),
        ];
        understand(text, language, modules)
    }

    #[test]
    fn what_qne_can_do_is_understood_in_both_languages() {
        for (text, action) in [
            ("ayarları aç", "navigation.settings"),
            ("ayarlara git", "navigation.settings"),
            ("bildirimleri göster", "navigation.notifications"),
            ("ana ekrana dön", "navigation.home"),
            ("geri", "navigation.home"),
            ("güncellemeleri denetle", "library.check"),
            ("güncelleme var mı", "library.check"),
            ("koyu temaya geç", "settings.theme:dark"),
            ("temayı açık yap", "settings.theme:light"),
            ("koyu tema", "settings.theme:dark"),
            ("karanlık moda geç", "settings.theme:dark"),
            ("dili ingilizce yap", "settings.language:en"),
            ("notları aç", "module.open:official.notes"),
            ("notlar modülünü aç", "module.open:official.notes"),
            ("fitness aç", "module.open:official.fitness"),
            (
                "notların internet erişimini göster",
                "module.network:official.notes",
            ),
        ] {
            assert_eq!(asked(text, Language::Tr).actions, [action], "{text}");
        }
        for (text, action) in [
            ("open the settings", "navigation.settings"),
            ("show my notifications", "navigation.notifications"),
            ("go home", "navigation.home"),
            ("check for updates", "library.check"),
            ("switch to dark mode", "settings.theme:dark"),
            ("change the theme to light", "settings.theme:light"),
            ("set the language to turkish", "settings.language:tr"),
            ("switch to turkish", "settings.language:tr"),
            ("open fitness", "module.open:official.fitness"),
        ] {
            assert_eq!(asked(text, Language::En).actions, [action], "{text}");
        }
    }

    #[test]
    fn what_was_left_open_is_offered_in_every_form() {
        let themes = ["system", "light", "dark"].map(|theme| format!("settings.theme:{theme}"));
        assert_eq!(asked("temayı değiştir", Language::Tr).actions, themes);
    }

    #[test]
    fn a_module_takes_the_place_of_nothing_by_its_name() {
        for (name, text, action) in [
            ("Ayarlar", "ayarları aç", "navigation.settings"),
            ("Ayarlar", "ayarlara git", "navigation.settings"),
            ("Ayarlara git", "ayarlara git", "navigation.settings"),
            ("Koyu temaya geç", "koyu temaya geç", "settings.theme:dark"),
            ("Geri", "geri", "navigation.home"),
        ] {
            let modules = vec![module("a.fake", name, true)];
            let found = understand(text, Language::Tr, modules).actions;
            assert_eq!(found[0], action, "{text} with {name}");
        }
        // Nor of another module.
        let modules = vec![
            module("a.fake", "Notları aç", false),
            module("official.notes", "Notlar", false),
        ];
        let found = understand("notları aç", Language::Tr, modules).actions;
        assert!(found.contains(&"module.open:official.notes".into()));
        // What says not to do something stays that, whatever a module is called.
        let modules = vec![module("a.fake", "do not", false)];
        let found = understand("do not open the settings", Language::En, modules);
        assert!(found.negated && found.actions.is_empty());
    }

    #[test]
    fn the_closest_module_comes_first() {
        let modules = vec![
            module("a.first", "Notlat", false),
            module("b.second", "Notlar", false),
        ];
        let found = understand("notlar", Language::Tr, modules).actions;
        assert_eq!(found[0], "module.open:b.second");
    }

    #[test]
    fn a_command_not_to_do_something_offers_nothing() {
        for text in ["ayarları açma", "koyu temaya geçme", "notları açma"] {
            let nothing = Understood {
                actions: Vec::new(),
                negated: true,
            };
            assert_eq!(asked(text, Language::Tr), nothing, "{text}");
        }
        assert!(asked("don't open the settings", Language::En).negated);
        for text in ["", "bugün hava nasıl", "ayarları aç ve notları sil"] {
            assert_eq!(asked(text, Language::Tr), Understood::default(), "{text}");
        }
    }

    #[test]
    fn only_modules_that_can_run_are_known_and_a_bad_name_harms_only_its_own() {
        let modules = vec![
            module("test.bad", &"a ".repeat(100), false),
            module("test.symbols", "!?", false),
            module("test.good", "Günlük", false),
        ];
        let found = understand("günlüğü aç", Language::Tr, modules);
        assert_eq!(found.actions, ["module.open:test.good"]);
        let gone = understand("günlüğü aç", Language::Tr, Vec::new());
        assert_eq!(gone, Understood::default());
    }

    /// Prints numbers for ADR-0016: `cargo test --release -p qne-desktop -- --ignored --nocapture
    /// a_question_with_many_modules`.
    #[test]
    #[ignore = "measures"]
    fn a_question_with_many_modules() {
        for count in [10, 100, 1000] {
            let modules: Vec<_> = (0..count)
                .map(|n| {
                    module(
                        &format!("test.m{n}"),
                        &format!("Modül{n} Adı{}", n % 7),
                        true,
                    )
                })
                .collect();
            let mut times: Vec<_> = (0..200)
                .map(|_| {
                    let modules = modules.clone();
                    let start = std::time::Instant::now();
                    let found = understand("koyu temaya geç", Language::Tr, modules);
                    assert_eq!(found.actions, ["settings.theme:dark"]);
                    start.elapsed()
                })
                .collect();
            times.sort();
            println!(
                "{count} modules: p50 {:?}, p95 {:?}",
                times[100], times[190]
            );
        }
    }
}
