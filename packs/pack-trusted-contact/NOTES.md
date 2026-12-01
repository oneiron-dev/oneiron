# pack-trusted-contact (`trust`): notes of the first build

Three numbers, on the builders' machine: 1,020 lines of Rust, tests apart (of them about 150 copy other packs'
published forms field by field; 585 lines of tests), against 2,258 old lines of the row; `cargo check -p
pack-trusted-contact` after a one-line edit 0.31 s, 0.32 s, 0.32 s; its tests 2.3 s to 2.6 s (20 tests: 13 on the
bench, 7 through the base host, one binary).

## The gate, sentence by sentence (the brief, section 6)

| # | result | test(s) | why not |
|---|---|---|---|
| 1 | NOT PASSED (G16) | `a_new_reach_is_the_next_version_and_a_party_ends_the_relation`, `installed_and_used_with_no_step_by_hand` (gate); `a_new_reach_is_the_next_version_that_voids_the_acceptance`, `only_an_adult_contact_named_by_another_person_accepts` (bench) | the contact's acceptance through a link bound to the row (G16): no caller can reach `trust.accept` today; naming, versions and the end pass through the base host |
| 2 | NOT PASSED (C-2, G116, G10; waits for the read verb of egress-policy) | the path: `a_heard_route_to_help_makes_exactly_one_send_of_the_fixed_words_counted_at_the_far_side` (bench) | the heard row is not told (C-2); the ask goes to the Owner, not the person (G116); `egress.help.read` is not published |
| 3 | NOT PASSED (C-2, G146, G29; waits for the read verb of egress-policy) | the path on the bench, as above (one send counted at the stand-in, the words in the contact's language) | "just tell" is no Grant a person can give a pack (G146); no notice reaches a send through the core |
| 4 | NOT PASSED (C-2; waits for the read verb of egress-policy) | `two_routes_to_help_while_a_notice_is_pending_make_one_notice`, the replay half of the send test (bench) | the stage after a close and reopen is the feed's cursor (C-2) |
| 5 | NOT PASSED (C-2, G146, TRUST-N2) | `an_ended_relation_withdraws_the_staged_notice_and_nothing_leaves`, `a_failed_send_is_tried_again_after_the_key_and_an_unknown_one_is_not_sent_again`, `a_send_made_in_an_earlier_run_of_the_act_is_not_made_again` (bench) | no notice is staged through the core; the give taken back is G146 |
| 6 | NOT PASSED (TRUST-N1) | `a_member_who_is_neither_party_lists_no_relation` (gate) | `AnyoneInThePlace` at the person's own place PROVES: a Member given the role at that place lists no relation he is not a party of, and a Member of another place is refused. It does NOT prove: that the core's view keeps the row from anyone who reaches that place (it gives it; the body's own party filter hides it), nor that the contact can list it from their own place; no notice can be staged in a real vault to read (C-2) |
| 7 | NOT PASSED (C-2; the erase of a PERSON) | `an_erase_of_the_relation_with_the_body_switched_off_leaves_no_row_of_it` (gate), `the_stored_notice_holds_refs_and_a_state_and_no_word` (bench) | the erase of a relation row leaves no row of the pack (scan of every stored row); an erase of the person is no move of the core a pack's row can hang on; no notice can be staged in a real vault |
| 8 | NOT PASSED (C-2) | `trust_notify_called_by_a_person_is_refused` (gate, `gate.no_such_verb`), `trust_propose_hands_in_no_verdict_and_keeps_no_word_of_the_text` (gate), `notify_and_settle_are_refused_to_a_person`, `a_route_to_help_with_no_live_relation_stages_nothing` (bench) | the refusals pass; "with no live relation nothing leaves" needs the heard row (C-2). `trust.propose`'s form carries no verdict. Money: no verb of this pack declares money leaving; the hold is `channels.send`'s and `egress.judge`'s on their own lines |

The four every pack owes: installed and used with no step by hand (`installed_and_used_with_no_step_by_hand`); close,
reopen and tick with the same result once (`close_reopen_and_tick_give_the_same_relation_once`); a second reader who
must not see does not (`a_member_who_is_neither_party_lists_no_relation`, in the same place with the power and from
another place without it); an erase reaches everything, with the body switched off
(`an_erase_of_the_relation_with_the_body_switched_off_leaves_no_row_of_it`: the reach's bytes are found in a stored row
first, then in none).

## Readers (G95, sentence 6)
- `trust.relation`: `AnyoneInThePlace`, at the person's own place (the place `trust.name` is called at), which only the
  person and the Owner reach. What sentence 6 then proves: a Member who is not a party, given the role at that place,
  lists none (the body lists only rows the caller is a party of), and a Member of another place is refused. What it
  does NOT prove: the core's view gives the row to anyone who reaches the place; the contact, a person of the vault at
  another place, cannot list it. "The two parties and nobody else" is TRUST-N1.
- `trust.notice`: `ReadersOfSources`, sources the `egress.help` row and the relation, every write through
  `put_table_row`: read by whoever reads both, taken by an erase of either (the line NEW).

## The table of old lines
| piece | mark | old lines | new lines |
|---|---|---|---|
| the relation (`T/trusted_contact.rs`) | PORT | 566 | 96 (`body/relation.rs`) |
| the notice (`T/trusted_contact_notice.rs`) | PORT | 697 | 237 (`body/notice.rs`) |
| the fixed words (`outbound/served_sink/content.rs` lines 12 to 54) | PORT | 43 | 16 + two files |
| the declaration (`T/mod.rs`, `T/tables.rs`, `verbs/trusted_contact.rs`, `trusted_contact_doors.rs`, `retry_edge.rs`) | REWRITE | 706 | 105 + 131 (`declaration.rs`, `lib.rs`) |
| forms (own and copied) | new | - | 323 + 110 (`forms.rs`, `body/mod.rs`) |
| the credential (`T/trusted_contact_credential.rs`), the policy calling the notice | DROP | 277 | 0 |
The old file's rules kept, by its numbers: FIX 4423 (one pending notice per naming), FIX 9774 and 9775 (the agreement
read again at the send: same version, live, not ended), FIX 4435 (the line by primary subtag, English otherwise),
FIX 9775's erase (by sources). Constants: 60 s of `retry_edge.rs` is `trust.retry.after`; 512 and 256 bytes are not
carried (no address or rule's ref is held).

## What stays after an erase, and why
- An erase of a relation row leaves no row of the pack; the core's own receipts, its erase mark and the Gate's kept
  answers keep the relation's KEY (an id; the write verbs answer ids and states only).
- A notice goes with an erase of its `egress.help` row or its relation (it names both as sources). It holds no text.
- The fixed words are written as a turn of the agreed thread by `talk.turn.post`: that turn is talk's row.

## What is NOT done, each with its reason
- The message that tells the person (asked, sent): `talk` has no names; which thread a pack's own act posts to for a
  person is not in `briefs/talk.md`. NAMES[talk].
- The power for `talk.turn.post` is the verb's own name: `briefs/talk.md` says `talk.post`, but a power is declared only
  by a verb of its name, so an install that asks `talk.post` is refused (`pack.unknown_reference`).
- A DECLINED NOTICE, TODAY (TRUST-N2): a `trust.notify` act that ends refused (the person answers no, or a nested
  verb refuses) is not told to the body, so its notice stays `Staged`. Later routes to help for the SAME naming collapse
  into it (old FIX 4423) until one of these, each a real event and no guess: the person names the contact again (a new
  version is not collapsed into an older one), either party ends the relation, or the `egress.help` row it rests on is
  archived or erased (the notice goes). Nothing leaves in that time. The old code closed an answered ask and opened a
  new one at the next crisis. Arming the send again at each later route would end the swallowing but ask the person
  twice while an ask is still open, which the old file forbids ("a second crisis before the person answers is told to
  them, not asked twice"); neither is built. Line `declined-1` asks the lead for the ruling.
- A nested `talk.turn.post` that commits and a `channels.send` that then refuses: whether the inner turn stays is the
  Gate's; the outer act ends refused and the notice stays `Staged`.
- `trust.settle` reads the delivery after `trust.retry.after`: the brief names that key for a retry of a notice proved
  not delivered; reading a send still under way again after the same wait is this build's choice (no other key added).
  The alternative, hearing `channels.delivery`, is another pack's plain table (C-2).
- "An erase of the person" (no move of the core a pack's row can hang on).
- A RULE OF THE OLD FILE NOT KEPT: the send rechecked that both the person and the contact are still live persons of
  the vault (FIX 4325, FIX 9775). `people.read` is the core's verb and its forms are not in `core-pack-api`, and a
  person put out is a core kind the feed does not tell: TRUST-N3. Today a notice to a contact who was put out still
  goes if the relation stands; either party's `trust.end` stops it.
- FIX 11660 (a retry never before the time the channel's receipt names) is not kept: `channels`' published forms
  (`Sent`, `Delivery`) carry no retry time; the retry waits `trust.retry.after` alone.
- The person and the agent "told in their inboxes" at every firing (old FIX 4422) is the message to the person above
  (NAMES[talk]).
- The tier of the route to help is read and not used by the body: whether a notice goes with no ask ("just tell" at
  the tier imminent) is the Gate's, on the person's Grant (G146, G10); the body cannot hand the Gate the tier.
- `trust.settle` after a send whose answer was not at hand finds the delivery as the one delivery of the notice's own
  turn (the turn is posted for that notice alone).
- Sentences 2 to 5 through the core: C-2, and `egress.help.read` (announced, not published).

## The names other packs lean on
None lean on it. Its names are in the job folder's NAMES.md (commit 7c21a8cb); `Notice` gained `turn: Option<RowKey>`
at its end since.

## Stand-ins
- Bench (`src/tests.rs`): `egress.help.read`, `persona.expression.get`, `talk.turn.post` and `channels.send` answer in
  the forms of `shared/names/` (egress-policy, persona, channels) and `briefs/talk.md` section 2; `channels.send`
  answers `Sent` with a `service_id` only for `Delivered`, as its names say a delivery is delivered only with the
  service's id. Memory's `put_table_row` is put as drafted, its sources asserted present.
- Base host (`tests/trusted_contact/stand_in.rs`): the four packs declared from the same names, bodies that refuse.
