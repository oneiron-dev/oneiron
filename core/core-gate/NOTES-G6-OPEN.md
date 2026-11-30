# core-gate, module G6-open: `Gate::open`, the first commit, the starts

Builder: Claude Opus 5.5, Sun 29 Nov 2026, wave 4. Copy: `build/w4/g6-open/core`.

Files:
- `src/open.rs`: the seam, the order of `open`, `rebuild_tables`, the Gate's local row, `open_report`;
- `src/open/first_commit.rs`: the first commit, row by row;
- `src/open/rooting.rs`: the rooting commit of starts A and B, and `Gate::root` later;
- `src/open/overlay.rs`: a view with the earlier parts of one commit laid over it;
- `src/open/tests.rs`: the tests;
- `src/tables.rs`: the joins into the core's own declaration (G2's file; everything it had is kept).

## Built

- **The core's own declaration is complete** (`tables::core_decl() -> Result<Declaration, Refusal>`, checked by
  `check_core`, no argument). It is G2's 19 parts with these joins:
  - the 104 verbs of `core_body::all()`; Pack's seven are taken once, in Pack's form;
  - the effects of part A (`effects()`, 6) and part B (`effect_decls()`, 11), declared with the verbs;
  - the words of every Gate module, in `tables::gate_word_lists()`: the lead's, `commit` (G5), `fold` (G4), `judge` (G3),
    part A, part B, `open`. `gate_words()` joins them, and a word two modules declare counts once;
  - three receipt words: `gate.first_commit`, `gate.rooting`, `gate.open`;
  - the purposes: the lead's `PURPOSE_BOOT`, G3's four (`gate.shown_row`, `gate.pack_holder`, `gate.effect`,
    `gate.destination`), G5's `gate.request`, part A's `gate.room_id` and `gate.thread_id`, and open's six. They are also
    in `core_purposes()`, so Fingerprint's check covers them.
  - Already in G2's parts and kept: the nine guarded effects, declared once from `core_checkin::GuardedEffect::ALL`; the key
    `grant.role_scope`; Machine's keys.
  - The counts (test `the_cores_own_declaration_is_complete_and_every_core_verb_has_its_body`):
    - 84 kinds of row; 104 verbs, 83 of them writes; 8 Setting keys; 4 jobs;
    - 476 words; 81 purposes; 42 effects, 9 of them guarded; 5 ports; 45 kinds of signed act;
    - 34,795 bytes canonical, hash `cd6e2161d361…`.
  - The test checks that the declaration validates, builds the tables alone, and gives every core verb its body in the
    table of verbs (104 = 104).
- **`Gate::open(args)`**, in the order of step 2's `open`:
  1. `core_decl()`.
  2. Secret's file key (`Keystore::file_key`). Then `Store::open(folder, key, FORMAT_STAMP)`, or `Store::open_in_memory()`.
     The Store checks the writer lock and the format stamp; a second open of a folder is refused with
     `store.writer_locked` (tested).
  3. The catalogue rows go to `open_tables_from` (an installed pack that clashes is left out and the vault opens); then
     `build_verb_table` for the bodies handed in; the `Gate` value through `Gate::from_parts`; a boot number.
  4. On an empty store only: the first commit.
  5. `rebuild_with`: the tables and the table of verbs again from the catalogue as it is now; `commit::set_kinds`.
  6. `read_back`, which makes:
     - the folded state (`Folded::at_open`: from the log when the store holds a vault id, else from the rows);
     - the copy state (`core_replica::copies::copy_state`);
     - this machine (from the Gate's local row, else the storage id);
     - the key it signs with (the root's key if the keystore holds it, else this machine's own).
  7. On a store that was not empty: `upkeep`. Setting's `keys_new_in_build` (a lost accepted list writes nothing) and
     Schedule's `arm_jobs_in_force`, with the values in force at the vault. They go in ONE commit, verb `gate.open`, and only
     when they write something. A plain open writes no row (tested: same rows, same commit number).
  8. On an empty store with start A or B: `Gate::root`.
- **The first commit** (table below). One commit through the door (`commit_at`), not signed. Receipt number one has end
  `FirstCommit` and no Grant under it. Its actor is the first person, and the stamp's machine is the storage id. It is commit
  number 1: `set_kinds` lands as commit 2, with no row.
- **The rooting commit** (`rooting.rs`). Every act is signed by the root's key, each the child of the one before. The order
  is G4's:
  1. Vault's first act (`core_vault::start::start_a` or `start_b`);
  2. People's admissions;
  3. Grant's `FirstGrants`;
  4. in start A, the owner key's enrolment (bound in the same write) and the first recovery root;
  5. this machine's profile (`first_machine_draft`; class `Yours` in A, `Hosted` in B);
  6. Setting's batch act, when there are rows to sign.

  The acts are folded with `fold::fold_run`; every one must count, else nothing is written. Then `check_ways_remain` (VA-3).
  The keystore is saved before the commit that names its new keys.

  In start A, an Owner's seal of every project whose history was unsigned goes in the same commit (Project's notes,
  TRIAL[project-2]). Without it the fold's views leave the root project with no state in force (seen in a test before the
  seal was added). The commit also writes the Gate's local row with this machine's id.

  The commit's rows are stamped with the new machine's id. The receipt names the first person.
- **`Gate::root(start, times)`**: the same function over the rows a start-C vault holds. Every person the rows hold is
  admitted, and the Setting value rows are signed as one `setting.batch` act (tested: seven acts, the value in force after).
  Root refuses a start that roots nothing (`gate.start_roots_nothing`), a vault that has a root (`gate.already_rooted`), and
  a copy with no first person (`gate.no_first_person`).
- **`Start::Joining`**: the storage row only, never a first signed act. No local row and no first person. `root` refuses it.
- **`rebuild_tables(gate, times)`**: the tables and the table of verbs again from the catalogue as it is now, then
  `set_kinds`. Both are kept on the Gate. Tested over an install: a candidate's verbs do not run, and after its passed test
  and the rebuild the verb has `VerbBody::Pack`.
- **`Gate::open_report()`** (`pub`), computed again on each call because the Gate has no field for it. It gives:
  - the vault id, the storage id, joined, rooted, and how the store was made;
  - `CoreRow`;
  - the declarations left out, the unreadable rows, the packs with no pin in force;
  - the number of verbs.
- **The Gate's local row** (`gate.local`, it stays on one machine): `LocalRow { storage, made_with, account, machine }`.
- **Tests** (11 of this module, all pass; 149 in the crate, 2 ignored timing tests):
  - `va_12_start_c_opens_with_exactly_the_rows_of_the_first_commit_and_no_root`: the tables that hold rows are asserted
    one by one;
  - `va_1_start_a_roots_the_vault_in_one_commit_with_its_id_the_first_acts_fingerprint`: an Owner with the Owner role, the
    key bound, a recovery root, one machine `Yours`, every act counted, every verdict row stamped under the one rooting
    receipt;
  - `start_b_roots_on_our_hosts_key_and_the_first_person_holds_no_key`;
  - `st_1_a_second_open_of_the_same_folder_is_refused_with_the_stores_word`;
  - `va_9_a_vault_opened_again_folds_to_the_state_it_had_when_it_closed`: a folder, start A, close, open, then compare every
    part, the order, the Owners, the role table, the size of the table of verbs, the machine, the signing key and the rows;
  - `pk_4_a_compiled_pack_is_in_the_tables_and_its_verbs_are_inert_until_it_is_installed`;
  - `va_12_a_vault_of_start_c_rooted_later_stands_as_one_of_start_a`;
  - `va_12_the_rooting_signs_one_batch_act_for_the_setting_rows_the_one_machine_holds`;
  - `sg_2_a_later_open_under_a_build_with_a_new_key_writes_its_default_in_one_commit`;
  - `a_machine_that_joins_later_writes_only_its_storage_row_and_roots_nothing`;
  - in `tables.rs`, `the_cores_own_declaration_is_complete_and_every_core_verb_has_its_body`;
  - ignored: `open_cost_by_the_number_of_acts_in_the_log`.

## The first commit, row by row

| Line of step 2, 4.5 | Function that makes it | Did it fit |
|---|---|---|
| Store: a storage id of this copy | `core_store::storage_id_draft` | Yes. The id is the Gate's, from fresh bytes (gate-g6-1). |
| Pack: the core's own catalogue row | `core_pack::first_commit(&core, place)` | Yes. It also owes `pack.rebuild_verb_table`, though `open` builds the tables itself: `tick` rebuilds once for nothing. |
| Setting: one row per key at its accepted default, the role table among them | `core_setting::first_commit(&tables.keys)` | Yes: 8 default rows and the accepted list. The role table's `KeyDecl` is G2's (gate-g2-5). A compiled pack's keys are in the build's key table, so they get rows too. |
| People: the first person | `core_people::person::first_person` | Yes. The name is `OpenArgs::first_person`; the id is from fresh bytes; the kind is always human (gate-g6-7). |
| Grant: the default Grants | `core_grant::rows::first_commit` | The function fits. No default line is named anywhere (gate-g6-5). The "receipt id" seed is not known before the door (gate-g6-8). Grant's `People` part is made by hand, as Project's own first commit does. |
| Project: the root project, its board the first person, no lead | `core_project::moves::first_commit` | Yes. It also writes the entity's Memory index rows (4 tables). |
| Schedule: the due rows of the core's own jobs | `core_schedule::arm_jobs_in_force` | It fits and gives no row: the core's four jobs (three of Check-in's, one of Replica's) are deadlines that an ask or a retry arms. |
| Gate: receipt number one, the basis "first commit" | the commit door (`ReceiptEnd::FirstCommit`, no Grant under it) | Yes. |
| Gate: its local row (the brief's line; step 2 has none) | `open::local_batch` | The Gate's own. It also keeps start B's account (gate-g6-17). |

What a store holds after `open`, by table:

- **Start C**:
  - Gate: `gate.local` 1, `gate.receipt` 1;
  - Grant: `grant.grant` 1;
  - Memory: `memory.entity` 2 (the first person, the root project); the root project's index rows in
    `memory.index.row`, `.words.count`, `.words.document`, `.words.posting`;
  - Pack: `pack.catalogue` 1;
  - Project: `project.in_force` 1, `project.revision` 1, `project.root` 1;
  - Setting: `setting.accepted` 1, `setting.default` 8;
  - Store: `store.copy` 1.
- **Start A** adds:
  - Vault: `vault.act` 6, `vault.verdict` 6, `vault.head`, `vault.identity`, `vault.signer_seq`;
  - Machine: `machine.machine` 1;
  - a second `grant.grant` (the start-C row stays: Grant's `rewrite_rows` never deletes, as NOTES-G4 says), a second
    `project.revision` (the seal), and a second receipt.
- **Start B**: four acts (the first act, the admission, the first Grants, the hosted machine). It has no
  `project.in_force` (gate-g6-16).
- **A machine that joins**: `store.copy` 1 and `gate.receipt` 1.

## The three starts and a machine that joins later

| Step | Start A | Start B | Start C | Joining |
|---|---|---|---|---|
| the first act, its fingerprint the vault's id | `vault::start::start_a`, fits | `start_b`, fits | none | never |
| the first person bound to the key | `people::start::root_self_hosted` (enrolment, no possession, bound in the same write); order changed (gate-g6-11) | no key (`root_hosted`) | the row only | no person |
| the first recovery root | `set_recovery_root`, with a key made here (gate-g6-10) | none: it comes with the owner's first key (`first_owner_key_hosted`) | none | none |
| this machine's profile | `machine::pairing::first_machine_draft`, `Yours` | the same, `Hosted` | no profile; the storage id names it | none |
| the default Grants as a signed act | `FirstGrants`, signed by the root; it must come before the enrolment | the same | rows | none |
| the Settings that travel, one batch act | `setting::rooting_payload`; left out when empty (gate-g6-15) | the same | rows | none |
| the projects | the Owner seals each, in the same commit | nobody can seal (gate-g6-16) | unsigned birth counts | none |
| folded in the same commit | yes, one commit (gate-g6-14) | yes | from rows | from rows (empty) |

## Not built as designed

- **TRIAL[gate-g6-1]** Randomness.
  - The architecture says "Randomness is handed in too (only Secret makes keys)". `OpenArgs` holds none, and Secret's
    random draw is crate-private.
  - The storage id, the first person's id, the first act's nonce (VA-1) and the boot number need 32 bytes no one can
    foresee.
  - Built: `fresh_bytes(usage)`, the fingerprint of a piece sealed under `FileKey::generate()`. The sealed form carries a
    fresh 24-byte nonce under a fresh key.
  - A real mend: `Keystore::fresh_bytes()`, or a seed in `OpenArgs`.
- **TRIAL[gate-g6-2]** The file key.
  - `Keystore::file_key(store_id)` is kept by the store's id. The store's id is a row inside the store that the key opens.
  - Built: the key is asked under the id of the folder's absolute path, so a store moved to another folder no longer opens.
  - A real mend: a store id kept beside the store's files, outside the sealed journal, or a key by a name the host gives.
- **TRIAL[gate-g6-3]** The format stamp. The design does not say what a build's stamp is or when it changes. Built: one
  fixed line, `FORMAT_STAMP`, naming the core's version.
- **TRIAL[gate-g6-4]** The world of the first place.
  - No notion makes the first world. The second design makes it from the nonce, and Scope has no place for the whole vault.
  - Built: every row of the first commit and of the rooting sits at Vault's `log_place()`, which G4's views and part B's
    bodies already use (gate-g4-10, vault-7). Setting keeps its own private vault place.
- **TRIAL[gate-g6-5]** The engine's default Grants.
  - No notion and no design part lists them for a bare node; Grant takes them as an argument.
  - Built: none. The first commit's Grants are the first person's Owner Grant alone, and the build-table digest is the
    fingerprint of the empty list.
- **TRIAL[gate-g6-6]** A machine that joins later.
  - The door writes a receipt with every commit, so its first commit holds `gate.receipt` beside `store.copy`.
  - Replica's copies say a store a copy comes back into must hold only `store.copy` rows, else
    `replica.not_an_empty_place`: a restore into a joined-later store is refused.
- **TRIAL[gate-g6-7]** The first person's kind.
  - DESIGN.md ("What a bare node can do", item 1) lets the first Owner be a human or an agent. `OpenArgs` names none.
  - Built: always human.
- **TRIAL[gate-g6-8]** Grant's seed. `core_grant::rows::first_commit` seeds the first Grants' ids with "the receipt id".
  The door makes that id inside the commit, from the commit number, so no maker of a plan knows it. The first commit's call
  id seeds them instead.
- **TRIAL[gate-g6-9]** "Our host's key" in start B. The design names no source, and `Start::HostedFor` holds only the
  account. Built: made in the keystore handed in, which on our host is the host's own.
- **TRIAL[gate-g6-10]** The first recovery root's key. Step 2 says "the first way back in" and nothing of where its key is
  kept. Built: made in the same keystore as the owner's key. That is weak: a recovery root on the same disk as the key it
  recovers.
- **TRIAL[gate-g6-11]** The order of People's acts.
  - `root_self_hosted` gives the admissions, then the enrolment and the recovery root, "in the order the Gate folds them".
  - The enrolment's rule needs "the first person is an Owner", which only Grant's `FirstGrants` make true (People's and
    G4's notes).
  - Built: the Gate splits People's list after the admissions and puts Grant's act between.
- **TRIAL[gate-g6-12]** A start-C vault rooted later.
  - Grant's batch act (`FirstGrants`) holds only the first commit's Grants.
  - Grants given on the one machine since have no signed form at the rooting. They stay rows that the fold does not hold, so
    they stop counting once the vault is rooted.
  - "The Grant batch then names the current Grants" (second design D.6) cannot be built with Grant as it is.
- **TRIAL[gate-g6-13]** `core_vault::start::Chain::sign_next` encodes the payload it is handed. Every other notion hands
  its draft already encoded (`ActDraft { kind, payload: Vec<u8> }`). Built: the Gate frames the chain's bodies itself;
  Vault's `start_a`/`start_b` still make the first act.
- **TRIAL[gate-g6-14]** One commit for the rooting: answer to G5's point g5-1.
  - The rooting is one commit, but not through the door's own fold. The door folds each act of `plan.acts` on the snapshot
    before the commit, where the first act is not yet in the log, so every later act would be held aside for a missing
    parent.
  - Built: the acts are folded with `fold::fold_run` (chained on G4's overlay), and the plan carries their joined batch
    with `acts` empty. So the rooting's receipt lists no appended act (`Receipt.acts` is empty; `changed` names their keys).
  - The live folded state is set from the last step after the commit lands.
  - Mend: let the door take the `Vec<FoldStep>`, or fold `plan.acts` chained.
- **TRIAL[gate-g6-15]** Setting's batch act at the rooting.
  - Right after a first commit the Settings are accepted defaults (`setting.default`). `rooting_payload` signs only
    `setting.value` rows, and Setting refuses a batch act that writes nothing (`setting.act_unreadable`).
  - Built: the act is left out when it would be empty. Start A then has six acts: the first act, the admission, the first
    Grants, the enrolment, the recovery root, the profile. The second design's six have Setting's batch and no admission.
  - The accepted defaults are signed by no act at all. Whether a joining machine gets them as rows is Replica's.
- **TRIAL[gate-g6-16]** Projects in start B.
  - From the rooting on, an unsigned revision counts for nothing (TRIAL[project-2]), so the root project loses its state in
    force unless an Owner seals it.
  - A seal is signed by a person's key. In start B no key speaks for the first person, and our host's key speaks for nobody.
  - Built: no seal in start B. A hosted vault's projects serve no authority until the owner's first key seals them (tested).
- **TRIAL[gate-g6-17]** Start B's account. No lower notion keeps the account a hosted first person signs in with: People's
  person row holds a label, the first act's payload a nonce. Built: it is kept in the Gate's local row, on this machine only.
- **Also, not marked in the code:**
  - **PK-7 at `open`** (G2's ask) is not built. No notion keeps a rule for `pack.install`, so an install act counts for
    nothing in the fold. In start C an install is rows only. Nothing proves a catalogue row at open.
  - **`CoreRow::Other`** (a new build's core against the stored row) is reported by `open_report`, and the tables are the
    build's. No move of Pack's mends the row (G2).
  - **A rooting refused at `open`.** When start A or B's rooting fails, `open` returns the refusal; the first commit has
    landed, and the next open finds a start-C vault. The keys made for the failed rooting stay in the keystore.
  - **`public_places`** stays empty: no notion says which places are public (scope-7).

## The trial points asked for, plainly

- **Lines with no lower function, or a value with no named source.**
  - The default Grants (g6-5).
  - The world of the first place (g6-4).
  - Randomness for the ids and the nonce (g6-1).
  - The file key before the store is open (g6-2).
  - The format stamp (g6-3).
  - Our host's key (g6-9).
  - The recovery root's key (g6-10).
  - The first person's kind (g6-7); the name comes from `OpenArgs::first_person`.
  - Start B's account (g6-17).
  - The Grant seed (g6-8).
  - Every other line has its notion's function, and it was used.
- **Does "one commit" hold for the rooting?** Yes, the vault is rooted in exactly one commit: the commit number moves by
  one, and every verdict row carries the rooting receipt's id. But only by folding outside the door (g6-14), and the
  receipt does not list the acts.
- **Can start B be built with the frame as it is?** Yes, with three holes: our host's key comes from the keystore handed
  in (g6-9); the account has no notion (g6-17); projects cannot be sealed (g6-16). The four acts count:
  - Vault takes `RootedBy::OurHost`;
  - People admits with `Rooting::Hosted`;
  - Grant's first Grants are signed by the root;
  - Machine takes a `Hosted` machine signed by the root.

  The first person is the Owner with the Owner role and holds no key. Our host's key speaks for no person, and
  `check_ways_remain` passes. Who our host signed for stays open (people-11).
- **What `open` costs** (debug build, this machine, test `open_cost_by_the_number_of_acts_in_the_log`, run by hand). It
  folds the whole log from the first act on every open; there is no checkpoint (gate-g4-2).

  | Store | Log | `open` took |
  |---|---|---|
  | in memory, empty, start C | none | 54 ms |
  | in memory, empty, start A (with the rooting's fold) | 6 acts | 304 ms |
  | folder, reopen | 6 acts | 191 ms |
  | folder, reopen | 106 acts | 1.78 s |
  | folder, reopen | 406 acts | 6.62 s |

  That is about 16 ms per act in the debug build, mostly the signature checks the fold makes again for acts already
  checked when they were stored (G4's cost), and it grows with the log without bound. `core_decl()` takes 3 to 4 ms.

## Open questions and choices marked

- `CHOICE[C49]` at `Start`: three starts, the first commit's rows unsigned, the rooting one commit.
- `CHOICE[C25]` at the rooting's `check_ways_remain`.
- `OPEN[C-06]` at the first commit: the maker is written as the first person and made Owner by Grant's first Grants.
- Cited, not mine: TRIAL[project-2], TRIAL[secret-3], gate-g4-10.

## Invariants not tested here

- **VA-3** in a rooting that would leave no way to own: the check runs on every rooting, but no rooting the Gate can make
  fails it.
- **VA-9** across two machines (`receive` is G7's): tested here only as "the same log folds to the same state" at a reopen.
- **VA-10**: the rooting's acts and their verdicts and views land in one commit (tested). An act that arrives is G7's.
- **GA-1** for `open`'s commits: shown by the receipts. The rule is G5's.
- **PK-4 for jobs**: a compiled pack that is not installed arms no job at open (tested). Firing is `tick`'s.

## Lifted

Nothing from the engine clone. `open/overlay.rs` writes again the rule of G4's private overlay in `fold.rs` (`Work`):
expectations on rows an earlier part wrote are left out.

## For the lead

- **The commit door (G5)**: fold `plan.acts` chained, or take `Vec<FoldStep>`, so the rooting's receipt lists its acts
  (g6-14, g5-1). Write no receipt, or a receipt that Replica's empty place allows, for a joining copy's first commit (g6-6).
- **`OpenArgs`** (the lead's seam, unchanged here): it lacks
  - randomness, or a seed (g6-1);
  - the first person's kind (g6-7);
  - our host's key for start B (g6-9);
  - the recovery root's public key or kit for start A (g6-10);
  - the account's binding for People (g6-17).
- **The `Gate` value**: it has no field for what `open` learned (left out, unreadable, `CoreRow`). `open_report()`
  computes it again.
- **Merge**: join the words of `call.rs`, `tick.rs`, `effect.rs` and `receive.rs` into `tables::gate_word_lists()`. Their
  purposes go in `gate_purposes()` (G2's code), which `core_purposes()` reads.
- **`tick`**: call `open::rebuild_tables` on `pack.rebuild_verb_table` and clear the marker (the first commit already owes
  one).
- **`call`**: after a local commit on a start-C vault, make the parts from the rows again (D.6). `open` does it only at
  open and at the rooting.
- **Lower crates:**
  - Secret: a public draw of fresh bytes (g6-1); a file key found before the store opens (g6-2).
  - Vault: `Chain` for drafts already encoded (g6-13).
  - People: put Grant's act first in `root_self_hosted`'s order, or say the order (g6-11); keep the account of start B
    (g6-17).
  - Grant: a batch act of the Grants a one-machine vault holds (g6-12); a seed the maker knows (g6-8); the engine's default
    lines (g6-5).
  - Setting: an empty batch act, or `rooting_payload -> Option` (g6-15).
  - Project: a seal on a hosted vault with no owner key, or a root born signed (g6-16).
  - Scope: the place of the whole vault and of the first world (g6-4).
- **Words declared twice.** Part A and part B both declare `gate.actor_not_a_person`; the join keeps one.
- **Kinds declared twice.** Part A's `kinds()` are Scope's three kinds, which Scope's part already declares; they are not
  joined. G2's declare them with `OverLive::Live`, part A's with the default.
- **Outside crates added**: none.

## Size

- Code:
  - `open.rs`: 446 lines;
  - `open/first_commit.rs`: 118;
  - `open/rooting.rs`: 237;
  - `open/overlay.rs`: 74;
  - `tables.rs`: about 65 more lines of code.
- Tests:
  - `open/tests.rs`: 558 lines;
  - `tables.rs`: about 45 more lines of tests.
- Last `nice -n 10 cargo check -p core-gate` after a touch of `open.rs`: 2.8 s. Last `nice -n 10 cargo test -p core-gate`
  after a touch: 7.7 s, the tests 2.2 s (149 pass, 2 ignored).
- The ignored cost test takes 26 s.
