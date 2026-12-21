//! Whether TuraWord may be used now: the sign-in rule of the desktop app.
//!
//! The desktop app works only for an account the server lets use TuraWord, and keeps working
//! without a connection for [`OFFLINE_DAYS`] days after the server last said so. [`decide`] is the
//! whole rule, with no input or output of its own: the caller reads the [`SessionRecord`] from the
//! keychain, asks the server (`GET /v1/me`, turned into a [`Check`]) and does what the
//! [`Decision`] says (keep the new check time, or forget the session).

use chrono::{DateTime, TimeDelta, Utc};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::{APP_ID, Error, Token, User};

/// How many days the app keeps working after the server last confirmed the account.
pub const OFFLINE_DAYS: i64 = 7;

/// A sign-in kept between runs: the token, whose account it is and when the server last
/// confirmed that account may use TuraWord. `None` fields come from a keychain entry written
/// before the check time was kept: such a session has to be confirmed by the server once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRecord {
    pub token: Token,
    pub user_id: Option<i64>,
    pub email: Option<String>,
    pub last_verified: Option<DateTime<Utc>>,
}

impl SessionRecord {
    /// A session the server has not confirmed yet.
    pub fn unverified(token: Token) -> SessionRecord {
        SessionRecord { token, user_id: None, email: None, last_verified: None }
    }

    /// A session the server confirmed for `user` at `at`.
    pub fn verified(token: Token, user: &User, at: DateTime<Utc>) -> SessionRecord {
        SessionRecord { token, user_id: Some(user.id), email: Some(user.email.clone()), last_verified: Some(at) }
    }

    /// The text kept in the keychain: a JSON object. Wiped from memory when dropped.
    pub fn encode(&self) -> Zeroizing<String> {
        let v = json!({
            "v": 2,
            "token": self.token.expose(),
            "userId": self.user_id,
            "email": self.email,
            "lastVerified": self.last_verified.map(|t| t.timestamp()),
        });
        Zeroizing::new(v.to_string())
    }

    /// Reads what [`SessionRecord::encode`] wrote, or an older entry that is the bare token.
    /// `None` only for an empty entry.
    pub fn decode(text: &str) -> Option<SessionRecord> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if text.starts_with('{')
            && let Ok(v) = serde_json::from_str::<Value>(text)
        {
            let token = v.get("token").and_then(Value::as_str).filter(|t| !t.is_empty())?;
            return Some(SessionRecord {
                token: Token::new(token),
                user_id: v.get("userId").and_then(Value::as_i64),
                email: v.get("email").and_then(Value::as_str).map(str::to_string),
                last_verified: v.get("lastVerified").and_then(Value::as_i64).and_then(|s| DateTime::from_timestamp(s, 0)),
            });
        }
        Some(SessionRecord::unverified(Token::new(text)))
    }
}

/// Why the server refuses the session for TuraWord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The token is unknown or expired (or the account was disabled, which ends its sessions).
    SessionEnded,
    /// The account may not use TuraWord.
    NoAccess,
    /// The account is disabled.
    Disabled,
}

/// What asking the server about a session found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// The account may use TuraWord.
    Verified(User),
    /// The server definitely refused.
    Refused(Refusal),
    /// No answer that decides anything: no connection, a timeout, a server error.
    Unverified,
}

impl Check {
    /// What a `GET /v1/me` (or a sign-in) answered.
    pub fn from_answer(answer: Result<User, Error>) -> Check {
        match answer {
            Ok(u) if u.disabled => Check::Refused(Refusal::Disabled),
            Ok(u) if !u.may_use(APP_ID) => Check::Refused(Refusal::NoAccess),
            Ok(u) => Check::Verified(u),
            Err(Error::NotSignedIn | Error::WrongLogin) => Check::Refused(Refusal::SessionEnded),
            Err(Error::NoAccess(_)) => Check::Refused(Refusal::NoAccess),
            Err(Error::Disabled(_)) => Check::Refused(Refusal::Disabled),
            Err(_) => Check::Unverified,
        }
    }
}

/// Why TuraWord can't be used now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// Nobody is signed in.
    NoSession,
    /// The server ended the session.
    SessionEnded,
    /// The account may not use TuraWord.
    NoAccess,
    /// The account is disabled.
    Disabled,
    /// The server can't be reached and has never confirmed this session.
    NeverVerified,
    /// The server can't be reached and last confirmed the account more than [`OFFLINE_DAYS`] ago
    /// (or at a time after now, which a changed clock can't make count).
    OfflineTooLong,
}

impl Blocked {
    /// The English message (a key the interface translates).
    pub fn message(self) -> &'static str {
        match self {
            Blocked::NoSession => "Sign in to use TuraWord.",
            Blocked::SessionEnded => "Your session has ended. Sign in again to use TuraWord.",
            Blocked::NoAccess => "Your account can't use TuraWord. Ask an administrator for access.",
            Blocked::Disabled => "This account is disabled. Ask the account server's administrator.",
            Blocked::NeverVerified => "Connect to the internet to sign in to TuraWord.",
            Blocked::OfflineTooLong => "Connect to the internet to sign in to TuraWord. The last check was more than 7 days ago.",
        }
    }

    /// A stable name for automation.
    pub fn kind(self) -> &'static str {
        match self {
            Blocked::NoSession => "noSession",
            Blocked::SessionEnded => "sessionEnded",
            Blocked::NoAccess => "noAccess",
            Blocked::Disabled => "disabled",
            Blocked::NeverVerified => "neverVerified",
            Blocked::OfflineTooLong => "offlineTooLong",
        }
    }
}

impl From<Refusal> for Blocked {
    fn from(r: Refusal) -> Blocked {
        match r {
            Refusal::SessionEnded => Blocked::SessionEnded,
            Refusal::NoAccess => Blocked::NoAccess,
            Refusal::Disabled => Blocked::Disabled,
        }
    }
}

/// Whether TuraWord may be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// The server confirmed the account just now.
    Granted,
    /// The server can't be reached; the last confirmation is recent enough.
    OfflineGrace {
        days_left: u32,
    },
    Blocked(Blocked),
}

impl Access {
    /// TuraWord may be used.
    pub fn allows(self) -> bool {
        matches!(self, Access::Granted | Access::OfflineGrace { .. })
    }
}

/// What [`decide`] found and what to do about the stored session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub access: Access,
    /// Keep this as the session's check time (with the user the server named).
    pub verified_at: Option<DateTime<Utc>>,
    /// Forget the stored session: the server refused it.
    pub clear_session: bool,
}

/// The sign-in rule. `stored` is the kept session (none: nobody signed in), `now` the current
/// time and `check` what the server said about `stored` (ignored when there is none).
pub fn decide(stored: Option<&SessionRecord>, now: DateTime<Utc>, check: &Check) -> Decision {
    let blocked = |b: Blocked, clear: bool| Decision { access: Access::Blocked(b), verified_at: None, clear_session: clear };
    let Some(stored) = stored else { return blocked(Blocked::NoSession, false) };
    match check {
        Check::Verified(_) => Decision { access: Access::Granted, verified_at: Some(now), clear_session: false },
        Check::Refused(r) => blocked((*r).into(), true),
        Check::Unverified => {
            let (Some(at), Some(_)) = (stored.last_verified, stored.user_id) else { return blocked(Blocked::NeverVerified, false) };
            let window = TimeDelta::days(OFFLINE_DAYS);
            let elapsed = now - at;
            if at > now || elapsed >= window {
                return blocked(Blocked::OfflineTooLong, false);
            }
            // Whole days left, a part day counting as one: "within 1 day" until the very end.
            let left = window - elapsed;
            let days = if left > TimeDelta::days(left.num_days()) { left.num_days() + 1 } else { left.num_days() };
            Decision { access: Access::OfflineGrace { days_left: u32::try_from(days).unwrap_or(1) }, verified_at: None, clear_session: false }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(apps: &[&str], disabled: bool) -> User {
        User {
            id: 7,
            email: "ada@example.com".into(),
            display_name: "Ada".into(),
            initials: "A".into(),
            is_admin: false,
            role: "user".into(),
            apps: apps.iter().map(|a| a.to_string()).collect(),
            disabled,
        }
    }

    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap()
    }

    fn checked(ago: TimeDelta) -> SessionRecord {
        SessionRecord::verified(Token::new("t"), &user(&["turaword"], false), now() - ago)
    }

    #[test]
    fn no_session_is_blocked_whatever_the_server_says() {
        let d = decide(None, now(), &Check::Verified(user(&["turaword"], false)));
        assert_eq!(d.access, Access::Blocked(Blocked::NoSession));
        assert!(!d.clear_session && d.verified_at.is_none());
    }

    #[test]
    fn a_confirmed_account_is_granted_and_the_time_kept() {
        let d = decide(Some(&checked(TimeDelta::days(30))), now(), &Check::Verified(user(&["turaword"], false)));
        assert_eq!(d.access, Access::Granted);
        assert_eq!(d.verified_at, Some(now()));
        assert!(!d.clear_session);
    }

    #[test]
    fn every_refusal_blocks_and_forgets_the_session() {
        let s = checked(TimeDelta::hours(1));
        for (check, why) in [
            (Check::from_answer(Err(Error::NotSignedIn)), Blocked::SessionEnded),
            (Check::from_answer(Err(Error::NoAccess("no".into()))), Blocked::NoAccess),
            (Check::from_answer(Err(Error::Disabled("off".into()))), Blocked::Disabled),
            (Check::from_answer(Ok(user(&["turappt"], false))), Blocked::NoAccess),
            (Check::from_answer(Ok(user(&[], false))), Blocked::NoAccess),
            (Check::from_answer(Ok(user(&["turaword"], true))), Blocked::Disabled),
        ] {
            let d = decide(Some(&s), now(), &check);
            assert_eq!(d.access, Access::Blocked(why), "{check:?}");
            assert!(d.clear_session, "{check:?}");
            assert!(d.verified_at.is_none());
        }
    }

    #[test]
    fn no_answer_is_never_a_refusal() {
        for e in [Error::Unreachable("x".into()), Error::Timeout, Error::Server("500".into()), Error::RateLimited("slow".into())] {
            assert_eq!(Check::from_answer(Err(e)), Check::Unverified);
        }
    }

    #[test]
    fn offline_the_app_works_for_seven_days_after_the_last_check() {
        let just_inside = TimeDelta::days(OFFLINE_DAYS) - TimeDelta::seconds(1);
        let d = decide(Some(&checked(just_inside)), now(), &Check::Unverified);
        assert_eq!(d.access, Access::OfflineGrace { days_left: 1 });
        assert!(!d.clear_session && d.verified_at.is_none());
        for over in [TimeDelta::days(OFFLINE_DAYS), TimeDelta::days(OFFLINE_DAYS) + TimeDelta::seconds(1)] {
            let d = decide(Some(&checked(over)), now(), &Check::Unverified);
            assert_eq!(d.access, Access::Blocked(Blocked::OfflineTooLong));
            assert!(!d.clear_session, "a session that can't be checked is kept for when the server is back");
        }
        // A check a moment ago leaves all seven days; the count goes down as time passes.
        let fresh = decide(Some(&checked(TimeDelta::minutes(1))), now(), &Check::Unverified).access;
        let older = decide(Some(&checked(TimeDelta::days(3))), now(), &Check::Unverified).access;
        assert_eq!(fresh, Access::OfflineGrace { days_left: 7 });
        assert_eq!(older, Access::OfflineGrace { days_left: 4 });
    }

    #[test]
    fn a_check_time_in_the_future_does_not_count() {
        let d = decide(Some(&checked(-TimeDelta::hours(1))), now(), &Check::Unverified);
        assert_eq!(d.access, Access::Blocked(Blocked::OfflineTooLong));
    }

    #[test]
    fn a_session_never_confirmed_needs_the_server() {
        let d = decide(Some(&SessionRecord::unverified(Token::new("t"))), now(), &Check::Unverified);
        assert_eq!(d.access, Access::Blocked(Blocked::NeverVerified));
    }

    #[test]
    fn records_round_trip_and_old_entries_still_read() {
        let r = checked(TimeDelta::hours(2));
        assert_eq!(SessionRecord::decode(&r.encode()), Some(r));
        let old = SessionRecord::decode("abc123-old-token").unwrap();
        assert_eq!(old.token.expose(), "abc123-old-token");
        assert!(old.last_verified.is_none() && old.user_id.is_none());
        assert_eq!(SessionRecord::decode(""), None);
        assert!(!format!("{:?}", SessionRecord::unverified(Token::new("very-secret"))).contains("very-secret"));
    }
}
