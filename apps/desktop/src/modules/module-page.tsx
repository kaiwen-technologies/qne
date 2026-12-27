import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import { actedInModule } from "./acted";
import { callModuleApi, closeModule, type Module, moduleName, openModule, undoUpdate } from "./api";
import { type Stop, supervise } from "./supervise";

type Problem = Stop | "unavailable" | "left";

const FOCUS_POLICY = "focus-without-user-activation";
/** Whether this WebView2 can keep a frame from taking the focus by itself. */
const canHide = () =>
  (document as { featurePolicy?: { features(): string[] } }).featurePolicy
    ?.features()
    .includes(FOCUS_POLICY) ?? false;

/** Shows one module. The header belongs to Qne, so a module cannot hide whose content this is. */
export function ModulePage({ module, onClose }: { module: Module; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const [attempt, setAttempt] = useState(0);
  const [problem, setProblem] = useState<Problem>();
  const heading = useRef<HTMLHeadingElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const retry = useRef<HTMLButtonElement>(null);
  const [undoFailed, setUndoFailed] = useState(false);
  const [hidden, setHidden] = useState(false);
  const name = moduleName(module, i18n.language);

  useEffect(() => heading.current?.focus(), []);
  // The host sends this when F6 is pressed. A module that is shown could take the focus back at any
  // time, and then gets the keys of the user even if this page still seems to have the focus. So its
  // frame is hidden, and it may take the focus only after input of the user, which a hidden frame
  // does not get. What counts as input from before is used up here.
  useEffect(() => {
    const leave = () => {
      window.open("about:blank"); // Uses it up in every frame. The host opens no window.
      // First hidden, then focused: in between, the module could take the focus again.
      flushSync(() => (canHide() ? setHidden(true) : setProblem((before) => before ?? "left")));
      back.current?.focus();
    };
    window.addEventListener("qne:leave", leave);
    return () => window.removeEventListener("qne:leave", leave);
  }, []);
  // A script in a hidden frame can still ask for the focus, and gets it; `inert` does not prevent
  // that. So the focus goes back to where it was as soon as this window loses it. The timer is for
  // what the event misses: a request that was on its way when the frame was hidden can leave the
  // focus on nothing. Later, nothing is where a screen reader may be.
  useEffect(() => {
    if (!hidden) return;
    let held: HTMLElement | null = back.current;
    const remember = ({ target }: FocusEvent) => {
      if (target instanceof HTMLElement && target.tagName !== "IFRAME") held = target;
    };
    const restore = () => {
      if (document.activeElement?.tagName !== "IFRAME") return;
      (held?.isConnected ? held : back.current)?.focus();
    };
    document.addEventListener("focusin", remember);
    window.addEventListener("blur", restore);
    let checks = 0;
    const timer = setInterval(() => {
      if (++checks <= 20 && document.activeElement === document.body) back.current?.focus();
      restore();
    }, 100);
    return () => {
      clearInterval(timer);
      window.removeEventListener("blur", restore);
      document.removeEventListener("focusin", remember);
    };
  }, [hidden]);
  // The frame that had the focus is gone.
  useEffect(() => {
    if (problem && problem !== "left") retry.current?.focus();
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
            className="rounded-md border border-control px-3 py-1.5 hover:bg-surface"
            onClick={() => {
              setProblem(undefined);
              setHidden(false);
              setAttempt(attempt + 1);
            }}
          >
            {t("module.retry")}
          </button>
          {/* It may have stored something since the list was loaded, so this does not depend on it. */}
          {module.undoable && <p>{t("library.pendingData")}</p>}
          {module.undoable && (
            <button
              type="button"
              className="rounded-md border border-control px-3 py-1.5 hover:bg-surface"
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
                className="rounded-md border border-control px-3 py-1.5 hover:bg-surface"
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
  onProblem: (problem: Problem) => void;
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
    if (!opened || !frame.current) return;
    const call = (message: string) => callModuleApi(opened.instance, message, actedInModule());
    // At once: an ordinary update would wait in the same queue as the messages of a flood.
    return supervise(frame.current, call, (reason) => flushSync(() => onProblem(reason)));
  }, [opened, onProblem]);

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
      allow={`${FOCUS_POLICY} 'none'`}
      className={hidden ? "hidden" : "w-full flex-1"}
    />
  );
}
