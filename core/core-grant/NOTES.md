| GR22 | `t2_a_take_back_and_a_use_of_one_moment...`, `t2_a_give_of_the_moment_of_a_take_back_stands_on_the_same_parent_in_both_orders`, `t2_a_widening_made_without_knowing_of_a_narrowing_does_not_undo_it_in_either_order`, `gr_6_...` |

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `proves_its_defaults`, `rebind_at`, `bind_pass_for_ask`, `end_pass_for_ask`, `make_for_ask`, `pass_row_of_ask`, `spend_pass_for_ask`, `take_back_pass`, `resolve_share`, `share_give`. A line below that names one tells how it was; the code stands in the history at 461504815.

The fan-out, 2 Dec 2026: check 0.36 s | tests 0.79 s | 6,864 lines of Rust (`RUNS=3 JOBS=5 tools/crate_seconds.sh`, on the builders' host, other builders on the machine, Wed 2 Dec 2026). `GrantId`, `Reach`, `GrantKind` and `Give` are defined in `core-decls` (`grant`), where a pack's body names them in the input of `grant.give`; this crate names them again at the same paths. Whether a reach reaches a place stays here, as the trait `ReachRule` (import it to call `reaches`). No rule changed.

Check after a warm one-line edit: 0.53 s. Tests (`cargo test -p core-grant`): 2.01 s. Lines of Rust: 6,931. From `tools/crate_seconds.sh core-grant`, 5 jobs, on the builders' host beside other builds, Tue 1 Dec 2026 (the second core wave, the fourth mend of card T23).


## Second core wave: the fourth mend of card T23, after the third reading

Where this section and the next differ, this one holds. Fixed form: `id | kind | weight | one line`.

- cw2p4-g1 | FAULT | light | `fold_act_handed` read the signer alone and never the actor the act names: on a hosted vault with no owner key an act our host signed FOR a member counted as the first Owner's. An act that names another person than the one the signer speaks for is nobody's there (`grant.signer_unknown`); People's answer for such an act goes through `fold_act_proved`.
- cw2p4-g2 | CROSS-NOTION | light | LEFT: `key_carries_owning` repeats People's rule "an owner key that is not limited" (`core_people::SignerProves::owner_grade`). One place for it asks `core_people::ProvedBy::Key` to carry the record's own answer, a change of a public value that the Gate's crates read.
- cw2p5-g1 | FAULT | light | `fold_act`, the twin of `fold_act_handed`, read the signer alone: an act a person's key signed FOR another person counted as the signer's own. Both folds call one private rule, `signers_own_act`.
- cw2p5-g2 | SILENT | light | LEFT: the clause of `PeoplePart::held_a_key` for a put-out the give had seen decides no give yet. Grant asks the question only of a person with a bound account, and a folded put-out removes the account. It first decides a give when a key is bound at set-up for the person made an Owner (the join's last line); the test that runs the sequence through `fold_act_proved` belongs to that change.

## Second core wave: the third mend of card T23, after the second reading of the mend

Where this section and the next differ, this one holds. Fixed form: `id | kind | weight | one line`.

- cw2p3-g1 | FAULT | medium | "An invitation to be an Owner asks for a key" read the keys bound as folded so far, so a removal of the give's moment changed the answer with the order of folding. `holds_a_key` asks People's `held_a_key` with the give's own history: one answer and one state in both orders, and a give that had seen the removal is refused.
- cw2p3-g2 | FAULT | medium | The stand-in `TRIAL[cw2-p1-people-2]` is gone: the Owner's role is refused to every person who holds no key, with or without an account. Three set-ups in the Gate's crates made a keyless Owner; they bind a key first.
- cw2p3-g3 | FAULT | light | `fold_act` and `fold_act_handed` handed owning as true for any key that maps to a person. They fill it from the roster's record of the key (an owner key, not limited); a key with no record is not narrowed there.
- cw2p3-g4 | CONTRACT-GAP | light | `Allowed::merged_with`: the merge of two yeses (every Grant cited once, the lowest maximum per line), on `fold::merge_min`. Offered so that a caller with two yeses does not repeat the minimum by hand.

## Second core wave: the mend of card T23 after its second reading

- cw2p2-g1 | CROSS-NOTION | heavy | Grant's value of People's answer carries owner-grade as its own fact (`SignerProves::Person::owner_grade`, People's `SignerProves::owner_grade`). An OWNING act by an actor whose proof is not owner-grade is refused with `grant.owner_key_required`: a give of the Owner's role, and every taking of an Owner's Grant (a take-back, the holder's own giving up). The check (`fold::owning`) reads that one fact and never how the actor was proved. It is asked after Grant's own rule for the act (only an Owner makes or takes an Owner), so a person who is no Owner is told `grant.owner_only`. Everything else the actor's Grants cover rides the sign-in, the three other Owner-only acts too (a support Grant, a pact, a guest Grant).
- cw2p2-g2 | CROSS-NOTION | medium | The same check holds for a KEY People says is not owner-grade (a limited key; a key enrolled before its person was an Owner): it gives and takes no Owner's role. Grant's tests and the tests of the Gate's three crates pass with it.
- cw2p2-g3 | CONTRACT-GAP | medium | "An invitation to be an Owner asks for a key" is built as a stand-in, marked `TRIAL[cw2-p1-people-2]` in `fold::give`: the Owner's role is refused to a person whose record binds an account and who holds no key the give had seen (`holds_a_key`). The card's rule is every person with no key; three tests of the Gate's crates make such a person an Owner, and their set-up binds a key first before the stand-in can go.
- cw2p2-g4 | CONTRACT-GAP | medium | The power to sign people in is not declared yet. When it is, a give that carries it is an OWNING act and takes the same check (`fold::owning`) in `give`.
- cw2p2-g5 | FAULT | light | Two tests drew a fixed small count of random ids and asserted that both orders occurred (`t23_two_machines_fold_a_sign_in_act_and_a_take_back_of_one_moment_to_one_state`, `t2_a_give_of_the_moment_of_a_take_back_stands_on_the_same_parent_in_both_orders`); both now run until both sides are met.

## Second core wave (Tue 1 Dec 2026): card T23 as the owner ruled it (fixed form `id | kind | weight | one line`)

- cw2p1-g1 | CROSS-NOTION | medium | `TRIAL[join-people-proof]`, the value: Grant's own "how the actor was proved" is People's `HowProved` now (`fold::ProvedBy` is its old name, kept for the Gate's one mapping), and `SignerProves::of` makes Grant's value from People's answer. Grant reads no more of the proof than the person: an act counts for everything the actor's Grants cover, a member's and an Admin's sign-in too (`tests_sign_in.rs`).
- cw2p1-g2 | CONTRACT-GAP | medium | `TRIAL[join-people-proof]`, the function: `person_signing` and `fold_act_handed` stay, because the Gate's sign step and two of the Gate's tests still call `person_signing`. They go when the Gate's sign step reads People's answer.
- cw2p1-g3 | CONTRACT-GAP | medium | The power to sign people in (a Grant to a machine, given by the rooting to the machine at the vault's root; giving it is an owning act) has no name among the declared powers and no rule here: the declared powers are a seam this builder does not hold. People takes "this machine holds it" as a value.
- cw2p1-g4 | CROSS-NOTION | medium | NOT BUILT, and to build with People's `people.account_bound`: once an Owner can be proved by the machine's word after the vault has held an owner key, the two acts of OWNERSHIP in this fold (a give of the Owner's role in `give`; a restriction of an Owner's Grant in `may_restrict`) must refuse `HowProved::MachineWord` with `grant.owner_key_required`. Today no such answer can arise: People proves an Owner by the machine's word only as the first Owner's sign-in, while the vault holds no owner key.

## The core wave, run 1 (brief 11; fixed form `id | kind | weight | one line`)

- cw11-1 | CROSS-NOTION | heavy | Card T2 built in Grant's terms (`src/ends.rs`): `ends_of(kind, payload)` says which standing each kind ends (take-back, give-up, lapse: the Grant; narrowing: its powers; pass take-back and end; guest take-back; pact end); the Gate's first pass hands the proved ends in as `ProvedEnd`s; `judge_act` with `ActAt { act, parents, ancestry, ends }` judges an act by `stands_for`: the Grant's start is among the act's ancestors and every proved end of it has the act among its own ancestors. A take-back and a use of one moment: the use counts for nothing whichever the fold met first.
- cw11-2 | CONTRACT-GAP | heavy | The fold's voiding of gives made at the moment of a take-back is now the one rule `ends::reaches_whole` (a give under the ended Grant, or of the same powers to the same holder, that had not seen the end and that the end had not seen), met in both fold orders; only a give that has the end among its ancestors starts the power again. `core_rows::act::FoldRule` has no `ends` yet: stand-in `TRIAL[seam-ends]`, seam request SEAM-1.
- cw11-3 | CONTRACT-GAP | medium | The Gate's fold still calls `judge_at` (one pass); `judge_at` keeps its old reading beside `judge_act` (`TRIAL[join-t2-gate]`) until the Gate makes the two passes.
- cw11-4 | TYPE-GAP | medium | How a Grant ended is a value: `GrantPart::end_of(id) -> Option<Ended { by, cause }>`, cause `TakenBack`, `GivenUp`, `RanOut` or `ReachedByEnd`; the Gate's tick ends a reserved job, a running job and an open socket on a take-back. The states stay None, Standing, Ended: no condition, no pause.
- cw11-5 | SILENT | medium | `standing_of` over the stored state leaves out a Delegate's Grant whose parent chain does not stand, as the judgement on use does (it said "standing" before).
- cw11-6 | CROSS-NOTION | heavy | Card T23: People's one answer is taken as a value, `SignerProves` (`Person { actor, by: OwnKey | MachineWord }` or `Nobody(word)`), stand-in `TRIAL[join-people-proof]` until People's type lands; `fold_act_proved` folds by it and keeps no rule of its own. `person_signing` (the trial's rule for our host) stays for the Gate's call until then.
- cw11-7 | TABLE-GAP | medium | Card T15: `check_roles_against_verbs(table, verbs, declared)` checks the role table against the verb table both ways (a role's power that no verb needs; a verb's power declared nowhere); the Owner's row only shows powers and is not checked.
- cw11-8 | CONTRACT-GAP | medium | Card T15, a Grant names a Setting key as the power `setting.key.<key>` (`setting_key_power`); `Allowed` says it as for any power. `owner_grants_naming_keys` gives Setting's `OwnerGrant`s: every standing Grant of the holder whose giver is an Owner now (or the root), tested one by one, with the keys each names; `owner_grants_naming` answers for one key.
- cw11-9 | CROSS-NOTION | medium | Line join: a giver who is no Owner names only the lines its own Grants name; a narrowing adds a line only by an Owner or by the Grant's giver whose own Grants name it (`grant.line_not_the_givers`); `Allowed::line_givers(part)` says who gave the Grant that sets each line's maximum, for Line's payer's permission.
- cw11-10 | TYPE-GAP | medium | A Grant carries no clearance band yet (walk test item 5, `gate-g3-10`): the field would break struct literals of `Grant` and `Give` in five other crates; asked of the lead.
- cw11-11 | CONTRACT-GAP | medium | Row bodies: one writer (`rows::draft`) and one reader per kind (`rows::read_body`, the stored form by field name, else the trial's positional body). The writer stays positional (`TRIAL[join-rows-in-form]`) until three readers outside this crate call `read_body`; then it is `Draft::in_form`. The bytes signed over do not change.
- cw11-12 | CONTRACT-GAP | light | GR15: `judge_under(admitted, ..)` judges deferred work under exactly the Grant it was admitted under; `admitted_grant(own, parent)` gives a child its parent's when it has none. GR16: `WorkBinding` keeps the work's bindings oldest first; `rebind` is its holder's alone, to a Grant of its own that stands now (`grant.not_the_works_holder`).
- cw11-13 | SILENT | light | Positional reads that remain: `fold::decode` reads act payloads (signed bytes, not a stored form) and `rows::read_body` falls back to `Row::read`; two places.
- cw11-15 | CONTRACT-GAP | light | GR27 held by the trial's fold: a take-back leaves an approved one-time pass live and spendable, and passes its reach to no descendant (test `gr27_...`).
- cw11-16 | CONTRACT-GAP | medium | The default Grants as one entity (DEC-0005, Grant's share of the policy manifest): `default_grants_digest` (the id of the lines' stored form), `FirstGrants::of_build` and `proves_its_defaults`. The fold does not refuse a digest that is not its lines' yet: callers outside pass made-up digests (the Gate's own `default_grants_digest` in its first commit is the second copy of this mechanism).
- cw11-14 | CONTRACT-GAP | heavy | Not started (brief 11, PORT): the rest of the policy manifest (the defaults of other notions, DEC-0005), replay windows for pass requests (GR11, GR28), outbound grants (scope dial), brief shares. Of "task authority facts", GR15 and GR16 are built as values; the facts' rows are Run's.


## The core wave, run 2 (brief 11; fixed form `id | kind | weight | one line`)

- cw11-2-1 | CONTRACT-GAP | heavy | Grant's own signed acts (a give, a delegation, a narrowing, a take-back or give-up, a pass, a pact, a guest Grant) are judged on what the signer held at the act's own parents: `GrantPart::as_known(history)` (`src/known.rs`) is the part as the act's ancestors knew it (a Grant whose give it had not seen is absent, one whose end it had not seen stands, a widening, narrowing or lowering it had not seen is not applied). Which Grant a give stands on is chosen there, so the fold picks the same parent in both orders; an end is proved on its own branch (card T2) and counts in both orders.
- cw11-2-2 | CONTRACT-GAP | heavy | The order where the end came first: a give whose parent (chosen at its parents) was taken back, given up or reached by an end the give had not seen counts for nothing (`grant.concurrent_take_back`), as `take_back` decides in the other order (`ReachedByEnd`). A lapse is no take-back and reaches no give made under the Grant.
- cw11-2-3 | CONTRACT-GAP | medium | A narrowing of the giver's Grant at the moment of a give does not reach the give in either order (the give is judged at its parents; the narrowing reaches the giver's uses, not the Grants given before it was known). Card T2 read strictly would void such a give in both orders; that needs the power each give leaned on, per power, and is left.
- cw11-2-4 | CONTRACT-GAP | medium | SEAM-1 resolved: `rule::GrantRule` is Grant's fold in the seam's one form (`FoldRule` on `ActParts`, with People's answer handed in as `RuleHanded`), and `FoldRule::ends` names the standing each kind ends (`rule::standing`: grant, pass, guest, pact). `ends_of` reads WHICH one from the act; `Ends::standing` and the seam agree (test).
- cw11-2-5 | FAULT | medium | `ActAt::seen_by` read strict ancestry, so an end reached itself; it is Vault's `Ancestry::reaches` now.
- cw11-2-6 | SILENT | medium | A lowered maximum was stored in place, so a use the lowering had seen got the lower cap once it was folded. `Entry::lowered_by` keeps each lowering's act and the line's earlier value; a lowering reaches only the acts it had not seen, before and after it is folded.
- cw11-2-7 | TYPE-GAP | medium | Constructors every caller can move to: `Grant::new`, `Give::new` (with `with_line_maxima`, `widening`), `GrantRow::vault`. 30 literals of `Give`, one of `Grant` and one of `GrantRow::Vault` are written outside this crate; once they move, a Grant's band and the end's cause in the row are one field each.
- cw11-2-8 | SILENT | medium | The end's cause is not in the unrooted Grant row yet (a row rebuilt on one machine reads a given-up Grant as taken back): the field waits for the one literal of `GrantRow::Vault` outside this crate (cw11-2-7).
- cw11-2-9 | CONTRACT-GAP | medium | Replay windows (GR11, GR28): `replay::spend_nonce` spends the nonce of one presented proof once, in a batch that expects the row absent, joined by the Gate with the effect's batch; the kind `grant.nonce` stays on the admitting machine. No window by time: freshness of one proof is not the standing of a Grant.
- cw11-2-10 | CONTRACT-GAP | light | `WorkBinding::rebind_at(by, successor, part, people, now)` refuses a successor that ran out by the machine's clock or whose holder is out; `rebind` stays for its callers.
- cw11-2-11 | SILENT | light | `setting_key_power` returns `None` for a key too long to carry the prefix (it panicked); `Allowed::line_givers` finds the Grant that names a line when a proved, unfolded lowering changed its number; the pass of an ask is read through `rows::read_body`; the defaults' digest is made with `core_rows::form::pin_of_stored`.
- cw11-2-12 | CONTRACT-GAP | medium | Brief shares (`src/share.rs`): a share is an ordinary Grant of `read` at the brief's place (`share_give`); `resolve_share` shows the candidates a caller names only to the recipient, only those the reach covers, judged under exactly that Grant; a requested narrowing only narrows; a share taken back shows nothing. No end date. The travel rules of the old `share_travel.rs` are not built.
- cw11-2-13 | CONTRACT-GAP | medium | A narrowing of a Grant taken back at its moment counts in both orders and is recorded on the ended Grant: the two orders fold to one equal part.
- cw11-2-14 | CONTRACT-GAP | heavy | Not started in this run: outbound grants (the old scope dial has seven dials with tool data-class ceilings and endpoint lists; its one spelling onto a Grant bound needs a reading of its own), the rest of the policy manifest (other notions' defaults, DEC-0005). The band (`gate-g3-10`) waits on the literals of cw11-2-7.

## The core wave, run 4 (brief 11; fixed form `id | kind | weight | one line`)

- cw11-4-1 | CONTRACT-GAP | heavy | Two Owners who remove each other at one moment (the owner's ruling; ruling 8 of the flags): `fold_act_proved_rooted(part, act, proves, handed, root_holder)` takes Vault's holder of the root beside `fold_act_proved`, whose callers build unchanged. When a take-back would leave no Owner, the other ends of its moment (take-backs of an Owner's Grant it had not seen) are weighed: the removal of the root holder's Owner Grant loses; with no root holder, or neither touching it, the act first in the order of the acts' ids wins (`TRIAL[grant-20]`). The loser counts for nothing: refused when met second, its ends taken off every entry when met first (`GrantPart::undo_end`). One part in both orders, with and without a root holder (test `gr18_...`). The verdict of the act met first can be `Ok` and then undone: the Gate's refold in Vault's order gives the fixed verdict.
- cw11-4-2 | CONTRACT-GAP | medium | A give that an end of its own moment reaches folds `Ok` into an entry that end ends (cause `ReachedByEnd`, ended by that take-back) in both orders, and writes nothing else; the two orders give one equal part (tests in `tests_order.rs`, `gr_3_...`). A widening so reached is still refused (`grant.concurrent_take_back`): the entry it would replace is the ended one.
- cw11-4-3 | CONTRACT-GAP | medium | Every accepted end is kept on the entry with its cause (`Entry::ends`, in the order of the acts' ids); `ended_by` and `cause` are its first. A second authorised take-back of one Grant that had not seen the first is kept beside it and reaches the acts it had not seen; one that had seen it writes nothing (GR21). `as_known` keeps only the ends the act knew. Take-backs held per holder are kept in the order of the acts' ids.
- cw11-4-4 | CONTRACT-GAP | medium | A widening made without knowing of a take-back of the Grant its giver gave under counts for nothing, and the Grant as the take-back knew it stays (the take-back restores the version before the first widening it had not seen, when the Grant carries no narrowing by act), in both orders (test `t2_a_widening_of_the_moment_of_a_take_back_counts_for_nothing_and_leaves_one_state_in_both_orders`). Not yet the same in both orders: a give made under the widened version (refused in one order, ended in the other), and a widened Grant that carries narrowings by act.

## The core wave, run 3 (brief 11; fixed form `id | kind | weight | one line`)

- cw11-3-1 | CONTRACT-GAP | heavy | A narrowing is judged on its target as it stood at the narrowing's own parents (`GrantPart::as_known`): the target itself, the signer's right over it, the Grant's life and every maximum it sets. The merged entry moves only after that. `Entry::lowered_by` keeps what each accepted lowering SET with its act, in the order of the acts' ids, beside `maxima_given` (the maxima before the first lowering); the Grant's maxima are the least of them (`fold::maxima_of`). Narrowings that remove powers are kept in the order of their acts' ids too. Two or three lowerings of one moment (100 to 20, to 10, to 50) all count and fold to one equal part in every order.
- cw11-3-2 | CONTRACT-GAP | medium | A take-back resolves its target at its own parents as well: a Grant whose give the end had not seen is no Grant to it (`grant.unknown_grant`), whether the give is folded already or not.
- cw11-3-3 | CONTRACT-GAP | heavy | The one function for a refold of a rooted vault is `rows::rewrite_rows_with_deletes(view, part, vault_place) -> Batch`: the rows to write and a `Want::Delete` for every `grant.grant` row the refolded part does not hold. A give that was projected and that a newly arrived take-back now reaches leaves no standing row (test `gr24_a_refold_that_drops_a_projected_give_names_its_standing_row_among_the_deletes`).
- cw11-3-4 | CONTRACT-GAP | medium | A lowering reaches the same acts across a widening: each widening keeps the lowerings of the version before it (`Entry::lowered_before`), `as_known` restores them for an act that had not seen the widening, and `judge_act` filters them by reach as it does for the current version. For such an act every narrowing of the versions it is judged under stays (stricter than exact where a narrowing had seen the act).
- cw11-3-5 | CONTRACT-GAP | medium | A widening made without knowing of a narrowing or a lowering of the Grant does not undo it (GR-3's rule for a give): it stays on the widened Grant in either order.
- cw11-3-6 | CONTRACT-GAP | light | `Allowed::line_givers_at(part, act)`: a line that a proved narrowing not folded yet added to a Grant under the yes is attributed to that Grant's giver, as it is once the narrowing is folded. `line_givers` stays for a yes judged now.
- cw11-3-7 | SILENT | light | `share::resolve_share` gives `None` for a Grant that gives no `read` at its own place (it gave an empty list); `fold_parts` and `fold_signed` share `fold_decided`; `ends::ENDING_KINDS` is the one mapping of the ending kinds (the standing each ends, for the seam, and the reader of which one, for `ends_of`).
- cw11-3-8 | CONTRACT-GAP | medium | Still decided by the order the fold meets two acts of one moment (each is one answer once the Gate folds in Vault's one order; none leaves a power standing that an end reached): a give reached by an end is an ended entry when met first and no entry when met after the end; of two take-backs of one Grant the first met is kept as `ended_by`; of two Owners who remove each other the first met wins (an Owner always stays; the ruling's "the holder of the root stays" needs who holds the root, which Grant's fold is not handed).

### The old-fix properties of brief 11: what holds each

Run 3: every id whose property Grant holds is named in the name or the doc comment of a test (`GR<n>`); GR5, GR7 and GR12 are held in the Gate's crates and have no test here.

| id | held by (test) or why it fell away |
|---|---|
| GR1 | `gr_1_...`; `t1_an_act_folded_through_the_seam_moves_the_part_as_grants_own_entry_does` |
| GR2 | `gr_10_...`; `gr2_the_first_grants_of_a_build_carry_the_digest_of_their_own_default_lines` |
| GR3 | `gr_3_...` (two), `gr_4_...`, `t2_only_a_new_give_that_has_the_end_among_its_ancestors_starts_the_power_again` |
| GR4 | `gr_4_nobody_widens_their_own_grant` |
| GR5 | the Gate's and Check-in's (an approval from a proven respondent); here `op_1_an_asks_go...` (one pass per ask); the policy manifest's part is not built |
| GR6 | `a_missing_power_is_a_missing_verb...`, `a_sub_projects_slice...`, `an_act_for_a_caller_by_a_pack...` |
| GR7 | the Gate's (H4: answers reveal nothing outside the asker's authority); Grant answers only with declared words (`words::ALL`) |
| GR8 | `a_person_out_of_the_vault_holds_nothing`, `a_delegate_never_holds_more...`, `a_delegate_whose_parent_grant_ended_has_no_standing_in_the_stored_state` |
| GR9 | `giving_needs_someone_who_holds...`, `a_line_maximum_is_carried...`, `a_line_on_a_grant_traces_to_its_payer...`, `t2_a_delegation_under_a_grant_taken_back_at_its_moment_counts_for_nothing_in_both_orders` |
| GR10 | `a_guest_grant_lives_in_its_pact...` |
| GR11 | `gr11_a_nonce_of_a_proof_is_spent_once_and_two_spends_of_it_cannot_both_land` |
| GR12 | the Gate's typed admission (TYPE harness); Grant gives `judge_under` for the exact Grant |
| GR13 | `op_1_` to `op_4_` |
| GR14 | every judgement takes one `now` and the folded state handed in (by signature; no test of its own) |
| GR15 | `gr15_deferred_work_runs_only_under_its_exact_admitted_grant_and_a_child_under_its_parents` |
| GR16 | `gr16_only_the_waking_holder_rebinds...` |
| GR17 | `a_missing_power..._an_owner_holds_every_power`, `gr_5_...` |
| GR18 | `gr_5_the_last_owner_can_never_be_removed`, `gr18_two_owners_who_remove_each_other_at_one_moment_leave_one_owner_in_both_orders` |
| GR19 | `gr_9_a_support_grant_is_an_owners...`, `our_host_stands_for_nobody...` |
| GR20 | `gr20_a_take_back_needs_the_giver_or_the_power_over_it...`, `t2_an_end_signed_under_a_power_taken_back_at_its_moment_counts_in_both_orders` |
| GR21 | `gr_6_...` (a second take-back writes nothing); `end_of` names the first end in the order of the acts' ids; two ends of one moment: `t2_two_take_backs_of_one_grant_at_one_moment_keep_both_ends_and_reach_the_same_acts_in_both_orders` |
| GR22 | `t2_a_take_back_and_a_use_of_one_moment...`, `t2_a_give_of_the_moment_of_a_take_back_stands_on_the_same_parent_in_both_orders`, `gr_6_...` |
| GR23 | `t2_a_grant_given_under_a_give_the_take_back_voids...`, `t2_a_give_of_the_moment_of_a_take_back_stands_on_the_same_parent_in_both_orders` |
| GR24 | `the_rewrite_with_deletes...`, `a_delegate_whose_parent_grant_ended...`, `t2_a_lowered_maximum_reaches_only_the_acts_it_had_not_seen_before_and_after_it_is_folded` |
| GR25 | `standing_acts` and `end_of` keep the act that started and the act that ended each Grant (`the_end_of_a_grant_says_how_it_ended`) |
| GR26 | `a_person_out_of_the_vault_holds_nothing`; Grant rows carry ids only. An erase move is not built (fell away with the second stores it guarded: brief 11's DROP row) |
| GR27 | `gr27_taking_back_a_standing_grant_leaves_an_approved_one_time_pass...` |
| GR28 | `op_1_an_asks_go_is_carried_by_one_pass...`; `gr11_...` (one spender of one nonce) |
| GR29 | `gr29_every_grant_row_body_reads_back_from_the_stored_form_by_its_one_reader` |
| GR30 | `gr29_...` (a body read as neither form gives nothing); `grant.payload_unreadable` |
| GR31 | `a_missing_or_unreadable_role_table...` (unreadable apart from missing; its own word apart from `grant.not_standing`) |

Job core-trial-build, wave w1, Sun 29 Nov 2026. Builder: Claude Opus 5.5.

## Built

- **The Grant** (`src/types.rs`): a holder (a plain `Id` with a `HolderKind`: person, machine, pack), a role and named powers, a
  `Reach` (the whole vault, or one `Place` and what lies under it), a `Giver` (the root, a build's default with its table
  digest, or a person), the parent Grant (the next link back to an Owner), a `GrantKind`, maxima on lines, narrowings.
  `GrantKind` is closed: `Ordinary` has no end field; only `Delegate`, `Support` and `ComputePermit` carry `ends` (GR-7 by type).
- **The person's own data** (`OwnDataGrant`): a Grant whose type has no giver field; `about` is the giver. Judged only by
  `judge_own_data`, where an Owner, a role or a ladder never passes; taken back only by that person or the holder.
- **The guest namespace**: `Pact` with its `GuestGrant`s (powers are the closed enum `GuestPower { Read, Propose }`, so a guest
  Grant cannot widen by encoding). The vault's `judge` never reads it; `judge_guest` reads only the pact. Its own table
  `grant.guest`.
- **Roles as data** (`src/role_table.rs`): the key `grant.role_scope`, the seven presets as the default table (a `Value::Map`
  of role name to `Value::List` of `Value::Name`), `RoleTable::read` (anything else is unreadable) and `read_in_force(None)`
  (missing). A missing or unreadable table refuses every give of a role; a Grant of a role gives nothing while the table
  cannot be read; the Owner, fixed by structure, still holds every power, so a bad table never shuts the Owner out.
  The default table is read from ARCH-0082 `#role-defaults` and ARCH-0043 `#shared-vault-authority`, with what each never
  inherits written by absence (a test checks each).
- **Act kinds** (`ACT_KINDS`, 15): first grants, give (also widen), narrow, take back (also give up), lapse, own-data give, pass
  make / bind / spend / take back / end, pact make, guest give, guest take back, pact end. Payloads in `src/fold.rs`.
- **`GrantPart` and `fold_act`**: every Grant by holder (ended ones stay), own-data yeses, passes, pacts, take-backs by holder.
  A refused act leaves the part unchanged. Rules: giving needs someone who holds each power given, at the Grant's reach (through
  the chain handed in), by a Grant that lets them pass it on (never a Delegate's), plus `grant.give` for named powers and
  `grant.role.assign` for a role; GR-4; only an Owner makes an Owner or a support Grant or a pact; a give carries no more on a
  line than its giver holds; taking back is free for the giver or the holder, otherwise an Owner or a holder of
  `grant.take_back` there, and an Owner's Grant only by an Owner; GR-3 both ways (below); GR-5; GR-6; a Delegate's Grant ends
  at the end its giver writes (no ceiling of the core's) and is met with its parent at each use (an end of the parent ends the child, no write).
- **The one judgement** (`src/judge.rs`): `judge(actor, power, at, part, role_table, people, parents, now) -> Verdict`
  (`Yes(Allowed { under, line_maxima })` or `No(Refusal)`), `judge_with` (the table already read), `judge_all` (several
  holders, the strictest: yes only if every one says yes, the lowest maximum per line), `is_owner`, `owners`.
  A Grant at a parent project reaches into its sub-projects; a narrowing at ANY ancestor on the chain removes the power there
  (the strictest along the chain wins, for a sub-project with two parents too).
- **Tables of step 3** as `Life` statics: `GRANT_LIFE` (none, standing, ended; 7 rows) and `PASS_LIFE` (none, live, bound,
  spent, taken back, ended; 6 rows; "bound: no take-back and no end by time" is the absence of any move out of `Bound` but
  spend). Every change of state passes `go`.
- **The pass** (`src/pass.rs`): pure moves on `Pass` (bind, spend, take back, end), used by the fold; and the row moves for one
  machine with no root (`make_pass`, `bind_pass`, `spend_pass`, `take_back_pass`, `end_pass`), each answering a `Batch` that
  expects the row exactly as read, so two spends at once leave one stale at the Store (OP-1).
- **Rows** (`src/rows.rs`): `rewrite_rows(view, part, vault_place)` (the view of the part; puts only what differs, each put
  expects the row as seen; leaves rows the part does not hold untouched; never writes a pass row back to an earlier state);
  `part_from_rows` (start C, names unreadable rows); `first_commit` (the first person is Owner of the vault; the engine's
  default Grants given by the build; every row expected absent); `apply_on_one_machine` (start C: the same rule as the fold).
- `kinds()` (three tables, all travel, `over_live: Live` so a restore never rolls back live authority), `words()` (35),
  `INVARIANTS` (GR-1, GR-3 to GR-10, OP-1 to OP-4; GR-2 moved to Vault as VA-9), `place_of_act` (which chain the Gate must
  hand in), `chain_to_owner` (GR-10), `would_leave_no_owner` and `lapse_due` (checks the Gate runs, see grant-8, grant-10).
- Tests: 27, all passing, each invariant testable here by name (`gr_1_...`, `gr_3_...` to `gr_10_...` but GR-8, `op_1_...` to
  `op_4_...`), plus the role table, the strictest of several holders, line maxima, the chain of parents, own data, guests,
  start C.

## Not built as designed

- **grant-1, the holder is an untyped id.** DESIGN.md 3.6: the holder is "a person or a machine or an installed pack". Machine
  (row 11) and Pack (row 18) sit above Grant, so a holder is `Id` plus `HolderKind`. What it costs: Grant cannot tell a paired
  machine or an installed pack from a gone one (for a person, People's part says who is in); a machine or a pack cannot give up
  its own Grant through the fold, because only People maps a key to someone; so the Gate must take back a machine's or a pack's
  Grants in the same commit as the unpairing or the removal, and must prove a machine's or a pack's act itself. Nothing in the
  type stops a caller from putting a person's id under `Machine`.
- **grant-2, `Place` cannot name the whole vault.** An Owner's and an Admin's Grant reach the whole vault; `core_scope::Place`
  names exactly one world (`world: Id`, no "every world"). Built `Reach::Vault | Reach::At(Place)`, and rows of the whole vault
  sit at a place the Gate hands in (`vault_place`). This is step 0's C-07 (world against vault), his; marked OPEN[C-07]. The
  same gap will meet Setting (a value at the vault's slot) and Project (the vault is the outermost project).
- **grant-3, the Owner's row.** DESIGN.md 3.6 says the seven presets are rows of one Setting and that the core fixes the Owner by
  structure. Both cannot be true of one row: if the Owner's row were read, a Setting change could narrow the Owner. Built: the
  row is in the default table (for showing), and no judgement reads it; an Owner holds every power, a pack's too.
- **grant-4, the fold needs the act's ancestry.** GR-3 ("a take-back is never undone by a give made without knowing of it, and a
  use made without knowing of a take-back does not count once the two meet") cannot be decided from Grant's part alone: an act's
  `parents` are only its direct parents, and many of them are other notions' acts. Built: `fold_act` takes one more value,
  `history: &BTreeSet<ActId>` (every act this act was written after, as Vault's frame holds them). With it: a give folded after
  a concurrent take-back of the same powers on the same holder is refused (`grant.concurrent_take_back`); a take-back folded
  after concurrent gives ends the gives made under the taken Grant (and theirs, down the chain) and the gives of the same powers
  to the same holder. "The same powers" is the same role or a shared named power; a looser or a finer test is a choice.
- **grant-5, powers per act class, not per verb.** DESIGN.md says "a power is a verb a Grant names"; the docs' role tables are
  per act class (ARCH-0082) and per capability (ARCH-0043), and the other notions' verbs are not declared yet. The 18 power names
  of the default table (`memory.read`, `grant.give`, `vault.delete`, ...) are this crate's proposal. Each verb's declaration must
  name the power it needs (step 2, seam 3: "as a verb says which power it needs"), or the names here must become the verbs.
- **grant-6, the free-form compute permit.** Step 1 3.6 keeps it as one of three kinds that may end; choice C65 puts "expiring
  permits for free-form commands in the compute pack, not the core"; and 3.6 also says a pack may not ship a kind of Grant. The
  three cannot all hold. Built: `GrantKind::ComputePermit { ends }` in the core. If C65 stands, either the core keeps the kind for
  the pack, or the end becomes the pack's own row beside an ordinary Grant.
- **grant-7, ownership transfer.** ARCH-0082 gives the Deputy "ownership transfer: ask" (it holds the act, and it waits for an
  Owner). The rule "giving needs someone who holds what is given" means only an Owner, who holds every power, can give the Owner
  role. Built: only an Owner makes an Owner; the Deputy's cell is a proposal. The Deputy's row holds no transfer power.
- **grant-8, the last Owner cannot be guarded by Grant alone.** GR-5 is held inside Grant for take-backs and give-ups, on one
  machine and across two branches (a test has two Owners remove each other concurrently). But People's own act ("leave;
  remove", step 3 1.6) puts a person out, and an Owner who is out is no Owner. People is below Grant and cannot be handed
  Grant's part. So the Gate must ask `would_leave_no_owner` before it folds a People act that puts someone out. "One way to own
  and one way to open both remain" is further from Grant: "a way to own" needs People's keys or hosted sign-in, "a way to open"
  needs Secret's keys and the recovery root. Grant gives `owners()`; the check itself is the Gate's (choice C25, step 2 choice 19).
- **grant-9, GR-8 is not carried here.** "An agent's Grant counts on a machine only where that machine is named for the agent"
  needs the machine an act runs on and its naming (Machine's, Run's), which are not handed to the judgement. Not built; the Gate
  must check it, or the judgement must be handed the machine and the set of machines named for the agent. (Second pass:
  built as `judge_on_machine`, handed Machine's value; see "Second pass", item 6.)
- **grant-10, a lapse and the reader's clock.** ARCH-0086 1.6: "A reader takes a lapse only when its own clock is past that
  expiry too". `fold_act` is handed no clock. Built: the fold accepts a lapse only when the signer's own moment (`act.body.at`)
  is past the end; `lapse_due(part, grant, now)` tells the Gate when to write the entry at `tick` and when it may fold an
  entry that arrived; meanwhile `judge` already refuses the Grant once `now >= end`.
- **Also not as written, smaller.** The "narrow" row of step 3 lets "the parent of the holder" narrow (a spawner its child):
  who spawned whom is Run's or People's and is not handed in, so only the giver, the holder, an Owner or a holder of
  `grant.take_back` narrows. A pact has no table in step 3; it is a flag (standing or not) with Grant's own life for its guest
  Grants. On one machine a pass moves only by its row moves (`apply_on_one_machine` refuses pass kinds, word
  `grant.pass_moves_by_rows`), so a pass has one carrier per start.

## Open questions and choices marked

- OPEN[C-07] (world against vault), in `types.rs` at `Reach`.
- CHOICE[C42] (the maker is Owner) at `Giver::Root`; CHOICE[C24] (Grant with People answers "is this an owner's proof") at
  `is_owner`; CHOICE[C53] (a pass names its one machine) at `Pass::machine`; CHOICE[C32] (a pass's end is written like a lapse)
  at `Pass::end`. Choice C25 (step 2's 19) is the Gate's; Grant gives it `owners()` and `would_leave_no_owner`.
- Docs that disagree, resolved by "the newest ruling wins" (ARCH-0043): the Steward deletes only its own items
  (STEWARD-OWN-DELETE = B, 14 Nov 2026) against ARCH-0043's "Delete in scope". The Deputy's delegated Owner Grant (ARCH-0082
  `#powers`) is flattened into the Deputy's row.
- GR-9: only the support Grant's clock is ruled (the recording clock). `judge` takes one `now`, so every end is read on the
  clock the Gate hands in; the other kinds' clocks stay open (DEC-0006), and B2-01 (whether a compute permit must always end) is his.
- A line maximum: Grant carries the number and the strictest over holders. Whether it bounds one act, a period or the total
  under the Grant is not said by the design; it is Line's rule, and Grant need not change for any answer.

## Invariants not tested here

- GR-8: needs the machine of the act and its naming (grant-9); the Gate's. (Second pass: tested through `judge_on_machine`.)
- VA-9 (once GR-2): order independence of the whole fold is Vault's and the Gate's; Grant's part is folded in the order the frame gives.
- OP-1's "the spend and the admission are one transaction" is tested at the Store (two spends from one moment: the second is
  stale); that the Gate joins the spend with the effect's batch is the Gate's. OP-3 between two machines (that the other one
  passes the call on) is the Gate's and Replica's; the refusal on the wrong machine is tested here. OP-4 after a crash (the act
  is never started again by itself, GA-5) is the Gate's and Run's.
- GR-5 against People's remove: the Gate's (grant-8).

## Lifted

Nothing. Sol's lift map names no Grant code worth lifting, and the engine's `src/access_grant/`, `src/authority/` and
`crates/oneiron-authority` are the second ways this notion replaces.

## For the lead

- `fold_act` takes one more value than the brief: `history: &BTreeSet<ActId>` (grant-4). Vault's frame or the Gate must give
  the closure of an act's parents. `place_of_act` says which place's `ParentChain` to hand in.
- `judge` takes `at: &Reach`, not `&Place` (grant-2): `Reach::At(place)` for an ordinary act, `Reach::Vault` for an act on the
  whole vault. If Scope gains a place for the whole vault, `Reach` can go.
- The Gate must: keep one `RoleTable` per role-table value in force and call `judge_with` (reading the `Value` on every act cost
  about 4.3 µs per judgement in release against 0.28 µs with the table read once, measured here on 20,000 judgements; 27 µs
  against 2.6 µs in debug); run `would_leave_no_owner` before folding a People act that puts someone out; run the "one way to own
  and one way to open" check (C25); check GR-8; use `lapse_due` at `tick`; take back a machine's or a pack's Grants when it is
  unpaired or removed (grant-1); call `judge_own_data` instead of `judge` for an act on a person's own data (Memory or Scope must
  say whose data a row is about: no notion says it yet).
- Verbs (Pack's declaration and each notion's) must name the power they need (grant-5).
- Setting's builder: the role table is read with `RoleTable::read`; `default_role_table()` is the accepted default the first
  commit writes for `grant.role_scope`.
- Outside crates added: none.

## Left to build

- A narrowing by the parent of the holder (needs Run's spawn chain handed in).
- The table digest that proves a build's default Grants on another machine (ARCH-0093 1.5): carried as `Giver::Build { table }`,
  not checked against the build.
- An exact overlap test for GR-3 by powers at reach (today: same role or a shared named power).

## Size

- Code: 2,166 lines (`lib.rs`, `types.rs`, `role_table.rs`, `fold.rs`, `judge.rs`, `pass.rs`, `rows.rs`); tests: 732 lines
  (`tests.rs`).
- Last `nice -n 10 cargo check -p core-grant`: 0.3 s (after a touch of the crate; the first full check took 9 s). Last
  `nice -n 10 cargo test -p core-grant`: 1.1 s, 27 tests in 0.01 s (the first full test build took 8.3 s).

## Second pass

Wave w6, Sun 29 Nov 2026, builder Claude Opus 5.5, copy `build/w6/grant-2/core`. Only `crates/grant/` changed. Every public
name, signature and behaviour of the first pass stays: no enum that another crate matches on got a variant (the one variant
added, `PassEndReason::AskClosed`, is matched by no other crate), no struct another crate builds by a literal got a field
(`Give`, `TakeBack`, `PassMake`, `FirstGrants` unchanged). Tests: 42, all passing (the 27 of the first pass unchanged, 15 new
in `src/tests_second.rs`).

### What was added, and for whom

1. **Our host as a signer in a hosted vault** (gate-j3-2, gate-j3-13; machine-3). `Handed { people, role_table, chain,
   history, rooting }` and `fold_act_handed(part, act, &Handed)`: the same fold as `fold_act`, with how the vault is rooted
   (People's `Rooting`, Vault's value). `person_signing(part, people, &rooting, &key) -> Result<PersonId, Refusal>` is the
   rule, for the fold and for the Gate: a key bound to a person speaks for that person; our host's key, on a vault it roots,
   speaks for the first person (People's `first_person()`), and for nobody else, while `!people.owner_key_required()` and
   while that person is in and an Owner; otherwise `grant.owner_key_required` (an owner key exists) or
   `grant.host_stands_for_nobody`. The act is the first person's: the giver is `Giver::Person(first)`, GR-4 holds against
   that person, our host never appears as a giver or a holder. Tests: `a_give_signed_by_our_host_counts_for_the_first_owner_
   while_no_owner_key_exists`, `a_give_signed_by_our_host_is_refused_once_an_owner_key_exists`,
   `our_host_stands_for_nobody_when_the_first_person_is_no_owner`.
2. **A pack's own Grant** (gate-j2-13; grant-1; DESIGN.md 4.3 item 13, 4.2 item 8). `pack_give(pack, &asked, reach) ->
   Option<Give>` and `pack_give_draft(..) -> Option<ActDraft>` (the pack the holder, the asked powers, no role, no maximum;
   `None` when it asks nothing), judged like any give when folded. `grants_of_holder(part, &Holder) -> Vec<GrantId>` (the
   standing ones) and `take_back_drafts(part, &Holder) -> Vec<ActDraft>` for an unpaired machine or a removed pack. Test:
   `a_packs_own_grant_is_given_from_what_it_asks_and_taken_back_when_it_is_removed`.
3. **Stale rows and what travels** (gate-j3-6, gate-j3-7). `rows::rewrite_rows_with_deletes(view, part, vault_place)`: the
   puts of `rewrite_rows` and a delete (expecting the row as seen) of every `grant.grant` row the part does not hold; pass and
   guest rows are never deleted (they travel and may run ahead of their act). `kinds()`: `grant.grant` stays on one machine,
   reason `GRANT_ROWS_STAY` ("a view of the fold: in a rooted vault each machine makes it again from the log (GR-1, VA-12);
   with no root there is one machine and nothing travels"). Both kinds of vault say "stays": rooted, the view is made again
   from the log; with no root, there is no vault id and `receive` takes nothing. For an export: the archive must carry the
   log, and the rows are made again from it; with no root the rows are the state and the owner's archive still carries them
   (Replica lands a kind that stays from the owner's own archive, replica-copies-11; Replica's archive buckets standing Grant
   rows by kind, not by travel class), but an image restored into an empty place leaves a kind that stays out (grant-14).
   `over_live` stays `Live`. Tests: `the_rewrite_with_deletes_removes_the_grant_rows_the_fold_does_not_hold`,
   `the_rows_of_grant_grant_stay_on_one_machine_and_passes_travel`.
4. **Roles and powers** (project's notes; gate-j3-1; grant-5; NOTES-VERBS-A and -B). 13 power names added in
   `powers::OF_VERBS` (none of the 18 of `powers::CORE` changed its meaning); `pub fn powers() -> Vec<Name>` gives the 31,
   each once; the default table's rows below. `machine.hold` (gate-j3-1) is Machine's power, held by machines through
   pairing, in no role row. Test: `the_role_table_names_the_powers_the_cores_verbs_declare`.
5. **The judgement at the act's parents** (gate-g4-6, gate-g4-13; GR-3, VA-11). Per Grant the act that started it and the
   act that ended it (`GrantPart::standing_acts`), and each widening with the Grant before it; `GrantPart::stood_at(grant,
   parents, &Ancestry) -> bool` (Machine's rule); `judge_at(actor, power, at, part, table, people, chain, now, parents,
   &ancestry) -> Verdict` beside `judge_with`: a Grant (an Owner's too) counts only if its start is among the act's
   ancestors and no end of it is held here; a widening the act did not know of does not count for it; every narrowing and
   lowered maximum does. Tests: `va_11_a_give_counts_only_for_the_acts_that_know_of_it`,
   `va_11_a_widening_counts_only_for_the_acts_that_know_of_it_and_a_narrowing_for_all`,
   `gr_3_a_use_made_without_knowing_of_a_take_back_does_not_count_once_the_two_meet`.
6. **GR-8** (grant-9). `AgentReach { Acts, Proposes }` (Machine's value of the same name, mirrored) and
   `judge_on_machine(.., reach) -> Verdict`: for an agent whose reach is `Proposes`, a yes becomes `grant.machine_not_named`;
   a missing power stays missing; a person who is no agent is judged as by `judge_with`. Test: `gr_8_an_agents_grant_counts_
   on_a_machine_only_where_that_machine_is_named_for_it`. GR-8 leaves "Invariants not tested here".
7. **The pass of an ask** (checkin-13; OP-ids). Read against step 3: the tables put "used once" on the PASS. Table 1.15's
   answer row lands "approve once (on the asking fork's pass, for this effect)"; its withdraw row says "the pass of that go is
   ended (1.8). A go that is already bound to its act is not withdrawn"; CK-5 spends the go "with the effect it allows (GA-4,
   OP-1)"; the bind and spend rows are 1.8's pass table, and 1.15 has none for the ask (Check-in added them, checkin-3). Built
   to keep them one fact: `pass_of_ask(ask) -> PassId` (the ask's id names its pass, so one ask carries one pass), the act kind
   `grant.act.pass_make_for_ask` with `PassMakeForAsk { ask, make }`, `Pass::make_for_ask`, `Pass::carries`,
   `PassUse::for_ask(ask, act, machine)` for the bind and the spend, `PassEndReason::AskClosed { ask }` (CK-12), the row
   moves `bind_pass_for_ask`, `spend_pass_for_ask`, `end_pass_for_ask`, and the reads `GrantPart::pass_of_ask`,
   `pass::pass_row_of_ask`. Tests: `op_1_an_asks_go_is_carried_by_one_pass_bound_and_spent_by_the_asks_id`,
   `op_2_a_closed_ask_ends_its_live_pass_and_an_ended_pass_never_lives_again`,
   `op_4_the_pass_of_an_ask_folded_from_signed_acts_is_bound_before_and_spent_after`.

Also: four words (`grant.owner_key_required`, `grant.host_stands_for_nobody`, `grant.machine_not_named`,
`grant.pass_of_another_ask`; 39 in all) and one kind of signed act (16 in all); test
`the_second_pass_words_and_act_kinds_are_declared_once_under_grant`.

### What behaviour changed

- **Item 1 only, in the fold**: through `fold_act_handed` with `Rooting::Hosted { host }`, an act of Grant's kinds signed by
  our host's key, while no owner key was ever bound (People's `owner_key_required()` false) and the first person is in and an
  Owner, now COUNTS, as the first person's act. Before it was refused `grant.signer_unknown`. Once an owner key exists it is
  refused `grant.owner_key_required`. `fold_act` itself is unchanged and still refuses it `grant.signer_unknown`.
- Declared data the brief asked to change: the default role table's rows (item 4; the Owner's row is shown only) and the travel
  class of `grant.grant` (item 3). A Gate test that judged one of the added powers for a role may now say yes.

### What the pages say our host may do for an Owner with no key

- ARCH-0095 3, item 3: "On a hosted vault with no owner key the managed node's word is the owner's for every act except making
  a proof. This is ruled." ARCH-0095 2 (CARRIER-HOSTED-WEB-ACTS = C): "With no owner key enrolled the managed node is that
  proof; once a key exists it is the only one." ARCH-0095 1.2: "Nothing makes itself a proof. A machine becomes the owner's, a
  key becomes an owner key and a machine is named for an agent only by an act that is already proved ... A key in a host's
  custody is not owner-held." ARCH-0086 1.6: "On a hosted vault with no enrolled owner key nothing waits, because the managed
  node stands for him there." Identity hub `#cloud-agent-recovery`: "the operator root acts as nobody inside a customer's
  vault ... never writes, reacts or sends as a person" and "Since 2026-10-19 the owner's own say-so from the hosted console
  counts like one from his devices ... Ruled, not built." DEC-0005 `#last-owner-key`: "Once a vault has an owner device key,
  removing keys never silently falls back to the managed node", with the owner's "Switch back to web sign-in".
- Read so: our host's key may sign FOR the Owner every act of Grant's kinds (gives, narrowings, take-backs, passes, pacts and
  guests, the first person's own-data yeses), as the first person, while no owner key exists. None of Grant's kinds "makes a
  proof" in 1.2's sense (those are People's key acts and Machine's answers and namings). It never signs as itself.

### The default role table (second pass)

"own" stands for the eight powers every person's role holds over itself: `grant.give_own_data`, `checkin.answer`,
`checkin.write_mode_row`, `people.enrol_key`, `people.remove_key`, `people.set_recovery_root`, `people.start_way_back`,
`people.cancel_way_back` (whose key, whose data, whose row and which ask is each notion's own rule).

| Role | Powers |
|---|---|
| Owner | every power Grant knows (`powers()`, 31); shown, never read: an Owner holds every power by structure |
| Deputy | Admin's row, and `memory.erase`, `line.spend_above_cap`, `line.billing`, `vault.sign`, `vault.delete`, `vault.erase`, `secret.erase`, `line.write_off`, `line.move_issuer` |
| Admin | `memory.read`, `memory.write`, `memory.archive`, `memory.delete_own`, `memory.delete`, `memory.share_own`, `gate.send_as_identity`, `people.invite`, `people.remove`, `grant.role.assign`, `grant.give`, `grant.take_back`, `project.start`, own |
| Steward | `memory.read`, `memory.write`, `memory.derive`, `memory.archive`, `memory.delete_own`, `memory.share_own`, own |
| Member | `memory.read`, `memory.write`, `memory.archive`, `memory.delete_own`, `memory.share_own`, `gate.send_as_identity`, `project.start`, own |
| Delegate | `memory.read`, `memory.write`, `memory.archive`, own |
| Guest | `memory.read` (a Guest "cannot become a roster member": no keys, no own data here) |

Added this pass: own to Deputy, Admin, Steward, Member, Delegate; `project.start` to Deputy, Admin, Member; `memory.archive`
to Delegate (reversible work: go); `vault.erase`, `secret.erase` (Erase: ask), `line.write_off`, `line.move_issuer`
(Billing: unsure) to Deputy.

### The core's verbs only an Owner can call (their power is in no role row), and whether the page wants that

From the declarations in `gate/src/core_body/` (part A and part B). Wanted:
- `machine.show_link`, `machine.redeem`, `machine.remove`, `machine.pick_home`, `machine.set_residence`: "A new machine joins
  only on the owner's yes" (DESIGN.md 5), "the owner picks it" (3.4), Machine's acts need an Owner's key (MA-1).
- `machine.name_agent`: "a counted act of the owner names that machine for that agent" (ARCH-0086); a named Grant may carry it.
- `secret.put`, `secret.use`, `secret.use_paid`, `secret.lend`, `secret.reveal`, `secret.rotate`, `secret.take_back`: custody is
  the owner's; "Members get doored USE via receipted grants" (ARCH-0069 S8); "a lease ... or a reveal is a further Grant"
  (DESIGN.md 4.3 item 10). By named Grants, not roles.
- `replica.export_with_secrets` ("his own export carries his secrets"), `replica.import`, `replica.seal_image`,
  `replica.hand_over_home`, `replica.no_other_machine_left` ("the owner says, by an owner's act with a proof key"): owner
  acts; the page names nobody else.
- `vault.hand_root_on`: a Deputy "never holds the org root" (ARCH-0082 `#powers`).
- `pack.install`, `pack.replace`, `pack.upgrade`, `pack.lift_hold`, `pack.switch_off`, `pack.switch_on`, `pack.remove`: "an
  agent calls it when its Grant names it" (DESIGN.md 4.5): a named Grant, no role row.
- `checkin.let_go`: the core's move at `tick` (table 1.15), no person's (verbs-b-21). `checkin.withdraw` is in the Member and Admin rows since 29 Dec 2026: Check-in's rule lets a caller who is not an Owner withdraw only an ask they made (`checkin.not_own_ask`).
Not wanted, or not wholly:
- `people.accept`, `people.decline`: the invitee, who is not in, and whom no Grant can name yet (verbs-b-6).
- `grant.make_owner`: the page gives the Deputy "ownership transfer: ask"; Grant's rule keeps it the Owner's (grant-7).
- `replica.export`: "an export by anyone else follows that person's Grant" (DESIGN.md 5), but the export reads a whole view
  (verbs-b-25), so a role holding it would export more than it may read.
- `setting.set`, `setting.clear`: "A person who holds a Setting's key changes it" (ARCH-0086 1.5): per key (verbs-a-14).
- `schedule.run_now`: "an Owner, or a holder of the power over the class of job" (verbs-a-22): per job.
- `machine.hold` is held by no role by design: pairing gives it to a machine.
Powers the role rows hold that no core verb declares yet: `memory.derive`, `memory.share_own`, `gate.send_as_identity`,
`line.spend_above_cap`, `vault.sign` (a pack's send, a share verb, a signing verb must use these names). Every power Grant
knows is held by some role other than the Owner (tested).

### Can the role table be right while powers are per verb and the page's cells per act class?

Not wholly. It is right where a verb's declared class is the page's act class and the rule is the role's (read, work, delete,
membership, Grants, billing, erase). It cannot be right where the page's rule is "one's own", "the key's holder", "if named" or
"propose" inside one verb: the row either gives the verb and leaves the narrowing to the notion's own rule (keys, own data,
mode rows, answers: that is what was built), or keeps the verb the Owner's (settings, run now, export). And a verb's declared
class can say less than the page: the key verbs declare reversible work, while the page's floor makes "key and recovery
changes" a C row; `project.start` declares reversible work, while the page calls the tap "the Grant move". grant-12, grant-13.

### New TRIAL points (from grant-11)

- **grant-11** For whom our host signs. The frame does not say (people-11). Built: the first person, the one who signed up;
  a second person's sign-in cannot sign through our host here, though People lets our host vouch for a person who is no Owner
  (`host_vouches`). And the ruled trade-off, plainly: with no owner key, a support Grant our host signs to our own support in
  the Owner's name cannot be told from the Owner's own say-so in the log (the identity hub's "the hosted console counts").
- **grant-12** Per-verb powers against per-act-class cells (above).
- **grant-13** `project.start`: no page names a role; read from ARCH-0067 "the tap is the Grant move" and ARCH-0082's row
  "Widen another's grant" (Admin go, Member own items go; Steward kept out by ARCH-0043 "Cannot widen its own or anyone's
  Grant"; Delegate and Guest have no verb there).
- **grant-14** One travel class per kind. `grant.grant` is a view in a rooted vault and the state with no root; Replica's image
  restore into an empty place leaves a kind that stays out (`image.rs`, `install_choices_left_out`), so it would drop a
  vault-with-no-root's Grants. The owner's archive carries them.
- **grant-15** `stood_at` sees only the ends folded before the act (as machine-8, gate-g4-13): an end concurrent with the act
  and folded after it does not stop the act. Grant's own take-back still voids concurrent gives when folded (grant-4).
- **grant-16** Grant's own rules still judge on the part folded so far (the giver holds what is given; the maker of a pass
  holds its power). `judge_at` serves the Gate's judgement of other notions' acts; inside the fold GR-3 stays carried by
  `history`. Moving the fold's own rules to the parents would change accepted acts, which this pass may not.
- **grant-17** "Used once" is kept twice (checkin-13): the tables put it on the pass; Check-in's ask `Bound` and `Spent` must go
  or be read from `pass_of_ask`.
- **grant-18** A person's yes over their own data given to a pack or a machine outlives its removal: only that person or the
  holder takes it back, and a removed pack signs nothing. `grants_of_holder` leaves it out.
- **grant-19** "The owner holds no key yet" has two carriers: People's `owner_key_required()` (with the switch back) and
  Vault's `RootState::RootedNoOwnerKey` (moved by the Gate at the binding). Grant reads People's.
- **grant-20** "The take-back first in Vault's order of acts stands" is read as the order of the acts' ids, the order the
  lowerings of one moment are kept in. If Vault's one order is another, the Gate hands it beside the root holder.

### The exact calls the Gate must make

- `fold.rs`, `fold_grant`: `core_grant::fold_act_handed(&mut grant, act, &core_grant::Handed { people: &f.people,
  role_table: &f.values.role_value, chain: &ParentChain::default(), history: &history, rooting: f.rooting() })` instead of
  `fold_act` (gate-j3-13 then lands; the rooting of start B may give the first machine its Grant by a give signed by the root).
- `fold.rs`, `signer_person` and `signer_holds`: the person by `core_grant::person_signing(&f.grant, &f.people, &f.rooting(),
  &act.body.signer).ok()` (people-11, for our host's acts), and the power by `core_grant::judge_at(&Holder::person(p), power,
  &Reach::Vault, &f.grant, f.role_table(), &f.people, &ParentChain::default(), cx.times.authority, &act.body.parents,
  &f.values.ancestry)` instead of `judge_with` (gate-g4-6).
- `fold.rs`, `views`, and the rooting: `core_grant::rows::rewrite_rows_with_deletes(view, &after.grant, &place)` instead of
  `rewrite_rows` and the Gate's own delete (gate-j3-7). `receive::send::FOLD_VIEW_TABLES` may read `core_grant::kinds()`.
- Unpairing a machine, removing a pack: `core_grant::take_back_drafts(&f.grant, &Holder::machine(m.0))` or
  `&Holder::pack(id)`, signed by the remover in the same commit; `removed_machine_grants` may use `grants_of_holder`.
- `pack.install` (and an upgrade that asks more): `core_grant::pack_give_draft(pack_id, &decl.grant_asked.powers, reach)`
  among the install's acts, signed by the installer; if the give does not count the install is refused whole, or the give goes
  through Check-in ("the powers a pack wants go through check-in", DESIGN.md 5).
- `call` on a machine: `core_grant::judge_on_machine(.., reach)` with `reach` from `core_machine::naming::agent_reach(&f.machine,
  &f.people, &f.rooting(), &person, Some(this_machine))` (Acts to Acts, Proposes to Proposes); `grant.machine_not_named`
  holds the write as a proposal.
- "Approve once": on a go, `grant.act.pass_make_for_ask` with `PassMakeForAsk { ask, make }` (rooted) or `Pass::make_for_ask`
  then `pass::make_pass` (no root); the bind `PassUse::for_ask(ask, act, machine)` under `grant.act.pass_bind` or
  `pass::bind_pass_for_ask`; the spend likewise; on withdraw, replace or let go, `PassEnd { pass: pass_of_ask(ask), reason:
  PassEndReason::AskClosed { ask } }` or `pass::end_pass_for_ask` (a bound pass refuses: the withdraw must refuse too); read
  `GrantPart::pass_of_ask` or `pass::pass_row_of_ask`, never the ask's `Bound`/`Spent`.
- The build: refuse a verb whose power is in none of `core_grant::powers()`, `core_machine::powers::ALL`,
  `core_project::powers::ALL` (taken as one set: `project.start` is in two lists) and is not the verb's own name.

### For the lead (second pass)

- Check-in: drop the ask's `Bound`/`Spent` or read them from the pass (grant-17).
- Replica: an image restore into an empty place must carry `grant.grant` when the vault has no root (grant-14).
- The Gate's tests that judge a role row for one of the powers added above may change from no to yes; `cargo test -p
  core-gate` was not run here (the brief allows cargo for this crate only).
- Outside crates added: none.

### Left to build (second pass)

- `judge_own_data` at the act's parents (own-data yeses keep no start act).
- People's "is in" at the act's parents: People's part keeps no act per person, so a person put out concurrently still counts
  as in for `judge_at`.

### Size (second pass)

- Code: 2,709 lines (`fold.rs` 1,074, `judge.rs` 452, `pass.rs` 281, `types.rs` 251, `role_table.rs` 242, `lib.rs` 209,
  `rows.rs` 200), against 2,166 after the first pass; tests: 1,302 lines (`tests.rs` 732, `tests_second.rs` 570).
- Last `nice -n 10 cargo check -p core-grant` after a touch: 1.6 s (the first check of this copy: 33 s). Last
  `nice -n 10 cargo test -p core-grant` after a touch: 2.3 s, 42 tests in 0.04 s.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: strict owner provenance (live Named access): the giver must be a distinct live Owner whose standing Owner grant is this grant's parent. Guard: `tests/gate_tail_a/main.rs::owner_key_basis::owner_key_basis` (in `core-gate-tests`). Break: in `src/judge/owner_access.rs`, `strict_owner_giver`, `parent_is_live_owner.then_some(giver)` becomes `let _ = parent_is_live_owner; Some(giver)`.
- **read/write beyond grant**: A folded narrowing reaches only acts the narrowing had not seen, never acts it had seen. Guard: `tests_second::ends::t2_a_folded_narrowing_reaches_only_acts_it_had_not_seen`. Break: in `src/ends.rs`, `narrowings_for`, `.filter(|(i, _)| e.narrowed_by.get(*i).copied().flatten().is_none_or(|by| !at.seen_by(&by)))` becomes `.filter(|(i, _)| e.narrowed_by.get(*i).copied().flatten().is_none_or(|by| at.seen_by(&by)))`.
- **read/write beyond grant**: A take-back is never undone by a give made without knowing of it, and a use made without knowing of a take-back does not count once the two meet. Guard: `act_power::tests::concurrent_grant_lapse_does_not_void_pre_expiry_role_power_change_in_either_order`. Break: in `src/ends.rs`, `stands_for`, `if !at.seen_by(&end.act) {` becomes `if false && !at.seen_by(&end.act) {`.
- **read/write beyond grant**: A Grant given under a Grant that ends by time ends no later than the Grant it stands on. Guard: `tests/gate_tail_b/main.rs::owner_key_readmit::a_role_given_back_ends_with_its_givers` (in `core-gate-tests`). Break: in `src/fold.rs`, `give`, `&& p.kind.ends().is_none_or(|ends| ends > bound)` becomes `&& (p.kind.ends().is_none_or(|ends| ends > bound) || true)`.
- **read/write beyond grant**: A spent, taken-back or ended pass never lives again. Guard: `tests_second::op_4_the_pass_of_an_ask_folded_from_signed_acts_is_bound_before_and_spent_after`. Break: in `src/fold.rs`, `pass_make`, `if part.passes.contains_key(&id) {` becomes `if false && part.passes.contains_key(&id) {`.
- **read/write beyond grant**: A take-back is never undone by a give made without knowing of it, and a use made without knowing of a take-back does not count once the two meet. Guard: `tests::gr_3_a_take_back_is_never_undone_by_a_give_made_without_knowing_of_it`. Break: in `src/fold.rs`, `take_back`, `History::Ancestors(known) => reached_by(part, p.grant, |y| known.contains(y), |_| false),` becomes `History::Ancestors(known) => reached_by(part, p.grant, |y| known.contains(y), |_| true),`.
- **read/write beyond grant**: An Owner proved only by sign-in makes no new Owner. Guard: `tests_second::tests_sign_in::a_sign_in_by_an_owner_makes_no_new_owner`. Break: in `src/fold.rs`, `carries_owning`, `!matches!(self, SignerProves::Person { owner_grade: false, .. })` becomes `true`.
- **read/write beyond grant**: Giving the power to sign people in is an owning act a sign-in cannot do. Guard: `tests_second::tests_sign_in::giving_the_power_to_sign_people_in_is_an_owning_act`. Break: in `src/fold.rs`, `give`, `if p.powers.contains(&powers::SIGN_PEOPLE_IN) {` becomes `if false && p.powers.contains(&powers::SIGN_PEOPLE_IN) {`.
- **read/write beyond grant**: Only the host's own key stands for the first Owner on a hosted vault with no owner key yet. Guard: `tests_second::only_our_host_key_stands_for_the_first_owner_while_no_owner_key_exists`. Break: in `src/fold.rs`, `person_signing`, `if host != key {` becomes `if false && host != key {`.
- **read/write beyond grant**: Taking back a Grant needs its giver, an Owner, its holder, or the take-back power. Guard: `tests_second::cards::taking_back_a_grant_needs_its_giver_an_owner_its_holder_or_the_take_back_power`. Break: in `src/fold.rs`, `may_restrict`, `if grant.giver == Giver::Person(by) || by_owner {` becomes `if true || grant.giver == Giver::Person(by) || by_owner {`.
- **read/write beyond grant**: once an owner key was held, our host's key no longer stands for the Owner in person_signing. Guard: `open::tests::the_owners_own_key_signs_a_risky_change_through_call_and_it_lands_once` (in `core-gate`). Break: in `src/fold.rs`, `person_signing`, `if people.owner_key_required() {` becomes `if false && people.owner_key_required() {`.
- **read/write beyond grant**: A Delegate holds no more than its grantor holds now, after the parent is narrowed. Guard: `tests::a_delegate_never_holds_more_than_its_grantor_holds_now`. Break: in `src/judge.rs`, `grant_gives`, `if g.kind.is_delegate() {` becomes `if false && g.kind.is_delegate() {`.
- **read/write beyond grant**: A Delegate under a proposal Grant gives no power to its holder. Guard: `fold::proposal_tests::a_delegate_under_a_proposal_grant_gives_no_power`. Break: in `src/judge.rs`, `grant_gives`, `.filter(|(is_proposal, _)| !*is_proposal)` becomes `.filter(|(is_proposal, _)| !*is_proposal || true)`.
- **read/write beyond grant**: A proposal Grant naming a Setting key is never an Owner's grant for that key. Guard: `fold::proposal_tests::a_proposal_grant_is_never_an_owners_grant_naming_a_setting_key`. Break: in `src/judge.rs`, `owner_grants_naming_keys`, `.filter(|g| !g.kind.is_proposal())` becomes `.filter(|g| !g.kind.is_proposal() || true)`.
- **read/write beyond grant**: which clock ends a Grant is said per kind; a support Grant ends on the recording clock. Guard: `tests::gr_9_a_support_grant_is_an_owners_and_ends_at_its_deadline`. Break: in `src/judge.rs`, `grant_gives`, `if g.kind.ends().is_some_and(|ends| now >= ends) {` becomes `if g.kind.ends().is_some_and(|ends| now >= ends) && !matches!(g.kind, GrantKind::Support { .. }) {`.
- **read/write beyond grant**: A pass is admitted on one machine only: the one it names. Guard: `tests::op_3_a_pass_is_admitted_on_one_machine_only`. Break: in `src/pass.rs`, `admitted_here`, `if machine != self.machine {` becomes `if false && machine != self.machine {`.
- **read/write beyond grant**: A pass is spent at most once, and a bound pass only by its act; the spend or the bind and the admission are one transaction. Guard: `tests::op_4_a_bound_pass_is_spent_only_by_its_act`. Break: in `src/pass.rs`, `spend`, `if self.state == PassState::Bound && self.bound_to != Some(act) {` becomes `if false && self.state == PassState::Bound && self.bound_to != Some(act) {`.
- **read/write beyond grant**: A spent, taken-back or ended pass never lives again. Guard: `tests::op_2_a_spent_taken_back_or_ended_pass_never_lives_again`. Break: in `src/rows.rs`, `rewrite_rows`, `&& pass_rank(old.state) >= pass_rank(new.state)` becomes `&& false && pass_rank(old.state) >= pass_rank(new.state)`.
- **cash leaves**: Deferred work runs only under its exact admitted grant, not another grant held. Guard: `tests_second::cards::deferred_work_runs_only_under_its_exact_admitted_grant`. Break: in `src/judge.rs`, `judge_under`, `match grant_gives(part, admitted, power, at, table, people, chain, now, false, 0, None) { Ok(Some((_, line_maxima))) => Verdict::Yes(Allowed { under: vec![Under { holder: *actor, basis: Basis::Grant(admitted), }], line_maxima, }), Ok(None) => refused(),` becomes `match holds(actor, power, at, part, table, people, chain, now, false) { Ok((_, line_maxima)) => Verdict::Yes(Allowed { under: vec![Under { holder: *actor, basis: Basis::Grant(admitted), }], line_maxima, }),`.
- **sole-copy data lost**: An epoch 1 pact match needs both Owners' own proofs over these exact terms. Guard: `tests::tests_pact::a_match_needs_both_owners_proofs_over_the_exact_terms`. Break: in `src/pact.rs`, `sign`, `if !both {` becomes `if !both && p.terms.epoch != 1 {`.
