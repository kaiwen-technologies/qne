# ADR-0019: Microphone and speech without a model

Status: Accepted. Date: 2026-12-30. The owner approved the rules under "Privacy" before the code was written; the rest is an engineering decision that can be reversed.

## Context

Qne should turn speech into text on this computer, for commands and for dictation. Which model does that is open: no model may be downloaded without the owner's approval, and none has been measured. Everything around it does not depend on that choice: the microphone, the shape of the sound, when to stop, and where the text goes.

## Options

For the microphone:

1. **The browser part of Qne.** Little code, but the sound passes through a web page, and WebView2 decides who is asked.
2. **Rust with CPAL,** which the specification names. It uses the `windows` crate that Qne already has.
3. **Rust with our own calls of WASAPI.** No new crate, but more unsafe code that no test here can run.

For 16,000 samples per second, which the candidates among the models expect: a crate (`rubato`), or our own filter of about 60 lines.

## Decision

1. **CPAL in the host, and nothing in the browser part.** It takes the sound as the microphone delivers it.
2. **Our own filter.** One fixed job, tested with tones; the crate would bring five others.
3. **The model has a slot.** `Recognizer` in `crates/speech` takes sound and gives text. Qne has none. As long as that is so, no button is shown, and the host refuses to listen before it touches the microphone.
4. **A command ends by itself** after a second and a half of silence, or if nobody speaks for eight seconds. How loud a voice must be follows the noise around it. This is a simple rule and not a model. It was tested with made-up sound, not with people.
5. **The text of a command goes into the command palette** as if it had been typed. Nothing runs until the user picks it (ADR-0016). Dictation goes into a text field of its own page, from where the user copies it.

## Privacy

- The microphone is open only after the user pressed a button for it, and at most 30 seconds for a command and 5 minutes for a dictation.
- As long as it is open, Qne shows it, with a way to stop. The host closes the microphone if the interface has not asked for news for five seconds, or if the window is minimized or hidden. What was said is kept then, and forgotten if the interface was loaded again. If another window covers only a part of Qne, it stays open; Windows shows its own sign for the microphone. It is closed before the last words are worked on.
- Sound is held in memory only, about five seconds at most outside the model. The microphone and the model have a thread each, so a model that hangs cannot keep it open. It is not written to disk, sent or logged. Neither is the text, unless the user does something with it.
- Modules cannot reach the microphone, the sound or the text. The commands belong to the main window, and the browser part refuses modules the microphone.
- If the sound comes faster than it can be worked on, listening ends with an error. Leaving parts out would give wrong text. The exception are gaps of a few milliseconds that Windows itself reports.

## Consequences

- Speech does nothing for users yet. Tests put a stand-in into the slot; what they show says nothing about how well anything is understood.
- That a real microphone works has to be tried by a person. Automated tests never open one.
- Dictating into other programs is not part of this. It needs a decision of its own: about passwords, and about which program gets the text.
- Dictating into a module is not possible either.

## What would reverse this

If CPAL fails with common microphones, option 3. If a chosen model brings its own detection of speech, that replaces the rule in 4.
