import { invoke } from "@tauri-apps/api/core";
import type { Language } from "./i18n";
import type { Theme } from "./theme/theme";

export interface Preferences {
  theme: Theme;
  /** `null` follows Windows. */
  language: Language | null;
  /** When Qne looks for a new version of itself. */
  updates: "automatic" | "manual";
  /** Whether "comma" becomes a sign in dictation, and sentences begin with a capital. */
  punctuation: "spoken" | "off";
  /** What happens when the window is closed. */
  closing: "ends" | "stays";
}

export const DEFAULTS: Preferences = {
  theme: "system",
  language: null,
  updates: "automatic",
  punctuation: "spoken",
  closing: "ends",
};

/** Falls back to the defaults, because the app must start even when the file is unreadable. */
export function loadPreferences(): Promise<Preferences> {
  return invoke<Preferences>("load_preferences").catch((error) => {
    console.error("preferences could not be loaded", error);
    // The host does not look for updates either, because the choice may have been "no".
    return { ...DEFAULTS, updates: "manual" };
  });
}

/** Sends only what changed, so a setting that could not be loaded is not overwritten. */
export function changePreferences(change: Partial<Preferences>): Promise<void> {
  return invoke("change_preferences", { change });
}
