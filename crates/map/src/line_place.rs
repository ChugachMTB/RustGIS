//! Where a label moved along its line sits ([`LinePlace`]), and finding that on the line as it is
//! now: by the nearest place on it, so a line edited elsewhere leaves its name where it was.
use serde::{Deserialize, Serialize};

/// The side of a line a label is on, as the line runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineSide {
    Left,
    Right,
}

/// A label kept beside its line: its side, and how far along the line it is as a share (0 to 1),
/// which tells apart two legs that pass its point on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinePlace {
    pub along: f64,
    pub side: LineSide,
}

impl LinePlace {
    /// The same place, kept at `at`, once its line, which `was`, is `now`: on the leg there that was its
    /// own, on the other side where that now runs back.
    pub fn followed(self, at: Point, was: &[Vec<Point>], now: &[Vec<Point>]) -> Option<LinePlace> {
        let way = nearest_on_line(was, at, Some(self.along), 1.0)?.way;
        // (At a corner another leg of a line drawn the other way may run more nearly as this one did.)
        let on = leg_there(now, at, self.along, 1.0, || Some(if runs_back(was, now) { (-way.0, -way.1) } else { way }))?;
        let side = match self.side {
            _ if on.way.0 * way.0 + on.way.1 * way.1 >= 0.0 => self.side,
            LineSide::Left => LineSide::Right,
            LineSide::Right => LineSide::Left,
        };
        Some(LinePlace { along: on.share, side })
    }
}

/// Whether the line `now` runs, on the whole, against the way it `was` at the same places.
fn runs_back(was: &[Vec<Point>], now: &[Vec<Point>]) -> bool {
    let turns = (0..8).filter_map(|k| {
        let old = share_on_line(was, (f64::from(k) + 0.5) / 8.0)?;
        let new = nearest_on_line(now, old.point, None, 0.0)?;
        Some(old.way.0 * new.way.0 + old.way.1 * new.way.1)
    });
    turns.sum::<f64>() < 0.0
}

/// A place on a line of one or more parts, in whatever plane its points are given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnLine {
    pub part: usize,
    /// How far along that part.
    pub at: f64,
    /// How far along all the parts, as a share.
    pub share: f64,
    pub point: (f64, f64),
    /// How far the point looked for is to the line's left (y down, as on a screen).
    pub left: f64,
    /// The way the line runs there, of length 1.
    pub way: (f64, f64),
}

type Point = (f64, f64);

/// Each segment with a length: its part, how far along that and along all it starts, and its ends;
/// and the line's length. `None` for a line of no length.
fn segments(parts: &[Vec<Point>]) -> Option<(Vec<(usize, f64, f64, Point, Point)>, f64)> {
    let (mut out, mut total) = (Vec::new(), 0.0);
    for (i, part) in parts.iter().enumerate() {
        let before = total;
        for (a, b) in part.iter().zip(part.iter().skip(1)) {
            let l = (b.0 - a.0).hypot(b.1 - a.1);
            if l.is_finite() && l > 0.0 {
                out.push((i, total - before, total, *a, *b));
                total += l;
            }
        }
    }
    (total.is_finite() && total > 0.0).then_some((out, total))
}

/// The nearest place to `to` on each of the line's segments, and how far off it is.
fn places_near(parts: &[Vec<Point>], to: Point) -> Option<Vec<(f64, OnLine)>> {
    let (segments, total) = segments(parts)?;
    let near = segments.into_iter().map(|(part, start, before, a, b)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy);
        let t = (((to.0 - a.0) * dx + (to.1 - a.1) * dy) / (l * l)).clamp(0.0, 1.0);
        let point = (a.0 + t * dx, a.1 + t * dy);
        let left = ((to.0 - a.0) * dy - (to.1 - a.1) * dx) / l;
        let on = OnLine { part, at: start + t * l, share: ((before + t * l) / total).min(1.0), point, left, way: (dx / l, dy / l) };
        ((to.0 - point.0).hypot(to.1 - point.1), on)
    });
    Some(near.filter(|n| n.0.is_finite()).collect())
}

/// The place on the line nearest `to`. With `along`, of its legs no more than `same` further off
/// than that, the one nearest that share of the line.
pub fn nearest_on_line(parts: &[Vec<Point>], to: Point, along: Option<f64>, same: f64) -> Option<OnLine> {
    match along {
        Some(along) => leg_there(parts, to, along, same, || None),
        None => places_near(parts, to)?.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|n| n.1),
    }
}

/// The place on the line nearest `to`, where legs that run different ways may pass it (one crossing
/// itself, or going back beside itself): of those no more than `same` further off, the one that runs
/// most nearly `way`, which is asked for only then. Else, or with no way known, the one nearest that
/// share `along` the line, which a view that hides or stretches part of the line measures otherwise.
pub fn leg_there(parts: &[Vec<Point>], to: Point, along: f64, same: f64, way: impl FnOnce() -> Option<Point>) -> Option<OnLine> {
    let mut near = places_near(parts, to)?;
    let least = near.iter().map(|n| n.0).fold(f64::INFINITY, f64::min);
    near.retain(|n| n.0 <= least + same);
    let turn = |on: &OnLine, way: Point| on.way.0 * way.0 + on.way.1 * way.1;
    let first = near.first()?.1.way;
    if near.iter().any(|n| turn(&n.1, first) < 0.9)
        && let Some(way) = way()
    {
        let most = near.iter().map(|n| turn(&n.1, way)).fold(f64::NEG_INFINITY, f64::max);
        return near.into_iter().filter(|n| turn(&n.1, way) >= most - 0.1).min_by(|a, b| a.0.total_cmp(&b.0)).map(|n| n.1);
    }
    near.into_iter().min_by(|a, b| (a.1.share - along).abs().total_cmp(&(b.1.share - along).abs())).map(|n| n.1)
}

/// The place a share `along` the line (0 its start, 1 its end).
pub fn share_on_line(parts: &[Vec<Point>], along: f64) -> Option<OnLine> {
    let (segments, total) = segments(parts)?;
    let share = along.clamp(0.0, 1.0);
    let (part, start, before, a, b) = segments.into_iter().rev().find(|s| s.2 <= share * total)?;
    let l = (b.0 - a.0).hypot(b.1 - a.1);
    let t = ((share * total - before) / l).min(1.0);
    let way = ((b.0 - a.0) / l, (b.1 - a.1) / l);
    Some(OnLine { part, at: start + t * l, share, point: (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)), left: 0.0, way })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_and_the_nearest_place_agree() {
        let parts = vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], vec![(50.0, 0.0), (50.0, 20.0)]];
        for share in [0.0, 0.1, 0.25, 0.5, 0.8, 1.0] {
            let on = share_on_line(&parts, share).unwrap();
            let near = nearest_on_line(&parts, on.point, Some(share), 0.0).unwrap();
            assert!((near.share - share).abs() < 1e-9, "{share}: {near:?}");
        }
        let on = share_on_line(&parts, 0.75).unwrap();
        assert_eq!((on.part, on.at, on.point), (1, 10.0, (50.0, 10.0)));
        assert_eq!(nearest_on_line(&parts, (4.0, -3.0), None, 0.0).unwrap().left, 3.0);
        assert!(share_on_line(&[], 0.5).is_none() && share_on_line(&parts, f64::NAN).is_none());
        assert!(nearest_on_line(&[vec![(1.0, 1.0); 3]], (0.0, 0.0), None, 0.0).is_none());
        assert!(nearest_on_line(&parts, (f64::NAN, 0.0), None, 0.0).is_none());
    }

    /// Its line edited or drawn the other way, a label stays on its side of it on the ground, a loop's too.
    #[test]
    fn a_place_follows_its_line_drawn_the_other_way() {
        let line = vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], vec![(50.0, 0.0), (50.0, 20.0)]];
        let ring =
            vec![(0..=12).map(|k| (f64::from(k) / 12.0 * std::f64::consts::TAU).sin_cos()).map(|(x, y)| (99.0 * x, 99.0 * y)).collect()];
        let back = |l: &[Vec<Point>]| l.iter().rev().map(|p| p.iter().rev().copied().collect()).collect::<Vec<Vec<_>>>();
        let kept = LinePlace { along: 0.2, side: LineSide::Left };
        for was in [&line, &ring] {
            let at = share_on_line(was, 0.2).unwrap().point;
            let mut edited = was.clone();
            *edited.last_mut().unwrap().last_mut().unwrap() = (53.0, 24.0);
            for (now, side) in [
                (was.clone(), LineSide::Left),
                (edited.clone(), LineSide::Left),
                (back(was), LineSide::Right),
                (back(&edited), LineSide::Right),
            ] {
                let f = kept.followed(at, was, &now).unwrap();
                assert_eq!(f.side, side, "{now:?}");
                let there = share_on_line(&now, f.along).unwrap().point;
                assert!((there.0 - at.0).hypot(there.1 - at.1) < 1e-6, "{there:?} {at:?}");
            }
        }
        assert!(kept.followed((1.0, 0.0), &line, &[]).is_none() && kept.followed((1.0, 0.0), &[], &line).is_none());
    }

    /// At a sharp corner, a loop's start or where it crosses itself, a line drawn the other way has another
    /// leg that runs more nearly as the label's own did: the label stays on its own.
    #[test]
    fn a_place_at_a_corner_keeps_its_leg_when_its_line_is_drawn_the_other_way() {
        let corner = vec![(0.0, 0.0), (10.0, 0.0), (0.0, 5.0)];
        let ring = vec![(0.0, 0.0), (10.0, 0.0), (0.0, 5.0), (0.0, 0.0)];
        let crossing = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (5.0, 5.0), (5.0, -5.0)];
        for (line, along) in [(&corner, 10.0 / (10.0 + 125f64.sqrt())), (&ring, 0.0), (&crossing, 5.0 / 30.0), (&crossing, 25.0 / 30.0)] {
            let was = vec![line.clone()];
            let old = share_on_line(&was, along).unwrap();
            let mut edited = line.clone();
            edited.push(edited.last().map(|p| (p.0 - 0.5, p.1)).unwrap());
            for side in [LineSide::Left, LineSide::Right] {
                for line in [line, &edited] {
                    let back = vec![line.iter().rev().copied().collect::<Vec<_>>()];
                    let f = LinePlace { along, side }.followed(old.point, &was, &back).unwrap();
                    assert!(f.side != side, "{along} of {line:?}, {side:?}: {f:?}");
                    // (A loop's start is its end too.)
                    if along > 0.0 && line.len() == was[0].len() {
                        assert!((f.along - (1.0 - along)).abs() < 1e-9, "{along}: {f:?}");
                    }
                    let f = LinePlace { along, side }.followed(old.point, &was, std::slice::from_ref(line)).unwrap();
                    assert_eq!(f.side, side, "{along} of {line:?}");
                }
            }
        }
    }

    /// Where a line passes one place both ways, the way it ran there says which leg, not a share that no
    /// longer fits: its start moved far off, or part of it out of sight.
    #[test]
    fn the_way_a_line_runs_tells_its_legs_apart() {
        let there_and_back = vec![vec![(-900.0, 0.0), (100.0, 0.0), (0.0, 0.0)]];
        let leg = |way| leg_there(&there_and_back, (50.0, 0.0), 0.9, 0.5, || way).unwrap();
        assert!((leg(Some((1.0, 0.0))).share - 950.0 / 1100.0).abs() < 1e-9);
        assert!((leg(Some((-1.0, 0.0))).share - 1050.0 / 1100.0).abs() < 1e-9);
        assert_eq!(leg(None), nearest_on_line(&there_and_back, (50.0, 0.0), Some(0.9), 0.5).unwrap());
        // (One leg there, or two that run one way: not asked for.)
        let asked = std::cell::Cell::new(false);
        let way = || {
            asked.set(true);
            None
        };
        assert!(leg_there(&there_and_back, (-50.0, 0.0), 0.9, 0.5, way).is_some() && !asked.get());
    }

    /// Two legs beside one another: the share says which. A start moved elsewhere leaves the place.
    #[test]
    fn legs_that_pass_the_same_place_are_told_apart() {
        let there_and_back = vec![vec![(0.0, 0.0), (100.0, 0.0), (100.0, 1.0), (0.0, 1.0)]];
        let at = |along| nearest_on_line(&there_and_back, (30.0, 0.4), along, 2.0).unwrap().point;
        assert_eq!((at(None), at(Some(0.1)), at(Some(0.9))), ((30.0, 0.0), (30.0, 0.0), (30.0, 1.0)));
        let longer = vec![vec![(-300.0, 50.0), (0.0, 0.0), (100.0, 0.0)]];
        assert_eq!(nearest_on_line(&longer, (30.0, 0.0), Some(0.3), 2.0).unwrap().point, (30.0, 0.0));
    }
}
