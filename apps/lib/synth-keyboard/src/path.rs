//! The path of a 2D canvas, flattened to straight lines as it is drawn.
use std::f32::consts::{PI, TAU};

pub type Point = [f32; 2];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub points: Vec<Point>,
    pub closed: bool,
}

/// `bend` is the farthest that a straight piece may lie from its curve, in the path's own units.
#[derive(Clone, Debug)]
pub struct Path {
    pub lines: Vec<Line>,
    bend: f32,
}

impl Path {
    pub fn new(bend: f32) -> Path {
        Path { lines: Vec::new(), bend }
    }

    fn last(&self) -> Option<Point> {
        self.lines.last().and_then(|line| if line.closed { line.points.first() } else { line.points.last() }).copied()
    }

    pub fn move_to(&mut self, to: Point) {
        self.lines.push(Line { points: vec![to], closed: false });
    }

    pub fn line_to(&mut self, to: Point) {
        match self.lines.last_mut() {
            Some(line) if !line.closed => line.points.push(to),
            // after a closed one the next begins where that began
            Some(line) => {
                let from = line.points[0];
                self.lines.push(Line { points: vec![from, to], closed: false });
            }
            None => self.move_to(to),
        }
    }

    pub fn close(&mut self) {
        if let Some(line) = self.lines.last_mut() {
            line.closed = true;
        }
    }

    /// Clockwise as seen on a screen when `to` is greater. More than a whole turn is one turn.
    pub fn arc(&mut self, center: Point, radius: f32, from: f32, to: f32) {
        self.ellipse(center, [radius; 2], from, to);
    }

    pub fn ellipse(&mut self, center: Point, radii: [f32; 2], from: f32, to: f32) {
        let turn = (to - from).clamp(-TAU, TAU);
        let radius = radii[0].max(radii[1]).max(1e-6);
        let step = 2.0 * (1.0 - (self.bend / radius).min(1.0)).acos().max(0.05);
        let pieces = (turn.abs() / step).ceil().max(1.0) as usize;
        for i in 0..=pieces {
            let (sin, cos) = (from + turn * i as f32 / pieces as f32).sin_cos();
            self.line_to([center[0] + radii[0] * cos, center[1] + radii[1] * sin]);
        }
    }

    /// A line towards `corner` and the round of a circle that touches it and the line on to `to`.
    pub fn arc_to(&mut self, corner: Point, to: Point, radius: f32) {
        let Some(from) = self.last() else { return self.move_to(corner) };
        let unit = |p: Point| {
            let (dx, dy) = (p[0] - corner[0], p[1] - corner[1]);
            let length = dx.hypot(dy);
            (length > 0.0).then(|| [dx / length, dy / length])
        };
        let (Some(a), Some(b)) = (unit(from), unit(to)) else { return self.line_to(corner) };
        let (dot, cross) = (a[0] * b[0] + a[1] * b[1], a[0] * b[1] - a[1] * b[0]);
        if radius == 0.0 || cross.abs() < 1e-6 {
            return self.line_to(corner);
        }
        // from the corner to where the circle touches, and to its middle
        let half = dot.clamp(-1.0, 1.0).acos() / 2.0;
        let reach = radius / half.tan();
        let start = [corner[0] + a[0] * reach, corner[1] + a[1] * reach];
        // the middle is on the side of the other line
        let side = cross.signum();
        let center = [start[0] - a[1] * side * radius, start[1] + a[0] * side * radius];
        let angle = |p: Point| (p[1] - center[1]).atan2(p[0] - center[0]);
        let end = [corner[0] + b[0] * reach, corner[1] + b[1] * reach];
        let first = angle(start);
        let mut turn = angle(end) - first;
        if turn > PI {
            turn -= TAU;
        } else if turn < -PI {
            turn += TAU;
        }
        self.arc(center, radius, first, first + turn);
    }

    pub fn quad_to(&mut self, by: Point, to: Point) {
        let Some(from) = self.last() else { return };
        let third = |a: f32, b: f32| a + (b - a) * 2.0 / 3.0;
        self.cubic_to([third(from[0], by[0]), third(from[1], by[1])], [third(to[0], by[0]), third(to[1], by[1])], to);
    }

    pub fn cubic_to(&mut self, a: Point, b: Point, to: Point) {
        let Some(from) = self.last() else { return };
        // how far its second difference bends it says how many pieces are needed
        let bend = |p: Point, q: Point, r: Point| (p[0] - 2.0 * q[0] + r[0]).hypot(p[1] - 2.0 * q[1] + r[1]);
        let most = bend(from, a, b).max(bend(a, b, to));
        let pieces = (0.75 * most / self.bend).sqrt().ceil().clamp(1.0, 64.0) as usize;
        for i in 1..=pieces {
            let t = i as f32 / pieces as f32;
            let s = 1.0 - t;
            let at = |k: usize| s * s * s * from[k] + 3.0 * s * s * t * a[k] + 3.0 * s * t * t * b[k] + t * t * t * to[k];
            self.line_to([at(0), at(1)]);
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.lines.push(Line { points: vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]], closed: true });
        self.move_to([x, y]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Point, b: Point) -> bool {
        (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-4
    }

    #[test]
    fn a_corner_is_rounded_on_its_inside() {
        // each way round, and with a corner that is not square
        for (from, corner, to) in [([0.0, 0.0], [10.0, 0.0], [10.0, 10.0]), ([10.0, 10.0], [10.0, 0.0], [0.0, 0.0]), ([0.0, 0.0], [6.0, 1.0], [3.0, 9.0])] {
            let mut path = Path::new(0.001);
            path.move_to(from);
            path.arc_to(corner, to, 2.0);
            let points = &path.lines[0].points;
            let nearest = points.iter().map(|p| (p[0] - corner[0]).hypot(p[1] - corner[1])).fold(f32::MAX, f32::min);
            let half = {
                let (a, b) = ((from[1] - corner[1]).atan2(from[0] - corner[0]), (to[1] - corner[1]).atan2(to[0] - corner[0]));
                let turn = (a - b).abs();
                turn.min(TAU - turn) / 2.0
            };
            assert!((nearest - 2.0 * (1.0 / half.sin() - 1.0)).abs() < 1e-3, "{nearest}");
            // it ends on the way to `to`
            let end = *points.last().unwrap();
            let cross = (end[0] - corner[0]) * (to[1] - corner[1]) - (end[1] - corner[1]) * (to[0] - corner[0]);
            assert!(cross.abs() < 1e-3);
        }
    }

    #[test]
    fn straight_corners_and_no_radius_are_plain_lines() {
        let mut path = Path::new(0.01);
        path.move_to([0.0, 0.0]);
        path.arc_to([5.0, 0.0], [9.0, 0.0], 2.0);
        path.arc_to([9.0, 0.0], [9.0, 4.0], 0.0);
        assert_eq!(path.lines[0].points, [[0.0, 0.0], [5.0, 0.0], [9.0, 0.0]]);
    }

    #[test]
    fn curves_end_where_they_should_and_stay_close() {
        let mut path = Path::new(0.02);
        path.move_to([0.0, 0.0]);
        path.quad_to([5.0, 10.0], [10.0, 0.0]);
        let points = &path.lines[0].points;
        assert!(near(*points.last().unwrap(), [10.0, 0.0]));
        let highest = points.iter().map(|p| p[1]).fold(0.0, f32::max);
        assert!((highest - 5.0).abs() < 0.03, "{highest}");
        let mut round = Path::new(0.02);
        round.arc([0.0, 0.0], 5.0, 0.0, 7.0);
        assert!(near(*round.lines[0].points.last().unwrap(), [5.0, 0.0]));
        for pair in round.lines[0].points.windows(2) {
            let middle = [(pair[0][0] + pair[1][0]) / 2.0, (pair[0][1] + pair[1][1]) / 2.0];
            assert!(middle[0].hypot(middle[1]) > 5.0 - 0.021);
        }
    }

    #[test]
    fn a_line_after_a_closed_one_begins_at_its_start() {
        let mut path = Path::new(0.1);
        path.move_to([1.0, 1.0]);
        path.line_to([2.0, 1.0]);
        path.close();
        path.line_to([5.0, 5.0]);
        assert_eq!(path.lines[1].points, [[1.0, 1.0], [5.0, 5.0]]);
    }
}
