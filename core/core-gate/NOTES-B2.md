# NOTES-B2: the Gate, part B, adopting the lower crates' second passes (wave 8)

Copy `build/w8/b2/core`, Sun 29 to Mon 30 Nov 2026, about 22 minutes of work. All five items are done. `nice -n 10
cargo test -p core-gate`: 338 passed, 0 failed, 16 ignored (it was 330 / 0 / 16 before this pass), no warning. The final
three runs are under "Tests".

## Per item

1. **A new key as signer: done.** `fold.rs`: `signs_before_standing(act)` (People's `signer_of(kind).signs_before_standing()`,
   true only for `people.invitee_accepted`, `Signer::NewKey`) lets the act past both halves of check (b): it is not held
   aside as "signer not known" and not refused for standing. `fold_people` hands `Handed::power` = the INVITER's power to
   add people (`core_people::acts::power_judged_for`), and asks Grant about `core_people::acts::person_about` (the fold's own
   copy is gone; gate-g4-5 halved). Tests in `fold.rs`, with People's own drafts (`invite_by_link`, the co-signed terms,
   `prove_invitee`, `invitee_accept_draft`): `an_invitees_accept_signed_by_its_new_key_counts_and_that_key_then_speaks_for_the_new_person`
   (a wrong secret is refused `people.invitation_secret_wrong`; the good accept counts, the person is in and the key bound in
   that act; the new person's next act, signed by that key, counts; a fold from the log gives the same state) and
   `an_invitees_accept_after_the_inviters_key_was_removed_is_refused` (`people.no_voucher`). For the call builder: the fold
   side needs nothing more; `call` must append the invitee's signed act as it is.
2. **Standing at the act's parents: done; VA-11 still fails in one case (below).** The Gate's own record of each key's start
   and end is gone (`Values::standing`, `keys_named`, `key_stands`; gate-g4-1 closed, gate-g4-5 closed). Check (b) is
   `signer_stood`: the root by Vault's `RootKey::since`, a person's key by People's `stood_at(key, parents, &ancestry)`, a
   machine's key by Machine's `stood_at`. "Known" (else held aside) is `signer_known`: a root now or in Vault's succession, a
   person's key whose standing started, a machine that stood. The wake of held acts reads Vault's `held_all` and wakes a
   signer the fold now knows. `Folded::standing_of` keeps its signature and reads the three notions. A power is judged with
   Grant's `judge_at(.., &act.body.parents, &ancestry)` (gate-g4-6 closed). The test `va_11_an_end_of_a_key_concurrent_with_its_act_stops_the_act_only_when_it_sorts_first`
   is now deterministic: for each id order, two machines take the two acts in both arrival orders.
3. **Start B: done for the fold and the commit; the call side needs one line in `call/sign.rs` (not mine).** `fold_grant`
   calls `core_grant::fold_act_handed` with the rooting; `signer_person` is `core_grant::person_signing` (people-11 and
   grant-11: our host's word is the first person's). The sentences, below.
4. **Machine's second pass: done.** `f.machine.follow_setting(&f.setting)` at the end of `fold_setting` and `fold_machine`;
   `removed_machine_grants` is `core_machine::grants_ended_by_removal`; start C's folded state has
   `MachinePart::one_machine(cx.copy.storage)` (`folded.rs`). Tests:
   `walk::item_04_machines::start_c_the_one_machine_is_in_and_is_the_home_and_a_line_opens_with_it_as_issuer` (in and the
   home; `line.open` with no issuer gives it as issuer) and `core_body::machine::tests::machines_residence_levels_and_replicas_agree_row_by_row`
   (number, name, what it holds, may become home, level name: they agree). Two assertions that said "start C has no machine
   in" now say the one machine is in and has no record.
5. **GA-10b and the small adoptions: done.** `open/first_commit.rs`: a `Start::Joining` copy is not joined. `open.rs`
   `copy_state_here(view)` reads it back at every open (Replica's state, except that a joining copy with no Replica row and no
   vault id in its store is not joined; TRIAL[gate-b2-1]); `receive` reads it again after each run of acts taken in, so B is
   joined once A's log is in. Test `open::tests::ga_10_b_a_copy_opened_to_join_has_not_joined_until_it_has_taken_the_log_in`
   (at its first open and when opened again). The walk's ignored `ga_10_a_joining_copy_says_it_has_not_joined` (the other
   builder's file) PASSES when run with `--ignored`: its ignore can go. `tables.rs` `tick_purposes` is `crate::tick::purposes()`.
   `open.rs`: `fresh_bytes` draws with `Keystore::random(32)` (gate-g6-1 closed); `file_key_for` is Secret's
   `file_key_for_folder` (gate-g6-2 closed: a moved store opens). This changed one test's sentence: a second open of the same
   folder is now refused by Secret before the Store's lock (`secret.keystore_locked` for this machine's keystore,
   `secret.file_key_unknown` for another); the test is renamed `st_1_a_second_open_of_the_same_folder_is_refused`.

## VA-11 with a concurrent end, for the owner (gate-g4-13, people-24, grant-15, machine-8)

VA-11 holds when the removal of a key and an act signed by that key are made concurrently and the removal's id sorts first,
and it fails when the removal sorts after: then the act counts, on every machine and in both arrival orders. The test shows
both. What is missing is not "fold again": the Gate already folds the whole log again whenever an act arrives that is
concurrent with acts already folded, so a removal that arrives after the act was counted does reach it. What is missing is
that the fold, folding again, judges each act on the parts as the acts BEFORE it in Vault's order left them, and Vault's
order puts concurrent acts by id; a concurrent end later in that order is not yet folded when the act is judged, so People's
`stood_at`, Machine's `stood_at` and Grant's `judge_at` (which all read "no end held so far") say yes. To hold VA-11 a fold
would have to judge an act against every end of its signer that the whole log holds and that is not after it. Two ways can
be built: (a) an order rule in Vault: an act that ends a key's or a Grant's standing goes before every concurrent act signed
by that key or used under that Grant (the ends are named by their payloads: a key removal, a person put out, a machine
removed, a root handed on, a take-back), so the end is folded first and, when it counts, stops the act; or (b) a second pass
of the fold: fold once, collect the ends that counted, judge every act again against the ends not after it, and repeat until
nothing changes, which need not settle, because the act may change whether the end counts (here the person who leaves makes
the removal of their key moot). The third way, counting an act only once no concurrent end can still arrive, cannot be
built: no machine can know that no such end exists elsewhere. Either built way turns an act already counted into one that
counts for nothing when the end arrives; anything already done outside the vault on the strength of that act is then not
undone. This is a design question for Vault's order (way a) or the fold (way b); it is not mended here.

## Start B, sentence by sentence (what a signed-in Owner with no key can do now)

Each through the fold and the commit door, with acts signed by this machine's signing key (our host's), as `call` will sign
them once `call/sign.rs` lets it:
- **He admits a person and gives a role**: counts; the giver is the first person (`open::tests::start_b_the_signed_in_owner_admits_a_person_and_gives_a_role_by_acts_our_host_signs`).
- **He pairs a second machine**: `machine.show_link` through `call` works; B answers; the redeem's acts (Machine's
  `pairing::redeem`) signed by our host count; B is in with its Grant to hold
  (`walk::item_04_machines::item_4_a_machine_is_paired_on_the_owners_yes_in_a_hosted_vault_by_acts_our_host_signs`).
- **He enrols his first key** (People's `first_owner_key_hosted`: our host enrols, the key binds itself and sets the
  recovery root, one commit): counts; Vault's part leaves `RootedNoOwnerKey`. After it our host's give is refused whole
  `grant.owner_key_required`, and the same give signed by his new key counts
  (`open::tests::start_b_after_the_owners_first_key_our_hosts_word_no_longer_counts_for_owning`).
- **The root project has a state in force: still no.** Project's rule as built refuses our host's seal:
  `core_project::fold::signer_of` asks `people.person_of_key(key) == Some(signer)`, and refuses otherwise with
  `project.key_not_signers`; our host's key is bound to no person. Shown by the existing
  `open::tests::start_b_cannot_seal_its_root_project_with_our_hosts_key_under_projects_rule`; the walk's
  `item_1_start_b_has_its_root_project_in_force` stays ignored (Project's, gate-g6-16). Project would have to ask Grant's
  `person_signing` as the fold now does.
- **Through `call`**: still `gate.no_key_here`. The line is `call/sign.rs` `signer_for`, the arm
  `ProvedActor::Person(p) => folded.people.person_of_key(&public) == Some(p.person)`; it should be
  `core_grant::person_signing(&folded.grant, &folded.people, &folded.rooting(), &public).ok() == Some(p.person)`. With it the
  ignored `item_4_a_machine_is_paired_on_the_owners_yes_in_a_hosted_vault` should pass (not run: not my file).

## Not built as designed

- **TRIAL[gate-b2-1]** (`open.rs`, `copy_state_here`). GA-10b: a joining copy is not joined until it has taken the log in.
  Replica's `copy_state` reads a store with a storage id and no copy-state row as joined, and Replica gives no public draft of
  that row for a plain joining copy (`copy_state_draft` is crate-private; `CopyStateRow` names an image and a bring-back). Built:
  the Gate reads "not joined" from its own local row (`MadeWith::Joining`, or none yet) and the absent vault id. For Replica:
  a public `joining_copy_draft(storage)` and `joined_draft` at the join would make it Replica's alone. "Taken the log in" is
  read as "the vault id is in the store"; a copy that holds the first act but not yet the act that pairs it counts as joined.
- gate-g4-13 stays (above). gate-g4-1, g4-5, g4-6, g6-1, g6-2 are closed.

## What remains, and whose it is

- The call builder: the one line of `call/sign.rs` above (start B through `call`); un-ignore the walk's GA-10 test and the
  hosted pairing test once it passes; the invitee's accept through `call` (prepare, the device signs, land).
- Project: a seal signed by our host for the first person (`signer_of` with Grant's `person_signing`), so that start B's
  root project has a state in force.
- Replica: a public draft of the copy-state row of a joining copy (gate-b2-1).
- Vault or the design: VA-11 with a concurrent end that sorts after the act (above).
- Mine, next pass: `rewrite_rows_with_deletes` in `views`; `residence_draft` in `machine.set_residence`; Machine's
  `answer_later`, `confirm_held`, `let_drop` verbs; Replica's `receive_with_cuts`, `into_change_with_files`, `confirm_here`
  (NOTES-J7-B).

## Tests

Final three runs of `nice -n 10 cargo test -p core-gate` (keys are random), Mon 30 Nov 00:08: each 338 passed, 0 failed,
16 ignored (plus the doc test), no warning. A note on the VA-11 test: its first form picked one of 64 removals against ONE
act, which fails about once in 65 runs when the act's id is extreme; it now picks a pair from 64 x 64 candidates.

## Size

`fold.rs` 1,466 lines (code about 840, tests about 620), `folded.rs` 261, `open.rs` 729, `open/tests.rs` 949,
`open/first_commit.rs` 121, `receive.rs` 657, `walk/item_04_machines.rs` 471, `core_body/machine.rs` 325. A
`cargo test -p core-gate` after a touch: about 40 s of build and 10 to 20 s of tests.
