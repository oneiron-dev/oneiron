# pack-trusted-contact (`trust`): notes after the mend run of the put-out ruling (landing 56)

Three numbers, on the builders' machine: 678 lines of Rust, tests apart (659 before this run: the body's
`reads_input` and its one decoder; other packs' published forms are types of `forms-egress-policy` and `forms-channels`;
562 lines of tests, 492 before), against 2,258 old lines of the row; `cargo check -p pack-trusted-contact` after a one-line edit and its
tests: see the job's hand-in (`test_change.py`: 24 passed, the binary 1.9 s). 24 tests: 6 unit; 18 in the one binary
under `tests/`, of which 17 open a vault through the base host and one
(`the_heard_kind_is_egress_policys_and_its_stored_form_reads_byte_for_byte`) compares forms and opens none.

THE PACK IS CLOSED WHERE A CHECK CANNOT BE MADE, AND THE CLOSED PART IS NOT IN THE TREE. Nothing about a person
leaves, and no code that would send stands in the crate: the entry that hears a route to help stages nothing and
ends `trust.send_closed` (or `trust.no_live_relation`); `trust.propose` is a read that refuses
(`trust.propose_closed`). What works through the real Gate is the relation: name, accept, a new naming that voids the
acceptance, end by either party, list, and the erase of either party. Naming, accepting and ending are a HUMAN's own
acts by their own call (`trust.not_a_human` for an agent; `trust.called_by_a_body` for a call another pack's body
makes in a human's act). A reach is refused until a read can bind it to the contact (`trust.reach_not_checked`).
THE RELATION IS NOT PRIVATE TO ITS TWO PARTIES TODAY: see "Readers".

## The gate, sentence by sentence (the brief, section 6), from the tests at the last commit

PASSED is written only for a test through the base host and the real Gate that asserts on the side that matters.
No sentence is PASSED whole today.

| # | result | what the named tests witness | what they do NOT witness |
|---|---|---|---|
| 1 | PART; NOT PASSED with G16 and the missing read of `channels` (below) | `installed_beside_egress_policy_a_naming_is_listed_named_at_version_one` and `a_person_who_is_not_the_owner_names_lists_and_ends_their_own_relation`: the caller's answers on the shipped defaults; `the_contact_accepts_the_shown_version_a_new_naming_voids_it_and_the_contact_ends_it`: the caller's answers Live then Named at version 2, the stale and the not-adult acceptance refused, then the stored row Ended by the contact; `a_reach_is_refused_unchecked_and_no_stored_row_holds_a_text_handed_in_as_one`, `a_contact_not_shown_and_an_agent_as_contact_are_refused_with_one_word`, `a_person_put_out_of_the_vault_is_refused_as_a_contact_with_the_same_word`, `today_a_contact_who_is_not_shown_their_own_row_is_not_given_the_relation_and_cannot_accept_it`; the same accept test then has the person end it again: the same answer, the stored row unchanged; `a_contact_put_out_ends_the_relation_and_let_back_in_it_is_live_only_after_a_new_naming_and_acceptance` and `a_person_put_out_ends_the_relation_and_let_back_in_it_is_live_only_after_a_new_naming_and_acceptance` (below, "A party put out, and let back in") | the contact accepts under a Grant given by `grant.give` and the Owner's "reversible work never asks", not through a link bound to the one row (G16: the core admits link proof only for People's invite); no reach can be named (no read binds a thread to a contact), so neither a stale acceptance after a change of reach nor "with a reach" is tested |
| 2 | NOT PASSED (C-2, G116, G10, TRUST-N2, EGRESS-CR-4) | none | no ask to the person, no refusal of an Owner's answer, no `talk.post`, no open ask with no send: the send is not in the tree; the hearing gives another pack's rows only of a kind read by anyone in the place, and `egress.help` is read by the readers of its sources |
| 3 | NOT PASSED (C-2, G146, G10, G29, TRUST-N3, TRUST-N4, EGRESS-CR-4) | `the_fixed_words_are_picked_by_the_primary_subtag` (unit): the bytes picked, alone | no service count, no bytes at a service, no audience receipt, no message to the person; the subject's standing yes and the derived-fact release are not in the Gate |
| 4 | NOT PASSED (C-2) for the notice | `close_reopen_and_tick_list_the_same_relation_once_at_its_version`: one relation listed after two ticks; `the_heard_kind_is_egress_policys_and_its_stored_form_reads_byte_for_byte`: the kind is declared and its form reads both ways | no help row committed, nothing staged, no send replayed or counted |
| 5 | NOT PASSED (C-2, G146, TRUST-N2, TRUST-N3) | `sent_is_only_a_delivered_outcome_and_only_a_failure_is_tried_again`, `a_retry_waits_for_the_later_of_the_floor_and_the_channels_edge`, `the_delivery_state_reads_the_published_bytes_of_each_variant` (unit): local values only | no staged notice; no ending or taking back against a service; no outcome across the retry edge |
| 6 | NOT PASSED with TRUST-N1 (G95) for the view; PART for the list's answer; TRUST-N6 | `a_member_who_is_neither_party_is_listed_none_and_his_end_is_refused`: a nonparty is LISTED none, his end refused, the stored row unchanged; its other-place probe is refused at the Grant, not by the rows | the VIEW gives the row to a member who reaches its place and is shown the contact (core `view.rs`, the rule `ReadersOfSources`: no party check); no door shows it (below, "Readers"); a party who lost sight of the contact cannot end (TRUST-N6); no notice to read |
| 7 | PART: the relation's rows; the notice NOT PASSED (C-2, and a foreign source in a batch) | `an_erase_of_the_person_with_the_body_switched_off_leaves_no_row_of_the_relation`, `an_erase_of_the_contact_with_the_body_switched_off_leaves_no_row_of_the_relation`: the marker found in the party's own `memory.entity` row before; after the erase, the body switched off, no row of the pack stands or names the relation, and no row of ANY table holds the marker but `people.invitation` (named below) | People's invitation row keeps the label the Owner wrote (the erase of Memory's row does not take it; no row of the pack's); no notice exists, and a batch may name its own plain-table row as a source but not `egress.help`'s |
| 8 | PART: the relation's frames; its held half PASSED for a stale frame and for a held write that ends done, NOT PASSED with TRUST-N8 for a held write its body refuses at the resume; the send NOT PASSED (C-2, TRUST-N4) | `a_stale_propose_frame_with_a_text_is_refused_and_nothing_holds_the_text`: the Owner's stale and typed refusals, an agent's stale refusal (the Delegate given by `grant.give`, the Owner's act), no ask open, no stored row with the text; `an_agents_stale_name_frame_is_refused_before_any_hold_and_today_a_refused_held_one_keeps_its_frame`: the agent's stale frame refused `gate.input_unreadable` before any hold (the body's `reads_input`), no ask, the text in no row of any table, the Gate's included; then TODAY's truth: a well-formed naming held and refused at the resume keeps its frame in `gate.held`; `a_held_accept_that_ends_done_keeps_no_held_row_past_its_end`; `a_signed_agent_with_the_members_powers_is_refused_at_name_accept_and_end` (a write's refusal, not a notify); `a_name_an_accept_and_an_end_that_a_body_calls_in_a_humans_act_are_refused_and_change_no_relation` | `trust.notify` and the payer's send do not exist; `egress.judge` takes the caller's text, not a ref; a held act its body refuses at the resume stays in `gate.held` with its frame (TRUST-N8; a frame of today's forms holds ids, a number and flags only) |

The four every pack owes: installed and used with no step by hand (the first test above); close, reopen and tick with
the same result once (sentence 4's test); a second reader who must not see is LISTED none, and his view is not
denied (TRUST-N1); an erase reaches the relation with the body switched off (sentence 7's tests).

## What the open send must do
The send is not in this crate. A run that opens it writes it under the guide's part on a send to people, with tests
through the base host, and only when each line below can be met:
0. No notice for a relation that ended by a put-out, nor after a let-back-in until a NEW naming and a NEW acceptance
   stand (the chief's ruling of 3 Dec 2026); at the release, both parties' standing is read again.
1. The final check at the release (old `trusted_contact_notice.rs` 282 to 324, 398 to 426, 482 to 500): at the
   moment the send is released, read the relation again (same version, Live, not ended), recheck both parties are in
   the vault (TRUST-N3), bind the send to the relation's row and revision (TRUST-N4), its audience to the admitted
   contact and its route to the agreed reach; in that order; end or re-naming retires every open ask.
2. A nested refusal settles the notice: a conclusive refusal of the send writes the notice Withdrawn in the same
   batch, never left Staged by `?`; a declined outer ask reaches the body as an outcome (TRUST-N2).
3. The kinds of a failed send told apart: retry only a conclusive, retryable non-delivery, never an `Unknown`, not
   before `send_rules::retry_at`.
4. The message to the person: the person is told of the ask and of a proved delivery by the published person-side
   post, a destination apart from the outgoing turn (old `trusted_contact.rs` 502 to 532, FIX 4422).
5. A withdrawal that travels: a notice withdrawn after its source is archived is a durable mark that a second
   machine honours, never a plain delete that comes back at the next exchange.
6. One indexed key per naming (old FIX 4423).
7. The real `talk` forms: the post of the fixed words and its answer by `shared/names/talk.md` (none published), and
   English when the contact's language cannot be read (old dispatch 435 to 447), never a refusal; only a valid notice
   reference reaches the language selector (old `outbound/served_sink/content.rs` 45 to 54 refused a prefix with a
   suffix that is not a colon).
8. ONE PENDING NOTICE PER PERSON, CONTACT AND VERSION (old `trusted_contact_notice.rs` 89 to 142, `notice_dedupe_key`
   at 136): before staging, one bounded lookup of a pending notice by that key; a second route to help for the same
   naming stages nothing. The entry that hears does ONE lookup per subject per stretch, never a scan of every help
   row times every relation (today's `body/notice.rs` scans a person's relations for each help row; `View::scan`
   reads them all, `break` limits nothing).
9. THE LIVE AGREEMENT IS CHECKED AGAIN AT THE RELEASE (old `trusted_contact_notice.rs` 285 to 324, 398 to 426): the
   relation read at the release, at the version the notice was staged for, Live and not ended; else the notice is
   withdrawn and nothing leaves.
10. A LET-GO IS TOLD APART FROM A KEPT DISPATCH (old `trusted_contact_notice.rs` 512 to 548, FIX 11660 at 543): a
   suppressed or let-go send ends the notice Withdrawn; a kept dispatch that failed conclusively is tried again not
   before the later of the floor (`RETRY_AFTER_SECONDS`, 60, a NORMAL vault key `trust.retry.after` when scheduling
   exists, default 60) and the channel's own retry edge from its receipt; an unknown outcome stays out of the retry
   path.
11. THE AGREED REACH IS BOUND, NOT ONLY THE THREAD'S CONTACT: a published `thread -> contact id` alone does not bind
   it. `channels.send` takes ALL of a thread's addresses and `channels.thread.bind` can change the outside
   conversation under the same thread id (`shared/names/channels.md`, the verbs `channels.send` and
   `channels.thread.bind`). The relation stores the agreed channel and address (old `TrustedContactReach`: channel,
   verb, target), and the release checks that the thread's single audience and its binding revision are still the
   agreed ones; a change is a new version that needs a new acceptance.

## The missing read for a reach (sentence 1)
`channels.read` (`Threads`) answers a thread's platform, its outside id and its contact ADDRESSES; nothing answers
which Memory contact or vault person a thread is bound to. A reach becomes checkable when `channels` publishes a
read `thread -> bound contact id` (or `Thread.contact: Option<Id>`). Until then `trust.name` with a reach is refused
`trust.reach_not_checked`, FIRST (before the caller's proof, the old order) and stores nothing. The old code refused
a MISSING address too (old `trusted_contact.rs` 83 to 88); here a naming with no reach stands and reaches no one: when
the read lands, a naming with no reach is refused as the old code did, and no Live relation lacks one. The old
address byte cap is not carried: the reach is an id.

## Readers (sentence 6)
- `trust.relation`: `ReadersOfSources`, its one source the contact's row in Memory: the Owner, and whoever reaches
  the relation's place AND is shown the contact's row. That is WIDER than its two parties: a member at the vault's
  level who is neither party and is shown the contact is given the row by his view (core `core-gate-read`
  `view.rs`, the rule of a pack's own plain table; `core-scope` `reader.rs`: no party check). A rule of the two
  parties alone is TRUST-N1 (G95). Above the view the body ANSWERS a relation only to a party of it, acting for
  themselves: that narrows the list's answer, not the view.
- No door shows the view's gift today: the view gives another pack's body no row of this table (only a heard kind
  read by anyone in the place), and the test set-up has no read as a person. A door that turns round with TRUST-N1
  needs a read of the core's own as a given person.
- A party who is no longer shown the contact's row is no longer given their relation and cannot end it (TRUST-N6).

## The table of old lines
| piece | mark | old lines | new lines |
|---|---|---|---|
| the relation (`T/trusted_contact.rs`) | PORT | 566 | 162 (`body/relation.rs`) |
| the notice (`T/trusted_contact_notice.rs`) | PORT of the rules only; the send DEFERRED | 697 | 45 + 53 (`body/notice.rs`, `send_rules.rs`) |
| the fixed words (`outbound/served_sink/content.rs` lines 12 to 54) | PORT | 43 | 16 + two files |
| the declaration (`T/mod.rs`, `T/tables.rs`, `verbs/trusted_contact.rs`, `trusted_contact_doors.rs`, `retry_edge.rs`) | REWRITE | 706 | 71 + 109 (`declaration.rs`, `lib.rs`) |
| forms (its own), shared helpers | new | - | 121 + 82 (`forms.rs`, `body/mod.rs`) |
| the credential (`T/trusted_contact_credential.rs`), the policy calling the notice | DROP | 277 | 0 |

## What stays after an erase, and why
- An erase of the person or of the contact takes the relation in the same commit, the body switched off: the key
  hangs on the person's row and the row names the contact's row as its source. The core's own receipts and marks keep
  the relation's KEY (the two ids); the write verbs take and answer ids, a version and states only. No row of the
  pack holds a text.
- A FRAME THE PACK CANNOT READ IS NEVER HELD (TRUST-N7, landing 53): the body's `reads_input` decodes the
  arguments of `trust.name`, `trust.accept`, `trust.end` and `trust.propose` whole as their forms, the same reading
  as the call's own; a stale form, or a text where an id stands, is refused `gate.input_unreadable` before a hold,
  and no row of any table keeps it. A well-formed held write that ends done leaves no row of `gate.held`; one its
  body refuses at the resume stays there with its frame (TRUST-N8): ids, a number and flags only.
- `people.invitation` keeps the label the Owner wrote when he invited a party after the erase of the party's
  Memory row: People's row, not the pack's, taken by People's own erase of a person, not by this one.

## A party put out, and let back in (the owner's rulings)
- The chief's ruling of 3 Dec 2026 (by landing 53's rule, no standing permission comes back by itself after a
  put-out): a relation does NOT stand live through a put-out. The pack ENDS it (its states say Ended truly; it has no
  held state): the one job that hears lists `people.person` beside `egress.help`, and a person's row written or
  changed that shows them out of the vault ends every relation they are the person or the contact of, `ended_by:
  PutOut` (a word, no content), at the place it stood. After `people.let_back_in` nothing comes back: the old
  acceptance is refused `trust.not_the_naming_shown`; a NEW naming (version 2) and a NEW acceptance make it live
  (`a_contact_put_out_ends_the_relation_and_let_back_in_it_is_live_only_after_a_new_naming_and_acceptance`,
  `a_person_put_out_ends_the_relation_and_let_back_in_it_is_live_only_after_a_new_naming_and_acceptance`).
- Where the pack is not told (a row its job is not shown): `accept`, `list` and the read of a route to help check
  both parties' shown `people.person` rows and treat a relation with a party not standing in as not live (`list`
  gives it as Named); a party whose row is not shown is taken as it stands: NOT PASSED with TRUST-N3.

## What is NOT done, each with its reason
- Every sentence that needs the send (2, 3, 4, 5 and the send of 8): the send is not in the tree ("What the open
  send must do").
- The entry that hears does not call `egress.help.read`: it is told no `egress.help` row (C-2), so it has no heard
  row's place to name, and the nested call answers a second pack no row (EGRESS-CR-4); the pack asks no power of it.
- An agent's write at a place where another human is a member is held for an ask the Owner's `open_asks` does not
  list (LEAD.md `agent-ask`): sentence 8's agent test is at the vault's level, where it is listed.
- No tier rule stands in the code: the tier is read by the closed send alone.
- `send_rules.rs` and `fixed_words::line_for` have no caller in the crate but the unit tests: they are the rules
  the send to come uses ("What the open send must do", 3 and 7), kept so that the send does not port them again.

## The names other packs lean on
None lean on it. Changed in this run: `trust.accept` takes `trust.form.accept_by_ids`, `trust.end` takes
`trust.form.relation_by_ids` (the relation by its person's and contact's ids), the version is a `u64`; two new
words, `trust.called_by_a_body` and `trust.no_next_version` (the job folder's NAMES.md, written whole).
