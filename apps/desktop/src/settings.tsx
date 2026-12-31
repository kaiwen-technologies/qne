import { invoke } from "@tauri-apps/api/core";
import { ArrowLeft } from "lucide-react";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { BackgroundSection } from "./background";
import { LANGUAGES, type Language } from "./i18n";
import { LicencesSection } from "./licences";
import type { Preferences } from "./preferences";
import { MakeBackup, RestoreBackup } from "./profile/backup";
import { ChangePassphrase } from "./profile/change-passphrase";
import { SpeechModelSection } from "./speech/speech-model-section";
import type { SpeechModelState } from "./speech/use-speech-model";
import { THEMES, type Theme } from "./theme/theme";
import { QneUpdate } from "./update/qne-update";
import type { QneUpdateState } from "./update/use-qne-update";

interface Props {
  theme: Theme;
  updates: Preferences["updates"];
  closing: Preferences["closing"];
  update: QneUpdateState;
  speech: SpeechModelState;
  onChange: (changed: Partial<Preferences>) => void;
  onClose: () => void;
}

export function Settings({ theme, updates, closing, update, speech, onChange, onClose }: Props) {
  const { t } = useTranslation();
  const heading = useRef<HTMLHeadingElement>(null);
  const [version, setVersion] = useState<string | null>();

  // Moving focus tells keyboard and screen reader users that the page changed.
  useEffect(() => heading.current?.focus(), []);
  useEffect(() => {
    invoke<{ version: string }>("app_info").then(
      (info) => setVersion(info.version),
      () => setVersion(null),
    );
  }, []);

  return (
    <main className="page">
      <button
        type="button"
        className="button-quiet -ml-3 mb-4 justify-self-start"
        onClick={onClose}
      >
        <ArrowLeft aria-hidden="true" size={18} />
        {t("settings.back")}
      </button>
      <h1 ref={heading} tabIndex={-1} className="page-title mb-6">
        {t("settings.title")}
      </h1>
      <div className="mb-8">
        <Appearance theme={theme} onChange={onChange} />
      </div>
      <BackgroundSection closing={closing} onChange={onChange} />
      <ChangePassphrase />
      <MakeBackup />
      <RestoreBackup replaces onDone={onClose} />
      <SpeechModelSection speech={speech} />
      <QneUpdate update={update} updates={updates} onChange={onChange} />
      <LicencesSection />
      {version !== undefined && (
        <p className="flex justify-between border-border border-t py-4">
          <span>{t("settings.version")}</span>
          <span className="text-muted">{version ?? t("settings.versionUnavailable")}</span>
        </p>
      )}
    </main>
  );
}

/** Also asked when Qne starts for the first time. */
export function Appearance({ theme, onChange }: Pick<Props, "theme" | "onChange">) {
  const { t, i18n } = useTranslation();
  return (
    <>
      <Select
        label={t("settings.theme")}
        value={theme}
        onChange={(value) => onChange({ theme: value as Theme })}
      >
        {THEMES.map((name) => (
          <option key={name} value={name}>
            {t(`settings.themes.${name}`)}
          </option>
        ))}
      </Select>
      <Select
        label={t("settings.language")}
        value={i18n.resolvedLanguage ?? "en"}
        onChange={(value) => onChange({ language: value as Language })}
      >
        {Object.entries(LANGUAGES).map(([code, name]) => (
          <option key={code} value={code} lang={code}>
            {name}
          </option>
        ))}
      </Select>
    </>
  );
}

interface SelectProps {
  label: string;
  value: string;
  onChange: (value: string) => void;
  children: ReactNode;
}

function Select({ label, value, onChange, children }: SelectProps) {
  const id = useId();
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 border-border border-t py-3">
      <label htmlFor={id}>{label}</label>
      <select
        id={id}
        className="field select"
        value={value}
        onChange={(event) => onChange(event.target.value)}
      >
        {children}
      </select>
    </div>
  );
}
