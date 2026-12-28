# AI assistant

TuraExcel's AI assistant answers questions about the selected data, writes formulas from a
description, explains formulas, summarizes data and finds trends in it, and cleans up text cells.
It works on the desktop and in the browser version, through the TuraOffice server, with the Claude
or OpenAI key the person saved on the TuraOffice website (their account page, AI assistant
section). The app never sees, stores or sends a provider key.

## Where it is

- **Formulas › AI Assistant**: the AI Assistant button opens the pane; Write a Formula, Explain
  Formula and Clean Up Text open it on that task.
- **Right-click on cells**: AI: Explain Formula (sends the active cell's formula at once) and AI: Ask
  About Selection.

The pane has a provider picker ("Claude", "ChatGPT (OpenAI)"; a provider without a key says so
and links to the account page) and six tasks:

| Task | What is sent | What comes back |
|---|---|---|
| Ask about data | the question, the selected cells and the conversation so far | an answer; follow-up questions continue the conversation (New conversation starts again) |
| Write a formula | the description, the target cell and up to 20 rows of the data around it | the formula and an explanation; **Insert in active cell** enters it (one undo step) after the formula parser accepts it, otherwise the parser's error is shown and Insert is off; **Copy** |
| Explain formula | the active cell, its formula and its value | an explanation; Copy |
| Summarize data / Find trends | the selected cells | a summary, or the trends, patterns and outliers; Copy |
| Clean up text | the selected text cells, together in one request as a JSON array (Improve or Paraphrase) | a preview, before → after, one checkbox per cell; **Apply selected changes** puts them in as one undo step |

Every answer has **Retry**. While a request runs the pane shows a spinner and **Cancel**. Cancel stops waiting; the provider may still finish the request, but its
answer is dropped.

Before the first request the pane asks the person to confirm that the cells or text go through the
TuraOffice server to the provider they picked and may include medical or patient information
(`assist.acceptNotice`; kept in the app's preferences).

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

## Commands (CLI and MCP)

| Command | Does |
|---|---|
| `assist.status {refresh?}` | whether the assistant can be reached, the server's providers and keys, the data notice, the request running and the last outcome |
| `assist.run {action, instruction?, source?, range?, sheet?, maxRows?, history?, provider?, language?}` | sends a request. `action` is `ask`, `summarize`, `formula`, `explain`, `improve`, `paraphrase` (or another server action); `source` is `selection`, `formula`, `cells` or `none`. Formula answers come with `formula: {formula, valid, error}` |
| `assist.context {source?, range?, maxRows?}` | what `assist.run` would send; sends nothing |
| `assist.insertFormula {formula, cell?, sheet?}` | checks the formula with the parser and enters it (journaled, one undo step) |
| `assist.applyText {cells: [{cell, text}], sheet?}` | puts the text in the cells as text (journaled, one undo step) |
| `assist.cancel`, `assist.tick`, `assist.acceptNotice {accepted?}` | cancel, apply background answers, the data notice |

In the CLI and MCP a request finishes before `assist.run` returns. Its errors start with the kind
in brackets: `[noKey]` (no key saved: add one on the account page), `[assistDisabled]` (turned off
for the organisation), `[offline]`, `[signedOut]`, `[noAccess]`, `[rateLimited]`, `[tooLarge]`,
`[providerError]`, `[rejected]` (the server's `bad_request`, or `forbidden` when the browser page's
session token is stale), `[server]`. In the window and the browser the request runs off the
UI thread (`{started, id}`) and `assist.tick` reports `done` or `failed`.

## Server

`GET /v1/assist` and `POST /v1/assist` on the TuraOffice account server (`accounts/`), with the
signed-in session (bearer token on the desktop, the website's cookie and CSRF token in the browser);
the client is `crates/account/src/assist.rs`, tested against the in-memory `fake_assist.rs`.
Requests have a 180-second timeout on the desktop (the server gives a provider up to 170 seconds);
more than 400,000 bytes of text (data, instruction and history together) or a body over 960 KiB is
refused before it is sent. The server's API is described in `docs/ai-assistant.md` at the
repository root.

## Not done

- No streaming: the answer appears when it is complete.
- Cancel doesn't stop the provider; the request still counts against the account's limits.
- Formulas are checked for syntax only: a formula naming a function TuraExcel doesn't have, or a
  wrong range, is inserted and shows its error in the cell.
- The interface text is English in every language for now (the translation catalogues fall back
  to English).
- Tested against the in-memory server only; not yet run against the live server's endpoint.
