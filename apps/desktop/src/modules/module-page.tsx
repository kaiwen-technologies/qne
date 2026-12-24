import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import { closeModule, confirmModule, type Module, moduleName, openModule, undoUpdate } from "./api";
import { type Stop, supervise } from "./supervise";

/** Shows one module. The header belongs to Qne, so a module cannot hide whose content this is. */
export function ModulePage({ module, onClose }: { module: Module; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const [attempt, setAttempt] = useState(0);
  const [problem, setProblem] = useState<Stop | "unavailable">();
  const heading = useRef<HTMLHeadingElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const retry = useRef<HTMLButtonElement>(null);
  const [undoFailed, setUndoFailed] = useState(false);
  const [hidden, setHidden] = useState(false);
  const name = moduleName(module, i18n.language);

  useEffect(() => heading.current?.focus(), []);
  // The host sends this when F6 is pressed. A module could take the focus back as long as its frame
  // is shown, so the frame is hidden.
  useEffect(() => {
    const leave = () => {
      // First hidden, then focused: in between, the module could take the focus again.
      flushSync(() => setHidden(true));
      back.current?.focus();
    };
    window.addEventListener("qne:leave", leave);
    return () => window.removeEventListener("qne:leave", leave);
  }, []);
  // A focus request that was already on its way still arrives after the frame is hidden, and then
  // the focus is on the frame or on nothing. Later, nothing is where a screen reader may be.
  useEffect(() => {
    if (!hidden) return;
    let checks = 0;
    const timer = setInterval(() => {
      const holder = document.activeElement;
      const lost = ++checks <= 20 && holder === document.body;
      if (lost || holder?.tagName === "IFRAME") back.current?.focus();
    }, 100);
    return () => clearInterval(timer);
  }, [hidden]);
  // The frame that had the focus is gone.
  useEffect(() => {
    if (problem) retry.current?.focus();
  }, [problem]);

  return (
    <div className="flex h-screen flex-col">
      <header className="flex items-center gap-4 border-border border-b px-6 py-3">
        <button
          ref={back}
          type="button"
          aria-keyshortcuts="F6"
          className="rounded-md px-3 py-1.5 hover:bg-surface"
          onClick={onClose}
        >
          {t("module.back")}
        </button>
        <p className="shrink-0 text-muted text-sm">{t("module.leaveHint")}</p>
        <h1 ref={heading} tabIndex={-1} className="truncate font-semibold text-lg outline-none">
          {name}
        </h1>
        {/* The module chose its own name; its ID is what a signature will cover. */}
        <p className="ml-auto shrink-0 text-muted text-sm">
          {t("module.label", { id: module.id })}
        </p>
      </header>
      {problem ? (
        <main className="grid flex-1 place-content-center justify-items-center gap-3 p-6">
          <p role="alert">{t(`module.problems.${problem}`)}</p>
          <button
            ref={retry}
            type="button"
            className="rounded-md border border-border px-3 py-1.5 hover:bg-surface"
            onClick={() => {
              setProblem(undefined);
              setHidden(false);
              setAttempt(attempt + 1);
            }}
          >
            {t("module.retry")}
          </button>
          {module.undoable && (
            <button
              type="button"
              className="rounded-md border border-border px-3 py-1.5 hover:bg-surface"
              onClick={() => undoUpdate(module.id).then(onClose, () => setUndoFailed(true))}
            >
              {t("module.undo")}
            </button>
          )}
          {undoFailed && <p role="alert">{t("module.undoFailed")}</p>}
        </main>
      ) : (
        <main className="flex flex-1">
          {hidden && (
            <div className="grid flex-1 place-content-center justify-items-center gap-3 p-6">
              <p>{t("module.hidden")}</p>
              <button
                type="button"
                className="rounded-md border border-border px-3 py-1.5 hover:bg-surface"
                onClick={() => {
                  setHidden(false);
                  // This button disappears; the module is next after the heading.
                  heading.current?.focus();
                }}
              >
                {t("module.show")}
              </button>
            </div>
          )}
          <ModuleFrame
            key={attempt}
            id={module.id}
            title={name}
            onProblem={setProblem}
            hidden={hidden}
          />
        </main>
      )}
    </div>
  );
}

interface FrameProps {
  id: string;
  title: string;
  onProblem: (problem: Stop | "unavailable") => void;
  hidden: boolean;
}

function ModuleFrame({ id, title, onProblem, hidden }: FrameProps) {
  const frame = useRef<HTMLIFrameElement>(null);
  const [opened, setOpened] = useState<{ instance: number; url: string }>();
  const url = opened?.url;

  // The host serves the module's files only between these two calls.
  useEffect(() => {
    let left = false;
    const opening = openModule(id);
    opening.then(
      (opened) => !left && setOpened(opened),
      () => !left && onProblem("unavailable"),
    );
    return () => {
      left = true;
      opening.then((opened) => closeModule(opened.instance)).catch(() => {});
    };
  }, [id, onProblem]);

  // A layout effect, so that it listens before the frame can finish loading.
  useLayoutEffect(() => {
    if (!url || !frame.current) return;
    // At once: an ordinary update would wait in the same queue as the messages of a flood.
    // A new version that answers is accepted, and can no longer be undone.
    const ready = () => {
      confirmModule(id).catch(() => {});
    };
    return supervise(frame.current, ready, (reason) => flushSync(() => onProblem(reason)));
  }, [id, url, onProblem]);

  // The host has closed this opening because it asked for too many files.
  useEffect(() => {
    const overload = (event: Event) => {
      if ((event as CustomEvent<number>).detail === opened?.instance) onProblem("misbehaved");
    };
    window.addEventListener("qne:overload", overload);
    return () => window.removeEventListener("qne:overload", overload);
  }, [opened, onProblem]);

  if (!url) return null;
  return (
    <iframe
      ref={frame}
      title={title}
      src={url}
      // Never add anything here: this gives the module an origin of its own (ADR-0007).
      sandbox="allow-scripts"
      // Not merely invisible: only a frame that is not rendered cannot take the focus.
      className={hidden ? "hidden" : "w-full flex-1 bg-white"}
    />
  );
}
