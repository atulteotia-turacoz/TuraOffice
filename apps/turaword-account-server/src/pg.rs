//! The PostgreSQL store: one pipelined connection, opened again when it drops, and the schema
//! migrations applied at startup.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio_postgres::{Client, Config, NoTls};

use crate::crypto::TokenHash;
use crate::store::{Store, StoreError, User};

/// The migrations, in order. Each runs once, inside the startup transaction.
pub const MIGRATIONS: &[(i32, &str)] = &[(1, include_str!("../migrations/0001_users_sessions.sql"))];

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
        let mut config: Config = url.parse().map_err(|_| "TURAWORD_DATABASE_URL is not a valid PostgreSQL URL".to_string())?;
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
        let Some(schema) = &self.schema else { return Err("no schema of its own".into()) };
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

fn user(row: &tokio_postgres::Row) -> User {
    User { id: row.get(0), email: row.get(1), display_name: row.get(2) }
}

fn secs(d: Duration) -> i64 {
    i64::try_from(d.as_secs()).unwrap_or(i64::MAX)
}

impl Store for PgStore {
    async fn ping(&self) -> Result<(), StoreError> {
        self.client().await?.simple_query("SELECT 1").await.map(|_| ()).map_err(unavailable)
    }

    async fn create_user(&self, email: &str, display_name: &str, password_hash: &str) -> Result<User, StoreError> {
        let c = self.client().await?;
        let row = c
            .query_opt(
                "INSERT INTO users (email, display_name, password_hash) VALUES ($1, $2, $3) ON CONFLICT (email) DO NOTHING RETURNING id, email, display_name",
                &[&email, &display_name, &password_hash],
            )
            .await
            .map_err(unavailable)?;
        row.as_ref().map(user).ok_or(StoreError::Taken)
    }

    async fn find_login(&self, email: &str) -> Result<Option<(User, String)>, StoreError> {
        let c = self.client().await?;
        let row = c.query_opt("SELECT id, email, display_name, password_hash FROM users WHERE email = $1", &[&email]).await.map_err(unavailable)?;
        Ok(row.map(|r| (user(&r), r.get(3))))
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
                 SELECT u.id, u.email, u.display_name FROM users u JOIN s ON s.user_id = u.id",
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
                "UPDATE users SET display_name = $2, updated_at = now() WHERE id = $1 RETURNING id, email, display_name",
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

    async fn set_password(&self, user_id: i64, password_hash: &str, keep: TokenHash) -> Result<(), StoreError> {
        let c = self.client().await?;
        // One statement, so the new hash and the ended sessions land together.
        c.execute(
            "WITH u AS (UPDATE users SET password_hash = $2, updated_at = now() WHERE id = $1 RETURNING id) \
             DELETE FROM sessions WHERE user_id IN (SELECT id FROM u) AND token_hash <> $3",
            &[&user_id, &password_hash, &keep.as_slice()],
        )
        .await
        .map(|_| ())
        .map_err(unavailable)
    }

    async fn purge_expired(&self) -> Result<u64, StoreError> {
        let c = self.client().await?;
        c.execute("DELETE FROM sessions WHERE expires_at <= now()", &[]).await.map_err(unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_identifiers_are_schemas() {
        assert!(plain_identifier("turaword_test_1"));
        for bad in ["", "Turaword", "1abc", "a-b", "a;drop", "a b", &"a".repeat(64)] {
            assert!(!plain_identifier(bad), "{bad:?}");
        }
    }
}
