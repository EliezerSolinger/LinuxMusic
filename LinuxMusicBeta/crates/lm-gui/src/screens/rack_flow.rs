//! The effects rack's grid, as pure functions. The rack is four columns wide; the chain's order is the layout: the
//! units fill a row from the left, in the signal's order, and one that does not fit in what is left of the row
//! starts the next. Dragging a unit drops it before or after the unit nearest the pointer.

/// The rack's columns
pub const COLUMNS: u8 = 4;

/// A unit in its cells: the chain's `index`, the first column it takes and how many it takes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub index: usize,
    pub col: u8,
    pub cols: u8,
}

/// Which of a row's two ears holds a unit's bypass light and button of its whole panel: the one it touches (a unit
/// that touches both has the light on the left and the button on the right); a unit between others has neither,
/// and wears them on its faceplate's corner
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Home {
    Left,
    Right,
    Both,
    Inside,
}

impl Placed {
    pub fn home(self) -> Home {
        match (self.col == 0, self.col + self.cols == COLUMNS) {
            (true, true) => Home::Both,
            (true, false) => Home::Left,
            (false, true) => Home::Right,
            (false, false) => Home::Inside,
        }
    }
}

/// The rows of the chain whose units take `cols[i]` columns: a unit that does not fit in the row's leftover starts
/// the next row (the leftover cells stay empty); a width past the rack's is taken as the whole row
pub fn flow(cols: &[u8]) -> Vec<Vec<Placed>> {
    let mut rows: Vec<Vec<Placed>> = Vec::new();
    let mut used = COLUMNS;
    for (index, &c) in cols.iter().enumerate() {
        let c = c.clamp(1, COLUMNS);
        if used + c > COLUMNS {
            rows.push(Vec::new());
            used = 0;
        }
        rows.last_mut().expect("a row").push(Placed { index, col: used, cols: c });
        used += c;
    }
    rows
}

/// A rectangle on the screen
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn distance(self, p: (f32, f32)) -> f32 {
        let dx = (self.x - p.0).max(p.0 - (self.x + self.w)).max(0.0);
        let dy = (self.y - p.1).max(p.1 - (self.y + self.h)).max(0.0);
        dx.hypot(dy)
    }
}

/// Where a dragged unit would go: before or after the unit at `item` (the chain's index)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub item: usize,
    pub after: bool,
}

/// The slot the pointer is at: the unit nearest it (the one it is on, else the nearest across the empty cells and
/// the gaps), the left or the right half of it; a unit that takes the whole row (a card, a full unit) has the
/// halves above and below, since nothing can sit beside it. `slots` are the units in the chain's order, with their
/// rectangles and whether each takes the whole row; `None` for an empty rack
pub fn drop_slot(slots: &[(Rect, bool)], p: (f32, f32)) -> Option<Slot> {
    let (item, (r, wide)) = slots
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.0.distance(p).total_cmp(&b.1.0.distance(p)))?;
    let after = if *wide { p.1 > r.y + r.h / 2.0 } else { p.0 > r.x + r.w / 2.0 };
    Some(Slot { item, after })
}

/// The dragged unit's place in the chain once moved to `slot` (the chain without it, then inserted: the index
/// `EditOp::Move` takes); `None` when that is where it already is
pub fn target_index(from: usize, slot: Slot) -> Option<usize> {
    if slot.item == from {
        return None;
    }
    let at = slot.item + usize::from(slot.after);
    let to = if at > from { at - 1 } else { at };
    (to != from).then_some(to)
}

/// The insertion marker's bar for `slot`: its rectangle (`thick` wide) on the unit's edge, and whether it is
/// vertical (beside a unit) or horizontal (above or below one that takes the whole row)
pub fn marker(r: Rect, wide: bool, after: bool, thick: f32) -> (Rect, bool) {
    if wide {
        let y = if after { r.y + r.h } else { r.y };
        (Rect { x: r.x, y: y - thick / 2.0, w: r.w, h: thick }, false)
    } else {
        let x = if after { r.x + r.w } else { r.x };
        (Rect { x: x - thick / 2.0, y: r.y, w: thick, h: r.h }, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(rows: &[Vec<Placed>]) -> Vec<Vec<(usize, u8, u8)>> {
        rows.iter().map(|r| r.iter().map(|p| (p.index, p.col, p.cols)).collect()).collect()
    }

    /// The flow for a mix of widths: rows fill left to right; a unit that does not fit starts the next row
    #[test]
    fn flow_for_a_mix_of_widths() {
        // quarter, half, quarter | three-quarter | half, half | full | quarter, three-quarter
        let rows = flow(&[1, 2, 1, 3, 2, 2, 4, 1, 3]);
        assert_eq!(
            cells(&rows),
            vec![
                vec![(0, 0, 1), (1, 1, 2), (2, 3, 1)],
                vec![(3, 0, 3)],
                vec![(4, 0, 2), (5, 2, 2)],
                vec![(6, 0, 4)],
                vec![(7, 0, 1), (8, 1, 3)],
            ]
        );
        // a half that does not fit in the one cell left starts the next row
        assert_eq!(cells(&flow(&[3, 2, 1])), vec![vec![(0, 0, 3)], vec![(1, 0, 2), (2, 2, 1)]]);
        // no holes before the end of a row, whatever the widths
        for widths in [[1u8, 3, 2, 2, 4, 1], [3, 1, 1, 3, 2, 3]] {
            for row in flow(&widths) {
                let mut at = 0;
                for p in &row {
                    assert_eq!(p.col, at);
                    at += p.cols;
                }
                assert!(at <= COLUMNS);
            }
        }
        assert!(flow(&[]).is_empty());
    }

    #[test]
    fn ears_by_position() {
        let rows = flow(&[1, 2, 1, 4]);
        let homes: Vec<Home> = rows.iter().flatten().map(|p| p.home()).collect();
        assert_eq!(homes, vec![Home::Left, Home::Inside, Home::Right, Home::Both]);
    }

    #[test]
    fn drop_before_or_after_by_side() {
        // two halves side by side, a full unit under them
        let slots = [
            (Rect { x: 0.0, y: 0.0, w: 100.0, h: 50.0 }, false),
            (Rect { x: 100.0, y: 0.0, w: 100.0, h: 50.0 }, false),
            (Rect { x: 0.0, y: 50.0, w: 200.0, h: 50.0 }, true),
        ];
        assert_eq!(drop_slot(&slots, (20.0, 10.0)), Some(Slot { item: 0, after: false }));
        assert_eq!(drop_slot(&slots, (80.0, 10.0)), Some(Slot { item: 0, after: true }));
        assert_eq!(drop_slot(&slots, (180.0, 10.0)), Some(Slot { item: 1, after: true }));
        // the wide one: above or below its middle
        assert_eq!(drop_slot(&slots, (30.0, 60.0)), Some(Slot { item: 2, after: false }));
        assert_eq!(drop_slot(&slots, (30.0, 90.0)), Some(Slot { item: 2, after: true }));
        // outside: past the right of the first row, past the bottom of the rack
        assert_eq!(drop_slot(&slots, (400.0, 10.0)), Some(Slot { item: 1, after: true }));
        assert_eq!(drop_slot(&slots, (30.0, 400.0)), Some(Slot { item: 2, after: true }));
        assert_eq!(drop_slot(&[], (0.0, 0.0)), None);
    }

    #[test]
    fn where_the_unit_lands() {
        // moving item 1 of 4 after item 3 lands at the end (index 3 of the chain without it)
        assert_eq!(target_index(1, Slot { item: 3, after: true }), Some(3));
        assert_eq!(target_index(1, Slot { item: 3, after: false }), Some(2));
        // moving item 3 before item 0
        assert_eq!(target_index(3, Slot { item: 0, after: false }), Some(0));
        assert_eq!(target_index(3, Slot { item: 0, after: true }), Some(1));
        // where it already is
        assert_eq!(target_index(2, Slot { item: 2, after: true }), None);
        assert_eq!(target_index(2, Slot { item: 1, after: true }), None);
        assert_eq!(target_index(2, Slot { item: 3, after: false }), None);
    }

    #[test]
    fn marker_bars() {
        let r = Rect { x: 10.0, y: 20.0, w: 100.0, h: 50.0 };
        let (m, vertical) = marker(r, false, true, 4.0);
        assert!(vertical);
        assert_eq!(m, Rect { x: 108.0, y: 20.0, w: 4.0, h: 50.0 });
        let (m, vertical) = marker(r, true, false, 4.0);
        assert!(!vertical);
        assert_eq!(m, Rect { x: 10.0, y: 18.0, w: 100.0, h: 4.0 });
    }
}
