# Presence expiry

The selected unit is `timing::within_window`. The checker stages the complete
production file from `src/user_presence/timing.rs` and a one-line module
declaration. The independent specification uses natural-number deadlines.
For every pair of wall and monotonic readings in the unsigned 64-bit range,
the result must equal membership in both fifteen-minute half-open intervals.
The proof also requires termination without panic and unchanged caller memory.

Run both checks on Linux from the repository root. The second check requires
Lean to reject both deliberate changes in temporary copies.

```sh
python3 -I tools/price_proof/check_mir.py leaves/leaf-keystore/tests/presence_mir
python3 -I tools/price_proof/check_mir.py leaves/leaf-keystore/tests/presence_mir --faults
```

The gate's lock ordering, cancellation, backend notification and PIN wait
are exercised through `tests/user_presence.rs` with `--features test-keystore`.
