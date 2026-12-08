# ADR-0014: Collaboration sync: own last-writer-wins op store, not OT or a CRDT library

Status: accepted (2026-12-08)

## Context
P11.6 needs real-time collaboration: several people edit one drawing and their changes merge. The plan asks for transaction-based sync, with CRDT or OT chosen by a spike. The workspace must stay on the license allowlist (ADR-0005), and the code must be safe Rust with no `unsafe` outside the platform layer.

Options considered:
- **Operational transformation (OT).** Needs a transform function for every pair of operation kinds, and the rules are easy to get subtly wrong. It also needs a central server or careful ordering. The drawing has many object kinds, so the pair count is large.
- **A CRDT library.** Permissively licensed Rust CRDT crates exist. Each adds a dependency tree and a data model we would have to map our handles onto, and each would need its own license check before use.
- **Our own state-based or op-based register store.** Each entity is a last-writer-wins register. Operations carry Lamport ids and a causal base. It is small enough to test exhaustively.

## Decision
Write our own op-based last-writer-wins store in `mcad-db::sync`, with no new dependency. Specifically:

1. Each entity is an independent register. Its value is a `Put` or an `Erase` tombstone. Edits to different entities never conflict, which covers most real drawing edits.
2. Every op has a unique `OpId` (Lamport clock, replica id). The highest `OpId` wins.
3. Each op records the `OpId` its author had seen (`base`). An op waits until its base has been applied (causal delivery per entity). Final state therefore does not depend on arrival order, and duplicates are ignored.
4. A change that was made without seeing the current value is recorded as a `Conflict` with the discarded value, so the user can review it. Nothing is lost silently.
5. Edits go through a `Transaction`: commit applies and returns the ops to send, and dropping it changes nothing.

## Consequences
- Two people editing the same entity at once do not merge their edits. One wins and the other is kept in the conflict list. A field-level or geometry-level merge would be needed to do better, and that is future work.
- The op log is never pruned. A new replica joins by replaying the log, which grows with the session. Compaction needs a snapshot protocol, which is not built.
- Causal delivery is tracked per entity only. Cross-entity ordering (for example, one transaction that creates two entities) is not enforced. The model does not need it, because each register is independent.
- Conflict logs are kept per replica. Two replicas that receive the same ops end with equal state, but their conflict lists can differ if the ops arrive in another order.
- No network transport, no presence, no undo across replicas. The drawing application is not connected yet.
- The choice can be revisited if field-level merging is needed. Replacing the register type with a CRDT is contained in `mcad-db::sync`.
