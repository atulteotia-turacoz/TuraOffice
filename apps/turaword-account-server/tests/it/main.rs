//! The whole path: an in-process server and the app's own client (`wordcraft-account`'s
//! `HttpApi`) over real HTTP on this computer. The same scenario runs against memory always and
//! against PostgreSQL when `TURAWORD_TEST_DATABASE_URL` is set, in a schema of its own that is
//! dropped afterwards.

use std::time::Duration;

use turaword_account_server::pg::PgStore;
use turaword_account_server::{Limits, MemoryStore, Running, start_in_background};
use wordcraft_account::{Api, Error, HttpApi, Token};

fn memory_server(limits: Limits) -> Running {
    start_in_background(|| async { Ok(MemoryStore::new()) }, limits).unwrap()
}

/// The scenario every store must pass.
fn account_lifecycle(api: &HttpApi) {
    // Register, with the email normalised.
    let u = api.register("  Ada@Example.com ", "correct horse", "Ada Lovelace").unwrap();
    assert_eq!(u.email, "ada@example.com");
    assert_eq!(u.initials, "AL");
    // The same email again is refused, whatever its case.
    assert!(matches!(api.register("ADA@example.com", "another one", "Ada"), Err(Error::Rejected(_))));
    // Validation happens on the server too.
    assert!(matches!(api.register("bob@example.com", "short", "Bob"), Err(Error::Rejected(_))));
    assert!(matches!(api.register("not-an-email", "long enough", "Bob"), Err(Error::Rejected(_))));

    // A wrong password and an unknown email fail the same way.
    assert_eq!(api.login("ada@example.com", "wrong horse").unwrap_err(), Error::WrongLogin);
    assert_eq!(api.login("nobody@example.com", "correct horse").unwrap_err(), Error::WrongLogin);

    let (token, user) = api.login("ADA@example.com", "correct horse").unwrap();
    assert_eq!(user, u);
    assert_eq!(api.me(&token).unwrap(), u);

    let renamed = api.update(&token, "  Ada King ").unwrap();
    assert_eq!(renamed.display_name, "Ada King");
    assert_eq!(api.me(&token).unwrap().display_name, "Ada King");
    assert!(matches!(api.update(&token, "   "), Err(Error::Rejected(_))));

    // A second session ends when the password changes from the first; the first stays.
    let (other, _) = api.login("ada@example.com", "correct horse").unwrap();
    assert!(matches!(api.change_password(&token, "wrong horse", "battery staple"), Err(Error::Rejected(_))));
    api.change_password(&token, "correct horse", "battery staple").unwrap();
    assert_eq!(api.me(&other).unwrap_err(), Error::NotSignedIn);
    assert!(api.me(&token).is_ok());
    assert_eq!(api.login("ada@example.com", "correct horse").unwrap_err(), Error::WrongLogin);

    // Signing out ends the session for good.
    api.logout(&token).unwrap();
    assert_eq!(api.me(&token).unwrap_err(), Error::NotSignedIn);
    assert_eq!(api.logout(&token).unwrap_err(), Error::NotSignedIn);
    // A made-up token is no session.
    assert_eq!(api.me(&Token::new("A".repeat(43))).unwrap_err(), Error::NotSignedIn);
    let (again, _) = api.login("ada@example.com", "battery staple").unwrap();
    api.logout(&again).unwrap();
}

#[test]
fn the_client_and_server_agree_in_memory() {
    let server = memory_server(Limits::default());
    account_lifecycle(&HttpApi::new(&server.url()));
}

#[test]
fn repeated_failures_are_slowed_down_per_email() {
    let quarter = Duration::from_secs(900);
    let server = memory_server(Limits { per_email: (3, quarter), per_address: (100, quarter), registrations: (100, quarter) });
    let api = HttpApi::new(&server.url());
    api.register("eve@example.com", "long enough", "Eve").unwrap();
    for _ in 0..3 {
        assert_eq!(api.login("eve@example.com", "nope nope").unwrap_err(), Error::WrongLogin);
    }
    // Now even the right password waits for the window.
    assert!(matches!(api.login("eve@example.com", "long enough"), Err(Error::RateLimited(_))));
    // Another email is not affected.
    api.register("bob@example.com", "long enough", "Bob").unwrap();
    assert!(api.login("bob@example.com", "long enough").is_ok());
}

#[test]
fn oversized_and_malformed_bodies_are_refused() {
    let server = memory_server(Limits::default());
    let big = "x".repeat(turaword_account_server::MAX_BODY + 10);
    let api = HttpApi::new(&server.url());
    assert!(matches!(api.register("big@example.com", &big, "Big"), Err(Error::Rejected(_))));
    assert!(matches!(api.login("big@example.com", &big), Err(Error::Rejected(_))));
}

#[test]
fn an_unreachable_server_is_an_error_not_a_hang() {
    // A port nothing listens on: bind one and let it go.
    let addr = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let api = HttpApi::new(&format!("http://{addr}"));
    assert!(matches!(api.login("ada@example.com", "whatever"), Err(Error::Unreachable(_))));
}

#[test]
fn postgres_store_when_a_test_database_is_given() {
    let Ok(url) = std::env::var("TURAWORD_TEST_DATABASE_URL") else {
        eprintln!("note: TURAWORD_TEST_DATABASE_URL is not set; skipping the PostgreSQL test");
        return;
    };
    let schema = format!("turaword_test_{}", std::process::id());
    let (u2, s2) = (url.clone(), schema.clone());
    let server = start_in_background(move || async move { PgStore::open(&u2, Some(&s2)).await }, Limits::default()).unwrap();
    let base = server.url();
    let outcome = std::panic::catch_unwind(|| account_lifecycle(&HttpApi::new(&base)));
    drop(server);
    // Clean up in a runtime of its own: the schema and everything in it.
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let store = PgStore::open(&url, Some(&schema)).await.unwrap();
        store.drop_schema().await.unwrap();
    });
    if let Err(e) = outcome {
        std::panic::resume_unwind(e);
    }
}
