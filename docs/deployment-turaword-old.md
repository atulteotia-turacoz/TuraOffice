# Deploying TuraWord on your own server

This page puts every server-side part of TuraWord on one Linux machine:

| Part | Address (example) | What it is | Files |
|---|---|---|---|
| **Website** | `https://turaword.example.com/` | The download page, the installers, and the browser version under `/app/` | `packaging/site/` |
| **Account server** | `https://accounts.example.com/` | One sign-in for TuraWord and TuraPPT (roles, app access, invite-only sign-up), and the shared landing page with Sign in and Sign up, the account and administration pages (`docs/account-server.md`) | `packaging/account-server/deploy/` |
| **Co-authoring server** (optional) | `wss://coauthor.example.com/` | Several people editing one document at once | `apps/wordcraft-coauthor-server` |

All three run behind [Caddy](https://caddyserver.com/), which gets and renews the HTTPS
certificates by itself. Only ports 80 and 443 are open to the internet. The servers listen on
`127.0.0.1` only.

```
             ┌──────────── one VPS (Ubuntu 24.04 / Debian 12) ────────────┐
 internet ──▶│ Caddy :443 ─┬─ turaword.example.com  → /var/www/turaword    │
             │             ├─ accounts.example.com  → 127.0.0.1:8787       │──▶ PostgreSQL
             │             └─ coauthor.example.com  → 127.0.0.1:8788       │
             └────────────────────────────────────────────────────────────┘
 GitHub Releases ──(hourly, checked with SHA-256)──▶ /var/www/turaword/downloads/
```

## 1. Before you start

1. **A machine.** Ubuntu 24.04 or Debian 12, 1 GB of memory or more, 10 GB of disk. You need SSH
   access with `sudo`.
2. **DNS.** Add an `A` record (and an `AAAA` record if you use IPv6) pointing at the machine for
   each name you use: `turaword.example.com`, `accounts.example.com` and, optionally,
   `coauthor.example.com`. Wait until `dig +short turaword.example.com` shows the address.
3. **Firewall.** Open SSH, 80 and 443, and nothing else:

   ```sh
   sudo ufw allow OpenSSH && sudo ufw allow 80,443/tcp && sudo ufw enable
   ```

   Many providers also have a firewall in their control panel. Open 80 and 443 there too.
4. **The repository on the server.** The install scripts take their files from a checkout:

   ```sh
   sudo apt-get install -y git
   git clone https://github.com/atulteotia-turacoz/turaword.git ~/turaword
   ```

## 2. Account server

Follow [packaging/account-server/deploy/README.md](../packaging/account-server/deploy/README.md).
In short:

```sh
cd ~/turaword/packaging/account-server/deploy
sudo ./install.sh --domain accounts.example.com --admin-email you@example.com --build
```

This installs PostgreSQL, the service, nightly backups and the HTTPS site, then asks for the first
administrator's password. `--build` compiles the server on the machine and needs about 2 GB of
memory (add swap on a small VPS). Use `--binary PATH` instead if you built it elsewhere.

Check it with `curl https://accounts.example.com/healthz`.

## 3. Website, installers and browser version

```sh
cd ~/turaword/packaging/site
sudo ./install-site.sh --domain turaword.example.com --account-url https://accounts.example.com
```

`install-site.sh`:

- installs Caddy (if it isn't already installed), `curl`, `jq` and `unzip`;
- puts the page template in `/usr/local/share/turaword-site/` and the settings in
  `/etc/turaword/site.env` (root only);
- adds the HTTPS site `/etc/caddy/turaword-site.caddy` to Caddy;
- runs `turaword-site-update`, which downloads the **latest GitHub release**, checks every file
  against the release's `SHA256SUMS.txt`, and publishes it;
- turns on `turaword-site-update.timer`, which checks for a new release **every hour**. A new
  release appears on the site within the hour, with nothing to do on the server.

It is safe to run again. Settings you don't pass are kept.

### On a CloudPanel server (nginx already runs the site)

**Don't run `install-site.sh` on a CloudPanel server.** It installs Caddy, which would fight
CloudPanel's nginx for ports 80 and 443. Use `install-cloudpanel.sh` instead. It installs no web
server; it only fills the site's folder, which CloudPanel's nginx already serves.

1. In CloudPanel, create the site as a static site (for example `turaword.turacoz.com`), with its
   SSL certificate.
2. On the server:

   ```sh
   cd ~/turaword && git pull
   cd packaging/site
   sudo ./install-cloudpanel.sh \
     --site-root /home/turacoz-turaword/htdocs/turaword.turacoz.com \
     --account-url https://accounts.example.com      # your account server
   ```

   The files belong to the folder's owner (the site user; `--owner` picks another user). An
   `index.html` that was already there is saved to `/var/lib/turaword-site/index.html.before-turaword`.
   A browser version you uploaded to `app/` yourself is left alone.
3. Paste the two `location` blocks the script prints into the site's vhost (Sites › the site ›
   Vhost), above the existing `location ~* ^.+\.(css|js|…)` block, and save. They turn on the
   `/downloads/` listing and keep browsers from holding on to an old page.

From then on the hourly timer publishes each new release as it does in the setup above, and
`sudo turaword-site-update` publishes immediately. The systemd drop-in
`/etc/systemd/system/turaword-site-update.service.d/paths.conf` lets the timer write the site's
folder under `/home`.

**The account server's download page.** The account server has its own landing page, where
signed-in people download the apps their account may use, from a flat folder
(`TURAWORD_DOWNLOADS_DIR`). Add `--account-downloads /var/lib/turaword/downloads` to
`install-cloudpanel.sh` (or set `FLAT_DIR` in `site.env`), and each update also puts the newest
installers there, removing the previous version's. Then set
`TURAWORD_DOWNLOADS_DIR="/var/lib/turaword/downloads"` in `/etc/turaword/account-server.env` and
run `sudo systemctl restart turaword-account-server`. TuraPPT's files in that folder are left
alone.

### What gets published

| Path | Contents |
|---|---|
| `/` | The download page: a card for each platform in the release, sizes, install steps and the account section |
| `/downloads/<version>/` | The release files and `SHA256SUMS.txt` (the last 3 versions are kept: `KEEP`) |
| `/downloads/latest/` | The newest version |
| `/downloads/turaword-macos.dmg`, `turaword-windows-x64.msi`, `turaword-windows-x64-portable.zip` | Stable links to the newest installers, for use in emails and other pages |
| `/app/` | The browser version, if the release has `wordcraft-web-<version>.zip` |

The page has no scripts. A platform card appears only when the release has that file. Until the
first release is published, the page says that no release is available yet.

### Updating by hand

```sh
sudo turaword-site-update                    # the latest release, now, without waiting for the timer
sudo turaword-site-update --tag v0.21.0      # a specific release (for example, to go back to an earlier one)
sudo turaword-site-update --from ~/release   # files you copied to the server yourself
sudo turaword-site-update --render           # rebuild the page after editing /etc/turaword/site.env
systemctl list-timers turaword-site-update.timer
journalctl -u turaword-site-update           # what the hourly check did
```

`--from` is for builds that are not on GitHub. Copy the files from your computer with
`scp dist/release/* server:~/release/`. If the folder has a `SHA256SUMS.txt`, each file is checked
against it. If it doesn't, a new one is written from the files as copied.

A file that doesn't match its checksum stops the update, and the site keeps the previous version.

### Settings (`/etc/turaword/site.env`)

| Setting | Meaning |
|---|---|
| `REPO` | The GitHub repository to take releases from (`atulteotia-turacoz/turaword`) |
| `WEB_ROOT` | The site's folder (`/var/www/turaword`, or the CloudPanel site's folder) |
| `OWNER` | The user who owns what is published (the CloudPanel site user). Empty: root |
| `ACCOUNT_URL` | Your account server. The page gets Sign in and Sign up links to it and an account section. Leave it empty to hide them |
| `FLAT_DIR` | A folder that also gets the newest installers, for the account server's download page. Empty: none |
| `KEEP` | How many versions to keep |
| `SIGNED` | `1` once the installers are code-signed: hides the help for "can't check the app" |
| `GITHUB_TOKEN` | Needed only for a private repository, or if you hit GitHub's rate limit: a fine-grained token with read-only access to contents |

## 4. Making a release that the server picks up

On your own computer:

```sh
cargo xtask version set 0.21.0 && git commit -am "TuraWord 0.21.0"
git tag v0.21.0 && git push origin internal v0.21.0
```

GitHub Actions (`.github/workflows/release.yml`) builds the macOS DMG, the Windows MSI and the
portable zip, writes `SHA256SUMS.txt` and publishes the GitHub Release. Within an hour the server's
timer publishes it on the site, or run `sudo turaword-site-update` to publish it immediately. See
[releasing.md](releasing.md) for signing and the details.

**The browser version is not in the release yet.** The workflow does not build
`wordcraft-web-<version>.zip`. Until it does, build it on your Mac and upload it with the other
files:

```sh
packaging/web/package.sh                      # needs trunk and the wasm32 target
scp dist/wordcraft-web-0.21.0.zip server:~/release/
ssh server 'sudo turaword-site-update --from ~/release'
```

The browser version opens and saves files on the user's computer. **Sign-in is not available in
the browser version** (see *Known limits*).

### Pointing the apps at your account server

People can set File › Options › General › Account server to `https://accounts.example.com`.
In a managed installation, set the `TURAWORD_ACCOUNT_SERVER` environment variable for everyone
instead.

## 5. Co-authoring server (optional)

The account server already uses port 8787, so run the co-authoring server on **8788**. Build it on
the machine (or copy a Linux build) and set it up as described in
[coauthoring-server.md](coauthoring-server.md). Use `listen = "127.0.0.1:8788"` in
`/etc/wordcraft-coauthor/config.toml`.

```sh
cd ~/turaword && cargo build --release --locked -p wordcraft-coauthor-server
sudo install -m 755 target/release/wordcraft-coauthor-server /usr/local/bin/
```

Then add this Caddy site (Caddy forwards WebSockets without extra settings) and reload Caddy:

```sh
sudo tee /etc/caddy/turaword-coauthor.caddy >/dev/null <<'EOF'
coauthor.example.com {
	reverse_proxy 127.0.0.1:8788
}
EOF
echo 'import /etc/caddy/turaword-coauthor.caddy' | sudo tee -a /etc/caddy/Caddyfile
sudo caddy validate --config /etc/caddy/Caddyfile && sudo systemctl reload caddy
```

People connect with File › Share › Co-author on a Server… using the address
`wss://coauthor.example.com/v1/docs`.

## 6. Check that everything works

```sh
curl -sI https://turaword.example.com/ | head -1                  # HTTP/2 200
curl -sI https://turaword.example.com/downloads/latest/ | head -1
curl -s  https://accounts.example.com/healthz                     # ok
curl -s  https://coauthor.example.com/healthz                     # ok (if installed)
sudo systemctl status caddy turaword-account-server turaword-site-update.timer
```

Then open the site in a browser, download the installer for your computer, install it, and sign in
with the administrator account.

## 7. Everyday care

| What | How |
|---|---|
| Security updates for the system | `sudo apt-get update && sudo apt-get upgrade`. Consider `unattended-upgrades` |
| A new account server version | `git pull` in `~/turaword`, then `sudo ./install.sh … --build` again (the database and settings are kept) |
| A new app version | Push a tag; the site picks up the release within the hour |
| Backups | The account database is dumped every night to `/var/backups/turaword/`. Copy these dumps off the machine. Co-authoring rooms are in `/var/lib/wordcraft-coauthor/`. The website can always be rebuilt from the releases |
| Logs | `journalctl -u turaword-account-server`, `journalctl -u turaword-site-update`, `/var/log/caddy/` |
| Invites and users | `sudo turaword-admin invite create --uses 1 --expires 7d`, see the account server README |

## 8. Troubleshooting

| Symptom | Cause and fix |
|---|---|
| The browser shows a certificate error or no response | DNS does not point at the server yet, or port 80 or 443 is closed. Run `journalctl -u caddy -n 50` |
| The page says no release is available | No GitHub Release exists yet, or the repository is private and `GITHUB_TOKEN` is empty. Run `sudo turaword-site-update` to see the error |
| `a file does not match SHA256SUMS.txt` | The download was corrupted or changed. Nothing was published. Run it again; if it keeps failing, check the release's files |
| No Browser card on the page | The release has no `wordcraft-web-<version>.zip`. See section 4 |
| The Mac says the app can't be checked | The build isn't signed and notarized yet. The page explains how to open it; signing is covered in [releasing.md](releasing.md) |

## Known limits

- **No sign-in in the browser version.** In the web build, the account client has no HTTP
  transport (`crates/account` uses `ureq` and the system keychain, which exist only on desktop),
  and the account server sends no CORS headers. Signing in in the browser needs both, plus a place
  to keep the session token in the browser.
- The release workflow builds macOS and Windows only. There is no Linux package and no browser zip
  yet. The site shows a platform as soon as a release includes its file.
- The site and the update script are written for Debian and Ubuntu (`apt`, systemd, GNU tools).
