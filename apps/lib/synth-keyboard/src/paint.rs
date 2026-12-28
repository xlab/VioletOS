//! The strokes and fills of a 2D canvas on opaque pixels, as Skia draws them without a GPU: each
//! pixel takes as much of the colour as the shape covers of it.
use crate::path::{Line, Path, Point};
use std::f32::consts::PI;

/// How far a round end or corner may be from a circle, in pixels.
const BEND: f32 = 0.06;
/// Corners that turn less than this (its cosine) are pointed, which no one can see.
const SMOOTH: f32 = 0.8;
/// The part of a shape that is computed on each side of the picture, in pixels: a slope that is cut
/// off there is only wrong where it is cut.
const MARGIN: f32 = 40.0;

/// Where a shape goes: a point `p` of it to `x * p[0] + y * p[1] + at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    x: Point,
    y: Point,
    at: Point,
}

impl Place {
    pub fn scale(by: f32) -> Place {
        Place { x: [by, 0.0], y: [0.0, by], at: [0.0; 2] }
    }

    pub fn moved(self, x: f32, y: f32) -> Place {
        Place { at: self.map([x, y]), ..self }
    }

    pub fn scaled(self, x: f32, y: f32) -> Place {
        Place { x: self.x.map(|v| v * x), y: self.y.map(|v| v * y), ..self }
    }

    /// Clockwise, in radians.
    pub fn turned(self, angle: f32) -> Place {
        let (sin, cos) = angle.sin_cos();
        let along = |a: f32, b: f32| [self.x[0] * a + self.y[0] * b, self.x[1] * a + self.y[1] * b];
        Place { x: along(cos, sin), y: along(-sin, cos), ..self }
    }

    fn map(&self, [x, y]: Point) -> Point {
        [self.x[0] * x + self.y[0] * y + self.at[0], self.x[1] * x + self.y[1] * y + self.at[1]]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    /// 0xRRGGBB
    pub color: u32,
    pub alpha: f32,
}

/// An ink whose alpha is surely from 0 to 256.
#[derive(Clone, Copy)]
struct Tint {
    color: u32,
    alpha: f32,
}

impl Tint {
    /// None when it cannot be seen.
    fn new(ink: Ink) -> Option<Tint> {
        let alpha = ink.alpha.clamp(0.0, 1.0) * 256.0;
        (alpha >= 0.5).then_some(Tint { color: ink.color, alpha })
    }

    /// Of 256, for a pixel of which `part` is covered, at most all.
    fn share(&self, part: f32) -> u32 {
        (part * self.alpha + 0.5) as i32 as u32
    }

    fn over(&self, pixel: &mut u32, share: u32) {
        *pixel = mix([(*pixel, 256 - share), (self.color, share)]);
    }
}

/// Colours and the share of each, which are 256 together.
fn mix<const N: usize>(colors: [(u32, u32); N]) -> u32 {
    let sum = |mask: u32| colors.iter().map(|(color, share)| (color & mask) * share).sum::<u32>();
    0xFF00_0000 | (sum(0xFF00FF) + 0x800080) >> 8 & 0xFF00FF | (sum(0xFF00) + 0x8000) >> 8 & 0xFF00
}

/// As `f32::min` and `f32::max` for numbers: those also care for what is not a number, which costs
/// several times more in the loops here.
fn least(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

fn most(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// A small drawing of two colours, to draw it many times: x, y, and how much of that pixel the first
/// and the second colour are, of 255.
pub type Stamp = Box<[[u8; 4]]>;

/// The memory of a canvas, kept from picture to picture.
#[derive(Debug, Default)]
pub struct Painter {
    cells: Cells,
    pieces: Vec<Piece>,
}

/// Pixels to draw on, `0xFFRRGGBB`; nothing is drawn outside of them.
pub struct Canvas<'a> {
    painter: &'a mut Painter,
    pixels: &'a mut [u32],
    stride: usize,
    width: usize,
    height: usize,
}

impl Painter {
    /// The first of the pixels is the top left one of `width` times `height`.
    pub fn on<'a>(&'a mut self, pixels: &'a mut [u32], stride: usize, width: usize, height: usize) -> Canvas<'a> {
        let width = width.min(stride).min(pixels.len());
        // the last row may end where the picture ends
        let height = if width == 0 { 0 } else { height.min((pixels.len() - width) / stride + 1) };
        Canvas { painter: self, pixels, stride, width, height }
    }
}

impl Canvas<'_> {
    /// What a line winds around, also twice or backwards.
    pub fn fill(&mut self, path: &Path, place: Place, ink: Ink) {
        let Some(ink) = Tint::new(ink) else { return };
        let cells = &mut self.painter.cells;
        let Some(place) = cells.open(path, place, 0.0, [self.width, self.height]) else { return };
        for line in &path.lines {
            let Some(&first) = line.points.first() else { continue };
            let first = place.map(first);
            let mut from = first;
            for &point in &line.points[1..] {
                let to = place.map(point);
                cells.edge(from, to);
                from = to;
            }
            cells.edge(from, first);
        }
        self.pour(ink);
    }

    /// With round ends and corners. `width` is in the units of the path.
    pub fn stroke(&mut self, path: &Path, place: Place, width: f32, ink: Ink) {
        let [x, y] = [place.x, place.y].map(|axis| length(axis) * width);
        let hairs = x <= 1.0 && y <= 1.0;
        let Some(ink) = Tint::new(if hairs { Ink { alpha: ink.alpha * (x + y) / 2.0, ..ink } } else { ink }) else { return };
        if hairs {
            return self.hairs(path, place, ink);
        }
        let half = width / 2.0;
        let Painter { cells, pieces } = &mut *self.painter;
        let Some(place) = cells.open(path, place, half, [self.width, self.height]) else { return };
        let steps = (PI / (16.0 * BEND / x.max(y)).sqrt()).ceil().clamp(2.0, 32.0);
        let (sin, cos) = (PI / steps).sin_cos();
        let mut pen = Pen { cells, place, half, turn: [cos, sin] };
        // where two of its lines lie over each other, the colour is not twice as strong
        let several = path.lines.len() > 1;
        for line in &path.lines {
            pen.draw(line, pieces);
            if several {
                pen.cells.unite();
            }
        }
        if several {
            cells.take_united();
        }
        self.pour(ink);
    }

    /// Skia draws lines that are thinner than a pixel as one pixel wide, and paler. Their pieces are
    /// drawn one over the other, each pixel along them divided between the two nearest across.
    fn hairs(&mut self, path: &Path, place: Place, ink: Tint) {
        for line in &path.lines {
            let Some(&first) = line.points.first() else { continue };
            let closed = line.closed || ends_meet(line);
            // as much as half of a round dot covers
            let beyond = |end: Point, before: Point| {
                let way = [end[0] - before[0], end[1] - before[1]];
                let more = PI / 8.0 / length(way).max(1e-6);
                [end[0] + way[0] * more, end[1] + way[1] * more]
            };
            let first = place.map(first);
            let mut from = first;
            for (i, &point) in line.points.iter().enumerate().skip(1) {
                let to = place.map(point);
                let start = if i == 1 && !closed { beyond(from, to) } else { from };
                let end = if i + 1 == line.points.len() && !closed { beyond(to, from) } else { to };
                self.hair(start, end, ink);
                from = to;
            }
            if line.closed {
                self.hair(from, first, ink);
            }
        }
    }

    fn hair(&mut self, from: Point, to: Point, ink: Tint) {
        let flat = (to[0] - from[0]).abs() > (to[1] - from[1]).abs();
        let (along, across) = if flat { (0, 1) } else { (1, 0) };
        let (from, to) = if from[along] <= to[along] { (from, to) } else { (to, from) };
        let long = to[along] - from[along];
        // also not when it is not a number
        if !(long > 0.0 && long < 1e4 && from[across].abs() < 1e4) {
            return;
        }
        let slope = (to[across] - from[across]) / long;
        let (limits, steps) = ([self.width, self.height], [1, self.stride]);
        let (start, end) = (from[along].max(0.0) as usize, to[along].max(0.0) as usize);
        // in 65536ths, from the middle of the pixel before the line to it
        let mut middle = ((from[across] + slope * (start as f32 + 0.5 - from[along]) + 0.5) * 65536.0) as i32;
        let slope = (slope * 65536.0) as i32;
        let full = ink.share(1.0);
        for i in start..(end + 1).min(limits[along]) {
            let whole = if i == start || i == end {
                ink.share(most(least(to[along], (i + 1) as f32) - most(from[along], i as f32), 0.0))
            } else {
                full
            };
            let after = (whole * (middle as u32 >> 8 & 255)) >> 8;
            let pixel = middle >> 16;
            for (pixel, share) in [(pixel - 1, whole - after), (pixel, after)] {
                if pixel >= 0 && (pixel as usize) < limits[across] {
                    ink.over(&mut self.pixels[i * steps[along] + pixel as usize * steps[across]], share);
                }
            }
            middle = middle.wrapping_add(slope);
        }
    }

    /// What `draw` covers with 0xFF00 and with 0xFF, which stand for the two colours, on a picture of
    /// its own of at most 256 pixels each way.
    pub fn stamp_of(&mut self, width: usize, height: usize, draw: impl FnOnce(Canvas)) -> Stamp {
        let mut pixels = vec![0; width * height];
        draw(self.painter.on(&mut pixels, width, width, height));
        let all = pixels.iter().enumerate().map(|(i, pixel)| [(i % width) as u8, (i / width) as u8, (pixel >> 8) as u8, *pixel as u8]);
        all.filter(|[.., first, second]| first | second > 0).collect()
    }

    /// Draws a stamp with its top left pixel at a place, so many times as strong as it was made.
    pub fn stamp(&mut self, stamp: &Stamp, [left, top]: [i32; 2], colors: [u32; 2], strength: f32) {
        let strength = (strength.clamp(0.0, 9.0) * 257.0) as u32;
        let share = |part: u8, most: u32| ((u32::from(part) * strength + 128) >> 8).min(most);
        for &[x, y, first, second] in stamp {
            // one before the picture is far behind it as a usize
            let (x, y) = ((left + i32::from(x)) as usize, (top + i32::from(y)) as usize);
            if x < self.width && y < self.height {
                let pixel = &mut self.pixels[y * self.stride + x];
                let first = share(first, 256);
                let second = share(second, 256 - first);
                *pixel = mix([(*pixel, 256 - first - second), (colors[0], first), (colors[1], second)]);
            }
        }
    }

    /// Colours what the cells cover, and empties them.
    fn pour(&mut self, ink: Tint) {
        let Cells { of, width, height, left, top, .. } = &mut self.painter.cells;
        let (hidden, first) = ((-*left).max(0) as usize, (*left).max(0) as usize);
        let of = &mut of[..*width * *height];
        for (y, row) in of.chunks_exact(*width).enumerate() {
            let (hidden, shown) = row.split_at(hidden.min(row.len()));
            let mut covered: f32 = hidden.iter().sum();
            let from = (*top + y) * self.stride;
            for (cell, pixel) in shown.iter().zip(&mut self.pixels[from + first..from + self.width]) {
                covered += cell;
                match ink.share(least(covered.abs(), 1.0)) {
                    0 => {}
                    256 => *pixel = 0xFF00_0000 | ink.color,
                    share => ink.over(pixel, share),
                }
            }
        }
        of.fill(0.0);
    }
}

fn length([x, y]: Point) -> f32 {
    (x * x + y * y).sqrt()
}

fn ends_meet(line: &Line) -> bool {
    match (line.points.first(), line.points.last()) {
        (Some(a), Some(b)) => line.points.len() > 2 && (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-4,
        _ => false,
    }
}

/// The box around a shape. Each cell has the change of the covered part from the pixel left of it,
/// so an edge touches only the pixels it goes through.
#[derive(Debug, Default)]
struct Cells {
    /// All zero between two shapes.
    of: Vec<f32>,
    /// What the lines of a path cover that are done, not the change of it. All zero as well.
    united: Vec<f32>,
    /// Three more than pixels, for what comes after the last one.
    width: usize,
    height: usize,
    /// Parts of the shape are left or right of the box.
    cut: bool,
    left: isize,
    top: usize,
}

impl Cells {
    /// Makes room for a path with `reach` around it. The place within the box, unless none of it is
    /// in the picture.
    fn open(&mut self, path: &Path, place: Place, reach: f32, size: [usize; 2]) -> Option<Place> {
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for point in path.lines.iter().flat_map(|line| &line.points) {
            for k in 0..2 {
                low[k] = least(point[k], low[k]);
                high[k] = most(point[k], high[k]);
            }
        }
        let middle = place.map([(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0]);
        let [w, h] = [0, 1].map(|k| (high[k] - low[k]) / 2.0 + reach);
        let edges = |k: usize, before: f32, after: f32| {
            let half = place.x[k].abs() * w + place.y[k].abs() * h;
            let (from, to) = ((middle[k] - half).max(-before), (middle[k] + half).min(size[k] as f32 + after));
            // false when something is not a number
            (from < to && to > 0.0 && from < size[k] as f32).then(|| (from.floor(), to.ceil()))
        };
        let ((left, right), (top, bottom)) = (edges(0, MARGIN, MARGIN)?, edges(1, 0.0, 0.0)?);
        self.width = (right - left) as usize + 3;
        self.cut = left == -MARGIN || right == size[0] as f32 + MARGIN;
        self.height = (bottom - top) as usize;
        (self.left, self.top) = (left as isize, top as usize);
        let cells = self.width * self.height;
        if self.of.len() < cells {
            self.of.resize(cells, 0.0);
            self.united.resize(cells, 0.0);
        }
        Some(Place { at: [place.at[0] - left, place.at[1] - top], ..place })
    }

    /// Moves a line there, for a path of several.
    fn unite(&mut self) {
        let rows = self.of.chunks_exact_mut(self.width).zip(self.united.chunks_exact_mut(self.width));
        for (row, united) in rows.take(self.height) {
            let mut covered = 0.0;
            for (cell, united) in row.iter_mut().zip(united) {
                covered += std::mem::take(cell);
                *united = most(*united, least(covered.abs(), 1.0));
            }
        }
    }

    fn take_united(&mut self) {
        let rows = self.of.chunks_exact_mut(self.width).zip(self.united.chunks_exact_mut(self.width));
        for (row, united) in rows.take(self.height) {
            let mut before = 0.0;
            for (cell, united) in row.iter_mut().zip(united) {
                let covered = std::mem::take(united);
                *cell = covered - before;
                before = covered;
            }
        }
    }

    /// One side of a shape, in the units of the box: what is right of it is covered.
    fn edge(&mut self, from: Point, to: Point) {
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let top = most(least(from[1], to[1]), 0.0);
        let bottom = least(most(from[1], to[1]), self.height as f32);
        // a slope from less than this could be infinite
        if bottom - top < 1e-6 {
            return;
        }
        let slope = dx / dy;
        // the height of the part of it that is above or below one pixel
        let steep = least((dy / dx).abs(), 1e9);
        let down = 1f32.copysign(dy);
        let edge = (self.width - 3) as f32;
        let mut x = from[0] + (top - from[1]) * slope;
        let mut y = top;
        let mut row = top as i32 as usize;
        while let Some(cells) = self.of.get_mut(row * self.width..(row + 1) * self.width) {
            row += 1;
            let until = least(bottom, row as i32 as f32);
            let tall = until - y;
            let next = x + slope * tall;
            let (mut start, mut end) = (least(x, next), most(x, next));
            if self.cut {
                (start, end) = (least(most(start, 0.0), edge), least(most(end, 0.0), edge));
            }
            slice(cells, start, end, tall, steep, down);
            if until >= bottom {
                return;
            }
            (x, y) = (next, until);
        }
    }
}

/// The part of an edge within one row of pixels, `tall` high, from `start` to `end`. A cell takes
/// what is covered of its pixel, less what is of the one before it.
fn slice(cells: &mut [f32], start: f32, end: f32, tall: f32, steep: f32, down: f32) {
    let first = start as i32;
    let after = (first + 1) as f32;
    let past = most(end - after, 0.0);
    let Some(cells) = cells.get_mut(first as usize..) else { return };
    if past <= 1.0 {
        // most edges go through one or two pixels
        let second = steep * past * past / 2.0;
        let covered = tall * (after - (start + end) / 2.0) + second;
        if let [a, b, c, ..] = cells {
            *a += covered * down;
            *b += (tall - second - covered) * down;
            *c += second * down;
        }
        return;
    }
    let mut before = 0.0;
    let mut right = after;
    for cell in cells {
        let (reached, past) = (right - start, right - end);
        let covered = if reached < 1.0 {
            steep * reached * reached / 2.0
        } else if past < 0.0 {
            steep * (reached - 0.5)
        } else {
            let rest = most(1.0 - past, 0.0);
            tall - steep * rest * rest / 2.0
        };
        *cell += (covered - before) * down;
        if past >= 1.0 {
            return;
        }
        before = covered;
        right += 1.0;
    }
}

/// A piece of a line: where it begins, the way it goes (one unit), and how long it is.
#[derive(Clone, Copy, Debug)]
struct Piece {
    at: Point,
    way: Point,
    long: f32,
}

/// Draws the outline of a line, both sides at once, in the units of the path.
struct Pen<'a> {
    cells: &'a mut Cells,
    place: Place,
    half: f32,
    /// The cosine and sine of the steps of a round.
    turn: [f32; 2],
}

/// The two sides of a line at a point, in the units of the box.
type Sides = [Point; 2];

impl Pen<'_> {
    fn draw(&mut self, line: &Line, pieces: &mut Vec<Piece>) {
        let closed = line.closed || ends_meet(line);
        pieces.clear();
        let mut add = |from: Point, to: Point| {
            let (x, y) = (to[0] - from[0], to[1] - from[1]);
            let long = length([x, y]);
            if long > 1e-5 {
                pieces.push(Piece { at: from, way: [x / long, y / long], long });
            }
        };
        for pair in line.points.windows(2) {
            add(pair[0], pair[1]);
        }
        let Some((&first, &end)) = line.points.first().zip(line.points.last()) else { return };
        if closed {
            add(end, first);
        }
        let Some((first, last)) = pieces.first().zip(pieces.last()) else { return };
        let mut sides;
        let mut finish = None;
        if closed {
            let (arrive, leave) = self.corner(last, first);
            finish = Some(arrive);
            sides = leave;
        } else {
            let across = self.across(first);
            sides = self.sides(first.at, across);
            self.round(first.at, across.map(|v| -v), across);
        }
        for pair in pieces.windows(2) {
            let (arrive, leave) = self.corner(&pair[0], &pair[1]);
            self.straight(sides, arrive);
            sides = leave;
        }
        let arrive = finish.unwrap_or_else(|| {
            let across = self.across(last);
            self.round(end, across, across.map(|v| -v));
            self.sides(end, across)
        });
        self.straight(sides, arrive);
    }

    /// From the middle of a piece to its left side, looking along it with y upwards.
    fn across(&self, piece: &Piece) -> Point {
        [-piece.way[1] * self.half, piece.way[0] * self.half]
    }

    fn sides(&self, at: Point, across: Point) -> Sides {
        [1.0, -1.0].map(|side| self.place.map([at[0] + side * across[0], at[1] + side * across[1]]))
    }

    /// There on one side, back on the other.
    fn straight(&mut self, from: Sides, to: Sides) {
        self.cells.edge(from[0], to[0]);
        self.cells.edge(to[1], from[1]);
    }

    /// The sides where the first of two pieces ends and where the second begins.
    fn corner(&mut self, first: &Piece, second: &Piece) -> (Sides, Sides) {
        let at = second.at;
        let (a, b) = (self.across(first), self.across(second));
        let dot = first.way[0] * second.way[0] + first.way[1] * second.way[1];
        let cross = first.way[0] * second.way[1] - first.way[1] * second.way[0];
        // where the sides meet, unless a piece is too short to get there or the line turns back
        let meets = dot > -0.99 && self.half * cross.abs() <= first.long.min(second.long) * (1.0 + dot);
        let point = self.sides(at, [(a[0] + b[0]) / (1.0 + dot), (a[1] + b[1]) / (1.0 + dot)]);
        if dot > SMOOTH && meets {
            return (point, point);
        }
        let (mut arrive, mut leave) = (self.sides(at, a), self.sides(at, b));
        let left_inside = cross > 0.0;
        let inside = if left_inside { 0 } else { 1 };
        if left_inside {
            self.round(at, b.map(|v| -v), a.map(|v| -v));
        } else {
            self.round(at, a, b);
        }
        if meets {
            (arrive[inside], leave[inside]) = (point[inside], point[inside]);
        } else {
            // through the corner itself: both pieces are whole, and what both cover counts once
            let middle = self.place.map(at);
            let (from, to) = if left_inside { (arrive[0], leave[0]) } else { (leave[1], arrive[1]) };
            self.cells.edge(from, middle);
            self.cells.edge(middle, to);
        }
        (arrive, leave)
    }

    /// Around a point, always the same way.
    fn round(&mut self, at: Point, from: Point, to: Point) {
        let [cos, sin] = self.turn;
        let mut arm = from;
        let mut last = self.place.map([at[0] + from[0], at[1] + from[1]]);
        // 32 steps are half a round at most
        for _ in 0..32 {
            arm = [arm[0] * cos + arm[1] * sin, arm[1] * cos - arm[0] * sin];
            if arm[0] * to[1] - arm[1] * to[0] >= 0.0 {
                break;
            }
            let next = self.place.map([at[0] + arm[0], at[1] + arm[1]]);
            self.cells.edge(last, next);
            last = next;
        }
        self.cells.edge(last, self.place.map([at[0] + to[0], at[1] + to[1]]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: usize = 40;
    const WHITE: Ink = Ink { color: 0xFFFFFF, alpha: 1.0 };

    fn draw(what: impl Fn(&mut Canvas)) -> Vec<u32> {
        let mut pixels = vec![0xFF00_0000; SIZE * SIZE];
        what(&mut Painter::default().on(&mut pixels, SIZE, SIZE, SIZE));
        pixels
    }

    /// The light of all pixels, in whole ones.
    fn light(pixels: &[u32]) -> f32 {
        pixels.iter().map(|pixel| (pixel & 255) as f32 / 255.0).sum()
    }

    fn path(points: &[Point]) -> Path {
        let mut path = Path::new(0.01);
        path.move_to(points[0]);
        points[1..].iter().for_each(|&point| path.line_to(point));
        path
    }

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.01 * b.max(10.0), "{a} is not {b}");
    }

    #[test]
    fn a_shape_gives_as_much_light_as_its_area() {
        let mut round = Path::new(0.002);
        round.arc([0.0; 2], 1.0, 0.0, 7.0);
        for (x, y) in [(20.0, 20.0), (20.3, 19.6), (18.77, 21.1)] {
            let place = Place::scale(1.0).moved(x, y);
            near(light(&draw(|to| to.fill(&round, place.scaled(7.0, 7.0), WHITE))), PI * 49.0);
            near(light(&draw(|to| to.fill(&round, place.scaled(-7.0, 3.0).turned(0.4), WHITE))), PI * 21.0);
            // a ring, and a line that has a corner and round ends
            near(light(&draw(|to| to.stroke(&round, place.scaled(7.0, 7.0), 3.0 / 7.0, WHITE))), PI * (8.5 * 8.5 - 5.5 * 5.5));
            let bent = path(&[[-9.0, 1.0], [3.0, 1.0], [3.0, 11.0]]);
            // the square of the corner is in both, a quarter of it is round
            let area = 22.0 * 3.0 - 9.0 / 4.0 + PI * 2.25 * 1.25;
            near(light(&draw(|to| to.stroke(&bent, place, 3.0, WHITE))), area);
        }
    }

    #[test]
    fn lines_that_lie_over_each_other_are_not_brighter() {
        let once = path(&[[5.2, 9.7], [30.0, 14.0]]);
        let mut twice = once.clone();
        twice.lines.extend(path(&[[30.0, 14.0], [5.2, 9.7]]).lines);
        let half = Ink { alpha: 0.5, ..WHITE };
        let [once, twice] = [once, twice].map(|path| draw(|to| to.stroke(&path, Place::scale(1.0), 2.5, half)));
        assert_eq!(once, twice);
        assert!(once.iter().all(|pixel| pixel & 255 <= 128));
        let cross = path(&[[5.0, 5.0], [30.0, 30.0], [30.0, 5.0], [5.0, 30.0]]);
        assert!(draw(|to| to.stroke(&cross, Place::scale(1.0), 2.5, half)).iter().all(|pixel| pixel & 255 <= 128));
    }

    #[test]
    fn a_line_thinner_than_a_pixel_is_paler() {
        let line = path(&[[5.0, 9.5], [30.0, 9.5]]);
        let thin = draw(|to| to.stroke(&line, Place::scale(1.0), 0.5, WHITE));
        assert_eq!([8, 9, 10].map(|y| thin[y * SIZE + 20] & 255), [0, 128, 0]);
        let steep = draw(|to| to.stroke(&line, Place::scale(1.0).moved(30.25, 0.0).turned(PI / 2.0), 0.5, WHITE));
        assert_eq!([19, 20, 21].map(|x| steep[20 * SIZE + x] & 255), [0, 96, 32]);
    }

    #[test]
    fn a_stamp_looks_like_what_it_was_made_of() {
        // a triangle that is filled with one colour and drawn around with the other
        let triangle = path(&[[3.0, 12.0], [9.5, 2.5], [15.0, 11.0], [3.0, 12.0]]);
        let shape = |to: &mut Canvas, x: f32, y: f32, [line, body]: [u32; 2]| {
            let place = Place::scale(1.0).moved(x, y);
            to.fill(&triangle, place, Ink { color: body, alpha: 1.0 });
            to.stroke(&triangle, place, 1.7, Ink { color: line, alpha: 1.0 });
        };
        let colors = [0xEFECE4, 0x3050D0];
        for (x, y) in [(9, 14), (-6, 30), (30, -5), (-90, 7), (7, 90)] {
            let drawn = draw(|to| shape(to, x as f32, y as f32, colors));
            let stamped = draw(|to| {
                let stamp = to.stamp_of(18, 16, |mut canvas| shape(&mut canvas, 0.0, 0.0, [0xFF00, 0xFF]));
                to.stamp(&stamp, [x, y], colors, 1.0);
            });
            let differ = |a: u32, b: u32| [16, 8, 0].iter().any(|shift| (a >> shift & 255).abs_diff(b >> shift & 255) > 2);
            assert!(!drawn.iter().zip(&stamped).any(|(a, b)| differ(*a, *b)), "{x} {y}");
        }
    }

    #[test]
    fn what_is_outside_changes_nothing_inside() {
        let bird = path(&[[-6.0, 3.0], [8.0, -9.0], [14.0, 6.0], [2.0, 12.0], [-6.0, 3.0]]);
        let place = |x: f32, y: f32| Place::scale(1.0).moved(x, y).turned(0.3);
        for (x, y) in [(0, 0), (0, 20), (20, 39), (39, 39), (38, 3), (3, 1)] {
            let whole = {
                let mut pixels = vec![0xFF00_0000; 3 * SIZE * 3 * SIZE];
                let mut painter = Painter::default();
                let mut to = painter.on(&mut pixels, 3 * SIZE, 3 * SIZE, 3 * SIZE);
                let place = place((SIZE + x) as f32 + 0.3, (SIZE + y) as f32 + 0.6);
                to.fill(&bird, place, Ink { alpha: 0.4, ..WHITE });
                to.stroke(&bird, place, 2.0, WHITE);
                to.stroke(&bird, place, 0.7, Ink { color: 0xFF, alpha: 0.5 });
                pixels
            };
            let part = draw(|to| {
                let place = place(x as f32 + 0.3, y as f32 + 0.6);
                to.fill(&bird, place, Ink { alpha: 0.4, ..WHITE });
                to.stroke(&bird, place, 2.0, WHITE);
                to.stroke(&bird, place, 0.7, Ink { color: 0xFF, alpha: 0.5 });
            });
            for (row, expected) in part.chunks(SIZE).zip(whole.chunks(3 * SIZE).skip(SIZE)) {
                for (a, b) in row.iter().zip(&expected[SIZE..]) {
                    assert!((a & 255).abs_diff(b & 255) <= 1, "{x} {y}: {a:x} is not {b:x}");
                }
            }
        }
    }
}
