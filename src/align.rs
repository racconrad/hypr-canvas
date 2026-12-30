//! Alignment and auto-arrange helpers. Pure logic on canvas rectangles: no IO, testable without a compositor.

use crate::model::Rect;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Tidy {
    Row,
    Column,
    Grid,
    Pack,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// Visual alignment line in canvas coordinates (`axis == Vertical` is an x = `pos` vertical line).
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Guide {
    pub axis: Axis,
    pub pos: i32,
    pub start: i32,
    pub end: i32,
}

/// The nearest shift (at most `dist` px) that lines one edge or center of `r` up with `other`, or sits
/// `gap` px away from it. Edge/center alignment works across nearby rows/columns; gap adjacency requires sideways overlap.
fn nearest(r: &Rect, others: &[Rect], dist: i32, gap: i32, horizontal: bool) -> Option<(i32, Guide)> {
    let (lo, hi, len) = if horizontal { (r.x, r.right(), r.w) } else { (r.y, r.bottom(), r.h) };
    let mut best: Option<(i32, Guide)> = None;
    for o in others {
        let overlap_side = if horizontal {
            r.y < o.bottom() + dist * 2 && o.y < r.bottom() + dist * 2
        } else {
            r.x < o.right() + dist * 2 && o.x < r.right() + dist * 2
        };
        let near_side = if horizontal {
            r.y < o.bottom() + dist * 12 && o.y < r.bottom() + dist * 12
        } else {
            r.x < o.right() + dist * 12 && o.x < r.right() + dist * 12
        };
        if !near_side { continue; }
        let (olo, ohi) = if horizontal { (o.x, o.right()) } else { (o.y, o.bottom()) };
        let (span_lo, span_hi) = if horizontal {
            (r.y.min(o.y), r.bottom().max(o.bottom()))
        } else {
            (r.x.min(o.x), r.right().max(o.right()))
        };
        let axis = if horizontal { Axis::Vertical } else { Axis::Horizontal };
        let align_candidates = [
            (olo - lo, olo),
            (ohi - hi, ohi),
            ((olo + ohi) / 2 - (lo + len / 2), (olo + ohi) / 2),
        ];
        for (shift, line_pos) in align_candidates {
            if shift.abs() <= dist && best.map_or(true, |(b, _)| shift.abs() < b.abs()) {
                best = Some((shift, Guide { axis, pos: line_pos, start: span_lo, end: span_hi }));
            }
        }
        if overlap_side {
            for (shift, line_pos) in [(ohi + gap - lo, ohi), (olo - gap - hi, olo)] {
                if shift.abs() <= dist && best.map_or(true, |(b, _)| shift.abs() < b.abs()) {
                    best = Some((shift, Guide { axis, pos: line_pos, start: span_lo, end: span_hi }));
                }
            }
        }
    }
    best
}

/// How far to move `r` to line up with its neighbours (or grid fallback), plus active alignment guides.
pub fn snap_with_guides(r: &Rect, others: &[Rect], dist: i32, gap: i32, grid: i32) -> ((i32, i32), Vec<Guide>) {
    let on_grid = |v: i32| {
        if grid > 0 {
            let s = (v as f64 / grid as f64).round() as i32 * grid - v;
            if s.abs() <= dist { s } else { 0 }
        } else {
            0
        }
    };
    let mut guides = Vec::new();
    let dx = match nearest(r, others, dist, gap, true) {
        Some((s, g)) => { guides.push(g); s }
        None => on_grid(r.x),
    };
    let dy = match nearest(r, others, dist, gap, false) {
        Some((s, g)) => { guides.push(g); s }
        None => on_grid(r.y),
    };
    ((dx, dy), guides)
}

/// How far to move `r` so it lines up with its neighbours, or with the grid when nothing is close.
pub fn snap(r: &Rect, others: &[Rect], dist: i32, gap: i32, grid: i32) -> (i32, i32) {
    snap_with_guides(r, others, dist, gap, grid).0
}

/// New top-left corners, in the order given, that lay the rectangles out as a row, column, grid, or compact pack.
pub fn tidy(rects: &[Rect], mode: Tidy, gap: i32) -> Vec<(i32, i32)> {
    if rects.is_empty() { return vec![]; }
    let (x0, y0) = (rects.iter().map(|r| r.x).min().unwrap(), rects.iter().map(|r| r.y).min().unwrap());
    if mode == Tidy::Pack {
        return pack(rects, x0, y0, gap);
    }
    let mut order: Vec<usize> = (0..rects.len()).collect();
    match mode {
        Tidy::Column => order.sort_by_key(|&i| (rects[i].y, rects[i].x)),
        _ => order.sort_by_key(|&i| (rects[i].x, rects[i].y)),
    }
    let per_row = match mode {
        Tidy::Row => rects.len(),
        Tidy::Column => 1,
        Tidy::Grid => (rects.len() as f64).sqrt().ceil() as usize,
        Tidy::Pack => unreachable!(),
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

/// Shelf-packs rectangles tightly around a target width derived from their total area (roughly 16:10).
fn pack(rects: &[Rect], x0: i32, y0: i32, gap: i32) -> Vec<(i32, i32)> {
    let total_area: f64 = rects.iter().map(|r| ((r.w + gap).max(1) as f64) * ((r.h + gap).max(1) as f64)).sum();
    let max_w = rects.iter().map(|r| r.w).max().unwrap_or(0);
    let target_w = ((total_area * 1.6).sqrt().round() as i32).max(max_w);
    let mut order: Vec<usize> = (0..rects.len()).collect();
    order.sort_by_key(|&i| (-rects[i].h, -rects[i].w, rects[i].x));
    let mut out = vec![(0, 0); rects.len()];
    let (mut x, mut y, mut row_h) = (x0, y0, 0);
    for &i in &order {
        if x > x0 && (x - x0) + rects[i].w > target_w {
            x = x0;
            y += row_h + gap;
            row_h = 0;
        }
        out[i] = (x, y);
        x += rects[i].w + gap;
        row_h = row_h.max(rects[i].h);
    }
    out
}

/// Evenly distributes windows between the outermost two along `axis`, preserving their order and other axis.
pub fn distribute(rects: &[Rect], axis: Axis) -> Vec<(i32, i32)> {
    if rects.len() < 3 {
        return rects.iter().map(|r| (r.x, r.y)).collect();
    }
    let mut order: Vec<usize> = (0..rects.len()).collect();
    match axis {
        Axis::Horizontal => order.sort_by_key(|&i| (rects[i].x, rects[i].y)),
        Axis::Vertical => order.sort_by_key(|&i| (rects[i].y, rects[i].x)),
    }
    let mut out: Vec<(i32, i32)> = rects.iter().map(|r| (r.x, r.y)).collect();
    let first = rects[order[0]];
    let last = rects[*order.last().unwrap()];
    let (span, sum_size) = match axis {
        Axis::Horizontal => {
            let sum: i32 = order.iter().map(|&i| rects[i].w).sum();
            (last.right() - first.x, sum)
        }
        Axis::Vertical => {
            let sum: i32 = order.iter().map(|&i| rects[i].h).sum();
            (last.bottom() - first.y, sum)
        }
    };
    let step = (span - sum_size) as f64 / (order.len() - 1) as f64;
    let mut cursor = match axis {
        Axis::Horizontal => first.x as f64,
        Axis::Vertical => first.y as f64,
    };
    for &i in &order {
        match axis {
            Axis::Horizontal => {
                out[i].0 = cursor.round() as i32;
                cursor += rects[i].w as f64 + step;
            }
            Axis::Vertical => {
                out[i].1 = cursor.round() as i32;
                cursor += rects[i].h as f64 + step;
            }
        }
    }
    out
}

/// Camera offset and zoom factor that frames every rectangle inside `view` with `pad` px breathing room.
pub fn fit_camera(rects: &[Rect], view: Rect, pad: i32, zoom_min: f64, zoom_max: f64) -> Option<((i32, i32), f64)> {
    if rects.is_empty() { return None; }
    let x1 = rects.iter().map(|r| r.x).min()?;
    let y1 = rects.iter().map(|r| r.y).min()?;
    let x2 = rects.iter().map(|r| r.right()).max()?;
    let y2 = rects.iter().map(|r| r.bottom()).max()?;
    let bw = (x2 - x1).max(1) as f64;
    let bh = (y2 - y1).max(1) as f64;
    let avail_w = (view.w - 2 * pad).max(1) as f64;
    let avail_h = (view.h - 2 * pad).max(1) as f64;
    let zoom = (avail_w / bw).min(avail_h / bh).min(1.0).clamp(zoom_min, zoom_max);
    let (bcx, bcy) = ((x1 + x2) / 2, (y1 + y2) / 2);
    let (vcx, vcy) = view.center();
    Some(((bcx - vcx, bcy - vcy), zoom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_to_a_neighbour_edge_with_a_gap() {
        let others = [Rect::new(0, 0, 400, 300)];
        let ((dx, dy), guides) = snap_with_guides(&Rect::new(408, 10, 200, 200), &others, 16, 12, 0);
        assert_eq!((dx, dy), (4, -10));
        assert_eq!(guides.len(), 2);
    }

    #[test]
    fn far_windows_and_far_edges_are_left_alone() {
        let others = [Rect::new(0, 0, 400, 300)];
        assert_eq!(snap(&Rect::new(600, 500, 200, 200), &others, 16, 12, 0), (0, 0));
        // Level with the neighbour and 100 px beside it: aligns top edge (-5), not horizontal gap.
        assert_eq!(snap(&Rect::new(500, 5, 200, 200), &others, 16, 12, 0), (0, -5));
    }

    #[test]
    fn grid_is_the_fallback_when_nothing_is_near() {
        assert_eq!(snap(&Rect::new(83, 203, 50, 50), &[], 16, 12, 40), (-3, -3));
        assert_eq!(snap(&Rect::new(110, 110, 50, 50), &[], 5, 12, 40), (0, 0));
    }

    #[test]
    fn row_column_grid_and_pack() {
        let rects = [Rect::new(500, 90, 100, 50), Rect::new(10, 100, 200, 80)];
        assert_eq!(tidy(&rects, Tidy::Row, 10), vec![(220, 90), (10, 90)]);
        assert_eq!(tidy(&rects, Tidy::Column, 10), vec![(10, 90), (10, 150)]);
        let packed = tidy(&rects, Tidy::Pack, 10);
        assert_eq!(packed[1], (10, 90));
        assert!(packed[0].0 >= 220 || packed[0].1 >= 180);
    }

    #[test]
    fn distribute_spaces_middle_windows_evenly() {
        let rects = [Rect::new(0, 10, 100, 50), Rect::new(120, 20, 100, 50), Rect::new(400, 30, 100, 50)];
        let at = distribute(&rects, Axis::Horizontal);
        assert_eq!(at, vec![(0, 10), (200, 20), (400, 30)]);
    }

    #[test]
    fn fit_camera_centers_and_scales_out_when_needed() {
        let rects = [Rect::new(0, 0, 1000, 600), Rect::new(2000, 0, 1000, 600)];
        let (off, z) = fit_camera(&rects, Rect::new(0, 0, 1920, 1080), 60, 0.25, 2.0).unwrap();
        assert_eq!(off, (1500 - 960, 300 - 540));
        assert!((z - 0.6).abs() < 0.01);
    }
}
