# core-project: notes of the builder (notion 12, Project)

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `admit_peer_delete`, `draft_resolution`, `tear_down`. A line below that names one tells how it was; the code stands in the history at 461504815.

Check after a one-line edit: 0.31 s. Tests (`cargo test -p core-project`, build and run): 2.10 s. Lines of Rust: 2,824 (tests 937, code 1,887). From `tools/crate_seconds.sh core-project` on a shared builder machine with 4 jobs, 1 Dec 2026 (run 3); not the measuring machine.

## Core wave, builder b13, runs 1 to 3 (1 Dec 2026)

One line per point: `id | kind | weight | one line`.

- rooting-proof | CHOICE | heavy | Start B: the root project's seal for the first Owner, who holds no key, is proved by People's first admission (`core_people::PeoplePart::first_admission()`, the act by which the rooting admitted the first person and the key that signed it), handed in with `Handed::admitted_first(Option<FirstAdmission>)`. The seal counts when it names no earlier seal, is signed by THAT key, for THAT person, who is still an Owner; the custody key of today plays no part (`fold::root_seals_for_owner`, `CHOICE[rooting-proof]`). The two faults of the earlier open mark are closed: (1) our host cannot seal again, since `moves::seal` refuses a seal that does not name every seal held, so after the rooting's seal no second seal names none; (2) a hand-over of the home does not change the first admission, so the first seal keeps counting and a seal by the new custody key does not (tests `tests::rooting::*`).
- T6 | CROSS-NOTION | medium | Resolved. The compare of places along a project's ancestry is Scope's (`core_scope::ancestry::{inside_along, meet_along}`); `Slice::fits_under` and `Slice::meet` call it, and a place of an unrelated project is not read along another project's chain. Project keeps the one walk of its graph (`graph::walk_up`), which gives Scope the chain (`chain_from_links`). `CHOICE[T6]` marks the walk.
- walk-order | ORDER | medium | The one walk has two orders: nearest first for the chain and depth first, last parent first, for the cycle check and the ancestors. The chain refuses in the base's order with the base's words: the projects reached are checked by id, and the first that fails (a missing link record, "a project on the chain has no link record", or a cycle) refuses (test `the_chain_refuses_nearest_first_a_cycle_before_a_missing_parent`, its condition changed in run 3; the name is kept). The slice in force is `Slice::meet_in_force` (what `read::effective_slice` calls on the slices in force): the ancestors whose slices name the chain's own project are met first, then the others, so the answer does not depend on the order of the walk. Scope's meet of three is not associative when a parent narrows to its child's place: own {A}, A at {C}, B at {B} gave {C} with A first and nothing with B first; now {C} in either order (tests `tests::slice_order::*` and the property `t6_the_slice_in_force_is_the_same_whatever_order_the_ancestors_are_met_in`, whose own slice may name an ancestor and whose ancestors may name the chain's own project).
- T6-TWO-PARENTS | QUESTION | light | `CHOICE[T6]` at `Slice::meet_in_force`: an unrestricted child of two parents narrowed to their own places, which are apart, reaches nothing (the trial gave one parent's place, by the order of the walk). The design's sentences: "A parent's narrowing can remove the child's authority. It never widens the child" (ARCH-0067 `#project-history-built`, "Parents") and PJ-3 "no wider than each parent's". They do not say whether the child keeps its own place, which sits inside both parents. Question for the design: if it does, Scope's meet of two ancestors' places along a chain lifts to the chain's own project; the change is Scope's, not Project's.
- T23 | CROSS-NOTION | medium | `fold::signer_of` asks People's one answer, `core_people::whom_signer_proves` (at `At::Now`, no kit signature: a revision is not an act of the log), and keeps no rule of its own. The rooting it needs is handed in `Owners::rooting` (`Handed::with_rooting`). A recovery root's authority key alone now proves nobody for a revision (card T24); while the first Owner holds no owner key, our host's key proves them, as People says.
- who-may-revise | PORT | medium | The seat rules are one declaration, `WHO_MAY_REVISE` (a move, who may make it, the refusal), read by a change, a resolution, a seal and the fold; the Gate reads the same. The design makes PJ-2 a default (draft, the list of guards: "a project's board adds its members"); no Setting names it yet.
- last-lead | SILENT | light | The design names "one lead or nobody" (draft ch 1, Project; ch 8, the tables: Project) and a tie of two leads leaves nobody (PJ-1); it names no rule that keeps a last lead or a last board member, so none is added. Two board members who remove each other from the board meet to the seats both keep, which can be none; the Owners still rank Board on every project (ARCH-0067: "the Owners sit on every board through the root"), so someone can always name a lead and a board. The Owners' own ruling (the holder of the root stays) is Grant's and People's.
- PJ3 | DOCS-DIFFER | light | Property PJ3 (revision hashes as arrays of 32 numbers in JSON) falls away: a revision id is core-base's one stored id of 33 bytes.
- PJ8 | DOCS-DIFFER | light | Property PJ8 (a flat root-first anchor chain, empty at creation) falls away: a revision names the one revision it follows and a birth follows none; the order is that tree.
- decode | ORDER | light | Rows are decoded in 7 places, each through `core_rows` `Row::read`; this crate calls no `postcard::from_bytes` or `rmp_serde::from_slice` on a stored form.
- marks | TRIAL | light | Of the trial's stand-in marks, project-5 and project-6 are resolved by card T6, and run 1's join-T6 with them; the other twelve ids (project-1 to -4, -7 to -14; 13 marks) stay, each with its one line under "Not built as designed": each waits on the design or on another notion, none on Project alone.
- ported | PORT | light | Each piece built in the trial carries a `PORTED FROM` line naming its old files, the old fixes it holds and the test per property: `revision.rs` (the signed revision, the goal), `fold.rs` (the fold in force, who may revise what), `life.rs` (row, lead, life), `moves.rs` (resolution and seal), `graph.rs` (the graph).

Job core-trial-build, wave w2, Sun 29 Nov 2026. Builder: Claude Opus 5.5. Read with the head of `src/lib.rs`.


## Old-fix properties of brief 13 (run 3)

| Property | Old fix | Held by |
|---|---|---|
| PJ1 the root's setup never replaces a lead the board chose | FIX 700 | `pj1_the_rootings_seal_keeps_the_lead_the_board_named`, `pj_1_a_project_has_one_lead_or_nobody_yet` |
| PJ2 a roster read files nothing | FIX 1163 | `the_home_rooms_roster_is_the_projects_seats` (`read::roster` returns a value). FIX 1794 falls away: Project files no invitation |
| PJ3 revision hashes as arrays of 32 numbers | FIX 3296 | falls away: a revision id is core-base's one stored id of 33 bytes |
| PJ4 a record does not stay live once its person is out | FIX 4229, 4977, 3520 | `pj4_a_revision_stops_counting_once_its_signer_is_put_out_and_stays_as_history`, `pj4_a_card_that_names_a_person_put_out_cannot_become_a_project` |
| PJ5 each roster entry once | FIX 5174 | `the_home_rooms_roster_is_the_projects_seats` (`normalized`, `check_form`) |
| PJ6 a link not held is reported, the revision set aside | FIX 9436, 11121 | `pj6_a_revision_whose_link_is_missing_is_set_aside_until_the_link_arrives` |
| PJ7 a lead answers only inside its slice in force | FIX 11087, 11753 | `pj_3_a_sub_projects_slice_of_authority_is_no_wider_than_each_parents`, `t6_an_unrelated_project_cannot_borrow_a_chain`, `slice_order::*` |
| PJ8 a flat root-first anchor chain | FIX 11119 | falls away: a revision names the one revision it follows |
| PJ9 parents settled first, no fold nested per ancestor | FIX 11122 | `pj9_a_childs_fold_reads_its_parents_settled_state_in_force` |

## Built

- **The fixed surface is unchanged**: `ProjectId`, `Seats` (lead, board, members, parents). Beside it `normalized(&Seats)`:
  each list in id order, each entry once, the form a revision is signed in.
- **The project** is an entity of Memory of kind `project.project` in `memory.entity`, written with Memory's `put_entity`
  (not `entity_draft` alone), label only. Its authority is in its **signed revisions** (`src/revision.rs`, table
  `project.revision`, keyed project id then revision id): each `Revision` is the whole state (seats, goal record, home room id,
  the project's place, its slice of authority, the signer's moment) and names the revision it `follows`. `SignedRevision`
  holds the body, the signer (a person) and a `Proof`: signed with Secret's one format under Project's own purpose
  `project.revision_signature` over (body, signer), or unsigned (start C only, TRIAL[project-2]). The id covers body, signer and
  proof. Kinds: `Birth`, `Change`, `Resolution { seen }` (the board settles a fork), `Seal { seen }` (an Owner re-roots).
- **The revision in force** (`src/fold.rs`, `in_force`): a pure function of the revisions held (any order, repeats) and the
  values handed in (`Handed`: People's part, the Owners from Grant's `owners`, rooted or not, and who sits on a board through
  each parent). No recursion, no clock, no moment read. The rule, from ARCH-0067 `#project-history-built` and PJ-4:
  1. A revision counts when its form and signature hold, its key speaks for its signer (`PeoplePart::person_of_key`), and the
     signer's seat at the revision it follows allows what it changes. Rank: Board for the board, the Owners and everyone seated
     through a parent; Lead for the lead; anything else does not count. A revision that does not count is listed with its
     word (`quarantined`); one the fold cannot reach is `held_aside`.
  2. Each branch folds first; at each revision the counted children not excluded by a board resolution are ranked; a single
     top-rank child wins; a top-rank tie gives the **meet** of every live child, of any rank, with the anchor: only the seats
     all hold, the lead only if all name the same one, the slices met. The state is then `Forked`, with no head, and the fork
     (anchor, branches) is kept for a resolution to name.
  3. Seals by an Owner restart the fold; a seal supersedes the seals it names or follows; two births or two unsuperseded seals
     tie and meet with no anchor.
- **Who may revise what** (one declaration, `WHO_MAY_REVISE`, read by `may`, `may_make`, `counts_after` and the seal; `moves_between`): only the board adds a member (PJ-2,
  `project.only_board_adds`); the lead may only remove one; a change of the lead, the board, the goal, the links or the slice
  is the board's; the home room and the place are fixed at birth; a resolution is the board's, a seal an Owner's. The goal
  record (`GoalRecord { goal, why }`) is optional and free text. One lead or nobody is the type (`Option<PersonId>`), and a
  tie of two leads leaves nobody (PJ-1). Whether someone may **start** a project is Grant's: `confirm` calls
  `core_grant::judge_with` for the power `project.start` (declared in `powers`) at every parent (`Reach::Vault` for the root).
- **Table 1.10** (`src/life.rs`): `ProjectState` (none, proposed, started, forked, deleted, erased), `ProjectMove`,
  `PROJECT_LIFE` with the table's ten rows in order and five added (marked), `INVARIANTS` PJ-1 to PJ-7. Every move calls `go`.
- **The moves** (`src/moves.rs`), each giving a `Batch`: `propose` (a card, `project.card`; a person for themselves or an asked
  agent), `dismiss` and `confirm` (the human the card was shown to; the birth is made from the card alone, so a confirm on two
  machines signs the same bytes and is one revision; a confirm of a confirmed card writes nothing), `revise`, `resolve`,
  `seal`, `receive` (form and signature only, then the fold), `refresh` (fold again after a value changed), `tear_down`
  (Memory's delete or erase of the entity; every revision row expected as held and left), `admit_peer_delete` (refuses a
  peer's delete of a revision), and `first_commit`. Drafts: `birth_of`, `draft_change`, `draft_resolution`, `draft_seal`.
  A move that puts a revision rewrites this machine's state in force (`project.in_force`) in the same batch.
- **The graph** (`src/graph.rs`): `Link`/`Links` as data; `walk_up`, the one walk; `check_no_cycle`; `chain_from_links` makes
  Scope's `ParentChain` (the project at 0, every ancestor once at its shortest distance, ordered by distance then place,
  refused on a cycle or an unknown parent); `Slice::fits_under` (PJ-3) and `Slice::meet`, over Scope's compare along a chain.
- **Reads** (`src/read.rs`): `read_seats(view, &ProjectId) -> Option<Seats>`, `read_in_force` (refused when a revision is held
  that the row did not fold), `roster` (Scope's `Roster` for the home room: `of` is the home room id; lead, board and members
  once each with a role `project.seat.*`), `links`, `parent_chain`, `children` (the projects directly below one, each with its
  name, goal, lead and home room), `through_parent`, `effective_slice` (the own slice met with every ancestor's), `history`,
  `root_project`, `descendants`.
- **The root project** (`first_commit`): the vault itself, at the vault place the Gate hands in, board and members the first
  person, lead empty, parents none, slice whole, birth unsigned; plus the `project.root` row naming it (PJ-6).
- `kinds()` (entity, revision, in force, card, root; the revision and root keep the live rows over a restore, the state in
  force stays on one machine and is not imaged), `words()` (36), `purposes()` (6), `powers::START`, `roles`.
- **Tests: 16, all pass** (`src/tests.rs`, stores in memory as the Gate would apply the batches): `pj_1_...`, `pj_2_...`,
  `pj_3_...`, `pj_4_the_boards_revision_outranks_the_leads_and_a_tie_widens_nothing`,
  `pj_4_two_revisions_made_at_once_on_two_machines_give_the_same_revision_in_force_on_both` (two stores, each revises, each
  receives the other's in the other order: equal state in force, for a board-against-board tie and a board-against-lead fork),
  `pj_5_...`, `pj_6_...`, `pj_7_...`, and the chain, the cycle, a parent's lead on the child's board, inside along the chain, two
  parents in different places, a stale row, a forged and a misattributed revision, the home room's roster, the table's faults.

## Not built as designed

- **TRIAL[project-1] What decides between two forks, and what it cannot see.** Step 2 4.2: the seats are "signed revisions of
  the project's own row, not acts of the vault's log". So the frame's fold order does not apply, and nothing of Vault orders a
  project's revisions. Built: the revision's own `follows` is the order inside a project; between two branches the rank of
  the signer's seat at the revision both follow, then a meet for a tie; moments are never read. What this cannot do: judge
  standing "as it stood when the row was written" (DESIGN.md 3.13). A revision cannot name a point in the log (Project does
  not lean on Vault, and the log is not its order), so the key's binding, the Owners and the parents' seats are read as they
  stand now. A person put out, a key removed, an Owner demoted or a parent's lead changed later unseats their older
  revisions, and what was built on them falls with them (a removal can come back: a widening). The docs carry parent heads
  as signed witnesses on each revision for this reason (ARCH-0067, "Open residuals"); a revision would need the same for the
  log (the act ids of the signer's standing), or the verdict on each revision kept when it is first judged.
- **TRIAL[project-2] No signed history can start on a bare node.** Start C has no keys, and the first commit is not signed.
  Built: `Proof::Unsigned`, counted only while the vault has no root; the root's birth is one. At the rooting the Gate must
  have an Owner `seal` every project (`draft_seal` drafts from the unsigned history even after it stopped counting); until
  then a rooted vault's projects serve no authority. Added the row `started --seal--> started`. In start B the first Owner
  holds no key; the seal by the key that signed People's first admission counts for them (`CHOICE[rooting-proof]`, cards T23 and T26).
- **TRIAL[project-3]** Table 1.10 has no row for the root's birth and none into the fork state. Added `none --first commit-->
  started`, `started --meet--> forked`, `forked --meet--> forked`. The fold sets the state; only the local moves call `go`
  (an arrival is not judged again). Read literally, the table lets a forked project take no change and no tear-down until it
  is resolved or sealed; built so (`project.forked`).
- **TRIAL[project-4]** The table names add a member, remove a member and change the lead. Who changes the board, the goal, the
  links and the slice is not said. Built as the board's, one move `revise`.
- **project-5, resolved (card T6).** An ancestor reached by two paths keeps its shortest distance; equal distances are ordered
  by place, so two machines agree; a reader recovers the projects with Scope's `ParentChain::projects`. Scope's rule now.
- **project-6, resolved (card T6).** "Inside this sub-project and therefore inside its parent" is Scope's
  `ancestry::inside_along`, and the meet along a chain is Scope's `ancestry::meet_along`; Project's own copies are gone.
- **TRIAL[project-7]** The docs' meet names seats, slices and depths. For the parents and the goal, built: they change in a tie
  only when every branch agrees, else they stay as at the anchor. Depths (the engine's spawn depth) are not built: nothing in
  the design asks for them.
- **TRIAL[project-8]** Who of the seats sits in the home room, and from when, is not said. Built: lead, board and members, each
  once, the full history (`Window::ALWAYS`), role `project.seat.lead|board|member`.
- **TRIAL[project-9]** "Each parent leader sits on its board" and "the Owners sit on every board through the root" are read as:
  the lead and the board of every ancestor rank Board below it; Owners rank Board everywhere (Grant's answer), as "the host
  acting for the owner" does in the docs.
- **TRIAL[project-10]** "A holder of the Grant to start a project there" with two parents: judged at each parent.
- **TRIAL[project-11]** "The vault itself is the outermost project" is read as: every other project names at least one parent;
  the root names none.
- **TRIAL[project-12]** An erase of a project leaves its signed history (PJ-7), which holds names and the goal's text. Whether
  the history is erased with it is not said.
- **TRIAL[project-13]** `read_seats(view, id)` gets only a view, but the fold needs People's key bindings, which are People's
  folded part and on no row (People's `part_from_rows` holds no keys). Step 2 4.3 says Project reads People's and Grant's rows
  itself; for keys there is nothing to read. Built: the state in force is a row of this machine (`project.in_force`, stays on
  one machine), rewritten in the batch of every revision; a read refuses it when the view holds a revision it did not fold.
  The Gate must run `refresh` when a handed value changes (an Owner, the rooting, a parent's state: `descendants`).
- **TRIAL[project-14]** Project does not lean on Setting, so it cannot name the `Value` that `core_grant::judge` takes. Built:
  `judge_with` with the `RoleTable` the Gate read (`StartValues`).
## The trial points asked for, plainly

1. **A revision not of the vault's log: what decides between two forks.** Not the log and not the clock. The project's own
   chain (`follows`) orders its revisions; at a fork the signer's seat at the revision both follow decides (board over lead),
   and a tie of the top rank is met so that it widens nothing. Two machines that hold the same revisions and are handed the
   same values agree (tested). What has no place: the standing of the signer at the moment of signing (TRIAL[project-1]).
2. **"A slice no wider than each parent's" with two parents in different places.** "Each" is a meet. A child of a parent at
   facet F1 and one at F2 can reach only what is inside both, which is nothing; only an empty slice fits under both (test
   `two_parents_in_different_places_leave_the_child_no_place_that_fits_both`). The child's rows sit at one place, with one
   world and one project axis, so with parents in two worlds no place of the child is inside both. If a child of two parents
   is meant to act in either parent's part, the rule is "no wider than the union", which PJ-3 does not say.
3. **What `Place` lacks to say "inside this sub-project and therefore inside its parent".** A project axis that can name a
   path (or a compare that takes the `ParentChain`): today it is one id or the whole, so a sub-project's place is apart from its
   parent's. Now Scope's `ancestry::inside_along` (card T6), which Project calls; Grant has another variant.

## Open questions and choices marked

`OPEN[S3-Q2]` (`read.rs`, `read_seats`: the tasks pack reads the lead from here under A), `OPEN[C-07]` (`moves.rs`,
`first_commit`: the root sits at the one vault place the Gate hands in). `CHOICE[C13]` (`life.rs`: no pause state),
`CHOICE[C42]` (`moves.rs`, `first_commit`).

## Invariants not tested here

- **PJ-4 across real machines**: tested with two stores and the same rows carried by hand (`receive`); Replica's carrying and
  the Gate's `receive` entry are not here.
- **PJ-7, second half, at `receive`**: `admit_peer_delete` is tested; that Replica asks it before applying a peer's delete
  mark is Replica's and the Gate's. The kinds also keep the live rows over a restore.
- **PJ-5 "no tap"** across the card's own machine and a second one is tested; that the tap is a person's, at a surface, is the
  Gate's.

## Lifted

Nothing as code. Read and followed: the rank and the meet of `crates/oneiron/src/workspace_roster/project/fold.rs:122-235`
(`rank_at`, `ProjectEffective::meet_view`), and the fold's rules as ARCH-0067 `#project-history-built` states them.

## For the lead

- The Gate must: hand `Handed` (People's part, `core_grant::owners`, rooted) to every move; run `refresh` for a project and its
  `descendants` when an Owner changes, at the rooting, and after a parent's revision; at the rooting, have an Owner `seal`
  every project (TRIAL[project-2]); make the home room with Scope's `RoomRoster::make` under `Confirmed::home_room`, with
  `read::roster` as its roster, and the project's Grants, in the confirm's commit; hand `parent_chain(view, project)` to
  Setting and Grant; call `admit_peer_delete` for every delete that arrives; declare `kinds()`, `words()`, `purposes()`.
- Scope's compare of places along a `ParentChain` is merged (card T6); Project calls it. Grant's `Reach::reaches` is still a second answer.
- Grant's role table names no Project power; `project.start` is held by Owners only until a role lists it (grant-5).
- Vault or People: a way for a revision to cite the standing it was signed under (TRIAL[project-1]).
- Outside crates added: none.

## Left to build

The docs' fold has more than this: depositions, the history budget and its frozen frontier, a component of projects with a
cycle solved together and its bound, parent heads as signed witnesses, the extra rooms a project groups, the card's "what it
starts with" (skills, a budget share: packs), the goal interview, the delete guard that keeps a child's parent claim.

## Size

Code 1,775 lines (`src/*.rs` without tests), tests 579 lines (`src/tests.rs`). Last `nice -n 10 cargo check -p core-project`
after a touch: 0.6 s; last `nice -n 10 cargo test -p core-project` after a touch: 1.8 s (16 tests in 0.6 s).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A change or resolution revision cannot move a project's home room from the room fixed at its birth. Guard: `tests::a_change_cannot_move_the_projects_home_room`. Break: in `src/fold.rs`, `counts_after`, `if b.home_room != followed.home_room {` becomes `if false && b.home_room != followed.home_room {`.
- **read/write beyond grant**: In a tie, parents change only when every branch agrees, otherwise the anchor's parents stay. Guard: `tests::a_tie_keeps_the_anchor_parents_when_branches_disagree`. Break: in `src/fold.rs`, `meet`, `let parents = if branches.iter().all(|f| f.seats.parents == first.seats.parents) { &first.seats.parents } else { &base.seats.parents };` becomes `let parents = &first.seats.parents;`.
- **read/write beyond grant**: Only an Owner's seal re-roots a project's history in the fold. Guard: `tests::a_seal_from_a_non_owner_arriving_by_receive_does_not_reroot_the_project`. Break: in `src/fold.rs`, `in_force`, `match may(ProjectMove::Seal, None, handed.owners.contains(signer)) {` becomes `match may(ProjectMove::Seal, None, true) {`.
- **read/write beyond grant**: only a seal naming no earlier seal counts as the rooting seal. Guard: `tests::start_b_the_vaults_root_key_seals_the_root_project_for_an_owner_who_holds_no_key`. Break: in `src/fold.rs`, `root_seals_for_owner`, `matches!(&revision.body.kind, RevisionKind::Seal { seen } if seen.is_empty())` becomes `matches!(&revision.body.kind, RevisionKind::Seal { .. })`.
- **read/write beyond grant**: the rooting seal counts only for the person People's first admission admitted. Guard: `tests::start_b_the_vaults_root_key_seals_the_root_project_for_an_owner_who_holds_no_key`. Break: in `src/fold.rs`, `root_seals_for_owner`, `&& owners.first.is_some_and(|f| f.root == *key && f.person == revision.signer)` becomes `&& owners.first.is_some_and(|f| f.root == *key)`.
- **read/write beyond grant**: Meeting a whole-vault places slice with a parent's narrowed places gives the narrowed places. Guard: `tests::slice_order::meeting_a_whole_vault_places_slice_with_a_parents_narrowed_places_gives_the_narrowed_places`. Break: in `src/graph.rs`, `meet`, `(None, x) | (x, None) => x.clone(),` becomes `(None, _) | (_, None) => None,`.
- **read/write beyond grant**: A restore never rolls back signed project revision rows over the live vault's rows. Guard: `tests::a_restore_keeps_live_project_revisions_over_an_images_rows`. Break: in `src/lib.rs`, `kinds`, `let mut revision = KindDecl::new(KIND_REVISION, TABLE_REVISION, Shape::Table); revision.over_live = OverLive::Live;` becomes `let revision = KindDecl::new(KIND_REVISION, TABLE_REVISION, Shape::Table);`.
- **read/write beyond grant**: A board resolution cannot widen a project's slice past a parent or move it to an unknown parent. Guard: `tests::a_resolution_cannot_widen_past_a_parent_or_move_to_an_unknown_parent`. Break: in `src/moves.rs`, `resolve`, the line `check_links_and_slice(view, project, &signed.body)?;` is deleted.
- **read/write beyond grant**: A revision cannot seat a person who is put out of the vault as lead, board or member. Guard: `tests::a_revision_cannot_seat_a_person_put_out_of_the_vault`. Break: in `src/moves.rs`, `revise`, `check_seated(handed.people, &signed.body.seats)?;` becomes `let _ = &signed.body.seats;`.
- **read/write beyond grant**: A ring of projects whose folds never rest is left as it stands, with no row written. Guard: `tests::fold_unfolded::a_ring_with_no_rest_ends_and_is_left_as_it_stands`. Break: in `src/moves.rs`, `ring_at_rest`, `seen.extend(next); } None` becomes `seen.extend(next); } Some(seen)`.
- **read/write beyond grant**: starting a project needs the project.start power at every parent. Guard: `tests::pj_5_no_tap_no_project_and_a_confirm_sent_twice_makes_one_project`. Break: in `src/moves.rs`, `confirm`, `core_grant::judge_with(&Holder::person(confirmer), &powers::START, &at, start.grant, start.role_table, handed.people, &parent_chain, start.now) .into_result()?;` becomes `let _ = core_grant::judge_with(&Holder::person(confirmer), &powers::START, &at, start.grant, start.role_table, handed.people, &parent_chain, start.now) .into_result();`.
- **read/write beyond grant**: Only a parent's lead and board, not its mere members, sit on a child's board through the parent. Guard: `tests::only_a_parents_lead_and_board_not_its_mere_members_sit_on_a_childs_board_through_it`. Break: in `src/read.rs`, `through_parent_as`, `set.extend(f.seats.lead);` becomes `set.extend(f.seats.lead); set.extend(f.seats.members.iter().copied());`.
