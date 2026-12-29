import { invoke } from "@tauri-apps/api/core";

/** A newer version of Qne that may be installed. */
export interface Release {
  version: string;
  /** Bytes to load. */
  size: number;
  /** Language code to what is new, as plain text. */
  notes: Record<string, string>;
}

export interface QneUpdate {
  offer: Release | null;
  /** While the installer is being loaded, in bytes. */
  progress: { received: number; total: number } | null;
}

export type UpdateProblem = "unreachable" | "rejected" | "cancelled" | "failed";

/** Null if this Qne cannot update itself. */
export const qneUpdate = () => invoke<QneUpdate | null>("qne_update");
/** Resolves once Qne has looked for a new version again. Zero means that it never will. */
export const waitForQneUpdate = (seen: number) => invoke<number>("wait_for_qne_update", { seen });
export const checkQneUpdate = () => invoke<void>("check_qne_update");
/** Loads the installer and starts it. Qne then ends, and starts again as the new version. */
export const installQneUpdate = (version: string) =>
  invoke<void>("install_qne_update", { version });
/** What was loaded stays for the next attempt. */
export const cancelQneUpdate = () => invoke<void>("cancel_qne_update");

export function updateProblem(error: unknown): UpdateProblem {
  const known: unknown[] = ["unreachable", "rejected", "cancelled"];
  return known.includes(error) ? (error as UpdateProblem) : "failed";
}
