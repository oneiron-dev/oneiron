# core-gate, the walk: the core driven end to end through `open`, `call`, `tick`, `receive`

Wave w5, Sun 29 Nov 2026. Builder: Claude Opus 5.5. Copy: `build/w5/walk/core`. Files: `crates/gate/src/walk/` (`mod.rs`,
`bench.rs`, `test_pack.rs`, `item_01_made_and_opened.rs` ... `item_10_packs.rs`, `ga_across_entries.rs`) and this file. Nothing
else in the copy was changed. `nice -n 10 cargo test -p core-gate walk`: **31 passed, 27 ignored, 0 failed**, no warning; each
ignored test was run with `--ignored` and fails for the reason its comment gives.

How the walk works. Every vault is made by `Gate::open` in a folder of a temporary directory (a store folder and a keystore
folder); no row is made by hand, no `from_parts`, no lower move called except to READ what landed. The host's part is done
in `bench.rs`: it signs `Gate::challenge_for` with the caller's key, frames the verb's form (`core_pack::ActInput`, the
place in the frame only for `PlaceFrom::Input`), and decodes the answer. Part B's input forms sit in private modules, so they
are written again in the same layout in the test files. Two Gates in one process are A (start A) and B (`Start::Joining`).
The second actor is machine B calling A's Gate with its own key: no second PERSON can ever be proved on a bare node (row 2.8).
Three small test packs are in `test_pack.rs`: `walknote` (one kind, two verbs, a compiled body: item 10), `walkpaid` (one verb
that can make money leave: item 7, GA-7), `walksend` (one verb whose effect leaves through a port, with a counting port: GA-5,
GA-9). Where a sentence passes only with a step the core should have done itself, the step is done through an entry and named
in the row ("by hand").

## The table

Kind: JOIN (two modules built apart do not meet), GAP (no module builds it), DESIGN (the design does not say, or says two
things). Test names are in the file of the item (`item_NN_*.rs`, `ga_across_entries.rs`).

| # | Sentence of the design | Result | Kind | Blocking place | Reason, in one line |
|---|---|---|---|---|---|
| 1.1 | Be made by its first act (start A) | PASSES | | | the vault's id is the first act's fingerprint, signed by the owner's key |
| 1.2 | Be made by its first act (start B, our host's key) | PASSES | | | rooted by our host; the first person signs in, our host vouches |
| 1.3 | Be made (start C: the first commit alone, rooted later by `Gate::root`) | PASSES | | | as step 2 4.5 says; after `root` it stands as start A |
| 1.4 | its first Owner, a human | PASSES | | | Owner role, bound to the root key (A), proved by sign-in (B), by this host (C) |
| 1.5 | its first Owner, an agent | IGNORED | GAP | `open.rs` `OpenArgs`; `open/first_commit.rs` | no field carries the first person's kind; always human (gate-g6-7) |
| 1.6 | its root project (starts A and C) | PASSES | | | in force, the first person on its board, no lead |
| 1.7 | its root project (start B) | IGNORED | JOIN | `open/rooting.rs` x `core_project` fold | nobody can seal it in start B, so it has no state in force (gate-g6-16, project-2) |
| 1.8 | a way back in (start A) | PASSES | | | the first recovery root |
| 1.9 | a way back in (starts B and C) | IGNORED | DESIGN | step 1 item 1 vs step 2 4.5 | step 2 makes B and C with no way back in; step 1 says every vault has one |
| 1.10 | be opened again (all three starts; the Owner acts after it) | PASSES | | | same vault, same Owner, same key found, a plain open writes nothing |
| 1.11 | (every call) the host signs the caller's proof with the key `open` made | IGNORED | GAP | `OpenArgs::keystore` moved into `Gate`; `Keystore::open` lock | the keystore is locked inside the Gate and no seam signs a challenge; a host outside the crate cannot prove the Owner of start A |
| 2.1 | Invite a person, human or agent, with one verb (no root) | PASSES | | | one `people.invite` for each kind; the invitation waits as a row |
| 2.2 | Invite ... with one verb (rooted vault) | IGNORED | JOIN | `call/hands.rs` x `core_body/part_b.rs` | `invite_draft` is private to part B: `gate.hands_not_reachable` (gate-g6-16, verbs-b-7) |
| 2.3 | (the invite lets the person in) the invitee accepts | IGNORED | JOIN | `judge.rs` `prove_presented` x `people.accept` | nothing proves an invitee by the invitation: `people.key_not_bound` (verbs-b-6) |
| 2.4 | give a role | PASSES | | | `grant.give_role` (Member at a world), with no root; the Owner accepted in the invitee's place |
| 2.5 | give a Grant written by hand | PASSES | | | `grant.give` with two powers to an agent |
| 2.6 | show who is in (and each Grant) | PASSES | | | `people.read` (A, B, C), `grant.show` |
| 2.7 | take a Grant back | PASSES | | | `grant.take_back`: it ends, the other stands |
| 2.8 | (a role is given to be used) the person given it acts under it | IGNORED | DESIGN | step 2 4.5 start C; `core_people::prove` | with no root only the one owner is proved and no key can be bound (`enrol_key` needs a root); in a rooted vault nobody can be let in (2.2) |
| 2.9 | Bring the Owner back in after a lost device | IGNORED | JOIN | `call/sign.rs` x `people.start_way_back`; `tick` | the Gate signs the draft with the lost device's key, People's fold wants the recovery root: `people.no_recovery_root` (verbs-b-10); and no job lands the wait (GAP) |
| 3.1 | Start a project in a project | PASSES | | | two levels with no root; in the root of a rooted vault with a birth the Owner's device signs |
| 3.2 | name its lead: nobody yet | PASSES | | | |
| 3.3 | name its lead: a person of either kind | PASSES | | | an agent and a human as lead (no root); the Owner as lead by a signed revision (rooted) |
| 3.4 | name its board | PASSES | | | |
| 3.5 | put people in it | PASSES | | | at birth, and by `project.revise` |
| 3.6 | write a goal or leave it empty | PASSES | | | both, at birth and by a revision |
| 4.1 | Pair a machine on the owner's yes (a link that carries it) | PASSES | | | link, B's answer to the pin, redeem; B is a machine of the vault; the link works once |
| 4.2 | (the pairing) gives the machine its Grant and the owner's answer, in its one commit | IGNORED | JOIN | `call.rs` `write` x `commit.rs` `land` step c | the 2nd and 3rd drafts are held aside for a parent in the same commit (gate-g5-1); answered "applied" all the same |
| 4.3 | Pair ... on the owner's yes given later | IGNORED | GAP | `core_machine::pairing`; `core_body/machine.rs` | no move and no verb for the owner's later answer (`machine.answer_confirmed`) |
| 4.4 | set how much it holds | PASSES | | | `machine.set_residence` full copy; B's Grant to hold given by hand (4.2) |
| 4.5 | pick the home machine | PASSES | | | A picked; A's Grant to hold given by hand (4.6), B has no class (4.2) |
| 4.6 | pick the home machine as `open` made the vault | IGNORED | JOIN | `open/rooting.rs` x Machine's home rule | the first machine holds no Grant to hold the vault: `machine.grant_not_whole_vault` |
| 4.7 | keep the copies in step through the base host's one driver | IGNORED | JOIN | `open.rs` `Start::Joining`, `read_back` x pairing x VA-12; `receive::exchange` | B names itself by its storage id, not its key; holds no pin: every act `vault.not_rooted`, every row `replica.sender_removed` |
| 4.8 | hand the home over | IGNORED | JOIN | `call/hands.rs` x `core_body/part_b.rs` | `hand_over_outside_body` private to part B (gate-g6-16) |
| 5.1 | Keep a record, an entity and a claim with their sources | PASSES | | | the core's own kinds; each derived row's lineage names the record |
| 5.2 | read them back by id | PASSES | | | |
| 5.3 | by kind | PASSES | | | |
| 5.4 | by place | PASSES | | | |
| 5.5 | by time | PASSES | | | |
| 5.6 | by one plain search | PASSES | | | |
| 5.7 | seeing only what the reader may see (a row at another place) | PASSES | | | not shown by id, kind or search at another world |
| 5.8 | seeing only what the reader may see (a reader with less sight) | IGNORED | JOIN | `types.rs` `CoreFacts` x `core_body/part_a.rs` `reader_scope` | the body gets a stand-in scope, not the reader's (verbs-a-1); and no second reader can be proved (2.8) |
| 5.9 | change a belief by a newer claim | PASSES | | | old claim Replaced, new one Believed and names the old |
| 5.10 | archive and delete | PASSES | | | archived: not shown; deleted: gone |
| 5.11 | Erase after the ask | IGNORED | DESIGN | item 5 vs `core_checkin` `decide.rs` | an Owner's guarded act goes on the Owner's own proof; with one Owner it never asks |
| 5.12 | the erase is taken at once | IGNORED | JOIN | `commit/check.rs` `check_writers` x `core_memory::erase_begin` | the emptied record body is refused `gate.writer_mismatch` (gate-g7r-15) |
| 5.13 | reported complete only when every machine that held the bytes confirmed | IGNORED | JOIN | 5.12; `tick/markers.rs` | behind 5.12; and GAP: `memory.erase.sweep` and `.carry` are drained by nobody |
| 6.1 | Judge every act: the proved person | PASSES | | | an unbound key and a proof over another call are refused, nothing written |
| 6.2 | the live power | PASSES | | | B with no Grant: `grant.missing_power` with a receipt; again after the take-back |
| 6.3 | else the ask | PASSES | | | B's write (a machine has no role) is held: receipt Held, its ask open |
| 6.4 | hold the ask across restarts | PASSES | | | closed, opened from the folder: the ask is open, nothing ran |
| 6.5 | settle once | PASSES | | | the go lands the act at the next tick, once; a second answer, tick or call change nothing |
| 6.6 | write the receipt | PASSES | | | Refused, Held, Applied, each once |
| 7.1 | Keep a secret | IGNORED | JOIN | `call/hands.rs` x `core_body/part_b.rs` | `put_with_keystore` private to part B (gate-g6-16) |
| 7.2 | use it for a caller through the broker | IGNORED | JOIN | `call/hands.rs` x `core_body/part_b.rs` | `use_outside_body` and its ticket private to part B; behind 7.1 |
| 7.3 | reserve money that may leave against a line before the effect | PASSES | | | `walkpaid.buy`: the hold in a commit before the act's; the line counts 5 held; issuer named |
| 7.4 | (the line) with its default issuer, the home machine | IGNORED | JOIN | `open/rooting.rs` x Machine x `core_line::open_line` | a new vault has no home machine (4.6): `line.no_issuer` |
| 8.1 | Read every Setting | PASSES | | | `setting.read` of each key equals the list |
| 8.2 | list every Setting | PASSES | | | `setting.list` names every key of the tables |
| 8.3 | change every Setting | PASSES | | | each key set at a slot it allows; two keys (`machine.home_pick`, `line.cap`) have strictest = default, so the same value is written |
| 8.4 | Keep what is due | PASSES | | | an ask arms its rung's wait; `schedule.read_due` shows it |
| 8.5 | fire it once | PASSES | | | one tick fires it (five commits), the next does not |
| 8.6 | fire it once on one machine (of two) | IGNORED | JOIN | as 4.7 | no second machine ever holds the due rows |
| 9.1 | Take the whole vault out in an open form, from a full copy, with the rows of packs not installed and a list of anything missing | IGNORED | JOIN | `call/hands.rs` x `core_body/part_b.rs` | `export_outside_body` (a whole view, a key) private to part B (gate-g6-16) |
| 9.2 | take one in | IGNORED | JOIN | `call/hands.rs`; `open/first_commit.rs` x Replica | `import_outside_body` private; the empty place of a joining copy holds a receipt (gate-g6-6); GAP: nobody can be proved on an empty store |
| 10.1 | Install a pack | PASSES | | | `walknote` lands a candidate; `pack.lift_hold` makes it active; its verbs run |
| 10.2 | switch it off | PASSES | | | its verbs no longer run; its rows stay |
| 10.3 | remove it while keeping the declaration that explains the rows it leaves behind | PASSES | | | the catalogue keeps its pin, the tables its kind, the row stays |
| 10.4 | tell an agent what this vault knows | PASSES | | | `pack.list_catalogue` with each pack's state; `pack.list_verbs` with owners (read by the Owner: no agent can be proved) |
| 10.5 | ... what it can call here | IGNORED | JOIN | `core_body/pack.rs` `list_verbs` x `VerbTable` | lists declared verbs, not those that run here; `here: None` (verbs-a-18) |
| 10.6 | ... what it can call on another machine | IGNORED | GAP | `call.rs` `NotHere`; `core_body/pack.rs` | nobody keeps what another machine runs; passing an act on is not built (gate-g6-6) |
| GA-1 | No change without its receipt, in one commit; a refusal and a drop leave their own | PASSES | | | every row written by open, call, tick, and a reopen names a receipt in the store |
| GA-2 | The power is live at the write (call, then tick) | PASSES | | | a take-back between the answer and the tick refuses the resumed act |
| GA-3 | The same act after a close and a reopen gives the first answer | PASSES | | | same output and receipt, nothing written; another request: `gate.call_id_reused` |
| GA-4 | A held act is admitted once, for the exact effect (call, tick) | PASSES | | | an answer for another effect refused; one Applied over several ticks and a second go |
| GA-5 | An unknown outcome is never sent again blindly (call, tick) | PASSES | | | `walksend`: sent once, looked up by the act's id, the owner asked once |
| GA-6 | A batch whose expectations no longer hold is refused, not merged (call, tick) | PASSES | | | the resumed body sees the row (`memory.row_exists`); the door's own `gate.stale` cannot be reached from the entries |
| GA-7 | (LN-3, LN-4) money held before an effect is settled once after | IGNORED | JOIN | `call.rs` `write` x `tick/settle.rs` `settle_holds` | an in-Store paid act's hold stays held, never spent (5, 0) |
| GA-8 | A read never waits for an ask (across a reopen) | PASSES | | | B's read goes while B's write waits, before and after the reopen |
| GA-9 | A bound answer is spent by no other act; the act is never started again (call, tick, reopen) | PASSES | | | the second send waits; the first's effect does not admit it; reopened and ticked: still one send |
| GA-10a | On a copy that has not joined, `tick` claims no work | PASSES | | | a joining copy's tick claims nothing |
| GA-10b | (the copy knows it has not joined, so `call` lets no send leave) | IGNORED | JOIN | `open/first_commit.rs` x `core_replica::copies::copy_state` | a `Start::Joining` copy reports itself joined at once; no GA-10 check bites |

## The counts

- Sentences walked: **82** (the rows above), in 58 tests.
- Passing: **55** (31 tests).
- Ignored: **27** (27 tests): **JOIN 20**, **GAP 4**, **DESIGN 3**.
- By item, passing / walked: 1: 7/11; 2: 5/9; 3: 6/6; 4: 3/8; 5: 9/13; 6: 6/6; 7: 1/4; 8: 5/6; 9: 0/2; 10: 4/6; GA: 9/11.
- Walked only with a step done by hand through an entry: 4.4, 4.5 and item 9's setup (a Grant to hold the vault, given with
  `grant.give`); 2.4 to 2.7 and item 3's people (the Owner accepts an invitation in the invitee's place, with no root); 7.3 (the
  line's issuer named).

## The five that matter most

1. **One visibility fix opens six sentences.** The Gate's own steps for fifteen verbs (keep and use a secret, take the vault out
   and in, hand the home over, invite in a rooted vault) are written, but sit in private modules of the core's verbs, so `call`
   refuses them all. Keeping a secret, using it through the broker, export, import and the hand-over do not run at all.
2. **A second machine never gets the vault.** A machine that joins knows itself by the wrong id and is never given the vault's
   id, so everything it is sent is refused. Keeping copies in step, firing on one machine of two, the hand-over and an erase
   confirmed by other machines all wait on this. The first machine also gets no Grant to hold the vault, so it cannot be the
   home and a line cannot open with its default issuer.
3. **A verb that writes several signed acts lands only the first, and says "applied".** Pairing a machine records the machine
   but not its Grant nor the owner's yes; removing a machine or putting a person out would be the same. The receipt lists acts
   that are not in the log.
4. **An erase is refused at its first step, and nothing would finish it.** The commit door reads the emptied row as someone
   else's and refuses it; behind that, no job sweeps the bytes or carries the erase to other machines. For one Owner the erase
   also never asks (the design says "after the ask").
5. **Only the Owner can ever act.** No invited person can accept (nothing proves an invitee), a vault with no root can bind no
   key to anyone, a lost device cannot be replaced (the Gate signs with the lost key), and a host outside the crate cannot even
   sign the Owner's proof, because the key `open` made stays locked inside the Gate. Held acts, receipts, memory, projects,
   settings, packs and sends with an unknown outcome do work end to end; the second actor of this walk had to be a machine.

## The JOIN faults, for the builders who join after the walk (most sentences blocked first)

1. **`call/hands.rs` (G6) x `core_body/part_b.rs` (verbs B): the 15 hand steps are in private `mod people/secret/replica` (gate-g6-16)**. Blocks 6: 2.2, 4.8, 7.1, 7.2, 9.1, 9.2. Mend: declare part B's notion modules `pub(crate)`; replace each route's refusal with the call `hands.rs` names.
2. **`open` `Start::Joining` (G6) x Machine pairing x Vault VA-12 / `receive::exchange` (G7): the joining copy's machine id is its storage id, and it holds no pin of the vault**. Blocks 2 direct: 4.7, 8.6; behind it 4.8 and the two-machine half of 5.13. Mend: `Start::Joining { pin, key }`: write `log::pin(pin.vault)` and the local row's machine as `MachineId::of_key(key)`.
3. **`open/rooting.rs` (G6) x Machine (home rule) x Line (default issuer): the first machine gets a profile and no `machine.hold` Grant, no residence**. Blocks 2: 4.6, 7.4; and 4.4, 4.5, item 9 walked only by hand. Mend: give the first machine `machine.hold` on the vault and its residence in the rooting commit.
4. **`commit/check.rs` `check_writers` (G5) x `core_memory::erase_begin`: the emptied body does not read as a `RecordBody` (gate-g7r-15)**. Blocks 2: 5.12, 5.13. Mend: let the writer check pass a row whose erase mark says the erase has begun.
5. **`call.rs` `write` (G6) x `commit.rs` `land` step c (G5): `plan.acts` folded each on the snapshot before the commit (gate-g5-1)**. Blocks 1: 4.2; and 4.4, 4.5 walked by hand; every multi-draft verb (`machine.remove`, rooted `people.put_out`). Mend: fold `plan.acts` chained in the door (or hand it the `fold_run` steps, as `receive::fold_and_commit` does); refuse, never answer "applied", when a draft does not count.
6. **`judge.rs` `prove_actor` (G3) x `people.accept` (verbs B, verbs-b-6): no proof of an invitee by the invitation**. Blocks 1: 2.3 (and through it 2.8, 5.8). Mend: a `Presented` form "the holder of this invitation", proved against the invitation's row.
7. **`call/sign.rs` (G6) x `people.start_way_back` (verbs B): `ActDraft` has no signer; the Gate signs with its one key (verbs-b-10)**. Blocks 1: 2.9. Mend: a signer per `ActDraft`, or a table of kind to signing key.
8. **`types.rs` `CoreFacts` (lead) x `core_body/part_a.rs` `reader_scope`: the reader's scope value is not handed (verbs-a-1)**. Blocks 1: 5.8. Mend: add `scope: ScopeValue` to `CoreFacts` from `Judged::readers`.
9. **`types.rs` `CoreFacts` x `core_body/pack.rs` `list_verbs` / `list_catalogue`: no table of verbs, no bodies here (verbs-a-18)**. Blocks 1: 10.5. Mend: hand the table of verbs (or the bodies' pins) in `CoreFacts`.
10. **`open/rooting.rs` (G6) x `core_project` fold: no seal of the root project in start B (gate-g6-16, project-2)**. Blocks 1: 1.7. Mend: a root born signed, or a seal our host may make for a hosted vault.
11. **`call.rs` `write` (G6) x `tick/settle.rs` `settle_holds` (G7) over Line's `settle`: a hold of an act applied in the Store is settled by nobody**. Blocks 1: GA-7. Mend: settle (or give back) the act's hold in the act's own commit when its effect is inside the Store.
12. **`open/first_commit.rs` (G6) x `core_replica::copies::copy_state`: a joining copy is "joined" at once**. Blocks 1: GA-10b. Mend: a joining copy starts not joined; `replica.made_current` makes it joined when the vault has arrived.
13. **`open/first_commit.rs` (G6) x Replica's empty place: a joining copy's first commit holds a receipt (gate-g6-6)**. Blocks 1: 9.2 (behind fault 1). Mend: no receipt row for a joining copy's first commit, or Replica's empty place allows it.

The GAPs: the first person's kind in `OpenArgs` (1.5); a seam for a host to sign a challenge with a key the Gate holds
(1.11); the owner's later yes to a paired machine (4.3); what another machine can run (10.6). The DESIGN points: a way back in
for starts B and C (1.9); how an invited person is proved on a vault with no root (2.8); whether one Owner's erase asks (5.11).

## Found on the way (not sentences of the list)

- A machine of the vault writes as Memory's outside writer (TRIAL[verbs-a-2]), which may label content only a tool's output
  or an import: a machine's `Observed` or `UserStated` record is refused `memory.source_not_the_writers`.
- The joining machine's answer to the pairing pin is made by its host with Machine's `answer_pin`: no entry of B gives it.
  A rooted `project.start` needs the birth signed on the device; no verb gives the birth's body (the host uses `birth_of`).
- `pack.install` of a compiled pack works through `call` (TRIAL[verbs-a-4]'s class mismatch is mended in this merge); it lands
  as a candidate, and nothing records a test verdict, so only `pack.lift_hold` makes it active.
- One firing at `tick` is five commits and five receipts (claim, start, the move, end, the answer to the Schedule).
- `Gate::call` answers `Done` for a redeem whose second and third acts were held aside (fault 5): a host cannot tell from the answer.

## Size

`wc -l crates/gate/src/walk/*.rs`: 2,797 lines (bench 315, test packs 183, the GA file 400, the items 1,876, `mod.rs` 23).
Last `nice -n 10 cargo test -p core-gate walk` after a touch: about 11 s to build, 3.1 s to run the 31 tests.
