# Hosting the account server on a Linux VPS

These files put `turaword-account-server` on a fresh Ubuntu 24.04 or Debian 12 machine behind
HTTPS, with PostgreSQL on the same machine, nightly backups and the first administrator. See
[docs/account-server.md](../../../docs/account-server.md) for what the server does.

| File | What it is |
|---|---|
| `install.sh` | Sets everything up; safe to run again |
| `turaword-account-server.service` | The systemd service (user `turaword`, sandboxed) |
| `Caddyfile.template` | The HTTPS site; Caddy gets the certificate on its own |
| `turaword-admin` | `sudo turaword-admin …` runs the server's command line with its settings |
| `backup.sh`, `turaword-backup.service`, `turaword-backup.timer` | A nightly `pg_dump`, kept 14 days |

## A fresh server, step by step

1. **A machine.** Any small VPS with Ubuntu 24.04 or Debian 12 (1 GB of memory is plenty for a
   prebuilt binary; building on it needs about 2 GB, or add swap). Ports 80 and 443 open to the
   internet, SSH for you.
2. **DNS.** Make an `A` record (and `AAAA` for IPv6) for a name such as `accounts.example.com`
   pointing at the machine's address. Wait until `dig +short accounts.example.com` shows it:
   Caddy needs it to get the certificate.
3. **The files.** Copy this repository (or just this folder and a binary) to the machine:

   ```sh
   git clone <your TuraWord repository> turaword && cd turaword/packaging/account-server/deploy
   ```

   A binary must be built for Linux on the machine's architecture (see *Building a Linux binary*).
4. **Install**, as root:

   ```sh
   sudo ./install.sh --domain accounts.example.com --admin-email you@example.com --binary /path/to/turaword-account-server
   # or build it on the machine from the checkout:
   sudo ./install.sh --domain accounts.example.com --admin-email you@example.com --build
   ```

   It installs PostgreSQL and Caddy, creates the `turaword` user, the `turaword` database and a
   role with a random password that goes only into `/etc/turaword/account-server.env`
   (`root:turaword`, mode 640; it is never printed), installs the binary to
   `/usr/local/bin/turaword-account-server`, starts the service and the HTTPS site, waits for
   `/healthz`, and finally asks you (on the terminal, without echo) for the first administrator's
   password.
5. **The app.** In TuraWord set File › Options › General › Account server to
   `https://accounts.example.com` (or set `TURAWORD_ACCOUNT_SERVER` for everyone in your
   installer). Sign in with the administrator's email.
6. **Invite people.** In File › Account › Invites and users, or on the server:

   ```sh
   sudo turaword-admin invite create --uses 1 --expires 7d --label "Ada"
   ```

   The code (`TURA-XXXX-XXXX-XXXX-XXXX`) is shown once. The person enters it in TuraWord's
   Create account dialog.

## Everyday commands

```sh
sudo turaword-admin invite list
sudo turaword-admin invite revoke 12
sudo turaword-admin user list
sudo turaword-admin user disable --email someone@example.com
sudo turaword-admin user reset-password --email someone@example.com   # asks for the new password
sudo turaword-admin admin grant --email colleague@example.com
sudo systemctl status turaword-account-server
sudo journalctl -u turaword-account-server -f
```

Sign-up is by invite. To change it, edit `TURAWORD_SIGNUP` (`invite`, `open` or `closed`) in
`/etc/turaword/account-server.env` and `sudo systemctl restart turaword-account-server`.

## Updating the server

Copy the new binary to the machine and run the installer again with it (it keeps the database,
its password and the settings, replaces the binary and restarts the service), or by hand:

```sh
sudo install -m 755 turaword-account-server /usr/local/bin/turaword-account-server
sudo systemctl restart turaword-account-server
```

With a checkout on the machine: `git pull`, then `sudo ./install.sh … --build`. New database
migrations are applied when the server starts.

## Backups and restore

`turaword-backup.timer` runs `/usr/local/sbin/turaword-backup` every night at about 03:15: a
`pg_dump` in custom format to `/var/backups/turaword/turaword-YYYYMMDD-HHMMSS.dump` (readable by
root and postgres only), deleting dumps older than 14 days (`KEEP_DAYS`). Run it any time with
`sudo turaword-backup`. Without systemd timers, a cron line does the same:

```
15 3 * * * root /usr/local/sbin/turaword-backup
```

Copy the dumps off the machine (for example `rsync` or `restic` to other storage): a backup on
the same disk is lost with the disk.

To restore a dump (this replaces the accounts with the dump's):

```sh
sudo systemctl stop turaword-account-server
sudo runuser -u postgres -- pg_restore --clean --if-exists --no-owner --role=turaword -d turaword /var/backups/turaword/turaword-YYYYMMDD-HHMMSS.dump
sudo systemctl start turaword-account-server
```

On a new machine, run `install.sh` first (it makes the empty database and role), then restore.

## Building a Linux binary

- On the server: `install.sh --build` installs rustup and runs
  `cargo build --release --locked -p turaword-account-server` in the checkout.
- On another Linux machine of the same architecture: the same `cargo build` command; copy
  `target/release/turaword-account-server`.
- From a Mac, with [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) (Zig installed):
  `rustup target add x86_64-unknown-linux-gnu` then
  `cargo zigbuild --release -p turaword-account-server --target x86_64-unknown-linux-gnu.2.36`
  (glibc 2.36 runs on Debian 12 and Ubuntu 24.04; use `aarch64-unknown-linux-gnu` for ARM
  machines). [cross](https://github.com/cross-rs/cross) works too, with Docker.

## What the files assume

- The server listens on `127.0.0.1:8787`; only Caddy is public.
- PostgreSQL runs on the same machine and the server reaches it over `127.0.0.1` with a password
  (the distribution's default `pg_hba.conf` allows that).
- The `turaword-admin` wrapper runs the command line as the `turaword` user, which can read the
  settings file through its group.
