import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { formatSize } from "../modules/library";
import type { Preferences } from "../preferences";
import { cancelQneUpdate } from "./api";
import type { QneUpdateState } from "./use-qne-update";

const BUTTON =
  "justify-self-start rounded-md border border-control px-3 py-1.5 hover:bg-surface aria-disabled:opacity-50";

interface Props {
  update: QneUpdateState;
  updates: Preferences["updates"];
  onChange: (changed: Partial<Preferences>) => void;
}

/** Nothing in a Qne that cannot update itself. */
export function QneUpdate({ update, updates, onChange }: Props) {
  const { t, i18n } = useTranslation();
  const { found, offer, progress, busy, outcome } = update;
  const heading = useRef<HTMLHeadingElement>(null);

  // The button that was pressed may be gone. Whoever has moved on meanwhile stays there.
  const wasBusy = useRef(false);
  useEffect(() => {
    const lost = !document.activeElement || document.activeElement === document.body;
    if (wasBusy.current && !busy && lost) heading.current?.focus();
    wasBusy.current = busy !== undefined;
  }, [busy]);

  if (!found) return null;
  const size = (bytes: number) => formatSize(bytes, i18n.language);
  const notes = offer && (offer.notes[i18n.resolvedLanguage ?? "en"] ?? offer.notes.en);
  const { problem } = outcome ?? {};
  const stopped = problem === "cancelled";
  return (
    <section className="grid gap-2 border-border border-b py-3">
      <h2 ref={heading} tabIndex={-1} className="font-medium outline-none">
        {t("update.title")}
      </h2>
      <label className="flex items-center gap-2">
        <input
          type="checkbox"
          checked={updates === "automatic"}
          onChange={(event) => onChange({ updates: event.target.checked ? "automatic" : "manual" })}
        />
        {t("update.automatic")}
      </label>
      <p className="text-muted text-sm">{t("update.meaning")}</p>
      {offer && (
        <>
          <p>{t("update.offer", { version: offer.version, size: size(offer.size) })}</p>
          {notes && (
            <p lang={offer.notes[i18n.resolvedLanguage ?? "en"] ? undefined : "en"}>
              <span className="whitespace-pre-wrap">{notes}</span>
            </p>
          )}
          <p className="text-muted text-sm">{t("update.closes")}</p>
          <button
            type="button"
            className={BUTTON}
            aria-disabled={busy !== undefined}
            onClick={() => !busy && update.install(offer.version)}
          >
            {t("update.install")}
          </button>
        </>
      )}
      {progress && progress.received < progress.total && (
        <div className="flex flex-wrap items-center gap-3">
          <label className="flex flex-1 items-center gap-3">
            {t("update.loading", {
              received: size(progress.received),
              total: size(progress.total),
            })}
            <progress className="flex-1" value={progress.received} max={progress.total} />
          </label>
          <button
            type="button"
            className={BUTTON}
            onClick={() => cancelQneUpdate().catch(() => {})}
          >
            {t("update.stop")}
          </button>
        </div>
      )}
      <button
        type="button"
        className={BUTTON}
        aria-disabled={busy !== undefined}
        onClick={() => !busy && update.check()}
      >
        {t("update.check")}
      </button>
      {/* Always there, because a region that appears together with its text may not be read out. */}
      <p role="status">
        {busy === "checking" && t("update.checking")}
        {!busy && outcome && !problem && !offer && t("update.current")}
        {!busy && stopped && t("update.problems.cancelled")}
      </p>
      {problem && !stopped && (
        <p key={outcome?.at} role="alert">
          {t(`update.problems.${problem}`)}
        </p>
      )}
      {found === "failed" && !problem && <p role="alert">{t("update.unavailable")}</p>}
    </section>
  );
}
