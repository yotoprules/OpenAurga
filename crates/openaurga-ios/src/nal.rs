//! Video the way Apple's decoder takes it: no start codes, and the parameter sets apart from the pictures.

use openaurga_client::without_reordering;

/// The units of Annex B data, without their start codes.
fn units(data: &[u8]) -> Vec<&[u8]> {
    let mut all = Vec::new();
    let mut start = None;
    let mut i = 0;
    while i + 3 <= data.len() {
        // The last byte of a start code is 1, and most bytes of a picture are larger.
        if data[i + 2] > 1 {
            i += 3;
        } else if data[i..i + 3] == [0, 0, 1] {
            if let Some(s) = start {
                all.push(&data[s..i]);
            }
            i += 3;
            start = Some(i);
        } else {
            i += 1;
        }
    }
    if let Some(s) = start {
        all.push(&data[s..]);
    }
    // Zeros at the end belong to the next start code.
    all.into_iter().map(|u| &u[..u.iter().rposition(|b| *b != 0).map_or(0, |p| p + 1)]).filter(|u| !u.is_empty()).collect()
}

enum Kind {
    Set,
    Picture,
    /// Marks the beginning or the end of something. The decoder doesn't need it.
    Mark,
}

fn kind(unit: &[u8], hevc: bool) -> Kind {
    match (hevc, if hevc { unit[0] >> 1 & 0x3f } else { unit[0] & 0x1f }) {
        (false, 7 | 8) | (true, 32..=34) => Kind::Set,
        (false, 9..=12) | (true, 35..=38) => Kind::Mark,
        _ => Kind::Picture,
    }
}

fn with_length(to: &mut Vec<u8>, unit: &[u8]) {
    to.extend((unit.len() as u32).to_be_bytes());
    to.extend(unit);
}

/// Parameter sets, and everything else. Each unit follows its length in four bytes.
pub fn split(data: &[u8], hevc: bool) -> (Vec<u8>, Vec<u8>) {
    let (mut sets, mut rest) = (Vec::new(), Vec::with_capacity(data.len() + 16));
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for u in units(data) {
        match kind(u, hevc) {
            Kind::Mark => {}
            Kind::Picture => with_length(&mut rest, u),
            Kind::Set => {
                let whole = [&[0, 0, 1], u].concat();
                let set = if hevc { None } else { without_reordering(&whole) }.unwrap_or(whole)[3..].to_vec();
                if !seen.contains(&set) {
                    with_length(&mut sets, &set);
                    seen.push(set);
                }
            }
        }
    }
    (sets, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_units_behind_short_and_long_start_codes() {
        let data = [0, 0, 0, 1, 0x65, 5, 0, 0, 3, 1, 0, 0, 1, 0x41, 0, 0, 0, 1, 0x41, 7, 0];
        assert_eq!(units(&data), [&[0x65, 5, 0, 0, 3, 1][..], &[0x41], &[0x41, 7]]);
        assert!(units(&[0, 0, 1]).is_empty() && units(&[1, 2, 3, 4]).is_empty() && units(&[]).is_empty());
    }

    #[test]
    fn keeps_each_parameter_set_once_and_apart() {
        let data = [0, 0, 1, 0x68, 9, 0, 0, 1, 0x09, 16, 0, 0, 0, 1, 0x68, 9, 0, 0, 1, 0x65, 1, 2];
        assert_eq!(split(&data, false), (vec![0, 0, 0, 2, 0x68, 9], vec![0, 0, 0, 3, 0x65, 1, 2]));
        let hevc = [0, 0, 1, 0x40, 1, 0, 0, 1, 0x42, 1, 0, 0, 1, 0x26, 1];
        assert_eq!(split(&hevc, true), (vec![0, 0, 0, 2, 0x40, 1, 0, 0, 0, 2, 0x42, 1], vec![0, 0, 0, 2, 0x26, 1]));
    }
}
