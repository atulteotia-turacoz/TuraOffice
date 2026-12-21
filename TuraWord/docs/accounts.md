# Signing in to TuraWord

The desktop app works only after sign-in. Accounts live on the TuraOffice server
(`turaoffice-server`, [../../docs/account-server.md](../../docs/account-server.md)); the app never
talks to a database.

## The sign-in screen

TuraWord opens on a full-window sign-in screen: the name, Email, Password, Sign in, the account
server's address with Change server…, Create an account (opens the server's `/signup` page in the
browser) and Quit. No document, menu command, shortcut or control-channel command that touches a
document runs until it opens; the account's own commands (`account.*`), the account server setting
(`account.server`) and Quit do. Files named on the command line or sent by the Finder open once it
opens.

It opens for an account the server lets use TuraWord (`turaword` among the account's apps, not
disabled). A wrong password, an account without TuraWord and a disabled account each get their own
message on the screen.

## Seven days offline

Each time the server confirms the account (a sign-in, the check at start-up, and a check every 6
hours while the app is open) the app keeps the time beside the session token in the operating
system's keychain (macOS Keychain, Windows Credential Manager, the Secret Service), never in the
settings file. When the server can't be reached (no connection, a timeout, a server error), the app
keeps working until 7 × 24 hours after that time, with a line on the status bar: "Offline — signed
in as … Connect within N days to keep using TuraWord." After that, or if the recorded time is later
than the computer's clock, the sign-in screen stays with "Connect to the internet to sign in to
TuraWord. The last check was more than 7 days ago." A session kept by an older TuraWord (the token
alone) needs the server once before it counts.

## When the server refuses while TuraWord is open

If a check finds the session ended, TuraWord taken from the account or the account disabled (or the
offline days run out while it is open), nothing is discarded: the documents stay on screen, editing
stops, and a dialog explains why and offers Save all and quit, which asks Save / Don't Save / Cancel
for each document with unsaved changes (Save As for a new one) before quitting. A check that can't
reach the server changes nothing beyond the 7-day rule.

Sign out asks about unsaved changes first, closes the documents and returns to the sign-in screen.

## The server address

`https://turaoffice.turacoz.com` unless one of these says otherwise, first wins:

1. `TURAWORD_ACCOUNT_SERVER` (or the former `WORDCRAFT_ACCOUNT_SERVER`, else `TURA_ACCOUNT_SERVER`,
   the variable every TuraOffice app reads) in the environment;
2. File › Options › General › Account server (also Change server… on the sign-in screen, and the
   `account.server` command).

`https://` is required, except `http://` to this computer (for an account server run locally, see
`accounts/run-local.sh`). TuraWord has no organization policy file yet, so nothing locks the address.

## Automation

`account.status` reports `access`: `{"state": "checking"}`, `{"state": "granted"}`,
`{"state": "offline", "daysLeft", "email"}` or `{"state": "blocked", "reason", "reasonKind"}` with
`reasonKind` one of `noSession`, `sessionEnded`, `noAccess`, `disabled`, `neverVerified`,
`offlineTooLong`. `account.signIn` through the control channel opens the gate as the screen does.
While the gate is closed the control channel refuses `engine.execute` for other commands and
`document.inspect`, `ui.render` and `ui.clickText`; input and screenshots reach the sign-in screen.

## What is not gated

The gate is set by the desktop binary (`apps/turaword`) in code; no setting, environment variable or
command-line flag turns it off. `turaword-cli` (including `mcp`), the co-authoring server and
embedders of the window crate (tests, `ui_shot`) don't ask for it. The browser version
(`apps/turaword-web`) doesn't either: the TuraOffice server serves it only to signed-in accounts
that may use TuraWord (`/app/turaword/`).
