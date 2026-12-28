//! Random values and PKCE (RFC 7636, method S256).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::{SecureRandom, SystemRandom};

use crate::Error;

/// `n` random bytes from the operating system.
pub fn random_bytes(n: usize) -> Result<Vec<u8>, Error> {
    let mut out = vec![0u8; n];
    SystemRandom::new().fill(&mut out).map_err(|_| Error::Protocol("no random numbers from the operating system".into()))?;
    Ok(out)
}

/// A random URL-safe value from `n` random bytes (base64url without padding).
pub fn random_token(n: usize) -> Result<String, Error> {
    Ok(URL_SAFE_NO_PAD.encode(random_bytes(n)?))
}

/// The S256 challenge of `verifier`: base64url of its SHA-256, without padding.
pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()))
}

/// A PKCE verifier and its challenge.
#[derive(Clone, PartialEq, Eq)]
pub struct Pkce {
    /// 43 characters from 32 random bytes (the RFC allows 43 to 128 of `[A-Za-z0-9-._~]`).
    pub verifier: String,
    pub challenge: String,
}

impl std::fmt::Debug for Pkce {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pkce").field("challenge", &self.challenge).finish_non_exhaustive()
    }
}

impl Pkce {
    /// A fresh verifier.
    pub fn new() -> Result<Pkce, Error> {
        let verifier = random_token(32)?;
        let challenge = challenge(&verifier);
        Ok(Pkce { verifier, challenge })
    }
}

/// A UUIDv4 (RFC 9562 §5.4) in hyphenated form.
pub fn uuid_v4() -> Result<String, Error> {
    let mut b = random_bytes(16)?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_matches_the_rfc_7636_example() {
        // RFC 7636, appendix B.
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn verifiers_are_fresh_valid_and_kept_out_of_debug_output() {
        let a = Pkce::new().unwrap();
        let b = Pkce::new().unwrap();
        assert_ne!(a.verifier, b.verifier);
        assert!((43..=128).contains(&a.verifier.len()));
        assert!(a.verifier.chars().all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c)));
        assert_eq!(a.challenge, challenge(&a.verifier));
        assert!(!a.challenge.contains('='));
        assert!(!format!("{a:?}").contains(&a.verifier));
    }

    #[test]
    fn uuids_are_version_4() {
        let u = uuid_v4().unwrap();
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "4");
        assert!("89ab".contains(&u[19..20]));
        assert_ne!(u, uuid_v4().unwrap());
    }
}
