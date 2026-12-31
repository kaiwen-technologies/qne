import { useCallback, useEffect, useRef, useState } from "react";
import { type UpdateProblem, updateProblem } from "../update/api";
import {
  cancelSpeechModel,
  loadSpeechModel,
  removeSpeechModel,
  type SpeechModel,
  speechModel,
} from "./api";

const PROGRESS_MS = 500;

/**
 * The model that turns speech into text, and what is being done about it. It lives above the pages,
 * so that the user can go elsewhere while it loads.
 */
export function useSpeechModel() {
  const [model, setModel] = useState<SpeechModel>();
  const [busy, setBusy] = useState(false);
  const [outcome, setOutcome] = useState<{
    at: number;
    done: "load" | "remove";
    problem?: UpdateProblem;
  }>();
  const running = useRef(false);

  const refresh = useCallback(
    () =>
      speechModel().then(
        (now) => setModel(now ?? undefined),
        () => {},
      ),
    [],
  );
  useEffect(() => {
    refresh();
  }, [refresh]);

  // Also when the window was loaded again meanwhile.
  const loading = typeof model?.received === "number";
  const watched = busy || loading;
  useEffect(() => {
    if (!watched) return;
    const timer = setInterval(refresh, PROGRESS_MS);
    return () => clearInterval(timer);
  }, [watched, refresh]);

  async function act(done: "load" | "remove", action: () => Promise<void>) {
    if (running.current || loading) return;
    running.current = true;
    setBusy(true);
    setOutcome(undefined);
    const problem = await action().then(() => undefined, updateProblem);
    await refresh();
    setOutcome((before) => ({ at: (before?.at ?? 0) + 1, done, problem }));
    setBusy(false);
    running.current = false;
  }

  return {
    model,
    /** Whether Qne can listen. Without a model nothing can open the microphone. */
    installed: model?.installed === true,
    busy: watched,
    outcome,
    refresh,
    load: () => act("load", loadSpeechModel),
    cancel: () => void cancelSpeechModel().catch(() => {}),
    remove: () => act("remove", removeSpeechModel),
  };
}

export type SpeechModelState = ReturnType<typeof useSpeechModel>;
