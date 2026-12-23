# pack-calendar: notes of the first build

## Mend run 7, one more run before the landing: the fifth reading (the newest lines)

Numbers on the builders' machine at the last commit of code of this run (shared, load 40 to 84): `cargo check -p
pack-calendar` after a warm one-line edit 0.58, 0.52 and 0.48 s; `cargo test -p pack-calendar` by the wall clock 5.3 s
for 135 tests: 44 in the crate, 91 through the base host. The crate holds 9,544 lines of Rust under `src/` apart
from its two test files (this run: 242 added, 230 taken away; 11 of the added lines are a unit test beside the
code it proves) and 3,923 lines of tests (298 added, 53 taken away).

What it mended, each with a door that was run red before its mend:
- THE ADMISSION THAT COUNTS, WHOLE (the reading's HIGH; the open half of the need CAL-N6; `body/import.rs`,
  `body/wire.rs`, `body/push.rs`, `body/event.rs`). The import Setting reads as set also where a member set it under
  a Grant that names the key; Memory counts only the Owner's own set; and a body cannot tell the two inside its act.
  The pull settled on the Setting's VALUE: it closed the event's believed facts and wrote its words and its kept
  text before Memory's verdict, and a decline then left the rejected words on an event that had lost its admitted
  facts. Now NOTHING is settled on the Setting's value. EVERY revision lands WAITING (`Land::Settled` is gone):
  nothing believed is closed, no word of it is written to the event, and its text is the waiting revision's own
  row. Where the Setting reads as set the claims are stated FROM the account's row, so Memory approves them at
  their birth where the Owner set it himself and holds them as proposed where anyone else did. The act then
  enqueues ONE piece of the pack's own work, `calendar.pull.settle` (only the core calls it; one piece for each
  such act), and its try at the next tick reads MEMORY'S OWN VERDICT on the claims each waiting revision of the
  account's system stated: every one approved, the revision is settled as an approval settles it, with no act of
  a person (the owner's ruling: a connected and admitted calendar syncs with no OK for each event; its events
  come in ONE TICK after their pull); one held as proposed, the revision stays waiting and the review names it. An
  absence and the passport of a push's look-up take the same route. A decline leaves no word and no byte of a
  waiting revision (`end_waiting`). A claim that Memory approved and that a waiting revision still names reads
  inside this pack as proposed and NOT as believed until its settle (`ClaimSeen::approved_waits`): no read, no
  window, no push and no invitation builds on a fact of a revision before its settle. The try closes no claim a
  person stated, and a revision that says an event a person wrote is left to a person. The review's "held back"
  list of mend run 6 is gone with the rows it read: no admitted row names a proposed claim any more.
  Doors (`tests/calendar/fifth_reading.rs`, both run red): a member's set under a named Grant, a pull, ticks: the
  event keeps its words, its status and its believed passport, the revision waits, the review names it, a decline
  leaves no row and no large bytes of its words; the Owner's own admission, a pull: the revision waits inside the
  act, ticks: settled with no ask and no settle by a person, and a newer revision the same way. Red before: the
  first showed the event renamed to the words nobody admitted while its claims waited; the second showed
  `import.proposed` 0. Sentence 4's own door now ticks after each pull of the admitted account.
  LIMITS, said as they are: between the pull and the tick ANOTHER pack that reads this pack's claims straight from
  Memory sees an admitted account's new claims as believed BESIDE the ones they replace (the read of this pack does
  not); `calendar.review.list` names an approved revision too until its tick, and a person's settle in that moment
  decides it. The need CAL-N6 stays filed: with the verdict in the act the tick would not be needed.
- THE PACK'S GRANT AND MAIL'S VERBS (the lead's piece B). The brief's row for `calendar.invite.send` says it
  "renders the text of one revision, keeps it, calls mail's send verb", and its sentence 6 says "exactly one
  message leaves through mail's send verb"; the brief also says of the Grant the pack asks for itself "nothing
  that sends". What the Gate asks was run: with `mail.message.send` taken OUT of the Grant the pack asks for (and
  nothing else changed), the Owner's OWN invitation, approved by him, is refused at the nested send with
  `grant.missing_power` (told in the pack's word `calendar.mail_refused`), and no send of mail's is asked
  (`fifth_reading::with_mails_send_taken_out_of_the_packs_own_grant_...`). The nested send cannot run without it,
  so the send STAYS in the Grant on the ground of the brief's two sentences. Of mail's verbs the Grant names ONLY
  the six the invitation's nested calls need: `mail.account.list` (the connected account that is the organiser),
  `mail.draft.put` (the draft's fixed words and the frame's recipients), `mail.draft.put_parts` (the calendar part,
  written from the event), `mail.draft.read` (the revision the send names; the state of the invitation before),
  `mail.draft.discard` (the retire of the older draft that has not left), `mail.message.send` (the send). The ONE
  entry of the pack that calls a verb of mail's is `calendar.invite.send`, a verb a person calls and that asks. NO
  job and NO work of the pack's calls one (the pull, the import, the push's work, the look-up, the pull's settle):
  `tests::the_packs_grant_names_of_mails_verbs_only_the_six_an_invitation_calls_and_no_job_and_no_work_of_the_pack_calls_one`
  proves it of the declaration and of the body's modules (mail's verbs are named in `body/invite.rs` alone, and
  the body reaches that module for the invitation's verb alone), and every door of the pull, the push and their
  work runs in a vault where mail is not installed.
- THE MARK "INVITED" (`body/invite.rs`; old `invite/hygiene.rs`, "bound"). A REQUEST's recipient is marked as
  invited only where mail's send answered done in the same act. Where mail holds the send, the recipient is HANDED
  (`InviteRow::handed`, a new last field), and the next invitation moves it to `invited` only when MAIL's own state
  of that outgoing (`mail.draft.read`) says the send was admitted (sending, sent, not confirmed). A send that was
  declined, dropped or set aside marks nobody, and a CANCEL to anyone not invited is refused
  `calendar.not_invited`. Door, run red (the mark was written for a held send):
  `invite::a_cancel_goes_only_to_a_recipient_whose_invitation_mail_says_left_and_a_send_that_mail_still_holds_marks_nobody_as_invited`.
  NOT PROVED here: the cancel that goes once mail says the send left, and with it the CANCEL's draft through the
  host: in this pack's tests no mail service is filled, so mail admits no send (mail's stand-in service,
  CAL4-C-STAND-IN). The CANCEL's text is proved where it is rendered (`src/ics/emit.rs`,
  `a_cancel_is_the_same_uid_at_its_sequence_with_the_method_cancel_and_the_status_cancelled`, added in this run
  for the lines the host's door of the cancel's draft can no longer reach; not a mend, so not run red).
- THE RETIRE FAILS CLOSED (`body/invite.rs`). The invitation before is read at mail ONCE for every invitation after
  the first; when mail does not show it (refused, not at hand) the new invitation is refused
  `calendar.mail_refused` and nothing is written. Door, run red against the read that failed open (a new draft was
  opened beside the older send): `invite::a_newer_invitation_is_refused_and_writes_nothing_when_mail_does_not_show_the_older_draft`.
- AN ACCOUNT'S ID (`body/wire.rs`, `check_opaque_id`). A location with no scheme is refused also on a host with no
  dot (told by its port: `name:8080/...`) and with a user part before the host (`user@host/...`). Door, run red:
  `fifth_reading::a_location_without_a_scheme_on_a_host_with_no_dot_or_with_a_user_part_is_refused_as_an_accounts_id`.

NOT DONE in this run, each with its reason:
- The try of the push's work names the intent's row beside the event's (the reading's line on binds): a port's fill
  is bound to ONE row (`BoundEnvelope::of_row`; `CoreCalls::call_port` takes one envelope). Need CAL-N11.
- A held invitation whose event's STATUS, zone or kind of time changed through a claim alone (no new version of
  the event's row) still sends at the yes: the settle of this run puts the event's row again with every approval,
  the review's and the work's; a claim changed by Memory's own verbs does not.
- "Exactly one message leaves", counted at mail's service; sentence 5's passport read as a passport; the reading's
  four LOW lines (the undo of a pause, the class of `calendar.push.write`, `handed_at` on a refusal, the length of
  `forms.rs`, now 893 lines).

## Mend run 6, the fourth and last mend: the lines of the second reading of mend run 5 (the newest lines)

Numbers on the builders' machine at the last commit of code of this run (shared, load 27 to 38): `cargo check -p
pack-calendar` after a warm one-line edit 0.73, 1.68 and 0.89 s; `cargo test -p pack-calendar` by the wall clock 8.6
and 4.5 s for 128 tests: 42 in the crate, 86 through the base host (`tools/test_change.py` counts them at the tip). The
crate holds 9,532 lines of Rust under `src/` apart from its two test files (this run: 541 added, 134 taken away)
and 3,678 lines of tests (790 added, 51 taken away).

What it mended, each with a door that was run red before its mend unless said otherwise:
- THE PUSH'S INTENT STANDS BEFORE THE WRITE (sentence 5; `body/push.rs`; old `connectors/outbound.rs`, the outbox
  staged first). `calendar.push` asks the connector for NO put. It checks the event's version and the destination's
  revision as the caller named them (`PushArgs` gained both at its end), reads what the service holds, and commits
  the push's row, pending: the SEQUENCE and the content hash of the text, the event's approved version, the
  condition of the write, and the id of ONE piece of the pack's own work (the push's key and the act: one approved
  act is one write). A try of that work (`calendar.push.write`, only the core calls it) renders the text again, hands
  it to the connector's `put` bound to the event's row at the approved version, and is the work's LAST try whatever
  it hears: an answer, one that does not read, none at hand, a refusal. The intent stands and the look-up settles
  it; no second write starts. The event or the account changed since the approval: the intent is withdrawn and
  nothing is handed over (`calendar.push_withdrawn`). The look-up waits while nothing was handed over. Doors in
  `tests/calendar/push.rs`: the sentence's own (no request to put right after the push's commit; one after the
  try; the close after the service took the put; the reopen; ticks; the look-up; ONE request counted, the refused
  ones too); a reply that cannot be read; a member's HELD push approved after the event changed
  (`calendar.event_changed`, no request, no intent) and another destination revision
  (`calendar.destination_changed`).
  LIMITS, said as they are: the try declares the effect `calendar.wire_handed`, which is NOT guarded (the Gate runs no
  try that reaches a guarded effect; the send is judged at `calendar.push`). A connector whose own `put` asks is a
  SECOND ask for one push (need CAL-N10). The base host has no door that cuts a try between the filler's commit and
  the try's own: "a crash there" is held by the Gate's rule that a try's fill is found again by its request, which
  this pack's tests do not reach. The approval names the event's version and the destination's revision, not the
  account's configuration: an account detached and attached to another calendar under the same system between the
  ask and the yes is caught only where that calendar holds another revision. THE RULE OF LANDING 61 (a call that may be held names in `ActInput::binds` every row its
  request is made from) IS BUILT where this pack writes the frame: the invitation's nested calls of mail. Mail's
  send names the draft's record (the row mail's send binds its request to) and the EVENT'S row (the calendar part
  is its text); `mail.draft.put_parts` names the event's row; `mail.draft.discard` names this pack's own row of the
  invitation (the draft's id is read from it); `mail.draft.put` names none (its words are fixed and its recipients
  the caller's). Door: `invite::an_invitation_held_at_mail_whose_event_changed_before_the_yes_sends_nothing_because_its_send_named_the_events_row`
  (run red: without the name the yes ran the stale send). The push: its CALLER writes the frame and names the event's
  row (`RowKey::by_id("memory.entity", event)`); the push's work binds its hand-over to that row
  (`BoundEnvelope::of_row`). Door: `push::a_held_push_that_names_the_events_row_runs_nothing_at_the_yes_when_that_row_changed_and_is_handed_over_once_when_it_stood`.
  NOT REACHED: the try's hand-over is a port call, which carries one bound row and no list of names, so the
  intent's row is not named beside the event's; a caller cannot name the account's row (its table has no reader
  rule: a caller's view does not give it, and a named row that is not seen refuses the ask).
- THE ECHO'S EVIDENCE OUTLIVES A CONFLICT (the old pull request 10364). The push's row is the evidence of the write
  it handed over whatever its state since, and keeps the SEQUENCE and the hash of each earlier write that was handed
  over and did not settle. Door: the pack pushes the event as cancelled, another writer's text makes the look-up a
  conflict, the person takes the event up again, the late copy of the cancelled write arrives: no row of the event
  is written and it stays confirmed.
- THE INVITATION (`body/invite.rs`). Bound to its EXACT envelope (every role and address, normalized, one
  fingerprint) and to the event's version: another recipient, a Bcc too, is another invitation with its own draft.
  The row says what was handed to mail, never what was delivered (mail's outcome is not heard here, C-9): the same
  invitation approved again while mail holds its draft unsent asks mail's send again. A CANCEL goes only to a
  recipient an invitation of this event was handed to mail for, whatever the agreement Setting says (old
  `invite/hygiene.rs`); the row keeps a MARK of each invited address, written from the event. A newer invitation
  sets the older unsent draft aside first, with mail's own `mail.draft.discard` (the landed mail pack declares it;
  the names page of mail does not list it: a line for the lead). Three doors in `tests/calendar/invite.rs`.
- THE IMPORT AND THE WIRE (`body/import.rs`, `body/wire.rs`, `body/window.rs`). Each event is paired with its own
  lines BEFORE the masters are put first (a detached occurrence before its master kept the wrong bytes; a text of
  two calendars is refused whole by the parser, so that half of the reading's line is no fault: pinned). An
  unchanged event seen at ANOTHER resource: the row of its text is put again naming the new resource and revision,
  with the cursor; no claim is written (the rename A to B, then B gone: the event is ended). A detached occurrence
  that VANISHED from its source masks nothing (old `ingest/admission.rs`, the mask retracted with the absence's
  cancel): the master's occurrence is visible and busy again; one the source still carries as cancelled stays
  cancelled. The PROVED tombstone of a calendar the vault wrote to ends the event (the host's own delete), the
  tombstone of the pack's own CANCELLED write does not, an omission proves nothing, another source that carries the
  event keeps it (four doors: the host's delete, the pack's own cancelled write, another source that still carries). A feed's location with NO scheme
  (a host, then a path) is refused as an account's id, and no stored row, kept input or receipt holds it. Doors in
  `tests/calendar/fourth_reading.rs` and one in `body/import.rs`.
- THE UNDOS, SAID TRULY: `calendar.event.put` and `calendar.account.detach` state no undo; `calendar.push` is one-way.
- THE DECLINE REPLICATES. A waiting revision's row that is declined, accepted, replaced or withdrawn is put again as
  a terminal state with NO content, after its delete in the same batch (the delete lets its large bytes go; the
  put is what other machines take; need CAL-N9 says what that leans on). Door on two machines with a full copy
  each: before the mend BOTH held the declined row and bytes again after one exchange; now neither.
- THE ADMISSION THAT COUNTS, its first half (need CAL-N6). Under a member's set of the import Setting (a Grant that
  names the key) the pack's row says "admitted" while Memory holds every claim as proposed. The review now names
  those events and its settle accepts or closes exactly those claims. NOT DONE: inside the pull's own act the pack
  cannot read Memory's verdict, so the event's words and the closing of the older head are still written there on
  the Setting's value. The way that would mend it with today's core: the pull states the claims and lets them
  wait, and a try of the pack's own work at the next tick reads Memory's verdict and then does what a settle does.
- FIVE MED LINES: a cadence too large to name a moment is refused with the names of its keys (it PANICKED inside
  the body before); an imported event with no SUMMARY is named by its UID (old `event_name`); a fetched resource
  with two UIDs, or a UID in two resources, does not move the cursor; the claims' decoder refuses what a write
  refuses (a wall time out of range, an empty or unbounded text; old `claims/codec.rs`); the per-claim list
  searches are sets (no door: a cost). One LOW line beside them: the conversion of civil fields to the UTC carrier
  stood three times and stands once (`series::civil_start_key`).
- FOUND AND TRIED, NOT BUILT (the lead's line: what needs the verdict inside the same act stays not done): the batch
  that Memory's move answers with carries each claim it states, and the claim's stored form reads with the
  contract's `ClaimBody`: its approval is `Approved` under the Owner's own admission and `Proposed` under a member's
  set (seen in a probe that was taken out again). So a body can READ Memory's verdict inside its act, but only
  AFTER the move that also writes the event's words. An experiment, taken out again, stated the revision as
  settled, read the verdict, and where it was not approved made the move again as waiting: the admitted paths kept
  passing, and the other case was refused at the commit with `gate.not_memorys_move` (the first move's keys are
  the move's, also when its batch is not joined). The verdict has to be known BEFORE the move that publishes:
  that is what CAL-N6 asks of the core.
- THE TESTS' FILLER counts every request to put it is sent, the refused ones too; a collection under `/garbled/`
  takes a put and answers bytes that do not read; a put that lands moves the collection's sync state on, as a set
  does. It is still a test pack of the port's forms and no CalDAV on the wire (the second reading's three lines on
  that stand as they are: NOT DONE).

## Mend run 5, the third mend: the push, the invitation, the owner's sync ruling (as that run left it; mend run 6 above says what changed since)

Numbers on the builders' machine at the last commit of code of this run (shared, load 22 to 31): `cargo check -p
pack-calendar` after a warm one-line edit 0.53, 0.58 and 0.78 s; `cargo test -p pack-calendar` by the wall clock 3.2
and 3.5 s for 106 tests: 40 in the crate, 66 through the base host. The crate holds 9,125 lines of Rust under `src/`
apart from its two test files (the run before left 8,216: 1,012 added, 103 taken away) and 2,922 lines of tests
(the run before left 2,073: 886 added, 37 taken away).

What it built and mended, each with a door that failed before its mend unless said otherwise:
- THE THIRD READING'S HIGH LINE (a wider place's whole view ended the events of a place inside it). A pull's sweep
  and a review take only events whose row sits AT the call's place; an attach refuses a system that an attached
  account of the same, a narrower or a wider place holds, and the word says which (`calendar.system_taken`,
  `calendar.system_taken_narrower`, `calendar.system_taken_wider`). Doors in `tests/calendar/third_reading.rs`, with
  a project inside the home place.
- Its three MED lines: only an ADMITTED passport of another system keeps an absent event alive (a file nobody
  reviewed does not); a pull does not undo a pause (a firing that outlives the pause's disarm, made on another
  machine, asks nothing, writes nothing and disarms; a pull by hand of a paused account leaves it paused; only the
  attach takes it up again; proved with a second machine); the titles map is built once, in the titles read alone
  (no door: a cost).
- THE PUSH (`calendar.push`, `calendar.push.settle`; sentence 5; `body/push.rs`). The push asks the wire's `look_up`
  what the service holds under the event's UID and hands the event's text to `put` only when the vault has read
  that text (its admitted passport of the system, or its own settled push), or none is there and the vault knows of
  none: the condition "unchanged since it was read", with the resource and the revision the look-up named. It
  writes the push's row (`calendar.push_state`: ids, a state, two moments, the SEQUENCE and the content hash of the
  text; written from the event) and arms the look-up for that row at the account's cadence; it states no passport.
  The look-up (`calendar.push.settle`, the armed job or by hand) settles the row: the service holds the pushed text,
  and the passport is stated (outbound) with the text the service holds kept beside it; it holds another text or
  none, and the push is over with the receipt word `calendar.conflict`; it cannot tell, and the look-up is armed
  again. A push whose outcome is not known is refused a second time (`calendar.push_pending`): nothing is sent again
  on a guess. A text that comes back with a push's SEQUENCE and hash is its echo and writes nothing, also BEFORE the
  look-up (the old pull request 10364). The text is rendered from the event's own facts (old
  `connectors/remote.rs`, `render_component`), its time as it was said, with its description; it names NO attendee
  (a calendar service sends invitations of its own to the attendees of a text put to it). `DTSTAMP` is the moment the
  event's row was last written, so one event renders the same bytes when the act runs twice. The Owner's own push
  goes with no ask (the Gate's rule for his own act); a member's is held by a Grant that names it.
- THE INVITATION (`calendar.invite.send`; sentence 6; `body/invite.rs`). The verb writes a draft of mail's
  (`mail.draft.put`), gives it the calendar text as its part WRITTEN FROM the event's row (`mail.draft.put_parts`),
  reads the revision (`mail.draft.read`) and calls mail's own send of exactly that revision (`mail.message.send`).
  Mail asks its person and binds the send to the draft; this act waits on no send, so its own row
  (`calendar.invite_state`: mail's outgoing message, the SEQUENCE, the content hash, the version of the event; written
  from the event) is written whether mail's send is held or done. The next invitation is judged against that row by
  the old UID and SEQUENCE law (`passport_decision::classify_invite_revision`, ported before, called now): the first
  is a REQUEST at 0, the same content again is a replay and moves nothing, anything else is the same UID one
  SEQUENCE higher, an update as a REQUEST and a cancel as a CANCEL. A row whose `event_version` is not the event's
  row's version is out of date against it. THE DRAFT'S OWN WORDS NAME NOTHING OF THE EVENT ("Invitation"): mail's
  draft takes no source for its words, so a name of the event there would outlive the event's erase (found by the
  erase's scan in this run); the event stands in the part alone. The event's erase takes the part, the pack's row
  and the ask of mail's send. With `calendar.invite.requires_agreement` on (its default) every recipient is refused
  `calendar.no_agreement`: a body is shown the frame's addresses and their roles and nothing that proves an
  agreement (no Grant that names an address, no thread of mail's, no booking). THE PACK'S OWN GRANT ASKS FOR MAIL'S
  FIVE VERBS (`mail.account.list`, `mail.draft.put`, `mail.draft.put_parts`, `mail.draft.read`,
  `mail.message.send`): the Gate asks every holder on the way of a nested call for the verb's power. No job of the
  pack calls them, and mail's send still asks its person.
- THE OWNER'S RULING OF 2 DEC (a connected calendar syncs with no OK for each event; sentence 4), on the core's
  import Setting. `calendar.import.settles` is declared exactly as the core's helper declares it: one risky value at
  each account's row, OFF by default. The Owner sets it himself at the account's row, once, with the core's own verb
  (no verb of the pack can set it, and the attach does not). A pull of such an account states its claims from the
  account's row, Memory settles them at their birth, and the import does in the same act what an approval did: it
  closes what the revision replaces by the settle's own rule, writes the event's words and keeps the text as the
  system's admitted one. An absence from a whole view and the passport of a push are settled the same way. Without
  the admission, for a file handed in, and for a revision of an event a person wrote (Memory settles no claim
  against a person's word), everything waits for `calendar.review.settle` as before. LIMITS, said plainly: the value
  stays on the machine it was set on, so an account pulled on another machine waits there until the Owner sets it
  there; and the body reads the Setting's VALUE: a value set under a Grant that names the key (not by the Owner's own
  act) admits nothing in Memory while the body writes the event's words, and such claims then wait with no review
  row (need CAL-N6).
- The core's claim door (a pack's Claim kind is kept from the core's generic claim verbs): two doors that stated a
  passport through Memory's own verb are turned round to the core's refusal, and a member's generic statement of
  the pack's status claim is refused (`mends::a_passport_labelled_an_import_and_a_members_status_claim_...`).
- The second reading's line 25 (the cursor, tombstones, ETags; `body/wire.rs`, `body/import.rs`). The pull sends the
  cursor the last whole batch left. The kept text of an event names the resource it came as and the service's
  revision of it (`SourceTextRow::seen_as`, at the END of the row's form); from those rows the pull knows what it
  holds (`import::resources_held`: one scan of the pack's table of kept texts for each pull). A resource the listing
  names at the revision the vault holds, with nothing of the system waiting on its event, is not fetched again and
  counts as carried, unchanged. The events a listing from a cursor says are gone are ended by the sweep's own rule,
  each on its basis as the old code had it (`ingest/admission.rs`, `sweep_resource`): an event whose resource the
  service says is GONE (a tombstone) is the source's own report of a cancel, basis "imported cancel", which a later
  live revision does not end (old `admission/recurrence.rs`: a live revision ends an absence's cancel and no other);
  an event the vault holds under a resource whose new text CAME and no longer carries it is an omission, basis
  "absent" (a resource that was listed again and not handed over proves nothing of its events: found by a second
  look at this mend, with its own door). An absence forgets the resource, so the event seen again is fetched. A cursor the service no longer knows is dropped,
  nothing is read as changed or gone, and the next pull lists the calendar whole. The cursor moves only with a batch
  in which every resource asked for came, as before. SAID PLAINLY: the first commit of this line ended a tombstone
  as an absence, built before the old file was read; the commit after it corrects it.
- The second reading's line 28, its other half: what is kept of a calendar text for an event is the calendar's
  opening lines, the zones the event's own lines name, the event's own lines and the closing line, each byte for
  byte: it reads alone, with the zone rules its time was said under.

Old files read in this run as the list of cases: `C/connectors/outbound.rs` (2,115 lines; its first 720: the staged
row before the call, its four states, no write over a text not read, the SEQUENCE raised only when the service
holds the UID), `C/connectors/remote.rs` (its `render_component`, about 110 lines), the old records' file of the
outbox states, `crates/oneiron-server/src/calendar_host/caldav.rs` (`put_vevent` and `receipt`, for the tests'
filler), `C/invite/admission.rs` (its first 80 lines and its list of functions), `invite/mime.rs` and
`invite/payload.rs` (their first 60 lines). `body/push.rs` (262 lines) stands for the cases of `outbound.rs` that
are this pack's; `body/invite.rs` (138 lines) for `invite/admission.rs`, `mime.rs`, `payload.rs` and
`publication.rs` (621 lines) with mail's draft and send in the place of the old ledger.

NOT DONE in this run, each with its reason:
- Of line 25: the dating of a cancel by the source's first report (the old passport's `cancelled_since`, and the
  cancel a pull held back while a write was in flight) is not kept; the tombstone of a resource the vault itself
  WROTE (a pushed event's resource deleted at the service) ends nothing here, where the old code cancelled an event
  that no inbound source carried; what waited for a review before its account was admitted still waits for its
  settle (a replay of a waiting revision moves nothing); a listing the service cut short (the old wire's status 507) has no word in the
  port's forms; the scan of the kept texts for each pull is a cost a row for each resource would take away.
- Line 31 (where the pull's job fires; the cursor in the shared row): NEEDS THE CORE (CAL-N5). A body is told
  nothing of its machine; an armed job fires where its arming act ran, and a job for the home machine armed
  elsewhere never fires.
- Line 29 (the put's undo): NOT DONE. One verb makes an event and writes one that stands; the put of the revision
  before undoes the second and nothing undoes the first but a cancel. A declaration names one undo: the verb is
  split, or its undo is "unstated" (which holds a member's put on silence). The lead's to rule.
- Line 22 (a counted walk far from its start), 20's other half (the kind of a turn of talk is another pack's name),
  42's other half (`calendar.search`, `calendar.import.revert`), 41 (levels and a seal): not reached.
- The third reading's five LOW lines: not reached.
- Of the push: a series goes to a service as ONE text with its exceptions; this build pushes single events and
  refuses a series and a detached occurrence. The remove of a pushed event (`calendar.wire.remove`) is not built. A
  push to a detached account that still waits is looked up no more. An event whose passport is outbound is not
  ended by its system's absence from a whole view (the sweep reads inbound passports).
- Of the invitation: a series and an event in civil time are refused (the ported emitter writes instants on the UTC
  clock); mail's outcome is not heard (C-9), so the pack's row says what was handed to mail and not what left; no
  read verb tells that an invitation is out of date (the row holds the event's version it was written from).

## Mend run 4, the second half of the mend after the second reading (as that run left it; mend run 5 above says what changed since)

Numbers on the builders' machine at the last commit of code of this run (shared, load 10 to 32): `cargo check -p
pack-calendar` after a warm one-line edit 0.42, 0.48 and 0.49 s; `cargo test -p pack-calendar` by the wall clock 2.3
and 2.5 s for 86 tests: 39 in the crate, 47 through the base host. The crate holds 8,216 lines of Rust under `src/`
apart from its two test files and 2,073 lines of tests (`src/tests.rs`, `src/series/tests.rs` and `tests/`; the 16
lines of the one test inside `body/import.rs` are in the first number; by the same count the run before left 7,887
and 1,680). This run added 446 lines of code and took 133 away, and added 420 lines of tests (404 in the test
files, 16 in `body/import.rs`).

What it mended, each with a door in `tests/calendar/mends.rs` that failed before unless said otherwise (the number
is the line of the second reading):
- 7, for an approval (old `C/ingest/property_claims.rs`, `reconcile`: a source retracts only the claims it holds).
  The admitted revision's row (`calendar.source_text`, the key without `/waiting`) names the claims that stand of its
  source; an accepted revision closes those alone, and no admitted fact of another source or of a person. Where two
  sources' facts of one kind are believed side by side, a read takes the claim with the lower id, as the old read did.
- The two passport heads are bound to the pack's own rows: a passport is the publisher's word by its source class AND
  by the row of the pack's own that names it (the admitted revision's, the waiting revision's), never by its value.
  Before, a passport stated as an import through Memory's own verb hid the waiting revision, and a pull stated it again.
- 20, its second half: an event found in talk that names no UID is named by the set of the records it was found in.
- 21: a detached occurrence whose series is neither here nor written by the same text makes no event and is counted
  under `refused` (old `C/ingest/admission/recurrence.rs`); and its own name is `<series UID>`, the separator U+001F,
  `<the start it replaces>`: a frame no UID can spell (a UID holds no control character), so a plain event whose UID
  reads like the old `<UID>/<start>` no longer takes its id.
- 23 (the old read service's rule, FIX 17869): `calendar.occurrences` ends its answer with `civil`, a list that tells
  for each item in civil time its days or its wall times as they were said (`occurrences::civil_occurrences_named`,
  ported before, is called now); the list stands at the END of the published form, proved against the form first
  published in `src/tests.rs`. `calendar.titles` ends with the same list.
- 24 (old `C/freebusy.rs`: "a held claim may keep a slot busy and never frees one"): `calendar.busy` reads every
  event as written AND as each revision of it that waits would set it; a slot either read finds busy is busy. A
  pulled event blocks its time before its review; a cancel that waits frees nothing until it is accepted.
- 26: a pull imports only resources its listing named, reads absence only when every listed resource came, and keeps
  the listing's cursor only then.
- 27: the facts of one event are asked of sets of the claims' texts, not of lists (no door: a cost, not a result).
- 30: the pull declares the effect `calendar.wire_read` (not guarded). 32: a pull that a refused login pauses ends in
  the receipt word `calendar.paused_login_refused`, also as the armed job.
- 38: the two keys of the cadence are declared at the vault AND at a row of `calendar.account` (kept on the machine
  where they are set); the next pull is armed by the value at the account's own row where one is set.
- 39: an attach of a live account exactly as it is attached writes nothing and keeps its cursor and its armed pull.
- 42, three of its doors: `calendar.account.pause` (a state of the row; the attach of the same account takes it up
  again), `calendar.titles` (the occurrences of a window with their titles and times, nothing else of an event) and
  `calendar.passport.read` (how each system knows one event, and nothing else of it).
- 37: after the refused attaches no stored row of the pack's, of Memory's or of the Gate's holds the refused link,
  token or password (a scan of every stored row).
- LOW 43, 44 (the two tests compare bodies and versions), 45 (the core's hex functions), 46, 48, 49 (a page's
  cursor ends with a mark of the window it was given for, and another window refuses it; in `src/tests.rs`), 50 (the
  stand-in lists a collection's own members and answers a collection it does not hold as not there).

THE WALL (the reading's first line), MENDED AS A TABLE'S ROW WITH THE READERS OF ITS EVENT (the lead's ruling while
request CAL-N4 is open). The kept calendar text stays a row of the pack's own table `calendar.source_text`, and the
table is read by the readers of its sources: every put of a row is Memory's move that writes it FROM its event, also
where the same batch puts the event (`put_table_row_in_batch`), so its lineage names the event, a reader who is not
shown the event is not given the row, and the event's erase takes the row and its large bytes. The text itself is
the event's own lines of the calendar text, BYTE FOR BYTE as they came, as the large bytes of the row (the
reading's line 28: nothing is rendered again; the lines of the calendar around the event are not kept, since they
would stand once for each event of a text); the row holds the summary and the description the parser decoded,
which an approval writes to the event. A text whose events' own lines cannot be cut out exactly is refused
(`calendar.text_unreadable`). Doors: sentence 8 (the event's exact lines in the large bytes before the erase, none
after); `owed::an_erase_reaches_an_imported_events_kept_text_and_its_large_bytes_with_the_body_switched_off`;
`owed::memorys_own_reads_give_a_member_of_another_place_no_row_of_an_imported_event_and_none_of_its_passport` (the
kind's rule, the stored lineage row that names the event, nothing of the kind for a member who is not shown it).
- NOT PASSED, CAL-N4: the kept text as a Record of Memory's. It was built whole and run at the base host: from an
  event that STANDS the record is read (28 of the 31 doors of that moment passed); from an event that the SAME batch
  puts (every first import) it is stored and given to NO reader, the Owner's settle included, because Memory reads a
  record's sources through the view alone. The build is kept as a patch outside this tree for the run after the core
  lands the move.
- SEEN, not passed: the core's own reads (`memory.read_row`, `memory.read_by_kind`) give no row of a pack's table
  to anyone, the Owner included, so no door shows the reader rule through them; and the Owner's `memory.redact`
  asked with the kept text's key is refused `memory.not_redactable` ("only the words of a record or of a claim are
  redacted here"): the Owner takes a kept text out by the erase of its event.
- A COST of the large bytes: an approval puts the admitted row again, so it reads the row's bytes and stages them
  again (bytes are bound only by the act that staged them); an act that read large bytes keeps no answer, so a
  repeat of a settle's call is told done with its answer not at hand.
- A TWIN of the Wall, found and mended: the account's row held `own_address`, the address its person is invited by,
  in a table with no reader rule that no erase reaches. The row keeps a MARK of it now (a fingerprint, purpose
  `calendar.own_address`, of the bare address in lower case), and `calendar.read` tells an attendee as the vault's
  own by that mark; the door of the attendees asserts that no row of the pack's holds the address. A mark is not
  the address, and whoever knows an address can still test it against the mark: a line for the lead.

NOT DONE in this run, each with its reason:
- The invitation (`calendar.invite.send`; sentences 6 and 9). Mail's draft parts have landed. What stands before it:
  the door needs a mail service on loopback and a kept login, and mail's stand-in lives in mail's own test files;
  `call_verb` takes no bound envelope and mail's send is a verb, so an EDIT of the event after an approval cannot stop
  the send (an erase can, through the part's source); and the contract shows a body no proof that a Grant names a
  recipient. Each is a line for the lead.
- The push (`calendar.push`; sentence 5). The sentence is the shape of an effect outside with a later outcome; the
  port's members answer inside the vault. The passport a look-up settles would be written by the pack's own act,
  which Memory holds at its birth (CAL-N1). The ruling on where a push's pending state lives is asked of the lead.
- 20, its first half: the check that each record of evidence is a turn of talk. The kind of a turn is another pack's
  name and is not published.
- 22 (a counted rule far from its start): as the run before left it.
- 25: every listing still asks a whole view; the stored cursor and the service's tombstones are not used. The old
  rule dates a tombstone as the source's cancel (`cancelled_since`, the deferred cancel): a port of its own.
- 28, the part left: the lines of the calendar AROUND an event (its method, its zone definitions) are not kept with
  it; they are read at the import and steer the claims that are stated.
- 29: `calendar.event.put` names itself as its undo, as the brief says. For a first put no earlier revision exists;
  "unstated" would hold every member's put for an answer. Asked of the lead.
- 31: an account's pull is armed on the machine that attaches it; the core fires an armed job where its due row is.
- 33 (CAL-N1), 34 (the push), 35 (the invitation), 36 (G36), 40 (C-9): by their ids.
- 41: no sealed level is offered (it needs a field of the put's input form, which callers hold a copy of).
- 42, the rest: `calendar.search` (the core's plain search takes a limit and no place to go on from, so "the next
  page is asked for" has no means yet) and `calendar.import.revert`.
- 47: `disclosure_rung.rs` and the invitation's classifier are ported and have no caller in the body
  (`occurrences::civil_occurrences_named` is called since line 23's mend).
- CAL-N2, tried again after the merge: one joined move over an event that stands is still refused
  (`gate.not_memorys_move` at a key of `memory.index.words.posting`); the body keeps a move for each claim.

A CHANGE OF THIS RUN THAT AN OLDER VAULT WOULD MEET: an admitted revision whose row names no claims (written before
this run) is no head any more; its next pull states the event again for the review. Nothing of this pack has landed.

## Mend run 3, after the second reading (as that run left it; mend run 4 above says what changed since; the rest of this page is the first build's, corrected where a run changed it)

Numbers on the builders' machine at the last commit of code of this run (shared, load 24 to 55): `cargo check -p
pack-calendar` after a warm one-line edit 1.4 s; its tests 2.0 s (68 tests: 37 in the crate, 31 through the base
host); the crate holds 7,887 lines of Rust of code and 1,344 of tests. This run added 479 lines of code and took
150 away, and added 507 lines of tests.

What it mended (each with a door in `tests/calendar/mends.rs` unless named otherwise):
- WHOSE AN IMPORTED FACT IS. A file a person hands in is a source of its own (`file:<name>`), never an attached
  account's system and never a whole view. The admitted passport is the head a revision is classified against; the
  revision that waits tells only its own replay (old `passport/feed_diff.rs`). Every waiting claim, passport and text
  belongs to ONE source: the row of a waiting revision (`calendar.source_text`, key `.../waiting`) holds its text and
  the ids of the claims it stated, apart from the admitted revision's text; a newer revision of the same source
  replaces exactly those claims, and a pull or an import of another source touches none. `calendar.review.list`
  gives a source's waiting ids and the list's version; `calendar.review.settle` names that version
  (`calendar.review_changed` when it changed) and answers for its own source alone.
- THE ACCOUNT. An attach refuses a link, a login in the name, a custody handle's spelling and the file namespace
  (the system and the calendar are the connector's opaque ids). A pull runs at the account's own place
  (`calendar.account_elsewhere` from a place above). A detach is a state of the row, not a delete.
- AN ERASED EVENT that a text still lists is passed over and counted (`erased_here`), and the rest is imported.
- THE WINDOW READS. The named calendars are chosen before any expansion; every interval is cut to its page; a
  series that ends its step budget inside a slice ends the PAGE there with a cursor (door in `gate.rs`). The budget
  is measured over the range the expansion really walks (`occurrences::walked_range`, one place).
- THE ATTENDEE'S VALUE is written with the lengths of its role and status; a series master's zone holds no `;`.
- `calendar.read` tells, at the END of its answer, for each attendee whether they are outside the vault, and the
  moment the status was said; one test reads the new bytes with the form as first published.
- Four tests of the gate assert their sentence (3, 4's name, 7 on an imported event, 8 key by key).

NOT DONE in this run (the next run's):
- THE WALL (the reading's first line), need CAL-N3: the kept calendar text still stands in the pack's plain table
  `calendar.source_text` (under the event's key, so the event's erase takes it; no reader rule, no redaction). It
  is to stand in Memory as a Record with a document that goes with its event. A trial at the base host (not
  committed) showed where that stops today: a Record that names its event as its source is taken, also when the
  event is put in the same batch; after the event's erase a later act is refused `gate.source_unproved`; a Record
  put again at its origin is refused `gate.stale`; and no call lets a body take away the Record of a declined
  revision. No way round was built. Also open: a calendar text is bytes and a record's text is a string.
- An approval of source B still closes the believed time and attendee facts that source A's admitted revision
  stated (one believed set of facts for each event): the reading's line on body/import.rs:149-156, second half.
- A counted rule far from its start still ends a read in `calendar.series_too_dense` (the budget ends before the
  page's first second): the walk's own cursor is not carried between pages yet.
- A firing of the pull for a detached account does nothing and disarms itself: built, and proved by no door (it
  needs a second machine).
- The MED and LOW lines of the reading, the invitation and the push.

Three numbers, from `tools/crate_seconds.sh pack-calendar`, three runs at the last commit of code on the builders'
machine (shared, load 27 to 50): `cargo check -p pack-calendar` after a warm one-line edit 0.57, 0.59 and 1.29 s;
`cargo test -p pack-calendar` 4.0, 4.1 and 4.5 s (51 tests: 35 in the crate, 16 through the base host); 8,787 lines
of Rust in the crate, tests and the pure modules of the earlier port included (`PORTED.md` lists those modules; this
build added 2,302 lines of code and 893 of tests). The first three runs of this build, 226 lines fewer and at load 35
to 45, gave 0.37 to 0.55 s and 2.5 to 3.0 s: the spread is the machine's load.

## What the pack is in this build

An event is an Entity of Memory's (label: the summary; document: the description; fields `uid`, `revision`,
`start_utc`, `end_utc`). Every fact of it is a Claim whose kind is its predicate (`claim_text.rs` is the text of each
value). One UID at one place is one event: the id is a fingerprint of place and UID (`// CHOICE[CAL-1]`). A write of
an event is one batch: the entity, the claims that are new, and the close of each claim that no longer stands.
Occurrences and busy time are worked out at each read from the believed claims and never stored.

An import states what it brings as an import. From an account the Owner admitted himself (the import Setting at the
account's row; mend run 5) Memory settles those claims at their birth and the import writes the event's words in the
same act. From any other source Memory holds every claim for approval: the event's outside words (its summary, its
description) wait in the row of its kept calendar text and are written to the event only by `calendar.review.settle`,
in the commit that accepts the claims. The review is Memory's hold at birth and one settle for a system: the pack
keeps no review rows of its own.

Who may replace what a person stated, kept in the body: a put by an agent over an event a person wrote is refused
whole (`calendar.persons_word`; `owed::an_agents_put_over_an_event_a_person_wrote_is_refused_and_the_event_stands`),
because the event's row carries its words and its span, which no claim's approval holds back; a status or a
passport written by an agent or by the pack's own job closes no claim a person stated; and
`calendar.review.settle` answers only for claims an import stated, never for a claim that waits for another
reason. The last two are read off the claims' stored writer and source and have no test of their own yet.

## The gate (the brief `calendar.md`, section 6), sentence by sentence

| # | Result | Test (in `tests/calendar/`) or the reason |
|---|---|---|
| 1 | PASSED | `gate::event_put_twice_with_one_uid_in_one_place_gives_one_event_a_put_with_no_origin_is_refused_and_read_returns_the_wall_time_the_zone_and_the_rule_word_for_word` |
| 2 | PASSED | `gate::a_weekly_series_with_one_exception_and_one_cancelled_occurrence_occurrences_and_busy_over_a_window_give_the_right_spans_and_no_occurrence_row_and_no_busy_row_exists_on_disk` |
| 3 | PASSED | `gate::calendar_import_of_a_file_from_a_new_source_lands_its_events_proposed_review_settle_accepts_them_in_one_answer_and_the_events_move_in_that_commit_and_a_second_import_of_the_same_text_writes_nothing`. The replay is held by its receipt (it names no row of the pack's or of Memory's) and by every stored row's body AND version. A file is no connected account: nobody admitted its source, so what it brings waits. The settle names the list's version (`calendar.review.list`). |
| 4 | PASSED | `gate::through_a_test_filler_of_calendar_wire_a_pull_lands_an_event_with_its_passport_the_event_absent_from_the_next_whole_view_is_cancelled_with_the_basis_absent_seen_again_it_is_live_and_a_refused_login_pauses_the_account_and_cancels_nothing`: the Owner gives the account its standing admission himself, once (the import Setting at its row, off by default), and no pull is followed by a settle of a person. Mend run 7: it now TAKES THE TICK after each pull (the pack's own work settles on Memory's verdict: `fifth_reading::from_an_account_the_owner_admitted_himself_a_pulled_revision_is_settled_at_the_next_tick_with_no_ask_and_no_settle_by_a_person`); under a member's set nothing is settled (`fifth_reading::under_an_import_setting_that_a_member_set_a_pulled_revision_waits_the_event_keeps_its_believed_facts_the_review_names_it_and_a_decline_leaves_nothing_of_it`). An account he did not admit: `gate::with_no_admission_of_its_account_what_a_pull_brings_waits_and_each_step_stands_after_the_owners_settle_of_the_list`. Limits: the admission stays on the machine it was set on; the verdict is read one tick later (CAL-N6). The filler is a test pack, not a wire (below). |
| 5 | PASSED (mend run 6: with the tests the lead named) | `push::calendar_push_then_a_close_before_the_outcome_a_reopen_and_a_tick_the_push_is_pending_the_look_up_settles_it_the_filler_saw_exactly_one_put_and_the_late_echo_of_our_own_text_writes_nothing`: the push's intent is committed and pending BEFORE any request to put (none counted at the stand-in right after the push's own commit); the try of the pack's work sends ONE; the close falls after the service took the put and before its outcome is read; after the reopen and more ticks still ONE request is counted, the refused ones too; the look-up settles the push by its intent. "The passport is pending" is read as the lead read it: the push's row is pending and no passport stands before the look-up. A reply that cannot be read: `push::a_put_whose_answer_cannot_be_read_leaves_the_push_pending_no_second_put_is_sent_and_the_look_up_settles_it`. The admitted account: `push::with_the_owners_admission_of_the_account_the_passport_the_look_up_states_is_settled_at_its_birth`. The echo before the look-up and after a conflict: `push::a_pull_between_a_push_and_its_look_up_reads_the_packs_own_text_and_writes_nothing`, `push::after_a_sequence_conflict_the_late_copy_of_the_packs_own_cancelled_write_is_known_as_its_own_and_cancels_nothing`. NOT REACHED: a cut between the filler's commit and the try's own (the base host has no such door); a connector whose `put` asks (CAL-N10). Single events only: a series is refused. |
| 6 | NOT PASSED in two clauses | PASSED: "to a contact with no agreement ends in `calendar.no_agreement`" (`invite::calendar_invite_send_to_a_contact_with_no_agreement_ends_in_calendar_no_agreement_and_writes_no_draft`); "under one UID, and a later change raises the revision" (`invite::the_same_invitation_again_moves_nothing_and_after_a_change_of_the_event_the_next_is_a_new_draft_under_the_same_uid_at_the_next_sequence`); the draft with its part written from the event, mail's send asked and held, and the erase of the event before the yes (`invite::an_invitation_is_a_draft_of_mails_with_its_part_written_from_the_event_mails_send_is_asked_and_held_and_the_erase_of_the_event_before_the_yes_lets_nothing_leave`). NOT PASSED: "with a Grant that names them" (CAL-N7: the contract shows a body the frame's addresses and roles, and nothing of a Grant that names one; the Setting off stands in its place in the tests); "exactly one message leaves through mail's send verb" (CAL4-C-STAND-IN: it is counted at mail's service, which this pack's tests cannot open). |
| 7 | NOT PASSED: G36 | The rung "Busy times" given to a contact needs G36. PROVED: a second reader does not see the event (`owed::a_second_reader_without_the_power_or_in_another_place_does_not_see_the_event`), and on an IMPORTED event with its passport Memory's own reads give a member of another place no row and refuse a person with no Grant (`owed::memorys_own_reads_give_a_member_of_another_place_no_row_of_an_imported_event_and_none_of_its_passport`). |
| 8 | PASSED | `gate::erase_an_event_its_claims_its_passports_and_its_kept_calendar_text_are_gone_in_the_erases_commit_and_an_event_found_in_talk_goes_when_its_sources_are_erased`: every key that stood under the event before the erase is named by the ONE receipt of the erase, none of them is stored right after that commit, and the event's own lines, asserted exact in the large bytes of its kept text before, are in no stored row and no large bytes after. With the body off: `owed::an_erase_reaches_an_imported_events_kept_text_and_its_large_bytes_with_the_body_switched_off`. Proved with the kept text as a row of the pack's own table that has its event's readers; with a Record of Memory's: NOT PASSED, CAL-N4. |
| 9 | NOT PASSED in one clause | PROVED: `gate::the_losses_a_cancel_is_a_claim_and_the_row_stays_and_no_row_of_the_pack_holds_a_login` (data with no copy; no login in a row of the pack); at the attach `mends::an_account_is_named_by_an_opaque_id_and_a_link_a_login_a_handles_spelling_and_a_files_source_are_refused` (a link, a token and a password of a refused attach are in no stored row); an invitation's one way out is mail's own send, asked and held (the invitation's doors). NOT PASSED: "money leaving: only mail's own priced send" is counted at mail's service (CAL4-C-STAND-IN). The owner locked out: not reached. |

The four every pack owes, in `tests/calendar/owed.rs`: `installed_and_used_with_no_step_by_hand`;
`close_reopen_and_tick_give_the_same_result_once`;
`a_second_reader_without_the_power_or_in_another_place_does_not_see_the_event`;
`an_erase_reaches_everything_with_the_body_switched_off`. Beside them: the armed pull fires as the pack's own act;
the cases of an account; the rules of a put by origin; an agent's put over a person's event; the old import's
rules of absence and of a bad value; the ceiling of a window read (in `gate.rs`).

## Old lines each piece stands for

Old paths are relative to the old repository at fc850abbb26; `C/` is `crates/oneiron/src/calendar/`.

| New file (lines) | Old files it stands for (lines) | Read in this run |
|---|---|---|
| `body/event.rs` (575) | `C/origin.rs` (635), `C/door.rs` (91), the two read lanes of `C/query/facts.rs` (about 360), `C/query/passport.rs` (116) | `origin.rs`: its `validate` and its list of refusals; the others not opened |
| `claim_text.rs` (208) | the encode and decode of `C/claims/codec.rs` (about 450 of 645), `C/claims/predicates.rs` (161) | not opened: the fields are those of the ported value forms |
| `body/window.rs` (216) | `C/query/service.rs` (398), `window.rs` (357), `pages.rs` (267), `mod.rs` (61), `requests.rs` (10) | not opened |
| `body/import.rs` (382) | `C/ingest/admission.rs` (774), `admission/absence_sweep.rs` (122), `recurrence.rs` (151), `source_events.rs` (144), `import_claim.rs` (191), the reconcile half of `property_claims.rs` (about 120), the old file of the first import's review under `C/ingest/` (679), `C/ingest/door.rs` (307), the index and revise half of `C/passport/feed_diff.rs` (about 280) | `absence_sweep.rs`, `recurrence.rs` and `preflight.rs` whole; of `admission.rs` the comments that state its rules, to line 562, and of `host_cancel.rs` the imported cancel's; the rest not opened |
| `body/wire.rs` (211) | `C/ingest/poll.rs` (726), `calendar_source.rs` (315), `feed_door.rs` (525), `fetch.rs` (244), `C/setting_keys.rs` (243), and the dropped server loops (878) | not opened (REWRITE: the brief's cases) |
| `lib.rs`, `declaration.rs`, `forms.rs`, `body/mod.rs` (1,004) | `C/mod.rs` (443), the old verb forms (1,155) and record forms (343) of the calendar | not opened (REWRITE) |

The 2,302 new lines stand for about 9,800 old ones. A SECOND READING MUST COMPARE the files marked "not opened":
this build wrote them from the brief's "kept" lines and from the ported pure modules, under the clock.

Rules of an old file kept as tests: `C/origin.rs` `validate` (an empty name, a found event with no evidence or with
a recurrence, a hand-made event with evidence, an imported event with no source, a reversed time):
`owed::a_put_keeps_the_rules_of_its_origin_and_refuses_an_empty_name_and_a_reversed_time`. Absence by the pair of
recurrence id and UID (`absence_sweep.rs`): each event is keyed by its own UID, a detached occurrence by its series'
UID and the start it replaces, and the sweep compares those keys.

Rules of the old import (`C/ingest/admission.rs`, its comments at lines 97, 178, 415, 456 and 547; `preflight.rs`;
`host_cancel.rs` line 21) kept as one test, `owed::an_absence_is_the_weakest_evidence_and_one_bad_value_refuses_the_whole_text`:
a whole view flips only the omitting system's passport, and the event is cancelled only when every inbound passport
that stands reports absence; an absence replaces no cancel of another basis; a live revision ends an absence's
cancel and no other, and nothing writes "confirmed" over an organiser's or an owner's cancel; a value out of
bounds in any event refuses the whole text before anything is written. A pull whose text does not read or holds
such a value changes nothing, keeps the word on the account's row and arms the next pull.

Rules NOT carried, each with its reason:
- `admission.rs` line 469, "claims owned by other sources are untouched": CARRIED since mend run 4 for the claims (an
  approval closes only its own source's admitted facts). The event's row has one name and one span: where two
  systems carry one event, the revision settled last says those.
- `admission.rs` lines 215 to 260, a provider's tombstones: CARRIED since mend run 5 (a listing from the stored
  cursor; a tombstone ends its event on the basis of the source's cancel). The dating of a cancel by the source's
  first report (`cancelled_since`) is not kept.
- `absence_sweep.rs`, `only_uids` (a sweep that names some UIDs) and the pack-source branch: no caller of this
  build names UIDs; the old "pack calendar source" is a connector pack now.
- `recurrence.rs`, "a recurrence exception has no master": CARRIED since mend run 4. Such an occurrence makes no
  event and is counted under `refused`; the old code ended the admission there, this import goes on with the rest
  of the text (one bad occurrence does not starve a feed).
- `C/ingest/admission.rs` lines 342 to 412 and `host_cancel.rs`: the two calls up into booking are not carried
  (`// CHOICE[CAL-3]`: the pack calls no pack above it; booking hears the change).
- The numbered fixes of `admission.rs` (11997, 12559, 22385): 11997 is the dropped cap; the other two guard the pack
  calendar source and the booking writer, which are not in this pack. Not read line by line: for the second reader.
- The receipt and the visits of a read (`C/query/facts.rs` 770 to 963): the Gate's receipt stands for them.

## What stays after an erase, and why

- Of an erased event: nothing. Its row, its claims (its passports among them), the edits of its document, its kept
  calendar text with its large bytes, its lineage and its index entries go in the erase's commit (sentence 8 reads
  the commit's receipt, then every stored row and the large bytes).
- `calendar.account`: one row for each account, attached, paused or detached, with its connector's name, its
  system's name, the calendar's opaque id at the service and, when an address was given, a MARK of the address its
  person is invited by (a fingerprint, never the address). No erase reaches it; it holds no word of an event, no
  address and no link or login (an attach refuses them). A detach keeps the row as "detached" (a delete would come
  back from another machine as attached): the names in it stay until the core lets a delete travel.
- The key of a kept text ends in a fingerprint of the system's name, not the name: a key outlives its row in the
  mark of an erase. The admitted revision's row names the ids of the claims that stand of its source (ids alone).
- A cadence set at an account's row is a value of the core's on the machine where it was set; it holds two numbers.
- The Gate keeps the answer of a write: every write of the pack answers ids, counts and states.
- Known limits of the core met here, not filed again: an import that is HELD for an ask keeps its input (the
  calendar text) in the Gate's row past an erase of the event (TAG-N8).

## What is NOT done, each with its reason

- `calendar.invite.send` and `calendar.push` are built since mend run 5; what is left of each is in that run's list
  and in mend run 6's limits above. Mend run 6 left NOT DONE, each by its id: the kept text as a Record (CAL-N4);
  sentence 7 (G36); "with a Grant that names them" (CAL-N7); "leaves once, counted at the service"
  (CAL4-C-STAND-IN); a series in the push and in the invitation; the remove of a pushed event; the home machine and
  the cursor on the machine that pulls (CAL-N5); the admission's verdict inside the pull's own act (CAL-N6); the
  second reading's lines on the wire's stand-in (it is not CalDAV on the wire), on a sealed event, on competing
  admitted heads, on the withheld facts of a window read, on the search verb, on the audience of the two sends, on
  the three copies of the civil carrier and on the rung projector that only its tests call.
- The port's members `discover` and `remove` are declared with their forms (a connector's builder reads them) and no
  verb of this build calls them; `put` and `look_up` are the push's.
- `calendar.search`, `calendar.import.revert`: not built. (`calendar.titles`, `calendar.passport.read` and
  `calendar.account.pause` are built since mend run 4.)
- The Setting `calendar.first_import.review` (risky) is not declared: what it was to switch is the core's import
  Setting now (`calendar.import.settles`, one value at each account's row). `calendar.inbound_screen.enabled` and the
  screen are not built. `calendar.search.page_size` belongs to a verb that is not built.
- The rungs "Event titles" and "Busy times" for an audience (G36). `disclosure_rung.rs` is ported and not called.
- Hearing mail's messages that carry a calendar part: the hearer's read is ruled not passed for all packs (C-9).
- The check of an account's system against the names the keystore holds (the old pull request 10347): the contract
  shows a body nothing of what the keystore knows; `C/passport/masked_key.rs` is not ported. What is kept of it: an
  attach refuses a name SPELLED as a custody handle, so no account imports under a masked name.
- A window read walks a window in slices of 35 days, 14 slices a page (`next` names the next page). It first walks
  each series' slice as a page under 100,000 steps (the old scan check), over the very range the expansion walks;
  a series that ends the budget ends the page there, with a cursor. Only where the budget ends before the page's
  first second is the read refused (`calendar.series_too_dense`): see "NOT DONE in this run" above.
- Civil time in `calendar.occurrences` (the old read service's rule at its lines 280 and 309, FIX 17869): since mend
  run 4 the answer names the days or the wall times of each floating or all-day occurrence in `civil`, at its end.
  The instants of such an item stay what they were: for a lone floating event, and a lone all-day event with no
  zone of its own, its wall time and its days in the zone the caller names; for an all-day or floating SERIES, and
  an all-day event that names its own zone, the span the ported projector places (right for busy, NOT the
  occurrence's own hours). A caller reads `civil` for those; `calendar.titles` carries the same list.
- A window whose first second lies after its last is refused (`calendar.bad_value`); the old read ordered such a
  range and answered it.
- Since mend run 5 a pull fetches only the resources whose revision (ETag) the vault does not hold; a resource on
  whose event a revision or an absence of the system waits is fetched whatever its revision.
- An event sealed by its owner: every row is written at the private level; a sealed level is not offered (CLIP-N4).
- `calendar.successor`: the claim is named and read; no verb writes one (`series/reseed.rs` is ported, not called).
- The count of attendees of one put and the bytes of a summary or a description have no ceiling of the pack's own.
- The first import after a move from the old engine updates every event once: an event's content hash is the
  core's file hash, not the old one (one hashing mechanism).
- Two machines: one door of this build runs on a second machine (a pause made where no pull is armed). The pull's
  job fires where its attach ran and the cursor travels in the shared row (CAL-N5); the import Setting stays on the
  machine it was set on.

## The tests' filler of `calendar.wire`

`tests/calendar/wire_filler.rs` is a test pack that fills `list` and `fetch` inside the vault. It answers the
port's forms as a CalDAV collection is listed and read (hrefs with their ETags; a whole view when no cursor is
given; one VCALENDAR for each UID; a refused login names no resource), from a row a test sets. Since mend run 4 a
collection lists its own members alone and a collection the service does not hold is answered as not there (a 404);
a resource with no text is listed and not handed over (a fetch that came short), and one under `/unlisted/` is
handed over though no listing names it: the two ways a connector's answer can differ from its listing, which a
pull checks. It speaks no HTTP and
holds no login. Since mend run 5 a collection under `/sync/` keeps sync tokens, as the old CalDAV wire read them
(old `calendar_host/caldav.rs`, the `sync-collection` report): its listing names a token; asked with a token it
lists what changed since and what is gone; a token older than its last two states ends `Changed`. Every other
collection is listed whole and names no token. It also fills `put` and `look_up`, as the old CalDAV wire read them (old
`crates/oneiron-server/src/calendar_host/caldav.rs`, `put_vevent` and `receipt`): a put that names no resource goes
with "only if none is there" to a name made from the UID and ends `Changed` (a 412) when the collection holds the
UID already; a put that names a resource carries the revision it was read at and ends `Changed` when the resource
has another; a put that lands answers its resource and NO revision (a service that keeps a text its own way sends
no ETag with the answer), so what it holds is looked up; a look-up answers the resource that holds the UID, with
its ETag and its text, or none. It counts its puts in a row of its own. A connector pack declares its requests and
proves them against a service on loopback.

## Requests to the core

`CORE-CHANGE-REQUESTS.md`: CAL-N1 (an import of an admitted source lands approved; today every import and every
claim of the pack's own job is held) and CAL-N2 (the Gate's check refuses one joined move over an entity that
stands; the body uses two kinds of move there; tried again in mend run 4, still refused), CAL-N3 (mend run 3; the
lead's answer: a Record goes with its event by its lineage alone) and CAL-N4 (mend run 4: a Record written from a
row that the same batch puts is given to no reader; it blocks the Wall). Mend run 5: CAL-N1 is ANSWERED (the core's
import Setting; built on); new are CAL-N5 (a job that fires on the home machine wherever it was armed, and a row
that stays on the machine that wrote it), CAL-N6 (a body cannot tell an admission that counts from a value set
under a Grant) and CAL-N7 (a body is shown no agreement of a recipient). Mend run 6: new are CAL-N8 (a continuation of a read that the core keys: the series' walk, by the lead's ruling), CAL-N9 (the large bytes of a row that is put again without them) and CAL-N10 (the yes to a held act covering the one fill of the work that act enqueued). CAL-N6 stays open: the review names what Memory holds back with no help of the core; the verdict inside the pull's own act waits for it. Known by their ids and not filed: G36,
C-9, TAG-N8, CLIP-N4, BOOK-N1, SHARE-PIECE-PURGE (a record another act wrote: the Wall's build keeps a row that says
its purge is owed).

## Outside crates

`icalendar` 0.17.15, `rrule` 0.14.0, `tz-rs` 0.7.3, `jiff-tzdb` 0.1.8, `chrono` 0.4 (no default features): the old
code's, at the versions the lock file held before this build (a fresh resolve had moved `icalendar` and `uuid`
forward; both were pinned back). The lint reads `chrono` as a clock crate (soft): the pack reads no clock. The
zone data stays in this pack alone until the contract shows civil time (BOOK-N1), so `calendar.busy` and
`calendar.occurrences` answer in a zone the caller names, with the wall time and the offset of each instant.

## The names others lean on

- Mend run 7: `calendar.pull` and the look-up of a push settle ONE TICK later (the pack's own work
  `calendar.pull.settle`, only the core calls it; the pack's Grant asks for it); `ImportOutput::proposed` counts
  every revision that landed waiting, an admitted account's too; `InviteRow` gains `handed` at its END; a cancel
  is refused `calendar.not_invited` unless mail's send of the invitation to that recipient left; an invitation
  whose older draft mail does not show is refused `calendar.mail_refused`; an account's id with a port or a user
  part before a path is refused `calendar.bad_value`. No published form changed but at its end; `EventSeen` and
  the attendee claims are as they were.

- Verbs: `calendar.read`, `calendar.occurrences`, `calendar.busy`, `calendar.event.put`, `calendar.event.cancel`,
  `calendar.import`, `calendar.review.list`, `calendar.review.settle`, `calendar.account.attach`,
  `calendar.account.detach`, `calendar.account.pause`, `calendar.titles`, `calendar.passport.read`, `calendar.pull`,
  and since mend run 5 `calendar.push` (`forms::PushArgs { event, account, version, destination_revision }` since
  mend run 6; `PushOutput { event, account, sequence, state }`, `PushState`: asked, settled, not there, differs,
  withdrawn), `calendar.push.settle` (`forms::PushRef { event, account }` since mend run 6) and `calendar.invite.send`
  (`forms::InviteArgs { event, version, mail_account, cancel }`, the recipients in the frame; `InviteOutput { event,
  sequence, outgoing }`). Forms: `forms.rs`, field by field; those another pack sends or reads, and the names of the
  kinds, are written once, in the crate `forms-calendar`, where a field or a case is added at the end and the bytes from
  before stay in `kept_bytes.tsv`. Every verb acts at the call's place; a pull, a push
  and their look-up run at the account's own place.
- The Setting `calendar.import.settles` at an account's row (kind `calendar.account`, the row's key is the account's
  id): the Owner's own `setting.set_at_row` gives the account its standing admission. `calendar.invite.requires_agreement`
  (a Bool at the vault, on by default).
- The Setting `calendar.source.level` at the same row: how far that ONE account is trusted as a source, a name,
  `standard` until it is set. It is normal and no permission: it settles nothing, and nothing of this pack reads it. Who
  weighs a claim comes to it by the claim's lineage: what a pull, an absence or the look-up of a push states is written
  from the account's row, its one direct source, also where `calendar.import.settles` is off (the revision then waits
  for the review as before). A file handed in and a revision of an event a person wrote name no account, and neither
  does a claim stated before this rule while that Setting was off. A detach leaves such claims; the erase of the
  account's row takes them.
- Mail's names this pack calls, copied in `forms::mail` and compared byte for byte with mail's crate in the tests:
  `mail.account.list`, `mail.draft.put`, `mail.draft.put_parts`, `mail.draft.read`, `mail.message.send`, and since
  mend run 6 `mail.draft.discard`: the pack's own Grant names SIX verbs of mail's (the lead's ruling of mend run 6:
  a verb the landed mail pack declares binds as a published name).
- A CALLER of `calendar.push` or `calendar.invite.send` names the event's row in its frame's `binds`
  (`RowKey::by_id("memory.entity", event)`): held, the ask freezes the event, and a yes after it changed runs nothing.
- The event: kind `calendar.event` in Memory's entity table. Its id: the entity id of the origin
  `Id::of("calendar.uid", [the place in postcard, the UID])`. A detached occurrence's own UID is
  `<series UID>`, the character U+001F, `<original start in UNIX seconds>` (since mend run 4; before it a `/`). An
  event found in talk that names no UID: `talk-<hex>@calendar.invalid`, the hex a fingerprint (purpose
  `calendar.evidence`) of its records' stored ids, sorted, each once.
- A page's cursor (`next` of `calendar.occurrences`, `calendar.titles`, `calendar.busy`): opaque; 16 bytes since mend
  run 4 (the next page's first second, then a mark of the window): only the window it was given for takes it.
- The receipt words `calendar.paused_login_refused` (a pull that a refused login paused), `calendar.pushed` and
  `calendar.conflict` (how a push's look-up ended); the effects `calendar.wire_read` (a pull's, a look-up's) and
  `calendar.sent_outside` (guarded: a push's, an invitation's).
- The claims: `calendar.origin`, `calendar.time_kind`, `calendar.wall_time`, `calendar.tz`, `calendar.rrule`,
  `calendar.series_master`, `calendar.series_exception`, `calendar.successor`, `calendar.attendee`,
  `calendar.meeting_link`, `calendar.status`, `calendar.passport`; the text of each value is in `claim_text.rs`.
  Build only on a claim that is believed: a claim that waits for the review is proposed.
- The port `calendar.wire`: `discover`, `list`, `fetch`, `put`, `remove`, `look_up`, each `Reach::Inside`; the
  account's row names the pack that fills it. An account's id:
  `Id::of("calendar.account", [the place in postcard, the connector's name, the system])`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A cancel invitation goes only to recipients an invitation of this event was actually sent for. Guard: `tests/calendar/main.rs::invite::a_cancel_goes_only_to_a_recipient_an_invitation_was_actually_sent_for`. Break: in `src/body/invite.rs`, `send`, `if named.cancel && !recipients.iter().all(|recipient| invited.contains(&address_mark(&normal(recipient)))) {` becomes `if false && named.cancel && !recipients.iter().all(|recipient| invited.contains(&address_mark(&normal(recipient)))) {`.
