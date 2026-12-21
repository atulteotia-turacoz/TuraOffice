#!/bin/sh
# Starts the Tura account server (TuraWord and TuraPPT, and the website) on this computer
# (http://127.0.0.1:8787 by default). Installers in dist/ (turaword-*, turappt-*) are offered on the
# website to signed-in users who may use that app; TURAWORD_DOWNLOADS_DIR names another folder.
#
# The database URL is read from ~/.config/turaword/account-server.env (override the path with
# TURAWORD_ACCOUNT_ENV), a file outside the repository that only you can read:
#
#   mkdir -p ~/.config/turaword
#   printf 'TURAWORD_DATABASE_URL=postgres://USER:PASSWORD@localhost:5432/TuraWord\n' > ~/.config/turaword/account-server.env
#   chmod 600 ~/.config/turaword/account-server.env
#
# A password with @, :, / or % in it must be percent-encoded in the URL (@ is %40).
# Extra arguments are passed to the server (for example --listen 127.0.0.1:9000). See
# docs/account-server.md.
set -eu

env_file="${TURAWORD_ACCOUNT_ENV:-$HOME/.config/turaword/account-server.env}"
if [ ! -f "$env_file" ]; then
    echo "No $env_file: put TURAWORD_DATABASE_URL=postgres://USER:PASSWORD@localhost:5432/TuraWord in it (chmod 600)." >&2
    exit 2
fi

repo="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$repo"
# --config reads the file itself, so the URL never appears on a command line or in the environment
# of this shell.
downloads="${TURAWORD_DOWNLOADS_DIR:-$repo/dist}"
if [ -d "$downloads" ]; then
    set -- --downloads "$downloads" "$@"
fi
exec cargo run --release -p turaword-account-server -- --config "$env_file" "$@"
