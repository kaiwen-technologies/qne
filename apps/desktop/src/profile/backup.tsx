import { type FormEvent, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { type BackupProblem, backUp, backupProblem, pickBackup, restoreBackup } from "./api";

const BUTTON = "rounded-md border border-control px-3 py-1.5 hover:bg-surface disabled:opacity-50";

/** What happened last. A new element each time, so that the same message is read out again. */
function useOutcome() {
  const { t } = useTranslation();
  const [shown, setShown] = useState<{ at: number; problem?: BackupProblem; text?: string }>();
  const show = (problem?: BackupProblem, text?: string) =>
    setShown({ at: (shown?.at ?? 0) + 1, problem, text });
  const outcome = (
    <>
      <p role="status">{shown?.text}</p>
      {shown?.problem && (
        <p key={shown.at} role="alert">
          {t(`backup.problems.${shown.problem}`)}
        </p>
      )}
    </>
  );
  return { show, outcome };
}

/** Keeps the user here until the outcome is known, which would otherwise be lost. */
function Busy() {
  const { t } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const done = useRef(false);
  useEffect(() => dialog.current?.showModal(), []);
  // Closed before it is removed, or the browser does not give the focus back.
  useLayoutEffect(() => {
    const shown = dialog.current;
    done.current = false;
    return () => {
      done.current = true;
      shown?.close();
    };
  }, []);
  return (
    <dialog
      ref={dialog}
      aria-label={t("backup.busy")}
      className="m-auto rounded-lg border border-control bg-background p-6 text-foreground backdrop:bg-black/50"
      onCancel={(event) => event.preventDefault()}
      // Pressing Escape twice closes it all the same.
      onClose={() => !done.current && dialog.current?.showModal()}
    >
      {t("backup.busy")}
    </dialog>
  );
}

export function MakeBackup() {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const { show, outcome } = useOutcome();
  async function make() {
    if (busy) return;
    setBusy(true);
    show();
    await backUp(t("backup.makeTitle")).then(
      (folder) => show(undefined, folder ? t("backup.made", { folder }) : undefined),
      (error) => show(backupProblem(error)),
    );
    setBusy(false);
  }
  return (
    <section className="grid gap-2 border-border border-b py-3">
      <h2 className="font-medium">{t("backup.make")}</h2>
      <p className="text-muted text-sm">{t("backup.makeMeaning")}</p>
      <button
        type="button"
        aria-disabled={busy}
        className={`${BUTTON} justify-self-start`}
        onClick={make}
      >
        {t("backup.makeStart")}
      </button>
      {busy && <Busy />}
      {outcome}
    </section>
  );
}

interface RestoreProps {
  /** Whether there is a profile whose data the backup replaces. */
  replaces: boolean;
  onDone: () => void;
}

export function RestoreBackup({ replaces, onDone }: RestoreProps) {
  const { t } = useTranslation();
  const [name, setName] = useState<string>();
  const [passphrase, setPassphrase] = useState("");
  const [busy, setBusy] = useState(false);
  const { show, outcome } = useOutcome();
  const id = useId();

  async function pick() {
    if (busy) return;
    show();
    await pickBackup(t("backup.pickTitle")).then(
      (picked) => {
        if (picked === null) return;
        setName(picked);
        setPassphrase("");
      },
      (error) => show(backupProblem(error)),
    );
  }

  async function restore(event: FormEvent) {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    show();
    const problem = await restoreBackup(passphrase).then(() => undefined, backupProblem);
    setBusy(false);
    if (!problem) return onDone();
    if (problem === "restart") setName(undefined);
    show(problem);
  }

  return (
    <section className="grid gap-2 border-border border-b py-3">
      <h2 className="font-medium">{t("backup.restore")}</h2>
      <p className="text-muted text-sm">{t("backup.restoreMeaning")}</p>
      <button
        type="button"
        aria-disabled={busy}
        className={`${BUTTON} justify-self-start`}
        onClick={pick}
      >
        {t("backup.pick")}
      </button>
      {name !== undefined && (
        <form className="grid gap-2" onSubmit={restore}>
          <p>{t("backup.picked", { name })}</p>
          <label htmlFor={`${id}-passphrase`}>{t("backup.passphrase")}</label>
          <input
            id={`${id}-passphrase`}
            type="password"
            autoComplete="off"
            className="rounded-md border border-control bg-background px-3 py-1.5"
            value={passphrase}
            onChange={(event) => setPassphrase(event.target.value)}
          />
          {replaces && (
            <p id={`${id}-replaces`} className="font-semibold">
              {t("backup.replaces")}
            </p>
          )}
          <button
            type="submit"
            aria-disabled={busy}
            aria-describedby={replaces ? `${id}-replaces` : undefined}
            className={`${BUTTON} justify-self-start`}
          >
            {t(replaces ? "backup.replace" : "backup.start")}
          </button>
        </form>
      )}
      {busy && <Busy />}
      {outcome}
    </section>
  );
}
