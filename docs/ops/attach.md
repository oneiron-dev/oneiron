# Attach an agent to the vault

An agent that stays in its own harness (Claude Code, Antigravity, a company's loop) works with the vault through the door,
as the person whose key it holds (`oneiron key new <folder> --person <id>`, enrolled by the Owner; tools/m2/step1.sh).

## The hooks: recall at the start of a turn, the turn kept at its end

Two commands of the program, both as the person of `--as <folder>` (or `ONEIRON_AS`), neither asking a model:

- `oneiron hook start [--query <words>]`: the turn's words (from `--query`, or the standard input: plain text or a hook's
  JSON with `prompt`) recall the notes the vault finds for them and the kept turns of the room that hold them, the few
  best, each with its id and writer, then the person's open asks. Printed on the standard output.
- `oneiron hook end`: the turn from the standard input (plain text, `{"asked": ..., "said": ...}`, or Claude Code's
  `Stop` JSON, whose transcript gives what was asked and what was said) is kept as a turn of the person in the room.

Both read `ONEIRON_DOOR` (the door's socket, `<keys>/door`), `ONEIRON_PLACE` (the place, as `oneiron id` prints it) and
`ONEIRON_ROOM` (the person's room), or `--place` and `--room`. A hook that cannot reach the door, or is refused, says one
line on the standard error and exits 0: it never blocks the harness.

Claude Code, in `.claude/settings.json` (the hooks inherit `env`):

```json
{
  "env": {"ONEIRON_DOOR": "<keys>/door", "ONEIRON_AS": "<the person's key folder>",
          "ONEIRON_PLACE": "<the place JSON>", "ONEIRON_ROOM": "<the room's id>"},
  "hooks": {
    "UserPromptSubmit": [{"hooks": [{"type": "command", "command": "oneiron hook start"}]}],
    "Stop": [{"hooks": [{"type": "command", "command": "oneiron hook end"}]}]
  }
}
```

A company's loop (Antigravity has no hooks), with the same four variables set, around each turn:

```sh
oneiron hook start --query "$TASK" > recall.txt          # before: recall.txt goes to the lead with the task
printf 'asked: %s\ndone and said: %s\n' "$TASK" "$RESULT" | oneiron hook end   # after: the turn is kept
```

The check of both, on two machines: `M1_HOST_B=<ssh name> bash tools/m2/step4.sh`.
