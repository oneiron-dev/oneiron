# core-decls: notes of builder b02 (wave 0)

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `with_line_maxima`. A line below that names one tells how it was; the code stands in the history at 461504815.

The fan-out, the input forms of the core's own verbs (the packs' needs ADEF-NEW-2 and TRAIN-N1). Three numbers now (`RUNS=3 JOBS=5 tools/crate_seconds.sh`, on the builders' host, other builders on the machine, Wed 2 Dec 2026): `cargo check -p core-decls` after a warm one-line edit **0.62 s** | `cargo test -p core-decls` **1.18 s** | lines of Rust **1,567**.
- fo-cc1-a | CONTRACT-GAP | heavy | The forms are named; a nested invite and give in a rooted vault wait on `TRIAL[gate-g6-15]` (they end in `gate.no_key_here`). A body could not build the input of a core verb it calls nested: the forms stood in the notions' crates and in the Gate's bodies. Named here, once: `people::{PersonId, InvitationId, PersonKind, InviteArgs, Invited, InvitationArgs}`, `grant::{GrantId, Reach, GrantKind, Give}`, `setting::{SettingPlace, SlotStanding, Source, SlotValue, ValueInForce}`. People, Grant and Setting name theirs again at the old paths; the Gate's bodies still define `InviteArgs`, `Invited`, `InvitationArgs`, `SlotValue` and `ValueInForce` a second time, with the same bytes, until the Gate's holder takes the patch handed in with this piece.
- fo-cc1-b | TYPE-GAP | light | The pure readers moved with their types as inherent methods (`GrantKind::ends`, `may_pass_on`; `Give::new`, `with_line_maxima`, `widening`; `SettingPlace::kind`, `location`, `row`; `SlotStanding::worse`). A new inherent method on one of these types goes here when it only reads the value, and into a trait of the notion's crate when it judges (`core_grant::ReachRule`).
- fo-cc1-c | SILENT | medium | These forms are positional bytes: a field added or moved changes what the Gate reads. The test `the_arguments_of_the_cores_verbs_written_before_the_forms_moved_read_as_the_forms_a_pack_names` in `core-pack-api` holds the bytes each form had before the move.
- fo-cc1-d | CROSS-NOTION | light | `grant::Reach` (where a Grant reaches) and the contract's own `Reach` (how far a port operation reaches) are two types of one name in what a pack sees.


The fan-out, the limit of a value's depth (the finding H3 of the read of the whole core before the fan-out). Three numbers now (`JOBS=5 tools/crate_seconds.sh core-decls`, on the builders' host, other builders on the machine): `cargo check -p core-decls` after a warm one-line edit **0.56 s** | `cargo test -p core-decls` **1.51 s** | lines of Rust **1,278**.
- fo-s1-a | FAULT | heavy | Mended. A read of `setting::Value` used stack for every level of its bytes, which come from a signed act or a row another machine wrote. The two variants that nest (`List`, `Map`) read what they hold through `read_one_level_down`, which counts the levels being read on the thread and refuses a list or a map at level `VALUE_DEPTH_LIMIT` (64) before it reads what that one holds. `Value` keeps its derive and the bytes of every format stay as they were. One public item is added, that number; no signature changed.
- fo-s1-b | TYPE-GAP | light | The count is a `thread_local` cell, raised when the read of a list or a map starts and lowered when it ends, also when the read fails or unwinds. It is the one piece of state in this crate: the derive gives a read no place to carry a depth. A variant of `Value` added later that nests takes the same attribute.

Need G2, a heard change reaches a body, with the mends of need G1 (the second core wave, Tue 1 Dec 2026). Three numbers now (`RUNS=3 JOBS=5 tools/crate_seconds.sh core-decls`, on the builders' host, other builders on the machine): `cargo check -p core-decls` after a warm one-line edit **0.21 s** | `cargo test -p core-decls` **0.38 s** | **1,170** lines of Rust. Added: `schedule::When::Heard { at_most }`, `HEARD_STRETCH`, `JobDecl::hearing`, `.in_stretches_of`, `.hears`; `checkin::classes::STANDING_GRANT_WORK`, the 14th class, for an entry only the core calls (`CHOICE[G2-class]`).
- cw2-g2-d | TYPE-GAP | light | `When` gained a last case; a declaration written before it keeps its bytes. A `match` on `When` outside the core needs no arm today (Schedule's is the one that matches every case).

Three numbers (the builders' host, 8 jobs, load average 3 to 5, median of 3, measured by hand with `measure_crate_seconds.py` of
my job folder because `tools/crate_seconds.sh` is not there yet):

- `cargo check -p core-decls` after a warm one-line edit: **0.17 s**
- `cargo test -p core-decls` after a one-line edit, build and run: **0.32 s** (2 tests)
- lines of Rust: **743** (source 710; tests 33). Budget 40,000 lines and 10 s: far under both.

The whole workspace checks again in 2.38 s after a one-line edit here.

## The second core wave: Setting's declaration (the encryption switch's seams 1 and 2; need G80)

Three numbers after it, from `tools/crate_seconds.sh core-decls` on the builders' host, 5 jobs: check after a warm one-line
edit 0.22 s to 0.40 s over two runs; `cargo test -p core-decls` 0.39 s to 0.59 s (11 tests); lines of Rust 1,137 (tests 160).
The workspace checks again in 3.5 s to 6.0 s after a one-line edit here (the host was shared).

CW2D-1 | CONTRACT-GAP | heavy | `setting.rs`: `CompareRule::OrderedNeverMerged` (added last; no meet, takes any type); `KeyDecl::supplied_rule: Option<Name>` with the builder of the same name; `SuppliedRule { no_wider, check }`, two function pointers the key's owning notion supplies, and `ChangeSigner { Owner, UnderGrant }`. A function pointer holds no state, so the check depends on its three inputs alone. The rules of the two (who hands the functions in, when the check runs) are `core-setting`'s.
CW2D-2 | CONTRACT-GAP | heavy | `setting.rs`: `PlaceKind::Row` and `PlaceKind::PersonAtRow` (added last) and `KeyDecl::row_kinds: Vec<Name>` with the builder `rows_of` (need G80). `Item` stays what it was: one value per item of a family, named by a bare id.
CW2D-3 | SILENT | light | Both new fields of `KeyDecl` carry `#[serde(default, skip_serializing_if = ...)]`: a declaration that names no supplied rule and no kind of row keeps its bytes and its pin (tests `a_supplied_rules_name_travels_in_the_stored_form_and_older_keys_keep_their_bytes`, `a_keys_kinds_of_row_travel_in_the_stored_form_and_older_keys_keep_their_bytes`).
CW2D-4 | TYPE-GAP | light | `SuppliedRule` is the one type of this crate that is not data: it has no stored form and derives no `Serialize`. It lives here because the declaration names it and the owning notion (above Setting) and Setting (below it) both need the one type.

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

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A support Grant ends at the moment it names, like the other kinds that name an end. Guard: `grant::owner_access_tests::a_support_grant_ends_at_the_moment_it_names`. Break: in `src/grant.rs`, `ends`, `GrantKind::Delegate { ends } | GrantKind::Support { ends } | GrantKind::ComputePermit { ends } => { Some(*ends) }` becomes `GrantKind::Delegate { ends } | GrantKind::ComputePermit { ends } => { Some(*ends) } GrantKind::Support { .. } => None,`.
