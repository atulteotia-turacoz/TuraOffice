# The account server

TuraWord's sign-in goes through a small server of our own, `turaword-account-server`
(`apps/turaword-account-server`). The app never connects to the database and holds no database
credentials: anyone who installs the app could read credentials out of it. The app talks only to
this server, over HTTPS.

```
TuraWord app  ──HTTPS──>  reverse proxy (TLS)  ──HTTP, loopback──>  turaword-account-server  ──>  PostgreSQL
```

## Running it on your own computer

1. Have PostgreSQL running and a database for the accounts (for example `TuraWord`; the name is
   case-sensitive in the URL).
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
   `listening on http://127.0.0.1:8787`. The app's default account server is this address, so
   Sign in works at once on the same computer.

Settings (environment, or a `KEY=VALUE` file given with `--config FILE`, whose values win):

| Setting | Meaning |
|---|---|
| `TURAWORD_DATABASE_URL` | Required. The PostgreSQL URL. The server refuses to start without it and never prints it. |
| `TURAWORD_ACCOUNT_LISTEN` | The address to listen on. Default `127.0.0.1:8787`. `--listen ADDR` overrides it. |
| `TURAWORD_SIGNUP` | Who may create an account: `invite` (default: with an invite code), `open` (anyone) or `closed` (nobody; accounts only from the command line). `--signup MODE` overrides it. |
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

### The first administrator

Nobody is an administrator until you make one with the server's command line, on the machine where
the server runs and with its settings:

```sh
# a new account (asks for the password twice, without echo):
turaword-account-server --config /etc/turaword/account-server.env admin create --email you@example.com --name "Your Name"
# or an account that already exists:
turaword-account-server --config /etc/turaword/account-server.env admin grant --email you@example.com
```

On a server set up with [`packaging/account-server/deploy`](../packaging/account-server/deploy/README.md)
the installer does this for you, and `sudo turaword-admin …` runs the same commands. Then sign in
to TuraWord with that email and make invites in File › Account, or:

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
| `admin create --email E [--name N]` | Creates an administrator account (the name defaults to the email's first part) |
| `admin grant --email E` / `admin revoke --email E` | Makes an account an administrator, or not |
| `invite create [--uses N] [--expires 7d\|12h] [--label L]` | Makes an invite and prints its code once |
| `invite list` | The invites: number, status (active, used, expired, revoked), uses, expiry, label |
| `invite revoke ID` | Revokes an invite |
| `user list` | The accounts: number, role, status, created, email and name |
| `user disable --email E` / `user enable --email E` | Disables an account (and ends its sessions) or enables it |
| `user reset-password --email E` | Sets a new password and ends all of the account's sessions |

The server always keeps one administrator who can sign in: revoking or disabling the last one is
refused. A disabled account can't sign in (it is told so only after giving the right password),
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
| `POST /v1/login` | `{email, password}` | 200 `{token, user, expires_in}`; 401 "The email or password is wrong." (the same for both); 403 the account is disabled (only with the right password); 429 too many failures |
| `POST /v1/logout` | (bearer) | 204; the token stops working |
| `GET /v1/me` | (bearer) | 200 `{id, email, display_name, initials, is_admin}`; 401 no session (or the account is disabled) |
| `PATCH /v1/me` | (bearer) `{display_name}` | 200 the user |
| `POST /v1/password` | (bearer) `{old, new}` | 204, and every other session of the user ends; 403 the old password is wrong |
| `GET /healthz` | | 200 `{ok: true}`; 503 when the database doesn't answer |

The admin API needs the bearer token of an administrator; anyone else gets 403.

| Method and path | Body | Answer |
|---|---|---|
| `POST /v1/admin/invites` | `{uses?: 1–1000, expires_days?: 1–365, label?}` | 201 `{invite, code}`; the code is in this answer only |
| `GET /v1/admin/invites` | | 200 `{invites: [{id, label, created_by, created_at, expires_at, max_uses, uses, status}]}` (times in Unix seconds) |
| `POST /v1/admin/invites/{id}/revoke` | | 200 `{invite}`; 404 no such invite |
| `GET /v1/admin/users` | | 200 `{users: [{id, email, display_name, is_admin, disabled, created_at}]}` |
| `POST /v1/admin/users/{id}/disable` | | 200 `{user}`, its sessions ended; 409 your own account or the last administrator; 404 no such account |
| `POST /v1/admin/users/{id}/enable` | | 200 `{user}` |

Rules: emails are trimmed and lowercased and unique; passwords are 8 characters or more (and at
most 1024 bytes); display names are 1 to 100 characters without control characters.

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

`cargo test -p turaword-account-server` runs the API against memory. With
`TURAWORD_TEST_DATABASE_URL` exported in your shell it also runs against PostgreSQL, in schemas
of its own (`turaword_test_<pid>` and two siblings for the invite and command-line scenarios) that
it drops afterwards, so your real tables are untouched. The invite scenario includes eight
registrations racing for one single-use code.
