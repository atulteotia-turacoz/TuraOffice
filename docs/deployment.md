# Deploying TuraOffice

TuraOffice is three apps with one sign-in: TuraWord (documents), TuraPPT (presentations) and
TuraExcel (spreadsheets). The apps are installed on people's computers or opened in
the browser, and documents stay on people's computers unless someone shares one (then it is kept
on the server, see [shared-documents.md](shared-documents.md)). The server does four things:

- it signs people in and keeps the accounts (roles, and which apps each account may use);
- it shows the website: the landing page with Sign in and Sign up and, once signed in, a card for
  each app;
- it offers each app's installers to signed-in accounts that may use that app;
- it serves each app's browser version at `/app/<app id>/` to the same accounts.

All four are **one program**, `turaoffice-server` (`accounts/server`), at
`https://turaoffice.turacoz.com/`, with **one PostgreSQL database**, `TuraWord`. TuraPPT and
TuraExcel need no server, database or port of their own.

## Where it runs

It goes on the machine that already hosts TuraWord, as one application that replaces the two that
were there:

| Before | Now |
|---|---|
| `turaword-account-server` at `accounts.…` (sign-in, landing page) | `turaoffice-server` at `turaoffice.turacoz.com` |
| The public download site `turaword.turacoz.com/downloads/` (`turaword-site-update`) | Installers on the landing page, after sign-in only; `turaoffice-update` publishes them |
| TuraWord's browser version at `turaword.turacoz.com/app/`, TuraPPT's on a site of its own | `turaoffice.turacoz.com/app/turaword/`, `/app/turappt/`, `/app/turaexcel/` (after sign-in) |

```
             ┌──────────── the server (CloudPanel's nginx, or Caddy) ───────────────────┐
             │                                                                          │
 internet ──▶│ HTTPS turaoffice.turacoz.com ──▶ turaoffice-server 127.0.0.1:8787 ──────│──▶ PostgreSQL
             │   /                 landing page: Sign in / Sign up, then 3 app cards    │    database TuraWord
             │   /signin /signup /account /admin   (one account for all three apps)    │    (all apps)
             │   /v1/…             the account API the desktop apps sign in with        │
             │   /downloads/FILE   installers   ◀── /var/lib/turaoffice/downloads/      │
             │   /app/<app id>/    browser apps ◀── /var/lib/turaoffice/web/<app id>/   │
             │   /documents /d/ID  shared documents ◀▶ /var/lib/turaoffice/documents/   │
             │                                                                          │
             │   turaoffice-update (hourly) ◀── releases turaword-v…, turappt-v…,       │
             │                                  turaexcel-v…                            │
             └──────────────────────────────────────────────────────────────────────────┘

 Desktop apps on people's computers ──HTTPS──▶ turaoffice.turacoz.com/v1/… (sign-in only)
```

Everything under `/downloads/` and `/app/` is refused to people who are not signed in (they are
sent to Sign in, and come back to the app afterwards) and to accounts that may not use that app.
Nothing in the downloads or web folders is listed or served any other way.

## 1. Before you start

1. **A machine.** Ubuntu 24.04 or Debian 12, 1 GB of memory or more (2 GB, or swap, to build on
   it), 10 GB of disk, SSH with `sudo`. The machine that hosts TuraWord today is fine.
2. **DNS.** An `A` record (and `AAAA` for IPv6) for `turaoffice.turacoz.com` pointing at the
   machine. Wait until `dig +short turaoffice.turacoz.com` shows its address.
3. **Firewall.** SSH, 80 and 443 open, nothing else. The server itself listens on `127.0.0.1` only.
4. **The repository on the machine:**

   ```sh
   sudo apt-get install -y git
   git clone https://github.com/atulteotia-turacoz/TuraOffice.git ~/TuraOffice
   ```

   (A private repository needs a deploy key or token for `git clone`, and `GITHUB_TOKEN` in
   `/etc/turaoffice/update.env` for the releases; see section 4.)

## 2. Install the server

`accounts/deploy/install.sh` does everything and is safe to run again. It installs PostgreSQL,
creates the `turaoffice` system user, the database `TuraWord` and a database role with a random
password (written only to `/etc/turaoffice/server.env`, `root:turaoffice`, mode 640, never
printed), builds or installs `/usr/local/bin/turaoffice-server`, installs and starts the
`turaoffice-server` service, the nightly backup and `turaoffice-update`, publishes the newest
releases, and finally asks on the terminal for the first superadmin's password.

`--build` compiles the server on the machine (it installs rustup; about 2 GB of memory). Use
`--binary PATH` instead with a Linux build made elsewhere (section 9).

### On the CloudPanel server (the real one)

CloudPanel's nginx already owns ports 80 and 443, so **don't install Caddy there**: `--cloudpanel`
installs no web server and writes the nginx block to paste into CloudPanel instead.

1. In CloudPanel: **Add Site › Create a Reverse Proxy**, domain `turaoffice.turacoz.com`,
   reverse proxy URL `http://127.0.0.1:8787`. Issue its Let's Encrypt certificate (SSL/TLS ›
   Actions › New Let's Encrypt Certificate).
2. On the server:

   ```sh
   cd ~/TuraOffice && git pull
   sudo accounts/deploy/install.sh --cloudpanel --domain turaoffice.turacoz.com \
     --admin-email you@turacoz.com --build
   ```

3. The script prints the block (also in `/etc/turaoffice/nginx-cloudpanel.conf`). In **Sites ›
   turaoffice.turacoz.com › Vhost**, replace the site's `location / { … }` block with it, and
   remove any `location ~* ^.+\.(css|js|…)` static-file block: every path of this site,
   `/style.css`, `/downloads/…` and `/app/…` included, must go to the server, not to the site's
   `htdocs` folder. Save; CloudPanel reloads nginx.

   The block forwards `Host`, `X-Forwarded-Host` and `X-Forwarded-Proto` (the server needs them:
   the session cookie is marked `Secure` behind HTTPS, and forms posted from another site are
   refused), streams large installers instead of buffering them, and compresses JavaScript and
   WebAssembly. Its last four blocks send the Claude connector's paths to the server unbuffered:
   `/mcp`, `/oauth/…`, `/.well-known/oauth-protected-resource…` and
   `/.well-known/oauth-authorization-server`. CloudPanel's own `location ~ /.well-known` block
   (Let's Encrypt) may stay; the `=` and `^~` blocks win over it for these paths.

PostgreSQL is installed from the distribution beside CloudPanel's MySQL; the two don't interact.

### On a machine without a control panel (Caddy)

```sh
cd ~/TuraOffice/accounts/deploy
sudo ./install.sh --domain turaoffice.turacoz.com --admin-email you@turacoz.com --build
```

This also installs Caddy and the site `/etc/caddy/turaoffice.caddy`; Caddy gets and renews the
certificate by itself. The site passes the Claude connector's paths (`/mcp`, `/oauth/*`,
`/.well-known/oauth-*`) to the server without compression and flushes them at once.

### A machine that runs the old TuraWord kit

If `/etc/turaword/account-server.env` exists (the old `turaword-account-server`), `install.sh`
takes it over: it copies the settings to `/etc/turaoffice/server.env` with the new names (the
same database URL, so the same database and accounts), stops and disables
`turaword-account-server`, `turaword-backup.timer` and `turaword-site-update.timer`, and starts
`turaoffice-server` in their place. Old files are left where they are; remove them when you are
happy. The database is not renamed or copied, and nothing in it changes except the new schema
migrations (TuraExcel is allowed as an app, and TuraExcel workbooks as shared documents).

If the database `TuraWord` already exists but no settings file does (for example you made it by
hand), the script stops and asks you to write `/etc/turaoffice/server.env` yourself:

```sh
sudo install -d -o root -g turaoffice -m 750 /etc/turaoffice
sudo install -o root -g turaoffice -m 640 /dev/null /etc/turaoffice/server.env
sudoedit /etc/turaoffice/server.env      # TURAOFFICE_DATABASE_URL=postgres://ROLE:PASSWORD@127.0.0.1:5432/TuraWord
```

then run `install.sh` again; it keeps that file. Characters such as `@`, `:`, `/` and `%` in the
password must be percent-encoded in the URL.

### Retiring turaword.turacoz.com

`turaword.turacoz.com/downloads` is not used any more: installers are offered only after sign-in on
`turaoffice.turacoz.com`. Once TuraOffice works:

1. `install.sh` has already stopped `turaword-site-update.timer`. If it's still listed in
   `systemctl list-timers`, run `sudo systemctl disable --now turaword-site-update.timer`.
2. In CloudPanel, replace the old site with a redirect: in its Vhost, inside `server { … }` for
   443, `return 301 https://turaoffice.turacoz.com/;`. Or delete the site.
3. Remove `/etc/turaword/site.env`, `/usr/local/sbin/turaword-site-update` and
   `/etc/systemd/system/turaword-site-update.*` when you no longer need them.

People with an old installed TuraWord keep working once it points at the new address (section 6).

### Settings (`/etc/turaoffice/server.env`)

| Setting | Meaning |
|---|---|
| `TURAOFFICE_DATABASE_URL` | Required. The PostgreSQL URL; never printed or logged |
| `TURAOFFICE_LISTEN` | Default `127.0.0.1:8787` |
| `TURAOFFICE_SIGNUP` | `invite` (default), `open` or `closed` |
| `TURAOFFICE_DEFAULT_APPS` | The apps an account made without an invite may use (default all three) |
| `TURAOFFICE_DOWNLOADS_DIR` | The installers folder, `/var/lib/turaoffice/downloads` |
| `TURAOFFICE_WEB_DIR` | The browser versions, `/var/lib/turaoffice/web/<app id>/` |
| `TURAOFFICE_DOCUMENTS_DIR` | The shared documents' versions, `/var/lib/turaoffice/documents` (owner `turaoffice`, mode 700; the service may write only there) |
| `TURAOFFICE_MAX_DOCUMENT_MB` | The largest shared document accepted, default `200` (CloudPanel's nginx block allows 210 MB on `/v1/documents`) |
| `TURAOFFICE_TEMPLATES_DIR` | The organisation's templates ([templates.md](templates.md)), by default `templates` inside `TURAOFFICE_DOCUMENTS_DIR` (the service may write there and the backup archives it) |
| `TURAOFFICE_MAX_TEMPLATE_MB` | The largest template accepted, default `100` (CloudPanel's nginx blocks allow 110 MB on `/v1/templates` and `/admin/templates`) |
| `TURAOFFICE_LANGUAGETOOL_URL` | Grammar checks: the LanguageTool server, `http://127.0.0.1:8010` (`install.sh --languagetool` adds it). Not set: grammar checking is off |
| `TURAOFFICE_ASSIST` | The AI writing assistant ([ai-assistant.md](ai-assistant.md)), the server's hard limit: `own-keys` (default: as **Admin › AI assistant** or `turaoffice-admin assist` allows), `all` (also the organisation's keys below for people without their own) or `off` (off for everyone, whatever the Admin page says) |
| `TURAOFFICE_SECRET_KEY` | Encrypts the API keys people save on the website (at least 32 characters). `install.sh` makes one (`openssl rand -base64 48`) when it is missing and never prints it. Not set: nobody can save a key. Keep it with the backups: if it changes, the saved keys can't be read and people must save them again |
| `TURAOFFICE_ANTHROPIC_API_KEY` | Optional. The organisation's Anthropic key, used only with `TURAOFFICE_ASSIST=all` |
| `TURAOFFICE_OPENAI_API_KEY` | Optional. The organisation's OpenAI key, used only with `TURAOFFICE_ASSIST=all` |
| `TURAOFFICE_CLAUDE_MODEL` | Default `claude-opus-5-6` |
| `TURAOFFICE_CLAUDE_EFFORT` | Claude's effort: `low`, `medium` (default), `high`, `xhigh` or `max` |
| `TURAOFFICE_OPENAI_MODEL` | Default `gpt-6.3-astra` |
| `TURAOFFICE_CANVA_CLIENT_ID` / `TURAOFFICE_CANVA_CLIENT_SECRET` | Canva ([canva.md](canva.md)): optional override. The recommended way is for a superadmin to enter the integration's credentials on **Admin › Canva** (sealed with `TURAOFFICE_SECRET_KEY`, never shown again). When these two are set (both or neither) they win over the saved ones. Never in the apps. Canva also needs `TURAOFFICE_SECRET_KEY` and `TURAOFFICE_PUBLIC_URL`, and is off until **Admin › Canva** turns it on |
| `TURAOFFICE_CANVA_MAX_UPLOAD_MB` | The largest file sent to Canva, default `100` (CloudPanel's nginx block allows 110 MB on `/v1/canva/`) |
| `TURAOFFICE_PUBLIC_URL` | The site's public address, `https://turaoffice.turacoz.com` (no path). The Claude connector's OAuth issuer and MCP address ([claude-connector.md](claude-connector.md)); `install.sh` adds it from `--domain`. Not set: each request's `X-Forwarded-Host`/`X-Forwarded-Proto` decide |

The old `TURAWORD_*` names are still read when the new one is missing. After a change:
`sudo systemctl restart turaoffice-server`. All settings: [account-server.md](account-server.md).

### Grammar checks with LanguageTool (optional)

TuraWord and TuraPPT check grammar and style through a LanguageTool server on this machine
([grammar-check.md](grammar-check.md)); texts go from the apps to `turaoffice-server` and from
there to LanguageTool on `127.0.0.1`, never elsewhere, and are neither logged nor stored. Add
`--languagetool` to the `install.sh` command (on a first install or any time later):

```sh
sudo accounts/deploy/install.sh --cloudpanel --domain turaoffice.turacoz.com \
  --admin-email you@turacoz.com --languagetool
```

It installs Java (`default-jre-headless`), downloads the official LanguageTool server release
(`LANGUAGETOOL_ZIP_URL`, by default `https://languagetool.org/download/LanguageTool-stable.zip`)
into `/opt/languagetool`, installs and starts `languagetool.service` (user `languagetool`,
sandboxed, listening only on `127.0.0.1:8010`, Java heap up to 1 GB: about 1 GB of memory and
300 MB of disk, at most 9 seconds a check from `languagetool.properties`), and adds `TURAOFFICE_LANGUAGETOOL_URL=http://127.0.0.1:8010` to
`/etc/turaoffice/server.env`. Running it again with `--languagetool` updates LanguageTool to the
newest release. LanguageTool is LGPL-licensed and runs unchanged as a separate program. Nothing
needs to change in nginx or Caddy: the apps reach it through `/v1/grammar` on the TuraOffice
server.

Check it: `systemctl status languagetool`, and
`curl -s http://127.0.0.1:8010/v2/languages | head -c 200`. To turn grammar checks off, remove the
setting and `sudo systemctl restart turaoffice-server` (and `sudo systemctl disable --now
languagetool`).

## 3. Build the installers and browser versions

Each app is built from its own folder. The version is `[workspace.package] version` in that app's
`Cargo.toml`. On macOS, build with `DEVELOPER_DIR=/Library/Developer/CommandLineTools`.

| What | Build on | TuraWord (`cd TuraWord`) | TuraPPT (`cd TuraPPT`) | TuraExcel (`cd TuraExcel`) |
|---|---|---|---|---|
| macOS DMG | a Mac | `packaging/macos/package.sh --arch universal` | `packaging/macos/package.sh --arch universal` | `packaging/macos/package.sh --arch universal` |
| Windows MSI and portable zip | Windows | `packaging\windows\package.ps1` | `packaging\windows\package.ps1` | `packaging\windows\package.ps1` |
| Linux `.deb`, `.rpm`, `.AppImage`, `.tar.gz` | Linux | `packaging/linux/package.sh` | `packaging/linux/package.sh` | `packaging/linux/package.sh` |
| Browser version | Mac or Linux with `trunk` and the `wasm32-unknown-unknown` target | `packaging/web/package.sh` → `turaword-web-<version>.zip` | `packaging/web/package.sh` → `turappt-web-<version>.zip` | `packaging/web/package.sh` → `turaexcel-web-<version>.zip` |

The files land in each app's `dist/`, named `turaword-<version>-…`, `turappt-<version>-…` and
`turaexcel-<version>-…`. (The exact script options can differ per app; the release workflows in
`.github/workflows/` are the reference.)

Write the checksums beside the files, one `SHA256SUMS.txt` per app and version:

```sh
cd TuraPPT/dist && shasum -a 256 turappt-0.20.0-* turappt-web-0.20.0.zip > SHA256SUMS.txt
```

**Signing.** Without signing certificates the macOS build is signed ad hoc and Windows installers
are unsigned: macOS says the app "can't be checked" (people right-click › Open the first time) and
Windows shows SmartScreen. Each app's `packaging/macos/package.sh` lists the `MACOS_SIGN_IDENTITY`,
`APPLE_ID`, `APPLE_PASSWORD` and `APPLE_TEAM_ID` it needs; see `TuraWord/docs/releasing.md`.

## 4. Publish

`turaoffice-update` (installed by `install.sh`, run every hour by `turaoffice-update.timer`) puts a
release on the server: every file is checked against the release's `SHA256SUMS.txt` first (a
mismatch stops the update and nothing changes); the installers go to the downloads folder,
replacing that app's previous version's files (other apps' files are left alone); the browser zip
is unpacked beside the live version and switched in with one rename, so nobody gets half of an
update. The last two browser versions of each app are kept (`KEEP_WEB`). Nothing restarts.

### From GitHub releases (the normal way)

One repository, `atulteotia-turacoz/TuraOffice`, holds every app, so **each app has its own tags**:

| App | Tag | Release assets |
|---|---|---|
| TuraWord | `turaword-v<version>`, e.g. `turaword-v0.21.0` | `turaword-…` installers, `turaword-cli-…zip`, `turaword-web-<version>.zip` (older releases: `wordcraft-web-<version>.zip`), `SHA256SUMS.txt` |
| TuraPPT | `turappt-v<version>`, e.g. `turappt-v0.20.0` | `turappt-…` installers, `turappt-web-<version>.zip`, `SHA256SUMS.txt` |
| TuraExcel | `turaexcel-v<version>`, e.g. `turaexcel-v0.22.0` | `turaexcel-…` installers, `turaexcel-cli-…zip`, `turaexcel-web-<version>.zip`, `SHA256SUMS.txt` |

Never use a bare `v<version>` tag. Mark app releases as not "latest" (`--latest=false`): the
update script looks up each app's newest release by its tag prefix, not GitHub's "latest".

- **TuraWord:** pushing `turaword-v<version>` runs `.github/workflows/release.yml`, which builds
  the macOS and Windows installers and publishes the release with `SHA256SUMS.txt`. It does not
  build the browser zip yet: build it on a Mac (section 3) and add it to the release with its line
  in `SHA256SUMS.txt` (`gh release upload turaword-v0.21.0 dist/turaword-web-0.21.0.zip
  SHA256SUMS.txt --clobber`), or publish it with `--from`.
- **TuraPPT:** pushing `turappt-v<version>` runs `.github/workflows/turappt-release.yml` (macOS
  DMG, Windows MSI and portable zip, the CLI zip, the browser zip, `SHA256SUMS.txt`).
- **TuraExcel:** pushing `turaexcel-v<version>` runs `.github/workflows/turaexcel-release.yml`, the
  same set of files as TuraPPT's. The first TuraExcel release makes the TuraExcel card list
  installers and open the browser version (`sudo turaoffice-update --app turaexcel` publishes it at
  once).
- Built by hand instead (section 3):

  ```sh
  gh release create turappt-v0.20.0 TuraPPT/dist/turappt-0.20.0-* TuraPPT/dist/turappt-web-0.20.0.zip \
    TuraPPT/dist/SHA256SUMS.txt --title "TuraPPT 0.20.0" --latest=false
  ```

Within the hour the server publishes it, or right away with `sudo turaoffice-update`.

### Files copied by hand (`--from`)

For builds that are not on GitHub:

```sh
scp TuraPPT/dist/turappt-0.20.0-* TuraPPT/dist/turappt-web-0.20.0.zip TuraPPT/dist/SHA256SUMS.txt server:~/turappt-release/
ssh server 'sudo turaoffice-update --from ~/turappt-release --app turappt'
```

With a `SHA256SUMS.txt` in the folder every file is checked against it; without one, one is
written from the files as copied. `--app` may be left out when the folder holds one app's files.

### Commands

```sh
sudo turaoffice-update                                 # every app's newest release
sudo turaoffice-update --app turappt                   # one app (turaword, turappt, turaexcel)
sudo turaoffice-update --tag turaword-v0.20.0          # a given release, e.g. to go back
sudo turaoffice-update --from DIR --app turaword       # files copied by hand
sudo turaoffice-update --force --app turappt           # publish again although it's live
systemctl list-timers turaoffice-update.timer
journalctl -u turaoffice-update                        # what the hourly run did
```

Settings, `/etc/turaoffice/update.env` (root only): `REPO`, `DOWNLOADS_DIR`, `WEB_DIR`,
`KEEP_WEB`, and `GITHUB_TOKEN` (needed for a private repository or when GitHub's rate limit is
hit: a fine-grained token with read-only access to contents).

What ends up on the server:

| Path on the server | Served at | Contents |
|---|---|---|
| `/var/lib/turaoffice/downloads/` | `/downloads/FILE`, listed on the app's card | The newest installers of each app (flat, no sub-folders) |
| `/var/lib/turaoffice/web/turappt` → `.versions/turappt-0.20.0/` | `/app/turappt/` | The browser version (a link to the live version); likewise `web/turaword` and `web/turaexcel` |
| `/var/lib/turaoffice/web/.versions/` | nothing | The live and the previous browser version of each app |

## 5. Give people access

Sign in at `https://turaoffice.turacoz.com/` with the superadmin and open **Admin**: make invites
(choose their apps), set each account's apps, roles and passwords. Or on the server:

```sh
sudo turaoffice-admin invite create --uses 1 --expires 7d --label "Ada" --apps turaword,turappt,turaexcel
sudo turaoffice-admin user apps --email someone@turacoz.com --apps turaword,turappt,turaexcel
sudo turaoffice-admin user list
```

The AI assistant ([ai-assistant.md](ai-assistant.md)) is on for everyone by default, with ChatGPT
sign-in in the desktop apps as the only way to connect, and each person must agree to its notice
first. Change it under **Admin › AI assistant** (superadmins) or on the server:

```sh
sudo turaoffice-admin assist                                    # show the switch
sudo turaoffice-admin assist --enabled no                       # off for everyone
sudo turaoffice-admin assist --enabled yes --modes chatgpt_signin,api_key   # also own API keys
sudo turaoffice-admin user assist --email someone@turacoz.com --enabled no  # off for one account
```

Sharing ([shared-documents.md](shared-documents.md)): a document's link works for everyone in
the organisation by default; links that work **without signing in** ("Anyone with the link", view
and download only) are off until a superadmin allows them under **Admin › Sharing and online
resources** or on the server. The same place decides whether the apps may offer pictures, icons and
diagrams from the internet (on by default):

```sh
sudo turaoffice-admin settings                                   # show them
sudo turaoffice-admin settings --anyone-links yes                # allow links for anyone
sudo turaoffice-admin settings --online-resources no             # no online resources in the apps
```

An account sees a card for every app: **Open in the browser** and the installers for apps it may
use, and "Your account can't use … Ask an administrator" for the others. An app with nothing
published yet says "No installer is on this server yet", and its `/app/<app id>/` page says the
browser version is not published yet. New accounts get all three apps unless the invite says otherwise
(`TURAOFFICE_DEFAULT_APPS`).

## 6. Point the apps at the server

All three desktop apps require sign-in: they open on a sign-in screen, work only for an account that
may use them, and keep working offline for 7 days after the last successful check. Their built-in
server is `https://turaoffice.turacoz.com`, so with the server at that address nothing needs
setting. Only point them elsewhere (for example at a test server) with one of these:

| | TuraWord | TuraPPT | TuraExcel |
|---|---|---|---|
| For everyone, locked (recommended) | — (no policy file yet) | Policy file `{ "settings": { "accountServer": "https://turaoffice.turacoz.com" } }` at `/Library/Application Support/TuraPPT/policy.json` (macOS), `C:\ProgramData\TuraPPT\policy.json` (Windows), `/etc/turappt/policy.json` (Linux); see `TuraPPT/docs/admin-policy.md` | Policy file with the same `accountServer` key at `/Library/Application Support/TuraExcel/policy.json` (macOS), `C:\ProgramData\TuraExcel\policy.json` (Windows), `/etc/turaexcel/policy.json` (Linux) |
| Per computer (environment variable) | `TURA_ACCOUNT_SERVER` (shared) or `TURAWORD_ACCOUNT_SERVER` | `TURA_ACCOUNT_SERVER` (shared) or `TURAPPT_ACCOUNT_SERVER` | `TURA_ACCOUNT_SERVER` (shared) or `TURAEXCEL_ACCOUNT_SERVER` |
| Per person | File › Options › General › Account server | Preferences › Account › Account server | File › Account › Account server (shown while signed out), or `turaexcel-cli` command `account.server {"url": …}` |

The apps accept `https://` for any address and `http://` only for this computer. The browser
versions under `/app/` are already on the server and need nothing.

## 7. Check it

```sh
curl -s https://turaoffice.turacoz.com/healthz                       # {"ok":true}
curl -sI https://turaoffice.turacoz.com/app/turappt/ | head -3         # 303 to /signin?next=/app/turappt/
curl -sI https://turaoffice.turacoz.com/downloads/x.dmg | head -3      # 303 to /signin
sudo systemctl status turaoffice-server turaoffice-update.timer turaoffice-backup.timer
ls -l /var/lib/turaoffice/downloads /var/lib/turaoffice/web
```

Then in a browser:

1. `https://turaoffice.turacoz.com/` signed out: TuraOffice, Sign in and Sign up, the three apps,
   no download links.
2. Sign in: three cards with icons. Each opens its browser version and lists its installers (once
   that app's release is published).
3. With an account without TuraPPT: its card says so, and `/app/turappt/` answers "No access".
4. Install TuraPPT on a computer with the policy file and sign in from its title bar.

## 8. Everyday care

| What | How |
|---|---|
| System security updates | `sudo apt-get update && sudo apt-get upgrade` (consider `unattended-upgrades`) |
| A new app version | Publish its release (section 4); the server picks it up within the hour |
| A new server version | `cd ~/TuraOffice && git pull`, then `sudo accounts/deploy/install.sh … --build` with the same options (settings and database are kept; new migrations run at start; paste the newly printed nginx block when it changed) |
| Backups | Keep a copy of `/etc/turaoffice/server.env` too (its `TURAOFFICE_SECRET_KEY` opens the saved AI keys). Nightly `pg_dump` of the database to `/var/backups/turaoffice/turaoffice-YYYYMMDD-HHMMSS.dump` and, right after it, a tar of the shared documents' files to `turaoffice-documents-YYYYMMDD-HHMMSS.tar`, both kept 14 days; `sudo turaoffice-backup` runs one now. Copy them off the machine. Installers and browser versions can always be published again |
| Restore | `sudo systemctl stop turaoffice-server`, then `sudo runuser -u postgres -- pg_restore --clean --if-exists --no-owner --role=ROLE -d TuraWord /var/backups/turaoffice/turaoffice-….dump` (ROLE and the database: those in the database URL, `turaoffice` and `TuraWord` on a new install); for the shared documents, the archive of the same night: `sudo rm -rf /var/lib/turaoffice/documents && sudo tar -xf /var/backups/turaoffice/turaoffice-documents-….tar -C /var/lib/turaoffice && sudo chown -R turaoffice:turaoffice /var/lib/turaoffice/documents`; then start it again |
| Logs | `journalctl -u turaoffice-server`, `journalctl -u turaoffice-update`, nginx's logs in CloudPanel or `/var/log/caddy/turaoffice-access.log` |
| Sign-up mode | `TURAOFFICE_SIGNUP` in `/etc/turaoffice/server.env`, then restart the service |

### Upgrading the live server for the Claude connector (migration 9)

The server with the Claude connector ([claude-connector.md](claude-connector.md)) adds migration 9:
two modes in `assist_settings`, `claude_connector` (Claude in the browser) and `claude_desktop`
(the desktop apps' bridge to the Claude Desktop app), both **on**, and the tables
`oauth_clients`, `oauth_codes`, `oauth_grants` and `oauth_tokens`. It also raises the AI notice to
version 2 (a paragraph about Claude), so **everyone is asked to agree again** before the
assistant works for them. On the CloudPanel server:

1. `cd ~/TuraOffice && git pull`, then run `install.sh` with the same options as before (it adds
   `TURAOFFICE_PUBLIC_URL=https://turaoffice.turacoz.com` to `/etc/turaoffice/server.env` when
   missing, and the restart runs migration 9).
2. Replace the site's Vhost block in CloudPanel with the newly printed
   `/etc/turaoffice/nginx-cloudpanel.conf` (it adds the `/mcp`, `/oauth/` and `/.well-known/oauth-…`
   blocks). Without them `/.well-known/…` goes to `htdocs` and Claude can't find the sign-in.
3. Purge Cloudflare's cache, and make sure Cloudflare doesn't challenge or cache `/mcp`,
   `/oauth/*` or `/.well-known/oauth-*` (Claude's servers call them without a browser).
4. Check from any machine:

   ```sh
   curl -s https://turaoffice.turacoz.com/.well-known/oauth-protected-resource/mcp
   curl -s https://turaoffice.turacoz.com/.well-known/oauth-authorization-server
   curl -si -X POST https://turaoffice.turacoz.com/mcp | grep -i www-authenticate
   ```

   The first says `"resource":"https://turaoffice.turacoz.com/mcp"`, the second names
   `/oauth/authorize`, and the third shows `Bearer resource_metadata="…"`. Then add the connector in
   Claude as [claude-connector.md](claude-connector.md) says. To keep Claude out until you are
   ready: `sudo turaoffice-admin assist --modes chatgpt_signin` (and `claude_desktop` if wanted).

### Upgrading the live server for Canva (migrations 12 and 13)

Canva ([canva.md](canva.md)) adds migration 13 (the credentials a superadmin enters on the Admin
page, in `canva_settings`) and migration 12 (`canva_settings`, off; `canva_tokens`;
`users.canva_disabled` and `users.canva_consent_*`), the API under `/v1/canva/` and Canva's sign-in
return at `/oauth/canva/callback`. Register the integration on canva.dev first (canva.md, "What
Turacoz must do on canva.dev": the redirect URL `https://turaoffice.turacoz.com/oauth/canva/callback`
and the scopes `design:meta:read`, `design:content:read`, `design:content:write`). On the CloudPanel
server:

1. `cd ~/TuraOffice && git pull`, then run `install.sh` with the same options as before.
2. Check that `/etc/turaoffice/server.env` has `TURAOFFICE_SECRET_KEY` and
   `TURAOFFICE_PUBLIC_URL=https://turaoffice.turacoz.com`, then
   `sudo systemctl restart turaoffice-server` (migrations 12 and 13 run).
3. Replace the site's Vhost block in CloudPanel with the newly printed
   `/etc/turaoffice/nginx-cloudpanel.conf`: it adds the `/v1/canva/` block (110 MB uploads,
   300 s, unbuffered). `/oauth/canva/callback` is already covered by the `/oauth/` block. Caddy
   needs no change.
4. Cloudflare: don't cache `/v1/canva/*` or `/oauth/canva/*`, and don't put a challenge on
   `/oauth/canva/callback` (the browser arrives there straight from Canva). Cloudflare's own upload
   limit (100 MB on the Free and Pro plans) also caps `/v1/canva/imports`; keep
   `TURAOFFICE_CANVA_MAX_UPLOAD_MB` at or under it.
5. As a superadmin on the website, **Admin › Canva**: enter the **Client ID** and **Client secret**
   from canva.dev and click **Save** (the secret is stored encrypted and never shown again), then
   **Canva for everyone › On**. On the command line instead:
   `sudo turaoffice-admin canva credentials --client-id <Client ID>` (asks for the secret; never pass
   it as an argument) and `sudo turaoffice-admin canva --enabled yes`.
   `TURAOFFICE_CANVA_CLIENT_ID` / `TURAOFFICE_CANVA_CLIENT_SECRET` in `server.env` still work as an
   override and win over the saved credentials (the Admin page says "set in the server's
   environment").
6. Check: `curl -s https://turaoffice.turacoz.com/v1/canva -H "Authorization: Bearer <token>"` says
   `"available":true`; in TuraPPT, **Insert › Canva › Connect to Canva** opens Canva's sign-in and
   comes back connected.

### Upgrading the live server for the template library (migration 11)

The template library ([templates.md](templates.md)) adds migration 11 (`templates`,
`template_people`, `template_settings` and `users.template_manager`) and two proxy paths that take
large uploads, `/v1/templates` (the apps) and `/admin/templates` (the website's Templates page).
Templates are kept in `/var/lib/turaoffice/documents/templates` unless `TURAOFFICE_TEMPLATES_DIR`
says otherwise, so the service file and the backups need no change. On the CloudPanel server:

1. `cd ~/TuraOffice && git pull`, then run `install.sh` with the same options as before (the
   restart runs migration 11).
2. Replace the site's nginx block in CloudPanel (**Sites › turaoffice.turacoz.com › Vhost**) with
   the newly printed `/etc/turaoffice/nginx-cloudpanel.conf`: it adds the `/v1/templates` and
   `/admin/templates` blocks (110 MB). Without them templates over 1 MB are refused by nginx.
3. Make the people who look after client templates template managers (**Admin › Accounts › Make
   template manager**, or `sudo turaoffice-admin template manager grant --email …`), then add the
   templates on **Admin › Templates** or with `sudo turaoffice-admin template add …`.
4. Check: open **Admin › Templates**, add a small template with a thumbnail, and see it listed by a
   colleague's account (`GET /v1/templates` or the app's File › New).

### Upgrading the live server for sharing by link (migration 10)

The server with sharing by link adds migration 10: `documents.link_scope`, `link_role` and
`link_expires_at`, `document_shares.via_link`, and the one-row table `org_settings`. Documents that
already exist keep working as before (only the people they are shared with by name can open
them); documents shared from now on open for everyone in the organisation who has the link, as
editors, unless the owner changes it. No new proxy paths are needed: `/d/<id>`, `/d/<id>/download`,
`/documents/<id>/link`, `/documents/<id>/stop`, `/admin/settings` and `/v1/org` go through the
`location /` block, and `/v1/documents/<id>/link`, `/join` and `DELETE /v1/documents/<id>/shares`
through the `location /v1/documents` block. On the CloudPanel server:

1. `cd ~/TuraOffice && git pull`, then run `install.sh` with the same options as before (the
   restart runs migration 10).
2. Check that `/etc/turaoffice/server.env` has `TURAOFFICE_PUBLIC_URL=https://turaoffice.turacoz.com`.
   Links people copy start with it; without it they start with whatever address the request came
   to, which is wrong when an app talks to the server by an internal address.
3. Purge Cloudflare's cache. Make sure no Cloudflare rule caches or challenges `/d/*` (the link
   must reach the server, which sends people to sign in and then to the document).
4. Check: sign in, share a document from an app (File › Share), copy the link and open it in
   another browser signed in as a colleague: it opens in the browser version of the app.

### Upgrading the live server to the December 2026 releases

TuraWord 0.21.0, TuraPPT 0.21.0 and TuraExcel 0.22.0 need a newer server: shared documents
(migration 5), TuraExcel workbooks as shared documents (migration 6), grammar checks, and the
TuraExcel card. The same server also brings the AI writing assistant ([ai-assistant.md](ai-assistant.md))
for the app versions that use it: migration 7 (the `assist_keys` table for API keys) and
migration 8 (each person's consent to the AI notice in `users`, and the switch for everyone in
`assist_settings`: on, ChatGPT sign-in allowed, own API keys not allowed). On the CloudPanel
server, in this order:

1. Get the new code and rebuild the server; `--languagetool` also installs the grammar server
   (leave it out to skip grammar checks). Use the same other options as the first install.

   ```sh
   cd ~/TuraOffice && git pull
   sudo accounts/deploy/install.sh --cloudpanel --domain turaoffice.turacoz.com \
     --admin-email you@turacoz.com --languagetool --build
   ```

   This creates `/var/lib/turaoffice/documents` (the shared documents' files, mode 700),
   restarts `turaoffice-server` (migrations 5 to 8 run at start) and adds the new settings to
   `/etc/turaoffice/server.env`, among them `TURAOFFICE_ASSIST=own-keys` and a newly generated
   `TURAOFFICE_SECRET_KEY` (only when the file has none; it is never printed). Copy
   `/etc/turaoffice/server.env` somewhere safe with the backups: the secret key in it is needed to
   read the API keys people save. Nobody's text goes to an AI provider until they agree to the
   notice on their account page or in the app. To allow people's own API keys as well as ChatGPT
   sign-in, use **Admin › AI assistant** or
   `sudo turaoffice-admin assist --modes chatgpt_signin,api_key`. To offer the organisation's own key to everyone, add
   `TURAOFFICE_ASSIST=all` and `TURAOFFICE_ANTHROPIC_API_KEY=…` (and/or
   `TURAOFFICE_OPENAI_API_KEY=…`) to that file and `sudo systemctl restart turaoffice-server`. Check it: `systemctl status turaoffice-server languagetool`.
2. Replace the site's nginx block in CloudPanel (**Sites › turaoffice.turacoz.com › Vhost**)
   with the newly printed `/etc/turaoffice/nginx-cloudpanel.conf`. It adds a `/v1/documents`
   block that accepts uploads up to 210 MB; without it shared documents over 1 MB are refused.
3. Publish the browser versions and installers of all three apps:

   ```sh
   sudo turaoffice-update --app turaword
   sudo turaoffice-update --app turappt
   sudo turaoffice-update --app turaexcel
   ```

4. Accounts created before migration 4 keep only the apps they had, so give them TuraExcel
   (repeat per account, or use **Admin** on the website):

   ```sh
   sudo turaoffice-admin user list
   sudo turaoffice-admin user apps --email someone@turacoz.com --apps turaword,turappt,turaexcel
   ```

5. Purge Cloudflare's cache for `turaoffice.turacoz.com`.
6. Check: sign in, the three cards list installers, `/app/turaexcel/` opens, File › Share
   uploads a document, and a grammar mistake gets underlined in TuraWord. For the AI assistant:
   **Your account › AI assistant** shows the notice with **I agree**, **Admin › AI assistant**
   shows "On for everyone; allowed: ChatGPT sign-in in the desktop apps", `sudo turaoffice-admin
   assist` says the same, and `journalctl -u turaoffice-server | grep "AI assistant"` shows the
   server's mode at start. The existing nginx block already allows what `/v1/assist` and
   `/v1/assist/prepare` need (bodies under 1 MB, 300 s to answer).

`install.sh --languagetool` had not yet been run on a Linux server when this was written; if it
fails, the rest still works without grammar checks.

## 9. Building a Linux binary elsewhere

- On another Linux machine of the same architecture: `cd accounts && cargo build --release --locked
  -p turaoffice-server`; copy `accounts/target/release/turaoffice-server` and use `--binary`.
- From a Mac with [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild):
  `rustup target add x86_64-unknown-linux-gnu`, then in `accounts/`
  `cargo zigbuild --release -p turaoffice-server --target x86_64-unknown-linux-gnu.2.36`
  (glibc 2.36 runs on Debian 12 and Ubuntu 24.04; `aarch64-unknown-linux-gnu` for ARM).

## 10. Optional: TuraWord's co-authoring server

Several people editing one TuraWord document at once needs `turaword-coauthor-server` (see
`TuraWord/docs/coauthoring-server.md`). It is separate from `turaoffice-server`: run it on
`127.0.0.1:8788` and give it a name of its own, e.g. `coauthor.turacoz.com` (a CloudPanel reverse
proxy site to `http://127.0.0.1:8788`; nginx needs `proxy_set_header Upgrade $http_upgrade;` and
`proxy_set_header Connection "upgrade";` for its WebSockets). People connect with File › Share ›
Co-author on a Server… using `wss://coauthor.turacoz.com/v1/docs`.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| Certificate error or no answer | DNS doesn't point here yet, or 80/443 are closed. CloudPanel: re-issue the certificate. Caddy: `journalctl -u caddy -n 50` |
| 502 from nginx | The service isn't running: `sudo systemctl status turaoffice-server`, `journalctl -u turaoffice-server -n 50` |
| The page has no styling, or `/app/…` files are 404 in CloudPanel | A static-file `location` block in the vhost serves them from `htdocs`. Remove it (section 2) |
| Signing in on the website loops back to Sign in | The proxy doesn't send `X-Forwarded-Proto: https` (the cookie is `Secure`) or rewrites `Host`; use the block from `install.sh` |
| "That form has expired" on every form | `Host` / `X-Forwarded-Host` doesn't match the address in the browser |
| A shared link says "There is no such document, or it isn't shared with you" | The document's link works only for the people it is shared with by name (documents shared before migration 10 do). The owner chooses "Everyone in my organisation with the link" in File › Share or on the website's document page |
| A shared link starts with `http://127.0.0.1` or another internal address | `TURAOFFICE_PUBLIC_URL` is missing from `server.env`; add it and restart |
| A colleague's link says their account can't use TuraWord/TuraPPT/TuraExcel | Give their account the app (Admin › Accounts, or `turaoffice-admin user apps`) |
| "TuraPPT is not published yet" | No browser zip has been published for it: section 4 |
| `turaoffice-update: … has no release on … yet` | No `turappt-v…`/`turaword-v…`/`turaexcel-v…` release, or a private repository without `GITHUB_TOKEN` |
| `a file does not match SHA256SUMS.txt` | The download or copy is damaged, or the sums are old. Nothing was published |
| The apps say grammar checking isn't set up or isn't answering | `TURAOFFICE_LANGUAGETOOL_URL` is missing from `server.env` (restart after adding it), or LanguageTool isn't running: `systemctl status languagetool`, `journalctl -u languagetool -n 50` (Java needs about 1 GB of memory). `journalctl -u turaoffice-server` says why a check failed |

## Known limits

- **The browser versions don't sign in to the account API themselves.** The server lets only
  signed-in accounts with access load them, but inside the page the app doesn't know who is signed
  in (its account client has no browser transport and the server sends no CORS headers).
- **Release automation.** The release workflows build macOS and Windows packages and the browser
  zip; no Linux packages.
- **Signing.** Installers aren't signed with a company certificate yet, so macOS and Windows warn
  the first time.
- **Updates of installed apps.** The desktop apps don't update themselves from this server;
  people download the new installer from the landing page.
- The scripts are for Debian and Ubuntu (apt, systemd, GNU tools).
