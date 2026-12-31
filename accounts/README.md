# accounts: the TuraOffice server

`turaoffice-server`: one sign-in for TuraWord, TuraPPT and TuraExcel (accounts, roles, the apps each
account may use, invites), TuraOffice's landing page, the installers and the apps' browser versions
at `/app/<app id>/`, all for signed-in accounts only. PostgreSQL database `TuraWord`.

| Path | What it is |
|---|---|
| `server/` | The server (Rust: axum, tokio-postgres). `src/site.rs` the website, `src/web.rs` `/app/`, `src/assist/` the AI assistant, `src/connector/` the Claude connector (`/mcp`, OAuth; `docs/claude-connector.md`), `src/canva/` Canva (`/v1/canva`; `docs/canva.md`), `migrations/` the schema |
| `deploy/` | The Linux install kit: `install.sh` (Caddy or CloudPanel), the systemd units, `turaoffice-admin`, `turaoffice-update`, backups |
| `run-local.sh` | Runs the server on this computer |

This folder is its own Cargo workspace (same lint rules as the apps: no `unsafe`, no unwrap or
panics outside tests). Its integration tests use TuraWord's account client from
`../TuraWord/crates/account`.

## Build and test

```sh
cd accounts
cargo test                                   # everything, against memory
cargo fmt --check && cargo clippy --all-targets -- -D warnings
cargo build --release -p turaoffice-server   # target/release/turaoffice-server
```

`TURAOFFICE_TEST_DATABASE_URL=postgres://…` also runs the tests against PostgreSQL, in throwaway
schemas.

## Run it locally

Put `TURAOFFICE_DATABASE_URL=postgres://USER:PASSWORD@localhost:5432/TuraWord` in
`~/.config/turaoffice/server.env` (`chmod 600`), then `accounts/run-local.sh` and open
http://127.0.0.1:8787. Installers in `dist/` and browser versions in `dist/web/<app id>/` (`turaword`,
`turappt`, `turaexcel`) at the top of the checkout are served to signed-in users.

Docs: [docs/account-server.md](../docs/account-server.md) (settings, API, website, command line),
[docs/deployment.md](../docs/deployment.md) (the server).
