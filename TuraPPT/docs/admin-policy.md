# Organization policy (admin control)

An administrator can fix settings, turn commands off, give everyone the organization's templates
and show its name and logo, on each computer, with one JSON file. No server or account is involved:
the desktop app reads the file when it starts.

## Where the file goes

| System | Path |
|---|---|
| macOS | `/Library/Application Support/TuraPPT/policy.json` |
| Windows | `%ProgramData%\TuraPPT\policy.json` (usually `C:\ProgramData\TuraPPT\policy.json`) |
| Linux, FreeBSD | `/etc/turappt/policy.json` |

These folders are writable only by administrators, so users can't change the policy. To try a
policy on a computer that has none installed, `TURAPPT_POLICY=/path/to/policy.json` names another
file. It never replaces an installed policy, so a user can't step around it.

Restart TuraPPT after changing the file. To check what took effect, start the app with its control
channel and ask for `app.policy`, which answers the policy in effect and every problem it had:

```sh
turappt --control 7990 --control-token-file ~/turappt.token &
turappt-cli app --port 7990 --control-token-file ~/turappt.token app.policy
```

## Example

```json
{
  "organization": "Turacoz",
  "logo": "turacoz-logo.png",
  "templates": "templates",
  "settings": {
    "language": "en",
    "units": "centimeters",
    "smartQuotes": true,
    "author": "Turacoz"
  },
  "disable": ["app.checkUpdates", "insert.video", "app.insertVideoDialog"],
  "updateChecks": false,
  "agents": false
}
```

Paths are relative to the policy file's folder. Every key is optional.

| Key | What it does |
|---|---|
| `organization` | The name shown on the Home page, in About, and beside each locked setting ("Set by Turacoz"). |
| `logo` | A PNG or JPEG file (at most 8 MB), shown with the name on Home and in About. |
| `templates` | A folder of `.pptx`, `.potx` and `.turappt` files. File › New and Home list them first, under the organization's name; choosing one opens a new, untitled presentation made from it, so the template itself is never overwritten. The folder is read when the app starts; at most 200 files are listed. |
| `settings` | Preferences values users can't change. Preferences shows them greyed with "Set by …", and the app puts a value back if anything else (an agent, an old settings file) changes it. |
| `disable` | Commands the app greys in the ribbon and menus and refuses from keys, menus, agents and the control channel. An entry is a command id (`file.print`) or a prefix ending in `*` (`insert.*`). `turappt-cli commands` lists the engine's ids; the app's own commands (`app.*`, `view.*`, `show.*`) are in `docs/control-protocol.md`. |
| `updateChecks` | `false`: the app never checks for updates. |
| `agents` | `false`: AI agents can't use the window, and Preferences has no AI Integrations page. |

### Settings that can be locked

| Key | Values |
|---|---|
| `dark` | `true`, `false` |
| `uiScale` | `0.75` to `1.75` |
| `language` | `"auto"`, `"en"`, `"de"`, `"es"`, `"fr"`, `"it"`, `"pt-br"`, `"hi"` |
| `units` | `"inches"`, `"centimeters"`, `"points"`, `"pixels"` |
| `smartGuides`, `snapToGrid`, `smartQuotes`, `autocorrect` | `true`, `false` |
| `acTwoInitials`, `acSentenceCaps`, `acDays`, `acCapsLock`, `acFractions`, `acOrdinals`, `acLists` | `true`, `false` (AutoCorrect options) |
| `grammarServer` | `true`, `false` (grammar and style checks through the organisation's TuraOffice server; `false` sends no text) |
| `author` | the name comments are written under |
| `accountServer` | the account server's address: `https://…`, or `http://` to this computer ([accounts.md](accounts.md)) |

## When something is wrong

A key the app doesn't know, a setting with a wrong value, a missing logo or templates folder is left
out and reported by `app.policy` under `problems`; the rest of the policy still applies. A file that
isn't valid JSON applies nothing and is reported the same way, and the app logs every problem at
start.

## What the policy does not do

- It applies to the desktop app. `turappt-cli` and the MCP server, which run without the app's
  window, don't read it.
- It holds no user accounts or usage reports. Sign-in, roles and which apps each person may use
  live on the Tura account server ([accounts.md](accounts.md)); the policy can fix its address
  (`accountServer`) and turn the account commands off (`"disable": ["account.*"]`).
- A user with administrator rights on the computer can edit or delete the file.
