# ADR-0015: Background work and notifications of modules

Status: Accepted by the owner on 2026-12-28, including the removal after 30 days.

## Context

The specification asks for durable jobs, notifications inside Qne and from Windows, reminders with missed ones, and modules that stop their work when they are disabled (sections 11, 22, 41 and 50). The manifest already has the permissions `notifications.show` and `jobs.enqueue`, but the calls answer `unknown` (ADR-0008). Jobs and their workers exist (ADR-0005, ADR-0012) without a single kind of job.

A module's code runs only in its frame, while the user has it open, and the host can end it at any time (ADR-0007). So who does the work when it is closed?

## Options

1. **Hidden frames for closed modules.** Modules can do anything in the background. Each costs a process and tens of megabytes, against a target of 100 MB for all of Qne. Untrusted code would run unseen, and the limits that end a harmful module were made for one open module.
2. **Work only while the module is open.** Nothing to build, but no reminders and no synchronization.
3. **The module describes the work, and the host does it.** Few fixed kinds of jobs, each checked by the host. No module code runs in the background.

## Decision

Option 3.

1. **First kind: a notification at a time.** A module can show one now, schedule one under a key of its own, replace it and cancel it. Reminders need no more than that.
2. **Second kind: fetch and store.** The host makes a `GET` request to a host from the manifest and writes the answer under a key in the module's storage. It needs `jobs.enqueue`, `network.fetch` and `storage.module`. All rules of ADR-0009, ADR-0010 and ADR-0013 apply. Other methods are not offered, because a job can run twice (ADR-0005).
3. **The host decides whose job it is,** from the opening that the call came from, and checks again when the job runs: the module is installed, enabled, not withdrawn, and still has the permission. Otherwise the job waits. Hiding a module changes nothing.
4. **Notifications are kept in the encrypted profile** and listed in Qne, with the module's name set by the host. They contain plain text only, and a click opens the module that they came from.
5. **Windows shows the module's name, not the text,** until the user allows the text for that module. Windows keeps notifications outside the encrypted profile and can show them on the lock screen.
6. **When Qne is closed, nothing runs.** Notifications that became due meanwhile are marked as missed at the next start, and Windows gets one message for all of them.
7. **Limits for each module:** 1,000 scheduled notifications, 100 characters for a title and 500 for a text, and at most five messages to Windows in a minute. More are still listed in Qne. These numbers are estimates.
8. **After a restore** (ADR-0014) scheduled notifications stay. Those that are already due count as missed. A fetch runs again, which is harmless for a `GET`. A later kind of job with an effect outside has to be cancelled by a restore.
9. **Removing a module** keeps its jobs and notifications with its data, and they wait. Removing it with its data deletes them too.
10. **Notifications are removed after 30 days,** counted from when they were shown, like finished jobs.

## Consequences

- A module cannot compute anything in the background. What a fetch brought is looked at when the module is opened. A notification that depends on the answer is not possible.
- Repeating reminders, snoozing, quiet hours and time zones are not part of this. A module can schedule the next ones itself, up to the limit.
- Reminders do not appear while Qne is closed. That needs a tray icon and starting with Windows, both optional in the specification. [ADR-0021](0021-running-without-a-window.md) adds them.
- Windows shows notifications only for a program that it knows, which the installer has to register. Until then this part can be tested only with a registration made for the test.

## What would reverse this

If real modules need to compute in the background, option 1 can be added for single modules with a permission of its own. The jobs described here stay valid.
