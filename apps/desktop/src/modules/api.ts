import { invoke } from "@tauri-apps/api/core";

export interface Module {
  id: string;
  version: string;
  /** Language code to display name. */
  names: Record<string, string>;
}

export const listModules = () => invoke<Module[]>("list_modules");
export const openModule = (id: string) =>
  invoke<{ instance: number; url: string }>("open_module", { id });
export const closeModule = (instance: number) => invoke<void>("close_module", { instance });

export function moduleName(module: Module, language: string): string {
  return module.names[language] ?? module.names.en ?? module.id;
}
