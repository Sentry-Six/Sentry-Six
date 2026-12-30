//! Ready-made arrangements of an export's cameras, picked in the Export
//! dialog instead of moving each camera by hand: the grid, one camera
//! large with the others small, the others set into the large one, and a
//! tall one for phones. Each gives the cameras their places in cells (see
//! job::Tile); export::layout turns those into pixels, and a camera moved
//! in the editor still goes where it was put.

use super::job::{grid, Tile};
use crate::library::Camera;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Arrangement {
    /// Every camera the same size, in playback's rows.
    #[default]
    Grid,
    /// The main camera large, the others small beside and under it.
    Focus,
    /// The main camera fills the picture, the others are set into its top.
    Inset,
    /// Tall, as the car is laid out: front, pillars, repeaters, back.
    Vertical,
}

impl Arrangement {
    pub const ALL: [Arrangement; 4] = [Arrangement::Grid, Arrangement::Focus, Arrangement::Inset, Arrangement::Vertical];

    /// The name in the settings (`exportLayout`) and in the checks.
    pub fn key(self) -> &'static str {
        match self {
            Arrangement::Grid => "grid",
            Arrangement::Focus => "front-focus",
            Arrangement::Inset => "picture-in-picture",
            Arrangement::Vertical => "vertical",
        }
    }

    pub fn from_key(key: &str) -> Option<Arrangement> {
        Arrangement::ALL.into_iter().find(|a| a.key() == key)
    }

    pub fn label(self) -> &'static str {
        crate::i18n::t(match self {
            Arrangement::Grid => "ui.export.layoutGrid",
            Arrangement::Focus => "ui.export.layoutFrontFocus",
            Arrangement::Inset => "ui.export.layoutPictureInPicture",
            Arrangement::Vertical => "ui.export.layoutVertical",
        })
    }

    /// The cameras `chosen` in their places, in drawing order. `slots` is
    /// playback's grid (its top row, then its bottom row), which the
    /// cameras follow where the arrangement has no order of its own.
    /// `readout` is how much of the main camera's left the Self-Driving
    /// view's readout takes (a share of its width, 0 without; see
    /// SelfDriving::readout_width): cameras set into the main one start
    /// beside it.
    pub fn tiles(self, slots: &[Camera; 6], chosen: &[Camera], readout: f32) -> Vec<Tile> {
        let ordered: Vec<Camera> = slots.iter().copied().filter(|c| chosen.contains(c)).collect();
        // One camera is itself, whatever the arrangement.
        if ordered.len() < 2 {
            return grid(&ordered);
        }
        match self {
            Arrangement::Grid => rows(slots, &ordered),
            Arrangement::Focus => focus(&ordered),
            Arrangement::Inset => inset(&ordered, readout),
            Arrangement::Vertical => vertical(&ordered),
        }
    }
}

/// The camera the others are arranged around: the front, else the back,
/// else the first.
pub fn main_camera(cameras: &[Camera]) -> Option<Camera> {
    [Camera::Front, Camera::Back].into_iter().find(|c| cameras.contains(c)).or(cameras.first().copied())
}

/// A camera moved from its place in an arrangement: its top left corner
/// and its width, as shares of the grid (job::Tile::free).
pub type Moved = (Camera, (f32, f32, f32));

/// The user's own arrangement: a ready-made one with the cameras they
/// moved or resized in the preview, the last moved last.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Custom {
    pub base: Arrangement,
    pub moved: Vec<Moved>,
}

/// An arrangement's tiles with `moved` cameras where they were put, in
/// the order they're drawn: those in their places, then the moved ones,
/// the last moved last (over the others).
pub fn placed(base: Arrangement, moved: &[Moved], slots: &[Camera; 6], chosen: &[Camera], readout: f32) -> Vec<Tile> {
    let mut tiles = base.tiles(slots, chosen, readout);
    // The camera the others are set into stays under them, moved or not.
    let under = (base == Arrangement::Inset).then(|| main_camera(chosen)).flatten();
    for t in &mut tiles {
        t.free = moved.iter().find(|(c, _)| *c == t.camera).map(|(_, f)| *f);
    }
    tiles.sort_by_key(|t| moved.iter().position(|(c, _)| *c == t.camera).filter(|_| Some(t.camera) != under).map_or(0, |i| i + 1));
    tiles
}

/// The plain grid (job::grid), but four cameras that are one in a row of
/// playback's grid and three in the other keep those rows, the one in the
/// middle: footage without pillar cameras (HW3) has the front over the
/// repeaters and the back, as six cameras have.
fn rows(slots: &[Camera; 6], ordered: &[Camera]) -> Vec<Tile> {
    let top = slots[..3].iter().filter(|c| ordered.contains(c)).count();
    if ordered.len() != 4 || (top != 1 && top != 3) {
        return grid(ordered);
    }
    let alone = if top == 1 { 0 } else { 3 };
    ordered
        .iter()
        .enumerate()
        .map(|(i, &camera)| match (i == alone, top == 1) {
            (true, true) => Tile::at(camera, 1.0, 0.0, 1.0),
            (true, false) => Tile::at(camera, 1.0, 1.0, 1.0),
            (false, true) => Tile::at(camera, (i - 1) as f32, 1.0, 1.0),
            (false, false) => Tile::at(camera, i as f32, 0.0, 1.0),
        })
        .collect()
}

/// The main camera large, the others small: down its right side, and with
/// four or five of them along the bottom too (a block three cells wide).
fn focus(ordered: &[Camera]) -> Vec<Tile> {
    let Some(main) = main_camera(ordered) else { return Vec::new() };
    let others: Vec<Camera> = ordered.iter().copied().filter(|c| *c != main).collect();
    if others.is_empty() {
        return grid(&[main]);
    }
    let at = |i: usize, col: f32, row: f32, span: f32| Tile::at(others[i], col, row, span);
    let mut tiles = match others.len() {
        // Beside its middle.
        1 => vec![Tile::at(main, 0.0, 0.0, 2.0), at(0, 2.0, 0.5, 1.0)],
        2 => vec![Tile::at(main, 0.0, 0.0, 2.0), at(0, 2.0, 0.0, 1.0), at(1, 2.0, 1.0, 1.0)],
        // Three down the side: a quarter of the width, so the whole is
        // as wide as the grid's three cells (16:9 from 4:3 cameras).
        3 => vec![Tile::at(main, 0.0, 0.0, 2.25), at(0, 2.25, 0.0, 0.75), at(1, 2.25, 0.75, 0.75), at(2, 2.25, 1.5, 0.75)],
        // Two along the bottom, half the width each.
        4 => vec![Tile::at(main, 0.0, 0.0, 2.0), at(0, 2.0, 0.0, 1.0), at(1, 2.0, 1.0, 1.0), at(2, 0.0, 2.0, 1.5), at(3, 1.5, 2.0, 1.5)],
        _ => vec![Tile::at(main, 0.0, 0.0, 2.0), at(0, 2.0, 0.0, 1.0), at(1, 2.0, 1.0, 1.0)],
    };
    if others.len() > 4 {
        tiles.extend((2..others.len()).map(|i| at(i, (i - 2) as f32, 2.0, 1.0)));
    }
    tiles
}

/// Where a camera looks, left to right: the order of the cameras set into
/// the main one.
fn side(camera: Camera) -> i32 {
    match camera {
        Camera::LeftPillar => -2,
        Camera::LeftRepeater => -1,
        Camera::Front | Camera::Back => 0,
        Camera::RightRepeater => 1,
        Camera::RightPillar => 2,
    }
}

/// The main camera, two cells wide (the front camera's own size in HW4
/// footage), and the others in a row across its top, over the sky: in
/// its middle, or as far left as the readout (`readout` of its width, at
/// its left) lets them.
fn inset(ordered: &[Camera], readout: f32) -> Vec<Tile> {
    // In cells: 2% of the picture's width at its sides, 1.5% between the
    // cameras, each at most 22% wide.
    const WIDTH: f32 = 2.0;
    const MARGIN: f32 = 0.04;
    const GAP: f32 = 0.03;
    const MOST: f32 = 0.44;
    let Some(main) = main_camera(ordered) else { return Vec::new() };
    let mut others: Vec<Camera> = ordered.iter().copied().filter(|c| *c != main).collect();
    others.sort_by_key(|c| side(*c));
    let n = others.len() as f32;
    // The readout is the front camera's; at most half the width.
    let readout = if main == Camera::Front { readout.clamp(0.0, 0.5) } else { 0.0 };
    let first = MARGIN.max(readout * WIDTH + GAP);
    let span = MOST.min((WIDTH - MARGIN - first - (n - 1.0) * GAP) / n);
    let left = first.max((WIDTH - n * span - (n - 1.0) * GAP) / 2.0);
    let mut tiles = vec![Tile::at(main, 0.0, 0.0, WIDTH)];
    tiles.extend(others.iter().enumerate().map(|(i, &c)| Tile::at(c, left + i as f32 * (span + GAP), MARGIN, span)));
    tiles
}

/// The front, the pillars side by side, the repeaters side by side, the
/// back: two cells wide, one of a pair alone as wide as the front. With
/// no pair at all it's one cell wide.
fn vertical(ordered: &[Camera]) -> Vec<Tile> {
    let has = |c: Camera| ordered.contains(&c);
    // Top to bottom: a camera across the width, or a pair.
    let mut bands: Vec<(Camera, Option<Camera>)> = Vec::new();
    bands.extend(has(Camera::Front).then_some((Camera::Front, None)));
    for (l, r) in [(Camera::LeftPillar, Camera::RightPillar), (Camera::LeftRepeater, Camera::RightRepeater)] {
        match (has(l), has(r)) {
            (true, true) => bands.push((l, Some(r))),
            (true, false) => bands.push((l, None)),
            (false, true) => bands.push((r, None)),
            (false, false) => {}
        }
    }
    bands.extend(has(Camera::Back).then_some((Camera::Back, None)));
    let wide = if bands.iter().any(|(_, pair)| pair.is_some()) { 2.0 } else { 1.0 };
    let mut tiles = Vec::new();
    let mut row = 0.0;
    for (camera, pair) in bands {
        match pair {
            Some(right) => {
                tiles.extend([Tile::at(camera, 0.0, row, 1.0), Tile::at(right, 1.0, row, 1.0)]);
                row += 1.0;
            }
            None => {
                tiles.push(Tile::at(camera, 0.0, row, wide));
                row += wide;
            }
        }
    }
    tiles
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::job::extent;
    use crate::export::layout::{layout, Overlays, Rect};
    use crate::library::GRID;
    use Camera::*;

    const HW3: [Camera; 4] = [Front, LeftRepeater, Back, RightRepeater];

    fn place(tiles: &[Tile], c: Camera) -> (f32, f32, f32) {
        let t = tiles.iter().find(|t| t.camera == c).unwrap();
        (t.col, t.row, t.span)
    }

    /// Every subset of the cameras, in every arrangement: each camera
    /// once, inside the arrangement's box, none on another (but those set
    /// into the main one, which are inside it).
    #[test]
    fn any_cameras_fit_every_arrangement() {
        for a in Arrangement::ALL {
            for bits in 0u32..64 {
                let chosen: Vec<Camera> = GRID.iter().copied().enumerate().filter(|(i, _)| bits & (1 << i) != 0).map(|(_, c)| c).collect();
                for readout in [0.0, 0.146, 2.0] {
                    let tiles = a.tiles(&GRID, &chosen, readout);
                    assert_eq!(tiles.len(), chosen.len(), "{a:?} {chosen:?}");
                    assert!(chosen.iter().all(|c| tiles.iter().filter(|t| t.camera == *c).count() == 1), "{a:?} {chosen:?}");
                    let (cols, rows) = extent(&tiles);
                    let rect = |t: &Tile| Rect::new(t.col, t.row, t.span, t.span);
                    for (i, t) in tiles.iter().enumerate() {
                        let r = rect(t);
                        assert!(t.span > 0.05 && r.x >= 0.0 && r.y >= 0.0 && r.right() <= cols + 1e-4 && r.bottom() <= rows + 1e-4, "{a:?} {chosen:?}: {t:?}");
                        for u in &tiles[i + 1..] {
                            let o = rect(u);
                            let apart = o.x >= r.right() - 1e-4 || r.x >= o.right() - 1e-4 || o.y >= r.bottom() - 1e-4 || r.y >= o.bottom() - 1e-4;
                            let set_in = a == Arrangement::Inset && i == 0 && o.right() <= r.right() && o.bottom() <= r.bottom();
                            assert!(apart || set_in, "{a:?} {chosen:?}: {t:?} on {u:?}");
                        }
                    }
                    // One camera is one cell, whatever the arrangement.
                    if chosen.len() == 1 {
                        assert_eq!((cols, rows), (1.0, 1.0));
                    }
                }
            }
        }
    }

    /// Six cameras stay the 3x2 grid; HW3's four take the same rows, the
    /// front in the middle of the top one. Other fours stay 2x2.
    #[test]
    fn the_grid_keeps_playbacks_rows() {
        let six = Arrangement::Grid.tiles(&GRID, &GRID, 0.0);
        assert_eq!(six, grid(&GRID));
        let four = Arrangement::Grid.tiles(&GRID, &HW3, 0.0);
        assert_eq!(extent(&four), (3.0, 2.0));
        assert_eq!([place(&four, Front), place(&four, LeftRepeater), place(&four, Back), place(&four, RightRepeater)], [(1.0, 0.0, 1.0), (0.0, 1.0, 1.0), (1.0, 1.0, 1.0), (2.0, 1.0, 1.0)]);
        // The other way up: three on top, one under their middle.
        let four = Arrangement::Grid.tiles(&GRID, &[LeftPillar, Front, RightPillar, Back], 0.0);
        assert_eq!([place(&four, LeftPillar), place(&four, Front), place(&four, RightPillar), place(&four, Back)], [(0.0, 0.0, 1.0), (1.0, 0.0, 1.0), (2.0, 0.0, 1.0), (1.0, 1.0, 1.0)]);
        // Two and two: the 2x2 grid, as before.
        let square = [LeftPillar, Front, LeftRepeater, Back];
        assert_eq!(Arrangement::Grid.tiles(&GRID, &square, 0.0), grid(&square));
        // Whatever order they were ticked in, playback's order.
        assert_eq!(Arrangement::Grid.tiles(&GRID, &[Back, Front], 0.0), grid(&[Front, Back]));
    }

    #[test]
    fn front_focus_fills_its_block() {
        // Six: the front 2x2, the pillars beside it, the rest under it.
        let six = Arrangement::Focus.tiles(&GRID, &GRID, 0.0);
        assert_eq!(extent(&six), (3.0, 3.0));
        assert_eq!(six[0], Tile::at(Front, 0.0, 0.0, 2.0));
        assert_eq!([place(&six, LeftPillar), place(&six, RightPillar)], [(2.0, 0.0, 1.0), (2.0, 1.0, 1.0)]);
        assert_eq!([place(&six, LeftRepeater), place(&six, Back), place(&six, RightRepeater)], [(0.0, 2.0, 1.0), (1.0, 2.0, 1.0), (2.0, 2.0, 1.0)]);
        // HW3: three down the side; 4:3 cameras make it 16:9, as wide as
        // the grid (3840 x 2160 from 1280 x 960 cells).
        let four = Arrangement::Focus.tiles(&GRID, &HW3, 0.0);
        assert_eq!(extent(&four), (3.0, 2.25));
        let l = layout(&four, (1280, 960), Overlays::default());
        assert_eq!(l.size(), (3840, 2160));
        assert_eq!((l.camera(Front), l.camera(Back)), (Some(Rect::new(0.0, 0.0, 2880.0, 2160.0)), Some(Rect::new(2880.0, 720.0, 960.0, 720.0))));
        // Without the front the back is the large one; without both, the
        // first in playback's order.
        assert_eq!(Arrangement::Focus.tiles(&GRID, &[LeftRepeater, Back, RightRepeater], 0.0)[0], Tile::at(Back, 0.0, 0.0, 2.0));
        assert_eq!(Arrangement::Focus.tiles(&GRID, &[RightRepeater, LeftPillar], 0.0)[0].camera, LeftPillar);
        // Five: two along the bottom, across the whole width.
        let five = Arrangement::Focus.tiles(&GRID, &[Front, Back, LeftRepeater, RightRepeater, LeftPillar], 0.0);
        assert_eq!(extent(&five), (3.0, 3.5));
        // Two: the other beside the front's middle.
        assert_eq!(place(&Arrangement::Focus.tiles(&GRID, &[Front, Back], 0.0), Back), (2.0, 0.5, 1.0));
    }

    #[test]
    fn picture_in_picture_sets_the_others_into_the_front() {
        let six = Arrangement::Inset.tiles(&GRID, &GRID, 0.0);
        // The front is the whole picture, drawn first.
        assert_eq!((six[0], extent(&six)), (Tile::at(Front, 0.0, 0.0, 2.0), (2.0, 2.0)));
        // The others left to right as they look, the back in the middle.
        assert_eq!(six[1..].iter().map(|t| t.camera).collect::<Vec<_>>(), [LeftPillar, LeftRepeater, Back, RightRepeater, RightPillar]);
        // In whole pixels: side by side with gaps, the same margin at
        // both ends, near the top.
        let l = layout(&six, (1448, 938), Overlays::default());
        assert_eq!(l.size(), (2896, 1876));
        let r: Vec<Rect> = six[1..].iter().map(|t| l.camera(t.camera).unwrap()).collect();
        assert!(r.windows(2).all(|w| w[1].x - w[0].right() >= 40.0), "{r:?}");
        assert!((r[0].x - (2896.0 - r[4].right())).abs() <= 1.0 && r[0].x >= 55.0 && r[0].y == 38.0, "{r:?}");
        // HW3's three: no wider than 22% of the picture, in its middle.
        let four = Arrangement::Inset.tiles(&GRID, &HW3, 0.0);
        let l = layout(&four, (1280, 960), Overlays::default());
        let back = l.camera(Back).unwrap();
        assert_eq!((back.w, back.x + back.w / 2.0), (564.0, 1280.0));
        // Beside the Self-Driving view's readout when it's on (a fifth
        // of the front camera's width here): still along the top, and
        // inside the picture. Six cameras are made a little smaller.
        for cameras in [&HW3[..], &GRID[..]] {
            let beside = Arrangement::Inset.tiles(&GRID, cameras, 0.2);
            let l = layout(&beside, (1280, 960), Overlays::default());
            let r: Vec<Rect> = beside[1..].iter().map(|t| l.camera(t.camera).unwrap()).collect();
            assert!(r[0].x >= 2560.0 * 0.2 && r.iter().all(|r| r.y == 38.0 && r.w >= 300.0) && r.last().unwrap().right() <= 2560.0 - 50.0, "{r:?}");
        }
        // The readout is on the front camera: with the back the main one
        // the others stay in the middle.
        let sides = [LeftRepeater, Back, RightRepeater];
        assert_eq!(Arrangement::Inset.tiles(&GRID, &sides, 0.4), Arrangement::Inset.tiles(&GRID, &sides, 0.0));
    }

    #[test]
    fn vertical_is_laid_out_as_the_car() {
        let six = Arrangement::Vertical.tiles(&GRID, &GRID, 0.0);
        assert_eq!(extent(&six), (2.0, 6.0));
        assert_eq!([place(&six, Front), place(&six, LeftPillar), place(&six, RightPillar), place(&six, LeftRepeater), place(&six, RightRepeater), place(&six, Back)], [
            (0.0, 0.0, 2.0),
            (0.0, 2.0, 1.0),
            (1.0, 2.0, 1.0),
            (0.0, 3.0, 1.0),
            (1.0, 3.0, 1.0),
            (0.0, 4.0, 2.0)
        ]);
        // HW3: close to 9:16 (2560 x 4800 from 1280 x 960 cells).
        let four = Arrangement::Vertical.tiles(&GRID, &HW3, 0.0);
        assert_eq!(layout(&four, (1280, 960), Overlays::default()).size(), (2560, 4800));
        // One of a pair alone is as wide as the front; with no pair at
        // all, a column one cell wide.
        assert_eq!(place(&Arrangement::Vertical.tiles(&GRID, &[Front, LeftRepeater, LeftPillar, RightPillar], 0.0), LeftRepeater), (0.0, 3.0, 2.0));
        assert_eq!(place(&Arrangement::Vertical.tiles(&GRID, &[Front, Back], 0.0), Back), (0.0, 1.0, 1.0));
    }

    #[test]
    fn moved_cameras_are_drawn_over_the_others() {
        let moved = [(Back, (0.1, 0.1, 0.3)), (Front, (0.0, 0.0, 0.9)), (LeftPillar, (0.5, 0.5, 0.2))];
        let hw3 = [Front, LeftRepeater, Back, RightRepeater];
        // Those in their places first, then the moved in the order they
        // were moved; one that isn't chosen is left out.
        let tiles = placed(Arrangement::Grid, &moved, &GRID, &hw3, 0.0);
        assert_eq!(tiles.iter().map(|t| t.camera).collect::<Vec<_>>(), [LeftRepeater, RightRepeater, Back, Front]);
        assert_eq!(tiles.iter().map(|t| t.free).collect::<Vec<_>>(), [None, None, Some((0.1, 0.1, 0.3)), Some((0.0, 0.0, 0.9))]);
        // Set into the front camera, they stay over it though it was moved.
        let tiles = placed(Arrangement::Inset, &moved, &GRID, &hw3, 0.0);
        assert_eq!((tiles[0].camera, tiles[0].free, tiles.last().map(|t| t.camera)), (Front, Some((0.0, 0.0, 0.9)), Some(Back)));
        assert_eq!(placed(Arrangement::Focus, &[], &GRID, &hw3, 0.0), Arrangement::Focus.tiles(&GRID, &hw3, 0.0));
    }

    #[test]
    fn keys_round_trip() {
        for a in Arrangement::ALL {
            assert_eq!(Arrangement::from_key(a.key()), Some(a));
        }
        assert_eq!((Arrangement::from_key("nope"), Arrangement::default()), (None, Arrangement::Grid));
    }
}
