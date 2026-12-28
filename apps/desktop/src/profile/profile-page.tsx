import { type FormEvent, type ReactNode, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  createProfile,
  isLongEnough,
  MIN_PASSPHRASE,
  type ProfileRefusal,
  type ProfileStatus,
  profileRefusal,
  recoverProfile,
} from "./api";
import { RestoreBackup } from "./backup";

interface Props {
  status: Exclude<ProfileStatus, "open">;
  /** Asked together with the passphrase when Qne starts for the first time. */
  appearance: ReactNode;
  onDone: () => void;
}

type Problem = ProfileRefusal | "different";

/** Stands before everything else until the profile is open. */
export function ProfilePage({ status, appearance, onDone }: Props) {
  const { t } = useTranslation();
  const heading = useRef<HTMLHeadingElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const [passphrase, setPassphrase] = useState("");
  const [repeated, setRepeated] = useState("");
  const [shown, setShown] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<Problem>();
  const [attempt, setAttempt] = useState(0);
  const id = useId();
  useEffect(() => heading.current?.focus(), []);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy) return;
    setProblem(undefined);
    setAttempt(attempt + 1);
    let found: Problem | undefined;
    if (status === "none" && !isLongEnough(passphrase)) found = "too-short";
    else if (status === "none" && passphrase !== repeated) found = "different";
    else {
      setBusy(true);
      const open = status === "none" ? createProfile : recoverProfile;
      found = await open(passphrase).then(() => undefined, profileRefusal);
      setBusy(false);
    }
    if (!found) return onDone();
    setProblem(found);
    field.current?.focus();
  }

  const input = (name: string, value: string, change: (value: string) => void) => ({
    id: `${id}-${name}`,
    type: shown ? "text" : "password",
    autoComplete: "off",
    spellCheck: false,
    className: "rounded-md border border-control bg-background px-3 py-1.5",
    value,
    onChange: (event: { target: { value: string } }) => change(event.target.value),
  });

  return (
    <main className="mx-auto grid max-w-xl gap-3 px-6 py-4">
      <h1 ref={heading} tabIndex={-1} className="font-semibold text-xl outline-none">
        {t(`profile.${status}.title`)}
      </h1>
      {status === "none" && <section>{appearance}</section>}
      <p id={`${id}-meaning`}>{t(`profile.${status}.meaning`)}</p>
      {status !== "unusable" && (
        <form className="grid gap-2" onSubmit={submit}>
          <label htmlFor={`${id}-passphrase`}>{t("profile.passphrase")}</label>
          <input
            ref={field}
            {...input("passphrase", passphrase, setPassphrase)}
            aria-invalid={problem === "too-short" || problem === "wrong"}
            aria-describedby={`${id}-meaning${status === "none" ? ` ${id}-hint` : ""}`}
          />
          {status === "none" && (
            <>
              <p id={`${id}-hint`} className="text-muted text-sm">
                {t("profile.hint", { count: MIN_PASSPHRASE })}
              </p>
              <label htmlFor={`${id}-repeated`}>{t("profile.repeat")}</label>
              <input
                {...input("repeated", repeated, setRepeated)}
                aria-invalid={problem === "different"}
              />
            </>
          )}
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={shown}
              onChange={(event) => setShown(event.target.checked)}
            />
            {t("profile.show")}
          </label>
          {status === "none" && <p className="font-semibold">{t("profile.warning")}</p>}
          {problem && (
            // A new element each time, so that a repeated problem is announced again.
            <p key={attempt} role="alert">
              {t(`profile.problems.${problem}`, { count: MIN_PASSPHRASE })}
            </p>
          )}
          <button
            type="submit"
            aria-disabled={busy}
            className="justify-self-start rounded-md border border-control px-3 py-1.5 hover:bg-surface"
          >
            {t(busy ? "profile.busy" : `profile.${status}.submit`)}
          </button>
        </form>
      )}
      <RestoreBackup replaces={status !== "none"} onDone={onDone} />
      {/* Whoever cannot make a profile, for example on a full disk, is not kept out of Qne. */}
      {(status !== "none" || problem === "failed") && (
        <div className="grid gap-2 border-border border-t pt-4">
          <p className="text-muted text-sm">{t("profile.withoutMeaning")}</p>
          <button
            type="button"
            className="justify-self-start rounded-md px-3 py-1.5 hover:bg-surface"
            onClick={onDone}
          >
            {t("profile.without")}
          </button>
        </div>
      )}
    </main>
  );
}
