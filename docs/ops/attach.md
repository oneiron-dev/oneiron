# Attach an agent to the vault

An agent that stays in its own harness (Claude Code, Antigravity, a company's loop) works with the vault through the door,
as the person whose key it holds (`oneiron key new <folder> --person <id>`, enrolled by the Owner; tools/m2/step1.sh).

## The agent's door: the seats' side, and no other socket

The host is run with `oneiron run <data> <keys> --seats <seat door>`. `<seat door>` is a second socket of the same door, at
a path the Owner names OUTSIDE the keys folder, in a folder the agent's OS user can reach (the Owner opens that folder and
the socket to that user as he would any file). There a call is proved by the caller's own key or not carried
(`host.door_not_the_owners_side`): the socket never lends this machine's key and does not take `stop`, `seal_row`,
`open_sealed_row`, `answer_pairing` or `give`. What the agent may do is its key's Grant, judged by the Gate.
The Owner's side, `<keys>/door`, is the Owner's alone: whoever reaches it speaks with the machine's authority, and `--as`
there is only an honest label. Nothing an agent is handed names it: every `<seat door>` below is the seats' side.

## A seat's programs run confined (tools/m2/seat_sandbox.sh)

An agent's OS user is often the vault's own. So a program a seat runs is confined (bubblewrap, `bwrap`, which must be on
the machine): the vault's data and keys folders can be neither read nor written, it has its own process namespace (no
process of the host, the vault's host and units included, is seen or signalled) and the user's service manager (the
bus and `systemd` sockets of the user's runtime folder) is out of reach; its worktree, the network, the toolchains and
the seats' side of the door are as they were. `program.run` and `program.land` of a seat start it so (the host's
`run --hide <folder>` hides one more folder from them, e.g. the folder of every vault on the machine); the Owner's own
runs start as the host's user. The harness of a seat is started the same way:
`oneiron confine --hide <data> --hide <keys> [--hide <folder>]... [--keep <seat door>] -- <harness> [<args>...]`
(`--keep` binds back a path that lies inside a hidden folder).

Each command below reads `ONEIRON_DOOR` (for an agent: `<seat door>`), `ONEIRON_AS` (the person's key folder; or
`--as <folder>`) and `ONEIRON_PLACE` (the place of a call that names none, as `oneiron id` prints it).

## MCP: the door's verbs as tools (tools/m2/step2.sh)

`oneiron mcp` is a server on stdio. MCP never installs a pack. For an attached rollout, the Owner runs
`oneiron install codemode` and grants the seat `codemode.execute`, `codemode.resume`, `memory.read` (for
`pack.list_verbs` and `setting.read`) and the reads its work needs, such as `notes.find` and `notes.list` with
Notes installed. Grant writes separately. The Gate judges every call as the seat, including calls from a program.
The usual review rule for outside code still applies: `codemode.outside_code.review` is off by default, so a seat's
program runs with no review. While the Owner has the key on, at the vault or at a project, the run is kept as awaiting
review.

With Code Mode installed and `codemode.execute` granted at `ONEIRON_PLACE`, the verb tools are `execute`, `resume` (if
granted) and `help`. Code Mode installed but `codemode.execute` not granted falls back to `call` and `help` (as before Code
Mode is installed), never to an empty list. Pass the fields directly, for example:

    execute  {"code":"finish(input)","input":[52,50],"imports":[],"framed":[],"source":"Vault","language":"javascript"}
    resume   {"run_ref":"<run id of an interrupted run>"}

`run_ref` is the `run` field of `codemode.resume`. Use dotted names in `imports`. The transport tools are
`reply_more` and, while the key folder holds a start map, `start_map`.

THE GUIDE: a seat granted `codemode.execute` is told how to write a program by one text
(`hosts/node/src/code_mode_guide.rs`): in the first start of its session and the first after a compaction, at the
top of what `help` says when asked nothing, and at `initialize`. The description of `execute` carries its first
lines. A later start does not repeat it.

A JavaScript or TypeScript program has `help` too, so a seat with no MCP server reads the same words: `await help()`
gives what the tool says to `{}`, `await help("notes.find")` what it says to `{"path": "notes.find"}`, and
`await help({ search: "note" })` what it says to those fields. What the tool refuses is thrown as a `Denied`. It is no
call of the run: it writes nothing and is not among the run's `calls`.

At `initialize`, Code Mode also shows the seat's granted verbs. The Owner can set `codemode.setup_detail` with
`setting.set`, for example:

    {"key":"codemode.setup_detail","place":"Vault","value":{"Map":{"notes":{"Text":"lines"},"notes.find":{"Text":"full"},"talk":{"Text":"names"}}}}

The most specific dotted branch wins. `names` lists verb names, `lines` adds read/write and input/output forms,
and `full` adds the walked input schema. The preset shows recall reads (including `notes.find`, `notes.list`,
`talk.read` and document reads) in full. Other branches, including any omitted from a replacement map, show only
names. This changes instructions, never schemas or grants.

Before Code Mode is installed (or while the seat holds no `codemode.execute`), the server stays compact: it exposes
`help` (to list or search granted verbs), `call` (taking a dotted verb name and its `args`), and the transport tools
(`reply_more`). To list individual granted verbs directly as tools (at most 64 verbs, named explicitly or by pack), pass
`--tools <verbs/packs>` after `mcp` (for example `oneiron --as <key folder> mcp --tools notes,tasks`; the older `--full`
flag is rejected). `--tools` only chooses the flat verbs: with Code Mode granted, `execute`, `resume` and `help` are
listed beside them whatever the list says, and a program's calls are judged by the Gate under the seat's Grant as any
call is. An OAuth seat's `tools` list works the same way. Each listed verb
tool has `.` written `_` (`notes_create`). Direct calls by either name (`codemode.execute` or `codemode_execute`)
still work even when not listed. Use `{"args": <the verb's input form as JSON>, "place": <a place>}`. The schema of `args` gives
the fields of that form with their types and which are required; a refusal is the tool's error in the Gate's words.
Over HTTP (an OAuth seat) a call with no `place` takes the seat's bound place. A call that names another place goes on
to the Gate only where the seat's own key holds a Grant there: the server asks `pack.list_verbs` at that place with the
key and needs one verb marked `granted` (`checkin.request_opening` does not count); otherwise the request is refused
with 403 as before. A yes is kept for 60 seconds for that seat; the Gate still judges every call at its place.
A tool's arguments may also carry `"call": "<your own name for the call>"`: a write sent again under the same name with the same
args (after a lost reply, from a new session) makes no second write and answers with the first answer; the same name with
other args is refused (`gate.call_id_reused`). A seat's names are its own (the server tells the door each under the key's
id). With no `call`, each call is its own (tools/m2/write_retry_once.sh). Claude Code
(`.mcp.json` in the workspace) and Antigravity take the same block:

    {"mcpServers": {"oneiron": {"command": "<path of oneiron>", "args": ["--as", "<key folder>", "mcp"],
      "env": {"ONEIRON_DOOR": "<seat door>", "ONEIRON_PLACE": "<place JSON>", "ONEIRON_REPLY_BUDGET": "8000"}}}}

THE MODEL VIEW is the default: with nothing set, a tool's reply of `oneiron mcp` shows the short IDs the door gives
(`pr12`) where full ones would stand, in its text, its structured copy and its pages alike, and so does the start that
`oneiron hook start` prints. THE WHOLE VIEW, with full IDs, is asked for by name: `--reply-view whole` on the server's
command line, or `ONEIRON_REPLY_VIEW=whole` in its `env`; the flag wins over the variable. A hook start takes no flag
and reads the variable. One call names its own view beside its `args`: `{"args": ..., "view": "whole"}`, or
`"view": "model"`. The text a program of `execute` returns is given as it is, and the task board's updates keep full
IDs. A door that gives no short IDs answers with full ones.

THE TASK BOARD: When the Owner has installed `board` and `tasks`, give the server the reader's key
and `--place` or `ONEIRON_PLACE`. The server uses that key and place for the whole connection, even
if a tool names a different place. It asks `board.frame.build` for State with the `tasks` filler at
`initialize` and after ordinary tool results. There is no installation, timer or background refresh.

- `initialize` returns `board` and includes the rendered keyframe in `instructions` beside any start.
  A new connection gets its own run. With `ONEIRON_SESSION`, `hook compact` for that session
  forces a fresh keyframe on the next ordinary call. Otherwise initialize again after a reset.
- On a change, read `board` in `structuredContent` or in the JSON of the first text. Keep its `run`
  and `frame`. Apply `delta.lines` in order only when `delta.base` matches the frame you have for
  this run. A `keyframe` **replaces** the old display, even if empty (`frame: null` means no kept
  base). A lost, folded or no longer visible base calls for a keyframe, not a patch.
- Ended tasks leave the display. Only a `tasks.get` that still shows the reader `Done` adds
  `{"key":"tasks:<id>","line":"Done"}` to the reset's `changes`, in task-ID order. Absence alone
  says nothing about completion. An unchanged board or unavailable build leaves the tool answer alone.
- The Board's frame budget and the tool reply budget below both apply. Finish the `reply_more`
  chain before applying an update. Pages do not build another frame. Access to a paged frame is
  checked again with `board.frame.read`, and to completions with `tasks.get`. If access is lost,
  the cursor is refused; an incomplete reply never becomes the next base.

THE REPLY BUDGET (tools/m2/reply_budget.sh): a harness shows a tool reply inline only up to a size (Antigravity with the
sandbox on writes a longer one to a file the seat may not read). The budget counts every byte of the reply as the
harness receives it: the whole JSON-RPC line, its text as escaped there and the structured copy beside it (row
hole-doc-read-inline: ja-ocr's lead read a plan of 8,251 characters inline and one of 9,296 not, while the old budget
counted the text alone, about half the line). A tool reply whose line is over `ONEIRON_REPLY_BUDGET` bytes (default 8000;
`--reply-budget` on the command line; 0 turns it off) comes back as its first part, its line within the budget, and the first
line of each part says how many bytes are left and names the cursor: `[reply_more: <n> bytes left, cursor <cursor>: ...]`,
the last one `[reply_more: 0 bytes left, cursor none: ...]`. The server's own tool `reply_more` (`{"cursor": "<cursor>"}`)
gives the next part. The parts joined, each without its first line, are the reply byte for byte. The server holds the
eight newest long replies while it runs; an older cursor is refused, and the tool called again gives a new one.

A LONG DOCUMENT IN SLICES (tools/m2/doc_read_inline.sh): `memory_read_document_at` takes, beside `document` and `at`,
optional `offset` and `count` in characters, or `tail` (the last n characters), at a pin or at the head. With none of
them the whole text comes, as before. Its reply says `chars` and `bytes` of the whole text, `offset` (where the text
given starts) and `next_offset` while text is left after it; a slice never splits a character. A plan read back after
an edit: `{"document": ..., "at": "<pin>", "offset": 0, "count": 3000}`, then on from `next_offset`, or `"tail": 500`.

Antigravity (its CLI and its app) reads it from a plugin of the workspace: `<workspace>/.agents/plugins/<name>/mcp_config.json`,
beside `<workspace>/.agents/plugins/<name>/plugin.json` (`{"name": "<name>", "description": "..."}`). The lead sees the
server as `<name>_oneiron`; a session allows its tools with the permission `mcp(<name>_oneiron/*)` (in print mode:
`--settings '{"permissions": {"allow": ["mcp(<name>_oneiron/*)"]}}'`). With Antigravity's sandbox on, the harness starts
the server outside the sandbox. (`<workspace>/.agents/mcp_config.json` takes the same block with no plugin around it.)

## The hooks: recall at the start of a turn, the turn kept at its end (tools/m2/step4.sh)

- `oneiron hook start [--query <words>]`: the turn's words (from `--query`, or the standard input: plain text or a hook's
  JSON with `prompt`) recall the notes the vault finds for them and the kept turns of the room that hold them, the few
  best, each with its id and writer, then the person's open asks. Printed on the standard output. With a room, the
  start also opens the turn there whenever it has words or names its session (a `SessionStart` that gives a session and
  no prompt opens its turn: tools/m2/start_opens_turn.sh): the first message of an incomplete turn of the person, which names what was recalled
  (ids, no text), the harness's session (a line `session: <id>`) and what was asked. An open turn is recalled by no
  later start.
- `oneiron hook end`: the turn from the standard input (plain text, `{"asked": ..., "said": ...}`, or Claude Code's
  `Stop` JSON, whose transcript gives what was asked and what was said) is kept as a turn of the person in the room: it
  goes on with the open turn its own session's last start opened and completes it, and adds one line `wrote: <kind>
  <note>, ...` for the notes the person wrote, or revised in place, at the place since that start. With no open turn of its own session it
  closes none and the turn is a turn of its own; when another session's turn stands open it says so by the session's
  name on the standard error. A turn left open by a session that never ended stays open until that session asks again, or
  goes on in a new process and ends (below).
- An end with no answer says which it was, by a field of its JSON:
  - `"no_words": true`: the turn ended and said nothing. It is Complete, with its `wrote:` line and the line `this turn
    ended with no words`, and no start names it as a loss.
  - `"died": <reason>` (words, or an exit code): the harness ended without an answer. The turn is kept NOT Complete, with
    its `wrote:` line, what was said in it (`said`, or its part of the transcript that `transcript_path` names) and the
    line `the harness of this turn ended without an answer: <reason>`. The next start shows it.
  - `"unread": <reason>`: the transcript could not be read, so nobody knows how the turn ended (below).
- An end whose words are the host's own, and not the person's, says so by `--host-ended`: the MCP server's end of the turn
  its own start opened, and a start's closing of a turn whose session ended without an end. Every read that gives a
  turn's mark then gives `HostEnded` on its row; the words stay as they are. The fixed lines of an end with no answer and
  of a turn the next ask cuts are the host's too and read the same. The mark says who wrote the end's words, nothing else.
- A turn the next ask cuts: a start that finds its own session's turn still open closes it before it opens its own. The
  turn is kept NOT Complete, with its `wrote:` line and the line `this turn was cut by the next ask of its session`; when
  the start's JSON names a transcript (`transcript_path`) the hook can read, with what was said until the cut too. The
  start shows the turn and what it holds.
- A session that goes on in a new process keeps its one turn. A start says so by `--goes-on`, by `"goes_on": true` in its
  JSON, or by Claude Code's `SessionStart` with `"source": "resume"`; there is no other spelling. It shows its recall,
  opens no turn and closes none: the turn the session has open goes on, the new harness's MCP server joins it, and the end
  completes it, with the notes of every process and, where the end reads a transcript, what was said since the turn's
  first ask. With no open turn of its session it is a start like any other. A loop that runs one turn in several
  processes gives the flag to each start but the first: `oneiron hook start --goes-on --session "$ID" --query "$NEXT"`.
- A harness that runs no start hook when it resumes (Antigravity's CLI): whoever launches it tells the MCP server which
  session it resumes, by two more words in the server's `args`: `"mcp", "--goes-on", "<session id>"`. No variable says it.
  The server takes that session's open turn and gives no start of its own, but only when the turn is the same person's,
  in the room the server is told (`ONEIRON_ROOM`), and the harness that held it ran on the same machine and is gone.
  Otherwise the server gives its own start as ever, and the start's second line says why. Over ssh it knows that the
  harness is gone by the end of that harness's own server; where that one never joined the turn, only when the turn's
  mark has not been renewed for ten minutes.
- A turn that another session of the same person has open in another room: a start names it with that session's id and
  leaves it open, for it may be a fork at work: `- another session of yours (<session id>) has its turn open in room
  <room> since <time>, asked: <ask>`. Only when you know that its harness is gone (the machine started again) close it, by
  the end of that session: `echo '{"died": "the box was killed"}' | oneiron hook end --session <session id>`.
- The session: `--session <id>`, else the hook JSON's `session_id` (Claude Code) or `conversationId` (Antigravity,
  which the adapter below hands on), else `ONEIRON_SESSION`. Several sessions under one key may overlap: each end
  closes only its own session's turn (`tools/m2/turn_session.sh`). A company's loop that names no session is told
  apart by its asks: the end's `asked:` is the start's `--query`, word for word.
- Whose notes an end books: `call` and the MCP server (`oneiron mcp`), run with `ONEIRON_SESSION`, note each note they
  write in the key folder under that session; an end whose session noted any write there books those alone, and
  never a note another session noted. A harness that knows its session id gives it to its MCP server as
  `ONEIRON_SESSION` too: then two sessions under one key, or one key in two copied folders, each book their own notes
  (`tools/m2/seat_note_own_session_mcp_copies.sh`). A write with no session is booked by time, to the end of the
  person's turn that spans it.

`talk.read.turn` keeps the signed turn first. For a complete hook exchange it also gives `output.exchange`: an
`external` run (an unproved prompt, **not** a person or Owner act), then a `lead` run (the recorder's work). Each
has `parts` in order. Read `kind` and `payload`: literal `text`, `tool_call` with `call_id`, `name` and JSON input
as a string, `tool_result` with supplied text and the `call_id` of the call it answers (none where that is not known),
or `image_ref` with a reference, not image bytes. A call need not have a result. The recorder is
`output.turn.row.author`. There is no extra turn or wake.

The last prompt and the work are in separate Talk messages. When the opening already holds the prompt, the end
references those bytes rather than posting them twice. The end uses `[oneiron.exchange/1]` records with UTF-8
byte lengths: newlines, labels and even record markers in a field are literal. Read the projection rather than
splitting message text. It needs neither a transcript nor another journal. An unavailable, incomplete or legacy
turn gives no exchange. Neither the roles nor anything in an adapter event proves who supplied the prompt.

Claude `tool_use` and user-role `tool_result` blocks stay with the assistant work after the last prompt. For
Antigravity, Stop supplies `exchange_parts` when there are tools or image references, alongside its usual `said`.
These are `text` (`text`), `tool_call` (`id`, `name`, `input`), `tool_result` (`tool_call_id`, `content`) and
`image_ref` (`ref`). The recorder keeps public fields only. The existing Talk limits and scan apply to the whole
post; a refusal is not a shorter successful recording.

A start looks up the words of `--query`, else of `ONEIRON_FOCUS`, else of its input. A loop whose prompt is the same every
turn sets `ONEIRON_FOCUS` to what the turn is about; the turn still says that the prompt was asked.

Antigravity's calls are the entries of `tool_calls` in its `PLANNER_RESPONSE` rows, and its `GENERIC` rows are what came
back. The adapter says of them what the import's reader of the same log says
(`packs/pack-source-import/src/normalized/antigravity.rs`). A row that states a step again (`RUNNING`, then `DONE`) takes
the place of the one before. A call that states no id is named `<step_index>/<place>`. A return is linked to the call
whose id it states (`tool_call_id`), else by position when a `GENERIC` row for each call stands right after the planner's
row, else to no call: its `tool_call_id` is null, and nothing guesses it. The recorder keeps such a return all the same,
as a result whose call is not known: it has no `call_id` in the room turn, and is paired with no call. An `ERROR` row is
a return too, with its `error` as the content where it has none.

Neither asks a model. Both also read `ONEIRON_ROOM` (the person's room), or `--place` and `--room`. A hook that cannot
reach the door, or is refused, says one line on the standard error and exits 0: it never blocks the harness.

An end waits for what stands beside its turn no longer than a start's deadline: `board.start.deadline_ms`, ten seconds
unless the vault sets another. When the room's turns come too late, the end goes on without them: the turn is kept whole
as one of its own, not Complete, and the end says so (`hook.turn_not_kept_whole`). The post that keeps the turn is told
however late it is, and its answer is waited for as long again. An end whose turn the door did not confirm exits 0 and
says so on the standard error (`hook.turn_not_kept_in_time`), and leaves one file, `end-not-kept`, in the seat's key folder.
The seat's next start prints that file's line, once, and removes it. A line that says the post is `not confirmed` means
the turn may stand all the same: read the room before sending it again.

### Native Claude Code: install once in an approved seat copy

From the distribution root, use the saved **company** file (`attach-<company>.txt`, not the
Owner's file or a shell script). Review the program, key folder, seat door and host first.
With `HOME` set to the intended seat user's home, choose **one** form:

    python3 -I kits/claude/install.py --kit "$KIT" --seat "$COPY" --mode local
    python3 -I kits/claude/install.py --kit "$KIT" --seat "$COPY" --mode far

Use `local` on A. Use `far` where `ssh` on `PATH` can reach A in BatchMode. Both hooks and
MCP then run on A; the key stays there. A supplied `ONEIRON_SESSION` goes through to the far
server; use the harness session ID if supplying one. Don't set a constant ID. Locally the
hook and the keyed server join the open turn in the kit's room without a preset session.

The installer copies the `oneiron` user skill to `~/.claude/skills/oneiron/SKILL.md` and
merges the project's `oneiron` stdio server into `COPY/.mcp.json` and three synchronous
commands into `COPY/.claude/settings.json`. Review and approve the project hooks and MCP
server in Claude Code. Reinstalling the same kit is safe. Resolve conflicting registrations
before changing seats or modes. Do not combine native capture with the loop examples below
or a bridge. `ONEIRON_CAPTURE_MODE=loop` or `bridge` in the installer environment or Claude
settings `env` prevents installation.

`UserPromptSubmit` passes the event to `hook start` on stdin. Its stdout puts recall in the
prompt context, not in `recall.txt`. `Stop` passes the event to `hook end`, including
`last_assistant_message`. Both carry Claude's `session_id`. `StopFailure` sends only the
session ID and a fixed `unread` reason to `hook end`, not the provider's diagnostic. If no
end event arrives, do not infer success or synthesize a Stop.

### Manual examples (not additional capture)

Claude Code, in `.claude/settings.json` (the hooks inherit `env`):

    {"env": {"ONEIRON_DOOR": "<seat door>", "ONEIRON_AS": "<the person's key folder>",
             "ONEIRON_PLACE": "<the place JSON>", "ONEIRON_ROOM": "<the room's id>"},
     "hooks": {"SessionStart": [{"matcher": "compact", "hooks": [{"type": "command", "command": "oneiron hook compact"}]}],
               "UserPromptSubmit": [{"hooks": [{"type": "command", "command": "oneiron hook start"}]}],
               "Stop": [{"hooks": [{"type": "command", "command": "oneiron hook end"}]}]}}

Antigravity, in `<workspace>/.agents/hooks.json` (a name, then its events; antigravity.google/docs/hooks). Its hooks get
no `env` block and speak JSON both ways: a hook reads Antigravity's payload on its standard input (`lastUserInput`,
`transcriptPath`) and answers with JSON. So each of the two commands names the four variables itself and runs the hook
through a small adapter, which `tools/m2/attach.sh --harness antigravity` prints whole (`M2_ANTIGRAVITY_HOOK` there):

    {"oneiron": {"SessionStart": [{"type": "command", "timeout": 60, "command": "python3 -c '<the adapter>' start env
                   ONEIRON_DOOR=<seat door> ONEIRON_AS=<key folder> ONEIRON_PLACE='<place JSON>' ONEIRON_ROOM=<room> <oneiron>"}],
                 "Stop": [{"type": "command", "timeout": 60, "command": "python3 -c '<the adapter>' end env ... <oneiron>"}]}}

`SessionStart` hands `hook start` the session's prompt and gives the recall to the lead as a system message
(`{"injectSteps": [{"systemMessage": {"systemMessage": <the recall>}}]}`); `Stop` hands `hook end` what was asked and what
the lead said (the `PLANNER_RESPONSE` rows with `content` after the last `USER_INPUT` of the transcript that no hook put
in, `source` `SYSTEM_SDK`; read from `transcript_full.jsonl` beside the file the hook names when it holds every step the
named file holds, which cuts a long text and makes every argument a string) and answers
`{"decision": "stop"}`. A transcript the adapter cannot read (none named, missing, a line that is no JSON) is no empty
answer: it hands `hook end` the reason as `unread` and says it on the standard error; the turn is kept NOT Complete with
a line `the end of this turn is not kept: <why>`, no later end goes on with it, and the lead's next start names it first
(so does `hook end` with Claude Code's transcript that cannot be read and no `last_assistant_message`;
tools/m2/stop_unread_transcript.sh). A turn of a company's lead is one session (`agy -p`), so the pair brackets the turn. A hook has
30 seconds unless `timeout` says more.

A company's loop that runs the hooks itself, with the same four variables set, around each turn:

    oneiron hook start --query "$TASK" > recall.txt          # before: recall.txt goes to the lead with the task
    printf 'asked: %s\ndone and said: %s\n' "$TASK" "$RESULT" | oneiron hook end   # after: the turn is kept

### Standing charter and context resets

At a place, `hook start` selects the newest note **you wrote** tagged `charter`. The Notes setting
`notes.start.charter` is text. With `first` (default), a new session gets the whole page. Later starts
in the same intact context give its title, edit time in UTC and a `memory.read_document_at` call.
Use the printed JSON unchanged to read that exact version. Editing the text or replacing the note
brings the whole page back. A page over 64,000 characters ends with the read for the rest.

Set `each` for full delivery every turn, for example when a harness cannot signal context loss.
Use `title` only if the harness itself supplies that exact page: even the first start and changes give
just the reference. A filename alone does not select it. Going back to `first` requires a full delivery.
A missing or unsafe session or missing key folder in `first`, or an unreadable or unknown setting,
means full delivery. Use a distinct session ID per context, not one ID per agent.

**Signal a reset explicitly, never by elapsed time or prompt words.** Use the same seat folder and
session ID on the same host as the start. `oneiron hook compact` takes the session JSON on stdin or
`--session ID`. It prints nothing, changes only that session's charter epoch and opens no turn.
Keep **one** real start for a turn:

- Claude Code: in the example above `SessionStart` with matcher `compact` runs `oneiron hook compact`;
  `UserPromptSubmit` still runs the only start. `kits/claude/install.py` installs this `SessionStart`
  `compact` entry, and running it again upgrades an earlier kit for the same seat.
- Antigravity: keep `conversationId`. On an explicit reset have the adapter pass `--cause compact`
  to the one real start, or call `hook compact` before it. If `SessionStart` itself is the sole start,
  forwarding `hook_event_name: "SessionStart"` and `source: "compact"` in its JSON is sufficient.
  A named session opens a turn even without a prompt. Do not wire a second start.
- Codex, Grok and Sol wrappers: on the first turn after a reset run
  `oneiron hook start --session "$ID" --cause compact --query "$TASK"` instead of the usual start.
  `--query` bypasses stdin. Omit `--cause compact` on subsequent turns.
- Bare MCP: after a context reset explicitly refresh by replaying the current whole start (read the
  exact page if needed), or restart the server for a fresh door start. A running server does not
  infer a new context. If the MCP start already opened this turn, the hook joins it and the reset
  remains pending for the next real start.

## The plan, the decisions and the results: notes of three kinds (tools/m2/step5.sh)

No store of its own: each is a note at the company's place (the place the lead's role reaches, `ONEIRON_PLACE`), told apart
by its `kind`. The Owner registers the three kinds once, at that place: `oneiron call notes.kind.register --place <place>
'{"kind":"plan","name":"Plan","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'`,
and the same for `decision` and `result`. The lead, through MCP:

- writes with `notes_create` (`"kind": "plan"`, `"decision"` or `"result"`; `"source": "Observed"`). A decision says what
  was decided and why, and names the plan in `about`. A result says what was measured, the numbers, and where the
  artefact is (a path and a commit: the file stays where it is).
- lists with `notes_list` `{"kind": "plan", "tag": null, "about": null, "count": null}` (a kind, or `null` for all: the
  newest first) and reads one with `notes_brief_view` `{"note": <id>}`. Each item says `written` (its first version),
  `edited` (its newest version: a note revised in place was edited later than it was written), its `version` and its
  `pin`. With `"order": "edited"` the list is the newest VERSION first, so the plan revised last is item 1; with no
  order (or `"written"`) it is the newest first by first version.
- revises the plan in place, whole, with `memory_edit_document` `{"entity": <the plan's id>, "replace": <the whole new
  text>, "at": <the pin it was read at>, "source": "Observed", "written_from": []}`: the document then reads exactly the
  new text (where another edit came after that pin, it stays, merged by the document's rule). The splice stays as it was:
  `{"entity", "offset", "remove": <characters taken out>, "insert", "source", "written_from"}`, made on the text the
  caller last read of that document with `memory_read_document_at` (or at the pin `at`, when it names one; as it stands
  when it read none). Where the plan moved since that reading, the splice takes out only the characters it saw and its
  text goes where its range began: what another session wrote after the reading stays. To splice again on the text
  your own edit made, read it first (or name the pin your edit answered as `at`). The note's text is one document of the core, which keeps every version. A PIN is one id, a string:
  `notes_create` answers `"pin"`, the pin of the text it wrote, and `memory_edit_document` answers the `"pin"` of the text
  as it stands with the edit, with `"chars"` and `"bytes"`, the length of that whole text: equal to the new text's own,
  the edit wrote what was meant, with no read back. The edit's reply also gives `"around"` (`from` and `to`, the edited
  span in characters of the new text, with up to 200 characters of it `before` and `after`; for a whole replace its
  first and last 200), `"base"` (the pin the edit was made on) and `"stale"` (true when that base was not the head: the
  edit was carried to the head and what was written since stands). Check those; do not read the whole plan back.
  `memory_read_document_at` `{"document": {"entity": <id>, "fork": null}, "at": <pin>}` reads the text as it stood at
  that pin, on either machine, and answers that same `"pin"` (`"at": null`: the text as it stands, with its pin), with
  `"chars"` and `"bytes"` of the whole text at it. A
  document edited by two writers can stand on several heads: then `"pin"` is `null` and `"version"` (`{"heads": [...]}`)
  beside it is what `at` takes. No verb lists a document's pins: the lead keeps the pin `notes_create` answered in the
  decision that made the revision, as its last line, `the plan as it stood: <pin>`.

## The kit: a company attached to a vault that stands (tools/m2/attach.sh, tools/m2/step7.sh)

`bash tools/m2/attach.sh <company>` does the Owner's part in the trial vault of tools/m2/trial.sh: the packs notes and
talk in force, the company's own project (below) with the three kinds at its place, the lead (an agent named as the company, the role member at
that place, both machines named for it, a key of its own on each machine, made there in `lead-<company>` beside the vault
on A and on B — A's key enrolled on A and B's key made on B and enrolled on A by A's key, so no private key leaves the
machine where it was made), and the project's own room with the lead in it. The trial vault's units run with `--seats`: the seat door is the socket
`ja-ocr-trial.seats` beside the vault's folder on each machine. The kit prints, and keeps in `attach-<company>.txt` beside
the vault, what the company is handed: the blocks above filled in with that seat door (the MCP config and the two hook
lines, each also in the form that reaches A through ssh from another machine) and the `talk_turn_post` call the lead asks
the Owner with. No line of it names `<keys>/door`. After them it prints, and keeps apart in `attach-<company>.owner.txt`,
the Owner's two commands at his own side of the door: `oneiron call talk.read.asks` lists the room's open asks, and a
`talk.turn.post` in the ask's thread that names its message answers one.
`bash tools/m2/rehearse.sh` runs the whole kit once, with the printed lines alone, in a throwaway vault.

A company's home is a child of the vault's root project, in the vault's own world (`tools/m2/company_project.sh`): the lead
leads it, the Owner is its board, its place is the company's place and the room its signed start makes is the company's
room; no World is made and no place is drawn. The record `lead-<company>.made` names it in the line `project=`. A record
of before has no such line and is read as it is. An attachment that ended red goes on when it is told again: what the door
answered done is kept in `.stages/<company>.stages` beside the vault until the record is written, with the names its acts
are told under, so the next try has the same person, project and room, also after an answer that was lost. It must name
the `M2_ALSO_AT` of the first. When the first try had made the key folders, move them away on both machines first, as the
red line says; their key may be enrolled already, so delete them once the new ones speak. To begin with a new person and a
new home instead, move the stages file away too. `bash tools/m3/check_company_attach.sh` checks this offline.

Re-keying a resident that was attached before per-host keys (holding the same copied `lead-<resident>` key folder on both
A and B): `bash tools/m3/rekey_resident.sh <resident>` (or equivalently `bash tools/m2/attach.sh rekey <resident>`) is the
single Owner command that moves the resident to a distinct key made on each host. It generates a brand-new sealed key on B
(`key new` on B; no private key is copied between hosts), enrols B's new key on A (vouched by A's held key, Owner confirming
if T10-held) and checks that B's new key answers `done` as the resident; then generates a fresh sealed key on A, enrols it on
A and checks it answers `done`, swaps both folders into `lead-<resident>` (mode 700), retires the old shared key in the vault
(`people.remove_key`, confirming `people.key_not_bound` on both A and B), and removes the old key folders from disk so no
private key exists on two hosts. Running it again when A and B already hold distinct working keys changes nothing.
`bash tools/m3/resident_rekey_test.sh` checks the full re-key flow, old-key refusal, idempotency, and enrolment refusal.

`bash tools/m2/attach.sh --harness antigravity <company>` (Claude Code's lines are the default) prints the company's lines
as Antigravity's files instead, each ready to write into the lead's workspace, and keeps them in
`attach-<company>.antigravity.txt`: `.agents/plugins/oneiron-vault/plugin.json` and `mcp_config.json`, and
`.agents/hooks.json`, each for a harness on A and for one on another machine (through ssh), all with the seat door alone.
`bash tools/m2/attach_antigravity.sh` checks them in a vault of its own: the files parse, the two hook commands answer
Antigravity's payloads through the seat door and the MCP command lists the seat's tools. It starts no Antigravity
session: what Antigravity itself does with the files (the events it fires, the payload of each) is taken from its docs.

`--harness codex`, `--harness grok` and `--harness sol` print the lines of a harness that gives a session no hook's words
before it starts: the MCP entry in the harness's own file, and ONE wrapper script around the harness's command that runs
`hook start` before it (the recall in front of the task on its standard input) and `hook end` after it exits. Sol runs
prime-agent, which has no hooks at all and reads its MCP servers from `<workspace>/.prime/agent/settings.json` (the
folder sol runs in, its `-C`): `{"mcpServers": {"oneiron": {"type": "stdio", "command": "/usr/bin/env", "args":
["ONEIRON_DOOR=<seat door>", "ONEIRON_PLACE=<place JSON>", "ONEIRON_REPLY_BUDGET=8000", "<oneiron>", "--as", "<key
folder>", "mcp"]}}}`. prime-agent takes an `env` value only as `{"env": "<a variable of the caller's>"}` and passes over
the whole file when one is a plain string, so the seat's variables are words of `/usr/bin/env`. The wrapper is
`<workspace>/.prime/oneiron-seat`; a loop runs `printf '%s' "$BRIEF" | .prime/oneiron-seat sol --tools -t max -C <workspace>
--done-file <file>` (sol reads its brief on its standard input when no words are given). A loop that rewrites
`settings.json` each turn keeps `oneiron` as one more key of `mcpServers`. `bash tools/m3/seat_kits.sh` checks the codex and
grok kits and `bash tools/m3/kit_fifth_harness.sh` sol's, each with a stand-in for the harness and no model.

THE SSH FORM of these three kits, for a harness on another machine than the vault's host A: ONE parameter names the vault's
host as that machine reaches it by ssh (`attach.sh --harness codex|grok|sol --vault-host <ssh name>`, or `VAULT_HOST` when a
script calls `kit`; the name is the caller's, never the tree's). The same two files are printed, kept in
`attach-<company>.<harness>.ssh.txt`: the MCP entry runs `ssh -o BatchMode=yes -o ConnectTimeout=10 <host> env ... <oneiron>
--as <key folder> mcp`, and the wrapper names the host and runs `hook start` and `hook end` there through ssh, the seat's
variables on ssh's command line, so each acts on the vault's host as the seat with the key folder that stays there. The
far machine needs ssh to the host in BatchMode and holds no key of the seat. Each hook of the wrapper (both forms) has its
own time limit of 60 s: a host not reached, or a hook not answered in time, ends that hook with one line on the standard
error that names it (`oneiron-seat: hook start: the vault's host <host> was not reached through ssh (...)`), and the turn
goes on without it. `bash tools/m3/kits_ssh_form.sh` checks the three, with ssh to the build host itself or a stub ssh.
Codex hands an MCP server only a short list of its own variables (HOME, LOGNAME, PATH, SHELL, USER, LANG, LC_ALL, TERM,
TMPDIR, TZ) and those its entry names in `env_vars`: the codex entry of the ssh form names `env_vars = ["SSH_AUTH_SOCK"]`,
so a seat machine whose ssh key is held only in an agent reaches the host. A company's move-in prints the same form:
`tools/m3/move_company_in.sh --harness codex|grok|sol --vault-host <ssh name> <company> <folder>` writes the ssh form into
`<folder>/.oneiron/kit.txt`, and its start line runs `hook start` on the vault's host through ssh; without the parameter
its output is as before. `bash tools/m3/move_in_ssh_form.sh` checks it (and, when the second machine of M1 reaches the
build host by ssh with what it has, runs one kit's three calls from there).

THE LEAD OF A SAVED DEFINITION. `bash tools/m2/attach.sh --definition '{"place":<place JSON>,"definition":"<id>",
"version":<n>}' <company>` makes the lead from a version of a definition the Owner saved
(`docs/ops/definition-resident.md`), not from an invitation. The version's one admission (`oneiron resident admit`)
gives the lead. FOR A NEW COMPANY save the definition at the place of the vault's root project, the `place` that
`oneiron project-frame '{}'` prints: the lead gets the company's own project under the root, as an invited one does (above),
on its lead seat and in its home room, and no World is drawn. What the admission gave the lead At the root's place is taken
back, and the bound's powers stand At the project's place alone. The definition stays at the root's place, which the record
keeps in the line `definition_place=`: `oneiron resident show <person> <that place>` reads it there and nowhere else
(`bash tools/m2/check_attach_definition_project.sh` checks this offline). For a definition saved at any other place, that
place is the company's, where the version's bound gives its powers: no project is started for it, and its room is the one
that stands there, or one made there now. Save one for the seat `loop` so, also for a new company: the vault's native host
has a lead read its definition at the place it works at, so a `loop` lead in a project gets no reference for that host, and
its identity says so. In both cases the lead has
what the version's bound allows and no member role. A lead enrols its key on B itself, so that key takes
`people.enrol_key` among the bound's verbs: with it the lead has a key made on each machine, as every company's; without
it its one key is A's, which every line of the kit uses, none is left on B, and the kit and the last line say so. Such a
lead is not read on B (step 7) and not moved there (`tools/m3/move_resident_to_machine.sh`). The seat of the definition
and the first of its models name the harness and the model of the kit, whatever `--harness` says: a seat with no kit
here is named in the vault's plain lines, and the seat `loop`, the vault's own, is handed its identity and no harness's
files, while the Owner's side keeps the reference the native host reads, `lead-<company>.resident.json`. Attached again,
with the REF or without, the definition is read (`oneiron resident show`) by the person of the record, at the place it was
saved at, and nothing is admitted; so is that of a lead invited before and bound since to a definition saved at its place
(`agentdef.bind`), which takes its REF once and keeps its role and its keys. An attach that ended red after its
admission is gone on with as the same lead with the same keys, whose folders stay where they are
(`.stages/<company>.stages` keeps it, as for every company). An admission that gave no profile is not asked again where
it may have made an agent, refused or not: whoever is new among the vault's people is named, has no key and is no lead.
One that was refused or held with nobody new leaves nothing. Save the definition at the root's place, or at a place of its
own, as `docs/ops/definition-resident.md` does, and at no company's: at the place of a company's project, with that
company's lead in its room, the vault refuses the admission after the agent is made (`scope.audience_wider`), and the
agent's Grant, at the whole vault, stands until the Owner takes it back (`grant.take_back`).
`bash tools/m2/definition_attach_check.sh` checks it with a stand-in for the program.

Step 7 of M2 (`tools/m2/step7.sh`) reads the trial vault through the company's seat door alone, with the lead's key, and
is green when the company's room holds a real turn of the lead: opened by `hook start` and completed by `hook end` with the lead's key, naming at least one plan, decision or result
the lead wrote in between, and read the same with the lead's key on the second machine.
