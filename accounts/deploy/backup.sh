#!/usr/bin/env bash
# Dumps the TuraOffice account database (the database named in /etc/turaoffice/server.env, `TuraWord`
# on a standard install) to /var/backups/turaoffice (custom format, for pg_restore), then archives
# the shared documents' files (TURAOFFICE_DOCUMENTS_DIR, /var/lib/turaoffice/documents) beside it,
# and keeps the last KEEP_DAYS days of both. The files are archived after the dump, so every version
# the dump lists is in the archive. Run by turaoffice-backup.timer every night; run it by hand any time:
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

# The documents folder from the settings, unless TURAOFFICE_DOCUMENTS says.
docs="${TURAOFFICE_DOCUMENTS:-}"
if [ -z "$docs" ] && [ -r "$env_file" ]; then
    docs="$(sed -nE "s#^TURAOFFICE_DOCUMENTS_DIR=[\"']?([^\"']+)[\"']?\$#\\1#p" "$env_file" | head -n 1)"
fi
docs="${docs:-/var/lib/turaoffice/documents}"

umask 077
install -d -m 700 -o postgres -g postgres "$dir"
stamp="$(date -u +%Y%m%d-%H%M%S)"
tmp="$dir/.turaoffice-$stamp.dump.partial"
out="$dir/turaoffice-$stamp.dump"
# pg_dump runs as postgres over the local socket: no password is needed or written anywhere.
runuser -u postgres -- pg_dump --format=custom --file="$tmp" --dbname="$db"
mv "$tmp" "$out"
echo "turaoffice-backup: wrote $out (database $db)"

# The shared documents' files (already compressed .docx/.pptx: a plain tar).
if [ -d "$docs" ]; then
    docs_tmp="$dir/.turaoffice-documents-$stamp.tar.partial"
    docs_out="$dir/turaoffice-documents-$stamp.tar"
    tar --create --file="$docs_tmp" --directory="$(dirname "$docs")" --exclude='.tmp-*' "$(basename "$docs")"
    mv "$docs_tmp" "$docs_out"
    echo "turaoffice-backup: wrote $docs_out ($docs)"
fi

find "$dir" -maxdepth 1 \( -name 'turaoffice-*.dump' -o -name 'turaoffice-documents-*.tar' \) -type f -mtime +"$keep_days" -delete
find "$dir" -maxdepth 1 \( -name '.turaoffice-*.dump.partial' -o -name '.turaoffice-documents-*.tar.partial' \) -type f -mmin +600 -delete
