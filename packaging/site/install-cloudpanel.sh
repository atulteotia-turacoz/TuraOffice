#!/usr/bin/env bash
# Sets up TuraWord's download page on a CloudPanel site (or any control panel whose nginx serves
# a folder), as root. Unlike install-site.sh it installs no web server: the panel's nginx keeps
# serving the site, and this only fills its folder.
#
#   sudo ./install-cloudpanel.sh --site-root /home/SITE-USER/htdocs/turaword.example.com
#   sudo ./install-cloudpanel.sh --site-root … --account-url https://accounts.example.com \
#        --account-downloads /var/lib/turaword/downloads
#
# It installs the page template and turaword-site-update, writes /etc/turaword/site.env,
# publishes the latest GitHub release (or the files in --from), and turns on an hourly check, so
# each new release appears on the site by itself. Running it again is safe. See docs/deployment.md.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$here/../.." && pwd)"

site_root=""
owner=""
account_url=""
account_downloads=""
repo=""
from=""
timer=1

usage() {
    cat <<'USAGE'
usage: sudo ./install-cloudpanel.sh --site-root DIR [options]

  --site-root DIR          the site's folder, e.g. /home/SITE-USER/htdocs/turaword.example.com
  --owner USER             who owns the published files (default: the folder's owner)
  --account-url URL        your account server (https://…), shown to people on the page
  --account-downloads DIR  also keep the newest installers in DIR, for the account server's own
                           download page (its TURAWORD_DOWNLOADS_DIR)
  --repo OWNER/NAME        the GitHub repository whose releases to publish
                           (default atulteotia-turacoz/turaword)
  --from DIR               publish the files in DIR instead of downloading a release
  --no-timer               don't check for new releases every hour
USAGE
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --site-root) site_root="${2:?--site-root needs a folder}"; shift 2 ;;
        --owner) owner="${2:?--owner needs a user}"; shift 2 ;;
        --account-url) account_url="${2:?--account-url needs a value}"; shift 2 ;;
        --account-downloads) account_downloads="${2:?--account-downloads needs a folder}"; shift 2 ;;
        --repo) repo="${2:?--repo needs a value}"; shift 2 ;;
        --from) from="${2:?--from needs a folder}"; shift 2 ;;
        --no-timer) timer=0; shift ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done

step() { printf '\n==> %s\n' "$*"; }
die() { echo "install-cloudpanel.sh: $*" >&2; exit 1; }

[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"
[ -n "$site_root" ] || { usage >&2; exit 2; }
[ -d "$site_root" ] || die "$site_root is not a folder (make the site in CloudPanel first)"
site_root="$(cd "$site_root" && pwd)"
[ "$site_root" != / ] || die "--site-root can't be /"
[ -n "$owner" ] || owner="$(stat -c %U -- "$site_root")"
id -u -- "$owner" >/dev/null 2>&1 || die "'$owner' is not a user here"
[ "$owner" != root ] || echo "note: $site_root belongs to root; the published files will too."
if [ -n "$account_url" ]; then
    [[ "$account_url" =~ ^https://[A-Za-z0-9.-]+(:[0-9]+)?/?$ ]] || die "--account-url must be https://host"
    account_url="${account_url%/}"
fi
if [ -n "$account_downloads" ]; then
    case "$account_downloads" in /?*) ;; *) die "--account-downloads must be an absolute path" ;; esac
    case "$account_downloads/" in "$site_root"/*) die "--account-downloads must be outside the site's folder" ;; esac
fi
if [ -n "$repo" ]; then
    [[ "$repo" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || die "--repo must be OWNER/NAME"
fi
if [ -n "$from" ]; then from="$(cd "$from" && pwd)" || die "$from is not a folder"; fi

step "Installing packages (curl, jq, unzip, brotli)"
export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get install -y -q curl ca-certificates jq unzip brotli

step "Installing the page template and the update command"
share=/usr/local/share/turaword-site
install -d -m 755 "$share"
install -m 644 "$here/index.html.in" "$here/style.css" "$share/"
install -m 644 "$repo_root/assets/app-icon/wordcraft.svg" "$share/logo.svg"
install -m 644 "$repo_root/assets/app-icon/wordcraft.ico" "$share/favicon.ico"
install -m 755 "$here/turaword-site-update" /usr/local/sbin/turaword-site-update

step "Settings in /etc/turaword/site.env"
install -d -m 755 /etc/turaword
env_file=/etc/turaword/site.env
if [ ! -f "$env_file" ]; then
    cat > "$env_file" <<'ENV'
# TuraWord website settings, read by turaword-site-update. After a change run:
#   sudo turaword-site-update --render
# Releases are taken from this GitHub repository.
REPO="atulteotia-turacoz/turaword"
# The site's folder, and the user who owns what is published there.
WEB_ROOT=""
OWNER=""
# Your account server, shown on the page (empty: no account section).
ACCOUNT_URL=""
# A folder that also gets the newest installers, for the account server's download page
# (its TURAWORD_DOWNLOADS_DIR). Empty: none.
FLAT_DIR=""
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
set_key() {  # key value: set KEY="value" in the settings file, adding the line if it is missing
    local value="$2"
    if grep -q "^$1=" "$env_file"; then
        value="${value//\\/\\\\}"; value="${value//|/\\|}"; value="${value//&/\\&}"
        sed -i "s|^$1=.*|$1=\"$value\"|" "$env_file"
    else
        printf '%s="%s"\n' "$1" "$value" >> "$env_file"
    fi
}
set_key WEB_ROOT "$site_root"
set_key OWNER "$owner"
[ -n "$repo" ] && set_key REPO "$repo"
[ -n "$account_url" ] && set_key ACCOUNT_URL "$account_url"
[ -n "$account_downloads" ] && set_key FLAT_DIR "$account_downloads"

step "Keeping what is already in $site_root"
if [ -f "$site_root/index.html" ] && ! grep -q 'turaword-site-update renders it' "$site_root/index.html"; then
    # Kept outside the site's folder, so it is not served.
    install -d -m 700 /var/lib/turaword-site
    backup="/var/lib/turaword-site/index.html.before-turaword"
    [ -e "$backup" ] || cp -p -- "$site_root/index.html" "$backup"
    echo "Your index.html is saved as $backup; the download page replaces it."
fi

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
    # The site lives under /home, which the unit otherwise hides: allow exactly its folder (and the
    # account server's downloads folder).
    install -d -m 755 /etc/systemd/system/turaword-site-update.service.d
    {
        echo "# Written by install-cloudpanel.sh: the site's folder is under /home."
        echo "[Service]"
        echo "ProtectHome=false"
        echo "ReadWritePaths="
        printf 'ReadWritePaths=%s' "$site_root"
        [ -n "$account_downloads" ] && printf ' %s' "$account_downloads"
        echo
    } > /etc/systemd/system/turaword-site-update.service.d/paths.conf
    systemctl daemon-reload
    systemctl enable --now turaword-site-update.timer
fi

cat <<DONE

TuraWord's download page is in $site_root (owned by $owner).

Two settings for the site's vhost in CloudPanel (Sites › your site › Vhost), above the existing
"location ~* ^.+\\.(css|js|…)" block, then save:

  location ^~ /downloads/ {
    autoindex on;
    location ~ ^/downloads/[0-9][^/]*/ {
      add_header Cache-Control "public, max-age=31536000, immutable" always;
    }
    add_header Cache-Control "no-cache" always;
  }
  location = /index.html {
    add_header Cache-Control "no-cache" always;
  }

The first lists every kept version at /downloads/ and lets browsers keep a version's files; the
second makes visitors see a new release's page at once. Check with:
  curl -sI https://YOUR-SITE/downloads/latest/ | head -1
DONE
if [ -n "$account_downloads" ]; then
    cat <<DONE

The account server's download page: set TURAWORD_DOWNLOADS_DIR="$account_downloads" in
/etc/turaword/account-server.env and run: sudo systemctl restart turaword-account-server
DONE
fi
