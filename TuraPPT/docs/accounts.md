# Accounts: signing in to TuraPPT

TuraPPT signs in to the TuraOffice account server (`../accounts`, `turaoffice-server`), the one
TuraWord and TuraExcel use, so an organization can decide who may use which app and manage its
people from inside the app.

## Sign-in is required (desktop app)

The desktop app (`apps/turappt`) works only for a signed-in account that may use TuraPPT:

- At start it shows a full-window sign-in page before anything else: TuraPPT's name, email,
  password, **Sign in**, the account server's address with **Change server…** (Preferences; not
  shown when an organization policy fixes `accountServer`), **Create an account** (opens the
  server's `/signup` page in the browser) and **Quit**. A wrong password, an account without
  TuraPPT or a disabled account shows the server's message there.
- Until access is granted no presentation opens and no command runs except `account.*`,
  Preferences, About and Quit: not from the menus, the keyboard, the control channel
  (`ui.inspect`, window input, `account.*` through `command`, Preferences and `app.quit` only) nor
  the engine (`turappt_engine::account::gate_refusal`). Files named on the command line, sent by
  Finder or the system, the sample deck, `--show` and AutoRecover wait and open once it is.
- **Offline for 7 days.** At start, and every 6 hours while the app runs, the app asks the server
  (`GET /v1/me`) whether the account may still use TuraPPT. A yes records the time. If the server
  can't be reached (no network, a timeout, a 5xx), TuraPPT keeps working for 7 × 24 hours after the
  last yes, for the same account, with the notice "Offline — signed in as <email>. Connect within N
  days to keep using TuraPPT." After that, or when a saved sign-in was never confirmed, the sign-in
  page says "Connect to the internet to sign in to TuraPPT. The last check was more than 7 days
  ago." A last check dated in the future (the clock was turned back) counts as expired, not as time
  left.
- **Refused.** If the server says no for good (the session ended or the token is invalid, TuraPPT
  was taken off the account, the account is disabled), the saved sign-in is forgotten. While
  presentations are open nothing is lost: the window covers the editor with a page that explains
  why, turns editing off and offers **Save all and quit** (untitled presentations ask where to
  save, as usual); saving and closing still work. Signing in again with an account that may use
  TuraPPT lifts it.
- **Sign out** (the title bar's account menu or File › Account) first asks Save / Don't Save /
  Cancel for each changed presentation, closes them and returns to the sign-in page; Cancel keeps
  you signed in.
- The time of the last yes and the account it was for (id, email, name) are kept with the session
  token in the operating system's keychain entry (service "TuraPPT account", one entry per server),
  not in the preferences file. An entry saved before this rule holds the token only and counts as
  never confirmed: it opens TuraPPT once the server answers.
- The requirement is set by the desktop binary itself (`SlideApp::require_sign_in` in
  `apps/turappt/src/main.rs`). No preference, environment variable or command-line flag turns it
  off, and an organization policy that disables `account.*` can't turn off signing in, signing out
  or the checks while it is required.
- Not gated: `turappt-cli` (and `turappt-cli mcp`), the test harness and other embedders; the web
  build (`apps/turappt-web`) is gated by the account server itself, which serves
  `/app/turappt/` only to signed-in accounts that may use TuraPPT.

The app never talks to a database. It talks to the account server over HTTPS (plain HTTP only to
the server on the same computer), and keeps the session token in the operating system's keychain.

## The server

- Default address: `https://turaoffice.turacoz.com` (TuraOffice's account server). Order: an
  organization policy's `accountServer`, then `TURAPPT_ACCOUNT_SERVER`/`TURA_ACCOUNT_SERVER`, then
  the Preferences setting, then this default.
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

- In an app that doesn't require a sign-in (tests, other embedders) the title bar shows **Sign in**
  while signed out; it opens File › Account. Signed in, it shows the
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
| `account.status` | | who is signed in (`signedIn`, `user` with `role` and `apps`, `server`, `busy`, `error`, `errorKind`, `notice`, `signup`, `available`, `signInRequired`, `access`, `revoked`); the first call tries the saved sign-in. `access` is `{state: granted\|offline\|blocked\|checking, daysLeft, reason, reasonKind, lastVerified, open}` |
| `account.check` | | asks the server again whether the account may still use TuraPPT (the window does this every 6 hours); a refusal forgets the saved sign-in |
| `account.signIn` | `email`, `password` | signs in and opens the sign-in gate; `errorKind: noAppAccess` when the account may not use TuraPPT |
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
  access rule (`access.rs`: granted, offline grace, blocked; unit-tested without a clock or a
  network), the keychain vault and, with the `test-support` feature, an in-memory fake server for tests. It
  depends on no other workspace crate; in the browser it builds without the HTTP client and the
  keychain, and its calls answer "not available".
- `crates/engine/src/account.rs` and `crates/engine/src/cmd/account.rs`: the app-wide account state
  and the `account.*` commands.
- `crates/ui-egui/src/gate.rs` (the sign-in page, the six-hourly check, Save all and quit, what
  waits for access), `crates/ui-egui/src/account_ui.rs` (title bar, background requests) and
  `crates/ui-egui/src/backstage/account.rs` (File › Account).
