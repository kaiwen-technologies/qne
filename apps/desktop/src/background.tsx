import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Preferences } from "./preferences";

interface Props {
  closing: Preferences["closing"];
  onChange: (changed: Partial<Preferences>) => void;
}

/** Whether Qne goes on without its window, and whether Windows starts it. */
export function BackgroundSection({ closing, onChange }: Props) {
  const { t } = useTranslation();
  const stays = closing === "stays";
  // Kept by Windows, so that it is true even if something else changed it.
  const [starts, setStarts] = useState<boolean | null>(null);
  const [failed, setFailed] = useState(false);
  const look = () =>
    invoke<boolean | null>("starts_with_windows").then(setStarts, () => setStarts(null));
  // biome-ignore lint/correctness/useExhaustiveDependencies: once, when the page opens
  useEffect(() => void look(), []);

  async function start(on: boolean) {
    setFailed(false);
    await invoke("start_with_windows", { on }).catch(() => setFailed(true));
    await look();
  }

  return (
    <section className="section">
      <h2>{t("background.title")}</h2>
      <label className="flex items-center gap-2">
        <input
          type="checkbox"
          checked={stays}
          onChange={(event) => {
            onChange({ closing: event.target.checked ? "stays" : "ends" });
            // Windows would open a window every morning instead.
            if (!event.target.checked && starts !== null) start(false);
          }}
        />
        {t("background.stays")}
      </label>
      <p className="text-muted text-sm">{t("background.meaning")}</p>
      {starts !== null && (
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={starts}
            disabled={!stays && !starts}
            onChange={(event) => start(event.target.checked)}
          />
          {t("background.starts")}
        </label>
      )}
      {failed && <p role="alert">{t("background.failed")}</p>}
    </section>
  );
}
