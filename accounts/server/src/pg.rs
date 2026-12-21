//! The PostgreSQL store: one pipelined connection, opened again when it drops, and the schema
//! migrations applied at startup.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio_postgres::error::SqlState;
use tokio_postgres::{Client, Config, NoTls};

use crate::crypto::{CodeHash, TokenHash};
use crate::store::{Account, Invite, Login, NewInvite, NewUser, Role, Store, StoreError, User};

/// The migrations, in order. Each runs once, inside the startup transaction.
pub const MIGRATIONS: &[(i32, &str)] = &[
    (1, include_str!("../migrations/0001_users_sessions.sql")),
    (2, include_str!("../migrations/0002_invites_admins.sql")),
    (3, include_str!("../migrations/0003_roles_apps.sql")),
    (4, include_str!("../migrations/0004_turaexcel.sql")),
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
     extract(epoch FROM last_login_at)::bigint";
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
    Account { user: user(row), disabled: row.get(5), created_at: row.get(6), last_login_at: row.get(7) }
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
        // Migration 4 replaces the checks on `apps`: every app id the server knows must be in them.
        let (version, sql) = MIGRATIONS[MIGRATIONS.len() - 1];
        assert_eq!(version, 4);
        for (id, _) in crate::store::APPS {
            assert_eq!(sql.matches(&format!("'{id}'")).count(), 4, "{id}");
        }
    }
}
