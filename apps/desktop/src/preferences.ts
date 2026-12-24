import { invoke } from "@tauri-apps/api/core";
import type { Language } from "./i18n";
import type { Theme } from "./theme/theme";

export interface Preferences {
  theme: Theme;
  /** `null` follows Windows. */
  language: Language | null;
}

export const DEFAULTS: Preferences = { theme: "system", language: null };

/** Falls back to the defaults, because the app must start even when the file is unreadable. */
export function loadPreferences(): Promise<Preferences> {
  return invoke<Preferences>("load_preferences").catch((error) => {
    console.error("preferences could not be loaded", error);
    return DEFAULTS;
  });
}

/** Sends only what changed, so a setting that could not be loaded is not overwritten. */
export function changePreferences(change: Partial<Preferences>): Promise<void> {
  return invoke("change_preferences", { change });
}
