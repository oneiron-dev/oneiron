# PIN retry wait

The selected unit is `timing::wait_left_ms` from the complete production
module `src/user_presence/timing.rs`. Each clock has a fifteen-minute
countdown. An earlier reading leaves that clock at the full fifteen minutes.
The answer is the shorter remaining time. This lets wall time count sleep and
monotonic time count progress across an adjustment of the wall clock.

The property requires termination, this exact result and unchanged caller
memory for all four unsigned 64-bit readings and valid caller memory.
The attempt counter, conversion to seconds and prompt interactions are
checked at the public gate in `tests/user_presence.rs` with
`--features test-keystore`.

Run from the repository root on Linux. The second command applies two
independent edits to temporary copies and requires Lean to reject both.

```sh
python3 -I tools/price_proof/check_mir.py leaves/leaf-keystore/tests/pin_wait_mir
python3 -I tools/price_proof/check_mir.py leaves/leaf-keystore/tests/pin_wait_mir --faults
```
