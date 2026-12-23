# core-pack: notes of the builder (notion 18, Pack, the contract)

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `stranded_by`, `read_set`. A line below that names one tells how it was; the code stands in the history at 461504815.

Need G2, a heard change reaches a body, with the mends of need G1 (the second core wave, Tue 1 Dec 2026). Three numbers now (`RUNS=3 JOBS=5 tools/crate_seconds.sh core-pack`, on the builders' host, other builders on the machine): `cargo check -p core-pack` after a warm one-line edit **0.22 s** | `cargo test -p core-pack` **1.43 s** | **5,469** lines of Rust. Added: `Tables::hears` (the kinds each pack hears, for the Gate's tick); `validate`'s check of the job that hears and of the class of an entry only the core calls (`pack.hearing_entry`); `build::check_filled_inside` (an entry that fills an operation that leaves is refused); `put_together_with` and `open_tables_with` (the supplied rules of the core's notions reach `KeyTable::build_with`); a key at a row names a kind its own pack declares.
- cw2-g2-c | CONTRACT-GAP | light | A verb of `checkin.class.standing_grant_work` must be `Callers::CoreOnly`, and a writing entry that hears must name that class. An entry that hears an OUTCOME may still name another class, so no pack had to change; the Gate's own test pack declares its outcome entry with the class.

Need G1 (the second core wave, Tue 1 Dec 2026). Three numbers now (`RUNS=3 JOBS=5 tools/crate_seconds.sh core-pack`, on the builders' host, other builders on the machine): `cargo check -p core-pack` after a warm one-line edit 0.21 s; `cargo test -p core-pack` 1.46 s; lines of Rust 5,286. Added: the install's checks of a verb that fills a port operation (`validate.rs` `check_outside`, word `pack.filler_entry`), and the build's check of the filled operation against the port (`build.rs`); one test (`filler_tests.rs`).

Numbers of the seventh run of the core wave (1 Dec 2026, a shared build machine): `cargo check -p core-pack` after a warm
one-line edit: 0.30 s; `cargo test -p core-pack`: 2.55 s, build and run (`tools/crate_seconds.sh`, 4 jobs); lines of Rust: 5,124 (2,910 code,
2,214 tests; 5,068 before the run: 2,898 code, 2,170 tests).

## Built

- **The declaration** (`src/declaration.rs`): ONE serde type, `Declaration`, holding everything a pack may declare and
  nothing else. It has its name and version, the form of its body, and these items. Item 1: kinds, as `core_store::KindDecl`.
  Item 2: verbs, as `VerbDecl`: name; input and output form names; `Access::Read` or `Access::Write { class, undo }` (a read
  has no class and no undo by type); the effects it reaches, by name; the losses, as Setting's `Loss`; `PlaceFrom`; `ShownTo`
  (the caller, or people and/or contacts named in the input); `MoneyOut { quote, payer }`; `idempotent_outside`;
  `answer_not_kept`; `power`. Effects (`EffectDecl { name, guarded }`). Item 3: keys, as `core_setting::KeyDecl`, and the
  values it brings for keys that already exist (`KeyValue`). Item 4: jobs, as `core_schedule::JobDecl`. Item 5: hooks, as
  `HookDecl`: before or after a set of verbs (an exact name or a prefix, plus the pack's own keys for the core's set verb), or
  at one of ARCH-0080's six host moments; actor classes; a priority; the outcome kinds. There is no kind that grants. Also the
  kinds it hears. Item 6: ports offered and ports filled. Item 7: `Words` (purposes, receipt words, error words, role
  presets). Item 8: `GrantAsked`, the powers it asks for itself, and `TrustAsked`, the setting classes of its pack-trust
  Grant. Item 9: files (`FileDecl`: path, hash, length; the core does not read them). D10: Secret's own `RequestTable`.
- **Canonical encoding and hash**: `canonical()` sorts every list by name, and the sets inside the lower notions' types too.
  `encode()` is one format byte followed by postcard. `content_hash()` is `core_fingerprint::file_hash` of those bytes.
  `pin()` gives name, version and hash. `decode()` accepts only bytes that are exactly the canonical form of what they
  decode to, so a declaration has one form and one hash.
- **`validate`** (`src/validate.rs`):
  - Every name it declares sits under the pack's own name. For the core's own declaration (`core`) that means under the
    19 notions' names.
  - Nothing is declared twice in one sort: kinds, verbs, effects, keys, values, jobs, hooks, ports, purposes, words, presets,
    file paths, request shapes, and the effects, losses and outcomes listed inside one verb or hook.
  - Every key passes `KeyDecl::check`. That is Setting's check: a default that refuses work names its carrier, and the key
    holds together. Every job passes `JobDecl::check`.
  - A verb that can make money leave says how the amount is quoted and which line pays. A verb that says neither is refused.
    A verb that quotes an amount but does not list the loss is also refused.
  - A write that names no effect is refused, because it would meet no guarded act. That is "declares itself out of no
    guarded effect".
  - Hook outcomes must fit their phase. A pre-hook on compaction may not skip.
  - A pack with no body declares no verbs, jobs or hooks.
  - A file path must be plain and relative.
  - A verb that names no way to be undone is NOT refused. It holds on silence, carried as data:
    `VerbEntry::holds_on_silence`.
- **Putting a build together** (`src/build.rs`):
  - `put_together(core, compiled)` takes the core's own declaration first, then the compiled packs sorted by name, whatever
    order they are handed in. Each declaration is validated and then taken whole or not at all.
  - It refuses a name declared twice, naming both owners. It refuses a pack named like the core or a notion, and a pack
    whose name is, or sits under, another pack's.
  - It refuses a reference nobody declares: an effect, an undo verb, an `erased_with` kind, a job's keys, a hook's exact verb
    or key, a heard kind, a filled port, or a value's key.
  - It gives ONE value, `Tables`, with closed `Register`s:
    - `kinds`, for Store and Memory;
    - `keys`, a `KeyTable`, for Setting;
    - `jobs`, for Schedule;
    - `verbs` (as `VerbEntry`), `effects`, `ports`, and `hooks` in running order (priority, then the pack's hash), for the
      Gate;
    - `words` and `purposes`;
    - `requests`, each pack's D10 table, for Secret;
    - `pins`.
  - `open_tables(core, compiled, installed)` is the open: an installed declaration that does not fit is left out with its
    refusal, and the vault opens (PK-5).
  - `check_install(tables, decl)` checks an install while the vault runs. The pack's names must not clash, its references
    must resolve, and it brings values and no new key (Setting's `check_pack_install`). The names of an older version of the
    same pack are taken out first, so an upgrade is not a clash.
- **The catalogue** (`src/catalogue.rs`):
  - Rows of the kind `pack.catalogue` in the table `pack.catalogue`. They travel; a restore keeps the live catalogue.
  - Each `CatalogueRow` holds: the `PinChoice` (the pin, and every pin chosen before it); another machine's choice that
    stands apart; the canonical bytes of every declaration it has pinned, by hash; the state; the verdict; and the upgrade
    candidate.
  - `PACK_LIFE` is step 3's table 1.16, row by row, followed by the added rows (pack-7, pack-8).
  - The moves answer with a `Batch` that expects the row exactly as read, and they owe `pack.rebuild_verb_table` when what is
    in force changes: `first_commit` (the core's row), `install`, `record_verdict`, `lift_hold`, `replace`, `upgrade`,
    `accept_upgrade`, `drop_upgrade`, `switch_off`, `switch_on`, `remove` and `forget`.
  - `install`: no code lands active and code lands as a candidate. A replay of the same hash writes nothing. A second install
    of an installed pack is refused (it is an upgrade).
  - `upgrade` gives the `Widening`: what the new version wants that the old one did not. That is new powers, setting classes,
    (verb, effect) and (verb, loss) pairs, preset powers, request shapes, hook outcomes and filled ports.
  - `accept_upgrade` moves the pin only when the test passed (for code) and, when the widening is not empty, the ask is
    answered.
  - `remove` keeps the declaration. `forget` deletes the row only when no rows of the kinds of any held declaration remain.
- **Two installs before two machines meet**: `meet(ours, theirs)` is a pure function. It answers `Same`, `Ours`, `Theirs`,
  or `Apart { in_force }`, where `in_force` is the latest pin both saw, or none. `pick` is the act that saw both.
  `CatalogueRow::pin_in_force` reads it. The result is the same from either side (tested both ways).
- **Active on THIS machine** (PK-4): `here(row, bodies)` gives `Active`, `PassedOn` (installed and on, but no body here
  matches the pin in force), `NoPinInForce`, `Candidate`, `Off` or `Removed`. A pack with no body needs none.
- **PK-7**: `check_proof(row, InstallAct { pin })` checks that the act names the row's pin and that the held bytes hash to it.
- **The body** (`src/body.rs`):
  - The four forms are `BodyForm::{None, Sandboxed { code }, Organ { build }, Compiled}`, the last marked OPEN[S1-Q3].
  - `ActContext` holds the proved actor, who the act is for, the place, the Settings in force as values, the moment and the
    act's id.
  - `CompiledBody::call(name, cx, view, input, core) -> Answer { output, batch }` and `CompiledBody::hook(...)`.
  - `CoreCalls` is the narrow trait the Gate implements: `call_verb` and `call_port`, nothing else.
  - `HookOutcome` and `HookEnd` (`Returned`, `Failed`, `CouldNotStart`); `check_outcomes` refuses an outcome a hook did not
    declare.
  - `ActInput` is the frame around an input, and `read_input` reads the place, the audience, the amount and the line from it.
- **The core's own part**: `kinds()`, `words()` (19 words), `INVARIANTS` (PK-1 to PK-7), and the verbs `pack.install`,
  `replace`, `upgrade`, `lift_hold`, `switch_off`, `switch_on` and `remove`. `declaration_part()` gives Pack's part of the
  core's own declaration.
- **Tests**: 31, all passing. The invariant tests are `pk_1_*` (two), `pk_2_*`, `pk_3_*`, `pk_4_*`, `pk_5_*` (two),
  `pk_6_*` and `pk_7_*`. There is also the table's `faults` check, and tests for each refusal of validate, the build's order
  independence, references, installs while the vault runs, the widening, C76, the frame, hook outcomes, and a compiled body
  that answers without writing.

## Not built as designed

- **TRIAL[pack-1]** A verb's class for check-in. DESIGN.md 4.2 item 2 lists it. Check-in is not in Pack's manifest, and its
  crate is a placeholder. Built: a `Name` (`checkin.reversible_work`, ...) inside `Access::Write`, which the Gate looks up in
  Check-in's table. Pack cannot check that the class exists.
- **TRIAL[pack-2]** Effects as a declared item. DESIGN.md 4.2 lists no effects, but 3.7 says the guarded rows of a pack's verbs
  (signing, the protected ref) "arrive with that pack", bound to the effect. Built: `EffectDecl { name, guarded }`, plus a
  register of effects.
- **TRIAL[pack-3]** Hook actor classes. Scope's `ActorKind` has no System and is no serde type. Pack keeps its own closed
  `ActorClass { Human, Agent, System }` (ARCH-0080, ARCH-0067). That is two names for nearly one concept; one should go.
- **TRIAL[pack-4]** Purposes. `core_fingerprint::Purpose` holds a `&'static str` and has no serde form, so a stored
  declaration names purposes as `Name`s. The build checks them through a `Register`, not through
  `core_fingerprint::check_purposes_distinct`, which takes `&'static` purposes.
- **TRIAL[pack-5]** The pack-trust Grant (ARCH-0093 1.7) names setting classes, but `KeyDecl` has no class. The classes are held
  as names, and nothing can tell which keys a class covers.
- **TRIAL[pack-6]** A kind's table must sit under the pack's name, except one of Memory's shape tables (`memory.record`,
  `memory.claim`, `memory.entity`). Memory's builder put every record, claim and entity there (memory-2).
- **TRIAL[pack-7]** Table 1.16 says "the new version as a candidate beside the active pin; the pin moves only when the new one
  is accepted", but it has no rows for that candidate. Added `Active --UpgradeTested/AcceptUpgrade/DropUpgrade--> Active`.
- **TRIAL[pack-8]** Table 1.16 has no move out of "removed". Without one, a removed name could never be installed again and its
  declaration could never go. Added `Removed --Install--> Active|Candidate` and `Removed --Forget--> Absent`, the second only
  when no rows of its kinds remain. A related finding: PK-1 applies across versions too. A v2 that drops a kind of v1 still
  needs v1's declaration for v1's rows, so the row keeps every pinned declaration it held (`held`). Pruning `held` is not
  built.
- **TRIAL[pack-9]** "The proved person". People's `PersonId` is not in the manifest, so the context uses Grant's `Holder`
  (person, machine or pack, by id). That also fits a job run under the pack's own Grant. The tests build a person's
  `Holder` from its public fields, because `Holder::person` takes People's type.
- **TRIAL[pack-10]** "How the place and the people it shows something to are read from its input." This cannot be data while
  the input is opaque bytes: the declaration has no way to point into them. Built: a frame the core defines, `ActInput
  { place, audience, payer, amount, args }`. The declaration says which fields the core reads (`PlaceFrom`, `ShownTo`,
  `Quote`, `PayerLine`), and `read_input` refuses a frame that lacks a field it declares or carries one it does not. The
  pack's `args` are never read. The cost: every caller of a pack's verb must build this frame. A "send to a room" verb, whose
  audience is a roster and not a list in the input, has no form here yet.
- **TRIAL[pack-11]** ARCH-0080's hook selector also has `scope`, `budget_ms` and `blocking`. None is in the declaration: a scope
  is a vault's own place id, which a declaration shared by every vault cannot hold; a budget is a number, so a Setting; and
  blocking is the owner's dial, also a Setting. ARCH-0080's after-hook outcome `Effect` is left out because DESIGN.md 4.2 item 5
  lists only four after-hook outcomes.
- **TRIAL[pack-12]** A verb's power. The design says only "the power it needs". Built: it must sit under the pack's own name,
  so that a pack cannot make its verb callable under a core power that people hold without ever seeing the pack.
- **TRIAL[pack-13]** DESIGN.md 4.3 item 8 promises "an ordered feed of committed changes to the kinds it named", but 4.2 has no
  item that names them. Added `hears: Vec<Name>`, which must resolve to declared kinds.

### The trial points of the brief

- **Items of 4.2 and 4.3 that are not data here, or need a type above Pack.**
  - Check-in's class (pack-1).
  - The audience and the place in an opaque input (pack-10).
  - The hook's scope, budget and blocking (pack-11).
  - Purposes (pack-4) and the pack-trust classes (pack-5).
  - Run's record (R7: the act, the Grant, the parent, the renewals, what was served, the hold). This is Run's type, and the
    body is not handed it. A job's body gets only `ActContext` with the act's id.
  - The Gate's receipt (4.3 item 12: "the receipt names both machines"; the words a receipt ends in) is the Gate's type. Pack
    only declares the words.
  - The reach (place) of the Grant a pack asks for cannot be declared, because a declaration names no vault's places. Whoever
    gives it chooses the reach.
  - 4.3 items 3 to 7, 9, 10, 12, 14 and 16 are promises the core keeps. They need nothing in the declaration beyond what is
    here: kinds, keys, jobs, ports, D10 requests, and the verb name as the broker's purpose.
- **Can "how the place and the audience are read from its input" be data when the input is opaque bytes?** No. It can be data
  only over a part of the input that the core defines and reads (pack-10). Anything inside the pack's own bytes would need a
  schema language for input forms, which the design does not have.
- **Can a declaration that holds `KindDecl`, `KeyDecl` and `JobDecl` keep its content hash stable when those types gain a
  field?** No. Postcard is positional, so a field added with a default (as `kinds.rs` allows) changes the bytes of every
  declaration. Every pack then gets a new hash, so its verdict resets (PK-2) and code packs go back to being candidates. The
  old stored bytes also no longer decode under the new type. The test
  `a_field_added_to_a_held_type_changes_the_hash_and_old_bytes_do_not_read_back` shows both with two mirror types. Two
  mitigations were not built:
  - a self-describing canonical form that leaves out a field equal to its default, such as the engine's canonical MessagePack
    writer of Sol's lift map, part 1;
  - hashing the pack's authored manifest bytes instead of the core's re-encoding.

  The catalogue row keeps the bytes it was given, so a stored pin never changes. A newer build that cannot decode them can
  read neither the pack's kinds nor its verbs.
- **What of 4.4 the types hold, and what only a review or a sandbox can.**
  - Held by the types:
    - no field takes a verb out of a guarded effect or out of a receipt, and a write must name its effects;
    - no hook outcome grants;
    - a body cannot stamp (a `Draft` has no stamp) and holds no write handle;
    - it reaches others only through `CoreCalls`;
    - it cannot add a field to a core type;
    - a row it wants carries a `Place`;
    - names sit under its own name, keys arrive only with a build, and a default that refuses work has a carrier.
  - Held only if the Gate checks each batch (For the lead): its rows are of its own kinds, it deletes no row of another
    notion, and it writes no `memory.*` row except through Memory's moves (so a derived row cannot lose its sources).
  - Held only by review, the dependency check, or a sandbox:
    - keeping a private list of who may, of choices, of due times, of asks, of receipts or of money (a pack's own Table kind
      can hold anything);
    - reading secret bytes or opening a paid connection outside the broker (compiled code can open a socket);
    - changing what a stored name means;
    - stopping the vault from opening by a panic in compiled code;
    - calling `Store::open` itself.

    For a compiled body these are kept against mistakes, not against intent (DESIGN.md 4.4, last paragraph).
- **Also found.** Since every name sits under its pack's own name and no pack may sit under another, two packs can never
  declare the same name. The Register's "declared twice, naming both packs" is reachable only as a clash of pack names (tested:
  `notes` twice; `a` and `a.b`). The per-sort registers remain as the second line.

## Open questions and choices marked

- `OPEN[S1-Q3]`: on `BodyForm::Compiled` and on `CompiledBody`. Answer A is built. Under B, the variant and the trait go, and
  the declaration does not change.
- `CHOICE[C16]` (effects of a verb), `CHOICE[C21]` (carrier of a refusing default), `CHOICE[C61]` (the declaration outlives the
  pack), `CHOICE[C62]` (a body answers with a batch), `CHOICE[C63]` (declared verbs or ports only), `CHOICE[C64]` (the live list
  is Pack's), `CHOICE[C73]` (D10 is pack data), `CHOICE[C74]` (answer not kept; "could not start"), `CHOICE[C75]` (safe to
  repeat, declared on the port operation since card T12), `CHOICE[C76]` (`meet`), `CHOICE[C78]` (switch off).

## Invariants not tested here

- **PK-1**: tested here only in part (the declaration stays while rows remain; a reinstall keeps the old bytes). That rows
  are carried, exported and erased on a machine without the body is Store's, Replica's and the Gate's.
- **PK-3**: the move asks nothing (tested). That the Grant the pack asks for goes through the Check-in is the Gate's.
- **PK-7**: the hash part is tested. That the install act is the owner's and is signed is Vault's and the Gate's. `ACT_INSTALL`
  and `InstallAct` are the payload; no `fold_act` is built, because Vault is not in the manifest.
- C76 between two real machines (Replica merging two rows into `choice` and `apart`) is Replica's. Only the rule is here.

## Lifted

Nothing. Sol's lift map has no Pack part, and today's `src/skill_hub/pack_catalog/` is the catalogue this notion replaces.

## For the lead

- **The Gate must:**
  - build the core's own declaration from every notion's part (`kinds()`, keys, jobs, words, verbs), named `core`, with Pack's
    `declaration_part()`, and declare the core's ports (the model that says sure or unsure, the notifier, the sandbox runner,
    the paths between machines, the embedder) as `ports_offered`;
  - call `put_together` at build and `open_tables` at `open`; filter verbs by `here()` for each owner;
  - join the pack's own Grant (Grant's moves) and the first due rows of its jobs (`core_schedule::arm_jobs_in_force`) into
    the install batch, and disarm a removed or switched-off pack's jobs from the `pack.rebuild_verb_table` marker;
  - open the Check-in with the `Widening`, and call `accept_upgrade(..., ask_settled)` when it settles;
  - check that every `Want` of a pack body's batch names a table and kind the pack owns (`Tables::kinds.owner_of`), with
    Memory's tables reachable only through Memory's moves;
  - stage file bytes as blobs, because a batch cannot say it uses one (store-10).
- **Setting**: a key class would let the pack-trust Grant be checked (pack-5).
- **Fingerprint**: a `Purpose` that can be read from stored bytes, or a check over `Name`s (pack-4).
- **Scope**: `ActorKind` with System and serde, so that Pack's `ActorClass` can go (pack-3).
- **The lower declaration types** need a decision on stable encoding before any vault stores a catalogue row (the
  hash-stability point above).
- **Outside crates added**: none.

## Left to build

- Merging two catalogue rows that arrive from two machines (Replica's; `meet` and `pick` are the rule).
- Pruning `held` declarations whose kinds have no rows left.
- A `fold_act` for `pack.install` acts (needs Vault's `SignedAct`).

## Size

- Code: 2,431 lines (`lib.rs` 203, `declaration.rs` 631, `validate.rs` 270, `build.rs` 411, `catalogue.rs` 643, `body.rs` 273);
  tests: 689 lines (`tests.rs`).
- Last `nice -n 10 cargo check -p core-pack`: 0.5 s after a touch (the first check, with the lower crates, took 13 s). Last
  `nice -n 10 cargo test -p core-pack`: 1.3 s after a touch; 31 tests run in 0.01 s.

## The core wave, first run (1 Dec 2026): points

- cw1-1 | CONTRACT-GAP | heavy | Card T15 built: `put_together` and `check_install` resolve every class, effect, power, port and Setting key a declaration names (`Declaration::unresolved`); a name under the core's prefixes, the pack's own name or a pack of the build that resolves nowhere is refused with the nearest declared name; one under a pack not in the build waits (`Tables.waiting`).
- cw1-2 | TABLE-GAP | medium | RESOLVED in the second run (cw2-6). Check-in's class names are not in a seam crate below Pack (card T15 asks for it): a class resolves when it sits under `checkin.class` or under the pack's own name, and a declaration has no item for a pack's own classes (`TRIAL[seam-classes]`).
- cw1-3 | CROSS-NOTION | medium | The core's own declaration uses powers no verb is named by (`machine.hold`; `memory.derive` and four more pass only through Grant's list of core powers): shown in `Tables.core_powers_without_verb`, not refused, until each gets its verb (`TRIAL[pack-core-powers]`, `TRIAL[pack-powers]`).
- cw1-4 | CONTRADICTION | medium | RESOLVED in the mail wave: `LeavesStore` and its `settled_by` left the contract, and the validator's check of it with them. Was: `LeavesStore.settled_by` (an entry that is no verb) and `VerbDecl.on_outcome` (card T12: a verb only the core calls) both name who hears an outcome; `validate` checks both; card T12's entry is meant to replace `LeavesStore`.
- cw1-5 | TYPE-GAP | medium | `KindDecl` has no `protected` (T15) and no `can_be_erased` (T11): the Store writes kinds in its journal positionally, so a field left out of the bytes cannot be read back; the seam waits for the lead.
- cw1-6 | CROSS-NOTION | medium | `RequestFrame` stays in the Gate: it names Secret's handle and binding, which Pack does not name; `IntentOutcome` is Pack's now (`outside.rs`).
- cw1-7 | CONTRACT-GAP | light | A job's own name is not a power: a power is a verb's name (ARCH-0082, "A missing power is a missing verb"), and `JobDecl.power` resolves like every power.
- cw1-8 | CONTRACT-GAP | medium | Card T13: an install, a replace or an upgrade of code owes the test run (`WORK_TEST_RUN`, keyed by the pack's name); the Gate drains it and calls `record_verdict`.
- cw1-9 | CONTRACT-GAP | medium | Card T12: `validate` refuses an outcome entry that is not a verb of the same pack only the core calls, a settle entry that is a verb, and a call to an operation the port does not declare (also across packs at the build); `Tables::safe_to_repeat` reads GA-5 from the port operations.
- cw1-10 | CROSS-NOTION | light | `check_role_rows` checks the role rows against the verbs both ways; the Gate calls it with Grant's role table (Pack does not name Grant). Owner-only core verbs come back as a list.
- cw1-11 | SILENT | light | The joins of brief 19: the words are the contract's list and the runtime's (`words()`); an upgrade's `Widening` counts new risky asks, new port operations and changed callers; a value of the right type that does not fit its key says so.
- cw1-12 | CONTRACT-GAP | medium | The organ (old `pack_catalog/organs.rs`, `oneiron-organ-protocol/src/frame.rs`): the recipe and the frame are values (`organ.rs`); the runner is the host's port (`OrganRunner`), and no runner is `OrganStart::NotStarted`, never a success. The old upper bound on an organ's memory is not brought (a number is a Setting). Socket, descriptors and deadlines stay the host's.

- cw1-13 | FAULT | medium | Fixed: a reinstall after removal of the same pin was taken as a replay of the first install and left the pack removed; it is an install now, and it honours a passed verdict only for the hash that verdict judged (PK2, PK9).
- cw1-14 | SILENT | medium | Secret's broker classes a request by the first shape that matches, in the canonical order (no order of meaning): `validate` now refuses two shapes one request can match with two classes (`pack.request_ambiguous`).
- cw1-15 | CONTRACT-GAP | medium | PACK-FILES: `file_in_force` names a file by pack and declared path at the pin in force (the reader learns the pin), and `serve` hands only the pinned bytes; bytes not here are `pack.file_bytes_missing`, not an empty file (PK12, PK14). The reader's Grant and the fetch by hash are the Gate's.
- cw1-16 | CONTRACT-GAP | light | The pack's own list of changes (`pack_list`, from its values and risky asks) and the one comparison with the vault's list (`compare`); the vault's list is brief 22's (PK13).
- cw1-17 | TYPE-GAP | light | Catalogue rows are still written and read positionally (`Draft::of` and `Row::read`, 3 places in catalogue.rs), left as the lead's rule 3 says; a field added to `CatalogueRow` or `Verdict` (T13: who made a verdict) needs the stored form of T16 first.

## The core wave, second run (1 Dec 2026): points

- cw2-1 | CONTRACT-GAP | heavy | The PACK.md front matter (old `skill_hub/pack_catalog/manifest.rs`) is read into the `Declaration` (`manifest::parse`): the old grammar (one `key: value` per line, no nested YAML, a key once, an unknown key refused); the keys are the declaration's own fields, read off the type by serde (no hand list); a key repeated at any depth, a nested field the type lacks, a member written twice into a set, or a wrong shape refuses the whole file; nothing is cut for its length (PK10). `description`, `license`, `contact` travel beside it as prose; `format` is the form version (`check_format`).
- cw2-2 | DOCS-DIFFER | medium | The old PACK.md keys `predicates`, `wakes`, `organs`, `lenses`, `facets`, `migrations`, `setup`, `kind`, `adapter` are not keys of a declaration and are refused as unknown: predicates and their migration maps (old `migrations.rs`, `predicate_rewrites.rs`, ARCH-0059 rung 1) have no item in the declaration; a kind's change across versions is the Store's; the body form replaces `kind`/`adapter`. The import of old packs (`import/old/`) maps them.
- cw2-3 | SILENT | medium | The old reader scanned every decoded string of PACK.md for credentials (`batch::secret_scan`); no scanner is below Pack in NEW, so the scan is not brought: the door that receives a PACK.md (the install's) runs the one scanner where it lives. The old 64 KiB bound on the front matter is not brought either (PK10: a valid list is not refused for its length).
- cw2-4 | CONTRACT-GAP | heavy | Hooks at one point as values (`hooks::AtPoint::take`, old `runtime_hooks/`): a decision applies only at its declared step and with a declared outcome (PK20); a before-hook's rewrite or skip takes effect before the body; after a stop no later end changes anything; an after-point keeps the body's whole result and reports notes, annotations, redactions and failures apart, a failure content-free (PK21, PK22); proposals and enqueued calls are owed work. The Gate's `call/hooks.rs` still holds its own match: one place, when the Gate's builder calls `take` (LEAD.md HOOKS-STEP).
- cw2-5 | CONTRACT-GAP | heavy | Removal from values in (`removal::removal(found, row, place)`; since the third run `removal(found, row, live, place)`, cw3-1): the batch part and the ports halted (every port offered or filled by any held declaration, old FIX 11678); `route_open(row, pin)` judges a route on the catalogue row read in the call's own view, so the removal's one write halts the routes (PK7). Holding the Grant keys of those routes is Grant's, joined by the Gate in the same commit.
- cw2-6 | TABLE-GAP | medium | A class resolves against Check-in's one list (`core_decls::checkin::classes::ALL`); the stand-in by prefix (`TRIAL[seam-classes]`) and `TRIAL[pack-1]` are gone; a pack's own classes are refused (card T15).
- cw2-7 | FAULT | medium | Fixed: `replace` dropped the replaced declaration's bytes while rows of its kinds remained (they are how those rows are read); it keeps them then (PK1, PK12).
- cw2-8 | FAULT | medium | Fixed: `CatalogueRow::declaration(hash)` read the bytes filed under a hash without checking they hash to it; it reads through `decode_pinned` now (FP4).
- cw2-9 | CONTRACT-GAP | medium | PACK-FILES takes the catalogue row the Gate read (values, not a view) and a file read carries the row's observed version; `PackFile::read_set` is the expectation an act made from the file commits under, so it never rests on a pin no longer in force (PK15).
- cw2-10 | CONTRACT-GAP | medium | The second reader's points on this crate: `Widening.reach` (an own port operation that moves outside, reaches farther, or is newly safe to repeat; written always, the row is positional); `build_to_start` hands the pinned organ build as a value (Pack starts nothing; `start_organ` is gone); `Tables::stranded_by` names a waiter's reference a newcomer does not declare, attributed to the waiter; `RoleCheck.in_no_role_row` (was `owner_only`).
- cw2-11 | CONTRACT-GAP | light | PK8 (an agent-authored pack changes only through its author's admitted write) has no item in Pack: a declaration has no author; the write is admitted by Grant at the Gate's door under the install verb's power. Fell away from Pack; it is Grant's and the Gate's.
- cw2-13 | DOCS-DIFFER | light | The old registry (`crates/oneiron/src/registry/`, the per-vault byte map of runtime kinds, 1,325 lines) is a mechanism the design drops: a kind is its name, there is no local byte handle to intern, remap or collect. Its rules stand where Pack keeps them: a foreign snapshot installs nothing and grants nothing (`check_proof`, PK9); removal keeps the rows and the declarations they are read by (`removal`, `replace`, PK1, PK12); a declaration is forgotten only when no row of its kinds remains (`forget`, `pack.rows_remain`); two machines' pins meet by `meet` and `pick` (adoption).
- cw2-12 | SILENT | light | FP6: a pin is the plain hash of the exact canonical bytes, whose first byte is the form version, so the version is in the key; the brief asks to reuse the plain file hash, so there is no purpose tag.

## The core wave, third run (1 Dec 2026): points

- cw3-1 | FAULT | heavy | Fixed: removing a Candidate or a RefusedCandidate deleted the whole catalogue row, also the bytes a reinstall carries from the pins before it and the bytes `replace` keeps for kinds with rows. `removal(found, row, live, place)` now takes `live`, the held declarations with rows of their kinds, read at the door by `live_held(view, row)`: a candidate whose row holds a live declaration leaves a `Removed` row (two new rows of the life table: Candidate and RefusedCandidate, by Remove, to Removed); only a row with nothing live is deleted. `forget` deletes it once no row remains (PK1, PK12).
- cw3-2 | FAULT | medium | Fixed: an upgrade that went (dropped, superseded by another upgrade, or the pack removed) deleted the bytes under its hash even when a pin the row chose earlier had that same hash (a pack installed again at an older version, then upgraded to a version it had before): rows written under that pin lost their reader. `release_upgrade_bytes` keeps them when the row's choice (or the choice apart) saw that hash (PK1). The property `pk1_pk12_the_bytes_of_a_live_kind_are_never_lost_...` draws install, replace, upgrade, verdicts, acceptance, drop, removal, reinstall, forgetting and rows landing or going in any order; both faults fail it (the second through its own case) when their fix is taken out.
- cw3-3 | FAULT | medium | Fixed: the PACK.md reader dropped a nested field the type lacks when it was given `false`, `null`, `[]` or `{}` (the values the written form leaves out). Such a field is now probed on the declaration's own type: a fraction and a text put in its place, a field the type has refuses one of them (PK10).
- cw3-4 | FAULT | medium | Fixed: `file_in_force(pack, read, path)` served a file from a catalogue row of another pack than `pack`; it refuses with `pack.not_installed` (PK15).
- cw3-5 | CONTRACT-GAP | medium | `Tables::stranded_by` strands a waiting verb when the newcomer offers the port it waits for without the operation the verb calls on it (the waiting fact of the API names only the port; the verb's own call names the operation, read from the verb table). It uses `Declaration::declares` for effects, powers and ports, and keeps only the class, key and core-power checks (`holds_name`).
- cw3-6 | SILENT | light | `replace` judges on the same observed facts (`live_held`) as the removal; it reads them in the view it is handed, at its own door.

## The join of card T13's give (1 Dec 2026): points

- t13g-1 | CONTRACT-GAP | heavy | Card T13, "The Grant and the jobs": the catalogue row carries, for each hash an install, a replace or an upgrade brought, who installed it and the powers asked (`CatalogueRow.gives`, written by `carry_give`). It gives nothing by standing there; the Gate's body gives by the installer in the commit that makes the hash active. The carried give of a hash leaves with it: a new row starts with none, a failed verdict clears it, a removal clears it, an accepted upgrade drops the old pin's.
- t13g-2 | CROSS-NOTION | heavy | In a rooted vault the installer signs the give in the install's own commit, so a candidate holds a Grant there. Pack records which Grant came with which hash (`CatalogueRow.came_with`, written by `grant_came_with`) and answers the one question of the judgement, `grant_counts`: such a Grant counts only while its hash is in force and the pack is active; a Grant the row does not record counts. The record outlives its hash on the row, so another hash under the same name never inherits; an accepted upgrade moves it to the new pin (PK-6). Neither function has a caller yet: the Grant's id is known only where the give is signed.
- t13g-3 | TYPE-GAP | medium | The two added fields are written always and read with `#[serde(default)]`: the row is positional and also sits inside a verb's positional answer, where a skipped field breaks the read (as `Widening.reach`). Rows written before them read through `read_body`, the one place that reads a catalogue row's stored bytes (3 positional reads before, 1 now; 2 positional writes, `write` and `with_row_written`). `TRIAL[seam-T16]` on `read_body` says what goes with the named form.
- t13g-4 | SILENT | light | A replay of an install or a replace writes no row, so it does not change who the installer of a hash is.
- t13g-5 | SILENT | light | Meter places, none new: `read_catalogue` (a scan of every row at each call) and `live_held` (a scan per held declaration) are where a counter hangs; `carry_give` reads and writes the row once more in the install's batch.

## The core wave, fourth run (1 Dec 2026): points

- cw4-1 | FAULT | heavy | Fixed: an upgrade that went (dropped, superseded, or the pack removed) dropped the bytes of a held declaration whose kinds still had rows when its hash was in no pin's `saw`: a coded v2 installed as a candidate, a row of its kind imported, the candidate replaced by v1, v1 brought into force, v2 staged as its upgrade and then going. `release_upgrade_bytes` keeps the bytes while the hash is live, whatever the ancestry, on all three paths. The whole-life property draws imported rows (`ImportRow`), and `pk1_an_upgrade_going_keeps_the_bytes_of_an_imported_candidates_rows_on_every_path` runs the sequence on each path (it fails with the fix taken out) (PK1, PK12).
- cw4-2 | CONTRACT-GAP | heavy | Liveness of a kind is a fact the Gate's door computes on the whole moment, before any narrowing to a body's sight (`live_held_for(view, pack)`), and hands in: `remove_given`, `replace_given`, `upgrade_given`, `drop_upgrade_given` take it; `remove`, `replace`, `upgrade`, `drop_upgrade` stay beside and read it in the view they are handed. A body whose view hides the rows of a kind otherwise drops the only bytes they are read by.
- cw4-3 | CROSS-NOTION | medium | Card T13: `signed_give_came_with(batch, pack, grant)` records, after the door signs, the Grant a signed give made against the hash the batch's catalogue row has chosen, in the same batch; the row of a replace carries the replacement's give for its hash (`carry_give`) as an install's does, so the same call serves a replace that signs.
- cw4-4 | SILENT | light | A waiting call on a newcomer's port is judged by `check_operation`, the one rule of card T12: a port with no operation list is called whole and answers it.
- cw4-5 | SILENT | light | `read_body` reads every byte: a row of before consumes the two zero bytes, a row of now leaves exactly those two; a partial tail or appended bytes is unreadable (one positional read, `postcard::take_from_bytes`, in place of `from_bytes`; still the one place).

## The core wave, fifth run (1 Dec 2026): points

- cw5-1 | FAULT | medium | Fixed: `signed_give_came_with` on an upgrade's batch recorded the signed give's Grant against the pin in force, so `grant_counts` said yes at once (card T13). It now records it against the hash the give was carried for: the upgrade beside the pin when the row carries a give for it, else the chosen hash; `accept_upgrade` then brings it into force. Test `t13_the_signed_give_is_recorded_against_the_chosen_hash_in_the_same_batch` runs an install's, a replace's and an upgrade's batch (it fails with the old choice).
- cw5-2 | CONTRACT-GAP | medium | `kept_kinds(row, live)`: the kinds a pack's rows are read by, one declaration per kind name, by rule (the pin in force, the pins the row chose, the pin apart, then other live hashes in hash order), never by hash order alone. A removed pack's pending upgrade that declares a kind otherwise stays held for the rows of that kind (liveness is by kind name) but does not read them. The Gate's `kinds_a_removed_pack_leaves` is to take it (a line for the Gate's builder).
- cw6-1 | CONTRACT-GAP | medium | A kind's rows are read by the declaration they were written under: the catalogue row records the hashes that were in force (`in_force`, last at the end, written by `write` whenever the row is active), and `kept_kinds` takes each kind from the last of them that declares it. A candidate never in force, and an upgrade never accepted, never read another declaration's rows. The pin apart (C76) is not among them: no move of Pack sets it yet; when two machines' rows meet, their `in_force` lists are to be joined.
- cw5-3 | SILENT | light | The growth of `held`: liveness is by kind name, so a row of a kind the pin in force also names keeps an upgrade that goes. `held` gains at most one declaration per upgrade that goes while rows of a kind it names remain, and they go with the row at `forget`. Kept on purpose: a row does not record the hash it was written under, and the whole-life property holds the bytes of every pin a live row was written under.
- cw5-4 | SILENT | light | `replace`, `upgrade` and an upgrade's drop ask the liveness (a scan per kind of each held declaration) only after the cheap refusals, and only when a declaration goes: a replay and an upgrade with nothing to supersede answer without it.
- cw5-5 | SILENT | light | `row_written(batch, pack)`: the one reading of the catalogue row a batch writes, for the Gate's bodies (`row_after` in core-gate-bodies) and the tests; `signed_give_came_with` decodes the row once.

## The core wave, seventh run (1 Dec 2026): points

- cw7-1 | FAULT | high | Fixed: a pin once in force, installed again as a candidate and replaced while no row of its kinds remained, lost its bytes but stayed in `in_force`, and `kept_kinds` refused the row (`DECLARATION_UNREADABLE`). `CatalogueRow::drop_declaration` is now the one place a held hash's bytes go (a replace, an upgrade's going), and it takes the hash out of `in_force` with them; `kept_kinds` also skips a hash the row no longer holds. Test `pk1_a_hash_whose_bytes_a_replace_drops_leaves_the_record_in_force_with_them` (that exact order); the whole-life property ran 3,000 cases once without a fault (64 stay in the suite).
- cw7-2 | CONTRACT-GAP | medium | Rows imported into a candidate that never came into force were read by nothing once it was removed. `kept_kinds` now takes, after the pins in force, a live declaration never in force for each kind name no pin in force declares (the row's own pin first, then its upgrade, then the rest in hash order): such rows can only have come under it. A declaration never in force still never reads a kind a pin in force names. Pack does not see a row's write, so "the hash a kind's rows were last written under" is this rule over `in_force` and liveness, not a record per row. Test `pk1_rows_imported_into_a_candidate_are_read_by_the_candidate_after_its_removal`; the whole-life property now allows exactly that leg.
- cw7-3 | FAULT | medium | Fixed: `read_body` padded three zero bytes to read rows of earlier forms, so an active row cut by 1 or 3 bytes read as another row. It now reads strictly: every field is present and each collection carries its own length, so the body ends where its last field does; any cut runs out and any appended byte is left over, both refused. No vault holds a catalogue row of an earlier form, so none is read (the old-form line of `t13_the_give_an_install_carries_stands_for_its_hash_and_leaves_with_it` is gone; cw4-5 and t13g-3 above are history). Test `a_catalogue_row_reads_whole_or_not_at_all` is back on an active row: cuts of 1, 2 and 3, and every cut.

## Old-fix properties

- PK11: held by `pk_2_a_verdict_belongs_to_one_content_hash` (a verdict pins the hash it judged) and `pk6_an_upgrade_that_moves_an_operation_of_its_own_port_outside_the_vault_widens` (no change only when no part remains); their doc comments name it.
- PK16: falls away from Pack: a hook runs inside the act at the Gate (core-gate, `call/hooks.rs`), on the act's own route and record; Pack holds no runner, no route capture and no receipt.
- PK18: its second half (a body with the same fingerprint keeps its approval) is held by `pk2_pk9_a_reinstall_honours_a_passed_verdict_only_for_the_hash_it_judged`; its first half falls away: there is no journal of hook intents to rerun, a hook is a step of the act that runs it (Pack's `hooks::AtPoint`, run by the Gate).
- PK19: falls away: the mechanism (a recovery that schedules batches of pending hook intents) no longer exists; a hook's work that outlives the act is owed work (`Batch::owe`), drained by the core's work queue, not by Pack.
- PK23: falls away from Pack: hook usage is a meter, and a meter is switched on, never built into a crate (the core wave's beacon 4); the place where it hangs is `AtPoint::take` (the list below).
- PK24: falls away from Pack: delivering the facts of the kinds a pack hears (its feed, its order and its replay) is the Gate's and the Store's (core-gate `tables.rs` gathers `hears`); Pack holds the declaration of what a pack hears and the build's check of those names.
- FP6 (a note before this run, cw2-12): now held by `fp6_a_pin_is_the_plain_hash_of_the_canonical_bytes_and_the_form_is_their_first_byte`.
- PK8 stays a note (cw2-11): a declaration has no author; the admitted write is Grant's and the Gate's.

## Where a stopwatch or a counter of the engine will hang (Pack)

- `put_together`, `open_tables`: seconds per build put together; names resolved, names waiting, core powers without a verb.
- `check_install`: seconds per install check; refusals by word.
- `organ::frames`, `organ::read_message`: bytes and frames per message.
- `build_to_start`: pinned builds handed to the host, refusals by word (the host counts its starts and non-starts).
- `file_in_force`, `serve`: files served, bytes served, absences and refusals by word.
- `manifest::parse`: PACK.md files read, bytes, refusals by word.
- `AtPoint::take`: hook ends taken per point, stops by kind, notices by kind.
- `removal`, `route_open`: ports halted per removal, removed rows kept for live declarations; routes refused by word.
- `live_held`, `live_held_for`: rows scanned per removal, replace or upgrade's going (the scan is per kind of each held declaration; the Gate's door makes it once per act).
- `kept_kinds`: declarations decoded per removed row's rebuild; `held` size and `in_force` length per row (the growth of cw5-3).
- fo-gate3-pack-1 | FAULT | medium | The second reading of the hooks' run, mended: `AtPoint::failed` stopped every act at a before-point while the Gate's own loop failed open unless the hook is blocking. One rule now, `hooks::blocks` (a hook that declares `Skip` or `Ask`): a blocking hook's failure stops at a before-point, any other is a notice. And `check_install` refuses a blocking hook on a verb whose power its pack does not ask for (`pack.blocking_hook_asks_no_power`): for an exact name the power of the verb in force, else the name; for a prefix every verb in force under it. A verb that arrives later under a prefix is not seen.

## The fan-out, the Gate's chain, fifth run (builder c-gate-5, Wed 2 Dec 2026)
- fo-gate5-pack-1 | CHOICE | medium | Two references WAIT for a pack that is not in the build, as the names of card T15 do (the packs' needs EGRESS-CR-2 and TRAIN-N2): the verb a hook names exactly, and a kind a pack names in `hears` (`TablesBuilder::check_references`). The hook stays in the table of hooks and matches by the verb's name once a pack declares it; the hearing tells nothing until a pack declares the kind. A name nobody declares under a pack of the build, the pack's own name or a notion of the core still refuses the build. The two waits are in the build's answer (`Tables::waiting`) and in the answer of `check_install`, each with the hook or the pack that uses it: the contract's `NameTable` took the cases `Verb` and `Kind` for them (the lead's answer). `Declaration::names_used` does not list them, so a pack's own check of its names is as it was. NOT BUILT: the core's verb `pack.install` drops the answer of `check_install`, as it did for the waits of card T15, so the Owner reads the waits in the tables after the tick's rebuild and not in the install's own output. The baseline test `a_reference_nobody_declares_is_refused` keeps its name with the new condition.
- fo-gate5-pack-2 | CHOICE | medium | The power to run before a verb (the packs' need of a hook pack that judges another pack's send): `run_before(verb)` names it, `pack.run_before.<verb>`, under the core's own `pack` so that no pack declares a verb of that name. It is the power of no verb and resolves by its form (`holds_name`), also for a verb of a pack that is not installed. `blocking_hooks_ask_their_powers` takes it for a hook before the verb in place of the verb's own power. The name's form is the contract's (`core_pack_api::run_before`, with `verb_run_before`; the lead's answer): `hooks` names both from there, one place for it.

## The fan-out, the Gate's chain, sixth run (builder c-gate-6, Wed 2 Dec 2026)
- fo-gate6-pack-1 | FAULT | medium | MENDED (the second reading of the fifth run): a blocking hook before a verb of the CORE asks that verb's own power; `pack.run_before.<verb>` alone refuses the install (`blocking_hooks_ask_their_powers`). And a blocking hook that waited for a verb of an absent pack is checked again when that pack is installed, against the power the verb is judged under (`hooks_that_waited_ask_the_power`, a judgement over values: the caller hands the powers each hook's pack asks for). NOT CLOSED: a hook AFTER a verb that waits can only ask the verb's name; and a build put together from declarations (`put_together`) runs neither check.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A blocking hook that waited for a verb is checked against that verb's power when the verb's pack arrives. Guard: `hook_on_another_pack_tests::a_blocking_hook_that_waited_for_a_verb_is_checked_against_its_power_when_the_verbs_pack_arrives`. Break: in `src/build.rs`, `hooks_that_waited_ask_the_power`, `None => on.verbs.iter().any(|pattern| pattern.matches(&verb.name)),` becomes `None => false,`.
- **read/write beyond grant**: Two names that clash are refused, naming both owners. Guard: `tests::pk_5_a_name_declared_by_two_core_declarations_is_refused`. Break: in `src/build.rs`, `stage`, `return Err(twice(sort, &name, first, owner));` becomes `let _ = first;`.
- **read/write beyond grant**: A catalogue row is proved only by an install act naming its pin. Guard: `tests::pk_7_a_catalogue_row_is_proved_by_the_install_act_that_names_its_hash`. Break: in `src/catalogue.rs`, `check_proof`, `if row.choice.pin != act.pin {` becomes `if false && row.choice.pin != act.pin {`.
- **read/write beyond grant**: An upgrade that asks for more powers changes nothing in force until the ask is answered. Guard: `tests::an_upgrade_that_wants_more_powers_waits_for_the_ask_to_be_answered`. Break: in `src/catalogue.rs`, `accept_upgrade_given`, `if !up.widening.is_empty() && !ask_settled {` becomes `if false && !up.widening.is_empty() && !ask_settled {`.
- **read/write beyond grant**: An upgrade whose agent definition changed widens by that agent even when its powers did not grow. Guard: `agent_widening_tests::a_changed_agent_with_no_wider_powers_still_widens_an_upgrade`. Break: in `src/catalogue.rs`, `agent_tapped_in`, `decl.agents.iter().any(|b| b.name == agent.name && b.digest() == agent.digest() && agent.grant.powers.is_subset(&b.grant.powers))` becomes `decl.agents.iter().any(|b| b.name == agent.name && agent.grant.powers.is_subset(&b.grant.powers))`.
- **read/write beyond grant**: Code switched off before its test tick owes its test run again when it is switched back on. Guard: `catalogue::version_hash_row_tests::code_switched_off_before_its_tick_owes_its_test_run_again_at_switch_on`. Break: in `src/catalogue.rs`, `switch_on`, `Ok(if pins_owed_a_test_run(&row).is_empty() { batch } else { batch.owe(WORK_TEST_RUN, pack.as_str().as_bytes()) })` becomes `Ok(batch)`.
- **read/write beyond grant**: a pack switched off does not run on any machine. Guard: `tests::pk_4_a_pack_runs_here_only_when_installed_on_and_its_body_matches_the_pin`. Break: in `src/catalogue.rs`, `here`, `PackState::Off => return Here::Off,` becomes `PackState::Off => {}`.
- **read/write beyond grant**: a pack's verbs/jobs run here only when the body here matches the pinned hash. Guard: `tests::pk_4_a_pack_runs_here_only_when_installed_on_and_its_body_matches_the_pin`. Break: in `src/catalogue.rs`, `here`, `if bodies.iter().any(|b| b.name == pin.name && b.version == pin.version && b.hash == pin.hash) {` becomes `if bodies.iter().any(|b| b.name == pin.name && b.version == pin.version) {`.
- **read/write beyond grant**: an arriving catalogue row is proved by hashes the Owner's install acts named here, never by the sending machine. Guard: `catalogue::read_body_tests::an_arriving_catalogue_row_is_proved_by_the_pins_of_the_install_acts`. Break: in `src/catalogue.rs`, `proved_by_installs`, `named(&c.choice.pin) && check_proof(&c, &InstallAct { pin: c.choice.pin.clone() }).is_ok() && c.upgrade.as_ref().map_or(true, |u| named(&u.pin))` becomes `true && check_proof(&c, &InstallAct { pin: c.choice.pin.clone() }).is_ok() && c.upgrade.as_ref().map_or(true, |u| named(&u.pin))`.
- **read/write beyond grant**: A write verb names at least one effect it can reach, so a guarded act meets its guarded row. Guard: `tests::validate_refuses_a_write_that_names_no_effect_it_can_reach`. Break: in `src/validate.rs`, `validate`, `if verb.effects.is_empty() {` becomes `if false && verb.effects.is_empty() {`.
