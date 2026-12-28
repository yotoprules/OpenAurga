//! Marks an H.264 stream as having no reordered frames.
//!
//! The device's stream doesn't say whether frames can arrive out of display order. Decoders then
//! have to hold several back to be safe, which adds about 100 ms. The device encodes live and sends
//! frames in display order, so this adds the missing statement to the sequence parameter set.

const SPS: u8 = 7;
/// Parameter sets come first in a frame, so there is no need to look further than this.
const SEARCH: usize = 512;

/// Returns a changed copy of Annex B data, or `None` if there was nothing to change.
pub fn without_reordering(data: &[u8]) -> Option<Vec<u8>> {
    let mut at = 0;
    let head = data.len().min(SEARCH);
    while let Some(i) = data[at..head].windows(3).position(|w| w == [0, 0, 1]) {
        let start = at + i + 3;
        if *data.get(start)? & 0x1f == SPS {
            // A unit ends at the next start code. Zeros before that belong to the start code.
            let end = data[start..].windows(3).position(|w| w[0] == 0 && w[1] == 0 && w[2] <= 1);
            let end = end.map_or(data.len(), |e| start + e);
            let new = rewrite(&data[start..end])?;
            return Some([&data[..start], &new, &data[end..]].concat());
        }
        at = start;
    }
    None
}

fn rewrite(unit: &[u8]) -> Option<Vec<u8>> {
    let raw = unescape(unit);
    let mut c = Copier { from: &raw, at: 0, out: Vec::new(), used: 0 };
    let frames = copy_until_vui(&mut c)?;
    if c.bit()? == 1 {
        c.put(1, 1);
        copy_vui(&mut c)?;
        if c.bit()? == 1 {
            c.put(1, 1);
            c.copy(1)?; // motion_vectors_over_pic_boundaries_flag
            for _ in 0..4 {
                c.copy_ue()?;
            }
            // Replaces max_num_reorder_frames and max_dec_frame_buffering.
            c.ue()?;
            c.ue()?;
        } else {
            c.put(1, 1);
            put_defaults(&mut c);
        }
    } else {
        c.put(1, 1);
        c.put(0, 8); // no aspect ratio, overscan, signal type, chroma, timing, two HRDs or pic_struct
        c.put(1, 1);
        put_defaults(&mut c);
    }
    c.put_ue(0);
    c.put_ue(frames.max(1));
    c.put(1, 1); // stop bit
    Some(escape(&c.out))
}

/// The values a decoder assumes when these fields are missing.
fn put_defaults(c: &mut Copier) {
    c.put(1, 1);
    c.put_ue(2);
    c.put_ue(1);
    c.put_ue(16);
    c.put_ue(16);
}

/// Copies everything before vui_parameters_present_flag. Returns max_num_ref_frames.
fn copy_until_vui(c: &mut Copier) -> Option<u32> {
    c.copy(8)?;
    let profile = c.copy(8)?;
    c.copy(16)?;
    c.copy_ue()?;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128].contains(&profile) {
        let chroma = c.copy_ue()?;
        if chroma == 3 {
            c.copy(1)?;
        }
        c.copy_ue()?;
        c.copy_ue()?;
        c.copy(1)?;
        if c.copy(1)? == 1 {
            for i in 0..if chroma == 3 { 12 } else { 8 } {
                if c.copy(1)? == 1 {
                    copy_scaling_list(c, if i < 6 { 16 } else { 64 })?;
                }
            }
        }
    }
    c.copy_ue()?;
    match c.copy_ue()? {
        0 => {
            c.copy_ue()?;
        }
        1 => {
            c.copy(1)?;
            c.copy_ue()?;
            c.copy_ue()?;
            for _ in 0..c.copy_ue()?.min(255) {
                c.copy_ue()?;
            }
        }
        _ => {}
    }
    let frames = c.copy_ue()?;
    c.copy(1)?;
    c.copy_ue()?;
    c.copy_ue()?;
    if c.copy(1)? == 0 {
        c.copy(1)?;
    }
    c.copy(1)?;
    if c.copy(1)? == 1 {
        for _ in 0..4 {
            c.copy_ue()?;
        }
    }
    Some(frames)
}

fn copy_scaling_list(c: &mut Copier, size: usize) -> Option<()> {
    let (mut last, mut next) = (8i32, 8i32);
    for _ in 0..size {
        if next != 0 {
            let k = c.copy_ue()? as i32;
            let delta = if k % 2 == 1 { k / 2 + 1 } else { -(k / 2) };
            next = (last + delta).rem_euclid(256);
        }
        if next != 0 {
            last = next;
        }
    }
    Some(())
}

/// Copies the VUI up to bitstream_restriction_flag.
fn copy_vui(c: &mut Copier) -> Option<()> {
    if c.copy(1)? == 1 && c.copy(8)? == 255 {
        c.copy(32)?;
    }
    if c.copy(1)? == 1 {
        c.copy(1)?;
    }
    if c.copy(1)? == 1 {
        c.copy(4)?;
        if c.copy(1)? == 1 {
            c.copy(24)?;
        }
    }
    if c.copy(1)? == 1 {
        c.copy_ue()?;
        c.copy_ue()?;
    }
    if c.copy(1)? == 1 {
        c.copy(32)?;
        c.copy(32)?;
        c.copy(1)?;
    }
    let mut hrd = false;
    for _ in 0..2 {
        if c.copy(1)? == 1 {
            hrd = true;
            let count = c.copy_ue()?.min(31);
            c.copy(8)?;
            for _ in 0..=count {
                c.copy_ue()?;
                c.copy_ue()?;
                c.copy(1)?;
            }
            c.copy(20)?;
        }
    }
    if hrd {
        c.copy(1)?;
    }
    c.copy(1)?;
    Some(())
}

struct Copier<'a> {
    from: &'a [u8],
    at: usize,
    out: Vec<u8>,
    used: usize,
}

impl Copier<'_> {
    fn bit(&mut self) -> Option<u32> {
        let b = self.from.get(self.at / 8)? >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(b.into())
    }

    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 30 {
                return None;
            }
        }
        let mut v = 1;
        for _ in 0..zeros {
            v = v << 1 | self.bit()?;
        }
        Some(v - 1)
    }

    fn put(&mut self, value: u32, bits: u32) {
        for i in (0..bits).rev() {
            if self.used.is_multiple_of(8) {
                self.out.push(0);
            }
            *self.out.last_mut().unwrap() |= ((value >> i & 1) as u8) << (7 - self.used % 8);
            self.used += 1;
        }
    }

    fn put_ue(&mut self, value: u32) {
        let bits = 32 - (value + 1).leading_zeros();
        self.put(0, bits - 1);
        self.put(value + 1, bits);
    }

    fn copy(&mut self, bits: u32) -> Option<u32> {
        let mut v = 0;
        for _ in 0..bits {
            v = v << 1 | self.bit()?;
        }
        self.put(v, bits);
        Some(v)
    }

    fn copy_ue(&mut self) -> Option<u32> {
        let v = self.ue()?;
        self.put_ue(v);
        Some(v)
    }
}

fn unescape(b: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut zeros = 0;
    for &x in b {
        if zeros >= 2 && x == 3 {
            zeros = 0;
            continue;
        }
        zeros = if x == 0 { zeros + 1 } else { 0 };
        out.push(x);
    }
    out
}

fn escape(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len() + 4);
    let mut zeros = 0;
    for &x in b {
        if zeros >= 2 && x <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if x == 0 { zeros + 1 } else { 0 };
        out.push(x);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Profile 66, 1280x1024, two reference frames, without VUI.
    fn plain() -> Vec<u8> {
        let mut c = Copier { from: &[], at: 0, out: Vec::new(), used: 0 };
        c.put(0x67, 8);
        c.put(66, 8);
        c.put(32, 16);
        for v in [0, 0, 2, 2] {
            c.put_ue(v); // id, frame number bits, order type 2, reference frames
        }
        c.put(0, 1);
        c.put_ue(79);
        c.put_ue(63);
        c.put(0b1100, 4); // frames only, direct 8x8, no cropping, no VUI
        c.put(1, 1);
        [&[0, 0, 0, 1][..], &escape(&c.out), &[0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80]].concat()
    }

    #[test]
    fn adds_the_statement_and_keeps_the_rest() {
        let old = plain();
        let new = without_reordering(&old).unwrap();
        assert!(new.ends_with(&[0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80]));
        assert!(new.len() > old.len());
        // Changing it again finds the statement and leaves it as it is.
        assert_eq!(without_reordering(&new).unwrap(), new);
    }

    #[test]
    fn damaged_data_does_not_panic() {
        let p = plain();
        for n in 0..p.len() {
            let _ = without_reordering(&p[..n]);
            let mut q = p.clone();
            q[n] = !q[n];
            let _ = without_reordering(&q);
        }
        assert_eq!(without_reordering(&[0, 0, 1, 0x41, 1, 2, 3]), None);
    }
}
