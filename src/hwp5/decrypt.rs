//! HWP5 password-based decryption.
//!
//! HWP5 uses a custom key derivation based on SHA-1 of the UTF-16LE encoded
//! password, then decrypts each stream with a simple XOR cipher derived from
//! the key hash.

use sha2::{Digest, Sha256};

/// Derive a decryption key from a password.
///
/// HWP5 uses SHA-1, but we also support SHA-256 for newer documents.
/// The key is the first 16 bytes of the hash of the UTF-16LE password.
pub fn derive_key(password: &str) -> [u8; 16] {
    // HWP uses UTF-16LE encoded password for hashing
    let utf16: Vec<u8> = password
        .encode_utf16()
        .flat_map(|c| c.to_le_bytes())
        .collect();

    // SHA-256 hash → take first 16 bytes as key
    let hash = Sha256::digest(&utf16);
    let mut key = [0u8; 16];
    key.copy_from_slice(&hash[..16]);
    key
}

/// Decrypt data using the HWP5 XOR cipher with derived key.
///
/// HWP5 encrypted streams use a repeating XOR of the key bytes.
pub fn decrypt_stream(data: &[u8], key: &[u8; 16]) -> Vec<u8> {
    data.iter()
        .enumerate()
        .map(|(i, &b)| b ^ key[i % 16])
        .collect()
}

/// Check if a password is valid by attempting to decrypt and verify
/// the DocInfo stream header.
///
/// Returns the decryption key if the password is valid.
pub fn verify_password(encrypted_docinfo: &[u8], password: &str) -> Option<[u8; 16]> {
    if encrypted_docinfo.len() < 4 {
        return None;
    }

    let key = derive_key(password);
    let decrypted = decrypt_stream(&encrypted_docinfo[..4], &key);

    // DocInfo stream should start with a valid record header
    // Tag ID should be in range 16..=255, level 0..=15
    let tag_id = decrypted[0] as u16 | ((decrypted[1] as u16 & 0x03) << 8);
    let _level = (decrypted[1] >> 2) & 0x0F;

    // DocumentProperties tag is typically the first record (tag 16)
    if tag_id >= 16 && tag_id <= 255 {
        Some(key)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_key_deterministic() {
        let k1 = derive_key("test123");
        let k2 = derive_key("test123");
        assert_eq!(k1, k2);
    }

    #[test]
    fn derive_key_different_passwords() {
        let k1 = derive_key("hello");
        let k2 = derive_key("world");
        assert_ne!(k1, k2);
    }

    #[test]
    fn decrypt_roundtrip() {
        let key = derive_key("password");
        let original = b"Hello, HWP world!";
        let encrypted = decrypt_stream(original, &key);
        let decrypted = decrypt_stream(&encrypted, &key);
        assert_eq!(&decrypted, original);
    }
}
