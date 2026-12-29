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
    /// own, and on the other side as the line runs only if it was drawn the other way.
    pub fn followed(self, at: Point, was: &[Vec<Point>], now: &[Vec<Point>]) -> Option<LinePlace> {
        let old = nearest_on_line(was, at, Some(self.along), 1.0)?;
        let back = runs_back(was, &old, now);
        let way = if back { (-old.way.0, -old.way.1) } else { old.way };
        let on = leg_there(now, at, self.along, 1.0, || Some(way))?;
        let side = match self.side {
            _ if !back => self.side,
            LineSide::Left => LineSide::Right,
            LineSide::Right => LineSide::Left,
        };
        Some(LinePlace { along: on.share, side })
    }
}

/// Whether the line `was` certainly runs the other way, where a label was `at`, in the line `now`: the
/// segment it was on tells, there still or run only back; with that gone, the nearest one of its part that is
/// left. What the line ran both ways before says nothing, as the other way may be another part, left as it
/// was. Where no segment is left, a line of one part tells by its two ends. Nothing else does: an edit can
/// move, turn, cut or bend a line into any likeness of its reverse.
fn runs_back(was: &[Vec<Point>], at: &OnLine, now: &[Vec<Point>]) -> bool {
    let Some(own) = was.get(at.part) else { return false };
    // A segment and whether it runs from the lower of its ends. (Adding 0 makes -0 the same as 0.)
    let segment = |a: &Point, b: &Point| {
        let bits = |p: &Point| [(p.0 + 0.0).to_bits(), (p.1 + 0.0).to_bits()];
        let (a, b) = (bits(a), bits(b));
        if a <= b { ((a, b), true) } else { ((b, a), false) }
    };
    let own_at = |i: usize| Some(segment(own.get(i)?, own.get(i + 1)?)).filter(|((a, b), _)| a != b);
    let all = |line: &[Vec<Point>], found: &mut dyn FnMut(_, bool)| {
        for (a, b) in line.iter().flat_map(|l| l.iter().zip(l.iter().skip(1))) {
            let (key, up) = segment(a, b);
            found(key, up);
        }
    };
    // Most edits leave the label's own segment: no more is looked at.
    let Some((key, up)) = own_at(at.vertex) else { return false };
    let ways = |line| {
        let (mut on, mut back) = (false, false);
        all(line, &mut |k, u| {
            on |= k == key && u == up;
            back |= k == key && u != up;
        });
        (on, back)
    };
    match ways(now) {
        (true, _) => return false,
        (false, true) if !ways(was).1 => return true,
        _ => {}
    }
    // Its part's segments in order, each with the ways it was run, and is: 9 bytes a vertex, not a copy.
    let mut order: Vec<usize> = Vec::with_capacity(own.len());
    order.extend((0..own.len()).filter(|i| own_at(*i).is_some()));
    order.sort_unstable_by_key(|i| own_at(*i));
    let place = |key| {
        let i = order.partition_point(|i| own_at(*i).is_some_and(|(k, _)| k < key));
        order.get(i).and_then(|o| own_at(*o)).filter(|(k, _)| *k == key).map(|_| i)
    };
    let mut ways = vec![0u8; order.len()];
    for (line, [on, back]) in [(was, [1, 2]), (now, [4, 8])] {
        all(line, &mut |key, up| {
            if let Some(w) = place(key).and_then(|i| ways.get_mut(i)) {
                *w |= if up { on } else { back };
            }
        });
    }
    // Whether segment `i` runs back now, or still on; `None` when it is gone or says nothing.
    let back = |i: usize| {
        let (key, up) = own_at(i)?;
        let w = *ways.get(place(key)?)?;
        let (on, back) = if up { (w & 4, w & 8) } else { (w & 8, w & 4) };
        (w & 3 != 3 && on | back != 0).then_some(on == 0)
    };
    for d in 1..own.len() {
        match (at.vertex.checked_sub(d).and_then(back), back(at.vertex.saturating_add(d))) {
            (None, None) => {}
            (a, b) => return a.unwrap_or(true) && b.unwrap_or(true),
        }
    }
    let ([was], [now]) = (was, now) else { return false };
    was.first() != was.last() && now.len() > 1 && was.first() == now.last() && was.last() == now.first()
}

/// A place on a line of one or more parts, in whatever plane its points are given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnLine {
    pub part: usize,
    /// The vertex of that part its segment starts at.
    pub vertex: usize,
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

/// Each segment with a length: its part and the vertex there it starts at, how far along that and along all it starts, and its ends. Walked,
/// not listed: a line may have millions.
fn segments(parts: &[Vec<Point>]) -> impl Iterator<Item = ((usize, usize), f64, f64, Point, Point)> {
    let mut total = 0.0;
    parts
        .iter()
        .enumerate()
        .flat_map(|(i, part)| part.iter().zip(part.iter().skip(1)).enumerate().map(move |(k, s)| ((i, k), s)))
        .scan(0.0, move |before, (i, (a, b))| {
            if i.1 == 0 {
                *before = total;
            }
            let (l, at) = ((b.0 - a.0).hypot(b.1 - a.1), total);
            let counts = l.is_finite() && l > 0.0;
            if counts {
                total += l;
            }
            Some(counts.then_some((i, at - *before, at, *a, *b)))
        })
        .flatten()
}

/// The length of all the parts; `None` for a line of no length.
fn length(parts: &[Vec<Point>]) -> Option<f64> {
    let total = segments(parts).last().map(|(_, _, before, a, b)| before + (b.0 - a.0).hypot(b.1 - a.1))?;
    (total.is_finite() && total > 0.0).then_some(total)
}

/// The nearest place to `to` on each of the line's segments, and how far off it is.
fn places_near(parts: &[Vec<Point>], to: Point) -> Option<impl Iterator<Item = (f64, OnLine)>> {
    let total = length(parts)?;
    let near = segments(parts).map(move |((part, vertex), start, before, a, b)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy);
        let t = (((to.0 - a.0) * dx + (to.1 - a.1) * dy) / (l * l)).clamp(0.0, 1.0);
        let point = (a.0 + t * dx, a.1 + t * dy);
        let left = ((to.0 - a.0) * dy - (to.1 - a.1) * dx) / l;
        let on = OnLine { part, vertex, at: start + t * l, share: ((before + t * l) / total).min(1.0), point, left, way: (dx / l, dy / l) };
        ((to.0 - point.0).hypot(to.1 - point.1), on)
    });
    Some(near.filter(|n| n.0.is_finite()))
}

/// The place on the line nearest `to`. With `along`, of its legs no more than `same` further off
/// than that, the one nearest that share of the line.
pub fn nearest_on_line(parts: &[Vec<Point>], to: Point, along: Option<f64>, same: f64) -> Option<OnLine> {
    match along {
        Some(along) => leg_there(parts, to, along, same, || None),
        None => places_near(parts, to)?.min_by(|a, b| a.0.total_cmp(&b.0)).map(|n| n.1),
    }
}

/// The place on the line nearest `to`, where legs that run different ways may pass it (one crossing
/// itself, or going back beside itself): of those no more than `same` further off, the one that runs
/// most nearly `way`, which is asked for only then. Else, or with no way known, the one nearest that
/// share `along` the line, which a view that hides or stretches part of the line measures otherwise.
pub fn leg_there(parts: &[Vec<Point>], to: Point, along: f64, same: f64, way: impl FnOnce() -> Option<Point>) -> Option<OnLine> {
    let least = places_near(parts, to)?.map(|n| n.0).fold(f64::INFINITY, f64::min);
    let near: Vec<_> = places_near(parts, to)?.filter(|n| n.0 <= least + same).collect();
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
    let total = length(parts)?;
    let share = along.clamp(0.0, 1.0);
    let ((part, vertex), start, before, a, b) = segments(parts).take_while(|s| s.2 <= share * total).last()?;
    let l = (b.0 - a.0).hypot(b.1 - a.1);
    let t = ((share * total - before) / l).min(1.0);
    let way = ((b.0 - a.0) / l, (b.1 - a.1) / l);
    Some(OnLine { part, vertex, at: start + t * l, share, point: (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)), left: 0.0, way })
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

    /// Where a line runs both ways over the same ground, one drawn the other way still has a leg that runs as
    /// its label's did: whichever leg and side it is given, it is on the same side on the ground.
    #[test]
    fn a_place_where_a_line_runs_both_ways_stays_on_its_side_of_the_ground() {
        let (a, b, c, d) = ((0.0, 0.0), (10.0, 0.0), (14.0, 6.0), (18.0, 0.0));
        for was in [vec![vec![a, b, c, b, (2.0, -3.0)]], vec![vec![a, b, c, d, b, a]], vec![vec![a, b, c], vec![b, a]]] {
            let now: Vec<Vec<Point>> = was.iter().rev().map(|p| p.iter().rev().copied().collect()).collect();
            for k in 0..40 {
                let along = (f64::from(k) + 0.5) / 40.0;
                let old = share_on_line(&was, along).unwrap();
                let place = LinePlace { along, side: LineSide::Left }.followed(old.point, &was, &now).unwrap();
                let new = share_on_line(&now, place.along).unwrap();
                assert!((new.point.0 - old.point.0).hypot(new.point.1 - old.point.1) < 1e-6, "{was:?} at {along}: {new:?}");
                let same_way = new.way.0 * old.way.0 + new.way.1 * old.way.1 > 0.0;
                assert_eq!(place.side == LineSide::Left, same_way, "{was:?} at {along}: {place:?}");
            }
        }
    }

    /// Only a line certainly drawn the other way changes a label's side, whatever else was done to it.
    #[test]
    fn a_place_changes_side_only_when_its_line_is_turned_round() {
        type Line = Vec<Point>;
        let (a, b, c, d) = ((0.0, 0.0), (10.0, 0.0), (0.0, 5.0), (12.0, 9.0));
        let (bend, trail, ring): (Line, Line, Line) = (vec![a, b, c], vec![a, b, c, d, (3.0, 14.0)], vec![a, b, (10.0, 10.0), c, a]);
        let back = |l: &[Point]| -> Line { l.iter().rev().copied().collect() };
        let each = |l: &Line, f: &dyn Fn(Point) -> Point| -> Line { l.iter().map(|p| f(*p)).collect() };
        let moved = |l: &Line, i: usize, to: Point| -> Line { l.iter().enumerate().map(|(k, p)| if k == i { to } else { *p }).collect() };
        let (mut same, mut turned): (Vec<(&str, Vec<Line>, Vec<Line>)>, Vec<_>) = (Vec::new(), Vec::new());
        for line in [&bend, &trail, &ring] {
            let one = vec![line.clone()];
            same.push(("cut in its first segment", one.clone(), vec![vec![a, (4.0, 0.0)]]));
            same.push(("cut short", one.clone(), vec![line[..2].to_vec()]));
            same.push(("start cut off", one.clone(), vec![line[1..].to_vec()]));
            same.push(("moved whole", one.clone(), vec![each(line, &|p| (p.0 + 40.0, p.1 - 7.0))]));
            same.push((
                "moved by its own length",
                one.clone(),
                vec![each(line, &|p| (p.0 + line[line.len() - 1].0, p.1 + line[line.len() - 1].1))],
            ));
            same.push(("resized", one.clone(), vec![each(line, &|p| (p.0 * 3.0, p.1 * 3.0))]));
            same.push(("turned", one.clone(), vec![each(line, &|p| (-p.1, p.0))]));
            turned.push(("turned round", one.clone(), vec![back(line)]));
            for to in [(10.0, -4.0), (14.0, 0.0), (7.0, 3.0), (10.0, 9.0)] {
                let bent = moved(line, 1, to);
                same.push(("a corner moved", one.clone(), vec![bent.clone()]));
                if line != &ring {
                    turned.push(("a corner moved and turned round", one.clone(), vec![back(&bent)]));
                }
            }
        }
        turned.push(("the longer line's end moved and turned round", vec![trail.clone()], vec![back(&moved(&trail, 4, d))]));
        turned.push(("a ring cut open and turned round", vec![ring.clone()], vec![back(&ring[1..4])]));
        // Parts that meet: a vertex they share says nothing of the way either runs.
        let (to_b, on) = (vec![a, (4.0, 0.0), b], vec![b, (20.0, 0.0)]);
        same.push(("a middle vertex moved", vec![to_b.clone(), on.clone()], vec![moved(&to_b, 1, (6.5, 0.0)), on.clone()]));
        same.push(("its part taken out", vec![on.clone(), to_b.clone()], vec![to_b.clone()]));
        same.push(("the other part turned round", vec![to_b.clone(), on.clone()], vec![to_b.clone(), back(&on)]));
        same.push((
            "a middle vertex moved, beside its way back",
            vec![to_b.clone(), vec![b, a]],
            vec![moved(&to_b, 1, (5.0, 1.0)), vec![b, a]],
        ));
        turned.push(("this part turned round", vec![to_b.clone(), on.clone()], vec![back(&to_b), on.clone()]));
        turned.push(("one part joined on, turned round", vec![to_b.clone()], vec![[back(&to_b), vec![c]].concat()]));
        // Another part that ran back over the same ground, or between the same ends, before the edit.
        let (out, home) = (vec![a, b], vec![b, (5.0, 8.0), a]);
        let (stem, stem_home) = (vec![a, (4.0, 0.0), (8.0, 0.0), (12.0, 6.0)], vec![(8.0, 0.0), (4.0, 0.0), a]);
        let moved_out = vec![moved(&out, 0, (-3.0, 2.0)), home.clone()];
        same.push(("an end moved, beside its way home", vec![out.clone(), home.clone()], moved_out));
        same.push(("split, beside its way out", vec![home.clone(), out.clone()], vec![vec![b, (8.75, 2.0)], out.clone()]));
        same.push(("exploded to its way out", vec![home.clone(), out.clone()], vec![out.clone()]));
        let moved_stem = vec![moved(&stem, 2, (8.0, 1.0)), stem_home.clone()];
        same.push(("a corner moved, beside its stem home", vec![stem.clone(), stem_home.clone()], moved_stem));
        turned.push(("out and home, turned round", vec![out.clone(), home.clone()], vec![back(&home), back(&out)]));
        // Split where the way home passes the start and goes on.
        let home_and_on = vec![b, (5.0, 8.0), a, (-6.0, 0.0)];
        same.push(("split at its start, beside its way home and on", vec![out.clone(), home_and_on], vec![home.clone()]));
        // A loop drawn the other way at the end of a stem that wasn't.
        let around = vec![b, (14.0, 6.0), (18.0, 0.0), b];
        let with_stem = |around: &[Point]| [vec![a], around.to_vec()].concat();
        same.push(("the loop past its stem turned round", vec![out.clone(), around.clone()], vec![with_stem(&back(&around))]));
        turned.push(("a loop turned round, not its stem", vec![around.clone(), out.clone()], vec![with_stem(&back(&around))]));
        // (Its stem is as it was, one part out and one home: only past it does the line tell.)
        let past = vec![(8.0, 0.0), (12.0, 6.0)];
        turned.push(("past the stem, turned round", vec![past.clone(), stem_home.clone()], vec![back(&past), stem_home.clone()]));
        // Out and back along itself.
        let out_and_back = vec![a, b, c, b, (2.0, -3.0)];
        same.push(("out and back, cut in the middle", vec![out_and_back.clone()], vec![out_and_back[..3].to_vec()]));
        same.push(("out and back, its start cut off", vec![out_and_back.clone()], vec![out_and_back[2..].to_vec()]));
        same.push(("the same both ways", vec![vec![a, b, a]], vec![vec![a, b, a]]));
        // The middle of a winding line, a stretch that runs against the rest.
        let winding = vec![a, b, (10.0, 2.0), (0.0, 2.0), (0.0, 4.0), (10.0, 4.0)];
        same.push(("only its middle kept", vec![winding], vec![vec![(8.0, 2.0), (2.0, 2.0)]]));

        let mut wrong = Vec::new();
        for (cases, kept) in [(&same, true), (&turned, false)] {
            for (what, was, now) in cases {
                let first: f64 =
                    share_on_line(was, 1.0).map(|_| was[0].windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum()).unwrap();
                let all: f64 = was.iter().flat_map(|l| l.windows(2)).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
                for k in 0..=10 {
                    // Along the first part, short of where the next begins.
                    let along = f64::from(k) / 10.0 * first / all * 0.999;
                    let at = share_on_line(was, along).unwrap().point;
                    for (side, other) in [(LineSide::Left, LineSide::Right), (LineSide::Right, LineSide::Left)] {
                        let expected = if kept { side } else { other };
                        if (LinePlace { along, side }).followed(at, was, now).map(|p| p.side) != Some(expected) {
                            wrong.push(format!("{what}: {side:?} at {along:.3}"));
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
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
