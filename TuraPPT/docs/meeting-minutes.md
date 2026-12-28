# Meeting minutes from recordings

**Insert › Meeting › Minutes of Meeting** opens the Meeting Minutes pane. It turns a recording
(or a transcript or notes you paste or select) into minutes-of-meeting slides.

## Transcribe recording (desktop)

TuraPPT transcribes on this computer with OpenAI's Whisper speech model run in pure Rust (the
recogniser TuraWord uses for dictation, `crates/speech`). The model isn't part of TuraPPT: the
pane offers to download it once, showing its size, source and licence; the download is checked
against a pinned SHA-256. Recordings never leave the computer.

- **Transcribe recording…** asks for an audio file: WAV, MP3, M4A/AAC, Ogg (Vorbis or Opus),
  FLAC (also AIFF, CAF, WebM audio), up to 3 hours. Decoding is pure Rust (`turappt-media`,
  symphonia); the audio is mixed to mono and resampled to 16 kHz.
- **Language of the recording**: detect, or one of Whisper's languages.
- The transcription runs on a background thread in parts of up to 30 seconds, cut at pauses, with
  a progress bar and **Cancel** (it stops after the part being heard). The text, with `[mm:ss]`
  times, fills the transcript box, where it can be edited.

The browser version has no recogniser: the pane says so; paste a transcript or select text on a
slide instead.

## Minutes of meeting

- **Minutes of meeting (AI)** sends the transcript (or, when the box is empty, the selected text)
  to the AI assistant with the `mom` action ([ai-assistant.md](ai-assistant.md)), asking for the
  sections below. The answer shows in the AI Assistant pane; **Make slides** builds them.
- **Minutes template with transcript** works without AI: the same slides with empty sections,
  and the whole transcript in the speaker notes of the Discussion points slide.

The slides go after the current slide, as one undo step:

1. a title slide: the meeting's title (or "Minutes of meeting") and the date;
2. Attendees; 3. Agenda; 4. Discussion points; 5. Decisions;
6. Action items: a table with the columns Action, Owner and Due;
7. Next steps.

A list longer than eight items continues on a "(cont.)" slide. A section the minutes leave empty
says "None recorded".

### How the answer is read

Providers answer in many shapes; `crates/engine/src/minutes.rs` reads markdown headings
(`## Attendees`), bold labels (`**Decisions:**`), `Label:` lines with the value on the same line
(`Attendees: Ana, Ben`), bullets, numbers or plain lines, and action items as a markdown table (in
any column order: Action/Task, Owner/Responsible/Who, Due/Deadline/Date) or as items like
`Draft the report (Owner: Ana, Due: Friday)` or `Book room — Chris — 5 May`. "None" and "N/A"
mean an empty section. Text before the first section is kept as discussion points.

## Commands

| Command | What it does |
|---|---|
| `speech.status` | Whether transcription is available, the models and their state, progress, languages |
| `speech.model {action: download\|remove\|cancel, model?, accept}` | Download (needs `accept: true`) or remove the speech model |
| `speech.transcribe {path \| data, language?}` | Transcribes an audio file; headless it waits and returns `{text, timestamped, language, seconds, segments}`, in the window it runs in the background |
| `speech.progress`, `speech.cancel` | The running transcription |
| `assist.run {task: "mom", text?}` | Minutes from the AI assistant |
| `mom.slides {text, parse?, title?, date?}` | The slides; `parse: false` keeps `text` as a transcript in the notes |

From a terminal:

```
turappt-cli run --sample --print --cmd 'speech.transcribe={"path": "meeting.m4a"}'
```

## Limits

- Transcription speed depends on the computer (Whisper base on the CPU); there is no speaker
  identification, so attendees and owners come from what is said.
- Without the AI assistant the sections aren't filled in: only the template and the transcript.
- The minutes are only as good as the provider's answer; check names, dates and decisions.
