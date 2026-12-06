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
