//! OVERKILL: deletes duplicate objects and joins lines that overlap or touch end to end on the
//! same straight line.
//!
//! It works on the selection, or on every shown object when nothing is selected. Lines, circles
//! and arcs are handled. The dialog's tolerance and ignore-property options are not done:
//! the tolerance is fixed at 1e-6 and the layer and colour of objects are ignored, so the
//! first object of each group is kept.

use super::{App, replace_geometry};
use mcad_db::{Entity, Handle};
use mcad_geom::{LineSeg, Point2};

const TOL: f64 = 1e-6;

type P = [f64; 2];

struct L {
    h: Handle,
    a: P,
    d: P,
    off: f64,
    t0: f64,
    t1: f64,
}

fn line_of(h: Handle, s: &LineSeg) -> Option<L> {
    let (a, b) = ([s.a.x, s.a.y], [s.b.x, s.b.y]);
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    if len < TOL {
        return None;
    }
    let mut d = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
    if d[0] < -TOL || (d[0].abs() <= TOL && d[1] < 0.0) {
        d = [-d[0], -d[1]];
    }
    let t = |p: P| p[0] * d[0] + p[1] * d[1];
    let (t0, t1) = (t(a).min(t(b)), t(a).max(t(b)));
    Some(L {
        h,
        a,
        d,
        off: d[0] * a[1] - d[1] * a[0],
        t0,
        t1,
    })
}

/// What OVERKILL would do to `items`: handles to erase and geometry to replace.
pub(crate) fn plan(items: &[(Handle, Entity)]) -> (Vec<Handle>, Vec<(Handle, Entity)>) {
    let mut erase = Vec::new();
    let mut replace = Vec::new();
    let mut lines: Vec<L> = Vec::new();
    let mut seen: Vec<&Entity> = Vec::new();
    for (h, e) in items {
        match e {
            Entity::Line(s) => match line_of(*h, s) {
                Some(l) => lines.push(l),
                None => erase.push(*h),
            },
            Entity::Circle(c) => {
                let dup = seen.iter().any(|o| {
                    matches!(o, Entity::Circle(k) if (k.center.x - c.center.x).abs() < TOL
                        && (k.center.y - c.center.y).abs() < TOL
                        && (k.radius - c.radius).abs() < TOL)
                });
                if dup {
                    erase.push(*h);
                } else {
                    seen.push(e);
                }
            }
            Entity::Arc { arc, .. } => {
                let dup = seen.iter().any(|o| {
                    matches!(o, Entity::Arc { arc: k, .. } if (k.center.x - arc.center.x).abs() < TOL
                        && (k.center.y - arc.center.y).abs() < TOL
                        && (k.radius - arc.radius).abs() < TOL
                        && (k.start - arc.start).abs() < TOL
                        && (k.end - arc.end).abs() < TOL)
                });
                if dup {
                    erase.push(*h);
                } else {
                    seen.push(e);
                }
            }
            _ => {}
        }
    }
    // Group collinear lines, then merge each group's overlapping intervals.
    let mut used = vec![false; lines.len()];
    for i in 0..lines.len() {
        if used.get(i).copied().unwrap_or(true) {
            continue;
        }
        let mut group: Vec<usize> = Vec::new();
        for j in i..lines.len() {
            if used.get(j).copied().unwrap_or(true) {
                continue;
            }
            if let (Some(a), Some(b)) = (lines.get(i), lines.get(j)) {
                if (a.d[0] - b.d[0]).abs() < TOL
                    && (a.d[1] - b.d[1]).abs() < TOL
                    && (a.off - b.off).abs() < TOL
                {
                    group.push(j);
                }
            }
        }
        for j in &group {
            if let Some(u) = used.get_mut(*j) {
                *u = true;
            }
        }
        let mut g: Vec<&L> = group.iter().filter_map(|j| lines.get(*j)).collect();
        g.sort_by(|a, b| a.t0.total_cmp(&b.t0));
        let mut merged: Vec<(f64, f64, Vec<Handle>)> = Vec::new();
        for l in g {
            match merged.last_mut() {
                Some((_, end, hs)) if l.t0 <= *end + TOL => {
                    *end = end.max(l.t1);
                    hs.push(l.h);
                }
                _ => merged.push((l.t0, l.t1, vec![l.h])),
            }
        }
        let Some(base) = lines.get(i) else {
            continue;
        };
        for (t0, t1, mut hs) in merged {
            hs.sort();
            let Some((keep, rest)) = hs.split_first() else {
                continue;
            };
            erase.extend(rest.iter().copied());
            let at = |t: f64| {
                let s = t - (base.a[0] * base.d[0] + base.a[1] * base.d[1]);
                Point2::new(base.a[0] + base.d[0] * s, base.a[1] + base.d[1] * s)
            };
            let new = Entity::Line(LineSeg {
                a: at(t0),
                b: at(t1),
            });
            let unchanged = items
                .iter()
                .any(|(h, e)| h == keep && matches!(e, Entity::Line(s) if line_of(*h, s).is_some_and(|k| (k.t0 - t0).abs() < TOL && (k.t1 - t1).abs() < TOL)));
            if !unchanged {
                replace.push((*keep, new));
            }
        }
    }
    (erase, replace)
}

impl App {
    pub(crate) fn overkill(&mut self) {
        let chosen = self.selected_handles();
        let items: Vec<(Handle, Entity)> = if chosen.is_empty() {
            self.selectable_entities()
        } else {
            chosen
                .iter()
                .filter_map(|h| self.entity_of(*h).map(|e| (*h, e)))
                .collect()
        };
        let (erase, replace) = plan(&items);
        if erase.is_empty() && replace.is_empty() {
            self.log
                .push("No duplicate objects or overlapping lines found.".to_string());
            return;
        }
        if let Some(doc) = self.session.document_mut() {
            for (h, e) in &replace {
                replace_geometry(doc, *h, e.clone());
            }
        }
        for h in &erase {
            self.erase_one(*h);
        }
        self.log.push(format!(
            "{} object(s) deleted, {} line(s) lengthened to cover overlaps.",
            erase.len(),
            replace.len()
        ));
        self.after_change();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(a: &App) -> Vec<(f64, f64, f64, f64)> {
        let mut v: Vec<_> = a
            .entities()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Line(s) => Some((s.a.x, s.a.y, s.b.x, s.b.y)),
                _ => None,
            })
            .collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v
    }

    fn draw(a: &mut App, from: &str, to: &str) {
        for l in ["LINE", from, to, ""] {
            a.submit(l);
        }
    }

    #[test]
    fn overkill_removes_duplicates_and_merges_overlapping_collinear_lines() {
        let mut a = App::new();
        draw(&mut a, "0,0", "4,0");
        draw(&mut a, "4,0", "0,0"); // the same line reversed
        draw(&mut a, "3,0", "8,0"); // overlaps the first
        draw(&mut a, "8,0", "10,0"); // touches the merged one
        draw(&mut a, "0,1", "5,1"); // a separate line
        for l in ["CIRCLE", "0,5", "2", "CIRCLE", "0,5", "2"] {
            a.submit(l);
        }
        a.submit("OVERKILL");
        assert_eq!(
            lines(&a),
            vec![(0.0, 0.0, 10.0, 0.0), (0.0, 1.0, 5.0, 1.0)],
            "{:?}",
            a.log
        );
        let circles = a
            .entities()
            .into_iter()
            .filter(|(_, e)| matches!(e, Entity::Circle(_)))
            .count();
        assert_eq!(circles, 1);
        a.submit("OVERKILL");
        assert!(a.log.iter().any(|l| l.starts_with("No duplicate")));
    }
}
