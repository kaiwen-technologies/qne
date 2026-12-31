use crate::{MAX_HEARD, Words, sought};

/// How the user wants it.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    /// Writes "virgül" as a comma, and begins sentences with a capital.
    pub punctuation: bool,
    /// For the capital of i.
    pub turkish: bool,
    /// Whether a sentence begins with the first word.
    pub begins: bool,
}

/// What can be said for a sign. Of both languages, because the user may speak the one and read Qne
/// in the other. The longest that fits is taken, so "iki nokta" is no full stop.
const SIGNS: &[(&str, &str)] = &[
    ("nokta", "."),
    ("virgül", ","),
    ("noktali virgül", ";"),
    ("iki nokta", ":"),
    ("iki nokta üst üste", ":"),
    ("üç nokta", "…"),
    ("soru işareti", "?"),
    ("ünlem işareti", "!"),
    ("yeni satir", "\n"),
    ("yeni paragraf", "\n\n"),
    ("full stop", "."),
    ("comma", ","),
    ("semicolon", ";"),
    ("colon", ":"),
    ("question mark", "?"),
    ("exclamation mark", "!"),
    ("exclamation point", "!"),
    ("new line", "\n"),
    ("new paragraph", "\n\n"),
];

/// Writes down what the model heard. The user's own words win over signs.
pub fn write_down(heard: &str, words: &Words, style: Style) -> String {
    let said: Vec<&str> = heard.split_whitespace().collect();
    let plain: Vec<String> = said.iter().map(|word| sought(word)).collect();
    let mut text = String::with_capacity(heard.len() + 16);
    let mut begins = style.begins;
    let mut next = 0;
    while next < said.len() {
        let longest = MAX_HEARD.min(said.len() - next);
        let found = (1..=longest).rev().find_map(|length| {
            let phrase = plain[next..next + length].join(" ");
            let own = words
                .0
                .get(&phrase)
                .map(|written| (written.as_str(), false));
            let sign = || {
                let mut signs = SIGNS.iter().filter(|_| style.punctuation);
                signs.find(|(name, _)| *name == phrase).map(|s| (s.1, true))
            };
            own.or_else(sign).map(|found| (length, found))
        });
        if let Some((length, (sign, true))) = found {
            text.push_str(sign);
            begins = !matches!(sign, "," | ";" | ":");
            next += length;
            continue;
        }
        if !text.is_empty() && !text.ends_with('\n') {
            text.push(' ');
        }
        if let Some((length, (written, _))) = found {
            // As the user wrote it: "shadcn" stays small.
            text.push_str(written);
            next += length;
        } else {
            let word = said[next];
            if begins && style.punctuation {
                capital(word, style.turkish, &mut text);
            } else {
                text.push_str(word);
            }
            next += 1;
        }
        begins = false;
    }
    text
}

fn capital(word: &str, turkish: bool, text: &mut String) {
    let mut letters = word.chars();
    match letters.next() {
        Some('i') if turkish => text.push('İ'),
        Some(first) => text.extend(first.to_uppercase()),
        None => {}
    }
    text.push_str(letters.as_str());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(words: &[(&str, &str)]) -> Words {
        Words(
            words
                .iter()
                .map(|(heard, written)| (sought(heard), (*written).to_owned()))
                .collect(),
        )
    }

    const TURKISH: Style = Style {
        punctuation: true,
        turkish: true,
        begins: true,
    };

    #[test]
    fn signs_are_written_and_sentences_begin_with_a_capital() {
        let write = |text| write_down(text, &Words::default(), TURKISH);
        assert_eq!(
            write("istanbul'a gittim virgül ılık bir gündü nokta iyi miydi soru işareti"),
            "İstanbul'a gittim, ılık bir gündü. İyi miydi?"
        );
        assert_eq!(
            write("liste iki nokta yeni satır süt noktalı virgül ekmek üç nokta"),
            "Liste:\nSüt; ekmek…"
        );
        assert_eq!(write("bitti nokta yeni paragraf ışık"), "Bitti.\n\nIşık");
        assert_eq!(write(""), "");
        assert_eq!(write("nokta"), ".");
    }

    #[test]
    fn english_and_a_text_that_goes_on() {
        let style = Style {
            turkish: false,
            begins: false,
            ..TURKISH
        };
        let write = |text| write_down(text, &Words::default(), style);
        assert_eq!(write("and more full stop it ends"), "and more. It ends");
    }

    #[test]
    fn nothing_changes_without_the_choice_but_own_words() {
        let style = Style {
            punctuation: false,
            ..TURKISH
        };
        let words = own(&[("kay ven", "Kaiwen"), ("şeytsien", "shadcn")]);
        assert_eq!(
            write_down("kay ven nokta şeytsien", &words, style),
            "Kaiwen nokta shadcn"
        );
    }

    #[test]
    fn own_words_win_the_longest_first_and_only_as_whole_words() {
        let words = own(&[
            ("nokta atışı", "nokta atışı"),
            ("kay", "Kay"),
            ("kay ven", "Kaiwen"),
            ("şeytsien", "shadcn"),
        ]);
        let write = |text| write_down(text, &words, TURKISH);
        assert_eq!(write("bu bir nokta atışı nokta"), "Bu bir nokta atışı.");
        assert_eq!(write("kay ven kay kayık"), "Kaiwen Kay kayık");
        assert_eq!(write("şeytsien güzel"), "shadcn güzel");
    }

    #[test]
    fn every_sign_can_be_found() {
        for (name, sign) in SIGNS {
            assert_eq!(sought(name), *name);
            assert!(name.split(' ').count() <= MAX_HEARD);
            assert_eq!(&write_down(name, &Words::default(), TURKISH), sign);
        }
    }
}
