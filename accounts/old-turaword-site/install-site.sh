#!/usr/bin/env bash
# Sets up TuraWord's website on Ubuntu 24.04 or Debian 12, as root: a download page for the
# installers, the installers themselves and the browser version, on HTTPS with Caddy.
#
#   sudo ./install-site.sh --domain turaword.example.com --account-url https://accounts.example.com
#   sudo ./install-site.sh --domain turaword.example.com --from ~/release   # files you copied here
#
# Then it publishes the latest GitHub release (or the files in --from) and turns on an hourly
# check, so each new release appears on the site by itself. Running it again is safe: it keeps
# /etc/turaword/site.env and changes only the settings you pass. See docs/deployment.md.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$here/../.." && pwd)"

domain=""
account_url=""
repo=""
from=""
timer=1

usage() {
    cat <<'USAGE'
usage: sudo ./install-site.sh --domain DOMAIN [options]

  --domain DOMAIN        the site's public name (its DNS A/AAAA record must point here)
  --account-url URL      your account server (https://…), shown to people on the page
  --repo OWNER/NAME      the GitHub repository whose releases to publish
                         (default atulteotia-turacoz/turaword)
  --from DIR             publish the files in DIR instead of downloading a release
  --no-timer             don't check for new releases every hour
USAGE
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --domain) domain="${2:?--domain needs a value}"; shift 2 ;;
        --account-url) account_url="${2:?--account-url needs a value}"; shift 2 ;;
        --repo) repo="${2:?--repo needs a value}"; shift 2 ;;
        --from) from="${2:?--from needs a folder}"; shift 2 ;;
        --no-timer) timer=0; shift ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done

step() { printf '\n==> %s\n' "$*"; }
die() { echo "install-site.sh: $*" >&2; exit 1; }

[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"
[ -n "$domain" ] || { usage >&2; exit 2; }
[[ "$domain" =~ ^[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?$ ]] || die "'$domain' is not a host name"
if [ -n "$account_url" ]; then
    [[ "$account_url" =~ ^https://[A-Za-z0-9.-]+(:[0-9]+)?/?$ ]] || die "--account-url must be https://host"
    account_url="${account_url%/}"
fi
if [ -n "$repo" ]; then
    [[ "$repo" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || die "--repo must be OWNER/NAME"
fi
if [ -n "$from" ]; then from="$(cd "$from" && pwd)" || die "$from is not a folder"; fi

step "Installing packages (Caddy, curl, jq, unzip)"
export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get install -y -q curl ca-certificates jq unzip debian-keyring debian-archive-keyring apt-transport-https gnupg
if ! command -v caddy >/dev/null; then
    if ! apt-get install -y -q caddy; then
        # Not in this release's archive: Caddy's own repository.
        curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/gpg.key' | gpg --dearmor --yes -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
        curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt' > /etc/apt/sources.list.d/caddy-stable.list
        apt-get update -q
        apt-get install -y -q caddy
    fi
fi

step "Installing the page template and the update command"
share=/usr/local/share/turaword-site
install -d -m 755 "$share"
install -m 644 "$here/index.html.in" "$here/style.css" "$share/"
install -m 644 "$repo_root/assets/app-icon/wordcraft.svg" "$share/logo.svg"
install -m 644 "$repo_root/assets/app-icon/wordcraft.ico" "$share/favicon.ico"
install -m 755 "$here/turaword-site-update" /usr/local/sbin/turaword-site-update
install -d -m 755 /var/www/turaword

step "Settings in /etc/turaword/site.env"
install -d -m 755 /etc/turaword
env_file=/etc/turaword/site.env
if [ ! -f "$env_file" ]; then
    cat > "$env_file" <<'ENV'
# TuraWord website settings, read by turaword-site-update. After a change run:
#   sudo turaword-site-update --render
# Releases are taken from this GitHub repository.
REPO="atulteotia-turacoz/turaword"
# Your account server, shown on the page (empty: no account section).
ACCOUNT_URL=""
# How many versions to keep under /downloads/.
KEEP=3
# 1 once the installers are signed (Developer ID / Authenticode): hides the "can't check the app" help.
SIGNED=0
# Only for a private repository, or to avoid GitHub's rate limit: a fine-grained token with
# read access to the repository's contents. This file is root-only (mode 600).
GITHUB_TOKEN=""
ENV
fi
chmod 600 "$env_file"
set_key() {  # key value: replace KEY="…" in the settings file
    local value="${2//\\/\\\\}"; value="${value//|/\\|}"; value="${value//&/\\&}"
    sed -i "s|^$1=.*|$1=\"$value\"|" "$env_file"
}
[ -n "$repo" ] && set_key REPO "$repo"
[ -n "$account_url" ] && set_key ACCOUNT_URL "$account_url"

step "Configuring Caddy for https://$domain"
sed "s/DOMAIN/$domain/g" "$here/Caddyfile.template" > /etc/caddy/turaword-site.caddy
chmod 644 /etc/caddy/turaword-site.caddy
install -d -o caddy -g caddy -m 755 /var/log/caddy
if ! grep -qs '^import /etc/caddy/turaword-site.caddy' /etc/caddy/Caddyfile; then
    if [ ! -s /etc/caddy/Caddyfile ] || grep -qs 'The Caddyfile is an easy way to configure' /etc/caddy/Caddyfile; then
        # The package's sample page: replace it.
        [ -f /etc/caddy/Caddyfile ] && cp /etc/caddy/Caddyfile /etc/caddy/Caddyfile.dist
        echo 'import /etc/caddy/turaword-site.caddy' > /etc/caddy/Caddyfile
    else
        cp /etc/caddy/Caddyfile "/etc/caddy/Caddyfile.before-turaword-site"
        printf '\nimport /etc/caddy/turaword-site.caddy\n' >> /etc/caddy/Caddyfile
        echo "Added an import line to your existing /etc/caddy/Caddyfile (a copy is in Caddyfile.before-turaword-site)."
    fi
fi
caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile >/dev/null
systemctl enable caddy
systemctl reload caddy 2>/dev/null || systemctl restart caddy

step "Publishing TuraWord"
if [ -n "$from" ]; then
    /usr/local/sbin/turaword-site-update --from "$from"
elif ! /usr/local/sbin/turaword-site-update; then
    echo "No release could be published yet; the page says so. Publish one later with:"
    echo "  sudo turaword-site-update            (the latest GitHub release)"
    echo "  sudo turaword-site-update --from DIR (files you copied here)"
    /usr/local/sbin/turaword-site-update --render
fi

if [ "$timer" = 1 ]; then
    step "Checking for new releases every hour"
    install -m 644 "$here/turaword-site-update.service" "$here/turaword-site-update.timer" /etc/systemd/system/
    systemctl daemon-reload
    systemctl enable --now turaword-site-update.timer
fi

cat <<DONE

TuraWord's site is set up.
  Page:       https://$domain/
  Downloads:  https://$domain/downloads/latest/
  Browser:    https://$domain/app/   (when the release has wordcraft-web-<version>.zip)

If the page doesn't load over HTTPS yet, check that $domain points here and that ports 80 and
443 are open; Caddy keeps retrying the certificate (journalctl -u caddy).
DONE
