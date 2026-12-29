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
    /// The same place on the line drawn the other way.
    pub fn reversed(self) -> LinePlace {
        let side = match self.side {
            LineSide::Left => LineSide::Right,
            LineSide::Right => LineSide::Left,
        };
        LinePlace { along: 1.0 - self.along, side }
    }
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
    /// How far to the line's left the point looked for is (y down, as on a screen).
    pub left: f64,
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

/// The place on the line nearest `to`. With `along`, of its legs no more than `same` further off
/// than that, the one nearest that share of the line.
pub fn nearest_on_line(parts: &[Vec<Point>], to: Point, along: Option<f64>, same: f64) -> Option<OnLine> {
    let (segments, total) = segments(parts)?;
    let near = segments.into_iter().map(|(part, start, before, a, b)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy);
        let t = (((to.0 - a.0) * dx + (to.1 - a.1) * dy) / (l * l)).clamp(0.0, 1.0);
        let point = (a.0 + t * dx, a.1 + t * dy);
        let left = ((to.0 - a.0) * dy - (to.1 - a.1) * dx) / l;
        let on = OnLine { part, at: start + t * l, share: ((before + t * l) / total).min(1.0), point, left };
        ((to.0 - point.0).hypot(to.1 - point.1), on)
    });
    let near: Vec<(f64, OnLine)> = near.filter(|n| n.0.is_finite()).collect();
    let least = near.iter().map(|n| n.0).fold(f64::INFINITY, f64::min);
    let far = |n: &(f64, OnLine)| along.map_or(n.0, |along| (n.1.share - along).abs());
    near.into_iter().filter(|n| along.is_none() || n.0 <= least + same).min_by(|a, b| far(a).total_cmp(&far(b))).map(|n| n.1)
}

/// Whether the line `now` runs the other way than it `was`: its places lie nearer the old ones counted
/// from its other end. (False where they say neither, as for a line out and back.)
pub fn runs_back(was: &[Vec<Point>], now: &[Vec<Point>]) -> bool {
    let apart = |back: bool| -> Option<f64> {
        let places = (0..=8).map(|k| {
            let share = f64::from(k) / 8.0;
            let (a, b) = (share_on_line(was, share)?.point, share_on_line(now, if back { 1.0 - share } else { share })?.point);
            Some((a.0 - b.0).hypot(a.1 - b.1))
        });
        places.sum()
    };
    apart(true).zip(apart(false)).is_some_and(|(back, same)| back < same)
}

/// The place a share `along` the line (0 its start, 1 its end).
pub fn share_on_line(parts: &[Vec<Point>], along: f64) -> Option<OnLine> {
    let (segments, total) = segments(parts)?;
    let share = along.clamp(0.0, 1.0);
    let (part, start, before, a, b) = segments.into_iter().rev().find(|s| s.2 <= share * total)?;
    let l = (b.0 - a.0).hypot(b.1 - a.1);
    let t = ((share * total - before) / l).min(1.0);
    Some(OnLine { part, at: start + t * l, share, point: (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)), left: 0.0 })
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

    /// A line drawn the other way is told from one that isn't, edited or not, and a loop too.
    #[test]
    fn a_line_drawn_the_other_way_is_told() {
        let line = vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], vec![(50.0, 0.0), (50.0, 20.0)]];
        let ring = vec![(0..=12).map(|k| (f64::from(k) / 12.0 * std::f64::consts::TAU).sin_cos()).collect::<Vec<_>>()];
        let back = |l: &[Vec<Point>]| l.iter().rev().map(|p| p.iter().rev().copied().collect()).collect::<Vec<Vec<_>>>();
        for l in [&line, &ring] {
            assert!(runs_back(l, &back(l)) && !runs_back(l, l));
        }
        let mut edited = line.clone();
        edited[0][0] = (-3.0, 4.0);
        assert!(runs_back(&line, &back(&edited)) && !runs_back(&line, &edited));
        assert!(!runs_back(&line, &[]) && !runs_back(&[], &line));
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
