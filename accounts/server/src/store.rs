//! Where users, sessions and invites live: PostgreSQL ([`crate::pg::PgStore`]) or, for tests,
//! memory ([`MemoryStore`]).

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::crypto::{CodeHash, TokenHash};

/// The apps an account may be allowed to use: (id, name).
pub const APPS: &[(&str, &str)] = &[("turaword", "TuraWord"), ("turappt", "TuraPPT"), ("turaexcel", "TuraExcel")];

/// Every app's id: what a new account may use unless something says otherwise.
pub fn all_apps() -> Vec<String> {
    APPS.iter().map(|(id, _)| (*id).to_string()).collect()
}

/// The app ids in `list`, trimmed, lowercased, without repeats and in [`APPS`] order. `Err` for an
/// id that isn't an app.
pub fn normalize_apps<T: AsRef<str>>(list: &[T]) -> Result<Vec<String>, String> {
    let mut want = Vec::new();
    for a in list {
        let a = a.as_ref().trim().to_ascii_lowercase();
        if a.is_empty() {
            continue;
        }
        if !APPS.iter().any(|(id, _)| *id == a) {
            return Err(format!("`{a}` is not an app: use turaword, turappt or turaexcel."));
        }
        want.push(a);
    }
    Ok(APPS.iter().filter(|(id, _)| want.iter().any(|w| w == id)).map(|(id, _)| (*id).to_string()).collect())
}

/// What an account may do on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// Uses the apps it is allowed.
    User,
    /// Also makes invites and manages the accounts of users (not of other administrators).
    Admin,
    /// Controls everything: every account, roles, app access, invites. The server always keeps one
    /// superadmin who can sign in.
    Superadmin,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::User, Role::Admin, Role::Superadmin];

    /// `user`, `admin` or `superadmin`, as the database and the API say it.
    pub fn name(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Admin => "admin",
            Role::Superadmin => "superadmin",
        }
    }

    /// How people read it.
    pub fn label(self) -> &'static str {
        match self {
            Role::User => "User",
            Role::Admin => "Administrator",
            Role::Superadmin => "Superadmin",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|r| r.name() == s.trim().to_ascii_lowercase())
    }
}

/// A user as the API shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub id: i64,
    pub email: String,
    pub display_name: String,
    pub role: Role,
    /// The apps the account may use (ids from [`APPS`]); a superadmin may use every app whatever
    /// this says.
    pub apps: Vec<String>,
}

impl User {
    /// An administrator or a superadmin.
    pub fn is_admin(&self) -> bool {
        self.role >= Role::Admin
    }

    pub fn is_superadmin(&self) -> bool {
        self.role == Role::Superadmin
    }

    /// Whether the account may sign in to `app`.
    pub fn may_use(&self, app: &str) -> bool {
        self.is_superadmin() || self.apps.iter().any(|a| a == app)
    }

    /// The apps it may use: every app for a superadmin.
    pub fn usable_apps(&self) -> Vec<String> {
        if self.is_superadmin() { all_apps() } else { self.apps.clone() }
    }

    /// Whether this account may manage `target`'s account (disable it, change its apps, reset its
    /// password): a superadmin any account, an administrator the accounts of users.
    pub fn may_manage(&self, target: &User) -> bool {
        match self.role {
            Role::Superadmin => true,
            Role::Admin => target.role == Role::User,
            Role::User => false,
        }
    }
}

/// An account to make.
#[derive(Clone, Debug)]
pub struct NewUser {
    pub email: String,
    pub display_name: String,
    pub password_hash: String,
    /// With an invite, one use of it is taken and the account gets the invite's apps.
    pub invite: Option<CodeHash>,
    pub role: Role,
    /// The apps it may use when there is no invite.
    pub apps: Vec<String>,
}

/// What signing in needs to know about an account.
#[derive(Clone, Debug)]
pub struct Login {
    pub user: User,
    pub password_hash: String,
    pub disabled: bool,
}

/// An account as administrators see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub user: User,
    pub disabled: bool,
    /// Seconds since 1970 (UTC).
    pub created_at: i64,
    /// The last sign-in, seconds since 1970 (UTC).
    pub last_login_at: Option<i64>,
    /// An administrator turned the AI writing assistant off for this account.
    pub assist_disabled: bool,
    /// The person's consent to send text to an AI provider, while it stands.
    pub assist_consent: Option<Consent>,
}

/// A person's consent to the AI assistant's notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Consent {
    /// The version of the notice they agreed to ([`crate::assist::NOTICE_VERSION`] when current).
    pub version: i32,
    /// When, in seconds since 1970 (UTC).
    pub at: i64,
}

/// The organisation-wide AI assistant switch (the Admin page, `turaoffice-admin assist`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssistOrg {
    /// On for everyone (still subject to `TURAOFFICE_ASSIST` and each account's own switch).
    pub enabled: bool,
    /// People may sign in with their own ChatGPT account in the desktop apps.
    pub chatgpt_signin: bool,
    /// People may use their own API keys saved on the website.
    pub api_key: bool,
    /// People may connect Claude in the browser (claude.ai) to their documents
    /// (`docs/claude-connector.md`).
    pub claude_connector: bool,
    /// The desktop apps may offer their documents to the Claude Desktop app through their local MCP
    /// bridge (the apps check this, and consent, before acting).
    pub claude_desktop: bool,
}

impl Default for AssistOrg {
    fn default() -> Self {
        AssistOrg { enabled: true, chatgpt_signin: true, api_key: false, claude_connector: true, claude_desktop: true }
    }
}

/// The organisation-wide Canva switch (the Admin page, `turaoffice-admin canva`; `docs/canva.md`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CanvaOrg {
    /// People may connect their Canva accounts (still subject to the server's Canva settings and
    /// each account's own switch). Off by default.
    pub enabled: bool,
}

/// The Canva integration's credentials as a superadmin saved them on the Admin page or with
/// `turaoffice-admin canva credentials` (migration 13): the client ID in plain text and the client
/// secret sealed with the server's secret ([`crate::assist::secret`]). `Debug` hides the secret.
#[derive(Clone, PartialEq, Eq)]
pub struct CanvaCredentials {
    pub client_id: String,
    pub sealed_secret: Vec<u8>,
    /// When they were saved, in seconds since 1970 (UTC).
    pub set_at: i64,
    /// Who saved them: the account's name (or email); `None` for the command line or a deleted
    /// account.
    pub set_by: Option<String>,
}

impl std::fmt::Debug for CanvaCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanvaCredentials")
            .field("client_id", &self.client_id)
            .field("sealed_secret", &"<hidden>")
            .field("set_at", &self.set_at)
            .field("set_by", &self.set_by)
            .finish()
    }
}

/// A person's Canva tokens, sealed with the server's secret ([`crate::assist::secret`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvaTokens {
    pub sealed_access: Vec<u8>,
    pub sealed_refresh: Vec<u8>,
    /// When the access token ends, in seconds since 1970 (UTC).
    pub expires_at: i64,
    /// The scopes Canva granted, space-separated.
    pub scope: String,
    /// When the account was first connected, in seconds since 1970 (kept when tokens are refreshed).
    pub connected_at: i64,
}

/// One account's Canva settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CanvaRecord {
    /// An administrator turned Canva off for the account.
    pub disabled: bool,
    /// Consent to the Canva notice.
    pub consent: Option<Consent>,
    /// The connected Canva account's tokens.
    pub tokens: Option<CanvaTokens>,
}

/// An OAuth client of the Claude connector: registered with Dynamic Client Registration (`dcr`) or
/// described by its Client ID Metadata Document (`cimd`, whose URL is the client id). Public: it
/// has no secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthClient {
    pub client_id: String,
    /// `dcr` or `cimd`.
    pub kind: String,
    /// The name it gives itself (not verified).
    pub name: String,
    pub redirect_uris: Vec<String>,
}

/// An authorisation code waiting to be exchanged for tokens (the code itself is kept hashed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthCode {
    pub client_id: String,
    pub user_id: i64,
    pub redirect_uri: String,
    /// The PKCE S256 challenge.
    pub code_challenge: String,
    /// The MCP server the tokens are for (RFC 8707).
    pub resource: String,
    pub scope: String,
}

/// A connection to make when someone allows a Claude client on the consent page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewGrant {
    pub user_id: i64,
    pub client_id: String,
    pub client_name: String,
    /// The host the client's redirect went to (`claude.ai`), shown on the account page.
    pub redirect_host: String,
    pub resource: String,
    pub scope: String,
    /// The AI notice version the person had agreed to.
    pub consent_version: i32,
}

/// A connection of a Claude client to an account, while it is not revoked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub id: i64,
    pub user_id: i64,
    pub client_id: String,
    pub client_name: String,
    pub redirect_host: String,
    pub resource: String,
    pub scope: String,
    /// Seconds since 1970 (UTC).
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

/// New tokens for a grant: (access token hash, its lifetime, refresh token hash, its lifetime).
#[derive(Clone, Copy, Debug)]
pub struct NewTokens {
    pub access: TokenHash,
    pub access_ttl: Duration,
    pub refresh: TokenHash,
    pub refresh_ttl: Duration,
}

/// What using a refresh token came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refreshed {
    /// Rotated: the new tokens belong to this grant.
    Done(Grant),
    /// It was used before. `recent`: within [`REFRESH_REUSE_GRACE`] (a client retrying), so the
    /// grant stays; otherwise the grant has been revoked (the token may have been stolen).
    Reused { recent: bool },
    /// Unknown, expired, of a revoked grant or of a disabled account.
    Invalid,
}

/// How long after a refresh token was rotated using it again is taken for a retry, not a theft.
pub const REFRESH_REUSE_GRACE: Duration = Duration::from_secs(60);

/// The AI providers a person may keep an API key for: (id, name).
pub const ASSIST_PROVIDERS: &[(&str, &str)] = &[("claude", "Claude (Anthropic)"), ("openai", "ChatGPT (OpenAI)")];

/// One saved API key, still sealed ([`crate::assist::secret`]); only `last4` is readable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssistKey {
    /// `claude` or `openai`.
    pub provider: String,
    pub sealed: Vec<u8>,
    pub last4: String,
}

/// A person's AI assistant settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssistRecord {
    pub keys: Vec<AssistKey>,
    /// The provider they prefer, when they chose one.
    pub preferred: Option<String>,
    /// An administrator turned the assistant off for the account.
    pub disabled: bool,
    /// Their consent, while it stands.
    pub consent: Option<Consent>,
}

/// An invite as administrators see it. The code itself is never stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub id: i64,
    pub label: String,
    /// The administrator who made it; `None` for the server's command line.
    pub created_by: Option<i64>,
    /// Seconds since 1970 (UTC).
    pub created_at: i64,
    pub expires_at: Option<i64>,
    pub max_uses: i32,
    pub uses: i32,
    pub revoked: bool,
    /// Its expiry has passed (as the store's clock says).
    pub expired: bool,
    /// The apps the accounts made with it may use.
    pub apps: Vec<String>,
}

impl Invite {
    /// `active`, `revoked`, `expired` or `used`.
    pub fn status(&self) -> &'static str {
        if self.revoked {
            "revoked"
        } else if self.expired {
            "expired"
        } else if self.uses >= self.max_uses {
            "used"
        } else {
            "active"
        }
    }
}

/// An invite to make.
#[derive(Clone, Debug)]
pub struct NewInvite {
    pub code_hash: CodeHash,
    pub label: String,
    pub created_by: Option<i64>,
    pub expires_in: Option<Duration>,
    pub max_uses: i32,
    pub apps: Vec<String>,
}

/// The apps whose documents the server keeps, with the file extension each stores.
pub const DOC_APPS: &[(&str, &str)] = &[("turaword", ".docx"), ("turappt", ".pptx"), ("turaexcel", ".xlsx")];

/// The extension documents of `app` keep (`.docx`), when the server keeps its documents.
pub fn doc_extension(app: &str) -> Option<&'static str> {
    DOC_APPS.iter().find(|(a, _)| *a == app).map(|(_, e)| *e)
}

/// What an account may do with a shared document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DocRole {
    /// Reads it and its versions.
    Viewer,
    /// Also takes the edit lock, saves, restores versions and renames.
    Editor,
    /// Also shares it, changes roles, removes people and deletes it.
    Owner,
}

impl DocRole {
    /// `viewer`, `editor` or `owner`, as the database and the API say it.
    pub fn name(self) -> &'static str {
        match self {
            DocRole::Viewer => "viewer",
            DocRole::Editor => "editor",
            DocRole::Owner => "owner",
        }
    }

    /// How people read it.
    pub fn label(self) -> &'static str {
        match self {
            DocRole::Viewer => "Viewer",
            DocRole::Editor => "Editor",
            DocRole::Owner => "Owner",
        }
    }

    /// A role a person can be given: `viewer` or `editor` (never `owner`).
    pub fn parse_share(s: &str) -> Option<DocRole> {
        match s.trim().to_ascii_lowercase().as_str() {
            "viewer" => Some(DocRole::Viewer),
            "editor" => Some(DocRole::Editor),
            _ => None,
        }
    }

    pub fn may_edit(self) -> bool {
        self >= DocRole::Editor
    }
}

/// Who a document's link (`/d/<id>`) opens it for, besides the people it is shared with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LinkScope {
    /// Only the people it is shared with by name (the link is no use to anyone else).
    #[default]
    People,
    /// Every account on this server that may use the document's app and has the link.
    Org,
    /// Also people without an account (view and download only), when a superadmin allows such
    /// links ([`OrgSettings::anyone_links`]); otherwise it works like [`LinkScope::Org`].
    Anyone,
}

impl LinkScope {
    /// `people`, `org` or `anyone`, as the database and the API say it.
    pub fn name(self) -> &'static str {
        match self {
            LinkScope::People => "people",
            LinkScope::Org => "org",
            LinkScope::Anyone => "anyone",
        }
    }

    pub fn parse(s: &str) -> Option<LinkScope> {
        [LinkScope::People, LinkScope::Org, LinkScope::Anyone].into_iter().find(|l| l.name() == s.trim().to_ascii_lowercase())
    }
}

/// What a document's link gives: to whom, as what, until when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DocLink {
    pub scope: LinkScope,
    /// [`DocRole::Viewer`] or [`DocRole::Editor`].
    pub role: DocRole,
    /// Seconds since 1970 (UTC) after which the link no longer works; `None`: no end.
    pub expires_at: Option<i64>,
}

impl Default for DocLink {
    fn default() -> Self {
        DocLink { scope: LinkScope::People, role: DocRole::Viewer, expires_at: None }
    }
}

impl DocLink {
    /// What a new document's link gives: everyone in the organisation with the link may edit
    /// (the edit lock still lets only one person edit at a time).
    pub fn for_new_document() -> DocLink {
        DocLink { scope: LinkScope::Org, role: DocRole::Editor, expires_at: None }
    }

    /// Whether the link gives access to more than the named people at time `now` (Unix seconds).
    pub fn open_at(&self, now: i64) -> bool {
        self.scope != LinkScope::People && self.expires_at.is_none_or(|t| t > now)
    }
}

/// Organisation-wide sharing and content settings (the Admin page, `turaoffice-admin settings`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrgSettings {
    /// Owners may make links that work without signing in ("Anyone with the link"). Off by default.
    pub anyone_links: bool,
    /// The apps may offer online resources (pictures, icons, diagrams from the internet). On by
    /// default.
    pub online_resources: bool,
}

impl Default for OrgSettings {
    fn default() -> Self {
        OrgSettings { anyone_links: false, online_resources: true }
    }
}

/// Someone with access to a document, as Manage access lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Access {
    pub person: Person,
    pub role: DocRole,
    /// They opened the link rather than being added by name (their role is the link's).
    pub via_link: bool,
}

/// An account as a document shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub email: String,
}

/// A document's edit lock while it lasts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocLock {
    pub holder: Person,
    /// The token the holder sends with saves and renewals.
    pub token: String,
    /// Seconds since 1970 (UTC).
    pub expires_at: i64,
}

/// A shared document as one account sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub id: String,
    pub app: String,
    pub name: String,
    /// The current version, from 1.
    pub version: i32,
    /// The current version's size in bytes.
    pub size: i64,
    pub owner: Person,
    /// What the account asking may do.
    pub role: DocRole,
    pub created_at: i64,
    pub updated_at: i64,
    /// Who saved the current version (`None` when that account was deleted).
    pub updated_by: Option<Person>,
    /// The edit lock, when someone holds one that has not expired.
    pub lock: Option<DocLock>,
    /// What the document's link gives.
    pub link: DocLink,
}

/// One saved version of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocVersion {
    pub version: i32,
    pub size: i64,
    pub sha256: [u8; 32],
    /// The name of its bytes' file in the document's folder.
    pub blob: String,
    /// Who saved it (`None` when that account was deleted).
    pub author: Option<Person>,
    pub created_at: i64,
}

/// The bytes of a new version, already stored.
#[derive(Clone, Debug)]
pub struct NewVersion {
    pub size: i64,
    pub sha256: [u8; 32],
    pub blob: String,
}

/// A document to make, with its first version.
#[derive(Clone, Debug)]
pub struct NewDocument {
    pub id: String,
    pub app: String,
    pub name: String,
    pub owner_id: i64,
    pub first: NewVersion,
    /// What its link gives from the start.
    pub link: DocLink,
}

/// What a save or a restore came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saved {
    /// The new current version.
    Done(i32),
    /// The current version isn't the one the save started from.
    Conflict,
    /// Someone else holds the edit lock.
    Locked,
    /// The caller holds no edit lock with that token.
    NoLock,
    /// The version to restore doesn't exist.
    NoVersion,
    /// The document is gone.
    Gone,
}

/// Who sees a template besides the people who manage templates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TemplateVisibility {
    /// Everyone who may use the template's app.
    #[default]
    Org,
    /// Only the accounts named in [`Template::people`].
    People,
}

impl TemplateVisibility {
    /// `org` or `people`, as the database and the API say it.
    pub fn name(self) -> &'static str {
        match self {
            TemplateVisibility::Org => "org",
            TemplateVisibility::People => "people",
        }
    }

    pub fn parse(s: &str) -> Option<TemplateVisibility> {
        match s.trim().to_ascii_lowercase().as_str() {
            "org" => Some(TemplateVisibility::Org),
            "people" => Some(TemplateVisibility::People),
            _ => None,
        }
    }
}

/// The fields of a template people fill in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateFields {
    pub name: String,
    /// The client or brand it is for (free text; empty: none).
    pub client: String,
    pub category: String,
    pub description: String,
    pub visibility: TemplateVisibility,
    /// The accounts a [`TemplateVisibility::People`] template is for.
    pub people: Vec<i64>,
}

/// A stored file of a template (the template itself or its thumbnail).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredFile {
    pub size: i64,
    pub sha256: [u8; 32],
    /// The name of its file in the template's folder.
    pub blob: String,
}

/// A template in the organisation's library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub id: String,
    pub app: String,
    pub name: String,
    pub client: String,
    pub category: String,
    pub description: String,
    pub visibility: TemplateVisibility,
    /// The accounts a [`TemplateVisibility::People`] template is for.
    pub people: Vec<Person>,
    /// The name it downloads as.
    pub file_name: String,
    /// From 1, one more each time the file is replaced.
    pub version: i32,
    pub file: StoredFile,
    pub thumbnail: Option<StoredFile>,
    /// Who uploaded it (`None` when that account was deleted).
    pub created_by: Option<Person>,
    pub created_at: i64,
    pub updated_at: i64,
    pub updated_by: Option<Person>,
}

impl Template {
    /// Whether account `user_id` is one of the people it is for (or it is for everyone).
    pub fn for_user(&self, user_id: i64) -> bool {
        self.visibility == TemplateVisibility::Org || self.people.iter().any(|p| p.id == user_id)
    }
}

/// A template to add, with its file already stored.
#[derive(Clone, Debug)]
pub struct NewTemplate {
    pub id: String,
    pub app: String,
    pub fields: TemplateFields,
    pub file_name: String,
    pub file: StoredFile,
    /// Who uploads it (`None`: the server's command line).
    pub created_by: Option<i64>,
}

/// The organisation-wide template settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TemplateSettings {
    /// Macro-enabled templates (and files with a VBA project) may be uploaded. Off by default.
    pub allow_macros: bool,
}

/// What asking for the edit lock came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Locking {
    /// The caller holds it now, with this token (the same one when they already held it).
    Held(String),
    /// Someone else holds it.
    Locked,
    /// The document is gone.
    Gone,
}

#[derive(Debug)]
pub enum StoreError {
    /// The email belongs to another account.
    Taken,
    /// The invite code is unknown, revoked, expired or used up.
    BadInvite,
    /// The change would leave the server without a superadmin who can sign in.
    LastSuperadmin,
    /// The database could not be reached or failed; the message is for the server's log only.
    Unavailable(String),
}

/// The storage the API needs. Every future is `Send`, so handlers can run on any worker.
pub trait Store: Send + Sync + 'static {
    /// Whether the store answers.
    fn ping(&self) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Creates an account. With `invite`, one use of that invite is taken in the same step, so an
    /// invite is never used more often than it allows, however many people register at once.
    fn create_user(&self, new: NewUser) -> impl Future<Output = Result<User, StoreError>> + Send;
    /// Whether an invite with this code could be used now (a quick look before the slow password hash).
    fn invite_usable(&self, code: CodeHash) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// The account with `email`, its password hash and whether it is disabled.
    fn find_login(&self, email: &str) -> impl Future<Output = Result<Option<Login>, StoreError>> + Send;
    /// The account with this id.
    fn account(&self, user_id: i64) -> impl Future<Output = Result<Option<Account>, StoreError>> + Send;
    /// Notes that the account signed in now.
    fn record_login(&self, user_id: i64) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// The account with `email`.
    fn find_account(&self, email: &str) -> impl Future<Output = Result<Option<Account>, StoreError>> + Send;
    fn create_session(&self, token: TokenHash, user_id: i64, ttl: Duration) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// The user of an unexpired session of an account that is not disabled; seeing it moves its
    /// expiry to `ttl` from now.
    fn session_user(&self, token: TokenHash, ttl: Duration) -> impl Future<Output = Result<Option<User>, StoreError>> + Send;
    fn delete_session(&self, token: TokenHash) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn set_display_name(&self, user_id: i64, display_name: &str) -> impl Future<Output = Result<Option<User>, StoreError>> + Send;
    fn password_hash(&self, user_id: i64) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;
    /// Replaces the password hash and ends every other session of the user (`keep` stays; `None`
    /// ends them all). `false` when there is no such user.
    fn set_password(&self, user_id: i64, password_hash: &str, keep: Option<TokenHash>) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// Drops expired sessions; returns how many.
    fn purge_expired(&self) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn create_invite(&self, invite: NewInvite) -> impl Future<Output = Result<Invite, StoreError>> + Send;
    /// Every invite, newest first.
    fn list_invites(&self) -> impl Future<Output = Result<Vec<Invite>, StoreError>> + Send;
    /// Revokes an invite (again is fine); `None` when there is none with that id.
    fn revoke_invite(&self, id: i64) -> impl Future<Output = Result<Option<Invite>, StoreError>> + Send;
    /// Every account, oldest first.
    fn list_accounts(&self) -> impl Future<Output = Result<Vec<Account>, StoreError>> + Send;
    /// Disables an account and ends its sessions, or enables it again; `None` when there is no such
    /// account. Disabling the last superadmin who can sign in is [`StoreError::LastSuperadmin`].
    fn set_disabled(&self, user_id: i64, disabled: bool) -> impl Future<Output = Result<Option<Account>, StoreError>> + Send;
    /// Gives an account a role. Taking superadmin from the last superadmin who can sign in is
    /// [`StoreError::LastSuperadmin`].
    fn set_role(&self, user_id: i64, role: Role) -> impl Future<Output = Result<Option<Account>, StoreError>> + Send;
    /// Sets the apps an account may use (ids from [`normalize_apps`]).
    fn set_apps(&self, user_id: i64, apps: &[String]) -> impl Future<Output = Result<Option<Account>, StoreError>> + Send;
    /// Deletes an account with its sessions; `false` when there is none. Deleting the last
    /// superadmin who can sign in is [`StoreError::LastSuperadmin`].
    fn delete_user(&self, user_id: i64) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// Makes a shared document with its first version, owned by `new.owner_id`.
    fn create_document(&self, new: NewDocument) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// The documents `user_id` owns, that are shared with them, or whose link they opened while
    /// that link still works; most recently changed first.
    fn documents_of(&self, user_id: i64) -> impl Future<Output = Result<Vec<Document>, StoreError>> + Send;
    /// The document as `user_id` sees it; `None` when it doesn't exist, isn't theirs, isn't shared
    /// with them and its link gives nothing (someone the link opens it for gets the link's role).
    fn document(&self, id: &str, user_id: i64) -> impl Future<Output = Result<Option<Document>, StoreError>> + Send;
    /// One version of a document (the current one for `None`).
    fn document_version(&self, id: &str, version: Option<i32>) -> impl Future<Output = Result<Option<DocVersion>, StoreError>> + Send;
    /// Every version of a document, newest first.
    fn document_versions(&self, id: &str) -> impl Future<Output = Result<Vec<DocVersion>, StoreError>> + Send;
    /// Adds a version saved by `user_id`, in one step that checks that the current version is
    /// `base` and that they hold the edit lock with `lock_token` (an expired lock nobody else took
    /// still counts, and is renewed for `ttl`): two saves from the same version never both succeed.
    fn save_document(
        &self,
        id: &str,
        user_id: i64,
        base: i32,
        lock_token: &str,
        new: NewVersion,
        ttl: Duration,
    ) -> impl Future<Output = Result<Saved, StoreError>> + Send;
    /// Adds a version with version `from`'s bytes, unless someone else holds the edit lock.
    fn restore_document(&self, id: &str, user_id: i64, from: i32) -> impl Future<Output = Result<Saved, StoreError>> + Send;
    /// Gives `user_id` the edit lock for `ttl` when it is free, expired or already theirs (then
    /// keeping their token); `token` is the new token otherwise.
    fn lock_document(&self, id: &str, user_id: i64, token: &str, ttl: Duration) -> impl Future<Output = Result<Locking, StoreError>> + Send;
    /// Renews `user_id`'s lock with `token` for `ttl`; `false` when they don't hold it (someone
    /// else took it after it expired, or it was released).
    fn renew_lock(&self, id: &str, user_id: i64, token: &str, ttl: Duration) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// Releases `user_id`'s lock with `token`, if they hold it.
    fn release_lock(&self, id: &str, user_id: i64, token: &str) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Renames a document; `false` when it is gone.
    fn rename_document(&self, id: &str, name: &str) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// Deletes a document with its versions and shares; `false` when it was already gone.
    fn delete_document(&self, id: &str) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// The owner (first, as [`DocRole::Owner`]) and the people a document is shared with.
    fn document_people(&self, id: &str) -> impl Future<Output = Result<Vec<Access>, StoreError>> + Send;
    /// Changes what document `id`'s link gives. Back to [`LinkScope::People`], the people who
    /// came through the link lose their access; `false` when there is no such document.
    fn set_document_link(&self, id: &str, link: DocLink) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// Records that account `user_id` opened document `id`'s link, so it is listed for them and in
    /// Manage access while the link works (nothing changes for the owner or someone added by name).
    fn join_document(&self, id: &str, user_id: i64) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Stops sharing document `id`: everyone but the owner loses access and the link gives nothing
    /// more; an edit lock someone else holds ends.
    fn stop_sharing(&self, id: &str) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Shares a document with `user_id` as `role`, or changes their role. Taking editing away
    /// releases their edit lock.
    fn share_document(&self, id: &str, user_id: i64, role: DocRole) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Stops sharing a document with `user_id`, releasing their edit lock.
    fn unshare_document(&self, id: &str, user_id: i64) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// The id of every document (to find stored files nothing refers to any more).
    fn document_ids(&self) -> impl Future<Output = Result<Vec<String>, StoreError>> + Send;
    /// The AI assistant settings of `user_id` (empty when there is no such account).
    fn assist_of(&self, user_id: i64) -> impl Future<Output = Result<AssistRecord, StoreError>> + Send;
    /// Saves (or replaces) `user_id`'s sealed key for `provider`.
    fn set_assist_key(&self, user_id: i64, provider: &str, sealed: &[u8], last4: &str) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Removes `user_id`'s key for `provider` (none is fine).
    fn remove_assist_key(&self, user_id: i64, provider: &str) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Sets the provider `user_id` prefers (`None`: no preference).
    fn set_assist_preferred(&self, user_id: i64, provider: Option<&str>) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Turns the AI assistant off (or on again) for an account; `None` when there is none.
    fn set_assist_disabled(&self, user_id: i64, disabled: bool) -> impl Future<Output = Result<Option<Account>, StoreError>> + Send;
    /// Records `user_id`'s consent to notice `version` now (`Some`), or its withdrawal (`None`).
    /// The consent as it now stands; `None` also when there is no such account.
    fn set_assist_consent(&self, user_id: i64, version: Option<i32>) -> impl Future<Output = Result<Option<Consent>, StoreError>> + Send;
    /// The organisation-wide switch.
    fn assist_org(&self) -> impl Future<Output = Result<AssistOrg, StoreError>> + Send;
    /// Sets the organisation-wide switch; `by` is the administrator (`None`: the command line).
    fn set_assist_org(&self, org: AssistOrg, by: Option<i64>) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// The organisation-wide sharing and content settings.
    fn org_settings(&self) -> impl Future<Output = Result<OrgSettings, StoreError>> + Send;
    /// Sets them; `by` is the administrator (`None`: the command line).
    fn set_org_settings(&self, settings: OrgSettings, by: Option<i64>) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// The OAuth client with this id.
    fn oauth_client(&self, client_id: &str) -> impl Future<Output = Result<Option<OAuthClient>, StoreError>> + Send;
    /// Saves an OAuth client (a metadata document fetched again replaces the one kept).
    fn save_oauth_client(&self, client: &OAuthClient) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Keeps an authorisation code (by its hash) for `ttl`.
    fn create_oauth_code(&self, hash: TokenHash, code: &OAuthCode, ttl: Duration) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Takes an unexpired authorisation code: it is gone afterwards, so it works once.
    fn take_oauth_code(&self, hash: TokenHash) -> impl Future<Output = Result<Option<OAuthCode>, StoreError>> + Send;
    /// Makes a grant with its first access and refresh tokens; `None` when the account is gone or
    /// disabled.
    fn create_grant(&self, grant: &NewGrant, tokens: NewTokens) -> impl Future<Output = Result<Option<Grant>, StoreError>> + Send;
    /// The account and grant of an unexpired access token, while the grant stands and the account
    /// is enabled; notes the grant was used.
    fn access_grant(&self, token: TokenHash) -> impl Future<Output = Result<Option<(User, Grant)>, StoreError>> + Send;
    /// Rotates a refresh token: in one step it is marked used and `tokens` are added to its grant.
    fn refresh_grant(&self, token: TokenHash, tokens: NewTokens) -> impl Future<Output = Result<Refreshed, StoreError>> + Send;
    /// Revokes a token: an access token alone, a refresh token with its whole grant.
    fn revoke_oauth_token(&self, token: TokenHash) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// The grants of an account that stand, newest first.
    fn grants_of(&self, user_id: i64) -> impl Future<Output = Result<Vec<Grant>, StoreError>> + Send;
    /// Revokes one grant of an account; `false` when it has no such grant standing.
    fn revoke_grant(&self, user_id: i64, grant_id: i64) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// Revokes every grant of an account; returns how many.
    fn revoke_grants_of(&self, user_id: i64) -> impl Future<Output = Result<u64, StoreError>> + Send;
    /// Drops expired codes and tokens, the tokens of revoked grants, lapsed grants (no token left),
    /// grants revoked a month ago and registrations unused for a day; returns how many.
    fn purge_oauth(&self) -> impl Future<Output = Result<u64, StoreError>> + Send;
    /// Adds a template to the library.
    fn create_template(&self, new: NewTemplate) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Every template of the library (each with its people), by client then name.
    fn templates(&self) -> impl Future<Output = Result<Vec<Template>, StoreError>> + Send;
    /// The template `id`.
    fn template(&self, id: &str) -> impl Future<Output = Result<Option<Template>, StoreError>> + Send;
    /// Changes a template's fields (and its people) as account `by`; `false` when it is gone.
    fn set_template_fields(&self, id: &str, fields: &TemplateFields, by: Option<i64>) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// Replaces a template's file (one version more) as account `by`: the template as it was
    /// before, so its old file can be removed; `None` when it is gone.
    fn replace_template_file(
        &self,
        id: &str,
        file_name: &str,
        file: StoredFile,
        by: Option<i64>,
    ) -> impl Future<Output = Result<Option<Template>, StoreError>> + Send;
    /// Sets (or removes) a template's thumbnail as account `by`: the template as it was before;
    /// `None` when it is gone.
    fn set_template_thumbnail(
        &self,
        id: &str,
        thumbnail: Option<StoredFile>,
        by: Option<i64>,
    ) -> impl Future<Output = Result<Option<Template>, StoreError>> + Send;
    /// Deletes a template; `false` when it was already gone.
    fn delete_template(&self, id: &str) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// The id of every template (to find stored files nothing refers to any more).
    fn template_ids(&self) -> impl Future<Output = Result<Vec<String>, StoreError>> + Send;
    /// Whether account `user_id` holds the template manager permission (superadmins manage
    /// templates whatever this says).
    fn is_template_manager(&self, user_id: i64) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// The accounts that hold the template manager permission.
    fn template_managers(&self) -> impl Future<Output = Result<Vec<i64>, StoreError>> + Send;
    /// Gives or takes the template manager permission; `false` when there is no such account.
    fn set_template_manager(&self, user_id: i64, on: bool) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// The organisation-wide template settings.
    fn template_settings(&self) -> impl Future<Output = Result<TemplateSettings, StoreError>> + Send;
    /// Sets them; `by` is the superadmin (`None`: the command line).
    fn set_template_settings(&self, settings: TemplateSettings, by: Option<i64>) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// The organisation-wide Canva switch.
    fn canva_org(&self) -> impl Future<Output = Result<CanvaOrg, StoreError>> + Send;
    /// Sets it; `by` is the superadmin (`None`: the command line).
    fn set_canva_org(&self, org: CanvaOrg, by: Option<i64>) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// The Canva credentials saved by a superadmin, if any.
    fn canva_credentials(&self) -> impl Future<Output = Result<Option<CanvaCredentials>, StoreError>> + Send;
    /// Saves them (`sealed_secret` sealed with the server's secret), or (`None`) removes them; `by`
    /// is the superadmin (`None`: the command line). People's Canva tokens are kept either way.
    fn set_canva_credentials(&self, creds: Option<(&str, &[u8])>, by: Option<i64>) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// An account's Canva settings and tokens (the default for an unknown account).
    fn canva_of(&self, user_id: i64) -> impl Future<Output = Result<CanvaRecord, StoreError>> + Send;
    /// Turns Canva off or on for one account; `false` when there is no such account.
    fn set_canva_disabled(&self, user_id: i64, disabled: bool) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// The accounts Canva is turned off for.
    fn canva_disabled_accounts(&self) -> impl Future<Output = Result<Vec<i64>, StoreError>> + Send;
    /// Records consent to the Canva notice `version`, or (`None`) its withdrawal.
    fn set_canva_consent(&self, user_id: i64, version: Option<i32>) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Saves an account's Canva tokens (keeping `connected_at` when it already had some).
    fn save_canva_tokens(&self, user_id: i64, tokens: &CanvaTokens) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Deletes an account's Canva tokens; whether there were any.
    fn delete_canva_tokens(&self, user_id: i64) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

/// Seconds since 1970 now.
fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Milliseconds since 1970 now (edit locks in memory).
fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn ms(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

struct MemVersion {
    version: i32,
    size: i64,
    sha256: [u8; 32],
    blob: String,
    author: Option<i64>,
    created_at: i64,
}

struct MemLock {
    user: i64,
    token: String,
    expires_ms: i64,
}

struct MemDoc {
    id: String,
    app: String,
    name: String,
    owner: i64,
    version: i32,
    size: i64,
    created_at: i64,
    updated_at: i64,
    updated_by: Option<i64>,
    /// Orders documents changed in the same second.
    touched: u64,
    lock: Option<MemLock>,
    versions: Vec<MemVersion>,
    /// (account, role, came through the link): the role of someone who came through the link is
    /// the link's.
    shares: Vec<(i64, DocRole, bool)>,
    link: DocLink,
}

impl MemDoc {
    fn role_of(&self, user_id: i64) -> Option<DocRole> {
        if self.owner == user_id {
            return Some(DocRole::Owner);
        }
        match self.shares.iter().find(|(u, _, _)| *u == user_id) {
            Some((_, r, false)) => Some(*r),
            _ if self.link.open_at(unix_now()) => Some(self.link.role),
            _ => None,
        }
    }

    /// Whether the document is in `user_id`'s lists: theirs, shared with them by name, or its link
    /// opened by them while it works.
    fn listed_for(&self, user_id: i64) -> bool {
        self.owner == user_id || self.shares.iter().any(|(u, _, via_link)| *u == user_id && (!via_link || self.link.open_at(unix_now())))
    }

    /// Adds the next version; returns its number.
    fn add_version(&mut self, size: i64, sha256: [u8; 32], blob: String, author: i64, touched: u64) -> i32 {
        let now = unix_now();
        self.version += 1;
        self.size = size;
        self.updated_at = now;
        self.updated_by = Some(author);
        self.touched = touched;
        self.versions.push(MemVersion { version: self.version, size, sha256, blob, author: Some(author), created_at: now });
        self.version
    }
}

struct MemUser {
    account: Account,
    hash: String,
    assist_keys: Vec<AssistKey>,
    assist_preferred: Option<String>,
    canva: CanvaRecord,
}

struct MemInvite {
    invite: Invite,
    code: CodeHash,
}

#[derive(Default)]
struct Mem {
    next_id: i64,
    users: Vec<MemUser>,
    sessions: HashMap<TokenHash, (i64, Instant)>,
    invites: Vec<MemInvite>,
    docs: Vec<MemDoc>,
    touch: u64,
    assist_org: AssistOrg,
    org: OrgSettings,
    oauth: MemOAuth,
    templates: Vec<MemTemplate>,
    template_managers: std::collections::HashSet<i64>,
    template_settings: TemplateSettings,
    canva_org: CanvaOrg,
    canva_credentials: Option<CanvaCredentials>,
}

/// A template in memory: people by account id.
struct MemTemplate {
    id: String,
    app: String,
    fields: TemplateFields,
    file_name: String,
    version: i32,
    file: StoredFile,
    thumbnail: Option<StoredFile>,
    created_by: Option<i64>,
    created_at: i64,
    updated_at: i64,
    updated_by: Option<i64>,
}

struct MemGrant {
    grant: Grant,
    revoked: bool,
}

struct MemToken {
    grant_id: i64,
    refresh: bool,
    expires: Instant,
    used: Option<Instant>,
}

#[derive(Default)]
struct MemOAuth {
    clients: HashMap<String, OAuthClient>,
    codes: HashMap<TokenHash, (OAuthCode, Instant)>,
    grants: Vec<MemGrant>,
    tokens: HashMap<TokenHash, MemToken>,
    next_grant: i64,
}

impl MemOAuth {
    fn standing(&self, grant_id: i64) -> Option<&Grant> {
        self.grants.iter().find(|g| g.grant.id == grant_id && !g.revoked).map(|g| &g.grant)
    }

    fn add_tokens(&mut self, grant_id: i64, t: NewTokens, now: Instant) {
        self.tokens.insert(t.access, MemToken { grant_id, refresh: false, expires: now + t.access_ttl, used: None });
        self.tokens.insert(t.refresh, MemToken { grant_id, refresh: true, expires: now + t.refresh_ttl, used: None });
    }

    fn revoke(&mut self, grant_id: i64) -> bool {
        let mut done = false;
        for g in self.grants.iter_mut().filter(|g| g.grant.id == grant_id && !g.revoked) {
            g.revoked = true;
            done = true;
        }
        self.tokens.retain(|_, t| t.grant_id != grant_id);
        done
    }
}

impl Mem {
    fn refresh(&mut self) {
        let now = unix_now();
        for i in &mut self.invites {
            i.invite.expired = i.invite.expires_at.is_some_and(|e| e <= now);
        }
    }

    fn active_superadmins(&self) -> usize {
        self.users.iter().filter(|u| u.account.user.is_superadmin() && !u.account.disabled).count()
    }

    /// Whether `id` is the only superadmin who can sign in.
    fn last_superadmin(&self, id: i64) -> bool {
        self.users.iter().any(|u| u.account.user.id == id && u.account.user.is_superadmin() && !u.account.disabled) && self.active_superadmins() <= 1
    }

    fn person(&self, id: i64) -> Option<Person> {
        self.users.iter().find(|u| u.account.user.id == id).map(|u| Person {
            id,
            name: u.account.user.display_name.clone(),
            email: u.account.user.email.clone(),
        })
    }

    /// `d` as `user_id` sees it, when it is theirs or shared with them.
    fn view(&self, d: &MemDoc, user_id: i64) -> Option<Document> {
        let role = d.role_of(user_id)?;
        let now = now_ms();
        let lock = d
            .lock
            .as_ref()
            .filter(|l| l.expires_ms > now)
            .and_then(|l| self.person(l.user).map(|holder| DocLock { holder, token: l.token.clone(), expires_at: l.expires_ms / 1000 }));
        Some(Document {
            id: d.id.clone(),
            app: d.app.clone(),
            name: d.name.clone(),
            version: d.version,
            size: d.size,
            owner: self.person(d.owner)?,
            role,
            created_at: d.created_at,
            updated_at: d.updated_at,
            updated_by: d.updated_by.and_then(|u| self.person(u)),
            lock,
            link: d.link,
        })
    }

    fn version_view(&self, v: &MemVersion) -> DocVersion {
        DocVersion {
            version: v.version,
            size: v.size,
            sha256: v.sha256,
            blob: v.blob.clone(),
            author: v.author.and_then(|a| self.person(a)),
            created_at: v.created_at,
        }
    }

    fn template_view(&self, t: &MemTemplate) -> Template {
        Template {
            id: t.id.clone(),
            app: t.app.clone(),
            name: t.fields.name.clone(),
            client: t.fields.client.clone(),
            category: t.fields.category.clone(),
            description: t.fields.description.clone(),
            visibility: t.fields.visibility,
            people: t.fields.people.iter().filter_map(|id| self.person(*id)).collect(),
            file_name: t.file_name.clone(),
            version: t.version,
            file: t.file.clone(),
            thumbnail: t.thumbnail.clone(),
            created_by: t.created_by.and_then(|u| self.person(u)),
            created_at: t.created_at,
            updated_at: t.updated_at,
            updated_by: t.updated_by.and_then(|u| self.person(u)),
        }
    }

    /// What deleting account `id` does to templates: they stay, without that account.
    fn forget_templates_of(&mut self, id: i64) {
        self.template_managers.remove(&id);
        for t in &mut self.templates {
            t.fields.people.retain(|p| *p != id);
            if t.created_by == Some(id) {
                t.created_by = None;
            }
            if t.updated_by == Some(id) {
                t.updated_by = None;
            }
        }
    }

    /// What deleting account `id` does to documents: theirs go, they leave the others.
    fn forget_documents_of(&mut self, id: i64) {
        self.docs.retain(|d| d.owner != id);
        for d in &mut self.docs {
            d.shares.retain(|(u, _, _)| *u != id);
            if d.lock.as_ref().is_some_and(|l| l.user == id) {
                d.lock = None;
            }
            if d.updated_by == Some(id) {
                d.updated_by = None;
            }
            for v in &mut d.versions {
                if v.author == Some(id) {
                    v.author = None;
                }
            }
        }
    }
}

/// Users, sessions and invites in memory: for tests and trying the API without a database.
#[derive(Default)]
pub struct MemoryStore {
    mem: Mutex<Mem>,
}

impl MemoryStore {
    pub fn new() -> MemoryStore {
        MemoryStore::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Mem> {
        self.mem.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sessions held now (tests check a sign-out removed one).
    pub fn session_count(&self) -> usize {
        self.lock().sessions.len()
    }

    /// Moves an invite's expiry into the past (tests).
    pub fn expire_invite(&self, id: i64) {
        let mut m = self.lock();
        if let Some(i) = m.invites.iter_mut().find(|i| i.invite.id == id) {
            i.invite.expires_at = Some(unix_now() - 1);
        }
    }
}

impl Store for MemoryStore {
    async fn ping(&self) -> Result<(), StoreError> {
        Ok(())
    }

    async fn create_user(&self, new: NewUser) -> Result<User, StoreError> {
        let mut m = self.lock();
        m.refresh();
        let at = match new.invite {
            Some(code) => Some(m.invites.iter().position(|i| i.code == code && i.invite.status() == "active").ok_or(StoreError::BadInvite)?),
            None => None,
        };
        if m.users.iter().any(|u| u.account.user.email == new.email) {
            return Err(StoreError::Taken);
        }
        let apps = match at {
            Some(at) => {
                m.invites[at].invite.uses += 1;
                m.invites[at].invite.apps.clone()
            }
            None => new.apps,
        };
        m.next_id += 1;
        let user = User { id: m.next_id, email: new.email, display_name: new.display_name, role: new.role, apps };
        let account = Account {
            user: user.clone(),
            disabled: false,
            created_at: unix_now(),
            last_login_at: None,
            assist_disabled: false,
            assist_consent: None,
        };
        m.users.push(MemUser { account, hash: new.password_hash, assist_keys: Vec::new(), assist_preferred: None, canva: CanvaRecord::default() });
        Ok(user)
    }

    async fn account(&self, user_id: i64) -> Result<Option<Account>, StoreError> {
        Ok(self.lock().users.iter().find(|u| u.account.user.id == user_id).map(|u| u.account.clone()))
    }

    async fn record_login(&self, user_id: i64) -> Result<(), StoreError> {
        if let Some(u) = self.lock().users.iter_mut().find(|u| u.account.user.id == user_id) {
            u.account.last_login_at = Some(unix_now());
        }
        Ok(())
    }

    async fn invite_usable(&self, code: CodeHash) -> Result<bool, StoreError> {
        let mut m = self.lock();
        m.refresh();
        Ok(m.invites.iter().any(|i| i.code == code && i.invite.status() == "active"))
    }

    async fn find_login(&self, email: &str) -> Result<Option<Login>, StoreError> {
        Ok(self.lock().users.iter().find(|u| u.account.user.email == email).map(|u| Login {
            user: u.account.user.clone(),
            password_hash: u.hash.clone(),
            disabled: u.account.disabled,
        }))
    }

    async fn find_account(&self, email: &str) -> Result<Option<Account>, StoreError> {
        Ok(self.lock().users.iter().find(|u| u.account.user.email == email).map(|u| u.account.clone()))
    }

    async fn create_session(&self, token: TokenHash, user_id: i64, ttl: Duration) -> Result<(), StoreError> {
        self.lock().sessions.insert(token, (user_id, Instant::now() + ttl));
        Ok(())
    }

    async fn session_user(&self, token: TokenHash, ttl: Duration) -> Result<Option<User>, StoreError> {
        let mut m = self.lock();
        let now = Instant::now();
        let Some((id, expires)) = m.sessions.get_mut(&token) else {
            return Ok(None);
        };
        if *expires <= now {
            return Ok(None);
        }
        *expires = now + ttl;
        let id = *id;
        Ok(m.users.iter().find(|u| u.account.user.id == id && !u.account.disabled).map(|u| u.account.user.clone()))
    }

    async fn delete_session(&self, token: TokenHash) -> Result<(), StoreError> {
        self.lock().sessions.remove(&token);
        Ok(())
    }

    async fn set_display_name(&self, user_id: i64, display_name: &str) -> Result<Option<User>, StoreError> {
        let mut m = self.lock();
        Ok(m.users.iter_mut().find(|u| u.account.user.id == user_id).map(|u| {
            u.account.user.display_name = display_name.to_string();
            u.account.user.clone()
        }))
    }

    async fn password_hash(&self, user_id: i64) -> Result<Option<String>, StoreError> {
        Ok(self.lock().users.iter().find(|u| u.account.user.id == user_id).map(|u| u.hash.clone()))
    }

    async fn set_password(&self, user_id: i64, password_hash: &str, keep: Option<TokenHash>) -> Result<bool, StoreError> {
        let mut m = self.lock();
        let Some(u) = m.users.iter_mut().find(|u| u.account.user.id == user_id) else {
            return Ok(false);
        };
        u.hash = password_hash.to_string();
        m.sessions.retain(|t, (id, _)| *id != user_id || Some(*t) == keep);
        Ok(true)
    }

    async fn purge_expired(&self) -> Result<u64, StoreError> {
        let mut m = self.lock();
        let before = m.sessions.len();
        let now = Instant::now();
        m.sessions.retain(|_, (_, e)| *e > now);
        Ok((before - m.sessions.len()) as u64)
    }

    async fn create_invite(&self, new: NewInvite) -> Result<Invite, StoreError> {
        let mut m = self.lock();
        m.next_id += 1;
        let now = unix_now();
        let invite = Invite {
            id: m.next_id,
            label: new.label,
            created_by: new.created_by,
            created_at: now,
            expires_at: new.expires_in.map(|d| now.saturating_add(i64::try_from(d.as_secs()).unwrap_or(i64::MAX))),
            max_uses: new.max_uses,
            uses: 0,
            revoked: false,
            expired: false,
            apps: new.apps,
        };
        m.invites.push(MemInvite { invite: invite.clone(), code: new.code_hash });
        Ok(invite)
    }

    async fn list_invites(&self) -> Result<Vec<Invite>, StoreError> {
        let mut m = self.lock();
        m.refresh();
        Ok(m.invites.iter().rev().map(|i| i.invite.clone()).collect())
    }

    async fn revoke_invite(&self, id: i64) -> Result<Option<Invite>, StoreError> {
        let mut m = self.lock();
        m.refresh();
        Ok(m.invites.iter_mut().find(|i| i.invite.id == id).map(|i| {
            i.invite.revoked = true;
            i.invite.clone()
        }))
    }

    async fn list_accounts(&self) -> Result<Vec<Account>, StoreError> {
        Ok(self.lock().users.iter().map(|u| u.account.clone()).collect())
    }

    async fn set_disabled(&self, user_id: i64, disabled: bool) -> Result<Option<Account>, StoreError> {
        let mut m = self.lock();
        if disabled && m.last_superadmin(user_id) {
            return Err(StoreError::LastSuperadmin);
        }
        let Some(u) = m.users.iter_mut().find(|u| u.account.user.id == user_id) else {
            return Ok(None);
        };
        u.account.disabled = disabled;
        let account = u.account.clone();
        if disabled {
            m.sessions.retain(|_, (id, _)| *id != user_id);
        }
        Ok(Some(account))
    }

    async fn set_role(&self, user_id: i64, role: Role) -> Result<Option<Account>, StoreError> {
        let mut m = self.lock();
        if role != Role::Superadmin && m.last_superadmin(user_id) {
            return Err(StoreError::LastSuperadmin);
        }
        Ok(m.users.iter_mut().find(|u| u.account.user.id == user_id).map(|u| {
            u.account.user.role = role;
            u.account.clone()
        }))
    }

    async fn set_apps(&self, user_id: i64, apps: &[String]) -> Result<Option<Account>, StoreError> {
        Ok(self.lock().users.iter_mut().find(|u| u.account.user.id == user_id).map(|u| {
            u.account.user.apps = apps.to_vec();
            u.account.clone()
        }))
    }

    async fn delete_user(&self, user_id: i64) -> Result<bool, StoreError> {
        let mut m = self.lock();
        if m.last_superadmin(user_id) {
            return Err(StoreError::LastSuperadmin);
        }
        let before = m.users.len();
        m.users.retain(|u| u.account.user.id != user_id);
        m.sessions.retain(|_, (id, _)| *id != user_id);
        m.forget_documents_of(user_id);
        m.forget_templates_of(user_id);
        let gone: Vec<i64> = m.oauth.grants.iter().filter(|g| g.grant.user_id == user_id).map(|g| g.grant.id).collect();
        m.oauth.grants.retain(|g| g.grant.user_id != user_id);
        m.oauth.tokens.retain(|_, t| !gone.contains(&t.grant_id));
        m.oauth.codes.retain(|_, (c, _)| c.user_id != user_id);
        Ok(m.users.len() < before)
    }

    async fn create_document(&self, new: NewDocument) -> Result<(), StoreError> {
        let mut m = self.lock();
        let now = unix_now();
        m.touch += 1;
        let touched = m.touch;
        let first = MemVersion {
            version: 1,
            size: new.first.size,
            sha256: new.first.sha256,
            blob: new.first.blob,
            author: Some(new.owner_id),
            created_at: now,
        };
        m.docs.push(MemDoc {
            id: new.id,
            app: new.app,
            name: new.name,
            owner: new.owner_id,
            version: 1,
            size: new.first.size,
            created_at: now,
            updated_at: now,
            updated_by: Some(new.owner_id),
            touched,
            lock: None,
            versions: vec![first],
            shares: Vec::new(),
            link: new.link,
        });
        Ok(())
    }

    async fn documents_of(&self, user_id: i64) -> Result<Vec<Document>, StoreError> {
        let m = self.lock();
        let mut docs: Vec<&MemDoc> = m.docs.iter().filter(|d| d.listed_for(user_id)).collect();
        docs.sort_by_key(|d| std::cmp::Reverse((d.updated_at, d.touched)));
        Ok(docs.into_iter().filter_map(|d| m.view(d, user_id)).collect())
    }

    async fn document(&self, id: &str, user_id: i64) -> Result<Option<Document>, StoreError> {
        let m = self.lock();
        Ok(m.docs.iter().find(|d| d.id == id).and_then(|d| m.view(d, user_id)))
    }

    async fn document_version(&self, id: &str, version: Option<i32>) -> Result<Option<DocVersion>, StoreError> {
        let m = self.lock();
        let Some(d) = m.docs.iter().find(|d| d.id == id) else {
            return Ok(None);
        };
        let want = version.unwrap_or(d.version);
        Ok(d.versions.iter().find(|v| v.version == want).map(|v| m.version_view(v)))
    }

    async fn document_versions(&self, id: &str) -> Result<Vec<DocVersion>, StoreError> {
        let m = self.lock();
        let Some(d) = m.docs.iter().find(|d| d.id == id) else {
            return Ok(Vec::new());
        };
        Ok(d.versions.iter().rev().map(|v| m.version_view(v)).collect())
    }

    async fn save_document(&self, id: &str, user_id: i64, base: i32, lock_token: &str, new: NewVersion, ttl: Duration) -> Result<Saved, StoreError> {
        let mut m = self.lock();
        let now = now_ms();
        m.touch += 1;
        let touched = m.touch;
        let Some(d) = m.docs.iter_mut().find(|d| d.id == id) else {
            return Ok(Saved::Gone);
        };
        match &mut d.lock {
            Some(l) if l.user != user_id && l.expires_ms > now => return Ok(Saved::Locked),
            Some(l) if l.user == user_id && l.token == lock_token => l.expires_ms = now.saturating_add(ms(ttl)),
            _ => return Ok(Saved::NoLock),
        }
        if d.version != base {
            return Ok(Saved::Conflict);
        }
        Ok(Saved::Done(d.add_version(new.size, new.sha256, new.blob, user_id, touched)))
    }

    async fn restore_document(&self, id: &str, user_id: i64, from: i32) -> Result<Saved, StoreError> {
        let mut m = self.lock();
        let now = now_ms();
        m.touch += 1;
        let touched = m.touch;
        let Some(d) = m.docs.iter_mut().find(|d| d.id == id) else {
            return Ok(Saved::Gone);
        };
        if d.lock.as_ref().is_some_and(|l| l.user != user_id && l.expires_ms > now) {
            return Ok(Saved::Locked);
        }
        let Some(src) = d.versions.iter().find(|v| v.version == from) else {
            return Ok(Saved::NoVersion);
        };
        let (size, sha256, blob) = (src.size, src.sha256, src.blob.clone());
        Ok(Saved::Done(d.add_version(size, sha256, blob, user_id, touched)))
    }

    async fn lock_document(&self, id: &str, user_id: i64, token: &str, ttl: Duration) -> Result<Locking, StoreError> {
        let mut m = self.lock();
        let now = now_ms();
        let Some(d) = m.docs.iter_mut().find(|d| d.id == id) else {
            return Ok(Locking::Gone);
        };
        let expires_ms = now.saturating_add(ms(ttl));
        match &mut d.lock {
            Some(l) if l.expires_ms > now && l.user != user_id => Ok(Locking::Locked),
            Some(l) if l.expires_ms > now => {
                l.expires_ms = expires_ms;
                Ok(Locking::Held(l.token.clone()))
            }
            _ => {
                d.lock = Some(MemLock { user: user_id, token: token.to_string(), expires_ms });
                Ok(Locking::Held(token.to_string()))
            }
        }
    }

    async fn renew_lock(&self, id: &str, user_id: i64, token: &str, ttl: Duration) -> Result<bool, StoreError> {
        let mut m = self.lock();
        let now = now_ms();
        let Some(l) = m.docs.iter_mut().find(|d| d.id == id).and_then(|d| d.lock.as_mut()) else {
            return Ok(false);
        };
        if l.user == user_id && l.token == token {
            l.expires_ms = now.saturating_add(ms(ttl));
            return Ok(true);
        }
        Ok(false)
    }

    async fn release_lock(&self, id: &str, user_id: i64, token: &str) -> Result<(), StoreError> {
        let mut m = self.lock();
        if let Some(d) = m.docs.iter_mut().find(|d| d.id == id)
            && d.lock.as_ref().is_some_and(|l| l.user == user_id && l.token == token)
        {
            d.lock = None;
        }
        Ok(())
    }

    async fn rename_document(&self, id: &str, name: &str) -> Result<bool, StoreError> {
        let mut m = self.lock();
        Ok(m.docs.iter_mut().find(|d| d.id == id).map(|d| d.name = name.to_string()).is_some())
    }

    async fn delete_document(&self, id: &str) -> Result<bool, StoreError> {
        let mut m = self.lock();
        let before = m.docs.len();
        m.docs.retain(|d| d.id != id);
        Ok(m.docs.len() < before)
    }

    async fn document_people(&self, id: &str) -> Result<Vec<Access>, StoreError> {
        let m = self.lock();
        let Some(d) = m.docs.iter().find(|d| d.id == id) else {
            return Ok(Vec::new());
        };
        let mut out: Vec<Access> = m.person(d.owner).map(|person| Access { person, role: DocRole::Owner, via_link: false }).into_iter().collect();
        let open = d.link.open_at(unix_now());
        let mut shared: Vec<Access> = d
            .shares
            .iter()
            .filter(|(_, _, via_link)| !via_link || open)
            .filter_map(|(u, r, via_link)| {
                m.person(*u).map(|person| Access { person, role: if *via_link { d.link.role } else { *r }, via_link: *via_link })
            })
            .collect();
        shared.sort_by(|a, b| (a.via_link, &a.person.email).cmp(&(b.via_link, &b.person.email)));
        out.extend(shared);
        Ok(out)
    }

    async fn set_document_link(&self, id: &str, link: DocLink) -> Result<bool, StoreError> {
        let mut m = self.lock();
        let Some(d) = m.docs.iter_mut().find(|d| d.id == id) else {
            return Ok(false);
        };
        d.link = link;
        if link.scope == LinkScope::People {
            d.shares.retain(|(_, _, via_link)| !via_link);
        }
        Ok(true)
    }

    async fn join_document(&self, id: &str, user_id: i64) -> Result<(), StoreError> {
        let mut m = self.lock();
        if let Some(d) = m.docs.iter_mut().find(|d| d.id == id)
            && d.owner != user_id
            && !d.shares.iter().any(|(u, _, _)| *u == user_id)
        {
            d.shares.push((user_id, DocRole::Viewer, true));
        }
        Ok(())
    }

    async fn stop_sharing(&self, id: &str) -> Result<(), StoreError> {
        let mut m = self.lock();
        if let Some(d) = m.docs.iter_mut().find(|d| d.id == id) {
            d.shares.clear();
            d.link.scope = LinkScope::People;
            if d.lock.as_ref().is_some_and(|l| l.user != d.owner) {
                d.lock = None;
            }
        }
        Ok(())
    }

    async fn share_document(&self, id: &str, user_id: i64, role: DocRole) -> Result<(), StoreError> {
        let mut m = self.lock();
        if let Some(d) = m.docs.iter_mut().find(|d| d.id == id) {
            match d.shares.iter_mut().find(|(u, _, _)| *u == user_id) {
                Some(s) => *s = (user_id, role, false),
                None => d.shares.push((user_id, role, false)),
            }
            if !role.may_edit() && d.lock.as_ref().is_some_and(|l| l.user == user_id) {
                d.lock = None;
            }
        }
        Ok(())
    }

    async fn unshare_document(&self, id: &str, user_id: i64) -> Result<(), StoreError> {
        let mut m = self.lock();
        if let Some(d) = m.docs.iter_mut().find(|d| d.id == id) {
            d.shares.retain(|(u, _, _)| *u != user_id);
            if d.lock.as_ref().is_some_and(|l| l.user == user_id) {
                d.lock = None;
            }
        }
        Ok(())
    }

    async fn document_ids(&self) -> Result<Vec<String>, StoreError> {
        Ok(self.lock().docs.iter().map(|d| d.id.clone()).collect())
    }

    async fn assist_of(&self, user_id: i64) -> Result<AssistRecord, StoreError> {
        Ok(self.lock().users.iter().find(|u| u.account.user.id == user_id).map_or_else(AssistRecord::default, |u| {
            let mut keys = u.assist_keys.clone();
            keys.sort_by(|a, b| a.provider.cmp(&b.provider));
            AssistRecord { keys, preferred: u.assist_preferred.clone(), disabled: u.account.assist_disabled, consent: u.account.assist_consent }
        }))
    }

    async fn set_assist_key(&self, user_id: i64, provider: &str, sealed: &[u8], last4: &str) -> Result<(), StoreError> {
        if let Some(u) = self.lock().users.iter_mut().find(|u| u.account.user.id == user_id) {
            u.assist_keys.retain(|k| k.provider != provider);
            u.assist_keys.push(AssistKey { provider: provider.to_string(), sealed: sealed.to_vec(), last4: last4.to_string() });
        }
        Ok(())
    }

    async fn remove_assist_key(&self, user_id: i64, provider: &str) -> Result<(), StoreError> {
        if let Some(u) = self.lock().users.iter_mut().find(|u| u.account.user.id == user_id) {
            u.assist_keys.retain(|k| k.provider != provider);
        }
        Ok(())
    }

    async fn set_assist_preferred(&self, user_id: i64, provider: Option<&str>) -> Result<(), StoreError> {
        if let Some(u) = self.lock().users.iter_mut().find(|u| u.account.user.id == user_id) {
            u.assist_preferred = provider.map(str::to_string);
        }
        Ok(())
    }

    async fn set_assist_disabled(&self, user_id: i64, disabled: bool) -> Result<Option<Account>, StoreError> {
        Ok(self.lock().users.iter_mut().find(|u| u.account.user.id == user_id).map(|u| {
            u.account.assist_disabled = disabled;
            u.account.clone()
        }))
    }

    async fn set_assist_consent(&self, user_id: i64, version: Option<i32>) -> Result<Option<Consent>, StoreError> {
        Ok(self.lock().users.iter_mut().find(|u| u.account.user.id == user_id).and_then(|u| {
            u.account.assist_consent = version.map(|version| Consent { version, at: unix_now() });
            u.account.assist_consent
        }))
    }

    async fn assist_org(&self) -> Result<AssistOrg, StoreError> {
        Ok(self.lock().assist_org)
    }

    async fn set_assist_org(&self, org: AssistOrg, _by: Option<i64>) -> Result<(), StoreError> {
        self.lock().assist_org = org;
        Ok(())
    }

    async fn org_settings(&self) -> Result<OrgSettings, StoreError> {
        Ok(self.lock().org)
    }

    async fn set_org_settings(&self, settings: OrgSettings, _by: Option<i64>) -> Result<(), StoreError> {
        self.lock().org = settings;
        Ok(())
    }

    async fn oauth_client(&self, client_id: &str) -> Result<Option<OAuthClient>, StoreError> {
        Ok(self.lock().oauth.clients.get(client_id).cloned())
    }

    async fn save_oauth_client(&self, client: &OAuthClient) -> Result<(), StoreError> {
        self.lock().oauth.clients.insert(client.client_id.clone(), client.clone());
        Ok(())
    }

    async fn create_oauth_code(&self, hash: TokenHash, code: &OAuthCode, ttl: Duration) -> Result<(), StoreError> {
        self.lock().oauth.codes.insert(hash, (code.clone(), Instant::now() + ttl));
        Ok(())
    }

    async fn take_oauth_code(&self, hash: TokenHash) -> Result<Option<OAuthCode>, StoreError> {
        let mut m = self.lock();
        Ok(m.oauth.codes.remove(&hash).filter(|(_, expires)| *expires > Instant::now()).map(|(c, _)| c))
    }

    async fn create_grant(&self, grant: &NewGrant, tokens: NewTokens) -> Result<Option<Grant>, StoreError> {
        let mut m = self.lock();
        if !m.users.iter().any(|u| u.account.user.id == grant.user_id && !u.account.disabled) {
            return Ok(None);
        }
        m.oauth.next_grant += 1;
        let g = Grant {
            id: m.oauth.next_grant,
            user_id: grant.user_id,
            client_id: grant.client_id.clone(),
            client_name: grant.client_name.clone(),
            redirect_host: grant.redirect_host.clone(),
            resource: grant.resource.clone(),
            scope: grant.scope.clone(),
            created_at: unix_now(),
            last_used_at: None,
        };
        m.oauth.grants.push(MemGrant { grant: g.clone(), revoked: false });
        m.oauth.add_tokens(g.id, tokens, Instant::now());
        Ok(Some(g))
    }

    async fn access_grant(&self, token: TokenHash) -> Result<Option<(User, Grant)>, StoreError> {
        let mut m = self.lock();
        let now = Instant::now();
        let Some(grant_id) = m.oauth.tokens.get(&token).filter(|t| !t.refresh && t.expires > now).map(|t| t.grant_id) else {
            return Ok(None);
        };
        let Some(g) = m.oauth.standing(grant_id).cloned() else {
            return Ok(None);
        };
        let Some(user) = m.users.iter().find(|u| u.account.user.id == g.user_id && !u.account.disabled).map(|u| u.account.user.clone()) else {
            return Ok(None);
        };
        let at = unix_now();
        if let Some(mg) = m.oauth.grants.iter_mut().find(|x| x.grant.id == grant_id) {
            mg.grant.last_used_at = Some(at);
        }
        Ok(Some((user, Grant { last_used_at: Some(at), ..g })))
    }

    async fn refresh_grant(&self, token: TokenHash, tokens: NewTokens) -> Result<Refreshed, StoreError> {
        let mut m = self.lock();
        let now = Instant::now();
        let Some((grant_id, used)) = m.oauth.tokens.get(&token).filter(|t| t.refresh && t.expires > now).map(|t| (t.grant_id, t.used)) else {
            return Ok(Refreshed::Invalid);
        };
        if let Some(at) = used {
            let recent = now.duration_since(at) < REFRESH_REUSE_GRACE;
            if !recent {
                m.oauth.revoke(grant_id);
            }
            return Ok(Refreshed::Reused { recent });
        }
        let Some(g) = m.oauth.standing(grant_id).cloned() else {
            return Ok(Refreshed::Invalid);
        };
        if !m.users.iter().any(|u| u.account.user.id == g.user_id && !u.account.disabled) {
            return Ok(Refreshed::Invalid);
        }
        if let Some(t) = m.oauth.tokens.get_mut(&token) {
            t.used = Some(now);
        }
        m.oauth.add_tokens(grant_id, tokens, now);
        Ok(Refreshed::Done(g))
    }

    async fn revoke_oauth_token(&self, token: TokenHash) -> Result<(), StoreError> {
        let mut m = self.lock();
        match m.oauth.tokens.get(&token).map(|t| (t.grant_id, t.refresh)) {
            Some((grant_id, true)) => {
                m.oauth.revoke(grant_id);
            }
            Some((_, false)) => {
                m.oauth.tokens.remove(&token);
            }
            None => {}
        }
        Ok(())
    }

    async fn grants_of(&self, user_id: i64) -> Result<Vec<Grant>, StoreError> {
        let m = self.lock();
        Ok(m.oauth.grants.iter().rev().filter(|g| g.grant.user_id == user_id && !g.revoked).map(|g| g.grant.clone()).collect())
    }

    async fn revoke_grant(&self, user_id: i64, grant_id: i64) -> Result<bool, StoreError> {
        let mut m = self.lock();
        if !m.oauth.grants.iter().any(|g| g.grant.id == grant_id && g.grant.user_id == user_id && !g.revoked) {
            return Ok(false);
        }
        Ok(m.oauth.revoke(grant_id))
    }

    async fn revoke_grants_of(&self, user_id: i64) -> Result<u64, StoreError> {
        let mut m = self.lock();
        let ids: Vec<i64> = m.oauth.grants.iter().filter(|g| g.grant.user_id == user_id && !g.revoked).map(|g| g.grant.id).collect();
        for id in &ids {
            m.oauth.revoke(*id);
        }
        Ok(ids.len() as u64)
    }

    async fn purge_oauth(&self) -> Result<u64, StoreError> {
        let mut m = self.lock();
        let now = Instant::now();
        let o = &mut m.oauth;
        let before = o.codes.len() + o.tokens.len() + o.grants.len();
        o.codes.retain(|_, (_, e)| *e > now);
        let revoked: Vec<i64> = o.grants.iter().filter(|g| g.revoked).map(|g| g.grant.id).collect();
        o.tokens.retain(|_, t| t.expires > now && !revoked.contains(&t.grant_id));
        // Connections with no token left have lapsed (revoked ones are kept, as PostgreSQL keeps
        // them for a month).
        let live: std::collections::HashSet<i64> = o.tokens.values().map(|t| t.grant_id).collect();
        o.grants.retain(|g| g.revoked || live.contains(&g.grant.id));
        Ok((before - o.codes.len() - o.tokens.len() - o.grants.len()) as u64)
    }

    async fn create_template(&self, new: NewTemplate) -> Result<(), StoreError> {
        let mut m = self.lock();
        let now = unix_now();
        let mut fields = new.fields;
        let known: Vec<i64> = fields.people.iter().copied().filter(|p| m.person(*p).is_some()).collect();
        fields.people = known;
        m.templates.push(MemTemplate {
            id: new.id,
            app: new.app,
            fields,
            file_name: new.file_name,
            version: 1,
            file: new.file,
            thumbnail: None,
            created_by: new.created_by,
            created_at: now,
            updated_at: now,
            updated_by: new.created_by,
        });
        Ok(())
    }

    async fn templates(&self) -> Result<Vec<Template>, StoreError> {
        let m = self.lock();
        let mut list: Vec<Template> = m.templates.iter().map(|t| m.template_view(t)).collect();
        list.sort_by(|a, b| (a.client.to_lowercase(), a.name.to_lowercase(), &a.id).cmp(&(b.client.to_lowercase(), b.name.to_lowercase(), &b.id)));
        Ok(list)
    }

    async fn template(&self, id: &str) -> Result<Option<Template>, StoreError> {
        let m = self.lock();
        Ok(m.templates.iter().find(|t| t.id == id).map(|t| m.template_view(t)))
    }

    async fn set_template_fields(&self, id: &str, fields: &TemplateFields, by: Option<i64>) -> Result<bool, StoreError> {
        let mut m = self.lock();
        let mut fields = fields.clone();
        let known: Vec<i64> = fields.people.iter().copied().filter(|p| m.person(*p).is_some()).collect();
        fields.people = known;
        let Some(t) = m.templates.iter_mut().find(|t| t.id == id) else {
            return Ok(false);
        };
        t.fields = fields;
        t.updated_at = unix_now();
        t.updated_by = by;
        Ok(true)
    }

    async fn replace_template_file(&self, id: &str, file_name: &str, file: StoredFile, by: Option<i64>) -> Result<Option<Template>, StoreError> {
        let mut m = self.lock();
        let Some(i) = m.templates.iter().position(|t| t.id == id) else {
            return Ok(None);
        };
        let before = m.template_view(&m.templates[i]);
        let t = &mut m.templates[i];
        t.file_name = file_name.to_string();
        t.file = file;
        t.version += 1;
        t.updated_at = unix_now();
        t.updated_by = by;
        Ok(Some(before))
    }

    async fn set_template_thumbnail(&self, id: &str, thumbnail: Option<StoredFile>, by: Option<i64>) -> Result<Option<Template>, StoreError> {
        let mut m = self.lock();
        let Some(i) = m.templates.iter().position(|t| t.id == id) else {
            return Ok(None);
        };
        let before = m.template_view(&m.templates[i]);
        let t = &mut m.templates[i];
        t.thumbnail = thumbnail;
        t.updated_at = unix_now();
        t.updated_by = by;
        Ok(Some(before))
    }

    async fn delete_template(&self, id: &str) -> Result<bool, StoreError> {
        let mut m = self.lock();
        let before = m.templates.len();
        m.templates.retain(|t| t.id != id);
        Ok(m.templates.len() < before)
    }

    async fn template_ids(&self) -> Result<Vec<String>, StoreError> {
        Ok(self.lock().templates.iter().map(|t| t.id.clone()).collect())
    }

    async fn is_template_manager(&self, user_id: i64) -> Result<bool, StoreError> {
        Ok(self.lock().template_managers.contains(&user_id))
    }

    async fn template_managers(&self) -> Result<Vec<i64>, StoreError> {
        let mut list: Vec<i64> = self.lock().template_managers.iter().copied().collect();
        list.sort_unstable();
        Ok(list)
    }

    async fn set_template_manager(&self, user_id: i64, on: bool) -> Result<bool, StoreError> {
        let mut m = self.lock();
        if m.person(user_id).is_none() {
            return Ok(false);
        }
        if on {
            m.template_managers.insert(user_id);
        } else {
            m.template_managers.remove(&user_id);
        }
        Ok(true)
    }

    async fn template_settings(&self) -> Result<TemplateSettings, StoreError> {
        Ok(self.lock().template_settings)
    }

    async fn set_template_settings(&self, settings: TemplateSettings, _by: Option<i64>) -> Result<(), StoreError> {
        self.lock().template_settings = settings;
        Ok(())
    }

    async fn canva_org(&self) -> Result<CanvaOrg, StoreError> {
        Ok(self.lock().canva_org)
    }

    async fn set_canva_org(&self, org: CanvaOrg, _by: Option<i64>) -> Result<(), StoreError> {
        self.lock().canva_org = org;
        Ok(())
    }

    async fn canva_credentials(&self) -> Result<Option<CanvaCredentials>, StoreError> {
        Ok(self.lock().canva_credentials.clone())
    }

    async fn set_canva_credentials(&self, creds: Option<(&str, &[u8])>, by: Option<i64>) -> Result<(), StoreError> {
        let mut m = self.lock();
        let set_by = by.and_then(|id| m.users.iter().find(|u| u.account.user.id == id)).map(|u| {
            let user = &u.account.user;
            if user.display_name.trim().is_empty() { user.email.clone() } else { user.display_name.clone() }
        });
        m.canva_credentials = creds.map(|(client_id, sealed)| CanvaCredentials {
            client_id: client_id.to_string(),
            sealed_secret: sealed.to_vec(),
            set_at: unix_now(),
            set_by,
        });
        Ok(())
    }

    async fn canva_of(&self, user_id: i64) -> Result<CanvaRecord, StoreError> {
        Ok(self.lock().users.iter().find(|u| u.account.user.id == user_id).map(|u| u.canva.clone()).unwrap_or_default())
    }

    async fn set_canva_disabled(&self, user_id: i64, disabled: bool) -> Result<bool, StoreError> {
        Ok(self.lock().users.iter_mut().find(|u| u.account.user.id == user_id).map(|u| u.canva.disabled = disabled).is_some())
    }

    async fn canva_disabled_accounts(&self) -> Result<Vec<i64>, StoreError> {
        Ok(self.lock().users.iter().filter(|u| u.canva.disabled).map(|u| u.account.user.id).collect())
    }

    async fn set_canva_consent(&self, user_id: i64, version: Option<i32>) -> Result<(), StoreError> {
        if let Some(u) = self.lock().users.iter_mut().find(|u| u.account.user.id == user_id) {
            u.canva.consent = version.map(|version| Consent { version, at: unix_now() });
        }
        Ok(())
    }

    async fn save_canva_tokens(&self, user_id: i64, tokens: &CanvaTokens) -> Result<(), StoreError> {
        if let Some(u) = self.lock().users.iter_mut().find(|u| u.account.user.id == user_id) {
            let mut t = tokens.clone();
            if let Some(old) = &u.canva.tokens {
                t.connected_at = old.connected_at;
            }
            u.canva.tokens = Some(t);
        }
        Ok(())
    }

    async fn delete_canva_tokens(&self, user_id: i64) -> Result<bool, StoreError> {
        Ok(self.lock().users.iter_mut().find(|u| u.account.user.id == user_id).and_then(|u| u.canva.tokens.take()).is_some())
    }
}
