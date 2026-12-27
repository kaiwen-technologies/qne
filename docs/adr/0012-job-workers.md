# ADR-0012: Running jobs and delivering events

Status: Accepted by the owner on 2026-12-28.

## Context

ADR-0005 keeps jobs and events in the profile database, but nothing runs them. The specification (section 22) asks for a bounded worker pool, cancellation, recovery and no busy polling.

## Decision

1. **A few ordinary threads** in `qne-jobs`, four for jobs by default, one that delivers events, and one that renews leases. No async runtime: a handler that needs one can wait for it inside its own thread.
2. **A handler belongs to one module and one job type.** Jobs and events for which nothing is registered wait, so a module that is not loaded loses nothing.
3. **One module runs at most two jobs at once** by default, so it cannot use all threads.
4. **A local effect applies once.** The handler returns it, and it commits together with the completion. Whoever lost the lease cannot write any more. An effect outside the database can still repeat (ADR-0005).
5. **Stopping is asked for, not forced.** A handler learns that it was cancelled, that its lease was lost or that Qne closes, and ends itself. When Qne closes, such a job is queued again without using up an attempt. From then on the lease is not renewed, so a handler that does not listen loses its job when the lease ends. It is left behind after a grace period.
6. **One process never runs a job twice at once.** If a lease is lost while the handler still runs, for example after the computer slept, the job waits until that handler has ended.
7. **A panic is a failed attempt.** It is tried again with backoff like any other error, and ends as failed.
8. **What happens for every job or event does not read all of them.** Such queries name the index they need and fail without it. Some work still grows with what is open: enqueueing counts the open jobs of the module, up to the limit below; claiming passes over more urgent jobs that wait for another one or for their next attempt; and delivering passes over events that wait for their next attempt.
9. **A module may have at most 10,000 jobs that have not ended**, failed ones included. Enqueueing more fails. A handler or consumer that wanted to is tried again after the longest delay, 5 minutes, until its attempts are used up. Then it is failed or a dead letter, which the user can resume. Trying for ever would repeat external effects for ever when jobs can only end by adding others. Larger work belongs into fewer jobs with checkpoints.
10. **Threads sleep until something is due**, at most 60 seconds because the clock can jump. Whoever changes jobs or events from outside calls `wake`.

## Consequences

- A rule that depends on the owner's passphrase decision is not needed here: the workers take any open database.
- A handler that never looks at `should_stop` keeps its thread and the profile open until it ends or the process does. If its lease was lost, the limit per module no longer counts it. Rust cannot end a thread from outside.
- A consumer of events runs on the database's writer thread and holds up all writes meanwhile (ADR-0005). It can enqueue a job for anything slow.
- A full disk uses up attempts like any other error. When they are gone the job is failed, and the user can resume it.
- Events for a consumer that never comes back, such as one of a removed module, wait for ever. There is no rule yet for what removing a module does to its jobs and events.
- Limits for CPU, battery and metered connections do not exist yet. They need a resource governor.
- `purge` removes completed and cancelled jobs, and events that every consumer has had, after a time that the app sets (`Options::keep`): 30 days, decided by the owner on 2026-12-28. Failed jobs and dead letters stay, because the user can resume them. Without that option nothing is removed. The keys of removed work are free again: a request or event repeated later than that runs again.

## Alternatives

- **Tokio tasks:** the database is synchronous, and cancelling a task at any await point would make the rules about leases harder to keep. It can still be used inside a handler.
- **One thread per job type:** more threads, most of them asleep.

## Reversal

The module `worker` can be removed without touching stored jobs.
