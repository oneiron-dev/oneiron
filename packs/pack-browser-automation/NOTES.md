# The pack `browser` (crate `pack-browser-automation`): notes of the first build

This crate is the COMPILED CLIENT of browser and screen automation (the brief's CHOICE[two-crates], confirmed by the
lead): the seat, the class of a click, the trail of steps, the takeover, the mask over what an agent is shown. The
driver of a guest (a process with threads, sockets and waits) is not in a pack; the core has no way yet to start and
call a body that is a process (need G32). So NO sentence of the gate is passed in full: each needs a real guest. What
is proved here is the client's side of each sentence, through the base host and the real Gate, against a scripted
stand-in of the driver's contract.

## The three numbers (on the builders' machine)
1. Lines: 3,581 lines of Rust, tests apart (1,781 of them the pure modules of the run before, `PORTED.md`; 1,800
   added by this run), and 1,389 lines of tests (838 added). The old lines they stand for are in the table below.
2. Seconds, `tools/crate_seconds.sh` nine times on a loaded machine: the check after a one-line edit 0.4 to 1.5 s; the tests
   13 to 16.5 s for 54 tests (38 unit tests in 0.4 to 0.7 s; 16 tests in a vault in 11 s, two of which wait about
   5 s each for an answer that is never heard). The first build of the tests with the two neighbour packs: 35 s.
3. `check_order.py`: 0 faults. `lint_boundaries.py`: no line names a file of this pack. `check_budget.py`: ok
   (4,970 lines, budget 40,000). Outside crates: `url` and `serde_json`, as the run before brought them. Files
   opened outside the crate's folder: about 75 (the contract and its values 12, the Gate's tables and words 7, the
   guide and four example and landed packs 26, the test set-up 8, the old repository 9, the fan-out's pages 13).

## The gate, sentence by sentence (the brief's section 6)
Every sentence says "with a real guest": that half is NOT PASSED with G32 for all nine. The column says what the
client's side proves today, and what else stops the sentence.

| # | Sentence (short) | Client's side | Test (`tests/browser/gate.rs`) | Not passed with |
|---|---|---|---|---|
| 1 | observe and act: nothing asks, the password reads as masked, each act leaves a receipt | proved | `observe_and_act_nothing_asks_the_password_reads_as_masked_and_each_act_leaves_a_receipt` | G32 |
| 2 | a send button: `browser.act` refused with the class; `browser.press.send` meets its mode, one step with a picture that names what set its press | proved; "what set its press" is the verb the step ran under (its class decides the mode); who said yes is on the Gate's receipt of that act, which a body is not told | `a_send_button_refuses_act_with_use_press_verb_and_press_send_leaves_one_step_with_a_picture_that_names_what_set_its_press` | G32 |
| 3 | sign-in by `browser.fill_secret`: the value in no body, row, receipt or picture; another origin refused | the origin's refusal and "a secret is not typed as text" proved; NOTHING IS TYPED | `a_typed_secret_is_refused_as_text_and_a_fill_on_another_origin_is_refused_with_origin_differs` | G5, G32 |
| 4 | a pay button: no agent can press it; the guest goes to a person; the agent refused meanwhile, no picture kept; the release closes the ask with a receipt | the refusals, the three states, the ask as one item of the activity and the release's receipt proved; the item is shown only after the Owner's yes to showing it, and the release does not close the item (see "Not done" 3); the person's own acts in the guest are the driver's | `a_pay_button_no_agent_can_press_it_the_guest_goes_to_a_person_and_the_release_closes_the_ask_with_no_effect`, `a_press_that_has_not_left_does_not_leave_once_a_person_took_the_guest_and_no_picture_is_kept`, `without_the_views_pack_an_offer_stands_and_the_ask_is_shown_to_nobody` | G32, G173, BROWSER-N3 |
| 5 | the machine stops in the middle of a press: unknown, then settled by a new observation; no second press | proved for an answer that is never heard: the driver is asked for the receipt of that act, once, and the press is counted at the stand-in before and after a reopen | `the_machine_stops_in_the_middle_of_a_press_the_step_is_unknown_then_settled_and_no_second_press_was_made`, `a_step_the_driver_answered_with_a_failure_stays_unknown_and_is_never_sent_again` | G32; BROWSER-N2 (a refused step reads as unknown) |
| 6 | a delete button at the site asks before the press | proved, under the class of a send (CHOICE[destructive-class] below) | `a_delete_button_at_the_site_asks_before_the_press` | G32, BROWSER-N1 |
| 7 | a member who is not of the run reads neither the seat nor its steps; no verb returns a cookie | proved: another place with the power, the same place with no Grant; the forms have no field for a cookie | `a_member_who_is_not_of_the_run_reads_neither_the_seat_nor_its_steps_and_no_verb_returns_a_cookie` | G32 |
| 8 | an erase of the run removes its seat, its steps and their pictures | proved with the body switched off, by a scan of every stored row and of the large bytes | `an_erase_of_the_run_removes_its_seat_its_steps_and_their_pictures` | G32 |
| 9 | on a signed-in origin a click that cannot be classed asks; the Owner's change of the key leaves a row; a member cannot change it | the key's half proved (a member with the power to set is refused for the risky mark). The click does NOT ask: it is refused under `browser.act` and belongs under `browser.press.pay`, which no role holds, so the way on is a person (a takeover) or the Owner | `on_a_signed_in_origin_a_click_that_cannot_be_classed_is_no_act_and_only_the_owner_changes_that_rule` | G32, G65 |

Also proved: `a_listed_site_action_raises_a_controls_class_and_never_lowers_the_class_its_name_gives`;
`with_the_owners_mask_off_the_client_adds_none_and_with_the_picture_off_a_step_keeps_none`;
`a_picture_of_the_page_is_read_for_a_named_reason_and_nothing_of_it_is_kept` (the picture half of the look: the old
rule that a picture needs a named trigger is kept; its mask is the driver's);
`a_page_rendered_through_this_filler_reaches_the_web_pack_and_no_stored_row_holds_a_word_of_it` (the filler of
`web.render`, with the pack `web` as a dev-dependency: its own code writes the request and reads the answer).
The four every pack owes: installed and used with no step by hand (sentence 1's test); close, reopen and tick with
one press (sentences 2 and 5); a second reader (sentence 7); an erase with the body switched off (sentence 8).

## Choices of this build
- CHOICE[destructive-class]: the brief declares `browser.press.destructive` with `checkin.class.delete_items`, and its
  gate says the press asks. By the core's shipped table a member's and a delegate's delete of items goes with no ask.
  A delete at a site is one-way and has no copy, so the verb is declared with `checkin.class.outbound_send`: a
  member's and an agent's press asks, an Owner's own goes. The class of its own is need BROWSER-N1.
- An unclassable control (a blank name) on a signed-in origin is of the strictest class: `browser.press.pay`. The
  lead's line: an effect the client cannot class is the strictest.
- CHOICE[account-class]: `browser.press.account` is judged as a send until a pack may declare a class (the brief's
  NEW need); its loss is named as the nearest of the four.
- Every step is bound to the seat's row as its act read it (`BoundEnvelope::of_row`): an act or a press that was
  held, or has not left yet, does not leave after a takeover or a close. This is the old rule of the held act
  (`session/held.rs`: the same act, input, page and guest) as far as the client can hold it.
- A receipt settles a step only when it names that step's own act and says its input was sent whole; a marked
  field's value passes the mask only as one of the mark's own forms (the old display rule), so a page that writes
  the mark's letters beside a readable value is masked all the same.
- A listed site action never lowers the class a control's name gives. The brief does not say; the other reading
  would let a member's row put a pay button under `browser.act`.
- A third takeover verb, `browser.takeover.take`, and a read `browser.seat.read`: the old rule has three states.
- "A member who is not of the run" (sentence 7) is read as: a person whose Grant does not reach the run's place, or
  who holds no power of the pack. A member of the same place with the power reads the seat, as with every pack.
- The seat hangs on a record: a seat's first step (kind `browser.step`) is its run. The seat's row and every step's
  state are keyed under that record's stored id, and every later step names it as its source.

## The stand-in of the driver, and where each shape comes from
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
- `GET /render` and `GET /recorded` have no old form of their own: a rendered page as `{ url, title, text, links }`,
  and the recorder's trail as the driver gives it (the client does not read it).
The stand-in makes no page and runs no browser: it keeps a page as rows and counts what it is asked to do.

## The old lines (old paths in the old repository, `B/` is `crates/oneiron-browser/src/`)
| New | Lines | Old (the brief's section 3) | Old lines | What of it is carried |
|---|---|---|---|---|
| `lib.rs`, `declaration.rs`, `forms.rs`, `press.rs` | 1,020 | REWRITE: `B/lib.rs`, `B/secret.rs`, `B/site.rs`, `B/session/site.rs`; forms of `B/contract.rs`, `B/verbs.rs`, `B/fact.rs`, `B/engine.rs` | 1,518 + 1,394 | the declaration, the verbs' forms, the site actions as rows, the subset of the driver's forms the client reads |
| `body/seat.rs` | 218 | PORT: `B/session/lifecycle.rs`, `B/session/held.rs`, `B/session/guest.rs`, `B/session/request.rs`, `B/answer.rs`, `B/press_answer.rs`, `crates/oneiron/src/inbox/takeover_ask.rs` | 1,460 | who has the browser (`take_over`, `hand_back`, `agent_has`: every case), the held act as a bound envelope, the ask's reason |
| `body/page.rs`, `body/mod.rs` | 576 | PORT: the rest of `B/session.rs`, `B/session/press.rs`, `B/programs.rs`; `B/session/trail.rs`, `B/stop.rs`, `B/receipt_evidence.rs` | 1,428 + 703 | a click classed before it leaves; one sequence of steps; the unknown outcome never sent again (FIX 8010, 10426); a typed secret never in the trail; a picture only with its step |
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
   `browser.guest.sizes`) are read by the driver's process at its start, not by this crate.
7. "The box is signed in to an origin" is known to the client only by a person's word at the release of a takeover
   (and by no fill, which types nothing yet): the driver's own knowledge of a session is not asked. A Setting at an
   origin (the brief: `browser.signed_in.unlisted_effect` at the vault and at an origin): the vault's value only. G65 (a body says the class and the Gate judges again) and G8 (an origin as an outside party) as the
   brief lists them.
8. "Not made" is never written today: a failure of the driver reaches the outcome's entry as one word (BROWSER-N2).
9. `browser.person_holds.keeps_screen` on is read by the body and proved by no test: a step that leaves is bound to
   the seat's row, so none settles while a person holds the guest. Nothing is proved on a second machine. The
   outcome's entry reads every step's state row once for each outcome (it is told an act, not a seat).
10. `browser.recorded.read` hands on the recorder's bytes unread: that they hold no typed secret is the driver's
    rule (the old recorder kept a secret by its handle), not proved here.
11. By the vault's start an agent's own write is asked about before it runs; the gate's tests make the offer of a
    takeover as a member, and an agent's own calls are proved for reads and for the pay press only.
12. A listed site action is read at the call's place and inside it (the cut of the call's place): a call at a
    narrower place does not see a listing made at the whole world. A listing only raises a class or classes a
    control whose name gives none, so a listing that is not seen leaves the class the name gives.
13. The values of `browser.driver.waits` are the brief's (its section 2), not read again from the old drivers; the
    guest's sizes were read from the old configuration file.

## The names other packs lean on
`linkedin` and `workflow-replay` call the verbs; the pack `web` calls the entry `browser.web_render` through its port
`web.render` (name this pack, `browser`, in `web.render.order`). Every name with its form: `src/lib.rs`,
`src/forms.rs`, and the names page of the fan-out. The driver's forms: `src/forms.rs`, module `driver`.
