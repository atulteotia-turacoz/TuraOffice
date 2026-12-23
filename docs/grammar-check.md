# Grammar and style checking with LanguageTool

TuraWord and TuraPPT check grammar and style through a LanguageTool server that the organisation
runs itself, next to the TuraOffice server. Text goes from the app to the TuraOffice server and
from there to LanguageTool on the same machine; it never leaves the organisation's servers and is
never logged or stored. The apps' built-in spelling check keeps working without it.

This file is the contract between the server (`accounts/`) and the apps. Change it first when the
API changes.

## The LanguageTool service

- LanguageTool's own server, run as a separate program (it is LGPL-licensed Java; we run the
  official release unchanged and do not copy or link its code). It listens only on `127.0.0.1`
  (default port 8010), with no public access.
- `accounts/deploy/install.sh` offers to install it: Java runtime from the distribution's
  packages, the official release from languagetool.org into `/opt/languagetool`, a systemd unit
  `languagetool.service` run as an unprivileged user with `languagetool.properties` (at most
  9 seconds a check, under the server's 10-second wait), and `TURAOFFICE_LANGUAGETOOL_URL` in
  `server.env`. Without the setting the grammar API answers 503 and the apps say grammar checking
  isn't set up.

## API (TuraOffice server)

Authentication as for the rest of `/v1`: bearer token (desktop) or the website's session cookie
with `X-CSRF-Token` on POST (browser versions). The account must be allowed at least one app.

| Method and path | Body | Answer |
|---|---|---|
| `GET /v1/grammar` | | 200 `{available: bool, languages: [{code, name}]}`; `available` is false when no LanguageTool is set up or it doesn't answer |
| `POST /v1/grammar/check` | `{text, language}`; `text` at most 20,000 characters; `language` a code such as `en-US`, `en-GB`, `de-DE`, or `auto` | 200 `{language, matches: [{offset, length, message, short_message?, replacements: [string] (at most 5), rule: {id, category, issue_type}}]}`; offsets and lengths count **Unicode scalar values (Rust `char`s)** in `text`; 400 too long or bad language; 503 `code: "unavailable"`; 429 more than 120 checks a minute for one account |

The server translates LanguageTool's offsets (UTF-16) to `char` offsets, keeps only the fields
above, sets a 10-second timeout, and logs neither text nor matches.

Details of the answers (additions; the shape above is unchanged): `rule.category` is
LanguageTool's category id (`TYPOS`, `GRAMMAR`, `STYLE`, …) and `rule.issue_type` its issue type
(`misspelling`, `grammar`, `style`, …); `short_message` is left out when LanguageTool has none;
for `auto`, `language` is the language LanguageTool found. Errors are `{error, code}`: 400
`too_long` or `bad_language`, 403 `no_app_access` (the account may use no app), 429
`rate_limited`, 503 `unavailable`; 401 without a session, 403 without a valid `X-CSRF-Token`.
`GET /v1/grammar` isn't rate-limited.

## The apps

- **Setting**: File › Options › Proofing: "Check grammar and style with the organisation's server"
  (on by default when `GET /v1/grammar` says available; off by policy key `grammarServer = false`).
  The language follows the text's proofing language, else `auto`.
- **When**: a paragraph (TuraWord) or text box (TuraPPT) is checked in the background a moment
  after typing stops in it, and once when a document opens (visible part first). Results are
  cached per paragraph text, so unchanged paragraphs aren't sent again. Requests never block the
  UI; at most a few are in flight.
- **Showing**: grammar and style matches get their own underline, distinct from spelling (colour
  from theme tokens, plus a different line style so colour isn't the only signal). The right-click
  menu on an underline shows the message, up to five replacements and "Ignore"; the Editor/Spelling
  & Grammar pane walks through them too. Choosing a replacement is a normal undoable edit through
  the existing commands.
- **Spelling stays the spelling check's**: matches of LanguageTool's spelling rules (category
  `TYPOS` with issue type `misspelling`) aren't shown, as the built-in spelling check underlines
  those. Other matches with issue type `misspelling` are shown: LanguageTool gives it to some
  grammar rules too, such as `EN_A_VS_AN` ("a apple", category `MISC`).
- **Languages**: a proofing language LanguageTool has no exact code for is sent as its main
  language when the server lists that (`en-IN` as `en`), else as `auto`; LanguageTool refuses
  codes it doesn't know (`en-IN` gets 400 `bad_language`).
- **Engine commands** so CLI and MCP can do the same: check a text or the document and list
  matches, apply a replacement, ignore a match.
- **Failure**: offline, 503 or 429 hide grammar underlines quietly and show the reason in the
  proofing status/pane; spelling continues.
- **Desktop** uses the signed-in account's token and the account server address; the **browser
  versions** use the cookie and CSRF meta, like shared documents.
