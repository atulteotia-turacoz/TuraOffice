#!/usr/bin/env bash
# Installs TuraWord's account server on a fresh Ubuntu 24.04 or Debian 12 machine, as root:
#
#   sudo ./install.sh --domain accounts.example.com --admin-email you@example.com --binary ./turaword-account-server
#   sudo ./install.sh --domain accounts.example.com --admin-email you@example.com --build
#
# It installs PostgreSQL and Caddy, makes a `turaword` system user, a database and a database role
# with a random password (kept only in /etc/turaword/account-server.env), the server binary, its
# systemd service, a nightly backup and the HTTPS site; then it creates the first superadmin,
# asking for the password on the terminal.
#
# Running it again is safe: the database password and the settings file are kept, a new binary
# replaces the old one and the service restarts. See README.md next to this script.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"

domain=""
admin_email=""
binary=""
build=0

usage() {
    cat <<'USAGE'
usage: sudo ./install.sh --domain DOMAIN --admin-email EMAIL (--binary PATH | --build)

  --domain DOMAIN      the public name of the account server (its DNS A/AAAA record must point here)
  --admin-email EMAIL  the first superadmin's email (the password is asked on the terminal)
  --binary PATH        a turaword-account-server built for Linux on this machine's architecture
  --build              build it here from this checkout (installs rustup; needs about 2 GB of
                       memory, add swap on a small machine)
USAGE
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --domain) domain="${2:?--domain needs a value}"; shift 2 ;;
        --admin-email) admin_email="${2:?--admin-email needs a value}"; shift 2 ;;
        --binary) binary="${2:?--binary needs a path}"; shift 2 ;;
        --build) build=1; shift ;;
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
if [ -z "$binary" ] && [ "$build" -eq 0 ] && [ ! -x /usr/local/bin/turaword-account-server ]; then
    die "give --binary PATH or --build"
fi
case "$domain" in
    *[!A-Za-z0-9.-]*|.*|*.|"") die "--domain must be a plain host name like accounts.example.com" ;;
esac
case "$admin_email" in
    *@*.*) ;;
    *) die "--admin-email doesn't look like an email address" ;;
esac
if [ -n "$binary" ] && [ ! -f "$binary" ]; then die "no file $binary"; fi
command -v apt-get >/dev/null || die "this script is for Debian and Ubuntu (apt-get not found)"

env_dir=/etc/turaword
env_file=$env_dir/account-server.env
db=turaword
role=turaword

export DEBIAN_FRONTEND=noninteractive

step "Installing packages (PostgreSQL, Caddy)"
apt-get update -q
apt-get install -y -q postgresql curl ca-certificates openssl
if ! apt-get install -y -q caddy; then
    # Not in this release's archive: Caddy's own repository.
    apt-get install -y -q debian-keyring debian-archive-keyring apt-transport-https gnupg
    curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/gpg.key' | gpg --dearmor --yes -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
    curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt' > /etc/apt/sources.list.d/caddy-stable.list
    apt-get update -q
    apt-get install -y -q caddy
fi
systemctl enable --now postgresql

step "Creating the turaword system user"
if ! id -u turaword >/dev/null 2>&1; then
    useradd --system --home-dir /var/lib/turaword --create-home --shell /usr/sbin/nologin turaword
fi

if [ "$build" -eq 1 ]; then
    step "Building turaword-account-server from $repo"
    [ -f "$repo/Cargo.toml" ] || die "$repo is not a TuraWord checkout"
    apt-get install -y -q build-essential pkg-config git
    if [ ! -x "${CARGO_HOME:-$HOME/.cargo}/bin/cargo" ]; then
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    fi
    # shellcheck disable=SC1091
    . "${CARGO_HOME:-$HOME/.cargo}/env"
    (cd "$repo" && cargo build --release --locked -p turaword-account-server)
    binary="$repo/target/release/turaword-account-server"
fi

restart=0
if [ -n "$binary" ]; then
    step "Installing the binary"
    if ! cmp -s "$binary" /usr/local/bin/turaword-account-server; then
        install -o root -g root -m 755 "$binary" /usr/local/bin/turaword-account-server.new
        mv /usr/local/bin/turaword-account-server.new /usr/local/bin/turaword-account-server
        restart=1
    fi
fi
install -o root -g root -m 755 "$here/turaword-admin" /usr/local/bin/turaword-admin
install -o root -g root -m 755 "$here/backup.sh" /usr/local/sbin/turaword-backup

step "Setting up the database"
install -d -o root -g turaword -m 750 "$env_dir"
if [ -f "$env_file" ]; then
    # Kept from the last run: the role's password is the one in the file.
    password="$(sed -n "s#^TURAWORD_DATABASE_URL=postgres://$role:\\([^@]*\\)@.*#\\1#p" "$env_file" | head -n 1)"
    [ -n "$password" ] || die "$env_file has no TURAWORD_DATABASE_URL for the role $role; fix or move it away and run again"
else
    # Hex: nothing in it needs escaping in a URL or in SQL.
    password="$(openssl rand -hex 32)"
fi
case "$password" in
    *[!0-9a-f]*) die "the password in $env_file is not one this script made; set the role's password by hand" ;;
esac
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
if [ "$(runuser -u postgres -- psql -X -tAc "SELECT 1 FROM pg_database WHERE datname = '$db'" -d postgres)" != "1" ]; then
    runuser -u postgres -- createdb --owner="$role" "$db"
fi

if [ ! -f "$env_file" ]; then
    umask 027
    tmp="$(mktemp "$env_dir/.account-server.env.XXXXXX")"
    {
        echo "# TuraWord account server settings (install.sh). Keep this file private: it holds the database password."
        echo "TURAWORD_DATABASE_URL=postgres://$role:$password@127.0.0.1:5432/$db"
        echo "TURAWORD_ACCOUNT_LISTEN=127.0.0.1:8787"
        echo "# invite (sign-up with an invite code), open or closed"
        echo "TURAWORD_SIGNUP=invite"
    } > "$tmp"
    chown root:turaword "$tmp"
    chmod 640 "$tmp"
    mv "$tmp" "$env_file"
    umask 022
fi
unset password
chown root:turaword "$env_file"
chmod 640 "$env_file"

step "Installing the services"
install -o root -g root -m 644 "$here/turaword-account-server.service" /etc/systemd/system/turaword-account-server.service
install -o root -g root -m 644 "$here/turaword-backup.service" /etc/systemd/system/turaword-backup.service
install -o root -g root -m 644 "$here/turaword-backup.timer" /etc/systemd/system/turaword-backup.timer
systemctl daemon-reload
systemctl enable turaword-account-server.service turaword-backup.timer
systemctl start turaword-backup.timer
if [ "$restart" -eq 1 ]; then
    systemctl restart turaword-account-server.service
else
    systemctl start turaword-account-server.service
fi

step "Configuring Caddy for https://$domain"
sed "s/DOMAIN/$domain/g" "$here/Caddyfile.template" > /etc/caddy/turaword.caddy
chmod 644 /etc/caddy/turaword.caddy
install -d -o caddy -g caddy -m 755 /var/log/caddy
if ! grep -qs '^import /etc/caddy/turaword.caddy' /etc/caddy/Caddyfile; then
    if [ ! -s /etc/caddy/Caddyfile ] || grep -qs 'The Caddyfile is an easy way to configure' /etc/caddy/Caddyfile; then
        # The package's sample site: replaced.
        [ -f /etc/caddy/Caddyfile ] && cp /etc/caddy/Caddyfile /etc/caddy/Caddyfile.dist
        echo 'import /etc/caddy/turaword.caddy' > /etc/caddy/Caddyfile
    else
        cp /etc/caddy/Caddyfile "/etc/caddy/Caddyfile.before-turaword"
        printf '\nimport /etc/caddy/turaword.caddy\n' >> /etc/caddy/Caddyfile
        echo "Added an import line to your existing /etc/caddy/Caddyfile (a copy is in Caddyfile.before-turaword)."
    fi
fi
caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile >/dev/null
systemctl enable caddy
systemctl reload caddy 2>/dev/null || systemctl restart caddy
if command -v ufw >/dev/null && ufw status | grep -q '^Status: active'; then
    ufw allow 80/tcp >/dev/null
    ufw allow 443/tcp >/dev/null
fi

step "Waiting for the account server"
ok=0
for _ in $(seq 1 30); do
    if curl -fsS http://127.0.0.1:8787/healthz >/dev/null 2>&1; then
        ok=1
        break
    fi
    sleep 1
done
if [ "$ok" -ne 1 ]; then
    journalctl -u turaword-account-server -n 30 --no-pager >&2 || true
    die "the account server didn't answer on 127.0.0.1:8787 (see the log above)"
fi
echo "The account server answers."

step "The first superadmin"
if turaword-admin user list | grep -qiF " $admin_email ("; then
    echo "$admin_email already has an account. To make it the superadmin: sudo turaword-admin superadmin grant --email $admin_email"
elif [ -t 0 ]; then
    turaword-admin superadmin create --email "$admin_email"
elif [ -r /dev/tty ]; then
    turaword-admin superadmin create --email "$admin_email" </dev/tty
else
    echo "No terminal to ask for the password. Create the superadmin yourself:"
    echo "  sudo turaword-admin superadmin create --email $admin_email"
fi

cat <<NEXT

Done. The Tura account server (TuraWord and TuraPPT) is at https://$domain

Next steps:
  1. Open https://$domain : the landing page, with Sign in and Sign up. Sign in with
     $admin_email and open Admin to manage accounts, roles, app access and invites.
  2. In TuraWord: File > Options > General > Account server: https://$domain; in TuraPPT:
     Preferences > Account server (or set TURAWORD_ACCOUNT_SERVER / TURA_ACCOUNT_SERVER for
     everyone, e.g. in your installers).
  3. Invite codes can also be made in TuraWord (File > Account > Invites and users) or here:
       sudo turaword-admin invite create --uses 1 --expires 7d --label "Name of the person"
     The code is printed once; send it to the person, who enters it in Create account.
  4. Other commands: sudo turaword-admin --help
  5. Backups run nightly to /var/backups/turaword (sudo systemctl list-timers turaword-backup.timer);
     copy them off this machine too.

If https://$domain doesn't answer yet, check that its DNS record points to this machine and that
ports 80 and 443 are open; Caddy keeps retrying the certificate (journalctl -u caddy).
NEXT
