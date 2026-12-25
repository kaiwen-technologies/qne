import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  allowNetwork,
  type Module,
  moduleName,
  type NetworkAccess,
  type NetworkRecord,
  networkAccess,
} from "./api";

/** Where a module may connect, whether the user lets it, and what it did. */
export function NetworkPage({ module, onClose }: { module: Module; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const [access, setAccess] = useState<NetworkAccess | "failed">();
  const [refused, setRefused] = useState(false);
  const [busy, setBusy] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);

  const load = useCallback(
    () =>
      networkAccess(module.id).then(
        (found) => setAccess(found ?? "failed"),
        () => setAccess("failed"),
      ),
    [module.id],
  );
  useEffect(() => heading.current?.focus(), []);
  useEffect(() => {
    load();
  }, [load]);

  /** Shows what the host says afterwards, not what was clicked. */
  async function change(allowed: boolean) {
    if (busy) return;
    setBusy(true);
    setRefused(false); // So that a repeated failure is announced again.
    const saved = await allowNetwork(module.id, allowed).then(
      () => true,
      () => false,
    );
    await load(); // Also says if taking it away was not saved.
    setRefused(allowed && !saved);
    setBusy(false);
  }

  return (
    <main className="mx-auto grid max-w-3xl gap-4 p-6">
      <button
        type="button"
        className="justify-self-start rounded-md px-3 py-1.5 hover:bg-surface"
        onClick={onClose}
      >
        {t("network.back")}
      </button>
      <h1 ref={heading} tabIndex={-1} className="font-semibold text-xl outline-none">
        {t("network.title", { name: moduleName(module, i18n.language) })}
      </h1>
      {/* The module chose its name, but not this. */}
      <p className="text-muted text-sm">{module.id}</p>
      {access === "failed" && <p role="alert">{t("network.loadFailed")}</p>}
      {access && access !== "failed" && (
        <>
          <label className="flex items-center gap-3">
            <input
              type="checkbox"
              checked={access.allowed}
              // Not `disabled`, which would take the focus away.
              aria-disabled={busy}
              onChange={(event) => change(event.target.checked)}
            />
            {t("network.allow")}
          </label>
          {access.lost && <p>{t("network.lost")}</p>}
          {!access.saved && <p role="alert">{t("network.unsaved")}</p>}
          {refused && <p role="alert">{t("network.refused")}</p>}
          <section className="grid gap-2">
            <h2 className="font-medium">{t("network.hosts")}</h2>
            <ul className="list-disc pl-6">
              {access.hosts.map((host) => (
                <li key={host}>{host}</li>
              ))}
            </ul>
            <p className="text-muted text-sm">{t("network.meaning")}</p>
          </section>
          <section className="grid gap-2">
            <h2 className="font-medium">{t("network.history")}</h2>
            <p className="text-muted text-sm">{t("network.historyLimits")}</p>
            {access.records.length === 0 ? (
              <p>{t("network.historyEmpty")}</p>
            ) : (
              <History records={access.records} />
            )}
          </section>
        </>
      )}
    </main>
  );
}

function History({ records }: { records: NetworkRecord[] }) {
  const { t, i18n } = useTranslation();
  const time = new Intl.DateTimeFormat(i18n.language, { timeStyle: "medium", dateStyle: "short" });
  const number = new Intl.NumberFormat(i18n.language);
  const columns = ["time", "host", "method", "sent", "received", "result"] as const;
  return (
    <table className="w-full text-left text-sm">
      <thead>
        <tr>
          {columns.map((column) => (
            <th key={column} scope="col" className="border-border border-b py-1 pr-3 font-medium">
              {t(`network.columns.${column}`)}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {records
          .map((record, index) => {
            const { outcome } = record;
            const cells = [
              time.format(record.started),
              record.host,
              record.method,
              number.format(record.sent),
              number.format(record.received),
              "Ok" in outcome
                ? t("network.answered", { status: outcome.Ok })
                : t(`network.outcomes.${outcome.Err}`, outcome.Err),
            ];
            return (
              // biome-ignore lint/suspicious/noArrayIndexKey: records have no other identity
              <tr key={index}>
                {cells.map((cell, column) => (
                  <td key={columns[column]} className="border-border border-b py-1 pr-3">
                    {cell}
                  </td>
                ))}
              </tr>
            );
          })
          .reverse()}
      </tbody>
    </table>
  );
}
