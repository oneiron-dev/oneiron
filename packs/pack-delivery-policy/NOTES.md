# pack-delivery-policy: notes of the first build

- Lines of Rust: 836 of code (`src/`, tests apart), 474 of tests (`src/tests.rs`, `tests/delivery/`).
- `cargo check -p pack-delivery-policy` after a one-line edit: 0.32 s; its tests: 1.94 s (`tools/crate_seconds.sh`, once,
  on the builders' machine under a load near 30). `tools/test_change.py`: 30 tests, 0 failed, 0 ignored.
- Files opened outside the crate: see the hand-in.

## What it is
One read verb (`delivery.judge`), one hook (`delivery.before_send`, before `channels.send` and `mail.message.send`
by name), five NORMAL keys, no kind, no job, no effect, no port. The pure parts are `ladder` (now, quieter, later),
`repeat` (the key of the same thing), `pace` (rows over earlier deliveries).

## The gate (the brief, section 6)
| sentence | state | test, or the need |
|---|---|---|
| 1. window, quiet form, receipt `degraded` + key | NOT PASSED | DELIV-N1, G182, G33 (the hook is not handed its keys, nor the receiver's window, nor the platform's quiet word). The pure rule: `a_quiet_form_is_taken_where_the_platform_has_one_unless_the_key_says_wait` |
| 2. held to the edge, let go, once after reopen | NOT PASSED | G181 (a hook's ask is refused "not built" in the Gate's `call/hooks.rs`), DELIV-N1, G182. Pure: `an_interrupt_is_held_to_the_latest_end_among_the_windows` |
| 3. repeat inside the cooldown dropped; a failed send suppresses nothing | NOT PASSED | DELIV-N1 (the cooldown is not handed); the delivery rows of `channels` are not landed. Pure: `a_repeat_inside_the_cooldown_is_dropped_and_after_it_goes`, `a_send_that_failed_suppresses_nothing_...` |
| 4. pace row of two a day: third waits `paced`, may be sent anyway | NOT PASSED | DELIV-N1, G181 (the wait with "send anyway" is an ask with a delay); G80 can wait. Pure: `a_send_over_a_pace_row_waits_until_the_period_lets_it` |
| 5. a person who picks the moment is not held; the row still named | NOT PASSED (hook) | DELIV-N1, G182. Through the Gate for oneself: `a_window_held_by_the_owner_holds_his_own_interrupt_to_its_edge_and_names_the_key` (`delivery.judge`) |
| 6. an inferred state holds and opens no window | NOT PASSED | G182; no source of a person's active states is handed (busy is `calendar`'s; asleep, driving have none: the brief's doubt). Pure: `an_inferred_state_opens_no_window_that_a_stated_row_closes` |
| 7. `judge` about another person banded; an erased held turn is gone | NOT PASSED | G182 (another person's window is not readable: `judge` refuses `delivery.window_not_readable`, so no time is shown: `a_second_reader_who_must_not_see_does_not_see`); G181 for the held act |
| 8. the hook grants nothing; with the pack off a send goes as the Gate allows; no loss reached | PASSED | `the_hook_grants_nothing_a_refused_send_stays_refused_and_with_the_pack_off_a_send_goes_as_the_gate_allows`; `the_declaration_has_five_normal_keys_one_read_verb_and_one_hook` (no effect declared) |

The four doors every pack owes: `installed_and_used_with_no_step_by_hand`, `after_close_reopen_and_tick_the_same_answer`,
`a_second_reader_who_must_not_see_does_not_see`, `an_erase_reaches_everything_the_pack_keeps_none`.

A test-only stand-in of `channels` (`tests/delivery/channels_stand_in.rs`) declares `channels.send` alone: a build
refuses a hook on a verb nobody declares, and `channels` has not landed. It proves nothing of channels; when
`pack-channels` lands it takes the file's place. The mail pack is a dev-dependency (landed).

## The old lines (old paths, `wc -l` at fc850abbb26)
| piece | old | new (code) |
|---|---|---|
| PORT the ladder | `delivery_window/evaluate.rs` 199, `window.rs` 127, `context.rs` 105 | `ladder.rs` 295 (with the door's merge) |
| PORT the door | `outbound/window_door.rs` 379 | the merge (in `ladder.rs`); the rest is the hook's half, NOT DONE |
| PORT the repeat key | `outbound_chokepoint/dedupe.rs` lines 94 to 176 (83) | `repeat.rs` 47 |
| REWRITE the declaration | `delivery_window/mod.rs` 41, `claims.rs` 175, `validate.rs` 176 | `declaration.rs` 84, `forms.rs` 114, `Window::read` |
| REWRITE pace rows | `connector_key/meter/rate_window.rs` 187 | `pace.rs` 94 |
| DROP the cooldown's bounds | `outbound_chokepoint/setting_keys.rs` 58 | none: `a_cooldown_of_zero_is_off_and_has_no_floor` (CHOICE[deliv-floor]) |

Rules kept, by old line: a span's minutes below 1440 and different (`Span::new`); `contains` with the wrap; the nominal
end; the walk of minute edges under the zone's offset at each edge (a fold, a gap) with the nominal end as the fall-back;
the rank (no known end, the later end, a stated row over an inferred one, then the reason); the default reasons
(`quiet_window`, `context_window`, `channel_window`); the platform key normalised (`normalize_channel_key`); an ambient
send never held; the human-explicit lift keeps the observed decision as evidence; a member that does not read
restricts nothing (old: the claim was refused at write); an empty repeat key checks nothing; a send in flight
suppresses whatever the time. Changed by the brief: a failed send suppresses nothing; no reservation kept; 0 is off.
Dropped with the push levels: the APNs ceiling and its rank (FIX 8819); the table of plain-chat platforms (FIX 7961).
A zone this build cannot read (an IANA name, DELIV-N3) gives no usable local minute: an interrupt is held with no
known end and an ambient send goes (the old rule for a missing local minute, applied to that member only).

## What stays after an erase
Nothing: the pack has no kind and no table, and `delivery.judge` is a read whose answer is not kept
(`an_erase_reaches_everything_the_pack_keeps_none` scans every stored row for the address it was asked about).

## Not done, and why
- The hook's half (the door): the hook is not handed its own keys (DELIV-N1), the receiver's window (G182), the
  platform's quiet word or the audience by class (G33), and cannot ask with a delay (G181). It applies no key it was
  not handed (a default in place of the Owner's value would drop or hold a send he let go): it adds one note and the
  send goes as the Gate allowed. Reading the earlier deliveries (`channels.delivery`, `mail.outgoing`) for a repeat
  and a pace is the next run's, once DELIV-N1 lands and `channels` has landed.
- `delivery.judge` judges the window of the caller alone; about another person it refuses (G182) rather than answer
  from the wrong person's rows. It reads no counts yet (pace and repeat are the hook's next run).
- No source of active states (busy, focus, driving, asleep) is handed: a member that holds only by a state holds
  nothing until one is (line for the lead).
- The notifier's push: no verb of the core's push is known by name to select; not selected.

## The names others lean on
In the job folder's `NAMES.md` (the keys `delivery.window` and `delivery.pace` with the form of one member and one
row, field by field; `delivery.judge`'s forms; the hook and the four words its notes end in).
