# Shared documents on the TuraOffice server

A TuraWord document, TuraPPT presentation or TuraExcel workbook can live on the TuraOffice server
instead of only on one computer. Its owner shares it with a link, with named TuraOffice accounts
(by email), or both, each as a viewer or an editor; people open it from the desktop apps or the
browser versions. Only one person edits at a time (an edit lock), every save is kept as a version,
and an earlier version can be restored.

This file is the contract between the server (`accounts/`) and the apps (`TuraWord/`, `TuraPPT/`,
`TuraExcel/`). Change it first when the API changes.

## What is stored

- **Document**: `id` (22-character random URL-safe text, not guessable), `app` (`turaword`,
  `turappt` or `turaexcel`), `name` (file name with extension, 1–200 characters, no `/` `\` or
  control characters), owner, created and updated times, `version` (the current version number,
  from 1). TuraWord stores `.docx`; TuraPPT stores `.pptx`; TuraExcel stores `.xlsx`. The server
  keeps the bytes as sent and does not read them.
- **Versions**: every save adds one: number, size, SHA-256, author, time. Kept for ever in this
  first release (deleting a document deletes its versions). Bytes live on disk under
  `TURAOFFICE_DOCUMENTS_DIR` (default `/var/lib/turaoffice/documents`, one folder per document,
  one file per version, written to a temporary file and renamed); metadata lives in PostgreSQL.
- **Shares**: a document's other accounts and their role, `viewer` or `editor`. The owner is
  always an editor. Only accounts that may use the document's app can be added.
- **Link** (`/d/<id>`, migration 10): what it gives besides the named people.
  - `scope`: `people` (only the people it is shared with by name; the link is no use to anyone
    else), `org` (every account on this server that may use the document's app and has the link),
    or `anyone` (also people without an account: a page with the name and a Download, view only;
    signed-in people get the same as `org`). `anyone` needs the organisation setting
    `anyone_links`, off by default; while it is off, such a link works like `org`.
  - `role`: what people who come through the link may do, `viewer` or `editor`. Someone named
    keeps their own role whatever the link says.
  - `expires_at`: optional end (Unix seconds, at most a year ahead). After it the link gives
    nothing; the named people keep their access.
  - New documents get `org` + `editor` unless the upload asks otherwise; documents uploaded
    before migration 10 keep `people`.
  - People who open the link are recorded (`via_link`), so the document shows in their "Shared
    with me" and in Manage access while the link works. Setting the scope back to `people`
    forgets them.
- **Organisation settings** (one row, `org_settings`): `anyone_links` (default off) and
  `online_resources` (default on: the apps may offer pictures, icons and diagrams from the
  internet). Set by a superadmin on the Admin page or with `turaoffice-admin settings
  [--anyone-links yes|no] [--online-resources yes|no]`.
- **Edit lock**: at most one per document: holder, a random lock token, expiry. A lock lasts 120
  seconds and the app renews it every 30 seconds while the document is open for editing. An
  expired lock counts as free.

## Who may do what

| Action | Owner | Editor | Viewer |
|---|---|---|---|
| See it in the list, read content and versions | yes | yes | yes |
| Take the edit lock, save, restore a version | yes | yes | no |
| Rename | yes | yes | no |
| Share, change roles, remove people, change the link, stop sharing, delete | yes | no | no |

Superadmins get no special access to other people's documents. A disabled account loses access.
Someone who may not use the app (`apps`) cannot open its documents.

## Authentication

The same as the rest of `/v1`: `Authorization: Bearer TOKEN` (desktop apps). The browser versions
use the website's session cookie instead, and then every request that changes something (POST,
PUT, PATCH, DELETE) must carry header `X-CSRF-Token` with the token from the page's
`<meta name="tura-csrf">`; without it, 403.

## API

JSON unless said otherwise; errors are `{"error": "message", "code"?: "..."}`. Times are Unix
seconds. A document in an answer is:

```json
{"id": "…", "app": "turaword", "name": "Report.docx", "version": 7, "size": 123456,
 "owner": {"name": "…", "email": "…"}, "role": "owner|editor|viewer",
 "created_at": 0, "updated_at": 0, "updated_by": {"name": "…", "email": "…"},
 "lock": null | {"name": "…", "email": "…", "expires_at": 0, "mine": true},
 "link": "https://…/d/<id>",
 "sharing": {"scope": "people|org|anyone", "role": "viewer|editor", "expires_at": null | 0}}
```

`link` starts with `TURAOFFICE_PUBLIC_URL` when it is set (so a link made through an internal
address or `127.0.0.1` still works for everyone); otherwise with the address the request came to
(`X-Forwarded-Host`, `X-Forwarded-Proto`).

```
```

| Method and path | Body / headers | Answer |
|---|---|---|
| `POST /v1/documents?app=&name=[&link=people\|org\|anyone][&link_role=viewer\|editor]` | raw bytes (`application/octet-stream`), at most `TURAOFFICE_MAX_DOCUMENT_MB` (default 200) | 201 `{document}` (version 1, author the caller; link `org`/`editor` by default); 400 bad app/name/empty/link; 403 no access to the app, or `code: "anyone_off"` |
| `GET /v1/documents?app=` | | 200 `{owned: [document], shared: [document]}`, newest first; `app` optional filter |
| `GET /v1/documents/{id}` | | 200 `{document}`; 404 when it doesn't exist or the caller has no access (never 403, so ids can't be probed) |
| `GET /v1/documents/{id}/content?version=` | | 200 bytes, headers `X-Document-Version`, `Content-Disposition: attachment; filename=…`, `Cache-Control: no-store`; default the current version |
| `PUT /v1/documents/{id}/content` | raw bytes; headers `If-Match: <version the save started from>`, `X-Lock-Token: <token>` | 200 `{document}` (new version); 409 `code: "conflict"` with `{document}` when the current version isn't `If-Match`; 423 `code: "locked"` with `{document}` when someone else holds the lock, or `code: "no_lock"` when the caller holds none; 403 viewer |
| `POST /v1/documents/{id}/lock` | | 200 `{lock_token, expires_in, document}`; also when the caller already holds it (same token, renewed); 423 `code: "locked"` with `{document}`; 403 viewer |
| `POST /v1/documents/{id}/lock/renew` | `X-Lock-Token` | 200 `{expires_in}`; 423 `code: "no_lock"` when it expired and someone else took it (the app then stops saving and says so) |
| `DELETE /v1/documents/{id}/lock` | `X-Lock-Token` | 204 (also when already released) |
| `GET /v1/documents/{id}/versions` | | 200 `{versions: [{version, size, sha256, author: {name, email}, created_at}]}`, newest first |
| `POST /v1/documents/{id}/versions/{n}/restore` | `X-Lock-Token` optional | 200 `{document}`: a new version with version n's bytes; 423 when someone else holds the lock |
| `PATCH /v1/documents/{id}` | `{name}` | 200 `{document}`; the extension must stay the same |
| `DELETE /v1/documents/{id}` | | 204, owner only |
| `GET /v1/documents/{id}/shares` | | 200 `{people: [{user_id, name, email, role, via_link}], anyone_links}` (the owner first, role `owner`; then the named people; then those who came through the link, with the link's role); `anyone_links`: whether "Anyone with the link" may be chosen |
| `POST /v1/documents/{id}/shares` | `{email, role}` | 200 `{people}`; 404 `code: "no_account"` no such account; 409 `code: "no_app_access"` that account may not use the app; changing an existing person's role is the same call |
| `DELETE /v1/documents/{id}/shares/{user_id}` | | 200 `{people}` |
| `DELETE /v1/documents/{id}/shares` | | 200 `{people}`: Stop sharing (owner): everyone but the owner loses access, the link scope becomes `people`, someone else's edit lock ends |
| `PUT /v1/documents/{id}/link` | `{scope, role, expires_at?}` | 200 `{document}` (owner); 400 bad scope/role/end; 403 `code: "anyone_off"` |
| `POST /v1/documents/{id}/join` | | 200 `{document}`: opens the link (the apps' "Open a link"; recorded when it came through the link); 403 `code: "no_app_access"` when the link works but the account may not use the app; 404 otherwise |
| `GET /v1/org` | | 200 `{anyone_links, online_resources}` (also under `org` in `GET /v1/assist`) |

Only these routes accept large bodies; the 16 KiB limit stays for the rest. Downloads stream from
disk. Uploads are written to a temporary file while they arrive, then checked and renamed.

## The website

- `/documents`: the signed-in person's documents ("My documents", "Shared with me"): name, app,
  owner, last change and by whom, who is editing now, and links: Open in the browser, Download,
  Versions, Share (owner). Plain HTML forms with the CSRF token, like the rest of the site.
- `/documents/{id}`: details, versions (download each, restore for editors), people (owner adds by
  email with a role, changes roles, removes), rename, delete (owner, with a confirm step).
- `/documents/{id}` for the owner also has **Link settings** (who the link works for, Can edit /
  Can view, an optional end date), **Stop sharing**, and shows who came through the link.
- `/d/{id}`: the link people send. Signed in with access (named, or through the link): recorded
  and redirected to `/app/<app>/?doc=<id>`. Not signed in: the sign-in page, then back; for an
  `anyone` link (when allowed) a page with the name, Download (`/d/{id}/download`) and Sign in.
  Link works but the account may not use the app: 403 page saying so. No access: 404 page saying
  to ask the sender to share it.
- Admin page (superadmins): **Sharing and online resources** (`anyone_links`, `online_resources`).
- The start page links to `/documents`.

## The apps

All three apps work the same way (TuraWord with `.docx`, TuraPPT with `.pptx`, TuraExcel with
`.xlsx`):

- **File › Share**: when the document is not on the server yet, ask for its name (default: the
  file's name with the app's extension) and upload it (`POST /v1/documents`), which also makes it
  the document's file from now on (Save goes to the server, see below). Then show the people
  panel: the link with a Copy link button (the page says "Link copied" for a few seconds), what
  the link gives in words, the list of people with their roles ("(opened the link)" beside those
  who came through it), and a field to add an email as viewer or editor. The owner also gets the
  link settings ("Only people I choose", "Everyone in my organisation with the link", and
  "Anyone with the link" when the organisation allows it; Can edit or Can view; with no end, for
  7 days or for 30 days; Apply: `PUT …/link`) and Stop sharing (`DELETE …/shares`). Errors from
  the server are shown in words. A shared document's link works for the organisation as editors
  until the owner changes it.
- **File › Open › TuraOffice › Open a link someone sent you**: paste a link (`…/d/<id>`,
  `…?doc=<id>` or the id) and Open link (`POST …/join`, then as Open below). It then shows under
  "Shared with me". A link that doesn't open the document for this account says so; an account
  that can't use the app is told to ask an administrator.
- **File › Open › TuraOffice**: lists "My documents" and "Shared with me" from
  `GET /v1/documents?app=`. Opening downloads the current version; an editor takes the lock. When
  someone else holds it, or the person is a viewer, the document opens read-only with a bar saying
  who is editing (or "You can view this document"), and an Open again button.
- **Save** of a server document: `PUT` with `If-Match` (the version it was opened or last saved
  as) and the lock token. 409: someone saved a newer version meanwhile (only possible after a
  lost lock): never overwrite; offer "Save as a copy on the server" or "Save to this computer".
  423 `no_lock`: say the edit lock was lost and offer the same. Network failure: keep the changes,
  say saving to the server failed, and retry on the next Save; AutoSave/recovery keeps working.
- **Newer versions**: a document open read-only because the person is a viewer or someone else
  is editing asks the server every 30 seconds whether a newer version was saved; when one was,
  the bar says "{name} saved a newer version (version N). Open again to see it." Nothing is
  replaced on its own.
- **Lock**: renewed every 30 seconds while open; released on close and on quit. If renewal fails
  for longer than the lock lasts, the document turns read-only with a message, keeping unsaved
  changes for Save as a copy.
- **File › Info › Version history** (server documents): the list of versions with author and time;
  Open a version (read-only, as a new window/tab) and Restore (editors).
- **Commands** (CLI, MCP, the control channel): TuraWord `file.shareLink` {scope, role?,
  expiresInDays?}, `file.shareStop`, `file.openLink` {link}; TuraPPT and TuraExcel `share.link`,
  `share.stop`, `share.openLink` with the same parameters. The status commands report `sharing`,
  `anyoneLinks`, `newer` and each person's `via_link`/`viaLink`.
- **The browser version** opens `?doc=<id>` on start (from the `/d/<id>` link), uses the cookie
  and the CSRF meta, and the same panels.
- **Desktop**: requests use the signed-in account's bearer token and the account server address
  the app already uses (`TURA_ACCOUNT_SERVER` / settings / policy).
- All requests are made off the UI thread (desktop) or asynchronously (browser); the UI shows
  progress and never freezes.

## Not in this release

Several people typing in the same document at the same moment (live co-editing) through the
TuraOffice server: TuraWord has a separate co-authoring server (`TuraWord/docs/coauthoring-server.md`)
that is not connected to shared documents yet; TuraPPT and TuraExcel have none. Invitation emails
(the server sends no mail: people are told the link by the owner), comments on the website,
editing by people without an account, OneDrive/SharePoint, deleting old versions automatically.
There is no "Open in the desktop app" from a link yet (no `turaword://`, `turappt://` or
`turaexcel://` address is registered): a link opens the browser version, and in a desktop app
it is pasted into File › Open › TuraOffice › Open a link someone sent you.
