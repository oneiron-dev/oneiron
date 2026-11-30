# core-decls: notes of builder b02 (wave 0)

Three numbers (the builders' host, 8 jobs, load average 3 to 5, median of 3, measured by hand with `measure_crate_seconds.py` of
my job folder because `tools/crate_seconds.sh` is not there yet):

- `cargo check -p core-decls` after a warm one-line edit: **0.17 s**
- `cargo test -p core-decls` after a one-line edit, build and run: **0.32 s** (2 tests)
- lines of Rust: **743** (source 710; tests 33). Budget 40,000 lines and 10 s: far under both.

The whole workspace checks again in 2.38 s after a one-line edit here.

## What stands for what

The crate started as the trial's declared forms, cut out by the lead (656 lines: `setting` 266, `schedule` 201,
`grant` 139, `secret` 34, the root 16). Brief 02 names no old file for this crate. Added in wave 0, 87 lines
(54 source, 33 tests): a job's power, place and "paid" in `schedule.rs` (card T17: "a job declares no power, no
place and no price"), and `Holder::id` written as one binary.

## Where a meter of the engine will hang (none is built)

None in this crate: it holds forms and their plain readers. Declarations are read once, at install and at open.

## Marks

`CHOICE[T17]` (`schedule.rs`). No `TRIAL[seam-…]` mark is left here.

## Points (id | kind | weight | one line)

D02-1 | CONTRACT-GAP | medium | A job's `power` is a name and nothing here says which table declares a power that is no verb's name (card T15). `Declaration::names_used` lists it; brief 19 decides whether a job's own name is a power.
D02-2 | TYPE-GAP | medium | `JobPlace::Subject` says that an arming names its subject; the arming's own form (`core-schedule`) still carries the trial's place. Brief 15 hands the subject as a `Location`.
D02-3 | CONTRACT-GAP | medium | "Paid" is one flag. The amount and the line of a paid run are those of the verb the job runs; a job that pays with no verb of its own has no way to quote. Left as the card says.
D02-4 | TABLE-GAP | light | T30, position only: a key's power and its class are names of T15's tables and belong on `KeyDecl` as two optional items; "absent" is an `Option` at the read, not a seventh `Value`; a rule across keys is a declared item of its own (the keys and one closed rule), never code. None is built here.
D02-5 | TYPE-GAP | light | `PlaceKind::Vault` (Setting's kinds of place) now names `Location::Vault` in its doc and is not yet the same value.
