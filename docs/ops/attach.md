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

Each command below reads `ONEIRON_DOOR` (for an agent: `<seat door>`), `ONEIRON_AS` (the person's key folder; or
`--as <folder>`) and `ONEIRON_PLACE` (the place of a call that names none, as `oneiron id` prints it).

## MCP: the door's verbs as tools (tools/m2/step2.sh)

`oneiron mcp` is a server on stdio. Its tools are the door's own verbs (`pack.list_verbs`, asked as the person), each with
`.` written `_` (`notes_create`), its arguments `{"args": <the verb's input form as JSON>, "place": <a place>}`; a refusal is
the tool's error in the Gate's words. Claude Code (`.mcp.json`) and Antigravity (MCP Servers, Manage, View raw config:
`mcp_config.json`) take the same block. With Antigravity's sandbox on, the harness starts the server outside the sandbox.

    {"mcpServers": {"oneiron": {"command": "<path of oneiron>", "args": ["--as", "<key folder>", "mcp"],
      "env": {"ONEIRON_DOOR": "<seat door>", "ONEIRON_PLACE": "<place JSON>"}}}}

## The hooks: recall at the start of a turn, the turn kept at its end (tools/m2/step4.sh)

- `oneiron hook start [--query <words>]`: the turn's words (from `--query`, or the standard input: plain text or a hook's
  JSON with `prompt`) recall the notes the vault finds for them and the kept turns of the room that hold them, the few
  best, each with its id and writer, then the person's open asks. Printed on the standard output. With a room, the
  start also opens the turn there: the first message of an incomplete turn of the person, which names what was recalled
  (ids, no text) and what was asked. An open turn is recalled by no later start.
- `oneiron hook end`: the turn from the standard input (plain text, `{"asked": ..., "said": ...}`, or Claude Code's
  `Stop` JSON, whose transcript gives what was asked and what was said) is kept as a turn of the person in the room: it
  goes on with the turn the person's last start opened and completes it, and adds one line `wrote: <kind> <note>, ...`
  for the notes the person wrote at the place since that start. With no open turn it is a turn of its own.

Neither asks a model. Both also read `ONEIRON_ROOM` (the person's room), or `--place` and `--room`. A hook that cannot
reach the door, or is refused, says one line on the standard error and exits 0: it never blocks the harness.
Claude Code, in `.claude/settings.json` (the hooks inherit `env`):

    {"env": {"ONEIRON_DOOR": "<seat door>", "ONEIRON_AS": "<the person's key folder>",
             "ONEIRON_PLACE": "<the place JSON>", "ONEIRON_ROOM": "<the room's id>"},
     "hooks": {"UserPromptSubmit": [{"hooks": [{"type": "command", "command": "oneiron hook start"}]}],
               "Stop": [{"hooks": [{"type": "command", "command": "oneiron hook end"}]}]}}

A company's loop (Antigravity has no hooks), with the same four variables set, around each turn:

    oneiron hook start --query "$TASK" > recall.txt          # before: recall.txt goes to the lead with the task
    printf 'asked: %s\ndone and said: %s\n' "$TASK" "$RESULT" | oneiron hook end   # after: the turn is kept

## The plan, the decisions and the results: notes of three kinds (tools/m2/step5.sh)

No store of its own: each is a note at the company's place (the place the lead's role reaches, `ONEIRON_PLACE`), told apart
by its `kind`. The Owner registers the three kinds once, at that place: `oneiron call notes.kind.register --place <place>
'{"kind":"plan","name":"Plan","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'`,
and the same for `decision` and `result`. The lead, through MCP:

- writes with `notes_create` (`"kind": "plan"`, `"decision"` or `"result"`; `"source": "Observed"`). A decision says what
  was decided and why, and names the plan in `about`. A result says what was measured, the numbers, and where the
  artefact is (a path and a commit: the file stays where it is).
- lists with `notes_list` `{"kind": "plan", "tag": null, "about": null, "count": null}` (a kind, or `null` for all: the
  newest first) and reads one with `notes_brief_view` `{"note": <id>}`.
- revises the plan in place with `memory_edit_document` `{"entity": <the plan's id>, "offset": 0, "remove": <characters
  taken out>, "insert": <the new text>, "source": "Observed", "written_from": []}`: the note's text is one document of the
  core, which keeps every version. `memory_read_document_at` `{"document": {"entity": <id>, "fork": null}, "at": null}`
  gives the text and its `version`, a pin; the same call with `"at": <pin>` reads that version again, on either machine.
  No verb lists a document's pins: the lead reads the pin before it revises and keeps it in the decision that made the
  revision (step 5 keeps it as the decision's last line, `the plan as it stood: <pin>`).

## The kit: a company attached to a vault that stands (tools/m2/attach.sh, tools/m2/step7.sh)

`bash tools/m2/attach.sh <company>` does the Owner's part in the trial vault of tools/m2/trial.sh: the packs notes and
talk in force, the company's own place with the three kinds, the lead (an agent named as the company, the role member at
that place, both machines named for it, a key of its own in `lead-<company>` beside the vault on A and on B), and the
company's room with the Owner and the lead in it. The trial vault's units run with `--seats`: the seat door is the socket
`ja-ocr-trial.seats` beside the vault's folder on each machine. The kit prints, and keeps in `attach-<company>.txt` beside
the vault, what the company is handed: the blocks above filled in with that seat door (the MCP config and the two hook
lines, each also in the form that reaches A through ssh from another machine) and the `talk_turn_post` call the lead asks
the Owner with. No line of it names `<keys>/door`. After them it prints, and keeps apart in `attach-<company>.owner.txt`,
the Owner's two commands at his own side of the door: `oneiron call talk.read.asks` lists the room's open asks, and a
`talk.turn.post` in the ask's thread that names its message answers one.
`bash tools/m2/rehearse.sh` runs the whole kit once, with the printed lines alone, in a throwaway vault.

Step 7 of M2 (`tools/m2/step7.sh`) reads the trial vault through the company's seat door alone, with the lead's key, and
is green when the company's room holds a real turn of the lead: opened by `hook start` and completed by `hook end` with the lead's key, naming at least one plan, decision or result
the lead wrote in between, and read the same with the lead's key on the second machine.
