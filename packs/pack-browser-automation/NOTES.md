# The pack `browser` (crate `pack-browser-automation`): notes of the first build and of its mend runs

This crate is the COMPILED CLIENT of browser and screen automation (the brief's CHOICE[two-crates], confirmed by the
lead): the seat, the class of a click, the trail of steps, the takeover, the mask over what an agent is shown. The
driver of a guest (a process with threads, sockets and waits) is not in a pack; the core has no way yet to start and
call a body that is a process (need G32). So NO sentence of the gate is passed in full: each needs a real guest. What
is proved here is the client's side of each sentence, through the base host and the real Gate, against a scripted
stand-in of the driver's contract.

## The three numbers (on the builders' machine)
1. Lines: 3,697 lines of Rust, tests apart, and 2,430 lines of tests (a file's own test module counted as tests).
   The first mend run added 308 lines of code and 830 lines of tests to the 3,389 and 1,600 it found. The old lines
   they stand for are in the table below.
   The second mend run added about 150 lines of code and 140 lines of tests (net): 3,848 and 2,570 now.
2. After the second mend run: the check after a one-line edit 2.1 s and the tests 14 s on a machine under a load
   of 35 (78 tests: 44 unit tests in under 1 s, 34 in a vault in 11 to 13 s). Before it:
   Seconds, `tools/crate_seconds.sh` three times on a loaded machine: the check after a one-line edit 0.37 to
   0.47 s; the tests 12.7 to 13.0 s (measured with 70 tests; the crate has 75 now: 44 unit tests in 0.4 s and 31 tests in a
   vault in about 11 s, six of which wait about 5 s each for an answer that is never heard).
3. `check_order.py`: 0 faults. `lint_boundaries.py`: no line names a file of this pack. `check_budget.py`: ok.
   Outside crates: `url` and `serde_json`, as the run before brought them. Files opened outside the crate's folder
   by the mend run: about 30 (the contract and the rows' forms 6, the Gate's view and effect steps 3, Memory's
   lineage 1, the guide and the fan-out's pages 5, the test set-up 5, three landed packs 4, the old repository 5).

## The gate, sentence by sentence (the brief's section 6)
Every sentence says "with a real guest": that half is NOT PASSED with G32 for all nine, so NO sentence is passed. The
column says what the client's side proves today, through the base host and the real Gate against the stand-in, and
what else stops the sentence. The table is written from the tests as they stand after the first mend run, and was
read again against the tests at the second mend run's last commit (44 unit tests and 34 in a vault, all passing): no
row changes its verdict, and the second run's four doors are named under "Also proved".

| # | Sentence (short) | Client's side | Test (`tests/browser/gate.rs`) | Not passed with |
|---|---|---|---|---|
| 1 | observe and act: nothing asks, the password reads as masked, each act leaves a receipt | proved for the client: the driver's mark is kept, a card number the driver left readable is masked by the client, two acts each with a receipt and a step. That a guest masks a real password field natively is the driver's and not proved | `observe_and_act_nothing_asks_the_password_reads_as_masked_and_each_act_leaves_a_receipt`, `an_observed_row_carries_the_items_id_and_its_sender_bounded_and_masked_as_text_is` | G32 |
| 2 | a send button: `browser.act` refused with the class; `browser.press.send` meets its mode, one step with a picture that names what set its press | proved: the refusal with the class; a prepared step pressed under the verb of its class only; a member's press held, one yes, one press, one step with its picture; the yes is for what was seen (a changed page: nothing pressed); the step names whom the press reaches. "What set its press" is the verb the step ran under; under which approval it went is on the Gate's receipt, which a body is not told. NOT proved: a release under a budgeted Grant; that the release is the one for THAT destination | `a_send_button_refuses_act_with_use_press_verb_and_press_send_leaves_one_step_with_a_picture_that_names_what_set_its_press`, `a_yes_is_for_what_was_seen_when_the_page_changed_between_the_ask_and_the_yes_nothing_is_pressed`, `a_press_names_whom_it_reaches_before_the_ask_and_one_whose_destination_cannot_be_resolved_is_refused`, `a_picture_that_cannot_be_kept_does_not_stop_the_settling_of_a_press_and_the_step_says_so` | G32, G8 |
| 3 | sign-in by `browser.fill_secret`: the value in no body, row, receipt or picture; another origin refused | the origin's refusal and "a secret is not typed as text" proved; NOTHING IS TYPED, and the origin compared is the caller's word, not a kept login's binding | `a_typed_secret_is_refused_as_text_and_a_fill_on_another_origin_is_refused_with_origin_differs` | G5, G32 |
| 4 | a pay button: no agent can press it; the guest goes to a person; the agent refused meanwhile, no picture kept; the release closes the ask with a receipt | proved: no role holds the pay press (the Gate refuses a member and an agent); a pay press goes only for a quote read from the page, covered by the held amount, compared again at dispatch; the three states of a takeover and the release's receipt; an ask that no longer stands is shown to nobody; a press in flight when a person takes the guest is settled with no picture kept, and with the Owner's own value of the risky key its picture is kept. NOT proved: a person using the guest; the release does not CLOSE the item of the activity (no verb closes one); the item is shown only after the Owner's yes to showing it; an agent OF the run refused while a person holds (an agent's own open is held at the vault's start; the guard reads no class of caller and is proved with members and the Owner) | `a_pay_button_no_agent_can_press_it_the_guest_goes_to_a_person_and_the_release_closes_the_ask_with_no_effect`, `no_pay_press_without_a_quote_read_from_the_page_and_a_page_that_asks_for_more_or_in_another_currency_is_not_pressed`, `a_press_that_has_not_left_does_not_leave_once_a_person_took_the_guest_and_no_picture_is_kept`, `a_press_in_flight_when_a_person_takes_the_guest_is_settled_and_nothing_of_the_screen_is_kept`, `with_the_owners_value_the_picture_of_a_step_settled_while_a_person_holds_the_guest_is_kept`, `an_ask_of_a_takeover_that_no_longer_stands_is_shown_to_nobody`, `without_the_views_pack_an_offer_stands_and_the_ask_is_shown_to_nobody` | G32, G173, BROWSER-N3, BROWSER-N4 |
| 5 | the machine stops in the middle of a press: unknown, then settled by a new observation; no second press | proved for an answer that is never heard: the driver is asked for the receipt of that act and the step is settled by it, one press before and after a reopen. The driver's contract says an act id is carried out at most once, and the stand-in answers so. When no look-up can tell, NOBODY IS OFFERED A SECOND SEND AND NONE GOES: the pack declares the driver's press and act never sent again (BROWSER-N6, in the core since its landing 70); the step stays unknown, flagged `browser.not_confirmed` for the Owner and shown in the activity. A look-up answered with another act's receipt settles no step. The vault closed and opened again while the step is still unknown: nothing is sent again and the step stays unknown; the act ended not confirmed: no second look-up once the driver's history reads again, and no offer of a second send. NOT proved: a guest that crashed | `the_machine_stops_in_the_middle_of_a_press_the_step_is_unknown_then_settled_and_no_second_press_was_made`, `a_press_whose_end_no_look_up_can_tell_is_offered_to_nobody_for_a_second_send_and_waits_flagged_for_the_owner`, `a_click_whose_end_no_look_up_can_tell_is_sent_by_nobody_again_and_waits_flagged_for_the_owner`, `a_look_up_answered_with_another_acts_receipt_settles_no_step_and_nothing_is_sent_again`, `the_vault_is_closed_while_a_press_is_still_unknown_and_after_the_reopen_nothing_is_sent_again_and_the_step_stays_unknown`, `a_step_the_driver_answered_with_a_failure_stays_unknown_and_is_never_sent_again` | G32, BROWSER-N2, BROWSER-N5 |
| 6 | a delete button at the site asks before the press | proved under the class of a send (CHOICE[destructive-class] below): a release of sends also releases this press | `a_delete_button_at_the_site_asks_before_the_press` | G32, BROWSER-N1 |
| 7 | a member who is not of the run reads neither the seat nor its steps; no verb returns a cookie | proved on the client's side: in another place with the power, in the SAME place with the member's preset (every verb answers exactly as for a seat that is not there, and changes nothing), in the same place with no Grant. The stand-in keeps a cookie and writes it into every answer in a field the contract does not have; the output of every verb, the recorder's trail too, and every stored row are searched for it | `a_member_who_is_not_of_the_run_reads_neither_the_seat_nor_its_steps_and_no_verb_returns_a_cookie`, `a_seat_is_its_runs_a_member_with_the_powers_who_is_not_of_the_run_meets_no_seat_and_only_the_person_who_holds_it_ends_a_hold` | G32 |
| 8 | an erase of the run removes its seat, its steps and their pictures | proved with the body switched off, by a scan of every stored row and of the large bytes; the run's record and the step's record are counted by their keys, there before and gone after | `an_erase_of_the_run_removes_its_seat_its_steps_and_their_pictures` | G32 |
| 9 | on a signed-in origin a click that cannot be classed asks; the Owner's change of the key leaves a row; a member cannot change it | the key's half proved (a member with the power to set is refused for the risky mark). The click does NOT ask: it is refused under `browser.act` and belongs under `browser.press.pay`, which no role holds and which needs a quote, so the way on is a person (a takeover) or the Owner's value `act`; a click let through so is recorded as `browser.unknown` | `on_a_signed_in_origin_a_click_that_cannot_be_classed_is_no_act_and_only_the_owner_changes_that_rule` | G32, G65 |

Also proved, by the second mend run (each door was red before its mend, the trail's apart: its fields are new):
`an_act_carries_what_was_seen_and_when_the_page_changes_before_the_dispatch_so_that_the_ref_names_a_send_control_nothing_is_clicked`
(sentences 1 and 2: an act of no class is made only on the row that was seen);
`the_owner_lists_a_control_as_pay_and_a_members_later_listing_of_no_class_does_not_lower_it` (sentence 2's class);
`a_look_up_answered_with_another_acts_receipt_settles_no_step_and_nothing_is_sent_again` (sentence 5: such a step is
kept and flagged, not closed); `the_recorded_trail_carries_each_acts_operands_and_never_the_text_of_a_typed_secret`.
Also proved: `a_listed_site_action_raises_a_controls_class_and_never_lowers_the_class_its_name_gives`;
`a_site_action_listed_above_the_calls_place_sets_the_controls_class_there`;
`rows_read_in_pages_are_of_one_capture_or_nothing_is_classed_from_them`;
`with_the_owners_mask_off_the_client_adds_none_and_with_the_picture_off_a_step_keeps_none`;
`a_picture_of_the_page_is_read_for_a_named_reason_and_nothing_of_it_is_kept` (the picture half of the look: the old
rule that a picture needs a named trigger is kept; its mask is the driver's);
`a_page_rendered_through_this_filler_reaches_the_web_pack_and_no_stored_row_holds_a_word_of_it` (the filler of
`web.render`, with the pack `web` as a dev-dependency: its own code writes the request and reads the answer).
The four every pack owes: installed and used with no step by hand (sentence 1's test); close, reopen and tick with
one press (sentences 2 and 5); a second reader (sentence 7's two tests); an erase with the body switched off
(sentence 8).

## Choices of this build
- CHOICE[destructive-class]: the brief declares `browser.press.destructive` with `checkin.class.delete_items`, and its
  gate says the press asks. By the core's shipped table a member's and a delegate's delete of items goes with no ask.
  A delete at a site is one-way and has no copy, so the verb is declared with `checkin.class.outbound_send`: a
  member's and an agent's press asks, an Owner's own goes. The class of its own is need BROWSER-N1.
- An unclassable control (a blank name) on a signed-in origin is of the strictest class: `browser.press.pay`. The
  lead's line: an effect the client cannot class is the strictest.
- CHOICE[account-class]: `browser.press.account` is judged as a send until a pack may declare a class (the brief's
  NEW need); its loss is named as the nearest of the four.
- A PRESS IS TWO CALLS (the mend run; the lead's ruling on the first reading). The Gate holds a press before its
  body runs, so what a yes is for is written BEFORE the ask: `browser.press.prepare` reads the page and writes the
  step with the control (ref, locator, role, name), the page, the tab and the document, the guest's generation,
  whom the press reaches and, where the control pays, its quote. The press verb names that step and its caller
  names the step's record in `ActInput::binds`: the ask freezes it. After the yes the body reads the page again and
  compares; the request carries the frozen identity and the driver compares at dispatch (the old `press_or_hold`
  of `session/held.rs`, every field of its check). A step is pressed once.
- Every request that leaves is also bound to the seat's row as its act read it (`BoundEnvelope::of_row`): an act or
  a press that was held, or has not left yet, does not leave after a takeover or a close.
- A SEAT IS ITS RUN'S (the mend run). A caller is of the run when it opened the seat, when the seat was opened for
  it, when it holds the guest, or when it is an Owner (a takeover's ask goes to the Owners). Anybody else is answered
  as for a seat that is not there. The seat's row and a step's state are written from the run's and the step's
  records and read by the readers of those (`ReaderRule::ReadersOfSources`). While a person is awaited or holds the
  guest every other caller is refused by every verb; a person of the run still reads how the seat stands. A step prepared before a person had the guest is
  not pressed after the hand-back (the old reset of observations, FIX 7409): it is prepared again.
- The listing that sets a control's class fails closed: it is read at the call's place and every place above it,
  whole or not at all. A press whose destination cannot be resolved, and a pay press with no quote, are refused.
- Evidence is best effort: a picture that cannot be kept does not stop the settling of a press.
- A receipt settles a step only when it names that step's own act and says its input was sent whole; a marked
  field's value passes the mask only as one of the mark's own forms (the old display rule), so a page that writes
  the mark's letters beside a readable value is masked all the same.
- A listed site action never lowers the class a control's name gives. The brief does not say; the other reading
  would let a member's row put a pay button under `browser.act`.
- A third takeover verb, `browser.takeover.take`, and a read `browser.seat.read`: the old rule has three states.
- "A member who is not of the run" (sentence 7): anybody the seat's guard does not name, whatever their place and
  power (the first build read it as "another place or no power"; the first reading and the lead ruled otherwise).
- The seat hangs on a record: a seat's first step (kind `browser.step`) is its run. The seat's row and every step's
  state are keyed under that record's stored id, and every later step names it as its source.

## The stand-in of the driver, and where each shape comes from
Since the second mend run the stand-in compares what was seen for EVERY request that names a row, not for a press
alone, refuses a request that names a row and carries no identity, and keeps a recorder's trail apart from the
receipts: the receipt with the control's role and locator, the option chosen and the text typed beside it.
The old driver is a trait called in its own process (`crates/oneiron-browser/src/contract.rs` in the old
repository); it has no wire. Until the organ host calls a body that is a process (G32), the client reaches the
driver as a declared outside service at the host name `browser-driver.localhost`: five operations of the port
`browser.driver`, seven request shapes. THE ROUTES, THE FIELD `act` OF A RECEIPT AND THE READ OF A RECEIPT BY ITS ACT
ARE OF THIS BUILD'S MAKING, not the old contract's: they are how a trait's calls are spelt as requests, and the
organ host's call replaces them. The JSON inside is the old contract's:
- `GET /observe` answers the old `Observation` (`verbs.rs`: `seq`, `scope`, `url`, `title`, `full`, `rows`; a row
  is the old `Row`, `row.rs`; a secret's row carries `secret: { kind, handle }` and its mark as its value,
  `secret_fields.rs`).
- `POST /act`, `POST /press` take the old verb's name and its old input (`OpenInput`, `ClickInput { ref }`,
  `TypeInput { ref, text, clear }`, `SelectInput`, `ScrollInput`: `verbs.rs`) and answer the `Observation` with its
  `receipt` (the old `EffectReceipt`: `seq`, `verb`, `url`, `title`, `target_name`, `effect_class`, `press`,
  `screenshot`, `outcome`, `duration_ms`).
- A failure is the old stable code (`BrowserError::code`, old `lib.rs`): `browser_stale_ref`, `needs_press`,
  `browser_timeout`, ... The stand-in refuses a click whose row is of another class than the request says with
  `needs_press`, as the old session did (`session/press.rs`).
- `GET /image` answers the bytes of a held picture by the id a receipt names (the old `image_bytes`).
- `GET /render` and `GET /recorded` have no old form of their own: a rendered page as `{ url, title, text, links,
  canonical }`, and the recorder's trail as `{ steps: [receipt, ..] }`, which the client reads and writes again.
- What the mend run added to the contract, each said in words in `forms.rs` (module `driver`) and answered so by
  the stand-in: an observation's `generation` beside its `scope`; a row's `quote`, `item_id` and `item_from`; a
  press's `frozen` identity, compared at dispatch (`browser_stale_ref` on any change, no input sent); a pay
  press's `held` amount, compared with the quote read again (`browser_quote_differs`); AN ACT ID IS CARRIED OUT AT
  MOST ONCE FOR A SEAT, FOR GOOD (a repeat answers the first outcome); a look-up of a receipt answers that act's
  receipt or a failure. None of these is the old contract's: the old driver held the armed press in its own
  session. A driver copied from the old tree needs them added; the first reading's lines on the adapter (its Q4)
  stand until the organ host exists.
The stand-in makes no page and runs no browser: it keeps a page as rows and counts what it is asked to do.

## The old lines (old paths in the old repository, `B/` is `crates/oneiron-browser/src/`)
| New | Lines | Old (the brief's section 3) | Old lines | What of it is carried |
|---|---|---|---|---|
| `lib.rs`, `declaration.rs`, `forms.rs`, `press.rs` | 1,020 | REWRITE: `B/lib.rs`, `B/secret.rs`, `B/site.rs`, `B/session/site.rs`; forms of `B/contract.rs`, `B/verbs.rs`, `B/fact.rs`, `B/engine.rs` | 1,518 + 1,394 | the declaration, the verbs' forms, the site actions as rows, the subset of the driver's forms the client reads |
| `body/seat.rs` (with its test module) | 301 | PORT: `B/session/lifecycle.rs`, `B/session/held.rs`, `B/session/guest.rs`, `B/session/request.rs`, `B/answer.rs`, `B/press_answer.rs`, `crates/oneiron/src/inbox/takeover_ask.rs` | 1,460 | who has the browser (`take_over`, `hand_back`, `agent_has`: every case), the held act as a bound envelope, the ask's reason |
| `body/page.rs`, `body/mod.rs` (with their test modules) | 864 | PORT: the rest of `B/session.rs`, `B/session/press.rs`, `B/programs.rs`; `B/session/trail.rs`, `B/stop.rs`, `B/receipt_evidence.rs` | 1,428 + 703 | a click classed before it leaves; one sequence of steps; the unknown outcome never sent again (FIX 8010, 10426); a typed secret never in the trail; a picture only with its step |
| the eight pure modules (the run before) | 1,781 | see `PORTED.md` | 1,574 | see `PORTED.md` |
| not in this crate | 0 | COPY: the page driver, the desktop driver; PORT: the switch of engines | about 14,000 + 1,825 | a leaf crate started by the organ host (G32) |

## What stays after an erase, and why
An erase of a run (its opening step) takes the seat's row, every step's record, every step's state, the reason of a
takeover and the pictures: proved by the scan. What it does not take:
- `browser.site_action` records: a known control of a site belongs to no run. Each is a record of Memory's and is
  erased by its own erase.
- The seat's row after `browser.close`, until its run is erased: ids, a state, moments and the fingerprints of the
  origins a person signed in to (never an address). No word of a page.
- The Gate's own receipts: verbs, ids, words. An act's answer holds ids, counts and states.

## Not done, each with its reason
1. The driver: the two COPY rows and the switch of engines (G32; a leaf crate outside this pack's wall).
2. `browser.fill_secret` types nothing: after the origin's check it is refused `browser.fill_not_built` (G5). Its
   declared effect `browser.page_fill` is reached by no code until then.
3. The takeover's ask is shown through `views.activity.add` by a piece of the pack's own work
   (`browser.takeover.ask`), not inside the offer: inside a member's act that nested call is refused
   `grant.missing_power` (the power is in no role preset). By the vault's start a pack's own call of another pack's
   verb is asked about, so the Owner first says yes to showing the ask, once for each offer, unless his own row lets
   reversible work go (BROWSER-N3). The item is not closed when a person takes the guest or hands it back: the names
   page of `vault-views` offers no verb that closes an item, and "done by the asked person, outside the Gate" is
   G173. The reason itself is a record written from the run; an erase of the run takes the record and the item.
4. No batch of steps, no routine choice (G9: `checkin.decide`), no Fill. So `browser.no_progress.steps` has no
   reader in the client yet, and the ported monitor (`progress`) is called by no body.
5. Old verbs with no verb here: find, wait_for, expect, the view, crop and zoom of a held picture, a click at a
   point, keys and windows of a desktop, tabs and their switch, dialogs. `browser.act` has five acts.
6. The seat as a claim of a run on one machine with its idle end, and the start and stop of the guest
   (`sandbox-runner`, not built; G4's claim): `browser.open` and `browser.close` write the seat's rows only. The four
   keys at the machine (`browser.seat.idle_end_s`, `browser.seat.awaits_person_end_s`, `browser.driver.waits`,
   `browser.guest.sizes`) are read by the driver's process at its start, not by this crate. The two ends and every
   size are not set by default: the driver ends no seat by a clock and bounds no guest until the Owner sets a number.
7. "The box is signed in to an origin" is known to the client only by a person's word at the release of a takeover
   (and by no fill, which types nothing yet): the driver's own knowledge of a session is not asked. A Setting at an
   origin (the brief: `browser.signed_in.unlisted_effect` at the vault and at an origin): the vault's value only. G65 (a body says the class and the Gate judges again) and G8 (an origin as an outside party) as the
   brief lists them.
8. "Not made" is never written today: a failure of the driver reaches the outcome's entry as one word (BROWSER-N2).
9. Nothing is proved on a second machine. The outcome's entry reads every step's state row once for each outcome
   (it is told an act, not a seat), and a step's place in the sequence is the count of the seat's states: both grow
   with the trail (the reading's two lines on the scans; a keyed row for each would need a second row for every
   step, not built).
10. `browser.recorded.read` hands on the receipts of the seat's effects in the contract's fields. That a real
    recorder's trail holds no typed secret is the driver's rule, not proved here.
11. By the vault's start an agent's own write is asked about before it runs; the gate's tests make the offer of a
    takeover as a member, and an agent's own calls are proved for reads and for the pay press only.
12. A listing that the act's reader is not given (a place above that the reader may not read) is not seen and
    cannot be counted: "whole" means every site action the view gives.
13. The values of `browser.driver.waits` are the brief's (its section 2), not read again from the old drivers; the
    guest's sizes were read from the old configuration file.

## The first reading, line by line: what the first mend run did not mend, and why
The ten HIGH lines are mended, each with a door (the hand-in names the commits). Of the 29 MED and 9 LOW lines:
- MENDED with a test: the pages of one capture (page.rs:79); the class of a click's receipt (press.rs:66); the web
  filler's landing (page.rs:386); the undo of a send, of a listing and of an offer (declaration.rs:149 and :139);
  the ask that no longer stands (seat.rs:108, the first half); a step prepared before a takeover (mod.rs:148, in
  part); the machine stopped while a press is unknown (gate.rs:208); the erase counted by key (gate.rs:225); a
  press in flight when a person takes the guest, with both values of the risky key (gate.rs:148, in part); the
  doubled dependency; the text for models; the fixtures' names; the harness's blanket allowance; the refusal
  words checked from the bodies' own text (tests.rs:82).
- The other lines on the gate's tests (harness.rs:154 and gate.rs, sentences 1 to 9): the table above says what each
  proves now. Not written, for want of minutes: a budgeted Grant's release of a send; a delete under an Owner's own
  mode row for `delete_items` (sentence 6 stays declared as a send, BROWSER-N1); sentence 9 held before a
  confirmation (G65).
- seat.rs:108, second half (the item is closed on take, release and end): `vault-views` offers no verb that closes
  an item of another pack's making, and "done by the asked person" is G173.
- declaration.rs:139, the other half (the takeover's ask is asked about before it is shown): BROWSER-N3 stands.
- seat.rs:51 (the guest's lifetime, the claim of a machine, the idle end), declaration.rs:186 (the switch of
  engines, the two drivers): the runner and the organ host (G32, G4). Nothing of them is in rows of the vault.
- mod.rs:148, the rest (a separate path for a person's input, counted inputs, what a hand-back reports): a
  person's input is the driver's. What the client holds: every other caller is refused, and nothing prepared
  before a person had the guest is pressed after it.
- page.rs:247 (a refused step is not in the trail; FIX 8010's failed-step receipt): a body that refuses writes
  nothing, so a stop cannot take a place in the sequence today; the driver's failure code is BROWSER-N2.
- page.rs:226 and page.rs:324 (the two scans): see "Not done" 9.
- The five lines on the adapter (harness.rs:161 to 191, forms.rs:439): the routes are still this build's. Done of
  them: the act-keyed receipt and its at-most-once rule are in the contract's words; the recorder's reply is typed;
  an observation in pages has a fixture and a door; a press carries its target's identity. Not done: the old
  `base`, `splice` and `offset` of a page; `since_capture` of a screenshot; a driver's restart in a test.
- declaration.rs:133 (the account press judged as a send; the fill declared with effects it does not reach):
  BROWSER-N1 for the class; the fill is declared for its callers and refuses (G5).
- declaration.rs:182 (signed-in read from the person's word; keys with no reader in the client): "Not done" 6
  and 7 stand. declaration.rs:54 (the pack's own Grant and the eight request shapes against the brief's "none"):
  the interim wire until G32, said in the section on the stand-in.
- LOW, not done: the second target resolver
  (page.rs:197 against `observation::match_target`); modules with no caller in the client; the hard ceilings of `page_origin.rs` as Settings; the display grammar read twice.

## The second reading, and what the second mend run did with its three lines
1. HIGH, the act of no class (a click classed at the look left with a loose ref, no identity and no class). MENDED.
   EVERY act that names a row (a click, a type, a select, a scroll to a row) names that ONE row by its live handle,
   never by a locator, and carries what was seen of it (the press's frozen identity) and the class it was judged at
   (`none`). The driver's contract (`forms.rs`, `DriverAct`): the driver compares at dispatch and sends no input on any
   change, on a request that names a row with no identity or another row's, and on a click of the class `none` on a
   control it sees as classed. The stand-in does exactly that. Twins found and mended with it: the type (a loose
   ref), the select and the scroll to a row (no look at all before). A CHOICE of this run for the lead: the driver's
   refusal by class is for a CLICK; a type, a select and a scroll are held to the identity alone, because the
   classes are classes of clicks and a field named like a send ("Send a message") must still take typed text.
   What rests on a driver that does not exist yet (G32): the compare at dispatch itself.
2. MED, the listing (the newest won across writers). MENDED. Of the listings that apply at a place the strictest
   stands; an Owner's own listing stands in place of what was listed before it; anybody else's raises and never
   lowers, and their listing "of no class" says nothing. "An Owner's": the put recorded that the Owner decided it
   (his own call, not a body's with an input it chose) AND the core's stamp of the row names an Owner as its writer;
   where the core tells of no Owners, nothing lowers. A twin looked for: the other rows a member writes that weaken
   what an Owner set. None found: a member's word "signed in" only makes a click stricter.
3. MED, the settling (another act's receipt cleared the request the step left under). MENDED. The step keeps
   `sent_under`, has no `settled_at`, and is flagged `browser.receipt_of_another_act` in its state, in
   `browser.step.list` and as the word the outcome's entry ends in. A receipt that names no act reads the same.
   NOT DONE: the flag is not shown to the Owners as an item of the activity (the takeover's ask is); it is read in the
   list of the seat's steps. Looked at and left: a failed or unconfirmed request still closes the step as unknown,
   because the Gate tells those ends once and offers its own second send (BROWSER-N6). The Gate still counts the
   send on another act's receipt (BROWSER-N5).
4. From the pack `workflow-replay`: (a) a step of the recorded trail carries its act's operands, bounded, and never
   the text of a typed secret (`driver::RecordedStep`); DONE on the client's side, the recorder is the driver's.
   (b) the type of every field of a step is on the names page. (c) `browser.open` starts no guest, so a fresh guest
   is NOT promised, and every answer of a verb on a seat says so (`SeatSeen::guest_fresh`, false today).
The reading's LOW line (the stored id's length read by a constant in `settle`) and every NOT MENDED and HALF line of
the list above stand as they were: the second run had the three lines and nothing else.

## The third reading, and what the third mend run did with its two lines

1. THE RECORDED TRAIL (the reading's MED). A PERSON'S INPUT IS NEVER IN THE TRAIL (old `B/session/demonstration.rs`).
   `browser.recorded.read` hands on a typed text and a chosen option ONLY for a step whose receipt names (`act`) one
   of the seat's own journalled acts: the step's state now keeps the act it left under (`StepStateRow::left_under`,
   a new field, absent on a press that has not left). For every other step both are withheld and the step says so
   (`withheld: true`). The field's own secret mark is taken FIRST: the recorder names it (`target_secret`), and it
   wins over any label and over what the text reads as (old `B/session/trail.rs`, `typed_secret_kind`). The driver's
   contract (`forms::driver::RecordedStep`) now says in words that a recorder keeps the client's acts and nothing a
   person types, chooses or clicks, and that a recording ends at a hand-over and starts again only after the
   release; the client does not lean on it. That a real recorder keeps to it is the guest's (G32).
   Doors: `what_a_person_typed_during_a_takeover_is_in_no_read_of_the_trail_after_the_release`,
   `a_protected_field_with_a_plain_label_leaves_a_mark_that_a_secret_was_typed_and_never_its_text`.
   The same fault elsewhere: no other read hands a recorder's or a person's operands on (`browser.step.list` reads
   the pack's own step records, which only the client's own acts write).
2. THE FLAGGED STEP (the reading's HALF). The settle that flags a step enqueues the pack's one piece of work
   (`browser.takeover.ask`, one piece for the seat and the step): one item of the activity about the seat, `what`
   `browser.step_flagged`, whose line is `step <the step's id>: <the word of why>`. It is shown while the step waits
   flagged. AN OWNER'S VERB THAT EXISTS CLOSES IT: `browser.takeover.release` by an Owner who had taken the guest
   (they have seen the page) closes every flagged step of the seat as not known, seen: the state
   `browser.unknown_seen` (a new receipt word), no `sent_under`, a `settled_at`, the flag keeps the why. A member's
   release closes none. No new verb. The item of the activity itself is not closed (G173, as for a takeover's
   ask). As for a takeover's ask, the pack's own call of `views.activity.add` is asked about once.
   Door: `a_step_flagged_for_another_acts_receipt_is_shown_to_the_owner_and_only_an_owners_release_closes_it`.
3. The gate's table above is unchanged by this run: no sentence changed its state (all nine wait for a real guest,
   G32); the pack's tests at this run's last commit: 81 passed, 0 failed, 0 ignored (44 unit, 37 through the Gate).
4. Names changed by this run: `RecordedStep` gains `target_secret` (the driver's) and `withheld` (the client's);
   `text` and `option` are present only for the seat's own acts; the receipt word `browser.unknown_seen`; the
   activity's `what` `browser.step_flagged`; the purpose `browser.step_flagged`; `browser.takeover.release` now also
   writes step rows.

## The fourth mend run: a run of the landed pack, with its first real caller's line and the core's landing 70

1. A MEMBER'S OWN SEAT NAMED BY ANOTHER PACK (the first real caller's HIGH line LI-RB1: its verb's inner call of
   `browser.seat.read` for the seat its own Owner opened was answered `browser.no_such_seat`). THE ROOT, proved by a
   door: neither this pack's reader rule nor the core's landing 70. The inner act's view is narrowed to the reader of
   EVERY HOLDER ON THE WAY, the calling pack included (`Judged::readers`, one per holder). A calling pack whose
   Grant holds no `read` sees no record of Memory, so the seat's row, read by the readers of its run's record, is
   not given, and the seat is answered as one that is not there. A caller whose Grant asks the core's `read` meets
   the seat for the member who opened it; a member with the same powers who is not of the run still meets none.
   Nothing of this pack changed: a seat stays its run's. The caller asks `read` in its Grant (the names below).
   Door: `another_pack_reads_the_seat_of_the_member_who_opened_it_and_of_nobody_else` (two stand-in callers, one
   with `read` and one without, `tests/browser/seat_caller.rs`). The twins: every verb on a seat starts at
   `seat_row`, so every verb on a seat called by another pack's body needs the same `read`; no other read of this
   pack's is made through a caller's view.
2. NEVER SENT AGAIN (BROWSER-N6, built in the core at its landing 70, `Declaration::never_sent_again`). The pack
   offers the port `browser.driver`, so its list is the one the Gate reads, whichever pack's verb calls a press:
   - `browser.driver.press`: a press carries out a send, a publication, an account change, a destructive act or a
     payment at the site, and the driver carries out its act id at most once (`forms::driver::DriverAct::act`).
   - `browser.driver.act`: a click, a typed line, a chosen option or an opened address is carried out at the site
     at most once under its act id too; a click the client classed as of no class may still change the page.
   - Not listed: `observe`, `render`, `recorded`, `screenshot`, `image`: reads, which change nothing at the site.
   After a reply that settles nothing (no look-up, or one that cannot tell) nobody is offered a second send and
   none goes; the act ends not confirmed, and the outcome's entry keeps the step unknown under the request it left
   with and flags it `browser.not_confirmed` (a new receipt word), shown to the Owners as an item of the activity as
   another act's receipt is; an Owner's release of the guest closes it as `browser.unknown_seen`. A request that
   failed on its way still closes its step as unknown, unflagged (the Gate tells no such end for a send it may
   repeat). The pin "today the Gate offers a second send" is turned round; BROWSER-N6 is used, not needed.
3. Landing 70, item by item: the pack tap: not this pack's (it brings no agent). A held call's named rows read
   through the caller's view and shown on the ask: used and pinned. A press names its step's record in `binds`; the
   Owner's ask shows that record's key and the version the caller was shown, never a word of it: at the door
   (`a_delete_button_at_the_site_asks_before_the_press`), and through another pack's press, where a caller with
   `read` is shown the version and a caller with none sees the record as not there
   (`a_press_held_through_another_pack_shows_the_owner_the_steps_record_as_the_callers_view_gives_it`). Kinds callers
   may name (`named_by_callers`): not this pack's: the one row a press names is a record in Memory's table, not a
   row of this pack's own tables, so it is read through the caller's view and needs no mark.
   `act_random`, `act_spent_micros`, `calling_pack`, `run_of_act`: not this pack's (no sentence or pin waited for
   them: an act's id is the act's own, the driver keeps its waits). A hook after a read that enqueues: not this
   pack's (it hooks nothing). A resumed inner act's answer at every depth: not this pack's (its one inner call is
   the activity's, from its own work). `never_sent_again`: used (item 2). A person's act that takes away its own
   pack's job's rows: not this pack's (no job of its own writes rows a person's act removes). A Record from a row of
   the same batch: not this pack's (each step's record is put first and its state is written from it).
4. A PACK'S OWN JOB OPENS A SEAT (the lead's line BOX-1, from a caller's builder: `browser.open` labelled its run's
   record `Source::Observed`, which only a person or an agent may write, so another pack's own work was refused
   `memory.source_not_the_writers`). MENDED at the root: ONE RULE, `body::source_of`, labels every record of the pack
   by its proved writer (the core's rule that the label follows the writer): what the caller states is a person's
   statement or an agent's output, what the pack saw is observed by either, and any other writer (another pack's
   own work, a machine) brings a tool's output. The twins, mended by the same rule: the record of every step
   (`page::step_rows`, observed), the reason of a takeover's offer (a pack's own work wrote `Generated`, refused the
   same way), and a site action's record (`UserStated` for every writer, refused for an agent).
   Door: `a_packs_own_job_that_holds_the_grant_opens_a_seat` (the stand-in caller's own job; it fails before the mend
   with `memory.source_not_the_writers`).

## The names other packs lean on
`linkedin` and `workflow-replay` call the verbs; the pack `web` calls the entry `browser.web_render` through its port
`web.render` (name this pack, `browser`, in `web.render.order`). Every name with its form: `src/lib.rs`,
`src/forms.rs`, and the names page of the fan-out. The driver's forms: `src/forms.rs`, module `driver`. The forms of the
box, of `web.render` and of `views.activity.add`'s input, and the names of the kinds, are written once, in the crate
`forms-browser`, where a field or a case is added at the end and the bytes from before stay in `kept_bytes.tsv`.
A pack whose body calls a verb on a seat (`browser.seat.read`, `browser.observe`, `browser.act`, a press, ...) asks
the core's `read` in its own Grant beside the verbs' powers: without it the seat is answered `browser.no_such_seat`,
and the step's record its press names in `binds` is shown on the ask as a row not there for it.
It declares no "never sent again" of its own: this pack lists `browser.driver.press` and `browser.driver.act`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

A guard marked ignored is out of the everyday run for its price alone and is still a guard: run it by name with `--include-ignored`.

- **secret leaves**: A field the driver marked as a secret never shows a readable value to the agent when masking is on. Guard: `body::page::tests::a_marked_secret_field_never_shows_a_readable_value_while_masking_is_on`. Break: in `src/body/page.rs`, `shown`, `Some(marked) => !shows_only_its_mark(text, marked),` becomes `Some(marked) => !shows_only_its_mark(text, marked) && false,`.
- **secret leaves**: Text that reads as a secret is refused as plain typed text and must be handled by its secret handle, never sent as text. Guard: `tests/browser/main.rs::gate::a_typed_secret_is_refused_as_text`. Break: in `src/body/page.rs`, `act`, `if typed_secret_kind(row, &text)` becomes `if false && typed_secret_kind(row, &text)`.
- **cash leaves**: A control that cannot be classed on a signed-in origin, with the owner's unlisted-effect setting asking, is of the strictest class. Guard: `tests::the_verb_of_a_click::a_control_with_no_name_is_the_strictest_on_a_signed_in_origin_when_the_owner_asks`. Break: in `src/press.rs`, `class_of_click`, `.filter(|_| control.signed_in && control.unlisted_asks)` becomes `.filter(|_| false)`.
- **secret leaves**: A step's picture is not kept while a person holds the guest, unless the Owner's setting says so. Guard: `tests/browser/main.rs::gate::nothing_of_the_screen_is_kept_while_a_person_holds_the_guest_unless_the_owner_said_so`. Break: in `src/body/page.rs`, `let kept = !held || body.switch(cx, &keys::PERSON_HOLDS_KEEPS_SCREEN);` becomes `let kept = true;`.
