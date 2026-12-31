import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Mark } from "../mark";
import {
  cancelDownload,
  checkUpdates,
  deleteModuleData,
  enableModule,
  installModule,
  keepUpdate,
  type Module,
  moduleName,
  showModule,
  undoUpdate,
  uninstallModule,
} from "./api";
import type { LibraryState } from "./use-library";

const BUTTON = "button";

/** The installed modules, and what can be installed. */
export function Library({
  library,
  onOpen,
  onNetwork,
}: {
  library: LibraryState;
  onOpen: (module: Module) => void;
  onNetwork: (module: Module) => void;
}) {
  const { t, i18n } = useTranslation();
  const { overview, busy: running, message, load, forget, change } = library;
  const busy = running !== undefined;
  // Gone together with the end of the download, so that the focus on Stop counts as lost.
  const progress = running === "loading" ? library.progress : null;
  const heading = useRef<HTMLHeadingElement>(null);
  const [deleting, setDeleting] = useState<Module>();

  useEffect(() => {
    load();
    return forget;
  }, [load, forget]);

  // The button that was pressed may be gone. Whoever has moved on meanwhile stays there.
  const wasBusy = useRef(false);
  useEffect(() => {
    const lost = !document.activeElement || document.activeElement === document.body;
    if (wasBusy.current && !busy && lost) heading.current?.focus();
    wasBusy.current = busy;
  }, [busy]);

  if (!overview) return <main />;
  if (overview === "failed") {
    return (
      <main className="grid flex-1 place-content-center p-6 text-center">
        <p role="alert">{t("home.listFailed")}</p>
      </main>
    );
  }
  const { store, catalog, modules } = overview;
  const size = (bytes: number) => formatSize(bytes, i18n.language);
  // That the user stopped it is no problem.
  const failed = message?.problem && message.problem !== "cancelled";
  const name = (module: Module) => moduleName(module, i18n.language);
  const installed = modules.filter((module) => module.status !== "not-installed");
  const hidden = installed.filter((module) => module.hidden);
  const absent = modules.filter((module) => module.status === "not-installed");
  const available = absent.filter((module) => module.offer);
  const withData = absent.filter((module) => module.data !== null);
  const installOffer = (module: Module, done: string) => {
    const version = module.offer?.version;
    if (version) change(() => installModule(module.id, version), done, true);
  };
  const row = (module: Module) => (
    <li key={module.id} className="grid gap-2 border-border border-t py-4">
      <div className="flex flex-wrap items-center gap-3">
        <button
          type="button"
          className="button-quiet -ml-3 min-w-40 flex-1 justify-start gap-4 text-left text-lg"
          // Modules can be used while a package loads.
          disabled={running === "changing" || module.status !== "ready"}
          onClick={() => onOpen(module)}
        >
          <Marker name={name(module)} />
          <span className="truncate">{name(module)}</span>
        </button>
        {module.offer && (
          <button
            type="button"
            className={BUTTON}
            disabled={busy}
            aria-describedby={`offer-${module.id}`}
            aria-label={t("library.updateLabel", {
              name: name(module),
              version: module.offer.version,
            })}
            onClick={() => installOffer(module, t("library.updated", { name: name(module) }))}
          >
            {t("library.update", { version: module.offer.version })}
          </button>
        )}
      </div>
      <div className="flex flex-wrap gap-x-4 gap-y-1 pl-14 text-muted text-sm">
        <Origin module={module} />
        {module.version && <span>{module.version}</span>}
        {module.data !== null && <span>{t("library.stored", { size: size(module.data) })}</span>}
        {module.status !== "ready" && (
          <span className="font-medium text-foreground">
            {t(`library.status.${module.status}`)}
          </span>
        )}
        <Offer module={module} id={`offer-${module.id}`} />
      </div>
      {module.undoable && (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2 pl-14">
          {module.data !== null && <span>{t("library.pendingData")}</span>}
          {module.status === "ready" && (
            <>
              <span>{t("library.pending")}</span>
              <button
                type="button"
                className={BUTTON}
                disabled={busy}
                aria-label={t("library.keepLabel", { name: name(module) })}
                onClick={() =>
                  change(() => keepUpdate(module.id), t("library.kept", { name: name(module) }))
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
        </div>
      )}
      <div className="-ml-3 flex flex-wrap pl-14">
        {module.network !== null && (
          <button
            type="button"
            className="button-quiet"
            disabled={running === "changing"}
            aria-label={t(`library.network.${module.network ? "on" : "off"}Label`, {
              name: name(module),
            })}
            onClick={() => onNetwork(module)}
          >
            {t(`library.network.${module.network ? "on" : "off"}`)}
          </button>
        )}
        {store && module.version && (
          <>
            <button
              type="button"
              className="button-quiet"
              disabled={busy}
              aria-label={t(`library.${module.enabled ? "disable" : "enable"}Label`, {
                name: name(module),
              })}
              onClick={() =>
                change(
                  () => enableModule(module.id, !module.enabled),
                  t(`library.${module.enabled ? "disabled" : "enabled"}`, { name: name(module) }),
                )
              }
            >
              {t(`library.${module.enabled ? "disable" : "enable"}`)}
            </button>
            <button
              type="button"
              className="button-quiet"
              disabled={busy}
              aria-label={t(`library.${module.hidden ? "show" : "hide"}Label`, {
                name: name(module),
              })}
              onClick={() =>
                change(
                  () => showModule(module.id, module.hidden),
                  t(`library.${module.hidden ? "shown" : "hidden"}`, { name: name(module) }),
                )
              }
            >
              {t(`library.${module.hidden ? "show" : "hide"}`)}
            </button>
          </>
        )}
        {store && (
          <button
            type="button"
            className="button-quiet"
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
      </div>
    </li>
  );

  return (
    <main className="page flex flex-1 flex-col gap-6" aria-busy={busy}>
      <div className="flex flex-wrap items-center justify-between gap-4 empty:hidden">
        <h2
          ref={heading}
          tabIndex={-1}
          // The page says the same in large letters then.
          className={installed.length ? "page-title" : "sr-only"}
        >
          {t("library.installed")}
        </h2>
        {store && (
          <button
            type="button"
            className={BUTTON}
            disabled={busy}
            onClick={() => change(checkUpdates, t("library.checked"), true)}
          >
            {t("library.check")}
          </button>
        )}
      </div>
      {/* Always there, because a region that appears together with its text may not be read out. */}
      <p role="status">{message && !failed && message.text}</p>
      {message && failed && <p role="alert">{message.text}</p>}
      {store && (
        <p className="text-muted text-sm">
          {catalog
            ? t(catalog.expired ? "library.listExpired" : "library.listFrom", {
                date: new Intl.DateTimeFormat(i18n.language, { dateStyle: "medium" }).format(
                  new Date(catalog.generated),
                ),
              })
            : t("library.noList")}
        </p>
      )}
      {progress && progress.received < progress.total && (
        <div className="flex flex-wrap items-center gap-3">
          <label className="flex flex-1 items-center gap-3">
            {t("library.loading", {
              id: progress.id,
              received: size(progress.received),
              total: size(progress.total),
            })}
            <progress className="flex-1" value={progress.received} max={progress.total} />
          </label>
          <button type="button" className={BUTTON} onClick={() => cancelDownload().catch(() => {})}>
            {t("library.stop")}
          </button>
        </div>
      )}
      {progress && progress.received >= progress.total && (
        <p>{t("library.installing", { id: progress.id })}</p>
      )}
      {installed.length === 0 && (
        <div className="grid flex-1 items-center gap-10 py-8 md:grid-cols-2">
          <div className="grid gap-3">
            <h3 className="page-title">{t("home.emptyTitle")}</h3>
            <p className="text-lg text-muted">{t("home.emptyBody")}</p>
          </div>
          <Mark className="mx-auto h-72 max-h-[40vh]" />
        </div>
      )}
      <ul className="grid">{installed.filter((module) => !module.hidden).map(row)}</ul>
      {hidden.length > 0 && (
        <details>
          <summary className="cursor-pointer font-medium">
            {t("library.hiddenModules", { count: hidden.length })}
          </summary>
          <ul className="mt-3 grid">{hidden.map(row)}</ul>
        </details>
      )}
      {available.length > 0 && (
        <section className="grid gap-3">
          <h2 className="text-2xl">{t("library.available")}</h2>
          <ul className="grid">
            {available.map((module) => (
              <li
                key={module.id}
                className="flex flex-wrap items-center gap-x-4 gap-y-2 border-border border-t py-4"
              >
                <Marker name={name(module)} />
                <span className="min-w-40 flex-1 truncate font-medium text-lg">{name(module)}</span>
                <Origin module={module} />
                <span className="text-muted text-sm">{module.offer?.version}</span>
                <Offer module={module} id={`offer-${module.id}`} />
                <button
                  type="button"
                  className={BUTTON}
                  disabled={busy}
                  aria-describedby={`offer-${module.id}`}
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
      {withData.length > 0 && (
        <section className="grid gap-3">
          <h2 className="text-2xl">{t("library.leftData")}</h2>
          <p className="text-muted text-sm">{t("library.leftDataMeaning")}</p>
          <ul className="grid">
            {withData.map((module) => (
              <li
                key={module.id}
                className="flex flex-wrap items-center gap-x-4 gap-y-2 border-border border-t py-4"
              >
                <span className="min-w-40 flex-1 truncate font-medium">{module.id}</span>
                <span className="text-muted text-sm">
                  {t("library.stored", { size: size(module.data ?? 0) })}
                </span>
                <button
                  type="button"
                  className={BUTTON}
                  disabled={busy}
                  aria-label={t("library.deleteLabel", { name: module.id })}
                  onClick={() => setDeleting(module)}
                >
                  {t("library.delete")}
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
      {deleting && (
        <ConfirmDelete
          name={deleting.id}
          size={size(deleting.data ?? 0)}
          onClose={() => setDeleting(undefined)}
          onConfirm={() =>
            change(() => deleteModuleData(deleting.id), t("library.deleted", { name: deleting.id }))
          }
        />
      )}
    </main>
  );
}

/** Asks once more, because this cannot be undone. Cancel comes first, so it gets the focus. */
function ConfirmDelete({
  name,
  size,
  onConfirm,
  onClose,
}: {
  name: string;
  size: string;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => dialog.current?.showModal(), []);
  return (
    <dialog
      ref={dialog}
      aria-labelledby={`${id}-title`}
      aria-describedby={`${id}-meaning`}
      className="dialog m-auto max-w-md p-6"
      onClose={onClose}
    >
      <h2 id={`${id}-title`} className="mb-2 text-xl">
        {t("library.deleteTitle", { name })}
      </h2>
      <p id={`${id}-meaning`} className="mb-4">
        {t("library.deleteMeaning", { size })}
      </p>
      <div className="flex justify-end gap-3">
        <button type="button" className={BUTTON} onClick={() => dialog.current?.close()}>
          {t("library.deleteCancel")}
        </button>
        <button
          type="button"
          className={BUTTON}
          onClick={() => {
            dialog.current?.close();
            onConfirm();
          }}
        >
          {t("library.deleteConfirm")}
        </button>
      </div>
    </dialog>
  );
}

/** As Windows writes sizes, but never less than there is. */
export function formatSize(bytes: number, language: string) {
  const [value, unit] = bytes < 1024 * 1024 ? [bytes / 1024, "KB"] : [bytes / 1024 / 1024, "MB"];
  const format = new Intl.NumberFormat(language, {
    maximumFractionDigits: 1,
    roundingMode: "ceil",
  } as Intl.NumberFormatOptions);
  return `${format.format(value)} ${unit}`;
}

/** Told apart by the first letter. A module brings no picture that Qne would show here. */
function Marker({ name }: { name: string }) {
  const letter = [...name.trim()][0]?.toLocaleUpperCase();
  // Drawn by the style sheet, so that it is no part of the name.
  return <span aria-hidden="true" className="marker" data-letter={letter} />;
}

/** Who the module is from. A module can call itself anything, but not this. */
function Origin({ module }: { module: Module }) {
  const origin = module.publisher ? `${module.id} (${module.publisher})` : module.id;
  return <span className="text-muted text-sm">{origin}</span>;
}

/** What the offered version asks for and how large it is, shown before it is installed. */
function Offer({ module, id }: { module: Module; id: string }) {
  const { t, i18n } = useTranslation();
  if (!module.offer) return null;
  const { permissions, size } = module.offer;
  const list = permissions.map(([capability, host]) => {
    const what = t(`library.capabilities.${capability.replace(".", "-")}`, capability);
    return host ? `${what} (${host})` : what;
  });
  const label = module.version ? "library.alsoAsksFor" : "library.asksFor";
  return (
    <span id={id} className="text-sm">
      {permissions.length > 0 && <>{t(label, { list: list.join(", ") })}. </>}
      {t("library.downloadSize", { size: formatSize(size, i18n.language) })}
    </span>
  );
}
