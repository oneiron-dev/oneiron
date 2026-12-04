# core-gate, module G2: the core's own declaration, the tables of declarations, the table of verbs

Files: `src/tables.rs`, `src/verbs.rs`. Builder: Claude Opus 5.5, wave 3.

## Built

- **The core's own declaration** (`tables.rs`). `core_declaration(core_verbs: &[VerbDecl]) -> Declaration`, named `core`,
  version `CORE_VERSION` (0.0.1), body `Compiled`. It is put together from 19 parts (`notion_parts`): one per notion
  that declares something (Register, Scope, Secret, Store, Vault, Memory, People, Setting, Grant, Machine, Project, Line,
  Schedule, Replica, Run, Check-in, Pack, Gate), then the core's verbs (owner `gate.core_body`). Fingerprint declares
  nothing of its own. Each part holds that notion's kinds, Setting keys, jobs, words (as error words), purposes (as
  names), effects and ports. Pack's part is `core_pack::declaration_part()` as it is. A verb of `core_body` that is the
  same as one of Pack's own verbs is taken once (its declaration is Pack's, its body the core's).
- **`core_declaration` cannot fail.** A name declared twice stays in, so `core_pack::validate` refuses it.
  `check_core(core_verbs)` is the checked form, for `open` step 1. It runs `join_parts`, which refuses a name of one sort
  declared by two parts and names both owners. Then it runs Fingerprint's check, the check of the act kinds, and
  `validate`.
- **Counts** (test `the_counts_of_the_cores_declaration`; without `core_body`, which is not built yet):
  - 84 kinds of row;
  - 7 verbs (Pack's own);
  - 8 Setting keys;
  - 4 jobs;
  - 430 words;
  - 67 purposes;
  - 25 effects, 9 of them guarded;
  - 5 ports;
  - 45 kinds of signed act (a list of their own, not in the declaration);
  - 21,347 bytes canonical; hash `28e67b3cf421…`.

  By part:

  | Part | Kinds | Keys | Jobs | Words | Purposes | Effects | Ports | Verbs |
  |---|---|---|---|---|---|---|---|---|
  | register | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 |
  | scope | 3 | 0 | 0 | 19 | 1 | 1 | 0 | 0 |
  | secret | 2 | 0 | 0 | 25 | 10 | 1 | 0 | 0 |
  | store | 1 | 1 | 0 | 15 | 2 | 0 | 0 | 0 |
  | vault | 8 | 0 | 0 | 26 | 8 | 1 | 0 | 0 |
  | memory | 17 | 0 | 0 | 16 | 5 | 1 | 1 | 0 |
  | people | 2 | 0 | 0 | 36 | 5 | 1 | 0 | 0 |
  | setting | 4 | 0 | 0 | 12 | 0 | 1 | 0 | 0 |
  | grant | 3 | 1 | 0 | 35 | 3 | 1 | 0 | 0 |
  | machine | 2 | 2 | 0 | 30 | 4 | 1 | 0 | 0 |
  | project | 5 | 0 | 0 | 36 | 6 | 1 | 0 | 0 |
  | line | 4 | 1 | 0 | 22 | 2 | 1 | 0 | 0 |
  | schedule | 2 | 0 | 0 | 13 | 0 | 1 | 0 | 0 |
  | replica | 13 | 0 | 1 | 45 | 13 | 1 | 1 | 0 |
  | run | 9 | 0 | 0 | 27 | 2 | 1 | 0 | 0 |
  | checkin | 3 | 3 | 3 | 40 | 3 | 10 | 2 | 0 |
  | pack | 1 | 0 | 0 | 19 | 0 | 1 | 0 | 7 |
  | gate | 5 | 0 | 0 | 13 | 3 | 1 | 1 | 0 |
- **The tables** (`tables.rs`). `build_tables(core, compiled, catalogue) -> Result<Tables, Refusal>` (the brief's form).
  `open_tables_from` is the same, and also says what was left out (`OpenedTables`: left out with their refusals,
  unreadable rows, packs with no pin in force, and `CoreRow`, which compares the core's catalogue row with the compiled
  core). It works in three steps:
  1. `put_together(core, compiled)`. A name declared twice in the core or between compiled packs refuses, naming both.
     Then `check_core_purposes()` (Fingerprint's `check_purposes_distinct` over the 67 compiled purposes, named by notion).
  2. From the catalogue, it takes the pin in force of every installed pack that is active, off or removed (PK-1:
     their kinds stay in the table of kinds). A candidate is not in force. A compiled pack's row stands for the build's
     declaration.
  3. Each of those is tried with the build and with those already taken, in name order, until no more fit. One that
     clashes, or names something nobody declares, is left out with its refusal. The vault still opens (PK-5).
- **The hand-down** to the notions:
  - `kinds_for_store` (for `WriteHandle::set_kinds`);
  - `keys_for_setting` (`KeyTable`);
  - `jobs_for_schedule(tables, verbs)`: the core's jobs, and those of the packs that run here (PK-4);
  - `requests_for_broker` (D10).
- **Kinds of signed act**: `act_kinds() -> Register<Name>` (kind → the notion whose rule folds it). It holds 45 kinds
  from 8 notions, none declared twice. It is for G4's dispatch.
- **The table of verbs** (`verbs.rs`). `build_verb_table(tables, core_verbs, bodies, catalogue)`:
  - The core's verbs get `VerbBody::Core`. A body whose declaration is missing (or is under a pack, or is in another
    form) refuses the build. So does a declared core verb with no body.
  - A pack's verb gets `Pack` only when `core_pack::here` says `Active` and a body's pin is the pin in force (PK-4). It
    gets `NotHere` when the pack is installed and on but no body matches. A pack that is off, a candidate, removed, or
    whose pins stand apart is not in the table. A body with no install is inert.
  - Added to `VerbTable`: `packs` (what each installed pack is here), `iter`, `of_pack`, `by_power`, `here_of`,
    `runs_here`. `VerbRow`, `VerbBody` and `get` are unchanged.
- **Tests**: 25 of mine, all passing (27 in the crate):
  - the core validates and puts a build together alone, holding the kind of a signed act and the kind of a catalogue
    row (step 2, 4.5);
  - each part validates alone;
  - `build_tables` with only the core finds every part's kind, key, word, purpose, job, effect, port and verb;
  - the counts;
  - the names of each part sit under its own notion, except Memory's shape tables;
  - the hash is stable;
  - one test per sort for a name declared twice in the core, naming both owners: kind, verb, key, job, word, purpose,
    effect;
  - between compiled packs a clash is a clash of pack names;
  - act kinds;
  - `pk_5_*` (two), `pk_1_*` and `pk_4_*` (two);
  - the core row;
  - core verbs with no body, or with a missing or different declaration;
  - a body with no install is inert.

## The trial points of the brief

- **Does `validate` refuse anything a core notion declared? Nothing, once the Store's key is renamed** (gate-g2-3). All
  19 parts validate alone and joined. `put_together(core, [])` resolves every reference. No core key refuses work
  without a carrier: Line's cap names `Loss::MoneyLeaving`, and no other core key refuses work. Pack's 7 verbs each have
  a power and an effect. So the core CAN be declared like a pack. Three things are weaker than they look:
  - `validate` lets a core name sit under ANY of the 19 prefixes, so it cannot see a notion declaring under another
    notion's name. A test lists the only cases: People's and Project's kinds live in `memory.entity` (pack-6).
  - Nothing checks a write's check-in class. Pack's 7 verbs name `checkin.reversible_work`, but Check-in's class is
    `checkin.class.reversible_work` (`core_checkin::classes::REVERSIBLE_WORK`). The test prints the 7 as
    `CLASS-UNKNOWN-TO-CHECKIN`. This is a live bug for G3's judge.
  - The core's verbs (`core_body`) are not written yet. Each write must name a declared effect, and no notion but Pack
    and Check-in declares one (gate-g2-1).
- **Kinds, words or purposes that two notions both declare: none.** The 84 kinds, 430 words, 67 purposes and 45 act
  kinds are distinct across notions. They are also distinct inside the two crates with two builders (Memory's rows and
  index; Replica's live part and copies). A source sweep also found:
  - Every `KIND_*` constant in the crates is a declared kind of row or of signed act.
  - Every word in a `words` module is in its notion's `words()`, except Memory's three work markers
    (`memory.erase.carry`, `.purge`, `.sweep`), which sit in `memory/src/words.rs` but are not words.
  - Every purpose in source is collected, except two private ones (gate-g2-6).
- **Can the core's declaration be hashed stably? Yes, inside one build; not across builds.**
  - Inside one build: two calls give one hash, the order the parts are joined in does not reach it (the canonical
    form sorts), and the bytes decode back.
  - Sentences sit inside the hash: the reason a kind stays on one machine, a carrier's text. Rewording one gives a new
    core pin in every vault (tested).
  - Any change of any notion's lists changes the pin, and `CORE_VERSION` does not move with it. Pack has no move that
    puts a new build's core declaration into the core's catalogue row: `upgrade` refuses a version that is not newer,
    and it would make the core a candidate. So after any change to the core, `open_tables_from` reports
    `CoreRow::Other` and nothing can mend it. For G6 and the lead.
  - The kinds of signed act are not in the hash (gate-g2-7).
  - Pack's point stands: postcard is positional, so a field added to `KindDecl`, `KeyDecl` or `JobDecl` changes every
    hash.

## How well the one convention held (every adaptation in `tables.rs`)

- **Kinds.**
  - 15 notions give `kinds() -> Vec<KindDecl>`.
  - Scope gives `Vec<ScopeKind>` and Secret `Vec<KindOfRow>`, because they stand above the Store. Both are mapped to
    `KindDecl` with shape `Table`; neither form can say what a restore does (gate-g2-4).
  - Memory gives two lists (`kinds()` and `index::index_kinds()`); Replica gives two (`kinds()` and `copies::kinds()`).
- **Words.**
  - Every notion gives `words() -> Vec<Name>`, Memory's as `words::words()` re-exported.
  - Register has no `words()`: its one word `register.no_such_move`, the word of every `Life::go` refusal, is a lone
    constant.
  - Replica's words are in two lists.
- **Purposes.**
  - Five forms in all: `Vec<Purpose>` (Secret, Vault, Project, Replica twice); `Vec<(&str, Purpose)>` (People,
    Machine, Check-in); a constant slice (Memory's `INDEX_PURPOSES`); loose constants and `typed_id!`s with no list
    (Scope, Store, Memory, Grant, Line, Run, Gate); and private (Vault, Setting).
- **Setting keys.** The convention held for 3 of 6 notions:
  - Machine: `settings::setting_keys()`; Check-in: `setting_keys()`; Line: `cap_key()`.
  - Grant gives the key's name and default, not a `KeyDecl` (gate-g2-5).
  - The Store names its key only in its notes, and under no notion's name (gate-g2-3). It also asks for a compaction
    threshold Setting in bytes; that key is NOT declared, because its default has no carrier.
  - Schedule declares no key, and none of the core's four jobs names one.
- **Jobs.**
  - Check-in (`jobs()`, 3) and Replica (`jobs()`, 1).
  - People needs due rows (the way back, an invitation's end), but it stands above Schedule and cannot name `JobDecl`.
    No job is declared for them.
  - Grant's lapse and Run's leases are tick work, not jobs.
- **Kinds of signed act.**
  - `ACT_KINDS` in Vault, People, Setting, Grant, Machine, `secret::acts`, `replica::copies`.
  - Pack has only `ACT_INSTALL`.
  - Check-in has none (checkin-2) and Project has none (its revisions are not acts of the log).
- **Effects.** Only Check-in (`GuardedEffect::ALL` with `name()`) and Pack (`pack.catalogue`, inside
  `declaration_part()`).
- **Ports.** None is named anywhere. Check-in has two traits, Memory one (`Embedder`), Replica one (`Port`), and nothing
  stands for the sandbox runner (gate-g2-2).
- **Verbs.** Only Pack declares verbs, and it is the only notion that gives its part in the contract's own form (a whole
  `Declaration`).
- **Work markers** (`Batch::owe`) have no item in the declaration: `pack.rebuild_verb_table`, `memory.index.vector`,
  `memory.erase.*`, `checkin.settled`, `checkin.notice`, `replica.index_arrival`, `replica.index_owed`,
  `replica.made_current`, `gate.intent_open`, Secret's lend clean-up. A pack body's batch can owe a marker of any name.

## Not built as designed

- **TRIAL[gate-g2-1]** Each notion's own effects.
  - The brief and DESIGN.md 3.7 ask for "the nine guarded effects of Check-in and each notion's own". No notion but
    Pack declares an effect of its own.
  - `validate` refuses a write that names no effect, and `put_together` refuses a reference to an undeclared one.
  - Built: one unguarded effect per notion that keeps rows: `tables::effects::*`, `<notion>.rows`, 15 of them. Pack keeps
    `pack.catalogue`, and Store has none, because its one row is written only by the first commit. The verbs of
    `core_body` must name these.
- **TRIAL[gate-g2-2]** Ports.
  - DESIGN.md 4.3 item 14 and step 2 R14 name five ports; no lower crate names one, and `types::Ports` holds no path
    between machines and no sandbox runner.
  - Built: `tables::ports::*`, each under the notion that reads its answer: `checkin.sure_model`, `checkin.notifier`,
    `memory.index.embedder`, `replica.path`, `gate.sandbox_runner`. The form names are mine.
  - Need G23, run J1: the runner's part is no longer a trial. `gate.sandbox_runner` is the contract's one declaration
    (`core_pack_api::runner::port_decl`), and `Ports::runner` (`host::LocalRunner`) is the host's runner that the Gate
    fills it with (`call/nested/runner.rs`).
- **TRIAL[gate-g2-3]** The feed retention key.
  - The Store's notes say `feeds.retention` (today `feeds.retention.idle_secs`). That name is under no notion, so
    `validate` refuses it.
  - Built: `store.feed_retention_ms`, default 7 days (today's `FEED_RETENTION_SECS`), larger is stricter, strictest
    `i64::MAX` (an unreadable row keeps the feed), at the vault and a machine.
- **TRIAL[gate-g2-4]** What a restore does with Scope's and Secret's rows.
  - `ScopeKind` and `KindOfRow` cannot say. Built: `OverLive::Live` for both.
  - For Scope's rosters, this follows the reasoning of Grant's authority rows (VA-8, OP-2). For Secret's custody it
    follows SE-4: "stays masked … also after a restore". The default `Content` would bring back a custody row that was
    taken back.
- **TRIAL[gate-g2-5]** The role table's key. Grant gives `KEY_ROLE_TABLE` and `default_role_table()` and no
  `KeyDecl`. Built as Setting's notes ask: `SubsetPerEntryIsStricter`, the presets as the default, `Map{}` as the
  strictest, at the vault only.
- **TRIAL[gate-g2-6]** Purposes.
  - "Every `typed_id!` has one" holds, but the lists do not: see "How well the one convention held".
  - `vault.overlay` and `setting.vault_place` are private constants. The Gate cannot name them, so
    `check_purposes_distinct` does not check them.
  - A pack's purposes are names and are checked by the register of purposes, not by Fingerprint's check (pack-4).
- **TRIAL[gate-g2-7]** Kinds of signed act.
  - `Declaration` and `Tables` have no place for them (DESIGN.md 4.2 lists none, and a pack body can never ask for a
    signed act).
  - Built: `act_kinds()`, a register of their own beside the tables. They are not in the core's content hash, so a
    catalogue row does not pin them.
- **TRIAL[gate-g2-8]** PK-5 in `core_pack::open_tables`. It leaves out an installed declaration that fails alone or
  clashes. But a reference that does not resolve (an effect, a port, a key, a value for an unknown key) refuses the
  WHOLE open, because references are checked only at `close` (tested: `pk_5_..._names_what_nobody_declares`).
  - Built: each installed declaration is tried first, with the build and those already taken, until a pass takes no
    more. Packs that refer to each other's ports in any name order are both taken. The cost is one `put_together` per
    installed pack per pass.
- **TRIAL[gate-g2-9]** Bodies that are not compiled. DESIGN.md 4.5 says the host lists its sandboxed and organ bodies,
  but `build_verb_table` is handed only compiled bodies. A sandboxed or organ pack's verbs are `NotHere`; they get a
  body once the sandbox runner (gate-g2-2) or the organ host is built.
- **Also, not marked in the code:**
  - **The declaration in force for a compiled pack.** It is the build's declaration (Pack's `open_tables` does the
    same). When the vault's pin is another version, `here` says `PassedOn`, and the verbs listed as `NotHere` are those
    of the build's version, not of the pinned one.
  - **Kinds of older versions.** Only the pin in force gives its kinds. A kind that an upgrade dropped is not in the
    table of kinds while its rows remain (PK-1 across versions; Pack's `held`).
  - **PK-7 at `open`.** `build_tables` takes catalogue rows as they are. A row that is not proved by its install act
    should be inert, and that needs the log (G4/G6: `core_pack::check_proof` with the folded install acts).

## Open questions and choices marked

- `OPEN[S1-Q3]` (the lead's, on `VerbBody::Pack`).
- `CHOICE[C61]`: a pack that is off or removed keeps its declaration in the tables while its rows may remain.
- `CHOICE[C76]`: pins that stand apart with none both saw put nothing of the pack in force.

## Invariants not tested here

- **PK-4 for jobs.** Tested only as far as `jobs_for_schedule`; that a due row of an inactive pack is not claimed is
  G7's `tick`.
- **PK-5 at install while the vault runs.** That is `core_pack::check_install`, called by the install verb, not here.
- **PK-1.** That rows are carried, exported and erased is the Store's and Replica's; here only that the kinds stay in the
  table.
- **"Built again from the marker".** Rebuilding after `pack.rebuild_verb_table` is G6's and G7's: they call
  `build_tables` and `build_verb_table` again.

## Lifted

Nothing. The engine's feed retention default (7 days, `crates/oneiron-records/src/feeds/mod.rs` `FEED_RETENTION_SECS`)
is quoted, not lifted.

## For the lead

- **`core_body` builders (A, B).**
  - Write verbs must name an effect from `tables::effects` (or a guarded one in `core_checkin::effects`).
  - A verb of Pack's (`pack.install`, …) must be given in exactly the form `core_pack::declaration_part()` gives it, or
    the core declares it twice.
  - Each class must be one of `core_checkin::classes`.
  - Every verb the core declares needs a body in `core_body::all()`, Pack's seven included.
- **G6 (`open`).**
  - Call `check_core(&decls)` first, where `decls` are the declarations of `core_body::all()`. Then
    `open_tables_from(&core, compiled, &snapshot)`, then `WriteHandle::set_kinds(kinds_for_store(&tables))`, then
    `build_verb_table`.
  - Report `left_out`, `unreadable`, `no_pin_in_force`.
  - Handle `CoreRow::Other`: Pack needs a move for it (see the hash point).
  - Filter catalogue rows by PK-7.
- **G3.** `VerbTable::by_power`, `of_pack` and `runs_here` are there. The class of Pack's seven verbs does not name a
  Check-in class.
- **G4.** `act_kinds()` gives the notion that folds each kind.
- **Pack.**
  - Fix the class name in `declaration_part()` (`checkin.class.reversible_work`).
  - Let `open_tables` leave out an installed declaration whose references do not resolve (gate-g2-8 is a wrapper
    around it).
  - Add a move for the core's own row at a new build.
  - Consider items for kinds of signed act and work markers.
- **People.** Its due rows need a job that some notion declares (People cannot name `JobDecl`).
- **Store.** A compaction threshold key needs a default with a carrier before it can be declared.
- **Vault, Setting.** Make `vault.overlay` and `setting.vault_place` reachable, or list them in a `purposes()`.
- **`types::Ports`.** It lacks the path between machines (gate-g2-2); the runner of guests is `Ports::runner` (need G23).
- **Outside crates added:** none.

## Size

- `src/tables.rs`: 1,103 lines, 687 of code and 416 of tests. `src/verbs.rs`: 302 lines, 163 of code and 139 of
  tests.
- Last `nice -n 10 cargo check -p core-gate` after a touch: 0.3 s (the first build of the lower crates and the tests took
  26 s). Last `nice -n 10 cargo test -p core-gate` after a touch: 0.9 s; 27 tests run in 0.09 s.
