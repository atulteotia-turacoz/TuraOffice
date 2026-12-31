# AI assistant

TuraPPT can improve, paraphrase, summarize or translate text, answer questions, draft slides and
speaker notes, and write minutes of meeting with an AI model. Two ways, as your administrator
allows on the TuraOffice server:

- **Your ChatGPT plan** (desktop app only): **Continue with ChatGPT** signs in with your own
  ChatGPT account (Go, Plus, Pro or Business; a Business workspace admin must allow it) in your
  browser. The TuraOffice server checks that you may use the assistant and prepares the request
  (`POST /v1/assist/prepare`); TuraPPT then sends it from your computer to OpenAI and the usage
  counts against your ChatGPT plan. This is separate from your TuraOffice account.
- **An API key on your account page** (Claude or OpenAI): the key **you** saved on the TuraOffice
  website (Account › AI assistant), or one your organisation set up. TuraPPT never stores, shows
  or sends a provider key: the request goes to the TuraOffice server (`POST /v1/assist`), which
  calls the provider.

Claude (Anthropic) offers no sign-in that uses a person's Claude plan inside other apps, so in
this pane Claude is only available with an API key. With a Claude plan, use **Claude Desktop**
instead: it works on the open presentation itself (below).

### Consent first

Nothing is sent until you agree to the server's data notice. The pane shows the notice (its
paragraphs and "Notice version N") with **I agree** and **Not now**; agreeing is recorded on the
TuraOffice server for your account (`POST /v1/assist/consent`), not on this computer, and the
server refuses requests without it. **Withdraw consent** at the bottom of the pane stops the
assistant until you agree again. When the notice changes the server asks again (409
`notice_changed` / 428 `consent_required`) and the pane shows the new one.

Administrators can turn the assistant off for everyone, for an organisation or for one account,
and choose which ways (ChatGPT sign-in, API keys) are allowed; the pane then says "The AI
assistant is turned off by your administrator." with the reason.

### The ChatGPT sign-in

- Desktop only. The browser version shows **Continue with ChatGPT** disabled: OpenAI requires
  partner approval before a hosted web app may use it.
- While the browser is open the button is disabled and the pane says "Waiting for the browser…"
  with **Cancel**.
- The sign-in tokens stay **only on this computer**, never on the TuraOffice server and never in
  logs: `chatgpt-signin.json` in the `chatgpt` folder of TuraPPT's settings folder (macOS
  `~/Library/Application Support/TuraPPT/chatgpt`, Linux `~/.config/turappt/chatgpt`), an
  owner-only file (0600) in an owner-only folder (0700); on Windows
  `%LOCALAPPDATA%\TuraPPT\chatgpt`, inside your user profile. A Nightly profile keeps its own.
- After signing in the pane shows "Connected to ChatGPT as (email)", **Disconnect**, the model
  (the first one ChatGPT lists unless you pick another; the choice is kept in the preferences)
  and "Using ChatGPT plan · Manage usage" by the Ask box. A one-time message "You're using your
  ChatGPT plan" explains it the first time.
- **Disconnect** ends the session at OpenAI and deletes the file; when OpenAI doesn't confirm, the
  pane says so (you can disconnect TuraPPT in ChatGPT's settings).
- "Usage limit reached" shows **Manage usage** (https://chatgpt.com/settings/usage) first, then
  Retry. Other messages: plan not eligible, request not supported by plan usage, session ended
  (sign in again), and signed in without allowing plan usage.
- **Untested here**: the real sign-in against OpenAI was never run while building this (tests use
  an in-memory ChatGPT). Try it on a desktop build with a real account before relying on it.

## Claude Desktop

Writers with a Claude subscription can let **Claude Desktop**, signed in with their own Claude
account, read and edit the presentation open in TuraPPT, through TuraPPT's MCP server
(`turappt-cli mcp --claude-desktop`, see [mcp.md](mcp.md)). The requests go under the person's
own Claude plan and Anthropic's terms; TuraPPT never sees Claude credentials.

**Requirements**

- Claude Desktop installed (macOS, Windows or Linux) and signed in with the person's Claude plan.
- TuraPPT desktop app, signed in to TuraOffice, open with the presentation.
- The administrator allows it: the assistant on (for everyone and for the account) and the mode
  `claude_desktop` allowed (Admin › AI assistant, or `turaoffice-admin assist --modes ...`).
- The person agreed to the AI data notice (the same consent as the pane: **I agree** in the AI
  assistant pane, recorded on the TuraOffice server).

**Connect and disconnect.** The AI assistant pane has a section **Use with Claude Desktop**.
**Connect to Claude Desktop** first shows exactly what will change: the configuration file
(`~/Library/Application Support/Claude/claude_desktop_config.json` on macOS,
`%APPDATA%\Claude\claude_desktop_config.json` on Windows, `~/.config/Claude/claude_desktop_config.json`
on Linux) and the entry it adds under `mcpServers`:

```json
{"turappt": {"command": "<the turappt-cli beside the app>",
  "args": ["mcp", "--claude-desktop", "--automation-read-root", "<folder>", "--automation-write-root", "<folder>"]}}
```

**Confirm** writes it: every other server and setting in the file is kept, the old file is
copied to `claude_desktop_config.json.bak`, and the new one replaces it in one step. A file that
isn't valid JSON is refused and left alone. Restart Claude Desktop to apply. **Disconnect** removes
only TuraPPT's entry (also after a confirmation). The same JSON is shown with **Copy** for adding it
by hand (Claude Desktop › Settings › Developer › Edit Config). Without Claude's folder the pane says
"Claude Desktop not found". Commands: `ui.claudeDesktop.status`, `ui.claudeDesktop.connect
{"confirm": true}`, `ui.claudeDesktop.disconnect {"confirm": true}`; without `confirm` they only
show what would change, and an agent can't run them.

**What is checked.** While the entry is there, the open window accepts Claude Desktop on
`127.0.0.1` (the agents link; Preferences › AI Integrations shows the port, and Allow Agent Control
there turns it off). Every request is checked before it runs, and refused with a message saying
what to do when: the person isn't signed in to TuraOffice; the assistant is off for the account;
the administrator doesn't allow `claude_desktop`; the person hasn't agreed to the current notice;
or Claude Desktop was stopped. TuraPPT asks the server again at most every 60 seconds while the
link is on; agreeing or withdrawing in the app applies at once. With TuraPPT closed, Claude
Desktop's calls fail with "TuraPPT isn't open…"; they never run without the window.

**While it works.** The status bar shows "Claude Desktop connected", "Claude Desktop is working…"
while requests come, and **Stop**, which refuses Claude Desktop's requests for the rest of the
session until **Allow again** (`ui.claudeDesktop.stop {"stop": false}`; Claude can't allow itself
again).

**What goes to Claude.** Whatever Claude Desktop asks TuraPPT for: the text of the selection,
slides and speaker notes, the deck's structure, slide images it renders. It goes from your
computer to Anthropic under your Claude plan. The TuraOffice server receives none of it (it only
answers whether you may use the assistant). Remove patient-identifiable or confidential data
first, as the notice says. Edits go through TuraPPT's commands, so **Undo** reverts them. Files
Claude opens or saves stay in `Documents/TuraOffice/Claude/TuraPPT` (or the agent folders set in
Preferences › AI Integrations); saving the presentation to its own place elsewhere is yours to do.

**Tools for writers** (besides the general ones in [mcp.md](mcp.md)): `read_text` (the selection,
the slide's text and notes), `replace_selection`, `insert_text`, `set_text` (a shape's text),
`set_speaker_notes`, `inspect_slide`, `render_slide`.

**Claude on the web** (claude.ai in a browser) can't reach apps on your computer. It uses the
TuraOffice server's connector instead: see [docs/claude-connector.md](../../docs/claude-connector.md).

**Untested here:** a real Claude Desktop was never run against TuraPPT while building this; the
tests use a stand-in configuration file, a stand-in server and the link's real loopback channel.

## Where it is

- **Home › AI assistant** and **Review › AI assistant** (next to Spelling and Thesaurus):
  Assistant (opens the pane), Improve, Paraphrase (Standard, Fluent, Formal, Simple, Shorten,
  Expand) and Summarize. **Review › Language › Translate** translates the selected text.
- **Home › Design Ideas**: Design Ideas (offline arrangements), **AI Ideas** (the assistant's
  designs for the slide) and **Generate Slides** (opens the pane).
- **Right-click selected text**: AI Improve, AI Paraphrase › (modes), AI Summarize, AI Rewrite as
  Diagram.
- **The AI Assistant pane**:
  - the data notice to agree to first, and Withdraw consent;
  - the AI provider: ChatGPT (your ChatGPT plan), Claude or OpenAI (API key on your account
    page), as the server allows; with ChatGPT, Continue with ChatGPT, the account and the model;
  - an Ask box with chat follow-ups (New chat starts over);
  - quick actions on the selected text (or the selected shapes' text): Improve, Summarize,
    Translate (with the target language), Paraphrase modes;
  - slide actions: **Draft slide from prompt** (type what the slide is about in the Ask box; the
    answer's title and bullets fill the current slide when it is empty, else a new Title and
    Content slide after it), **Speaker notes from slide**, **Summarize slide**, **Summarize
    presentation**;
  - **Design with AI** (see below): **Generate slides from prompt**, **Design ideas for this
    slide**, **Rewrite as diagram**;
  - progress with **Cancel** while a request runs (up to about two minutes);
  - the answer, which can be edited, with **Replace**, **Insert**, **Copy** and **Retry** (for a
    slide draft: Add slide; for notes: Put in speaker notes; for minutes: Make slides).

### Design with AI

The model chooses only from our own diagram layouts, styles, colours and icons: the request's
instruction lists them, read from the diagram and icon registries when it is made, so new layouts
and icons are offered without changing the prompts. It answers in JSON, which TuraPPT checks
before building anything with its own commands: unknown diagram kinds are mapped to one of ours
by their words (`SWOT` → matrix, `roadmap` → timeline) or dropped, unknown icons are found by
search or dropped, text is capped (30 slides, 12 bullets, 6 icons a slide), and what was left out
is shown. Each build is one undo step.

- **Generate slides from prompt**: type a topic or paste an outline in the Ask box. The answer
  plans title, section, content and diagram slides with speaker notes and icons; the pane lists
  the planned titles and **Build slides** adds them after the current slide.
- **Design ideas for this slide**: 3 to 6 ideas (the slide's bulleted text as one of our
  diagrams with a style and colours, or icons beside the text); a short answer is filled up with
  ideas computed here. **Apply** puts one on the slide; **More ideas** asks again.
- **Rewrite as diagram**: the selected bulleted text box becomes the diagram the model chose,
  with its items shortened; **Make diagram** applies it.

The requests are the assistant's `ask` with the instruction above, so they follow the same data
notice, consent and administrator switches as every other request; the TuraOffice server needs
no change for them.

Grammar marks (LanguageTool through the TuraOffice server) are unchanged; the AI rewrites sit
next to them in Review and in the right-click menu of selected text.

## Messages

| Server answer | What the pane says |
|---|---|
| 401 | Sign in to TuraOffice to use the AI assistant. |
| 403 `assist_disabled` | The AI assistant is turned off by your administrator. (and the server's reason) |
| 403 `mode_not_allowed` | The server's message (that way of using the assistant isn't allowed) |
| 428 `consent_required`, 409 `notice_changed` | The notice again, to agree to |
| 412 `no_key` | Add your Claude or OpenAI key on the TuraOffice website (Account › AI assistant)… |
| 413 | The text is too long for the AI assistant. Select less text and try again. |
| 429 | Too many AI requests. Wait a minute and try again. |
| 502 `provider_error` | The AI provider didn't answer: (its message) |
| no connection | The AI assistant can't reach the TuraOffice server… |
| ChatGPT `subscription_sharing_usage_limit_exceeded` | Usage limit reached, with Manage usage |
| ChatGPT `subscription_sharing_user_not_eligible` | Your ChatGPT plan can't be used in this app (Go, Plus, Pro or Business)… |
| ChatGPT `subscription_sharing_route_not_supported` | ChatGPT plan usage doesn't support this request. |
| ChatGPT `invalid_grant` | Your ChatGPT session has ended. Continue with ChatGPT to sign in again. |
| ChatGPT `plan_not_allowed` | You're signed in, but using your ChatGPT plan in this app wasn't allowed… |

## Commands

Every change goes through engine commands, so the CLI and MCP can do what the pane does.

| Command | What it does |
|---|---|
| `assist.status {refresh?}` | What the server said (enabled, disabledReason, modes, providers, keys, consent, notice and its version), the ChatGPT sign-in (`chatgpt`: available, signedIn, email, planUsage, models, model, welcomePending, signingIn), the running request and the last answer |
| `assist.run {action?, task?, text?, source?, slide?, instruction?, provider?, language?, followUp?}` | Runs one request. `action` is the server's (ask, improve, paraphrase, fluent, formal, simple, shorten, expand, summarize, translate, continue, mom, explain); `task` is draftSlide, speakerNotes, summarizeSlide, summarizeDeck, mom, generateSlides (needs an instruction or `text`), designIdeas (the slide's text) or rewriteDiagram (the selected text). Without `text` the source is used: the selected text, else the selected shapes' text (`source`: selection, slide, deck, none). Headless it waits and returns `{text, provider, model, truncated}`; in the window it returns `{started}` and `assist.poll` gives the answer |
| `assist.poll` | Takes a finished answer: `{running?, result?}` |
| `assist.cancel` | Forgets the running request (its answer is dropped when it comes; a ChatGPT answer's stream is closed) |
| `assist.chat`, `assist.clearChat` | The follow-up conversation |
| `assist.consent {accept?}` | Agrees to the server's notice (`accept: false` withdraws); `assist.acceptNotice` is the older name |
| `assist.provider {value}`, `assist.setProvider` | `chatgpt`, `claude`, `openai` or `""` (ChatGPT when allowed and available, else the website's choice) |
| `assist.signIn {newAccount?}`, `assist.signInCancel` | Continue with ChatGPT (opens the browser; desktop only), stop waiting |
| `assist.signOut` | Disconnect ChatGPT (ends the session at OpenAI, deletes the tokens on this computer) |
| `assist.models {refresh?}`, `assist.setModel {model}` | The ChatGPT models of the account, the chosen one |
| `assist.dismissWelcome` | Dismisses "You're using your ChatGPT plan" |
| `assist.replace {text}` | Replaces the selected text, or the whole text of the shape being edited or selected; one undo step |
| `assist.insert {text}` | A new paragraph after the selection's, else appended to the selected shape, else a new text box; one undo step |
| `assist.draftSlide {text, newSlide?}` | A reply's title and bullets (markdown headings, `Title:` lines, `-`/`*`/`1.` bullets, indented sub-points) into a slide; one undo step |
| `assist.buildSlides {text}` | A generateSlides answer as slides after the current one → `{first, slides, dropped, mapped}`; one undo step |
| `assist.designIdeas {text, slide?}` | A designIdeas answer checked into 3 to 6 ideas (query) |
| `assist.applyDesignIdea {idea}` | One idea on the current slide (diagram with style and colours, or icons beside the text); one undo step |
| `assist.rewriteDiagram {text, id?}` | A rewriteDiagram answer: the text box becomes that diagram; one undo step |
| `assist.designCatalog` | The diagram layouts, icons, styles and colours the design requests offer (query) |
| `mom.slides {text, parse?, title?, date?}` | Minutes of meeting as slides ([meeting-minutes.md](meeting-minutes.md)) |
| `slide.notes {text}` | Puts a speaker-notes answer in the current slide's notes |

The window's `app.assist` (control channel) opens the pane and runs the same parameters after the
data notice.

The requests need the window's signed-in account, so from a terminal drive a running window
(`turappt-cli mcp --connect 7990`, see `docs/mcp.md`) and call, for example,
`assist.run` with `{"task": "summarizeDeck"}`.

## Limits

- One request at a time; with an API key Cancel can't stop the provider half way, it only drops
  the answer. With ChatGPT it closes the stream.
- The ChatGPT sign-in is not available from `turappt-cli` or MCP without a window; the API-key
  way is.
- Up to 100,000 characters of slide or presentation text are sent; the server refuses requests
  above about 400 KB.
- Nothing is cached or written to disk; the chat lasts for the session.
- Slide drafts use the Title and Content layout of the current slide's master.
