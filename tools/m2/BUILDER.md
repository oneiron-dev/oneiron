# A builder of the Engine lane, from inside the lane's vault
The lane's vault runs as the units oneiron-lane on the build host (A) and on the second machine (B): `tools/m2/lane.sh`.
The Owner attaches each builder once (`lane.sh attach <builder>`) and hands it ONLY its key folder and the seats' path;
its harness is wired from `attach-<builder>.txt` beside the vault (the MCP server and the two hook lines, as ja-ocr's lead).
Each builder has A PLACE OF ITS OWN and its room there (one room a place, q43): its notes, its turns and its asks are
there. The lane's rows stay at the table's place (the last line of attach-<builder>.txt), where every builder is a member
too. Every command below runs with those two alone: `P=<the program>; export M2_TABLE_EXPORT=<the table's export> ONEIRON_DOOR=<seats> ONEIRON_AS=<key folder>
ONEIRON_PLACE=<its own place> ONEIRON_ROOM=<its room> TABLE=<the table's place>` (M2_TABLE_EXPORT as attach-<builder>.txt
names it: where step 9 writes the table's export); `call` is `$P --as $ONEIRON_AS call
<verb> --place $ONEIRON_PLACE '<json>'` and `tcall` the same with `--place "$TABLE"` (over MCP the same verbs are the
tools tasks_list, tasks_take, ..., each with the argument place). tasks.*, program.* and the notes PAGE.md and
DIRECTION.md are called with tcall; notes.create of a plan or a result with call.
1. Open the turn: `$P hook start --query "<what you take on>" > recall.txt` (the recall; the turn opens in the room). The
   kit's export line carries ONEIRON_TABLE, the table's place (row m3-kit-names-the-table), so the recall also shows the
   rows given to you by name there; a `--table` or an ONEIRON_TABLE set after that line wins.
2. Next: `tcall tasks.list '{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":null,"ready_only":true}'`;
   take the smallest open row whose open_to_take is true.
3. Take it: `tcall tasks.take '{"task":"<task>"}'` (a second taker is refused with "taken by <who> at <when>").
4. Read the piece and the page: `tcall tasks.get '{"task":"<task>"}'` (brief.objective is the piece, brief.done_means the
   done command and its expected output); `tcall notes.list '{"kind":null,"tag":null,"about":null,"count":null}'` and
   `tcall notes.brief.view` of the notes titled PAGE.md and DIRECTION.md (the newest title wins; they stand at the table's
   place, and a note is read at its own place).
5. Write the plan: `call notes.create` with kind plan. Blocked: post an ask to the Owner in the room (talk.turn.post,
   addressed to the Owner, as attach-<builder>.txt shows) and go on with your default.
6. Work in your worktree on A (a git worktree of the lane's repository there, on branch row/<id>); commit.
7. Run the done command through the Engine: `tcall program.run '{"work":"<task>","worktree":"<worktree>","command":"<done>",
   "expect":"<expected>","env":[["CARGO_BUILD_JOBS","4"],["RUST_TEST_THREADS","4"]]}'`, then `tcall program.read '"<task>"'`
   until state is Ended: reads "done command passed" (exit 0 WITH the expected output), or why not. Commit first: the run's
   receipt holds the commit the worktree stood at. A failed run is mended and run again under the same task.
8. Hand in: `tcall program.hand_in '{"work":"<task>","repo":"<repository>","branch":"row/<id>","head":"<commit>"}'`.
9. Land: `bash tools/m2/lane.sh land <builder> <task> "<the lane's branch>" "<the lane's inside remote>" "<this machine's own
   patterns>"`, with those two alone (ONEIRON_AS and ONEIRON_DOOR set, P and TABLE as above: every call of it is the
   builder's own at the seats' side, the row's read and the door's read of the table for its export too; no record beside
   the vault, no Owner's door, no ssh; tools/m2/step9_two_inputs.sh) (the landing at the door: program.land as the
   builder, waited for; it takes only a passed run of exactly the handed-in head, else it is refused as program.no_passed_run, and the landing names the receipt it took): landed
   with its commit, and the row's task done ("landed at <commit> from <branch>"); stopped by the scan (the file named);
   handed back (the files of the conflict named: merge, again). Landed, THE TABLE IS EXPORTED whole outside the vault (row
   lane-table-export: table-<time>.json at the setting M2_TABLE_EXPORT, else the record table-export beside the vault;
   table.json links the newest, every one before stands under its time). A failed export is said on the landing's line
   ("THE TABLE'S EXPORT FAILED: ...") and the answer is red; the landing stands: `lane.sh export` writes it again. Green only with the row
   closed: a row you do not hold (not taken, or held by another) or a refused finish is said on the line ("ITS ROW IS NOT
   DONE: ...") and the answer is red; the landing stands, and the row is closed by its holder or the Owner.
10. Close the row: `call notes.create` with kind result (naming the commit).
11. Keep the turn: `printf 'asked: %s\ndone and said: %s\n' "$TASK" "$RESULT" | $P hook end` (it names the notes written).
`M1_HOST_B=<B> bash tools/m2/first_row.sh` reads all of it back on A and on B.
WHAT THE SWITCH STILL NEEDS (the Orchestrator's): the sqlite table stays the lane's record until then.
- The table: `lane.sh import` opens the open rows again and again; a row's state does not flow back (a claim, a hand-in
  or a landing in the vault is not written to the sqlite table, and the table's own claims are not taken in the vault).
- The landing: program.land pushes to the lane's inside remote on A, never to the public one; land_row.sh still squashes
  the builder's branch onto rebuild and pushes after its scan. The switch is program.land's target and remote becoming
  rebuild and the public remote, behind land_row.sh's scan, with the suite and the grader run after it.
- The starter: a builder unit started with the key folder and the seats' path alone (its worktree on A, made from the lane's repository there, not copied in by a wrapper).
- The width: eight seats turning at once in one vault (row m2-seats-at-once).
