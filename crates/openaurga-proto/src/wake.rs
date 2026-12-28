//! Asks the device to send a Wake on LAN packet to a computer on its network.

use crate::passcode;
use crate::packet::MAGIC;
use md5::{Digest, Md5};

const VERSION: u8 = 2;
const KIND: u8 = 110;

/// The datagram for the session port. The device doesn't confirm it.
///
/// `id` is the device's id from discovery. Without `mac`, the device wakes the computer whose address
/// was stored in its settings. `None` if the id isn't valid.
pub fn wake_on_lan(id: &str, mac: Option<[u8; 6]>, nonce: [u8; 16]) -> Option<Vec<u8>> {
    let mut hash = Md5::new();
    hash.update(parse_id(id)?);
    hash.update(scramble(nonce));
    let hash: [u8; 16] = hash.finalize().into();

    let mut request = [0u8; 13];
    request[0] = mac.is_some().into();
    request[1..7].copy_from_slice(&mac.unwrap_or_default());
    passcode::apply(&hash, &mut request);

    let mut d = MAGIC.to_vec();
    d.extend([VERSION, KIND, 0, 0, 0, 0, 0, 0, 0, 0]);
    d.extend(45u16.to_le_bytes());
    d.extend(nonce);
    d.extend(hash);
    d.extend(request);
    Some(d)
}

fn parse_id(id: &str) -> Option<[u8; 8]> {
    let ok = id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit());
    ok.then(|| u64::from_str_radix(id, 16).ok()).flatten().map(u64::to_be_bytes)
}

/// Swaps and changes bytes at places that depend on the nonce itself.
fn scramble(nonce: [u8; 16]) -> [u8; 16] {
    let place = |a: usize, b: usize| {
        let (a, mut b) = (nonce[a] % 15, nonce[b] % 15);
        if a == b {
            b = if b <= 8 { b + 1 } else { b - 1 };
        }
        (a as usize, b as usize)
    };
    let (first, second, third) = (place(1, 3), place(8, 5), place(9, 12));
    let mut key = nonce;
    key.swap(first.0, first.1);
    key.swap(second.0, second.1);
    key[third.0] = !key[third.0];
    key[third.1] = 0;
    key
}

/// Reads an address such as `00:11:22:aa:bb:cc`, with colons, dashes or nothing in between.
pub fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let digits: String = text.chars().filter(|c| !matches!(c, ':' | '-' | ' ' | '.')).collect();
    if digits.len() != 12 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u64::from_str_radix(&digits, 16).ok()?.to_be_bytes();
    n[2..].try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
    }

    // Expected values came from running the function in the official Linux client.
    #[test]
    fn matches_official_client() {
        let mac = Some([0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);
        for (mac, nonce, rest) in [
            (None, "cd072cd8be6f9f62ac4c09c28206e7e3", "451233ed3bc1aac7aea48ced59a36754144c3f6aa9e908c32fce751b14"),
            (mac, "0102030405060708090a0b0c0d0e0f10", "ceb11b7af50f09fe959836e8156650bae467c9ea754c93346f756e4ff4"),
            (mac, "f5b165224a58b791df6af1d8303e61cd", "5a653136009c61b2d28158e78f14da06eee0119ff3a9fa517b6f0baaea"),
        ] {
            let want = hex(&format!("52485641026e00000000000000002d00{nonce}{rest}"));
            let nonce = hex(nonce).try_into().unwrap();
            assert_eq!(wake_on_lan("0123456789abcdef", mac, nonce), Some(want));
        }
        assert_eq!(wake_on_lan("not an id", None, [0; 16]), None);
    }

    #[test]
    fn reads_mac_addresses() {
        let want = Some([0, 0x11, 0x22, 0xaa, 0xbb, 0xcc]);
        for t in ["00:11:22:aa:bb:cc", "00-11-22-AA-BB-CC", "001122aabbcc"] {
            assert_eq!(parse_mac(t), want);
        }
        for t in ["", "00:11:22:aa:bb", "00:11:22:aa:bb:cg", "00:11:22:aa:bb:cc:dd"] {
            assert_eq!(parse_mac(t), None);
        }
    }
}
