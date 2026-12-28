import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  changePassphrase,
  isLongEnough,
  MIN_PASSPHRASE,
  type ProfileRefusal,
  profileRefusal,
} from "./api";
import { Busy } from "./busy";

const EMPTY = { current: "", next: "", repeated: "" };
type Field = keyof typeof EMPTY;
type Problem = ProfileRefusal | "different";
/** Where the user can correct it. */
const FIELD: Partial<Record<Problem, Field>> = {
  "too-short": "next",
  different: "repeated",
  wrong: "current",
};

export function ChangePassphrase() {
  const { t } = useTranslation();
  const form = useRef<HTMLFormElement>(null);
  const [typed, setTyped] = useState(EMPTY);
  const [shown, setShown] = useState(false);
  const [busy, setBusy] = useState(false);
  const [outcome, setOutcome] = useState<{ at: number; problem?: Problem }>();
  const id = useId();
  const problem = outcome?.problem;

  // Only once the dialog is gone, because nothing outside it can have the focus.
  useEffect(() => {
    const field = outcome?.problem && FIELD[outcome.problem];
    if (field) form.current?.querySelector<HTMLInputElement>(`[name=${field}]`)?.focus();
  }, [outcome]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy) return;
    const at = (outcome?.at ?? 0) + 1;
    setOutcome(undefined);
    let found: Problem | undefined;
    if (!isLongEnough(typed.next)) found = "too-short";
    else if (typed.next !== typed.repeated) found = "different";
    else {
      setBusy(true);
      found = await changePassphrase(typed.current, typed.next).then(
        () => undefined,
        profileRefusal,
      );
      setBusy(false);
    }
    setOutcome({ at, problem: found });
    if (!found || found === "restart") setTyped(EMPTY);
  }

  const input = (name: Field, label: string, description?: string) => (
    <>
      <label htmlFor={`${id}-${name}`}>{label}</label>
      <input
        id={`${id}-${name}`}
        name={name}
        type={shown ? "text" : "password"}
        autoComplete="off"
        spellCheck={false}
        aria-invalid={problem !== undefined && FIELD[problem] === name}
        aria-describedby={description}
        className="rounded-md border border-control bg-background px-3 py-1.5"
        value={typed[name]}
        onChange={(event) => setTyped({ ...typed, [name]: event.target.value })}
      />
    </>
  );

  return (
    <section className="grid gap-2 border-border border-b py-3">
      <h2 className="font-medium">{t("passphrase.title")}</h2>
      <p className="text-muted text-sm">{t("passphrase.meaning")}</p>
      <form ref={form} className="grid gap-2" onSubmit={submit}>
        {input("current", t("passphrase.current"))}
        {input("next", t("passphrase.next"), `${id}-hint`)}
        <p id={`${id}-hint`} className="text-muted text-sm">
          {t("profile.hint", { count: MIN_PASSPHRASE })}
        </p>
        {input("repeated", t("passphrase.repeat"))}
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={shown}
            onChange={(event) => setShown(event.target.checked)}
          />
          {t("profile.show")}
        </label>
        <button
          type="submit"
          aria-disabled={busy}
          className="justify-self-start rounded-md border border-control px-3 py-1.5 hover:bg-surface"
        >
          {t("passphrase.submit")}
        </button>
      </form>
      {busy && <Busy />}
      <p role="status">{outcome && !problem && t("passphrase.done")}</p>
      {problem && (
        <p key={outcome?.at} role="alert">
          {t(`passphrase.problems.${problem}`, { count: MIN_PASSPHRASE })}
        </p>
      )}
    </section>
  );
}
