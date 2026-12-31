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

const PROBLEMS = ["noModel", "noMicrophone", "denied", "interrupted", "busy"] as const;
export type SpeechProblem = (typeof PROBLEMS)[number] | "failed";

/** The model that turns speech into text. Qne does not come with it. */
export interface SpeechModel {
  name: string;
  author: string;
  license: string;
  /** Where it is loaded from. */
  host: string;
  /** Bytes. */
  size: number;
  /** Without it nothing can open the microphone. */
  installed: boolean;
  /** Whether an attempt that ended early left something on the disk. */
  partial: boolean;
  /** Bytes that are here, while it is being loaded. */
  received: number | null;
}

export const speechModel = () => invoke<SpeechModel>("speech_model");
export const loadSpeechModel = () => invoke<void>("load_speech_model");
/** What was loaded stays for the next attempt. */
export const cancelSpeechModel = () => invoke<void>("cancel_speech_model");
export const removeSpeechModel = () => invoke<void>("remove_speech_model");
/** Opens the microphone and resolves with the text once it is closed. */
export const listen = (purpose: Purpose, language: string) =>
  invoke<string>("listen", { purpose, language });
/** The host closes the microphone when nobody asks this any more. */
export const listening = () => invoke<Progress | null>("listening");
export const stopListening = () => invoke<void>("stop_listening");
/** Closes the microphone and forgets what was said. */
export const cancelListening = () => invoke<void>("cancel_listening");

/** A word that the user taught Qne. */
export interface Word {
  heard: string;
  written: string;
}

export const listWords = () => invoke<Word[]>("list_words");
/** Rejects with "full" or "invalid" if it cannot be taught. */
export const teachWord = (word: Word) => invoke<void>("teach_word", { ...word });
export const forgetWord = (heard: string) => invoke<void>("forget_word", { heard });
/** What was heard, with the user's words and the signs. */
export const writeDown = (
  heard: string,
  how: { punctuation: boolean; turkish: boolean; begins: boolean },
) => invoke<string>("write_down", { heard, ...how });

export function speechProblem(error: unknown): SpeechProblem {
  return PROBLEMS.find((known) => known === error) ?? "failed";
}
