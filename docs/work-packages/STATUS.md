# Work-package status

The single source of truth for progress. States: not started, in progress, blocked, evidence recorded, closed. Only the owner closes a work package or gate.

Last updated: 2027-01-01.

## Pull requests

| Repository | In `main` | Open |
|---|---|---|
| qne | 1, 2, 4, 6 to 76 | 77. 3 and 5 were closed without merging, because 6 contains them |
| qore | 1 to 6 | none |
| qne-registry | 1 to 4 | none |

The owner approved these merges on 2026-12-28. The code of each `main` was the same as what CI had tested on the last pull request.

On 2026-12-31 the owner allowed merging without asking for that night, as long as CI has passed. Pull requests 38 (`4e6546b`), 40 (`69915f4`) and 41 (`ee3e672`) were merged after CI had passed on each. The runs on `main` after 38 and 40 were cancelled by the next merge; the one after 41 passed ([run 52893252575](https://github.com/kaiwen-technologies/qne/actions/runs/52893252575)). Pull request 46 (`312450e`) brought 39 and 42 to 45 with it, after all six had passed, and CI on `main` passed ([run 52900723206](https://github.com/kaiwen-technologies/qne/actions/runs/52900723206)). That took 56 minutes instead of about 25, because the caches of the pull requests had pushed out the build cache of `main`; pull request 47 lets only `main` save one. Pull request 39 failed once on CI: after Qne had updated itself, the uninstaller left the program. The cause is not known; the test now waits for the end of the processes and tells what is left.

Pull request 37 was merged as `f5ee378`, and CI on `main` passed ([run 52870552096](https://github.com/kaiwen-technologies/qne/actions/runs/52870552096)).

Pull request 36 was merged as `ddca3bc`, and CI on `main` passed ([run 52435420767](https://github.com/kaiwen-technologies/qne/actions/runs/52435420767)). There Qne updated itself with the real installer and a test key, and started again.

Pull request 35 was merged as `09b64f4`, and CI on `main` passed ([run 52420382913](https://github.com/kaiwen-technologies/qne/actions/runs/52420382913)). CI installs, updates and uninstalls Qne there. The first run on the pull request failed because the test script could not read a signature; the second passed.

Pull request 34 was merged as `68a9395`, and CI on `main` passed ([run 52392741248](https://github.com/kaiwen-technologies/qne/actions/runs/52392741248)).

Pull request 33 was merged as `7fe1816`, and CI on `main` passed ([run 52356941532](https://github.com/kaiwen-technologies/qne/actions/runs/52356941532)).

Pull request 32 was merged as `39d3254`, and CI on `main` passed ([run 52229947550](https://github.com/kaiwen-technologies/qne/actions/runs/52229947550)).

After the merge of pull request 30, CI on `main` (`0808cf1`, [run 52190824339](https://github.com/kaiwen-technologies/qne/actions/runs/52190824339)) failed in `packages.mjs`: four of 11 windows did not show their page within 20 seconds. The same code had passed on the pull request. The script started all its windows at once; on a busy computer here eleven first starts took 7 to 15 seconds each. Pull request 31 starts them in a queue, as `isolation.mjs` does. With that, CI passed on pull request 31 and on `main` after its merge (`2740928`). The exact cause on its machine was not seen.

The state of `main` is on its [CI page](https://github.com/kaiwen-technologies/qne/actions?query=branch%3Amain). Nothing is released.

## Work packages

| WP | State | Notes |
|---|---|---|
| WP-00 | in progress | [WP-00](WP-00.md). ADR-0003 to ADR-0010 accepted by the owner by 2026-12-25, ADR-0011 to ADR-0015 on 2026-12-28, ADR-0018 on 2026-12-29. ADR-0016 and ADR-0017 are engineering decisions that give no new rights |
| WP-01 | in progress | [WP-01](WP-01.md). Desktop base and CI work; dependencies checked once by hand; an installer, which CI tests (ADR-0017); Qne can update itself, with test keys only (ADR-0018); signing and SBOM are not started |
| WP-02 | in progress | [WP-02](WP-02.md). Theme and language are saved. The first start makes an encrypted profile with a recovery passphrase; later starts open it without asking. Modules store their data in it. The job workers run what modules ask for (WP-03). Backup and restore work with plain pages ([ADR-0014](../adr/0014-backups.md)). The passphrase can be changed by whoever knows the current one |
| WP-03 | in progress | [WP-03](WP-03.md). The app installs, updates, runs and removes signed test modules; modules can use the theme, language, clipboard and network (ADR-0008, ADR-0009). Downloads work with a local test server (ADR-0011). Notifications and requests in the background work, with a plain page (ADR-0015). Real modules wait for the root key |
| WP-04 | in progress | [WP-04](WP-04.md). Resolver, host contract (Qore's ADR-0003) and a TypeScript SDK exist in the Qore repository. The command palette offers what Qore understands (ADR-0016). Modules cannot offer commands |
| WP-05 | in progress | [WP-05](WP-05.md). The network permission and access history of modules; visible borders of controls; a command palette; every page has the design language of Kaiwen; the licences of others; Qne can go on without its window (ADR-0021) |
| WP-06 | in progress | [WP-06](WP-06.md). The microphone, the preparation of the sound and one model exist, with plain pages for commands and dictation (ADR-0019, ADR-0020). The user loads the model; without it none of this can be used. Dictation knows spoken signs and the user's own words. A real microphone was never tried |
| WP-07 | in progress | [WP-07](WP-07.md). First versions of Notes, Tasks, Habits, Journal, Focus, Goals and Vision Board work as isolated modules with test signatures. Nobody can install them before the root key exists |
| WP-08 | in progress | [WP-08](WP-08.md). The first versions of Fitness, Finance, Calendar and Prompt Library work as isolated modules with test signatures |
| WP-09 | not started | |

## Gates

No gate is closed. "Reviewed" means a separate AI agent reviewed the code; no human security review has taken place.

| Gate | State | Evidence | Remaining |
|---|---|---|---|
| G01 | evidence recorded | [Isolation report](../reports/validation/module-isolation-2026-12-24.md), [ADR-0007](../adr/0007-module-isolation.md), [WP-03](WP-03.md): automated attack suite | DNS and GPU abuse untested; hot update in the app |
| G02 | in progress | [Storage report](../reports/validation/storage-2026-12-24.md), [ADR-0004](../adr/0004-encrypted-storage-and-key-recovery.md) | Two review rounds fixed; the final crash-safe publication change was read by the lead agent only. A kill during a migration is tested in pull request 25. Power loss, full disk, kills in the middle of a copy |
| G03 | in progress | [Package trust report](../reports/validation/package-trust-2026-12-24.md), [ADR-0006](../adr/0006-package-trust-and-install.md) | The final AI recheck found nothing that blocks merging; a module whose data hook keeps failing in `discard` or `list` has no way out; a signed way to lift a revocation; fuzzing, power loss, concurrent processes |
| G04 | in progress | Registry pull request 2: validators and a separate signing step | Upload, SBOM and provenance; the plan may not enforce branch and environment protection |
| G05 | in progress | Both sample modules packed by the registry install in the package manager; a tampered one is refused | Store display fields missing from the catalog contract |
| G06 | in progress | [Jobs report](../reports/validation/jobs-2026-12-24.md), [ADR-0005](../adr/0005-durable-jobs-and-outbox.md) | Fencing of external effects is left to handlers |
| G07 | in progress | Process-tree meter and first numbers in the isolation and WP-01 reports | Clean-machine baseline, soak and scale runs. The 100 MB background target is at risk: 5 modules used 130 MB. Without its window Qne used 8 to 9 MB of private memory (`hidden` in `packages.mjs`) |
| G08 | in progress | Qore pull request 2: rule-based results only | No wrong execution in the author's own corpus since a rule that was written after seeing the four cases; a larger corpus from other people; three embedding models were measured and none is recommended (Qore's ADR-0004) |
| G09 | in progress | [ADR-0020](../adr/0020-speech-model.md): one model measured with 1,390 recordings | Free speech, noise, a real microphone, more people; the origin of the training data |
| G10-G13 | not started | - | Not WP-00 blockers |
| G14 | deferred | - | Mobile and Company |

## Combined check

`feat/wp-08-prompt-library`, Windows 11, 2027-01-01, no CI at the time of writing: a new module, Prompt Library. The comparison of older versions and the reading of tags are now shared with Notes. The only Rust change is its name in the test that checks the modules. The 191 tests of the modules, those of `qne-module-cli` and `personal` passed; `personal` writes a prompt in the real window, fills it in, selects the text and finds the prompt after a restart. In a browser with 3,000 prompts, a key press in the search took 6 to 48 ms and choosing one 9 ms, before the last changes. The page was looked at at 320 and 1024 px. One AI review found two serious problems: new tags did not appear in the filter, and long prompts with many quotation marks or lines could not be changed, which the pages' tests hid because their storage counted less than Qne does. It counts the same now, and the reading of files in Calendar had the same mistake. These and two smaller problems were fixed with tests, and the fixes were not reviewed again

`feat/wp-08-calendar`, Windows 11, 2027-01-01, no CI at the time of writing: a new module, Calendar. The code for reminders of Habits and the months of Journal are now shared with it. The only Rust change is its name in the test that checks the modules. The 185 tests of the modules, those of `qne-module-cli` and `personal` passed; `personal` adds an event and reads an ICS file in the real window, and finds both after a restart. In a browser with 5,000 events, going to another month took 23 ms, once and before the last changes. The page was looked at at 320 and 1205 px. One AI review found three serious problems: a line in a file could stop the module for a long time, a date at the end of the year 9999 could make the calendar unusable, and events that repeat at the time of another place were moved by an hour without a word. Of the last one only a warning was added; the time itself is still taken from the first day. Six medium and five small problems were found as well. All but one were fixed, most of them with a test, and the fixes were not reviewed again. The one left: an event on 29 February that repeats every year comes on the 28th in other years, also if it is read from a file

`feat/wp-08-finance`, Windows 11, 2027-01-01, no CI at the time of writing: a new module, Finance. The only Rust change is its name in the test that checks the modules. The 168 tests of the modules, those of `qne-module-cli` and `personal` passed; `personal` adds expenses and a budget in the real window and finds an expense again after a restart. In a browser with 10,000 entries, adding one, going to another month and showing a year took 27 to 29 ms, once each. The page was looked at at 320 and 1205 px. One AI review found a serious problem: the budget of a category with a space or a Turkish letter could not be stored, because its name was in the key. The pages are now tested with the rule for keys that Qne has, which the other modules pass as well. That, three medium and four small problems were fixed, and the fixes were not reviewed again

`feat/wp-08-fitness`, Windows 11, 2027-01-01, no CI at the time of writing: a new module, Fitness. The only Rust change is its name in the test that checks the modules. The 159 tests of the modules, those of `qne-module-cli` and `personal` passed; `personal` leaves a workout in the real window in the middle, starts Qne again and finishes it. In a browser with 1,500 workouts, typing, adding a set, choosing an exercise and showing 100 more took 1 to 43 ms, once each. The page was looked at at 320 and 1205 px. One AI review found four medium and three small problems. All were fixed, six of them with a test, and the fixes were not reviewed again

`feat/wp-07-note-photos`, Windows 11, 2027-01-01, no CI at the time of writing: no Rust code changed. The photo code of Journal is now shared with Notes. The 147 tests of the modules and `personal` passed; `personal` adds a photo to a note in the real window and finds it with its words after a restart. Notes was looked at in a browser at 320 and 1024 px. One AI review found one medium and four small problems. All were fixed, and the fixes were not reviewed again; the one about links that are renewed while a photo is added has no test

`feat/wp-07-journal-photos`, Windows 11, 2027-01-01, of the Rust code only a test changed. CI failed on the first run ([run 53091210548](https://github.com/kaiwen-technologies/qne/actions/runs/53091210548)) in `a_model_that_hangs_does_not_keep_the_microphone_open`, which this branch had not touched: the test looked at the stage between the closing of the microphone and the next step, which sets it. With a pause put there the old test failed in the same way. It now waits for the stage and then checks that the microphone is closed; it passed with the pause and 40 times in a row without it. The 142 tests of the modules and `personal` passed; `personal` adds a photo to an entry in the real window and finds it with its words after a restart. Journal was looked at in a browser at 320 and 1205 px. One AI review found three medium and five small problems. All but one were fixed, and the fixes were not reviewed again: an entry that is too long to be stored because of its words beside photos still leaves their pictures behind

`feat/wp-07-vision-board`, Windows 11, 2027-01-01, no CI at the time of writing: a new module; of the Rust code only a list in a test changed. The 137 tests of the modules, the 10 of `qne-module-cli` and `personal` passed. One AI review found two medium and some small problems; all were fixed, and the fixes were not reviewed again. `personal` makes a board with a goal and a photo in the real window, moves the photo, and finds both after a restart. In a browser it was looked at at 320 and 1211 px, and cards were dragged with the mouse there.

`feat/wp-07-search-tasks`, Windows 11, 2027-01-01, no CI at the time of writing: no Rust code changed. The 126 tests of the modules and `personal` passed; `personal` does not search in Tasks. It was looked at in a browser at 320 and 560 px. There, with 500 tasks and 3,000 finished ones, a key press in the search took 4 to 32 ms, before the last changes. Another AI agent found that a task kept on the page was counted as found, that the note about the last 100 was wrong while searching, and that a task disappeared when the step that was found got another name. These and smaller findings are fixed, and not reviewed again.

`feat/wp-07-reading-journal`, Windows 11, 2027-01-01, no CI at the time of writing: no Rust code changed. The 124 tests of the modules and `personal` passed; `personal` does not try the formatted view. Journal and Notes, which now share it, were looked at in a browser at 320 px, Journal also at 560 and 1211 px. Another AI agent found two small things, that a tick in a new entry did not mark its day and that the name of a box differed from its words. Both are fixed, and not reviewed again.

`feat/wp-07-waiting-tasks`, Windows 11, 2027-01-01, no CI at the time of writing: no Rust code changed. The 122 tests of the modules and `personal` passed; `personal` does not let a task wait. It was looked at in a browser at 320, 850 and 1211 px, before the last changes. Another AI agent found that "Undo" while a task was being edited could lose for what it waits, that a repeating task done too early did not wait the next time, and that the list to choose from had no order. These and a smaller finding are fixed, and not reviewed again.

`feat/wp-07-reading-view`, Windows 11, 2027-01-01, no CI at the time of writing: no Rust code changed. The 115 tests of the modules and `personal` passed; `personal` does not try the formatted view. It was looked at in a browser at 320 and 1211 px, after the last changes only at 1211. Another AI agent found that a tick could change another box after an unusual end of a line, that some lines disappeared, and that lists, focus and the size of boxes were hard for some users. These are fixed, and not reviewed again. No screen reader was tried. In a browser, 50,000 characters with 6,237 boxes took 112 ms to show and 161 ms to tick.

`feat/wp-06-times`, Windows 11, 2027-01-01, no CI at the time of writing: the 15 tests of `qne-dictation` and Clippy for it passed. The other tests in Rust were not run here. With real speech nothing was measured. Another AI agent found that "saat on on bir gibi" and "bu saat on beş yirmi lira" became times. Now a time without an ending is written only before a sign or a few known words. That was not reviewed again.

`feat/wp-07-long-lists`, Windows 11, 2027-01-01, no CI at the time of writing: no Rust code changed. The 109 tests of the modules and `personal` passed; `personal` does not try long lists. Goals with 3,000 steps was measured and looked at in a browser, at 1211 px only.

`feat/wp-07-compare-versions`, Windows 11, 2027-01-01, no CI at the time of writing: no Rust code changed. The 108 tests of the modules and `personal` passed; `personal` does not try the comparison. It was looked at in a browser at 320 and 1211 px. Another AI agent found that unchanged words were marked, that a title moved into the text was called "the same", and that a screen reader would be given both texts mixed as the description of the dialog. These are fixed, and not reviewed again or looked at in a browser. `personal` had failed twice under load: before a page is drawn, `innerText` also has what is hidden, so the check went on before the diary had loaded. It waits for the page now, and passed six times in a row under the same load.

`feat/wp-07-nested-folders`, Windows 11, 2027-01-01, no CI at the time of writing: no Rust code changed. The 104 tests of the modules and `personal` passed; `personal` does not try folders. Notes was looked at in a browser at 320, 500 and 1211 px. There a long folder name made the narrow page wider than the window, which is fixed. Another AI agent found that deleting a folder could leave two of one name at the top. This and three smaller findings are fixed, and not reviewed again or looked at in a browser.

`feat/wp-06-decimals`, Windows 11, 2027-01-01, no CI at the time of writing: the 13 tests of `qne-dictation` and Clippy for it passed. The other tests in Rust were not run here. With real speech nothing was measured. Another AI agent found that a second "point" made wrong digits and that "yüz bir buçuk" was taken for a number. Both are fixed, and not reviewed again.

`feat/wp-07-journal-years`, Windows 11, 2027-01-01, no Rust code changed. CI failed on the first run ([run 53041216297](https://github.com/kaiwen-technologies/qne/actions/runs/53041216297)): after the uninstaller, the empty folder of Qne was still there 20 seconds later. The run on `main` minutes before had taken less than a second for it. The cause is not known; a folder in which Qne had been started could be removed at once in three local tries. The check was not weakened, but says more now if it happens again. The 100 tests of the modules and `personal` in `packages.mjs` passed; `personal` does not try the entries of earlier years. These were seen in a browser, also 320 pixels wide. Not reviewed by another agent.

`feat/wp-07-goal-periods`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. The 98 tests of the modules and `personal` in `packages.mjs` passed; `personal` does not try goals that begin again. These were seen in a browser, also 320 pixels wide. Another AI agent read it and found nothing serious. The tests that it missed were added. What it said of a week that can fall below zero after a correction was left: the page shows what was added.

`feat/wp-07-capture-durations`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. The 96 tests of the modules and `personal` in `packages.mjs` passed. Another AI agent found that "1 saat 15 dk" was read as 15 minutes and that some offers of a day were lost; these and its smaller findings are fixed, and the fixes were not reviewed again.

`feat/wp-07-task-durations`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. The 94 tests of the modules and `personal` in `packages.mjs` passed; `personal` does not try durations. Another AI agent found an unclear Turkish word and that a sum looked complete when some tasks had no estimate; both are fixed, and the fixes were not reviewed again.

`feat/wp-07-habit-days`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. 92 tests of the modules passed. `personal` in `packages.mjs` failed in two runs; the one that was read had asked a page for its text before it had a body. It waits now, tries a goal for a month and an earlier day as well, and passed three times in a row. Another AI agent found that `+1` beside earlier days counted for today; that and its smaller findings are fixed, and the fixes were not reviewed again.

`feat/wp-07-habit-months`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. 90 tests of the modules passed; `personal` in `packages.mjs` passed, but does not try goals for a month or a year. These were seen in a browser, also 320 pixels wide. Another AI agent read it and found only that a goal of 31 looked unreached in a short month, and missing tests; both are fixed, and the fixes were not reviewed again.

`feat/wp-07-links-and-lists`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. 86 tests of the modules passed; `personal` in `packages.mjs` passed, but does not try the new parts. In a browser with 500 tasks a change took up to 13 ms, about 30 ms before; a key press in Notes with 3,000 notes 10 to 14 ms. Another AI agent read it and found that links could be moved to another note that has the new title already; that and its four smaller findings are fixed, and the fixes were not reviewed again.

`feat/wp-07-note-checks`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. 82 tests of the modules passed; `personal` in `packages.mjs` passed, now also with a ticked line that is there after a restart. Enter and Ctrl+Z were tried with real keys in a browser. Another AI agent read it and found nothing serious; its three findings are fixed, and the fixes were not reviewed again.

`feat/wp-07-task-capture`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. 80 tests of the modules passed; `personal` in `packages.mjs` passed, but does not try the days in the text. Another AI agent read it and found nothing serious; its six findings are fixed, and the fixes were not reviewed again.

`feat/wp-07-habit-amounts`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. 75 tests of the modules passed; `personal` in `packages.mjs` passed, now also with an amount. Another AI agent read it and found two serious mistakes: an amount of 2,000 became 2 after a change of language, and the packaged test looked for a button by the wrong name. These and its smaller findings are fixed, and the fixes were not reviewed again. Seen in a browser in light and dark, also 340 px wide.

`feat/wp-06-numbers`, Windows 11, 2026-12-31, no CI at the time of writing: dictation writes numbers of several words in digits. The tests of `qne-dictation` and the 111 of the desktop frontend passed; `pnpm check` and clippy for `qne-dictation` clean. The rules were tested with written sentences only, not with speech. Another AI agent read the change; its six findings, such as "dördüncü" losing its number, are fixed, and the fixes were not reviewed again.

`feat/wp-07-folders`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. `pnpm check` clean; 73 tests of the modules passed; `personal` in `packages.mjs` passed, now also with a folder. Another AI agent reviewed it and found nothing serious; its five findings are fixed, and the fixes were not reviewed again.

`feat/wp-07-habit-reminders`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. `pnpm check` clean; 66 tests of the modules passed; `personal` in `packages.mjs` passed, now also with six planned reminders of a habit. Another AI agent reviewed it; its findings are fixed, and the fixes were not reviewed again.

`feat/wp-07-depth`, Windows 11, 2026-12-31, no CI at the time of writing: no Rust code changed. `pnpm check` clean; 62 tests of the modules and those of `qne-module-cli` passed; `personal` in `packages.mjs` passed, now also with an older version of a note and a step of a task. Another AI agent reviewed it; its nine findings are fixed, and the fixes were not reviewed again.

`feat/wp-07-goals`, Windows 11, 2026-12-31, no CI: the Rust code of `feat/wp-05-background` with two more modules. `pnpm check` clean; 50 tests of the modules and 10 of `qne-module-cli` passed; `personal` in `packages.mjs` passed with all six modules. Another AI agent reviewed Focus and Goals; its findings are fixed, and the fixes were not reviewed again.

`feat/wp-05-background`, which contains `feat/wp-06-writing`, `feat/wp-07-journal` and `feat/wp-09-licences`, Windows 11, 2026-12-31, no CI:

| Check | Result |
|---|---|
| `pnpm check`; frontend tests; tests of the modules | clean; 111 passed; 36 passed |
| `clippy`, also with `dev-modules`; `cargo test --workspace` | clean; all passed. The tests that need a model, a certificate or the registry are left out here |
| `packages.mjs`, with the new scenario `hidden` | 17 of 17 |
| `isolation.mjs` | 16 of 16 |
| `smoke.mjs` with the release build | passed twice, after a fix of the test itself, which knew neither the new settings nor the new field |
| Installer | only on CI |

Another AI agent reviewed each of the four parts. What it found is fixed; the fixes were not reviewed again.

`feat/wp-07-habits`, Windows 11, 2026-12-31, no CI: `pnpm check` clean; 29 tests of the modules and 10 of `qne-module-cli` passed; `personal` in `packages.mjs` passed with all three modules. No other window scenario ran, because nothing else changed. No separate review.

`feat/wp-07-notes-tasks`, Windows 11, 2026-12-31, no CI:

| Check | Result |
|---|---|
| `pnpm check`; tests of the modules | clean; 23 passed |
| `clippy` and tests of `qne-module-cli`, the only changed Rust code | clean; 10 passed |
| `packages.mjs` with the app of `feat/wp-05-design` | 16 of 16. After the fixes that followed the review only `personal` ran again, and passed |

`feat/wp-05-design`, Windows 11, 2026-12-31, no CI:

| Check | Result |
|---|---|
| `biome`, `tsc`, frontend tests | clean; 104 passed |
| `isolation.mjs` | 16 of 16, after a fix: the first letter of a module, drawn beside its name, had become a part of the button's name. `api` expected the old background and passed with the new one |
| `packages.mjs` | 15 of 15. `speech` first failed because its small test model was in no commit |
| `smoke.mjs` with the release build | passed twice |

The Rust code is the same as in pull request 38.

`feat/wp-06-recogniser`, Windows 11, 2026-12-31, no CI:

| Check | Result |
|---|---|
| `biome`, `tsc`, frontend tests | clean; 104 passed |
| `clippy` of the workspace; of the app with `dev-modules` | clean |
| Rust tests of all crates except `qne-package-manager`, which did not change and did not run | 215 passed, 9 ignored |
| The chosen model, opened by the app's code from a copy on the disk | passed. CI does not run this |
| `packages.mjs`, with a toy model from a server on this computer | 15 of 15 |
| `isolation.mjs` | 16 of 16 |
| `smoke.mjs` with the release build | first timed out, then passed seven times |
| Known vulnerabilities of all locked packages (osv.dev) | none |

- In `smoke.mjs` the window did not appear within 20 seconds when the new program started for the first time. Three copies that Windows had never seen took 1, 4 and 18 seconds longer the first time than the second. A scan of new programs by Windows would explain that, but this was not shown.
- The app never loaded the model from Hugging Face itself; the files were loaded with another program and have the same digests. Nobody has spoken into it.

A separate AI agent read the change. It found no way to use a file that was not checked, and five smaller faults: a damaged model could not be loaded again without a restart, stopping did not work between two files, what a stopped attempt left could not be deleted, and two places lost the focus or a message. All were fixed and tested; the fixes were not reviewed again.

`feat/wp-06-speech`, Windows 11, 2026-12-30, no CI. Speech was tested with a stand-in for the model and the microphone:

| Check | Result |
|---|---|
| `biome`, `tsc`, frontend tests | clean; 101 passed |
| `clippy` with and without `dev-modules` | clean |
| Rust tests of all crates | 365 passed, 9 ignored, after one had failed |
| `isolation.mjs` | 15 of 16, then 16 of 16 |
| `packages.mjs` | 15 of 15 |
| `smoke.mjs` with the release build | failed once, then passed five times. That build refuses to listen, because it has no model |
| Known vulnerabilities of all locked packages (osv.dev) | none |

- The Rust test waited longer than the five seconds after which the microphone closes, on a busy computer. What was said is now kept in that case. Afterwards only the two crates with changes ran again.
- In `isolation.mjs` the new attack on the microphone was not given enough time for its answer. It is now, and so is the one on the camera: the browser refuses both.
- In `smoke.mjs` the page did not answer in time. All tests of that run took up to three times as long as usual, which may be the reason; the cause was not found.

`feat/wp-01-self-update`, Windows 11, 2026-12-29, no CI:

| Check | Result |
|---|---|
| `biome`, `tsc`, frontend tests | clean; 93 passed |
| `clippy` with and without `dev-modules` | clean |
| Rust tests of all crates | 343 passed, 9 ignored |
| `isolation.mjs` | 16 of 16 |
| `packages.mjs` | 14 of 14 |
| `smoke.mjs` with the release build | first failed, because it did not expect the new setting; passed after the test was corrected. That build says that it cannot update itself, and does not contain the variables that name a test key |
| Known vulnerabilities of all locked packages (osv.dev) | none |

In `packages.mjs` a small program stands in for the installer. That the real installer replaces Qne and starts it again is tested by `installer.mjs`, which runs only on CI and has not run with this change.

A separate AI agent read the change. It found no way around the signatures. It found that the installer could end Qne while the profile was closing, that the copy of the profile kept data which the user deletes, and that `installer.mjs` would never end. These and two smaller findings were fixed and tested, except the end of `installer.mjs`, which only CI can show; the fixes were not reviewed again.

`feat/wp-04-qore`, Windows 11, 2026-12-28, no CI:

| Check | Result |
|---|---|
| `biome`, `tsc`, frontend tests | clean; 89 passed |
| `clippy` with and without `dev-modules` | clean |
| Rust tests of all crates except `qne-package-manager`, which did not change and did not run | 213 passed, 8 ignored |
| `isolation.mjs` | 15 of 16, then 16 of 16 twice |
| `packages.mjs` | 12 of 13, then 13 of 13 |
| `smoke.mjs` with the release build | passed |
| Known vulnerabilities of all locked packages (osv.dev) | none. Qore itself is not in that database |

In the first run of `isolation.mjs` the browser did not answer a key press within 15 seconds in the scenario `palette`, where a module asks for the focus without a break. It then passed six times alone and 16 times side by side. The cause was not found. In `packages.mjs` the scenario `background` looked for the name of a module before it was loaded, a fault of the test; it waits now.

A separate AI agent read the change. It found that a module could take the place of Qne's commands by its name. This and its smaller findings were fixed and tested; the fixes were not reviewed again.

`feat/wp-03-jobs`, Windows 11, 2026-12-28, no CI:

| Check | Result |
|---|---|
| `biome`, `tsc`, frontend tests | clean; 86 passed |
| `clippy` with and without `dev-modules` | clean |
| Rust tests of all crates except `qne-package-manager`, which did not change and did not run | 207 passed, 7 ignored |
| `packages.mjs` | 12 of 13, then 13 of 13 |
| `isolation.mjs` | 16 of 16 |
| `smoke.mjs` with the release build | passed |

In the first run of `packages.mjs` the scenario `storage` failed: after a restart with a locked profile, the window did not appear within 20 seconds. It then passed six times alone and once with all others. No worker of the new code runs while a profile is locked, so the change is an unlikely cause, but the cause was not found.

A separate AI agent read the change before its last fixes. It found that a request could outlive an update of its module, that replaced jobs added up without limit, and that uninstalling a module that had only reminders lost them. These and two smaller findings were fixed and tested; the fixes were not reviewed again. Messages to Windows were not checked on the screen.

`feat/wp-02-passphrase`, Windows 11, 2026-12-28, no CI:

| Check | Result |
|---|---|
| `biome`, `tsc`, frontend tests | clean; 81 passed |
| `cargo fmt`, `clippy` with and without `dev-modules` | clean |
| Rust tests of `qne-storage`, `qne-desktop`, `qne-jobs`, `qne-module-data` | 165 passed, 7 ignored. The other crates did not change and did not run |
| `smoke.mjs` with the release build, now with a change of the passphrase | passed |
| `packages.mjs` | 12 of 12, twice |
| `isolation.mjs` | 16 of 16, twice |

The first runs failed: four scenarios of `isolation.mjs` and two of `packages.mjs`, then one of each. `backup` read the wrong one of two messages, a fault of the test. In the others a module did not open or stopped answering. One cause was in Qne, also on `main`, and is fixed: it lowered the priority of a module's process while that was starting. Another remains outside Qne's code. [WP-03](WP-03.md) has the measurements. So these suites can still fail on a busy computer. No agent or person reviewed this fix.


`feat/wp-02-backup`, Windows 11, 2026-12-28, no CI:

| Command | Result |
|---|---|
| `cargo fmt --all --check`; clippy of the workspace, and of the app with `dev-modules` | clean |
| All Rust tests | 307 passed, 8 ignored. The crates `storage`, `jobs`, `core` and `module-cli` ran before the review fixes, which do not touch them |
| `pnpm check`, `pnpm test` | clean, 80 passed |
| `packages.mjs` | 12 scenarios passed |
| `isolation.mjs` | 16 of 16 before the review fixes. After them, no full run was free of failures: 15 of 16 twice, each time with another failure, described below |
| Release build and `smoke.mjs`, with setup, restart and recovery | passed |
| Known vulnerabilities of all locked packages (osv.dev) | none |

The two failures in `isolation.mjs`, on a computer that other programs used too:

- `hung`: the process of a module that hangs ended 5.1 seconds after Qne closed it; the limit is 5. In eleven later runs it took 0.03 to 2.4 seconds. The limit was not changed.
- `shellInsideModule`: Qne had closed the module, as it should, but the test then got no answer from the frame that was going away. It passed eight times alone.

One further run of `hung` never saw its window. The debugging port of an app that was stopped is usually free after 0.2 seconds, but once it took 6.5. The scripts now wait for it. Whether this explains the earlier failure of `flood` is not known.

`feat/wp-02-profile-setup`, Windows 11, 2026-12-28, no CI:

| Command | Result |
|---|---|
| `cargo fmt --all --check`; clippy of the workspace, and of the app with `dev-modules` | clean |
| All Rust tests | 300 passed, 8 ignored |
| `pnpm check`, `pnpm test` | clean, 78 passed |
| `packages.mjs` | 11 scenarios passed |
| `isolation.mjs` | 15 of 16 passed on a busy computer: before `flood` began, the window did not appear in time. It then passed three times alone, and all 16 passed in a second full run. The cause was not found |
| Release build and `smoke.mjs`, with setup, restart and recovery | passed |

A separate AI agent read the change and found nothing that blocks it. Its findings were fixed; the fixes were not reviewed again. The Rust tests ran before the fixes, which touch only the interface, its texts and a test script.

`feat/wp-05-palette`, all Qne branches together, Windows 11, 2026-12-27, no CI:

| Command | Result |
|---|---|
| `cargo fmt --all --check`; clippy of the workspace, and of the app with `dev-modules` | clean |
| All Rust tests, from a clean state | 298 passed, 8 ignored. One of those, a download of a few hundred bytes from GitHub, passed by name |
| `pnpm check`, `pnpm test` | clean, 69 passed |
| `isolation.mjs`, `packages.mjs` | 15 and 11 scenarios passed. After the last fix only `attacks` and `storage` ran again |
| Release build and `smoke.mjs` | passed |

An earlier run that day did not count: a target folder shared between worktrees had left an old `qne-core` in use. Clean the packages of Qne before relying on a shared one.

CI on Windows for the code of pull request 15 (`c5fb20e`), 2026-12-24: format, lints, 225 Rust tests, 37 frontend tests, 14 isolation and 6 package scenarios, and the smoke test passed. Four Rust tests did not run: two crash-test child processes, a fixture generator, and one that reaches example.com and passed by hand at `7b28165`.

Before the merges, all five Qne branches merged locally (`feat/wp-00-integration`, `29c279f`), Windows 11, 2026-12-24:

| Command | Result |
|---|---|
| `cargo test --workspace --locked` | 155 passed, 3 ignored (two crash-test child processes and a fixture generator) |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | clean |
| `cargo fmt --all --check` | clean |
| `pnpm check`, `pnpm test` (at `d70c0aa`; frontend unchanged since) | clean, 5 passed |
| Release build and `smoke.mjs` | passed |

## Local branches

None that is not on GitHub. The [integration report](../reports/validation/integration-2026-12-25.md) keeps the history of the merged pull requests.

## Owner decisions

1. The first registry publisher entry, which needs the owner's numeric GitHub ID.
2. Branch and environment protection.
3. The root signing key ceremony, before the app can install real modules.
4. Public distribution of third-party community modules. Accepting ADR-0009 does not approve it.
5. Whether somebody who has forgotten the passphrase may set another one while Windows still opens the profile. Now the app asks for the current one (ADR-0004).
6. Whether `diag/flood-on-ci`, a branch with 9 diagnostic commits, may be deleted.
7. Whether modules may offer commands, and what may run without a question. It needs a decision record before any code.
8. A second root key, for Qne itself, and where its updates are published (ADR-0018). Until then no release looks for updates.
9. Whether to buy a certificate for signing the installer.
10. Whether the speech model may be offered in a public release, because its makers do not name the videos it was trained with (ADR-0020).
11. Dictating into other programs. It needs a decision record before any code.
12. Whether modules may read what another one shares (ADR-0022, proposed).
13. Later: license.
