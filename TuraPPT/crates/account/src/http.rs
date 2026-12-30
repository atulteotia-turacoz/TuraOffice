//! The account server's API over HTTP(S), through ureq with rustls.

use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::{APP, AdminUser, Api, CreatedInvite, Error, Invite, NewInvite, Role, SignupMode, TIMEOUT, Token, User};

/// The largest answer read, in bytes.
const MAX_ANSWER: u64 = 256 * 1024;

const UNEXPECTED: &str = "The account server answered something unexpected.";

pub struct HttpApi {
    base: String,
    agent: ureq::Agent,
}

impl HttpApi {
    /// The API at `base`, an address [`crate::check_server`] accepted.
    pub fn new(base: &str) -> HttpApi {
        let builder = ureq::Agent::config_builder();
        // Plain http:// is only ever this computer ([`crate::check_server`]): never through a proxy.
        let builder = if base.starts_with("http://") { builder.proxy(None) } else { builder };
        let config = builder
            // Answers with an error status carry a message; read them rather than failing.
            .http_status_as_error(false)
            .timeout_global(Some(TIMEOUT))
            .timeout_connect(Some(TIMEOUT))
            // A redirect could send the password somewhere else.
            .max_redirects(0)
            .user_agent(concat!("TuraPPT/", env!("CARGO_PKG_VERSION")))
            .build();
        HttpApi { base: base.trim_end_matches('/').to_string(), agent: ureq::Agent::new_with_config(config) }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Sends a request and reads the answer: (status, JSON body or `null`).
    fn call(&self, method: &str, path: &str, token: Option<&Token>, body: Option<Value>) -> Result<(u16, Value), Error> {
        let url = self.url(path);
        // The header holds the token: wiped when dropped, like the token.
        let auth = token.map(|t| Zeroizing::new(format!("Bearer {}", t.expose())));
        let result = match (method, body) {
            ("GET", _) => {
                let mut r = self.agent.get(&url).header("Accept", "application/json");
                if let Some(a) = &auth {
                    r = r.header("Authorization", a.as_str());
                }
                r.call()
            }
            (m, body) => {
                let mut r = match m {
                    "PATCH" => self.agent.patch(&url),
                    _ => self.agent.post(&url),
                }
                .header("Accept", "application/json");
                if let Some(a) = &auth {
                    r = r.header("Authorization", a.as_str());
                }
                match body {
                    Some(b) => {
                        // The body may hold a password: wiped when dropped.
                        let text = Zeroizing::new(b.to_string());
                        r.header("Content-Type", "application/json").send(text.as_bytes())
                    }
                    None => r.send_empty(),
                }
            }
        };
        let mut resp = result.map_err(network)?;
        let status = resp.status().as_u16();
        let bytes = resp.body_mut().with_config().limit(MAX_ANSWER).read_to_vec().map_err(network)?;
        let value = if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) };
        Ok((status, value))
    }

    /// The call's JSON when it succeeded, else the error its status means. `login` tells a refused
    /// sign-in from an ended session.
    fn expect(&self, method: &str, path: &str, token: Option<&Token>, body: Option<Value>, login: bool) -> Result<Value, Error> {
        let (status, v) = self.call(method, path, token, body)?;
        error_of(status, &v, login).map_or(Ok(v), Err)
    }
}

/// The error an answer's status and body mean, or `None` for a success.
fn error_of(status: u16, v: &Value, login: bool) -> Option<Error> {
    let message = || v.get("error").and_then(Value::as_str).map(str::to_string);
    let code = v.get("code").and_then(Value::as_str);
    Some(match status {
        200..=299 => return None,
        401 if login => Error::WrongLogin,
        401 => Error::NotSignedIn,
        403 if code == Some("invalid_invite") => Error::BadInvite,
        403 if code == Some("no_app_access") => Error::NoAppAccess,
        429 => Error::RateLimited(message().unwrap_or_else(|| "Too many attempts. Wait a while and try again.".into())),
        400 | 403 | 404 | 409 | 413 | 422 => Error::Rejected(message().unwrap_or_else(|| "The account server refused the request.".into())),
        _ => Error::Server(message().unwrap_or_else(|| format!("The account server answered with status {status}."))),
    })
}

fn network(e: ureq::Error) -> Error {
    match e {
        ureq::Error::Timeout(_) => Error::Timeout,
        other => Error::Unreachable(other.to_string()),
    }
}

fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, Error> {
    serde_json::from_value(v.clone()).map_err(|_| Error::Server(UNEXPECTED.into()))
}

fn user(v: &Value) -> Result<User, Error> {
    parse::<User>(v).map(User::settled)
}

/// The user in an answer: under `user`, or the answer itself (`GET /v1/me` of older servers).
fn user_in(v: &Value) -> Result<User, Error> {
    match v.get("user") {
        Some(u) if u.is_object() => user(u),
        _ => user(v),
    }
}

/// The organisation's switch for online pictures and icons in an answer: `online_resources` (of
/// `GET /v1/org`, or beside the user) or `org.online_resources`. `None` when it doesn't say.
fn online_resources_in(v: &Value) -> Option<bool> {
    v.get("online_resources").or_else(|| v.get("org").and_then(|o| o.get("online_resources"))).and_then(Value::as_bool)
}

impl HttpApi {
    /// `user` with the organisation's online resources switch: from the user's answer when it
    /// carries one, else from `GET /v1/org`. A server from before that setting (404) or one that
    /// can't be asked leaves it unsaid (`None`), which keeps the person's own setting.
    fn with_org(&self, token: &Token, answer: &Value, mut user: User) -> User {
        if user.online_resources.is_none() {
            user.online_resources = online_resources_in(answer).or_else(|| match self.call("GET", "/v1/org", Some(token), None) {
                Ok((200, v)) => online_resources_in(&v),
                _ => None,
            });
        }
        user
    }
}

impl Api for HttpApi {
    fn signup_mode(&self) -> Result<SignupMode, Error> {
        let (status, v) = self.call("GET", "/v1/signup", None, None)?;
        match status {
            200 => v.get("mode").and_then(Value::as_str).and_then(SignupMode::parse).ok_or_else(|| Error::Server(UNEXPECTED.into())),
            // A server from before invites: anyone could sign up.
            404 => Ok(SignupMode::Open),
            _ => Err(Error::Server(format!("The account server answered with status {status}."))),
        }
    }

    fn register(&self, email: &str, password: &str, display_name: &str, invite_code: Option<&str>) -> Result<User, Error> {
        let mut body = json!({"email": email, "password": password, "display_name": display_name});
        if let Some(code) = invite_code.map(str::trim).filter(|c| !c.is_empty()) {
            body["invite_code"] = json!(code);
        }
        let v = self.expect("POST", "/v1/register", None, Some(body), false)?;
        user_in(&v)
    }

    fn login(&self, email: &str, password: &str) -> Result<(Token, User), Error> {
        let body = json!({"email": email, "password": password, "app": APP});
        let v = self.expect("POST", "/v1/login", None, Some(body), true)?;
        let token = v
            .get("token")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| Error::Server("The account server sent no session.".into()))?;
        let token = Token::new(token);
        let user = self.with_org(&token, &v, user_in(&v)?);
        Ok((token, user))
    }

    fn logout(&self, token: &Token) -> Result<(), Error> {
        self.expect("POST", "/v1/logout", Some(token), None, false).map(|_| ())
    }

    fn me(&self, token: &Token) -> Result<User, Error> {
        let v = self.expect("GET", "/v1/me", Some(token), None, false)?;
        let user = user_in(&v)?;
        Ok(self.with_org(token, &v, user))
    }

    fn update(&self, token: &Token, display_name: &str) -> Result<User, Error> {
        user_in(&self.expect("PATCH", "/v1/me", Some(token), Some(json!({"display_name": display_name})), false)?)
    }

    fn change_password(&self, token: &Token, old: &str, new: &str) -> Result<(), Error> {
        self.expect("POST", "/v1/password", Some(token), Some(json!({"old": old, "new": new})), false).map(|_| ())
    }

    fn create_invite(&self, token: &Token, invite: &NewInvite) -> Result<CreatedInvite, Error> {
        let body = json!({"uses": invite.uses, "expires_days": invite.expires_days, "label": invite.label});
        let v = self.expect("POST", "/v1/admin/invites", Some(token), Some(body), false)?;
        let code = v
            .get("code")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty())
            .ok_or_else(|| Error::Server("The account server sent no invite code.".into()))?;
        Ok(CreatedInvite { code: Zeroizing::new(code.to_string()), invite: parse(&v["invite"])? })
    }

    fn list_invites(&self, token: &Token) -> Result<Vec<Invite>, Error> {
        parse(&self.expect("GET", "/v1/admin/invites", Some(token), None, false)?["invites"])
    }

    fn revoke_invite(&self, token: &Token, id: i64) -> Result<Invite, Error> {
        parse(&self.expect("POST", &format!("/v1/admin/invites/{id}/revoke"), Some(token), None, false)?["invite"])
    }

    fn list_users(&self, token: &Token) -> Result<Vec<AdminUser>, Error> {
        let list: Vec<AdminUser> = parse(&self.expect("GET", "/v1/admin/users", Some(token), None, false)?["users"])?;
        Ok(list.into_iter().map(AdminUser::settled).collect())
    }

    fn set_user_disabled(&self, token: &Token, id: i64, disabled: bool) -> Result<(), Error> {
        let action = if disabled { "disable" } else { "enable" };
        self.expect("POST", &format!("/v1/admin/users/{id}/{action}"), Some(token), None, false).map(|_| ())
    }

    fn set_user_apps(&self, token: &Token, id: i64, apps: &[String]) -> Result<(), Error> {
        self.expect("POST", &format!("/v1/admin/users/{id}/apps"), Some(token), Some(json!({"apps": apps})), false).map(|_| ())
    }

    fn set_user_role(&self, token: &Token, id: i64, role: Role) -> Result<(), Error> {
        self.expect("POST", &format!("/v1/admin/users/{id}/role"), Some(token), Some(json!({"role": role.name()})), false).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_map_to_errors() {
        assert_eq!(error_of(200, &Value::Null, false), None);
        assert_eq!(error_of(401, &Value::Null, true), Some(Error::WrongLogin));
        assert_eq!(error_of(401, &Value::Null, false), Some(Error::NotSignedIn));
        assert_eq!(error_of(403, &json!({"error": "no", "code": "no_app_access"}), true), Some(Error::NoAppAccess));
        assert_eq!(error_of(403, &json!({"error": "bad", "code": "invalid_invite"}), false), Some(Error::BadInvite));
        assert_eq!(
            error_of(409, &json!({"error": "There must be a superadmin."}), false),
            Some(Error::Rejected("There must be a superadmin.".into()))
        );
        assert!(matches!(error_of(500, &Value::Null, false), Some(Error::Server(_))));
    }

    #[test]
    fn the_organisations_online_resources_switch_is_read_where_the_server_puts_it() {
        assert_eq!(online_resources_in(&json!({"anyone_links": false, "online_resources": false})), Some(false));
        assert_eq!(online_resources_in(&json!({"user": {"id": 1}, "org": {"online_resources": true}})), Some(true));
        assert_eq!(online_resources_in(&json!({"user": {"id": 1}})), None);
        assert_eq!(online_resources_in(&json!({"online_resources": "no"})), None);
    }

    /// A `GET /v1/me` answer and then `GET /v1/org`, from a one-connection-at-a-time local server.
    #[test]
    fn me_takes_the_organisations_switch_from_v1_org() {
        use std::io::{BufRead as _, BufReader, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut paths = Vec::new();
            for stream in listener.incoming().take(2) {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap_or_default().to_string();
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                }
                let body = if path == "/v1/me" {
                    r#"{"user":{"id":7,"email":"ada@example.com","display_name":"Ada","role":"user","apps":["turappt"]}}"#
                } else {
                    r#"{"anyone_links":false,"online_resources":false}"#
                };
                let reply =
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                stream.write_all(reply.as_bytes()).unwrap();
                paths.push(path);
            }
            paths
        });
        let api = HttpApi::new(&format!("http://{addr}"));
        let user = api.me(&Token::new("tok")).unwrap();
        assert_eq!(user.online_resources, Some(false), "the organisation turned online pictures and icons off");
        assert_eq!(server.join().unwrap(), vec!["/v1/me".to_string(), "/v1/org".to_string()]);
    }

    /// Nothing listens on port 9 of this computer (discard): the call fails as unreachable, at once.
    #[test]
    fn a_server_that_is_off_is_unreachable() {
        let api = HttpApi::new("http://127.0.0.1:9");
        assert!(matches!(api.login("a@b.c", "password1"), Err(Error::Unreachable(_) | Error::Timeout)));
    }
}
