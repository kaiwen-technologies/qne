import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  checkUpdates,
  installModule,
  keepUpdate,
  listModules,
  type Module,
  moduleName,
  type Overview,
  type Refusal,
  refusal,
  undoUpdate,
  uninstallModule,
} from "./api";

const BUTTON =
  "rounded-md border border-control px-3 py-1.5 hover:bg-surface disabled:opacity-50 disabled:hover:bg-transparent";

/** The installed modules, and what can be installed. */
export function Library({
  onOpen,
  onNetwork,
}: {
  onOpen: (module: Module) => void;
  onNetwork: (module: Module) => void;
}) {
  const { t, i18n } = useTranslation();
  const [overview, setOverview] = useState<Overview | "failed">();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ problem?: Refusal; text: string }>();
  const heading = useRef<HTMLHeadingElement>(null);

  const load = useCallback(() => listModules().then(setOverview, () => setOverview("failed")), []);
  useEffect(() => {
    load();
  }, [load]);

  /** One change at a time. The list always comes from the host afterwards. */
  async function change(action: () => Promise<void>, done: string) {
    setBusy(true);
    setMessage(undefined);
    const problem = await action().then(() => undefined, refusal);
    await load();
    setMessage({ problem, text: problem ? t(`library.problems.${problem}`) : done });
    setBusy(false);
    // The button that was pressed may be gone.
    heading.current?.focus();
  }

  if (!overview) return <main />;
  if (overview === "failed") {
    return (
      <main className="grid flex-1 place-content-center p-6 text-center">
        <p role="alert">{t("home.listFailed")}</p>
      </main>
    );
  }
  const { store, modules } = overview;
  const name = (module: Module) => moduleName(module, i18n.language);
  const installed = modules.filter((module) => module.status !== "not-installed");
  const available = modules.filter((module) => module.status === "not-installed");
  const installOffer = (module: Module, done: string) => {
    const version = module.offer?.version;
    if (version) change(() => installModule(module.id, version), done);
  };

  return (
    <main className="flex flex-1 flex-col gap-6 p-6" aria-busy={busy}>
      <div className="flex items-center justify-between gap-4">
        <h2 ref={heading} tabIndex={-1} className="font-medium outline-none">
          {t("library.installed")}
        </h2>
        {store && (
          <button
            type="button"
            className={BUTTON}
            disabled={busy}
            onClick={() => change(checkUpdates, t("library.checked"))}
          >
            {t("library.check")}
          </button>
        )}
      </div>
      {/* Always there, because a region that appears together with its text may not be read out. */}
      <p role="status">{message && !message.problem && message.text}</p>
      {message?.problem && <p role="alert">{message.text}</p>}
      {installed.length === 0 && (
        <div className="grid flex-1 place-content-center gap-1 text-center">
          <h3 className="font-medium">{t("home.emptyTitle")}</h3>
          <p className="text-muted">{t("home.emptyBody")}</p>
        </div>
      )}
      <ul className="grid gap-3">
        {installed.map((module) => (
          <li
            key={module.id}
            className="flex flex-wrap items-center gap-3 rounded-md border border-border p-3"
          >
            <button
              type="button"
              className="min-w-40 flex-1 truncate rounded-md px-3 py-1.5 text-left hover:bg-surface disabled:opacity-50"
              disabled={busy || module.status !== "ready"}
              onClick={() => onOpen(module)}
            >
              {name(module)}
            </button>
            <Origin module={module} />
            {module.version && <span className="text-muted text-sm">{module.version}</span>}
            {module.status !== "ready" && <span>{t(`library.status.${module.status}`)}</span>}
            {module.network !== null && (
              <button
                type="button"
                className={BUTTON}
                disabled={busy}
                aria-label={t(`library.network.${module.network ? "on" : "off"}Label`, {
                  name: name(module),
                })}
                onClick={() => onNetwork(module)}
              >
                {t(`library.network.${module.network ? "on" : "off"}`)}
              </button>
            )}
            {module.offer && (
              <>
                <Permissions module={module} id={`permissions-${module.id}`} />
                <button
                  type="button"
                  className={BUTTON}
                  disabled={busy}
                  aria-describedby={`permissions-${module.id}`}
                  aria-label={t("library.updateLabel", {
                    name: name(module),
                    version: module.offer.version,
                  })}
                  onClick={() => installOffer(module, t("library.updated", { name: name(module) }))}
                >
                  {t("library.update", { version: module.offer.version })}
                </button>
              </>
            )}
            {module.undoable && (
              <>
                {module.status === "ready" && (
                  <>
                    <span>{t("library.pending")}</span>
                    <button
                      type="button"
                      className={BUTTON}
                      disabled={busy}
                      aria-label={t("library.keepLabel", { name: name(module) })}
                      onClick={() =>
                        change(
                          () => keepUpdate(module.id),
                          t("library.kept", { name: name(module) }),
                        )
                      }
                    >
                      {t("library.keep")}
                    </button>
                  </>
                )}
                <button
                  type="button"
                  className={BUTTON}
                  disabled={busy}
                  aria-label={t("library.undoLabel", { name: name(module) })}
                  onClick={() =>
                    change(() => undoUpdate(module.id), t("library.undone", { name: name(module) }))
                  }
                >
                  {t("library.undo")}
                </button>
              </>
            )}
            {store && (
              <button
                type="button"
                className={BUTTON}
                disabled={busy}
                aria-label={t("library.uninstallLabel", { name: name(module) })}
                onClick={() =>
                  change(
                    () => uninstallModule(module.id),
                    t("library.uninstalled", { name: name(module) }),
                  )
                }
              >
                {t("library.uninstall")}
              </button>
            )}
          </li>
        ))}
      </ul>
      {available.length > 0 && (
        <section className="grid gap-3">
          <h2 className="font-medium">{t("library.available")}</h2>
          <ul className="grid gap-3">
            {available.map((module) => (
              <li
                key={module.id}
                className="flex flex-wrap items-center gap-3 rounded-md border border-border p-3"
              >
                <span className="min-w-40 flex-1 truncate px-3">{name(module)}</span>
                <Origin module={module} />
                <span className="text-muted text-sm">{module.offer?.version}</span>
                <Permissions module={module} id={`permissions-${module.id}`} />
                <button
                  type="button"
                  className={BUTTON}
                  disabled={busy}
                  aria-describedby={`permissions-${module.id}`}
                  aria-label={t("library.installLabel", { name: name(module) })}
                  onClick={() => installOffer(module, t("library.added", { name: name(module) }))}
                >
                  {t("library.install")}
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </main>
  );
}

/** Who the module is from. A module can call itself anything, but not this. */
function Origin({ module }: { module: Module }) {
  const origin = module.publisher ? `${module.id} · ${module.publisher}` : module.id;
  return <span className="text-muted text-sm">{origin}</span>;
}

/** What the offered version asks for, shown before it is installed. */
function Permissions({ module, id }: { module: Module; id: string }) {
  const { t } = useTranslation();
  const permissions = module.offer?.permissions ?? [];
  if (permissions.length === 0) return null;
  const list = permissions.map(([capability, host]) => {
    const what = t(`library.capabilities.${capability.replace(".", "-")}`, capability);
    return host ? `${what} (${host})` : what;
  });
  const label = module.version ? "library.alsoAsksFor" : "library.asksFor";
  return (
    <span id={id} className="text-sm">
      {t(label, { list: list.join(", ") })}
    </span>
  );
}
