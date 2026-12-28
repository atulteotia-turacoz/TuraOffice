//! What can go wrong. The messages are English sentences the apps use as translation keys.

/// Why signing in, refreshing or a request failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The person cancelled, or the app stopped the attempt.
    Cancelled,
    /// The browser didn't come back in time.
    TimedOut,
    /// The person declined in the browser (`error=access_denied`).
    Denied,
    /// The callback's `state` (or `iss`) wasn't this attempt's: the answer is ignored.
    StateMismatch,
    /// A new registration came back without an issued client id.
    RegistrationIncomplete,
    /// The callback named another client than the one being signed in again.
    ClientMismatch,
    /// Signed in, but the grant doesn't include ChatGPT plan usage.
    NoPlanScope,
    /// The ID token failed a check (signature, issuer, audience, expiry, nonce, identity).
    IdToken(String),
    /// No ChatGPT account is signed in on this computer.
    NotSignedIn,
    /// The session ended (a refresh token that can't be used, `invalid_grant`, a confirmed
    /// disconnection): sign in again.
    SignInAgain,
    /// The OAuth client is wrong (`invalid_client`).
    InvalidClient,
    /// `subscription_sharing_usage_limit_exceeded`.
    UsageLimit,
    /// `subscription_sharing_user_not_eligible`.
    NotEligible,
    /// `subscription_sharing_route_not_supported`.
    RouteNotSupported,
    /// `subscription_sharing_unsupported_capability`, with `error.param`.
    UnsupportedCapability(String),
    /// The signed identity or permission was refused (401, `chatpass_v2_*`); the diagnostic text.
    Unauthorized(String),
    /// Usage, routing or account information can't be checked now (503); try again later.
    TemporarilyUnavailable,
    /// The answer stopped early (`response.incomplete`); the reason.
    Incomplete(String),
    /// The stream ended without `response.completed`.
    NoCompletion,
    /// Another failure OpenAI reported: its status (0 inside a stream), code and message.
    Failed { status: u16, code: String, message: String },
    /// No connection, or no answer in time.
    Network(String),
    /// The token file couldn't be read or written.
    Storage(String),
    /// An answer that doesn't follow the protocol.
    Protocol(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Cancelled => f.write_str("Sign-in was cancelled."),
            Error::TimedOut => f.write_str("The browser didn't finish signing in. Try again."),
            Error::Denied => f.write_str("Access was declined in the browser, so ChatGPT isn't connected."),
            Error::StateMismatch => f.write_str("The sign-in answer didn't match this attempt and was ignored. Try again."),
            Error::RegistrationIncomplete => f.write_str("ChatGPT didn't finish registering this app. Try again."),
            Error::ClientMismatch => f.write_str("The sign-in answer was for another registration and was ignored. Try again."),
            Error::NoPlanScope => {
                f.write_str("You're signed in, but using your ChatGPT plan in this app wasn't allowed. Continue with ChatGPT again and allow it.")
            }
            Error::IdToken(m) => write!(f, "ChatGPT's sign-in answer failed a check: {m}"),
            Error::NotSignedIn => f.write_str("Continue with ChatGPT to use your ChatGPT plan."),
            Error::SignInAgain => f.write_str("Your ChatGPT session has ended. Continue with ChatGPT to sign in again."),
            Error::InvalidClient => f.write_str("ChatGPT refused this app's registration. Sign out and continue with ChatGPT again."),
            Error::UsageLimit => f.write_str("Usage limit reached. Review your ChatGPT plan or this app's limit in ChatGPT settings."),
            Error::NotEligible => f.write_str(
                "Your ChatGPT plan can't be used in this app. It needs ChatGPT Go, Plus, Pro or Business (a Business workspace admin must allow it).",
            ),
            Error::RouteNotSupported => f.write_str("ChatGPT plan usage doesn't support this request."),
            Error::UnsupportedCapability(p) if p.is_empty() => f.write_str("ChatGPT plan usage doesn't support part of this request."),
            Error::UnsupportedCapability(p) => write!(f, "ChatGPT plan usage doesn't support part of this request ({p})."),
            Error::Unauthorized(m) if m.is_empty() => f.write_str("ChatGPT refused the request for this account."),
            Error::Unauthorized(m) => write!(f, "ChatGPT refused the request for this account: {m}"),
            Error::TemporarilyUnavailable => f.write_str("ChatGPT plan usage is unavailable right now. Try again later."),
            Error::Incomplete(r) if r.is_empty() => f.write_str("ChatGPT stopped before the answer was complete."),
            Error::Incomplete(r) => write!(f, "ChatGPT stopped before the answer was complete ({r})."),
            Error::NoCompletion => f.write_str("The answer from ChatGPT ended before it was complete. Try again."),
            Error::Failed { message, .. } if !message.is_empty() => write!(f, "ChatGPT couldn't answer: {message}"),
            Error::Failed { status, code, .. } if !code.is_empty() => write!(f, "ChatGPT couldn't answer ({code}, status {status})."),
            Error::Failed { status, .. } => write!(f, "ChatGPT couldn't answer (status {status})."),
            Error::Network(_) => f.write_str("Can't reach ChatGPT. Check the connection and try again."),
            Error::Storage(m) => write!(f, "The ChatGPT sign-in couldn't be saved on this computer: {m}"),
            Error::Protocol(m) => write!(f, "ChatGPT answered something unexpected: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl Error {
    /// A stable short name for scripts.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Cancelled => "cancelled",
            Error::TimedOut => "timed_out",
            Error::Denied => "access_denied",
            Error::StateMismatch => "state_mismatch",
            Error::RegistrationIncomplete => "registration_incomplete",
            Error::ClientMismatch => "client_mismatch",
            Error::NoPlanScope => "plan_not_allowed",
            Error::IdToken(_) => "id_token_invalid",
            Error::NotSignedIn => "chatgpt_not_signed_in",
            Error::SignInAgain => "invalid_grant",
            Error::InvalidClient => "invalid_client",
            Error::UsageLimit => "subscription_sharing_usage_limit_exceeded",
            Error::NotEligible => "subscription_sharing_user_not_eligible",
            Error::RouteNotSupported => "subscription_sharing_route_not_supported",
            Error::UnsupportedCapability(_) => "subscription_sharing_unsupported_capability",
            Error::Unauthorized(_) => "unauthorized",
            Error::TemporarilyUnavailable => "temporarily_unavailable",
            Error::Incomplete(_) => "incomplete",
            Error::NoCompletion => "no_completion",
            Error::Failed { .. } => "failed",
            Error::Network(_) => "network",
            Error::Storage(_) => "storage",
            Error::Protocol(_) => "protocol",
        }
    }

    /// The person must sign in (again) before the plan can be used.
    pub fn needs_sign_in(&self) -> bool {
        matches!(self, Error::NotSignedIn | Error::SignInAgain | Error::NoPlanScope | Error::InvalidClient)
    }

    /// The error from a Responses error object: `code`, `message`, `param`, with the HTTP status
    /// (0 inside a stream).
    pub(crate) fn from_api(status: u16, code: &str, message: &str, param: &str) -> Error {
        match code {
            "subscription_sharing_usage_limit_exceeded" => Error::UsageLimit,
            "subscription_sharing_user_not_eligible" => Error::NotEligible,
            "subscription_sharing_route_not_supported" => Error::RouteNotSupported,
            "subscription_sharing_unsupported_capability" => Error::UnsupportedCapability(param.into()),
            "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable" => Error::TemporarilyUnavailable,
            "subscription_sharing_invalid_user" | "chatpass_v2_scope_not_authorized" | "chatpass_v2_invalid_authorization_context" => {
                Error::Unauthorized(short(message))
            }
            _ => match status {
                429 if code.is_empty() => Error::Failed { status, code: "rate_limited".into(), message: short(message) },
                503 => Error::TemporarilyUnavailable,
                401 => Error::Unauthorized(short(message)),
                _ => Error::Failed { status, code: code.into(), message: short(message) },
            },
        }
    }
}

/// At most 300 characters of a message from the network.
pub(crate) fn short(m: &str) -> String {
    m.chars().filter(|c| !c.is_control()).take(300).collect()
}
