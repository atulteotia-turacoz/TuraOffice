# The TuraOffice server

TuraWord, TuraPPT and TuraExcel share one sign-in: a small server of our own, `turaoffice-server`
(`accounts/server`, its own Cargo workspace in `accounts/`). The same server shows the website:
TuraOffice's landing page with Sign in and Sign up in its header, a card for each app once signed
in, the account page, the installers, the browser versions of the apps and the administration page
(see [The website](#the-website)). One account works in every app; each account has a role (user,
administrator or superadmin) and a list of the apps it may use (`turaword`, `turappt`,
`turaexcel`). The apps never connect to the database and hold no database credentials: anyone who
installs an app could read credentials out of it. The apps talk only to this server, over HTTPS.
Deploying it: [deployment.md](deployment.md).

```
TuraWord, TuraPPT, browsers  ──HTTPS──>  reverse proxy (TLS)  ──HTTP, loopback──>  turaoffice-server  ──>  PostgreSQL (database TuraWord)
```

## Running it on your own computer

1. Have PostgreSQL running and a database for the accounts, `TuraWord` (the name is
   case-sensitive in the URL). Every app uses the same server, so use one database.
2. Put the database URL in a file outside the repository that only you can read:

   ```sh
   mkdir -p ~/.config/turaoffice
   printf 'TURAOFFICE_DATABASE_URL=postgres://USER:PASSWORD@localhost:5432/TuraWord\n' > ~/.config/turaoffice/server.env
   chmod 600 ~/.config/turaoffice/server.env
   ```

   Characters such as `@`, `:`, `/` and `%` in the password must be percent-encoded (`@` is `%40`).
   Never put this URL in the repository, a script, a log or a commit. (An existing
   `~/.config/turaword/account-server.env` with `TURAWORD_DATABASE_URL` still works.)
3. Start the server:

   ```sh
   accounts/run-local.sh
   ```

   It listens on `http://127.0.0.1:8787`, applies the schema migrations and logs
   `listening on http://127.0.0.1:8787`. Open that address in a browser for the landing page. The
   apps' default account server is this address, so Sign in works at once on the same computer.
   `TURAOFFICE_ENV=FILE` makes the script read another settings file. Installers in `dist/` at the
   top of the checkout (or `TURAOFFICE_DOWNLOADS_DIR`) are offered on the website, and browser
   versions in `dist/web/<app id>/` (or `TURAOFFICE_WEB_DIR`) are served at `/app/<app id>/`.
4. Make the first superadmin (it asks for the password twice, without echo):

   ```sh
   cd accounts && cargo run --release -p turaoffice-server -- --config ~/.config/turaoffice/server.env superadmin create --email you@example.com --name "Your Name"
   ```

Settings (environment, or a `KEY=VALUE` file given with `--config FILE`, whose values win). Each
`TURAOFFICE_*` setting is also read under its old TuraWord name (in brackets) when the new one is
not set, so an existing settings file keeps working:

| Setting | Meaning |
|---|---|
| `TURAOFFICE_DATABASE_URL` (`TURAWORD_DATABASE_URL`) | Required. The PostgreSQL URL. The server refuses to start without it and never prints it. |
| `TURAOFFICE_LISTEN` (`TURAWORD_ACCOUNT_LISTEN`) | The address to listen on. Default `127.0.0.1:8787`. `--listen ADDR` overrides it. |
| `TURAOFFICE_SIGNUP` (`TURAWORD_SIGNUP`) | Who may create an account: `invite` (default: with an invite code), `open` (anyone) or `closed` (nobody; accounts only from the command line). `--signup MODE` overrides it. |
| `TURAOFFICE_DEFAULT_APPS` (`TURAWORD_DEFAULT_APPS`) | The apps an account made without an invite may use, `turaword,turappt,turaexcel` by default. |
| `TURAOFFICE_DOWNLOADS_DIR` (`TURAWORD_DOWNLOADS_DIR`) | A folder of installers the website offers (files named `turaword…`, `wordcraft…`, `turappt…` or `turaexcel…`, ending in `.dmg`, `.pkg`, `.msi`, `.exe`, `.zip`, `.AppImage`, `.deb`, `.rpm`, `.tar.gz` or `.flatpak`; a browser version's `…-web-…` zip is never offered). `--downloads DIR` overrides it. |
| `TURAOFFICE_WEB_DIR` | The folder of browser versions, `<folder>/<app id>/index.html`, served at `/app/<app id>/`. Default `/var/lib/turaoffice/web`. `--web DIR` overrides it. |
| `TURAOFFICE_DOCUMENTS_DIR` | Where shared documents' versions are kept, one folder per document, one file per version. Default `/var/lib/turaoffice/documents`; made (mode 700) at start when missing, and the server refuses to start when it can't write there. `--documents DIR` overrides it. |
| `TURAOFFICE_MAX_DOCUMENT_MB` | The largest shared document accepted by an upload or a save, in MB (1 to 4096). Default `200`. |
| `TURAOFFICE_LANGUAGETOOL_URL` | The organisation's LanguageTool server for grammar checks, plain HTTP without a path, e.g. `http://127.0.0.1:8010` (what `install.sh --languagetool` sets up). Not set: grammar checking is off (`GET /v1/grammar` says `available: false`, checks get 503). |
| `--allow-public-http` | Allows an address other than loopback. Without it the server refuses to bind one. |
| `RUST_LOG` | `warn`, `info` (default), `debug`. |

## Sign-up by invite

By default (`TURAOFFICE_SIGNUP=invite`) a new account needs an invite code. An administrator makes
codes on the website's Admin page, in TuraWord (File › Account › Invites and users) or with the
command line below. A code looks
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

Each account lists the apps it may use (`turaword`, `turappt`, `turaexcel`). An app signs in with
`"app": "turappt"` (or `turaword`, `turaexcel`); an account without that app gets 403 with
`code: "no_app_access"` and the message "Your account can't use TuraPPT. Ask an administrator for
access." A new account gets the apps of the invite it used, or `TURAOFFICE_DEFAULT_APPS` without an
invite. Existing accounts got TuraWord and TuraPPT and kept their administrators when the roles
came in (migration 3); migration 4 allows TuraExcel and makes it part of the default for new rows,
without changing the apps of existing accounts and invites.

### The first superadmin

Nobody is a superadmin until you make one with the server's command line, on the machine where
the server runs and with its settings:

```sh
# a new account (asks for the password twice, without echo):
turaoffice-server --config /etc/turaoffice/server.env superadmin create --email you@example.com --name "Your Name"
# or an account that already exists:
turaoffice-server --config /etc/turaoffice/server.env superadmin grant --email you@example.com
```

On a server set up with [`accounts/deploy`](../accounts/deploy/README.md) the installer does this
for you, and `sudo turaoffice-admin …` runs the same commands. Then sign in on the website with
that email and open Admin, or make invites in TuraWord's File › Account, or:

```sh
sudo turaoffice-admin invite create --uses 1 --expires 7d --label "Ada" --apps turaword,turappt
```

### The command line

`turaoffice-server [--config FILE] COMMAND ...` applies the migrations, does one thing in the
database and exits. It needs `TURAOFFICE_DATABASE_URL` like the server. Passwords are read from
standard input (without echo on a terminal, asked twice; otherwise one line), never from the
command line.

| Command | Does |
|---|---|
| `superadmin create --email E [--name N]` | Creates a superadmin account (the name defaults to the email's first part) |
| `superadmin grant --email E` | Makes an account a superadmin |
| `admin create --email E [--name N]` | Creates an administrator account |
| `admin grant --email E` / `admin revoke --email E` | Makes an account an administrator, or a user again |
| `user role --email E --role R` | Sets the role: `user`, `admin` or `superadmin` |
| `user apps --email E --apps LIST` | Sets the apps the account may use: any of `turaword,turappt,turaexcel`, or `none` |
| `user delete --email E` | Deletes the account and its sessions |
| `invite create [--uses N] [--expires 7d\|12h] [--label L] [--apps LIST]` | Makes an invite (for every app unless `--apps` says otherwise) and prints its code once |
| `invite list` | The invites: number, status (active, used, expired, revoked), uses, expiry, label |
| `invite revoke ID` | Revokes an invite |
| `user list` | The accounts: number, role, status, created, email and name |
| `user disable --email E` / `user enable --email E` | Disables an account (and ends its sessions) or enables it |
| `user reset-password --email E` | Sets a new password and ends all of the account's sessions |
| `template list [--app A]` / `template add --app A --file PATH --name N [--client C] [--category C] [--description D] [--people EMAILS] [--thumbnail PNG]` / `template replace ID --file PATH` / `template delete ID` | The organisation's template library ([templates.md](templates.md)) |
| `template manager grant\|revoke --email E` / `template managers` | Who may manage templates besides the superadmins |
| `template settings [--allow-macros yes\|no]` | Whether macro-enabled templates may be uploaded (no by default) |
| `canva [--enabled yes\|no]` | Shows or sets Canva for everyone (off by default; [canva.md](canva.md)) |
| `canva credentials [--client-id ID \| --clear]` | Shows, saves or removes Canva's client ID and secret (the secret is asked for without echo or read from standard input, never an argument; sealed with `TURAOFFICE_SECRET_KEY`). The environment's `TURAOFFICE_CANVA_CLIENT_*` win when set |
| `user canva --email E --enabled yes\|no` | Turns Canva on or off for one account |

The server always keeps one superadmin who can sign in: demoting, disabling or deleting the last
one is refused. A disabled account can't sign in (it is told so only after giving the right password),
and its sessions end at once.

## Real users need a hosted server with HTTPS

Your own Mac is not reachable from other computers, so `127.0.0.1:8787` only works for the apps on
that same Mac. For other people the server runs on a machine on the internet behind HTTPS at
`https://turaoffice.turacoz.com/`, with PostgreSQL on the same machine (the server connects to the
database without TLS, so keep that link private). [deployment.md](deployment.md) sets it all up
with one script (`accounts/deploy/install.sh`): PostgreSQL, the systemd service, nightly backups,
the HTTPS site (Caddy, or the nginx block for CloudPanel), `turaoffice-update` for the installers
and browser versions, and the first superadmin. Keep the server on `127.0.0.1`; only the proxy is
public. Use `--allow-public-http` only when the proxy runs on another host of a private network,
and firewall the port. The apps accept plain `http://` only for this computer, so a public address
must be `https://`.

## The API

JSON over HTTP. Errors are `{"error": "message"}` with the status below. Bodies over 16 KiB are
refused (413). `Authorization: Bearer TOKEN` authenticates.

| Method and path | Body | Answer |
|---|---|---|
| `GET /v1/signup` | | 200 `{mode: "invite"\|"open"\|"closed"}` |
| `POST /v1/register` | `{email, password, display_name, invite_code?}` | 201 `{user}`; 400 invalid; 403 `{error, code: "invalid_invite"}` for any code that can't be used, or sign-up closed; 409 email taken; 429 too many attempts from one address |
| `POST /v1/login` | `{email, password, app?}` | 200 `{token, user, expires_in}`; 401 "The email or password is wrong." (the same for both); 403 the account is disabled (only with the right password), or `code: "no_app_access"` when it may not use `app`; 400 an `app` other than `turaword`, `turappt` or `turaexcel`; 429 too many failures |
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
| `POST /v1/admin/users/{id}/apps` | `{apps: ["turaword", "turappt", "turaexcel"]}` | 200 `{user}`; 400 an unknown app |
| `POST /v1/admin/users/{id}/password` | `{password}` | 204, and every session of the account ends |
| `POST /v1/admin/users/{id}/role` | `{role: "user"\|"admin"\|"superadmin"}` | Superadmin only. 200 `{user}`; 409 the last superadmin |
| `POST /v1/admin/users/{id}/delete` | | Superadmin only. 204; 409 your own account or the last superadmin; 404 no such account |

Rules: emails are trimmed and lowercased and unique; passwords are 8 characters or more (and at
most 1024 bytes); display names are 1 to 100 characters without control characters.

### Canva

Connecting people's own Canva accounts and passing the apps' requests to Canva's Connect API:
`/v1/canva`, `/v1/canva/consent`, `/v1/canva/connect`, `/oauth/canva/callback`,
`/v1/canva/disconnect`, `/v1/canva/designs…`, `/v1/canva/imports…` and `/v1/canva/exports…`. The
credentials are entered by a superadmin on **Admin › Canva** (`/admin/canva/credentials`) or with
`canva credentials`; `TURAOFFICE_CANVA_CLIENT_ID` and `TURAOFFICE_CANVA_CLIENT_SECRET` override them.
`TURAOFFICE_CANVA_MAX_UPLOAD_MB` sets the upload limit.
The calls, their answers and errors are in [canva.md](canva.md).

### Templates

The organisation's template library ([templates.md](templates.md)). The same authentication as
shared documents (bearer token, or the website's cookie with `X-CSRF-Token` for changes). Managers
are superadmins and accounts with the template manager permission. A template the caller may not
see (not their app, or for other people only) is 404. Error `code`s: `not_manager` (403),
`bad_type` (400: not a template or document of the app, or the name's extension disagrees with the
content), `macro_off` (400), `too_large` (413), `no_account` (400: an email in `people`),
`no_app_access` (403).

| Method and path | Who, body | Answer |
|---|---|---|
| `GET /v1/templates?app=&client=&q=` | anyone signed in | 200 `{templates: [T], clients: [..], can_manage, allow_macros, max_mb}` (the apps the account may use; by client, then name) |
| `GET /v1/templates/{id}` | may see it | 200 `{template: T}` |
| `GET /v1/templates/{id}/file` | may see it; `If-None-Match` optional | 200 the file (`ETag` = its SHA-256, `X-Template-Version`), or 304 |
| `GET /v1/templates/{id}/thumbnail` | may see it | 200 `image/png`; 404 none |
| `POST /v1/templates?app=&name=&file_name=&client=&category=&description=&visibility=org\|people&people=EMAILS` | manager; the file as the body | 201 `{template: T}` |
| `PATCH /v1/templates/{id}` | manager; `{name?, client?, category?, description?, visibility?, people?: [email]}` | 200 `{template: T}` |
| `PUT /v1/templates/{id}/file?file_name=` | manager; the new file | 200 `{template: T}`, one version more |
| `PUT` / `DELETE /v1/templates/{id}/thumbnail` | manager; a PNG of at most 2 MB | 200 `{template: T}` |
| `DELETE /v1/templates/{id}` | manager | 204 |
| `GET` / `PUT /v1/admin/template-settings` | superadmin; `{allow_macros}` | 200 `{allow_macros}` |
| `POST /v1/admin/users/{id}/template-manager` | superadmin; `{enabled}` | 200 `{user_id, template_manager}` |

`T` is `{id, app, name, client, category, description, file_name, kind: "template"|"document",
macro_enabled, version, size, sha256, thumbnail_sha256, visibility, people (managers only),
created_by, created_at, updated_at, updated_by, file_url, thumbnail_url}`.

### Shared documents

The contract with the apps is [shared-documents.md](shared-documents.md); the routes, all under
`/v1/documents` (`src/documents.rs`). Each document belongs to one app: `turaword` (`.docx`),
`turappt` (`.pptx`) or `turaexcel` (`.xlsx`; migration 6 allows it in the database):

| Method and path | Answer |
|---|---|
| `POST /v1/documents?app=&name=` | raw bytes up to `TURAOFFICE_MAX_DOCUMENT_MB`; 201 `{document}` |
| `GET /v1/documents?app=` | 200 `{owned, shared}`, most recently changed first |
| `GET`, `PATCH {name}`, `DELETE /v1/documents/{id}` | the document; rename (editors, the extension stays); delete (owner) |
| `GET`, `PUT /v1/documents/{id}/content` | download (`?version=`); save with `If-Match` and `X-Lock-Token` (409 `conflict`, 423 `locked`/`no_lock`) |
| `POST`, `DELETE /v1/documents/{id}/lock`, `POST …/lock/renew` | the edit lock (120 seconds, renewed by the apps every 30) |
| `GET /v1/documents/{id}/versions`, `POST …/versions/{n}/restore` | versions, newest first; restore as a new version |
| `GET`, `POST /v1/documents/{id}/shares`, `DELETE …/shares/{user_id}` | the people; share by email as viewer or editor (404 `no_account`, 409 `no_app_access`); remove |

How the server keeps the contract:

- Authentication is the bearer token, or for the browser versions the website's cookie; with the
  cookie, every POST, PUT, PATCH and DELETE needs `X-CSRF-Token` (the page's `tura-csrf`) and a
  same-site request, or it gets 403.
- A document the caller may not see (not theirs, not shared with them, an app they may not use,
  or no such id) is 404, the same answer for all; a viewer trying to change something, or an editor
  trying what only the owner may, gets 403. Superadmins have no special access. A disabled
  account's sessions end, and a disabled account can't be added to a document.
- Ids are 16 random bytes from the operating system (22 base64url characters) and are checked
  before they reach the database or a path. Version files are named by the server
  (`<version>-<random hex>`); an upload goes to a hidden temporary file in the document's folder
  while it arrives, is flushed to disk and renamed, and only then recorded.
- A save is one SQL statement that adds the version only when the current version is `If-Match`
  and the caller holds the lock with that token (a lock of theirs that expired without anyone
  taking it still counts, and is renewed): two saves from the same version never both succeed,
  and the loser's file is removed. Taking the lock and restoring are single statements too.
  Restoring records a new version that shares the restored version's file.
- Missing or unreadable `If-Match` on a save is 400; an empty upload is 400. A viewer's lock
  renewal is 403. Answers with `code` `locked`, `no_lock` or `conflict` carry the document as it is
  now. Taking someone's editing role away (or removing them) releases their lock.
- Emails without an account tried when sharing count per account (20 in 15 minutes, then 429), so
  accounts can't be looked up in bulk.
- Only the two content routes take large bodies; every other route keeps the 16 KiB limit. Names
  in `Content-Disposition` are reduced to plain ASCII in `filename` and percent-encoded in
  `filename*`. Document names and contents are never logged (ids and account numbers are).
- Deleting a document deletes its versions, shares and files. Deleting an account deletes the
  documents it owns; every hour the server removes folders of documents that no longer exist (a
  day after they were last touched) and temporary files a day old.

### Grammar checks

The contract with the apps is [grammar-check.md](grammar-check.md); the routes (`src/grammar.rs`):

| Method and path | Answer |
|---|---|
| `GET /v1/grammar` | 200 `{available, languages: [{code, name}]}`; `available` is false when `TURAOFFICE_LANGUAGETOOL_URL` isn't set or LanguageTool doesn't answer |
| `POST /v1/grammar/check` `{text, language}` | 200 `{language, matches: [{offset, length, message, short_message?, replacements, rule: {id, category, issue_type}}]}`; 400 `too_long` (over 20,000 characters) or `bad_language`; 403 `no_app_access`; 429 `rate_limited`; 503 `unavailable` |

How the server keeps it:

- Authentication as for shared documents: the bearer token, or the website's cookie, and then a
  check needs `X-CSRF-Token` and a same-site request. The account must be allowed at least one
  app (403 `no_app_access` otherwise).
- The text goes to LanguageTool's `/v2/check` as a form (`text`, `language`) with a 10-second
  timeout and no proxy from the environment; the list of languages (`/v2/languages`, each long
  code such as `en-US` once) is kept for a minute after it answered. LanguageTool's UTF-16 offsets
  and lengths are turned into offsets in Unicode scalar values (Rust `char`s) of the text sent.
  Only the fields above are kept, with at most five replacements; `category` is LanguageTool's
  category id (`TYPOS`, `GRAMMAR`, …), `issue_type` its issue type (`misspelling`, `grammar`,
  `style`, …), and `short_message` is left out when empty. For `auto`, `language` is the one
  LanguageTool found.
- A check's body may be up to 256 KiB (room for 20,000 characters however JSON escapes them);
  past that, as past 20,000 characters, it is 400 `too_long`. The language must look like a code
  (`auto`, `en-US`, `ca-ES-valencia`); one LanguageTool refuses is 400 `bad_language` too.
- 120 checks a minute per account, counted in memory (a blank text is answered without
  LanguageTool but still counts); `GET /v1/grammar` isn't counted.
- LanguageTool not set up, unreachable, slow, or answering with an error: 503 `unavailable`; the
  log says why in a line that holds neither the text nor the matches. Nothing is stored.

## The website

The server's own pages, plain HTML and CSS without scripts (`src/site.rs`, `site/style.css`), and
the apps' browser versions (`src/web.rs`):

| Page | What it is |
|---|---|
| `/` | TuraOffice's landing page. The header has the apps and, signed out, **Sign in** and **Sign up**; signed in, Documents, the account's initials and name, Sign out, and Admin for administrators. Signed out it introduces the three apps (no links into them, no installers). Signed in it shows a card with an icon for each app: **Open in the browser** (`/app/<app id>/`) and the installers for an app the account may use; "Your account can't use …" for one it may not; and a link to the shared documents (`/documents`). |
| `/signin`, `/signup` | Sign in, and create an account (with the Invite code field when sign-up is by invite; closed sign-up says to ask an administrator). Creating an account signs it in. `/signin?next=PATH` returns to PATH, a path on this site only (anything else goes to `/`). |
| `/account` | Name, email, role and the apps the account may use; change the name and the password (other sessions end). |
| `/admin` | Administrators and superadmins: the accounts (role, apps, status, last sign-in) with the actions the role allows, and the invites (make one with uses, expiry, label and apps, its code shown once; revoke). |
| `/downloads/FILE` | An installer from the downloads folder, for signed-in accounts that may use its app. Signed out: to Sign in. |
| `/documents` | The signed-in account's shared documents: "My documents" and "Shared with me", with the app, owner, last change and by whom, who is editing now, and Open in the browser, Download, Versions and Share (owner). Signed out: to Sign in and back. |
| `/documents/<id>` | A document: details and its link, versions (download each; Restore for editors), people (the owner adds by email as viewer or editor, changes roles, removes), Rename (editors) and Delete (the owner, after a confirm page). |
| `/d/<id>` | The link people send: signed in with access, to `/app/<app id>/?doc=<id>`; signed out, to Sign in and back; without access, the same "not found" as an unknown id. |
| `/app/<app id>/…` | The app's browser version from `TURAOFFICE_WEB_DIR/<app id>/`, for signed-in accounts that may use the app. Signed out: to `/signin?next=/app/<app id>/`, which comes back to the app. Without access: 403 "No access". No build on the server: 404 "not published yet". `/app/<app id>` adds the slash. |

The browser versions are static sites with relative URLs, so they work under `/app/<app id>/`. The
server serves `index.html` for a folder, sends `.wasm` as `application/wasm` and `.js` as
`text/javascript`, `index.html` with `Cache-Control: no-cache`, and `.js`, `.wasm` and `.css`
whose names carry a content hash (`name-<hex>.js`, `name-<hex>_bg.wasm`) with a year's immutable
caching. Every path segment is checked (no `..`, no hidden files, no backslashes), and the file
found must still be inside the app's folder once links are followed, so nothing outside it can be
reached. `TURAOFFICE_WEB_DIR/<app id>` may be a link to the live version (`turaoffice-update` makes
it one, switching versions in one step).

A browser's session is the same kind of session as the apps', in the cookie `tura_session`
(`HttpOnly`, `SameSite=Lax`, `Secure` when the proxy says the request came over HTTPS with
`X-Forwarded-Proto: https`, which Caddy sends). Every form that changes something carries a token
derived from the session, and a post whose `Origin` or `Sec-Fetch-Site` names another site is
refused. Pages are sent with `Content-Security-Policy` (no scripts, forms only to this site),
`X-Frame-Options: DENY` and `Cache-Control: no-store`; everything people typed is escaped. The
browser versions' files get `X-Content-Type-Options: nosniff` and `X-Frame-Options: DENY` but no
`Content-Security-Policy` of the website's (they run their own scripts and WebAssembly).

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
- The desktop apps keep the token in the operating system's keychain (macOS Keychain, Windows
  Credential Manager, Secret Service), never in a file; TuraWord under the service "TuraWord
  account". Command results,
  MCP answers and logs never contain the token or a password.

## In TuraWord and headless

TuraPPT's side is described in `TuraPPT/docs/accounts.md`; TuraExcel signs in the same way as
TuraPPT (app id `turaexcel`):

- The desktop app shows a sign-in page instead of the workbook until the server says the account
  may use TuraExcel; files given at launch or dropped wait for it. Offline it keeps working for
  seven days after the server last said yes, and asks again every six hours while in use. When
  access ends, the open workbooks stay behind a page that offers Save all and quit, and editing is
  off. The sign-in is kept in the system keychain (entry "TuraExcel account").
- File › Account shows the account (name, email, role) with Sign out, which first asks about
  unsaved workbooks. New comments and notes are signed with the account's name
  (`account.author`).
- The browser version uses the website's sign-in (the page's `tura-user-*` metas); File › Account
  shows that account and the website's Sign out.
- The code: `TuraExcel/crates/account` (client, keychain, policy file), `crates/engine/src/account.rs`
  and `cmd/account.rs`, `crates/ui-egui/src/turaoffice.rs`.

In TuraWord:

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
  `turaword-cli run --cmd 'account.signIn={"email":"…","password":"…"}' --cmd 'account.status={}'`
  (the CLI keeps the session in the keychain, like the app). Prefer a script file read from
  standard input (`--script -`) to a password on the command line, where other users can see it.
- Requests time out after 10 seconds. Signed out, or with the server unreachable, TuraWord works as
  before; the account shows the reason.

## Tests

`cd accounts && cargo test` runs the API, the roles and app access, the website, the browser
versions under `/app/`, shared documents (with files on disk and in memory), grammar checks
(against a small fake LanguageTool the tests start) and the command line against memory. The integration tests drive the server
with TuraWord's own account client (`TuraWord/crates/account`, a path dev-dependency). With
`TURAOFFICE_TEST_DATABASE_URL` (or the old `TURAWORD_TEST_DATABASE_URL`) exported in your shell it
also runs against PostgreSQL, in schemas of its own (`turaoffice_test_<pid>` and siblings for the
invite, roles, shared-documents and command-line scenarios) that it drops afterwards, so your real
tables are untouched. The roles and app-access scenario and the shared-documents scenario (locks,
racing saves, versions, sharing) run there too. The invite scenario includes eight
registrations racing for one single-use code.
