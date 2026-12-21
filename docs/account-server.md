# The account server

TuraWord and TuraPPT share one sign-in: a small server of our own, `turaword-account-server`
(`apps/turaword-account-server`). The same server shows the website: one landing page for both
apps, with Sign in and Sign up in its header, the account page, the installers and the
administration page (see [The website](#the-website)). One account works in both apps; each
account has a role (user, administrator or superadmin) and a list of the apps it may use. The app never connects to the database and holds no database
credentials: anyone who installs the app could read credentials out of it. The app talks only to
this server, over HTTPS.

```
TuraWord, TuraPPT, browsers  ──HTTPS──>  reverse proxy (TLS)  ──HTTP, loopback──>  turaword-account-server  ──>  PostgreSQL
```

## Running it on your own computer

1. Have PostgreSQL running and a database for the accounts (for example `TuraPPT` or `TuraWord`;
   the name is case-sensitive in the URL). Both apps use the same server, so use one database.
2. Put the database URL in a file outside the repository that only you can read:

   ```sh
   mkdir -p ~/.config/turaword
   printf 'TURAWORD_DATABASE_URL=postgres://USER:PASSWORD@localhost:5432/TuraWord\n' > ~/.config/turaword/account-server.env
   chmod 600 ~/.config/turaword/account-server.env
   ```

   Characters such as `@`, `:`, `/` and `%` in the password must be percent-encoded (`@` is `%40`).
   Never put this URL in the repository, a script, a log or a commit.
3. Start the server:

   ```sh
   packaging/account-server/run-local.sh
   ```

   It listens on `http://127.0.0.1:8787`, applies the schema migrations and logs
   `listening on http://127.0.0.1:8787`. Open that address in a browser for the landing page. Both
   apps' default account server is this address, so Sign in works at once on the same computer.
   `TURAWORD_ACCOUNT_ENV=FILE` makes the script read another settings file, and installers in
   `dist/` (or `TURAWORD_DOWNLOADS_DIR`) are offered on the website.
4. Make the first superadmin (it asks for the password twice, without echo):

   ```sh
   cargo run --release -p turaword-account-server -- --config ~/.config/turaword/account-server.env superadmin create --email you@example.com --name "Your Name"
   ```

Settings (environment, or a `KEY=VALUE` file given with `--config FILE`, whose values win):

| Setting | Meaning |
|---|---|
| `TURAWORD_DATABASE_URL` | Required. The PostgreSQL URL. The server refuses to start without it and never prints it. |
| `TURAWORD_ACCOUNT_LISTEN` | The address to listen on. Default `127.0.0.1:8787`. `--listen ADDR` overrides it. |
| `TURAWORD_SIGNUP` | Who may create an account: `invite` (default: with an invite code), `open` (anyone) or `closed` (nobody; accounts only from the command line). `--signup MODE` overrides it. |
| `TURAWORD_DEFAULT_APPS` | The apps an account made without an invite may use, `turaword,turappt` by default. |
| `TURAWORD_DOWNLOADS_DIR` | A folder of installers the website offers (files named `turaword…`, `wordcraft…` or `turappt…`, ending in `.dmg`, `.pkg`, `.msi`, `.exe`, `.zip`, `.AppImage`, `.deb`, `.rpm`, `.tar.gz` or `.flatpak`). `--downloads DIR` overrides it. |
| `--allow-public-http` | Allows an address other than loopback. Without it the server refuses to bind one. |
| `RUST_LOG` | `warn`, `info` (default), `debug`. |

## Sign-up by invite

By default (`TURAWORD_SIGNUP=invite`) a new account needs an invite code. An administrator makes
codes in TuraWord (File › Account › Invites and users) or with the command line below. A code looks
like `TURA-XXXX-XXXX-XXXX-XXXX`: 80 random bits from the operating system in 16 symbols that leave
out 0, O, 1 and I. Case, spaces and dashes don't matter when it is typed, and the `TURA` part may be
left out. The server keeps only the code's SHA-256: the code is shown once, when it is made, and
lists show its number, label, uses, expiry and status instead.

An invite allows 1 to 1000 accounts (default 1) and may expire (1 to 365 days, or never); it can
be revoked. Registering takes one use in the same database statement that creates the account, so
a code is never used more often than it allows, even when people register at the same moment; an
email that is already taken doesn't use up the code. A missing, wrong, expired, revoked or used-up
code gets one answer, and counts as a failure for the client's address as a wrong sign-in does,
so codes can't be guessed quickly. The app asks `GET /v1/signup` to know whether to show the
Invite code field.

## Roles and app access

| Role | May |
|---|---|
| User | Use the apps the account is allowed, and change its own name and password. |
| Administrator | Also make and revoke invites, and manage the accounts of users: which apps they may use, disable or enable them, set a new password. Not other administrators or superadmins. |
| Superadmin | Control everything: every account (administrators and superadmins too), roles, app access, passwords, deleting accounts, invites. A superadmin may use every app. |

The server always keeps one superadmin who can sign in: demoting, disabling or deleting the last
one is refused. Nobody can disable, delete or change the role of their own account on the website.

Each account lists the apps it may use (`turaword`, `turappt`). An app signs in with
`"app": "turappt"` (or `turaword`); an account without that app gets 403 with
`code: "no_app_access"` and the message "Your account can't use TuraPPT. Ask an administrator for
access." A new account gets the apps of the invite it used, or `TURAWORD_DEFAULT_APPS` without an
invite. Existing accounts got both apps and kept their administrators when the roles came in
(migration 3).

### The first superadmin

Nobody is a superadmin until you make one with the server's command line, on the machine where
the server runs and with its settings:

```sh
# a new account (asks for the password twice, without echo):
turaword-account-server --config /etc/turaword/account-server.env superadmin create --email you@example.com --name "Your Name"
# or an account that already exists:
turaword-account-server --config /etc/turaword/account-server.env superadmin grant --email you@example.com
```

On a server set up with [`packaging/account-server/deploy`](../packaging/account-server/deploy/README.md)
the installer does this for you, and `sudo turaword-admin …` runs the same commands. Then sign in
on the website with that email and open Admin, or make invites in TuraWord's File › Account, or:

```sh
sudo turaword-admin invite create --uses 1 --expires 7d --label "Ada"
```

### The command line

`turaword-account-server [--config FILE] COMMAND ...` applies the migrations, does one thing in the
database and exits. It needs `TURAWORD_DATABASE_URL` like the server. Passwords are read from
standard input (without echo on a terminal, asked twice; otherwise one line), never from the
command line.

| Command | Does |
|---|---|
| `superadmin create --email E [--name N]` | Creates a superadmin account (the name defaults to the email's first part) |
| `superadmin grant --email E` | Makes an account a superadmin |
| `admin create --email E [--name N]` | Creates an administrator account |
| `admin grant --email E` / `admin revoke --email E` | Makes an account an administrator, or a user again |
| `user role --email E --role R` | Sets the role: `user`, `admin` or `superadmin` |
| `user apps --email E --apps LIST` | Sets the apps the account may use: `turaword,turappt`, one of them, or `none` |
| `user delete --email E` | Deletes the account and its sessions |
| `invite create [--uses N] [--expires 7d\|12h] [--label L] [--apps LIST]` | Makes an invite (for both apps unless `--apps` says otherwise) and prints its code once |
| `invite list` | The invites: number, status (active, used, expired, revoked), uses, expiry, label |
| `invite revoke ID` | Revokes an invite |
| `user list` | The accounts: number, role, status, created, email and name |
| `user disable --email E` / `user enable --email E` | Disables an account (and ends its sessions) or enables it |
| `user reset-password --email E` | Sets a new password and ends all of the account's sessions |

The server always keeps one superadmin who can sign in: demoting, disabling or deleting the last
one is refused. A disabled account can't sign in (it is told so only after giving the right password),
and its sessions end at once.

## Real users need a hosted server with HTTPS

[`packaging/account-server/deploy`](../packaging/account-server/deploy/README.md) does all of this
on an Ubuntu 24.04 or Debian 12 machine with one script (`install.sh`): PostgreSQL, Caddy for
HTTPS, a systemd service, nightly backups and the first administrator.

Your own Mac is not reachable from other computers, so `127.0.0.1:8787` only works for TuraWord on
that same Mac. For other people to sign in you need:

1. A machine on the internet (a small VPS or cloud VM) running `turaword-account-server`, and a
   PostgreSQL database it can reach (on the same machine, or a managed database on a private
   network: the server connects without TLS to the database, so keep that link private).
2. A domain name, for example `accounts.example.com`, pointing at that machine.
3. A reverse proxy that terminates HTTPS with a real certificate (Caddy does this on its own;
   nginx with Let's Encrypt works too) and forwards to the server on loopback:

   ```
   accounts.example.com {
       reverse_proxy 127.0.0.1:8787
   }
   ```

   Keep the server on `127.0.0.1`; only the proxy is public. Use `--allow-public-http` only when
   the proxy runs on another host of a private network, and firewall the port.
4. Run it as a service (systemd, launchd) with the environment file readable by that service only.
5. In TuraWord, set File › Options › General › Account server to `https://accounts.example.com`
   (or set `TURAWORD_ACCOUNT_SERVER` for everyone, for example in your installer). The app accepts
   plain `http://` only for this computer, so a public address must be `https://`.
6. Back up the database.

## The API

JSON over HTTP. Errors are `{"error": "message"}` with the status below. Bodies over 16 KiB are
refused (413). `Authorization: Bearer TOKEN` authenticates.

| Method and path | Body | Answer |
|---|---|---|
| `GET /v1/signup` | | 200 `{mode: "invite"\|"open"\|"closed"}` |
| `POST /v1/register` | `{email, password, display_name, invite_code?}` | 201 `{user}`; 400 invalid; 403 `{error, code: "invalid_invite"}` for any code that can't be used, or sign-up closed; 409 email taken; 429 too many attempts from one address |
| `POST /v1/login` | `{email, password, app?}` | 200 `{token, user, expires_in}`; 401 "The email or password is wrong." (the same for both); 403 the account is disabled (only with the right password), or `code: "no_app_access"` when it may not use `app`; 400 an `app` other than `turaword` or `turappt`; 429 too many failures |
| `POST /v1/logout` | (bearer) | 204; the token stops working |
| `GET /v1/me` | (bearer) | 200 `{id, email, display_name, initials, is_admin, role, apps}` (`is_admin` is true for administrators and superadmins; `apps` is every app for a superadmin); 401 no session (or the account is disabled) |
| `PATCH /v1/me` | (bearer) `{display_name}` | 200 the user |
| `POST /v1/password` | (bearer) `{old, new}` | 204, and every other session of the user ends; 403 the old password is wrong |
| `GET /healthz` | | 200 `{ok: true}`; 503 when the database doesn't answer |

The admin API needs the bearer token of an administrator; anyone else gets 403. An administrator
may change only accounts whose role is user (403 otherwise); a superadmin any account.

| Method and path | Body | Answer |
|---|---|---|
| `POST /v1/admin/invites` | `{uses?: 1–1000, expires_days?: 1–365, label?, apps?}` | 201 `{invite, code}`; the code is in this answer only |
| `GET /v1/admin/invites` | | 200 `{invites: [{id, label, created_by, created_at, expires_at, max_uses, uses, status, apps}]}` (times in Unix seconds) |
| `POST /v1/admin/invites/{id}/revoke` | | 200 `{invite}`; 404 no such invite |
| `GET /v1/admin/users` | | 200 `{users: [{id, email, display_name, is_admin, role, apps, disabled, created_at, last_login_at}]}` |
| `POST /v1/admin/users/{id}/disable` | | 200 `{user}`, its sessions ended; 409 your own account or the last administrator; 404 no such account |
| `POST /v1/admin/users/{id}/enable` | | 200 `{user}` |
| `POST /v1/admin/users/{id}/apps` | `{apps: ["turaword", "turappt"]}` | 200 `{user}`; 400 an unknown app |
| `POST /v1/admin/users/{id}/password` | `{password}` | 204, and every session of the account ends |
| `POST /v1/admin/users/{id}/role` | `{role: "user"\|"admin"\|"superadmin"}` | Superadmin only. 200 `{user}`; 409 the last superadmin |
| `POST /v1/admin/users/{id}/delete` | | Superadmin only. 204; 409 your own account or the last superadmin; 404 no such account |

Rules: emails are trimmed and lowercased and unique; passwords are 8 characters or more (and at
most 1024 bytes); display names are 1 to 100 characters without control characters.

## The website

The server's own pages, plain HTML and CSS without scripts (`src/site.rs`, `site/style.css`):

| Page | What it is |
|---|---|
| `/` | The landing page for TuraWord and TuraPPT. The header has the apps, Download and, signed out, **Sign in** and **Sign up**; signed in, the account's initials and name, Sign out, and Admin for administrators. Each app's card offers its installers to signed-in accounts that may use the app, and says so to those that may not. |
| `/signin`, `/signup` | Sign in, and create an account (with the Invite code field when sign-up is by invite; closed sign-up says to ask an administrator). Creating an account signs it in. |
| `/account` | Name, email, role and the apps the account may use; change the name and the password (other sessions end). |
| `/admin` | Administrators and superadmins: the accounts (role, apps, status, last sign-in) with the actions the role allows, and the invites (make one with uses, expiry, label and apps, its code shown once; revoke). |
| `/downloads/FILE` | An installer from the downloads folder, for signed-in accounts that may use its app. |

A browser's session is the same kind of session as the apps', in the cookie `tura_session`
(`HttpOnly`, `SameSite=Lax`, `Secure` when the proxy says the request came over HTTPS with
`X-Forwarded-Proto: https`, which Caddy sends). Every form that changes something carries a token
derived from the session, and a post whose `Origin` or `Sec-Fetch-Site` names another site is
refused. Pages are sent with `Content-Security-Policy` (no scripts, forms only to this site),
`X-Frame-Options: DENY` and `Cache-Control: no-store`; everything people typed is escaped.

## Security notes

- Passwords are hashed with argon2id (19 MiB, 2 passes, a random salt each) and never logged. An
  unknown email is checked against a decoy hash, so it takes as long as a wrong password.
- A session token is 32 random bytes from the operating system, base64url-encoded. The database
  keeps only its SHA-256, with an expiry 30 days after its last use. Expired sessions are deleted
  hourly.
- Invite codes have 80 random bits and only their SHA-256 is stored; wrong codes count with the
  per-address sign-in failures below.
- Failed sign-ins are counted in memory: 5 per email and 30 per client address in 15 minutes, then
  429 until the window ends. Behind a reverse proxy every client has the proxy's address, so the
  per-address limit counts everyone together; the per-email limit still works. Counters reset when
  the server restarts.
- Schema migrations are SQL files embedded in the binary (`migrations/`), applied at startup in
  one transaction and recorded in `schema_migrations`.
- The app keeps the token in the operating system's keychain (macOS Keychain, Windows Credential
  Manager, Secret Service) under the service "TuraWord account", never in a file. Command results,
  MCP answers and logs never contain the token or a password.

## In the app and headless

- The title bar shows Sign in; signed in, the account's initials open a menu with the name, the
  email, Account settings… (File › Account) and Sign out.
- Create account shows an Invite code field when the server's sign-up is by invite; a code the
  server refuses is reported under that field, which takes the focus.
- Administrators see Invites and users in File › Account: create an invite (uses, expiry in days,
  label) and see its code once with Copy code; revoke invites; disable or enable accounts. Others
  never see the section.
- Commands: `account.status`, `account.signIn {email, password}`,
  `account.register {email, password, displayName, inviteCode?}`, `account.signup`,
  `account.signOut`, `account.update {displayName}`,
  `account.changePassword {oldPassword, newPassword}`, `account.server {url}`; for administrators
  `account.invites.create {uses?, expiresDays?, label?}` (returns the code once),
  `account.invites.list`, `account.invites.revoke {id}`, `account.users.list`,
  `account.users.disable {id}`, `account.users.enable {id}`. The CLI and MCP run them too, for example
  `wordcraft-cli run --cmd 'account.signIn={"email":"…","password":"…"}' --cmd 'account.status={}'`
  (the CLI keeps the session in the keychain, like the app). Prefer a script file read from
  standard input (`--script -`) to a password on the command line, where other users can see it.
- Requests time out after 10 seconds. Signed out, or with the server unreachable, TuraWord works as
  before; the account shows the reason.

## Tests

`cargo test -p turaword-account-server` runs the API, the roles and app access, the website and the
command line against memory. With
`TURAWORD_TEST_DATABASE_URL` exported in your shell it also runs against PostgreSQL, in schemas
of its own (`turaword_test_<pid>` and two siblings for the invite and command-line scenarios) that
it drops afterwards, so your real tables are untouched. The roles and app-access scenario runs
there too. The invite scenario includes eight
registrations racing for one single-use code.
