import { useCallback, useEffect, useRef, useState } from "react";
import {
  checkQneUpdate,
  installQneUpdate,
  type QneUpdate,
  qneUpdate,
  type UpdateProblem,
  updateProblem,
  waitForQneUpdate,
} from "./api";

const PROGRESS_MS = 500;
const AFTER_ERROR = 5000;

/**
 * Whether there is a new version of Qne, and what is being done about it. It lives above the pages,
 * so that the user can go elsewhere while the installer loads.
 */
export function useQneUpdate() {
  /** Null if this Qne cannot update itself. */
  const [found, setFound] = useState<QneUpdate | null | "failed">(null);
  const [busy, setBusy] = useState<"checking" | "installing">();
  const [outcome, setOutcome] = useState<{ at: number; problem?: UpdateProblem }>();
  const running = useRef(false);

  const load = useCallback(
    () =>
      qneUpdate().then(
        (update) => setFound(update ?? null),
        () => setFound("failed"),
      ),
    [],
  );

  useEffect(() => {
    let ended = false;
    let timer: ReturnType<typeof setTimeout>;
    const wait = async (seen: number) => {
      let next = seen;
      try {
        next = await waitForQneUpdate(seen);
      } catch {
        if (!ended) timer = setTimeout(wait, AFTER_ERROR, seen);
        return;
      }
      if (ended || !next) return;
      if (next !== seen) await load();
      if (!ended) wait(next);
    };
    load();
    wait(0);
    return () => {
      ended = true;
      clearTimeout(timer);
    };
  }, [load]);

  const known = found && found !== "failed" ? found : undefined;
  // Also when the window was loaded again meanwhile.
  const loading = busy === "installing" || Boolean(known?.progress);
  useEffect(() => {
    if (!loading) return;
    const timer = setInterval(load, PROGRESS_MS);
    return () => clearInterval(timer);
  }, [loading, load]);

  async function act(what: "checking" | "installing", action: () => Promise<void>) {
    if (running.current) return;
    running.current = true;
    setBusy(what);
    setOutcome(undefined);
    const problem = await action().then(() => undefined, updateProblem);
    await load();
    setOutcome((before) => ({ at: (before?.at ?? 0) + 1, problem }));
    setBusy(undefined);
    running.current = false;
  }

  return {
    found,
    offer: known?.offer ?? undefined,
    progress: loading ? (known?.progress ?? undefined) : undefined,
    busy: loading ? ("installing" as const) : busy,
    outcome,
    check: () => act("checking", checkQneUpdate),
    install: (version: string) => act("installing", () => installQneUpdate(version)),
  };
}

export type QneUpdateState = ReturnType<typeof useQneUpdate>;
