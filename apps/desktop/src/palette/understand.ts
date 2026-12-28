import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

interface Understood {
  /** IDs of actions. */
  actions: string[];
  /** The command says not to do something. */
  negated: boolean;
}

const NOTHING: Understood = { actions: [], negated: false };
/** Long enough not to ask for every letter of a word. */
const PAUSE = 100;

/** What Qore makes of a command (ADR-0016), or `undefined` until it has answered. */
export function useUnderstood(text: string, language: string): Understood | undefined {
  const [answer, setAnswer] = useState({ text: "", understood: NOTHING });
  useEffect(() => {
    let current = true;
    const answered = (understood: Understood) => current && setAnswer({ text, understood });
    const timer = setTimeout(() => {
      if (!text.trim()) return answered(NOTHING);
      // Without Qore the search still works.
      invoke<Understood>("understand_command", { text, language }).then(answered, () =>
        answered(NOTHING),
      );
    }, PAUSE);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [text, language]);
  // An answer to an earlier text says nothing about this one.
  return answer.text === text ? answer.understood : undefined;
}
