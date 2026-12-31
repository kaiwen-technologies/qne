import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  cancelListening,
  listen,
  listening,
  type Progress,
  type Purpose,
  type SpeechProblem,
  speechProblem,
  stopListening,
} from "./api";
import type { SpeechModelState } from "./use-speech-model";

/** Between two questions about how it is going. */
const LOOK = 150;

/**
 * Listens for whoever uses it, and no longer than that is shown. `onEnd` gets what was said, or an
 * empty text. `write` may turn what was heard into something better first.
 */
export function useListening(
  purpose: Purpose,
  speech: SpeechModelState,
  onEnd: (text: string) => void,
  write?: (heard: string) => Promise<string>,
) {
  const { i18n } = useTranslation();
  const [progress, setProgress] = useState<Progress>();
  const [result, setResult] = useState<SpeechProblem | "nothing">();
  const [active, setActive] = useState(false);
  const running = useRef(false);

  useEffect(() => {
    const cancel = () => {
      if (running.current) cancelListening().catch(() => {});
    };
    // The user would not see that the microphone is open. What was said is kept.
    const hidden = () => {
      if (document.hidden && running.current) stopListening().catch(() => {});
    };
    document.addEventListener("visibilitychange", hidden);
    return () => {
      document.removeEventListener("visibilitychange", hidden);
      cancel();
      running.current = false;
    };
  }, []);

  useEffect(() => {
    if (!active) return;
    let timer: ReturnType<typeof setTimeout>;
    let shown = true;
    const look = () =>
      listening()
        .then(
          (now) => shown && now && setProgress(now),
          () => {},
        )
        .finally(() => {
          if (shown) timer = setTimeout(look, LOOK);
        });
    look();
    return () => {
      shown = false;
      clearTimeout(timer);
    };
  }, [active]);

  async function start() {
    if (running.current) return;
    running.current = true;
    setResult(undefined);
    setProgress(undefined);
    setActive(true);
    let text = "";
    let problem: unknown;
    try {
      text = await listen(purpose, i18n.resolvedLanguage ?? "en");
      if (!text) problem = "nothing";
      // What was heard is better than nothing.
      else if (write) text = await write(text).catch(() => text);
    } catch (error) {
      problem = error;
    }
    if (!running.current) return; // Nobody shows it any more.
    running.current = false;
    setActive(false);
    if (problem === "nothing") setResult("nothing");
    else if (problem !== undefined && problem !== "cancelled") {
      setResult(speechProblem(problem));
      speech.refresh(); // A model that turned out to be damaged is gone now.
    }
    onEnd(text);
  }

  return {
    active,
    progress,
    result,
    start,
    stop: () => void stopListening().catch(() => {}),
    cancel: () => void cancelListening().catch(() => {}),
  };
}

export type Listening = ReturnType<typeof useListening>;
