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
| `--allow-public-http` | Allows an address other than loopback. Without it the server refuses to bind one. |
| `RUST_LOG` | `warn`, `info` (default), `debug`. |

## Real users need a hosted server with HTTPS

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
| `POST /v1/register` | `{email, password, display_name}` | 201 `{user}`; 400 invalid; 409 email taken; 429 too many accounts from one address |
| `POST /v1/login` | `{email, password}` | 200 `{token, user, expires_in}`; 401 "The email or password is wrong." (the same for both); 429 too many failures |
| `POST /v1/logout` | (bearer) | 204; the token stops working |
| `GET /v1/me` | (bearer) | 200 `{id, email, display_name, initials}`; 401 no session |
| `PATCH /v1/me` | (bearer) `{display_name}` | 200 the user |
| `POST /v1/password` | (bearer) `{old, new}` | 204, and every other session of the user ends; 403 the old password is wrong |
| `GET /healthz` | | 200 `{ok: true}`; 503 when the database doesn't answer |

Rules: emails are trimmed and lowercased and unique; passwords are 8 characters or more (and at
most 1024 bytes); display names are 1 to 100 characters without control characters.

## Security notes

- Passwords are hashed with argon2id (19 MiB, 2 passes, a random salt each) and never logged. An
  unknown email is checked against a decoy hash, so it takes as long as a wrong password.
- A session token is 32 random bytes from the operating system, base64url-encoded. The database
  keeps only its SHA-256, with an expiry 30 days after its last use. Expired sessions are deleted
  hourly.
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
- Commands: `account.status`, `account.signIn {email, password}`,
  `account.register {email, password, displayName}`, `account.signOut`,
  `account.update {displayName}`, `account.changePassword {oldPassword, newPassword}`,
  `account.server {url}`. The CLI and MCP run them too, for example
  `wordcraft-cli run --cmd 'account.signIn={"email":"…","password":"…"}' --cmd 'account.status={}'`
  (the CLI keeps the session in the keychain, like the app). Prefer a script file read from
  standard input (`--script -`) to a password on the command line, where other users can see it.
- Requests time out after 10 seconds. Signed out, or with the server unreachable, TuraWord works as
  before; the account shows the reason.

## Tests

`cargo test -p turaword-account-server` runs the API against memory. With
`TURAWORD_TEST_DATABASE_URL` exported in your shell it also runs against PostgreSQL, in a schema
of its own (`turaword_test_<pid>`) that it drops afterwards, so your real tables are untouched.
