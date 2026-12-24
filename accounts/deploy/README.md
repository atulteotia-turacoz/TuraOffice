# The TuraOffice server's install kit

How to use it: [docs/deployment.md](../../docs/deployment.md).

| File | Installed as | What it is |
|---|---|---|
| `install.sh` | | Sets everything up on Ubuntu 24.04 / Debian 12; safe to run again. `--cloudpanel` for a CloudPanel machine (no Caddy); `--languagetool` also installs LanguageTool for grammar checks |
| `turaoffice-server.service` | `/etc/systemd/system/` | The server (user `turaoffice`, sandboxed, settings in `/etc/turaoffice/server.env`) |
| `languagetool.service` | `/etc/systemd/system/` | Optional (`install.sh --languagetool`): LanguageTool's official server from `/opt/languagetool` for grammar checks (user `languagetool`, sandboxed, `127.0.0.1:8010` only, 1 GB Java heap) |
| `languagetool.properties` | `/opt/languagetool/turaoffice.properties` | Optional, with `languagetool.service`: LanguageTool's settings (at most 9 seconds a check) |
| `turaoffice-admin` | `/usr/local/bin/` | `sudo turaoffice-admin …` runs the server's command line with its settings |
| `turaoffice-update`, `.service`, `.timer` | `/usr/local/sbin/`, `/etc/systemd/system/` | Publishes the apps' GitHub releases (tags `turaword-v…`, `turappt-v…`, `turaexcel-v…`) or files copied by hand (`--from DIR`) every hour: installers to `/var/lib/turaoffice/downloads`, browser versions to `/var/lib/turaoffice/web/<app id>` |
| `backup.sh`, `turaoffice-backup.service`, `.timer` | `/usr/local/sbin/turaoffice-backup` | A nightly `pg_dump` and a tar of the shared documents' files (`/var/lib/turaoffice/documents`) to `/var/backups/turaoffice`, kept 14 days |
| `Caddyfile.template` | `/etc/caddy/turaoffice.caddy` | The HTTPS site with Caddy |
| `nginx-cloudpanel.conf.template` | `/etc/turaoffice/nginx-cloudpanel.conf` | The `location /` block to paste into the CloudPanel site's vhost |
