# Deploying TuraPPT

TuraPPT is a desktop app. People install it on their own computers, and their presentations stay
there. The server only does two things:

- it signs people in;
- it offers the installers for download.

Both already run on the TuraWord server. **TuraPPT needs no server program, database or port of
its own.** It goes on the same machine as TuraWord, beside it, not as a separate application.

TuraWord's own guide, [`docs/deployment.md` on the `internal` branch][tw], sets that machine up.
This page assumes it is done and adds TuraPPT.

[tw]: https://github.com/atulteotia-turacoz/turaword/blob/internal/docs/deployment.md

## What runs where

```
             ┌──────────── the TuraWord server (CloudPanel or Caddy) ──────────────┐
             │                                                                     │
 internet ──▶│ HTTPS ─┬─ turaword.turacoz.com  → TuraWord download site (exists)   │
             │        ├─ accounts.turacoz.com  → turaword-account-server :8787 ────│──▶ PostgreSQL
             │        │     landing page: Sign in / Sign up, TuraWord + TuraPPT    │    database TuraWord
             │        │     downloads, admin pages                     (exists)    │    (one for both apps)
             │        └─ turappt.turacoz.com   → TuraPPT in the browser (optional) │
             │                                                                     │
             │  /var/lib/turaword/downloads/   turaword-…  and  turappt-… installers│
             └─────────────────────────────────────────────────────────────────────┘

 People's computers: TuraPPT installed ──HTTPS──▶ accounts.turacoz.com (sign-in only)
```

The names above are examples: use your own. The `accounts.` name is the account server TuraWord
already uses.

| Part | New for TuraPPT? | What to do |
|---|---|---|
| Account server and its database | No | Nothing. It already knows TuraPPT: the `turappt` app, per-app access and `"app": "turappt"` logins |
| Landing page (Sign in, Sign up, downloads) | No | Nothing. It already has a TuraPPT card |
| TuraPPT installers | **Yes** | Copy them into the account server's downloads folder ([section 2](#2-publish-the-installers)) |
| The app's account server address | **Yes** | Tell the installed apps where the server is ([section 3](#3-point-the-apps-at-the-account-server)) |
| TuraPPT in the browser | Optional | A static site ([section 4](#4-optional-turappt-in-the-browser)) |

## 1. Build the installers

Build them from branch `turappt`. The version comes from `version` in the root `Cargo.toml`
(0.20.0 now).

| Installer | Build it on | Command | File (in `dist/`) |
|---|---|---|---|
| macOS | a Mac | `packaging/macos/package.sh --arch universal` | `turappt-<version>-macos-universal.dmg` |
| Windows | a Windows PC | `packaging\windows\package.ps1` | `turappt-<version>-windows-x64.msi` and `…-portable.zip` |
| Linux | Linux | `packaging/linux/package.sh` | `.AppImage`, `.deb`, `.rpm`, `.tar.gz` |
| Browser | a Mac or Linux (needs `trunk`) | `packaging/web/package.sh` | `turappt-web-<version>.zip` |

On macOS, build with `DEVELOPER_DIR=/Library/Developer/CommandLineTools`.

**Signing.** Without a signing certificate, the macOS build is signed ad hoc. Other Macs then
warn that the app "can't be checked": people right-click › Open the first time, or you sign and
notarize it. `package.sh` lists the `MACOS_SIGN_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` and
`APPLE_TEAM_ID` it needs. Unsigned Windows installers get a SmartScreen warning in the same way.

Write the checksums next to the files:

```sh
cd dist && shasum -a 256 turappt-* > SHA256SUMS-turappt.txt
```

## 2. Publish the installers

The landing page lists every file in its downloads folder whose name starts with `turappt` and
ends in `.dmg`, `.msi`, `.zip`, `.exe`, `.deb`, `.rpm`, `.tar.gz`, `.AppImage` or `.flatpak`.
Only people who are signed in **and** whose account may use TuraPPT can download it. The folder is
`TURAWORD_DOWNLOADS_DIR` in `/etc/turaword/account-server.env`, usually
`/var/lib/turaword/downloads`.

```sh
scp dist/turappt-0.20.0-* dist/SHA256SUMS-turappt.txt server:~/turappt-release/
ssh server
cd ~/turappt-release && sha256sum -c SHA256SUMS-turappt.txt      # every line must say OK
sudo rm -f /var/lib/turaword/downloads/turappt-*                  # the previous version
sudo install -m 644 turappt-0.20.0-* /var/lib/turaword/downloads/
```

The page reads the folder each time it is shown, so there is nothing to restart.

TuraWord's hourly update leaves `turappt-…` files alone. It also doesn't remove old TuraPPT
versions, which is why the `rm` comes first. Every file left in the folder is offered for download.

Don't put the browser zip (`turappt-web-…zip`) in this folder. The page would offer it as a
download.

## 3. Point the apps at the account server

An installed TuraPPT looks for the account server on the same computer (`http://127.0.0.1:8787`)
until it's told otherwise. Choose one of these:

- **For a whole organization (recommended).** Install a policy file that fixes the address. Users
  can't change it.

  ```json
  { "settings": { "accountServer": "https://accounts.turacoz.com" } }
  ```

  | System | Policy file |
  |---|---|
  | macOS | `/Library/Application Support/TuraPPT/policy.json` |
  | Windows | `C:\ProgramData\TuraPPT\policy.json` |
  | Linux | `/etc/turappt/policy.json` |

  [admin-policy.md](admin-policy.md) explains the rest of the file, such as locked settings and
  company templates.
- **Per computer.** Set the environment variable `TURA_ACCOUNT_SERVER`, shared with TuraWord, or
  `TURAPPT_ACCOUNT_SERVER` for TuraPPT only.
- **Per person.** Preferences › Account › Account server. The address must start with `https://`.

Give the people access on the server, either on the admin page or with the server's command line:

```sh
sudo turaword-admin user apps --email someone@turacoz.com --apps turaword,turappt
```

New accounts get both apps by default (`TURAWORD_DEFAULT_APPS`).

## 4. Optional: TuraPPT in the browser

`turappt-web-<version>.zip` is a static website with no server code. On a CloudPanel server:

1. In CloudPanel, add a **static site**, for example `turappt.turacoz.com`, with its SSL
   certificate.
2. Unzip into its folder:

   ```sh
   unzip -o turappt-web-0.20.0.zip -d /tmp/turappt-web
   rsync -a --delete /tmp/turappt-web/turappt-web-0.20.0/ \
     /home/<site-user>/htdocs/turappt.turacoz.com/
   chown -R <site-user>: /home/<site-user>/htdocs/turappt.turacoz.com
   ```

3. In Sites › the site › Vhost, add these lines above the existing static-files `location` block.
   They make sure `.wasm` files are sent with the right type and cached:

   ```nginx
   location ~* \.wasm$ {
       types { application/wasm wasm; }
       add_header Cache-Control "public, max-age=31536000, immutable";
   }
   location = /index.html { add_header Cache-Control "no-cache"; }
   ```

[packaging/web/README.md](../packaging/web/README.md) covers compression and other web servers.
It also works under a path of the TuraWord site (`turaword.turacoz.com/ppt/`) instead of its own
name.

**Limit:** you can't sign in in the browser version. It opens and saves files on the user's own
computer. Signing in there would need CORS support in the account server and a browser-side account
client. Neither is built.

## 5. GitHub releases: keep them apart from TuraWord's

TuraPPT and TuraWord share one repository, `atulteotia-turacoz/turaword`. TuraWord's server takes
the repository's **latest** release every hour, and it accepts only tags shaped `v<version>`.
So:

- **Tag TuraPPT as `turappt-v0.20.0`, never `v0.20.0`.** The `v…` tags belong to TuraWord.
  TuraWord is already at `v0.20.0` too.
- **Mark a TuraPPT release as not "latest":**
  `gh release create turappt-v0.20.0 dist/turappt-* --target turappt --latest=false`.
  Otherwise TuraWord's site update finds a tag it can't read and stops publishing TuraWord releases.
- Don't push the old local tags `v0.5.0` to `v0.9.0` or `deckcraft-original`. They come from
  DeckCraft.

A GitHub release is optional. Section 2 copies files straight from your computer.

There is no automatic TuraPPT build yet. TuraWord's `.github/workflows/release.yml` builds only
TuraWord, and branch `turappt` has no workflow. Until one exists:

- macOS builds are made on a Mac;
- Windows builds need a Windows PC.

## 6. Check it

```sh
curl -s https://accounts.turacoz.com/healthz                        # ok
ls -l /var/lib/turaword/downloads/turappt-*                          # this version only
```

Then:

1. Open `https://accounts.turacoz.com/` and sign in. The TuraPPT card should offer the installers.
2. Install TuraPPT on a computer with the policy file, and sign in with the title bar's **Sign in**.
3. With an account that has no TuraPPT access, signing in should say "Your account can't use
   TuraPPT. Ask an administrator."

## 7. A new version

1. Raise `version` in `Cargo.toml` on branch `turappt`, commit and push.
2. Build the installers (section 1).
3. Replace the files on the server (section 2).
4. For the browser version, replace the site's folder (section 4).

Installed apps don't update themselves from this server. People download the new installer from
the landing page.

## Backups and care

Nothing new. TuraPPT has no server-side data: the accounts are in the shared `TuraWord` database,
which TuraWord's setup backs up every night to `/var/backups/turaword/`. The installers and the
browser site can always be built again from the repository. Logs:
`journalctl -u turaword-account-server`.

## Known limits

- No release workflow for TuraPPT. Builds are made by hand (section 5).
- The installers aren't signed with a company certificate yet, so macOS and Windows show a warning
  the first time.
- No sign-in in the browser version (section 4).
- The installed apps have no automatic update from this server.
