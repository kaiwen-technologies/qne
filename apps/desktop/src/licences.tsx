import { useState } from "react";
import { useTranslation } from "react-i18next";

type Licences = typeof import("virtual:licences").default;

/** The software of others that is in Qne, and the texts that have to come with it. */
export function LicencesSection() {
  const { t } = useTranslation();
  // Only when it is asked for, because it is longer than the rest of the interface.
  const [found, setFound] = useState<Licences | "loading" | "failed">();
  const load = () => {
    if (found && found !== "failed") return;
    setFound("loading");
    import("virtual:licences").then(
      (module) => setFound(module.default),
      () => setFound("failed"),
    );
  };
  return (
    <section className="section">
      <h2>{t("licences.title")}</h2>
      <p className="text-muted">{t("licences.meaning")}</p>
      <details onToggle={(event) => event.currentTarget.open && load()}>
        <summary className="min-h-11 cursor-pointer font-medium">{t("licences.show")}</summary>
        {found === "failed" && <p role="alert">{t("licences.failed")}</p>}
        {typeof found === "object" && (
          <ul className="border-border border-t">
            {found.packages.map((one) => (
              <li key={`${one.name} ${one.version}`} className="border-border border-b">
                <One one={one} texts={found.texts} />
              </li>
            ))}
          </ul>
        )}
      </details>
    </section>
  );
}

function One({ one, texts }: { one: Licences["packages"][number]; texts: string[] }) {
  const [open, setOpen] = useState(false);
  return (
    <details onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary className="cursor-pointer break-words py-2.5">
        {one.name} <span className="text-muted text-sm">{`${one.version}, ${one.license}`}</span>
      </summary>
      {open && (
        <div lang="en" className="mb-4 text-sm">
          {one.source && <p className="break-words text-muted">{one.source}</p>}
          {one.texts.map((number) => (
            <p key={number} className="mt-3 whitespace-pre-wrap break-words">
              {texts[number]}
            </p>
          ))}
        </div>
      )}
    </details>
  );
}
