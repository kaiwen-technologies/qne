import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Module } from "./modules/api";
import { Library } from "./modules/library";
import { ModulePage } from "./modules/module-page";
import { NetworkPage } from "./modules/network-page";
import { useLibrary } from "./modules/use-library";
import { changePreferences, type Preferences } from "./preferences";
import { Settings } from "./settings";
import { useTheme } from "./theme/theme";

export function App({ initial }: { initial: Preferences }) {
  const { t, i18n } = useTranslation();
  const [page, setPage] = useState<"home" | "settings" | Module>("home");
  const [network, setNetwork] = useState<Module>();
  const library = useLibrary();
  const [preferences, setPreferences] = useState(initial);
  const [saveFailed, setSaveFailed] = useState(false);
  const unsaved = useRef<Partial<Preferences>>({});
  useTheme(preferences.theme);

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

  if (page === "settings") {
    return (
      <Settings
        theme={preferences.theme}
        saveFailed={saveFailed}
        onChange={change}
        onClose={() => setPage("home")}
      />
    );
  }
  if (network) return <NetworkPage module={network} onClose={() => setNetwork(undefined)} />;
  if (page !== "home") return <ModulePage module={page} onClose={() => setPage("home")} />;
  return (
    <div className="flex min-h-screen flex-col">
      <header className="flex items-center justify-between border-border border-b px-6 py-3">
        <h1 className="font-semibold text-lg">{t("home.title")}</h1>
        <button
          type="button"
          className="rounded-md px-3 py-1.5 hover:bg-surface"
          onClick={() => setPage("settings")}
        >
          {t("settings.title")}
        </button>
      </header>
      <Library library={library} onOpen={setPage} onNetwork={setNetwork} />
    </div>
  );
}
