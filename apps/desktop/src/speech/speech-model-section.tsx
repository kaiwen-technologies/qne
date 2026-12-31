import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { formatSize } from "../modules/library";
import type { SpeechModelState } from "./use-speech-model";

const BUTTON =
  "justify-self-start rounded-md border border-control px-3 py-1.5 hover:bg-surface aria-disabled:opacity-50";

/** Says what the speech model is and lets the user load or remove it. */
export function SpeechModelSection({ speech }: { speech: SpeechModelState }) {
  const { t, i18n } = useTranslation();
  const { model, busy, outcome } = speech;
  const heading = useRef<HTMLHeadingElement>(null);

  const stop = useRef<HTMLButtonElement>(null);
  const loading = typeof model?.received === "number";

  // The button that was pressed may be gone. Whoever has moved on meanwhile stays there.
  const was = useRef({ busy, loading });
  useEffect(() => {
    const lost = !document.activeElement || document.activeElement === document.body;
    if (lost && loading && !was.current.loading) stop.current?.focus();
    if (lost && !busy && was.current.busy) heading.current?.focus();
    was.current = { busy, loading };
  }, [busy, loading]);

  if (!model) return null;
  const size = (bytes: number) => formatSize(bytes, i18n.language);
  const { problem, done } = outcome ?? {};
  const stopped = problem === "cancelled";
  const { name, author, license, host, installed, partial, received } = model;
  return (
    <section className="grid gap-2 border-border border-b py-3">
      <h2 ref={heading} tabIndex={-1} className="font-medium outline-none">
        {t("speech.model.title")}
      </h2>
      <p>{t(installed ? "speech.model.installed" : "speech.model.missing")}</p>
      <p className="text-muted text-sm">
        {t("speech.model.about", { name, author, license, size: size(model.size) })}
      </p>
      {!installed && <p className="text-muted text-sm">{t("speech.model.source", { host })}</p>}
      {typeof received === "number" ? (
        <div className="flex flex-wrap items-center gap-3">
          <label className="flex flex-1 items-center gap-3">
            {t("update.loading", { received: size(received), total: size(model.size) })}
            <progress className="flex-1" value={received} max={model.size} />
          </label>
          <button ref={stop} type="button" className={BUTTON} onClick={speech.cancel}>
            {t("update.stop")}
          </button>
        </div>
      ) : (
        <div className="flex flex-wrap gap-2">
          {!installed && (
            <button type="button" className={BUTTON} aria-disabled={busy} onClick={speech.load}>
              {t("speech.model.load", { size: size(model.size) })}
            </button>
          )}
          {(installed || partial) && (
            <button type="button" className={BUTTON} aria-disabled={busy} onClick={speech.remove}>
              {t(installed ? "speech.model.remove" : "speech.model.discard")}
            </button>
          )}
        </div>
      )}
      {/* Always there, because a region that appears together with its text may not be read out. */}
      <p role="status">
        {!busy && stopped && t("update.problems.cancelled")}
        {!busy && outcome && !problem && t(`speech.model.done.${done ?? "load"}`)}
      </p>
      {problem && !stopped && (
        <p key={outcome?.at} role="alert">
          {t(`speech.model.problems.${done === "remove" ? "remove" : problem}`)}
        </p>
      )}
    </section>
  );
}
