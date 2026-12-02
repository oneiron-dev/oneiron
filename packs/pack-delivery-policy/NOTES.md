# pack-delivery-policy: notes of the first build and of its mend run

- Lines of Rust: 883 of code (`src/`, tests apart), 587 of tests (`src/tests.rs`, `tests/delivery/`). The mend run added
  47 of code and 113 of tests.
- `cargo check -p pack-delivery-policy` after a one-line edit, and its tests: see the mend run's hand-in (first build:
  0.32 s and 1.94 s, `tools/crate_seconds.sh`). `tools/test_change.py`: 35 tests, 0 failed, 0 ignored.
- Files opened outside the crate: see the hand-in.

## What it is
One read verb (`delivery.judge`), one hook (`delivery.before_send`, before `channels.send` and `mail.message.send`
by name), five NORMAL keys, no kind, no job, no effect, no port. The pure parts are `ladder` (now, quieter, later),
`repeat` (the key of the same thing), `pace` (rows over earlier deliveries).

## The gate (the brief, section 6)
| sentence | state | test, or the need |
|---|---|---|
| 1. window, quiet form, receipt `degraded` + key | NOT PASSED | G182, G33 (the hook is not handed the receiver's window, nor the platform's quiet word); DELIV-N1 is built (the core's landing 22) and the hook's half that applies the keys is the next run's. The pure rule: `a_quiet_form_is_taken_where_the_platform_has_one_unless_the_key_says_wait` |
| 2. held to the edge, let go, once after reopen | NOT PASSED | G181 (a hook's ask is refused "not built" in the Gate's `call/hooks.rs`), G182, the hook's half. Pure: `an_interrupt_is_held_to_the_latest_end_among_the_windows` |
| 3. repeat inside the cooldown dropped; a failed send suppresses nothing | NOT PASSED | the hook's half (the cooldown is handed since DELIV-N1 was built, and not applied yet); the delivery rows of `channels` are not landed. Pure: `a_repeat_inside_the_cooldown_is_dropped_and_after_it_goes`, `a_send_that_failed_suppresses_nothing_...` |
| 4. pace row of two a day: third waits `paced`, may be sent anyway | NOT PASSED | the hook's half, G181 (the wait with "send anyway" is an ask with a delay); G80 can wait. Pure: `a_send_over_a_pace_row_waits_until_the_period_lets_it` |
| 5. a person who picks the moment is not held; the row still named | NOT PASSED (hook) | G182, the hook's half. Through the Gate for oneself, the Owner's own row at his person place, an interrupt and an ambient send: `a_window_held_by_the_owner_holds_his_own_interrupt_to_its_edge_and_names_the_key`; pure: `a_send_a_person_picked_is_judged_on_the_interrupt_rung_so_its_row_is_named` |
| 6. an inferred state holds and opens no window | NOT PASSED | G182; no source of a person's active states is handed (busy is `calendar`'s; asleep, driving have none: the brief's doubt). Pure: `an_inferred_state_opens_no_window_that_a_stated_row_closes` |
| 7. `judge` about another person banded; an erased held turn is gone | NOT PASSED | G182 (another person's window is not readable: `judge` refuses `delivery.window_not_readable`, so no time is shown: `a_second_reader_who_must_not_see_does_not_see`); G181 for the held act |
| 8. the hook grants nothing; with the pack off a send goes as the Gate allows; no loss reached | PASSED on a stand-in send (the second reading's HIGH line: the next run proves it on `mail.message.send`) | `the_hook_grants_nothing_a_refused_send_stays_refused_and_with_the_pack_off_a_send_goes_as_the_gate_allows`; `the_declaration_has_five_normal_keys_one_read_verb_and_one_hook` (no effect declared) |

The window list at the vault and at the person is read as their union: the core meets a key whose superset is stricter
along the places (`a_window_at_the_vault_and_one_at_the_person_are_read_as_their_union`). A member that does not read
is named in `delivery.judge`'s answer with its word (`a_member_of_the_list_that_does_not_read_is_named_in_the_answer`);
the old code refused it at the write, which needs the core (DELIV-N5).

The four doors every pack owes: `installed_and_used_with_no_step_by_hand`, `after_close_reopen_and_tick_the_same_answer`,
`a_second_reader_who_must_not_see_does_not_see`, `an_erase_reaches_everything_the_pack_keeps_none`.

A test-only stand-in of `channels` (`tests/delivery/channels_stand_in.rs`) declares `channels.send` alone: a build
refuses a hook on a verb nobody declares, and `channels` has not landed. It proves nothing of channels; when
`pack-channels` lands it takes the file's place. The mail pack is a dev-dependency (landed).

## The old lines (old paths, `wc -l` at fc850abbb26)
| piece | old | new (code) |
|---|---|---|
| PORT the ladder | `delivery_window/evaluate.rs` 199, `window.rs` 127, `context.rs` 105 | `ladder.rs` 314 (with the door's merge) |
| PORT the door | `outbound/window_door.rs` 379 | the merge (in `ladder.rs`); the rest is the hook's half, NOT DONE |
| PORT the repeat key | `outbound_chokepoint/dedupe.rs` lines 94 to 176 (83) | `repeat.rs` 47 |
| REWRITE the declaration | `delivery_window/mod.rs` 41, `claims.rs` 175, `validate.rs` 176 | `declaration.rs` 85, `forms.rs` 132, `Window::read` |
| REWRITE pace rows | `connector_key/meter/rate_window.rs` 187 | `pace.rs` 94 |
| DROP the cooldown's bounds | `outbound_chokepoint/setting_keys.rs` 58 | none: `a_cooldown_of_zero_is_off_and_has_no_floor` (CHOICE[deliv-floor]) |

Rules kept, by old line: a span's minutes below 1440 and different (`Span::new`); `contains` with the wrap; the nominal
end; the walk of minute edges under the zone's offset at each edge (a fold, a gap) with the nominal end as the fall-back;
the rank (no known end, the later end, a stated row over an inferred one, the member's kind as the old predicate, then
the reason; old `restriction_rank`); the default reasons (`quiet_window`, `context_window`, `channel_window`); the
platform key normalised (`normalize_channel_key`); an ambient send never held; a send a person picked is judged on
the interrupt rung and let go, so its row stays as evidence (old `outbound/window_door.rs`, `evaluation_verb_class`);
a member that does not read restricts nothing and is named in the answer (old: the claim was refused at write;
DELIV-N5); an empty repeat key checks nothing; a send in flight suppresses whatever the time. Changed by the brief: a failed send suppresses nothing; no reservation kept; 0 is off.
Dropped with the push levels: the APNs ceiling and its rank (FIX 8819); the table of plain-chat platforms (FIX 7961).
Zones: `UTC` and a fixed offset (`+09:00`) are read as they are, with the walk of minute edges. A zone's name
(`Asia/Tokyo`) is not walked yet (DELIV-N3): as the old door did, it falls back to the offset the member carries
(`offset`, frozen when it was written; old `DoorClock::sample`) and keeps the nominal end (old `retry_at_after_zoned`);
a name without `offset` does not read and is named. The old rule "no usable local minute: an interrupt is held" has no
case left: the clock is the act's moment and every member that reads has an offset.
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
- The hook's half (the door): since the core's landing 22 the hook is handed its own keys (DELIV-N1 built) and adds
  its second note; it is not handed the receiver's window (G182), the platform's quiet word or the audience by class
  (G33), and cannot ask with a delay (G181). It applies no key yet: it adds one note and the send goes as the Gate
  allowed. Applying its keys and reading the earlier deliveries (`channels.delivery`, `mail.outgoing`) for a repeat and
  a pace is the next run's, once `channels` has landed.
- `delivery.judge` judges the window of the caller alone; about another person it refuses (G182) rather than answer
  from the wrong person's rows. It reads no counts yet (pace and repeat are the hook's next run). The forms no code
  answers yet say so in their doc (`JudgeArgs.from`, `.word`, `JudgeEnd::SuppressedRepeat`, `Paced`,
  `Judged::Banded`, `WaitBand`); `repeat.rs`, `pace.rs`, `more_restrictive` and `band_of` (about 200 lines) are
  reached by no door yet: they are the hook's next run's parts.
- No source of active states (busy, focus, driving, asleep) is handed: a member that holds only by a state holds
  nothing until one is (line for the lead).
- The notifier's push: no verb of the core's push is known by name to select; not selected.

## The names others lean on
In the job folder's `NAMES.md` (the mend run's folder holds the whole page again: the member's `offset`, the answer's
`unread` and the four `delivery.window_member.*` words; the keys `delivery.window` and `delivery.pace` with the form of one member and one
row, field by field; `delivery.judge`'s forms; the hook and the four words its notes end in).
