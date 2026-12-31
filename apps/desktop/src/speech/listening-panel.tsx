import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { Listening } from "./use-speech";

/** Shown as long as the microphone may be open. */
export function ListeningPanel({ listening }: { listening: Listening }) {
  const { t } = useTranslation();
  const { active, progress, result, stop, cancel } = listening;
  const stopButton = useRef<HTMLButtonElement>(null);
  // The button that started it is gone.
  useEffect(() => {
    if (active) stopButton.current?.focus();
  }, [active]);
  const stage = progress?.stage ?? "starting";
  const button =
    "rounded-md border border-control px-3 py-1.5 hover:bg-surface aria-disabled:opacity-50";
  return (
    <div data-listening={active || undefined} className={active || result ? "px-4 py-3" : ""}>
      <p role="status">
        {active ? t(`speech.${stage}`) : result === "nothing" && t("speech.nothing")}
      </p>
      {!active && result && result !== "nothing" && (
        <p role="alert">{t(`speech.problems.${result}`)}</p>
      )}
      {active && (
        <>
          {stage === "listening" && progress && (
            <p className="flex items-center gap-3 text-muted">
              <meter
                aria-label={t("speech.level")}
                className="grow"
                max={1}
                // Speech is far below the loudest possible sound.
                value={Math.min(1, Math.sqrt(progress.level))}
              />
              {t("speech.time", { seconds: progress.seconds, limit: progress.limit })}
            </p>
          )}
          {progress?.text && <p className="py-2 text-muted">{progress.text}</p>}
          <p className="flex gap-2 pt-2">
            <button
              ref={stopButton}
              type="button"
              className={button}
              aria-disabled={stage !== "listening"}
              onClick={() => stage === "listening" && stop()}
            >
              {t("speech.stop")}
            </button>
            <button type="button" className={button} onClick={cancel}>
              {t("speech.cancel")}
            </button>
          </p>
        </>
      )}
    </div>
  );
}
