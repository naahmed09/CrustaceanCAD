//! Concurrency tests for the collaboration model (P11.6, partial).
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use mcad_db::sync::{Change, EntityId, Op, SyncDoc, SyncError};

/// Sends every op from `from` to `to`, in the order given.
fn deliver(ops: Vec<Op<String>>, to: &mut SyncDoc<String>) {
    to.replay(ops);
}

fn pair() -> (SyncDoc<String>, SyncDoc<String>) {
    (SyncDoc::new(1), SyncDoc::new(2))
}

#[test]
fn edits_to_different_entities_merge_without_conflict() {
    let (mut a, mut b) = pair();
    let mut t = a.begin();
    let x = t.create("x0".to_string());
    let ops = t.commit();
    deliver(ops, &mut b);

    let mut ta = a.begin();
    let y = ta.create("y0".to_string());
    let ops_a = ta.commit();
    let mut tb = b.begin();
    let z = tb.create("z0".to_string());
    let ops_b = tb.commit();
    deliver(ops_b, &mut a);
    deliver(ops_a, &mut b);

    assert_eq!(a.snapshot(), b.snapshot());
    assert_eq!(a.get(x).map(String::as_str), Some("x0"));
    assert_eq!(a.get(y).map(String::as_str), Some("y0"));
    assert_eq!(a.get(z).map(String::as_str), Some("z0"));
    assert!(a.conflicts().is_empty());
    assert!(b.conflicts().is_empty());
}

#[test]
fn concurrent_puts_to_one_entity_converge_and_record_the_loser() {
    let (mut a, mut b) = pair();
    let mut t = a.begin();
    let e = t.create("base".to_string());
    deliver(t.commit(), &mut b);

    let mut ta = a.begin();
    ta.put(e, "from a".to_string()).expect("put a");
    let ops_a = ta.commit();
    let mut tb = b.begin();
    tb.put(e, "from b".to_string()).expect("put b");
    let ops_b = tb.commit();
    deliver(ops_b, &mut a);
    deliver(ops_a, &mut b);

    assert_eq!(a.snapshot(), b.snapshot());
    // Both edits had clock 2, so replica 2 breaks the tie and wins.
    assert_eq!(a.get(e).map(String::as_str), Some("from b"));
    assert_eq!(a.conflicts().len(), 1);
    assert_eq!(b.conflicts().len(), 1);
    let lost = &a.conflicts()[0];
    assert_eq!(lost.entity, e);
    assert_eq!(lost.lost_change, Change::Put("from a".to_string()));
}

#[test]
fn a_later_edit_based_on_the_current_value_is_not_a_conflict() {
    let (mut a, mut b) = pair();
    let mut t = a.begin();
    let e = t.create("v1".to_string());
    deliver(t.commit(), &mut b);
    let mut t = b.begin();
    t.put(e, "v2".to_string()).expect("put");
    deliver(t.commit(), &mut a);
    let mut t = a.begin();
    t.put(e, "v3".to_string()).expect("put");
    deliver(t.commit(), &mut b);
    assert_eq!(b.get(e).map(String::as_str), Some("v3"));
    assert!(a.conflicts().is_empty());
    assert!(b.conflicts().is_empty());
}

#[test]
fn erase_and_concurrent_edit_converge() {
    let (mut a, mut b) = pair();
    let mut t = a.begin();
    let e = t.create("base".to_string());
    deliver(t.commit(), &mut b);

    let mut ta = a.begin();
    ta.erase(e).expect("erase");
    let ops_a = ta.commit();
    let mut tb = b.begin();
    tb.put(e, "edited".to_string()).expect("put");
    let ops_b = tb.commit();
    deliver(ops_b, &mut a);
    deliver(ops_a, &mut b);

    assert_eq!(a.snapshot(), b.snapshot());
    assert_eq!(a.get(e), b.get(e));
}

#[test]
fn duplicate_delivery_changes_nothing() {
    let (mut a, mut b) = pair();
    let mut t = a.begin();
    let e = t.create("x".to_string());
    let ops = t.commit();
    deliver(ops.clone(), &mut b);
    deliver(ops.clone(), &mut b);
    assert_eq!(b.log().len(), 1);
    assert_eq!(b.replay(ops), 0);
    assert_eq!(b.get(e).map(String::as_str), Some("x"));
    assert_eq!(a.snapshot(), b.snapshot());
}

#[test]
fn an_edit_arriving_before_its_base_waits_and_causes_no_conflict() {
    let (mut a, mut b) = pair();
    let mut t = a.begin();
    let e = t.create("v1".to_string());
    let create = t.commit();
    let mut t = a.begin();
    t.put(e, "v2".to_string()).expect("put");
    let edit = t.commit();

    // The edit reaches b first. It must wait for the create.
    assert_eq!(b.replay(edit), 0);
    assert_eq!(b.pending_len(), 1);
    assert_eq!(b.replay(create), 2);
    assert_eq!(b.pending_len(), 0);
    assert_eq!(b.get(e).map(String::as_str), Some("v2"));
    assert!(b.conflicts().is_empty());
    assert_eq!(a.snapshot(), b.snapshot());
}

#[test]
fn an_aborted_transaction_changes_nothing() {
    let mut a: SyncDoc<String> = SyncDoc::new(1);
    let mut t = a.begin();
    let e = t.create("kept".to_string());
    t.commit();
    let before = a.snapshot();
    {
        let mut t = a.begin();
        t.put(e, "discarded".to_string()).expect("put");
        t.create("also discarded".to_string());
        // dropped without commit
    }
    assert_eq!(a.snapshot(), before);
    assert_eq!(a.get(e).map(String::as_str), Some("kept"));
    assert_eq!(a.log().len(), 1);
}

#[test]
fn editing_a_missing_or_erased_entity_is_refused() {
    let mut a: SyncDoc<String> = SyncDoc::new(1);
    let ghost = EntityId { replica: 9, seq: 0 };
    let mut t = a.begin();
    assert_eq!(
        t.put(ghost, "x".to_string()),
        Err(SyncError::NoSuchEntity(ghost))
    );
    let e = t.create("x".to_string());
    t.commit();
    let mut t = a.begin();
    t.erase(e).expect("erase");
    t.commit();
    let mut t = a.begin();
    assert_eq!(t.erase(e), Err(SyncError::NoSuchEntity(e)));
    assert_eq!(
        t.put(e, "again".to_string()),
        Err(SyncError::NoSuchEntity(e))
    );
    t.commit();
    assert_eq!(a.get(e), None);
    assert!(a.live_ids().is_empty());
}

#[test]
fn a_transaction_can_edit_what_it_just_created() {
    let mut a: SyncDoc<String> = SyncDoc::new(1);
    let mut t = a.begin();
    let e = t.create("one".to_string());
    t.put(e, "two".to_string()).expect("put");
    t.erase(e).expect("erase");
    let ops = t.commit();
    assert_eq!(ops.len(), 3);
    assert_eq!(a.get(e), None);
    let mut b: SyncDoc<String> = SyncDoc::new(2);
    b.replay(ops.into_iter().rev());
    assert_eq!(a.snapshot(), b.snapshot());
}

#[test]
fn a_fresh_replica_joins_by_replaying_the_log_in_reverse() {
    let mut a: SyncDoc<String> = SyncDoc::new(1);
    let mut t = a.begin();
    let e = t.create("v1".to_string());
    t.commit();
    for v in ["v2", "v3", "v4"] {
        let mut t = a.begin();
        t.put(e, v.to_string()).expect("put");
        t.commit();
    }
    let mut joiner: SyncDoc<String> = SyncDoc::new(3);
    let reversed: Vec<Op<String>> = a.log().iter().rev().cloned().collect();
    joiner.replay(reversed);
    assert_eq!(joiner.snapshot(), a.snapshot());
    assert_eq!(joiner.get(e).map(String::as_str), Some("v4"));
}

#[test]
fn take_conflicts_clears_the_record() {
    let (mut a, mut b) = pair();
    let mut t = a.begin();
    let e = t.create("base".to_string());
    deliver(t.commit(), &mut b);
    let mut ta = a.begin();
    ta.put(e, "a".to_string()).expect("put");
    let ops_a = ta.commit();
    let mut tb = b.begin();
    tb.put(e, "b".to_string()).expect("put");
    deliver(tb.commit(), &mut a);
    deliver(ops_a, &mut b);
    assert_eq!(a.take_conflicts().len(), 1);
    assert!(a.conflicts().is_empty());
}

/// A small deterministic generator, so the random test always runs the same way.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn random_sessions_converge_under_reordering_and_duplicates() {
    for seed in 1..=20u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut docs: Vec<SyncDoc<u32>> = (1..=3).map(SyncDoc::new).collect();
        // inbox[i] holds ops waiting to be delivered to replica i.
        let mut inbox: Vec<Vec<Op<u32>>> = vec![Vec::new(); 3];

        for step in 0..120u32 {
            let r = rng.below(3);
            let live = docs[r].live_ids();
            let mut t = docs[r].begin();
            match rng.below(4) {
                0 => {
                    t.create(step);
                }
                1 if !live.is_empty() => {
                    let e = live[rng.below(live.len())];
                    t.put(e, step).expect("live entity");
                }
                2 if !live.is_empty() => {
                    let e = live[rng.below(live.len())];
                    t.erase(e).expect("live entity");
                }
                _ => {
                    t.create(step);
                }
            }
            let ops = t.commit();
            for (other, q) in inbox.iter_mut().enumerate() {
                if other != r {
                    q.extend(ops.iter().cloned());
                    // Sometimes send a duplicate as well.
                    if rng.below(5) == 0 {
                        q.extend(ops.iter().cloned());
                    }
                }
            }
            // Deliver a few random ops from random inboxes, in random order.
            for _ in 0..rng.below(4) {
                let i = rng.below(3);
                if !inbox[i].is_empty() {
                    let k = rng.below(inbox[i].len());
                    let op = inbox[i].swap_remove(k);
                    docs[i].receive(op);
                }
            }
        }

        // Flush everything that is left.
        for i in 0..3 {
            while !inbox[i].is_empty() {
                let k = rng.below(inbox[i].len());
                let op = inbox[i].swap_remove(k);
                docs[i].receive(op);
            }
        }

        let first = docs[0].snapshot();
        assert_eq!(docs[1].snapshot(), first, "seed {seed}: replica 2 differs");
        assert_eq!(docs[2].snapshot(), first, "seed {seed}: replica 3 differs");
        for d in &docs {
            assert_eq!(d.pending_len(), 0, "seed {seed}: ops still waiting");
        }

        // A replica that joins late, by replaying the union of all logs in reverse, agrees too.
        let mut joiner: SyncDoc<u32> = SyncDoc::new(9);
        let mut all: Vec<Op<u32>> = docs.iter().flat_map(|d| d.log().iter().cloned()).collect();
        all.sort_by_key(|o| std::cmp::Reverse(o.at));
        all.dedup_by(|a, b| a.at == b.at);
        joiner.replay(all);
        assert_eq!(joiner.snapshot(), first, "seed {seed}: joiner differs");
    }
}
