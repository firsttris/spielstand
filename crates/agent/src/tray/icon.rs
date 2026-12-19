//! The tray icon, drawn in code: the shield of the logo (`docs/logo.svg`), filled in the colour of
//! the state, with a white sign in it. Carried as pixmaps in the protocol, so the icon comes
//! with the binary and an update that replaces only the binary keeps it right.

use std::sync::OnceLock;

use super::view::Look;

/// One square picture: width, height and ARGB32 pixels in network byte order, as
/// `org.kde.StatusNotifierItem` carries it (`a(iiay)`).
pub type Pixmap = (i32, i32, Vec<u8>);

/// The sizes panels ask for most; each picks the closest.
const SIZES: [u32; 5] = [16, 22, 32, 48, 64];
/// Samples per pixel along each axis, for smooth edges.
const SAMPLES: u32 = 4;

type Point = (f32, f32);

/// The shield of the logo in its 32×32 box: `M16 6l8 3.5v6.5c0 5-3.4 8.4-8 10-4.6-1.6-8-5-8-10V9.5z`,
/// widened a little to fill the small tray sizes.
fn shield() -> Vec<Point> {
    let cubic = |p0: Point, p1: Point, p2: Point, p3: Point| {
        (1..=8).map(move |i| {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            let at = |a: f32, b: f32, c: f32, d: f32| {
                u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
            };
            (at(p0.0, p1.0, p2.0, p3.0), at(p0.1, p1.1, p2.1, p3.1))
        })
    };
    let mut outline = vec![(16.0, 2.5), (27.0, 6.8), (27.0, 15.5)];
    outline.extend(cubic((27.0, 15.5), (27.0, 22.0), (22.5, 26.5), (16.0, 29.5)));
    outline.extend(cubic((16.0, 29.5), (9.5, 26.5), (5.0, 22.0), (5.0, 15.5)));
    outline.push((5.0, 6.8));
    outline
}

/// The sign in the shield, as strokes (polylines) in the same box.
fn sign(look: Look) -> Vec<Vec<Point>> {
    match look {
        Look::Connected => vec![vec![(10.5, 16.0), (14.5, 20.0), (21.5, 13.0)]],
        Look::Offline => vec![vec![(11.0, 16.0), (21.0, 16.0)]],
        Look::Working => vec![
            vec![(16.0, 22.0), (16.0, 10.5)],
            vec![(11.5, 15.0), (16.0, 10.5), (20.5, 15.0)],
        ],
        Look::Conflict | Look::Problem => {
            vec![vec![(16.0, 9.5), (16.0, 17.5)], vec![(16.0, 22.0), (16.0, 22.0)]]
        }
    }
}

/// The fill: green when all is well, grey offline, blue at work, orange for a conflict, red for a
/// problem (Tailwind's 600 shades, as in the web UI).
fn colour(look: Look) -> [u8; 3] {
    match look {
        Look::Connected => [0x16, 0xa3, 0x4a],
        Look::Offline => [0x71, 0x71, 0x7a],
        Look::Working => [0x25, 0x63, 0xeb],
        Look::Conflict => [0xea, 0x58, 0x0c],
        Look::Problem => [0xdc, 0x26, 0x26],
    }
}

const STROKE: f32 = 3.2;

fn inside(polygon: &[Point], (x, y): Point) -> bool {
    let mut crossings = false;
    for (i, &(x1, y1)) in polygon.iter().enumerate() {
        let (x2, y2) = polygon[(i + 1) % polygon.len()];
        if (y1 > y) != (y2 > y) && x < x1 + (y - y1) / (y2 - y1) * (x2 - x1) {
            crossings = !crossings;
        }
    }
    crossings
}

fn distance_to_segment((px, py): Point, (ax, ay): Point, (bx, by): Point) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let length = dx * dx + dy * dy;
    let t = if length == 0.0 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / length).clamp(0.0, 1.0)
    };
    let (cx, cy) = (ax + t * dx, ay + t * dy);
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

fn on_stroke(strokes: &[Vec<Point>], point: Point) -> bool {
    strokes.iter().any(|line| {
        line.iter()
            .zip(line.iter().skip(1).chain(line.last()))
            .any(|(&a, &b)| distance_to_segment(point, a, b) <= STROKE / 2.0)
    })
}

/// Draws one state at one size.
pub fn render(look: Look, size: u32) -> Pixmap {
    let (outline, strokes, [r, g, b]) = (shield(), sign(look), colour(look));
    let scale = 32.0 / size as f32;
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut fill, mut white) = (0u32, 0u32);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let point = (
                        (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) * scale,
                        (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) * scale,
                    );
                    if inside(&outline, point) {
                        fill += 1;
                        if on_stroke(&strokes, point) {
                            white += 1;
                        }
                    }
                }
            }
            let samples = SAMPLES * SAMPLES;
            // Straight (not premultiplied) alpha; the sign blends from the fill to white.
            let mix = |c: u8| ((c as u32 * (fill - white) + 255 * white) / fill.max(1)) as u8;
            let alpha = (fill * 255 / samples) as u8;
            data.extend([alpha, mix(r), mix(g), mix(b)]);
        }
    }
    (size as i32, size as i32, data)
}

/// Every size of one state, drawn once per process.
pub fn pixmaps(look: Look) -> Vec<Pixmap> {
    static DRAWN: OnceLock<Vec<(Look, Vec<Pixmap>)>> = OnceLock::new();
    DRAWN
        .get_or_init(|| {
            [
                Look::Connected,
                Look::Offline,
                Look::Working,
                Look::Conflict,
                Look::Problem,
            ]
            .into_iter()
            .map(|l| (l, SIZES.iter().map(|&s| render(l, s)).collect()))
            .collect()
        })
        .iter()
        .find(|(l, _)| *l == look)
        .map(|(_, p)| p.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(pixmap: &Pixmap, x: i32, y: i32) -> [u8; 4] {
        let at = ((y * pixmap.0 + x) * 4) as usize;
        pixmap.2[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn every_size_is_square_argb() {
        let drawn = pixmaps(Look::Connected);
        assert_eq!(drawn.len(), SIZES.len());
        for (width, height, data) in &drawn {
            assert_eq!(width, height);
            assert_eq!(data.len(), (width * height * 4) as usize);
        }
    }

    #[test]
    fn the_corners_are_transparent_and_the_shield_is_filled_in_the_state_colour() {
        let drawn = render(Look::Conflict, 32);
        assert_eq!(pixel(&drawn, 0, 0)[0], 0);
        assert_eq!(pixel(&drawn, 31, 31)[0], 0);
        // Left of the sign, inside the shield
        assert_eq!(pixel(&drawn, 9, 14), [255, 0xea, 0x58, 0x0c]);
        // On the exclamation mark
        assert_eq!(pixel(&drawn, 16, 13), [255, 255, 255, 255]);
    }

    #[test]
    fn each_state_looks_different() {
        let looks = [
            Look::Connected,
            Look::Offline,
            Look::Working,
            Look::Conflict,
            Look::Problem,
        ];
        let drawn: Vec<Pixmap> = looks.iter().map(|&l| render(l, 22)).collect();
        for (i, a) in drawn.iter().enumerate() {
            for b in drawn.iter().skip(i + 1) {
                assert_ne!(a, b);
            }
        }
    }
}
