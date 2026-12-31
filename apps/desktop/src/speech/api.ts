import { invoke } from "@tauri-apps/api/core";

export type Purpose = "command" | "dictation";

export interface Progress {
  /** The microphone is open only while it is `listening`. */
  stage: "starting" | "listening" | "finishing";
  seconds: number;
  /** The longest that it will listen, in seconds. */
  limit: number;
  /** How loud it is, from 0 to 1. */
  level: number;
  /** What was understood so far. It may still change. */
  text: string;
}

const PROBLEMS = ["noMicrophone", "denied", "interrupted", "busy"] as const;
export type SpeechProblem = (typeof PROBLEMS)[number] | "failed";

/** False if this Qne has no speech model. Then nothing can open the microphone. */
export const canListen = () => invoke<boolean>("can_listen");
/** Opens the microphone and resolves with the text once it is closed. */
export const listen = (purpose: Purpose, language: string) =>
  invoke<string>("listen", { purpose, language });
/** The host closes the microphone when nobody asks this any more. */
export const listening = () => invoke<Progress | null>("listening");
export const stopListening = () => invoke<void>("stop_listening");
/** Closes the microphone and forgets what was said. */
export const cancelListening = () => invoke<void>("cancel_listening");

export function speechProblem(error: unknown): SpeechProblem {
  return PROBLEMS.find((known) => known === error) ?? "failed";
}
