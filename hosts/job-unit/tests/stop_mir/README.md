# Linux stop timing

Anneal captures `timing::stop` from the full `src/linux/timing.rs` module. For
every positive `u64` grace, the largest whole-millisecond margin within both
50 ms and one eighth of the grace leaves a positive TERM-to-KILL timeout.
Three margins and that timeout use exactly the grace. Even a zero input
returns a 1 ms timeout, since systemd treats zero as unbounded.

The proof requires termination and unchanged caller memory. The Rust tests
check the timeout and timer arguments sent to a stand-in manager. Scheduling
latency and process termination still require host qualification.

Run both commands from the repository root with the pinned Linux toolchain.
The second requires Lean to reject each of the three edits in `target.toml`.

```sh
python3 -I tools/price_proof/check_mir.py hosts/job-unit/tests/stop_mir
python3 -I tools/price_proof/check_mir.py hosts/job-unit/tests/stop_mir --faults
```
