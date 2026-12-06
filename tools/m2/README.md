# tools/m2: the test of M2, "the builders move in"
`M1_HOST_B=<ssh name> bash tools/m2/move_in.sh [--steps 1,..,7]` runs each step's check and prints its line, then `M2: k of 7 steps green`.
1. `step1.sh` (row m2-builder-key): a builder has a key of its own and speaks at the door as itself on A and on B.
2. `step2.sh` (row m2-table): the lane's table lives in the vault: a row is opened, listed as next, taken, and read as taken on B.
3. `step3.sh` (row m2-ask): a builder asks on its row and is answered; the row's room keeps its turns across a stop and a start.
4. `step4.sh` (row m2-run): the done command runs from inside, started as the builder, and the run is kept on the row.
5. `step5.sh` (row m2-land): hand-in and landing from inside, with the scan before any push; the row reads landed.
6. `step6.sh` (row m2-own-seat): one try of a builder on our own seat, against our own model, acting through the Gate.
7. `step7.sh` (row m2-first-row): a real row of this lane taken, built, tested, handed in and landed from inside.
A step file, written by its own row to the statement in that row: it runs alone (`bash tools/m2/stepN.sh` from the tree's root,
with M1_PROGRAM, M1_NODE, M1_HOST_B and m1.env as tools/m1 reads them), makes its own vault on A and on B with tools/m1/lib.sh,
prints exactly one line `step N green: <what ran>` or `step N red: <the first answer that was not the expected one>` (other
output goes to standard error or comes before it as `passed: ...` lines), and stops its hosts. move_in.sh reads a missing file,
no step line or more than one as red. Nothing under tools/m1 changes for M2.
