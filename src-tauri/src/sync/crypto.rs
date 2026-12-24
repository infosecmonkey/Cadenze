//! End-to-end encryption for sync: the server only ever holds ciphertext.
//!
//! One random 256-bit key per user, made on the first device and carried to
//! the others as a pairing phrase. Each row or file is sealed with
//! XChaCha20-Poly1305 under a fresh random 192-bit nonce. The associated data
//! binds a row's ciphertext to its table, id and schema, so the server can't
//! pass one row off as another.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};

const AAD_PREFIX: &str = "cadenze-sync v1";

#[derive(Clone, PartialEq, Eq)]
pub struct SyncKey([u8; 32]);

impl std::fmt::Debug for SyncKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyncKey(…)")
    }
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("system random source");
    b
}

/// RFC 4648 base32 alphabet: no 0/1/8/9, so 0/O and 1/I/L can be read leniently.
const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn base32(bytes: &[u8]) -> String {
    let mut out = String::new();
    let (mut buf, mut bits) = (0u32, 0);
    for &b in bytes {
        buf = (buf << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(B32[((buf >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(B32[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn unbase32(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut buf, mut bits) = (0u32, 0);
    for c in s.chars() {
        let c = match c.to_ascii_uppercase() {
            '0' => 'O',
            '1' => 'I',
            '8' => 'B',
            c => c,
        };
        let v = B32.iter().position(|&x| x as char == c)? as u32;
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

impl SyncKey {
    pub fn generate() -> Self {
        Self(random())
    }

    /// The key as a phrase to type or paste on another device: base32 of the
    /// key and a 2-byte checksum, in groups of five, e.g. `KM3QA-…`.
    pub fn to_phrase(&self) -> String {
        let mut bytes = self.0.to_vec();
        bytes.extend_from_slice(&Sha256::digest(self.0)[..2]);
        let s = base32(&bytes);
        s.as_bytes()
            .chunks(5)
            .map(|c| std::str::from_utf8(c).expect("ascii"))
            .collect::<Vec<_>>()
            .join("-")
    }

    /// Reads a pairing phrase. Spaces, dashes and case don't matter; a typo
    /// is caught by the checksum.
    pub fn from_phrase(phrase: &str) -> AppResult<Self> {
        let bad = || {
            AppError::Validation("That pairing phrase isn't right. Check it and try again.".into())
        };
        let clean: String = phrase
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        let bytes = unbase32(&clean).ok_or_else(bad)?;
        if bytes.len() != 34 {
            return Err(bad());
        }
        let (key, sum) = bytes.split_at(32);
        if Sha256::digest(key)[..2] != *sum {
            return Err(bad());
        }
        Ok(Self(key.try_into().expect("32 bytes")))
    }

    /// For the keychain: base64 of the raw key.
    pub fn to_secret(&self) -> String {
        B64.encode(self.0)
    }

    pub fn from_secret(s: &str) -> AppResult<Self> {
        B64.decode(s.trim())
            .ok()
            .and_then(|b| <[u8; 32]>::try_from(b).ok())
            .map(Self)
            .ok_or_else(|| {
                AppError::Validation(
                    "The stored sync key is damaged. Pair this device again.".into(),
                )
            })
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(&Key::from(self.0))
    }

    /// Seals `plaintext`; returns base64 (nonce, ciphertext).
    pub fn seal(&self, aad: &str, plaintext: &[u8]) -> (String, String) {
        let nonce: [u8; 24] = random();
        let ct = self
            .cipher()
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: plaintext,
                    aad: aad.as_bytes(),
                },
            )
            .expect("encryption can't fail for in-memory data");
        (B64.encode(nonce), B64.encode(ct))
    }

    /// Opens what [`seal`](Self::seal) made with the same `aad`. Fails if the
    /// key is different or anything was changed.
    pub fn open(&self, aad: &str, nonce: &str, ciphertext: &str) -> AppResult<Vec<u8>> {
        let wrong = || {
            AppError::Validation(
                "Synced data can't be read with this device's key. Pair it again with the phrase from your first device."
                    .into(),
            )
        };
        let nonce = B64.decode(nonce).map_err(|_| wrong())?;
        let ct = B64.decode(ciphertext).map_err(|_| wrong())?;
        let nonce: [u8; 24] = nonce.try_into().map_err(|_| wrong())?;
        self.cipher()
            .decrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: &ct,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| wrong())
    }
}

impl SyncKey {
    /// The name a file is stored under on the server: a keyed hash of its
    /// SHA-256, so the server can't match files it might already know.
    pub fn blob_name(&self, sha256: &str) -> String {
        let mut h = Sha256::new();
        h.update(b"cadenze-sync blob v1\n");
        h.update(self.0);
        h.update(sha256.as_bytes());
        hex(&h.finalize())
    }

    /// Seals a file as one blob: 24-byte nonce, then ciphertext.
    pub fn seal_file(&self, sha256: &str, plaintext: &[u8]) -> Vec<u8> {
        let nonce: [u8; 24] = random();
        let mut out = nonce.to_vec();
        out.extend(
            self.cipher()
                .encrypt(
                    &XNonce::from(nonce),
                    Payload {
                        msg: plaintext,
                        aad: file_aad(sha256).as_bytes(),
                    },
                )
                .expect("encryption can't fail for in-memory data"),
        );
        out
    }

    /// Opens a blob from [`seal_file`](Self::seal_file) and checks that the
    /// contents have the expected SHA-256.
    pub fn open_file(&self, sha256: &str, blob: &[u8]) -> AppResult<Vec<u8>> {
        let bad = || AppError::Validation("A synced file couldn't be read".into());
        if blob.len() < 24 {
            return Err(bad());
        }
        let (nonce, ct) = blob.split_at(24);
        let nonce: [u8; 24] = nonce.try_into().expect("24 bytes");
        let plain = self
            .cipher()
            .decrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: ct,
                    aad: file_aad(sha256).as_bytes(),
                },
            )
            .map_err(|_| bad())?;
        if sha256_hex(&plain) != sha256 {
            return Err(bad());
        }
        Ok(plain)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Associated data for a row change.
pub fn row_aad(table: &str, row_id: &str, schema: i64) -> String {
    format!("{AAD_PREFIX}\nrow\n{table}\n{row_id}\n{schema}")
}

/// Associated data for a file, named by the SHA-256 of its plaintext.
pub fn file_aad(sha256: &str) -> String {
    format!("{AAD_PREFIX}\nfile\n{sha256}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phrase_round_trips_and_forgives_case_spacing_and_lookalikes() {
        let k = SyncKey::generate();
        let p = k.to_phrase();
        assert_eq!(p.len(), 55 + 10, "{p}"); // 55 characters in 11 groups
        assert_eq!(SyncKey::from_phrase(&p).unwrap(), k);
        let typed = p
            .to_lowercase()
            .replace('-', " ")
            .replace('o', "0")
            .replace('i', "1");
        assert_eq!(SyncKey::from_phrase(&typed).unwrap(), k);
    }

    #[test]
    fn a_typo_in_the_phrase_is_caught() {
        let p = SyncKey::generate().to_phrase();
        let mut chars: Vec<char> = p.chars().collect();
        chars[3] = if chars[3] == 'A' { 'B' } else { 'A' };
        let typo: String = chars.into_iter().collect();
        assert!(SyncKey::from_phrase(&typo).is_err());
        assert!(SyncKey::from_phrase("too short").is_err());
    }

    #[test]
    fn the_keychain_form_round_trips() {
        let k = SyncKey::generate();
        assert_eq!(SyncKey::from_secret(&k.to_secret()).unwrap(), k);
        assert!(SyncKey::from_secret("nope").is_err());
        assert_eq!(format!("{k:?}"), "SyncKey(…)");
    }

    #[test]
    fn files_seal_under_a_name_the_server_cant_link_to_their_contents() {
        let (k, other) = (SyncKey::generate(), SyncKey::generate());
        let pdf = b"%PDF-1.7 minutes";
        let sha = sha256_hex(pdf);
        let name = k.blob_name(&sha);
        assert_eq!(name.len(), 64);
        assert_ne!(name, sha);
        assert_ne!(name, other.blob_name(&sha), "differs per key");
        let blob = k.seal_file(&sha, pdf);
        assert_eq!(k.open_file(&sha, &blob).unwrap(), pdf);
        assert!(other.open_file(&sha, &blob).is_err());
        assert!(k.open_file(&sha256_hex(b"else"), &blob).is_err());
        assert!(k.open_file(&sha, &blob[..10]).is_err());
    }

    #[test]
    fn sealed_rows_open_only_with_the_same_key_and_label() {
        let k = SyncKey::generate();
        let aad = row_aad("task", "id-1", 16);
        let (n, c) = k.seal(&aad, b"{\"title\":\"Renew licences\"}");
        assert!(!c.contains("Renew"));
        assert_eq!(
            k.open(&aad, &n, &c).unwrap(),
            b"{\"title\":\"Renew licences\"}"
        );
        // Another key, or the same ciphertext presented as another row: refused.
        assert!(SyncKey::generate().open(&aad, &n, &c).is_err());
        assert!(k.open(&row_aad("task", "id-2", 16), &n, &c).is_err());
        assert!(k.open(&row_aad("note", "id-1", 16), &n, &c).is_err());
        // Fresh nonce every time.
        assert_ne!(k.seal(&aad, b"x").0, k.seal(&aad, b"x").0);
    }
}
