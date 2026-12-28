import { invoke } from "@tauri-apps/api/core";

export interface Notification {
  id: number;
  /** Set by the host. Everything else that is text here was written by the module. */
  module: string;
  title: string;
  body: string;
  /** Milliseconds since 1970. */
  shown: number;
  /** Whether Qne was closed, or the module disabled, when it was due. */
  missed: boolean;
  read: boolean;
}

export interface Notifications {
  unread: number;
  /** The newest first, and not all if there are very many. */
  items: Notification[];
  /** Modules whose text Windows may show. */
  texts: string[];
}

export const listNotifications = () => invoke<Notifications>("list_notifications");
/** Resolves when there are others than `seen`, or after a while. */
export const waitForNotifications = (seen: number) =>
  invoke<number>("wait_for_notifications", { seen });
/** This one and all earlier ones. */
export const readNotifications = (last: number) => invoke<void>("read_notifications", { last });
/** This one, or also all earlier ones. */
export const removeNotifications = (id: number, earlier: boolean) =>
  invoke<void>("remove_notifications", { id, earlier });
export const showNotificationText = (id: string, shown: boolean) =>
  invoke<void>("show_notification_text", { id, shown });
