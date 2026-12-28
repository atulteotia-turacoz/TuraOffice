# AI assistant and meeting minutes

TuraWord can send text to Claude or ChatGPT (OpenAI) for writing help, and turn meeting recordings into
transcripts and minutes. Both run in the desktop app; the browser version has the AI assistant but cannot
transcribe recordings.

## AI assistant (Review › AI assistant)

The person saves their own Claude or OpenAI key on the TuraOffice website (account page, AI assistant
section). TuraWord never sees, stores or sends a key: it asks the TuraOffice server (`GET`/`POST /v1/assist`,
with the signed-in session), and the server calls the provider.

- **AI Assistant** opens a pane beside the page. **Rewrite** lists the quick actions.
- Before the first request the pane shows the server's data notice (medical or personal text you send goes
  to the provider you choose) and asks you to agree once. The answer is kept in the settings.
- On the selection: **Improve Writing**, **Paraphrase** (Standard, Fluent, Formal, Simple, Shorten, Expand),
  **Summarize**, **Translate** (into a language you pick), **Continue Writing** (from the text before the
  caret when nothing is selected) and **Minutes of Meeting**.
- **Ask**: type a question or instruction about the selection, or anything. Later questions are follow-ups
  that send the conversation so far; **New Conversation** starts again.
- The reply shows in the pane with **Replace Selection**, **Insert Below**, **Copy** and **Retry**. Inserting
  is one Undo step.
- **Provider** appears when keys for both are saved.
- While waiting the pane says so and offers **Cancel**. Cancel drops the reply when it arrives; the
  provider may still finish the request it was sent.
- Messages say what to do when there is no key (with a button for the account page), when the
  organisation turned the assistant off, when you are signed out, and when the server can't be reached.
- The text menu on a selection has **AI: Improve**, **AI: Paraphrase** and **AI: Summarize**.

Automation (`turaword-cli run`, MCP, the control channel): `assist.status`, `assist.acceptNotice`,
`assist.run {"action", "instruction"?, "text"?, "provider"?, "language"?, "followUp"?}`, `assist.insert
{"mode": "replace"|"below"|"cursor"}`, `assist.cancel`, `assist.clear`, `assist.mom`. In the CLI a request
finishes before the command returns; in the window it runs in the background (`ui.assist` drives the pane).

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

- With the AI assistant ready (and its notice agreed to), the transcript is sent with action `mom` and an
  instruction asking for a plain labelled layout. The reply is read forgivingly (labels in any case, with
  Markdown headings or bold, numbered or bulleted items, action items as `action | owner | due` lines or a
  Markdown table). A reply without that layout goes in as the minutes' text.
- Without the assistant, the template is made with the transcript under Discussion.
- Script: `assist.mom {"transcript"?, "useAi"?, "newDocument"?, "title"?, "date"?}`.

## Known limits

- Cancel can't stop a request the server has already passed to the provider.
- Long recordings are held in memory at 16 kHz (about 230 MB for an hour), and the whole file is read first.
- The browser version has no speech recogniser: Transcribe Recording and Record Meeting are disabled there,
  with a tooltip saying why. Minutes of Meeting from selected text works with the AI assistant.
- There is no speaker separation: the transcript does not say who spoke.
