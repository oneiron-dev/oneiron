# Attach an agent to the vault

An agent that stays in its own harness (Claude Code, Antigravity, a company's loop) works with the vault through the door,
as the person whose key it holds (`oneiron key new <folder> --person <id>`, enrolled by the Owner; tools/m2/step1.sh).
Each command below reads `ONEIRON_DOOR` (the door's socket `<keys>/door`, or the seats' side of `run --seats <path>`, where
a call is proved by the caller's key alone), `ONEIRON_AS` (the person's key folder; or `--as <folder>`) and `ONEIRON_PLACE`
(the place of a call that names none, as `oneiron id` prints it).

## MCP: the door's verbs as tools (tools/m2/step2.sh)

`oneiron mcp` is a server on stdio. Its tools are the door's own verbs (`pack.list_verbs`, asked as the person), each with
`.` written `_` (`notes_create`), its arguments `{"args": <the verb's input form as JSON>, "place": <a place>}`; a refusal is
the tool's error in the Gate's words. Claude Code (`.mcp.json`) and Antigravity (MCP Servers, Manage, View raw config:
`mcp_config.json`) take the same block. With Antigravity's sandbox on, the harness starts the server outside the sandbox.

    {"mcpServers": {"oneiron": {"command": "<path of oneiron>", "args": ["--as", "<key folder>", "mcp"],
      "env": {"ONEIRON_DOOR": "<door>", "ONEIRON_PLACE": "<place JSON>"}}}}

## The hooks: recall at the start of a turn, the turn kept at its end (tools/m2/step4.sh)

- `oneiron hook start [--query <words>]`: the turn's words (from `--query`, or the standard input: plain text or a hook's
  JSON with `prompt`) recall the notes the vault finds for them and the kept turns of the room that hold them, the few
  best, each with its id and writer, then the person's open asks. Printed on the standard output.
- `oneiron hook end`: the turn from the standard input (plain text, `{"asked": ..., "said": ...}`, or Claude Code's
  `Stop` JSON, whose transcript gives what was asked and what was said) is kept as a turn of the person in the room.

Neither asks a model. Both also read `ONEIRON_ROOM` (the person's room), or `--place` and `--room`. A hook that cannot
reach the door, or is refused, says one line on the standard error and exits 0: it never blocks the harness.
Claude Code, in `.claude/settings.json` (the hooks inherit `env`):

    {"env": {"ONEIRON_DOOR": "<keys>/door", "ONEIRON_AS": "<the person's key folder>",
             "ONEIRON_PLACE": "<the place JSON>", "ONEIRON_ROOM": "<the room's id>"},
     "hooks": {"UserPromptSubmit": [{"hooks": [{"type": "command", "command": "oneiron hook start"}]}],
               "Stop": [{"hooks": [{"type": "command", "command": "oneiron hook end"}]}]}}

A company's loop (Antigravity has no hooks), with the same four variables set, around each turn:

    oneiron hook start --query "$TASK" > recall.txt          # before: recall.txt goes to the lead with the task
    printf 'asked: %s\ndone and said: %s\n' "$TASK" "$RESULT" | oneiron hook end   # after: the turn is kept
