# AI assistant

TuraExcel's AI assistant answers questions about the selected data, writes formulas from a
description, explains formulas, summarizes data and finds trends in it, and cleans up text cells.
Each person connects their own AI account, after agreeing to the TuraOffice server's notice:

- **ChatGPT (your ChatGPT plan)**, desktop app only: **Continue with ChatGPT** signs in with
  OpenAI's "Sign in with ChatGPT" in the system browser, and requests use the usage included in the
  person's ChatGPT plan (Go, Plus, Pro or Business; on Business a workspace admin must allow it).
  The TuraOffice server checks each request (consent, the administrator's switches, limits) and
  builds the prompt (`POST /v1/assist/prepare`); the app then sends it from this computer to OpenAI
  with the person's own sign-in. Claude offers no comparable sign-in to use a Claude plan inside
  another app; people with a Claude plan use **Claude Desktop** instead (below).
- **Claude (API key on your account page)** and **OpenAI (API key on your account page)**, desktop
  and browser: through the TuraOffice server with the key the person saved on the TuraOffice
  website (their account page, AI assistant section). The app never sees, stores or sends a
  provider key.

The administrator can turn the assistant off for everyone, an organisation or a person, and allow
either way of using it (the server's `modes`): the pane then says "The AI assistant is turned off
by your administrator." with the server's reason, or offers only what is allowed.

## Where it is

- **Formulas › AI Assistant**: the AI Assistant button opens the pane; Write a Formula, Explain
  Formula and Clean Up Text open it on that task.
- **Right-click on cells**: AI: Explain Formula (sends the active cell's formula at once) and AI: Ask
  About Selection.

Before anything else the pane shows the server's notice, in paragraphs, with "Notice version N"
and **I agree** / **Not now** (`assist.consent`). Consent is kept on the server with the notice
version; when the notice changes the person is asked again. Nothing is sent to an AI provider, or
to the server for an answer, before it. **Withdraw consent** at the bottom of the pane takes it
back.

Then the pane has a provider picker ("ChatGPT (your ChatGPT plan)" when the administrator allows
it and this is the desktop app; "Claude (API key on your account page)" and "OpenAI (API key on
your account page)" when API keys are allowed and the server lists them; a provider without a key
says so and links to the account page). With ChatGPT:

- Not signed in: a **Use your ChatGPT plan** card with **Continue with ChatGPT**. While the browser
  is open the button is off, with "Waiting for the browser…" and **Cancel**.
- Signed in: "Connected to ChatGPT as <email>" with **Disconnect** (ends the session at OpenAI and
  deletes the tokens on this computer; if OpenAI didn't confirm, the pane says so and points to
  ChatGPT's settings), and a model picker (the models OpenAI lists for the account; the first by
  default; kept in the preferences).
- **Using ChatGPT plan** with a **Manage usage** link (https://chatgpt.com/settings/usage) beside
  the request button, and once after the first sign-in a **You're using your ChatGPT plan** message
  with **Got it**.
- When the plan's limit is reached: "Usage limit reached" with **Manage usage** as the main action
  (no Retry). Other messages: the plan isn't eligible (Go, Plus, Pro or Business; a Business admin
  must allow it), the route isn't supported, sign in again, using the plan wasn't allowed at
  sign-in.
- In the browser version **Continue with ChatGPT** is shown turned off, explaining that signing in
  with ChatGPT works only in the desktop app: OpenAI requires partner approval for hosted web apps.

And six tasks:

| Task | What is sent | What comes back |
|---|---|---|
| Ask about data | the question, the selected cells and the conversation so far | an answer; follow-up questions continue the conversation (New conversation starts again) |
| Write a formula | the description, the target cell and up to 20 rows of the data around it | the formula and an explanation; **Insert in active cell** enters it (one undo step) after the formula parser accepts it, otherwise the parser's error is shown and Insert is off; **Copy** |
| Explain formula | the active cell, its formula and its value | an explanation; Copy |
| Summarize data / Find trends | the selected cells | a summary, or the trends, patterns and outliers; Copy |
| Clean up text | the selected text cells, together in one request as a JSON array (Improve or Paraphrase) | a preview, before → after, one checkbox per cell; **Apply selected changes** puts them in as one undo step |

Every answer has **Retry**. While a request runs the pane shows a spinner and **Cancel**. With
ChatGPT, Cancel stops reading OpenAI's answer and closes the connection. With an API key, Cancel
stops waiting; the provider may still finish the request, but its answer is dropped.

## The ChatGPT sign-in stays on this computer

The sign-in is OpenAI's flow for open-source apps (`third_party/craft-chatgpt-signin`): a loopback
redirect to `127.0.0.1/auth/callback`, PKCE, and the `chatgpt.tokens.use.direct` scope. The tokens
are stored only on this computer, in `chatgpt/` inside TuraExcel's settings folder
(`~/Library/Application Support/TuraExcel/chatgpt/` on macOS, `%APPDATA%\TuraExcel\chatgpt\` on
Windows, `$XDG_CONFIG_HOME/turaexcel/chatgpt/` or `~/.config/turaexcel/chatgpt/` elsewhere; a
nightly profile has its own folder), in a file only the user can read (the folder 0700 and the file
0600 on macOS and Linux; on Windows it sits in the person's own profile folder). They are never sent to the TuraOffice server and never written to logs.

## What is sent

The selected cells (a single selected cell means all the sheet's used cells; a whole-column
selection is cut to the used cells) are sent as tab-separated text:

```
Sheet: Sales
Range: A1:C3
Row	A	B	C
1	Region	Q1	Q2
2	North	10	12
3	South	8	9
```

Values are sent as they are shown (with their number formats), not formulas. Limits: 200 rows by
default (`maxRows`, at most 2,000), 50 columns, 500 characters per cell (longer text ends in `…`),
100,000 characters in all. When rows or columns are left out the request and the answer say so
("Only the first 200 of 1,000 rows were sent."). Clean up text sends at most 50 text cells in one
request (the server allows 20 requests a minute per account) as the server's `ask` action with an
instruction to answer with a JSON array of the same length; an answer that isn't one is reported
("couldn't be read", Retry) and nothing changes. Formulas, numbers, dates and empty cells are left
alone. Follow-up questions send at most the last 40 messages, trimmed to alternate from a question
to an answer as the server requires. The answer is asked for in the interface's language. A formula hidden by sheet
protection is not sent for Explain formula.

## Claude Desktop

People with a Claude plan can let **Claude Desktop** (Anthropic's desktop app, signed in with their
own Claude account) read and change the workbook open in TuraExcel, through TuraExcel's MCP server.
The conversation and the model are Claude Desktop's, under the person's Claude plan; TuraExcel
answers its tool calls.

**Requirements**

- Claude Desktop installed and signed in with the person's own Claude plan, on the same computer.
- The TuraExcel desktop app (not the browser version), signed in to TuraOffice.
- The administrator allows the `claude_desktop` mode (Admin › AI assistant, or
  `turaoffice-admin assist --modes …`), and the assistant is on for the person.
- The person agreed to the current data notice in the AI assistant pane.

**Connect and disconnect.** At the end of the AI assistant pane, **Use with Claude Desktop** shows
whether TuraExcel is connected (Connected / Not connected / Claude Desktop not found / Restart
Claude Desktop to apply). **Connect to Claude Desktop** first shows exactly what changes: the path of
Claude Desktop's configuration file (macOS `~/Library/Application Support/Claude/`, Windows
`%APPDATA%\Claude\`, Linux `~/.config/Claude/`, file `claude_desktop_config.json`, as Anthropic's
"Connect to local MCP servers" guide on modelcontextprotocol.io describes), the entry it adds under
`mcpServers`:

```json
{"mcpServers": {"turaexcel": {
  "command": "/Applications/TuraExcel.app/Contents/MacOS/turaexcel-cli",
  "args": ["mcp", "--claude-desktop",
           "--automation-read-root", "/Users/you/Documents/TuraOffice/Claude/TuraExcel",
           "--automation-write-root", "/Users/you/Documents/TuraOffice/Claude/TuraExcel"]}}}
```

and that every other server and setting stays as it is. **Confirm and connect** saves the old file
as `claude_desktop_config.json.bak`, then replaces the file in one step. A file that isn't valid JSON
is refused and left untouched. **Disconnect** removes only the `turaexcel` entry. Restart Claude
Desktop after either. **Set it up by hand** shows the same entry with **Copy**. The commands are
`ui.claudeDesktop.status`, `ui.claudeDesktop.connect {"confirm": true}` and
`ui.claudeDesktop.disconnect {"confirm": true}` (without `confirm` they only describe the change; an
agent can't run them).

**Consent and the administrator's rules.** While connected, the window checks every request from
Claude Desktop: signed in, the assistant on, the `claude_desktop` mode allowed, the current notice
agreed to. Otherwise the tool call fails with what to do, and nothing changes. The server's answer
is asked again at most every 60 seconds; withdrawing consent in the pane stops Claude Desktop at
once. The status bar shows **Claude Desktop connected** (or **Claude Desktop is working…** while
requests arrive) with **Stop**, which refuses every further request for this session until **Allow
again**.

**What goes to Claude.** Only what Claude Desktop asks TuraExcel for through its tools, when you ask
Claude to work on the workbook: cell values, formulas and the selection it reads, and the results of
the commands it runs. It goes from TuraExcel to Claude Desktop on this computer and from there to
Anthropic under your Claude plan and Anthropic's terms; the TuraOffice server sees none of it. The
notice's rules apply: don't let Claude read patient-identifiable or confidential data your
organisation doesn't allow to leave.

**Files.** Claude Desktop can open and save files only in `Documents/TuraOffice/Claude/TuraExcel`;
saving the open workbook elsewhere stays the person's job.

**Claude in the browser** (claude.ai) can't reach an app on this computer. It uses the TuraOffice
server's connector instead: see `docs/claude-connector.md` at the repository root.

## Commands (CLI and MCP)

| Command | Does |
|---|---|
| `assist.status {refresh?}` | whether the assistant can be reached, the server's modes, providers and keys, the notice and the consent, the ChatGPT sign-in (`chatgpt: {supported, allowed, signedIn, email, planUsage, models, model, welcomePending, signingIn, …}`), the provider in use, the request running and the last outcome |
| `assist.consent {accept?, version?}` | agree to the notice (the version shown) or withdraw (`accept: false`); `assist.acceptNotice {accepted?}` is the older name |
| `assist.signIn {newAccount?}`, `assist.signInCancel`, `assist.signOut` | Continue with ChatGPT, stop waiting for the browser, Disconnect: in the desktop app's window only (and through `--connect` to it); the CLI's and MCP's own sessions never open the ChatGPT sign-in (`[desktopOnly]`) |
| `assist.models {refresh?}`, `assist.setModel {model}`, `assist.setProvider {provider}`, `assist.dismissWelcome` | the ChatGPT models, the model and provider to use (kept in the preferences), the one-time plan message read |
| `assist.run {action, instruction?, source?, range?, sheet?, maxRows?, history?, provider?, language?}` | sends a request. `action` is `ask`, `summarize`, `formula`, `explain`, `improve`, `paraphrase` (or another server action); `source` is `selection`, `formula`, `cells` or `none`. Formula answers come with `formula: {formula, valid, error}` |
| `assist.context {source?, range?, maxRows?}` | what `assist.run` would send; sends nothing |
| `assist.insertFormula {formula, cell?, sheet?}` | checks the formula with the parser and enters it (journaled, one undo step) |
| `assist.applyText {cells: [{cell, text}], sheet?}` | puts the text in the cells as text (journaled, one undo step) |
| `assist.cancel`, `assist.tick` | cancel, apply background answers |

In the CLI and MCP a request finishes before `assist.run` returns. Its errors start with the kind
in brackets: `[consentRequired]` (agree to the notice first), `[noticeChanged]`, `[noKey]` (no key
saved: add one on the account page), `[assistDisabled]` (turned off by the administrator),
`[modeNotAllowed]` (that way of using it is turned off), `[usageLimit]`, `[notEligible]`,
`[routeNotSupported]`, `[chatgptSignIn]` (sign in with ChatGPT, again), `[desktopOnly]`,
`[chatgptError]`, `[offline]`, `[signedOut]`, `[noAccess]`, `[rateLimited]`, `[tooLarge]`,
`[providerError]`, `[rejected]` (the server's `bad_request`, or `forbidden` when the browser page's
session token is stale), `[server]`. In the window and the browser the request runs off the
UI thread (`{started, id}`) and `assist.tick` reports `done` or `failed`.

## Server

`GET /v1/assist`, `POST /v1/assist`, `POST /v1/assist/consent` and `POST /v1/assist/prepare` on
the TuraOffice account server (`accounts/`), with the
signed-in session (bearer token on the desktop, the website's cookie and CSRF token in the browser);
the client is `crates/account/src/assist.rs`, tested against the in-memory `fake_assist.rs`.
Requests have a 180-second timeout on the desktop (the server gives a provider up to 170 seconds);
more than 400,000 bytes of text (data, instruction and history together) or a body over 960 KiB is
refused before it is sent. The server's API is described in `docs/ai-assistant.md` at the
repository root.

## Not done

- **The real ChatGPT sign-in and OpenAI requests are untested here**: they are tested only against
  the in-memory `FakePlan` (no browser, no network). Using it for real needs TuraExcel registered
  with OpenAI for Sign in with ChatGPT and a check with a real ChatGPT account.
- No streaming in the pane: the answer appears when it is complete (ChatGPT answers are streamed
  from OpenAI but shown at the end).
- With an API key, Cancel doesn't stop the provider; the request still counts against the account's
  limits.
- Formulas are checked for syntax only: a formula naming a function TuraExcel doesn't have, or a
  wrong range, is inserted and shows its error in the cell.
- The interface text is English in every language for now (the translation catalogues fall back
  to English).
- Tested against the in-memory server only; not yet run against the live server's endpoints.
- **Claude Desktop has not been run for real here**: the configuration file is tested in temporary
  folders and the link against the framework's control server; no test starts Claude Desktop or
  reads its real configuration. The server's `claude_desktop` mode must be listed by the TuraOffice
  server for the gate to let Claude Desktop in.
