//! Real-time collaboration model (P11.6, partial): transaction-based sync of entities.
//!
//! The decision is in ADR-0014. This is an operation-based, last-writer-wins store:
//!
//! - An entity is a value of any type `T`, or a tombstone once erased. Each entity is an
//!   independent register, so edits to different entities never conflict.
//! - Every change is an [`Op`] with a unique [`OpId`] (a Lamport clock and a replica id) and the
//!   [`OpId`] the author had seen for that entity (`base`). The highest `OpId` wins.
//! - A replica edits inside a [`Transaction`]. Commit applies the changes locally and returns the
//!   ops to send. Abort (dropping the transaction) changes nothing.
//! - Ops may arrive in any order and more than once. An op waits in a pending list until the op
//!   it is based on has been applied, so the final state does not depend on delivery order.
//! - A change that was made without seeing the current value, and so was not based on it, is
//!   recorded as a [`Conflict`] on the replica that resolves it. The losing value is kept there.
//!
//! Not done: the drawing application does not use this yet, there is no network transport, and
//! the op log is never pruned, so it grows with the session. Only the value types are generic;
//! mapping database handles to entities is left to the caller.

use std::collections::{BTreeMap, BTreeSet};

/// A position in the history: a Lamport clock value and the replica that made the op. Unique
/// across the system, because a replica never reuses a clock value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpId {
    /// The Lamport clock value.
    pub clock: u64,
    /// The replica that made the op. It breaks ties between equal clock values.
    pub replica: u32,
}

/// The identity of an entity: the replica that created it and a sequence number from that replica.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId {
    /// The replica that created the entity.
    pub replica: u32,
    /// The sequence number on that replica.
    pub seq: u64,
}

/// What an op does to its entity.
#[derive(Debug, Clone, PartialEq)]
pub enum Change<T> {
    /// Sets the value, creating the entity if needed.
    Put(T),
    /// Removes the value. The entity keeps a tombstone so a late edit can be ordered against it.
    Erase,
}

/// One change to one entity, as sent between replicas.
#[derive(Debug, Clone, PartialEq)]
pub struct Op<T> {
    /// The entity changed.
    pub entity: EntityId,
    /// The unique position of this op.
    pub at: OpId,
    /// The op the author had seen for this entity, or `None` for a new entity.
    pub base: Option<OpId>,
    /// The change.
    pub change: Change<T>,
}

/// A change that lost to a concurrent one and was discarded on this replica.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict<T> {
    /// The entity both changes touched.
    pub entity: EntityId,
    /// The op whose value is now in place.
    pub kept: OpId,
    /// The op whose change was discarded.
    pub lost: OpId,
    /// The discarded change, so the user can review it.
    pub lost_change: Change<T>,
}

/// Why a local edit was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    /// The entity does not exist, or it has been erased.
    NoSuchEntity(EntityId),
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SyncError::NoSuchEntity(e) => {
                write!(f, "no live entity {}.{}", e.replica, e.seq)
            }
        }
    }
}

impl std::error::Error for SyncError {}

struct Entry<T> {
    at: OpId,
    change: Change<T>,
}

/// A replica's copy of the shared entities.
pub struct SyncDoc<T> {
    replica: u32,
    clock: u64,
    next_seq: u64,
    entries: BTreeMap<EntityId, Entry<T>>,
    seen: BTreeMap<EntityId, BTreeSet<OpId>>,
    pending: Vec<Op<T>>,
    log: Vec<Op<T>>,
    conflicts: Vec<Conflict<T>>,
}

impl<T: Clone> SyncDoc<T> {
    /// An empty replica with this id. Each replica in a session needs its own id.
    #[must_use]
    pub fn new(replica: u32) -> Self {
        Self {
            replica,
            clock: 0,
            next_seq: 0,
            entries: BTreeMap::new(),
            seen: BTreeMap::new(),
            pending: Vec::new(),
            log: Vec::new(),
            conflicts: Vec::new(),
        }
    }

    /// This replica's id.
    #[must_use]
    pub fn replica(&self) -> u32 {
        self.replica
    }

    /// The current value of an entity, or `None` if it does not exist or was erased.
    #[must_use]
    pub fn get(&self, entity: EntityId) -> Option<&T> {
        match self.entries.get(&entity)?.change {
            Change::Put(ref v) => Some(v),
            Change::Erase => None,
        }
    }

    /// Every entity with a live value, in id order.
    #[must_use]
    pub fn live_ids(&self) -> Vec<EntityId> {
        self.entries
            .iter()
            .filter(|(_, e)| matches!(e.change, Change::Put(_)))
            .map(|(id, _)| *id)
            .collect()
    }

    /// The full state, tombstones included: for each entity, its winning op and change. Two
    /// replicas that have applied the same ops have equal snapshots.
    #[must_use]
    pub fn snapshot(&self) -> BTreeMap<EntityId, (OpId, Change<T>)> {
        self.entries
            .iter()
            .map(|(id, e)| (*id, (e.at, e.change.clone())))
            .collect()
    }

    /// Conflicts recorded on this replica, oldest first.
    #[must_use]
    pub fn conflicts(&self) -> &[Conflict<T>] {
        &self.conflicts
    }

    /// Takes and clears the recorded conflicts, after the user has seen them.
    pub fn take_conflicts(&mut self) -> Vec<Conflict<T>> {
        std::mem::take(&mut self.conflicts)
    }

    /// Every op applied on this replica, in the order applied. Replaying this log on a new
    /// replica brings it to the same state, even if the ops are replayed in another order.
    #[must_use]
    pub fn log(&self) -> &[Op<T>] {
        &self.log
    }

    /// The number of ops waiting for an op they are based on.
    #[must_use]
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Starts a local transaction. Its changes take effect on [`Transaction::commit`].
    pub fn begin(&mut self) -> Transaction<'_, T> {
        Transaction {
            doc: self,
            shadow: BTreeMap::new(),
            staged: Vec::new(),
        }
    }

    /// Receives an op from another replica. Returns how many ops were applied, which includes
    /// ops that were waiting on this one. Duplicates are ignored.
    pub fn receive(&mut self, op: Op<T>) -> usize {
        self.clock = self.clock.max(op.at.clock);
        if self.is_seen(op.entity, op.at) || self.pending.iter().any(|p| p.at == op.at) {
            return 0;
        }
        self.pending.push(op);
        let mut applied = 0;
        while let Some(i) = self.pending.iter().position(|p| self.is_ready(p)) {
            let op = self.pending.swap_remove(i);
            self.install(op);
            applied += 1;
        }
        applied
    }

    /// Receives several ops, in any order. Returns how many were applied.
    pub fn replay(&mut self, ops: impl IntoIterator<Item = Op<T>>) -> usize {
        ops.into_iter().map(|op| self.receive(op)).sum()
    }

    fn is_seen(&self, entity: EntityId, at: OpId) -> bool {
        self.seen.get(&entity).is_some_and(|s| s.contains(&at))
    }

    fn is_ready(&self, op: &Op<T>) -> bool {
        match op.base {
            None => true,
            Some(base) => self.is_seen(op.entity, base),
        }
    }

    fn install(&mut self, op: Op<T>) {
        self.seen.entry(op.entity).or_default().insert(op.at);
        self.log.push(op.clone());
        match self.entries.get(&op.entity) {
            None => {
                self.entries.insert(
                    op.entity,
                    Entry {
                        at: op.at,
                        change: op.change,
                    },
                );
            }
            Some(cur) => {
                let concurrent = op.base != Some(cur.at);
                let cur_at = cur.at;
                if op.at > cur_at {
                    let cur_change = cur.change.clone();
                    if concurrent {
                        self.conflicts.push(Conflict {
                            entity: op.entity,
                            kept: op.at,
                            lost: cur_at,
                            lost_change: cur_change,
                        });
                    }
                    self.entries.insert(
                        op.entity,
                        Entry {
                            at: op.at,
                            change: op.change,
                        },
                    );
                } else if concurrent {
                    self.conflicts.push(Conflict {
                        entity: op.entity,
                        kept: cur_at,
                        lost: op.at,
                        lost_change: op.change,
                    });
                }
            }
        }
    }
}

/// A batch of local edits made together. Nothing changes until [`Transaction::commit`].
pub struct Transaction<'a, T> {
    doc: &'a mut SyncDoc<T>,
    /// The position each entity will have once the staged ops are applied:
    /// `(at, is_live)`.
    shadow: BTreeMap<EntityId, (OpId, bool)>,
    staged: Vec<Op<T>>,
}

impl<T: Clone> Transaction<'_, T> {
    /// Creates an entity with a value. Returns its id.
    pub fn create(&mut self, value: T) -> EntityId {
        let entity = EntityId {
            replica: self.doc.replica,
            seq: self.doc.next_seq,
        };
        self.doc.next_seq += 1;
        let at = self.stamp();
        self.shadow.insert(entity, (at, true));
        self.staged.push(Op {
            entity,
            at,
            base: None,
            change: Change::Put(value),
        });
        entity
    }

    /// Sets the value of a live entity.
    ///
    /// # Errors
    /// [`SyncError::NoSuchEntity`] if the entity does not exist or was erased.
    pub fn put(&mut self, entity: EntityId, value: T) -> Result<(), SyncError> {
        self.stage(entity, Change::Put(value))
    }

    /// Erases a live entity.
    ///
    /// # Errors
    /// [`SyncError::NoSuchEntity`] if the entity does not exist or was already erased.
    pub fn erase(&mut self, entity: EntityId) -> Result<(), SyncError> {
        self.stage(entity, Change::Erase)
    }

    /// Applies the staged changes to this replica and returns the ops to send to the others.
    pub fn commit(self) -> Vec<Op<T>> {
        let Transaction { doc, staged, .. } = self;
        for op in &staged {
            doc.install(op.clone());
        }
        staged
    }

    fn stage(&mut self, entity: EntityId, change: Change<T>) -> Result<(), SyncError> {
        let (base_at, live) = match self.shadow.get(&entity) {
            Some(&(at, live)) => (at, live),
            None => match self.doc.entries.get(&entity) {
                Some(e) => (e.at, matches!(e.change, Change::Put(_))),
                None => return Err(SyncError::NoSuchEntity(entity)),
            },
        };
        if !live {
            return Err(SyncError::NoSuchEntity(entity));
        }
        let at = self.stamp();
        self.shadow
            .insert(entity, (at, matches!(change, Change::Put(_))));
        self.staged.push(Op {
            entity,
            at,
            base: Some(base_at),
            change,
        });
        Ok(())
    }

    fn stamp(&mut self) -> OpId {
        self.doc.clock += 1;
        OpId {
            clock: self.doc.clock,
            replica: self.doc.replica,
        }
    }
}
