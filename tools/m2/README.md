# tools/m2: the test of M2, "one company moves in"
`M1_HOST_B=<ssh name> bash tools/m2/move_in.sh [--steps 1,..,7]` runs each step's check and prints its line, then `M2: k of 7 steps green`.
The company (ja-ocr first) moves in ATTACHED: its lead stays in its own harness and works with the vault through the door.
1. `step1.sh` (row m2-builder-key): the lead has a key of its own and speaks at the door as itself, on A and on B.
2. `step2.sh` (row m2-mcp): an outside agent reaches the door over MCP as itself.
3. `step3.sh` (row m2-ask): the lead asks in a room and is answered; the room keeps its turns.
4. `step4.sh` (row m2-hooks): a turn starts with the vault's recall and ends kept (the hooks of Claude Code, the same two commands
   for a company's loop).
5. `step5.sh` (row m2-memory): plan, decisions and results written and read back: notes of three kinds, through MCP
   (`memory_client.py`).
6. `step6.sh` (row m2-own-seat): one try on our own seat, against our own model.
7. `step7.sh` (row m2-company-turn): one real turn of ja-ocr with the vault as its memory.
A step file, written by its own row to the statement in that row: it runs alone (`bash tools/m2/stepN.sh` from the tree's root,
with M1_PROGRAM, M1_NODE, M1_HOST_B and m1.env as tools/m1 reads them), makes its own vault on A and on B with tools/m1/lib.sh,
prints exactly one line `step N green: <what ran>` or `step N red: <the first answer that was not the expected one>` (other
output goes to standard error or comes before it as `passed: ...` lines), and stops its hosts (step 7 alone reads the trial
vault of the company that stands, and stops nothing). move_in.sh reads a missing file,
no step line or more than one as red. Nothing under tools/m1 changes for M2.

`bash tools/m2/trial.sh start|upgrade|status` (row m2-trial-vault): the trial vault of the company, standing on A and on B as
user units and upgraded in place; step 7 reads it. Each verb prints one line `trial vault green: ...` or `trial vault red: ...`.
The header of trial.sh says what lies in its folder; who makes a place or a room in it adds a line to `places` or `rooms` there.

`bash tools/m2/pass_deadline.sh` (row gate-wait-deadline): a Dreamer pass told with a deadline of 900 s is not given up at the
600 s of `gate.awaited_send_wait_ms`; a pass told with none is. Two vaults of its own on this machine, about eleven minutes.

`bash tools/m2/attach.sh <company>` (row m2-company-turn): the kit. It attaches a company to the trial vault (its lead with a key
of its own, its place, its room) and prints the MCP config and the two hook lines, kept in `attach-<company>.txt` beside the
vault, then the Owner's two commands for the room's asks, kept apart in `attach-<company>.owner.txt`. A company is handed only
its own keyed door (row m2-seat-door): the seats' side of the door (`run --seats`), where a call is proved by the caller's own
key or not carried. `seat.sh` opens it in a step's own vault; the trial vault's units open it beside the vault's folder. `bash tools/m2/rehearse.sh` runs the whole kit with a company
named rehearsal in a throwaway vault and prints `rehearsal green: ...` or `rehearsal red: ...`; it counts for nothing in step 7.

`bash tools/m2/seat_key_at_once.sh` (row hole-seat-key): a seat's key serves its hooks, its MCP server and a read at the same
time. Alone, in its own vault on one machine: the seat's MCP server is kept open, and beside it, with the same key folder, run
`hook start`, a read through the keyed door, `hook end`, four reads started at the same moment and a second MCP server; it
prints `seat key at once: green` or `seat key at once: red: <the first call that was refused or did not load>`. The piece: a
key of one's own is read to sign and nothing of its folder is held (`OwnKey::open`, hosts/node/src/door.rs, on
`Keystore::read`, core/core-secret/src/keystore.rs); `keystore.lock` guards the folder's writer (`key new`, a host's own
keystore), not a process that signs.

`bash tools/m2/attach.sh --harness antigravity <company>` (row attach-antigravity; Claude Code's lines are the default) prints the
company's lines as Antigravity's files, each ready to write into the lead's workspace: the plugin with the MCP server
(`.agents/plugins/oneiron-vault/plugin.json` and `mcp_config.json`) and `.agents/hooks.json` with `PreInvocation` and
`Stop`, kept in `attach-<company>.antigravity.txt`. The adapter `M2_ANTIGRAVITY_HOOK` of attach.sh opens a turn with recall at
the first model call of each top-level prompt and completes it at `Stop`. `bash tools/m2/attach_antigravity.sh` checks the
files in its own vault: they parse as JSON, the hooks answer through the keyed door for two prompts in one conversation, and
the MCP command lists the seat's tools. It prints `attach antigravity green: ...` or `attach antigravity red: ...`.

`bash tools/m2/model_beside.sh` (row m2-model-beside): the door answers while a model call is open. Alone, in its own vault on A
and on B, with a model server of its own that holds its answer 30 seconds (`held_model.py`); it prints `model beside green: ...`
or `model beside red: ...`. The piece that runs an effect beside the host's loop is `hosts/node/src/outside/beside.rs`: a port
wrapped in it starts its send on a thread and says "it left" (`OutsidePort::send_beside`), the Gate's effect step leaves the
try running and asks at each tick how the send stands (`OutsidePort::beside`), and it takes the answer once and records it as
the outcome of that send, told to the pack as every outcome. `fill_leaving_ports` (hosts/node/src/lib.rs) wraps the ports with
an awaited send (the model call) and no other; another long effect moves beside the loop by wrapping its port there.

`bash tools/m2/hook_start_time.sh` (row hole-hook-start): the start hook's time and its count of door calls, on an empty vault
and again after 2000 notes, in its own vault through a seat's keyed door; it prints `hook start: green: ...` or
`hook start: red: ...`, with both times, both counts and the host's load. A start is three requests at the door (the key's
proofs for its calls in one `challenge`; the recall in one `calls`: `notes.find` for all the words, the room, the open asks; the
post that opens the turn), where it was two for each of up to 19 calls. What still grows with the vault is each call itself: a
call commits, and a commit of core-store copies the whole map of rows (`State::steps`, `Arc::make_mut` on a map a snapshot
shares), so the check stays red on its time with 2000 notes until that is mended (row store-commit-copies-rows).

`bash tools/m2/hook_start_race.sh` (row hook-start-race, q53): sessions under ONE key start at the same moment in an empty
room. Alone, in its own vault on A (the seats' side of the door, no model): 5 rounds, each in a fresh room at a place of its own,
4 sessions released by one barrier (`hook_start_race_client.py`) run `hook start --session`, then their 4 `hook end` together;
it prints `hook_start_race: green (...)` or `hook_start_race: red (...)`. Every start exits 0 and silent; the room holds 4 open
turns, one a session, one with no parent and every other after a turn that stands in the room; each end closes its own turn.
The mend is in hook start alone (hosts/node/src/hook.rs, `post_after_head`): a post refused `talk.shape_refused` (no parent
where a sibling's turn has landed since the head was read) or `gate.stale` is told again after the head as it stands then, at
most 5 times, a pause under 200 ms before each; then the start says today's sentence with the number of times it was told. An
end's turn of its own goes through the same lines; an end that goes on with its own open turn names no head and meets no race.

`bash tools/m2/seat_tools.sh` (row hole-seat-tools): a seat's MCP tools are exactly the verbs its Grant can call, each with
the fields of its form. Alone, in its own vault on A only (the seats' side of the door; the packs notes and talk), with a
seat given a narrow Grant by hand (`grant.give`: the powers of `pack.list_verbs`, `notes.create`, `notes.brief.view` and
`notes.find`, no role); it prints `seat tools: green (...)` or `seat tools: red (...)`. Over MCP
(`seat_tools_client.py`) the seat's `tools/list` must name exactly the verbs of the Owner's whole list whose power is in
that Grant, every tool's `args` schema must give its form's fields with the required ones marked, `notes_brief_view`
called with the one field its schema requires reads the Owner's note as the seat, `notes_create` with the fields of its
schema is answered by the Gate (done, or held for the Owner), `grant.give_role` by its dotted name is refused by the Gate,
and the Owner's own list over MCP is whole.

`bash tools/m2/tool_fields.sh` (row hole-tool-fields): every input schema a seat's tools list carries the fields of its
verb's form, their types and which are required, for a seat's key and for the Owner's alike. Alone, in its own vault on A
only (the seats' side of the door; the packs notes and talk), with a seat given a narrow Grant by hand (the powers of
`pack.list_verbs`, `notes.find`, `talk.read.room` and `memory.search`, no role) and added to a room; it prints
`tool fields: green (...)` or `tool fields: red (...)`. Over MCP (`tool_fields_client.py`), first as the Owner, then as the
seat: every place of every listed `args` schema says its type and every object which of its fields are required; three
verbs of three packs (`notes.find`, `talk.read.room`, `memory.search` of the core) are called with arguments built from
the listed schema alone and answered done as the caller; each called without one field its schema marks required is
refused by that field's name, and each listed field given a value of another kind is refused by that field's name (so no
field is listed, renamed or marked required that the form does not make so); the seat's schemas are the Owner's. The
schema is read off the form's own type (`hosts/node/src/shape.rs`); a map whose key no stand-in fits (an id) still names
the type of its values.

`bash tools/m2/form_refusal.sh` (row hole-form-refusal): a refused call names the fields its form wants. Alone, in its own
vault on A only (the packs notes and talk; with no M1_PROGRAM it builds the tree's oneiron), with a seat given a narrow
Grant by hand (the powers of `pack.list_verbs` and `notes.create`); it prints `form_refusal: green (...)` or
`form_refusal: red (...)`. Over MCP as the seat (`form_refusal_client.py`): `notes_create` with a text at `overrides` (a
nested form) is refused `host.door_frame` and the text names every field of that form to the leaf and no word of the text
given; with a field the form does not have it is refused `host.door_frame`, naming that field and every field of the form;
the call made again from what the two refusals named is taken (the Gate answers it as the seat: done, or held for the
Owner by its own rule). After serde's sentence the refusal writes `; the form wants at <place> (...): <schema>`, the schema
of the place that failed in the rendering tools/list shows (`hosts/node/src/wants.rs`, over `hosts/node/src/shape.rs`);
the door's error data carries it as `at` and `wants`. A field the form does not have, which serde dropped unread, is
refused by name.

`bash tools/m2/run_beside.sh` (row m2-run-beside): a builder's program runs beside the host's loop and the door answers while it
runs. Alone, in its own vault on A and on B; it prints `beside green: ...` or `beside red: ...`. The port `program.process` is
wrapped in the same piece as the model call (`hosts/node/src/outside/beside.rs`; the opener names it in `Opening::beside`,
`hosts/node/src/program.rs`): `program.run` answers `{work, state: Running}` at once, the program is started on a thread of
its own at the host's next turn, and its end (exit code, milliseconds, last lines) is taken by the Gate at a later tick and
told to `program.outcome` as every outcome. A caller waits for the end by asking `program.read "<work id>"` until `state` is
`Ended` or `Cut`. Several programs run at once, and a program may ask the door of its own machine. A host that goes while a
program runs takes the program with it; after the reopen that run reads `cut`.
`bash tools/m2/run_receipt.sh` (row row-run-receipt): a landing inside takes only a passed run of the very head that is
handed in. Each `program.run` is its own receipt under the work id (`program.receipts "<work id>"` reads them all; `program.read`
the newest): the commit the host read in the worktree before the program started, whether tracked files differed from it, the
exit code, and `passed` only at exit 0 WITH the expected lines printed last. `program.land` refuses by `program.no_passed_run` a
hand-in with no passed run of exactly its head, and the landing names the receipt it took. Alone, in its own vault on A.
`M1_HOST_B=<host> bash tools/m2/vault_outlives.sh` (row vault-upgrade): a vault outlives the code that wrote it. Alone, in its
own vault on A and on B: the program of an older commit of rebuild (`M2_OLD_REV`, default b9daead012; built once from
`git archive` of a clone, `M2_OLD_CLONE` or this tree's, into `~/.cache/oneiron-m2/old-host/<commit>`, whose STAMP names the
commit) makes the vault, writes notes, a room's thread, a claim and the crypto policy on A and a note on B; the head's program
then opens the same folders on both machines (the Owner's accept-upgrade for each changed pack), every item reads back with
every field the old read gave, and a new note written on each machine lands on the other. It prints `vault outlives: green
(...)`, naming the old commit, or `vault outlives: red (...)`.

`bash tools/m2/room_newest.sh` (row hole-room-newest): a room is read newest first and `after` takes a turn's id. Alone, in
its own vault on A only (the seats' side of the door; the pack talk), with a seat of the role member added to a room; it
prints `room_newest: green (...)` or `room_newest: red (...)`. Over MCP (`room_newest_client.py`) the seat posts three
turns and reads them through `talk_read_room`: its description says both orders; `rows: 1, order: "NewestFirst"` gives
the third; `after: "<the first turn's id>"` gives the second and the third; `rows: 1` read on with `after` = the
`read_on` of the read before, oldest first and newest first, repeats and skips none; and after the read that gave nothing,
its `read_on` gives the fourth turn posted then. The piece is the talk pack's form (packs/pack-talk/src/forms.rs):
`ReadRoomArgs.order` (`OldestFirst`, the default every caller had, or `NewestFirst`), `after` a `RoomFrom` (in JSON the
value a read gave, `{"at", "turn"}`, unchanged, or a turn's id as text; in the bytes an enum), and `RoomPage.read_on`
beside `next_after` (whose meaning, "more follows", the hook's paging keeps). The MCP tool's description carries what each
field of its form says of itself (hosts/mcp `fields_said`).

`bash tools/m2/recall_plan.sh` (row hole-recall-plan): the start hook's recall brings the seat's live plan and no raw turn
of its own room. Alone, in its own vault on A (the seats' side of the door; the packs notes and talk), with a seat made as
ja-ocr's lead is (the role member, in a room, its own key) and the kinds plan and result registered: the seat writes a
plan and edits it once, writes four result notes and keeps three turns in its room that say the results' words, with the
hook lines as attach.sh prints them; then `hook start` for a fourth turn, with words of the results and none of the plan,
must print the plan's line first (its id, its kind, the edited version's pin and text), the result notes, and no turn of
the room. It prints `recall_plan: green (...)` or `recall_plan: red (...)`. The piece is `start` in hosts/node/src/hook.rs:
at a place, the recall request also carries `notes.list` of the kind plan (the place's 16 newest; the person's own newest
is the first line), and the third request reads that plan at no version (`memory.read_document_at`, its text and pin) in
one `calls` with the post that opens the turn, so a start stays three requests. The notes take every slot (`2 * count`);
the room is read as one page of its 64 newest turns (its head for the post), and a kept turn of it is a line only when
`notes.find` finds no note for the words (M2 step 4 checks that case; q41 asks whether it stays). `notes.list` filters by
kind before it reads each note's kind defaults; it still reads every note row of the vault once per call (a list costs the
vault's notes, as a find of a writer-only note does).
`bash tools/m2/lane.sh start|upgrade|status|attach|rows|import` (row m2-first-row): the lane's own vault, units oneiron-lane on A and on B, made and upgraded as trial.sh makes the trial vault (`M2_VAULT=lane`); `attach <builder>` attaches a builder with the packs tasks and program in force, `rows` prints the open rows of the lane's sqlite table and `import` opens them in the vault with the lane's page and direction as notes, again and again; `M1_HOST_B=<host> bash tools/m2/first_row.sh` reads that a row was taken, run, handed in and landed from inside, on A and on B (tools/m2/BUILDER.md: the commands, in order).

`bash tools/m2/room_headers.sh` (row hole-room-headers): a room's read gives headers alone when asked, and where to read
on comes first. Alone, in its own vault on A only, with a seat of the role member in a room (as `room_newest.sh`); it
prints `room_headers: green (...)` or `room_headers: red (...)`. Over MCP (`room_headers_client.py`) the seat posts three
turns, the second of two messages, one of 40,000 bytes: `talk_read_room` with `limit: 0, rows: 3` gives three headers
in under 4,000 bytes of result with the big message's true length; `limit: 100` cuts the big body and says so (`shown`
of `bytes`); a header's `room` and `turn` handed to `talk_read_turn` give the turn whole; a read without `limit` gives
the turns whole as before; and in every read `after` and `more` stand whole in the result's first 300 bytes. The piece
is the talk pack's form (packs/pack-talk/src/forms.rs): `ReadRoomArgs.limit` (a `BodyLimit`; absent: as before),
`RoomPage.turn_headers` (`TurnHeader`, `MessageHeader`), and the JSON of `RoomPage`, whose fields are named in the order
of their letters (`after`, `head`, `more`, `next_after`, `read_on`, `turn_headers`, `turns`) because the door writes an
object's fields sorted. The MCP tool's description names its form's fields and the required ones (hosts/mcp
`fields_named`), and the field `limit` says how to read a long room: headers first, then one turn with `talk_read_turn`.

`bash tools/m2/room_newest_door.sh` (row hole-room-newest-door): a seat reads a room newest first and by headers alone at
its door. Alone, in its own vault on A only, as `room_headers.sh`, the seat's MCP server with `ONEIRON_REPLY_BUDGET=8000`;
it prints `room_newest_door: green (...)` or `room_newest_door: red (...)`. Over MCP (`room_newest_door_client.py`) the
seat posts 12 turns of 8 KiB of Japanese text: ONE call with `order: "NewestFirst", limit: 0, rows: 10` comes whole in
one part (no `reply_more`) with the 10 newest turns newest to oldest, each header with `at`, `seat`, `follows`, each
message's `bytes` and its first line cut to 60 characters (`HEADER_CHARS`); its `next_after` gives the 2 older; `head`
and `talk_read_turn` with `row.follows` walk back; `rows: 0` is refused in its own words (`talk.page_refused`: page
limit must be positive) and then names `limit` 0; the read with neither argument is as before. tools/list's description
of `talk_read_room` (the field `limit`'s text) names `order`, `limit`, `output.head` and the walk back by follows.

`bash tools/m2/reply_budget.sh` (row hole-reply-budget): no reply of the seat's MCP server is longer than the seat can read
inline. Alone, in its own vault on A only (the seats' side of the door; the pack notes), with a seat of the role member;
the seat's MCP config is the one the kit of `attach.sh` prints (its `ONEIRON_REPLY_BUDGET`, 8000). It prints
`reply_budget: green (...)` or `reply_budget: red (...)`. Over MCP (`reply_budget_client.py`) the seat writes a note of
200,000 bytes and one of 500; read with the budget, the long note's reply comes in parts, each within the budget, the
first line of each naming the bytes left and the cursor, read on by `reply_more`, and joined they are the reply that
budget 0 gives byte for byte (each call's own receipt set aside); the short note's reply is the same with and without
the budget; after eight more long replies the first one's cursor is refused with the word to call the tool again. The
piece is hosts/mcp (`Replies`): the budget, the parts, the eight held replies and the tool `reply_more`.

`bash tools/m2/long_document_edit_in_time.sh` (row hole-long-document-edit-returns-in-time): an edit of a long living
document returns in seconds. Its own vault on this machine, the lead at the seats' side of the door, through its MCP
server (`long_document_edit_in_time_client.py`): three plans of 2,000 characters each get an append of 1,900 (revision
2); a plan written in 29 revisions up to 34,000 characters gets the same append (revision 30). Each edit prints its
seconds, the rows the store read for it (`rows_read` at the Owner's door around it) and its line's ms from the host's
trace (ONEIRON_TURN_TRACE). Green: the long append within 5 s and within 3 times the short one (their median). The
pieces are the fold of `core/core-memory/src/text_ops.rs` (it walks runs, not a tree entry for each character) and
`memory.edit_document`, which reads its document's rows once (`text_ops::scanned_once`).

`bash tools/m2/doc_replace.sh` (row hole-doc-replace): a seat replaces a document whole in one call and reads its length in
every reply. Its own vault on A and on B, the lead at the seats' side of the door; it prints `doc_replace: green (...)` or
`doc_replace: red (...)`. Over MCP (`doc_replace_client.py`) tools/list shows `memory_edit_document`'s replace form
(`replace`, the whole new text, and `at`, the pin it was read at; `offset`, `remove` and `insert` stay the splice); a plan
of 1100 characters is replaced by 260 and by 2400 on A and by 180 and by 1900 on B, each read at its pin byte for byte on
both machines, `chars` and `bytes` of the whole text in every edit's and read's reply; the old forms give what they gave.
The form is `core/core-gate-bodies/src/core_body/memory_edit.rs` (its bytes are the old form's and a tail, so a pack's
splice reads as it always did); the length of an output's `text` is added by the MCP server for any other verb.

`bash tools/m2/doc_read_inline.sh` (row hole-doc-read-inline): a long document reads back inline through the seat's server.
Its own vault on A and on B, the lead at the seats' side of the door, its MCP server with the default config (no budget
set: 8000 bytes of the whole line, its structured copy counted); it prints `doc_read_inline: green (...)` or
`doc_read_inline: red (...)`. Over MCP (`doc_read_inline_client.py`) the cause is measured first with the budget off
(plans of 8,251 and 9,296 characters: the reply's text, its structured copy, its whole line); then a document of 12,000
characters with multi-byte text, read whole, comes in parts whose lines are each within 8000 bytes and join to it;
`memory_read_document_at` slices of 3,000 by `offset`, read on by `next_offset`, join to it; `tail` 500 is its last 500
characters; after an edit a slice at the older pin reads that revision; the same on B. The form is
`core/core-gate-bodies/src/core_body/memory_read.rs` (its bytes are the old form's and a slice when one is asked).

`bash tools/m2/write_retry_once.sh` (row hole-write-retry-once; M2-12 of the batch read of M2): a write the caller names and
sends twice makes one note. Alone, in its own vault on A only (the seats' side of the door; the pack notes), with a seat of
the role member and its MCP config as the kit of `attach.sh` prints it. It prints `write_retry_once: green (...)` or
`write_retry_once: red (...)`. Over MCP (`write_retry_once_client.py`), each send in a server process of its own:
`notes_create`'s schema names `call`; a named write sent again from another session answers with the first answer (its
note and receipt); a session that sends a named write and ends without reading the reply, then two more sends: one note;
the used name with other args is refused by the Gate (`gate.call_id_reused`); two sends at the same moment: one note; an
unnamed write sent twice: two notes; `notes_list` as the seat counts them. Then the booked check of the batch read as
written (`tools/review/test_m2_builder.py Builder.test_mcp_retry_names_the_same_write_after_reconnect`). The piece is
hosts/mcp (`CALL_FIELD`): the tool's `call` reaches the door as the call's name (under the seat's key id when the server
holds a key), and the Gate's GA-3 gives a repeat its first answer.

`bash tools/m2/list_by_edit.sh` (row hole-list-by-edit): a note list puts the note edited last first and says when each
note was edited. Its own vault on A and on B, the lead at the seats' side of the door; it prints `list_by_edit: green
(...)` or `list_by_edit: red (...)`. Over MCP (`list_by_edit_client.py`) tools/list shows `notes_list`'s field `order`;
the lead writes 20 notes of mixed kinds, the plan first, then edits the plan in place; `notes_list` with count 15, no
kind and `"order": "edited"` gives the plan as item 1 with `edited` later than `written` and the edit's pin, on A and on
B. Where the plan stands with no order (by first version, as M2's step 5 pins it; q47) is said, not judged. The piece is
packs/pack-notes (`ListOrder`; `NoteSeen.edited`, `version`, `pin`) and Memory's `document_edited`.

`bash tools/m2/ask_answer_closes.sh` (row ask-answer-closes; M2-18 of the batch read of M2): an answer made as the kit
prints it (`attach.sh`'s `M2_ANSWER`: in the ask's thread, naming its message, addressed to the asker) closes the ask and
opens none. Alone, in its own vault on A only, with a seat of the role member in a room: the seat asks the Owner, the
Owner answers with the filled kit line, then neither has an open ask; a turn that addresses the seat and answers nothing
is the seat's ask. Then the booked check `m2_batch_talk_asks` (`the_kit_answer_to_a_room_ask_leaves_a_new_open_ask_of_the_asker`).
It prints `ask_answer_closes: green (...)` or `ask_answer_closes: red (...)`. The piece is packs/pack-talk `open_asks`
(body/kept.rs): a turn that answers a message is no ask, a request of `talk.turn.ask_again` excepted.

`bash tools/m2/search_one_parse.sh` (row hole-search-one-parse; M2-16 of the batch read of M2): the start hook finds a room's
turn for a Japanese task by the same parse as the note it finds. Alone, in its own vault on A (the seats' side of the door;
the packs notes and talk), with a seat made as ja-ocr's lead is: the Owner says a turn in the room in Japanese, the seat
writes a note and keeps one turn with the hook lines as attach.sh prints them, all three holding the task's words; then
`hook start --query 低信頼の行を拾い直す` (one clause to a word splitter, held whole by none of them) must name the note
and the Owner's turn, and not the turn the hooks kept. It prints `search_one_parse: green (...)` or
`search_one_parse: red (...)`. The piece is `start` in hosts/node/src/hook.rs: the room's turns are matched by the vault's
word rule (`core_memory::index::channel_terms`, which the note search scores with: surface forms, stems, normalised forms
and the character n-grams of text written without spaces), not by the hook's own splitter; a turn the hooks kept (opened
by a start, or an end's own `asked: ... / done and said: ...` turn) is still a line only when no note is found (q41), a
turn said in the room otherwise is a line whenever it holds the words (q49). The booked check of M2-16 is
the unit test `a_start_looks_up_the_words_that_carry_the_turn` of hosts/node/src/hook.rs: the terms of that task
find a turn that holds its words and not its clause.
