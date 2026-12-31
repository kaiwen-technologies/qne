import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ListeningPanel } from "./listening-panel";
import { SpeechModelSection } from "./speech-model-section";
import { useListening } from "./use-speech";
import type { SpeechModelState } from "./use-speech-model";

interface Props {
  speech: SpeechModelState;
  onClose: () => void;
}

/** Turns speech into text that the user can correct and copy. Nothing is saved. */
export function DictationPage({ speech, onClose }: Props) {
  const { t } = useTranslation();
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useState("");
  // Stays afterwards, because it says that the model is there now.
  const [offered, setOffered] = useState(false);
  if (speech.model?.installed === false && !offered) setOffered(true);
  /** Where the next words go. */
  const place = useRef({ from: 0, to: 0 });
  /** Where the cursor belongs once the text is there. */
  const cursor = useRef<number>(undefined);
  const listening = useListening("dictation", speech, (said) => {
    field.current?.focus();
    if (!said) return;
    const left = text.slice(0, place.current.from);
    const right = text.slice(place.current.to);
    const gap = (a: string, b: string) => (a && b && !/\s$/.test(a) && !/^\s/.test(b) ? " " : "");
    const start = left + gap(left, said) + said;
    cursor.current = start.length;
    setText(start + gap(said, right) + right);
  });
  useLayoutEffect(() => {
    if (cursor.current === undefined || !text) return;
    field.current?.setSelectionRange(cursor.current, cursor.current);
    cursor.current = undefined;
  }, [text]);
  function start() {
    // Now, because the user may select something to copy meanwhile.
    const { selectionStart = 0, selectionEnd = 0 } = field.current ?? {};
    place.current = { from: selectionStart, to: selectionEnd };
    listening.start();
  }
  // Moving focus tells keyboard and screen reader users that the page changed.
  useEffect(() => heading.current?.focus(), []);

  return (
    <main className="mx-auto max-w-xl p-6">
      <button
        type="button"
        className="mb-4 rounded-md px-3 py-1.5 hover:bg-surface"
        onClick={onClose}
      >
        {t("settings.back")}
      </button>
      <h1 ref={heading} tabIndex={-1} className="mb-4 font-semibold text-xl outline-none">
        {t("speech.dictation")}
      </h1>
      <p id={`${id}-meaning`} className="mb-4 text-muted">
        {t("speech.meaning")}
      </p>
      {offered && <SpeechModelSection speech={speech} />}
      <label htmlFor={id}>{t("speech.text")}</label>
      <textarea
        ref={field}
        id={id}
        aria-describedby={`${id}-meaning`}
        rows={10}
        // Changing it now would move the place where the text goes.
        readOnly={listening.active}
        className="mt-1 w-full rounded-md border border-control bg-background px-3 py-2"
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      {speech.installed && !listening.active && (
        <button
          type="button"
          className="mt-2 rounded-md border border-control px-3 py-1.5 hover:bg-surface"
          onClick={start}
        >
          {t("speech.start")}
        </button>
      )}
      <ListeningPanel listening={listening} />
    </main>
  );
}
