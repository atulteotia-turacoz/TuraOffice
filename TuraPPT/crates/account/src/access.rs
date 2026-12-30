//! Whether TuraPPT may be used now: the desktop app works only for a signed-in account that may use
//! TuraPPT, and keeps working without a connection for [`OFFLINE_GRACE_SECS`] after the server last
//! said yes. [`decide`] is the whole rule, without a clock, a network or a keychain of its own, so
//! it is tested on its own; the engine gives it the stored session, the time and the server's
//! answer, and keeps what it decides.

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{APP, Error, Token, User};

/// How long TuraPPT keeps working without reaching the server after its last successful check:
/// seven days.
pub const OFFLINE_GRACE_SECS: i64 = 7 * 24 * 60 * 60;
/// One day, in seconds.
const DAY_SECS: i64 = 24 * 60 * 60;

/// The last time the server said this account may use TuraPPT, and whose account it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Verified {
    pub user_id: i64,
    pub email: String,
    /// The name shown while offline.
    #[serde(default)]
    pub display_name: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
}

impl Verified {
    /// `user` checked at `at`.
    pub fn of(user: &User, at: i64) -> Verified {
        Verified { user_id: user.id, email: user.email.clone(), display_name: user.display_name.clone(), at }
    }

    /// The user as the app shows it while offline: who it was, with no role or apps beyond TuraPPT.
    pub fn offline_user(&self) -> User {
        let name = if self.display_name.trim().is_empty() { self.email.clone() } else { self.display_name.clone() };
        User {
            id: self.user_id,
            email: self.email.clone(),
            initials: initials(&name),
            display_name: name,
            is_admin: false,
            role: crate::Role::User,
            apps: vec![APP.to_string()],
            disabled: false,
            online_resources: None,
        }
    }
}

/// Initials from a name as the account server makes them: the first letter of the first and the
/// last word, uppercased. Offline, comments are signed with the same initials as online.
fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let first = |w: Option<&&str>| w.and_then(|w| w.chars().find(|c| c.is_alphanumeric()));
    let mut out: String = first(words.first()).into_iter().flat_map(char::to_uppercase).collect();
    if words.len() > 1 {
        out.extend(first(words.last()).into_iter().flat_map(char::to_uppercase));
    }
    out
}

/// What the keychain keeps for one server: the session token and, once the server confirmed it,
/// when and for whom. `Debug` hides the token.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredSession {
    pub token: Token,
    /// `None`: never confirmed (an entry from before this rule): the server has to be asked.
    pub verified: Option<Verified>,
}

impl std::fmt::Debug for StoredSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredSession").field("token", &self.token).field("verified", &self.verified).finish()
    }
}

#[derive(Serialize, Deserialize)]
struct Encoded {
    /// The format: 2. (Version 1 was the bare token.)
    v: u32,
    token: String,
    #[serde(default)]
    verified: Option<Verified>,
}

impl StoredSession {
    pub fn new(token: Token, verified: Option<Verified>) -> StoredSession {
        StoredSession { token, verified }
    }

    /// The text kept in the keychain (wiped from memory when dropped).
    pub fn encode(&self) -> Zeroizing<String> {
        let encoded = Encoded { v: 2, token: self.token.expose().to_string(), verified: self.verified.clone() };
        let text = Zeroizing::new(serde_json::to_string(&encoded).unwrap_or_default());
        // The copy of the token in `encoded` is wiped too.
        let _ = Zeroizing::new(encoded.token);
        text
    }

    /// Reads what [`encode`](Self::encode) wrote, or an older entry that is the bare token (never
    /// confirmed). `None` for an empty entry.
    pub fn decode(text: &str) -> Option<StoredSession> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if text.starts_with('{') {
            if let Ok(e) = serde_json::from_str::<Encoded>(text) {
                let token = Zeroizing::new(e.token);
                return (!token.is_empty()).then(|| StoredSession { token: Token::new(token.as_str()), verified: e.verified });
            }
            return None;
        }
        Some(StoredSession { token: Token::new(text), verified: None })
    }
}

/// Why the server refused the session for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The session ended or the token is not valid (the server also answers this for a disabled
    /// account).
    SessionEnded,
    /// The account may not use TuraPPT.
    NoAppAccess,
    /// The account is disabled.
    Disabled,
    /// Another refusal, with the server's message.
    Other(String),
}

impl Refusal {
    /// An English sentence, the key the UI translates.
    pub fn message(&self) -> String {
        match self {
            Refusal::SessionEnded => "Your session has ended. Sign in again to keep using TuraPPT.".into(),
            Refusal::NoAppAccess => crate::NO_APP_ACCESS.into(),
            Refusal::Disabled => "This account is disabled. Ask an administrator.".into(),
            Refusal::Other(m) => m.clone(),
        }
    }

    /// A short name for automation: `sessionEnded`, `noAppAccess`, `disabled` or `refused`.
    pub fn kind(&self) -> &'static str {
        match self {
            Refusal::SessionEnded => "sessionEnded",
            Refusal::NoAppAccess => "noAppAccess",
            Refusal::Disabled => "disabled",
            Refusal::Other(_) => "refused",
        }
    }
}

/// What the server said when asked (`GET /v1/me`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// The account, as the server sees it now.
    Answered(User),
    /// A definite no.
    Refused(Refusal),
    /// No answer that means anything: no network, a timeout, a server error (5xx), too many requests.
    Unreachable,
}

impl Check {
    /// The check a `GET /v1/me` result amounts to.
    pub fn of(result: Result<User, Error>) -> Check {
        match result {
            Ok(user) => Check::Answered(user),
            Err(Error::NotSignedIn | Error::WrongLogin) => Check::Refused(Refusal::SessionEnded),
            Err(Error::NoAppAccess) => Check::Refused(Refusal::NoAppAccess),
            Err(Error::Rejected(m)) => Check::Refused(Refusal::Other(m)),
            Err(Error::BadInvite) => Check::Refused(Refusal::Other(crate::BAD_INVITE.into())),
            Err(Error::Unreachable(_) | Error::Timeout | Error::Server(_) | Error::RateLimited(_) | Error::Invalid(_) | Error::Unavailable) => {
                Check::Unreachable
            }
        }
    }
}

/// Why TuraPPT can't be used now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// Nobody is signed in.
    NoSession,
    /// The server refused the session.
    Refused(Refusal),
    /// The server can't be reached and this sign-in was never confirmed.
    NeverVerified,
    /// The server can't be reached and the last confirmation is older than seven days (or later
    /// than now: the clock went back).
    OfflineTooLong,
}

impl Blocked {
    /// An English sentence, the key the UI translates.
    pub fn message(&self) -> String {
        match self {
            Blocked::NoSession => "Sign in to use TuraPPT.".into(),
            Blocked::Refused(r) => r.message(),
            Blocked::NeverVerified => "Connect to the internet to sign in to TuraPPT.".into(),
            Blocked::OfflineTooLong => "Connect to the internet to sign in to TuraPPT. The last check was more than 7 days ago.".into(),
        }
    }

    /// A short name for automation.
    pub fn kind(&self) -> &'static str {
        match self {
            Blocked::NoSession => "signedOut",
            Blocked::Refused(r) => r.kind(),
            Blocked::NeverVerified => "neverVerified",
            Blocked::OfflineTooLong => "offlineTooLong",
        }
    }
}

/// Whether TuraPPT may be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Access {
    /// The server said yes just now.
    Granted,
    /// The server can't be reached; the last yes is recent enough. `days_left` is 1 to 7: the
    /// whole or started days until the seven days are up.
    OfflineGrace {
        days_left: u32,
    },
    Blocked(Blocked),
}

impl Access {
    /// Whether the app may be used (granted, or offline within the seven days).
    pub fn is_open(&self) -> bool {
        !matches!(self, Access::Blocked(_))
    }
}

/// What [`decide`] found, and what to keep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub access: Access,
    /// Store this as the session's confirmation (only when [`Access::Granted`]).
    pub record: Option<Verified>,
    /// Forget the stored session: the server refused it.
    pub clear_session: bool,
}

/// The rule. `stored` is the session kept for the server (`None`: nobody signed in); `expected`
/// the account this run already knows is signed in, if any (a recheck); `now` seconds since 1970
/// UTC; `check` what the server answered (ignored without a session: nothing is asked).
///
/// * The server answered with an account that may use TuraPPT: [`Access::Granted`], and the
///   confirmation `now` is recorded.
/// * The server refused (an ended or invalid session, an account without TuraPPT, a disabled
///   account): blocked, and the stored session is forgotten.
/// * The server can't be reached: offline use is allowed when the session was confirmed less than
///   seven days ago for the same account. A confirmation later than `now` (the clock went back)
///   counts as expired, not as time left.
pub fn decide(stored: Option<&StoredSession>, expected: Option<i64>, now: i64, check: &Check) -> Decision {
    let blocked = |b: Blocked, clear: bool| Decision { access: Access::Blocked(b), record: None, clear_session: clear };
    let Some(stored) = stored else { return blocked(Blocked::NoSession, false) };
    match check {
        Check::Answered(user) if user.disabled => blocked(Blocked::Refused(Refusal::Disabled), true),
        Check::Answered(user) if !user.apps.iter().any(|a| a == APP) => blocked(Blocked::Refused(Refusal::NoAppAccess), true),
        Check::Answered(user) => Decision { access: Access::Granted, record: Some(Verified::of(user, now)), clear_session: false },
        Check::Refused(r) => blocked(Blocked::Refused(r.clone()), true),
        Check::Unreachable => {
            let Some(v) = &stored.verified else { return blocked(Blocked::NeverVerified, false) };
            if expected.is_some_and(|id| id != v.user_id) {
                // Confirmed for another account than the one signed in: no grace for this one.
                return blocked(Blocked::NeverVerified, false);
            }
            let age = now.saturating_sub(v.at);
            if v.at > now || age >= OFFLINE_GRACE_SECS {
                return blocked(Blocked::OfflineTooLong, false);
            }
            let left = OFFLINE_GRACE_SECS - age;
            let days_left = u32::try_from((left + DAY_SECS - 1) / DAY_SECS).unwrap_or(1).clamp(1, 7);
            Decision { access: Access::OfflineGrace { days_left }, record: None, clear_session: false }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::Role;

    const NOW: i64 = 1_800_000_000;

    fn user(apps: &[&str]) -> User {
        User {
            id: 7,
            email: "ada@example.com".into(),
            display_name: "Ada Lovelace".into(),
            initials: "AL".into(),
            is_admin: false,
            role: Role::User,
            apps: apps.iter().map(|a| (*a).to_string()).collect(),
            disabled: false,
            online_resources: None,
        }
    }

    fn stored(verified_at: Option<i64>) -> StoredSession {
        StoredSession::new(Token::new("tok"), verified_at.map(|at| Verified::of(&user(&["turappt"]), at)))
    }

    #[test]
    fn a_yes_from_the_server_grants_and_is_recorded() {
        let d = decide(Some(&stored(None)), None, NOW, &Check::Answered(user(&["turaword", "turappt"])));
        assert_eq!(d.access, Access::Granted);
        assert_eq!(d.record.as_ref().map(|v| (v.user_id, v.at, v.email.as_str())), Some((7, NOW, "ada@example.com")));
        assert!(!d.clear_session);
    }

    #[test]
    fn no_session_is_blocked_whatever_the_server() {
        for check in [Check::Answered(user(&["turappt"])), Check::Unreachable] {
            let d = decide(None, None, NOW, &check);
            assert_eq!(d.access, Access::Blocked(Blocked::NoSession));
            assert!(!d.clear_session && d.record.is_none());
        }
    }

    #[test]
    fn every_refusal_blocks_and_forgets_the_session() {
        for (check, want) in [
            (Check::of(Err(Error::NotSignedIn)), Refusal::SessionEnded),
            (Check::of(Err(Error::NoAppAccess)), Refusal::NoAppAccess),
            (Check::of(Err(Error::Rejected("Forbidden".into()))), Refusal::Other("Forbidden".into())),
            (Check::Answered(user(&["turaword"])), Refusal::NoAppAccess),
            (Check::Answered(user(&[])), Refusal::NoAppAccess),
            (Check::Answered(User { disabled: true, ..user(&["turappt"]) }), Refusal::Disabled),
        ] {
            let d = decide(Some(&stored(Some(NOW - 60))), Some(7), NOW, &check);
            assert_eq!(d.access, Access::Blocked(Blocked::Refused(want.clone())), "{check:?}");
            assert!(d.clear_session, "{check:?}");
            assert!(d.record.is_none());
            assert!(!Blocked::Refused(want).message().is_empty());
        }
    }

    #[test]
    fn network_failures_and_server_errors_are_unreachable() {
        for e in [
            Error::Unreachable("refused".into()),
            Error::Timeout,
            Error::Server("The account server answered with status 503.".into()),
            Error::RateLimited("slow down".into()),
        ] {
            assert_eq!(Check::of(Err(e)), Check::Unreachable);
        }
    }

    #[test]
    fn offline_grace_lasts_seven_days_to_the_second() {
        let unreachable = Check::Unreachable;
        // Just inside: one second left.
        let d = decide(Some(&stored(Some(NOW - OFFLINE_GRACE_SECS + 1))), None, NOW, &unreachable);
        assert_eq!(d.access, Access::OfflineGrace { days_left: 1 });
        assert!(!d.clear_session && d.record.is_none());
        // Exactly seven days: over.
        let d = decide(Some(&stored(Some(NOW - OFFLINE_GRACE_SECS))), None, NOW, &unreachable);
        assert_eq!(d.access, Access::Blocked(Blocked::OfflineTooLong));
        assert!(!d.clear_session, "an expired grace keeps the session: the server may still say yes");
        assert!(Blocked::OfflineTooLong.message().contains("more than 7 days"));
        // Checked just now: seven days left; a day and a second ago: six started days.
        assert_eq!(decide(Some(&stored(Some(NOW))), None, NOW, &unreachable).access, Access::OfflineGrace { days_left: 7 });
        assert_eq!(decide(Some(&stored(Some(NOW - DAY_SECS - 1))), None, NOW, &unreachable).access, Access::OfflineGrace { days_left: 6 });
    }

    #[test]
    fn a_clock_that_went_back_is_no_grace() {
        let d = decide(Some(&stored(Some(NOW + 3600))), None, NOW, &Check::Unreachable);
        assert_eq!(d.access, Access::Blocked(Blocked::OfflineTooLong));
    }

    #[test]
    fn grace_needs_a_confirmation_for_the_same_account() {
        let d = decide(Some(&stored(None)), None, NOW, &Check::Unreachable);
        assert_eq!(d.access, Access::Blocked(Blocked::NeverVerified));
        let d = decide(Some(&stored(Some(NOW - 60))), Some(8), NOW, &Check::Unreachable);
        assert_eq!(d.access, Access::Blocked(Blocked::NeverVerified));
        let d = decide(Some(&stored(Some(NOW - 60))), Some(7), NOW, &Check::Unreachable);
        assert!(d.access.is_open());
    }

    #[test]
    fn stored_sessions_round_trip_and_old_entries_read_as_unconfirmed() {
        let s = stored(Some(NOW));
        let text = s.encode();
        assert_eq!(StoredSession::decode(&text), Some(s.clone()));
        assert!(!format!("{s:?}").contains("tok\""), "Debug hides the token");
        // An entry from before: the bare token.
        let old = StoredSession::decode("fake-token-12").unwrap();
        assert_eq!(old.token.expose(), "fake-token-12");
        assert_eq!(old.verified, None);
        assert_eq!(StoredSession::decode(""), None);
        assert_eq!(StoredSession::decode("{not json"), None);
    }

    #[test]
    fn the_offline_user_is_who_was_confirmed() {
        let u = Verified::of(&user(&["turappt"]), NOW).offline_user();
        assert_eq!((u.id, u.email.as_str(), u.display_name.as_str()), (7, "ada@example.com", "Ada Lovelace"));
        assert_eq!(u.role, Role::User);
        // The initials the server gives the same name, so comments signed offline match.
        assert_eq!(u.initials, "AL");
        assert_eq!(super::initials("ada king lovelace"), "AL");
        assert_eq!(super::initials("Ada"), "A");
        assert_eq!(super::initials("  "), "");
    }
}
