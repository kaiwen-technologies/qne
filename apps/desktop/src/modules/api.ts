import { invoke } from "@tauri-apps/api/core";

export interface Permission {
  capability: string;
  hosts?: string[];
}

export interface Module {
  id: string;
  /** Language code to display name. Empty until the module is installed. */
  names: Record<string, string>;
  status: "not-installed" | "ready" | "damaged" | "revoked" | "missing-dependency";
  version: string | null;
  /** Whether the last update can still be undone. */
  undoable: boolean;
  /** False for a module from a development folder. */
  managed: boolean;
  /** The version that can be installed now. */
  offer: { version: string; permissions: Permission[] } | null;
}

/** Why a change was refused. */
export type Refusal = "open" | "required" | "rejected" | "failed";

export const listModules = () => invoke<Module[]>("list_modules");
export const openModule = (id: string) =>
  invoke<{ instance: number; url: string }>("open_module", { id });
export const closeModule = (instance: number) => invoke<void>("close_module", { instance });
export const checkUpdates = () => invoke<void>("check_updates");
export const installModule = (id: string, version: string) =>
  invoke<void>("install_module", { id, version });
export const confirmModule = (id: string) => invoke<void>("confirm_module", { id });
export const undoUpdate = (id: string) => invoke<void>("undo_update", { id });
export const uninstallModule = (id: string) => invoke<void>("uninstall_module", { id });

export function refusal(error: unknown): Refusal {
  const known: unknown[] = ["open", "required", "rejected"];
  return known.includes(error) ? (error as Refusal) : "failed";
}

export function moduleName(module: Module, language: string): string {
  return module.names[language] ?? module.names.en ?? module.id;
}
