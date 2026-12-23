# pack-delivery-policy: notes of the first build and of its mend runs

- Lines of Rust: 920 of code (`src/`, tests apart), 674 of tests (`src/tests.rs`, `tests/delivery/`). The fourth run
  added 22 and deleted 28 of code, added 42 and deleted 23 of tests.
- `cargo check -p pack-delivery-policy` after a one-line edit, and its tests: see the fourth run's hand-in.
- Files opened outside the crate: see the hand-in.

## What it is
One read verb (`delivery.judge`), one hook (`delivery.before_send`, before `channels.send` and `mail.message.send`
by name; `channels.send` waits until the channels pack is installed, and the install names it in its waits), five
NORMAL keys, no kind, no job, no effect, no port. The pack asks `run_before` of those two verbs and no other power:
its hook answers Continue (it declares no other outcome), and its body calls no verb and reads no row (the core's page 13, line 2). The pure parts are `ladder` (now, quieter, later),
`repeat` (the key of the same thing), `pace` (rows over earlier deliveries).

## The gate (the brief, section 6)
| sentence | state | test, or the need |
|---|---|---|
| 1. window, quiet form, receipt `degraded` + key | NOT PASSED | G182 (the hook is handed the SENDER's keys, never the receiver's window: "Not done", first line); for `channels.send`, the platform's `describe` (whether a send interrupts), which is not there yet; G33; the quiet form is a Rewrite, which needs the verb's own power (not asked). Pure: `a_quiet_form_is_taken_where_the_platform_has_one_unless_the_key_says_wait` |
| 2. held to the edge, let go, once after reopen | NOT PASSED | G181 (a hook's ask is refused "not built" in the Gate's `call/hooks.rs`), G182. An email send is ambient, never held and never noted (old `outbound/window_door.rs`, the frozen ambient set): `through_mail::an_email_send_is_ambient_inside_a_window_it_goes_with_no_note_of_a_hold`. Pure: `an_interrupt_is_held_to_the_latest_end_among_the_windows` |
| 3. repeat inside the cooldown dropped; a failed send suppresses nothing | NOT PASSED | G33 (a hook handed what the act it stands before sends: its conversation, turn and word); the lead's ruling: no `memory.read` and no read of mail's rows by the hook (a pack reads another pack's rows only through its declared read verb or a port). Pure: the repeat's key alone (`an_empty_part_of_the_key_checks_no_repeat`); the rule that judges a repeat is not in this build (no code called it) |
| 4. pace row of two a day: third waits `paced`, may be sent anyway | NOT PASSED | G181 (the wait with "send anyway" is an ask with a delay), the same half as sentence 3; G80 can wait. Pure: `a_send_over_a_pace_row_waits_until_the_period_lets_it` |
| 5. a person who picks the moment is not held; the row still named | NOT PASSED (hook) | G182. Through the Gate for oneself, the Owner's own row at his person place, an interrupt and an ambient send: `a_window_held_by_the_owner_holds_his_own_interrupt_to_its_edge_and_names_the_key` |
| 6. an inferred state holds and opens no window | NOT PASSED | G182; no source of a person's active states is handed (busy is `calendar`'s; asleep, driving have none: the brief's doubt). Pure: `an_inferred_state_opens_no_window_that_a_stated_row_closes` |
| 7. `judge` about another person banded; an erased held turn is gone | NOT PASSED | G182 (another person's window is not readable: `judge` refuses `delivery.window_not_readable`, so no time is shown: `a_second_reader_who_must_not_see_does_not_see`); G181 for the held turn |
| 8. the hook grants nothing; with the pack off a send goes as the Gate allows; no loss reached | PART: PASSED for "grants nothing" and "off"; NOT PASSED for a witness that the hook was asked with the pack on | `through_mail::the_hook_grants_nothing_a_refused_send_stays_refused_and_with_the_pack_off_a_send_goes_as_the_gate_allows` (the real `mail.message.send` of the landed mail pack: the stranger refused with the Gate's `grant.missing_power`, on and off; the Owner's sends counted at mail's stand-in service, on and off); `the_pack_asks_only_to_run_before_the_two_send_verbs_and_its_hook_declares_only_going_on` (it can stop no act); `the_declaration_has_five_normal_keys_one_read_verb_and_one_hook` (no effect). The "on" witness: the hook writes nothing until G182, and the Gate keeps no record of a hook that went on (DELIV-N6) |

The window list at the vault and at the person is read as their union: the core meets a key whose superset is stricter
along the places (`a_window_at_the_vault_and_one_at_the_person_are_read_as_their_union`). A member that does not read
is named in `delivery.judge`'s answer with its word (`a_member_of_the_list_that_does_not_read_is_named_in_the_answer`);
the old code refused it at the write, which needs the core (DELIV-N5).

The four doors every pack owes: `installed_and_used_with_no_step_by_hand`, `after_close_reopen_and_tick_the_same_answer`,
`a_second_reader_who_must_not_see_does_not_see`, `an_erase_reaches_everything_the_pack_keeps_none`.

The hook on `channels.send` waits for that pack (`through_mail::the_install_is_taken_without_the_channels_pack_and_names_the_send_verb_that_waits`).
The mail pack is a dev-dependency (landed); its own test set-up (`packs/pack-mail/tests/mail/harness.rs`, the
Gmail-shaped service on loopback) is read by path, not copied.

The strictest value of `delivery.window` holds the whole day (two members, 00:00 to 12:00 and 12:00 to 00:00 UTC), so
a row that cannot be read or a conflict reads as "hold" (`the_strictest_window_holds_an_interrupt_at_every_minute`).
Through the Gate no such row can be made today: `setting.set` refuses a value of another form (`setting.wrong_type`).
`delivery.pace` has no strictest: every row names one platform and the platforms are no closed list, so no list of
rows paces every send.

## The old lines (old paths, `wc -l` at fc850abbb26)
| piece | old | new (code) |
|---|---|---|
| PORT the ladder | `delivery_window/evaluate.rs` 199, `window.rs` 127, `context.rs` 105 | `ladder.rs` 314 (with the door's merge) |
| PORT the door | `outbound/window_door.rs` 379 | the merge (in `ladder.rs`); the rest is the hook's half, NOT DONE |
| PORT the repeat key | `outbound_chokepoint/dedupe.rs` lines 94 to 176 (83) | `repeat.rs` 20: the key; not the drop inside the cooldown |
| REWRITE the declaration | `delivery_window/mod.rs` 41, `claims.rs` 175, `validate.rs` 176 | `declaration.rs` 85, `forms.rs` 132, `Window::read` |
| REWRITE pace rows | `connector_key/meter/rate_window.rs` 187 | `pace.rs` 94 |
| DROP the cooldown's bounds | `outbound_chokepoint/setting_keys.rs` 58 | none (CHOICE[deliv-floor]) |

Rules kept, by old line: a span's minutes below 1440 and different (`Span::new`); `contains` with the wrap; the nominal
end, cut to the minute's edge, one end for every zone form (no offset this build reads changes inside a window, so the
old walk of minute edges under the zone's offset at each edge would find the same edge; it comes back with DELIV-N3);
the rank (no known end, the later end, a stated row over an inferred one, the member's kind as the old predicate, then
the reason; old `restriction_rank`); the default reasons (`quiet_window`, `context_window`, `channel_window`); the
platform key normalised (`normalize_channel_key`); an ambient send never held; a send a person picked is judged on
the interrupt rung and let go, so its row stays as evidence (old `outbound/window_door.rs`, `evaluation_verb_class`);
a member that does not read restricts nothing and is named in the answer (old: the claim was refused at write;
DELIV-N5); an empty repeat key checks nothing; a send in flight suppresses whatever the time. Changed by the brief: a failed send suppresses nothing; no reservation kept; 0 is off.
Dropped with the push levels: the APNs ceiling and its rank (FIX 8819); the table of plain-chat platforms (FIX 7961).
Zones: `UTC` and a fixed offset (`+09:00`, two ASCII digits a part, at most 14:00) are read as they are; a span with
no zone is read as UTC. A zone's name (`Asia/Tokyo`) is not walked yet (DELIV-N3): as the old door did, it falls back
to the offset the member carries (`offset`, frozen when it was written; old `DoorClock::sample`) and keeps the nominal
end (old `retry_at_after_zoned`): an hour off across summer time. The old rule "no usable local minute: an interrupt
is held" (old `outbound/window_door.rs`, fail closed) stands for a span whose zone is a name with no `offset`: it holds
an interrupt with no known end and `delivery.judge` names it (`delivery.window_member.zone_not_resolved`). A member that
holds by a state alone needs no zone and holds.
A window's old validity bounds (`valid_from`, `valid_to`, old `delivery_window/claims.rs` lines 127 to 136) and the
rule "approved, active, not stale" (lines 91 to 99) have no field: a Setting's row stands until its person changes it,
and the core's standing of the row replaces the claim's approval, lifecycle and staleness.
The old door's let-go (`LetGo`, ranked above a hold, old `outbound/window_door.rs` lines 360 to 367) has no end in
`Decision`: nothing carries a let-go to this pack today. A let-go is the answer to the Gate's ask (G181), and the Gate
owns it; when the hook's half asks, a send let go must not be held again by this hook.

## What stays after an erase
Nothing: the pack has no kind and no table, and `delivery.judge` is a read whose answer is not kept
(`an_erase_reaches_everything_the_pack_keeps_none` scans every stored row for the address it was asked about).

## Not done, and why
- THE HOOK HOLDS NOTHING AND NOTES NOTHING (the lead's ruling, fourth run). A window says when its OWNER may be
  interrupted; the Settings the hook is handed are those of the person the act is for, the sender. A note "the window
  holds this send" from the sender's own quiet hours would be a false line on a receipt, so until the hook is handed the
  receiver's window (G182) it writes no note about a window and holds nothing by one (the hold itself: G181). An email
  send is ambient in any case (old `outbound/window_door.rs`, the frozen ambient set, `"email" => verb == "send"`);
  whether a `channels.send` interrupts is its platform's `describe`, not there yet (`// NAMES[channels]` in `body.rs`).
  Not handed either: the platform's quiet word or the audience by class (G33); a quiet form is a Rewrite, which needs
  the verb's own power.
- The repeat and the pace (sentences 3 and 4): open, G33 (a hook handed what the act it stands before sends);
  `mail.message.send`'s arguments name the outgoing row alone. By the lead's ruling the hook reads no row of mail's and
  asks no `memory.read`: a pack reads another pack's rows only through its declared read verb or a port.
- Reached by no door yet, each with the piece that will call it: `repeat.rs` and `pace.rs`, ported modules that no
  door reaches (the hook's repeat and pace, G33 above); `more_restrictive` (the hook's hold, which merges the decision carried from the draft: G181);
  `band_of` and `Judged::Banded` (`delivery.judge` about another person: G182). The forms no code answers yet say so
  in their doc (`JudgeArgs.from`, `.word`, `JudgeEnd::SuppressedRepeat`, `Paced`, `Judged::Banded`, `WaitBand`).
- No source of active states (busy, focus, driving, asleep) is handed: a member that holds only by a state holds
  nothing until one is (line for the lead).
- The notifier's push: no verb of the core's push is known by name to select; not selected.

## The names others lean on
In the job folder's `NAMES.md` (the third run's folder holds the whole page again: the member's `offset`, the answer's
`unread` named by the member's own `from`, `to` and `reason`, and the five `delivery.window_member.*` words; the keys `delivery.window` and `delivery.pace` with the form of one member and one
row, field by field; `delivery.judge`'s forms; the hook and the four words its notes will end in; since the fourth run the hook declares Continue alone).
