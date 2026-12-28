# AI assistant and meeting minutes

TuraWord can send text to ChatGPT (with your own ChatGPT plan) or, where your administrator allows API keys, to
Claude or OpenAI for writing help, and turn meeting recordings into transcripts and minutes. ChatGPT sign-in and
transcription run in the desktop app; the browser version has the AI assistant only through API keys and cannot
transcribe recordings.

## Consent first

Company policy allows medical document text to go to an AI provider only with each person's explicit consent.

- Opening the pane (Review › AI assistant) shows the TuraOffice server's notice, in paragraphs, with its version
  ("Notice version 2"), and **I agree** / **Not now**. Nothing else is offered, and nothing is sent anywhere, until
  you agree. **Not now** closes the pane.
- The server keeps your consent (with its version and time); it refuses every AI request with 428
  `consent_required` until you agree, and again when the notice changes. If the notice changed while it was
  shown, agreeing fetches the new one to read.
- **Withdraw consent** at the end of the pane (or on the website, Your account › AI assistant) stops the assistant
  for you until you agree again. It doesn't recall text already sent.

## Ways of asking

Your administrator decides (on the server's Admin page, for everyone and per person) whether the assistant is on
and which ways are allowed. The pane's **Provider** list offers:

- **ChatGPT (your ChatGPT plan)**: you sign in with your own ChatGPT account, like signing in to an office app. Each
  request is first checked and built by the TuraOffice server (`POST /v1/assist/prepare`: it applies the on/off
  switches, your consent and the limits, and writes the prompt); then TuraWord sends it from your computer
  straight to OpenAI's Responses API with your own ChatGPT token (`"store": false`, streamed). The server never sees
  your ChatGPT sign-in or the answer.
- **Claude (API key on your account page)** and **OpenAI (API key on your account page)**: only when the
  administrator allows API keys (off by default). The key is saved on the TuraOffice website; the server asks the
  provider (`POST /v1/assist`). TuraWord never sees the key.

There is no "sign in with Claude" option in the pane: Anthropic offers sign-in for identity only, not use of a
Claude subscription in other apps. To use your own Claude plan, work from Claude Desktop instead (next section).

## Claude Desktop

With **Use with Claude Desktop** (at the end of the AI assistant pane) Claude Desktop, signed in with your own
Claude plan, works on the document open in TuraWord: it reads the text or the selection, replaces the selection,
types at the caret and adds comments, through TuraWord's MCP server (`turaword-cli mcp --claude-desktop`). Every
change is an ordinary TuraWord command, so **Undo** takes it back.

Requirements:

- Claude Desktop installed on this computer (macOS, Windows or Linux) and signed in with your own Claude account
  and plan. Requests count against that plan, under Anthropic's terms.
- The TuraWord desktop app, signed in to TuraOffice. The browser version can't do this.
- Your administrator allows the assistant and the way `claude_desktop` (Admin › AI assistant; on by default where
  the server offers it). The administrator can turn it off for everyone or for one account at any time.
- You agreed to the AI data notice (the pane's consent screen). Withdrawing consent stops Claude Desktop too.

What goes to Claude: only what Claude asks TuraWord for while you work with it in Claude Desktop, for example the
document's text, the selection, or a page picture. It goes from your computer to Anthropic under your Claude
account; the TuraOffice server sees none of it. Remove patient-identifiable or confidential data first, as the
notice asks.

How to connect and disconnect:

1. In the AI assistant pane, **Connect to Claude Desktop**. TuraWord shows exactly what will change: Claude
   Desktop's configuration file (`~/Library/Application Support/Claude/claude_desktop_config.json` on macOS,
   `%APPDATA%\Claude\claude_desktop_config.json` on Windows, `~/.config/Claude/claude_desktop_config.json` on
   Linux) gets one entry, `turaword`, under `mcpServers`, running the `turaword-cli` installed beside the app with
   `mcp --claude-desktop` and the Claude folder as both automation roots. Other servers and settings stay as they
   are, the old file is kept as `claude_desktop_config.json.bak`, and a file that isn't valid JSON is refused,
   never overwritten.
2. **Confirm and connect**, then restart Claude Desktop (it reads the file when it starts).
3. **Disconnect from Claude Desktop** removes only the `turaword` entry (again after a confirmation) and turns the
   link off.

The pane also shows the entry as JSON with **Copy the configuration**, to add it by hand (Claude Desktop ›
Settings › Developer › Edit Config). Its state reads Connected, Not connected, Claude Desktop not found, Restart
Claude Desktop to apply the change, or that the entry points to another program (connect again to update it).

While connected:

- TuraWord serves Claude Desktop on `127.0.0.1` only, with a token in its settings folder that never crosses the
  wire (the window and the client prove they hold it). The choice is kept between runs (`claudeDesktop` in the
  preferences); the link is off in Nightly and while preferences are off.
- Every request is checked first: signed in to TuraOffice, the assistant and `claude_desktop` allowed, the current
  notice agreed to, and not stopped. Otherwise Claude gets a sentence saying what to do (sign in, agree in the
  pane, ask your administrator). TuraWord asks the server again at most every minute, and at once when you agree or
  withdraw.
- Claude opens and saves files only in `Documents/TuraOffice/Claude/TuraWord`; saving the open document to its own
  place elsewhere is yours to do. Claude can't type keys, click, take screenshots of the window or change this
  setting.
- The status bar says **Claude Desktop connected**, and **Claude Desktop is working…** while it acts. Its menu (or
  the pane) has **Stop Claude Desktop**, which refuses every further request in this session, and **Allow Claude
  Desktop again**.
- Script: `ui.claudeDesktop {"action": "status"|"connect"|"disconnect"|"cancel"|"stop"|"allow", "confirm"?: true}`.
  Connect and Disconnect change the file only with `"confirm": true`; without it they return what would change.
  Claude's own requests can't run it.

Claude on the web (claude.ai) can't reach apps on your computer. It works with TuraOffice through the TuraOffice
server's connector instead, where the administrator offers it: see [the connector](../../docs/claude-connector.md).

## Continue with ChatGPT (desktop)

- **Continue with ChatGPT** opens your browser at OpenAI's sign-in page. Sign in and allow TuraWord to use your
  ChatGPT plan; the browser then returns to TuraWord (a listener on `127.0.0.1`, path `/auth/callback`). While
  waiting the button is disabled and **Cancel Sign-in** stops it.
- Plans that can be used: ChatGPT Go, Plus, Pro and Business (in a Business workspace the admin must allow using
  the plan in other apps). Others get "Your ChatGPT plan can't be used in this app".
- After the first sign-in a one-time message at the top of the pane says **You're using your ChatGPT plan**; the
  focus moves to its **Got it**, and the rest of the pane appears once it is dismissed.
- The pane then shows **Connected to ChatGPT as** your email with **Disconnect**, the **Model** list (the models
  your account may use, in OpenAI's order; the first is used until you pick another), and **Using ChatGPT plan**
  with a **Manage usage** link (chatgpt.com/settings/usage) beside the prompt box.
- **Usage limit reached** shows **Manage usage** as the main action. A session that ended, or a sign-in that
  didn't allow plan use, offers **Continue with ChatGPT** again.
- **Disconnect** ends the session at OpenAI (revokes it) and clears the sign-in on this computer. When OpenAI
  can't confirm it, the pane says so; you can also disconnect TuraWord in ChatGPT's settings.
- Your ChatGPT sign-in is kept only on this computer, in `chatgpt/chatgpt-signin.json` inside TuraWord's settings
  folder (macOS `~/Library/Application Support/TuraWord`, Windows `%APPDATA%\TuraWord`, Linux
  `~/.config/turaword`). The file is readable only by you (`0600` in a `0700` folder on macOS and Linux; on Windows
  it sits in your own profile folder). It never reaches the TuraOffice server and is never logged. Tokens are
  refreshed before they expire.
- The browser version can't sign in with ChatGPT: OpenAI allows it for apps that run on your computer, and a hosted
  web version needs OpenAI's approval. The option is shown disabled there, with that explanation; API keys still
  work in the browser when the administrator allows them.
- The sign-in follows OpenAI's guide for open-source and locally run apps (PKCE, a fresh state and nonce, the ID
  token's signature checked, the plan permission checked). It is implemented in `libs/craft-chatgpt-signin` (kept
  identical in TuraPPT and TuraExcel) and tested against a local stand-in for OpenAI; a real sign-in with a ChatGPT
  account has not been tried from this repository yet.

## Using the assistant

- **AI Assistant** opens the pane beside the page. **Rewrite** lists the quick actions.
- On the selection: **Improve Writing**, **Paraphrase** (Standard, Fluent, Formal, Simple, Shorten, Expand),
  **Summarize**, **Translate** (into a language you pick), **Continue Writing** (from the text before the
  caret when nothing is selected) and **Minutes of Meeting**.
- **Ask**: type a question or instruction about the selection, or anything. Later questions are follow-ups
  that send the conversation so far; **New Conversation** starts again.
- The reply shows in the pane with **Replace Selection**, **Insert Below**, **Copy** and **Retry**. Inserting
  is one Undo step.
- While waiting the pane says so and offers **Cancel**. With ChatGPT, Cancel stops reading the answer and closes
  the connection; with an API key the reply is dropped when it arrives (the provider may still finish it).
- Messages say what to do when the administrator turned the assistant off ("The AI assistant is turned off by
  your administrator."), when no way of asking is allowed, when there is no key, when you are signed out of
  TuraOffice, and when the server can't be reached.
- The text menu on a selection has **AI: Improve**, **AI: Paraphrase** and **AI: Summarize**.

Automation (`turaword-cli run`, MCP, the control channel): `assist.status`, `assist.consent {"accept"}`
(`assist.acceptNotice` is its former name), `assist.signIn {"newAccount"?}`, `assist.signInCancel`,
`assist.signOut`, `assist.models {"refresh"?}`, `assist.setModel {"model"}`, `assist.setProvider {"provider":
"chatgpt"|"claude"|"openai"}`, `assist.dismissWelcome`, `assist.run {"action", "instruction"?, "text"?,
"provider"?, "language"?, "followUp"?, "acceptNotice"?}`, `assist.insert {"mode": "replace"|"below"|"cursor"}`,
`assist.cancel`, `assist.clear`, `assist.mom`. In the CLI a request (and a sign-in) finishes before the command
returns; in the window it runs in the background (`ui.assist` drives the pane).

## Transcribing recordings (Home › Voice › Transcribe Recording…)

Uses TuraWord's own speech recogniser (Whisper, run on this computer; download the model once in the Dictate
pane). Nothing is sent anywhere.

- Formats: WAV, MP3, M4A/MP4 (AAC or ALAC), Ogg (Opus or Vorbis), FLAC, WebM/Matroska (Opus), AIFF. At most
  1 GB and three hours. Decoding uses craft-audio's own decoders (MIT/Apache-2.0); its MPL-licensed fallback
  is not built in, so CAF and other rarer formats are refused with a message.
- The recording is mixed to mono, resampled to 16 kHz and transcribed in windows of under 30 seconds, cut at
  the quietest moment near each limit. The Dictate pane shows "part n of m" with a progress bar and
  **Cancel Transcription**.
- Language: the Dictate pane's choice (the editing language, Detect, or a language such as Hindi).
- **Start each paragraph with its time in the recording** puts `[h:mm:ss]` before each window's text.
- The transcript goes in at the caret, one paragraph per window, one Undo step.
- Script: `tools.transcribe {"path", "language"?, "timestamps"?, "insert"?}`.

**Record Meeting** (macOS and Windows) records the microphone to a 16-bit WAV file in Documents › TuraWord
Recordings; when it stops, the Dictate pane offers **Transcribe the Recording**. Ask everyone's consent before
recording. Linux, BSD and the browser have no recorder yet.

## Minutes of Meeting (Home › Voice, Review › Rewrite, the AI pane)

From the selected transcript, or the one just made (the Dictate pane's **Minutes of Meeting from the
Transcript**), a new document with: Title, Date, Attendees, Agenda, Discussion, Decisions, an **Action
items** table (Action, Owner, Due date) and Next meeting, as real Heading 1 headings, bulleted lists and a
table.

- With the AI assistant ready (its notice agreed to, and signed in to ChatGPT or with a key), the transcript is sent
  with action `mom` and an
  instruction asking for a plain labelled layout. The reply is read forgivingly (labels in any case, with
  Markdown headings or bold, numbered or bulleted items, action items as `action | owner | due` lines or a
  Markdown table). A reply without that layout goes in as the minutes' text.
- Without the assistant, the template is made with the transcript under Discussion.
- Script: `assist.mom {"transcript"?, "useAi"?, "newDocument"?, "title"?, "date"?}`.

## Known limits

- Use with Claude Desktop has been tested with a stand-in configuration file and in-process requests, not with a
  real Claude Desktop.

- Cancel can't stop an API-key request the server has already passed to the provider.
- One ChatGPT account at a time: **Continue with ChatGPT** signs in again with the account registered on this
  computer (`assist.signIn {"newAccount": true}` registers another).
- The real ChatGPT sign-in and requests have only been tested against a local stand-in for OpenAI, not with a real
  ChatGPT account.
- Long recordings are held in memory at 16 kHz (about 230 MB for an hour), and the whole file is read first.
- The browser version has no speech recogniser: Transcribe Recording and Record Meeting are disabled there,
  with a tooltip saying why. Minutes of Meeting from selected text works with the AI assistant.
- There is no speaker separation: the transcript does not say who spoke.
