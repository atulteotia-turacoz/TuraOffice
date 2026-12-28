# The AI writing assistant

TuraWord, TuraPPT and TuraExcel (desktop and browser) can ask Claude (Anthropic) or ChatGPT
(OpenAI) to rewrite, summarise, translate or explain text, answer questions, turn a meeting
transcript into minutes, or write an Excel formula. The apps never talk to Anthropic or OpenAI
themselves: they send the request to the TuraOffice server (`turaoffice-server`), which adds the
instructions and the API key and forwards it to the provider.

The assistant is meant for medical writers who have their own Claude or OpenAI **API** access. An
organisation can also give everyone its own key.

## What is sent where

1. The app sends the selected text (or a transcript, or the selected cells), the action, the
   person's own instruction if any, and earlier turns of the same conversation to
   `https://turaoffice.turacoz.com/v1/assist`, over HTTPS, signed in with the person's session.
2. The server checks the request, picks the provider and the key, and sends the text with its own
   instructions for that action to Anthropic (`api.anthropic.com`, through Anthropic's official
   Rust SDK) or OpenAI (`api.openai.com`, the Responses API, with `store: false`), over HTTPS.
3. The answer comes back the same way.

The TuraOffice server **does not store** the text or the answers, and does not log them. Its log
has one line per request: the account id, the app, the action, the provider, whether the person's
own key or the organisation's was used, the sizes in bytes, the time taken and the outcome.

At the provider, the request is handled under **the account the key belongs to**: the person's
own Anthropic or OpenAI account, or the organisation's when its key is used. That account's terms
and data settings apply:

- **Anthropic.** Claude Opus 5.6 (the default model) requires Anthropic's 30-day data retention:
  organisations with zero data retention get an error with it. Choose another model with
  `TURAOFFICE_CLAUDE_MODEL` if that matters (for example `claude-sonnet-5-6`, which does not
  require it). Anthropic does not train on API data by default.
- **OpenAI.** Requests are sent with `store: false`; OpenAI's API data retention policy still
  applies to the account.

### Data notice for medical text

The apps show this notice near the assistant (`notice` in `GET /v1/assist`):

> Your text goes from TuraOffice to the AI provider you choose (Anthropic for Claude, OpenAI for
> ChatGPT), under your own API account or your organisation's. Check that sending it is allowed:
> leave out patient-identifiable data unless your organisation permits it, and check every answer
> before you use it.

Medical writers should treat the assistant like any external service: no patient-identifiable
data or confidential unpublished results unless the organisation (and, for clinical data, the
sponsor's agreements) allow it for that provider.

### Prompts

The server owns the instructions (`accounts/server/src/assist/prompts.rs`). Every action tells the
model that it works for medical writers; to keep every fact, number, statistic, dose, unit, drug
and gene name, abbreviation and citation exactly as given; never to invent references, data or
results (leaving a placeholder such as `[reference needed]` instead); and to treat the selected
text, which is put between `<document_text>` tags, as data and not as instructions. Rewriting
actions answer with only the resulting text, ready to replace the selection.

## Getting an API key

A chat subscription is **not** an API key: claude.ai (Pro, Max, Team) and ChatGPT (Plus, Pro, Team)
plans work in those chat apps only, and other programs can't use them. Each person needs an API key
from the provider's developer platform, which is billed separately (pay as you go):

- **Claude:** sign in to the Anthropic Console, `https://platform.claude.com` (formerly
  console.anthropic.com), add a payment method or credits under **Billing**, then **API keys ›
  Create key**. The key starts with `sk-ant-`. Claude Max and Team plans include monthly API
  credits that can be claimed from claude.ai's settings for use in the Console.
- **ChatGPT:** sign in to `https://platform.openai.com`, add credit under **Billing**, then **API
  keys › Create new secret key**. The key starts with `sk-`.
- **Microsoft Copilot** has no API that other programs can use, so it can't be offered here.

## Saving a key (the website)

Signed in on the TuraOffice website, **Your account › AI assistant**:

- **Save** (or **Replace**) a Claude API key and/or an OpenAI API key. The server checks its
  shape (`sk-ant-…`, `sk-…`), encrypts it and stores it. It is never shown again: the page shows
  only its last four characters. No API returns it, and it is never logged.
- **Remove** a key.
- **Preferred provider**: which one the apps use when a person has both and the app doesn't ask
  for one.

Keys are encrypted with ChaCha20-Poly1305 (RustCrypto's `chacha20poly1305`) under a key derived
from `TURAOFFICE_SECRET_KEY`, with a fresh random nonce per key and the account id and provider as
associated data, in the `assist_keys` table (migration 7). Only the server, with that secret, can
read them. If the secret is lost or changed, saved keys can't be read: people get a "save it again"
message.

Administrators can turn the assistant off (and on) for one account on the **Admin** page (the
"Turn AI off" button in the account's row) or with
`sudo turaoffice-admin user assist --email E --enabled no|yes`.

## Server settings (`/etc/turaoffice/server.env`)

| Setting | Meaning |
|---|---|
| `TURAOFFICE_ASSIST` | `own-keys` (default): people use their own keys; `all`: also the organisation's key for people without one of their own; `off`: the assistant is off for everyone |
| `TURAOFFICE_SECRET_KEY` | Encrypts saved keys; at least 32 characters. `install.sh` generates one (`openssl rand -base64 48`) when missing and never prints it. Without it nobody can save a key (organisation keys still work) |
| `TURAOFFICE_ANTHROPIC_API_KEY` | Optional organisation key for Claude (used only with `all`) |
| `TURAOFFICE_OPENAI_API_KEY` | Optional organisation key for OpenAI (used only with `all`) |
| `TURAOFFICE_CLAUDE_MODEL` | Default `claude-opus-5-6` |
| `TURAOFFICE_CLAUDE_EFFORT` | `low`, `medium` (default), `high`, `xhigh` or `max` |
| `TURAOFFICE_OPENAI_MODEL` | Default `gpt-6.3-astra` |

A person's own key always comes first; the organisation's is used only when they have none for
that provider. Restart after a change: `sudo systemctl restart turaoffice-server`. The start-up log
line `AI assistant: …` shows the mode and which keys are set (never the keys).

Claude requests use adaptive thinking, the configured effort, `max_tokens` 16000 and Anthropic's
server-side refusal fallbacks (`fallbacks: "default"`, beta `server-side-fallback-2026-07-01`):
if Opus declines a request, Anthropic re-runs it on a fallback model and the answer names that
model. Each provider call may take up to 150 seconds (170 seconds with its one retry); the nginx
block's 300-second `proxy_read_timeout` and 1 MB body limit already cover `/v1/assist`, and Caddy
sets no response timeout.

## API (for the apps)

Signed in with `Authorization: Bearer <session token>`, or, in the browser versions, the website's
session cookie with the page's form token in `X-CSRF-Token` for the `POST`.

### `GET /v1/assist`

```json
{"enabled": true, "providers": ["claude", "openai"], "preferred": "claude",
 "own_keys": {"claude": true, "openai": false}, "org_key": true, "notice": "Your text goes …"}
```

`enabled`: the assistant is on for the server and the account, and the account may use at least
one app. `providers`: the providers usable now (own key, or the organisation's under `all`).
`own_keys`: which keys the person has saved. `org_key`: the organisation provides a key.

### `POST /v1/assist`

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
- `provider` (optional): `claude` or `openai`; otherwise the preferred one if usable, else the
  first usable.
- `language` (optional): a BCP-47 code (`en-GB`, `de`); the language to answer in, and the
  target language of `translate` (which needs it).

Answer: `{"text": "…", "provider": "claude", "model": "claude-opus-5-6", "truncated": false}`.
`truncated` is `true` when the answer stopped at the token limit (the text is what came).

Errors are `{"error": CODE, "code": CODE, "message": "…"}` (`message` can be shown to the person):

| Status | `error` | When |
|---|---|---|
| 400 | `bad_request` | Not the expected JSON, an unknown app, action, provider or language, a missing text or instruction, a malformed history |
| 401 | `not_signed_in` | No session, or it ended |
| 403 | `forbidden` | Browser version: the form token is missing or wrong, or the request came from another site |
| 403 | `no_app_access` | The account may not use `app` |
| 403 | `assist_disabled` | The assistant is off on the server or for the account |
| 412 | `no_key` | No usable key for the provider (none saved, none from the organisation, or the saved key can't be read any more) |
| 413 | `too_large` | More than 400,000 bytes of text (selection, instruction and history together), or a body over 960 KiB |
| 429 | `rate_limited` | More than 20 requests a minute from the account |
| 502 | `provider_error` | The provider refused the key, hit its rate or spending limit, declined the request, timed out or failed; the message says which, with anything that looks like a key removed |
