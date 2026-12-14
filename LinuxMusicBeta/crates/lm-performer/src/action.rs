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

/// A sorted queue of at most `CAP` actions. Pushing keeps it sorted by `at`, and an action with the same time as
/// those queued before it comes after them (the order of the plan is the order of the decisions).
#[derive(Clone, Debug)]
pub struct ActionQueue<A: Copy, const CAP: usize> {
    slots: [Option<Action<A>>; CAP],
    len: usize,
}

impl<A: Copy, const CAP: usize> Default for ActionQueue<A, CAP> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: Copy, const CAP: usize> ActionQueue<A, CAP> {
    /// An empty queue. This is the only place the queue's storage is made.
    pub fn new() -> Self {
        Self { slots: [None; CAP], len: 0 }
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

    /// Queue an action in time order. Fails, changing nothing, when the queue is full.
    pub fn push(&mut self, a: Action<A>) -> Result<(), QueueFull> {
        if self.len == CAP {
            return Err(QueueFull);
        }
        let at = a.at;
        let pos = self.slots[..self.len].partition_point(|s| matches!(s, Some(x) if x.at <= at));
        self.slots[pos..=self.len].rotate_right(1);
        self.slots[pos] = Some(a);
        self.len += 1;
        Ok(())
    }

    /// The earliest queued action, without taking it.
    pub fn peek(&self) -> Option<&Action<A>> {
        self.slots.first()?.as_ref().filter(|_| self.len > 0)
    }

    /// Take the earliest action if it is due at or before `now`.
    pub fn pop_due(&mut self, now: SampleTime) -> Option<Action<A>> {
        if self.len == 0 {
            return None;
        }
        let first = self.slots.first().copied().flatten()?;
        if first.at > now {
            return None;
        }
        self.slots[..self.len].rotate_left(1);
        self.len -= 1;
        self.slots[self.len] = None;
        Some(first)
    }

    /// Forget everything queued (a seek, a stop: the actions of notes that will not start are void).
    pub fn clear(&mut self) {
        self.slots[..self.len].fill(None);
        self.len = 0;
    }

    /// The queued actions in time order.
    pub fn iter(&self) -> impl Iterator<Item = &Action<A>> {
        self.slots[..self.len].iter().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum K {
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
}
