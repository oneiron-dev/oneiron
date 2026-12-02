# pack-trusted-contact (`trust`): notes after the second mend run

Three numbers, on the builders' machine: 633 lines of Rust, tests apart (1,055 before this run; about 40 copy other
packs' published forms field by field; 386 lines of tests, 677 before), against 2,258 old lines of the row; `cargo
check -p pack-trusted-contact` after a one-line edit 0.16 s, 0.16 s; its tests: build 0.3 s, run 0.6 s by `test_change.py`
(19 tests: 5 unit, 14 through the base host, one binary).

THE PACK IS CLOSED WHERE A CHECK CANNOT BE MADE, AND THE CLOSED PART IS NOT IN THE TREE. Nothing about a person
leaves, and no code that would send stands in the crate: the entry that hears a route to help stages nothing and
ends `trust.send_closed` (or `trust.no_live_relation`); `trust.propose` is a read that refuses
(`trust.propose_closed`). What works through the real Gate is the relation: name, accept, a new naming that voids the
acceptance, end by either party, list, and the erase of either party. Naming, accepting and ending are a HUMAN's own
acts (`trust.not_a_human` for an agent, proved on the shipped defaults). A reach is refused until a read can bind it
to the contact (`trust.reach_not_checked`).

## The gate, sentence by sentence (the brief, section 6)

PASSED is written only for a test through the base host and the real Gate that asserts on the side that matters.

| # | result | through the base host | why not |
|---|---|---|---|
| 1 | PART: NOT PASSED with G16 and the missing read of `channels` (below) | `installed_beside_egress_policy_a_naming_is_listed_named_at_version_one` (shipped defaults); `the_contact_accepts_the_shown_version_a_new_naming_voids_it_and_the_contact_ends_it` (Named to Live, version 2 Named, version 1 and "not adult" refused, Ended by the contact; parties at the vault's level, under the Owner's row "reversible work never asks", the power to accept given by `grant.give`); `a_person_who_is_not_the_owner_names_lists_and_ends_their_own_relation` (shipped defaults); `a_reach_is_refused_unchecked_and_no_stored_row_holds_a_text_handed_in_as_one`; `a_contact_not_shown_and_an_agent_as_contact_are_refused_with_one_word`; `a_person_put_out_of_the_vault_is_refused_as_a_contact_with_the_same_word`; `today_a_contact_at_another_place_is_not_given_the_relation_and_cannot_accept_it` (TRUST-N1, today's answer) | the contact accepts under a Grant, not through a link bound to the one row (G16); "with a reach": no published read of `channels` answers which contact a thread is bound to, so a reach is refused |
| 2 | NOT PASSED (C-2, G116, G10, TRUST-N2) | none | the send is closed and not in the tree; `egress.help` is read by the readers of its sources and such a row is not told to a hearer (C-2); a nested `egress.help.read` answers a second pack no row (EGRESS-CR-4) |
| 3 | NOT PASSED (C-2, G146, G29, G10, TRUST-N3, TRUST-N4, EGRESS-CR-4) | none | as 2; and "What the open send must do" |
| 4 | NOT PASSED (C-2) for the notice | `close_reopen_and_tick_list_the_same_relation_once_at_its_version` (the relation alone) | no notice is staged |
| 5 | NOT PASSED (C-2, G146, TRUST-N2, TRUST-N3) | none | no notice is staged |
| 6 | PART: NOT PASSED with TRUST-N1 and TRUST-N6 | `a_member_who_is_neither_party_is_listed_none_and_his_end_is_refused` | the VIEW is not asserted to withhold the row (TRUST-N1: the reader rule admits whoever reaches the place and reads the contact's row); a party who lost sight of the contact's row cannot end the relation (TRUST-N6); there is no notice to read |
| 7 | PART: the relation PASSED; the notice NOT PASSED (C-2) | `an_erase_of_the_person_with_the_body_switched_off_leaves_no_row_of_the_relation`, `an_erase_of_the_contact_with_the_body_switched_off_leaves_no_row_of_the_relation` (a marker put into the party's own row as its label, found there, the relation found by its key, the body switched off, the erase, then every stored row scanned: no row of the pack, none naming the relation, no entity or pack row holding the marker) | no notice is written in a real vault |
| 8 | PART: NOT PASSED (C-2, TRUST-N4) for a send | `a_stale_propose_frame_with_a_text_is_refused_and_nothing_holds_the_text` (a stale frame with a text refused `trust.unreadable`, a frame of ids `trust.propose_closed`, for the Owner and for an agent with the Delegate's power on the shipped policy; no ask open; no stored row holds the text); `a_signed_agent_with_the_members_powers_is_refused_at_name_accept_and_end` (shipped defaults: held, the Owner's yes, refused `trust.not_a_human`) | `trust.notify` is not in the tree, so "called by a person or an agent is refused" has no verb to call; money leaving: no send |

Also proved: `the_heard_kind_is_egress_policys_and_its_stored_form_reads_byte_for_byte` (against the REAL
`egress-policy`: the kind `trust` hears is one it declares; `HelpRow` of either tier reads as this pack's copy and
writes back to the same bytes). Unit only (`src/tests.rs`): the pin against a fixture of its bytes, the fixed words
against literal bytes (FIX 4435), the delivery rule and the retry edge (FIX 11660) as values, no verb declared undone
by another.

The four every pack owes: installed and used with no step by hand (the first test above); close, reopen and tick with
the same result once (sentence 4's test); a second reader who must not see is listed none (sentence 6's test; the
view's own denial: TRUST-N1); an erase reaches everything with the body switched off (sentence 7's tests).

## What the open send must do (one line for each of the reading's seven lines on the send)
The send is not in this crate. A run that opens it writes it under the guide's part on a send to people, with tests
through the base host, and only when each line below can be met:
1. The final check at the release (reading on old `trusted_contact_notice.rs` 282 to 324, 398 to 426, 482 to 500):
   at the moment the send is released, read the relation again (same version, Live, not ended), recheck both parties
   are in the vault (TRUST-N3), bind the send to the relation's row and revision (TRUST-N4), its audience to the
   admitted contact and its route to the agreed reach; in that order; end or re-naming retires every open ask.
2. A nested refusal settles the notice: a conclusive refusal of the send writes the notice Withdrawn in the same
   batch, never left Staged by `?`; a declined outer ask reaches the body as an outcome (TRUST-N2).
3. The kinds of a failed send told apart: retry only a conclusive, retryable non-delivery (no route, a refusal and
   proved absence are not one `Failed`: `channels` must tell them apart), not before `send_rules::retry_at` (the later
   of the floor and the channel's own edge; `channels` publishes no edge today).
4. The message to the person: the person is told of the ask and of a proved delivery by the published person-side
   post, a destination apart from the outgoing turn (old `trusted_contact.rs` 502 to 532, FIX 4422).
5. A withdrawal that travels: a notice withdrawn after its source is archived is a durable mark that a second
   machine honours, never a plain delete that comes back at the next exchange.
6. One indexed key per naming (old FIX 4423): one bounded lookup of a pending notice per relation and version, a set
   keyed by relation and version within one stretch; no reread of a relation's whole history.
7. The real `talk` forms: the post of the fixed words and its answer by `shared/names/talk.md` (none published), and
   English when the contact's language cannot be read (old dispatch 435 to 447), never a refusal.

## The missing read for a reach (sentence 1)
`channels.read` (`Threads`) answers a thread's platform, its outside id and its contact ADDRESSES; nothing answers
which Memory contact or vault person a thread is bound to. A reach becomes checkable when `channels` publishes a
read `thread -> bound contact id` (or `Thread.contact: Option<Id>`). Until then `trust.name` with a reach is refused
`trust.reach_not_checked` and stores nothing.

## Readers (sentence 6)
- `trust.relation`: `ReadersOfSources`, its one source the contact's row in Memory: the Owner, and whoever reaches the
  relation's place AND is shown the contact's row. Not "the two parties and nobody else" (TRUST-N1). Above the view
  the body gives a relation only to the proved actor who is a party of it, acting for themselves.
- A party who is no longer shown the contact's row is no longer given their relation and cannot end it (TRUST-N6).

## The table of old lines
| piece | mark | old lines | new lines |
|---|---|---|---|
| the relation (`T/trusted_contact.rs`) | PORT | 566 | 147 (`body/relation.rs`) |
| the notice (`T/trusted_contact_notice.rs`) | PORT of the rules only; the send DEFERRED | 697 | 45 + 53 (`body/notice.rs`, `send_rules.rs`) |
| the fixed words (`outbound/served_sink/content.rs` lines 12 to 54) | PORT | 43 | 16 + two files |
| the declaration (`T/mod.rs`, `T/tables.rs`, `verbs/trusted_contact.rs`, `trusted_contact_doors.rs`, `retry_edge.rs`) | REWRITE | 706 | 71 + 105 (`declaration.rs`, `lib.rs`) |
| forms (own and copied), shared helpers | new | - | 114 + 82 (`forms.rs`, `body/mod.rs`) |
| the credential (`T/trusted_contact_credential.rs`), the policy calling the notice | DROP | 277 | 0 |

## What stays after an erase, and why
- An erase of the person or of the contact takes the relation in the same commit, the body switched off: the key
  hangs on the person's row and the row names the contact's row as its source. The core's own receipts and marks keep
  the relation's KEY (the two ids); the write verbs answer ids and states only. No row of the pack holds a text.

## What is NOT done, each with its reason
- Every sentence that needs the send (2, 3, 4, 5 and the send of 8): the send is not in the tree ("What the open
  send must do").
- The entry that hears does not call `egress.help.read`: it is told no `egress.help` row (C-2), so it has no heard
  row's place to name, and the nested call answers a second pack no row (EGRESS-CR-4); the pack asks no power of it.
- An agent's write at a place where another human is a member is held for an ask the Owner's `open_asks` does not
  list (LEAD.md `agent-ask`): sentence 8's agent test is at the vault's level, where it is listed.
- No tier rule stands in the code: the tier is read by the closed send alone.

## The names other packs lean on
None lean on it. Changed in this run: the job folder's NAMES.md (written whole).
