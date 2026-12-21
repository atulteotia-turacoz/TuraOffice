#!/usr/bin/env bash
# Dumps the turaword database to /var/backups/turaword (custom format, for pg_restore) and keeps
# the last KEEP_DAYS days. Run by turaword-backup.timer every night; run it by hand any time:
#
#   sudo /usr/local/sbin/turaword-backup
#
# Copy the dumps off the machine too: a backup on the same disk doesn't survive losing the disk.
set -euo pipefail

dir="${TURAWORD_BACKUP_DIR:-/var/backups/turaword}"
keep_days="${KEEP_DAYS:-14}"
db="${TURAWORD_DB:-turaword}"

if [ "$(id -u)" -ne 0 ]; then
    echo "turaword-backup: run it as root" >&2
    exit 1
fi

umask 077
install -d -m 700 -o postgres -g postgres "$dir"
stamp="$(date -u +%Y%m%d-%H%M%S)"
tmp="$dir/.turaword-$stamp.dump.partial"
out="$dir/turaword-$stamp.dump"
# pg_dump runs as postgres over the local socket: no password is needed or written anywhere.
runuser -u postgres -- pg_dump --format=custom --file="$tmp" "$db"
mv "$tmp" "$out"
find "$dir" -maxdepth 1 -name 'turaword-*.dump' -type f -mtime +"$keep_days" -delete
find "$dir" -maxdepth 1 -name '.turaword-*.dump.partial' -type f -mmin +600 -delete
echo "turaword-backup: wrote $out"
