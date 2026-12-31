//! Each person's API keys, sealed before they reach the database: ChaCha20-Poly1305 with a key
//! derived from the server's `TURAOFFICE_SECRET_KEY`, a random 96-bit nonce per key, and the
//! account id and provider as associated data, so a sealed key moved to another row doesn't open.
//!
//! Sealed form: one version byte (1), the 12-byte nonce, then the ciphertext and its 16-byte tag.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};

/// The shortest `TURAOFFICE_SECRET_KEY` accepted, in characters.
pub const MIN_SECRET_CHARS: usize = 32;
const VERSION: u8 = 1;
const NONCE_BYTES: usize = 12;

/// The key that seals API keys. Its `Debug` shows nothing of it.
#[derive(Clone)]
pub struct SecretKey([u8; 32]);

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretKey(<hidden>)")
    }
}

impl SecretKey {
    /// The key from the setting's value: any string of at least [`MIN_SECRET_CHARS`] characters
    /// (install.sh writes 48 random bytes in base64), hashed with SHA-256 under a fixed label.
    pub fn from_setting(value: &str) -> Result<SecretKey, String> {
        let value = value.trim();
        if value.chars().count() < MIN_SECRET_CHARS {
            return Err(format!(
                "TURAOFFICE_SECRET_KEY must be at least {MIN_SECRET_CHARS} characters (for example the output of `openssl rand -base64 48`)"
            ));
        }
        let mut h = Sha256::new();
        h.update(b"turaoffice-assist-keys/v1:");
        h.update(value.as_bytes());
        Ok(SecretKey(h.finalize().into()))
    }

    fn cipher(&self) -> ChaCha20Poly1305 {
        ChaCha20Poly1305::new(Key::from_slice(&self.0))
    }

    /// `plain` sealed for account `user_id` and `provider`.
    pub fn seal(&self, user_id: i64, provider: &str, plain: &str) -> Result<Vec<u8>, String> {
        self.seal_with(&associated(user_id, provider), plain)
    }

    /// The key sealed for `user_id` and `provider`; `None` when it doesn't open (another secret,
    /// another row, or damaged).
    pub fn open(&self, user_id: i64, provider: &str, sealed: &[u8]) -> Option<String> {
        self.open_with(&associated(user_id, provider), sealed)
    }

    /// `plain` (another secret than an API key, such as a Canva token) sealed for account
    /// `user_id` and `purpose`, so it opens only for the same account and purpose.
    pub fn seal_for(&self, purpose: &str, user_id: i64, plain: &str) -> Result<Vec<u8>, String> {
        self.seal_with(&format!("turaoffice-{purpose}:{user_id}"), plain)
    }

    /// What [`SecretKey::seal_for`] sealed for `purpose` and `user_id`.
    pub fn open_for(&self, purpose: &str, user_id: i64, sealed: &[u8]) -> Option<String> {
        self.open_with(&format!("turaoffice-{purpose}:{user_id}"), sealed)
    }

    fn seal_with(&self, aad: &str, plain: &str) -> Result<Vec<u8>, String> {
        let mut nonce = [0u8; NONCE_BYTES];
        getrandom::fill(&mut nonce).map_err(|e| format!("no random numbers: {e}"))?;
        let sealed = self
            .cipher()
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: plain.as_bytes(), aad: aad.as_bytes() })
            .map_err(|_| "sealing failed".to_string())?;
        let mut out = Vec::with_capacity(1 + NONCE_BYTES + sealed.len());
        out.push(VERSION);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    fn open_with(&self, aad: &str, sealed: &[u8]) -> Option<String> {
        let (&version, rest) = sealed.split_first()?;
        if version != VERSION || rest.len() < NONCE_BYTES + 16 {
            return None;
        }
        let (nonce, body) = rest.split_at(NONCE_BYTES);
        let plain = self.cipher().decrypt(Nonce::from_slice(nonce), Payload { msg: body, aad: aad.as_bytes() }).ok()?;
        String::from_utf8(plain).ok()
    }
}

fn associated(user_id: i64, provider: &str) -> String {
    format!("turaoffice-assist-key:{user_id}:{provider}")
}

/// The last four characters of a key, the only part ever shown again.
pub fn last4(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    chars[chars.len().saturating_sub(4)..].iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "a server secret that is long enough for the test";

    #[test]
    fn a_key_opens_only_for_its_row_and_secret() {
        let k = SecretKey::from_setting(SECRET).unwrap();
        let plain = "sk-ant-api03-EXAMPLEEXAMPLE-1234";
        let sealed = k.seal(7, "claude", plain).unwrap();
        assert!(!sealed.windows(plain.len()).any(|w| w == plain.as_bytes()));
        assert_eq!(k.open(7, "claude", &sealed).as_deref(), Some(plain));
        // Sealed twice, different bytes (fresh nonce), both open.
        let again = k.seal(7, "claude", plain).unwrap();
        assert_ne!(sealed, again);
        assert_eq!(k.open(7, "claude", &again).as_deref(), Some(plain));
        // Another account, another provider, another secret, damage: nothing.
        assert_eq!(k.open(8, "claude", &sealed), None);
        assert_eq!(k.open(7, "openai", &sealed), None);
        let other = SecretKey::from_setting(&format!("{SECRET}!")).unwrap();
        assert_eq!(other.open(7, "claude", &sealed), None);
        let mut bad = sealed.clone();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        assert_eq!(k.open(7, "claude", &bad), None);
        assert_eq!(k.open(7, "claude", &[]), None);
        assert_eq!(k.open(7, "claude", &sealed[..10]), None);
    }

    #[test]
    fn other_secrets_open_only_for_their_purpose_and_account() {
        let k = SecretKey::from_setting(SECRET).unwrap();
        let sealed = k.seal_for("canva-access", 7, "canva-token").unwrap();
        assert_eq!(k.open_for("canva-access", 7, &sealed).as_deref(), Some("canva-token"));
        assert_eq!(k.open_for("canva-refresh", 7, &sealed), None);
        assert_eq!(k.open_for("canva-access", 8, &sealed), None);
        assert_eq!(k.open(7, "canva-access", &sealed), None);
    }

    #[test]
    fn short_secrets_are_refused_and_never_shown() {
        assert!(SecretKey::from_setting("short").unwrap_err().contains("TURAOFFICE_SECRET_KEY"));
        let k = SecretKey::from_setting(SECRET).unwrap();
        assert!(!format!("{k:?}").contains("server secret"));
    }

    #[test]
    fn last_four() {
        assert_eq!(last4("sk-abcdef1234"), "1234");
        assert_eq!(last4("ab"), "ab");
    }
}
