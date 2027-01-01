// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/phonecrypto.cpp
//! What keeps the phone view private on the local network: XSalsa20-Poly1305 (`crypto_secretbox`) compatible with TweetNaCl.js in the
//! browser, plus constant-time secret comparison. The 32-byte key is shown with the QR code after `#`, which a browser never sends to
//! the server.

use crypto_secretbox::aead::Aead;
use crypto_secretbox::{KeyInit, Nonce, XSalsa20Poly1305};
use subtle::ConstantTimeEq;

/// Length of the symmetric key in bytes.
pub const KEY_BYTES: usize = 32;
/// Length of the nonce in bytes.
pub const NONCE_BYTES: usize = 24;
/// Length of the Poly1305 authentication tag in bytes.
const TAG_BYTES: usize = 16;

/// Returns `count` cryptographically secure random bytes from the OS.
pub fn random(count: usize) -> Result<Vec<u8>, getrandom::Error> {
    let mut bytes = vec![0_u8; count];
    getrandom::fill(&mut bytes)?;
    Ok(bytes)
}

/// Compares two secrets in constant time regardless of how many bytes match.
pub fn equal(a: &[u8], b: &[u8]) -> bool {
    bool::from(a.ct_eq(b))
}

/// Encodes `bytes` as lower-case hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        result.push(DIGITS[(byte >> 4) as usize] as char);
        result.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    result
}

/// Decodes hexadecimal digits (lower or upper case) into bytes. Returns an empty `Vec` on odd length or any non-hex character, matching
/// the C++ `phone_crypto::FromHex`.
pub fn from_hex(text: &str) -> Vec<u8> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut result = Vec::with_capacity(bytes.len() / 2);
    let nibble = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    for pair in bytes.as_chunks::<2>().0 {
        let (Some(hi), Some(lo)) = (nibble(pair[0]), nibble(pair[1])) else {
            return Vec::new();
        };
        result.push((hi << 4) | lo);
    }
    result
}

/// Encodes `bytes` as standard Base64 with `=` padding.
pub fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let have = chunk.len();
        let mut group = 0_u32;
        for &byte in chunk {
            group = (group << 8) | u32::from(byte);
        }
        group <<= (3 - have) * 8;
        for n in 0..4 {
            if n <= have {
                result.push(DIGITS[((group >> (18 - 6 * n)) & 63) as usize] as char);
            } else {
                result.push('=');
            }
        }
    }
    result
}

/// Seals `plain` with a 32-byte `key` and a unique `number` (encoded as a little-endian 24-byte nonce). Returns `nonce || tag || ciphertext`.
pub fn seal(plain: &[u8], key: &[u8], number: u64) -> Result<Vec<u8>, &'static str> {
    let cipher = XSalsa20Poly1305::new_from_slice(key).map_err(|_| "a key of the wrong length")?;
    let mut nonce_bytes = [0_u8; NONCE_BYTES];
    nonce_bytes[..8].copy_from_slice(&number.to_le_bytes());
    let nonce = Nonce::from(nonce_bytes);
    let boxed = cipher.encrypt(&nonce, plain).map_err(|_| "encryption failed")?;
    let mut result = Vec::with_capacity(NONCE_BYTES + boxed.len());
    result.extend_from_slice(&nonce_bytes);
    result.extend_from_slice(&boxed);
    Ok(result)
}

/// Opens a message produced by [`seal`] (or TweetNaCl.js `nacl.secretbox`). Returns `None` when the key is wrong or any byte was tampered
/// with.
pub fn open(sealed: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < NONCE_BYTES + TAG_BYTES {
        return None;
    }
    let cipher = XSalsa20Poly1305::new_from_slice(key).ok()?;
    let nonce = Nonce::from_slice(&sealed[..NONCE_BYTES]);
    cipher.decrypt(nonce, &sealed[NONCE_BYTES..]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_sealed_opens_with_its_key_alone() {
        // Ported from tests/unit/test_phone_server.cpp ("phone crypto: what is sealed opens with its key alone")
        let key = random(KEY_BYTES).expect("random key");
        let sealed = seal(b"IC 11012", &key, 1).expect("sealed");
        assert!(!sealed.windows(5).any(|w| w == b"11012"));
        assert_eq!(open(&sealed, &key).as_deref(), Some(&b"IC 11012"[..]));
        let other = random(KEY_BYTES).expect("other key");
        assert!(open(&sealed, &other).is_none());

        let mut changed = sealed.clone();
        if let Some(last) = changed.last_mut() {
            *last = if *last == b'x' { b'y' } else { b'x' };
        }
        assert!(open(&changed, &key).is_none());

        // Exact vector produced by nacl-fast.min.js of the page for the same text, key and nonce.
        let fixed_key = [1_u8; KEY_BYTES];
        let vector = seal(b"IC 11012", &fixed_key, 258).expect("vector");
        assert_eq!(
            hex(&vector),
            "020100000000000000000000000000000000000000000000610488c3a0af588d29e5b43687dcbd3ea750368f0d457b20"
        );
        assert!(seal(b"IC 11012", b"short", 1).is_err());
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"Man!"), "TWFuIQ==");
    }

    #[test]
    fn digits_back_to_bytes_nothing_for_anything_else() {
        // Ported from tests/unit/test_phone_server.cpp ("phone crypto: digits back to bytes, nothing for anything else")
        let bytes = [0x00_u8, 0xff, 0x1a];
        assert_eq!(from_hex(&hex(&bytes)), bytes);
        assert_eq!(from_hex("00FF1A"), bytes);
        assert!(from_hex("0").is_empty());
        assert!(from_hex("0g").is_empty());
        assert!(from_hex("-1").is_empty());
    }

    #[test]
    fn equal_compares_secrets_in_constant_time() {
        assert!(equal(b"0123456789abcdef", b"0123456789abcdef"));
        assert!(!equal(b"0123456789abcdef", b"0123456789abcde0"));
        assert!(!equal(b"0123456789abcdef", b"x123456789abcdef"));
        assert!(!equal(b"0123456789abcdef", b"0123456789abcde"));
        assert!(!equal(b"", b"a"));
        assert!(equal(b"", b""));
    }

    proptest::proptest! {
        #[test]
        fn garbage_never_panics_and_never_opens(
            sealed in proptest::collection::vec(0_u8.., 0..256),
            key in proptest::collection::vec(0_u8.., 0..64),
            text in ".{0,128}",
        ) {
            let _ = from_hex(&text);
            let _ = open(&sealed, &key);
        }
    }
}
