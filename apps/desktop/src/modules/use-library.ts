import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  downloadProgress,
  listModules,
  type Overview,
  type Progress,
  type Refusal,
  refusal,
} from "./api";

const PROGRESS_MS = 500;

/**
 * The module list and the change that is under way. It lives above the pages, so that the user can
 * go elsewhere while a package loads and still learns how it ended.
 */
export function useLibrary() {
  const { t } = useTranslation();
  const [overview, setOverview] = useState<Overview | "failed">();
  const [busy, setBusy] = useState<"loading" | "changing">();
  const [progress, setProgress] = useState<Progress | null>(null);
  const [message, setMessage] = useState<{ problem?: Refusal; text: string }>();
  const running = useRef(false);
  const adopted = useRef(false);

  const load = useCallback(() => listModules().then(setOverview, () => setOverview("failed")), []);

  /** When the user leaves the list, which may be different afterwards. A later message stays. */
  const forget = useCallback(() => {
    setOverview(undefined);
    setMessage(undefined);
  }, []);

  // The window was loaded again during a download, which goes on in the host.
  useEffect(() => {
    downloadProgress().then(
      (found) => {
        if (!found || running.current) return;
        running.current = true;
        adopted.current = true;
        setProgress(found);
        setBusy("loading");
      },
      () => {},
    );
  }, []);

  useEffect(() => {
    if (busy !== "loading") return;
    let current = true;
    const timer = setInterval(
      () =>
        downloadProgress().then(
          (found) => {
            if (!current) return;
            setProgress(found);
            if (found || !adopted.current) return;
            // Nobody waits for its result, but the list shows it.
            adopted.current = false;
            load().then(() => {
              setBusy(undefined);
              running.current = false;
            });
          },
          () => {},
        ),
      PROGRESS_MS,
    );
    return () => {
      current = false;
      clearInterval(timer);
      setProgress(null);
    };
  }, [busy, load]);

  /**
   * One change at a time. The list always comes from the host afterwards. `loads` says that it may
   * use the internet, and so take long.
   */
  async function change(action: () => Promise<void>, done: string, loads = false) {
    if (running.current) return;
    running.current = true;
    setBusy(loads ? "loading" : "changing");
    setMessage(undefined);
    const problem = await action().then(() => undefined, refusal);
    await load();
    setMessage({ problem, text: problem ? t(`library.problems.${problem}`) : done });
    setBusy(undefined);
    running.current = false;
  }

  return { overview, busy, progress, message, load, forget, change };
}

export type LibraryState = ReturnType<typeof useLibrary>;
