import { ArrowLeft, Mic } from "lucide-react";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Preferences } from "../preferences";
import { writeDown } from "./api";
import { ListeningPanel } from "./listening-panel";
import { OwnWords } from "./own-words";
import { SpeechModelSection } from "./speech-model-section";
import { useListening } from "./use-speech";
import type { SpeechModelState } from "./use-speech-model";

interface Props {
  speech: SpeechModelState;
  punctuation: Preferences["punctuation"];
  onChange: (changed: Partial<Preferences>) => void;
  onClose: () => void;
}

/** Turns speech into text that the user can correct and copy. Nothing is saved. */
export function DictationPage({ speech, punctuation, onChange, onClose }: Props) {
  const { t, i18n } = useTranslation();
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
  const insert = (said: string) => {
    field.current?.focus();
    if (!said) return;
    const left = text.slice(0, place.current.from);
    const right = text.slice(place.current.to);
    const gap = (a: string, b: string) =>
      a && b && !/\s$/.test(a) && !/^[\s.,;:!?…]/.test(b) ? " " : "";
    const start = left + gap(left, said) + said;
    cursor.current = start.length;
    setText(start + gap(said, right) + right);
  };
  const write = (heard: string) =>
    writeDown(heard, {
      punctuation: punctuation === "spoken",
      // Somebody who reads Qne in English may still speak Turkish.
      turkish: i18n.resolvedLanguage === "tr" || /[çğışöü]/.test(heard),
      begins: /(^|[.!?…\n])\s*$/.test(text.slice(0, place.current.from)),
    });
  const listening = useListening("dictation", speech, insert, write);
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
    <main className="page">
      <button
        type="button"
        className="button-quiet -ml-3 mb-4 justify-self-start"
        onClick={onClose}
      >
        <ArrowLeft aria-hidden="true" size={18} />
        {t("settings.back")}
      </button>
      <h1 ref={heading} tabIndex={-1} className="page-title mb-6">
        {t("speech.dictation")}
      </h1>
      <p id={`${id}-meaning`} className="mb-6 max-w-prose text-muted">
        {t("speech.meaning")}
      </p>
      {offered && <SpeechModelSection speech={speech} />}
      <label htmlFor={id} className="font-medium">
        {t("speech.text")}
      </label>
      <textarea
        ref={field}
        id={id}
        aria-describedby={`${id}-meaning`}
        rows={12}
        // Changing it now would move the place where the text goes.
        readOnly={listening.active}
        className="mt-1 field w-full"
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      {speech.installed && !listening.active && (
        <button type="button" className="button-primary mt-3" onClick={start}>
          <Mic aria-hidden="true" size={18} />
          {t("speech.start")}
        </button>
      )}
      <ListeningPanel listening={listening} />
      {speech.installed && (
        <div className="mt-10">
          <section className="section">
            <h2>{t("speech.punctuation.title")}</h2>
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={punctuation === "spoken"}
                onChange={(event) =>
                  onChange({ punctuation: event.target.checked ? "spoken" : "off" })
                }
              />
              {t("speech.punctuation.spoken")}
            </label>
            <p className="text-muted text-sm">{t("speech.punctuation.meaning")}</p>
          </section>
          <OwnWords />
        </div>
      )}
    </main>
  );
}
