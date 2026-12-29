# TuraExcel MCP server

`turaexcel-cli mcp` exposes TuraExcel to AI agents over the [Model Context Protocol](https://modelcontextprotocol.io):
newline-delimited JSON-RPC 2.0 on stdin/stdout (protocol `2025-06-18`; `2025-03-26` and `2024-11-05` clients are
answered in their own version). Logs go to stderr.

Where tool calls go:

| Mode | Command | What it drives |
|---|---|---|
| Claude Desktop | `turaexcel-cli mcp --claude-desktop --automation-read-root DIR --automation-write-root DIR` | Only the open TuraExcel window, while Claude Desktop is connected in it (below); never a session without a window. This is the entry "Use with Claude Desktop" writes. |
| Live (default) | `turaexcel-cli mcp` | The open TuraExcel window while it listens for agents (below), otherwise a session without a window. |
| Headless | `turaexcel-cli mcp --headless [--in book.xlsx \| --sample budget]` | An in-process engine session, no window. `--in` and `--sample` always run headless. |
| Remote (deprecated) | `turaexcel-cli mcp --connect 7979` | A running app started with `turaexcel --control 7979`, reached with the same challenge handshake (see [`control-protocol.md`](control-protocol.md)). Prints a deprecation line on stderr; it will be removed in a later release. |

## Agents in the open window

The open window lets agents in only while the person has connected **Claude Desktop** in it
(**Use with Claude Desktop** in the AI assistant pane; see [`ai-assistant.md`](ai-assistant.md)).
TuraExcel reads no launcher's app list and no suite flag: earlier builds waited for an external
launcher's switch, which TuraOffice doesn't ship, so the window never listened. Connecting writes
TuraExcel's entry in Claude Desktop's configuration file; disconnecting removes it, and the window
stops listening at the next frame.

While connected, the open window serves its control channel on loopback and publishes
`agent-connection.json` in its settings folder (`%APPDATA%\TuraExcel`,
`~/Library/Application Support/TuraExcel`, `~/.config/turaexcel`): the port, the process id and the
token file (`agent-control.token`, readable by its owner only). `turaexcel-cli mcp --claude-desktop`
(and plain `turaexcel-cli mcp`) reads that file before every tool call, so the client's
configuration holds no port and no token, and the app may start, quit or move to another port
while the client stays connected. The client authenticates the window first (`auth.challenge`): the
window proves it holds the token before the client sends its own proof, and the token never crosses
the wire. A file a crashed run left is removed at the next start.

**The TuraOffice gate.** Before the window runs any request that arrived over this link, it checks
that the person is signed in to TuraOffice, that `GET /v1/assist` says the assistant is on for them
and lists the `claude_desktop` mode, that they agreed to the current data notice, and that they
haven't pressed **Stop** on the status bar in this session. Otherwise the tool call fails with a
message saying what to do (sign in, ask the administrator, agree in the AI assistant pane, or choose
Allow again). The server's answer is asked again at most every 60 seconds while connected; agreeing
or withdrawing in the window applies at once. `--control` requests are not gated.

**`--claude-desktop`.** With no window listening, every tool call answers "TuraExcel isn't open (or
isn't connected to Claude Desktop): …"; it never starts the app and never serves a session without a
window. It needs both automation roots (the Claude folder); the CLI process is confined to them.
Plain `turaexcel-cli mcp` without a listening window serves a session without a window with only
the folders given to the command, as it always did (`--when-closed` has no effect any more, since
the window decides whether agents may use it).

Agent requests are confined to the Claude folder `Documents/TuraOffice/Claude/TuraExcel` (created
when Claude Desktop is connected), both for opening and for saving; without a home folder, to the
folders of the saved agent settings. Opening or saving outside them, and a screenshot outside the write folder, is refused
with the reason. Input an agent sends (`ui.key`, `ui.click`, `ui.text`, …) is applied in later
frames; until it has all been applied, those frames run with the agent folders too, so a Ctrl+S or
an edit on the Agents page sent by an agent can't save outside them or widen them. What the person
does in the window is otherwise not confined. With agents let in but no usable folder (the default
agent folder can't be made), nothing may be opened or saved. The `agent_folders` tool tells the
agent which folders those are, as the window really opened them. While Claude Desktop isn't connected, `turaexcel-cli mcp` serves a
session without a window with only the folders given to the command (see below), as it always did.

`--control PORT` runs the same server for the whole run (scripts, tests), confined the same way (to
the agent folders, or to `--automation-read-root` / `--automation-write-root` on the desktop app);
the Agents page then says the launch options manage the connection. File › Options › Agents shows
the saved agent settings only while Claude Desktop is connected and there is no Claude folder.

## MCP clients

For Claude Desktop, use **Connect to Claude Desktop** in the AI assistant pane: it writes the entry
below for you (with the installed CLI's absolute path and the Claude folder) and shows it for
pasting by hand. For other clients, add `turaexcel-cli mcp` as a stdio server in the client's MCP
settings:

```json
{
  "mcpServers": {
    "turaexcel": {
      "command": "turaexcel-cli",
      "args": ["mcp"]
    }
  }
}
```

Use `["mcp", "--headless", "--in", "/path/book.xlsx"]` to start a session without a window with a
file open.

## Tools

| Tool | Arguments | Does |
|---|---|---|
| `execute_command` | `command`, `params?` | Runs **any** engine command (`cell.set`, `home.bold`, `data.removeDuplicates`, …). |
| `list_commands` | `search?` | Command ids, labels, ribbon paths, shortcuts and parameter docs. |
| `list_windows` | — | Open windows: window id, workbook (`doc`) id, title ("Book1", or "Book1:2" for a workbook's second window), unsaved changes, active, hidden. |
| `inspect_workbook` | — | Sheets, used ranges, tables, charts, names, selection, history. |
| `read_range` | `range?`, `sheet?`, `formulas?`, `formatted?` | Rows of values (default: the used range). |
| `read_selection` | `formulas?`, `formatted?` | What is selected: `{selection, activeCell, ranges: [{range, values}]}`, one entry per selected area. |
| `write_range` | `range`, `values` (2-D), `parse?` | `range.setValues`; strings starting with `=` are formulas, other strings are read like typed input unless `parse: false` stores them as text. `converted` in the result lists the strings read as a number, date, time, boolean or error. |
| `set_cell` / `get_cell` | `cell`, `input` / `cell` | Enter one cell / read value, formula, display text, style. |
| `evaluate_formula` | `formula`, `cell?` | Evaluates without changing the sheet. A formula that couldn't be entered in a cell (it doesn't parse, or a function gets the wrong number of arguments) is an error saying why. |
| `select` | `range`, `active?` | Sets the selection. |
| `format_range` | `range`, `bold?`, `italic?`, `underline?`, `fontName?`, `fontSize?`, `fontColor?`, `fillColor?`, `numberFormat?`, `horizontalAlign?`, `wrapText?`, `borders?` | Composes the `home.*` formatting commands. |
| `insert_chart` | `range`, `type`, `title?`, `subtype?`, `at?` | `insert.chart`. |
| `create_table` | `range`, `style?`, `header?`, `name?` | `insert.table`. |
| `sort_range` | `keys`, `range?`, `header?` | `data.sort`; keys are `"B"`, `"B desc"` or `{column, order}`. |
| `filter` | `column`, `range?`, `values?`, `custom?`, `top?`, `aboveAverage?`, `dynamic?`, `fillColor?`, `fontColor?`, `blanks?`, `clear?` | `data.filterBy` (turns AutoFilter on when needed). |
| `open_workbook` / `save_workbook` / `new_workbook` | `path` / `path?` / `sample?` | Files (`.xlsx`, `.csv`, `.tsv`, `.json`, `.html`). |
| `undo` / `redo` | `steps?` | History. |
| `screenshot` | `path` | PNG of the window (the open window only; inside the write folder for agents). |
| `list_functions` | `search?`, `category?` | Worksheet functions with signatures. |
| `agent_folders` | | `read_folder` and `write_folder`: where this session's file commands may open and save (`null`: none). |

Every tool that acts on a workbook (all but `list_commands`, `list_functions`, `list_windows`, `open_workbook`,
`new_workbook`, `screenshot` and `agent_folders`) also takes `window` or `doc`, an id from `list_windows`, and acts in that window
(for `doc`, the workbook's most recent window) without bringing it forward. Without them it acts in the active window.

Results are one text block holding pretty JSON; failures set `isError: true` with a readable message. Unknown tools,
missing required arguments and wrong argument types are JSON-RPC `-32602` errors; malformed JSON is `-32700`; unknown
methods `-32601`.

## Resources

- `turaexcel://workbook` — `document.inspect` of the active workbook.
- `turaexcel://commands` — every command with its parameter docs.
- `turaexcel://functions` — every worksheet function.

`prompts/list` returns an empty list.

## Example session

```text
→ {"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}
→ {"jsonrpc":"2.0","method":"notifications/initialized"}
→ {"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"write_range","arguments":{"range":"A1","values":[["Item","Cost"],["Rent",1200],["Food",400],["Total","=SUM(B2:B3)"]]}}}
→ {"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"read_range","arguments":{"range":"B4"}}}
← {"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"{\n  \"range\": \"B4\", ... \"values\": [[1600.0]]\n}"}],"isError":false}}
```

## Embedding

`turaexcel-mcp` is a library: `Server::new(Box::new(Headless::new()))` or
`Server::new(Box::new(turaexcel_mcp::agents::control_window("7979")?))`, then `Server::serve(stdin, stdout)` or
`Server::handle_line(line) -> Option<String>`. Implement the `Backend` trait (`call(method, params)`) to drive another
host.

## Restrict file access to a folder

Use the in-process server with read and write folders chosen by the operator. For
example, keep inputs readable and allow outputs only in a nested directory:

```sh
turaexcel-cli mcp --headless --automation-read-root /path/to/project --automation-write-root /path/to/project/_artcraft
```

These folders apply to sessions without a window. Without `--headless`, while agents may use an
open TuraExcel window, calls go to that window, which uses the folders of its Agents page instead.

Both folders must already exist. Give the same folder to both options if read and
write access should have the same boundary; sibling folders also work. The CLI
uses the separate root flags from DeckCraft and VectorCraft, without a `--root`
alias. Relative paths keep their working-directory-based meaning.

Each access root grants its direction of file access and an omitted one denies it, as in
every Craft app: with no root options, a session without a window opens and saves nothing (the
`--in FILE` the command names is still opened, before that applies). The startup message and MCP
initialization say which policy is active.
Relative paths are relative to the server's working directory, and still have to
resolve inside the corresponding root. Roots must exist and be directories.
Duplicate root flags and empty roots are errors. Both `--automation-read-root DIR`
and `--automation-read-root=DIR` are accepted (likewise for the write root).

The checks apply before `--in FILE` is opened and at the engine's file I/O
boundary: workbook open/save, CSV and text import, picture import, CSV/HTML/PDF
export, `file.print` with a path, implicit Save to the workbook's current path,
and the temporary path used for atomic saving. `execute_command` and nested
commands use the same checks. Returning workbook/PDF bytes without writing a path
still works in read-only mode. Resolving symlinks and comparing whole path
components rejects traversal outside the root and similarly named sibling
folders. Canonical components are compared exactly; Unicode case folding never
widens a root. Dangling links are refused.

Root flags cannot be combined with `--connect`: a `--control` app applies its own folders
(given to the desktop app), so the CLI refuses that configuration rather than advertising a
restriction it cannot apply. This is a file policy for the
headless MCP server, not an OS sandbox. Native roots capture open directory handles
from the operator-selected paths before resolving their canonical names. A root
name swapped during initialization cannot replace the captured directory authority.
After resolving and checking a path, reads open it relative to the retained read
root. Saves pin the authorized parent directory, then create a fresh temporary
file exclusively and rename it through that same handle. Replacing a checked
path component with a symlink cannot redirect these operations outside the root.
A pre-existing `.sctmp` file or symlink is left untouched and does not block a save.
The parent directory is an authorized object: a later rename of that directory
does not revoke its open handle. Hard links, other local programs' own access,
and a process-wide OS sandbox remain outside this document-I/O policy.

The canonical path policy follows the implementation accepted in
[DeckCraft #247](https://github.com/storytold/deckcraft/pull/247); the additional
native handle-based I/O uses `cap-std`, with native-only `getrandom` temporary names.
On macOS and Linux the component-containment rule is equivalent. On Windows TuraExcel
compares canonical components exactly rather than applying Unicode lowercasing,
so distinct directories on case-sensitive volumes cannot be conflated. A casing
mismatch can conservatively refuse access. Windows path display also preserves
non-Unicode paths and strips only recognised verbatim disk/UNC prefixes. Native
Windows validation is still needed.

Example MCP client configuration:

```json
{
  "mcpServers": {
    "turaexcel": {
      "command": "/path/to/turaexcel-cli",
      "args": ["mcp", "--headless", "--automation-read-root", "/path/to/project", "--automation-write-root", "/path/to/project/_artcraft"]
    }
  }
}
```

This implementation adapts Isaac Levine's [PR #480](https://github.com/storytold/gridcraft/pull/480) and additionally checks the
initial `--in` file and the atomic-save temporary path, and covers the current
command layout. Related issues: #445 and #2172.
