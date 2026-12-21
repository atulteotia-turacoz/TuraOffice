#!/usr/bin/env bash
# Dumps the TuraOffice account database (the database named in /etc/turaoffice/server.env, `TuraWord`
# on a standard install) to /var/backups/turaoffice (custom format, for pg_restore) and keeps the
# last KEEP_DAYS days. Run by turaoffice-backup.timer every night; run it by hand any time:
#
#   sudo /usr/local/sbin/turaoffice-backup
#
# Copy the dumps off the machine too: a backup on the same disk doesn't survive losing the disk.
set -euo pipefail

env_file="${TURAOFFICE_ENV:-/etc/turaoffice/server.env}"
dir="${TURAOFFICE_BACKUP_DIR:-/var/backups/turaoffice}"
keep_days="${KEEP_DAYS:-14}"

if [ "$(id -u)" -ne 0 ]; then
    echo "turaoffice-backup: run it as root" >&2
    exit 1
fi

# The database's name from the URL in the settings (never the password), unless TURAOFFICE_DB says.
db="${TURAOFFICE_DB:-}"
if [ -z "$db" ] && [ -r "$env_file" ]; then
    db="$(sed -nE "s#^(TURAOFFICE|TURAWORD)_DATABASE_URL=[\"']?postgres(ql)?://[^/]*/([^?\"']+).*#\\3#p" "$env_file" | head -n 1)"
fi
db="${db:-TuraWord}"

umask 077
install -d -m 700 -o postgres -g postgres "$dir"
stamp="$(date -u +%Y%m%d-%H%M%S)"
tmp="$dir/.turaoffice-$stamp.dump.partial"
out="$dir/turaoffice-$stamp.dump"
# pg_dump runs as postgres over the local socket: no password is needed or written anywhere.
runuser -u postgres -- pg_dump --format=custom --file="$tmp" --dbname="$db"
mv "$tmp" "$out"
find "$dir" -maxdepth 1 -name 'turaoffice-*.dump' -type f -mtime +"$keep_days" -delete
find "$dir" -maxdepth 1 -name '.turaoffice-*.dump.partial' -type f -mmin +600 -delete
echo "turaoffice-backup: wrote $out (database $db)"
