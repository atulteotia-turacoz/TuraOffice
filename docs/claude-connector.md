# Claude in the browser: the TuraOffice connector

People who use Claude (claude.ai, the Claude desktop and mobile apps, Claude Code) with their
own Claude plan can connect it to their TuraOffice documents. Claude can then list, read and
search the documents they own or that are shared with them, and create new documents in their
name, while it answers them in a Claude conversation.

TuraOffice is a **remote MCP server** with its own sign-in. It is added to Claude as a **custom
connector** at:

```
https://turaoffice.turacoz.com/mcp
```

Nothing is installed. Each person connects with their **own TuraOffice account** and their **own
Claude plan**; there is no shared key.

## For writers

### Before you start

- Your administrator must allow "Claude in the browser" (it is allowed by default).
- You agree to the AI notice: on the consent page when you connect, or beforehand on the
  TuraOffice website (**Your account › AI assistant**).

### Which Claude plans can add it

Custom connectors by URL work on Claude's Free, Pro, Max, Team and Enterprise plans (Free: one
custom connector). Source: Anthropic's help pages on custom connectors.

### Adding it

**Free, Pro or Max:** in Claude, open **Customize › Connectors**, choose **Add › Add custom
connector**, enter `https://turaoffice.turacoz.com/mcp` (no client id or secret: leave the advanced
settings empty), and add it. Then choose **Connect**.

**Team or Enterprise:** an Owner adds it once in **Organization settings › Connectors** with the
same URL; then everyone chooses **Connect** next to it in their own connectors.

Connect opens TuraOffice in your browser:

1. Sign in with your TuraOffice email and password (if you aren't signed in already).
2. The consent page shows who is asking (the name the client gives itself, which TuraOffice can't
   verify), **where it returns to** (`claude.ai`, or `localhost` for Claude Code on your own
   computer), and the AI notice with an "I agree" box if you haven't agreed yet.
3. Leave "Also let it create new documents" ticked if Claude may create documents and add versions
   to your Word documents; untick it for read-only.
4. **Allow** returns you to Claude, connected. **Deny** returns with nothing connected.

In a conversation, Claude uses TuraOffice when it decides that helps: ask for example "Find my
protocol synopsis in TuraOffice and summarise the inclusion criteria", or "Create a TuraOffice
document with these minutes". Under **Tool permissions** in Claude you can make Claude ask before
each use, or block a tool.

### What Claude can do

| Tool | What it does |
|---|---|
| `list_documents` | Your documents (and those shared with you): name, app, last change, owner, id; optionally only names containing some words, or one app |
| `read_document` | The text of a document's current version: Word paragraphs (headings, lists), tables and comments; PowerPoint slide titles, text and speaker notes, in slide order; Excel sheets as tab-separated rows (the first 1000 rows with data of each sheet). Long documents come in parts of up to 100,000 characters |
| `search_documents` | Documents whose name or text contains some words, with short passages around each match (the 100 most recently changed documents, files up to 20 MB) |
| `create_document` | A new Word document from Claude's text (headings, paragraphs, bold and italic, bullet and numbered lists, simple tables, quotes), or a new Excel workbook from rows. It is yours and only you see it until you share it |
| `add_document_version` | A new version of a Word document you may edit, replacing its whole text and formatting with Claude's. Earlier versions stay in the document's history (**Documents › Versions**) and can be restored. Refused while anyone has the document open for editing |

The last two need "Also let it create new documents" on the consent page. Only documents in the
apps your account may use are visible. PowerPoint decks and Excel workbooks can't get new versions
this way; Claude creates a new document instead.

### What goes to Claude

Only what the tools return when Claude uses them: document names and dates, and the text Claude
reads or finds. It goes to **Anthropic** and is processed under **your own Claude plan** and
Anthropic's terms (on Team and Enterprise, your organisation's Claude settings). The TuraOffice
server keeps no copy of it and logs only the account, the client, the tool, the document id, the
size and the time taken.

Medical documents can contain patient data and confidential sponsor information: do not let
Claude read documents with patient-identifiable or confidential data unless your organisation and
the study's agreements allow it.

### Disconnecting

- On the TuraOffice website: **Your account › AI assistant › Claude in the browser** lists each
  connected client with **Disconnect**. It stops at once.
- In Claude: **Customize › Connectors**, the **⋯** menu next to TuraOffice, **Remove** (Team and
  Enterprise: an Owner removes it in **Organization settings › Connectors**). Do this too, so
  Claude stops offering it.
- **Withdrawing your consent** on the website disconnects every Claude client of your account.

## For administrators

### Switching it on and off

| Switch | Where | Effect |
|---|---|---|
| The server's hard limit | `TURAOFFICE_ASSIST=off` in `/etc/turaoffice/server.env` | The assistant, the connector included, is off for everyone |
| For everyone | **Admin › AI assistant** (On / Off) or `turaoffice-admin assist --enabled no` | Off for everyone; tool calls are refused at once |
| The connector only | **Admin › AI assistant**, "Claude in the browser (claude.ai connector)", or `turaoffice-admin assist --modes chatgpt_signin,claude_desktop` (leaving out `claude_connector`) | The other ways keep working |
| One account | **Admin**, the account's "Turn AI off", or `turaoffice-admin user assist --email E --enabled no` | Off for that account, and its Claude clients are disconnected |
| App access | **Admin**, the account's apps | Documents of apps the account may not use are invisible; with no app at all the connector is refused |

Every tool call checks all of these and the person's consent to the current notice, so a change
takes effect at the next call; Claude shows the refusal ("turned off by your administrator…").
A person whose account may not use the connector sees the reason on the consent page, with a link
back to Claude.

### Where it lives

- `TURAOFFICE_PUBLIC_URL=https://turaoffice.turacoz.com` in `/etc/turaoffice/server.env` (added by
  `install.sh`) names the OAuth issuer and the MCP address.
- The web server must send `/mcp`, `/oauth/…`, `/.well-known/oauth-protected-resource…` and
  `/.well-known/oauth-authorization-server` to `turaoffice-server`, unbuffered: the CloudPanel
  nginx block and the Caddy site in `accounts/deploy/` do ([deployment.md](deployment.md)).
  Behind Cloudflare, don't challenge or cache these paths.
- Migration 9 adds the mode to `assist_settings` and the tables `oauth_clients`, `oauth_codes`,
  `oauth_grants` and `oauth_tokens`. Codes, tokens, revoked connections and unused registrations
  are purged hourly.

### How it works

Built to Anthropic's connector documentation (claude.com/docs/connectors/building and
…/authentication) and the MCP specification's authorization and Streamable HTTP chapters.

- **MCP:** `POST /mcp`, Streamable HTTP with one JSON answer per request (no event stream, no
  sessions; `GET` and `DELETE` answer 405). Protocol versions 2025-03-26, 2025-06-18 and
  2025-11-25 (`initialize`, `ping`, `tools/list`, `tools/call`); an unknown `MCP-Protocol-Version`
  gets 400. A browser `Origin` other than this site, claude.ai or claude.com gets 403.
- **Discovery:** without a valid token `/mcp` answers 401 with
  `WWW-Authenticate: Bearer resource_metadata="https://…/.well-known/oauth-protected-resource/mcp",
  scope="documents.read documents.write"`. The protected resource metadata (RFC 9728) names this
  site as the authorization server; its metadata (RFC 8414) is at
  `/.well-known/oauth-authorization-server`.
- **Clients:** public clients only (`token_endpoint_auth_method` `none`). Claude may describe itself
  with a Client ID Metadata Document (an HTTPS URL as `client_id`, fetched without redirects from a
  public address, at most 16 KB, in 5 s) or register with Dynamic Client Registration
  (`POST /oauth/register`, RFC 7591; 30 per address per hour). Redirects are accepted only to
  `https://claude.ai/api/mcp/auth_callback`, `https://claude.com/api/mcp/auth_callback` and
  loopback `http://localhost|127.0.0.1|[::1]:<any port>/callback` (Claude Code).
- **Authorization:** `GET /oauth/authorize` with PKCE S256 (required), `state`, `scope` and the
  RFC 8707 `resource`; TuraOffice sign-in, then the consent page. The answer carries `code`,
  `state` and `iss`. Codes last 5 minutes and work once.
- **Tokens:** `POST /oauth/token` (form-encoded): `authorization_code` (the verifier, client,
  redirect and resource must match) and `refresh_token`. Access tokens last 1 hour, refresh tokens
  30 days and are replaced at every use; using a replaced refresh token again (after a minute's
  grace for retries) revokes the connection. Only SHA-256 hashes of codes and tokens are stored.
  `POST /oauth/revoke` (RFC 7009) revokes a token; a refresh token revokes the whole connection.
- **Scopes:** `documents.read` (always) and `documents.write` (the create tools). A write tool
  called without it gets 403 `insufficient_scope`.
- **Limits:** 120 tool calls per account per minute; tool answers at most 140,000 characters
  (Claude's limit is about 150,000); requests up to 960 KB.

### Not verified, and not done

- It has not been tried against real claude.ai: the tests drive the same flow over HTTP (metadata,
  registration, a client metadata document served on loopback, sign-in, consent, PKCE, tokens,
  refresh, revocation, the tools and the switches). Try it once with a real Claude account after
  deploying.
- Which client id claude.ai itself uses (a metadata document URL or registration) was not checked;
  both are supported.
- The newest MCP protocol version (2026-07-28, without `initialize`) is not implemented; clients
  that speak both fall back to the versions above.
- Claude in the browser can't edit PowerPoint or Excel files in place, nor keep a Word document's
  formatting when it adds a version.
- The connector never sees what Claude writes in the conversation, only what the tools receive.
