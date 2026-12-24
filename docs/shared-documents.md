# Shared documents on the TuraOffice server

A TuraWord document, TuraPPT presentation or TuraExcel workbook can live on the TuraOffice server
instead of only on one computer. Its owner shares it with other TuraOffice accounts by email, each
as a viewer or an editor; they open it from the desktop apps or the browser versions. Only one person edits at a
time (an edit lock), every save is kept as a version, and an earlier version can be restored.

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
- **Edit lock**: at most one per document: holder, a random lock token, expiry. A lock lasts 120
  seconds and the app renews it every 30 seconds while the document is open for editing. An
  expired lock counts as free.

## Who may do what

| Action | Owner | Editor | Viewer |
|---|---|---|---|
| See it in the list, read content and versions | yes | yes | yes |
| Take the edit lock, save, restore a version | yes | yes | no |
| Rename | yes | yes | no |
| Share, change roles, remove people, delete | yes | no | no |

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
 "link": "https://…/d/<id>"}
```

| Method and path | Body / headers | Answer |
|---|---|---|
| `POST /v1/documents?app=&name=` | raw bytes (`application/octet-stream`), at most `TURAOFFICE_MAX_DOCUMENT_MB` (default 200) | 201 `{document}` (version 1, author the caller); 400 bad app/name/empty; 403 no access to the app; 413 too big |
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
| `GET /v1/documents/{id}/shares` | | 200 `{people: [{user_id, name, email, role}]}` (the owner first, role `owner`) |
| `POST /v1/documents/{id}/shares` | `{email, role}` | 200 `{people}`; 404 `code: "no_account"` no such account; 409 `code: "no_app_access"` that account may not use the app; changing an existing person's role is the same call |
| `DELETE /v1/documents/{id}/shares/{user_id}` | | 200 `{people}` |

Only these routes accept large bodies; the 16 KiB limit stays for the rest. Downloads stream from
disk. Uploads are written to a temporary file while they arrive, then checked and renamed.

## The website

- `/documents`: the signed-in person's documents ("My documents", "Shared with me"): name, app,
  owner, last change and by whom, who is editing now, and links: Open in the browser, Download,
  Versions, Share (owner). Plain HTML forms with the CSRF token, like the rest of the site.
- `/documents/{id}`: details, versions (download each, restore for editors), people (owner adds by
  email with a role, changes roles, removes), rename, delete (owner, with a confirm step).
- `/d/{id}`: the link people send. Signed in with access: redirect to
  `/app/<app>/?doc=<id>`. Not signed in: the sign-in page, then back. No access: the same "not
  found" page as an unknown id.
- The start page links to `/documents`.

## The apps

All three apps work the same way (TuraWord with `.docx`, TuraPPT with `.pptx`, TuraExcel with
`.xlsx`):

- **File › Share**: when the document is not on the server yet, ask for its name (default: the
  file's name with the app's extension) and upload it (`POST /v1/documents`), which also makes it
  the document's file from now on (Save goes to the server, see below). Then show the people
  panel: the link with a Copy button, the list of people with their roles, and a field to add an
  email as viewer or editor. Errors from the server are shown in words.
- **File › Open › TuraOffice**: lists "My documents" and "Shared with me" from
  `GET /v1/documents?app=`. Opening downloads the current version; an editor takes the lock. When
  someone else holds it, or the person is a viewer, the document opens read-only with a bar saying
  who is editing (or "You can view this document"), and an Open again button.
- **Save** of a server document: `PUT` with `If-Match` (the version it was opened or last saved
  as) and the lock token. 409: someone saved a newer version meanwhile (only possible after a
  lost lock): never overwrite; offer "Save as a copy on the server" or "Save to this computer".
  423 `no_lock`: say the edit lock was lost and offer the same. Network failure: keep the changes,
  say saving to the server failed, and retry on the next Save; AutoSave/recovery keeps working.
- **Lock**: renewed every 30 seconds while open; released on close and on quit. If renewal fails
  for longer than the lock lasts, the document turns read-only with a message, keeping unsaved
  changes for Save as a copy.
- **File › Info › Version history** (server documents): the list of versions with author and time;
  Open a version (read-only, as a new window/tab) and Restore (editors).
- **The browser version** opens `?doc=<id>` on start (from the `/d/<id>` link), uses the cookie
  and the CSRF meta, and the same panels.
- **Desktop**: requests use the signed-in account's bearer token and the account server address
  the app already uses (`TURA_ACCOUNT_SERVER` / settings / policy).
- All requests are made off the UI thread (desktop) or asynchronously (browser); the UI shows
  progress and never freezes.

## Not in this first release

Several people editing at the same moment (live co-editing), comments on the website, sharing
with people outside TuraOffice, OneDrive/SharePoint, deleting old versions automatically.
