# core-setting: notes of the builder (notion 9, Setting)

Check after a warm one-line edit: 0.41 s. Tests (`cargo test -p core-setting`): 0.93 s. Lines of Rust: 4,015 (code 2,670 outside `tests.rs`, tests 1,345). From `tools/crate_seconds.sh core-setting` on a shared 32-thread host, 4 jobs; the same edit across the workspace 2.14 s.

## The core wave, run 4 (brief 10; fixed form `id | kind | weight | one line`)

B10s4-1 | FAULT | heavy | Two writes of a key with no order at the vault that both replaced a clear lost their conflict row: the heads' last common value was "nothing", so the read gave no row and fell to the default. `agreed` now reads a common "nothing" as it reads no common value: at the vault the key's strictest, standing `Conflict`. A conflict is kept whatever its heads last agreed on.
B10s4-2 | FAULT | medium | The ordered read (`resolve`) took the standing of the deciding row only, so a row in conflict, or a stored value whose standing says it cannot be read, was hidden by a healthy row elsewhere in the chain. The read's standing is now the worst of the rows that take part (`SlotStanding::worse`): every row for a key with an order, the deciding rank for a key with none; a stored value marked unreadable reads as unreadable (`read_slot`), so the key's strictest is in force.
B10s4-3 | CONTRACT-GAP | medium | Card T30, "absent": `Value::Absent` and `KeyDecl.absent: Option<AbsentEnd>` (core-decls, the seam handed by name; added last, no older byte moves). The absent value stands at the end of the order its key declares (`meet_of`, `no_wider_of`, `direction_of`; every read, fold, rule and change of a key goes through them); a key that declares none refuses it (`value_fits`). Line's "no cap" is a key whose absent end is `Loosest`.
B10s4-4 | CONTRACT-GAP | light | `read_default` is public: the Gate's role table can read the accepted default through it in place of its own `value_fits` check (`TRIAL[join-setting-default]` in core-gate-read).
B10s4-5 | FAULT | medium | A repair across keys that moved nothing more returned as if every rule held; two sources whose strictest is "on" stayed both on. The rules are now checked again at the end, and a rule its keys' strictest values still break refuses the read, naming the rule (`setting.declaration_invalid`).
B10s4-6 | CONTRACT-GAP | light | The Gate hands an act's ancestry to `SettingFold` as a value, `SettingHanded.ancestors: &BTreeSet<Id>` (at least every held move of a mark among the act's ancestors), not a callback; `SettingPart::mark_among` takes the set.
B10s4-7 | OPEN | medium | A slot BELOW the vault (a person's, a machine's) whose heads conflict and share no earlier value, or share only a clear, reads the empty slot: no row of its own, so the read walks on to the value above, the one both heads replaced. The design names no reading for this case (draft.md, chapter "Every notion's states", Setting: "Settled, pending, held, conflict ... Unreadable reads as the strictest"; ARCH-0086 1.6 names the last common value only), so what is built stays; the question for the design: does such a conflict read the key's strictest at its own place, as the vault's does, or the value above?

## The core wave, run 3 (brief 10; fixed form `id | kind | weight | one line`)

B10s3-1 | FAULT | heavy | A conflict in a slot whose heads share no earlier value read as the empty slot, so the projection wrote no row and the read fell to the default (a cap switched on twice read as no cap). `agreed` now gives the key's strictest at the vault's slot: the row stays, its standing reads `Conflict`. Below the vault such a conflict still gives the empty slot, so the read walks on to the value above, which both heads replaced (Machine's test `machine_14_*` holds that).
B10s3-2 | CONTRACT-GAP | medium | A risky key with no order stands relaxed only by its mark: `relaxation` reads no value of such a key as looser. A change of its value is `Direction::Changed` in the list of changes (`value_change`); the Gate judges `Changed` as it judges `CannotCompare` (`is_loose`).
B10s3-3 | CONTRACT-GAP | medium | Card T30: a rule across keys is core-decls' form (`AcrossKeys`, `RuleAcrossKeys`; the keys it reads are data); its repair is a rule here (`AcrossKeysRules`). `values_under_rules` judges the rules again against the repaired values until none moves a value (A <= B <= C with 8, 10, 5 reads 5, 5, 5); past a bound every key of a broken rule reads its strictest.
B10s3-4 | CROSS-NOTION | heavy | Card T2 (a Setting is never an end): a write is judged against each key's mark among the act's own ancestors (`SettingPart::mark_among`), never against a move of the mark made at the same moment elsewhere, so the order of the fold changes nothing. The Gate hands the ancestry as `SettingHanded.ancestor`. A move of a mark saw the held moves of its key among its ancestors; `MarkMove` no longer carries a `seen` list of its own (no act of that kind was ever wired).
B10s3-5 | CONTRACT-GAP | light | Who accepts a pack's default is judged from the mark as a value (`may_accept_default`); the acceptance's batch expects the mark's row it was judged on.
B10s3-6 | CONTRACT-GAP | light | `purposes()` lists the purposes of the ids Setting fingerprints (`setting.change`, `setting.vault_place`), for the Gate's list.
B10s3-7 | TYPE-GAP | medium | Card T30, "absent" (no cap): not built. It needs a value or a declared end that `Value` and `KeyDecl` (core-decls) do not have; the old code declared which end an absent part stands at (`AbsentEnd::{Loosest, Strictest}` in `crates/oneiron-setting-contract/src/order.rs`).

## The core wave, run 2 (brief 10; fixed form `id | kind | weight | one line`)

B10s2-1 | CONTRACT-GAP | medium | Card T28, the family of keys: `PlaceKind::Item` (core-decls), `SettingPlace::Item(Id)` and `ReadAt.item`; an item's row sits at `Location::Vault` and meets the vault's row as a machine's does; on the walk an item is narrowest (TRIAL[setting-3], re-argued).
B10s2-2 | CONTRACT-GAP | heavy | The Owner's move of a mark in a rooted vault is a signed act, `setting.move_mark` with `MarkMove { key, to }` (run 3: the moves it saw are its ancestry, B10s3-4); Setting's one fold rule `SettingFold` implements `core_rows::act::FoldRule` over `ActParts` for every kind of `ACT_KINDS`; two Owners' moves that did not see each other read risky. The mark's row is a view of the fold (stays on one machine). TRIAL[setting-10] retired.
B10s2-3 | CONTRACT-GAP | medium | `relaxed_risky` (the read, in `read.rs`) is a read over `relaxation(decl, mark, value)`, a classification from values alone.
B10s2-4 | CROSS-NOTION | medium | `may_change` names the first Grant by id among those that name the key, whatever order they are handed in (old FIX 8268).
B10s2-5 | CONTRACT-GAP | medium | The list of changes (draft.md chapter 2, item 4): `ChangeRow { key, of: ChangeOf, under }` in `setting.change`; who and when are the commit's stamp; `record_change` adds it to the change's own batch, keyed by what it changes, from which row and to what. `move_mark` writes its own; the Gate adds it to a `set` or `clear`.
B10s2-6 | CONTRACT-GAP | medium | A pack's proposed default (`setting.proposed`) waits until the Owner, or a pack-trust Grant with `setting.default.normal` or `setting.default.risky` for the key's mark in force, accepts it; accepting writes the accepted default alone, never the vault's own row; a default that moved since the proposal refuses it. The old pack door, layer read and loosen-every-default door are not brought (DROP).
B10s2-7 | CONTRACT-GAP | light | A value fitted from runs (`setting.fit`, a cache that stays on one machine) is kept per slot, keyed as the slot's value row, so a project's fit is its own; a fit with no runs is no fit; it never widens the value in force.
B10s2-8 | TYPE-GAP | medium | Card T30: "class" is the mark; "a key's power" is the mark read key by key in Setting's fold (`SettingFold`: a risky key counts in full for the Owner or under his Grant that names it, a proposal for anyone else); "a rule across keys" is built against a local form (`AcrossKeys`, a local stand-in (in core-decls since run 3, B10s3-3)): a broken combination reads as its repair, the strictest; "absent" (no cap) has no form, since `Value` is a seam (asked of the lead).
B10s2-9 | CONTRACT-GAP | light | SG14: `crossing(decl, bound, observed)`: a key whose default refuses no work, or names no carrier, is advisory: its crossing is reported and refuses nothing.
B10s2-10 | SILENT | light | Meter places (named, not built): `value_in_force` (reads per act, rows walked); `relaxed_risky` (keys scanned per taint line); `SettingFold::fold_act` (acts folded per slot and per mark); `record_change` (entries per commit); `fitted_value` (fits used against the value in force).

## The core wave, run 1 (brief 10; fixed form `id | kind | weight | one line`)

B10-1 | CONTRACT-GAP | heavy | The ONE mark of a key, risky or normal, is `KeyDecl.set_by` (`SetBy`, core-decls; the catalogue's `set_by` class): left out of the bytes when normal, so older declarations keep their bytes and pins.
B10-2 | CROSS-NOTION | heavy | Who may change a key: `may_change(key, mark, &Caller)`, values in (is the caller the Owner; the standing Grants of the Owner's that name keys, fetched by the Gate), a verdict out (`Ordinary`, `Owner`, `UnderOwnerGrant`), else `setting.risky_needs_owner` naming the key.
B10-3 | CONTRACT-GAP | heavy | The Owner moves the mark, both ways, with `move_mark`: one row of `setting.mark` (an entry in the list of changes); a move to the mark in force writes nothing (SG17); an unreadable mark row reads risky (SG-2).
B10-4 | CONTRACT-GAP | heavy | `relaxed_risky` lists every key declared risky whose mark is now normal or whose value in force at the vault is looser than its declared default (or cannot be compared with it): the taint line reads it; a normal key's change is only its row.
B10-5 | SILENT | medium | `may_change` does not look at the direction: the ruling says a risky key is "changed only by" the Owner or under his Grant, so a tightening by anyone else is refused too.
B10-6 | TYPE-GAP | medium | `TRIAL[setting-10]`: the mark row travels as a row, like the accepted defaults (`TRIAL[setting-9]`); in a rooted vault the Owner's move should be his signed act, folded as a `sync: vault` key's. Not built.
B10-7 | CONTRACT-GAP | medium | Card T28, one value per line: the family of keys is a place kind, as "one value per machine" already is (`PlaceKind::Machine`); a line needs `PlaceKind::Item` and `SettingPlace::Item(Id)` with `ReadAt.item`, its row meeting the vault's. A seam (core-decls), asked of the lead; not built.
B10-8 | CONTRACT-GAP | medium | Card T5: `SettingPlace::location` gives `Location::Vault` for the vault's, a person's and a machine's row; `store_place` still hands the Store a stand-in world because a `Draft` takes a `Place` (`TRIAL[setting-2]`, asked of the lead).
B10-9 | CONTRACT-GAP | light | Card T30, "a key's class": answered by the mark. "A rule across keys", "absent" and "a key's power" stay open.
B10-10 | CONTRACT-GAP | light | Undo send (draft.md `PQ6`): `undo_send_window_key()`, `gate.undo_send_window_ms`, a longer window is stricter, 0 (off) is both the default and the strictest (`CHOICE[PQ6]`). The Gate's key table adds it.
B10-11 | FAULT | light | SG12: a set value (`SubsetIsStricter`, `SupersetIsStricter`, each entry of `SubsetPerEntryIsStricter`) holding an entry twice did not fit-check; it now reads `setting.wrong_type`, and no length is refused.
B10-12 | DOCS-DIFFER | light | The test `a_declaration_is_data_that_a_pack_holds` round-trips a `KeyDecl` in the stored form v1 (`core_rows::form`), not positional postcard, which cannot leave the mark out.
B10-13 | SILENT | light | COPY of `crates/oneiron-setting-contract/src/order.rs` not brought: `compare.rs` already is the one place of "the stricter of two" (a14), written over `Value`; a second copy would be two places. SG13, SG12 and SG17 are held by property tests in `tests.rs`.
B10-14 | SILENT | light | Meter places (named, not built): `value_in_force` (reads per act, rows walked), `relaxed_risky` (keys scanned per taint line), `fold_act` (acts folded per slot).

## Built

- **The declaration of a key** (`key.rs`, handle D3): `KeyDecl` with name, `ValueType`, default, the declared strictest
  value, the places (`PlaceKind`: vault, project, person, machine), the `CompareRule`, `Restore` (live, content), `Sync`
  (vault, install), the ONE hook as data (`ChangeHook`: the jobs armed again and the kinds of wait cleared, names only), and
  `RefusesWork { bound: cap|count|expiry, carrier }`. It is serde data, so Pack can hold it. `KeyTable::build` puts the
  table together through a `RegisterBuilder` and refuses: a key declared twice (`setting.declared_twice`, both owners
  named); a default that refuses work and names no carrier, or a carrier with empty text (`setting.default_without_carrier`);
  a declaration that does not hold together (`setting.declaration_invalid`: no place, a rule that does not take the type, a
  default or strictest value of another type or shape, a strictest value wider than the default).
- **The compare rules** (`compare.rs`): a closed list of eight: smaller, larger, false, true, subset, superset is stricter,
  subset entry by entry (for a Map of Lists), and not comparable. `meet`, `no_wider`, `direction` (tightens, loosens, same,
  cannot compare; "cannot tell" counts as loose). The meets are tested for the three laws.
- **The rows** (`row.rs`): `setting.value` (a value of a key at a place: `ValueRow`), `setting.default` (the default the
  vault accepted, one row per key) and `setting.accepted` (the one list of keys whose default was accepted, which tells a
  key new in a build from a lost default). Moves that answer with a `Batch`: `set`, `clear`, `accept_default`,
  `first_commit` (one row per declared key with its default, every row expected absent), `keys_new_in_build` (the defaults
  of keys new in this build; a lost default is never written again; a lost list writes nothing). Every write expects its row
  as the view saw it, so a change judged on an old moment is refused (`store.stale`). `slot_of_row_key` reads the slot
  back from a feed entry's key: a change reaches a pack as a feed entry, nothing more is built for it.
- **Kinds** (`kinds()`): two kinds of value row in one table, one per restore class, both staying on one machine (a view of
  the fold in a rooted vault; the one machine with no root; a machine's own choice for `sync: install`); the default and
  the accepted list travel. A kind has one restore class and one travel class, while the design declares them per key: so
  the restore class picks the kind, and the sync class decides whether a key is ever a signed act.
- **The value in force** (`read.rs`, `value_in_force`): one view, one `ReadAt` (the `ParentChain` handed in, the person,
  the machine). A key with a meet: the start is the vault's row else the accepted default, and every row below meets it
  along every parent line (two parents tested, and the order the Gate lists them in changes nothing). A key with no order:
  the narrowest row decides, else the vault's row, else the default. A missing row below the vault is no bound; at the vault
  it reads the accepted default; a lost or unreadable default reads the strictest; an unreadable row counts as the
  strictest (SG-2). The answer names its `Source` and the deciding row's standing.
- **The classification for the Gate** (`change.rs`): `classify_move`/`classify_change` (the row it leaves against the row
  it replaces, ARCH-0086 1.5's table: adding a row below the vault tightens, clearing one loosens even when it did not
  bind, the vault's row compares against the accepted default it stands in for, a key with no order has no safe move),
  `classify_default`/`classify_default_change` (a pack's changed default), and `relation` (own, child, own layer, other)
  from an `Actor` and `Kin` handed in. The Gate judges who may make which.
- **The signed slot** (`slot.rs`): `SLOT_LIFE` (step 3's table 1.7), `ACT_KINDS` (`setting.set`, `setting.batch`),
  `SettingActPayload` of `SlotWrite`s (slot in clear, value as its own bytes, the heads the act saw), `SettingPart` (every
  act on every slot, by id; the heads are the acts no other act saw), `fold_act`, `recount`, `counts_for` (ARCH-0086 1.6's
  table "What the act then counts for", from `ActProofs` handed in), `SettingPart::from_rows` (no root: the rows of this
  one machine are the state), `rooting_payload` (the one batch act the rooting install signs), and `projection` (the rows
  as the fold gives them). The read of a slot follows ARCH-0086 1.6 "The read of one slot": full gives its value, a safe
  move or a held head the stricter of its value and what it replaced, a proposal what it replaced; heads meet on a key with
  an order; on a key with no order differing heads conflict and the last value all of them descend from stays.
- **Invariants**: `INVARIANTS` holds SG-1 to SG-4; tests `sg_1_*` (two, with all six arrival orders), `sg_2_*` (five),
  `sg_3_*`, `sg_4_*`. 40 tests pass.

## Not built as designed

- **TRIAL[setting-1]** `fold_act` takes `SettingAct { id, kind, payload }`, not `&core_vault::SignedAct`. ARCHITECTURE.md
  gives the signature with a `SignedAct`; Setting's manifest (step 2, 4.2: Scope, Store, Register) does not lean on Vault.
  The Gate makes it: `SettingAct { id: act.id().id(), kind: &act.body.kind, payload: &act.body.payload }`.
- **TRIAL[setting-2]** A Setting row's `core_scope::Place` is a stand-in. The Store wants a four-axis Place on every row;
  DESIGN.md 3.8's places are the vault, a project, a person, a machine, and Scope has no axis for three of them. Built: a
  fixed stand-in world for the vault, the project axis for a project, nothing for a person or a machine. Nothing in
  Setting reads it back; the slot is in the row's key.
- **TRIAL[setting-3]** The order of places on the walk. ARCH-0086 1.2 builds "the scope chain ... narrowest first"; nothing
  says whether a person's row is narrower than a project's, or where a machine's sits. It matters only for a key with no
  order (a meet has no order). Built: machine, person, projects by distance, vault.
- **TRIAL[setting-4]** A `ParentChain` holds four-axis Places; Setting reads only the project axis of each ancestor, at its
  smallest distance. An ancestor whose project axis is `Whole` adds nothing.
- **setting-5 (resolved in run 3)** Two parents at the same distance that disagree, on a key with no order, read the
  strictest with `Source::Conflict`, as a conflict in a slot whose heads share no earlier value now reads.
- **TRIAL[setting-6]** A rule for a Map. The brief's closed set (smaller, larger, false, subset, not comparable) has none;
  ARCH-0093 gives `grant.role_scope` the order `each`. Built `SubsetPerEntryIsStricter` for the shape the fixed `Value`
  names (a Map of Lists of powers): entry by entry a subset is stricter, an absent role permits nothing, so a new role is a
  widening. Also added, from ARCH-0086 1.5: true is stricter, superset is stricter. Not built: `chain`, `each` over a
  struct, `custom`.
- **TRIAL[setting-7]** Step 3's table 1.7 names only the moves OUT of each state. The fold also needs the moves INTO them:
  the first act on a slot, an act that did not see every head, and a proof that ends after the act (a revoke or a lapse that
  did not see it lowers what the act counts for, by ARCH-0086 1.6 "Which power"). Added as rows (from Empty by
  `ReplaceSeen`; `ArriveConcurrent` and `Recount` from every state). Three more points of the table: "unreadable" is "not a
  standing of its own" yet has a move out, so it is a state here; a slot whose heads count as safe moves (a subject on its
  own row) fits no state ("settled" needs every head in full), and is read as `Settled`; and when several apply, the
  standing is the first of unreadable, conflict, pending, held, settled. Plainly: the standing is a function of the heads,
  not of a sequence of moves, so the table forbids little (nothing returns to Empty; an act that saw every head never ends
  in Conflict).
- **TRIAL[setting-8]** The rooting batch act signs an unreadable row as the key's strictest value, the value it reads as. The
  design says the rooting "signs one batch act for the rows it holds"; an unreadable row has no value to sign, and leaving
  it out would let the projection delete it, which loosens.
- **TRIAL[setting-9]** The accepted defaults travel as rows. ARCH-0086 1.6 ("Packs across machines") carries the default
  layer as one signed head act per pack, proved by its table's digest. Not built; a joining machine gets the default rows
  by `receive`.

### The four trial points of the brief

- **A rule across several keys has no declared form.** Every key is set, read and folded alone; a batch act is "one act" but
  each row is counted in its own slot. What breaks: (1) a rule such as "one source per calendar system" holds only where the
  pack's body runs its hook before the set. Two machines that each switch on a different source make two acts on two slots;
  each is valid, no slot sees both, and every machine folds both in (C77): the vault holds two sources and only a machine
  with the pack's body notices. (2) A batch over rows of several keys can land in part: in `fold_act` an agent's batch over
  its own row and a vault row lands the first and proposes the second. (3) The projection writes each slot when its own
  heads settle, so a reader can see one key changed and its partner not yet. Nothing in the core can hold the pair back or
  read a broken combination as the strictest. Since runs 2 and 3 it reads one: the rules have a declared form in
  core-decls and `values_under_rules` reads a broken combination as its repair (B10s3-3); the Gate's join reads with it.
- **"Strictest along a chain" with two parents.** Well defined for a key with a meet: the meet is the same in any order and
  grouping, so the value is the meet of every row on every parent line (tested, and the Gate's listing order does not
  matter). Not defined for a key with no order: "the narrowest row decides" has no answer for two parents at one distance
  (built: the strictest, as a slot's conflict with no common value), and at two distances the nearer decides although the farther line is as much a
  parent. ARCH-0086 1.5 itself says "I did not trace how today's chain reads that case".
- **The role table's compare rule.** In the brief's closed set it has none: it would be "not comparable", so every change of
  a role needs a holder and two concurrent acts conflict. The accepted page says `each` (ARCH-0093, the class key table).
  The page's value per role is a scope over six axes; the fixed `Value`'s comment says a list of power names. Built for the
  latter (TRIAL[setting-6]); its strictest is the empty Map: no role holds a power, which is the page's "Bottom: the mint is
  refused".
- **"Unreadable reads as the strictest" on a key with no order.** No rule says which value is strictest, so "the strictest"
  is a value the declaration names by hand, and nothing can check it: for a key with a meet the table checks that it is no
  wider than the default; for a key with no order it checks only its type. A consumer that does not treat that value as a
  refusal fails open. It also binds less: with no meet, an unreadable row counts only when it is the deciding (narrowest)
  row; a wider unreadable row under a readable narrower one changes nothing. A safer form would be an answer "refuse the
  work" instead of a value, which `InForce` cannot carry today.

## Open questions and choices marked

- `CHOICE[C13]` (step 3 #23): a stored choice has no table of states; only a signed slot has a standing.
- `CHOICE[C72]` (step 2 #30): D3 declares only the accepted page's one hook, as data.
- `CHOICE[C77]` (step 3 #12): a signed Setting of a pack's key is counted by the core's rule on every machine.
- No OPEN mark: none of S1-Q1 to S3-Q2 or step 0's points changes what this crate does.

## Invariants not tested here

- **SG-1**, in full: "the same inputs of their own that the page names" (sequence floors, holds, refused Grant rows, the
  build, the clock) reach Setting as `ActProofs` made by the authority fold at the Gate (Grant, People, Machine). Tested
  here: given the same proofs, the part and the read do not depend on the order the acts arrived in. That the same log gives
  the same proofs is the Gate's and Grant's to show.
- **SG-3**, in full: that the Gate judges a whole act on one view. Tested here: a read keeps its view's moment, and a set
  judged on an old moment is refused when its row moved.
- **SG-4**, in full: that the Gate writes the hook's due rows and clears the waits in the commit of the change and runs no
  pack code there. Tested here: the hook is plain data, and `set` answers with Setting's own row only.

## Lifted

- No code was copied. The set meets (intersection and union in sorted, repeat-free form) and the three law tests follow
  `crates/oneiron-setting-contract/src/order.rs` (lines 202-253 and its law tests), written again over `Value`. The walk
  follows ARCH-0086 1.5 "The read" and the slot read 1.6 "The read of one slot"; `decide.rs` was not lifted, because its
  rows are preloaded with pins and fits that this design does not have.

## For the lead

- Setting needs no change in another crate to work. What the Gate must do with it: write `first_commit` on an empty store;
  run `keys_new_in_build` at every later open (on `setting.accepted_list_lost` the vault still opens and nothing is written
  again); apply `KeyDecl::on_change` in the commit of every change of a value in force, including a projection and an
  arriving act; judge every set with `classify_change` before applying `set`/`clear`; in a rooted vault for a `sync: vault`
  key, sign `setting.set` or `setting.batch`, `fold_act`, and apply `projection` in the same commit; with no root, hand
  `SettingPart::from_rows`; at the rooting, sign `rooting_payload` as `setting.batch`. The Gate also checks that each
  write's `seen` names the slot's live acts at the act's parents (the frame's ancestry); Setting trusts the signed `seen`.
- `Value::Absent` (run 4): ARCH-0086 1.5, "An absent optional value is an end of the order, and the key says which" ("no
  cap" is the loosest cap); the key says which with `KeyDecl.absent`.
- Fixed item `Value`, its comment on `grant.role_scope`: the accepted page holds a six-axis scope per role, not a list of
  powers. Grant should declare the key with `CompareRule::SubsetPerEntryIsStricter`, its presets as the default, and
  `Map{}` as the strictest.
- `core_scope::Place` cannot say the vault, a person or a machine (TRIAL[setting-2]); the `ParentChain` is read by its
  project axis only (TRIAL[setting-4]).
- Setting's manifest has no `core-vault` (TRIAL[setting-1]). Vault stands above Setting, so adding it would keep the order;
  step 2's list of leans for Setting leaves it out.
- Schedule: the names in `ChangeHook::jobs_armed_again` are Schedule's job names. Run: `waits_cleared` names Run's kinds of
  wait. Pack: holds `KeyDecl` as data and calls `check_pack_install` at an install while the vault runs.
- No outside crate was added.

## Left to build

From ARCH-0086, not in this task: pins (`mode: Pin`), items (a key that is a family), `born`, `quorum`, `learned`,
`act`/`read_by` (the Grant and Check-in side of a key; `set_by` is built as the mark), a value that travels beside its act (free text, over
4 KiB), the pack's head act with its table digest, the change stream with a direction per change, a move that carries its
settings, the `Seeded` source, the `chain`/`each`/`custom` orders, and the read of a restored copy that has not joined.
A proposal on an empty slot writes no row, so its `Pending` standing is seen in `SettingPart` only, not in a row.

## Size

- Code: 1,909 lines (`src/*.rs` without tests). Tests: 788 lines (`src/tests.rs` and the tests of `compare.rs`).
- Last `nice -n 10 cargo check -p core-setting`: 0.5 s (the first, with every dependency, 9.0 s).
- Last `nice -n 10 cargo test -p core-setting`: 1.1 s (the first 7.2 s); 40 tests.
