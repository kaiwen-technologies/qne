# ADR-0021: Running without a window

Status: Accepted as an engineering decision. Everything here is off until the user turns it on. Date: 2026-12-31.

## Context

Reminders came only while the window was open (ADR-0015). The specification asks for an icon beside the clock and, if the user wants, a start with Windows (sections 1 and 11), and a small use of memory in the background.

## Options

1. **Hide the window.** Simple, but its page, WebView2 and an open module go on, with their memory, and nobody sees what they do.
2. **Close the window and open a new one when it is wanted.** Slower to open, but nothing of WebView2 is left.
3. **A second program for the background.** The least memory, but two programs would share one encrypted profile and one lock.

## Decision

Option 2.

- **A setting, off at first.** Without it, closing the window ends Qne, as before.
- When the window is closed, all modules are closed, their processes are ended and the microphone is cancelled. What was written but not saved is lost, as when Qne ends.
- What goes on: jobs, reminders, requests that a module has scheduled, downloads of modules and the look for updates. The download of a new Qne is stopped, because its installer would open a window. No new right comes with it. All of this happened before too, while the window was minimized.
- **An icon beside the clock** opens and quits Qne. Qne asks Windows whether the icon is there. If not, closing the window ends Qne and a start with Windows opens a window, because nobody could see or end it otherwise.
- Starting Qne again, or clicking a notification, opens the window.
- **A start with Windows** is a second choice. It is the value `Qne` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, so it needs no administrator. Qne shows what is there and keeps no copy. The uninstaller removes it, and an update keeps it. Without the first choice, or if the profile does not open by itself, a start with Windows opens a window.
- The profile opens by itself, as at every start (ADR-0004). Whoever can use the Windows account could open it before, too.

## Not covered

- Tests never show an icon or change the registry of a developer. The icon, its menu and a real sign-in were never tried. CI tests the registry with a key of its own.
- If the user forbids the start in the Task Manager, Qne still shows it as chosen.
- If the installer of an update cannot be started, Qne starts again the way it was started before, which may be without a window.
- Qne does not lock its profile after a time without use.
- While Windows signs out or shuts down, Qne is ended like before.
