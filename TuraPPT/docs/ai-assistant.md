# AI assistant

TuraPPT can ask Claude or ChatGPT (OpenAI) to improve, paraphrase, summarize or translate text,
answer questions, draft slides and speaker notes, and write minutes of meeting. It uses the
provider key **you** saved on the TuraOffice website (Account › AI assistant), or one your
organisation set up. TuraPPT never stores, shows or sends a provider key: every request goes to
the TuraOffice server with your sign-in (`GET`/`POST /v1/assist`), and the server calls the
provider.

## Where it is

- **Home › AI assistant** and **Review › AI assistant** (next to Spelling and Thesaurus):
  Assistant (opens the pane), Improve, Paraphrase (Standard, Fluent, Formal, Simple, Shorten,
  Expand) and Summarize. **Review › Language › Translate** translates the selected text.
- **Right-click selected text**: AI Improve, AI Paraphrase › (modes), AI Summarize.
- **The AI Assistant pane**:
  - the AI provider: Claude, ChatGPT (OpenAI), or the one chosen on the website;
  - an Ask box with chat follow-ups (New chat starts over);
  - quick actions on the selected text (or the selected shapes' text): Improve, Summarize,
    Translate (with the target language), Paraphrase modes;
  - slide actions: **Draft slide from prompt** (type what the slide is about in the Ask box; the
    answer's title and bullets fill the current slide when it is empty, else a new Title and
    Content slide after it), **Speaker notes from slide**, **Summarize slide**, **Summarize
    presentation**;
  - progress with **Cancel** while a request runs (up to about two minutes);
  - the answer, which can be edited, with **Replace**, **Insert**, **Copy** and **Retry** (for a
    slide draft: Add slide; for notes: Put in speaker notes; for minutes: Make slides).

Grammar marks (LanguageTool through the TuraOffice server) are unchanged; the AI rewrites sit
next to them in Review and in the right-click menu of selected text.

Before the first request the pane shows a data notice (the text goes to the provider you picked,
with your key) and asks you to confirm it once; the confirmation is kept in the preferences.

## Messages

| Server answer | What the pane says |
|---|---|
| 401 | Sign in to TuraOffice to use the AI assistant. |
| 403 `assist_disabled` | The AI assistant is turned off for your account. Ask your administrator. |
| 412 `no_key` | Add your Claude or OpenAI key on the TuraOffice website (Account › AI assistant)… |
| 413 | The text is too long for the AI assistant. Select less text and try again. |
| 429 | Too many AI requests. Wait a minute and try again. |
| 502 `provider_error` | The AI provider didn't answer: (its message) |
| no connection | The AI assistant can't reach the TuraOffice server… |

## Commands

Every change goes through engine commands, so the CLI and MCP can do what the pane does.

| Command | What it does |
|---|---|
| `assist.status {refresh?}` | What the server said (enabled, providers, keys, notice), the running request and the last answer |
| `assist.run {action?, task?, text?, source?, slide?, instruction?, provider?, language?, followUp?}` | Runs one request. `action` is the server's (ask, improve, paraphrase, fluent, formal, simple, shorten, expand, summarize, translate, continue, mom, explain); `task` is draftSlide, speakerNotes, summarizeSlide, summarizeDeck or mom. Without `text` the source is used: the selected text, else the selected shapes' text (`source`: selection, slide, deck, none). Headless it waits and returns `{text, provider, model, truncated}`; in the window it returns `{started}` and `assist.poll` gives the answer |
| `assist.poll` | Takes a finished answer: `{running?, result?}` |
| `assist.cancel` | Forgets the running request (its answer is dropped when it comes) |
| `assist.chat`, `assist.clearChat` | The follow-up conversation |
| `assist.acceptNotice {accept?}` | Confirms the data notice |
| `assist.provider {value}` | `claude`, `openai` or `""` (the website's choice) |
| `assist.replace {text}` | Replaces the selected text, or the whole text of the shape being edited or selected; one undo step |
| `assist.insert {text}` | A new paragraph after the selection's, else appended to the selected shape, else a new text box; one undo step |
| `assist.draftSlide {text, newSlide?}` | A reply's title and bullets (markdown headings, `Title:` lines, `-`/`*`/`1.` bullets, indented sub-points) into a slide; one undo step |
| `mom.slides {text, parse?, title?, date?}` | Minutes of meeting as slides ([meeting-minutes.md](meeting-minutes.md)) |
| `slide.notes {text}` | Puts a speaker-notes answer in the current slide's notes |

The window's `app.assist` (control channel) opens the pane and runs the same parameters after the
data notice.

The requests need the window's signed-in account, so from a terminal drive a running window
(`turappt-cli mcp --connect 7990`, see `docs/mcp.md`) and call, for example,
`assist.run` with `{"task": "summarizeDeck"}`.

## Limits

- One request at a time; Cancel can't stop the provider half way, it only drops the answer.
- Up to 100,000 characters of slide or presentation text are sent; the server refuses requests
  above about 400 KB.
- Nothing is cached or written to disk; the chat lasts for the session.
- Slide drafts use the Title and Content layout of the current slide's master.
