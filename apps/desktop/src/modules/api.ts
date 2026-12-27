import { invoke } from "@tauri-apps/api/core";

/** A capability, and the host it is for if it is about one. */
export type Permission = [capability: string, host: string | null];

export interface Module {
  id: string;
  /** Language code to display name. Empty until the module is installed. */
  names: Record<string, string>;
  /** From the catalog, unlike the names, which the module chose. */
  publisher: string | null;
  status: "not-installed" | "ready" | "disabled" | "damaged" | "revoked" | "missing-dependency";
  /** Whether the user lets it run. It may still be damaged, for example. */
  enabled: boolean;
  /** Whether the user does not want to see it. It works all the same. */
  hidden: boolean;
  version: string | null;
  /** Whether the user still has to keep or undo an update. */
  undoable: boolean;
  /** The version that can be installed now, and what it asks for that the installed one did not. */
  offer: { version: string; size: number; permissions: Permission[] } | null;
  /** Whether it may use the network. Null if it does not ask for it or cannot run. */
  network: boolean | null;
  /** Bytes it has stored, with the copies made before updates. Null if there is nothing. */
  data: number | null;
}

/** One finished request. Path, headers and content are never recorded. */
export interface NetworkRecord {
  host: string;
  method: string;
  /** Milliseconds since 1970. */
  started: number;
  /** Bytes. */
  sent: number;
  received: number;
  /** The status of the answer, or why there was none. */
  outcome: { Ok: number } | { Err: string };
}

export interface NetworkAccess {
  hosts: string[];
  allowed: boolean;
  /** Whether this is still so after a restart. */
  saved: boolean;
  /** Whether it is not allowed only because the user's choices could not be read. */
  lost: boolean;
  /** The newest last. */
  records: NetworkRecord[];
}

export interface Overview {
  /** Whether modules can be installed and removed at all. */
  store: boolean;
  /** When the module list was made, and whether it is too old to install from. */
  catalog: { generated: string; expired: boolean } | null;
  modules: Module[];
}

/** Why a change was refused. */
export type Refusal =
  "open" | "required" | "rejected" | "stuck" | "unreachable" | "cancelled" | "failed";

/** A package that is being loaded. */
export interface Progress {
  id: string;
  /** Bytes, including those of earlier attempts. */
  received: number;
  total: number;
}

export const listModules = () => invoke<Overview>("list_modules");
export const openModule = (id: string) =>
  invoke<{ instance: number; url: string }>("open_module", { id });
export const closeModule = (instance: number) => invoke<void>("close_module", { instance });
/** Passes on a module's message unread. Rejects if the module must be closed. */
export const callModuleApi = (instance: number, message: string, acted: boolean) =>
  invoke<string>("call_module_api", { instance, message, acted });
export const networkAccess = (id: string) => invoke<NetworkAccess | null>("network_access", { id });
/** Rejects if the choice could not be saved. */
export const allowNetwork = (id: string, allowed: boolean) =>
  invoke<void>("allow_network", { id, allowed });
export const checkUpdates = () => invoke<void>("check_updates");
export const downloadProgress = () => invoke<Progress | null>("download_progress");
/** What was loaded stays for the next attempt. */
export const cancelDownload = () => invoke<void>("cancel_download");
export const installModule = (id: string, version: string) =>
  invoke<void>("install_module", { id, version });
export const keepUpdate = (id: string) => invoke<void>("keep_update", { id });
export const undoUpdate = (id: string) => invoke<void>("undo_update", { id });
export const uninstallModule = (id: string) => invoke<void>("uninstall_module", { id });
/** Its package and its data stay. */
export const enableModule = (id: string, enabled: boolean) =>
  invoke<void>("enable_module", { id, enabled });
/** Only whether it is seen. It works all the same. */
export const showModule = (id: string, shown: boolean) =>
  invoke<void>("show_module", { id, shown });

/** For good. Only for a module that is not installed, and only after the user has confirmed it. */
export const deleteModuleData = (id: string) => invoke<void>("delete_module_data", { id });

export function refusal(error: unknown): Refusal {
  const known: unknown[] = ["open", "required", "rejected", "stuck", "unreachable", "cancelled"];
  return known.includes(error) ? (error as Refusal) : "failed";
}

export function moduleName(module: Module, language: string): string {
  return module.names[language] ?? module.names.en ?? module.id;
}
