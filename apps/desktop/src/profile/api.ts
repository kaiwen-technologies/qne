import { invoke } from "@tauri-apps/api/core";

/** `unusable` could not be opened, and nobody knows what is in it. */
export type ProfileStatus = "none" | "locked" | "unusable" | "open";
export type ProfileRefusal = "too-short" | "wrong" | "restart" | "failed";

/** The host checks it as well. */
export const MIN_PASSPHRASE = 12;
export const isLongEnough = (passphrase: string) => [...passphrase].length >= MIN_PASSPHRASE;

export function profileStatus(): Promise<ProfileStatus> {
  return invoke<ProfileStatus>("profile_status").catch((error) => {
    console.error("the profile could not be read", error);
    return "unusable";
  });
}

export const createProfile = (passphrase: string) => invoke<void>("create_profile", { passphrase });
export const recoverProfile = (passphrase: string) =>
  invoke<void>("recover_profile", { passphrase });

export const changePassphrase = (current: string, next: string) =>
  invoke<void>("change_passphrase", { current, new: next });

export function profileRefusal(error: unknown): ProfileRefusal {
  const known = ["too-short", "wrong", "restart"];
  return known.includes(error as string) ? (error as ProfileRefusal) : "failed";
}

export type BackupProblem =
  | "closed"
  | "open"
  | "no-backup"
  | "wrong"
  | "newer"
  | "module"
  | "unsettled"
  | "full"
  | "restart"
  | "failed";

/** The host asks for a folder with this title. Returns where the backup is, or null if none. */
export const backUp = (title: string) => invoke<string | null>("back_up", { title });
/** Returns the name of the backup that the user picked, or null. */
export const pickBackup = (title: string) => invoke<string | null>("pick_backup", { title });
/** Replaces all data with the picked backup, so only after the user has agreed. */
export const restoreBackup = (passphrase: string) => invoke<void>("restore_backup", { passphrase });

export function backupProblem(error: unknown): BackupProblem {
  const known = [
    "closed",
    "open",
    "no-backup",
    "wrong",
    "newer",
    "module",
    "unsettled",
    "full",
    "restart",
  ];
  return known.includes(error as string) ? (error as BackupProblem) : "failed";
}
