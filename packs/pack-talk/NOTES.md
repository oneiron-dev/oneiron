# pack-talk: notes of the first build, its mend runs and the keeper's run

## Thread placement and catch-up
- `talk.read.room` with `roots_only: true` pages only trunk turns (at most 256). `thread_summaries`
  lists the returned roots with visible replies, in page order, even for headers. Each gives
  `root_turn`, `reply_count`, `latest_reply_at` and the first eight distinct replying speakers
  (`participants`). No reply messages are opened, even for links from a trunk turn.
- With `placing.thread` and no `placing.head`, a new reply follows the newest visible reply
  by (time, id), or the trunk root if there is none. `read_for_post` fetches the tip even if the
  newest room turn is elsewhere. Quotes and stream hand-overs use that branch too. `continues`
  and `regenerates` keep their own rules. A reply never moves the room head.
- A wrong thread or parent names the field to change. A missing trunk head still names the
  current head only when shown.
- `talk.read.thread` takes `ReadThreadArgs` as before. `ReadThreadInput` adds `include_answers`:
  also show turns answering a visible message of the root or a visible reply, not answers to
  those extra turns. As before, `OldestFirst` (the default) gives replies without the root.
  `NewestFirst` walks backwards by (time, id), ending at the root if shown. Counts and freshness
  cover the whole list in either direction. Pass `next_after` as `after` for the next page.
  The index joins `/t/` to `/n/` by message, confirming the turns in the
  reader's view. Without the ask marker at this exact place, read the visible room instead
  (TALK-N10). No kept row or declaration changes.
- `ReadThreadInput::newest_first(room, thread, 40)` opens the newest 40 replies in one
  `talk.read.thread` call. In `NewestFirst` the visible root is the final row: 300 visible
  replies plus the visible root give `count == 301`. Use `request.next_page(&page)` to read
  older turns. A newer reply changes the count but not the cursor boundary. When `next_after`
  is `None`, `next_page` returns `None` instead of starting over.

## A header carries its turn's thread and whom it addresses (Sat 26 Dec 2026, row a-turns-header-carries-its-thread-and-whom-it-addresses)
- `TurnHeader`, what a read of a room with `limit` hands, carries `thread`, `answers` and `addressed_to` as the turn's
  row does: an app that reads an open room as headers folds a thread into one row, and counts as new for a person only
  what addresses them, with no turn read whole. `TurnHeader::of`, the one place that builds a header, takes the three
  from the turn already cut for the reader (`seen_by`), so a link the whole read clears is in no header.
- IN JSON the three are named together where the turn says any of them (`null` or `[]` for one it does not say) and left
  out together where it says none, as `reactions` is where no mark stands. So the header of a plain turn reads as it did,
  and ten of them still come in one reply of a seat's MCP server (`tools/m2/room_newest_door.sh`).
- IN THE BYTES a header stands in the middle of a page and has no end to add at: the three stand with `answered`, as a
  third case of that option (`forms_talk::AnsweredBytes`). A header from before reads with the three empty; a program
  from before refuses a page with a header that says any of them, and never misreads it. One macro,
  `forms_talk::turn_header_form!`, writes and reads the `TurnHeader` of both crates, and names every field of it.
- Nothing is taught to the two packs that read a page or a turn in bytes (`pack-agent-dispatch`, `pack-agent-loop`): both
  name `forms-talk` now. What READ WITH THE TURN below says of them held while each spelled these forms again.
- NOT GROWN: `talk.read.last_activity` (a room and a moment), `talk.read.asks` (has `thread`), `talk.relay.read`, and the
  start hook's own cut of a header (`headed`, `hosts/node/src/hook.rs`), which hands on `answers` alone.

## A room's threads, and the project a thread became (Fri 25 Dec 2026, row a-room-lists-its-threads-with-their-state-and-counts)
- `talk.read.threads` answers every thread of a room its reader is shown, by links and moments and with no word of a
  turn: the root, the newest reply, the count of the replies (of one page's threads) and the project. The indexes of a
  room (`room_index`) name the turns; a turn counts only where a point read gives it to this act, so a private thread is
  in the answer of those who may read it and in nobody else's. It says no state: the rule for that is the pack `room`'s.
- `talk.room.link_origin` IS BUILT. Its row is the kind `talk.room.origin`: one row of the home room, under its
  conversation's key and gone with it, at the project's place and read by whoever is in that place. It holds the turn the
  room was born from and the project of its place. That the turn stands is not checked at the link: the room it stands in
  is no part of the input. A read takes the link by the turn's key in the room it reads, so a link to no turn is in no
  answer.

## A post in a private thread lands (Wed 23 Dec 2026, row a-post-in-a-private-thread-lands, TALK-N10)
- **TALK-N10 LANDED.** A member of a private thread now posts turns in it through the real Gate (the first post off its
  trunk anchor turn and every later post in the thread). The pack checks a thread post's anchor first with one point
  read (`View::get` of `turn_row_key(room, anchor)`): when the anchor sits outside the act's place (a private thread),
  `read_private_thread` reads only the thread's own place-bounded turns/messages plus that one anchor row (never
  `talk.head`, never `memory.conversation`, never any room index marker, never another trunk turn or message), opens
  the thread's own session at the thread's place, and writes only the thread's kept rows and `ROOM_BY_PLACE` entries at
  the thread's place. `Families::of` in `room_index.rs` point-reads only the at-most-8 ancestor places covering
  `call.cx.place` (and `complete_by_place` scans only the indexed places' families), so trunk posts and reads at the
  room's place never touch a private thread's index rows.
- **Why the chosen core mechanism adds the smaller power:** between the two designs `TALK-N10` named — (a) binding
  Scope's `PrivateThread` to an anchor turn vs. (b) holding a private thread's place inside its room's place in the
  commit's place floor (`core-gate`'s `check_kept_rows_over`) for the put's own single trunk anchor turn row alone —
  this row chooses **(b)** because it adds strictly less power:
  - It adds **zero read power** and leaves `core-scope`, `core-memory/src/kept_readers.rs`, and `NarrowedView`
    unchanged. `NarrowedView::get` already enforces every reader on the act's way and every member of the thread's
    audience against the room's roster, time windows (`History::FromNow`), bands, and `kept_readers::roster_admits`;
    `NarrowedView::scan` remains bounded to the thread's own place.
  - Binding Scope's `PrivateThread` to an anchor turn would couple Scope's signed-act roster model to Memory's turn
    layer, change `scope.start_thread`'s signed act and wire form, and — if Scope served the anchor via thread sight —
    widen read power across disjoint places beyond a member's own room sight.
  - By contrast, the commit place-floor rule (`private_thread_anchor_read` in `core/core-gate/src/commit/check.rs`)
    admits a kept put (`session`, `turn`, or `message`; never `conversation`) at a private thread's place after reading
    **only** the single verified trunk turn (`shown_id(&turn_key(conv, anchor))`, `anchor.thread == None`, standing at
    the thread's own room's place) from direct `shown` (never from inner calls). Any other row at the room's place
    (anchor's message, sibling trunk turn, conversation row, plain row), any foreign room's anchor, any non-trunk
    anchor, any band below the anchor's, any reverse thread-to-room leak, and any unrostered arrival stay refused.
  - In `core-gate`, `room_or_thread_has_member` extends `room_has_member` so that at a private thread's exact place it
    admits only a live person who is currently in both the room and every private thread standing at that place (all of
    which must belong to that room), allowing `house_access::guard` to require membership upfront on all posts and
    refuse non-members and foreign rooms immediately with `talk.not_in_room`.
- **Replaced keeper assertion:** in `tests/talk/keeper.rs`,
  `a_private_threads_place_is_read_by_the_index_by_place_before_and_after_the_index_and_the_third_member_reads_no_thread_turn`
  previously asserted `words::LINK_REFUSED` on a private-thread post (line 399). That replaced assertion stated a known
  gap (the unbuilt `TALK-N10` limit) and protected nothing; it is replaced with two real private-thread posts landing
  and proving what the test's name states (thread members read the thread turns before and after indexing by place, and
  never trunk turns; the third member reads the trunk and no thread turn). No other landed check changes.
- **Note correction:** earlier notes below and `CORE-CHANGE-REQUESTS.md` named a nonexistent pinned test
  `todays_limit_a_post_in_a_private_thread_off_a_turn_at_the_rooms_place_is_refused_before_the_commit`; that test never
  existed (the old gap check was the `keeper.rs` assertion above). The landed behaviour is proved by
  `private_thread_posts_land_and_stay_isolated_from_non_members_and_vault_wide_reads`,
  `private_thread_post_refuses_non_member_and_foreign_anchor`,
  `private_thread_turn_arriving_before_roster_stays_owner_only_then_opens_to_members`, and
  `core-gate`'s `talk_n10_place_floor_holds_a_private_threads_place_inside_its_rooms_for_its_anchor_turn_alone`.

## A file part of a turn (Thu 24 Dec 2026, row a-turn-carries-a-file-part-named-by-its-pin-read-in-ranges)
- THE POST: `talk.turn.post` takes files among its texts. In JSON a part is `{"text": .., "quote": ..}` or `{"file":
  FilePart}`, in the order the turn shows them; in the bytes the input is `PostArgs` and, only when it holds a file, a
  `Vec<PlacedFile { after, part, elsewhere }>` behind it (`turn_files::PostInput`): a caller that posts texts writes what
  it wrote.
  `FilePart { file, version, hash, bytes, width, height, length_ms }`: its first four are what `artifacts.upload` and
  `artifacts.copy` answer; the other three are stated by the poster or left out, whole numbers, kept as stated. The
  Engine opens no file.
- A POST OF FILES ALONE IS A TURN (Thu 24 Dec 2026, row a-picture-alone-is-a-post-and-a-file-out-of-sight-reads-withheld). It
  writes one message of no text behind its files: an answer names that message, the turn's end is written on it, and a post
  that goes on with the turn counts on from it. `talk.nothing_to_post` is said only of a post with no file and no part with
  text. A part with no text among others becomes no message, save one that quotes: its message of no text keeps the quote
  (`turn_plan::pieces_of`).
- NO BYTES AND NO WORD OF THE FILE STAND IN THE TURN. A part is one row of the kind `talk.turn.file` (`FileRow`) under its
  turn's key: the pin's ids and numbers and what was stated. A version's name and media type never change, so naming the
  version names them; each read takes them from the version's own row (`forms_artifacts::VersionRow`), and an erase of the
  file takes them with the bytes.
- WHO READS IT is decided by the place the file is kept at (Design 15:37, way (ii)), by the core's rule and none of this
  pack's: `talk` HEARS `artifacts.version`, whose readers are the readers of its file, and is given that row under each
  reader's own view or not. A read gives each part as `Shown` with its facts, `Withheld`, or `Erased`; the bytes are read by
  `talk.read.turn_file`, which names the turn and the part, in ranges, and refuses `talk.file_refused` for the other two.
  An archived version's facts are shown, and its bytes are refused with the same word until the version is restored.
- THE POST CHECKS WHAT IT MAY. It looks for each file at the room's own place, and of one kept there it reads that the
  version holds the bytes the pin names, or refuses. Of a file kept elsewhere it knows that such a version stands and no
  more: a post reads only what everybody in the room may read. A pin that names other bytes than its version holds is
  `Withheld` from everybody.
- `"elsewhere": true` BESIDE A FILE (`PlacedFile::elsewhere`) posts it unread. It is needed for a file kept in a room INSIDE
  this one's place (a project's, posted in the house room): the look finds that file too, and the core writes no turn
  outside a room whose rows its act read (`gate.kept_row_outside_its_reading`), so without the word the post is refused
  `talk.file_refused`, and the text says this. For any other file it may be said and changes nothing but the check.
- A COPY is the poster's own act: `artifacts.copy` at the room's place keeps a new file there from a version the poster is
  shown anywhere, and the new file's pin is posted. Two calls, also in one run, are two acts: what the copy read is nothing
  that the post read.
- ERASED is said only where the core has an erase of the version on record (`MemoryCalls::erase_recorded`: the mark an erase
  leaves is kept for good and travels, so every machine that has it says the same). Whatever else keeps the file from a
  reader is `Withheld`: a place he may not read, other bytes than the pin's, a delete, a version that never came to this
  machine. Whoever is shown the turn is told of the erase, also who could not have read the file. A RUN WHOSE VIEW IS
  NARROWED is told of it only where its places hold the one the file stood at: the turn's own, or, of a file kept
  elsewhere, the whole of that place's world, which is all the mark keeps.
- TAKING A PART OUT is `talk.turn.file.take_out`, by the turn's author or an Owner, at the turn's place. The row stays with no
  pin in it, so a second machine learns of it (a delete does not travel, ART-N5). The file is not touched.
- BOUNDS: none. `talk.turn.parts_max` counts texts and files together, `talk.turn.file_bytes_max` is the most bytes of one
  file; both not set, both at the vault or a project.
- IN EVERY READ: `turn_files: Vec<TurnFiles { turn, parts }>` is the last field of a room's page, a thread, the replies, a
  span and a turn. It is left out of the bytes and the JSON when no turn of the answer holds a file, so an answer of texts
  alone is what it was, byte for byte. `order` says where a part stands: before the turn's message of that order. A
  page asks the room once whether it ever held a file, and its turns only then.
- CHOICE[turn-file-names]: the row names the Setting alone. The names of the kind, the two verbs, the refusal's word, the
  three forms and `artifacts.copy` are its builder's.
- WHAT A RANGE COSTS TODAY: every range opens the whole of the file in working memory (`CoreCalls::read_blob`, the core's).

## A note part of a turn (Sat 2 Jan 2027, track 8A)
- THE POST: in JSON a part may be `{"note": {"note": <id>, "pin": <version or none>}}`, alone in its part. A `title` and a
  `kind` beside the id are taken and dropped. In the bytes the notes stand behind the choice, as
  `Vec<PlacedNote { after, slot, note, pin }>`, and only when there are some: a post without one writes what it wrote. `slot`
  is the note's place among the files and notes between the same two texts; the files fill the places no note holds. A post
  of notes presses no choice. `talk.turn.parts_max` counts texts, files and notes together.
- WHAT MAY BE CARRIED: a live note at the room's own place, shared with every reader of that place, at a version of its own
  where one is named. Everything else is refused `talk.note_refused` in one text, whatever the reason: a note of a parent, a
  child or a sibling place, one kept for its writer, an archived or erased one, an id that is no note, a version of another
  note, a poster who may not read notes. A poster who may not post is refused before any note is looked up.
- WHAT THE TURN KEEPS: one row of the kind `talk.turn.note` (`NoteRow`) under the turn's key, with ids and numbers and no word
  of the note. It goes with the turn's erase and the note stays.
- WHO READS IT is the notes pack's to say. Each read asks `notes.attachment.view` under the reader's own chain and this pack's
  Grant, so the title and the kind are those of now. `Shown` has the note's facts. `Withheld` and `Erased` name nothing: not
  the note, its version, its title or its kind. `Erased` is said only where an erase of the note's witness row
  (`notes.witness`) is on record; this pack hears that kind for it.
- IN EVERY READ THAT GIVES TURNS: `turn_notes: [{turn, parts}]` beside `turn_files` in JSON, and the last field of the bytes,
  behind the views (on a room's page behind the thread summaries, which are then written even where there are none). A turn of
  notes alone stands in no `turn_files`. A reader of the older forms reads the start of the bytes as before.
- THE PLACE OF A PART: `order` as for a file, and `slot`, how many of the files and notes given before the same message stand
  ahead of it. A file taken out is not counted.
- THE BAND OF THE TURN (Gate Need G50, `check_kept_rows_over` in core-gate): the Gate refuses a kept turn stamped below the
  strictest band its act read, and a read with no stamp counts as `UNSTAMPED` (2). The answer of `notes.attachment.view` has
  none, nor has the `artifacts.version` row of a file kept in the room: a turn that carries either stands at 2. Of plain
  words only the first post of a room stands at the place's 1 (`PRIVATE`): every later one has read the room's own rows,
  which bear no stamp, and stands at 2 with or without a note. So a note moves the band of a room's first turn alone, as a
  file does, and a reader cleared for less than 2 is not given that turn. Place, author and readers are those of any turn.
- `talk.parts.note` answers `{supported: true}` to whoever may read a room: a client asks it before it offers the part.
- A TITLE MOVES ONLY BY THE CORE'S REDACTION today: the notes pack has no verb that renames a note.

## A mark on a message (Wed 23 Dec 2026, row talk-reactions-put-take-back-and-read-with-each-message)
- `talk.reaction.put` and `talk.reaction.take_back` (input `talk.form.reaction_args`, `ReactionArgs { room, turn, message:
  Option<Id>, mark: String }`; output `talk.form.reacted`, `Reacted { stands, written }`): the caller's own mark on a turn,
  or on one message of it. Both under the power of `talk.turn.post`, at the room's own place, for whoever is on the room's
  roster (`house_access::guard`): no new power, no new Setting key, no platform needed. A repeat writes nothing
  (`talk.reaction_replayed`); a take-back of a mark the caller never put there is refused `talk.no_reaction`.
- ONE KIND, `talk.reaction`: a CLAIM of Memory's about the turn's or the message's own row
  (`MemoryCalls::state_claim_about_record`), in the core's table of claims, beside no table of this pack's. Each put and each
  take-back is a claim of its own, born once under its act's id and never closed, so of two machines that were apart both
  entries stand after the merge and nothing is lost to the later stamp. A mark a platform mirrors is an entry of the same
  kind, with the platform's id in `origin`; sending one out and landing one are Channels' (G24), not built.
- WHICH MARKS STAND is asked, never stored: `core_pack_api::reaction_chain`, the ported rules `pack-channels` calls too,
  over the entries by their own times. An entry is dated after every entry on its message that its writer was shown, so a
  machine whose clock is behind can take back what it was shown, and who put a mark first is named first.
- READ WITH THE TURN (`body/reactions.rs`, `mark`): `reactions: Vec<ReactionSeen { mark, by: Vec<ReactorSeen { reactor, name }>
  }>`, the last field of `TurnSeen`, `MessageSeen`, `TurnHeader` and `MessageHeader`, so every read that gives a turn gives it:
  a room's page (whole, with `exchange: true`, and as headers whatever the `limit`), a thread, a turn, and with them the
  replies and a span. One mark, however many put it. `name` is what People shows, when the reader is shown that person's
  row; the id always stands. In the bytes the field is always there; in JSON only where a mark stands. Two packs read these
  bytes by position (`pack-agent-dispatch` `src/room.rs`, `pack-agent-loop` `src/body/talk.rs`: a pack names no other pack's
  crate) and read past the marks: a field added to these forms is taught to both.
- SHOWN TO ITS CALLER (`ShownTo::Caller`), as `talk.turn.ask_again`: an act shown to the room reads only what every member
  may read, so one member who joined from now on would stop everybody's mark on an older message, and its take-back. The
  claim's sources are the rows it is about, so only their readers read it, and it goes with their erase and their delete.
- NOT A TURN: no kind any pack hears, so it wakes nobody; no `answers`, so it closes no ask of the room's and none of
  Check-in's. `talk.watch.rules` cannot see one: a rule watches one typed saved read (`notes.note.count`, `body/watch.rs`).
  A mark's weight in recall is a row of its own.

## A person's open asks (Mon 7 Dec 2026, row m2-ask: M2 step 3, q19 default a)
- `talk.read.asks` (input `talk.form.nothing`, `()`, at the door `null`; output `talk.form.open_asks`, `OpenAsks { asks:
  Vec<OpenAsk { turn, room, thread, asker, at, messages, text }> }`): every turn the reader's view gives at the frame's place
  that addresses the reader, and that no turn or message the reader is shown answers (`answers` names one of its messages),
  oldest first. An answer is a post in the ask's room (in its thread: `thread` and `head` the ask's turn) with `answers` its
  first message. The messages are read only for the rooms that hold an ask. No page and no cap: a person's open asks are few.
- A request of `talk.turn.ask_again` (row read-hook-asks, F27 of the batch read of M1) holds no message, so no answer can
  name one: it is listed as the open ask of the reply's author until the reply is made again (a turn that `regenerates`
  it, written no earlier than the request) or gone on with (a message of the reply after the one the request `answers`).
- The core's `checkin` asks are the Gate's (a held act, answered by a proof on an effect); this is the room's own ask, a turn.

## The keeper round's mend run 3 (Sun 6 Dec 2026; the reading of mend run 2; it wins where runs 1 and 2 differ)
- THE LINE IS THE ACT'S OWN VIEW (`turn_plan::plan_head_move`): a head move writes a `talk.line` row only under a
  parent the act is shown. A move from none onto a shown turn no longer puts one under an ancestor it is not shown,
  so the move lands alike whether that ancestor stands unseen or was erased, and writes nothing under a turn its
  mover cannot read; the row there stays as a wider view left it
  (`a_head_move_from_none_writes_no_line_row_under_a_turn_the_mover_is_not_shown_and_lands_alike_for_a_hidden_and_an_erased_one`).
  The move from none stays the way off a hidden or erased head.
- A CANCEL KEEPS WHAT ITS WRITER CAN STILL POST (`turn_plan::plan_hand_over`): a head the writer is not shown
  (`PlanRefused::HeadHidden`, the same `talk.link_refused` and text as before) is mended by a head move, so a cancel
  is refused there and the text KEPT, as a finish is; after the move the finish posts it
  (`a_streams_cancel_on_a_head_its_writer_is_not_shown_keeps_the_text_and_after_a_head_move_the_finish_posts_it`).
  A cancel drops the text only where no act could post it: its writer left the room, a link names a turn gone from
  the act's view (erased or hidden alike: the plan cannot and must not tell which), the turn it goes on with is
  complete (no act makes it incomplete again), or its quote is refused. Such a drop's answer ends in the receipt
  word `talk.dropped` (new). Keeping the text there would leave it saved with no act to post or drop it.
- The twin: a stream that quotes a message gone from view met `talk.quote_refused` at both ends and was stuck; its
  cancel now drops it with `talk.dropped`
  (`a_streams_cancel_drops_a_text_whose_quoted_message_is_gone_and_its_answer_ends_in_talk_dropped`).
- A second twin: a stream begun with no head, in a room whose head is shown, met "a nonempty conversation requires
  a Parent" at both ends for ever. A stream's begin reads no turn, so with no head it now goes on from this
  machine's head at the hand-over, shown or not (the strict line above still refuses a hidden head there)
  (`a_stream_begun_with_no_head_in_a_room_with_a_shown_head_is_posted_on_that_head_at_its_finish`).
- KEPT, the lead's ruling: an act shown no trunk turn still posts on this machine's head, and that post still writes
  the line row under it. That row is what stops a turn following an erased head at the commit; it is not filtered.
- THE WINDOW is not built in this run (the lead's line 3). Its cost and what it needs first stand under mend run 2.
- Still stuck, for the lead: a stream whose `once_for` turn was answered since the begin meets
  `talk.already_answered` at both ends until that answer is erased.

## The keeper round's mend run 2 (Sun 6 Dec 2026; the second reading of mend run 1; it wins where run 1 differs)
- ONE RULE FOR EVERY LINK FIELD OF A SERVED ROW (`body/kept.rs` `seen`): a turn's `follows`, `thread`,
  `regenerates`, `once_for`, `asks_again`, `answers` and `started_session`, and a message's `parent`, `answers` and
  `quote`, are cleared when this act is not shown what they name (unseen, erased or never there alike). A withheld
  quote strip names no id (`QuoteStrip.quote` is `None`). A member not shown the head posts, reads the room, and
  learns neither its id nor that it stood
  (`a_member_not_shown_the_head_posts_and_reads_no_id_of_a_turn_they_are_not_shown_in_any_link_of_a_row`).
- THE STRICT LINE (the lead's ruling, talk-6's LEAD line 3 and this run's line 2): a trunk post with no head, or a
  stream's text whose named head is not shown, while this machine's head is a turn the act is not shown, is refused
  BEFORE the commit with `talk.link_refused` and one text that names the way off (`talk.head.move` from none, or
  from the head the writer's read names, onto a turn they are shown), alike for a head that stands unseen and one
  that was erased, so the commit never tells which
  (`a_post_not_shown_the_head_while_shown_a_trunk_turn_is_refused_before_the_commit_alike_for_a_hidden_and_an_erased_head`).
  ONE CASE IS KEPT, so no room is shut for good: an act shown NO live turn of the trunk (a room just after a member
  joined from now on: a post's view holds only what every member reads, so it holds no older turn, and no move has
  a target it is shown) goes on from this machine's head. Without it no post would land again after such a join
  (sentence 5's door posts there). In that case alone the commit still tells a stood head from an erased one
  (`memory.wrong_shape`): a line for the lead.
- A post's `answers` names a message this act is shown, or meets the same `talk.link_refused` (it was stored and
  served unchecked; the twin of the line above, in `a_turn_this_act_is_not_shown_is_refused_...`).
- `talk.session.idle_after` holds SECONDS: the body multiplies it to milliseconds where it builds `turn_plan::Limits`
  (it compared 1,200 ms, so 1.2 s of quiet opened a session); the stream's idle was already multiplied
  (`stream_text::idle_at`) (`two_posts_two_seconds_apart_sit_in_one_session_and_a_post_after_the_quiet_of_...`).
- THE ROOM'S END (the chief's ruling, card ROOM-AFTER-ITS-CONVERSATIONS-ERASE, A): after its conversation's erase a
  room takes no turn again. The refusal is still the core's `memory.row_erased`, naming no turn: the contract gives a
  body no read that tells a key an erase shut from a key never written, and a marker row of the pack's own would
  outlive the erase where the room's own erase cannot reach it (the contract names no room kind to go with). The need
  is TALK-N9 (`CORE-CHANGE-REQUESTS.md`). Nothing here presumes a generation is refused.
- THE WINDOW is still not built (cost below, under mend run 1). A post's plan reads the open session's last turn, the
  quotable messages and every once-for answer from the whole scan; a window along the head's line changes which
  session a post joins and which quotes pass, so it needs those three ported to reads of their own first.

## The keeper round's mend run 1 (Sun 6 Dec 2026; the second reading of the keeper's run)
- The head's id is answered only when its turn is shown to the act (`Standing::head_shown`). A writer not shown it
  posts with no head: the plan takes this machine's head (`plan_post`), so no id is told and nobody is stuck; a
  head move from none is the way off a head whose turn is erased or unseen
  (`a_member_reads_the_heads_id_only_when_its_turn_is_shown_and_with_none_posts_on_the_line_and_moves_the_head_off_an_erased_one`).
  A post is shown to the room, so its view holds what every member may read: after a member joins from now on, the
  older head is not shown to ANY post, and a writer who names it is refused with the text that says to post with no
  head (until the head moves to a turn the new member reads).
- A turn this act is not shown (unseen, erased or unknown: the pack cannot tell the first two apart, and tells
  nobody) is refused before the commit with ONE word, `talk.link_refused`, and one text per input: a post's head,
  a once-for turn, a thread's anchor, ask_again's turn, a head move's target
  (`a_turn_this_act_is_not_shown_is_refused_before_the_commit_with_one_word_for_unseen_erased_and_unknown_alike`).
  ask_again's `talk.not_in_room` and a move's `talk.shape_refused` for a turn not there became that word. A
  stream's begin reads no turn, so its named head is judged at the hand-over: when this act is not shown it, the
  saved text goes on from this machine's head, the same for all three
  (`a_streams_text_whose_named_head_is_not_shown_goes_on_from_this_machines_head_and_tells_nothing_of_that_id`).
  A post's answer names the head only when its turn is shown or just written
  (`a_posts_answer_names_no_head_whose_turn_the_writer_is_not_shown`).
- TALK-I5: the guard hangs on the ANSWER (`turn_plan::answer_guard_key`, under the answer's key: it goes with the
  answer's erase); a lock under the ANSWERED turn, one per generation (`turn_plan::once_key`), names the answer and
  keeps one of two racing answers (both expect the same generation absent). While a lock's answer stands, a second
  answer is refused: `talk.already_answered` naming the first when it is shown, `talk.link_refused` naming no id
  when not. A lock whose answer was erased is never written again (it may stand at another act's place): the next
  answer takes the next generation
  (`while_a_once_for_answer_this_act_is_not_shown_stands_a_second_is_refused_naming_no_id_and_after_its_erase_one_lands`;
  since talk-9 the answer is hidden by the window of a member who left and came back, as a private thread's post is
  refused today, TALK-N10).
- A continue takes the order after the tail's last when a tail stands (old `conversation_dag/writes/messages.rs:250`
  checked every message of the turn), never the count of messages this act was shown
  (`a_continue_takes_the_order_after_the_tails_last_though_a_message_in_the_tail_is_not_shown_to_this_act`, a plan
  test: no door of the base host serves a reader a turn with one of its messages withheld by band).
- `talk.head` is keyed under the conversation's kept key and goes with its erase. A new first turn is NOT born
  after it: the core keeps an erased key shut (`memory.row_erased`, the core's page 18), and a room's conversation
  id is made from the room's, so a room whose conversation was erased takes no turn again
  (`after_the_conversations_erase_no_head_stands_and_a_post_meets_the_cores_shut_key`). A line for the lead.
- ONE port of the quote rules: `quote_strips`, `quote_anchor` and `turn_preview` (576 lines, 13 unit tests) were
  reached by no verb and are gone; the live strip in `body/kept.rs` is the one (a message is born once, so a strip
  is fresh or withheld).
- THE WINDOW, measured again with the place-bound read (talk-9): a private thread's turn is served to no act at the
  room's place, so a RESTRICTED turn in a thread no longer reaches a later trunk post's stamp; by the page's rule,
  as no thread turn can be written today (TALK-N10) to measure it. The trunk's cost is as measured before: a trunk post's act
  is served every trunk turn and message, so ONE RESTRICTED turn on the trunk still stamps every later trunk post
  RESTRICTED, and the scan stays linear per act.
- THE WINDOW, NOT BUILT (the reading's MED line on `kept.rs:110`): every post and read scans every turn and
  message of the room's conversation, texts included. Cost: linear in the conversation's rows per act, quadratic
  over its life; and every row the scan is served raises the stamp (`body::Served`), so ONE restricted turn anywhere
  in a room stamps every later post RESTRICTED. A window (the head's line back to the session's start, as old
  `workspace_roster/rooms/history.rs:588` read at most a window from an index) would bound both: only the window's
  rows raise the stamp. It needs a read by turn id along `follows` and a message read per turn (both are gets and
  prefix scans the view has), and every input that names a turn outside the window refused as not shown, or read
  by one more get: a run of its own.
- The board's section is NOT mended: its request names no room, and a room cannot be read from the act's place
  (Scope's place ids are not room ids); a fill from the place would scan every turn of the vault. Not declaring the
  fill drops the real board's door and changes a name the context board leans on: the lead's.

## The keeper's run (Sun 6 Dec 2026; need G50 landed at 139, the roster read at c-roster-2)
- The pack FILLS `memory.conversation_keeper` and writes the core's four kinds in `body/kept.rs` `keep`, the ONE
  place every verb that ends in a turn reaches: `talk.turn.post`, `talk.turn.ask_again`, a stream's finish, cancel,
  flush and idle firing, `talk.head.move`, and the six reads. Each row is born once (`Expected::Absent`) in the act's
  one batch: the conversation with a room's first turn, a session with its first turn, the turn, each message.
- A room has ONE conversation, its id made from the room's (`kept_forms::conversation_of`). A turn's own `text` is
  empty: its words are its messages, from order 0, as the plan always split them. The brief's fields the core does
  not read travel in `kept` (`kept_forms::TurnKept`, `MessageKept`), the pack's own stored form with names.
- The band: every turn and message is stamped at `kept_forms::stamped_level`: the author's stated band
  (`PostArgs::level`; one of the four, any other value UNSTAMPED, none PRIVATE), never below the strictest band of
  every row the act's view gave the body (`body::Served`, a watched view: a kept row at its stamped band, any other
  row at the unstamped floor). That covers what the turn quotes and what the act read (c-keeper-3 (a)). The roster
  read is an INNER call the core counts in the band too (the keeper's third run, BAND), at the unstamped floor, so the
  stamp counts it there (`body::Served::inner_read`): a room's first turn that addresses a member, or a stream's
  finish, lands at SENSITIVE however it was stated
  (`a_rooms_first_turn_lands_at_its_stated_band_and_at_the_unstamped_floor_when_its_act_read_the_roster`).
- The pack's own kinds, declared with the code that writes them: `talk.head` (one machine; the room's head),
  `talk.line` (one machine; a parent's main child, under the parent turn's kept key), `talk.turn.tail` (the last
  order of a turn that was gone on with) and `talk.turn.once` (TALK-I5's lock under the ANSWERED turn's key and
  the guard under the answer's: the mend run above). The last three go with the turn's erase (`goes_with
  memory.turn`, key under the turn's whole key); `talk.head` goes with the conversation's.
- Who reads: the core's one read rule. The pack widens nothing: every read is cut from what the act's view gave.
  A turn this act is not shown but that a shown turn or the head names stands in the plan as an UNSEEN id (no text,
  no author a writer matches, a closed session) in the shape alone: no input may name it, no read gives it, and a
  post with no head goes on from it when it is this machine's head (the commit checks that it stands).
- The head is named only to a reader shown its turn (the mend run above).
- `talk.read.span` reads the MAIN LINE on the trunk (each turn the one the next follows; no sibling enters it) and,
  in a thread, the exact reply chain under every rule of `conversation_shape::branch_span` (probe P9 stands:
  `SpanExitsWorker`; nothing merges a sub-session back yet).
- Probe P1 turned: a post plans its write whole and writes it in one batch
  (`in_a_room_scopes_verb_made_a_member_posts_two_turns_on_one_head_reads_both_in_time_order_and_the_head_moved_once`).
- Old-form rows: none. No row of the four kinds was ever written by an earlier version (they refused
  `talk.keeper_missing`), so nothing is read in an old form. The version rises to 0.2.0 (minor: kinds gain a writer,
  four kinds are declared, the post's input gains a last field). The install over the landed 0.1.0: NOT PASSED,
  CODEH-N4 (no door of the base host installs one version over another here).
- The word `talk.keeper_missing` is gone. `talk.session.close` writes a row of its own, `talk.session.closed`, under
  the session's kept key (a session row is born once; it goes with the session's erase), and the next turn opens a
  new session (`a_closed_session_takes_no_more_turns_and_the_next_turn_opens_a_new_session`).
  `talk.room.link_origin` refuses `talk.not_built` (an origin needs a row of its own: the next run).
- c-keeper-3 landed (143). THE PACK STANDS READY-WITH-A-HIGH-NEED (HOLD: c-keeper-4): no pack fills the keeper port on
  the shared branch before c-keeper-4 lands.

## The third mend run (after the third reading)
A reader read the second mend; this run mended its five lines and the lead's rulings on them. What changed:
- A STREAM'S ROW NAMES ONE TURN FROM ITS BEGIN ON (`StreamRow::turn`): the turn the stream goes on with
  (`placing.continues`), else the turn its first hand-over writes, whose id is made from the STREAM's id
  (`stream_text::turn_of_stream`), never from the act of a flush or an end. Every flush and the end write into
  that turn (`StreamRead::turn`; `plan_post` writes a stream's turn under it). Before, a stream begun with
  `continues` recorded a turn that was never written, and the rest of its text could not be posted. Proved over a
  begin with and without `continues`, any number of flushes and each way to end:
  `every_byte_of_a_stream_lands_once_in_order_in_the_one_turn_its_row_names_from_the_begin_on`.
- EVERY VERB THAT CAN HAND A STREAM'S TEXT TO THE ROOM IS DECLARED AS A POST IS. `talk.stream.append`, `finish`
  and `cancel` are judged at the room's place their frame names (`PlaceFrom::Input`) and shown to the people of
  the room (`ShownTo::Input`); `talk.stream.end_idle` is shown to them too and is fired at its subject, the
  stream's row, which sits at the room's place. What today's Gate does with it, at the door, in a room with a
  second member: it binds the room's roster and takes a named member, the writer's append is done, both ends find
  the stream, and a frame that names no place is refused `pack.input_frame`
  (`the_gate_judges_an_append_and_both_ends_at_the_room_their_frame_names_and_binds_the_rooms_audience`).
- `talk.session.close` and `talk.head.move` are judged at the ROOM's place their frame names, as a post is
  (`a_rooms_session_is_closed_and_its_head_moved_only_by_an_act_judged_at_the_rooms_own_place`). A changed call
  form: published as a NAMES line.
- WHAT BECOMES OF A SAVED TEXT WHOSE WRITER LEFT THE ROOM (`turn_plan::plan_hand_over`; see "Data with no copy"):
  a cancel deletes the stream's rows and posts nothing; the idle firing arms the same deadline again; a finish
  and a flush are refused. The writer's leaving is read before every other check of the plan.
- A flush happens only when its cut is over 0 (`stream_text::flush_cut` answers `None` for a text that is one
  piece): with a split of 0 to 3 and a text one character longer, the part is saved as before, and no empty text
  is handed over.
- On a hand-over that goes on with a turn, the people addressed at the begin are not resolved again: such a post
  writes no turn's row, so it addresses nobody, and a person who left since refuses nothing.
- `talk.read.turn_models`: the core now writes the model on the receipt of an act, and a row names its act, but
  the contract hands a body no read of a receipt. Filed as TALK-N4; the marked place stays (`body/kept.rs`).
Each new test was seen failing with its mend taken out (four runs; the failing cases are kept in
`proptest-regressions/`).

Twins this run found and left, each for the lead:
- A stream whose post is refused for another reason than its writer's leaving keeps its text with no way to drop
  it: `once_for` answered by another person since the begin (`talk.already_answered`), the turn it goes on with
  completed or deleted since, a person addressed at the begin who left before the FIRST hand-over. A cancel is
  refused like a finish there, and a refused idle firing arms nothing. The ruling of this run covers the writer's
  leaving alone; no drop and no later look was added for the others.
- The six reads are judged at the caller's place; there Scope narrows the view (TALK-I4). The keeper's run proves
  it at the door.

## Data with no copy
A stream's saved text exists in ONE place: the `talk.stream.part` rows on the machine that took it, until its
turn is written. Two rules guard it when its writer is no longer on the room's roster:
- The writer may `talk.stream.cancel`: the batch deletes the stream's row and every part and posts nothing. This
  is the writer's own word to drop their own text; nobody else finds the row (its key begins with the writer's
  id), and the batch expects the stream's row as the cancel read it.
- The idle firing that finds its writer off the roster posts nothing and drops nothing: it arms the SAME deadline
  again at the writer's own `talk.stream.idle_after`, or, where none is set for them any more, at the idle time the
  stream's row was stored with (no new key, no expiry). So the text is posted, incomplete, at the first
  firing after the writer is of the room again; until then it stays saved under its writer, and it goes with the
  writer's erase.
A `talk.stream.finish` and a flush by a writer who left are refused `talk.not_in_room` and change nothing.
The plan's side is proved on values
(`a_streams_saved_text_is_posted_only_while_its_writer_is_of_the_room_on_every_path_that_hands_it_over`,
`a_stream_ended_with_no_turn_deletes_every_row_of_it_expects_its_row_as_read_and_posts_nothing`). The batch of
the firing that waits is built in `body/stream.rs` (`waiting_on`) and is proved at the door by the keeper's run:
the roster is read only there (ROSTER), behind `talk.keeper_missing` today.

## The second mend run (after the reading of the first mend)
A second reader read the mend below; this run mended its eight lines. What changed:
- A STREAM'S SAVED TEXT IS POSTED ONLY WHILE ITS WRITER IS OF THE ROOM. A post by hand is judged by the Gate at the
  room's place, and the plan judges no writer there. A stream's text is handed over on other paths: by
  `talk.stream.finish` and `cancel` (judged at the caller's place, which may be wider than the room), by the idle
  firing (the pack's own act: no writer is judged at all) and by a flush. On these the plan reads the roster as a
  value (`// NEED[ROSTER]` in `turn_plan::plan_post`) and refuses `talk.not_in_room`.
  WHAT BECOMES OF THE TEXT THEN was ruled in the third mend run: see "Data with no copy" above.
- An end and a flush write at the stream ROW's own place (`kept::StreamRows::place`), where `talk.stream.begin`
  was judged, never at a caller's wider place. A caller whose act's place does not hold the row was already
  answered as if there were no stream (`open_stream`); the door now proves it for `finish` and `cancel` too.
- TWO POSTS THAT GO ON WITH ONE TURN MEET IN ONE ROW: the turn's tail, kind `talk.turn.tail`, key
  `turn_plan::tail_key` (the turn's stored key, then `/tail`: it goes with the turn's erase). It is derived and
  holds the order of the turn's last message as a number, no word of content. Every post that continues a turn
  puts it (`PostPlan::tail`) and expects it at the version it read, or absent (`ExpectedRow::Tail`). The kind is
  declared with the code that writes it, in the keeper's run, as `talk.head` and `talk.line` are. If the keeper's
  forms (G50) give the turn row a count of its own, that row replaces this one.
- Every planned expectation maps to the Store's own form in one place, `ExpectedRow::in_the_store`: a key, and
  `Expected::Version` or `Expected::Absent`. The head's expectation is the head ROW's version (`Standing::
  head_version`), for a post and for `talk.head.move` (`HeadMovePlan::head_version_read`: a twin this run found).
- NOTHING IS REFUSED FOR SIZE, AND NO ACT HOLDS MORE THAN IT CAN STAGE. An append that brings a stream's saved
  text past `talk.message.split_at` plans a FLUSH (`body/stream.rs` `flush`, cut by `stream_text::flush_cut`): the
  text up to the last piece is posted as the next messages of the stream's turn (incomplete; the first flush
  writes the turn, later ones go on with it through the tail row), every saved part is dropped in that batch, and
  the last piece (never empty, never over the split) is saved again as the stream's one part. One piece stays so
  that the stream's end always has a message to carry the end, and so that the messages of a stream flushed along
  the way are exactly the pieces of its whole text split once (a property). The state between two flushes is
  rows only, so a close and a reopen loses nothing. `talk.stream.parts_max` stays a key.
  TODAY'S HONEST STATE: the flush's write is the keeper's (G50). Until then an append past the split is refused
  `talk.keeper_missing` and changes nothing; the stream goes on below the split. So today one stream saves at most
  `talk.message.split_at` bytes, by a refusal that names the missing keeper and not a size.
- A ceiling set to 0 or below reads as 1 (`declaration::ceiling_in_force`). The Setting layer takes a negative
  number for these keys (seen through the base host), and the pack read it as the default, the loosest value.
- The mark on `talk.turn.ask_again` is its own need, TALK-N3. The agent's door asserts the one answer today's core
  gives: `CallAnswer::Held`, then the yes.

The twin this run found and left (`talk.session.close` and `talk.head.move` judged at the caller's place) was
mended in the third mend run, by the lead's ruling.

## The mend run after the second reading
A second reader read the first build; this run mended its lines. What changed, in one place:
- Sentence 9 is NOT PASSED (G50). An act the body refuses proves no "no hold": its door is named for what it proves
  today, the declaration and a refusal before any row.
- No verb declares a loss, and that is the true declaration (the lead's ruling): in the core a loss mark is a rule.
  `SecretLeaving` is the hand-over of a kept value and `MoneyLeaving` asks a quote and a payer; a post hands over no
  kept value and `talk.turn.ask_again` pays nothing itself. The guard of "a secret leaving" on a post is the core's
  write-time scan at the put (sentence 7; proved on a stream's part today). The mark the brief's losses would need
  is filed as TALK-N2 and marked `// NEED[TALK-N2]` at the four verbs.
- `talk.turn.post`, `talk.stream.begin` and `talk.room.link_origin` declare `ShownTo::Input { people, contacts }`
  (the third mend run added the four other stream verbs).
  The Gate fills the audience itself, from the roster of the room (or private thread) whose place is the act's
  place; people a caller's frame names are added to it. The pack reads no roster for it.
- The plan judges no permission for a post by hand: its refusal of a writer the roster does not list is gone
  there (the second mend run put it back for a stream's saved text). The Gate judges the
  power `talk.turn.post` at the room's place and Scope narrows the view. ROSTER stays the need of
  `resolve_addressed` (typed handles, a person addressed by id) and of the reader's side of sentence 5.
- A plan names the rows its batch expects exactly as it read them (`PostPlan::expects_rows`): the stream's row at
  the version its end read (two finishes, or a finish and the deadline's firing, write one turn), the tail row
  of a turn gone on with (two posts that continue one turn never take one order; the second mend run gave it a
  row), and the head row a post moves. An
  end of a stream that saved no text expects the row's version in its batch today.
- A retry is a sibling of the old turn at ITS parent (in a thread: a reply to the old turn, in that thread) and
  never moves the head; another parent is refused `talk.link_refused`. The request turn of `talk.turn.ask_again`
  moves no head either: the old `conversation/turn_actions.rs` queued an attempt and wrote no turn, so the head
  stayed where it was. The request turn follows the head its caller's machine reads (in a thread: the thread's
  tip) as a child off the main line; the reader moves the head with `talk.head.move`.
- The four ceilings are Setting keys, NORMAL, not set by default: the caller's count stands. Once the Owner sets one,
  a refusal names its key and the value: `talk.turn.addressed_max`, `talk.turn.parts_max`, `talk.stream.parts_max`
  (all three refuse `talk.too_many`), `talk.read.room_page_max` (a larger ask is served that many, the rest by the
  cursor). A room read that names no count gets a first page of 256 and the rest by the cursor.
- `talk.stream.idle_after` is not set by default: an idle stream is not ended, and no deadline is armed for it. It is
  set at the vault, or by a person for themself, and read in the writer's acts, which store the moment in the stream's
  row (`idle_at`). The deadline's firing goes by that row and does not ask the key again: it is the pack's own act,
  whose values hold no person's. So a deadline armed before the key was cleared still ends its stream.
- `talk.lead.defaults` names no budget by default, and one it does not name is no limit. It holds paces alone (when the
  kit looks again, marks or tells), whose readers take them from this map and hold no number of their own. The names
  stand in `lead_defaults.rs`; the readers are `tools/house/kit` and the MCP host (`mcp.poll_ms`).
  The old 1 MiB on one stream's saved text is the key `talk.message.split_at` (default 1048576): past it the text
  is split at the turn and nothing is refused (the brief's choice).
- An Int key whose value does not read as a number of 0 or more reads at its declared default, never at 0.
- `talk.stream.begin` refuses a machine's and a pack's own act (an author is never taken from the input; the saved
  text is kept under its writer and goes with that person's erase), and its text says so. `// NEED[G34]`: an
  agent's reply that arrives in parts through a seat's bridge is a carried call; nothing is built for it. An agent
  that is the proved actor of its own act begins a stream today (proved through the base host).
- `talk.read.turn_models` answers `model: None` behind one marked place, `// NEED[MADE-WITH]` in `body/kept.rs`.
- NOT built, by the lead's ruling: turns as Records of kinds of this pack's own. The pack waits for G50.

Code that no verb reaches until the keeper lands (kept, with its tests, for that run): `quote_strips` (170 lines),
`turn_preview` (109 lines), the cuts of `room_pages` other than `served_page_rows`, and in `turn_plan` everything
but `check_ask`. `#[allow(dead_code)]` sits on `Call::core` and on `Ask` for the same reason.

Twins of the reading's lines that this run found and left, each for the keeper's run or the lead:
- `room_pages::THREAD_LIST_ROWS` (64, an old bound) is a constant that no code reads; it becomes a key with the
  read that uses it. `turn_preview::SNIPPET_SCALARS` (50) is the ported preview's length, no refusal.
- `conversation_shape::SHAPE_RECORDS_MAX` (1,000,000) is a ceiling in code; its refusal now names it.
- Two first posts planned from one reading both open the conversation and a session each: the keeper's batch must
  expect the conversation's record absent, and a row that changes with the room's latest turn.

## What a next run does first
1. When the core admits this pack as the writer of a conversation's kinds (need G50) and gives the scoped roster read
   (need ROSTER): fill ONE function, `body/kept.rs` `keep`. Its comment lists the steps. It reads what stands as
   `turn_plan::Standing`, calls the plans that are already proved (`plan_post`, `ask_again`, `plan_head_move`), and
   answers the batch, with every expectation of `PostPlan::expects_rows` and `expects_no_answer`. No verb changes. Then declare `talk.head`, `talk.line` and `talk.turn.tail` with the code that writes them, add
   the two indexes of `once_for` as the keeper allows them, and take the forms of the four kinds from the core
   (`forms::Turn` and `forms::Message` are this pack's proposal of their fields).
2. Turn each sentence of the gate into its door through the base host. The plan-level tests in `src/tests.rs` are
   named after the sentences they hold and give the cases.
3. Then the two hooks (`talk.save_notice`, `talk.link_new_room`) and the content of the board's section.
4. For the author of a turn, ask the core for the act's proved writer and its class (`core.memory().writer()`: a
   human, an agent, or outside): the plan takes the writer as a value, and today the body hands in `cx.actor.id`.

## The three numbers (on the builders' machine, shared with other builds)
- Lines of Rust: 2,781 of code, tests apart (1,018 of them the six modules ported before this build, `PORTED.md`),
  and 1,307 of tests. The first build added 1,660 lines of code and 712 of tests; the mend run added 103 of code
  (180 in, 77 out) and 117 of tests. The old code the whole crate
  stands for so far: about 8,900 lines (the table below); the brief's row is 25,015 lines, of which 9,902 are dropped.
- The check after a one-line edit, three runs: 0.97, 0.39, 0.39 s. The tests after a one-line edit
  (`tools/test_change.py pack-talk`), three runs: 61.1 s (the first, which built the test programs again), 7.1 s, 5.5 s.
  After the mend run: the check 0.5 s, the tests 6.9 s. 65 tests: 51 in the crate (properties and the
  declaration), 14 through the base host in ONE binary. After the second mend run: 70 tests, 54 in the crate and
  16 through the base host; that run added 162 lines of code (208 in, 46 out) and 144 of tests. After the third
  mend run: 73 tests, 56 in the crate and 17 through the base host; the check 0.6 s, the tests 4.1 s.
  `tools/crate_seconds.sh` was not run: it checks the whole workspace, on a machine seven builders share.
- Files opened outside the crate: about 75 (see the hand-in).
- The keeper's run (talk-5): code +663 / -104 lines, tests +446 / -37; the check after a one-line edit 0.70 s and
  0.52 s; `tools/test_change.py pack-talk` 25.8 s warm (90 tests: 57 in the crate, 33 through the base host in ONE
  binary, 19.9 s of it: about 0.6 s a door, one vault and one room each). About 30 files opened outside the crate.

## The gate, sentence by sentence (brief, section 6)
Every door below runs in a room that Scope's verb made (`tests/talk/keeper.rs`), through the base host and the real
Gate, with no Grant or hold by hand.

| # | sentence | state | test, or the need |
|---|---|---|---|
| 1 | a member posts and reads back; two posts on one head both show, in time order, the head moved once | PASSED | `in_a_room_scopes_verb_made_a_member_posts_two_turns_on_one_head_reads_both_in_time_order_and_the_head_moved_once` |
| 2 | `once_for`: a second answer is refused `talk.already_answered`, naming the first; scope all too | PASSED | `a_second_answer_with_once_for_is_refused_already_answered_naming_the_first_by_author_and_for_all` |
| 3 | a stream, three parts, a stop; after the reopen and a tick the turn is written, incomplete; `continues` adds messages | PART | by the writer's finish after the reopen: `after_a_close_and_a_reopen_a_streams_finish_writes_its_turn_drops_its_rows_and_a_post_continues_the_turn`. By the tick (the deadline): NOT PASSED, TALK-N5 (`todays_limit_the_deadlines_firing_reads_no_roster_in_the_packs_own_act_so_the_text_waits_saved`) |
| 4 | a turn that `regenerates` leaves the old one readable; `talk.read.replies` gives both | PASSED | `a_turn_that_regenerates_another_leaves_the_old_one_readable_and_the_replies_of_their_parent_give_both` |
| 5 | a member who joined later does not read the older quoted message; a reader off the roster reads no turn | PASSED, stricter | `a_member_who_joined_later_reads_a_new_turn_and_not_the_older_one_and_no_post_quotes_to_them_what_they_cannot_read` (the core narrows a post's view to what every member may read, so the quote itself is refused `talk.quote_refused`), `a_person_with_read_across_the_world_who_is_not_on_the_rooms_roster_reads_no_turn_of_it` |
| 6 | erasing a turn erases its messages, its rows in `talk.line` and its place in the strips | PASSED | `erasing_a_turn_takes_its_messages_and_the_packs_rows_under_it_and_its_words_stay_nowhere` (its message, its `talk.line` row, its words in no stored row; no reply or strip of the erased turn is read, and the reply that quoted it is served with no quote and no follows naming it; a strip of a message not shown is `Withheld` with no id) |
| 7 | a turn with a planted secret meets the scan before it is stored; a stream's saved text is in no change that travels | PASSED | `a_turn_whose_text_holds_a_planted_secret_meets_the_cores_scan_and_nothing_of_the_post_is_stored`, `the_saved_text_of_a_stream_stays_on_the_machine_that_takes_it_while_a_note_at_the_same_place_travels` (the planted value is built at run time from parts) |
| 8 | a stream's saved text exists on one machine until the turn is written; the job writes it at the latest `talk.stream.idle_after` after the last part | PART | the first clause as in 7; the deadline fires once at idle_after (`an_open_streams_one_deadline_is_armed_at_the_begin_moved_by_each_append_and_fires_idle_after_the_last_part`); the job's WRITE: NOT PASSED, TALK-N5 |
| 9 | `talk.turn.ask_again` takes no hold and makes no paid call; no verb touches a Grant, a key or a roster | PASSED | `a_request_turn_of_ask_again_is_written_with_no_text_takes_no_hold_and_starts_no_work`, `no_verb_declares_money_a_port_a_loss_or_a_guarded_effect_and_ask_again_about_no_turn_leaves_no_row` |

Beside the gate (the person's window and the keeper's lines): `a_turn_whose_act_read_the_sensitive_or_restricted_turn_it_quotes_is_stamped_at_that_band_though_its_author_stated_public` (line B),
`talk_read_span_reads_the_main_line_after_a_turn_through_a_later_one_and_no_sibling_enters_it` (line E),
`a_member_who_left_reads_every_turn_written_while_they_were_in_and_none_written_after` (c-keeper-3 (c), turned from its pin by talk-9),
`after_the_heads_turn_is_erased_a_member_moves_the_head_from_what_they_read_and_a_later_member_posts_first` (no caller left stuck).

The four every pack owes, for the rows this build writes (a stream's):
1. Installed and used with no step by hand: `installed_with_no_step_by_hand_a_stream_is_begun_and_each_part_is_saved_in_order_before_it_is_shown`.
2. Close, reopen, tick: `after_a_close_and_a_reopen_the_three_saved_parts_stand_and_the_streams_deadline_still_fires` (it fires once).
3. A second reader: `nobody_but_its_writer_at_its_room_appends_to_or_ends_a_stream_and_a_person_without_the_power_begins_none`
   (a member with the power in the same place, a person without it, another person and the writer in another
   place, and the job's verb called by hand with the stream's own key).
4. An erase: `an_erase_of_the_person_whose_turn_arrives_takes_the_stream_and_its_saved_text`. The body was not
   switched off in the test; no entry of the pack runs in an erase (no job of it hears a kind and it declares no hook).

Also through the base host: `a_stream_that_saved_no_text_ends_with_no_turn_its_row_is_dropped_and_its_deadline_never_fires`,
`until_the_core_admits_the_keeper_a_post_and_a_read_run_their_own_checks_then_refuse_with_one_word_and_write_nothing`,
and against the real context board `the_port_this_pack_fills_and_its_operation_are_the_boards_own_names` (the port's
forms are the types of the crate `forms-board`, which keeps their bytes)
and `the_real_board_builds_a_frame_through_this_packs_entry_and_the_rooms_section_holds_no_row_while_no_turn_exists`.

## What the core has today of the brief's section 5
- G81 (a deadline for one subject) and G44 (armed again in the commit of an append): BUILT, used and proved
  (`Answer::arming`; the append's batch and the new deadline are one commit).
- The write-time scan: BUILT for a pack's put, proved on a stream's part. G1 (a port filled): BUILT, used.
- The mark of a key: BUILT; the eleven keys are NORMAL.
- G50: missing; it blocks sentences 1 to 9. The roster read: missing; it blocks typed handles and the reader's
  side of sentence 5.
- G10 (the mode a pack's own act meets): the deadline's firing ran with no ask. G42 (one act that stays open):
  not there; a stream is four verbs, each an act with its own receipt. G126, G197, G203: not met by this build.

## Old lines
| piece | new lines (code) | old code it stands for | old lines |
|---|---|---|---|
| the six ported modules (`PORTED.md`) | 1,018 | stretches of `conversation_dag/` and `workspace_roster/rooms/` (listed there) | about 1,980 |
| `declaration.rs`, `lib.rs`, `forms.rs` | 733 | `conversation_dag/{mod,tables,types,setting_keys}.rs`, `conversation/{mod,tables,closed}.rs` | 372 |
| `stream_text.rs`, `body/stream.rs` | 199 | `memory/witness/stream/` (18 files) | 5,144 |
| `turn_plan.rs` | 441 | `conversation/turn_actions.rs` and `turn_actions/`, `conversation/session.rs` | 1,397 |
| `body/mod.rs`, `body/kept.rs` | 195 | the edge of the old doors (no single file) | - |
| `board_section.rs` | 92 | the board's forms, which stand now in the crate `forms-board` (no old code) | - |

The declaration with its forms is larger than the old files named for it: the forms of seventeen verbs sat in other
crates of the old tree.

Rules of the old stream code, case by case:
- KEPT: an empty part is a keep-alive (`session.rs`, "Empty delta is a keepalive"); a stream an erase reached ends
  with no write (FIX 9973: the rows go with the writer and the deadline ends with its row); a stream that never
  started leaves nothing (FIX 3152: an end with no saved text writes no turn); one quote for a message (FIX 2028),
  proved when the turn is written; a refused end is that stream's alone and its rows stay (FIX 9974); a turn is
  made again only from a live turn of the same writer in the same room, and a post that goes on makes nothing
  again (FIX 3152, FIX 5972); the idle end after a time that is a Setting (not set by default: no idle end).
- CHANGED by the design: a text over 1 MiB is split, not refused (`MAX_MESSAGE_STREAM_BYTES`); the idle end is one
  armed deadline, not a pump every second; the text is saved part by part in rows, not kept in memory with a
  checkpoint.
- KEPT from the old turn actions (`conversation/turn_actions.rs`), in `turn_plan::ask_again` and `plan_post`: a
  reply that is complete is not gone on with, only made again ("the reply is complete; only Retry acts on it"); the
  turn asked about holds a reply; only a retry makes a new turn (a post that `continues` writes none); the source of
  a turn made again is a live turn of the room. NOT KEPT there, with the reason: "no user turn comes before this
  turn" and the agent's definition being readable (the answering seat's own checks, in its own act); "the room no
  longer lets its agent answer this turn again" (the pack of a room's participation); "the reply is being generated
  now" (a turn exists only once its stream has ended); the queue of attempts, its worker and its hook wait (the
  design: a request turn, and the Gate's held act).
- NOT KEPT here, with the reason: the finish reason of a model (FIX 8617): the caller ends a reply cut by its
  length or a filter with `talk.stream.cancel`, a full one with `finish`. The evidence a model's stream read
  (FIX 3416): it is the step row of the pack that runs the model. The refusal of a recovery kept for the owner to
  read (FIX 11933): the Gate's receipt of the refused firing holds it. Presence frames to live readers (FIX 9537,
  FIX 161): showing a part is the caller's and the host's; this pack saves it first. The inherited audience of a
  retried private thread root (FIX 3149): the audience is Scope's. The check of `regenerates` at a stream's
  opening as well as at its end: it needs turns to read (G50); noted in `keep`.

## The five rules every pack is asked (the shared page of the core's readers)
- An erase leaves nothing: the saved text sits only in `talk.stream.part` rows that go with their writer (proved by a
  scan of every stored row, before and after). A write answers ids, counts, moments and states.
- What arrives is data: a stream's rows stay on one machine; the writer of its turn is the proved actor of the begin.
- The same rows give the same state: the ids of a turn, a message, a session and a stream are made from the act that
  wrote them (`two_machines_that_go_on_with_the_same_turn_make_two_messages_with_two_ids`). A part's key holds its
  order in its stream: the row stays on one machine, and the append expects the version of the stream's row it read.
- An act stays where it was judged: every put and delete is at `cx.place` or at the place of a row inside it.
- The counts a caller chooses meet a Setting, and the refusal (`talk.too_many`) names the key and its value: people
  addressed, parts of a post, parts of a stream
  (`a_count_the_caller_chose_meets_the_value_of_a_setting_and_the_refusal_names_the_key_that_lets_it_through`).
  One ceiling in code, named in its refusal: `SHAPE_RECORDS_MAX`, the records one conversation's shape is built from.

## What stays after an erase, and why
- A turn's erase (the core's, by key prefix) takes its messages; `talk.line`, `talk.turn.tail` and `talk.turn.once`
  rows under its key (its lines, its tail, the guard on it as an answer, the locks on it as the answered turn) go
  with it. What stays: `talk.head` (one row per room, one machine) may name an erased turn's id, no word of it; no
  reader is told that id, and a member moves the head off it from none. A reply that follows an erased turn keeps
  its `follows` id. A once-for lock under ANOTHER turn may name an erased answer's id (passed over by the next
  answer, which takes the next generation). The conversation's erase takes `talk.head`.
- The conversation's and a session's row hold ids, moments and a band, no word.
- Of the pack's stream rows: nothing. `talk.stream` and `talk.stream.part` are keyed under their writer's id and go with
  an erase of that person; they are dropped when the stream ends. They stay on one machine.
- A stream's row holds the typed handles of the people its turn addresses (`TurnPlacing::addressed`) until the
  stream ends. It goes with its WRITER's erase, not with an erase of a person so addressed.
- A stream whose writer left the room stays saved until that writer cancels it, is of the room again at a firing,
  or is erased ("Data with no copy").
- The Gate keeps a write's answer: `StreamSeen`, `StreamEnded` and `Posted` hold ids, counts, moments and states,
  no word of text. A refusal's text names rules and ids.

## What is NOT done, each with its reason
- The keeper's run (talk-5) did NOT build: `talk.room.link_origin` (built since: the section on a room's threads, at the top); `talk.session.seat` and a session's `seated` route (person's window line C: a session row is
  born once, so a seat opens a new seated session the plan must pick; its ask needs an honest class, TALK-N7, and
  the core's counts, C2); a sub-session's way back
  as a trunk reply plus a claim (line D; the core's page 50 says not to write a claim from a private thread's turns
  yet); the board's section rows; the model of a turn (TALK-N4).
- Every turn after a room's first is stamped at least SENSITIVE (pinned: `todays_limit_every_turn_after_a_rooms_first_is_stamped_at_least_sensitive_because_its_act_read_the_head_row`): the act read `talk.head`, a plain row the core
  serves at the unstamped floor (TALK-N6).
- A stream's idle text is never posted by the deadline: the pack's own act reads no roster (TALK-N5; the core's row
  c-ownrun-1, G82).
- ~~A post in a private thread off a turn written at the room's place is refused before the commit~~ **LANDED (TALK-N10,
  row `a-post-in-a-private-thread-lands`, see the top section above).** Earlier text here cited a nonexistent pinned
  test name (`todays_limit_a_post_in_a_private_thread_off_a_turn_at_the_rooms_place_is_refused_before_the_commit`); the
  old gap assertion was in `tests/talk/keeper.rs` and has been replaced with real private-thread posts.
- Typed handles resolved through the Gate, `talk.not_in_room` through the Gate: need ROSTER.
- The two hooks: not declared. Each ends in a turn's write (G50); the notice also needs the frame of an off-record
  session (G126).
- Shared pins: no home in this build (the lead's ruling); none is declared.
- `talk.stream.default` is NOT offered (talk-7, the second reading of talk-6, LOW declaration.rs:135): no verb takes
  a choice of whole or parts (a caller asks for parts by calling `talk.stream.begin`), so the key would decide
  nothing. `talk.thread.fresh_for` is read where the brief uses it: `talk.read.thread` answers `live` (the thread's
  last turn is no older than the key's seconds). Every key this pack declares is read by its body:
  `talk.session.idle_after` (seconds, multiplied to milliseconds where the body builds `turn_plan::Limits`),
  `talk.stream.idle_after`, `talk.message.split_at`, `talk.thread.fresh_for`, `talk.reply_strips.page_max`,
  `talk.read.turn_models_max` and the four ceilings.
- The board's section (`talk.board_section`) stays declared and answers no rows until the context board says what
  it asks (the lead's ruling of Sun 6 Dec 11:46): its request names no room, and a fill from the act's place would
  scan every turn of the vault.
- Receipt words: `talk.arriving` is the one word an act ends in today. `talk.posted`, `talk.incomplete`,
  `talk.continued`, `talk.regenerated` and `talk.asked_again` are chosen by the plan and written by the keeper's
  run; `talk.head_moved` ends a head move; `talk.dropped` (mend run 3) ends a cancel that dropped a text no act
  could post; `talk.complete` (a stream finished) is ended in by no code yet. All nine are declared because other
  packs read receipts by these names.
- The board's section holds no row: not built (the mend run above says why).
- One act that stays open while parts pass (G42): not built in the core.
- An idle end refused for another reason than its writer's leaving is not tried again: that deadline fires once,
  and the stream's rows stay until its writer ends it (a twin named under the third mend run).
- `PACK.md` (text for models): not written; the brief lists no file.
- `CHOICE` marks carried: `CHOICE[S1-Q1]` A, `CHOICE[TALK-Q1]` A, `CHOICE[TALK-split]`, `CHOICE[TALK-session-age]`.

- The reads' pages: `room_pages` and `conversation_shape` cut the six reads in `body/kept.rs`; the quote's strip is
  the live one there (`quote_strips`, `quote_anchor` and `turn_preview` are gone: the mend run above).
- `talk.read.turn_models` answers no model's name (`// NEED[MADE-WITH]`). It names the model of a TURN, so it
  waits for the turn (G50). The core writes the model on the receipt of the act that wrote a row, and the row
  names that act (its stamp's basis), but the contract hands a body no read of a receipt: TALK-N4. The keeper's
  run answers, for each turn of the page, what that read says of the act that wrote the turn's first message. A
  stream's part is no turn and has no model of its own (a person's or an agent's own act saves it), so no door
  was built on it. This pack reads no row of another pack for it.
- The refusal of `talk.stream.begin` for a machine's or a pack's own act is NOT proved through the base host: the
  set-up's calling pack names no place in its inner call, so it cannot reach a verb whose place is read from the
  input. The agent's door is proved:
  `an_agent_that_is_the_proved_actor_of_its_own_act_begins_a_stream_and_its_row_is_kept_under_the_agent`.

## Doubts for the second reader
- RULED by the lead (see the mend run above): no verb declares a loss (TALK-N2 is filed); `talk.stream.begin`
  refuses a machine's and a pack's own act (`// NEED[G34]`).
- The room named in the arguments (`TurnPlacing::room`) is not yet compared with the place the Gate judged the act
  at. The keeper's run reads the roster AT THE ACT'S PLACE and refuses a room that is not that place's.
- The verb's arguments are positional: a field added to a form changes the bytes a caller sends. Three changes were
  published as NAMES lines during this build (the powers; the stream's begin and ends).
- The saved text of a stream is content in a plain table with NO reader rule (TALK-N1 in
  `CORE-CHANGE-REQUESTS.md`). No verb of this pack answers it, and only its writer's own call or the pack's own
  deadline finds the row. By the core's news pages for pack builders, a plain row with no reader rule is given to
  no other pack's entry that hears and to no other pack's hook; whether a door of the core's own hands such a row
  to a person at that place was not checked in code.
- The author of a turn is the proved actor of the act (`cx.actor`), so an agent that acts for a person writes as
  itself.
- `once_for`: an answer of the same author to the same turn stands in the way in both scopes; an answer of another
  author only when both were posted with scope all (the design's carrier, TALK-I5).
- The brief asked for the powers `talk.post` and `talk.read` and for the addressed people in the frame's
  recipients. The core refuses a power that is no verb's name, and reads a frame's recipients as a send that
  leaves the vault. So the powers are `talk.turn.post` and `talk.read.room`, and the people addressed are a field
  of the arguments.

## The names other packs lean on
- The power of a post: `talk.turn.post`. The power of a read: `talk.read.room`.
- A frame of `talk.turn.post`, `talk.room.link_origin` and the stream's `begin`, `append`, `finish` and `cancel`
  may name an audience of people and contacts (`ActInput::audience`); every other verb refuses one
  (`pack.input_frame`).
- Every write that names a room, and the stream's `append`, `finish` and `cancel`, name the ROOM's place in their
  frame (`ActInput::place`) and are judged there; a frame of theirs that names no place is refused
  `pack.input_frame`. The six reads act at the call's place.
- The ceilings: `talk.turn.addressed_max`, `talk.turn.parts_max` (texts and files), `talk.turn.file_bytes_max`,
  `talk.stream.parts_max`, `talk.read.room_page_max`; `talk.too_many` names the key. A post that `regenerates` names the old turn's parent
  as its `head` (in a thread: the old turn) or is refused `talk.link_refused`.
- `talk.turn.post`: `PostArgs { placing: TurnPlacing, parts: Vec<PartArgs>, end: End, level: Option<u8> }` to `Posted { turn,
  messages, session, head, head_moved, end }`. `TurnPlacing { room, thread, head, answers, addressed, once_for,
  continues, regenerates, started_session }`; every form is in `src/forms.rs`, postcard, fields in that order.
- The kinds others hear: the core's `memory.turn` (`TurnBody`; this pack's fields in `kept`, read both with
  `kept_forms::turn_of`) and `memory.message` (`MessageBody`, `kept_forms::message_of`). A room's conversation:
  `kept_forms::conversation_of(room)`. A turn's own text is empty; its words are its messages.
- The stream: `talk.stream.begin` (`StreamBeginArgs { placing, quote }` to `StreamSeen`), `talk.stream.append`
  (`StreamAppendArgs { stream, text }` to `StreamSeen`), `talk.stream.finish` and `talk.stream.cancel`
  (`StreamEndArgs { stream }` to `StreamEnded { posted: Option<Posted> }`).
- The refusal `talk.already_answered` names the first answer: its hex id is the text after the last space.
- `talk.session.close`: `SessionCloseArgs { room }` to `SessionClosed { session: Option<Id> }` (the open session it
  ended). `talk.keeper_missing` is gone.
- `talk.room.link_origin` (`LinkOriginArgs` to `Linked`), at the project's place: the first link of a room stands, the same
  one again writes nothing, another is refused `talk.link_refused`.
- `talk.read.threads` (`ReadThreadsArgs` to `ThreadsRead`, power `talk.read.room`): the pack `room` asks it.
- `talk.read.span` on the trunk reads the main line.
- A file part: `parts` of `talk.turn.post`, `turn_files` in every read of a turn, `talk.read.turn_file` (`ReadFileArgs` to
  `FileRead`) and `talk.turn.file.take_out` (`FileNamed` to the same). The kind `talk.turn.file` is this pack's to write.
- A note part: `turn_notes` in every read of a turn (`forms_talk::TurnNotes`; `forms_talk::TurnReadWithNotes` reads the answer of
  `talk.read.turn` with them) and `talk.parts.note`. The kind `talk.turn.note` is this pack's to write.
- A mark: `talk.reaction.put` and `talk.reaction.take_back` (`ReactionArgs` to `Reacted`), read as `reactions` on a turn, a
  message and their headers. The kind `talk.reaction` is this pack's to write; `reaction_chain::ReactionEntry` is its entry.

## The run to page 52 (talk-9, after the keeper's third run landed in 143)
- The plan's read is the core's place-bound scan of the four kinds, with nothing beside it. The pin of talk-5 that a
  thread member's room page holds the thread's turn (so a trunk post of theirs would be refused, TALK-N8) is turned:
  `a_member_of_a_private_thread_posts_on_the_trunk_and_reads_it_at_the_rooms_place_and_the_threads_place_is_served_no_trunk_turn`.
- A post in a private thread was refused at talk-9 (TALK-N10; now LANDED in row `a-post-in-a-private-thread-lands`, see top section).
- A member who left reads what was written while they were in, nothing after: the pin is turned.
- The band floor counts the roster read (an inner call): mended, as above. talk-5's band doors stand.
- The window: measured again, as above. No window is built.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: the raw spans of an imported session are answered only to the ingester or the owner. Guard: `tests/kept_session.rs::continuation_keeps_its_revision_and_only_a_match_is_masked`. Break: in `src/body/imported.rs`, `read`, `&& (call.cx.actor.id == latest.ingester || call.cx.actor_is_owner(&call.core.owners()?))` becomes `&& true`.
- **secret leaves**: A private thread's message is quoted only inside that thread. Guard: `tests::a_quote_names_text_the_writer_reads_on_its_own_branch_and_a_private_threads_message_only_inside_it`. Break: in `src/turn_plan.rs`, `check_quotes`, `if quoted.private_thread.is_some() && quoted.private_thread != placing.thread {` becomes `if false && quoted.private_thread.is_some() && quoted.private_thread != placing.thread {`.
