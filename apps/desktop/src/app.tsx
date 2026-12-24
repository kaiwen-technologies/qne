import { useState } from "react";
import { useTranslation } from "react-i18next";
import { type Preferences, savePreferences } from "./preferences";
import { Settings } from "./settings";
import { useTheme } from "./theme/theme";

export function App({ initial }: { initial: Preferences }) {
  const { t, i18n } = useTranslation();
  const [page, setPage] = useState<"home" | "settings">("home");
  const [preferences, setPreferences] = useState(initial);
  const [saveFailed, setSaveFailed] = useState(false);
  useTheme(preferences.theme);

  function change(changed: Partial<Preferences>) {
    const next = { ...preferences, ...changed };
    setPreferences(next);
    if (changed.language) i18n.changeLanguage(changed.language);
    savePreferences(next).then(
      () => setSaveFailed(false),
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
      <main className="grid flex-1 place-content-center gap-1 p-6 text-center">
        <h2 className="font-medium">{t("home.emptyTitle")}</h2>
        <p className="text-muted">{t("home.emptyBody")}</p>
      </main>
    </div>
  );
}
