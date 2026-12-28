import { useCallback, useEffect, useState } from "react";
import { listNotifications, type Notifications, waitForNotifications } from "./api";

const AFTER_ERROR = 5000;

/** What modules have notified the user of, kept up to date while `active`. */
export function useNotifications(active: boolean) {
  const [list, setList] = useState<Notifications | "failed">();
  const load = useCallback(
    () =>
      listNotifications().then(
        (found) => setList(found ?? "failed"),
        () => setList("failed"),
      ),
    [],
  );
  useEffect(() => {
    if (!active) return;
    let ended = false;
    let timer: ReturnType<typeof setTimeout>;
    const wait = async (seen: number) => {
      let next = seen;
      try {
        next = await waitForNotifications(seen);
      } catch {
        if (!ended) timer = setTimeout(wait, AFTER_ERROR, seen);
        return;
      }
      // Without a number there is no host that would let this wait.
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
  }, [active, load]);
  return { list, load };
}
