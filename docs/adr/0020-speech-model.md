# ADR-0020: The speech model, and what runs it

Status: Accepted. Date: 2026-12-31. The owner allowed downloads of models for this work on 2026-12-31 and asked for the choice to be made. All of it can be reversed.

## Context

ADR-0019 left a slot for a model. This fills it. The specification (sections 6, 58, 64) asks for Turkish first, on the processor, with a license that allows use in a product, chosen by measuring, never part of the installer, and never loaded without the user.

## Candidates

| Model | License | Files | Decision |
|---|---|---|---|
| [zipformer-asr-turkish-v2](https://huggingface.co/oayk/zipformer-asr-turkish-v2) (the "oayk" of the specification) | Apache-2.0 | 24 MB | Chosen |
| [turkish-stt-66m-v2](https://huggingface.co/mihuai/turkish-stt-66m-v2) | its own: only below 500,000 USD of revenue a year, a registration for commercial use, and "Powered by mihu" in the product | 71 MB | Not loaded, because of the license |
| [Duyu-small](https://huggingface.co/KaanAydinli/Duyu-small) | Apache-2.0 | 56 MB | Not measured: that needs Python code from the same place, which was not run. It writes capitals and punctuation, but gives no text while somebody speaks |
| Seda v0.2, Seda Tiny | - | - | A search on Hugging Face did not find them |
| Whisper | MIT | 142 MB (base) to 1 GB (turbo) | Not measured. Large, and gives no text while somebody speaks |

## Measured

All 743 Turkish and 647 English test recordings of [FLEURS](https://huggingface.co/datasets/google/fleurs) (CC BY 4.0; people reading sentences aloud, 156 and 107 minutes), on an Intel i5-12450H with Windows 11. Words that differ from the reference, ignoring case and punctuation, with numbers in Turkish written as words:

| What ran it | Turkish, words | Turkish, letters | English, words |
|---|---|---|---|
| Qne | 9.1 % | 2.1 % | 27.0 % |
| `sherpa-onnx`, the runtime of its makers | 9.1 % | 2.1 % | EN_SHERPA |
| The same model, hearing the whole recording first | 8.2 % | 1.9 % | EN_FULL |

- One second of sound took 0.05 seconds of work on a free computer and up to 0.17 on a busy one. The model is ready after 0.06 to 0.5 seconds.
- **English is weak.** Qne says so before anything is loaded. FLEURS has many names and rare words; the makers report 10 % for audio books, which was not checked.
- Not measured: free speech, a real microphone, noise, dialects, children, and people with a speech impairment.

## Decision

1. **This model, in the version that listens in steps of 0.64 seconds,** so that the user sees the text while speaking.
2. **`rten` runs it,** a runtime written in Rust. `sherpa-onnx` would bring a large library in C++ that its build script loads from the internet already compiled. The gain would have been about a third of the time. What `rten` does not have, about 250 lines, is ours: the filter bank and the choice of the next piece of text. The filter bank is tested against the numbers of Kaldi's.
3. **The user loads it** in the settings or on the dictation page. Before that Qne says what it is, whose, under which license, how large, and from where. It comes from `huggingface.co`, which leads to its own storage.
4. **Only these files.** The address names one fixed version, and Qne holds the size and SHA-256 of each file. They are checked after loading and again every time before the model runs, on the bytes that are then used.
5. **It can be stopped, continued and removed.** It lies in the folder of Qne, outside the profile, unencrypted, because it is public. A backup does not contain it.
6. **It is read when the user begins to speak and forgotten afterwards.** So it costs no memory in between.

ADR-0019's rules for the microphone stay as they are.

## Consequences

- Qne connects to a new host, after a click. That server sees the internet address of the user.
- The text has no capitals, no punctuation, and numbers as words. The specification wants more; that is open.
- The makers trained it on speech from public online videos and wrote the text down automatically. They do not name the videos. Whether that is a risk for a product is a question for a lawyer, not answered here.
- If the makers remove that version, new users cannot load the model. Those who have it keep it.
- CI loads no model. It runs a toy of 4 KB with the same inputs and outputs, which shows that the code works, not how well anything is understood. The numbers above come from `crates/speech/examples/transcribe.rs`.

## What would reverse this

A better model of the same kind only needs other names, sizes and digests. A model of another kind needs another `Recognizer`.
