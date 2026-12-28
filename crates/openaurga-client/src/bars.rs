//! Finds black bars around the picture.
//!
//! When the connected computer's screen mode doesn't match the signal it sends, its graphics card
//! centres the desktop and fills the rest with black. The pointer only covers the desktop, so mouse
//! positions have to be measured from the edges of the desktop instead of the whole picture.

/// Brightness values of one picture.
pub struct Luma<'a> {
    pub data: &'a [u8],
    pub stride: usize,
    pub width: usize,
    pub height: usize,
    /// Anything up to this value counts as black.
    pub black: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

/// Screen modes that Windows offers. Graphics cards either scale these up until they fill the signal
/// in one direction, or centre them at their own size.
const MODES: [(usize, usize); 40] = [
    (640, 480),
    (720, 480),
    (720, 576),
    (800, 480),
    (800, 600),
    (848, 480),
    (960, 540),
    (960, 600),
    (1024, 576),
    (1024, 600),
    (1024, 768),
    (1128, 634),
    (1152, 864),
    (1176, 664),
    (1280, 600),
    (1280, 720),
    (1280, 768),
    (1280, 800),
    (1280, 960),
    (1280, 1024),
    (1360, 768),
    (1366, 768),
    (1400, 1050),
    (1440, 900),
    (1440, 960),
    (1440, 1080),
    (1600, 900),
    (1600, 1024),
    (1600, 1200),
    (1680, 1050),
    (1760, 990),
    (1768, 992),
    (1920, 1080),
    (1920, 1200),
    (1920, 1440),
    (2048, 1536),
    (2256, 1504),
    (2560, 1080),
    (2560, 1440),
    (3440, 1440),
];

/// Pixels next to an edge that may be blurred by scaling or compression.
const BLUR: usize = 6;
/// Depth of the strip inside an edge that has to show something.
const STRIP: usize = 8;
/// How many looks in a row have to agree before bars are cut off.
const AGREE: u32 = 10;
/// Lit pixels allowed in the bars, for compression noise.
const NOISE: usize = 3;
/// How far apart two measurements of the same edge may be.
const SLACK: usize = 4;

#[derive(Default)]
pub struct BarFinder {
    current: Option<Area>,
    candidate: Option<(Area, u32)>,
    /// Areas where something small, such as the pointer, showed up in the bars. The bars were then
    /// part of a film or a dark window, not of the signal.
    refuted: Vec<Area>,
}

impl BarFinder {
    /// Looks at a picture and returns the area that holds the desktop.
    pub fn look(&mut self, l: &Luma) -> Area {
        let whole = Area { x: 0, y: 0, w: l.width, h: l.height };
        // The last row may end right after its last pixel.
        if l.stride < l.width || l.height == 0 || l.data.len() < l.stride * (l.height - 1) + l.width {
            return whole;
        }
        let extent = l.extent();
        if let Some(a) = self.current {
            let total = l.width * l.height - a.w * a.h;
            let lit = l.lit_outside(a, total / 100 + NOISE);
            if lit > NOISE {
                self.current = None;
                if lit < total / 100 {
                    self.refuted.push(a);
                }
            } else if extent.near(a) {
                self.candidate = None;
                return a;
            }
            // Otherwise the screen is dark near the edges, or the bars grew. Keep looking.
        }
        // Once the film is over, the same bars may mean a new screen mode.
        self.refuted.retain(|a| {
            let limit = (l.width * l.height - a.w * a.h) / 100;
            l.lit_outside(*a, limit) <= limit
        });
        let known = candidates(l.width, l.height)
            .into_iter()
            .filter(|a| l.reaches_edges(*a) && l.lit_outside(*a, NOISE) <= NOISE)
            .min_by_key(|a| a.distance(extent));
        let best = known
            .filter(|a| a.near(extent))
            .or_else(|| l.measured(extent))
            .or(known)
            .filter(|a| !self.refuted.iter().any(|r| r.near(*a)));
        if best.is_some() && best == self.current {
            self.candidate = None;
        }
        self.candidate = match (best.filter(|b| Some(*b) != self.current), self.candidate) {
            (Some(b), Some((c, n))) if b.near(c) => Some((c, n + 1)),
            (Some(b), _) => Some((b, 1)),
            // A dark moment says nothing either way.
            (None, Some((c, n))) if l.lit_outside(c, NOISE) <= NOISE => Some((c, n)),
            (None, _) => None,
        };
        if let Some((a, n)) = self.candidate {
            if n >= AGREE {
                self.candidate = None;
                self.current = Some(a);
            }
        }
        self.current.unwrap_or(whole)
    }
}

fn candidates(width: usize, height: usize) -> Vec<Area> {
    let scaled = MODES.iter().map(|&(a, b)| {
        if width * b > height * a { (height * a / b, height) } else { (width, width * b / a) }
    });
    scaled
        .chain(MODES)
        // A difference this small is rounding, not a bar.
        .filter(|&(w, h)| w <= width && h <= height && (width - w > width / 50 || height - h > height / 50))
        .map(|(w, h)| Area { x: ((width - w) / 2) & !1, y: ((height - h) / 2) & !1, w: w & !1, h: h & !1 })
        .collect()
}

impl Area {
    /// How far apart the edges of two areas are, added up.
    fn distance(self, b: Area) -> usize {
        self.gaps(b).iter().sum()
    }

    fn near(self, b: Area) -> bool {
        self.gaps(b).iter().all(|g| *g <= SLACK)
    }

    fn gaps(self, b: Area) -> [usize; 4] {
        [
            self.x.abs_diff(b.x),
            self.y.abs_diff(b.y),
            (self.x + self.w).abs_diff(b.x + b.w),
            (self.y + self.h).abs_diff(b.y + b.h),
        ]
    }
}

impl Luma<'_> {
    /// Counts lit pixels in a block, and stops soon after passing `limit`.
    fn lit(&self, x0: usize, x1: usize, y0: usize, y1: usize, limit: usize) -> usize {
        let mut n = 0;
        if x0 < x1 {
            for y in y0..y1 {
                let row = &self.data[y * self.stride + x0..y * self.stride + x1];
                n += row.iter().map(|v| usize::from(*v > self.black)).sum::<usize>();
                if n > limit {
                    break;
                }
            }
        }
        n
    }

    /// The smallest area that holds everything lit.
    pub fn extent(&self) -> Area {
        let lit = |row: usize| self.data[row * self.stride..][..self.width].iter().map(|v| *v > self.black);
        let (mut left, mut right, mut top, mut bottom) = (self.width, 0, self.height, 0);
        for y in 0..self.height {
            if let Some(first) = lit(y).position(|v| v) {
                left = left.min(first);
                right = right.max(lit(y).rposition(|v| v).unwrap_or(first) + 1);
                top = top.min(y);
                bottom = y + 1;
            }
        }
        Area { x: left.min(right), y: top.min(bottom), w: right.saturating_sub(left), h: bottom.saturating_sub(top) }
    }

    /// Measures the bars of a screen mode that isn't in the list. This needs clearer edges than a
    /// known mode does, and bars in one direction only, so that a window on a black desktop isn't
    /// taken for a screen.
    fn measured(&self, e: Area) -> Option<Area> {
        let (right, bottom) = (self.width - e.x - e.w, self.height - e.y - e.h);
        let bars = |a: usize, b: usize| a.min(b) > BLUR + 2 && a.abs_diff(b) <= SLACK;
        let some = |x0, x1, y0, y1| self.lit(x0, x1, y0, y1, 0) > 0;
        if e.w <= self.width / 3 || e.h <= self.height / 3 {
            None
        } else if bars(e.x, right) && e.y <= SLACK && bottom <= SLACK {
            let rows = |x0, x1| (0..self.height).filter(|y| some(x0, x1, *y, *y + 1)).count();
            (rows(e.x, e.x + STRIP).min(rows(e.x + e.w - STRIP, e.x + e.w)) > self.height / 2)
                .then_some(Area { y: 0, h: self.height, ..e })
        } else if bars(e.y, bottom) && e.x <= SLACK && right <= SLACK {
            let columns = |y0, y1| (0..self.width).filter(|x| some(*x, *x + 1, y0, y1)).count();
            (columns(e.y, e.y + STRIP).min(columns(e.y + e.h - STRIP, e.y + e.h)) > self.width / 2)
                .then_some(Area { x: 0, w: self.width, ..e })
        } else {
            None
        }
    }

    fn lit_outside(&self, a: Area, limit: usize) -> usize {
        let (left, top) = (a.x.saturating_sub(BLUR), a.y.saturating_sub(BLUR));
        let right = if a.x == 0 { self.width } else { (a.x + a.w + BLUR).min(self.width) };
        let bottom = if a.y == 0 { self.height } else { (a.y + a.h + BLUR).min(self.height) };
        [
            (0, self.width, 0, top),
            (0, self.width, bottom, self.height),
            (0, left, top, bottom),
            (right, self.width, top, bottom),
        ]
        .into_iter()
        .fold(0, |n, (x0, x1, y0, y1)| if n > limit { n } else { n + self.lit(x0, x1, y0, y1, limit) })
    }

    /// Whether something shows right inside every edge that has a bar next to it.
    fn reaches_edges(&self, a: Area) -> bool {
        let some = |x0, x1, y0, y1| self.lit(x0, x1, y0, y1, STRIP) > STRIP;
        let (right, bottom) = (a.x + a.w, a.y + a.h);
        (a.x == 0 || (some(a.x, a.x + STRIP, a.y, bottom) && some(right - STRIP, right, a.y, bottom)))
            && (a.y == 0 || (some(a.x, right, a.y, a.y + STRIP) && some(a.x, right, bottom - STRIP, bottom)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 1920;
    const H: usize = 1080;

    fn picture(a: Area, inside: u8, outside: u8) -> Vec<u8> {
        let mut d = vec![outside; W * H];
        for y in a.y..a.y + a.h {
            d[y * W + a.x..y * W + a.x + a.w].fill(inside);
        }
        d
    }

    fn look(f: &mut BarFinder, d: &[u8]) -> Area {
        f.look(&Luma { data: d, stride: W, width: W, height: H, black: 24 })
    }

    fn settle(f: &mut BarFinder, d: &[u8]) -> Area {
        (0..AGREE).map(|_| look(f, d)).last().unwrap()
    }

    const WHOLE: Area = Area { x: 0, y: 0, w: W, h: H };
    const FOUR_THREE: Area = Area { x: 240, y: 0, w: 1440, h: 1080 };

    #[test]
    fn finds_scaled_and_centred_desktops() {
        for a in [
            FOUR_THREE,
            Area { x: 96, y: 0, w: 1728, h: 1080 },
            Area { x: 320, y: 140, w: 1280, h: 800 },
            Area { x: 448, y: 156, w: 1024, h: 768 },
        ] {
            let mut f = BarFinder::default();
            assert_eq!(look(&mut f, &picture(a, 120, 16)), WHOLE);
            assert_eq!(settle(&mut f, &picture(a, 120, 16)), a);
            let l = Luma { data: &picture(a, 120, 16), stride: W, width: W, height: H, black: 24 };
            assert_eq!(l.extent(), a);
            // A dark screen doesn't change what is known.
            assert_eq!(settle(&mut f, &picture(a, 16, 16)), a);
        }
    }

    #[test]
    fn finds_bars_when_rows_are_padded() {
        // As FFmpeg hands over 1600 pixels: rows take more room, but the last ends after its last pixel.
        let (w, h, stride) = (1600, 1200, 1664);
        let mut d = vec![16; stride * (h - 1) + w];
        for y in 150..1050 {
            d[y * stride..][..w].fill(120);
        }
        let l = Luma { data: &d, stride, width: w, height: h, black: 24 };
        let mut f = BarFinder::default();
        let a = (0..AGREE).map(|_| f.look(&l)).last().unwrap();
        assert_eq!(a, Area { x: 0, y: 150, w: 1600, h: 900 });
    }

    #[test]
    fn leaves_full_and_dark_pictures_alone() {
        for d in [picture(WHOLE, 120, 16), picture(WHOLE, 16, 16), picture(Area { x: 700, y: 300, w: 400, h: 300 }, 200, 16)] {
            assert_eq!(settle(&mut BarFinder::default(), &d), WHOLE);
        }
    }

    #[test]
    fn a_pointer_in_the_bars_shows_they_are_not_real() {
        let mut f = BarFinder::default();
        let film = picture(FOUR_THREE, 120, 16);
        assert_eq!(settle(&mut f, &film), FOUR_THREE);
        let mut pointer = film.clone();
        for y in 500..518 {
            pointer[y * W + 50..y * W + 60].fill(235);
        }
        assert_eq!(look(&mut f, &pointer), WHOLE);
        assert_eq!(settle(&mut f, &film), WHOLE);
        assert_eq!(settle(&mut f, &film), WHOLE);
        look(&mut f, &picture(WHOLE, 120, 16));
        assert_eq!(settle(&mut f, &film), FOUR_THREE);
    }

    #[test]
    fn follows_changes_of_screen_mode() {
        let mut f = BarFinder::default();
        assert_eq!(settle(&mut f, &picture(FOUR_THREE, 120, 16)), FOUR_THREE);
        assert_eq!(look(&mut f, &picture(WHOLE, 120, 16)), WHOLE);
        assert_eq!(settle(&mut f, &picture(FOUR_THREE, 120, 16)), FOUR_THREE);
    }

    #[test]
    fn notices_when_the_bars_grow() {
        let wide = Area { x: 96, y: 0, w: 1728, h: 1080 };
        let mut f = BarFinder::default();
        assert_eq!(settle(&mut f, &picture(wide, 120, 16)), wide);
        assert_eq!(settle(&mut f, &picture(FOUR_THREE, 120, 16)), FOUR_THREE);
        assert_eq!(look(&mut f, &picture(wide, 120, 16)), WHOLE);
        assert_eq!(settle(&mut f, &picture(wide, 120, 16)), wide);
    }

    /// Where a graphics card puts a desktop, worked out separately from `candidates`.
    fn placed(w: usize, h: usize, scale: bool) -> Area {
        let k = if scale { (W as f64 / w as f64).min(H as f64 / h as f64) } else { 1.0 };
        let (w, h) = ((w as f64 * k) as usize, (h as f64 * k) as usize);
        Area { x: (W - w) / 2, y: (H - h) / 2, w, h }
    }

    /// A dark desktop with little to go by: a few icons, a taskbar and a short bright line at each side.
    fn dark_desktop(a: Area) -> Vec<u8> {
        let mut d = picture(WHOLE, 16, 16);
        let mut fill = |x: usize, y: usize, w: usize, h: usize| {
            for row in y..y + h {
                d[row * W + x..row * W + x + w].fill(150);
            }
        };
        fill(a.x, a.y + a.h - 40, a.w, 40);
        fill(a.x, a.y, a.w, 2);
        fill(a.x + 20, a.y + 30, 60, 60);
        d
    }

    #[test]
    fn finds_every_screen_mode() {
        // The last ones aren't in the list and have to be measured.
        let unknown = [(1234, 1000), (1700, 700), (1100, 1000), (1500, 900)];
        for (w, h) in MODES.into_iter().chain(unknown) {
            for scale in [true, false] {
                if !scale && (w > W || h > H || unknown.contains(&(w, h))) {
                    continue;
                }
                let a = placed(w, h, scale);
                let known = !unknown.contains(&(w, h));
                for d in [Some(picture(a, 120, 16)), known.then(|| dark_desktop(a))].into_iter().flatten() {
                    let found = settle(&mut BarFinder::default(), &d);
                    // Bars of a few pixels can't be told from blur and hardly move the pointer.
                    let slim = a.x <= BLUR + 2 && a.y <= BLUR + 2 && found == WHOLE;
                    assert!(slim || found.near(a), "{w}x{h} scaled {scale}: {found:?} instead of {a:?}");
                }
            }
        }
    }

    #[test]
    fn follows_every_change_between_modes() {
        let areas: Vec<Area> = MODES.iter().map(|&(w, h)| placed(w, h, true)).filter(|a| a.x > 8 || a.y > 8).collect();
        let mut f = BarFinder::default();
        for step in [1, 3, 7] {
            for i in 0..areas.len() {
                let a = areas[i * step % areas.len()];
                let d = picture(a, 120, 16);
                look(&mut f, &d);
                let found = settle(&mut f, &d);
                assert!(found.near(a), "{found:?} instead of {a:?}");
            }
        }
    }

    #[test]
    fn a_window_on_a_black_desktop_is_not_a_screen() {
        for a in [Area { x: 360, y: 240, w: 1200, h: 600 }, Area { x: 300, y: 0, w: 1200, h: 1080 }] {
            assert_eq!(settle(&mut BarFinder::default(), &picture(a, 200, 16)), WHOLE);
        }
    }

    #[test]
    fn bars_above_and_below() {
        let (w, h) = (1280, 1024);
        let mut d = vec![16; w * h];
        d[112 * w..912 * w].fill(90);
        let mut f = BarFinder::default();
        let l = Luma { data: &d, stride: w, width: w, height: h, black: 24 };
        let a = (0..AGREE).map(|_| f.look(&l)).last().unwrap();
        assert_eq!(a, Area { x: 0, y: 112, w: 1280, h: 800 });
    }
}
