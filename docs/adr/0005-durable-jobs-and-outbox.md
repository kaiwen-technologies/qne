# ADR-0005: Durable jobs and transactional outbox

Status: Proposed (awaiting review of the G06 evidence). Date: 2026-12-24.

## Context

Specification sections 22 and 57 require a durable job record, lease recovery, a transactional outbox with idempotent consumers and dead letters, and tests across a crash (gate G06).

## Options

- A queue in the profile database, on `qne-storage`.
- An external broker or a queue library with its own store. A second store cannot commit atomically with domain data, and nothing here needs a server.
- An async runtime in the queue. The queue only does short SQLite transactions; a runtime belongs to the future workers that do I/O.

## Decision

- `qne-jobs` is a set of synchronous functions over a `rusqlite` transaction. The caller composes them with domain writes through `Database::write`. There is no scheduler or worker pool yet.
- Claiming a job takes a time-limited lease with a fencing token. Every worker operation checks the token and expiry.
- An expired lease requeues the job with backoff. The attempt counts, so a job that kills its worker ends up `failed`.
- Backoff is `base * 2^(n-1)` capped (2 s and 300 s by default), with a random delay between half of and the whole of that value. `Retry-After` replaces it.
- `waiting_network` and `auth_required` do not consume attempts. `waiting_network` is released by `network_restored`; `auth_required` by `resume`.
- A job whose dependency is cancelled is cancelled. A job whose dependency failed waits, because the dependency can be resumed.
- An idempotency key is unique per module, workspace and job type. A completed or failed job keeps it, so finished work is not repeated and a failure is resumed. A cancelled job releases it, so the user can ask again; while a running job is only flagged for cancellation it still holds the key, and enqueueing it fails with `CancelPending` so that the request is not silently lost. Enqueueing an existing key returns the first job unchanged.
- The outbox stores a versioned envelope with a publisher-chosen event ID, unique within its workspace and source module. The inbox holds one row per consumer and event, and that row changes in the same transaction as the consumer's effect. A delivery becomes a dead letter at once on a permanent error, otherwise after 10 attempts.
- The clock is a parameter. A delivery is due by the host clock at publication; `occurred_at` is only data.
- Only `payload_ref` and `checkpoint` are stored, each at most 512 characters, and a failure is stored as a class, never as a message.

## Consequences

- Local effects written through `deliver_next` apply once across a process kill. That is atomicity, not a claim about power loss. A consumer that records what it has seen must key it by workspace, module and event ID. External side effects can repeat: a job that calls a service needs the provider's idempotency key, or reconciliation and user confirmation.
- A handler runs on the database writer thread, so it must be short. Slow or external work is a job, not a consumer.
- Events have no ordering guarantee once one is retried.
- A consumer added later does not receive earlier events.
- A cancelled job is reclaimed when its lease expires, which releases its key even if a stalled worker is still doing external work. Fencing protects only the database. A handler with external effects must make the service reject a superseded attempt, or use an idempotency key or reconciliation.
- The version 1 schema was edited before any release. Development databases created by earlier commits are unsupported.
- Leases use wall-clock time. A large forward jump expires leases early; a backward jump delays recovery.
- Completed jobs and delivered events are never purged. A retention rule is needed before release.
- One process per profile runs workers. `Profile` enforces that with a file lock.

## What would reverse this

Measured writer contention from job bookkeeping, or a requirement to run workers in several processes.
