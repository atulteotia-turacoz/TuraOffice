# Accounts: signing in to TuraPPT

TuraPPT can sign in to the TuraOffice account server (`../accounts`, `turaoffice-server`), the one
TuraWord and TuraExcel use, so an organization can
decide who may use which app and manage its people from inside the app. Signing in is optional:
signed out, or with the server unreachable, TuraPPT works exactly as it does without accounts, and
nothing about the presentations changes.

The app never talks to a database. It talks to the account server over HTTPS (plain HTTP only to
the server on the same computer), and keeps the session token in the operating system's keychain.

## The server

- Default address: `http://127.0.0.1:8787` (a server on this computer).
- Preferences › Account › Account server sets another one. `https://` is required, except
  `http://` to this computer (`localhost`, `127.0.0.0/8`, `::1`); an address the rules refuse is not
  saved. Empty goes back to the default.
- The environment variable `TURAPPT_ACCOUNT_SERVER`, else `TURA_ACCOUNT_SERVER` (shared with
  TuraWord), overrides the setting.
- An organization policy can fix the address for everyone: `"settings": {"accountServer":
  "https://accounts.example.com"}` ([admin-policy.md](admin-policy.md)). It wins over the setting
  and over the environment variables.
- Requests give up after 10 seconds and never follow a redirect; a plain `http://` request never
  goes through a proxy.

The API is TuraWord's (`/v1/signup`, `/v1/register`, `/v1/login`, `/v1/logout`, `/v1/me`,
`/v1/password`, `/v1/admin/invites…`, `/v1/admin/users…`), with these additions:

- `POST /v1/login` sends `"app": "turappt"`. An account that may not use TuraPPT is answered with
  403 `{"code": "no_app_access"}`, which TuraPPT shows as "Your account can't use TuraPPT. Ask an
  administrator."
- Users carry `"role": "user"|"admin"|"superadmin"` and `"apps": ["turaword", "turappt"]`;
  `is_admin` is true for admins and superadmins. A server that doesn't send them still works: the
  role then follows `is_admin` and the apps are not shown.
- `POST /v1/admin/users/{id}/apps {"apps": [...]}`: an admin changes regular users, a superadmin
  anyone.
- `POST /v1/admin/users/{id}/role {"role": ...}`: superadmins only; refused (409) when it would
  leave no superadmin.

## In the app

- The title bar shows **Sign in** while signed out; it opens File › Account. Signed in, it shows the
  account's initials, which open a menu with the name, the email, the role, Account settings… and
  Sign out.
- **File › Account**, signed out: Sign in (email, password) or Create account (email, display name,
  the password twice and, when the server's sign-up is by invite, the invite code). A code the
  server refuses is reported under its field.
- Signed in: the name, email, role and apps; change the display name or the password; Sign out.
- **Invites and users**, for admins and superadmins only: create an invite (uses, expiry in days,
  label) and see its code once with Copy code; revoke invites; for each account its role, check
  boxes for TuraWord and TuraPPT access, and Disable/Enable. An admin changes regular users only; a
  superadmin changes anyone and also gets a role picker for each account.
- A sign-in is kept in the keychain under the service "TuraPPT account" (one entry per server) and
  tried again at the next start. The window runs requests in the background and says "Signed in
  as …" or "Signed out" in the status bar.
- The organization policy's turned-off commands stay off: `"disable": ["account.*"]` hides Sign in
  and refuses every account command; turning off single ones (`account.register`) works too.
- In the browser (the web build) accounts are not available: the commands say so and the title bar
  shows no Sign in.

## Commands

None of them is journaled or undoable, and no result ever holds a token or a password. In the app a
request returns `{"started": true}` with the status and finishes in the background; follow it with
`account.status`. The CLI and MCP wait for the answer.

| Command | Parameters | What it does |
|---|---|---|
| `account.status` | | who is signed in (`signedIn`, `user` with `role` and `apps`, `server`, `busy`, `error`, `errorKind`, `notice`, `signup`, `available`); the first call tries the saved sign-in |
| `account.signIn` | `email`, `password` | signs in; `errorKind: noAppAccess` when the account may not use TuraPPT |
| `account.register` | `email`, `password`, `displayName`, `inviteCode?` | creates the account and signs in; `errorKind: badInvite` for a code the server refuses |
| `account.signup` | | asks who may create an account: `invite`, `open` or `closed` |
| `account.signOut` | | ends the session on the server and forgets it here |
| `account.update` | `displayName` | renames the signed-in account |
| `account.changePassword` | `oldPassword`, `newPassword` | changes the password; other sessions end |
| `account.server` | `url?` | reports the server, the setting and the override; with `url`, saves the setting |
| `account.invites.create` | `uses?`, `expiresDays?`, `label?` | administrators: makes an invite; the code is in this result only |
| `account.invites.list` | | administrators: the invites, never a code |
| `account.invites.revoke` | `id` | administrators: revokes an invite |
| `account.users.list` | | administrators: the accounts with role, apps and state |
| `account.users.disable` / `account.users.enable` | `id` | administrators: disables (ending its sessions) or enables an account |
| `account.users.apps` | `id`, `apps` | administrators: the apps an account may use (`["turaword", "turappt"]`, `[]` for none) |
| `account.users.role` | `id`, `role` | superadmins: `user`, `admin` or `superadmin` |

From the command line the session is kept in the keychain too:

```sh
# Put the commands in a file rather than a password on the command line, where other users can see it.
printf '%s\n' 'account.signIn={"email":"you@example.com","password":"…"}' 'account.status' > signin.txt
turappt-cli run --cmd-file signin.txt --print
```

`turappt-cli mcp` exposes the same commands to agents.

## Code

- `crates/account` (`turappt-account`): the HTTP client (ureq with rustls), the address rules, the
  keychain vault and, with the `test-support` feature, an in-memory fake server for tests. It
  depends on no other workspace crate; in the browser it builds without the HTTP client and the
  keychain, and its calls answer "not available".
- `crates/engine/src/account.rs` and `crates/engine/src/cmd/account.rs`: the app-wide account state
  and the `account.*` commands.
- `crates/ui-egui/src/account_ui.rs` (title bar, background requests) and
  `crates/ui-egui/src/backstage/account.rs` (File › Account).
