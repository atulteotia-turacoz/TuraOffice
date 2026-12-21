#!/bin/sh
# Starts the TuraOffice server on this computer (http://127.0.0.1:8787 by default): the landing
# page, sign-in and sign-up, the API, the installers and the browser versions.
#
# The database URL is read from ~/.config/turaoffice/server.env (override the path with
# TURAOFFICE_ENV; the old ~/.config/turaword/account-server.env is used when that file doesn't
# exist), a file outside the repository that only you can read:
#
#   mkdir -p ~/.config/turaoffice
#   printf 'TURAOFFICE_DATABASE_URL=postgres://USER:PASSWORD@localhost:5432/TuraWord\n' > ~/.config/turaoffice/server.env
#   chmod 600 ~/.config/turaoffice/server.env
#
# A password with @, :, / or % in it must be percent-encoded in the URL (@ is %40).
#
# Installers in dist/ at the top of the checkout (turaword-*, turappt-*) are offered to signed-in
# users who may use that app (TURAOFFICE_DOWNLOADS_DIR names another folder). Browser versions in
# dist/web/<app id>/index.html are served at /app/<app id>/ (TURAOFFICE_WEB_DIR names another
# folder). Extra arguments are passed to the server (for example --listen 127.0.0.1:9000). See
# docs/account-server.md.
set -eu

env_file="${TURAOFFICE_ENV:-$HOME/.config/turaoffice/server.env}"
if [ ! -f "$env_file" ] && [ -z "${TURAOFFICE_ENV:-}" ] && [ -f "$HOME/.config/turaword/account-server.env" ]; then
    env_file="$HOME/.config/turaword/account-server.env"
fi
if [ ! -f "$env_file" ]; then
    echo "No $env_file: put TURAOFFICE_DATABASE_URL=postgres://USER:PASSWORD@localhost:5432/TuraWord in it (chmod 600)." >&2
    exit 2
fi

accounts="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$accounts/.." && pwd)"
cd "$accounts"
# --config reads the file itself, so the URL never appears on a command line or in the environment
# of this shell.
downloads="${TURAOFFICE_DOWNLOADS_DIR:-$repo/dist}"
if [ -d "$downloads" ]; then
    set -- --downloads "$downloads" "$@"
fi
web="${TURAOFFICE_WEB_DIR:-$repo/dist/web}"
set -- --web "$web" "$@"
exec cargo run --release -p turaoffice-server -- --config "$env_file" "$@"
