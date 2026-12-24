# TuraOffice

Turacoz's office suite: three apps, one sign-in, one website.

| Folder | What it is | App id | In the browser |
|---|---|---|---|
| [`TuraWord/`](TuraWord/) | Word processor (Rust) | `turaword` | `/app/turaword/` |
| [`TuraPPT/`](TuraPPT/) | Presentations (Rust) | `turappt` | `/app/turappt/` |
| [`TuraExcel/`](TuraExcel/) | Spreadsheets (Rust; fork of GridCraft, early: no sign-in yet) | `turaexcel` | `/app/turaexcel/` |
| [`accounts/`](accounts/) | `turaoffice-server`: sign-in and sign-up, roles and app access, the landing page, the installers and the browser versions | | |
| [`docs/`](docs/) | Deployment and the account server | | |

## How it fits together

- **One server application.** `turaoffice-server` runs at `https://turaoffice.turacoz.com/`. It
  serves the landing page, the sign-in and sign-up pages and the account API. It also serves the
  installers and the three browser versions, all of them only to people who are signed in and
  whose account may use that app.
- **One database.** PostgreSQL, the database `TuraWord`, holds the accounts for every app.
- **Desktop apps** sign in to the same server over HTTPS. Documents stay on people's computers.

Each app is its own Cargo workspace. Build and test it from its folder:
`cd TuraPPT && cargo build --release -p turappt`. Deployment: [docs/deployment.md](docs/deployment.md).
