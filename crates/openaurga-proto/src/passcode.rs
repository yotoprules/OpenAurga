use aes::cipher::{KeyIvInit, StreamCipher};

const COUNTER: [u8; 16] = [
    0xa2, 0xb4, 0x00, 0xae, 0xa3, 0x91, 0xe6, 0x40, 0x03, 0xf0, 0xd4, 0xee, 0xa2, 0x9d, 0x76, 0x5b,
];

pub const MAX_LEN: usize = 16;

/// Encrypts a passcode for the handshake. `None` if it is longer than the device allows.
pub fn encrypt(passcode: &str, nonce: &[u8; 16]) -> Option<[u8; 16]> {
    let bytes = passcode.as_bytes();
    if bytes.len() > MAX_LEN {
        return None;
    }
    let mut key = *nonce;
    key.swap(2, 11);
    key.swap(5, 6);
    key[9] = !key[9];

    let mut out = [0u8; 16];
    out[..bytes.len()].copy_from_slice(bytes);
    apply(&key, &mut out);
    Some(out)
}

/// Encrypts or decrypts in place, since both are the same step.
pub(crate) fn apply(key: &[u8; 16], data: &mut [u8]) {
    ctr::Ctr128BE::<aes::Aes128>::new(key.into(), &COUNTER.into()).apply_keystream(data);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> [u8; 16] {
        std::array::from_fn(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
    }

    // Expected values came from running the function in the official Android client.
    #[test]
    fn matches_official_client() {
        for (code, nonce, want) in [
            ("passw0rd", "cd072cd8be6f9f62ac4c09c28206e7e3", "131a6dae90d6c179aab187ad137c0957"),
            ("1234", "f5b165224a58b791df6af1d8303e61cd", "77447603a272093a216ab5a4ec97f257"),
        ] {
            assert_eq!(encrypt(code, &hex(nonce)), Some(hex(want)));
        }
    }

    #[test]
    fn rejects_long_passcode() {
        assert_eq!(encrypt("12345678901234567", &[0; 16]), None);
    }
}
