//! Actions: the performer's output, time-stamped gestures in a fixed-capacity queue (section 2.2). The model pops the
//! ones due in each sub-block. The queue never allocates after construction: a full queue refuses the action and says
//! so, it never drops one silently (the caller counts it).

use crate::time::SampleTime;
use crate::vocab::NoteRef;

/// One gesture of a family's closed action enum, due at an absolute sample time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Action<A> {
    /// When the gesture happens. May be before the note's written start (an early note) or after (a late one).
    pub at: SampleTime,
    /// The element the gesture acts on: a string index, a key index, ...
    pub element: u8,
    /// The written note this gesture belongs to, `None` for a live note or a gesture of no note.
    pub note: Option<NoteRef>,
    /// What happens.
    pub kind: A,
}

/// The queue is full: the action was not queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueFull;

/// A time-sorted ring of at most `CAP` actions, stored in a plain array (no `Option` per slot).
///
/// * `pop_due`, `peek` and `clear` are O(1).
/// * `push` finds its place by binary search (O(log n)) and moves only the actions after it. Actions arrive mostly in
///   time order, so the usual push appends and moves nothing.
/// * Ties keep insertion order: an action with the same time as those queued before it comes after them (the order of
///   the plan is the order of the decisions).
///
/// The slots of the empty part of the ring hold stale copies; they are never read.
#[derive(Clone, Debug)]
pub struct ActionQueue<A: Copy + Default, const CAP: usize> {
    slots: [Action<A>; CAP],
    /// Index of the earliest action in `slots`.
    head: usize,
    len: usize,
}

impl<A: Copy + Default, const CAP: usize> Default for ActionQueue<A, CAP> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: Copy + Default, const CAP: usize> ActionQueue<A, CAP> {
    /// An empty queue. This is the only place the queue's storage is made.
    pub fn new() -> Self {
        let filler = Action { at: 0, element: 0, note: None, kind: A::default() };
        Self { slots: [filler; CAP], head: 0, len: 0 }
    }

    /// The capacity, fixed at compile time.
    pub const fn capacity(&self) -> usize {
        CAP
    }

    /// How many actions are queued.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether nothing is queued.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The slot of the `i`-th action in time order (`i < CAP`, so the ring index needs one wrap at most).
    fn slot(&self, i: usize) -> usize {
        let j = self.head + i;
        if j >= CAP { j - CAP } else { j }
    }

    /// Queue an action in time order. Fails, changing nothing, when the queue is full.
    pub fn push(&mut self, a: Action<A>) -> Result<(), QueueFull> {
        if self.len == CAP {
            return Err(QueueFull);
        }
        // the first position whose action is later than `a` (equal times stay in front of `a`)
        let (mut lo, mut hi) = (0usize, self.len);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.slots[self.slot(mid)].at <= a.at {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let mut i = self.len;
        while i > lo {
            let from = self.slot(i - 1);
            let to = self.slot(i);
            self.slots[to] = self.slots[from];
            i -= 1;
        }
        let at = self.slot(lo);
        self.slots[at] = a;
        self.len += 1;
        Ok(())
    }

    /// The earliest queued action, without taking it.
    pub fn peek(&self) -> Option<&Action<A>> {
        (self.len > 0).then(|| &self.slots[self.head])
    }

    /// Take the earliest action if it is due at or before `now`.
    pub fn pop_due(&mut self, now: SampleTime) -> Option<Action<A>> {
        let first = *self.peek()?;
        if first.at > now {
            return None;
        }
        self.head = self.slot(1);
        self.len -= 1;
        Some(first)
    }

    /// Forget everything queued (a seek, a stop: the actions of notes that will not start are void).
    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    /// The queued actions in time order.
    pub fn iter(&self) -> impl Iterator<Item = &Action<A>> + '_ {
        (0..self.len).map(move |i| &self.slots[self.slot(i)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Default)]
    enum K {
        #[default]
        A,
        B,
    }

    fn act(at: SampleTime, element: u8, kind: K) -> Action<K> {
        Action { at, element, note: None, kind }
    }

    #[test]
    fn the_queue_keeps_time_order_and_ties_keep_insertion_order() {
        let mut q: ActionQueue<K, 8> = ActionQueue::new();
        q.push(act(30, 0, K::A)).unwrap();
        q.push(act(10, 1, K::A)).unwrap();
        q.push(act(30, 2, K::B)).unwrap();
        q.push(act(-5, 3, K::B)).unwrap();
        q.push(act(10, 4, K::A)).unwrap();
        let order: Vec<(SampleTime, u8)> = q.iter().map(|a| (a.at, a.element)).collect();
        assert_eq!(order, vec![(-5, 3), (10, 1), (10, 4), (30, 0), (30, 2)]);
    }

    #[test]
    fn pop_due_takes_only_what_is_due_in_order() {
        let mut q: ActionQueue<K, 4> = ActionQueue::new();
        q.push(act(10, 0, K::A)).unwrap();
        q.push(act(20, 1, K::B)).unwrap();
        assert_eq!(q.pop_due(5), None, "nothing due before 10");
        assert_eq!(q.peek().map(|a| a.at), Some(10));
        assert_eq!(q.pop_due(10).map(|a| a.element), Some(0));
        assert_eq!(q.pop_due(10), None, "20 is not due at 10");
        assert_eq!(q.len(), 1);
        assert_eq!(q.pop_due(100).map(|a| a.element), Some(1));
        assert!(q.is_empty() && q.pop_due(100).is_none());
    }

    #[test]
    fn the_queue_is_bounded_and_refuses_without_changing() {
        const CAP: usize = 3;
        let mut q: ActionQueue<K, CAP> = ActionQueue::new();
        assert_eq!(q.capacity(), CAP);
        for t in [5, 1, 3] {
            q.push(act(t, 0, K::A)).unwrap();
        }
        let before: Vec<SampleTime> = q.iter().map(|a| a.at).collect();
        assert_eq!(q.push(act(0, 9, K::B)), Err(QueueFull), "a full queue refuses, even an earlier action");
        let after: Vec<SampleTime> = q.iter().map(|a| a.at).collect();
        assert_eq!(before, after);
        assert_eq!(q.len(), CAP);
        // popping frees a slot again
        assert!(q.pop_due(1).is_some());
        assert!(q.push(act(0, 9, K::B)).is_ok());
    }

    #[test]
    fn a_zero_capacity_queue_refuses_everything() {
        let mut q: ActionQueue<K, 0> = ActionQueue::new();
        assert_eq!(q.push(act(0, 0, K::A)), Err(QueueFull));
        assert_eq!(q.pop_due(i64::MAX), None);
        assert!(q.peek().is_none());
    }

    #[test]
    fn clear_forgets_everything_and_the_queue_is_reusable() {
        let mut q: ActionQueue<K, 4> = ActionQueue::new();
        q.push(act(1, 0, K::A)).unwrap();
        q.push(act(2, 0, K::B)).unwrap();
        q.clear();
        assert!(q.is_empty() && q.iter().next().is_none());
        q.push(act(7, 1, K::B)).unwrap();
        assert_eq!(q.pop_due(7).map(|a| a.at), Some(7));
    }

    #[test]
    fn a_note_reference_travels_with_its_action() {
        let mut q: ActionQueue<K, 2> = ActionQueue::new();
        q.push(Action { at: 4, element: 2, note: Some(NoteRef(77)), kind: K::A }).unwrap();
        assert_eq!(q.pop_due(4).and_then(|a| a.note), Some(NoteRef(77)));
    }

    #[test]
    fn a_stress_run_matches_a_plain_sorted_list() {
        // 200 000 random operations against a reference list kept by insertion (the order contract is the spec)
        const CAP: usize = 64;
        let mut q: ActionQueue<K, CAP> = ActionQueue::new();
        let mut reference: Vec<(SampleTime, u8)> = Vec::new();
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut now: SampleTime = 0;
        let mut counter = 0u8;
        for _ in 0..200_000 {
            let r = next();
            if r % 3 != 0 {
                let at = now + (next() % 40) as SampleTime - 10;
                counter = counter.wrapping_add(1);
                let full = reference.len() == CAP;
                let res = q.push(act(at, counter, K::A));
                assert_eq!(res.is_err(), full);
                if !full {
                    let pos = reference.partition_point(|&(t, _)| t <= at);
                    reference.insert(pos, (at, counter));
                }
            } else {
                now += (next() % 8) as SampleTime;
                let due = reference.first().is_some_and(|&(t, _)| t <= now);
                let got = q.pop_due(now);
                assert_eq!(got.is_some(), due);
                if due {
                    let (t, e) = reference.remove(0);
                    let g = got.unwrap();
                    assert_eq!((g.at, g.element), (t, e));
                }
            }
            assert_eq!(q.len(), reference.len());
            assert_eq!(q.peek().map(|a| a.at), reference.first().map(|&(t, _)| t));
        }
        let all: Vec<(SampleTime, u8)> = q.iter().map(|a| (a.at, a.element)).collect();
        assert_eq!(all, reference);
    }

    #[test]
    fn the_ring_wraps_without_losing_order() {
        let mut q: ActionQueue<K, 4> = ActionQueue::new();
        for t in 0..40 {
            q.push(act(t, 0, K::A)).unwrap();
            assert_eq!(q.pop_due(t).map(|a| a.at), Some(t));
        }
        assert!(q.is_empty());
        for t in [3, 1, 2, 0] {
            q.push(act(t + 100, t as u8, K::B)).unwrap();
        }
        let order: Vec<SampleTime> = q.iter().map(|a| a.at).collect();
        assert_eq!(order, vec![100, 101, 102, 103]);
    }
}
