//! Alignment helpers. Pure logic on canvas rectangles: no IO, so it is testable without a compositor.

use crate::model::Rect;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Tidy {
    Row,
    Column,
    Grid,
}

/// The nearest shift (at most `dist` px) that lines one edge of `r` up with an edge of `other`, or sits
/// `gap` px away from it. Edges on the same axis only count when the rectangles overlap sideways within `dist`.
fn nearest(r: &Rect, others: &[Rect], dist: i32, gap: i32, horizontal: bool) -> Option<i32> {
    let (lo, hi, len) = if horizontal { (r.x, r.right(), r.w) } else { (r.y, r.bottom(), r.h) };
    let mut best: Option<i32> = None;
    for o in others {
        let touching = if horizontal { r.y < o.bottom() + dist && o.y < r.bottom() + dist } else { r.x < o.right() + dist && o.x < r.right() + dist };
        if !touching { continue; }
        let (olo, ohi) = if horizontal { (o.x, o.right()) } else { (o.y, o.bottom()) };
        for shift in [olo - lo, ohi - hi, ohi + gap - lo, olo - gap - hi, (olo + ohi) / 2 - (lo + len / 2)] {
            if shift.abs() <= dist && best.map_or(true, |b| shift.abs() < b.abs()) { best = Some(shift); }
        }
    }
    best
}

/// How far to move `r` so it lines up with its neighbours, or with the grid when nothing is close.
/// Zero for an axis that has nothing within reach.
pub fn snap(r: &Rect, others: &[Rect], dist: i32, gap: i32, grid: i32) -> (i32, i32) {
    let on_grid = |v: i32| if grid > 0 { let s = (v as f64 / grid as f64).round() as i32 * grid - v; if s.abs() <= dist { s } else { 0 } } else { 0 };
    let dx = nearest(r, others, dist, gap, true).unwrap_or_else(|| on_grid(r.x));
    let dy = nearest(r, others, dist, gap, false).unwrap_or_else(|| on_grid(r.y));
    (dx, dy)
}

/// New top-left corners, in the order given, that lay the rectangles out as a row, a column or a grid
/// starting where the group's top-left corner is now. Windows keep their order along the main axis.
pub fn tidy(rects: &[Rect], mode: Tidy, gap: i32) -> Vec<(i32, i32)> {
    if rects.is_empty() { return vec![]; }
    let (x0, y0) = (rects.iter().map(|r| r.x).min().unwrap(), rects.iter().map(|r| r.y).min().unwrap());
    let mut order: Vec<usize> = (0..rects.len()).collect();
    match mode {
        Tidy::Column => order.sort_by_key(|&i| (rects[i].y, rects[i].x)),
        _ => order.sort_by_key(|&i| (rects[i].x, rects[i].y)),
    }
    let per_row = match mode {
        Tidy::Row => rects.len(),
        Tidy::Column => 1,
        Tidy::Grid => (rects.len() as f64).sqrt().ceil() as usize,
    };
    let mut out = vec![(0, 0); rects.len()];
    let (mut x, mut y, mut row_h) = (x0, y0, 0);
    for (n, &i) in order.iter().enumerate() {
        if n > 0 && n % per_row == 0 { x = x0; y += row_h + gap; row_h = 0; }
        out[i] = (x, y);
        x += rects[i].w + gap;
        row_h = row_h.max(rects[i].h);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_to_a_neighbour_edge_with_a_gap() {
        let others = [Rect::new(0, 0, 400, 300)];
        // 8 px right of the neighbour's right edge, wanting a 12 px gap: move 4 px right.
        assert_eq!(snap(&Rect::new(408, 10, 200, 200), &others, 16, 12, 0), (4, -10));
    }

    #[test]
    fn far_windows_and_far_edges_are_left_alone() {
        let others = [Rect::new(0, 0, 400, 300)];
        assert_eq!(snap(&Rect::new(600, 500, 200, 200), &others, 16, 12, 0), (0, 0));
        // Level with the neighbour but 100 px beside it: not close enough to count as aligned with it.
        assert_eq!(snap(&Rect::new(500, 5, 200, 200), &others, 16, 12, 0), (0, 0));
    }

    #[test]
    fn grid_is_the_fallback_when_nothing_is_near() {
        assert_eq!(snap(&Rect::new(83, 203, 50, 50), &[], 16, 12, 40), (-3, -3));
        assert_eq!(snap(&Rect::new(110, 110, 50, 50), &[], 5, 12, 40), (0, 0));
    }

    #[test]
    fn row_keeps_order_and_adds_gaps() {
        let rects = [Rect::new(500, 90, 100, 50), Rect::new(10, 100, 200, 80)];
        assert_eq!(tidy(&rects, Tidy::Row, 10), vec![(220, 90), (10, 90)]);
    }

    #[test]
    fn column_stacks_by_height() {
        let rects = [Rect::new(0, 300, 100, 50), Rect::new(40, 0, 100, 80)];
        assert_eq!(tidy(&rects, Tidy::Column, 10), vec![(0, 90), (0, 0)]);
    }

    #[test]
    fn grid_wraps_after_the_square_root_of_the_count() {
        let rects: Vec<Rect> = (0..5).map(|i| Rect::new(i * 10, 0, 100, 50)).collect();
        let at = tidy(&rects, Tidy::Grid, 10);
        assert_eq!(at[2], (220, 0));
        assert_eq!(at[3], (0, 60));
    }
}
