import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { type Module, moduleName } from "../modules/api";
import {
  type Notifications,
  readNotifications,
  removeNotifications,
  showNotificationText,
} from "./api";

interface Props {
  list: Notifications | "failed" | undefined;
  modules: Module[];
  load: () => Promise<void>;
  onOpen: (module: Module) => void;
  onClose: () => void;
}

export function NotificationsPage({ list, modules, load, onOpen, onClose }: Props) {
  const { t, i18n } = useTranslation();
  const [failed, setFailed] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const known = list && list !== "failed" ? list : undefined;
  const newest = known?.items[0];
  const unread = Boolean(known?.unread);

  useEffect(() => heading.current?.focus(), []);
  // Also those that come while the page is shown.
  useEffect(() => {
    if (newest && unread) readNotifications(newest.id).then(load, () => {});
  }, [newest, unread, load]);

  const find = (id: string) => modules.find((module) => module.id === id);
  const name = (id: string) => {
    const module = find(id);
    return module ? moduleName(module, i18n.language) : id;
  };
  const time = new Intl.DateTimeFormat(i18n.language, { timeStyle: "short", dateStyle: "medium" });

  /** Shows what the host says afterwards. */
  async function change(action: Promise<void>) {
    setFailed(false); // So that a repeated failure is announced again.
    const done = await action.then(
      () => true,
      () => false,
    );
    await load();
    setFailed(!done);
  }

  async function remove(id: number, earlier: boolean) {
    await change(removeNotifications(id, earlier));
    // The button that had the focus is gone.
    heading.current?.focus();
  }

  const about = known
    ? [...new Set([...known.texts, ...known.items.map((item) => item.module)])].sort()
    : [];
  return (
    <main className="mx-auto grid max-w-3xl gap-4 p-6">
      <button
        type="button"
        className="justify-self-start rounded-md px-3 py-1.5 hover:bg-surface"
        onClick={onClose}
      >
        {t("notifications.back")}
      </button>
      <h1 ref={heading} tabIndex={-1} className="font-semibold text-xl outline-none">
        {t("notifications.title")}
      </h1>
      {list === "failed" && <p role="alert">{t("notifications.loadFailed")}</p>}
      {failed && <p role="alert">{t("notifications.changeFailed")}</p>}
      {known && !newest && <p>{t("notifications.empty")}</p>}
      {known && newest && (
        <>
          <p className="text-muted text-sm">{t("notifications.kept")}</p>
          <button
            type="button"
            className="justify-self-start rounded-md border border-control px-3 py-1.5"
            onClick={() => remove(newest.id, true)}
          >
            {t("notifications.removeAll")}
          </button>
          <ul className="grid gap-3">
            {known.items.map((item) => {
              const module = find(item.module);
              return (
                <li key={item.id} className="grid gap-1 rounded-md border border-border p-3">
                  {/* The module chose its name, but not its id. */}
                  <p className="text-muted text-sm">
                    {name(item.module)} · {item.module} · {time.format(item.shown)}
                    {item.missed && ` · ${t("notifications.missed")}`}
                  </p>
                  <h2 className="break-words font-medium">{item.title}</h2>
                  {item.body && <p className="whitespace-pre-wrap break-words">{item.body}</p>}
                  <div className="flex gap-2">
                    {module?.status === "ready" && (
                      <button
                        type="button"
                        aria-label={t("notifications.openLabel", {
                          name: name(item.module),
                          title: item.title,
                        })}
                        className="rounded-md border border-control px-3 py-1.5"
                        onClick={() => onOpen(module)}
                      >
                        {t("notifications.open")}
                      </button>
                    )}
                    <button
                      type="button"
                      aria-label={t("notifications.removeLabel", { title: item.title })}
                      className="rounded-md px-3 py-1.5 hover:bg-surface"
                      onClick={() => remove(item.id, false)}
                    >
                      {t("notifications.remove")}
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
        </>
      )}
      {known && about.length > 0 && (
        <section className="grid gap-2">
          <h2 className="font-medium">{t("notifications.windows")}</h2>
          <p className="text-muted text-sm">{t("notifications.windowsMeaning")}</p>
          {about.map((id) => (
            <label key={id} className="flex items-center gap-3">
              <input
                type="checkbox"
                checked={known.texts.includes(id)}
                onChange={(event) => change(showNotificationText(id, event.target.checked))}
              />
              {t("notifications.showText", { name: name(id), id })}
            </label>
          ))}
        </section>
      )}
    </main>
  );
}
