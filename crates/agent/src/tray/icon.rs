//! The tray icon, drawn in code: a rounded square filled in the colour of the state, with a white
//! gamepad in it. The gamepad says which program it is: Stellwerk carries the same square in the
//! same colours, but with a folder. Carried as pixmaps in the protocol, so the icon comes with the
//! binary and an update that replaces only the binary keeps it right.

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

/// A rectangle from `(left, top)` to `(right, bottom)` with the corner radius `radius`.
struct Rounded {
    from: Point,
    to: Point,
    radius: f32,
}

impl Rounded {
    fn contains(&self, (x, y): Point) -> bool {
        let nearest = |v: f32, lo: f32, hi: f32| v.clamp(lo + self.radius, hi - self.radius);
        let (dx, dy) = (
            x - nearest(x, self.from.0, self.to.0),
            y - nearest(y, self.from.1, self.to.1),
        );
        (self.from.0..=self.to.0).contains(&x)
            && (self.from.1..=self.to.1).contains(&y)
            && dx * dx + dy * dy <= self.radius * self.radius
    }
}

/// The square, 1.5 in from the edge of the 32×32 box like Stellwerk's, so both icons are the same
/// size in the panel.
const BADGE: Rounded = Rounded {
    from: (1.5, 1.5),
    to: (30.5, 30.5),
    radius: 7.0,
};

fn in_circle((x, y): Point, (cx, cy): Point, radius: f32) -> bool {
    (x - cx).powi(2) + (y - cy).powi(2) <= radius * radius
}

/// Whether `point` lies in the triangle `a`, `b`, `c` (either winding).
fn in_triangle(point: Point, a: Point, b: Point, c: Point) -> bool {
    let side = |(x1, y1): Point, (x2, y2): Point| (x2 - x1) * (point.1 - y1) - (y2 - y1) * (point.0 - x1);
    let (ab, bc, ca) = (side(a, b), side(b, c), side(c, a));
    (ab >= 0.0 && bc >= 0.0 && ca >= 0.0) || (ab <= 0.0 && bc <= 0.0 && ca <= 0.0)
}

fn distance_to_segment((px, py): Point, (ax, ay): Point, (bx, by): Point) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let length = dx * dx + dy * dy;
    let t = if length == 0.0 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / length).clamp(0.0, 1.0)
    };
    ((px - ax - t * dx).powi(2) + (py - ay - t * dy).powi(2)).sqrt()
}

/// The gamepad's body: `M10.5 10.5h11a5.5 5.5 0 0 1 5.5 5.5v3.6a3.4 3.4 0 0 1-6 2.2l-1.6-1.8h-6.8
/// l-1.6 1.8a3.4 3.4 0 0 1-6-2.2V16a5.5 5.5 0 0 1 5.5-5.5z`, as a top with round corners (cut
/// off at the bottom edge, y = 20), a straight lower half, the two grips and the slants from each
/// grip to the bottom edge.
fn in_gamepad(point: Point) -> bool {
    const TOP: Rounded = Rounded {
        from: (5.0, 10.5),
        to: (27.0, 21.5),
        radius: 5.5,
    };
    const LOWER: Rounded = Rounded {
        from: (5.0, 16.0),
        to: (27.0, 20.0),
        radius: 0.0,
    };
    (TOP.contains(point) && point.1 <= 20.0)
        || LOWER.contains(point)
        || in_circle(point, (8.4, 19.6), 3.4)
        || in_circle(point, (23.6, 19.6), 3.4)
        || in_triangle(point, (12.6, 20.0), (11.0, 20.0), (11.0, 21.8))
        || in_triangle(point, (19.4, 20.0), (21.0, 20.0), (21.0, 21.8))
}

/// The d-pad and the two buttons, cut out of the gamepad in the colour of the state.
fn in_controls(point: Point) -> bool {
    const ARM: f32 = 1.9 / 2.0;
    distance_to_segment(point, (11.0, 13.6), (11.0, 18.2)) <= ARM
        || distance_to_segment(point, (8.7, 15.9), (13.3, 15.9)) <= ARM
        || in_circle(point, (21.2, 14.6), 1.35)
        || in_circle(point, (23.4, 17.2), 1.35)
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

/// One pixel: how many of its samples fall in the square and how many of those on the gamepad.
fn coverage((px, py): (u32, u32), scale: f32) -> (u32, u32) {
    let offset = |pixel: u32, sample: u32| (pixel as f32 + (sample as f32 + 0.5) / SAMPLES as f32) * scale;
    (0..SAMPLES * SAMPLES)
        .map(|i| (offset(px, i % SAMPLES), offset(py, i / SAMPLES)))
        .filter(|&point| BADGE.contains(point))
        .fold((0, 0), |(fill, white), point| {
            let on_gamepad = in_gamepad(point) && !in_controls(point);
            (fill + 1, white + u32::from(on_gamepad))
        })
}

/// Draws one state at one size.
pub fn render(look: Look, size: u32) -> Pixmap {
    let [r, g, b] = colour(look);
    let scale = 32.0 / size as f32;
    let data = (0..size * size)
        .flat_map(|i| {
            let (fill, white) = coverage((i % size, i / size), scale);
            // Straight (not premultiplied) alpha; the gamepad blends from the fill to white.
            let mix = |c: u8| ((c as u32 * (fill - white) + 255 * white) / fill.max(1)) as u8;
            let alpha = (fill * 255 / (SAMPLES * SAMPLES)) as u8;
            [alpha, mix(r), mix(g), mix(b)]
        })
        .collect();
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
    fn a_square_in_the_state_colour_with_room_to_the_edge() {
        let drawn = render(Look::Conflict, 32);
        // The corners are round, and the edge of the box stays free.
        assert_eq!(pixel(&drawn, 0, 0)[0], 0);
        assert_eq!(pixel(&drawn, 31, 31)[0], 0);
        assert_eq!(pixel(&drawn, 0, 16)[0], 0);
        // Right next to it, left of the gamepad, the square is filled.
        assert_eq!(pixel(&drawn, 3, 16), [255, 0xea, 0x58, 0x0c]);
    }

    #[test]
    fn every_state_shows_the_gamepad_with_its_controls_cut_out() {
        for look in [
            Look::Connected,
            Look::Offline,
            Look::Working,
            Look::Conflict,
            Look::Problem,
        ] {
            let drawn = render(look, 32);
            let [r, g, b] = colour(look);
            // On the body between the d-pad and the buttons, and on a grip.
            assert_eq!(pixel(&drawn, 16, 15), [255, 255, 255, 255], "{look:?}");
            assert_eq!(pixel(&drawn, 7, 21), [255, 255, 255, 255], "{look:?}");
            // The centre of the d-pad and of a button are cut out; above the gamepad is the fill.
            assert_eq!(pixel(&drawn, 10, 15), [255, r, g, b], "{look:?}");
            assert_eq!(pixel(&drawn, 20, 14), [255, r, g, b], "{look:?}");
            assert_eq!(pixel(&drawn, 16, 7), [255, r, g, b], "{look:?}");
        }
    }

    #[test]
    fn the_body_follows_the_path_where_grip_meets_body() {
        // On the slant (21|21.8)→(19.4|20) x is about 19.67 at y = 20.3, so (20|20.3) lies inside
        // the path, between the slant and the grip, but outside the grip's circle.
        assert!(in_gamepad((20.0, 20.3)));
        assert!(in_gamepad((12.0, 20.3)));
        // Below the slant, between the grips, is the fill.
        assert!(!in_gamepad((16.0, 20.5)));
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
