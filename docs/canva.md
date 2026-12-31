# Canva in TuraPPT and TuraWord

People can connect their own Canva account and, from TuraPPT, open the presentation in Canva,
insert their Canva designs, create a design the size of the slide and bring an edited design back;
from TuraWord, insert a design as a picture and open the document in Canva. Canva is an outside
service: the labels name it only as that ("Connect to Canva", "Open in Canva", "Insert from Canva").
Our own AI design features (Design with AI, AI Ideas) stay as they are and don't use Canva.

Everything goes through the TuraOffice server, because the Canva integration's **client secret
must never be in a desktop app**. Canva's own documentation says the same: calls that use the
secret must come from a backend.

This page is based on Canva's Connect API documentation, read in December 2026:

| Topic | Canva's page |
|---|---|
| Authentication (authorization code with PKCE, token refresh, scopes) | https://www.canva.dev/docs/connect/authentication/ |
| Creating an integration (audience, credentials, scopes, redirect URLs, review) | https://www.canva.dev/docs/connect/creating-integrations/ |
| Token endpoint | https://www.canva.dev/docs/connect/api-reference/authentication/generate-access-token/ |
| Revoking tokens | https://www.canva.dev/docs/connect/api-reference/authentication/revoke-token/ |
| Scopes | https://www.canva.dev/docs/connect/appendix/scopes/ |
| Listing designs | https://www.canva.dev/docs/connect/api-reference/designs/list-designs/ |
| Creating a design | https://www.canva.dev/docs/connect/api-reference/designs/create-design/ |
| Design imports (file types) | https://www.canva.dev/docs/connect/api-reference/design-imports/ |
| Creating and polling an import | https://www.canva.dev/docs/connect/api-reference/design-imports/create-design-import-job/, `.../get-design-import-job/` |
| Creating and polling an export | https://www.canva.dev/docs/connect/api-reference/exports/create-design-export-job/, `.../get-design-export-job/` |
| Requests, errors and polling | https://www.canva.dev/docs/connect/api-requests-responses/ |

## What Turacoz must do on canva.dev

Nothing here can be tested against the real Canva until this is done; the tests use a fake Canva.

1. **Choose who can use the integration.** Canva's Developer Portal asks this once and it can't be
   changed later:
   - **"Restricted to your Canva team"** (a *private* integration): only members of the Canva team
     that owns it can connect, and the team's own administrators review and approve it. Canva's
     documentation says private integrations are **only available to teams on a Canva Enterprise
     plan**.
   - **"Anyone on Canva"** (a *public* integration): any Canva user can connect, but **Canva
     reviews it** against its submission checklist before release, and it appears in Canva's apps
     marketplace. Integrations that use Canva's preview APIs can't pass this review; the calls used
     here are not preview APIs according to the reference pages above.
   - "No Canva sign-in required" (a service integration) acts as the app itself, not as each
     person, and doesn't fit "my own designs"; it is not used.

   So: with Canva Enterprise, choose the private audience; otherwise the integration is public and
   must pass Canva's review before people outside the developers' own team can connect.
2. **Scopes** (Outside Canva › Configuration › Scopes). Tick exactly:
   - `design:meta:read` (list designs, read one design, thumbnails)
   - `design:content:read` (export a design as .pptx, .pdf, .png or .jpg)
   - `design:content:write` (create a design; import a .pptx, .docx or .pdf)

   Canva's scopes don't imply each other, and the server asks for exactly these three
   (`canva::SCOPES`); a scope not ticked in the portal makes Canva refuse the sign-in.
3. **Redirect URL** (Outside Canva › Redirect URLs, URL 1):

   ```
   https://turaoffice.turacoz.com/oauth/canva/callback
   ```

   It must match exactly what the server sends, which is `TURAOFFICE_PUBLIC_URL` +
   `/oauth/canva/callback`. For a test server on a laptop, add a second URL such as
   `http://127.0.0.1:8787/oauth/canva/callback` (Canva's own guide uses a loopback HTTP URL in its
   example).
4. **Credentials** (Outside Canva › Configuration › Credentials): note the **Client ID** and click
   **Generate secret**. Canva shows the secret **once**; treat it like a password. Enter both only
   on the TuraOffice Admin page (below), never in the repository, the apps, a ticket or a chat.
5. Submit for review (public) or have the Canva team's administrators approve it (private).

## What to do on the live server

After the update (migrations 12 and 13 run when the server restarts), a **superadmin** signs in to
the website and opens **Admin › Canva**:

1. **Canva credentials**: paste the **Client ID** and the **Client secret** from canva.dev and click
   **Save**. This is the recommended way: no shell access is needed. The client ID is kept as it
   is; the secret is sealed by the server (ChaCha20-Poly1305 with `TURAOFFICE_SECRET_KEY`, as
   people's API keys and Canva tokens) before it reaches the database (`canva_settings`), and is
   **never shown again**: the page only says "Client secret: set on 31 Dec 2026 by Name" or "not
   set". To change the client ID alone, leave the secret empty (the saved one is kept); to replace
   the secret, type the new one. **Remove credentials** forgets both. Changing or removing the
   credentials ends nothing else: people's Canva connections stay (with no credentials, Canva is
   unavailable until they are entered again, then the same connections work).
2. **Canva for everyone**: **On**. It is **off by default**.

`TURAOFFICE_SECRET_KEY` (already set by `install.sh` for the AI assistant) seals the client secret
and the Canva tokens, and `TURAOFFICE_PUBLIC_URL` gives the redirect URL; Canva stays off without
them. If `TURAOFFICE_SECRET_KEY` changes, the saved client secret can't be opened: enter it again.
Also replace the CloudPanel Vhost block with the new `/etc/turaoffice/nginx-cloudpanel.conf` (it adds
`/v1/canva/`). [deployment.md](deployment.md) has the step list.

On the server's command line instead (as with every `turaoffice-admin` command, a superadmin with
shell access):

```sh
sudo turaoffice-admin canva credentials --client-id OC-EXAMPLE   # asks for the secret without echo
printf '%s\n' "$SECRET" | sudo turaoffice-admin canva credentials --client-id OC-EXAMPLE   # or on standard input
sudo turaoffice-admin canva credentials            # shows the client ID and when the secret was set
sudo turaoffice-admin canva credentials --clear    # removes them
sudo turaoffice-admin canva --enabled yes
```

The secret is never taken as a command-line argument (other users of the machine could see it).

**Override in the environment.** `TURAOFFICE_CANVA_CLIENT_ID` and `TURAOFFICE_CANVA_CLIENT_SECRET`
in `/etc/turaoffice/server.env` (both or neither) still work and, when set, **win over** the saved
credentials; the Admin page then says "set in the server's environment". Remove them from the file
and restart to use the ones saved on the Admin page. `TURAOFFICE_CANVA_MAX_UPLOAD_MB` (default 100)
stays an environment setting.

Canva is available to a person when a client ID and secret come from either place, the server has
`TURAOFFICE_SECRET_KEY`, Canva is on for everyone, it isn't off for their account, they may use
TuraPPT or TuraWord, and they agreed to the notice.

## How it works

1. **Connect.** The app calls `POST /v1/canva/connect`. The server makes a random `state` and a PKCE
   pair (a 64-character verifier it keeps in memory for 15 minutes, and its S256 challenge) and
   answers Canva's sign-in address (`https://www.canva.com/api/oauth/authorize?...` with
   `client_id`, `response_type=code`, `scope`, `code_challenge`, `code_challenge_method=S256`,
   `state`, `redirect_uri`). The app opens it in the browser; the person signs in to Canva and
   allows TuraOffice. Canva sends the browser to `/oauth/canva/callback?code=…&state=…`; the server
   checks the state (once only), exchanges the code at `https://api.canva.com/rest/v1/oauth/token`
   with the verifier and the client ID and secret in a Basic header, and saves the tokens. The app
   polls `GET /v1/canva` until it says `connected`. A server restart during those 15 minutes
   forgets the sign-in under way: start again.
2. **Tokens.** Access and refresh tokens are sealed with ChaCha20-Poly1305 under a key derived from
   `TURAOFFICE_SECRET_KEY` (as the AI assistant's API keys), bound to the account and to their
   purpose, in the `canva_tokens` table. Canva's access tokens last a few hours (the token answer
   says how long; its example is 4 hours). The server refreshes a token that ends within two
   minutes, and once more when Canva refuses one (401). Canva's refresh tokens work **once**: each
   refresh's new refresh token replaces the old, one refresh at a time per account. When Canva
   refuses the refresh token, or the tokens can't be opened (the secret key changed), the
   connection is forgotten and the app asks the person to connect again.
3. **Disconnect.** `POST /v1/canva/disconnect` (the app), **Your account › Canva › Disconnect** (the
   website), or withdrawing consent: the server revokes the refresh and access tokens at Canva's
   `/oauth/revoke` and deletes them.
4. **Consent.** Before anything goes to Canva (the sign-in included) the person agrees once to the
   Canva notice (`canva::NOTICE`, version `canva::NOTICE_VERSION`), recorded with its version and
   time in `users.canva_consent_*`. A new version asks again.
5. **Who may use it**: the credentials (**Admin › Canva** or the environment) and
   `TURAOFFICE_SECRET_KEY`, the switch on **Admin › Canva** (or `turaoffice-admin canva`), each
   account's switch (**Admin › Accounts › Turn Canva off**, `turaoffice-admin user canva --email E
   --enabled no`), and TuraPPT or TuraWord access. Turning Canva off blocks every call; the person's
   connection stays until they disconnect.

## The API for the apps

All calls are for signed-in accounts (`Authorization: Bearer <session token>`); errors are
`{"error": code, "code": code, "message": …}`.

| Call | What it does |
|---|---|
| `GET /v1/canva` | `available`, `reason` (`not_configured`, `organisation`, `account`, `no_apps`), `connected`, `connected_at`, `consent`, `notice`, `notice_version`, `max_upload_bytes`, `import_types` |
| `POST /v1/canva/consent` | `{"accept": true, "version": N}` agrees; `{"accept": false}` withdraws and disconnects |
| `POST /v1/canva/connect` | `{"url", "expires_in", "redirect_uri"}`: open `url` in the browser |
| `POST /v1/canva/disconnect` | Revokes and forgets the tokens |
| `GET /v1/canva/designs?query=&continuation=&limit=&ownership=&sort_by=` | `{"designs": [{id, title, page_count, created_at, updated_at, edit_url, view_url, thumbnail: {width, height, path}}], "continuation"}` |
| `GET /v1/canva/designs/{id}` | One design |
| `GET /v1/canva/designs/{id}/thumbnail` | The thumbnail image, streamed through the server (Canva's thumbnail addresses last 15 minutes) |
| `POST /v1/canva/designs` | `{"width": px, "height": px, "title"}`: a custom design, 40 to 8000 px a side and at most 25,000,000 px² (Canva's limits) |
| `POST /v1/canva/imports?title=…` | The body is a .pptx, .docx or .pdf (its `Content-Type`), checked by content; at most `TURAOFFICE_CANVA_MAX_UPLOAD_MB`. Sent to Canva's import with `Import-Metadata` (`title_base64`, cut to Canva's 50 characters, and `mime_type`). Answers `{"job": {id, status}}` |
| `GET /v1/canva/imports/{job}` | `{"job": {id, status: in_progress|success|failed, designs: [...], error}}` (a large file can become more than one design) |
| `POST /v1/canva/exports` | `{"design_id", "format": "pptx"|"pdf"|"png"|"jpg", "pages": [1, 2], "width", "height", "quality"}` |
| `GET /v1/canva/exports/{job}` | `{"job": {id, status, count, files: ["/v1/canva/exports/{job}/files/0", …], urls, error}}`. `urls` are Canva's own download addresses (valid 24 hours); `files` stream the same through the server |
| `GET /v1/canva/exports/{job}/files/{n}` | File `n`, streamed (at most 500 MB) |

Errors to expect: 401 `not_signed_in`; 403 `canva_disabled` (with `reason`); 503
`canva_not_configured`; 428 `consent_required`; 409 `notice_changed`; 412 `not_connected` (connect
again); 429 `rate_limited` (this server: 120 Canva calls a minute per account, polling included) or
`canva_rate_limited` (Canva's, with its `Retry-After` when sent); 404 `not_found`; 413 `too_large`;
502 `canva_error` (with Canva's `canva_status` and `canva_code`, such as an export's
`license_required` for premium content) or `canva_unreachable`.

Canva's documented limits, per user of the integration: list designs 100 a minute; create a design,
an import or an export 20 a minute; polling an import or export job 120 a minute; exports also 75 per
5 minutes and 500 a day per user. Canva recommends polling jobs with an increasing interval; the apps
start at one second and slow down to five.

## In the apps

Both apps reach Canva only through the server above, as the signed-in TuraOffice account. Every
action is an engine command, so the CLI and MCP can do what the window does.

| TuraPPT command | What it does |
|---|---|
| `canva.status`, `canva.consent`, `canva.connect`, `canva.disconnect` | the server's status and notice; agree or withdraw; Canva's sign-in address for the browser; disconnect |
| `canva.designs` | the person's designs, with search, thumbnails and more pages |
| `canva.create` | an empty design, by default the slide's size at 96 pixels per inch |
| `canva.open` | the presentation, exported as .pptx, imported as a new design; the window opens its editor |
| `canva.fetch` | a design, exported as PNG pictures or as .pptx slides, kept until it is placed |
| `canva.bringBack` | the design this presentation was opened as (in this session), as slides |
| `canva.place` | puts a fetched design in: `picture` on the current slide, `append` after the last slide, or `replace` every slide; one undo step |
| `canva.drop`, `canva.tick` | forget a fetched design; apply background answers |

In the window: Insert › Canva (Insert from Canva opens the Canva pane; Open in Canva, Create a
Design in Canva and Bring Back from Canva). The pane shows the notice, then Connect to Canva, then
the designs; a design brought back changes nothing until the person picks Replace all slides or Add
after the last slide.

| TuraWord command | What it does |
|---|---|
| `canva.status`, `canva.consent`, `canva.connect`, `canva.disconnect`, `canva.designs` | as in TuraPPT |
| `canva.insert` | a page of a design, exported as PNG, inserted at the caret as a picture (one undo step) |
| `canva.open` | the document, saved as .docx (or PDF with `format: pdf`), imported as a new design; the window opens its editor |

In the window: Insert › Canva (Insert from Canva opens the Canva dialog; Open in Canva sends the
document as .docx).

Both apps wait for Canva's jobs starting at one second between polls and slowing to five. Neither
offers Canva in the browser version yet. Bring back from Canva remembers the design only while the
presentation stays open in TuraPPT.

## What the server never does

It never sends the client secret or a token to an app or shows the secret on a page (the Admin page
shows only when it was set and by whom), never logs the secret, a token, a file or a design, and
never keeps the files it passes on. The log has only the account, the kind of request, sizes and
outcomes.

## Not done yet

- Uploading pictures to Canva as assets (Canva's asset upload API, scope `asset:write`) is not
  used: "Open in Canva" imports the whole file instead.
- Canva's brand templates (Enterprise; `brandtemplate:*` scopes) and folders are not used.
- The browser versions of the apps don't offer Canva yet (the desktop apps do).
- TuraWord has no "bring back" (Canva exports Word documents only as PDF or pictures); TuraPPT's
  bring back works for the design opened in the same session.
- Nothing here was run against the real Canva: the integration isn't registered yet. The tests use a
  local fake that follows the documentation above.
