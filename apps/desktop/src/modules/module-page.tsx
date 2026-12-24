import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { closeModule, type Module, moduleName, openModule } from "./api";
import { type Stop, supervise } from "./supervise";

/** Shows one module. The header belongs to Qne, so a module cannot hide whose content this is. */
export function ModulePage({ module, onClose }: { module: Module; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const [attempt, setAttempt] = useState(0);
  const [problem, setProblem] = useState<Stop | "unavailable">();
  const heading = useRef<HTMLHeadingElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const retry = useRef<HTMLButtonElement>(null);
  const leave = useCallback(() => back.current?.focus(), []);
  const name = moduleName(module, i18n.language);

  useEffect(() => heading.current?.focus(), []);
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
          title={t("module.backHint")}
          className="rounded-md px-3 py-1.5 hover:bg-surface"
          onClick={onClose}
        >
          {t("module.back")}
        </button>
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
              setAttempt(attempt + 1);
            }}
          >
            {t("module.retry")}
          </button>
        </main>
      ) : (
        <main className="flex flex-1">
          <ModuleFrame
            key={attempt}
            id={module.id}
            title={name}
            onProblem={setProblem}
            onLeave={leave}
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
  onLeave: () => void;
}

function ModuleFrame({ id, title, onProblem, onLeave }: FrameProps) {
  const frame = useRef<HTMLIFrameElement>(null);
  const [url, setUrl] = useState<string>();

  // The host serves the module's files only between these two calls.
  useEffect(() => {
    let left = false;
    const opening = openModule(id);
    opening.then(
      (opened) => !left && setUrl(opened.url),
      () => !left && onProblem("unavailable"),
    );
    return () => {
      left = true;
      opening.then((opened) => closeModule(opened.instance)).catch(() => {});
    };
  }, [id, onProblem]);

  // A layout effect, so that it listens before the frame can finish loading.
  useLayoutEffect(() => {
    if (url && frame.current) return supervise(frame.current, onProblem, onLeave);
  }, [url, onProblem, onLeave]);

  if (!url) return null;
  return (
    <iframe
      ref={frame}
      title={title}
      src={url}
      // Never add anything here: this gives the module an origin of its own (ADR-0007).
      sandbox="allow-scripts"
      className="w-full flex-1 bg-white"
    />
  );
}
