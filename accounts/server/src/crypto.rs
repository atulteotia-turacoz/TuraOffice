//! Password hashes (argon2id) and session tokens (32 random bytes, base64url; only their SHA-256 is
//! stored).

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

/// A token's length in bytes before encoding.
pub const TOKEN_BYTES: usize = 32;

/// The SHA-256 of a token's bytes: what the database keeps.
pub type TokenHash = [u8; 32];

fn argon2() -> Argon2<'static> {
    // argon2id with the crate's defaults (19 MiB, 2 passes, 1 lane): OWASP's recommended minimum.
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::default())
}

/// Hashes `password` with a fresh random salt, as a PHC string (`$argon2id$v=19$...`).
pub fn hash_password(password: &str) -> Result<String, String> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|e| format!("no random numbers: {e}"))?;
    let salt = SaltString::encode_b64(&salt).map_err(|e| e.to_string())?;
    argon2().hash_password(password.as_bytes(), &salt).map(|h| h.to_string()).map_err(|e| e.to_string())
}

/// Whether `password` matches the stored `hash`. A hash that can't be read matches nothing.
pub fn verify_password(password: &str, hash: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => argon2().verify_password(password.as_bytes(), &parsed).is_ok(),
        Err(_) => false,
    }
}

/// A hash no password matches, verified against when an email is unknown so a failed sign-in
/// takes as long either way.
pub fn decoy_hash() -> &'static str {
    // A hash of a long random string nobody knows, made once with the same parameters.
    static DECOY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DECOY.get_or_init(|| {
        let mut secret = [0u8; 32];
        let _ = getrandom::fill(&mut secret);
        hash_password(&URL_SAFE_NO_PAD.encode(secret)).unwrap_or_default()
    })
}

/// A new session token: (what the client gets, what the database keeps).
pub fn new_token() -> Result<(String, TokenHash), String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random numbers: {e}"))?;
    Ok((URL_SAFE_NO_PAD.encode(bytes), hash_bytes(&bytes)))
}

/// The stored hash of a token the client sent; `None` for anything that is not a token this server
/// could have made.
pub fn token_hash(token: &str) -> Option<TokenHash> {
    if token.len() != 43 {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(token).ok()?;
    (bytes.len() == TOKEN_BYTES).then(|| hash_bytes(&bytes))
}

fn hash_bytes(bytes: &[u8]) -> TokenHash {
    Sha256::digest(bytes).into()
}

/// The SHA-256 of an invite code's canonical form: what the database keeps.
pub type CodeHash = [u8; 32];

/// The symbols of an invite code: digits and capitals without 0, O, 1 and I, which are easy to
/// mistake for one another. 32 symbols, 5 bits each.
pub const CODE_ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
/// Random symbols in a code: 16 × 5 = 80 bits from the operating system.
pub const CODE_SYMBOLS: usize = 16;
/// What every code starts with, so it is recognisable; it carries no randomness.
pub const CODE_PREFIX: &str = "TURA";

/// A new invite code: (what the admin is shown once, `TURA-XXXX-XXXX-XXXX-XXXX`; what the database
/// keeps).
pub fn new_invite_code() -> Result<(String, CodeHash), String> {
    let mut bytes = [0u8; CODE_SYMBOLS * 5 / 8];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random numbers: {e}"))?;
    // 80 bits read five at a time, most significant first.
    let mut acc: u128 = 0;
    for b in bytes {
        acc = (acc << 8) | u128::from(b);
    }
    let symbols: String = (0..CODE_SYMBOLS)
        .map(|i| {
            let shift = 5 * (CODE_SYMBOLS - 1 - i);
            let at = usize::try_from((acc >> shift) & 0x1f).unwrap_or(0);
            char::from(CODE_ALPHABET[at])
        })
        .collect();
    let hash = invite_hash(&symbols);
    Ok((format_invite(&symbols), hash))
}

/// `TURA-` and the symbols in groups of four.
fn format_invite(symbols: &str) -> String {
    let mut out = String::from(CODE_PREFIX);
    for (i, c) in symbols.chars().enumerate() {
        if i % 4 == 0 {
            out.push('-');
        }
        out.push(c);
    }
    out
}

/// The canonical symbols of a typed code: case, spaces and dashes don't matter, and the `TURA`
/// prefix may be left out. `None` for anything that can't be a code.
pub fn normalize_invite(typed: &str) -> Option<String> {
    let s: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '_').flat_map(char::to_uppercase).collect();
    let s = if s.len() == CODE_PREFIX.len() + CODE_SYMBOLS { s.strip_prefix(CODE_PREFIX)?.to_string() } else { s };
    (s.len() == CODE_SYMBOLS && s.bytes().all(|b| CODE_ALPHABET.contains(&b))).then_some(s)
}

/// Random bytes from the operating system.
fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random numbers: {e}"))?;
    Ok(bytes)
}

/// The length of a shared document's id: 16 random bytes in base64url.
pub const DOCUMENT_ID_CHARS: usize = 22;

/// A new shared document's id: 128 random bits from the operating system, 22 URL-safe characters.
pub fn new_document_id() -> Result<String, String> {
    Ok(URL_SAFE_NO_PAD.encode(random::<16>()?))
}

/// Whether `s` has the shape of a document id (checked before it reaches the database or a path).
pub fn valid_document_id(s: &str) -> bool {
    s.len() == DOCUMENT_ID_CHARS && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A new edit-lock token: 32 random bytes, base64url.
pub fn new_lock_token() -> Result<String, String> {
    Ok(URL_SAFE_NO_PAD.encode(random::<32>()?))
}

/// `n` random bytes as lowercase hex (file names of stored versions).
pub fn random_hex<const N: usize>() -> Result<String, String> {
    Ok(hex(&random::<N>()?))
}

/// Bytes as lowercase hex.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// The stored hash of canonical symbols ([`normalize_invite`]).
pub fn invite_hash(symbols: &str) -> CodeHash {
    hash_bytes(symbols.as_bytes())
}

/// The stored hash of a typed code, or `None` when it can't be a code.
pub fn typed_invite_hash(typed: &str) -> Option<CodeHash> {
    normalize_invite(typed).map(|s| invite_hash(&s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_verifies_against_its_own_hash_only() {
        let h = hash_password("correct horse").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(!h.contains("correct horse"));
        assert!(verify_password("correct horse", &h));
        assert!(!verify_password("correct horsf", &h));
        assert!(!verify_password("correct horse", "not a hash"));
        // Salted: the same password hashes differently each time.
        assert_ne!(h, hash_password("correct horse").unwrap());
    }

    #[test]
    fn the_decoy_matches_nothing() {
        assert!(decoy_hash().starts_with("$argon2id$"));
        assert!(!verify_password("", decoy_hash()));
    }

    #[test]
    fn tokens_hash_the_same_on_both_sides_and_differ() {
        let (t1, h1) = new_token().unwrap();
        let (t2, h2) = new_token().unwrap();
        assert_ne!(t1, t2);
        assert_ne!(h1, h2);
        assert_eq!(token_hash(&t1), Some(h1));
        // The stored value is not the token.
        assert_ne!(h1.as_slice(), t1.as_bytes());
        assert_eq!(token_hash("short"), None);
        assert_eq!(token_hash(&"!".repeat(43)), None);
        assert_eq!(token_hash(&format!("{t1}A")), None);
    }

    #[test]
    fn document_ids_are_random_and_checked() {
        let (a, b) = (new_document_id().unwrap(), new_document_id().unwrap());
        assert_ne!(a, b);
        assert!(valid_document_id(&a) && valid_document_id(&b), "{a} {b}");
        for bad in ["", "short", "../../../../etc/passwd", &"a".repeat(23), "aaaaaaaaaaaaaaaaaaaa/.", "aaaaaaaaaaaaaaaaaaaaa."] {
            assert!(!valid_document_id(bad), "{bad:?}");
        }
        assert_eq!(hex(&[0, 15, 255]), "000fff");
        assert_eq!(random_hex::<8>().unwrap().len(), 16);
        assert_ne!(new_lock_token().unwrap(), new_lock_token().unwrap());
    }

    #[test]
    fn invite_codes_are_random_readable_and_forgiving_to_type() {
        let (code, hash) = new_invite_code().unwrap();
        let (other, other_hash) = new_invite_code().unwrap();
        assert_ne!(code, other);
        assert_ne!(hash, other_hash);
        assert!(code.starts_with("TURA-"));
        assert_eq!(code.len(), 4 + 4 * 5);
        assert!(!code[5..].contains(['0', 'O', '1', 'I']), "{code}");
        // Typed in lower case, with spaces, without the prefix or the dashes: the same code.
        let symbols: String = code[5..].chars().filter(|c| *c != '-').collect();
        for typed in [code.clone(), code.to_lowercase(), format!("  {} ", code.replace('-', " ")), symbols.clone(), symbols.to_lowercase()] {
            assert_eq!(typed_invite_hash(&typed), Some(hash), "{typed:?}");
        }
        // The stored value is not the code.
        assert_ne!(hash.as_slice(), code.as_bytes());
        for bad in ["", "TURA", "TURA-0000-0000-0000-0000", &code[..code.len() - 1], &format!("{code}X"), "TURA-ABCD-EFGH-JKLM-NPQ!"] {
            assert_eq!(typed_invite_hash(bad), None, "{bad:?}");
        }
    }
}
