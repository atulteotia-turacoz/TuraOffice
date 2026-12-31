//! The PostgreSQL store: one pipelined connection, opened again when it drops, and the schema
//! migrations applied at startup.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio_postgres::error::SqlState;
use tokio_postgres::{Client, Config, NoTls};

use crate::crypto::{CodeHash, TokenHash};
use crate::store::{
    Access, Account, AssistKey, AssistOrg, AssistRecord, CanvaCredentials, CanvaOrg, CanvaRecord, CanvaTokens, Consent, DocLink, DocLock, DocRole,
    DocVersion, Document, Grant, Invite, LinkScope, Locking, Login, NewDocument, NewGrant, NewInvite, NewTemplate, NewTokens, NewUser, NewVersion,
    OAuthClient, OAuthCode, OrgSettings, Person, REFRESH_REUSE_GRACE, Refreshed, Role, Saved, Store, StoreError, StoredFile, Template,
    TemplateFields, TemplateSettings, TemplateVisibility, User,
};

/// The migrations, in order. Each runs once, inside the startup transaction.
pub const MIGRATIONS: &[(i32, &str)] = &[
    (1, include_str!("../migrations/0001_users_sessions.sql")),
    (2, include_str!("../migrations/0002_invites_admins.sql")),
    (3, include_str!("../migrations/0003_roles_apps.sql")),
    (4, include_str!("../migrations/0004_turaexcel.sql")),
    (5, include_str!("../migrations/0005_documents.sql")),
    (6, include_str!("../migrations/0006_turaexcel_documents.sql")),
    (7, include_str!("../migrations/0007_assist.sql")),
    (8, include_str!("../migrations/0008_assist_consent.sql")),
    (9, include_str!("../migrations/0009_claude_connector.sql")),
    (10, include_str!("../migrations/0010_link_sharing.sql")),
    (11, include_str!("../migrations/0011_templates.sql")),
    (12, include_str!("../migrations/0012_canva.sql")),
    (13, include_str!("../migrations/0013_canva_credentials.sql")),
];

/// How long connecting to the database may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

pub struct PgStore {
    config: Config,
    /// A schema to work in instead of the default search path (the tests' own schema).
    schema: Option<String>,
    client: Mutex<Option<Arc<Client>>>,
}

fn unavailable(e: impl std::fmt::Display) -> StoreError {
    StoreError::Unavailable(e.to_string())
}

/// Whether `s` is a plain lowercase SQL identifier, safe to put in a statement unquoted.
pub fn plain_identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

impl PgStore {
    /// Reads the connection URL (never logged) and connects once, applying the migrations. `schema`
    /// is created when missing and used for everything.
    pub async fn open(url: &str, schema: Option<&str>) -> Result<PgStore, String> {
        let mut config: Config = url.parse().map_err(|_| "TURAOFFICE_DATABASE_URL is not a valid PostgreSQL URL".to_string())?;
        config.connect_timeout(CONNECT_TIMEOUT);
        if let Some(s) = schema
            && !plain_identifier(s)
        {
            return Err(format!("`{s}` is not a plain schema name"));
        }
        let store = PgStore { config, schema: schema.map(str::to_string), client: Mutex::new(None) };
        let mut client = store.connect().await.map_err(|e| format!("can't connect to the database: {e}"))?;
        migrate(&mut client).await.map_err(|e| format!("can't apply the database migrations: {e}"))?;
        *store.client.lock().await = Some(Arc::new(client));
        Ok(store)
    }

    async fn connect(&self) -> Result<Client, tokio_postgres::Error> {
        let (client, connection) = self.config.connect(NoTls).await?;
        tokio::spawn(async move {
            if let Err(e) = connection.await {
                log::warn!("database connection ended: {e}");
            }
        });
        if let Some(schema) = &self.schema {
            client.batch_execute(&format!("CREATE SCHEMA IF NOT EXISTS {schema}; SET search_path TO {schema}")).await?;
        }
        Ok(client)
    }

    /// The live connection, opened again when the last one dropped.
    async fn client(&self) -> Result<Arc<Client>, StoreError> {
        let mut slot = self.client.lock().await;
        if let Some(c) = slot.as_ref()
            && !c.is_closed()
        {
            return Ok(c.clone());
        }
        let c = Arc::new(self.connect().await.map_err(unavailable)?);
        *slot = Some(c.clone());
        Ok(c)
    }

    /// Drops the schema given to [`PgStore::open`] and everything in it (tests clean up with it).
    pub async fn drop_schema(&self) -> Result<(), String> {
        let Some(schema) = &self.schema else {
            return Err("no schema of its own".into());
        };
        let c = self.client().await.map_err(|e| format!("{e:?}"))?;
        c.batch_execute(&format!("DROP SCHEMA IF EXISTS {schema} CASCADE")).await.map_err(|e| e.to_string())
    }
}

/// Applies the migrations not yet recorded in `schema_migrations`, all in one transaction.
pub async fn migrate(client: &mut Client) -> Result<Vec<i32>, tokio_postgres::Error> {
    client
        .batch_execute("CREATE TABLE IF NOT EXISTS schema_migrations (version integer PRIMARY KEY, applied_at timestamptz NOT NULL DEFAULT now())")
        .await?;
    let tx = client.transaction().await?;
    // One server migrates at a time.
    tx.batch_execute("LOCK TABLE schema_migrations IN EXCLUSIVE MODE").await?;
    let done: Vec<i32> = tx.query("SELECT version FROM schema_migrations", &[]).await?.iter().map(|r| r.get(0)).collect();
    let mut applied = Vec::new();
    for (version, sql) in MIGRATIONS {
        if done.contains(version) {
            continue;
        }
        tx.batch_execute(sql).await?;
        tx.execute("INSERT INTO schema_migrations (version) VALUES ($1)", &[version]).await?;
        applied.push(*version);
    }
    tx.commit().await?;
    Ok(applied)
}

/// The columns [`user`] reads, from `users`.
const USER_COLS: &str = "id, email, display_name, role, apps";
/// The columns [`account`] reads, from `users`.
const ACCOUNT_COLS: &str = "id, email, display_name, role, apps, disabled_at IS NOT NULL, extract(epoch FROM created_at)::bigint, \
     extract(epoch FROM last_login_at)::bigint, assist_disabled, assist_consent_version, extract(epoch FROM assist_consent_at)::bigint";
/// The columns [`invite`] reads, from `invites`.
const INVITE_COLS: &str = "id, label, created_by, extract(epoch FROM created_at)::bigint, extract(epoch FROM expires_at)::bigint, \
     max_uses, uses, revoked_at IS NOT NULL, (expires_at IS NOT NULL AND expires_at <= now()), apps";
/// The conditions under which an invite can be used now.
const INVITE_USABLE: &str = "revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now()) AND uses < max_uses";

fn user(row: &tokio_postgres::Row) -> User {
    let role: String = row.get(3);
    // The table's check allows only the three names.
    User { id: row.get(0), email: row.get(1), display_name: row.get(2), role: Role::parse(&role).unwrap_or(Role::User), apps: row.get(4) }
}

fn account(row: &tokio_postgres::Row) -> Account {
    Account {
        user: user(row),
        disabled: row.get(5),
        created_at: row.get(6),
        last_login_at: row.get(7),
        assist_disabled: row.get(8),
        assist_consent: consent(row.get(9), row.get(10)),
    }
}

/// A consent from its two columns (both set while it stands).
fn consent(version: Option<i32>, at: Option<i64>) -> Option<Consent> {
    Some(Consent { version: version?, at: at? })
}

fn invite(row: &tokio_postgres::Row) -> Invite {
    Invite {
        id: row.get(0),
        label: row.get(1),
        created_by: row.get(2),
        created_at: row.get(3),
        expires_at: row.get(4),
        max_uses: row.get(5),
        uses: row.get(6),
        revoked: row.get(7),
        expired: row.get(8),
        apps: row.get(9),
    }
}

/// The superadmins who can sign in, locked for the statement.
const SUPERS: &str = "SELECT id FROM users WHERE role = 'superadmin' AND disabled_at IS NULL FOR UPDATE";
/// Holds a change to account `$1` back when it is the last superadmin who can sign in.
const LAST_SUPERADMIN_GUARD: &str =
    "AND (role <> 'superadmin' OR disabled_at IS NOT NULL OR (SELECT count(*) FROM supers WHERE supers.id <> $1) > 0)";

fn secs(d: Duration) -> i64 {
    i64::try_from(d.as_secs()).unwrap_or(i64::MAX)
}

fn unique_violation(e: &tokio_postgres::Error) -> bool {
    e.code() == Some(&SqlState::UNIQUE_VIOLATION)
}

/// Whether document `d`'s link gives access now.
const LINK_OPEN: &str = "(d.link_scope <> 'people' AND (d.link_expires_at IS NULL OR d.link_expires_at > now()))";

/// A document as the account in parameter `user` (`$1` or `$2`) sees it; [`document`] reads the
/// row. `listed`: only those in the account's lists (theirs, shared with them by name, or whose
/// link they opened while it works); otherwise also every document whose link works, with the
/// link's role.
fn doc_select(user: &str, listed: bool) -> String {
    let filter = if listed {
        format!("d.owner_id = {user} OR (s.user_id IS NOT NULL AND (NOT s.via_link OR {LINK_OPEN}))")
    } else {
        format!("d.owner_id = {user} OR (s.user_id IS NOT NULL AND NOT s.via_link) OR {LINK_OPEN}")
    };
    format!(
        "SELECT d.id, d.app, d.name, d.version, d.size, o.id, o.display_name, o.email, \
         CASE WHEN d.owner_id = {user} THEN 'owner' WHEN s.user_id IS NOT NULL AND NOT s.via_link THEN s.role ELSE d.link_role END, \
         extract(epoch FROM d.created_at)::bigint, extract(epoch FROM d.updated_at)::bigint, \
         ub.id, ub.display_name, ub.email, lu.id, lu.display_name, lu.email, d.lock_token, extract(epoch FROM d.lock_expires_at)::bigint, \
         d.link_scope, d.link_role, extract(epoch FROM d.link_expires_at)::bigint \
         FROM documents d JOIN users o ON o.id = d.owner_id \
         LEFT JOIN document_shares s ON s.document_id = d.id AND s.user_id = {user} \
         LEFT JOIN users ub ON ub.id = d.updated_by \
         LEFT JOIN users lu ON lu.id = d.lock_user AND d.lock_expires_at > now() \
         WHERE ({filter})"
    )
}

fn doc_role(s: &str) -> Option<DocRole> {
    match s {
        "owner" => Some(DocRole::Owner),
        "editor" => Some(DocRole::Editor),
        "viewer" => Some(DocRole::Viewer),
        _ => None,
    }
}

/// A person from three columns (id, name, email) starting at `at`, when the id isn't NULL.
fn person(row: &tokio_postgres::Row, at: usize) -> Option<Person> {
    let id: Option<i64> = row.get(at);
    id.map(|id| Person { id, name: row.get(at + 1), email: row.get(at + 2) })
}

fn document(row: &tokio_postgres::Row) -> Option<Document> {
    let role: Option<String> = row.get(8);
    let role = doc_role(role.as_deref()?)?;
    let scope: String = row.get(19);
    let link_role: String = row.get(20);
    let link = DocLink {
        scope: LinkScope::parse(&scope).unwrap_or_default(),
        role: doc_role(&link_role).filter(|r| *r != DocRole::Owner).unwrap_or(DocRole::Viewer),
        expires_at: row.get(21),
    };
    let lock = match (person(row, 14), row.get::<_, Option<String>>(17), row.get::<_, Option<i64>>(18)) {
        (Some(holder), Some(token), Some(expires_at)) => Some(DocLock { holder, token, expires_at }),
        _ => None,
    };
    Some(Document {
        id: row.get(0),
        app: row.get(1),
        name: row.get(2),
        version: row.get(3),
        size: row.get(4),
        owner: person(row, 5)?,
        role,
        created_at: row.get(9),
        updated_at: row.get(10),
        updated_by: person(row, 11),
        lock,
        link,
    })
}

/// The columns [`doc_version`] reads, from `document_versions v LEFT JOIN users u`.
const VERSION_SELECT: &str = "SELECT v.version, v.size, v.sha256, v.blob, u.id, u.display_name, u.email, extract(epoch FROM v.created_at)::bigint \
     FROM document_versions v LEFT JOIN users u ON u.id = v.author_id WHERE v.document_id = $1";

fn doc_version(row: &tokio_postgres::Row) -> DocVersion {
    let sha: Vec<u8> = row.get(2);
    DocVersion {
        version: row.get(0),
        size: row.get(1),
        sha256: sha.try_into().unwrap_or([0; 32]),
        blob: row.get(3),
        author: person(row, 4),
        created_at: row.get(7),
    }
}

fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// The columns [`grant`] reads, from `oauth_grants g`.
const GRANT_COLS: &str = "g.id, g.user_id, g.client_id, g.client_name, g.redirect_host, g.resource, g.scope, \
     extract(epoch FROM g.created_at)::bigint, extract(epoch FROM g.last_used_at)::bigint";

fn grant(row: &tokio_postgres::Row, at: usize) -> Grant {
    Grant {
        id: row.get(at),
        user_id: row.get(at + 1),
        client_id: row.get(at + 2),
        client_name: row.get(at + 3),
        redirect_host: row.get(at + 4),
        resource: row.get(at + 5),
        scope: row.get(at + 6),
        created_at: row.get(at + 7),
        last_used_at: row.get(at + 8),
    }
}

/// A template with its people, from `templates t`; [`template`] reads the row.
const TEMPLATE_SELECT: &str = "SELECT t.id, t.app, t.name, t.client, t.category, t.description, t.visibility, t.file_name, t.version, \
     t.size, t.sha256, t.blob, t.thumb_blob, t.thumb_size, t.thumb_sha256, cb.id, cb.display_name, cb.email, \
     extract(epoch FROM t.created_at)::bigint, extract(epoch FROM t.updated_at)::bigint, ub.id, ub.display_name, ub.email, \
     COALESCE((SELECT array_agg(u.id ORDER BY u.email) FROM template_people p JOIN users u ON u.id = p.user_id WHERE p.template_id = t.id), '{}'), \
     COALESCE((SELECT array_agg(u.display_name ORDER BY u.email) FROM template_people p JOIN users u ON u.id = p.user_id WHERE p.template_id = t.id), '{}'), \
     COALESCE((SELECT array_agg(u.email ORDER BY u.email) FROM template_people p JOIN users u ON u.id = p.user_id WHERE p.template_id = t.id), '{}') \
     FROM templates t LEFT JOIN users cb ON cb.id = t.created_by LEFT JOIN users ub ON ub.id = t.updated_by";

fn sha(v: Vec<u8>) -> [u8; 32] {
    v.try_into().unwrap_or([0; 32])
}

fn template(row: &tokio_postgres::Row) -> Template {
    let visibility: String = row.get(6);
    let thumb_blob: Option<String> = row.get(12);
    let thumb_size: Option<i64> = row.get(13);
    let thumb_sha: Option<Vec<u8>> = row.get(14);
    let thumbnail = match (thumb_blob, thumb_size, thumb_sha) {
        (Some(blob), Some(size), Some(s)) => Some(StoredFile { size, sha256: sha(s), blob }),
        _ => None,
    };
    let ids: Vec<i64> = row.get(23);
    let names: Vec<String> = row.get(24);
    let emails: Vec<String> = row.get(25);
    let people = ids.into_iter().zip(names).zip(emails).map(|((id, name), email)| Person { id, name, email }).collect();
    Template {
        id: row.get(0),
        app: row.get(1),
        name: row.get(2),
        client: row.get(3),
        category: row.get(4),
        description: row.get(5),
        visibility: TemplateVisibility::parse(&visibility).unwrap_or_default(),
        people,
        file_name: row.get(7),
        version: row.get(8),
        file: StoredFile { size: row.get(9), sha256: sha(row.get(10)), blob: row.get(11) },
        thumbnail,
        created_by: person(row, 15),
        created_at: row.get(18),
        updated_at: row.get(19),
        updated_by: person(row, 20),
    }
}

/// Clears the edit lock (an assignment list for `UPDATE documents`).
const NO_LOCK: &str = "lock_user = NULL, lock_token = NULL, lock_expires_at = NULL";

impl PgStore {
    /// Changes the account `id` with `change` (an assignment list) unless that would leave no
    /// superadmin who can sign in; `demotes` says whether it could. One statement: the active
    /// superadmins are locked first, so two changes at once can't both pass the check.
    async fn guarded_change(&self, id: i64, change: &str, demotes: bool, end_sessions: bool) -> Result<Option<Account>, StoreError> {
        let c = self.client().await?;
        let guard = if demotes { LAST_SUPERADMIN_GUARD } else { "" };
        let drop = if end_sessions { ", gone AS (DELETE FROM sessions WHERE user_id IN (SELECT id FROM changed))" } else { "" };
        let sql = format!(
            "WITH supers AS ({SUPERS}), \
             changed AS (UPDATE users SET {change}, updated_at = now() WHERE id = $1 {guard} RETURNING {ACCOUNT_COLS}){drop} \
             SELECT * FROM changed"
        );
        if let Some(row) = c.query_opt(&sql, &[&id]).await.map_err(unavailable)? {
            return Ok(Some(account(&row)));
        }
        // Nothing changed: no such account, or the guard held.
        let exists = c.query_opt("SELECT 1 FROM users WHERE id = $1", &[&id]).await.map_err(unavailable)?.is_some();
        if exists { Err(StoreError::LastSuperadmin) } else { Ok(None) }
    }
}

impl Store for PgStore {
    async fn ping(&self) -> Result<(), StoreError> {
        self.client().await?.simple_query("SELECT 1").await.map(|_| ()).map_err(unavailable)
    }

    async fn create_user(&self, new: NewUser) -> Result<User, StoreError> {
        let c = self.client().await?;
        let (email, display_name, password_hash, role) = (&new.email, &new.display_name, &new.password_hash, new.role.name());
        let result = match new.invite {
            None => c
                .query_opt(
                    &format!(
                        "INSERT INTO users (email, display_name, password_hash, role, apps) VALUES ($1, $2, $3, $4, $5) \
                         ON CONFLICT (email) DO NOTHING RETURNING {USER_COLS}"
                    ),
                    &[email, display_name, password_hash, &role, &new.apps],
                )
                .await
                .map(|row| row.as_ref().map(user).ok_or(StoreError::Taken)),
            // One statement, so taking a use of the invite and creating the account succeed or fail
            // together: an email that is taken rolls the use back. Concurrent registrations queue on
            // the invite's row, and each sees the uses the one before it took.
            Some(code) => c
                .query_opt(
                    &format!(
                        "WITH inv AS (UPDATE invites SET uses = uses + 1 WHERE code_hash = $5 AND {INVITE_USABLE} RETURNING id, apps) \
                         INSERT INTO users (email, display_name, password_hash, role, invite_id, apps) \
                         SELECT $1, $2, $3, $4, inv.id, inv.apps FROM inv RETURNING {USER_COLS}"
                    ),
                    &[email, display_name, password_hash, &role, &code.as_slice()],
                )
                .await
                .map(|row| row.as_ref().map(user).ok_or(StoreError::BadInvite)),
        };
        match result {
            Ok(r) => r,
            Err(e) if unique_violation(&e) => Err(StoreError::Taken),
            Err(e) => Err(unavailable(e)),
        }
    }

    async fn invite_usable(&self, code: CodeHash) -> Result<bool, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(&format!("SELECT 1 FROM invites WHERE code_hash = $1 AND {INVITE_USABLE}"), &[&code.as_slice()])
            .await
            .map_err(unavailable)?;
        Ok(row.is_some())
    }

    async fn find_login(&self, email: &str) -> Result<Option<Login>, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(&format!("SELECT {USER_COLS}, password_hash, disabled_at IS NOT NULL FROM users WHERE email = $1"), &[&email])
            .await
            .map_err(unavailable)?;
        Ok(row.map(|r| Login { user: user(&r), password_hash: r.get(5), disabled: r.get(6) }))
    }

    async fn account(&self, user_id: i64) -> Result<Option<Account>, StoreError> {
        let c = self.client().await?;
        let row = c.query_opt(&format!("SELECT {ACCOUNT_COLS} FROM users WHERE id = $1"), &[&user_id]).await.map_err(unavailable)?;
        Ok(row.as_ref().map(account))
    }

    async fn record_login(&self, user_id: i64) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute("UPDATE users SET last_login_at = now() WHERE id = $1", &[&user_id]).await.map(|_| ()).map_err(unavailable)
    }

    async fn find_account(&self, email: &str) -> Result<Option<Account>, StoreError> {
        let c = self.client().await?;
        let row = c.query_opt(&format!("SELECT {ACCOUNT_COLS} FROM users WHERE email = $1"), &[&email]).await.map_err(unavailable)?;
        Ok(row.as_ref().map(account))
    }

    async fn create_session(&self, token: TokenHash, user_id: i64, ttl: Duration) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            "INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ($1, $2, now() + ($3::bigint * interval '1 second'))",
            &[&token.as_slice(), &user_id, &secs(ttl)],
        )
        .await
        .map(|_| ())
        .map_err(unavailable)
    }

    async fn session_user(&self, token: TokenHash, ttl: Duration) -> Result<Option<User>, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(
                "WITH s AS (UPDATE sessions SET last_seen_at = now(), expires_at = now() + ($2::bigint * interval '1 second') \
                 WHERE token_hash = $1 AND expires_at > now() RETURNING user_id) \
                 SELECT u.id, u.email, u.display_name, u.role, u.apps FROM users u JOIN s ON s.user_id = u.id WHERE u.disabled_at IS NULL",
                &[&token.as_slice(), &secs(ttl)],
            )
            .await
            .map_err(unavailable)?;
        Ok(row.as_ref().map(user))
    }

    async fn delete_session(&self, token: TokenHash) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute("DELETE FROM sessions WHERE token_hash = $1", &[&token.as_slice()]).await.map(|_| ()).map_err(unavailable)
    }

    async fn set_display_name(&self, user_id: i64, display_name: &str) -> Result<Option<User>, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(
                &format!("UPDATE users SET display_name = $2, updated_at = now() WHERE id = $1 RETURNING {USER_COLS}"),
                &[&user_id, &display_name],
            )
            .await
            .map_err(unavailable)?;
        Ok(row.as_ref().map(user))
    }

    async fn password_hash(&self, user_id: i64) -> Result<Option<String>, StoreError> {
        let c = self.client().await?;
        let row = c.query_opt("SELECT password_hash FROM users WHERE id = $1", &[&user_id]).await.map_err(unavailable)?;
        Ok(row.map(|r| r.get(0)))
    }

    async fn set_password(&self, user_id: i64, password_hash: &str, keep: Option<TokenHash>) -> Result<bool, StoreError> {
        let c = self.client().await?;
        let keep: Option<&[u8]> = keep.as_ref().map(|k| k.as_slice());
        // One statement, so the new hash and the ended sessions land together.
        let row = c
            .query_one(
                "WITH u AS (UPDATE users SET password_hash = $2, updated_at = now() WHERE id = $1 RETURNING id), \
                 d AS (DELETE FROM sessions WHERE user_id IN (SELECT id FROM u) AND ($3::bytea IS NULL OR token_hash <> $3)) \
                 SELECT count(*) FROM u",
                &[&user_id, &password_hash, &keep],
            )
            .await
            .map_err(unavailable)?;
        Ok(row.get::<_, i64>(0) > 0)
    }

    async fn purge_expired(&self) -> Result<u64, StoreError> {
        let c = self.client().await?;
        c.execute("DELETE FROM sessions WHERE expires_at <= now()", &[]).await.map_err(unavailable)
    }

    async fn create_invite(&self, new: NewInvite) -> Result<Invite, StoreError> {
        let c = self.client().await?;
        let expires: Option<i64> = new.expires_in.map(secs);
        let row = c
            .query_one(
                &format!(
                    "INSERT INTO invites (code_hash, label, created_by, expires_at, max_uses, apps) \
                     VALUES ($1, $2, $3, CASE WHEN $4::bigint IS NULL THEN NULL ELSE now() + ($4::bigint * interval '1 second') END, $5, $6) \
                     RETURNING {INVITE_COLS}"
                ),
                &[&new.code_hash.as_slice(), &new.label, &new.created_by, &expires, &new.max_uses, &new.apps],
            )
            .await
            .map_err(unavailable)?;
        Ok(invite(&row))
    }

    async fn list_invites(&self) -> Result<Vec<Invite>, StoreError> {
        let c = self.client().await?;
        let rows = c.query(&format!("SELECT {INVITE_COLS} FROM invites ORDER BY id DESC"), &[]).await.map_err(unavailable)?;
        Ok(rows.iter().map(invite).collect())
    }

    async fn revoke_invite(&self, id: i64) -> Result<Option<Invite>, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(&format!("UPDATE invites SET revoked_at = coalesce(revoked_at, now()) WHERE id = $1 RETURNING {INVITE_COLS}"), &[&id])
            .await
            .map_err(unavailable)?;
        Ok(row.as_ref().map(invite))
    }

    async fn list_accounts(&self) -> Result<Vec<Account>, StoreError> {
        let c = self.client().await?;
        let rows = c.query(&format!("SELECT {ACCOUNT_COLS} FROM users ORDER BY id"), &[]).await.map_err(unavailable)?;
        Ok(rows.iter().map(account).collect())
    }

    async fn set_disabled(&self, user_id: i64, disabled: bool) -> Result<Option<Account>, StoreError> {
        if disabled {
            self.guarded_change(user_id, "disabled_at = coalesce(disabled_at, now())", true, true).await
        } else {
            self.guarded_change(user_id, "disabled_at = NULL", false, false).await
        }
    }

    async fn set_role(&self, user_id: i64, role: Role) -> Result<Option<Account>, StoreError> {
        // The name comes from the enum, never from a request.
        let change = format!("role = '{}'", role.name());
        self.guarded_change(user_id, &change, role != Role::Superadmin, false).await
    }

    async fn set_apps(&self, user_id: i64, apps: &[String]) -> Result<Option<Account>, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(&format!("UPDATE users SET apps = $2, updated_at = now() WHERE id = $1 RETURNING {ACCOUNT_COLS}"), &[&user_id, &apps])
            .await
            .map_err(unavailable)?;
        Ok(row.as_ref().map(account))
    }

    async fn delete_user(&self, user_id: i64) -> Result<bool, StoreError> {
        let c = self.client().await?;
        let sql = format!(
            "WITH supers AS ({SUPERS}), gone AS (DELETE FROM users WHERE id = $1 {LAST_SUPERADMIN_GUARD} RETURNING id) SELECT count(*) FROM gone"
        );
        let deleted = c.query_one(&sql, &[&user_id]).await.map_err(unavailable)?.get::<_, i64>(0) > 0;
        if deleted {
            return Ok(true);
        }
        let exists = c.query_opt("SELECT 1 FROM users WHERE id = $1", &[&user_id]).await.map_err(unavailable)?.is_some();
        if exists { Err(StoreError::LastSuperadmin) } else { Ok(false) }
    }

    async fn create_document(&self, new: NewDocument) -> Result<(), StoreError> {
        let c = self.client().await?;
        // One statement: the document and its first version exist together or not at all.
        c.execute(
            "WITH d AS (INSERT INTO documents (id, app, name, owner_id, size, updated_by, link_scope, link_role, link_expires_at) \
             VALUES ($1, $2, $3, $4, $5, $4, $8, $9, to_timestamp($10::bigint)) RETURNING id) \
             INSERT INTO document_versions (document_id, version, size, sha256, blob, author_id) SELECT id, 1, $5, $6, $7, $4 FROM d",
            &[
                &new.id,
                &new.app,
                &new.name,
                &new.owner_id,
                &new.first.size,
                &new.first.sha256.as_slice(),
                &new.first.blob,
                &new.link.scope.name(),
                &new.link.role.name(),
                &new.link.expires_at,
            ],
        )
        .await
        .map(|_| ())
        .map_err(unavailable)
    }

    async fn documents_of(&self, user_id: i64) -> Result<Vec<Document>, StoreError> {
        let c = self.client().await?;
        let rows = c.query(&format!("{} ORDER BY d.updated_at DESC, d.id", doc_select("$1", true)), &[&user_id]).await.map_err(unavailable)?;
        Ok(rows.iter().filter_map(document).collect())
    }

    async fn document(&self, id: &str, user_id: i64) -> Result<Option<Document>, StoreError> {
        let c = self.client().await?;
        let row = c.query_opt(&format!("{} AND d.id = $1", doc_select("$2", false)), &[&id, &user_id]).await.map_err(unavailable)?;
        Ok(row.as_ref().and_then(document))
    }

    async fn document_version(&self, id: &str, version: Option<i32>) -> Result<Option<DocVersion>, StoreError> {
        let c = self.client().await?;
        let row = match version {
            Some(n) => c.query_opt(&format!("{VERSION_SELECT} AND v.version = $2"), &[&id, &n]).await,
            None => c.query_opt(&format!("{VERSION_SELECT} AND v.version = (SELECT version FROM documents WHERE id = $1)"), &[&id]).await,
        }
        .map_err(unavailable)?;
        Ok(row.as_ref().map(doc_version))
    }

    async fn document_versions(&self, id: &str) -> Result<Vec<DocVersion>, StoreError> {
        let c = self.client().await?;
        let rows = c.query(&format!("{VERSION_SELECT} ORDER BY v.version DESC"), &[&id]).await.map_err(unavailable)?;
        Ok(rows.iter().map(doc_version).collect())
    }

    async fn save_document(&self, id: &str, user_id: i64, base: i32, lock_token: &str, new: NewVersion, ttl: Duration) -> Result<Saved, StoreError> {
        let c = self.client().await?;
        // One statement: the row is locked by the UPDATE, and a save waiting on another sees the
        // version that one wrote, so two saves from the same version can't both succeed.
        let row = c
            .query_opt(
                "WITH d AS (UPDATE documents SET version = version + 1, size = $5, updated_at = now(), updated_by = $2, \
                 lock_expires_at = now() + ($8::bigint * interval '1 millisecond') \
                 WHERE id = $1 AND version = $3 AND lock_user = $2 AND lock_token = $4 RETURNING id, version), \
                 v AS (INSERT INTO document_versions (document_id, version, size, sha256, blob, author_id) SELECT id, version, $5, $6, $7, $2 FROM d) \
                 SELECT version FROM d",
                &[&id, &user_id, &base, &lock_token, &new.size, &new.sha256.as_slice(), &new.blob, &millis(ttl)],
            )
            .await
            .map_err(unavailable)?;
        if let Some(r) = row {
            return Ok(Saved::Done(r.get(0)));
        }
        // Why not (for the answer only; nothing changed).
        let Some(r) = c
            .query_opt("SELECT version, lock_user, lock_token, coalesce(lock_expires_at > now(), false) FROM documents WHERE id = $1", &[&id])
            .await
            .map_err(unavailable)?
        else {
            return Ok(Saved::Gone);
        };
        let (holder, token, live): (Option<i64>, Option<String>, bool) = (r.get(1), r.get(2), r.get(3));
        Ok(if holder.is_some_and(|h| h != user_id) && live {
            Saved::Locked
        } else if holder != Some(user_id) || token.as_deref() != Some(lock_token) {
            Saved::NoLock
        } else {
            // The caller holds the lock, so the version moved on (a newer one was saved).
            Saved::Conflict
        })
    }

    async fn restore_document(&self, id: &str, user_id: i64, from: i32) -> Result<Saved, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(
                "WITH src AS (SELECT size, sha256, blob FROM document_versions WHERE document_id = $1 AND version = $3), \
                 d AS (UPDATE documents SET version = version + 1, size = (SELECT size FROM src), updated_at = now(), updated_by = $2 \
                 WHERE id = $1 AND EXISTS (SELECT 1 FROM src) \
                 AND (lock_user IS NULL OR lock_user = $2 OR lock_expires_at IS NULL OR lock_expires_at <= now()) RETURNING id, version), \
                 v AS (INSERT INTO document_versions (document_id, version, size, sha256, blob, author_id) \
                 SELECT d.id, d.version, src.size, src.sha256, src.blob, $2 FROM d, src) \
                 SELECT version FROM d",
                &[&id, &user_id, &from],
            )
            .await
            .map_err(unavailable)?;
        if let Some(r) = row {
            return Ok(Saved::Done(r.get(0)));
        }
        if c.query_opt("SELECT 1 FROM documents WHERE id = $1", &[&id]).await.map_err(unavailable)?.is_none() {
            return Ok(Saved::Gone);
        }
        let exists =
            c.query_opt("SELECT 1 FROM document_versions WHERE document_id = $1 AND version = $2", &[&id, &from]).await.map_err(unavailable)?;
        Ok(if exists.is_none() { Saved::NoVersion } else { Saved::Locked })
    }

    async fn lock_document(&self, id: &str, user_id: i64, token: &str, ttl: Duration) -> Result<Locking, StoreError> {
        let c = self.client().await?;
        // One statement, so two people asking at once can't both get the lock.
        let row = c
            .query_opt(
                "UPDATE documents SET lock_token = CASE WHEN lock_user = $2 AND lock_expires_at > now() THEN lock_token ELSE $3 END, \
                 lock_user = $2, lock_expires_at = now() + ($4::bigint * interval '1 millisecond') \
                 WHERE id = $1 AND (lock_user IS NULL OR lock_user = $2 OR lock_expires_at IS NULL OR lock_expires_at <= now()) \
                 RETURNING lock_token",
                &[&id, &user_id, &token, &millis(ttl)],
            )
            .await
            .map_err(unavailable)?;
        if let Some(r) = row {
            return Ok(Locking::Held(r.get(0)));
        }
        let exists = c.query_opt("SELECT 1 FROM documents WHERE id = $1", &[&id]).await.map_err(unavailable)?.is_some();
        Ok(if exists { Locking::Locked } else { Locking::Gone })
    }

    async fn renew_lock(&self, id: &str, user_id: i64, token: &str, ttl: Duration) -> Result<bool, StoreError> {
        let c = self.client().await?;
        let n = c
            .execute(
                "UPDATE documents SET lock_expires_at = now() + ($4::bigint * interval '1 millisecond') WHERE id = $1 AND lock_user = $2 AND lock_token = $3",
                &[&id, &user_id, &token, &millis(ttl)],
            )
            .await
            .map_err(unavailable)?;
        Ok(n > 0)
    }

    async fn release_lock(&self, id: &str, user_id: i64, token: &str) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(&format!("UPDATE documents SET {NO_LOCK} WHERE id = $1 AND lock_user = $2 AND lock_token = $3"), &[&id, &user_id, &token])
            .await
            .map(|_| ())
            .map_err(unavailable)
    }

    async fn rename_document(&self, id: &str, name: &str) -> Result<bool, StoreError> {
        let c = self.client().await?;
        Ok(c.execute("UPDATE documents SET name = $2 WHERE id = $1", &[&id, &name]).await.map_err(unavailable)? > 0)
    }

    async fn delete_document(&self, id: &str) -> Result<bool, StoreError> {
        let c = self.client().await?;
        Ok(c.execute("DELETE FROM documents WHERE id = $1", &[&id]).await.map_err(unavailable)? > 0)
    }

    async fn document_people(&self, id: &str) -> Result<Vec<Access>, StoreError> {
        let c = self.client().await?;
        let rows = c
            .query(
                &format!(
                    "SELECT u.id, u.display_name, u.email, 'owner', 0 FROM documents d JOIN users u ON u.id = d.owner_id WHERE d.id = $1 \
                     UNION ALL \
                     SELECT u.id, u.display_name, u.email, CASE WHEN s.via_link THEN d.link_role ELSE s.role END, CASE WHEN s.via_link THEN 2 ELSE 1 END \
                     FROM document_shares s JOIN users u ON u.id = s.user_id JOIN documents d ON d.id = s.document_id \
                     WHERE s.document_id = $1 AND (NOT s.via_link OR {LINK_OPEN}) \
                     ORDER BY 5, 3"
                ),
                &[&id],
            )
            .await
            .map_err(unavailable)?;
        Ok(rows
            .iter()
            .filter_map(|r| {
                let role: String = r.get(3);
                let order: i32 = r.get(4);
                let role = doc_role(&role).unwrap_or(DocRole::Viewer);
                person(r, 0).map(|person| Access { person, role, via_link: order == 2 })
            })
            .collect())
    }

    async fn set_document_link(&self, id: &str, link: DocLink) -> Result<bool, StoreError> {
        let c = self.client().await?;
        let found = c
            .query_opt(
                "UPDATE documents SET link_scope = $2, link_role = $3, link_expires_at = to_timestamp($4::bigint) WHERE id = $1 RETURNING id",
                &[&id, &link.scope.name(), &link.role.name(), &link.expires_at],
            )
            .await
            .map_err(unavailable)?
            .is_some();
        if found && link.scope == LinkScope::People {
            c.execute("DELETE FROM document_shares WHERE document_id = $1 AND via_link", &[&id]).await.map_err(unavailable)?;
        }
        Ok(found)
    }

    async fn join_document(&self, id: &str, user_id: i64) -> Result<(), StoreError> {
        let c = self.client().await?;
        let r = c
            .execute(
                "INSERT INTO document_shares (document_id, user_id, role, via_link) \
                 SELECT id, $2, 'viewer', true FROM documents WHERE id = $1 AND owner_id <> $2 \
                 ON CONFLICT (document_id, user_id) DO NOTHING",
                &[&id, &user_id],
            )
            .await;
        match r {
            Ok(_) => Ok(()),
            Err(e) if e.code() == Some(&SqlState::FOREIGN_KEY_VIOLATION) => Ok(()),
            Err(e) => Err(unavailable(e)),
        }
    }

    async fn stop_sharing(&self, id: &str) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            "WITH s AS (DELETE FROM document_shares WHERE document_id = $1) \
             UPDATE documents SET link_scope = 'people', \
             lock_user = CASE WHEN lock_user = owner_id THEN lock_user END, \
             lock_token = CASE WHEN lock_user = owner_id THEN lock_token END, \
             lock_expires_at = CASE WHEN lock_user = owner_id THEN lock_expires_at END \
             WHERE id = $1",
            &[&id],
        )
        .await
        .map(|_| ())
        .map_err(unavailable)
    }

    async fn share_document(&self, id: &str, user_id: i64, role: DocRole) -> Result<(), StoreError> {
        let c = self.client().await?;
        let r = c
            .execute(
                &format!(
                    "WITH s AS (INSERT INTO document_shares (document_id, user_id, role) VALUES ($1, $2, $3) \
                     ON CONFLICT (document_id, user_id) DO UPDATE SET role = excluded.role, via_link = false RETURNING role) \
                     UPDATE documents SET {NO_LOCK} WHERE id = $1 AND lock_user = $2 AND $3 <> 'editor'"
                ),
                &[&id, &user_id, &role.name()],
            )
            .await;
        match r {
            Ok(_) => Ok(()),
            // The document (or the account) went meanwhile: nothing to share.
            Err(e) if e.code() == Some(&SqlState::FOREIGN_KEY_VIOLATION) => Ok(()),
            Err(e) => Err(unavailable(e)),
        }
    }

    async fn unshare_document(&self, id: &str, user_id: i64) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            &format!(
                "WITH s AS (DELETE FROM document_shares WHERE document_id = $1 AND user_id = $2) \
                 UPDATE documents SET {NO_LOCK} WHERE id = $1 AND lock_user = $2"
            ),
            &[&id, &user_id],
        )
        .await
        .map(|_| ())
        .map_err(unavailable)
    }

    async fn document_ids(&self) -> Result<Vec<String>, StoreError> {
        let c = self.client().await?;
        let rows = c.query("SELECT id FROM documents", &[]).await.map_err(unavailable)?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    async fn assist_of(&self, user_id: i64) -> Result<AssistRecord, StoreError> {
        let c = self.client().await?;
        let Some(row) = c
            .query_opt(
                "SELECT assist_provider, assist_disabled, assist_consent_version, extract(epoch FROM assist_consent_at)::bigint FROM users WHERE id = $1",
                &[&user_id],
            )
            .await
            .map_err(unavailable)?
        else {
            return Ok(AssistRecord::default());
        };
        let rows = c
            .query("SELECT provider, sealed, last4 FROM assist_keys WHERE user_id = $1 ORDER BY provider", &[&user_id])
            .await
            .map_err(unavailable)?;
        let keys = rows.iter().map(|r| AssistKey { provider: r.get(0), sealed: r.get(1), last4: r.get(2) }).collect();
        Ok(AssistRecord { keys, preferred: row.get(0), disabled: row.get(1), consent: consent(row.get(2), row.get(3)) })
    }

    async fn set_assist_key(&self, user_id: i64, provider: &str, sealed: &[u8], last4: &str) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            "INSERT INTO assist_keys (user_id, provider, sealed, last4) SELECT id, $2, $3, $4 FROM users WHERE id = $1 \
             ON CONFLICT (user_id, provider) DO UPDATE SET sealed = EXCLUDED.sealed, last4 = EXCLUDED.last4, updated_at = now()",
            &[&user_id, &provider, &sealed, &last4],
        )
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn remove_assist_key(&self, user_id: i64, provider: &str) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute("DELETE FROM assist_keys WHERE user_id = $1 AND provider = $2", &[&user_id, &provider]).await.map_err(unavailable)?;
        Ok(())
    }

    async fn set_assist_preferred(&self, user_id: i64, provider: Option<&str>) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute("UPDATE users SET assist_provider = $2, updated_at = now() WHERE id = $1", &[&user_id, &provider]).await.map_err(unavailable)?;
        Ok(())
    }

    async fn set_assist_disabled(&self, user_id: i64, disabled: bool) -> Result<Option<Account>, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(
                &format!("UPDATE users SET assist_disabled = $2, updated_at = now() WHERE id = $1 RETURNING {ACCOUNT_COLS}"),
                &[&user_id, &disabled],
            )
            .await
            .map_err(unavailable)?;
        Ok(row.as_ref().map(account))
    }

    async fn set_assist_consent(&self, user_id: i64, version: Option<i32>) -> Result<Option<Consent>, StoreError> {
        let c = self.client().await?;
        let sql = if version.is_some() {
            "UPDATE users SET assist_consent_version = $2, assist_consent_at = now(), updated_at = now() WHERE id = $1 \
             RETURNING assist_consent_version, extract(epoch FROM assist_consent_at)::bigint"
        } else {
            "UPDATE users SET assist_consent_version = $2, assist_consent_at = NULL, \
             assist_consent_withdrawn_at = CASE WHEN assist_consent_at IS NULL THEN assist_consent_withdrawn_at ELSE now() END, \
             updated_at = now() WHERE id = $1 RETURNING assist_consent_version, extract(epoch FROM assist_consent_at)::bigint"
        };
        let row = c.query_opt(sql, &[&user_id, &version]).await.map_err(unavailable)?;
        Ok(row.and_then(|r| consent(r.get(0), r.get(1))))
    }

    async fn assist_org(&self) -> Result<AssistOrg, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt("SELECT enabled, chatgpt_signin, api_key, claude_connector, claude_desktop FROM assist_settings WHERE id = 1", &[])
            .await
            .map_err(unavailable)?;
        Ok(row.map_or_else(AssistOrg::default, |r| AssistOrg {
            enabled: r.get(0),
            chatgpt_signin: r.get(1),
            api_key: r.get(2),
            claude_connector: r.get(3),
            claude_desktop: r.get(4),
        }))
    }

    async fn set_assist_org(&self, org: AssistOrg, by: Option<i64>) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            "INSERT INTO assist_settings (id, enabled, chatgpt_signin, api_key, claude_connector, claude_desktop, updated_at, updated_by) \
             VALUES (1, $1, $2, $3, $5, $6, now(), (SELECT id FROM users WHERE id = $4)) \
             ON CONFLICT (id) DO UPDATE SET enabled = $1, chatgpt_signin = $2, api_key = $3, claude_connector = $5, claude_desktop = $6, updated_at = now(), \
             updated_by = excluded.updated_by",
            &[&org.enabled, &org.chatgpt_signin, &org.api_key, &by, &org.claude_connector, &org.claude_desktop],
        )
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn org_settings(&self) -> Result<OrgSettings, StoreError> {
        let c = self.client().await?;
        let row = c.query_opt("SELECT anyone_links, online_resources FROM org_settings WHERE id = 1", &[]).await.map_err(unavailable)?;
        Ok(row.map_or_else(OrgSettings::default, |r| OrgSettings { anyone_links: r.get(0), online_resources: r.get(1) }))
    }

    async fn set_org_settings(&self, settings: OrgSettings, by: Option<i64>) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            "INSERT INTO org_settings (id, anyone_links, online_resources, updated_at, updated_by) \
             VALUES (1, $1, $2, now(), (SELECT id FROM users WHERE id = $3)) \
             ON CONFLICT (id) DO UPDATE SET anyone_links = $1, online_resources = $2, updated_at = now(), updated_by = excluded.updated_by",
            &[&settings.anyone_links, &settings.online_resources, &by],
        )
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn oauth_client(&self, client_id: &str) -> Result<Option<OAuthClient>, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt("SELECT client_id, kind, client_name, redirect_uris FROM oauth_clients WHERE client_id = $1", &[&client_id])
            .await
            .map_err(unavailable)?;
        Ok(row.map(|r| OAuthClient { client_id: r.get(0), kind: r.get(1), name: r.get(2), redirect_uris: r.get(3) }))
    }

    async fn save_oauth_client(&self, client: &OAuthClient) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            "INSERT INTO oauth_clients (client_id, kind, client_name, redirect_uris) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (client_id) DO UPDATE SET kind = $2, client_name = $3, redirect_uris = $4, updated_at = now()",
            &[&client.client_id, &client.kind, &client.name, &client.redirect_uris],
        )
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn create_oauth_code(&self, hash: TokenHash, code: &OAuthCode, ttl: Duration) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            "INSERT INTO oauth_codes (code_hash, client_id, user_id, redirect_uri, code_challenge, resource, scope, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, now() + ($8::bigint * interval '1 second'))",
            &[&hash.as_slice(), &code.client_id, &code.user_id, &code.redirect_uri, &code.code_challenge, &code.resource, &code.scope, &secs(ttl)],
        )
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn take_oauth_code(&self, hash: TokenHash) -> Result<Option<OAuthCode>, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(
                "DELETE FROM oauth_codes WHERE code_hash = $1 \
                 RETURNING client_id, user_id, redirect_uri, code_challenge, resource, scope, expires_at > now()",
                &[&hash.as_slice()],
            )
            .await
            .map_err(unavailable)?;
        Ok(row.filter(|r| r.get::<_, bool>(6)).map(|r| OAuthCode {
            client_id: r.get(0),
            user_id: r.get(1),
            redirect_uri: r.get(2),
            code_challenge: r.get(3),
            resource: r.get(4),
            scope: r.get(5),
        }))
    }

    async fn create_grant(&self, g: &NewGrant, t: NewTokens) -> Result<Option<Grant>, StoreError> {
        let c = self.client().await?;
        // One statement: the grant and both tokens exist together or not at all.
        let row = c
            .query_opt(
                &format!(
                    "WITH g AS (INSERT INTO oauth_grants (user_id, client_id, client_name, redirect_host, resource, scope, consent_version) \
                     SELECT id, $2, $3, $4, $5, $6, $7 FROM users WHERE id = $1 AND disabled_at IS NULL RETURNING *), \
                     t AS (INSERT INTO oauth_tokens (token_hash, grant_id, kind, expires_at) \
                     SELECT $8::bytea, id, 'access', now() + ($9::bigint * interval '1 second') FROM g \
                     UNION ALL SELECT $10::bytea, id, 'refresh', now() + ($11::bigint * interval '1 second') FROM g) \
                     SELECT {GRANT_COLS} FROM g"
                ),
                &[
                    &g.user_id,
                    &g.client_id,
                    &g.client_name,
                    &g.redirect_host,
                    &g.resource,
                    &g.scope,
                    &g.consent_version,
                    &t.access.as_slice(),
                    &secs(t.access_ttl),
                    &t.refresh.as_slice(),
                    &secs(t.refresh_ttl),
                ],
            )
            .await
            .map_err(unavailable)?;
        Ok(row.map(|r| grant(&r, 0)))
    }

    async fn access_grant(&self, token: TokenHash) -> Result<Option<(User, Grant)>, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(
                &format!(
                    "SELECT u.id, u.email, u.display_name, u.role, u.apps, {GRANT_COLS} \
                     FROM oauth_tokens t JOIN oauth_grants g ON g.id = t.grant_id JOIN users u ON u.id = g.user_id \
                     WHERE t.token_hash = $1 AND t.kind = 'access' AND t.expires_at > now() AND g.revoked_at IS NULL AND u.disabled_at IS NULL"
                ),
                &[&token.as_slice()],
            )
            .await
            .map_err(unavailable)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let g = grant(&row, 5);
        // Noted at most once a minute.
        c.execute(
            "UPDATE oauth_grants SET last_used_at = now() WHERE id = $1 AND (last_used_at IS NULL OR last_used_at < now() - interval '1 minute')",
            &[&g.id],
        )
        .await
        .map_err(unavailable)?;
        Ok(Some((user(&row), g)))
    }

    async fn refresh_grant(&self, token: TokenHash, t: NewTokens) -> Result<Refreshed, StoreError> {
        let c = self.client().await?;
        // One statement: the old token is marked used (its row lock makes a second use at the same
        // moment find it used) and the new tokens are added to its grant.
        let row = c
            .query_opt(
                &format!(
                    "WITH old AS (UPDATE oauth_tokens SET used_at = now() WHERE token_hash = $1 AND kind = 'refresh' AND used_at IS NULL \
                     AND expires_at > now() AND grant_id IN (SELECT g.id FROM oauth_grants g JOIN users u ON u.id = g.user_id \
                     WHERE g.revoked_at IS NULL AND u.disabled_at IS NULL) RETURNING grant_id), \
                     ins AS (INSERT INTO oauth_tokens (token_hash, grant_id, kind, expires_at) \
                     SELECT $2::bytea, grant_id, 'access', now() + ($3::bigint * interval '1 second') FROM old \
                     UNION ALL SELECT $4::bytea, grant_id, 'refresh', now() + ($5::bigint * interval '1 second') FROM old) \
                     SELECT {GRANT_COLS} FROM oauth_grants g JOIN old ON old.grant_id = g.id"
                ),
                &[&token.as_slice(), &t.access.as_slice(), &secs(t.access_ttl), &t.refresh.as_slice(), &secs(t.refresh_ttl)],
            )
            .await
            .map_err(unavailable)?;
        if let Some(r) = row {
            return Ok(Refreshed::Done(grant(&r, 0)));
        }
        let used = c
            .query_opt(
                "SELECT grant_id, used_at > now() - ($2::bigint * interval '1 second') FROM oauth_tokens \
                 WHERE token_hash = $1 AND kind = 'refresh' AND used_at IS NOT NULL AND expires_at > now()",
                &[&token.as_slice(), &secs(REFRESH_REUSE_GRACE)],
            )
            .await
            .map_err(unavailable)?;
        let Some(used) = used else {
            return Ok(Refreshed::Invalid);
        };
        let (grant_id, recent): (i64, bool) = (used.get(0), used.get(1));
        if !recent {
            c.execute("UPDATE oauth_grants SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL", &[&grant_id]).await.map_err(unavailable)?;
            c.execute("DELETE FROM oauth_tokens WHERE grant_id = $1", &[&grant_id]).await.map_err(unavailable)?;
        }
        Ok(Refreshed::Reused { recent })
    }

    async fn revoke_oauth_token(&self, token: TokenHash) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            "WITH t AS (SELECT grant_id, kind FROM oauth_tokens WHERE token_hash = $1), \
             g AS (UPDATE oauth_grants SET revoked_at = now() WHERE revoked_at IS NULL AND id IN (SELECT grant_id FROM t WHERE kind = 'refresh') \
             RETURNING id) \
             DELETE FROM oauth_tokens WHERE token_hash = $1 OR grant_id IN (SELECT id FROM g)",
            &[&token.as_slice()],
        )
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn grants_of(&self, user_id: i64) -> Result<Vec<Grant>, StoreError> {
        let c = self.client().await?;
        let rows = c
            .query(&format!("SELECT {GRANT_COLS} FROM oauth_grants g WHERE g.user_id = $1 AND g.revoked_at IS NULL ORDER BY g.id DESC"), &[&user_id])
            .await
            .map_err(unavailable)?;
        Ok(rows.iter().map(|r| grant(r, 0)).collect())
    }

    async fn revoke_grant(&self, user_id: i64, grant_id: i64) -> Result<bool, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_one(
                "WITH g AS (UPDATE oauth_grants SET revoked_at = now() WHERE id = $2 AND user_id = $1 AND revoked_at IS NULL RETURNING id), \
                 d AS (DELETE FROM oauth_tokens WHERE grant_id IN (SELECT id FROM g)) SELECT count(*) FROM g",
                &[&user_id, &grant_id],
            )
            .await
            .map_err(unavailable)?;
        Ok(row.get::<_, i64>(0) > 0)
    }

    async fn revoke_grants_of(&self, user_id: i64) -> Result<u64, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_one(
                "WITH g AS (UPDATE oauth_grants SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL RETURNING id), \
                 d AS (DELETE FROM oauth_tokens WHERE grant_id IN (SELECT id FROM g)) SELECT count(*) FROM g",
                &[&user_id],
            )
            .await
            .map_err(unavailable)?;
        Ok(u64::try_from(row.get::<_, i64>(0)).unwrap_or(0))
    }

    async fn purge_oauth(&self) -> Result<u64, StoreError> {
        let c = self.client().await?;
        let codes = c.execute("DELETE FROM oauth_codes WHERE expires_at <= now()", &[]).await.map_err(unavailable)?;
        let tokens = c
            .execute(
                "DELETE FROM oauth_tokens WHERE expires_at <= now() OR grant_id IN (SELECT id FROM oauth_grants WHERE revoked_at IS NOT NULL)",
                &[],
            )
            .await
            .map_err(unavailable)?;
        // Connections revoked a month ago, or lapsed (every token expired), and registrations
        // never used within a day.
        let grants = c
            .execute(
                "DELETE FROM oauth_grants g WHERE (g.revoked_at IS NOT NULL AND g.revoked_at < now() - interval '30 days') \
                 OR (g.revoked_at IS NULL AND g.created_at < now() - interval '1 day' AND NOT EXISTS (SELECT 1 FROM oauth_tokens t WHERE t.grant_id = g.id))",
                &[],
            )
            .await
            .map_err(unavailable)?;
        let clients = c
            .execute(
                "DELETE FROM oauth_clients c WHERE c.created_at < now() - interval '1 day' \
                 AND NOT EXISTS (SELECT 1 FROM oauth_grants g WHERE g.client_id = c.client_id) \
                 AND NOT EXISTS (SELECT 1 FROM oauth_codes o WHERE o.client_id = c.client_id)",
                &[],
            )
            .await
            .map_err(unavailable)?;
        Ok(codes + tokens + grants + clients)
    }

    async fn create_template(&self, new: NewTemplate) -> Result<(), StoreError> {
        let c = self.client().await?;
        let f = &new.fields;
        // One statement: the template and its people exist together or not at all.
        c.execute(
            "WITH t AS (INSERT INTO templates (id, app, name, client, category, description, visibility, file_name, size, sha256, blob, \
             created_by, updated_by) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12) RETURNING id) \
             INSERT INTO template_people (template_id, user_id) SELECT t.id, u.id FROM t, users u WHERE u.id = ANY($13)",
            &[
                &new.id,
                &new.app,
                &f.name,
                &f.client,
                &f.category,
                &f.description,
                &f.visibility.name(),
                &new.file_name,
                &new.file.size,
                &new.file.sha256.as_slice(),
                &new.file.blob,
                &new.created_by,
                &f.people,
            ],
        )
        .await
        .map(|_| ())
        .map_err(unavailable)
    }

    async fn templates(&self) -> Result<Vec<Template>, StoreError> {
        let c = self.client().await?;
        let rows = c.query(&format!("{TEMPLATE_SELECT} ORDER BY lower(t.client), lower(t.name), t.id"), &[]).await.map_err(unavailable)?;
        Ok(rows.iter().map(template).collect())
    }

    async fn template(&self, id: &str) -> Result<Option<Template>, StoreError> {
        let c = self.client().await?;
        let row = c.query_opt(&format!("{TEMPLATE_SELECT} WHERE t.id = $1"), &[&id]).await.map_err(unavailable)?;
        Ok(row.as_ref().map(template))
    }

    async fn set_template_fields(&self, id: &str, fields: &TemplateFields, by: Option<i64>) -> Result<bool, StoreError> {
        let c = self.client().await?;
        // The people dropped and the people added are different rows, so one statement does both.
        let row = c
            .query_one(
                "WITH t AS (UPDATE templates SET name = $2, client = $3, category = $4, description = $5, visibility = $6, \
                 updated_at = now(), updated_by = (SELECT id FROM users WHERE id = $8) WHERE id = $1 RETURNING id), \
                 gone AS (DELETE FROM template_people WHERE template_id IN (SELECT id FROM t) AND NOT (user_id = ANY($7))), \
                 added AS (INSERT INTO template_people (template_id, user_id) SELECT t.id, u.id FROM t, users u WHERE u.id = ANY($7) \
                 ON CONFLICT DO NOTHING) \
                 SELECT count(*) FROM t",
                &[&id, &fields.name, &fields.client, &fields.category, &fields.description, &fields.visibility.name(), &fields.people, &by],
            )
            .await
            .map_err(unavailable)?;
        Ok(row.get::<_, i64>(0) > 0)
    }

    async fn replace_template_file(&self, id: &str, file_name: &str, file: StoredFile, by: Option<i64>) -> Result<Option<Template>, StoreError> {
        let Some(before) = self.template(id).await? else {
            return Ok(None);
        };
        let c = self.client().await?;
        let n = c
            .execute(
                "UPDATE templates SET file_name = $2, size = $3, sha256 = $4, blob = $5, version = version + 1, updated_at = now(), \
                 updated_by = (SELECT id FROM users WHERE id = $6) WHERE id = $1",
                &[&id, &file_name, &file.size, &file.sha256.as_slice(), &file.blob, &by],
            )
            .await
            .map_err(unavailable)?;
        Ok((n > 0).then_some(before))
    }

    async fn set_template_thumbnail(&self, id: &str, thumbnail: Option<StoredFile>, by: Option<i64>) -> Result<Option<Template>, StoreError> {
        let Some(before) = self.template(id).await? else {
            return Ok(None);
        };
        let c = self.client().await?;
        let (blob, size, sha256) = match &thumbnail {
            Some(t) => (Some(t.blob.clone()), Some(t.size), Some(t.sha256.to_vec())),
            None => (None, None, None),
        };
        let n = c
            .execute(
                "UPDATE templates SET thumb_blob = $2, thumb_size = $3, thumb_sha256 = $4, updated_at = now(), \
                 updated_by = (SELECT id FROM users WHERE id = $5) WHERE id = $1",
                &[&id, &blob, &size, &sha256, &by],
            )
            .await
            .map_err(unavailable)?;
        Ok((n > 0).then_some(before))
    }

    async fn delete_template(&self, id: &str) -> Result<bool, StoreError> {
        let c = self.client().await?;
        let n = c.execute("DELETE FROM templates WHERE id = $1", &[&id]).await.map_err(unavailable)?;
        Ok(n > 0)
    }

    async fn template_ids(&self) -> Result<Vec<String>, StoreError> {
        let c = self.client().await?;
        let rows = c.query("SELECT id FROM templates", &[]).await.map_err(unavailable)?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    async fn is_template_manager(&self, user_id: i64) -> Result<bool, StoreError> {
        let c = self.client().await?;
        let row = c.query_opt("SELECT template_manager FROM users WHERE id = $1", &[&user_id]).await.map_err(unavailable)?;
        Ok(row.is_some_and(|r| r.get(0)))
    }

    async fn template_managers(&self) -> Result<Vec<i64>, StoreError> {
        let c = self.client().await?;
        let rows = c.query("SELECT id FROM users WHERE template_manager ORDER BY id", &[]).await.map_err(unavailable)?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    async fn set_template_manager(&self, user_id: i64, on: bool) -> Result<bool, StoreError> {
        let c = self.client().await?;
        let n = c.execute("UPDATE users SET template_manager = $2 WHERE id = $1", &[&user_id, &on]).await.map_err(unavailable)?;
        Ok(n > 0)
    }

    async fn template_settings(&self) -> Result<TemplateSettings, StoreError> {
        let c = self.client().await?;
        let row = c.query_opt("SELECT allow_macros FROM template_settings WHERE id = 1", &[]).await.map_err(unavailable)?;
        Ok(row.map_or_else(TemplateSettings::default, |r| TemplateSettings { allow_macros: r.get(0) }))
    }

    async fn set_template_settings(&self, settings: TemplateSettings, by: Option<i64>) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            "INSERT INTO template_settings (id, allow_macros, updated_at, updated_by) VALUES (1, $1, now(), (SELECT id FROM users WHERE id = $2)) \
             ON CONFLICT (id) DO UPDATE SET allow_macros = $1, updated_at = now(), updated_by = excluded.updated_by",
            &[&settings.allow_macros, &by],
        )
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn canva_org(&self) -> Result<CanvaOrg, StoreError> {
        let c = self.client().await?;
        let row = c.query_opt("SELECT enabled FROM canva_settings WHERE id = 1", &[]).await.map_err(unavailable)?;
        Ok(row.map_or_else(CanvaOrg::default, |r| CanvaOrg { enabled: r.get(0) }))
    }

    async fn set_canva_org(&self, org: CanvaOrg, by: Option<i64>) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            "INSERT INTO canva_settings (id, enabled, updated_at, updated_by) VALUES (1, $1, now(), (SELECT id FROM users WHERE id = $2)) \
             ON CONFLICT (id) DO UPDATE SET enabled = $1, updated_at = now(), updated_by = excluded.updated_by",
            &[&org.enabled, &by],
        )
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn canva_credentials(&self) -> Result<Option<CanvaCredentials>, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(
                "SELECT s.client_id, s.sealed_client_secret, extract(epoch FROM s.credentials_set_at)::bigint, \
                 NULLIF(btrim(u.display_name), ''), u.email \
                 FROM canva_settings s LEFT JOIN users u ON u.id = s.credentials_set_by \
                 WHERE s.id = 1 AND s.client_id IS NOT NULL AND s.sealed_client_secret IS NOT NULL",
                &[],
            )
            .await
            .map_err(unavailable)?;
        Ok(row.map(|r| {
            let name: Option<String> = r.get(3);
            let email: Option<String> = r.get(4);
            CanvaCredentials { client_id: r.get(0), sealed_secret: r.get(1), set_at: r.get::<_, Option<i64>>(2).unwrap_or(0), set_by: name.or(email) }
        }))
    }

    async fn set_canva_credentials(&self, creds: Option<(&str, &[u8])>, by: Option<i64>) -> Result<(), StoreError> {
        let c = self.client().await?;
        let (id, sealed) = creds.map_or((None, None), |(i, s)| (Some(i), Some(s)));
        c.execute(
            "INSERT INTO canva_settings (id, client_id, sealed_client_secret, credentials_set_at, credentials_set_by) \
             VALUES (1, $1, $2, CASE WHEN $1::text IS NULL THEN NULL ELSE now() END, (SELECT id FROM users WHERE id = $3 AND $1::text IS NOT NULL)) \
             ON CONFLICT (id) DO UPDATE SET client_id = excluded.client_id, sealed_client_secret = excluded.sealed_client_secret, \
             credentials_set_at = excluded.credentials_set_at, credentials_set_by = excluded.credentials_set_by",
            &[&id, &sealed, &by],
        )
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn canva_of(&self, user_id: i64) -> Result<CanvaRecord, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(
                "SELECT u.canva_disabled, u.canva_consent_version, extract(epoch FROM u.canva_consent_at)::bigint, \
                 t.sealed_access, t.sealed_refresh, extract(epoch FROM t.expires_at)::bigint, t.scope, extract(epoch FROM t.connected_at)::bigint \
                 FROM users u LEFT JOIN canva_tokens t ON t.user_id = u.id WHERE u.id = $1",
                &[&user_id],
            )
            .await
            .map_err(unavailable)?;
        let Some(r) = row else {
            return Ok(CanvaRecord::default());
        };
        let access: Option<Vec<u8>> = r.get(3);
        let tokens = access.map(|sealed_access| CanvaTokens {
            sealed_access,
            sealed_refresh: r.get(4),
            expires_at: r.get(5),
            scope: r.get(6),
            connected_at: r.get(7),
        });
        Ok(CanvaRecord { disabled: r.get(0), consent: consent(r.get(1), r.get(2)), tokens })
    }

    async fn set_canva_disabled(&self, user_id: i64, disabled: bool) -> Result<bool, StoreError> {
        let c = self.client().await?;
        let n =
            c.execute("UPDATE users SET canva_disabled = $2, updated_at = now() WHERE id = $1", &[&user_id, &disabled]).await.map_err(unavailable)?;
        Ok(n > 0)
    }

    async fn canva_disabled_accounts(&self) -> Result<Vec<i64>, StoreError> {
        let c = self.client().await?;
        let rows = c.query("SELECT id FROM users WHERE canva_disabled ORDER BY id", &[]).await.map_err(unavailable)?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    async fn set_canva_consent(&self, user_id: i64, version: Option<i32>) -> Result<(), StoreError> {
        let c = self.client().await?;
        let sql = if version.is_some() {
            "UPDATE users SET canva_consent_version = $2, canva_consent_at = now(), updated_at = now() WHERE id = $1"
        } else {
            "UPDATE users SET canva_consent_version = $2, canva_consent_at = NULL, \
             canva_consent_withdrawn_at = CASE WHEN canva_consent_at IS NULL THEN canva_consent_withdrawn_at ELSE now() END, \
             updated_at = now() WHERE id = $1"
        };
        c.execute(sql, &[&user_id, &version]).await.map_err(unavailable)?;
        Ok(())
    }

    async fn save_canva_tokens(&self, user_id: i64, t: &CanvaTokens) -> Result<(), StoreError> {
        let c = self.client().await?;
        c.execute(
            "INSERT INTO canva_tokens (user_id, sealed_access, sealed_refresh, expires_at, scope) \
             SELECT id, $2, $3, to_timestamp($4::bigint), $5 FROM users WHERE id = $1 \
             ON CONFLICT (user_id) DO UPDATE SET sealed_access = EXCLUDED.sealed_access, sealed_refresh = EXCLUDED.sealed_refresh, \
             expires_at = EXCLUDED.expires_at, scope = EXCLUDED.scope, updated_at = now()",
            &[&user_id, &t.sealed_access, &t.sealed_refresh, &t.expires_at, &t.scope],
        )
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn delete_canva_tokens(&self, user_id: i64) -> Result<bool, StoreError> {
        let c = self.client().await?;
        let n = c.execute("DELETE FROM canva_tokens WHERE user_id = $1", &[&user_id]).await.map_err(unavailable)?;
        Ok(n > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_identifiers_are_schemas() {
        assert!(plain_identifier("turaoffice_test_1"));
        for bad in ["", "Turaword", "1abc", "a-b", "a;drop", "a b", &"a".repeat(64)] {
            assert!(!plain_identifier(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_last_apps_check_allows_every_app() {
        // Migration 4 replaces the checks on `apps`, and no later one touches them: every app id the
        // server knows must be in them.
        let (version, sql) = *MIGRATIONS.iter().rev().find(|(_, sql)| sql.contains("apps <@")).unwrap();
        assert_eq!(version, 4);
        for (id, _) in crate::store::APPS {
            assert_eq!(sql.matches(&format!("'{id}'")).count(), 4, "{id}");
        }
    }

    #[test]
    fn the_last_documents_check_allows_every_document_app() {
        // Migration 6 replaces the check on documents.app: every app with shared documents must be
        // in the last migration that sets it.
        let (version, sql) = *MIGRATIONS.iter().rev().find(|(_, sql)| sql.contains("app IN (")).unwrap();
        assert_eq!(version, 6);
        for (id, _) in crate::store::DOC_APPS {
            assert!(sql.contains(&format!("'{id}'")), "{id}");
        }
    }
}
