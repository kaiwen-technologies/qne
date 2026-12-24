import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { listModules, type Module, moduleName } from "./modules/api";
import { ModulePage } from "./modules/module-page";
import { changePreferences, type Preferences } from "./preferences";
import { Settings } from "./settings";
import { useTheme } from "./theme/theme";

export function App({ initial }: { initial: Preferences }) {
  const { t, i18n } = useTranslation();
  const [page, setPage] = useState<"home" | "settings" | Module>("home");
  const [modules, setModules] = useState<Module[] | "failed">([]);
  const [preferences, setPreferences] = useState(initial);
  const [saveFailed, setSaveFailed] = useState(false);
  const unsaved = useRef<Partial<Preferences>>({});
  useTheme(preferences.theme);
  useEffect(() => {
    listModules().then(setModules, () => setModules("failed"));
  }, []);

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
      {modules === "failed" || modules.length === 0 ? (
        <main className="grid flex-1 place-content-center gap-1 p-6 text-center">
          {modules === "failed" ? (
            <p role="alert">{t("home.listFailed")}</p>
          ) : (
            <>
              <h2 className="font-medium">{t("home.emptyTitle")}</h2>
              <p className="text-muted">{t("home.emptyBody")}</p>
            </>
          )}
        </main>
      ) : (
        <main className="p-6">
          <ul className="grid grid-cols-[repeat(auto-fill,minmax(10rem,1fr))] gap-3">
            {modules.map((module) => (
              <li key={module.id}>
                <button
                  type="button"
                  className="w-full truncate rounded-md border border-border p-4 text-left hover:bg-surface"
                  onClick={() => setPage(module)}
                >
                  {moduleName(module, i18n.language)}
                </button>
              </li>
            ))}
          </ul>
        </main>
      )}
    </div>
  );
}
