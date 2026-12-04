# pack-notes: notes of the builder (the first pack written against the core)

The test of the plan: "the pack is added without a change to the core, and its own check runs alone". The first pass wrote
the pack against the pack contract alone, before the Gate existed. The second pass (part "In a real vault", at the end) put
it through the Gate in a real vault in a temporary folder. In both passes no file outside `packs/notes/` was changed.

The second pass found that the letter of the test holds and its purpose holds only in part:
- The pack goes through the core unchanged: install, put, list, the Setting, the job, switch off, erase and remove.
- But it had to change five things of its own, to meet readings of the Gate that the contract does not state.
- Four promises of the contract fail at joins inside the core. The worst: through the Gate a pack of Memory's shape keeps
  at most one note per place and level (notes-21).

## Built

- `declaration()` and `body()` are the only things a host adds (`src/lib.rs`).
- **Kinds.** `notes.note` is a Record of Memory's shape in Memory's table `memory.record`, with its words indexed. It is
  erased with `memory.lineage` and `memory.archive_mark`, as Memory's own record is. `notes.digest` is a plain table
  (`notes.digest`) with one row per day and place.
- **Verbs.** Each verb acts at the call's place (`PlaceFrom::Call`), shows only to the caller, reaches no loss, and needs a
  power of its own name.
  - `notes.note.put`: a write of the class `checkin.class.reversible_work`, undone by `notes.note.archive`, reaching the
    unguarded effect `notes.note_rows`. Its body calls `core_memory::put_record`, so the word index entries go in the same
    batch. One note per act: a repeat of the same act is refused by Memory (`memory.row_exists`).
  - `notes.note.archive`: a write whose undo is `Unstated`, so it holds on silence (notes-4). Its body calls
    `core_memory::archive`. Through the Gate it is refused (notes-17).
  - `notes.note.list`: the newest N notes inside the call's place.
  - `notes.note.find`: Memory's plain search over `memory.record`. The body keeps only the hits of kind `notes.note`
    inside the call's place, and ranks them by score, then newest first.
  - `notes.digest.read`: the digest rows at the call's place, in day order.
  - `notes.digest.count` (second pass): the job's own verb, a write reaching `notes.digest_rows`. The Gate runs a job as
    the verb of its name (notes-18).
- **Reads.** The body reads Memory through `core_memory::narrowed` (second pass): `read_row`, `read_rows` and
  `plain_search`. These trust the Gate's view, and the body makes no scope value of its own (notes-2). It cuts only to
  the call's place: list, find and archive keep the notes inside it.
- **Input.** The body reads the core's whole frame (`core_pack::ActInput`) with `core_pack::read_input`, as each verb's
  declaration says, then decodes `args` as the verb's form (notes-12, second pass).
- **Keys.**
  - `notes.list.default_count`: 20, at the vault, a project or a person. It has no order, so the narrowest place wins.
  - `notes.note.max_bytes`: default "no cap" (`i64::MAX`), and the smaller is stricter. Its default refuses nothing, so
    it names no carrier. Why: a cap on a note's length stands before none of the four losses, and no accepted page and no
    word of the owner carries one. It is not a proof or a physical fact either: the only hard bound in sight is the
    journal's 32-bit frame of a whole commit, a fact of one engine, not of a note. Part 5 says plainly that the core adds
    no cap to work a Grant covers. A person who holds the key may still set a cap at the vault, a project or themselves;
    `put` then refuses with `notes.note_too_long` (tested). A value that does not read counts as the strictest, which
    here is "no cap".
  - `notes.digest.every`: a day, as Schedule's cadence map. It is at the vault only, and a change arms the job again
    (`ChangeHook`).
- **Job.** `notes.digest.count`. Its cadence is the key; when late it runs once and counts on from now (`Late::Run`). It
  runs on the home machine and may be taken again (C12).
  - It learns what it last counted from its own rows. Each digest row holds `counted_through`, and the latest one of a
    place's rows is where the next run starts.
  - It counts every note the view gives in `[cursor, run's moment)`, by the day of each note's own stamp, and adds them to
    that day's row of the note's place. The batch expects each row as it read it. The context's place is not a bound
    (second pass): the Gate fires a pack's job at the vault's log place (notes-9).
- **Hook.** `notes.note.annotate_length`, after `put`, may return only `Annotate`. It reads put's result and annotates
  "note of N bytes". Its outcomes pass `core_pack::check_outcomes`; an undeclared outcome does not (tested).
- **Words.** Six error words. Role presets: `member` may put, archive and read; `guest` may only read.
- **The Grant it asks for itself:** `{notes.digest.count, memory.read}`. The read power was added in the second pass
  (notes-20).
- **Files.** One file: `PACK.md`, the text for models. No port, no secret, no money.
- **Body.** `impl core_pack::CompiledBody for NotesBody` (marked `OPEN[S1-Q3]`). `pin()` is the declaration's pin
  (name, version, content hash), computed once in `body()`.
- **Tests.**
  - `src/tests.rs`: 17 pass. Each runs against `Store::open_in_memory()` with a hand-made `ActContext` and a plain view.
    The tests' `Bench` frames the input as the Gate does, stamps the batch with `Change::from_batch` and applies it
    through the store's write handle. It judges nothing: no power, no narrowing, no check of the batch.
  - `tests/real_vault.rs`: 18 sentences in a real vault through the Gate. 11 pass and 7 are ignored, each with its
    diagnosis (part "In a real vault").
  - The first pass's ignored placeholder (`in_a_real_vault_..._alone`) is removed: `tests/real_vault.rs` replaces it.

## What a pack's author had to read

The contract (everything a pack's author should need), about 1,750 lines:
- `crates/pack/src/lib.rs` (203), `declaration.rs` (631), `body.rs` (273) and `validate.rs` (270) in full;
- `build.rs` lines 1-80, and lines 140-330 searched for the reference checks;
- `crates/pack/NOTES.md` (246);
- DESIGN.md 4.1 to 4.7 and part 5 (lines 631-828), and step 2's 5.2 (lines 1576-1593).

The types the contract is made of, about 1,400 lines:
- `crates/store/src/lib.rs` (431) and `kinds.rs` (115);
- `crates/setting/src/key.rs` (310) and `lib.rs` (192);
- `crates/schedule/src/declaration.rs` (223) and `trigger.rs` lines 1-138;
- `crates/scope/src/lib.rs` lines 1-270;
- `crates/register/src/lib.rs` lines 40-130 and 236-262;
- `crates/grant/src/types.rs` lines 20-50 (`Holder`) and `role_table.rs` lines 1-60 (role names).

Inside the core, beyond the contract, about 1,450 lines:
- Memory, about 1,250 lines:
  - `lib.rs` (127), `shapes.rs` (253), `read.rs` (170) and `index/mod.rs` (248);
  - `moves.rs` lines 1-185 and 549-573, and its list of signatures;
  - `kinds.rs` (64), `marks.rs` lines 1-80 and `belief.rs` lines 1-30.

  Without these a record cannot be written, read or found: the contract says "Memory's shapes and indexes" and gives
  no type of them.
- `setting/src/read.rs` lines 1-60, `change.rs` `classify_move` and `compare.rs`: to learn how a key with no order
  resolves and is classed (notes-5).
- `checkin/src/act.rs` lines 1-40 and 180-240: to find the real spelling of the class (notes-3).
- `store/src/door.rs`, searched for `open_in_memory`, `snapshot` and `apply` (tests); `store/src/journal.rs`, searched
  for a size bound (the cap's carrier).

So a pack's author read about as much of the core's inside as of the contract. Most of it is Memory's. What the second
pass read of the Gate is in part "In a real vault".

## What the contract could not say

Each item is a thing I wanted to declare or rely on and could not. Each has its mark in the code. Points 18 and on are in
part "In a real vault".

- **TRIAL[notes-1]** "A record of Memory's shape" cannot be declared from the contract.
  - What I built: `KindDecl::new(name, core_memory::shapes::TABLE_RECORD, Shape::Record)`, with Memory's `erased_with`
    list (`memory.lineage`, `memory.archive_mark`) copied by hand.
  - What is missing: no door gives "a record kind of this name". If Memory adds a kind that goes with every content row,
    every pack's record kind silently misses it.
- **TRIAL[notes-2]** The context hands no scope value.
  - First pass: Memory's every read and its search took a `ScopeValue`, and `ActContext` has only a narrowed `View`. So
    the body made one: the call's place, every moment, any level.
  - Second pass: replaced by `core_memory::narrowed` (memory-21), which trusts the view. This mattered at once. The
    stand-in's one sight at the context's place hid every note from the job, because the Gate fires a job at the vault's
    log place. With the narrowed door the job counts what its Grant lets it see.
  - Find is no better on either door: both read the index through the same view, and it withholds every index row
    (notes-19).
- **notes-3 (resolved)** A verb's class for check-in has one spelling, `checkin.class.<class>`, declared in the seam;
  Pack's build refuses an install that names a class outside that list. The mark is gone from the declaration.
- **The job asks nobody (card T13).** The count `notes.digest.count` is of the class reversible work, reaches no
  guarded effect and does not declare its work one-way, so it is the pack's reversible work under its standing Grant
  and fires with no ask and no mode row. It names no way back (`Undo::Unstated`: a second count takes nothing back),
  which is honest and does not make it ask. `the_job_fires_at_tick_with_no_step_of_the_host_after_the_install` runs:
  install, ticks, one note, the next day's tick. `archive` names no way back either (notes-4) and is not a job.
- **TRIAL[notes-4]** An undo must be a declared verb.
  - Memory's `restore` undoes an archive, but a pack cannot name a core move as its undo.
  - So `archive` is `Undo::Unstated` and holds on silence, though it is reversible. The other way would be to make up a
    restore verb the brief does not ask for.
- **TRIAL[notes-5]** No compare rule fits a preference that refuses nothing.
  - `notes.list.default_count` and `notes.digest.every` must be `NotComparable` (the narrowest place wins).
  - But Setting classes every change of such a key as `CannotCompare`, which `is_loose()`. So an agent's change of a
    person's list length is read as a loosening, which needs the owner's signed yes. (The Owner's own change lands: tested.)
- **TRIAL[notes-6]** Setting's `Value` has no "unbounded". "No cap" is spelt `i64::MAX`.
- **TRIAL[notes-7]** The search cannot be asked for one kind.
  - Every pack's records share `memory.record` (memory-2), and `Query::tables` filters by table. So `find` asks with no
    cut, drops the hits of other kinds and cuts after.
  - The score of a note is also computed over a corpus that holds every other pack's records at the same place and
    level.
- **TRIAL[notes-8]** A count kept in a plain table names no sources and no level.
  - A19 says a count is narrowed like a row. The digest is narrowed only by its place, so a reader who may see the
    digest learns how many notes there are even when the reader may see none of them.
  - An erase of a note does not lower the count. The contract has no way to declare a `Table` kind as derived, or to
    give its rows a level.
- **TRIAL[notes-9]** A job declares no power, and its place is unstated.
  - The Grant it asks for names the job's own name (a power is a verb's name). Its reach cannot be declared.
  - Second pass: the Gate fires a pack's job at the vault's log place (`tick/due.rs`: the due row's place is
    `Arming::place`, `open::vault_place()`). That is a world no note sits in. The body counted only notes inside its
    context's place, so it counted nothing. Now the count is bounded by the view, and each row is keyed by its note's
    place.
- **TRIAL[notes-10]** Memory's archive mark stays on one machine (`memory.archived`, "a local mark").
  - The brief's "put, undone by archive" therefore undoes the put on one machine only: the note is listed and found
    everywhere else.
  - The verb name says "archive" and does what Memory's archive does. For an undo that travels, the pack would have to
    use Memory's `delete`, which is one-way for an arrival.
- **TRIAL[notes-11]** A job's body can keep its cursor only as a moment of the stamps.
  - The digest's cursor is the run's moment. It is right only if the Gate takes the job's view at the act's moment and
    stamps every later commit no earlier; the contract does not promise that.
  - It is wrong for a note that arrives from another machine with a stamp older than the cursor: that note is never
    counted.
  - The right cursor is the feed (4.3 item 8, `hears`), in commit order on this machine. A job's body is handed no feed,
    and a row carries no commit number.
- **TRIAL[notes-12]** The contract does not say what the body's `input` is: the whole `ActInput` frame, or its `args`.
  - First pass: I built `args`.
  - Second pass: the Gate hands the whole frame (`call.rs` `run_body`, `&f.input`). Postcard read the frame's first byte,
    `place: None`, as an empty string. So every put was refused `notes.note_empty`, which blocked 10 of the first 13
    sentences.
  - Now the body reads the frame with `core_pack::read_input`. `HookPoint::args` is the frame as well; the hook reads
    `result`.
- **TRIAL[notes-13]** The context does not say whether the actor is a human or an agent.
  - Memory's write needs a `WriterClass` and a `Source` that fits it. `Holder` says only person, machine or pack, and
    Memory's own doc says "The Gate makes it from the proved caller; a body never hands one in", yet `put_record` takes
    it from the body.
  - Every note is written as an agent's (`Source::Generated`): the lower trust, so a person's note is labelled as a
    model's output. The Gate checks the writer's id against the stamp, not its class, so the Owner's note lands this way.
- **TRIAL[notes-14]** "A default that refuses work names its carrier" is checked only for a key that says it refuses
  work. A cap of 4096 that does not say so validates (tested). Nothing in data can tell a cap from a preference.
- **TRIAL[notes-15]** A hook's `Annotate` is free text with no level.
  - The hook could copy a note's words into a receipt that people who may not read the note see.
  - The contract narrows rows, counts and snippets (A19), but says nothing of what a hook writes into a receipt.
  - Mine writes only a length. No mark in the code: this is a gap of the contract's types, not a choice of mine. (In a
    real vault the Gate drops every annotation anyway: gate-g6-7.)
- **TRIAL[notes-16]** "The newest N" has no index. Records are keyed by id, and `read_rows` scans the whole
  `memory.record` table (every pack's records) and filters. So `list` and the job each read every record in the vault.
  No mark: it is the cost of building on Memory's door as it is.
- **TRIAL[notes-17]** A pack's batch legitimately holds rows of Memory's own kinds.
  - `put` brings `memory.index.*` rows and `archive` brings a `memory.archive_mark` (tested on the bench).
  - Second pass, through the Gate: put's index rows and lineage are let through beside the pack's own record
    (`commit/check.rs`, TRIAL[gate-g5-5]). Archive's mark is refused `gate.not_your_table` ("memory.archive_mark is
    core's", TRIAL[gate-g5-12]). So the declared undo of `put` never runs. Ignored test
    `archive_the_declared_undo_of_put_takes_the_note_out_of_list`.

## What I used that a pack should not need

- `core_memory`, beyond "a record of Memory's shape":
  - `WriteContext`, `Writer` and `WriterClass`: the Gate's to make (notes-13);
  - `Source`, `NewRecord`, `put_record`, `archive`, `record_key`, `RecordId` and `shapes::RecordBody`;
  - `shapes::{TABLE_RECORD, KIND_LINEAGE, KIND_ARCHIVE_MARK}` (notes-1);
  - `narrowed::{read_row, read_rows, plain_search}`, `Filter` and `index::Query` (second pass; before: the scoped
    `read_rows`, `read_row`, `plain_search`).

  The brief allows Memory's door; the point is that the contract offers no narrower one.
- `core_grant::powers::READ`, in the Grant the pack asks for itself (notes-20).
- `core_schedule::Trigger::to_value`: to spell the default of a cadence key (Schedule's private form of a cadence, map
  `every_ms`; schedule-7).
- `core_pack::read_input` and `ActInput`: to read the frame (notes-12).
- In tests only:
  - the bench: `core_store::{Store, WriteHandle, Change, Stamp, Want}` and `core_memory::index::INDEX_PREFIX`, for the
    Gate's stand-in and the batch check; `core_grant::{Holder, HolderKind}` built from their public fields (pack-9);
  - the real vault: see the dev-dependencies in part "In a real vault".
- Not used, and not missed: `CoreCalls` (no call to another pack), ports, secrets, money. `core-gate` is a
  dev-dependency only.

## The brief's trial points, plainly (first pass)

- **Can a pack write a row of Memory's shape with the contract alone?**
  - No; it must know Memory's door. With `Draft` alone it could write a `memory.record` row, but it would lack the index
    entries (so `find` misses it) and lineage, and `RecordBody` is Memory's type anyway.
  - Memory's move in turn needs a writer class the contract does not hand (notes-13).
- **Can `find` rank "only rows it was handed"?**
  - Only by convention. The body calls Memory's search itself and could just as well scan the view.
  - In a real vault it is handed nothing to rank: the view gives it no index row (notes-19).
- **How does a job's body learn what it last counted?** From its own declared rows: `counted_through` in each digest row.
  It needs no state outside them, but its cursor is a stamp's moment, not the feed (notes-11).
- **What does the pack's check compile?** See part "In a real vault", the numbers. In short: 12 of the 19 core crates,
  and not the Gate.

## Open questions and choices marked

- `OPEN[S1-Q3]`: on `BodyForm::Compiled` in the declaration and on `impl CompiledBody`.
- `CHOICE[C12]` (the job on the home machine, may be taken again), `CHOICE[C21]` (the cap names no carrier because its
  default refuses nothing), `CHOICE[C71]` (`find` ranks only what the search hands it).

## For the lead

- **Most important: a pack of Memory's shape keeps at most one note per place and level** (notes-21).
  - What it needs: Memory's `put_record` run by a pack's body must see, or must not need, the shared word count of its
    partition.
  - Who: the Gate's view (`view.rs` `memory_admits`) and Memory's index upkeep. Memory-21's mend (give index rows by
    `index::entry_admitted`) also opens `find` (notes-19). But it gives a count row only where the reader sees the whole
    partition, so the count is still the question.
- **A job of the home machine is silent in a vault of one machine with no home** (notes-22).
  - Run's `is_home` (`crates/run/src/due.rs:39`) and the tick's `arm_jobs_in_force` (`crates/gate/src/tick/due.rs:185`)
    disagree, and the tick drops `run.home_machine_only` with no report.
  - Mend one of them, and let `open` pick the first machine as home (start A).
- **The kept answers of reads hold an erased row's words** (notes-23). Either reads are not kept (GA-3 is about acts that
  change something), or the erase reaches `gate.call`.
- **Memory's archive is out of a pack's reach** (notes-17, gate-g5-12). Let the batch check pass Memory's archive mark
  beside a row the pack owns, or give archive as a core call a body can make.
- **The contract should say** (each cost the pack a change it could only learn from the Gate's code):
  - that `input` is the whole frame (notes-12);
  - that a job is run as the verb of its name (notes-18);
  - that a job fires at the vault's own place (notes-9);
  - that the Grant a pack asks for itself must name `memory.read` for a job that reads (notes-20).
- From the first pass, still open:
  - `ActContext` should carry the writer's class (notes-13).
  - Settle the Check-in class names between `core-pack` (`checkin.reversible_work`) and `core-checkin`
    (`checkin.class.reversible_work`), and let the build resolve a class against Check-in's table (notes-3).
  - A job needs a declared power and a defined place (notes-9). A job body needs the feed to keep an exact cursor
    (notes-11).
- Outside crates added: none. Dev-dependencies added: six crates of the workspace (part "In a real vault").

## Lifted

Nothing.

## Left to build

Nothing of the brief. What stays ignored waits on the core (part "In a real vault").

## Sizes (second pass)

- Pack: 670 lines of Rust: `lib.rs` 102, `declaration.rs` 151, `forms.rs` 93 and `body.rs` 324. `PACK.md` has 9 lines.
- Tests: `src/tests.rs` 494 lines (17 tests); `tests/real_vault.rs` (18 tests: 14 pass, 4 ignored since J7-C; 11 and 7
  before).
- The times are in part "In a real vault", step 4 (c). The first pass's times: `cargo check` cold 14.4 s, after a
  one-line change 0.20 s; `cargo test` after a touch 0.58 s.

## In a real vault (second pass, Sun 29 Nov 2026)

`tests/real_vault.rs` is an integration test of the pack. It sees the pack and the Gate only through their public
surfaces, as a host would. Each test opens its own vault through `Gate::open` (start A), with a store folder and a
keystore folder in a `tempfile` directory. The build is the core and `declaration()` and `body()` and nothing else. Every
row is written by a verb through `Gate::call` or by `Gate::tick`. Callers are proved as a host proves them:
- the Owner by `Gate::present_signing_key`;
- a second person by his own device's key over `Gate::challenge_for` under People's caller-proof purpose.

The first run, against the pack exactly as the first pass wrote it, gave 3 of 13 passing. The rest fell on four faults
at the joins, which the first pass's bench could not meet (it judged nothing and handed a plain view). Each was mended
inside the pack:
- the frame (notes-12);
- the job as a verb of its name (notes-18);
- the job's place (notes-9) and the stand-in scope (notes-2);
- the read power in the pack's own Grant (notes-20).

The final run: 11 sentences pass, 7 are ignored. Every ignored test was run with `--ignored` and fails for the reason
its comment gives.

### The sentences

Kind: JOIN (two modules built apart do not meet), GAP (no module builds it), DESIGN (the design does not say, or says two
things).

| # | Sentence (test) | Result | Kind | Place | Reason |
|---|---|---|---|---|---|
| 1 | The pack's verbs are not callable before it is installed | PASSES | | | `gate.no_such_verb`, nothing written |
| 2 | It is installed with `pack.install`; its verbs run once the Owner lifts the hold | PASSES | | | lands a candidate (verbs: `gate.no_such_verb`); `pack.lift_hold` makes it active; the lift's own commit builds the table of verbs again |
| 3 | Installed code becomes active when its test passes (4.3 item 17) | IGNORED | GAP | `core_body/pack.rs`; `core_pack::record_verdict` | no verb runs the core's test or records its verdict (gate-j2-12); it stays a candidate |
| 4 | As the Owner: put, then list gives the note back | PASSES | | | the note, its id, its writer by the stamp |
| 5 | As the Owner: put, then find gives the note back (4.3 item 5) | PASSES (J7-C) | | `gate/src/view.rs` `memory_admits` | mended: the view gives index rows by `core_memory::index::entry_admitted` (notes-19, memory-21) |
| 6 | A second note at the same place lands (4.2 item 1, 4.3 item 5) | PASSES (J7-C) | (DESIGN) | `view.rs` `memory_admits` | mended: the count is given to a reader who sees its whole partition, so the upkeep expects what it writes over (notes-21). Stays: a writer who sees the partition only through a window is still refused `gate.stale` (gate-j7c-1) |
| 7 | Archive, put's declared undo, takes the note out of list (4.2 item 2, 4.4) | PASSES (J7-C) | | `gate/src/commit/check.rs` | mended: the archive mark and its index upkeep pass when Memory's keys name a row in a table of the pack's kinds (notes-17). Stays: that row's own kind is not read until `call.rs` hands the check the store (gate-j7c-2) |
| 8 | The receipt of the put names the pack's verb, the actor and the place | PASSES | | | verb `notes.note.put`, actor the Owner, place the call's, under the Owner's Grant, `changed` names the record |
| 9 | The hook after put annotates the receipt (4.2 item 5) | IGNORED | GAP | `gate/src/call.rs` `write` (`drop(notes)`); `types.rs` `Receipt`, `CallAnswer` | the fixed types have no field for it (gate-g6-7) |
| 10 | A call by a person without the power is refused with Grant's word | PASSES | | | Ben, a person let in by the Owner, with no Grant: put and list refused `grant.missing_power`, one commit (the refusal's receipt) |
| 11 | `notes.list.default_count` is read and changed through the core's verbs, and list follows it | PASSES | | | `setting.read` 20, `setting.set` at the vault slot to 2, `setting.read` 2, list gives the newest two. The three notes now sit at one place (the three-facet work-around went with row 6) |
| 12 | The job fires at `Gate::tick` when due and writes the digest row | PASSES | | | at the first tick after the install, as the pack under its own Grant, applied, one digest of one note, not again before a day; after the three host steps below |
| 13 | The job fires at `Gate::tick` with no step of the host after the install (4.3 items 7, 13) | IGNORED | JOIN (+GAP, DESIGN) | `run/src/due.rs` `is_home` x `gate/src/tick/due.rs` `arm_jobs_in_force`, `fire_one`; `core_body/pack.rs` `install`; Check-in's mode for a pack | no home picked: armed, never claimed, nothing reported (notes-22); no Grant: `grant.missing_power` (gate-j2-13); no mode row: held (gate-j2-14) |
| 14 | Switched off: its verbs are gone, its rows are still there | PASSES | | | every `notes.*` verb `gate.no_such_verb`; the note read by `memory.read_row` |
| 15 | The core's own search finds the note with the pack's body switched off | PASSES | | | `memory.search` gives the note, kind `notes.note`, a score |
| 16 | Erased by the core's erase with the pack off: no row of Memory's and no index entry of it is left | PASSES | | | `memory.erase` by the Owner is HELD for his own confirm by hand (Check-in's second pass, item 1); he lists `checkin.open_asks`, confirms with `checkin.answer` (`ConfirmByHand`, the ask's effect); a tick resumes it (applied, actor the Owner); ticks to "complete in the vault"; the store opened again: no record, lineage or index entry names it; the erase mark stays (ME-4). It failed at the start of J7-C on the hold, until the test walked this path |
| 17 | After the erase no row of the vault holds the note's words (4.3 item 3) | IGNORED | JOIN (+DESIGN) | `gate/src/call.rs` `write` (`keep_answer`), `commit/call_key.rs` x `core_memory` erase | two `gate.call` rows, the kept answers of a `notes.note.list` and a `memory.read_row` before the erase, keep the words (notes-23) |
| 18 | Removed: its declaration stays while rows of its kinds remain | PASSES | | | `pack.remove`: state Removed, the pin in force and the declaration itself kept, the note still read, its verbs gone |

Counts (J7-C, Sun 29 Nov 2026 late): 18 sentences; **14 pass**; 4 ignored: JOIN 2 (rows 13, 17), GAP 2 (rows 3, 9). Each
ignored test was run with `--ignored` and fails for the reason its comment gives. Rows 5, 6 and 7 were mended in the Gate
(`crates/gate/NOTES-J7-C.md`); row 6 keeps a point of the design (gate-j7c-1), as do 13 and 17. Before J7-C: 11 pass, 7
ignored (JOIN 5: rows 5, 6, 7, 13, 17).

### Every step the host had to take between the install and the first call

1. `pack.install`. The frame's `args` are `declaration().encode()`. The place goes in the frame as Pack's
   `declaration_part()` says; the call is at the vault's log place. The pack lands a **candidate**.
2. `pack.lift_hold` by the Owner, with the pack's name. Now it is **active**, and the first call of a pack verb works at
   once (no tick).

Before the job's first firing, four more:

3. `grant.give` to the pack's holder, with `declaration().grant_asked.powers` at `Reach::Vault`. The holder is
   `Holder::pack(Id::of(core_gate::judge::PURPOSE_PACK_HOLDER, [b"notes"]))`: a rule the host learns from `judge.rs`
   (gate-g3-5).
4. `checkin.write_mode_row`: `ModeRow { about: Class(reversible_work), at: Vault, whom: Person(PersonId(the pack
   holder's id)), mode: NeverAsk, author: PolicyHolder(the Owner) }`.
5. `machine.pick_home`, with the one machine `machine.read` lists.
6. One `tick`. The rebuild the install owes arms the job; its cadence has no first moment, so it is due at once and
   fires in the same tick.

Each of steps 3 to 5 was taken away in turn, with the others kept:
- with no home picked, nothing fires and nothing is reported (no refusal, no receipt, `next_wake: None`);
- with no Grant, the firing is refused `grant.missing_power`;
- with no mode row, the firing is held;
- with a Grant of the job's power alone, the act is applied and counts nothing.

For a second person, three calls by the Owner:
- `people.invite`;
- `people.accept`, for him (an invitee cannot be proved: gate-j1-15);
- `people.enrol_key`, with his proof of possession signed on his device. This needs the vault's id from
  `Gate::open_report`.

To show that the erase left nothing, the host closes the Gate and opens the store folder again. The key is
`Keystore::file_key(Id::of(core_gate::open::PURPOSE_STORE_FOLDER, [absolute path]))`, then
`Store::open(.., FORMAT_STAMP)`, then `raw_rows`. No verb shows every row.

### What a host must know that no declaration says (gate-j1-13, met again)

- The Rust type of each core verb's form: `core_gate::core_body::part_a::{memory, pack, setting}` and
  `part_b::{people, grant, checkin, machine}`.
- Which verbs read their place from the frame (`memory.erase`: `PlaceFrom::Input`).
- The call id rule: a fresh id per act, the same one for a repeat.
- How a proof is presented.
- The pack holder's id rule.
- That `changed` in a receipt leaves index entries out on purpose (gate-g5-4).

The host also needs six crates of the workspace beyond the pack's own, as dev-dependencies only: `core-gate`,
`core-secret` (the keystore, a device's keys), `core-people` (a caller's proof, a key's possession statement),
`core-checkin` (a mode row), `core-vault` (the log place) and `tempfile`.

### What the pack's author needed to read of the Gate

About 6,600 lines, against about 3,150 lines of contract and types in the first pass.

To drive it as a host, about 1,600:
- `crates/gate/src/lib.rs` (144);
- `types.rs` (242);
- `open.rs` lines 64-236 (`StoreAt`, `Start`, `OpenArgs`, `OpenRequest`) and 391-463 (`open`);
- `call.rs` lines 124-190 (`call`, `present_signing_key`, `challenge_for`);
- `tick.rs` lines 52-87;
- `walk/bench.rs` (315), `walk/test_pack.rs` (183), `walk/item_10_packs.rs` (142);
- the forms in `core_body/pack.rs` lines 1-233, `memory.rs` lines 1-300, `setting.rs` lines 1-110, `grant.rs` lines 1-60,
  `checkin.rs` lines 1-66, `people.rs` lines 40-120, `machine.rs` lines 30-60 and `schedule.rs` lines 40-70;
- `call/tests_joins.rs` lines 535-587 (the second person) and `tick/joined.rs` lines 380-450 (a pack's Grant and mode row).

To find why something did not work, about 5,000 more:
- `call.rs` in full (818: the frame at line 525, `drop(notes)` at 570, `keep_answer` at 626);
- `view.rs` (314: `memory_admits`, 177-198);
- `judge.rs` lines 140-210, 330-370 and 740-783;
- `call/hooks.rs` (116);
- `commit/check.rs` lines 1-219 and `commit/receipt.rs` lines 40-73;
- `tick/due.rs` lines 160-193, 255-300 and 380-457, `tick/markers.rs` lines 158-192, `tables.rs` lines 850-857;
- `core_body/part_a.rs` lines 130-220 and `memory.rs` lines 300-520;
- NOTES-WALK (173), NOTES-J1 (201), NOTES-J2 (232);
- below the Gate: `run/src/due.rs` lines 36-70, `schedule/src/moves.rs` lines 84-100, `schedule/src/trigger.rs`
  lines 49-82, `memory/src/narrowed.rs` (140), `memory/NOTES.md` lines 130-205, `machine/src/lib.rs` lines 225-250,
  `pack/src/body.rs` lines 170-250, and the public functions of `store/src/door.rs` and `secret/src/keystore.rs`.

### New points

- **TRIAL[notes-18]** A job is run as the pack's verb of the job's name (`call.rs` `admit`, gate-j1-1).
  - The contract says only "Jobs. What runs when due". Without a verb of that name, every firing is refused
    `gate.job_not_a_verb`.
  - Built: the job is also declared as a write verb, `notes.digest.count`, reaching `notes.digest_rows`.
  - A side effect: anyone given that power can call the count by hand.
- **TRIAL[notes-19]** `find` finds nothing in a real vault: the view gives a pack's body no index row (gate-g3-27).
  - The note's index entries are in the store: the core's own search finds it.
  - The narrowed door changes nothing for search. It is exact only once the view gives index rows by
    `index::entry_admitted` (memory-21).
  - **Mended (J7-C)**: the view does that now; find gives the note (row 5).
- **TRIAL[notes-20]** The Grant the pack asks for itself must name the core's `memory.read`.
  - The Gate shows the job only what a Grant of its holder reaches with the read power (`judge.rs` `scope_of`). With
    `{notes.digest.count}` alone, the job is applied and counts nothing.
  - A pack names a core power by its spelling in `core_grant::powers`.
- **TRIAL[notes-21]** Through the Gate a pack keeps at most one note per place and level. This is the one that matters
  most.
  - Memory's `put_record` writes the shared word count of the partition, expecting it as read.
  - The Gate's view withholds every index row from a pack's body, so after the first note every put there is refused
    `gate.stale`, for good.
  - The bench never met it: it hands a plain view.
  - A point of the design stands behind the join: who keeps a shared count for a writer who may not see its whole
    partition.
  - **Mended (J7-C) for a writer who sees the partition whole** (the Owner; a person whose sight of it has no window): the
    view gives him the count by Memory's rule, so his upkeep expects the count it writes over (row 6). The point of the
    design stays for a writer with a windowed sight (gate-j7c-1).
- **notes-22 (resolved, card T13)** The machine that made the vault is its home until the home moves, so the job of
  a vault of one machine fires with no pick; the test takes no step of the host and the mark is gone from it. As found:
  in a vault of one machine with no home picked, a job of the home machine was armed and never ran, silently.
  - The tick arms it: `home().is_none_or(..)` counts every machine as home.
  - Run's `is_home` gives no machine the claim while one is in. Its comment says "a vault of one machine ... has that
    machine as its home".
  - The tick drops `run.home_machine_only` as "a state, not a fault". `next_wake` is then `None`, so the host is not even
    told to wake.
  - `open` picks no home in start A. The host's way through is `machine.pick_home`.
- **TRIAL[notes-23]** The kept answers of reads keep an erased note's words.
  - GA-3 keeps the first answer of every call whose verb does not say "not kept", reads included.
  - After an erase that is complete in the vault, two `gate.call` rows still hold the words.
  - Six receipts and the put's kept call name the note's key, not its words.
- **Seen, not new:**
  - the receipt's `changed` leaves index entries out (gate-g5-4), so the receipt is no dictionary of the note's words;
  - the Owner's erase is not asked (walk 5.11);
  - the erase's first commit lands since the merge (gate-j3-5 mended gate-g7r-15).

### The numbers of step 4

(a) **No change to the core, measured without git.** `find crates -name '*.rs' -newer packs/notes/Cargo.toml | wc -l`:
- **148 before**: the core's crates were merged into this copy after the pack was written;
- **0 after**, the manifest having been changed first.

`find crates proofs tools .cargo Cargo.toml -type f -newer packs/notes/Cargo.toml` lists nothing. Only `Cargo.lock` is
newer, and it may change by itself.

(b) **What the pack's check compiles.** `cargo tree -p pack-notes --edges normal --prefix none | sort -u | grep -c core-`
gives **23**, and with `--edges normal,dev` it gives **38**.
- These count lines, not crates. A crate seen twice is listed once plain and once with `(*)`. The pack's own line
  matches too, through its path (`core-trial-build`).
- Distinct core crates:
  - **normal: 12 of 19**: fingerprint, register, scope, secret, store, vault, memory, people, setting, grant, schedule
    and pack. This is the same set as the first pass: the Gate, machine, project, line, replica, run and checkin are
    not compiled.
  - **normal and dev: 19 of 19**: the Gate and everything under it.
- Distinct crates of every kind: 53 normal, 70 normal and dev.

(c) **Times**, `nice -n 10`, each after `touch packs/notes/src/lib.rs`, on the final files. The machine served the fleet,
so the times swing with its load. One untimed `cargo check` came first, because the core's check artifacts were older
than the merge. The last run is the one that counts; an earlier run is beside it.

| Command | Real, J7-C 23:36 (load 33.4 on 16 cores) | Detail (J7-C) | Real, 22:50 (load 20.8) | Real, 22:45 (load 25) |
|---|---|---|---|---|
| `cargo check -p pack-notes` | 0.26 s | user 0.12 s | 0.38 s | 1.78 s |
| `cargo test -p pack-notes --lib` (the pack's own check, alone) | 2.41 s | build 2.37 s; 17 tests in 0.00 s | 0.75 s | 4.16 s |
| `cargo test -p pack-notes --test real_vault` (the pack in a real vault) | 4.76 s | build 2.86 s; 14 tests in 1.44 s, 4 ignored (user 12.4 s: the tests run in parallel, each opens a vault on disk) | 2.54 s | 3.88 s |

J7-C's run: once each, `nice -n 10`, each after `touch packs/notes/src/lib.rs`, `uptime` just before each (load 33.41 at all
three). The builds are slower than at 22:50 because the load was higher; the tests' own seconds barely moved.

The first build of the real-vault binary in this copy (every crate, cold, test profile, `--no-run`) took 44.9 s real.

### Does the plan's test hold as written?

- **"Added without a change to the core": yes, to the letter.**
  - No file of the core changed: 0 after.
  - The pack went through `pack.install` to active, through put, list, the Setting, the job, switch off, the core's
    search, the core's erase and remove, with the core's verbs only.
- **Usable since J7-C for one caller who sees his place whole** (find, a second note, archive all land). Before J7-C it was
  not, as follows.
  - It had to change five things of its own, each a reading of the Gate that the contract does not state (notes-2, -9,
    -12, -18, -20). It learnt each one from the Gate's code.
  - The host must take one step after the install before a call (lift the hold), and four more before the job runs.
  - Five promises of the contract failed at joins inside the core (rows 5, 6, 7, 13, 17) and two at gaps (rows 3, 9). Since
    J7-C two joins remain (13, 17) and the two gaps.
  - Row 6 alone made a notes pack useless in a real vault: one note per place and level. It still does for a writer whose
    sight of the place has a window (gate-j7c-1).
- **"Its own check runs alone": yes.**
  - `cargo check -p pack-notes` and `cargo test -p pack-notes --lib` compile 12 of the 19 core crates, without the Gate,
    in 0.38 s and 0.75 s after a touch (1.8 s and 4.2 s at a higher load).
  - The test in a real vault must compile all 19. It still runs alone: the pack's tests and the core, nothing else, in
    2.5 s after a touch.
