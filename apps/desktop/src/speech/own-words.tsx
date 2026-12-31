import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { forgetWord, listWords, teachWord, type Word } from "./api";

type Problem = "load" | "full" | "invalid" | "failed";

/** The words that the user taught Qne, such as names that the speech model does not know. */
export function OwnWords() {
  const { t } = useTranslation();
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  const first = useRef<HTMLInputElement>(null);
  const [words, setWords] = useState<Word[]>();
  const [heard, setHeard] = useState("");
  const [written, setWritten] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<Problem>();
  const [done, setDone] = useState<{ what: "taught" | "forgotten"; word: string }>();

  const load = () => listWords().then(setWords, () => setProblem("load"));
  // biome-ignore lint/correctness/useExhaustiveDependencies: once, when the page opens
  useEffect(() => void load(), []);

  async function change(work: Promise<void>, what: "taught" | "forgotten", word: string) {
    setBusy(true);
    setProblem(undefined);
    setDone(undefined);
    try {
      await work;
      setDone({ what, word });
      return true;
    } catch (error) {
      setProblem(error === "full" || error === "invalid" ? error : "failed");
      return false;
    } finally {
      await load();
      setBusy(false);
    }
  }

  async function teach(event: FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (!(await change(teachWord({ heard, written }), "taught", written.trim()))) return;
    setHeard("");
    setWritten("");
    first.current?.focus();
  }

  async function forget(word: Word) {
    if (busy) return;
    // The button that was pressed goes away.
    if (await change(forgetWord(word.heard), "forgotten", word.written)) heading.current?.focus();
  }

  return (
    <section className="section">
      <h2 ref={heading} tabIndex={-1}>
        {t("speech.words.title")}
      </h2>
      <p className="text-muted">{t("speech.words.meaning")}</p>
      <form className="flex flex-wrap items-end gap-3" onSubmit={teach}>
        <label className="grid flex-1 basis-40 gap-1" htmlFor={`${id}-heard`}>
          {t("speech.words.heard")}
          <input
            ref={first}
            id={`${id}-heard`}
            className="field w-full"
            required
            maxLength={100}
            autoComplete="off"
            value={heard}
            onChange={(event) => setHeard(event.target.value)}
          />
        </label>
        <label className="grid flex-1 basis-40 gap-1" htmlFor={`${id}-written`}>
          {t("speech.words.written")}
          <input
            id={`${id}-written`}
            className="field w-full"
            required
            maxLength={100}
            autoComplete="off"
            value={written}
            onChange={(event) => setWritten(event.target.value)}
          />
        </label>
        <button type="submit" className="button" aria-disabled={busy}>
          {t("speech.words.teach")}
        </button>
      </form>
      {/* Always there, because a region that appears together with its text may not be read out. */}
      <p role="status">{done && t(`speech.words.${done.what}`, { word: done.word })}</p>
      {problem && <p role="alert">{t(`speech.words.problems.${problem}`)}</p>}
      {words && words.length > 0 && (
        <ul aria-label={t("speech.words.title")}>
          {words.map((word) => (
            <li
              key={word.heard}
              className="flex items-center justify-between gap-3 border-border border-t py-1"
            >
              <span className="min-w-0 break-words">
                {t("speech.words.entry", { heard: word.heard, written: word.written })}
              </span>
              <button
                type="button"
                className="button-quiet shrink-0"
                aria-label={t("speech.words.forgetLabel", {
                  heard: word.heard,
                  written: word.written,
                })}
                aria-disabled={busy}
                onClick={() => forget(word)}
              >
                {t("speech.words.forget")}
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
