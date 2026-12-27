import { invoke } from "@tauri-apps/api/core";

/** `unusable` could not be opened, and nobody knows what is in it. */
export type ProfileStatus = "none" | "locked" | "unusable" | "open";
export type ProfileRefusal = "too-short" | "wrong" | "failed";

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

export function profileRefusal(error: unknown): ProfileRefusal {
  return error === "too-short" || error === "wrong" ? error : "failed";
}
