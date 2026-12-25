"""The pictures of applications that the Faceplate design does not have, in the form of its own data.
tools/import_faceplate.py adds them to the design's."""
import math
import random

# where a dial of five by five dots points, by eighths of a turn from the top
POINT = [(2, 1), (3, 1), (3, 2), (3, 3), (2, 3), (1, 3), (1, 2), (1, 1)]
# a wave of eight by five dots: the row of each column's dot
WAVE = [2, 1, 0, 1, 2, 3, 4, 3]


def synth_dots(turn=1, step=0, down=None):
    """A dial that points to `turn` and a wave, `step` dots on its way, over four keys: `down` is a dot lower."""
    rows = [["."] * 16 for _ in range(16)]
    for y, ring in enumerate([".###.", "#...#", "#.#.#", "#...#", ".###."]):
        rows[y][:5] = ring
    x, y = POINT[turn]
    rows[y][x] = "#"
    for x in range(8):
        rows[WAVE[(x - step) % 8]][7 + x] = "#"
    for key, narrow in enumerate(["##.", ".#.", ".#.", ".##"]):
        for i, part in enumerate([narrow] * 4 + ["###"] * 4):
            rows[7 + i + (key == down)][4 * key:4 * key + 3] = part
    return ["".join(row) for row in rows]


def synth_strokes():
    """The same on a field of 100 by 100, as lines: their width and points."""
    dial = [(29 + 14 * math.sin(a / 12 * math.pi), 28 - 14 * math.cos(a / 12 * math.pi)) for a in range(25)]
    wave = [(53 + x, 28 - 13 * math.sin(x / 16 * math.pi)) for x in range(0, 33, 2)]
    keys = [(14, 53), (86, 53), (86, 86), (14, 86), (14, 53)]
    return [(6, dial), (5, [(29, 28), (36, 21)]), (6, wave), (6, keys),
            (6, [(38, 53), (38, 86)]), (6, [(62, 53), (62, 86)]), (12, [(38, 56), (38, 68)]), (12, [(62, 56), (62, 68)])]


def by_hand(strokes, share, seed):
    """The first `share` of the strokes in a marker's hand: twice, in small steps that miss a little."""
    rng = random.Random(seed)
    left = share * sum(math.dist(a, b) for _, line in strokes for a, b in zip(line, line[1:]))
    markup = []
    for width, line in strokes:
        dots = [line[0]]
        for a, b in zip(line, line[1:]):
            steps = max(1, round(math.dist(a, b) / 3))
            for k in range(1, steps + 1):
                if left <= 0:
                    break
                dots.append((a[0] + (b[0] - a[0]) * k / steps, a[1] + (b[1] - a[1]) * k / steps))
                left -= math.dist(a, b) / steps
        if len(dots) < 2:
            break
        for thick, miss in ((0.9, 0.7), (0.65, 1.3)):
            path = " L".join(f"{x + rng.uniform(-miss, miss):.1f} {y + rng.uniform(-miss, miss):.1f}" for x, y in dots)
            markup.append(f'<path d="M{path}" stroke-width="{width * thick:.1f}"/>')
    return "".join(markup)


DOTS = {
    "synth": {
        "fps": 9,
        "frames": [synth_dots()] + [synth_dots(turn, step, key) for step, (turn, key) in enumerate(zip(
            [1, 2, 2, 3, 3, 4, 4, 3, 3, 2, 2, 1, 1, 1, 1, 1], [0, 0, 0, 2, 2, 2, 1, 1, 1, 3, 3, 3, 2, 2, 2, None]), 1)],
        "small": [
            ".#...#...",
            "#.#.#.#.#",
            "...#...#.",
            ".........",
            "#...#...#",
            "#...#...#",
            "##.###.##",
            "##.###.##",
            "##.###.##",
        ],
        "join": "strokes",
    },
}
# As the design's: the picture, six steps in which it is drawn, and then it trembles.
MARKS = {
    "synth": {
        "fps": 9,
        "from": 7,
        "frames": [by_hand(synth_strokes(), min(1, (i or 6) / 6), max(0, i - 6)) for i in range(12)],
    },
}
