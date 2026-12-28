//! Where the picture goes in the window.

/// Picture shapes the user can choose, for when the connected computer stretches its picture.
/// In the order of [`crate::SHAPES`], where the first one keeps the shape as it is sent.
const SHAPES: [Option<(u32, u32)>; crate::SHAPES.len()] =
    [None, Some((16, 10)), Some((16, 9)), Some((4, 3)), Some((21, 9))];

pub fn shape(choice: usize, sent: (u32, u32)) -> (u32, u32) {
    SHAPES.get(choice).copied().flatten().unwrap_or(sent)
}

/// The largest area of `outer` with the shape of `inner`, centred.
pub fn fit(inner: (u32, u32), outer: (u32, u32)) -> (f32, f32, f32, f32) {
    let (iw, ih) = (inner.0.max(1) as f32, inner.1.max(1) as f32);
    let (ow, oh) = (outer.0 as f32, outer.1 as f32);
    let scale = (ow / iw).min(oh / ih);
    let (w, h) = ((iw * scale).round(), (ih * scale).round());
    (((ow - w) / 2.0).floor(), ((oh - h) / 2.0).floor(), w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_keeps_its_shape() {
        assert_eq!(fit((1920, 1080), (1920, 1200)), (0.0, 60.0, 1920.0, 1080.0));
        assert_eq!(fit(shape(1, (1280, 1024)), (1280, 800)), (0.0, 0.0, 1280.0, 800.0));
        assert_eq!(fit((1920, 1080), (1280, 500)), (195.0, 0.0, 889.0, 500.0));
    }
}
