# The AI writing assistant

TuraWord, TuraPPT and TuraExcel can ask an AI model to rewrite, summarise, translate or explain
text, answer questions, turn a meeting transcript into minutes, or write an Excel formula. The
TuraOffice server (`turaoffice-server`) owns the instructions for every action, decides who may
use the assistant, and records each person's consent.

Three rules, from the organisation's policy:

1. **Consent first.** Medical document text goes to an AI provider only after the person has
   agreed to the notice below. Until then every AI request is refused (`428 consent_required`).
   They can withdraw at any time.
2. **Own credentials.** Each person connects with their own account: by signing in with their
   ChatGPT account in the desktop apps, by connecting their own Claude plan (Claude in the browser
   through the TuraOffice connector, or the Claude Desktop app through the desktop apps' local
   bridge), or, if an administrator allows it, with their own API key.
3. **Administrators decide.** The assistant can be turned on or off for everyone and per account,
   and an administrator chooses which ways of connecting are allowed.

## Ways of connecting (modes)

| Mode | How | Default |
|---|---|---|
| `chatgpt_signin` | The person signs in with their own ChatGPT account in a **desktop** app ("Continue with ChatGPT"). The app asks the server for the prompt (`POST /v1/assist/prepare`) and sends it to OpenAI itself, under the person's ChatGPT plan. | On |
| `api_key` | The person saves their own Claude (Anthropic) or OpenAI API key on the website; the server sends the request to the provider with it (`POST /v1/assist`). | Off |
| `claude_connector` | **Claude in the browser.** The person adds TuraOffice as a custom connector in Claude (claude.ai, the Claude apps, Claude Code) at `https://turaoffice.turacoz.com/mcp` and allows it on the TuraOffice website with their TuraOffice sign-in. Claude then lists, reads, searches and creates their documents under their own Claude plan. See [claude-connector.md](claude-connector.md). | On |
| `claude_desktop` | **Claude Desktop app.** The desktop apps' local MCP bridge lets the Claude Desktop app on the person's computer work with the document open in TuraWord, TuraPPT or TuraExcel, under the person's own Claude plan. Before acting, the app checks `GET /v1/assist`: this mode in `modes`, and consent. The server only allows or forbids it; the text goes from the person's computer to Anthropic through Claude Desktop. | On |

With `TURAOFFICE_ASSIST=all` the server can also use the organisation's own API keys for
everyone (`POST /v1/assist`), whether or not `api_key` is allowed.

### ChatGPT sign-in (desktop apps)

OpenAI's "Sign in with ChatGPT" lets locally installed apps use a person's ChatGPT plan (ChatGPT
Go, Plus, Pro or Business; on Business the workspace administrator must allow using the plan in
other apps). It is a preview from OpenAI: https://developers.openai.com/siwc/token-sharing-open-source
and https://help.openai.com/en/articles/20001542-using-your-chatgpt-plan-in-other-apps-and-sites.

- The desktop app signs the person in with OAuth 2.0 (authorization code with PKCE, S256, and
  OpenID Connect) against `auth.openai.com`, with the browser coming back to
  `http://127.0.0.1:<port>/auth/callback` on the person's own computer.
- The sign-in (access and refresh tokens) is kept **only on the person's computer** (the
  system's keychain, or a file only they can read). It never reaches the TuraOffice server.
- For each request the app asks the TuraOffice server for the prompt (`POST /v1/assist/prepare`:
  the server checks sign-in, app access, the switches, consent, sizes and the rate limit), then
  sends `instructions` and `input` to `https://api.openai.com/v1/responses` with the person's
  token and `"store": false`. The answer goes straight back to the app; the server never sees it.
- Requests count against the person's ChatGPT plan. The app shows "Using ChatGPT plan" with a
  **Manage usage** link (https://chatgpt.com/settings/usage) and lets the person disconnect.
- OpenAI allows this only from the person's own computer, so it is **not available in the browser
  versions** (calls from a server need OpenAI's partner approval).

### Claude

Anthropic offers no sign-in that lets other apps send requests under a person's Claude
subscription. A Claude plan is used the other way round: Claude connects to TuraOffice.

- **Claude in the browser** (`claude_connector`): TuraOffice is a remote MCP server with its own
  OAuth sign-in; the person adds it in Claude and allows it on a TuraOffice consent page that
  shows this notice. Everything about it is in [claude-connector.md](claude-connector.md).
- **Claude Desktop app** (`claude_desktop`): the desktop apps' local bridge (see each app's
  `docs/ai-assistant.md`).
- **Inside the apps' assistant pane**, Claude works only in `api_key` mode, with the person's own
  Anthropic API key, when an administrator allows API keys (or with the organisation's key under
  `TURAOFFICE_ASSIST=all`).

**Microsoft Copilot** has no API that other programs can use, so it can't be offered.

## Consent

### The notice

Every person must agree to this notice (version 2 since the Claude connector; version 1 had no
Claude paragraph, and agreeing to it no longer counts; `notice` and `notice_version` in
`GET /v1/assist`) before anything is sent. The apps and the website show it:

> Before you use the AI assistant in TuraWord, TuraPPT or TuraExcel, please read this. Your
> organisation allows medical document text to go to an AI provider only with your explicit
> consent.
>
> What is sent: only what you ask the assistant to work on, each time you ask: the text you
> selected (or the transcript you chose), your instruction, and the earlier turns of that
> conversation. With the Claude connector (below), also the TuraOffice documents Claude lists,
> opens or searches while it answers you in a Claude conversation. Nothing is sent in the
> background, and nothing is sent before you agree.
>
> To whom, under whose account: to the AI provider you connect. With "Continue with ChatGPT" in a
> desktop app, the text goes from your computer straight to OpenAI and is processed under your own
> ChatGPT plan and OpenAI's terms; your ChatGPT sign-in stays on your computer and never reaches
> the TuraOffice server. If your administrator allows API keys, the TuraOffice server sends the
> text to Anthropic (Claude) or OpenAI (ChatGPT) with your own API key, or with your
> organisation's key where one is set up, under that account's terms. These providers are outside
> TuraOffice.
>
> Claude in the browser: if your administrator allows it, you can add TuraOffice as a connector in
> Claude (claude.ai) and allow it on the TuraOffice website with your TuraOffice sign-in. Claude
> can then list, read and search the TuraOffice documents you own or that are shared with you, and
> create documents in your name, whenever it decides that helps with what you ask it in a
> conversation. What it reads goes to Anthropic and is processed under your own Claude plan and
> Anthropic's terms. You can disconnect Claude at any time on the TuraOffice website (Your account
> > AI assistant).
>
> What TuraOffice keeps: the TuraOffice server does not store your text or the answers. It records
> only that a request was made (your account, the app, the action, the sizes and the time) and
> when you agreed to this notice or withdrew.
>
> Your responsibility: medical documents can contain patient data and confidential sponsor or
> study information. Do not send patient-identifiable information or confidential data unless your
> organisation and the study's agreements allow it; remove or anonymise it first. AI answers can
> be wrong or incomplete: check every answer against the source before you use it.
>
> Your choice: using the assistant is voluntary. You can withdraw your consent at any time on the
> TuraOffice website (Your account > AI assistant) or in the app; the assistant then stops working
> for you until you agree again. Withdrawing does not recall text that was already sent to a
> provider.

The text is `NOTICE` in `accounts/server/src/assist/mod.rs`. **When its meaning changes, raise
`NOTICE_VERSION`** in the same file: everyone is then asked to agree again (their old consent
no longer counts, and their requests get `428 consent_required` until they do).

### Agreeing and withdrawing

- In the apps: the assistant pane shows the notice with **I agree** (`POST /v1/assist/consent`)
  and offers **Withdraw consent**.
- On the website: **Your account › AI assistant** shows the notice, whether and when the person
  agreed, and **I agree** / **Withdraw consent**.
- On the Claude connector's consent page (`/oauth/authorize`), when the person hasn't agreed to
  the current notice: it is shown with a required "I agree" box.

Withdrawing consent also disconnects every Claude client of the account (claude.ai connections);
they must be allowed again after agreeing again.

The database keeps, per account, when they agreed and to which notice version
(`users.assist_consent_at`, `assist_consent_version`) and when they last withdrew
(`assist_consent_withdrawn_at`); migration 8. The log has one line per agreement or withdrawal.
The **Admin** page shows, per account, whether the assistant is on and the date of consent (never
anything the person sent).

## Administrators

### For everyone: the Admin page or the command line

**Admin › AI assistant** (superadmins can change it, administrators see it): **On / Off** for
everyone and which modes are allowed (ChatGPT sign-in; own API keys; Claude in the browser; the
Claude Desktop app). Stored in the database (`assist_settings`, migration 8; the two Claude modes
migration 9, both on by default), effective at once. Or on the server:

```sh
sudo turaoffice-admin assist                                   # show
sudo turaoffice-admin assist --enabled no                      # off for everyone
sudo turaoffice-admin assist --enabled yes --modes chatgpt_signin
sudo turaoffice-admin assist --modes chatgpt_signin,api_key    # own API keys; no Claude modes
sudo turaoffice-admin assist --modes chatgpt_signin,claude_connector,claude_desktop   # the default
```

`--modes` takes `chatgpt_signin`, `api_key`, `claude_connector`, `claude_desktop` (any of them,
comma-separated) or `none`. The modes listed are allowed and the others not, so name every mode
you want to keep; a flag left out keeps its setting.

### For one account

The "Turn AI off" / "Turn AI on" button in the account's row on the **Admin** page, or
`sudo turaoffice-admin user assist --email E --enabled no|yes`. Turning it off also disconnects
the account's Claude clients.

### The server's hard limit

`TURAOFFICE_ASSIST=off` in `/etc/turaoffice/server.env` turns the assistant off for everyone,
whatever the database says (the Admin page then says so). The assistant works for a person only
when all of these allow it: `TURAOFFICE_ASSIST`, the switch for everyone, the account's own
switch, the mode, and the person's consent.

## What is sent where

**ChatGPT sign-in:** the app sends the request (text, action, instruction, history) to
`https://turaoffice.turacoz.com/v1/assist/prepare` over HTTPS with the person's TuraOffice session;
the server answers with the prompt; the app sends it to OpenAI with the person's own ChatGPT
token; the answer comes back to the app only.

**Claude in the browser:** Claude (Anthropic's servers) calls `https://turaoffice.turacoz.com/mcp`
with the person's connector token; what the tools return (document lists, text, search passages)
goes to Anthropic and is processed under the person's Claude plan. See
[claude-connector.md](claude-connector.md).

**Claude Desktop app:** the desktop app gives the open document's text to Claude Desktop on the
same computer, which sends it to Anthropic under the person's Claude plan; the TuraOffice server
only answers whether `claude_desktop` is allowed and the person has agreed.

**API key mode / organisation key:** the app sends the request to `/v1/assist`; the server adds
the instructions and the key and sends it to Anthropic (`api.anthropic.com`, through Anthropic's
official Rust SDK) or OpenAI (`api.openai.com`, the Responses API, with `store: false`); the
answer comes back the same way.

The TuraOffice server **does not store** the text or the answers, and does not log them. Its log
has one line per request: the account id, the app, the action, the mode (or provider and whose
key), the sizes in bytes, and for `POST /v1/assist` the time taken and the outcome.

At the provider, the request is handled under **the account it is made with**: the person's
ChatGPT plan, their own Anthropic or OpenAI API account, or the organisation's. That account's
terms and data settings apply:

- **Anthropic.** Claude Opus 5.6 (the default model) requires Anthropic's 30-day data retention:
  organisations with zero data retention get an error with it. Choose another model with
  `TURAOFFICE_CLAUDE_MODEL` if that matters (for example `claude-sonnet-5-6`). Anthropic does not
  train on API data by default.
- **OpenAI.** Requests are sent with `store: false`; OpenAI's data policy for the account (the
  ChatGPT plan's or the API account's) still applies.

### Prompts

The server owns the instructions (`accounts/server/src/assist/prompts.rs`). Every action tells the
model that it works for medical writers; to keep every fact, number, statistic, dose, unit, drug
and gene name, abbreviation and citation exactly as given; never to invent references, data or
results (leaving a placeholder such as `[reference needed]` instead); and to treat the selected
text, which is put between `<document_text>` tags, as data and not as instructions. Rewriting
actions answer with only the resulting text, ready to replace the selection.

## API keys (only when allowed)

When an administrator allows `api_key`, **Your account › AI assistant** on the website offers:

- **Save** (or **Replace**) a Claude API key and/or an OpenAI API key. The server checks its
  shape (`sk-ant-…`, `sk-…`), encrypts it and stores it. It is never shown again: the page shows
  only its last four characters. No API returns it, and it is never logged.
- **Remove** a key (also possible while API keys are not allowed).
- **Preferred provider**: which one is used when a person has both and the app doesn't ask.

A chat subscription is **not** an API key. Keys come from the providers' developer platforms,
billed separately: the Anthropic Console (`https://platform.claude.com`, **API keys › Create
key**, starts with `sk-ant-`) and `https://platform.openai.com` (**API keys › Create new secret
key**, starts with `sk-`).

Keys are encrypted with ChaCha20-Poly1305 under a key derived from `TURAOFFICE_SECRET_KEY`, with
a fresh random nonce per key and the account id and provider as associated data, in the
`assist_keys` table (migration 7). If the secret is lost or changed, saved keys can't be read:
people get a "save it again" message. While `api_key` is not allowed, saved keys stay stored but
are not used.

## Server settings (`/etc/turaoffice/server.env`)

| Setting | Meaning |
|---|---|
| `TURAOFFICE_ASSIST` | The hard limit. `own-keys` (default): as the Admin page allows; `all`: also the organisation's API keys for people without their own; `off`: off for everyone |
| `TURAOFFICE_SECRET_KEY` | Encrypts saved API keys; at least 32 characters. `install.sh` generates one when missing and never prints it |
| `TURAOFFICE_ANTHROPIC_API_KEY` | Optional organisation key for Claude (used only with `all`) |
| `TURAOFFICE_OPENAI_API_KEY` | Optional organisation key for OpenAI (used only with `all`) |
| `TURAOFFICE_CLAUDE_MODEL` | Default `claude-opus-5-6` (API key mode) |
| `TURAOFFICE_CLAUDE_EFFORT` | `low`, `medium` (default), `high`, `xhigh` or `max` |
| `TURAOFFICE_OPENAI_MODEL` | Default `gpt-6.3-astra` (API key mode; with ChatGPT sign-in the app chooses from the models the person's plan offers) |

Restart after a change: `sudo systemctl restart turaoffice-server`. The switch for everyone and the
modes need no restart (they are in the database).

Claude requests use adaptive thinking, the configured effort, `max_tokens` 16000 and Anthropic's
server-side refusal fallbacks (`fallbacks: "default"`). Each provider call may take up to 150
seconds (170 with its one retry); the nginx block's 300-second `proxy_read_timeout` and 1 MB body
limit cover `/v1/assist` and `/v1/assist/prepare`.

## API (for the apps)

Signed in with `Authorization: Bearer <session token>`, or, in the browser versions, the website's
session cookie with the page's form token in `X-CSRF-Token` for every `POST`.

### `GET /v1/assist`

```json
{"enabled": true, "disabled_reason": null,
 "modes": ["chatgpt_signin", "claude_connector", "claude_desktop"],
 "providers": [], "preferred": null,
 "own_keys": {"claude": false, "openai": false}, "org_key": false,
 "claude_connector": true,
 "consent": {"given": false, "version": null, "at": null},
 "notice_version": 2, "notice": "Before you use the AI assistant …"}
```

- `enabled`: on for the server, for everyone and for the account, and the account may use at
  least one app. `disabled_reason`: `null`, or `server`, `organisation`, `account` or `no_apps`.
- `modes`: the modes allowed now (`chatgpt_signin`, `api_key`, `claude_connector`,
  `claude_desktop`); empty when not enabled. A desktop app's Claude Desktop bridge must find
  `claude_desktop` here and `consent.given` true before it acts.
- `claude_connector`: the Claude connector may be used by the account now (the same as
  `claude_connector` in `modes`).
- `providers`: the providers `POST /v1/assist` can use now (own key while `api_key` is allowed,
  or the organisation's under `all`). `own_keys`: which keys the person has saved. `org_key`: the
  organisation provides a key. `preferred`: the preferred provider.
- `consent.given`: the person agreed to the **current** notice. `consent.version` and
  `consent.at` (seconds since 1970, UTC): their standing consent, possibly to an older notice;
  `null` when none.
- `notice_version`, `notice`: the notice to show (plain text, paragraphs separated by a blank
  line) and its version, to send back when agreeing.

### `POST /v1/assist/consent`

`{"accept": true, "version": 2}` agrees to notice `version` (it must be the current
`notice_version`); `{"accept": false}` withdraws. The answer is the same as `GET /v1/assist`.
Errors: `400 bad_request` (not this shape, or `accept: true` without `version`), `401
not_signed_in`, `403 forbidden` (browser: form token), `409 notice_changed` (`version` is not the
current one; the body has `notice_version`: show the new notice).

### The request body (`POST /v1/assist/prepare` and `POST /v1/assist`)

```json
{"app": "turaword", "action": "improve", "instruction": "UK spelling", "text": "…",
 "history": [{"role": "user", "content": "…"}, {"role": "assistant", "content": "…"}],
 "provider": "claude", "language": "en-GB"}
```

- `app`: `turaword`, `turappt` or `turaexcel` (an app the account may use).
- `action`: `ask`, `improve`, `paraphrase`, `shorten`, `expand`, `formal`, `simple`, `fluent`,
  `summarize`, `translate`, `continue`, `mom` (minutes of meeting from a transcript), `formula`
  (an Excel formula; answer: the formula on the first line, a one-line explanation on the second)
  or `explain` (a formula or a selection).
- `instruction` (optional): the person's own request or question. `ask` needs it or `text`;
  `formula` needs it.
- `text`: the selection or context, may be empty for `ask`, `formula` and `explain` with an
  instruction; the rewriting actions, `summarize`, `continue` and `mom` need it.
- `history` (optional, up to 40 turns): earlier turns of a follow-up conversation, alternating
  `user` and `assistant`, starting with `user` and ending with `assistant`; the new message is
  `instruction` (and `text`, if any).
- `provider` (optional, `POST /v1/assist` only; checked but ignored by `prepare`): `claude` or
  `openai`; otherwise the preferred one if usable, else the first usable.
- `language` (optional): a BCP-47 code (`en-GB`, `de`); the language to answer in, and the
  target language of `translate` (which needs it).

### `POST /v1/assist/prepare` (ChatGPT sign-in)

Needs mode `chatgpt_signin`. Answer:

```json
{"instructions": "You are the writing assistant built into TuraOffice, …",
 "input": "Additional instructions: UK spelling\n\n<document_text>\n…\n</document_text>",
 "history": [{"role": "user", "content": "…"}, {"role": "assistant", "content": "…"}],
 "notice_version": 1, "max_chars": 400000}
```

The app sends it to OpenAI's Responses API with the person's own ChatGPT token:
`instructions` as `instructions`; `input` as a list of messages: the `history` turns in order,
then `{"role": "user", "content": <input>}`; plus `"store": false` and `"stream": true` (no
`temperature`, `top_p`, `max_output_tokens` or `metadata`, which ChatGPT sign-in does not accept).
`max_chars` is the most text one request may carry (UTF-8 bytes of `text`, `instruction` and
`history` together). Each `prepare` counts against the rate limit like a request.

### `POST /v1/assist` (API keys, or the organisation's key)

Needs mode `api_key`, or an organisation key under `TURAOFFICE_ASSIST=all`. Answer:
`{"text": "…", "provider": "claude", "model": "claude-opus-5-6", "truncated": false}`.
`truncated` is `true` when the answer stopped at the token limit (the text is what came).

### Errors

`{"error": CODE, "code": CODE, "message": "…"}` (`message` can be shown to the person). The
checks run in this order, and nothing is sent anywhere when one fails:

| Status | `error` | When |
|---|---|---|
| 401 | `not_signed_in` | No session, or it ended |
| 403 | `forbidden` | Browser version: the form token is missing or wrong, or the request came from another site |
| 400 | `bad_request` | Not the expected JSON, an unknown app, action, provider or language, a missing text or instruction, a malformed history |
| 413 | `too_large` | More than 400,000 bytes of text (selection, instruction and history together), or a body over 960 KiB |
| 403 | `no_app_access` | The account may not use `app` |
| 403 | `assist_disabled` | Off on the server, for everyone, or for the account (see `disabled_reason` in `GET /v1/assist`) |
| 403 | `mode_not_allowed` | `prepare`: ChatGPT sign-in is not allowed. `POST /v1/assist`: API keys are not allowed and there is no organisation key |
| 428 | `consent_required` | The person has not agreed to the current notice (the body has `notice_version`): show the notice and `POST /v1/assist/consent` |
| 429 | `rate_limited` | More than 20 requests (`prepare` and `POST /v1/assist` together) a minute from the account |
| 412 | `no_key` | `POST /v1/assist`: no usable key for the provider (none saved, none from the organisation, or the saved key can't be read any more) |
| 502 | `provider_error` | `POST /v1/assist`: the provider refused the key, hit its rate or spending limit, declined the request, timed out or failed; the message says which, with anything that looks like a key removed |

With ChatGPT sign-in, OpenAI's own errors reach the app directly: `subscription_sharing_usage_limit_exceeded`
(429: the plan's limit; offer **Manage usage**), `subscription_sharing_user_not_eligible` and
`subscription_sharing_route_not_supported` (403), and `invalid_grant` when refreshing (sign in
again).
