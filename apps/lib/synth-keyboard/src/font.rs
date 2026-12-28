//! The font of the caps and of the little screen: single strokes, ten units high.
use crate::path::Path;

/// The strokes of a glyph, divided by `|`: `l` a line from point to point, `r2.4` one with corners
/// of that radius (`!` keeps one sharp), `z2.4` the same closed, `o` a circle by its middle and radius.
const GLYPHS: [(char, f32, &str); 61] = [
    ('A', 7.8, "l 0 10 3.9 0 7.8 10|l 1.3 6.8 6.5 6.8"),
    ('B', 7.2, "l 0 0 0 10|r2.4 0 0 6.7 0 6.7 4.8 0 4.8|r2.6 0 4.8 7.2 4.8 7.2 10 0 10"),
    ('C', 7.4, "r3.2 7.4 2.6 7.4 0 0 0 0 10 7.4 10 7.4 7.4"),
    ('D', 7.4, "r4 0 0 7.4 0 7.4 10 0 10|l 0 0 0 10"),
    ('E', 6.4, "l 6.4 0 0 0 0 10 6.4 10|l 0 4.9 5.6 4.9"),
    ('F', 6.2, "l 6.2 0 0 0 0 10|l 0 4.9 5.4 4.9"),
    ('G', 7.5, "r3.2 7.4 2.4 7.4 0 0 0 0 10 7.5 10 !7.5 5.4 4.2 5.4"),
    ('H', 7.2, "l 0 0 0 10|l 7.2 0 7.2 10|l 0 4.9 7.2 4.9"),
    ('I', 0.0, "l 0 0 0 10"),
    ('J', 5.6, "r2.8 5.6 0 5.6 10 0 10 0 7.2"),
    ('K', 6.8, "l 0 0 0 10|l 6.5 0 0 6.2|l 2.5 3.9 6.8 10"),
    ('L', 5.8, "l 0 0 0 10 5.8 10"),
    ('M', 8.6, "l 0 10 0 0 4.3 6.2 8.6 0 8.6 10"),
    ('N', 7.2, "l 0 10 0 0 7.2 10 7.2 0"),
    ('O', 8.0, "z3.4 0 0 8 0 8 10 0 10"),
    ('P', 6.9, "l 0 10 0 0|r2.7 0 0 6.9 0 6.9 5.5 0 5.5"),
    ('Q', 8.0, "z3.4 0 0 8 0 8 10 0 10|l 5.2 7.2 8.3 10.7"),
    ('R', 7.0, "l 0 10 0 0|r2.7 0 0 6.9 0 6.9 5.5 0 5.5|l 3.7 5.5 7 10"),
    ('S', 7.2, "r2.45 7 2.3 7 0 0.2 0 0.2 4.9 7.2 4.9 7.2 10 0 10 0 7.7"),
    ('T', 7.2, "l 0 0 7.2 0|l 3.6 0 3.6 10"),
    ('U', 7.4, "r3.2 0 0 0 10 7.4 10 7.4 0"),
    ('V', 7.6, "l 0 0 3.8 10 7.6 0"),
    ('W', 11.0, "l 0 0 2.7 10 5.5 1.6 8.3 10 11 0"),
    ('X', 7.2, "l 0 0 7.2 10|l 7.2 0 0 10"),
    ('Y', 7.4, "l 0 0 3.7 5.3 7.4 0|l 3.7 5.3 3.7 10"),
    ('Z', 7.0, "l 0 0 7 0 0 10 7 10"),
    ('0', 7.2, "z3.2 0 0 7.2 0 7.2 10 0 10"),
    ('1', 2.4, "l 0 2.2 2.4 0 2.4 10"),
    ('2', 7.2, "r2.7 0 2.7 0 0 7 0 7 4.5 !0 10 7.2 10"),
    ('3', 7.2, "r2.4 0 2.2 0 0 7 0 7 4.9 2.6 4.9|r2.5 2.6 4.9 7.2 4.9 7.2 10 0 10 0 7.7"),
    ('4', 7.4, "l 5.5 10 5.5 0 0 7 7.4 7"),
    ('5', 7.0, "l 6.4 0 0.5 0 0.3 4.3|r2.7 0.3 4.3 7 4.3 7 10 0 10 0 7.7"),
    ('6', 7.0, "r3 6.5 2 6.5 0 0 0 0 7.2|z2.7 0 4.4 7 4.4 7 10 0 10"),
    ('7', 6.8, "l 0 0 6.8 0 2.5 10"),
    ('8', 7.0, "z2.3 0.4 0 6.6 0 6.6 4.7 0.4 4.7|z2.6 0 4.7 7 4.7 7 10 0 10"),
    ('9', 7.0, "r3 0.5 8 0.5 10 7 10 7 2.8|z2.7 0 0 7 0 7 5.6 0 5.6"),
    ('│', 0.0, "l 0 0 0 10"),
    ('-', 5.0, "l 0 5.4 5 5.4"),
    ('/', 5.0, "l 5 -0.5 0 10.5"),
    (':', 0.0, "o 0 3.4 .5|o 0 8.6 .5"),
    (';', 1.0, "o 1 3.4 .5|l 1 8.4 0 11"),
    ('(', 2.6, "r5 2.6 -1 0 1 0 9 2.6 11"),
    (')', 2.6, "r5 0 -1 2.6 1 2.6 9 0 11"),
    ('$', 7.0, "r2.3 6.8 2.4 6.8 0.6 0.2 0.6 0.2 5 7 5 7 9.4 0 9.4 0 7.6|l 3.5 -1 3.5 11"),
    ('&', 7.6, "r1.9 7.6 10 1.4 3.2 1.4 0 5.2 0 5.2 3.4 0 5.6 0 10 5 10 7.2 5.6"),
    ('@', 9.6, "r3.6 7.6 10 0 10 0 0 9.6 0 9.6 7 6.6 7 6.6 3|z1.9 3 3 6.6 3 6.6 7 3 7"),
    ('.', 0.0, "o 0 9.5 .6"),
    (',', 1.0, "l 1 8.8 0 11.6"),
    ('?', 6.2, "r2.6 0 2.4 0 0 6.2 0 6.2 5 3.1 5 3.1 7|o 3.1 9.5 .5"),
    ('!', 0.0, "l 0 0 0 6.8|o 0 9.5 .5"),
    ('\'', 0.0, "l 0 0 0 3"),
    ('"', 2.6, "l 0 0 0 3|l 2.6 0 2.6 3"),
    ('#', 7.4, "l 2.4 0.4 1.4 9.6|l 6 0.4 5 9.6|l 0 3.3 7.4 3.3|l 0 6.7 7.4 6.7"),
    ('s', 4.6, "r1.7 4.4 4.7 4.4 3.3 0.1 3.3 0.1 6.6 4.6 6.6 4.6 10 0 10 0 8.7"),
    ('h', 4.8, "l 0 0 0 10|r2.3 0 6 0 3.3 4.8 3.3 4.8 10"),
    ('i', 0.0, "l 0 3.3 0 10|o 0 0.7 .3"),
    ('f', 3.3, "r1.9 3.3 0 1.2 0 1.2 10|l 0 3.4 3.1 3.4"),
    ('t', 3.3, "r1.9 1.2 0.8 1.2 10 3.3 10|l 0 3.4 3.1 3.4"),
    ('a', 4.9, "r1.9 0.4 3.3 4.9 3.3 !4.9 10|z1.7 0 6 4.9 6 4.9 10 0 10"),
    ('b', 5.2, "l 0 0 0 10|z2.3 0 3.3 5.2 3.3 5.2 10 0 10"),
    ('c', 4.8, "r2.3 4.8 4.9 4.8 3.3 0 3.3 0 10 4.8 10 4.8 8.4"),
];

pub const TRACKING: f32 = 2.7;

fn glyph(c: char) -> Option<&'static (char, f32, &'static str)> {
    GLYPHS.iter().find(|glyph| glyph.0 == c)
}

fn width(c: char) -> f32 {
    if c == ' ' { 4.0 } else { glyph(c).map_or(0.0, |glyph| glyph.1) }
}

/// The width of a text in units of the glyphs.
pub fn measure(text: &str, tracking: f32) -> f32 {
    text.chars().map(|c| width(c) + tracking).sum::<f32>() - tracking
}

/// Each glyph of a text with where it begins, in units of the glyphs. A path for each: where the
/// strokes of one glyph cross, the ink is not twice as strong. `bend` as in [`Path::new`].
pub fn strokes(text: &str, tracking: f32, bend: f32) -> impl Iterator<Item = (f32, Path)> + '_ {
    let mut x = 0.0;
    text.chars().filter_map(move |c| {
        let at = x;
        x += width(c) + tracking;
        glyph(c).map(|glyph| (at, trace(glyph.2, bend)))
    })
}

fn trace(strokes: &str, bend: f32) -> Path {
    let mut path = Path::new(bend);
    for stroke in strokes.split('|') {
        let mut words = stroke.split(' ');
        let kind = words.next().unwrap_or("");
        let radius: f32 = kind[1..].parse().unwrap_or(0.0);
        let mut points = Vec::new();
        while let Some(x) = words.next() {
            let sharp = x.starts_with('!');
            let y = words.next().unwrap_or("0");
            let number = |word: &str| word.trim_start_matches('!').parse::<f32>().expect("a number in a glyph");
            points.push((number(x), number(y), if sharp { 0.0 } else { radius }));
            if kind == "o" {
                break;
            }
        }
        match &kind[..1] {
            "o" => {
                let radius = stroke.rsplit(' ').next().and_then(|r| r.parse().ok()).unwrap_or(0.0);
                let (x, y, _) = points[0];
                path.move_to([x + radius, y]);
                path.arc([x, y], radius, 0.0, 7.0);
            }
            "z" => {
                path.move_to([(points[0].0 + points[1].0) / 2.0, (points[0].1 + points[1].1) / 2.0]);
                for i in 1..=points.len() {
                    let (corner, next) = (points[i % points.len()], points[(i + 1) % points.len()]);
                    path.arc_to([corner.0, corner.1], [next.0, next.1], corner.2);
                }
                path.close();
            }
            _ => {
                path.move_to([points[0].0, points[0].1]);
                for (i, corner) in points.iter().enumerate().skip(1) {
                    match points.get(i + 1) {
                        Some(next) if corner.2 > 0.0 => path.arc_to([corner.0, corner.1], [next.0, next.1], corner.2),
                        _ => path.line_to([corner.0, corner.1]),
                    }
                }
            }
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_can_be_drawn() {
        for (c, width, _) in GLYPHS {
            let (at, path) = strokes(&c.to_string(), TRACKING, 0.05).next().unwrap();
            assert_eq!(at, 0.0);
            assert!(!path.lines.is_empty(), "{c}");
            for [x, y] in path.lines.iter().flat_map(|line| &line.points) {
                assert!((-0.7..=width + 1.0).contains(x) && (-1.1..=12.1).contains(y), "{c}: {x} {y}");
            }
        }
    }

    #[test]
    fn a_text_is_as_wide_as_its_glyphs() {
        assert_eq!(measure("140", 3.2), 2.4 + 7.4 + 7.2 + 2.0 * 3.2);
        assert_eq!(measure("A B", 1.0), 7.8 + 4.0 + 7.2 + 2.0);
        let starts: Vec<f32> = strokes("A B", 1.0, 0.1).map(|(at, _)| at).collect();
        assert_eq!(starts, [0.0, 7.8 + 1.0 + 4.0 + 1.0]);
    }
}
