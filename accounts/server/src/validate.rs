//! What the server accepts as an email, a password and a display name.

/// The shortest password accepted, in characters.
pub const MIN_PASSWORD_CHARS: usize = 8;
/// The longest password accepted, in bytes: hashing is deliberately slow, so a huge one is refused
/// before it is hashed.
pub const MAX_PASSWORD_BYTES: usize = 1024;
/// The longest display name kept, in characters.
pub const MAX_NAME_CHARS: usize = 100;
/// The longest email kept, in bytes (RFC 5321's path limit).
pub const MAX_EMAIL_BYTES: usize = 254;

/// The email as it is stored: trimmed and lowercased. `Err` names what is wrong.
pub fn email(raw: &str) -> Result<String, &'static str> {
    let e = raw.trim().to_lowercase();
    if e.is_empty() {
        return Err("Enter an email address.");
    }
    if e.len() > MAX_EMAIL_BYTES {
        return Err("That email address is too long.");
    }
    let Some((local, domain)) = e.split_once('@') else {
        return Err("Enter a valid email address.");
    };
    let bad_char = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | ',' | ';' | '\\');
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
        || e.chars().any(bad_char)
    {
        return Err("Enter a valid email address.");
    }
    Ok(e)
}

/// A new password: at least [`MIN_PASSWORD_CHARS`] characters, at most [`MAX_PASSWORD_BYTES`] bytes.
pub fn password(p: &str) -> Result<(), &'static str> {
    if p.chars().count() < MIN_PASSWORD_CHARS {
        return Err("The password must be at least 8 characters.");
    }
    if p.len() > MAX_PASSWORD_BYTES {
        return Err("The password is too long.");
    }
    Ok(())
}

/// The display name as it is stored: trimmed, control characters refused, 1 to [`MAX_NAME_CHARS`]
/// characters.
pub fn display_name(raw: &str) -> Result<String, &'static str> {
    let n = raw.trim();
    if n.is_empty() {
        return Err("Enter a display name.");
    }
    if n.chars().count() > MAX_NAME_CHARS {
        return Err("The display name is too long.");
    }
    if n.chars().any(char::is_control) {
        return Err("The display name can't contain control characters.");
    }
    Ok(n.to_string())
}

/// Initials from a display name: the first letter of the first and the last word, uppercased.
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let first = |w: Option<&&str>| w.and_then(|w| w.chars().find(|c| c.is_alphanumeric()));
    let mut out = String::new();
    out.extend(first(words.first()).into_iter().flat_map(char::to_uppercase));
    if words.len() > 1 {
        out.extend(first(words.last()).into_iter().flat_map(char::to_uppercase));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails_are_normalised_and_checked() {
        assert_eq!(email("  Ada@Example.COM ").as_deref(), Ok("ada@example.com"));
        for bad in ["", "   ", "ada", "@example.com", "ada@", "a@b@c", "ada@.example", "ada@example.", "a b@example.com", "ada@ex..com"] {
            assert!(email(bad).is_err(), "{bad:?} should be refused");
        }
        assert!(email(&format!("{}@example.com", "a".repeat(300))).is_err());
    }

    #[test]
    fn passwords_have_a_floor_and_a_ceiling() {
        assert!(password("1234567").is_err());
        assert!(password("12345678").is_ok());
        // Counted in characters, not bytes.
        assert!(password("ééééééé").is_err());
        assert!(password(&"x".repeat(MAX_PASSWORD_BYTES + 1)).is_err());
    }

    #[test]
    fn display_names_are_trimmed_and_bounded() {
        assert_eq!(display_name("  Ada Lovelace ").as_deref(), Ok("Ada Lovelace"));
        assert!(display_name("  ").is_err());
        assert!(display_name("a\u{7}b").is_err());
        assert!(display_name(&"n".repeat(MAX_NAME_CHARS + 1)).is_err());
    }

    #[test]
    fn initials_take_the_first_and_last_words() {
        assert_eq!(initials("ada king lovelace"), "AL");
        assert_eq!(initials("Ada"), "A");
        assert_eq!(initials("  "), "");
    }
}
