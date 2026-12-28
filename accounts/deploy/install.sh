#!/usr/bin/env bash
# Installs the TuraOffice server (sign-in and sign-up, the landing page, the installers and the
# browser versions of TuraWord, TuraPPT and TuraExcel) on Ubuntu 24.04 or Debian 12, as root:
#
#   sudo ./install.sh --domain turaoffice.turacoz.com --admin-email you@example.com --build
#   sudo ./install.sh --domain turaoffice.turacoz.com --admin-email you@example.com --binary ./turaoffice-server
#   sudo ./install.sh --cloudpanel --domain turaoffice.turacoz.com --admin-email you@example.com --build
#
# It installs PostgreSQL, makes a `turaoffice` system user, the database (`TuraWord`) and a database
# role with a random password (kept only in /etc/turaoffice/server.env), the server binary, its
# systemd service, a nightly backup, turaoffice-update (which publishes the apps' GitHub releases
# every hour) and the HTTPS site: with Caddy, or with --cloudpanel an nginx block to paste into
# CloudPanel (no Caddy is installed then). Finally it creates the first superadmin, asking for the
# password on the terminal. With --languagetool it also installs LanguageTool for grammar checks:
# Java from the distribution, the official LanguageTool server release in /opt/languagetool and the
# languagetool service on 127.0.0.1:8010 (see docs/grammar-check.md).
#
# Running it again is safe: the settings file (and so the database and its password) is kept, a new
# binary replaces the old one and the service restarts. A machine set up with the old TuraWord kit
# (/etc/turaword/account-server.env) is taken over: its settings are copied and its services
# stopped. See docs/deployment.md.
set -euo pipefail

# LanguageTool's official release of its server (the "stable" link on languagetool.org's download
# page, https://languagetool.org/download/); in December 2026 it gave LanguageTool 6.6. If it
# moves, set LANGUAGETOOL_ZIP_URL to the new link before running.
languagetool_zip_url="${LANGUAGETOOL_ZIP_URL:-https://languagetool.org/download/LanguageTool-stable.zip}"

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
accounts="$(cd "$here/.." && pwd)"

domain=""
admin_email=""
binary=""
build=0
cloudpanel=0
database="TuraWord"
run_update=1
languagetool=0

usage() {
    cat <<'USAGE'
usage: sudo ./install.sh --domain DOMAIN --admin-email EMAIL (--binary PATH | --build) [options]

  --domain DOMAIN      the public name of the site, e.g. turaoffice.turacoz.com (its DNS A/AAAA
                       record must point here)
  --admin-email EMAIL  the first superadmin's email (the password is asked on the terminal)
  --binary PATH        a turaoffice-server built for Linux on this machine's architecture
  --build              build it here from this checkout (installs rustup; needs about 2 GB of
                       memory, add swap on a small machine)
  --cloudpanel         the machine runs CloudPanel: install no Caddy, write the nginx block to
                       paste into the CloudPanel site instead
  --database NAME      the PostgreSQL database for a new install (default TuraWord); an existing
                       settings file keeps its own
  --no-update          don't publish the GitHub releases now (the hourly timer still will)
  --languagetool       also install LanguageTool for grammar checks (Java, about 1 GB of memory
                       and 300 MB of disk): /opt/languagetool, the languagetool service on
                       127.0.0.1:8010 and TURAOFFICE_LANGUAGETOOL_URL in the settings. Again
                       later, it updates LanguageTool to the newest release
USAGE
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --domain) domain="${2:?--domain needs a value}"; shift 2 ;;
        --admin-email) admin_email="${2:?--admin-email needs a value}"; shift 2 ;;
        --binary) binary="${2:?--binary needs a path}"; shift 2 ;;
        --build) build=1; shift ;;
        --cloudpanel) cloudpanel=1; shift ;;
        --database) database="${2:?--database needs a name}"; shift 2 ;;
        --no-update) run_update=0; shift ;;
        --languagetool) languagetool=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "install.sh: unknown argument $1" >&2; usage >&2; exit 2 ;;
    esac
done

die() { echo "install.sh: $*" >&2; exit 1; }
step() { echo; echo "==> $*"; }

[ "$(id -u)" -eq 0 ] || die "run it as root (sudo ./install.sh ...)"
[ -n "$domain" ] || { usage >&2; die "--domain is required"; }
[ -n "$admin_email" ] || { usage >&2; die "--admin-email is required"; }
if [ -n "$binary" ] && [ "$build" -eq 1 ]; then die "give --binary or --build, not both"; fi
if [ -z "$binary" ] && [ "$build" -eq 0 ] && [ ! -x /usr/local/bin/turaoffice-server ]; then
    die "give --binary PATH or --build"
fi
case "$domain" in
    *[!A-Za-z0-9.-]*|.*|*.|"") die "--domain must be a plain host name like turaoffice.example.com" ;;
esac
case "$admin_email" in
    *@*.*) ;;
    *) die "--admin-email doesn't look like an email address" ;;
esac
case "$database" in
    *[!A-Za-z0-9_]*|"") die "--database must be letters, digits and _ only" ;;
esac
if [ -n "$binary" ] && [ ! -f "$binary" ]; then die "no file $binary"; fi
command -v apt-get >/dev/null || die "this script is for Debian and Ubuntu (apt-get not found)"

env_dir=/etc/turaoffice
env_file=$env_dir/server.env
old_env=/etc/turaword/account-server.env
data=/var/lib/turaoffice
role=turaoffice

export DEBIAN_FRONTEND=noninteractive

step "Installing packages"
apt-get update -q
apt-get install -y -q postgresql curl ca-certificates openssl jq unzip
if [ "$cloudpanel" -eq 0 ] && ! command -v caddy >/dev/null; then
    if ! apt-get install -y -q caddy; then
        # Not in this release's archive: Caddy's own repository.
        apt-get install -y -q debian-keyring debian-archive-keyring apt-transport-https gnupg
        curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/gpg.key' | gpg --dearmor --yes -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
        curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt' > /etc/apt/sources.list.d/caddy-stable.list
        apt-get update -q
        apt-get install -y -q caddy
    fi
fi
systemctl enable --now postgresql

step "Creating the turaoffice system user and its folders"
if ! id -u turaoffice >/dev/null 2>&1; then
    useradd --system --home-dir "$data" --create-home --shell /usr/sbin/nologin turaoffice
fi
# Root writes these (turaoffice-update); the server only reads them.
install -d -o root -g root -m 755 "$data" "$data/downloads" "$data/web"
# Shared documents' versions: only the server reads and writes them.
install -d -o turaoffice -g turaoffice -m 700 "$data/documents"

if [ "$build" -eq 1 ]; then
    step "Building turaoffice-server in $accounts"
    { [ -f "$accounts/Cargo.toml" ] && [ -d "$accounts/server" ]; } || die "$accounts is not the accounts/ folder of a TuraOffice checkout"
    apt-get install -y -q build-essential pkg-config git
    if [ ! -x "${CARGO_HOME:-$HOME/.cargo}/bin/cargo" ]; then
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    fi
    # shellcheck disable=SC1091
    . "${CARGO_HOME:-$HOME/.cargo}/env"
    (cd "$accounts" && cargo build --release --locked -p turaoffice-server)
    binary="$accounts/target/release/turaoffice-server"
fi

restart=0
if [ -n "$binary" ]; then
    step "Installing the binary"
    if ! cmp -s "$binary" /usr/local/bin/turaoffice-server; then
        install -o root -g root -m 755 "$binary" /usr/local/bin/turaoffice-server.new
        mv /usr/local/bin/turaoffice-server.new /usr/local/bin/turaoffice-server
        restart=1
    fi
fi
install -o root -g root -m 755 "$here/turaoffice-admin" /usr/local/bin/turaoffice-admin
install -o root -g root -m 755 "$here/backup.sh" /usr/local/sbin/turaoffice-backup
install -o root -g root -m 755 "$here/turaoffice-update" /usr/local/sbin/turaoffice-update

step "Settings and the database"
install -d -o root -g turaoffice -m 750 "$env_dir"
if [ ! -f "$env_file" ] && [ -f "$old_env" ]; then
    # A machine set up with the old TuraWord kit: same database, same password, new names.
    echo "Taking over the settings in $old_env (the old file is left in place)."
    umask 027
    tmp="$(mktemp "$env_dir/.server.env.XXXXXX")"
    {
        echo "# TuraOffice server settings, taken over from $old_env by install.sh."
        # The old downloads folder was filled by the retired download site: the new one is used.
        sed -e '/^TURAWORD_DOWNLOADS_DIR=/d' -e 's/^TURAWORD_ACCOUNT_LISTEN=/TURAOFFICE_LISTEN=/' -e 's/^TURAWORD_/TURAOFFICE_/' "$old_env" \
            | grep -v '^# TuraWord account server settings' || true
    } > "$tmp"
    chown root:turaoffice "$tmp"
    chmod 640 "$tmp"
    mv "$tmp" "$env_file"
    umask 022
fi
if [ ! -f "$env_file" ]; then
    # A new install: a role with a random password and the database it owns.
    if [ "$(runuser -u postgres -- psql -X -tAc "SELECT 1 FROM pg_database WHERE datname = '$database'" -d postgres)" = "1" ]; then
        die "the database $database already exists but $env_file doesn't. Write $env_file yourself (root:turaoffice, mode 640) with
  TURAOFFICE_DATABASE_URL=postgres://ROLE:PASSWORD@127.0.0.1:5432/$database
and run install.sh again (it keeps that file), or give --database with a new name."
    fi
    # Hex: nothing in it needs escaping in a URL or in SQL.
    password="$(openssl rand -hex 32)"
    # The SQL goes to psql on standard input, so the password is never on a command line.
    runuser -u postgres -- psql -X -q -v ON_ERROR_STOP=1 -d postgres <<SQL
DO \$\$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '$role') THEN
        CREATE ROLE $role LOGIN;
    END IF;
END
\$\$;
SET log_statement = 'none';
ALTER ROLE $role WITH LOGIN PASSWORD '$password';
SQL
    runuser -u postgres -- createdb --owner="$role" -- "$database"
    umask 027
    tmp="$(mktemp "$env_dir/.server.env.XXXXXX")"
    {
        echo "# TuraOffice server settings (install.sh). Keep this file private: it holds the database password."
        echo "TURAOFFICE_DATABASE_URL=postgres://$role:$password@127.0.0.1:5432/$database"
        echo "TURAOFFICE_LISTEN=127.0.0.1:8787"
        echo "# invite (sign-up with an invite code), open or closed"
        echo "TURAOFFICE_SIGNUP=invite"
    } > "$tmp"
    unset password
    chown root:turaoffice "$tmp"
    chmod 640 "$tmp"
    mv "$tmp" "$env_file"
    umask 022
    echo "Made the database $database and the role $role; the URL is in $env_file."
else
    echo "Keeping $env_file (its database and password are left as they are)."
fi
# Settings this version adds, when the file doesn't have them yet.
grep -q '^TURAOFFICE_DOWNLOADS_DIR=' "$env_file" || echo "TURAOFFICE_DOWNLOADS_DIR=$data/downloads" >> "$env_file"
grep -q '^TURAOFFICE_WEB_DIR=' "$env_file" || echo "TURAOFFICE_WEB_DIR=$data/web" >> "$env_file"
grep -q '^TURAOFFICE_DOCUMENTS_DIR=' "$env_file" || echo "TURAOFFICE_DOCUMENTS_DIR=$data/documents" >> "$env_file"
grep -q '^TURAOFFICE_MAX_DOCUMENT_MB=' "$env_file" || echo "TURAOFFICE_MAX_DOCUMENT_MB=200" >> "$env_file"
# The AI writing assistant (docs/ai-assistant.md): people's own API keys only, by default. The secret
# key encrypts the keys they save; it is made here once and never printed (keep it: without it the
# saved keys can't be read and people have to save them again).
grep -q '^TURAOFFICE_ASSIST=' "$env_file" || echo "TURAOFFICE_ASSIST=own-keys" >> "$env_file"
# The Claude connector's OAuth issuer and MCP address (docs/claude-connector.md).
grep -q '^TURAOFFICE_PUBLIC_URL=' "$env_file" || echo "TURAOFFICE_PUBLIC_URL=https://$domain" >> "$env_file"
if ! grep -q '^TURAOFFICE_SECRET_KEY=' "$env_file"; then
    secret_key="$(openssl rand -base64 48 | tr -d '\n')"
    echo "TURAOFFICE_SECRET_KEY=$secret_key" >> "$env_file"
    unset secret_key
fi
chown root:turaoffice "$env_file"
chmod 640 "$env_file"
if [ ! -f "$env_dir/update.env" ]; then
    install -o root -g root -m 600 /dev/null "$env_dir/update.env"
    cat > "$env_dir/update.env" <<'UPDATE'
# turaoffice-update settings (root only).
# The GitHub repository whose releases are published (tags turaword-v<version>, turappt-v<version>, turaexcel-v<version>).
REPO=atulteotia-turacoz/TuraOffice
# Where installers and browser versions go: the server's TURAOFFICE_DOWNLOADS_DIR and TURAOFFICE_WEB_DIR.
DOWNLOADS_DIR=/var/lib/turaoffice/downloads
WEB_DIR=/var/lib/turaoffice/web
# How many browser versions of each app to keep (the live one included), to go back quickly.
KEEP_WEB=2
# Only for a private repository, or if GitHub's rate limit is hit: a fine-grained token with
# read-only access to contents.
GITHUB_TOKEN=
UPDATE
fi

if [ "$languagetool" -eq 1 ]; then
    step "Installing LanguageTool for grammar checks"
    apt-get install -y -q default-jre-headless
    if ! id -u languagetool >/dev/null 2>&1; then
        useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin languagetool
    fi
    lt_tmp="$(mktemp -d)"
    echo "Downloading $languagetool_zip_url"
    curl --proto '=https' --tlsv1.2 -fsSL -o "$lt_tmp/languagetool.zip" "$languagetool_zip_url"
    unzip -q "$lt_tmp/languagetool.zip" -d "$lt_tmp/unpacked"
    # The zip holds one folder, LanguageTool-<version>, with languagetool-server.jar in it.
    jar="$(find "$lt_tmp/unpacked" -maxdepth 2 -name languagetool-server.jar -print -quit)"
    [ -n "$jar" ] || die "the LanguageTool download has no languagetool-server.jar ($languagetool_zip_url)"
    rm -rf /opt/languagetool.new /opt/languagetool.old
    mv "$(dirname "$jar")" /opt/languagetool.new
    chown -R root:root /opt/languagetool.new
    chmod -R u=rwX,go=rX /opt/languagetool.new
    if [ -d /opt/languagetool ]; then mv /opt/languagetool /opt/languagetool.old; fi
    mv /opt/languagetool.new /opt/languagetool
    rm -rf /opt/languagetool.old "$lt_tmp"
    echo "LanguageTool $(basename "$(dirname "$jar")" | sed 's/^LanguageTool-//') is in /opt/languagetool."
    install -o root -g root -m 644 "$here/languagetool.properties" /opt/languagetool/turaoffice.properties
    install -o root -g root -m 644 "$here/languagetool.service" /etc/systemd/system/languagetool.service
    systemctl daemon-reload
    systemctl enable languagetool.service
    systemctl restart languagetool.service
    if ! grep -q '^TURAOFFICE_LANGUAGETOOL_URL=' "$env_file"; then
        echo "TURAOFFICE_LANGUAGETOOL_URL=http://127.0.0.1:8010" >> "$env_file"
        restart=1
    fi
    # Java takes a while to start; the server copes with it not answering yet.
    lt_ok=0
    for _ in $(seq 1 60); do
        if curl -fsS http://127.0.0.1:8010/v2/languages >/dev/null 2>&1; then
            lt_ok=1
            break
        fi
        sleep 1
    done
    if [ "$lt_ok" -eq 1 ]; then
        echo "LanguageTool answers on 127.0.0.1:8010."
    else
        echo "LanguageTool doesn't answer on 127.0.0.1:8010 yet; see journalctl -u languagetool -n 50. Grammar checks stay off until it does."
    fi
fi

step "Stopping the old TuraWord services, if any"
for unit in turaword-account-server.service turaword-backup.timer turaword-site-update.timer; do
    if systemctl is-enabled --quiet "$unit" 2>/dev/null || systemctl is-active --quiet "$unit" 2>/dev/null; then
        systemctl disable --now "$unit"
        echo "Stopped and disabled $unit (its files are left in place)."
    fi
done

step "Installing the services"
for unit in turaoffice-server.service turaoffice-backup.service turaoffice-backup.timer turaoffice-update.service turaoffice-update.timer; do
    install -o root -g root -m 644 "$here/$unit" "/etc/systemd/system/$unit"
done
systemctl daemon-reload
systemctl enable turaoffice-server.service turaoffice-backup.timer turaoffice-update.timer
systemctl start turaoffice-backup.timer turaoffice-update.timer
if [ "$restart" -eq 1 ]; then
    systemctl restart turaoffice-server.service
else
    systemctl start turaoffice-server.service
fi

if [ "$cloudpanel" -eq 1 ]; then
    step "The nginx block for CloudPanel"
    sed "s/DOMAIN/$domain/g" "$here/nginx-cloudpanel.conf.template" > "$env_dir/nginx-cloudpanel.conf"
    chmod 644 "$env_dir/nginx-cloudpanel.conf"
    echo "Written to $env_dir/nginx-cloudpanel.conf:"
    echo
    cat "$env_dir/nginx-cloudpanel.conf"
else
    step "Configuring Caddy for https://$domain"
    sed "s/DOMAIN/$domain/g" "$here/Caddyfile.template" > /etc/caddy/turaoffice.caddy
    chmod 644 /etc/caddy/turaoffice.caddy
    install -d -o caddy -g caddy -m 755 /var/log/caddy
    if ! grep -qs '^import /etc/caddy/turaoffice.caddy' /etc/caddy/Caddyfile; then
        if [ ! -s /etc/caddy/Caddyfile ] || grep -qs 'The Caddyfile is an easy way to configure' /etc/caddy/Caddyfile; then
            # The package's sample site: replaced.
            if [ -f /etc/caddy/Caddyfile ]; then cp /etc/caddy/Caddyfile /etc/caddy/Caddyfile.dist; fi
            echo 'import /etc/caddy/turaoffice.caddy' > /etc/caddy/Caddyfile
        else
            cp /etc/caddy/Caddyfile "/etc/caddy/Caddyfile.before-turaoffice"
            printf '\nimport /etc/caddy/turaoffice.caddy\n' >> /etc/caddy/Caddyfile
            echo "Added an import line to your existing /etc/caddy/Caddyfile (a copy is in Caddyfile.before-turaoffice)."
        fi
    fi
    caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile >/dev/null
    systemctl enable caddy
    systemctl reload caddy 2>/dev/null || systemctl restart caddy
    if command -v ufw >/dev/null && ufw status | grep -q '^Status: active'; then
        ufw allow 80/tcp >/dev/null
        ufw allow 443/tcp >/dev/null
    fi
fi

step "Waiting for the server"
ok=0
for _ in $(seq 1 30); do
    if curl -fsS http://127.0.0.1:8787/healthz >/dev/null 2>&1; then
        ok=1
        break
    fi
    sleep 1
done
if [ "$ok" -ne 1 ]; then
    journalctl -u turaoffice-server -n 30 --no-pager >&2 || true
    die "the server didn't answer on 127.0.0.1:8787 (see the log above)"
fi
echo "The server answers."

if [ "$run_update" -eq 1 ]; then
    step "Publishing the latest releases"
    turaoffice-update || echo "Nothing published yet (see above). The hourly timer tries again; 'sudo turaoffice-update --from DIR --app turappt' publishes files you copied here."
fi

step "The first superadmin"
if turaoffice-admin user list | grep -qiF " $admin_email ("; then
    echo "$admin_email already has an account. To make it a superadmin: sudo turaoffice-admin superadmin grant --email $admin_email"
elif [ -t 0 ]; then
    turaoffice-admin superadmin create --email "$admin_email"
elif [ -r /dev/tty ]; then
    turaoffice-admin superadmin create --email "$admin_email" </dev/tty
else
    echo "No terminal to ask for the password. Create the superadmin yourself:"
    echo "  sudo turaoffice-admin superadmin create --email $admin_email"
fi

if [ "$cloudpanel" -eq 1 ]; then
    site_steps="  0. In CloudPanel: Add Site > Create a Reverse Proxy, domain $domain, reverse proxy URL
     http://127.0.0.1:8787; issue its Let's Encrypt certificate; then paste the block above into
     Sites > $domain > Vhost as $env_dir/nginx-cloudpanel.conf says."
else
    site_steps="  0. If https://$domain doesn't answer yet, check that its DNS record points here and that
     ports 80 and 443 are open; Caddy keeps retrying the certificate (journalctl -u caddy)."
fi

cat <<NEXT

Done. TuraOffice is at https://$domain

Next steps:
$site_steps
  1. Open https://$domain : the landing page, with Sign in and Sign up. Sign in with
     $admin_email: the TuraWord, TuraPPT and TuraExcel cards open the browser versions
     (/app/turaword/, /app/turappt/, /app/turaexcel/) and list the installers. Admin manages
     accounts, roles, app access and invites.
  2. Point the desktop apps at https://$domain (docs/deployment.md, "Point the apps at the server").
  3. Invite people on the Admin page, or:
       sudo turaoffice-admin invite create --uses 1 --expires 7d --label "Name" --apps turaword,turappt,turaexcel
  4. New releases (tags turaword-v..., turappt-v..., turaexcel-v...) are published every hour:
       sudo turaoffice-update            # now
       systemctl list-timers turaoffice-update.timer
  5. Backups (the database and the shared documents' files) run nightly to
     /var/backups/turaoffice; copy them off this machine too.
NEXT
