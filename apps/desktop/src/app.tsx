import { Bell, Mic, Search, Settings as SettingsIcon } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { LANGUAGES, type Language } from "./i18n";
import { Mark } from "./mark";
import { checkUpdates, type Module, moduleName } from "./modules/api";
import { Library } from "./modules/library";
import { ModulePage } from "./modules/module-page";
import { NetworkPage } from "./modules/network-page";
import { useLibrary } from "./modules/use-library";
import { NotificationsPage } from "./notifications/notifications-page";
import { useNotifications } from "./notifications/use-notifications";
import type { Action } from "./palette/actions";
import { Palette } from "./palette/palette";
import { changePreferences, type Preferences } from "./preferences";
import type { ProfileStatus } from "./profile/api";
import { ProfilePage } from "./profile/profile-page";
import { Appearance, Settings } from "./settings";
import { DictationPage } from "./speech/dictation-page";
import { useSpeechModel } from "./speech/use-speech-model";
import { THEMES, useTheme } from "./theme/theme";
import { useQneUpdate } from "./update/use-qne-update";

type Page =
  | { at: "home" | "notifications" | "settings" | "dictation" }
  | { at: "module" | "network"; module: Module };

interface AppProps {
  initial: Preferences;
  profile?: ProfileStatus;
}

export function App({ initial, profile = "open" }: AppProps) {
  const { t, i18n } = useTranslation();
  const [page, setPage] = useState<Page>({ at: "home" });
  const [searching, setSearching] = useState(false);
  // What still has to be asked for before anything else.
  const [waiting, setWaiting] = useState(profile === "open" ? undefined : profile);
  const library = useLibrary();
  const update = useQneUpdate();
  const speech = useSpeechModel();
  const notifications = useNotifications(!waiting);
  const { list } = notifications;
  const unread = list && list !== "failed" ? list.unread : 0;
  const [preferences, setPreferences] = useState(initial);
  const [saveFailed, setSaveFailed] = useState(false);
  const unsaved = useRef<Partial<Preferences>>({});
  useTheme(preferences.theme);

  const search = useCallback(() => {
    // A module that is shown could take the focus, and with it what the user types.
    window.dispatchEvent(new Event("qne:leave"));
    library.load();
    setSearching(true);
  }, [library.load]);
  useEffect(() => {
    if (waiting) return;
    const open = (event: KeyboardEvent) => {
      const { ctrlKey, altKey, shiftKey, metaKey, repeat } = event;
      // Filling in a form automatically sends events without a key.
      if (event.key?.toLowerCase() !== "k" || !ctrlKey || altKey || shiftKey || metaKey) return;
      event.preventDefault();
      // Not over a question that waits for an answer, nor over the sign that the microphone is on.
      if (!repeat && !document.querySelector("dialog[open], [data-listening]")) search();
    };
    window.addEventListener("keydown", open);
    return () => window.removeEventListener("keydown", open);
  }, [search, waiting]);

  function change(changed: Partial<Preferences>) {
    setPreferences({ ...preferences, ...changed });
    setSaveFailed(false); // So that a repeated failure is announced again.
    if (changed.language) i18n.changeLanguage(changed.language);
    // A change that failed is sent again with the next one.
    const sent = { ...unsaved.current, ...changed };
    unsaved.current = sent;
    changePreferences(sent).then(
      () => {
        if (unsaved.current !== sent) return; // A later change includes this one.
        unsaved.current = {};
        setSaveFailed(false);
      },
      () => setSaveFailed(true),
    );
  }

  const { overview } = library;
  const known = overview && overview !== "failed" ? overview : undefined;

  const { load } = notifications;
  useEffect(() => {
    // Deleting the data of a module also deletes its notifications.
    if (overview) load();
  }, [overview, load]);

  function showNotifications() {
    library.load(); // For the names of the modules. The home page forgets them when it is left.
    setPage({ at: "notifications" });
  }

  /** What can be done from anywhere. Nothing that is hard to undo belongs here. */
  function actions(): Action[] {
    const languages = Object.keys(LANGUAGES) as Language[];
    // In every language, so that a word in another one is found too.
    const action = (
      id: string,
      key: string,
      name: (language: string) => string,
      run: () => void,
      more: (language: string) => object = () => ({}),
    ): Action => {
      const title = (lng: string) => t(key, { lng, name: name(lng), ...more(lng) });
      const shown = i18n.resolvedLanguage ?? "en";
      return { id, title: title(shown), aliases: languages.map(title), run };
    };
    const none = () => "";
    const { busy } = library;
    return [
      action("navigation.home", "palette.home", none, () => setPage({ at: "home" })),
      action("navigation.settings", "palette.settings", none, () => setPage({ at: "settings" })),
      action("navigation.notifications", "palette.notifications", none, showNotifications),
      action("navigation.dictation", "speech.open", none, () => setPage({ at: "dictation" })),
      // While something changes, a module cannot be opened from the list either.
      ...(busy === "changing" ? [] : (known?.modules ?? [])).flatMap((module) => {
        if (module.hidden) return [];
        const name = (language: string) => moduleName(module, language);
        const id = () => ({ id: module.id });
        const open = () => setPage({ at: "module", module });
        const network = () => setPage({ at: "network", module });
        return [
          ...(module.status === "ready"
            ? [action(`module.open:${module.id}`, "palette.module", name, open, id)]
            : []),
          ...(module.network !== null
            ? [action(`module.network:${module.id}`, "palette.network", name, network, id)]
            : []),
        ];
      }),
      ...(known?.store && !busy
        ? [
            action("library.check", "palette.check", none, () => {
              // Its result is shown there.
              setPage({ at: "home" });
              library.change(checkUpdates, t("library.checked"), true);
            }),
          ]
        : []),
      ...THEMES.map((theme) =>
        action(
          `settings.theme:${theme}`,
          "palette.theme",
          (lng) => t(`settings.themes.${theme}`, { lng }),
          () => change({ theme }),
        ),
      ),
      ...languages.map((language) =>
        action(
          `settings.language:${language}`,
          "palette.language",
          () => LANGUAGES[language],
          () => change({ language }),
        ),
      ),
    ];
  }

  const home = () => setPage({ at: "home" });
  const failure = saveFailed && (
    <p
      role="alert"
      className="fixed inset-x-0 bottom-0 border-control border-t bg-surface px-6 py-3"
    >
      {t("settings.saveFailed")}
    </p>
  );
  if (waiting) {
    return (
      <>
        <ProfilePage
          status={waiting}
          appearance={<Appearance theme={preferences.theme} onChange={change} />}
          onDone={() => setWaiting(undefined)}
        />
        {failure}
      </>
    );
  }
  return (
    <>
      {page.at === "home" && (
        <div className="flex min-h-screen flex-col">
          <header className="flex flex-wrap items-center gap-1 border-border border-b px-6 py-2.5">
            <Mark className="mr-1 h-6" />
            <h1 className="mr-auto text-lg">{t("home.title")}</h1>
            {update.offer && (
              <button
                type="button"
                className="button-quiet"
                onClick={() => setPage({ at: "settings" })}
              >
                {t("update.available", { version: update.offer.version })}
              </button>
            )}
            <button
              type="button"
              aria-keyshortcuts="Control+K"
              className="button-quiet"
              onClick={search}
            >
              <Search aria-hidden="true" size={18} />
              {t("home.search")}
            </button>
            <button
              type="button"
              className="button-quiet"
              onClick={() => setPage({ at: "dictation" })}
            >
              <Mic aria-hidden="true" size={18} />
              {t("speech.dictation")}
            </button>
            <button type="button" className="button-quiet" onClick={showNotifications}>
              <Bell aria-hidden="true" size={18} />
              {unread ? t("notifications.unread", { count: unread }) : t("notifications.title")}
            </button>
            <button
              type="button"
              className="button-quiet"
              onClick={() => setPage({ at: "settings" })}
            >
              <SettingsIcon aria-hidden="true" size={18} />
              {t("settings.title")}
            </button>
          </header>
          <Library
            library={library}
            onOpen={(module) => setPage({ at: "module", module })}
            onNetwork={(module) => setPage({ at: "network", module })}
          />
        </div>
      )}
      {page.at === "settings" && (
        <Settings
          theme={preferences.theme}
          updates={preferences.updates}
          closing={preferences.closing}
          update={update}
          speech={speech}
          onChange={change}
          onClose={home}
        />
      )}
      {page.at === "dictation" && (
        <DictationPage
          speech={speech}
          punctuation={preferences.punctuation}
          onChange={change}
          onClose={home}
        />
      )}
      {page.at === "notifications" && (
        <NotificationsPage
          list={list}
          load={notifications.load}
          modules={known?.modules ?? []}
          onOpen={(module) => setPage({ at: "module", module })}
          onClose={home}
        />
      )}
      {page.at === "network" && (
        <NetworkPage key={page.module.id} module={page.module} onClose={home} />
      )}
      {page.at === "module" && (
        <ModulePage key={page.module.id} module={page.module} onClose={home} />
      )}
      {failure}
      {searching && (
        <Palette actions={actions()} speech={speech} onClose={() => setSearching(false)} />
      )}
    </>
  );
}
