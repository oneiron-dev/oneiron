//! `hook start` and `hook end`: a turn of an agent that stays in its own harness starts with what the vault recalls
//! for it and ends kept in the vault. For Claude Code they are two hooks (`UserPromptSubmit` or `SessionStart`, and
//! `Stop`); a company's loop runs the same two commands around each turn. Both speak at the door as the person whose
//! key `--as <folder>` names (else as the door's own holder), and only a separately admitted start score may ask a model.
//!
//! - `[--as <folder>] hook start [--query <words>] [--place <json>] [--room <id>] [--count <n>]`: first, at a place,
//!   the person's own newest note of kind `plan` (the notes pack's kind; `notes.list` gives the newest first by the
//!   time its row was stamped), as it reads now: its id, its kind, its version (the pin `memory.read_document_at`
//!   takes) and its text's first 1,200 characters (read as a slice: no more of the text than is shown), whatever
//!   the words find. Next, where the person stands: its own newest note of kind
//!   `decision`, its own newest of kind `result` and its own newest of kind `research` (each from `notes.list` of that
//!   kind, the newest first, the same bounded read as the plan's; the notes starts keep for themselves under
//!   `research`, a long start's map and an ended mark, are none of them), and with each every other of its kind the
//!   person wrote in the same turn of the start's room (since the start that opened that turn), whatever the words.
//!   Then the turn's words, from `--query`, else from `ONEIRON_FOCUS` ([`FOCUS_VAR`]), else from the standard input
//!   (plain text, or a hook's JSON with `prompt`), are looked up: the notes `notes.find` gives for them take the slots
//!   left of `2 * count` (count 3), each with its id and kind, no note twice; of two found notes of near rank (scores
//!   within a quarter of the higher) the newer comes first. Then the best `count` of the room's newest kept turns
//!   that hold the words, the most of them first. A turn the hooks kept (opened by a start, or an end's turn of its
//!   own: what a harness asked and said) is no recall line while the notes hold any of the words: the harness has
//!   those turns and the person pages them; a turn said in the room otherwise (its discussion) is. A turn holds the
//!   words as the note search finds them: ONE parse, the vault's word rule (`core_memory::index::channel_terms`),
//!   cuts the words and both the notes and the turns, so a Japanese task written without spaces finds a turn by
//!   the same terms it finds a note by. Then the person's open asks (`checkin.open_asks`), each with its identifier
//!   and its effect, which `checkin.answer` takes. THE TASKS GIVEN TO THE PERSON (row m3-dispatch-to-seat): with a
//!   table (`--table <json>`, else `ONEIRON_TABLE`: the place where a lane's rows stand), the live tasks there given
//!   to the person by name (`tasks.list` with `asked`, read in the start's last request, once the person is known),
//!   each as `- task <id> given to you by name at the table, <state>: <line>`. No word is left out for its length.
//!   A task closed by another's hand while the person's try stands (row m3-table-close-is-closed-in-the-vault) is
//!   shown `closed (<state>) by <who>, why: <reason>` in place of its state, until that try ends.
//!   THE STATE AN EARLIER TRY LEFT (row m3-handover-to-next-seat): under each such task, the words the newest earlier
//!   try that ended left on it (`tasks.tries`: a seat that ended mid-row gave the row back with its state, what is
//!   done, what runs, what to check next, the files, its branch and newest commit), whole, line by line; two more
//!   requests, only when tasks are given.
//!   THE RESULT KEPT FROM AN EARLIER TRY (row tasks-repeat-shows-result-and-check): of a live task repeated after
//!   `tasks.redo` or a steering reopen (taken by another or not), the same `tasks.tries` answer names the result it
//!   keeps (`prior_check`): that result is shown in place of the state above, whole and marked set aside, with only
//!   the check recorded with it (the ask or the review behind it, the revision it was judged against, who judged, that
//!   revision's done means) and the reason whoever set it aside gave, when one was given; nothing else of the earlier
//!   work. The starter's [`HANDOFF_VAR`] chooses: `result` (unset, or a word this host does not know), `none` (the
//!   task's line alone, no read for it) or `history` (also every ended try's words and every note left as a result
//!   was set aside).
//!   THE RESULT THAT WAITS FOR THE PERSON (row a-launcher-starts-a-fork-from-the-vaults-books): under a task given to
//!   the person whose result waits for the person's own word (it named itself as the one who accepts it, as it does of a
//!   task it hands to a fork of its own), that result, whole, with who did it and when. The same `tasks.list` answer
//!   holds it, so nothing more is read; a result that waits for another's word is not shown, as before.
//!   THE ANSWERS TO THE PERSON'S QUESTIONS (row m3-question-rows-inside): with a table, the person's questions there
//!   (`tasks.questions` with `asker`, in the same last request) that the steering one answered, each the question and
//!   the answer whole, line by line, with who answered and when; once: the key folder keeps a mark of each shown
//!   ([`ANSWERS_SHOWN`]).
//!   THE DIRECTION AT THE TABLE (row m3-look-cycle-inside): with a table, the lane's direction note there (the newest
//!   note at the table's place tagged [`DIRECTION_TAG`], listed in the recall request, its text read in the last one),
//!   whole, line by line, with who wrote it and who rewrote it last: the one note the steering seat rewrites in place.
//!   THE RULES IN FORCE: approved conduct in this world, widest first, before the personal note.
//!   THE PERSONAL NOTE: the person's own newest note tagged [`CHARTER_TAG`]. Read its
//!   version and the start policy with the recall. Show the whole text once per intact context
//!   by default, then the versioned read until the page or the context changes. A charter longer than the one
//!   slice read there (row m3-long-charter-shown-whole) is read on by further slices at the same version, in ONE more
//!   request, to its end, and shown whole, in order and once; past [`CHARTER_SHOWN`] characters it is shown to them
//!   with one last line that says so and names the read that gives the rest.
//!   THE BLOCKS OF THE START VIEW (row start-reads-asks-and-charter-as-blocks): the asks, conduct and personal note are
//!   blocks of the board's start view, and how much a start carries (its count, its bytes, the ranking, the fit) are
//!   fields of it, so a reader changes what its starts show by an edit of its own view (`board.layout.set`), which
//!   holds from its next start on. With a Board the view is asked in the recall request, in one call after all the
//!   others, and the receipt keeps the pin of what was used; with none it is the view this program ships
//!   ([`start_blocks`]).
//!   THE CODE MODE GUIDE (row code-mode-guide-at-the-start-and-in-verbs): with Code Mode in force, a session's first
//!   start and its first after a compaction (with a Board, each keyframe) show a seat granted `codemode.execute` at
//!   its place how to write and run a program ([`crate::code_mode_guide`]), for one read more (`pack.list_verbs`, as
//!   the seat). A later start neither reads nor shows it; a seat without that grant and a vault without Code Mode are
//!   shown what they were before, byte for byte.
//!   THE OWNER'S WORDS (row m3-opening-puts-owner-words-first): the first content of a start, after the line of what
//!   was not read and the head of a long start: what the Owner said to the person in the start's room (the turns the
//!   room's read names in `word_sources`), whole and oldest first, until a turn whose start showed it has ended. What
//!   does not fit in a start a harness shows whole, beside all else in it, is named by how much it is and where it
//!   ends, with the call that reads on, and stays owed to the next start; none, no line (`hook/owner_words.rs`).
//!   THE ANSWERS TO THE PERSON'S ASKS AND REQUESTS (row m3-lead-sees-answers-and-knows-requests): in the start's room,
//!   every Complete turn of another linked to the person's room ask or beginning with the
//!   [`ANSWER_TO`] ask or request prefix that stands after the person's newest ended turn
//!   and is addressed to the person, read whole, oldest first, in a block of its own before the
//!   recall: its words whole, line by line, with what it answers, its turn, who answered and when. It is shown at each
//!   start until a turn of the person begun after it has ended (a turn the hooks kept: opened by a start, or an end's
//!   own; a turn the person posts in the room, an ask, ends none); an answer to another seat is never in it; a room with
//!   none shows what it showed before, byte for byte. The headers' page reads on toward older turns only when it does
//!   not hold the person's newest Complete turn.
//!   THE TURN ANOTHER SESSION HOLDS OPEN (row a-resident-answers-in-its-room-while-its-fork-works-a-task): one person
//!   may be at work in two rooms at once, its main thread in one and a fork of it in the other, each under a session of
//!   its own. A start shows ONE line for each turn that another session of the key holds open in another room than the
//!   start's, by its mark in the key folder ([`OPEN_TURNS`]): the id of that session, its room, since when, and what it
//!   was asked, read in the recall's own request. The start's own turn is never among them, nor one that has ended; a key
//!   folder with no such mark shows what it showed before, byte for byte. A start closes no turn it names so, though the
//!   harness of its session is gone: whoever knows that it died says so by the end of that session (`hook end --session
//!   <id>` with `died`), which closes that turn in its own room, whatever room the end is told.
//!   THE MARKS ON A TURN (row talk-reactions-put-take-back-and-read-with-each-message): a line that shows a turn of the
//!   room says, after the turn's moment, which marks stand on it or on a message of it and who put each, as the room's
//!   read gives them ([`marks`]); the line of a turn with none is what it was before, byte for byte.
//!   THE FIRST START OF A SESSION (row m3-first-start-shows-what-was-carried): a new seat (a harness and model swapped
//!   under the same person, or a fresh harness session) starts with a plain task, and a recall by the task's words
//!   alone showed it nothing of what was carried for it. So at a session's FIRST start in the room, whatever its words,
//!   the start shows, after the newest plan: the newest handover carried for the person (its own newest plan titled
//!   [`CARRIED`]) whole, as the charter is shown; the titles of its carried memory notes (its own notes of kind
//!   [`MEMORY_KIND`] titled so), each with the one call that reads it; and, when a handover was carried for it or the
//!   start names no query (row door-start-no-query-shows-old-turns: the door's start for a session no hook started, a
//!   hook start with no words; no query is not a query that matches nothing), its last Complete turns in the room's
//!   page (at most [`FIRST_TURNS`]), oldest first (a fresh session of a seat with nothing carried whose start names
//!   words recalls by them alone: TEAM3-09, a start whose words match nothing shows no earlier turn). THE SIGN is what the vault holds already: the start names a session, and
//!   the person's newest turn in the room's page that a start opened was not opened by that session (its opening's
//!   `session:` line, read cut in the start's last request, no request more), or the page holds none. A start of a
//!   session that opened a turn before, and a start that names no session, show what they showed before; only a first
//!   start pays the two requests more (the key's proofs, and the reads).
//!   WHAT WAS CARRIED IS SHOWN UNTIL IT WAS SEEN (row a-fresh-session-start-shows-carried-parts-until-seen): a harness
//!   that gives every turn a new session makes every start its session's first. The handover whole and the memory
//!   titles are shown at the person's first starts in the room until a turn whose start showed them has ended
//!   ([`carried`]). From then on a first start gives ONE line for the list: how many memory notes were carried, and the
//!   call that lists them. A NOTE STANDS ONCE: the person's newest plan that is the carried handover is shown as the
//!   handover until then, and as the plan after. A KEPT TURN IS SHOWN BY ITS END: a recalled turn the hooks kept, and
//!   each of a first start's last turns, says its moment as a date and a time, what was asked, in short, and the last
//!   text its harness said ([`kept`]); a turn said in the room otherwise is shown as it was posted.
//!   A HANDOVER UNDER A NEWER PLAN (row start-omits-carried-handover-under-plan): once the person has written a plan of
//!   its own after that handover, a first start gives of the handover ONE line: its id, its title and the ONE call that
//!   reads it whole. Its text is neither read nor shown. A wake the person set is a note of kind `plan` too (tagged
//!   [`WAKE_TAG`]) and no such plan; a plan written before the handover is none either.
//!   THE OPENING NAMES WHAT WAS CARRIED (row m3-opening-names-what-was-carried): a start with a key folder, of a named
//!   session, in a room the folder does not note as opened by that session ([`SESSIONS_OPENED`]) reads what was carried
//!   in its last request (their proofs come with the first) and opens its turn after it, in one request of its own: its
//!   opening names, in one line after the session's ([`CARRIED_SHOWN`]), each carried part the start showed with its
//!   count (the handover by its title, the memory notes, the kept turns, each by its ids). Once the turn is opened the
//!   folder notes the room, so a later start of the session posts in its last request as before and reads no sign. A
//!   start with no key folder does as before: its opening is posted before the carried block is read.
//!   THE SHORT NUMBERS OF THE VAULT (row start-names-vault-ids-once; with nothing set since row
//!   mcp-and-start-show-the-model-view): unless [`REPLY_VIEW_VAR`] asks for full ids ([`FULL_VIEWS`]), every call asks
//!   the door for its short numbers beside the full ids, and the lines are printed with them: a person, a room or a
//!   note is `Name (number)` where the opening first names it and the number alone after that; a number stands alone
//!   in the JSON of a call. What the start keeps, posts and asks for holds full ids in every view ([`model_start`]).
//!   The lines are printed. With a
//!   room, the start also opens the turn there, when it has words or names its session (a harness's `SessionStart`
//!   with no prompt opens its turn too): one message of an incomplete turn of the person (`talk.turn.post`)
//!   that names what was recalled, the harness's session (a line `session: <id>`, when the harness gives one) and
//!   what was asked, so the vault holds that the turn began with its recall and which session it belongs to. A turn
//!   of the person that was closed with no answer (its transcript could not be read, the next ask cut it, its harness
//!   died), since the person's last Complete turn in that page, comes first: one line that names it, says it is not
//!   Complete and why, and shows what is kept of it.
//!   A TURN THE NEXT ASK CUTS (row a-turn-with-no-words-cut-or-whose-harness-died-is-kept): a start that finds a turn of
//!   its own session still open closes it before it opens its own, for as many requests more: NOT Complete, with one
//!   fixed line ([`CUT`]), the `wrote:` line of its session, and what was said until then, where the start's event names
//!   a transcript that can be read (`hook/closing.rs`).
//!   A start is three requests at the door, however much the vault holds: the key's proofs for its calls, the
//!   recall (the door's `calls`: the search, the plans, one page of the room as headers, the asks), and the plan's
//!   text read with the post that opens the turn (`calls` again). Only when the page holds a turn the start may show
//!   (one the words may find, or the person's own closed with no answer) are two more: the proofs for those turns
//!   and their reads whole; a turn it cannot show is never read past its header. Unless full ids are asked for
//!   ([`FULL_VIEWS`]), the names of the people and the rooms are read too: with the recall, in its request, by a start
//!   that names no session; in two requests more by one that names its session, when its lines show anybody unnamed.
//! - `[--as <folder>] hook end [--place <json>] [--room <id>] [--session <id>] [--host-ended]`: the turn from the standard input (plain text, or
//!   Claude Code's `Stop` JSON, whose `transcript_path` gives what was asked and what was said) is kept as a turn of
//!   the person in the room (`talk.turn.post`): it goes on with the open turn its OWN session's last start opened
//!   and completes it, with one line `wrote: <kind> <note>, ...` for each note the person wrote, or revised in place,
//!   since that start, and never a note another session of the key wrote: `call` with a session (`ONEIRON_SESSION`)
//!   and a key folder notes, in that folder ([`SESSIONS`]), each note its `notes.create` made and each document its
//!   `memory.edit_document` revised (a read is no write), and the MCP server (`mcp`) notes each tool call so in its
//!   key folder; a note so noted under another session alone is that session's, not this turn's. An end whose own
//!   session noted a write in the folder books its noted writes alone: a session that wrote through a copy of the key
//!   folder noted its notes in that copy, not here.
//!   Several sessions of one key may overlap; each end closes only its own session's turn. With no open turn of its
//!   own session the end closes none and the turn is a turn of its own, after the room's head; when another
//!   session's turn stands open it says so by its session's name (one line on the standard error). That turn of its
//!   own names, in its `wrote:` line, the writes its session noted that no turn of the room names yet (row
//!   hole-end-without-start-books-its-writes: a start that never reached the vault opened no turn to book them in);
//!   an end that names no session, those noted under its asks' starts and the door's own starts no longer open. A turn left open
//!   by a session that never ended stays open until that session asks again, or goes on in a new process and ends.
//!   The end reads the room newest first, a page at a time, until a page
//!   holds that open turn: one read when the open turn is on the newest page, however long the room is. What
//!   was asked stands in a turn once: an end that goes on with a turn whose start wrote the same asks carries only
//!   what was done and said. A transcript that could not be read (the transcript Claude Code names, with no
//!   `last_assistant_message`; or an adapter's `unread`, the reason it could not read its harness's) is no empty
//!   answer: the turn is kept NOT Complete, with a line `the end of this turn is not kept: <why>` in place of what was
//!   said, the end says so on the standard error (`hook.transcript_unread`), no later end goes on with that turn, and
//!   the person's next start names it.
//!   AN END WITH NO ANSWER (row a-turn-with-no-words-cut-or-whose-harness-died-is-kept) is told by a field of its JSON.
//!   `"no_words": true`: the turn ended and said nothing. It is Complete, with the fixed line [`NO_WORDS`] beside its
//!   `wrote:` line. `"died": <reason>` (an exit code, a provider's refusal): its harness ended without an answer. The
//!   turn is kept as one that was cut: NOT Complete, with what it wrote and said until then and its reason ([`DIED`]);
//!   the end says so on the standard error ([`HARNESS_DIED`]), and the person's next start shows it.
//!   WORDS THE HOST WROTE (row a-turn-the-host-ended-in-its-own-words-carries-a-mark). An end whose words are the
//!   host's own and not the person's is posted as that (`host_ended`), and every read that gives a turn's mark then
//!   gives `HostEnded`. `--host-ended` says it of the words handed in: the door's server says so of the turn its own
//!   start opened, and a start of a turn it closes for a session that ended without an end. The fixed lines this hook
//!   writes where a turn has no answer are the host's too: [`NO_WORDS`], [`CUT`], [`DIED`], [`UNREAD`].
//!
//! A REFUSED REPLY (row m3-end-reports-a-refused-reply): only a continuation that lost its open
//! turn (refused as raced, or `talk.link_refused`) is told once more as a turn of its own; a
//! refusal of the work itself is never retried as a smaller recording. When the reply is refused
//! for good, or the scan refuses the turn's private material before any post, the end prints
//! [`NOT_KEPT_WHOLE`] alone and the session's matching open turn gets ONE fixed line, `the end of
//! this turn is not kept: hook.turn_not_kept_whole`, so the next start names it; another session's
//! turn gets none. An answer that never came is no refusal: the post is not told again.
//!
//! THE SESSION of a start or an end: `--session <id>`, else the session id of the hook's JSON (Claude Code's
//! `session_id`, Antigravity's `conversationId`), else `ONEIRON_SESSION`. A harness that gives none (a company's loop
//! with `--query` and `asked: ...`) is told apart by what was asked: its end goes on with the newest open turn,
//! opened with no session, whose start wrote the same asks.
//! A SESSION THAT GOES ON IN A NEW PROCESS KEEPS ITS ONE TURN (row
//! a-session-that-goes-on-in-a-new-process-keeps-its-one-turn). A start says that its session goes on by ANY of these, and
//! by no other spelling: `hook start --goes-on`; `"goes_on": true` in its JSON ([`GOES_ON`], an adapter's field); Claude
//! Code's `SessionStart` with `"source": "resume"`. It opens no turn and closes none: the turn its session holds open is
//! bound to the new process, whose door finds it there and gives no start of its own; and the end, whichever of the
//! turn's asks it names, completes that ONE turn, with every note of its processes. Where the end reads a transcript, what
//! was said is all that stands in it since the turn's FIRST ask. With no open turn of its session it is an ordinary start.
//! A harness that fires no start hook when it resumes (Antigravity's CLI) is spoken for by whoever launches it, on the
//! command line of its MCP server: `mcp --goes-on <session>`. That server takes the session's open turn, and gives no
//! start of its own, only when the turn is the same person's and in the server's room, and when the harness that held it
//! ran on the same machine and is gone; else it starts as ever and says why in one line ([`go_on_at_door`]).
//! A START THAT NAMES NO SESSION IS THE SEAT'S ONE START (row m3-hook-start-no-session-is-one-start): the kit's hook
//! line names none, yet its start marks its turn open in the key folder all the same, under a session of the mark's
//! own ([`HOOK_SESSION`], a digest of what was asked, the start's process and moment); the turn it opens names no
//! session, as before. So the kit's MCP server finds the hook's start by that mark (the same harness, as for a named
//! session) and gives no second start at the door, and notes the seat's writes under that session, which no end takes
//! for another's: the session-less end books them, and takes away the marks of the session-less starts of its asks
//! (of its own harness first).
//! A TURN PLACED IN A THREAD (row the-hook-places-its-turn-in-a-thread): `--thread <id>` (else `ONEIRON_THREAD`) puts
//! the turn of a start or an end in that thread, after its last turn and never on the trunk; `--answers <message>` and
//! `--addressed <person>` (else `ONEIRON_ANSWERS`, `ONEIRON_ADDRESSED`) name the message it answers and whom it
//! addresses. An end that names no thread goes on with its start's open turn where that stands: as the start's mark in
//! the key folder says, and with no mark, as the turn itself does. A start with no session and no words opens no turn
//! in a thread either; it looks up the names it was told, and a wrong one is refused as a post of it would be. WHAT WAS
//! NOT READ IS NOT GUESSED: a start that could not read its thread opens nothing, and a turn in a thread says what it
//! answers only once that message was seen there. An end that could not see it, its read refused, failed or too late,
//! keeps nothing and says so.
//!
//! The place and the room may also come from `ONEIRON_PLACE` and `ONEIRON_ROOM`, the key folder from `ONEIRON_AS`, and
//! what a start looks up from `ONEIRON_FOCUS`: a loop whose prompt is the same every turn hands the turn's subject so,
//! and the opening still says what the prompt asked.
//! A hook never blocks its harness: what cannot reach the door, or is refused, is one line on the standard error and
//! exit 0; only a command line that does not read exits 1 (never 2, which a harness reads as "block").
//! A SLOW DOOR (row hook-end-gives-up-in-time-and-says-so): an end waits on the door no longer than a start's deadline
//! (`board.start.deadline_ms`) for what stands beside its turn. The room's turns read too late are gone on without: the
//! turn is kept whole as one of its own, not Complete. The post that keeps it is told however late it is (row
//! limits-not-set-in-agent-packs), and its answer waited for as long again. One the door did not confirm says so
//! ([`NOT_KEPT_IN_TIME`]) and marks the key folder ([`END_NOT_KEPT`]); the seat's next start says, once, that the last
//! turn's end was not kept.
//!
//! A PART REFUSED (row hole-hook-part-refused; ja-ocr's hole of 7 Dec 15:45: talk.read.room was refused
//! `gate.not_available_here` and its whole start and end failed): when one read of a hook is refused (the room's
//! turns, the notes of a kind, the notes the words find, the open asks, the plan's text), or its pack is not available
//! here, the hook does everything else it does, prints every part it could read, exits 0, and says FIRST, in ONE plain
//! line on the standard output that begins [`PARTIAL`], which part it could not read and the refusal's code, so that
//! the resident knows the picture is partial. A vault that cannot be reached, a key that is refused or a refusal of
//! every read of a start fails as before. No read is told again: an end that could not read the room keeps the turn
//! as one of its own with one post, or says it is not kept.
//!
//! THE START NAMES ITS HARNESS (row hook-start-names-its-harness): a start's mark names the process that holds its turn,
//! and a later start of another session closes that turn ENDED WITHOUT AN END only once that process is gone. A launcher
//! that knows it is the harness says so: `hook start --harness-pid <pid>[/<start time>]` (else [`HARNESS_PID_VAR`]), a
//! live process of this user on this machine, is the mark's harness (`harness-source explicit`), closed as soon as it is
//! gone; with [`HARNESS_MACHINE_VAR`] naming another machine the harness is `far <that machine>`, never looked at from
//! here. A harness named so that is not taken is one line on the standard error, and the start goes on with its own
//! ancestors' harness: the nearest that is no runner of the hook line, but never an ssh server's process (`sshd`,
//! `sshd-session`, `sshd-auth`, `sshd: ...`): met first, it makes the harness `far sshd`. A harness read so is closed by
//! another session's start only [`HARNESS_GONE_GRACE_SECONDS`] after its mark's moment: it may have ended with the start
//! while the turn's real harness goes on. A mark names its scope (`--mark-scope <word>`, else [`MARK_SCOPE_VAR`]; none:
//! [`DEFAULT_SCOPE`]), and a start closes the marks of its own scope alone: a room's quick start never closes a company
//! box's work turn (scope `work`), and the next work start does.
//!
//! THE JOB REPORTS ARE ASKED FOR WHERE THEY MAY BE READ (row hook-start-skips-a-refused-gpu-report-page): a start's
//! `gpu.report.page` refused for want of the power (`grant.missing_power`) is noted in the key folder
//! ([`GPU_REPORT_SKIP`]); while the note is younger than [`GPU_REPORT_SKIP_SECONDS`] a start leaves the call out, and a
//! done answer takes the note away ([`gpu_report`]).
//!
//! THE FILES DROPPED INTO A TURN REACH ITS READER (row hook-start-fetches-turn-files): under each turn a start shows
//! whole (the Owner's words, the answers to the person's asks, a recalled turn), one line for each file part of it: the
//! file's name, kind and length and the absolute path a start wrote it to, or why it was not fetched (withheld, erased,
//! too large, a kind not fetched, refused). Pictures, PDF, JSON and text of at most [`ATTACHMENT_BYTES_MAX`] bytes are
//! fetched, checked against their length and hash, into `<attachments>/<12 hex of the turn>/<order>-<name>` (folders
//! 0700, files 0600), where `<attachments>` is [`ATTACHMENTS_DIR_VAR`] when set, else `<cwd>/.oneiron/attachments`
//! (the hook input's `cwd`, else the process's: an absolute directory of this user, not `/`), else
//! `<key folder>/attachments` ([`attachments`]). No fetch fails a start.
//!
//! THE SESSION'S OWN LOG (row seat-ingests-at-end-and-next-start): the event that names a session names its log too. A
//! start marks where it lies, each end hands the whole of it over (`import.session`), whatever the room shows of the
//! exchange, and a start hands over what an end did not ([`SESSION_LOGS`]). The room's turn names the session the vault
//! keeps the log as ([`TRANSCRIPT`]), and the session names the turn.

mod attachments;
mod carried;
mod closing;
mod end_notice;
mod ending;
mod exchange;
mod frame;
mod gpu_report;
mod kept;
mod late_end;
mod linked_answers;
mod live_import;
mod marks;
mod model_start;
pub mod outcome;
mod owner_words;
mod resumed;
mod standing;
pub mod start_blocks;
pub mod stream;
mod turn_walk;
pub use attachments::{
    ATTACHMENT_BYTES_MAX, ATTACHMENT_FILES_MAX, ATTACHMENT_START_BYTES_MAX, ATTACHMENTS,
    ATTACHMENTS_DIR_VAR,
};
pub use closing::{CUT, DIED, HARNESS_DIED, NO_WORDS, closes};
pub use gpu_report::{GPU_REPORT_SKIP, GPU_REPORT_SKIP_SECONDS};
pub use late_end::{END_NOT_KEPT, NOT_KEPT_IN_TIME};
pub use live_import::{LOG_KEPT, LOG_NEXT, SESSION_LOGS, TRANSCRIPT};
pub use resumed::{INTERRUPTED_TURNS, go_on_at_door};

use crate::code_mode_guide;
use crate::door::{self, OwnKey};
use closing::{Broken, Closing, Transcript};
use core_memory::index::channel_terms;
use end_notice::{EndPost, RoomRead};
use frame::Unit;
use host_door_client::Deadline;
use model_start as view;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

/// The variables a harness may set in place of the flags.
pub const PLACE_VAR: &str = "ONEIRON_PLACE";
pub const ROOM_VAR: &str = "ONEIRON_ROOM";
/// The variables a harness may set in place of `--thread`, `--answers`, and `--addressed`.
pub const THREAD_VAR: &str = "ONEIRON_THREAD";
pub const ANSWERS_VAR: &str = "ONEIRON_ANSWERS";
pub const ADDRESSED_VAR: &str = "ONEIRON_ADDRESSED";
/// The words a start looks up in place of those of its prompt, when no `--query` gives them.
pub const FOCUS_VAR: &str = "ONEIRON_FOCUS";
pub const AS_VAR: &str = "ONEIRON_AS";
pub const SESSION_VAR: &str = "ONEIRON_SESSION";
/// The variable a harness may set in place of `--table`: the place where the lane's rows stand.
pub const TABLE_VAR: &str = "ONEIRON_TABLE";
/// The variable a starter may set to choose what a start shows of the earlier work on each task given to the person
/// (row tasks-repeat-shows-result-and-check): `result` (as when unset), `none` or `history`. A word this host does not
/// know shows what `result` shows: it never widens the start.
pub const HANDOFF_VAR: &str = "ONEIRON_TASK_HANDOFF";
/// The variable that says how a seat is shown what the vault holds. With nothing set, `model`, or a word this host does
/// not know, a start shows the vault's short numbers, each with its name where it first stands (rows
/// start-names-vault-ids-once, mcp-and-start-show-the-model-view). Full ids are what somebody asks for, by one of
/// [`FULL_VIEWS`].
pub const REPLY_VIEW_VAR: &str = "ONEIRON_REPLY_VIEW";
/// The words that ask for full ids: a start and the MCP server's replies read the same ones, and the server tells the
/// start it runs its session's view by one of them.
pub const FULL_VIEWS: [&str; 2] = ["whole", "full"];
/// The variable by which an MCP server tells the start it runs itself whether it lists every verb (`--full`): `true`,
/// and it has no tool `help` to read the Code Mode guide by.
pub const MCP_FULL_VAR: &str = "ONEIRON_MCP_FULL";

/// What a start shows of the earlier work on a task given to the person ([`HANDOFF_VAR`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Handoff {
    /// The result kept from an earlier try of a task repeated after a redo or a reopen, in full and set aside, with
    /// its recorded check and the reason of whoever set it aside; with none kept, the state the newest earlier try left.
    #[default]
    Result,
    /// Nothing of the earlier work: the task's line alone.
    Nothing,
    /// What `Result` shows, then every ended try's words and every note left as a result was set aside, of the same
    /// `tasks.tries` answer.
    History,
}

impl Handoff {
    /// The choice a starter's word names; `None` for no word, or a word this host does not know.
    pub fn named(word: Option<&str>) -> Option<Handoff> {
        match word? {
            "result" => Some(Handoff::Result),
            "none" => Some(Handoff::Nothing),
            "history" => Some(Handoff::History),
            _ => None,
        }
    }

    /// The choice's word, as a starter sets it.
    pub fn word(self) -> &'static str {
        match self {
            Handoff::Result => "result",
            Handoff::Nothing => "none",
            Handoff::History => "history",
        }
    }
}

/// How many of the tasks given to the person a start shows.
const GIVEN: u32 = 16;

/// The first words of the message a start opens the turn with. An end goes on with the person's newest turn that
/// begins so, is not complete and is of the end's own session; a start recalls neither that message nor a turn that
/// is still open.
pub const OPENED: &str = "turn started with the vault's recall";
/// The line of the message a start opens the turn with that names the harness's session the turn is bound to.
pub const SESSION: &str = "session: ";
/// What an opening's first line says of the Owner's words, among the names of what the start showed: the moment from
/// which any is still owed. It is no name of a thing to read.
pub const WORDS_OWED: &str = "words owed from ";
/// The fields of a hook's JSON that carry the harness's session: Claude Code's, Antigravity's, any other's.
const SESSION_FIELDS: [&str; 3] = ["session_id", "conversationId", "session"];
/// The field of a start's JSON by which an adapter says that the session goes on in a new process (`true`), as the flag
/// `--goes-on` does and Claude Code's `SessionStart` with `"source": "resume"`.
const GOES_ON: &str = "goes_on";
/// The line of an end that names the notes the person wrote since the turn's start.
pub const WROTE: &str = "wrote: ";
/// The folder, in a key folder, where `call` notes which notes each harness session of the key wrote: one file a
/// session (its name in hex), one note a line.
pub const SESSIONS: &str = "sessions";
/// The folder, in a key folder, where a start that names its harness's session marks that session's turn open, one
/// file a session (its name in hex), and its end takes the mark away (row t06-kit-names-session): an MCP server started
/// from the kit's config names no session and notes its write under the open turn its harness started.
pub const OPEN_TURNS: &str = "sessions-open";
/// The folder, in a key folder, where a start that opened its session's turn in a room notes that room, one file a
/// session (its name in hex), one room a line (row m3-opening-names-what-was-carried): a later start of the session
/// in that room knows so before it posts, so a first start's opening can name what was carried and shown.
pub const SESSIONS_OPENED: &str = "sessions-opened";
/// The verb whose answer names the note it wrote (`output.note`).
const NOTE_WRITE: &str = "notes.create";
/// The verb a start reads the tasks given to the person with, at the table.
const GIVEN_VERB: &str = "tasks.list";
/// The verb a start reads, for each task given to the person, the state its earlier tries left (row
/// m3-handover-to-next-seat).
const TRIES_VERB: &str = "tasks.tries";
/// The verb that reads one task again, with its result that waits for a word.
const TASK_VERB: &str = "tasks.get";
/// The verb a start reads the person's questions at the table with, and their answers (row m3-question-rows-inside).
const QUESTIONS_VERB: &str = "tasks.questions";
/// The folder, in a key folder, where a start marks each answer to the person's questions it has shown, one file an
/// ask (its id): an answer is shown once.
pub const ANSWERS_SHOWN: &str = "answers-shown";
/// The folder, in a key folder, where a start that read a room's older pages back for the answers to the person's asks
/// and requests keeps what that read back found, one file a room (its id) (row m3-first-start-reads-no-whole-room-back;
/// q153 (1)): the person, the room's newest turn when it read, the answers it found at or before that turn (newest
/// first) and whether it reached the person's newest ended turn. A later start of the person reads back only to that
/// turn, so a first start with no ended turn of the person on the room's newest page reads the pages written since,
/// not the whole room again. The seat's own index, beside its other marks: never a row of the vault.
pub const ROOMS_READ_BACK: &str = "rooms-read-back";
/// The folder of a key folder that keeps, for each room, the commit of the host's store up to which a start read the
/// turns carried into it from another machine (row m3-late-carried-answer-is-recalled: an answer carried in late, at
/// a moment older than the room's read back, is found by its arrival).
pub const ROOMS_ARRIVED: &str = "rooms-arrived";

/// The proofs a start hands the door's `arrived` for one room: it reads that many turns carried in as the person.
const ARRIVED_PROOFS: usize = 32;
/// The verb that revises a document in place; its input names the document at its top level (`entity`).
const DOCUMENT_EDIT: &str = "memory.edit_document";
/// The tag of the lane's direction note (row m3-look-cycle-inside): ONE note at the table's place, at most ten lines,
/// which the steering seat rewrites in place (`memory.edit_document`); every start with a table shows its newest whole.
pub const DIRECTION_TAG: &str = "direction";
/// The label the direction note's text is read under, in a start's last request.
const DIRECTION_READ: &str = "direction.read";
/// How many characters of the direction note a start reads in one slice: the note is short; it is shown whole.
const DIRECTION_SHOWN: usize = 8000;

/// The tag of a company's standing order. The move-in carries the charter in as that note.
pub const CHARTER_TAG: &str = "charter";
/// The personal note's heading, also used to verify native openings.
pub const PERSONAL_NOTE: &str = "Your own note (yours to change; not a rule)";
/// The label the charter's text is read under, in a start's last request.
const CHARTER_READ: &str = "charter.read";
/// How many characters of a charter a start shows (row m3-long-charter-shown-whole, q94 (1)): the charter is read by
/// slices of [`DIRECTION_SHOWN`] until its end and shown whole, in order and once; one over this is shown to it, with
/// one last line that says so and names the read that gives the rest. A start never fails for a charter's length.
const CHARTER_SHOWN: u64 = 64_000;

/// A START A HARNESS CUTS (row m3-start-cut-by-a-harness-still-whole; HOOK-START-LENGTH.md of the lane): every harness
/// measured shows a start whole to this many characters (Claude Code shows a longer one than 10,000 as a preview of its
/// first 2,000). A start this long or shorter prints as before, byte for byte; a longer one gets a head after its partial
/// line (else first) that names its whole length and its parts in order, each with its length and the ONE call that
/// reads it again, and an end mark as its last line that repeats the length: a lead that does not see the end mark
/// knows its start was cut and reads by the head what it lacks.
/// 10,000, not less: a start of the length a lead had before this head (a recall of a few thousand characters) prints
/// as before, first line the recall's head (tools/m3/company_way_back.sh reads it so).
const START_WHOLE: usize = 10_000;
/// The head's first words, and the end mark's.
pub const START_HEAD: &str = "the start in parts: ";
pub const START_PART: &str = "start part ";
pub const START_END: &str = "the end of the start: ";
/// How a part's line names the ONE call that reads it again. The call is printed as it is run (row
/// m3-cut-start-every-part-has-a-read): `<verb> <args>` at the seat's own place, `<verb> --place <place> <args>` at
/// another (the table's), the place as JSON, as `call` takes it.
pub const READ_AGAIN: &str = "; read it again: ";
/// EVERY PART HAS ITS READ AND THE MAP STAYS IN WHAT A HARNESS SHOWS (row m3-cut-start-every-part-has-a-read): Claude
/// Code shows a long start as its first 2,000 characters. The head stands whole inside them, after the partial line:
/// when the head with each part's call does not fit, each part's line is shortened to its number, length and name
/// (no part goes unnamed) and the head's first line names the ONE call that prints the whole map, each part with
/// its call: the kit's own tool [`MAP_TOOL`], which reads the map the start left in the key folder ([`START_MAP`]).
/// Setting key that controls how many characters of a start are shown inline (0 or Absent = whole start).
pub const START_SHOWN_KEY: &str = "machine.start_shown_chars";
pub const START_SHOWN: usize = core_machine::START_SHOWN_DEFAULT_CHARS as usize;

/// Decodes a `setting.read` answer for `machine.start_shown_chars`: `None` means no inline cap
/// (show the whole start), `Some(n)` is the character bound, and a missing/unreadable answer keeps
/// the default [`START_SHOWN`].
pub fn start_shown_from_setting(setting: Option<&Value>) -> Option<usize> {
    let Some(value) = setting.and_then(|s| s.get("value")) else {
        return Some(START_SHOWN);
    };
    if value.as_str() == Some("Absent") {
        return None;
    }
    match value.get("Int").and_then(Value::as_i64) {
        Some(n) if n <= 0 => None,
        Some(n) => usize::try_from(n).ok().or(Some(START_SHOWN)),
        None => Some(START_SHOWN),
    }
}
/// Where a long start's head ends at the latest when it can (row m3-start-cut-by-a-harness-still-whole): its first
/// 1,000 characters name its length and its parts; a part's call printed on every line (row
/// m3-cut-start-every-part-has-a-read) does not move it past them: the lines are shortened and the map named instead.
pub const START_HEAD_WITHIN: usize = 1_000;
/// The file, in a key folder, where a start whose head was shortened leaves its whole map, one part a line.
pub const START_MAP: &str = "start-map";
/// The kit's own tool (no verb of the vault; `oneiron mcp`) that prints the whole map of the key's newest long start.
pub const MAP_TOOL: &str = "start_map";
/// THE MAP IS READ AT THE VAULT'S DOOR (row m3-short-start-map-read-at-the-door; q134 (4)): a start whose head is
/// shortened keeps its whole map in the vault as ONE note of the person at its place, tagged so, made once and
/// rewritten in place at each shortened start; the shortened head names the ONE call that reads it at the door
/// (`memory.read_document_at` of that note), which answers for a seat with a key folder and for one without. The key
/// folder's copy ([`START_MAP`], the kit's [`MAP_TOOL`]) stays as the quick way, and is what the head names when the
/// vault does not take the note.
pub const START_MAP_TAG: &str = "start-map";
/// The map note's kind: a shipped kind that the Dreamer does not extract from until it is sealed.
const START_MAP_KIND: &str = "research";
/// The map note's level: read only when asked for by name, so no search, no list that does not name its kind and no
/// recall of a later start shows it.
const START_MAP_LEVEL: &str = "explicit_only";
/// The map note's title.
pub const START_MAP_TITLE: &str = "the whole map of your newest long start";

/// How a start names the read of the Code Mode guide: not at all under a server with no `help` ([`MCP_FULL_VAR`]), whose
/// instructions hold the guide.
fn guide_call() -> String {
    if std::env::var(MCP_FULL_VAR).as_deref() == Ok("true") {
        String::new()
    } else {
        format!("{READ_AGAIN}{}", code_mode_guide::READ)
    }
}

/// A part of a start that one call at the door reads again: the first line of its block as the start prints it, how many
/// lines the block has, what it is and its call, as it is run.
#[derive(Clone)]
struct Part {
    first: String,
    lines: usize,
    name: String,
    call: String,
}

impl Part {
    /// A part read again by `verb` with `args`, at `at` (none: the seat's own place), printed as the call is run.
    fn of(
        first: &str,
        lines: usize,
        name: String,
        verb: &str,
        args: &str,
        at: Option<&str>,
    ) -> Part {
        let place = at
            .map(|p| {
                format!(
                    "--place {} ",
                    serde_json::from_str::<Value>(p)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|_| p.to_owned())
                )
            })
            .unwrap_or_default();
        Part {
            first: first.to_owned(),
            lines,
            name,
            call: format!("{READ_AGAIN}{verb} {place}{args}"),
        }
    }

    fn document(first: &str, lines: usize, name: String, note: &Value, at: Option<&str>) -> Part {
        Part::of(
            first,
            lines,
            name,
            "memory.read_document_at",
            &json!({ "document": { "entity": note, "fork": null }, "at": null }).to_string(),
            at,
        )
    }
}

fn chars_of(lines: &[String]) -> usize {
    lines.iter().map(|l| l.chars().count() + 1).sum()
}

/// The lines a start prints (`out`): as they are, to [`START_WHOLE`] characters; else with the head after the partial
/// line (when `partial`) or first, and the end mark last. The parts tile the start in order, the head and the end mark
/// among them, so a lead that sees the first k characters adds the lengths up to know which parts it lacks. A block of
/// `parts` is found by its first line; a line of no part is one the start writes itself (the recall's first line).
#[cfg(test)]
fn with_head(out: Vec<String>, parts: &[Part], partial: bool) -> Vec<String> {
    with_map(out, parts, partial, &format!("{MAP_TOOL} {{}}")).0
}

/// The name of a part cut to `most` characters (row m3-cut-start-every-part-has-a-read): a shortened head still names
/// every part.
fn cut_name(what: &str, most: usize) -> String {
    if what.chars().count() <= most {
        return what.to_owned();
    }
    format!(
        "{}...",
        what.chars()
            .take(most.saturating_sub(3))
            .collect::<String>()
            .trim_end()
    )
}

/// [`with_head`], and the whole map when the head shown is shortened to stand inside [`START_SHOWN`] characters (row
/// m3-cut-start-every-part-has-a-read): the head's lines with each part's call, the lengths those the start shows.
/// Empty when the head shows every call. The head comes after a partial line no longer than half of what a harness
/// shows; before a longer one, so the map stays inside it whatever that line's length.
/// A shortened head's first line names `map_call`, printed as it is run, after [`READ_AGAIN`] (row
/// m3-short-start-map-read-at-the-door: the read of the map note at the vault's door, else the kit's [`MAP_TOOL`]).
#[cfg(test)]
fn with_map(
    out: Vec<String>,
    parts: &[Part],
    partial: bool,
    map_call: &str,
) -> (Vec<String>, Vec<String>) {
    with_map_within(out, parts, partial, map_call, Some(START_SHOWN))
}

fn with_map_within(
    out: Vec<String>,
    parts: &[Part],
    partial: bool,
    map_call: &str,
    shown_limit: Option<usize>,
) -> (Vec<String>, Vec<String>) {
    let (shown, map, _) = layout(out, parts, partial, map_call, false, shown_limit);
    (shown, map)
}

/// A long start as one head shows it: each part's words in the head, each part's length, and the lines before and
/// after the head. The head is printed before the lines after it, so what it names is bare in them.
struct Laid {
    words: Vec<String>,
    map_call: String,
    lengths: Vec<usize>,
    before: Vec<String>,
    after: Vec<String>,
    names: view::Opening,
}

/// The board reserves space by priority (notably, the personal note before
/// recall). Read the fitted blocks in start order instead, *before* assigning
/// names and computing the recovery map. Each shown unit supplied one part.
fn with_map_layout_within(
    mut out: Vec<String>,
    parts: &[Part],
    partial: bool,
    map_call: &str,
    separate: bool,
    shown_limit: Option<usize>,
) -> (Vec<String>, Vec<String>, view::Opening) {
    let mut offset = usize::from(partial);
    let mut order: Vec<_> = parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            let start = offset;
            offset += part.lines;
            let group = part.name.split_whitespace().next().unwrap_or_default();
            (index, start..offset, group)
        })
        .collect();
    order.sort_by_key(|(_, _, group)| match *group {
        "word" | "words" | "notice" | "guide" => 0,
        "ask" | "asks" => 1,
        "conduct" => 2,
        _ => 3,
    });
    let mut body = Vec::with_capacity(offset);
    for (_, range, _) in &order {
        body.extend(out[range.clone()].iter_mut().map(std::mem::take));
    }
    out.splice(usize::from(partial)..offset, body);
    let count = out.len();
    let (lines, map, names) = layout(out, parts, partial, map_call, separate, shown_limit);
    let mut at = usize::from(partial) + (lines.len() - count).saturating_sub(1);
    let mut sizes = vec![0; parts.len()];
    let mut conduct = false;
    for (index, range, group) in order {
        let end = at + range.len();
        sizes[index] = lines[at..end].iter().map(|line| line.len() + 1).sum();
        conduct |= group == "conduct";
        at = end;
    }
    start_blocks::fitted(sizes, conduct && !partial);
    (lines, map, names)
}

// A long sessionless Board charter needs a separate recovery map even when
// its only other part is the plan and both calls would fit in the head.
fn layout(
    out: Vec<String>,
    parts: &[Part],
    partial: bool,
    map_call: &str,
    separate: bool,
    shown_limit: Option<usize>,
) -> (Vec<String>, Vec<String>, view::Opening) {
    // Lines are found as they were made; every length is of the lines as they are shown.
    let mut names = view::Opening::default();
    let whole = names.lines(&out);
    if chars_of(&whole) <= START_WHOLE {
        return (whole, Vec::new(), names);
    }
    // The body's segments in order: (how many lines, what it is, its call).
    let mut segments: Vec<(usize, String, String)> = Vec::new();
    let mut used = vec![false; parts.len()];
    let mut other = 0;
    let mut i = 0;
    let head_first =
        shown_limit.is_some_and(|limit| partial && out[0].chars().count() + 1 > limit / 2);
    let at = usize::from(partial && !head_first);
    if partial {
        let what = "what the vault could not read (the next start says it again)";
        segments.push((1, what.into(), String::new()));
        i = 1;
    }
    let head_at = if head_first { 0 } else { segments.len() };
    let own = "lines the start writes itself (no text of the vault's)";
    while i < out.len() {
        let found = parts
            .iter()
            .enumerate()
            .find(|(k, p)| !used[*k] && p.first == out[i] && i + p.lines <= out.len());
        match found {
            Some((k, p)) => {
                used[k] = true;
                if other > 0 {
                    segments.push((std::mem::take(&mut other), own.into(), String::new()));
                }
                segments.push((p.lines, p.name.clone(), p.call.clone()));
                i += p.lines;
            }
            None => {
                other += 1;
                i += 1;
            }
        }
    }
    if other > 0 {
        segments.push((other, own.into(), String::new()));
    }
    // The start with each part's name cut to `cap` characters, or whole and with its call.
    let lay = |cap: Option<usize>| -> Laid {
        let mut names = view::Opening::default();
        let before = names.lines(&out[..at]);
        let words = segments
            .iter()
            .map(|(_, what, call)| match cap {
                None => names.part(what, call),
                Some(most) => names.cut(what, most),
            })
            .collect();
        let after = names.lines(&out[at..]);
        let mut shown = before.iter().chain(&after);
        let lengths = segments
            .iter()
            .map(|(n, ..)| shown.by_ref().take(*n).map(|l| l.chars().count() + 1).sum())
            .collect();
        let map_call = names.call(map_call);
        Laid {
            words,
            map_call,
            lengths,
            before,
            after,
            names,
        }
    };
    // The head's lines and the end mark for the head's and the mark's own lengths; `cap`: each part's name cut to so
    // many characters and no call (the head's first line names the one that prints the whole map), none: whole.
    let render = |laid: &Laid,
                  head_len: usize,
                  end_len: usize,
                  cap: Option<usize>|
     -> (Vec<String>, String) {
        let total: usize = laid.lengths.iter().sum::<usize>() + head_len + end_len;
        let n = segments.len() + 2;
        let mut lines = vec![match cap {
            None => format!(
                "{START_HEAD}{total} characters in all, {n} parts in order; a harness that shows less cut it, and its last line, the end mark, repeats the {total}: read a part it cut by its call"
            ),
            Some(_) => format!(
                "{START_HEAD}{total} characters in all, {n} parts in order; its last line, the end mark, repeats the {total}; the whole map, each part with its call, is one read at the vault's door{READ_AGAIN}{}",
                laid.map_call
            ),
        }];
        let own = |what: &str| cap.map_or_else(|| what.to_owned(), |most| cut_name(what, most));
        let mut k = 0;
        let mut name = |len: usize, what: &str| {
            k += 1;
            format!("{START_PART}{k}, {len} characters: {what}")
        };
        for (s, what) in laid.words.iter().enumerate() {
            if s == head_at {
                lines.push(name(head_len, &own("this head")));
            }
            lines.push(name(laid.lengths[s], what));
        }
        if head_at == segments.len() {
            lines.push(name(head_len, &own("this head")));
        }
        lines.push(name(end_len, &own("the end mark")));
        (lines, format!("{START_END}{total} characters in all"))
    };
    // The head and the end mark name the whole's length, theirs among it: rendered again until the numbers hold.
    let settle = |cap: Option<usize>| {
        let laid = lay(cap);
        let (mut head_len, mut end_len) = (0, 0);
        let (mut head, mut end) = (Vec::new(), String::new());
        for _ in 0..8 {
            (head, end) = render(&laid, head_len, end_len, cap);
            let (h, e) = (chars_of(&head), end.chars().count() + 1);
            let settled = h == head_len && e == end_len;
            (head_len, end_len) = (h, e);
            if settled {
                break;
            }
        }
        (head_len, end_len, head, end, laid)
    };
    let mut map = Vec::new();
    let (mut head_len, _, mut head, mut end, mut laid) = settle(None);
    let before = chars_of(&laid.before);
    // A long start names its length and parts within its first [`START_HEAD_WITHIN`] characters: shortened to stand
    // there when a cap of the names makes it so; else the head with every call when it stands inside [`START_SHOWN`];
    // else the longest names that stand inside it.
    if separate || before + head_len > START_HEAD_WITHIN {
        const CAPS: [usize; 5] = [80, 48, 24, 12, 0];
        let mut fitted = CAPS
            .iter()
            .map(|&cap| settle(Some(cap)))
            .find(|s| before + s.0 <= START_HEAD_WITHIN);
        if fitted.is_none()
            && let Some(limit) = shown_limit
            && before + head_len > limit
        {
            for cap in CAPS {
                let s = settle(Some(cap));
                let fits = before + s.0 <= limit;
                fitted = Some(s);
                if fits {
                    break;
                }
            }
        }
        if let Some(s) = fitted {
            let end_len;
            (head_len, end_len, head, end, laid) = s;
            // The map is read after the start: what the start has named is bare in it.
            let names = &mut laid.names;
            let calls = segments
                .iter()
                .map(|(_, what, call)| names.part(what, call));
            laid.words = calls.collect();
            map = render(&laid, head_len, end_len, None).0;
        }
    }
    let mut shown = laid.before;
    shown.reserve(laid.after.len() + head.len() + 1);
    shown.extend(head);
    shown.extend(laid.after);
    shown.push(end);
    (shown, map, laid.names)
}

/// THE FIRST START OF A SESSION (row m3-first-start-shows-what-was-carried): the first words of the title a move-in
/// gives each note it carries in for a seat ("carried <its path in the folder>": tools/m3/move_resident_in.sh).
pub const CARRIED: &str = "carried ";
/// The tag of a wake a person set. Kept as a note of kind [`PLAN_KIND`], it says when to wake the person and why, and is
/// no plan of its work.
const WAKE_TAG: &str = "wake";
/// The kind of a seat's carried memory notes (the move-in registers it at the seat's place).
pub const MEMORY_KIND: &str = "memory";
/// How many of the place's newest memory notes a first start lists, the seat's carried ones among them by title.
const MEMORY_LISTED: usize = 64;
/// How many of the person's last kept turns a first start shows, whatever the words.
const FIRST_TURNS: usize = 5;
/// The label the read of the person's newest opened turn is told under, in a start's last request: its opening's
/// `session:` line tells whether this start is its session's first.
const FIRST_SIGN: &str = "first.sign";
/// THE OPENING NAMES WHAT WAS CARRIED (row m3-opening-names-what-was-carried): the label the reads of what was carried
/// are told under in a start's last request, and the first words of the line of a session's first opening that names
/// each carried part the start showed, with its count.
const CARRIED_READ: &str = "carried.read";
pub const CARRIED_SHOWN: &str = "carried and shown at this first start of the session: ";
/// How that line names the handover and the memory notes, and says that a text was not shown, or that a turn which
/// ended had been shown the part before.
const HANDOVER_NAMED: &str = "the handover ";
const MEMORY_NAMED: &str = " memory notes (";
const NOT_SHOWN: &str = "its text not shown";
const SEEN_BEFORE: &str = "seen before, ";

/// THE CARRIED ASKS FROM OUTSIDE THE VAULT (row m3-opening-names-carried-outside-asks; q119): the label of the read, in
/// a first start's last request, of the room's oldest turns, each message cut to [`OUTSIDE_CUT`] bytes: the move of a
/// resident carries an ask to it from one not in the vault, its own letters and its asks to one not in the vault as
/// turns of its room addressed to no one, each turn's first line naming the file, the party and the date
/// (tools/m3/move_resident_in.sh). A first start names their counts, the ONE call that reads them all and the asks to
/// the seat, newest first, in at most [`OUTSIDE_SHOWN`] characters before the recall; nothing is judged open or
/// answered. A room with none: no line.
const OUTSIDE_READ: &str = "outside.read";
/// The first words of the block's first line, and of the part the opening names.
pub const OUTSIDE_HEAD: &str = "- carried from outside the vault at your move (turns of this room addressed to no one; none judged open or answered): ";
const OUTSIDE_NAMED: &str = "carried from outside the vault: ";
/// How many bytes of each message a first start reads of the room's oldest turns: a carried turn's first line whole.
const OUTSIDE_CUT: usize = 400;
/// How many of the room's oldest turns that read gives: one page, the most a room's page holds (the move carries them
/// right after the room is made, so they stand among its first).
const READ_ROOM_ROWS: usize = 256;
/// How many characters the block takes at most (each line and its end counted): what a harness that cuts a start at
/// its first 2,000 still shows, after its head.
const OUTSIDE_SHOWN: usize = 600;
/// The three kinds, by the words the move writes after the file's name: (the phrase, which kind).
const OUTSIDE_KINDS: [(&str, usize); 4] = [
    (", an ask to you from ", 0),
    (", the open asks between you and ", 0),
    (", your letter to ", 1),
    (", your ask to ", 2),
];

/// A turn the move carried from outside the vault: its place in the page, its id, its kind (0: an ask to the seat,
/// 1: a letter of the seat's, 2: an ask of the seat's), its file, its party and its date.
struct Outside {
    at: usize,
    turn: Value,
    kind: usize,
    file: String,
    who: String,
    date: String,
}

/// The turns of a page (oldest first, as [`headed`] gives them) that the move carried from outside the vault.
fn outside_turns(page: &Value) -> Vec<Outside> {
    let mut found = Vec::new();
    for (at, t) in page["turns"].as_array().into_iter().flatten().enumerate() {
        let first = t["messages"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .lines()
            .next()
            .unwrap_or_default();
        if !first.contains(", carried in at the move") {
            continue;
        }
        let Some((phrase, kind)) = OUTSIDE_KINDS.iter().find(|(p, _)| first.contains(p)) else {
            continue;
        };
        let Some((file, rest)) = first.split_once(phrase) else {
            continue;
        };
        let upper = file.to_uppercase();
        let outgoing = *kind == 1 && (upper.starts_with("TO-") || upper.starts_with("ANSWER-"));
        if file.contains(", ") || (!upper.ends_with(".MD") && !outgoing) {
            continue;
        }
        let Some((who, rest)) = rest.split_once(", dated ") else {
            continue;
        };
        let date = rest
            .split_once(", carried in at the move")
            .map_or(rest, |(d, _)| d);
        found.push(Outside {
            at,
            turn: t["turn"].clone(),
            kind: *kind,
            file: file.to_string(),
            who: who.to_string(),
            date: date.to_string(),
        });
    }
    found
}

/// The block a first start shows of the turns carried from outside the vault (none: no line), the part the opening
/// names, and the ONE call that reads them all: the room's turns from the first of them through the last, oldest first.
fn outside_block(room: &str, page: &Value) -> Option<(Vec<String>, String, String)> {
    let found = outside_turns(page);
    let (first, last) = (found.first()?.at, found.last()?.at);
    let turns = page["turns"].as_array()?;
    let after = if first == 0 {
        Value::Null
    } else {
        turns[first - 1]["turn"].clone()
    };
    let rows = last - first + 1;
    let call = format!(
        "talk.read.room {{\"room\":{},\"after\":{after},\"rows\":{rows},\"order\":\"OldestFirst\"}}",
        json!(room)
    );
    // A file carried in pieces is one ask, one letter: counted by its file.
    let mut files: Vec<(&str, usize)> = Vec::new();
    for o in &found {
        if !files.iter().any(|(f, k)| *f == o.file && *k == o.kind) {
            files.push((&o.file, o.kind));
        }
    }
    let n = |k: usize| files.iter().filter(|(_, kind)| *kind == k).count();
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let counts = format!(
        "{}, {}, {}",
        plural(n(0), "ask to you", "asks to you"),
        plural(n(1), "letter of yours", "letters of yours"),
        plural(n(2), "ask of yours", "asks of yours")
    );
    let between = rows - found.len();
    let others = if between == 0 {
        String::new()
    } else {
        format!(" (it gives {between} other turns between them too)")
    };
    let mut lines = vec![view::line(format!(
        "{OUTSIDE_HEAD}{counts}; all {} turns by ONE call{others}: {}",
        found.len(),
        view::call(&*call)
    ))];
    // The asks to the seat, newest first by their date (of one date, the later carried first), each by file, party
    // and date, while the block holds; the last line then says how many more the call reads.
    let mut asks: Vec<&Outside> = Vec::new();
    for o in found.iter().rev() {
        if o.kind == 0 && !asks.iter().any(|a| a.file == o.file) {
            asks.push(o);
        }
    }
    asks.sort_by(|a, b| {
        b.date
            .get(..10)
            .unwrap_or(&b.date)
            .cmp(a.date.get(..10).unwrap_or(&a.date))
            .then(b.at.cmp(&a.at))
    });
    let ask_line = |o: &Outside| {
        format!(
            "  - ask to you: {}, from {}, dated {}",
            one_line(&o.file, 120),
            one_line(&o.who, 60),
            one_line(&o.date, 40)
        )
    };
    let more_line = |more: usize| {
        format!(
            "  - and {more} more {} to you, which that call reads",
            if more == 1 { "ask" } else { "asks" }
        )
    };
    for (i, o) in asks.iter().enumerate() {
        let line = ask_line(o);
        let left = asks.len() - i - 1;
        let room_for_more = if left > 0 {
            more_line(left).chars().count() + 1
        } else {
            0
        };
        let used = view::Opening::default().chars(&lines);
        if used + line.chars().count() + 1 + room_for_more > OUTSIDE_SHOWN {
            lines.push(more_line(asks.len() - i));
            break;
        }
        lines.push(line);
    }
    Some((lines, format!("{OUTSIDE_NAMED}{counts}"), call))
}

/// The person's last Complete turns of the page (`turns`, newest first) a first start reads whole and shows: those the
/// recall does not show already, in a room. The start passes them only when a handover was carried for the person (a
/// seat moved in) or when it names no query (row door-start-no-query-shows-old-turns); a fresh session of a seat with
/// nothing carried whose start names words recalls by them alone (row replay-start-no-match-shows-no-old-turns;
/// TEAM3-09: a start whose words match nothing shows no earlier turn and reads none whole).
fn carried_turns(room: Option<&str>, turns: &[Value], recalled: &[String]) -> Vec<Value> {
    turns
        .iter()
        .filter(|t| room.is_some() && !recalled.contains(&format!("turn {}", text_of(&t["turn"]))))
        .cloned()
        .collect()
}

/// The newest handover carried for a person (its own newest plan titled [`CARRIED`]), as a first start gives it (row
/// start-omits-carried-handover-under-plan). Only [`Handover::Whole`] has a text to read and to show, so a start can do
/// neither with a handover that a newer plan of the person's own stands over, or that the person has seen.
enum Handover {
    /// The person has written no plan of its own since: the text, whole.
    Whole(Value),
    /// It has: ONE line, the note's id and title and the call that reads it.
    Named(Value),
    /// It has not, and a turn whose start showed the text whole has ended (row
    /// a-fresh-session-start-shows-carried-parts-until-seen): the person's newest plan as any other is shown, where it
    /// is that; else ONE line.
    Seen(Value),
}

impl Handover {
    /// The handover among the person's own plans, newest first. A wake it set since (tagged [`WAKE_TAG`]) is no plan of
    /// its own: a person that has only set one is still shown the handover whole.
    fn of(plans: &[Value]) -> Option<Handover> {
        let at = plans
            .iter()
            .position(|p| p["title"].as_str().is_some_and(|t| t.starts_with(CARRIED)))?;
        let wake = |p: &Value| {
            p["tags"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|t| t == WAKE_TAG))
        };
        let note = plans[at].clone();
        Some(if plans[..at].iter().all(wake) {
            Handover::Whole(note)
        } else {
            Handover::Named(note)
        })
    }

    /// The same once it is known what the person has seen.
    fn after(self, seen: &carried::Seen) -> Handover {
        match self {
            Handover::Whole(note) if seen.handover(&note) => Handover::Seen(note),
            other => other,
        }
    }

    fn note(&self) -> &Value {
        match self {
            Handover::Whole(note) | Handover::Named(note) | Handover::Seen(note) => note,
        }
    }

    /// The key of its unit in a frame, whole or as the one line.
    fn key(&self) -> String {
        format!("handover:{}", text_of(&self.note()["note"]))
    }

    /// The note whose text a first start reads and shows; none when it gives the one line.
    fn text(&self) -> Option<&Value> {
        match self {
            Handover::Whole(note) => Some(note),
            Handover::Named(_) | Handover::Seen(_) => None,
        }
    }

    /// The ONE line in place of the text, and how the opening names it: none where the text is shown, whole or as that of
    /// the `plan` the start shows.
    fn in_one_line(&self, plan: Option<&Value>) -> Option<(Part, String)> {
        match self {
            Handover::Named(note) => Some(Self::line(note)),
            Handover::Seen(note) if plan != Some(note) => {
                Some(Self::line_for(note, "you have seen it whole", SEEN_BEFORE))
            }
            Handover::Whole(_) | Handover::Seen(_) => None,
        }
    }

    /// How the opening names a handover the person has seen whose text the start shows as that of its newest `plan`.
    fn as_plan(&self, plan: Option<&Value>) -> Option<String> {
        match self {
            Handover::Seen(note) if plan == Some(note) => Some(format!(
                "{HANDOVER_NAMED}\"{}\" (note {}, {SEEN_BEFORE}its text as your newest plan)",
                one_line(&text_of(&note["title"]), 200),
                text_of(&note["note"])
            )),
            _ => None,
        }
    }

    /// The ONE line of a handover whose text is not shown, as a part of the start, and how the opening names it: never
    /// as lines that were shown. The line ends with the part's own call, the read [`Part::document`] names, as it is run.
    fn line(note: &Value) -> (Part, String) {
        Self::line_for(note, "you have a newer plan of your own", "")
    }

    /// The same, where `why` is why the text is not shown.
    fn line_for(note: &Value, why: &str, before: &str) -> (Part, String) {
        let id = text_of(&note["note"]);
        let title = one_line(&text_of(&note["title"]), 200);
        let verb = "memory.read_document_at";
        let args = format!(
            "{{\"document\":{{\"entity\":{},\"fork\":null}},\"at\":null}}",
            note["note"]
        );
        let line = view::line(format!(
            "- note {}: \"{title}\" (the handover carried for you; {why}, so its text is not shown); read it whole: {}",
            view::titled(&*id, &title),
            view::call(format!("{verb} {args}"))
        ));
        let name = view::line(format!(
            "the one line of the handover carried for you, note {}",
            view::thing(&*id)
        ));
        let part = Part::of(&line, 1, name, verb, &args, None);
        let named = format!(
            "{HANDOVER_NAMED}\"{title}\" (note {id}, {before}one line with the call that reads it, {NOT_SHOWN})"
        );
        (part, named)
    }
}

/// The arguments of `notes.list` that give the place's newest memory notes, a person's carried ones among them.
fn memory_args() -> String {
    format!(
        "{{\"kind\":{},\"tag\":null,\"about\":null,\"count\":{MEMORY_LISTED}}}",
        json!(MEMORY_KIND)
    )
}

/// The reads of what was carried, in their order: the place's newest memory notes, the handover's text (when there is
/// one to show) and each of `turns` whole.
fn carried_calls(
    room: Option<&str>,
    handover: Option<&Handover>,
    turns: &[Value],
) -> Vec<(&'static str, String)> {
    let mut calls: Vec<(&str, String)> = vec![("notes.list", memory_args())];
    if let Some(note) = handover.and_then(Handover::text) {
        calls.push(("memory.read_document_at", format!("{{\"document\":{{\"entity\":{},\"fork\":null}},\"at\":null,\"offset\":0,\"count\":{DIRECTION_SHOWN}}}", note["note"])));
    }
    let room_id = room.unwrap_or_default();
    calls.extend(
        turns
            .iter()
            .map(|t| (READ_TURN, turn_args(room_id, &t["turn"]))),
    );
    calls
}

/// How many of the turn's words are looked up.
const WORDS: usize = 16;
/// The kind of note that holds a person's plan: the notes pack's own kind, as a company registers it.
pub const PLAN_KIND: &str = "plan";
/// The tag of a project's own plan (with the project's name as its other tag): hook start names each, a line a project.
pub const PROJECT_TAG: &str = "project";
/// How many of the place's newest plans a start reads to find the person's own: one bounded read.
const PLANS: usize = 16;
/// How many characters of the plan's text a start shows (its whitespace made single spaces; `...` when more follows).
/// Row t24-start-hook-plan-bytes: the start reads only that much of the text, one character more (a slice of
/// `memory.read_document_at`), and reads on only while the text's whitespace leaves fewer to show.
const PLAN_SHOWN: usize = 1200;
/// The kinds of note whose newest, of the person's own, follow the plan in every recall whatever the words: where the
/// person stands (its last decision, its last result, its last research).
pub const NEWEST_KINDS: [&str; 3] = ["decision", "result", "research"];
/// Two found notes whose scores differ by less than this share of the higher are of near rank: the newer comes first.
const NEAR_RANK: f64 = 0.25;
/// How many of the room's newest turns a start reads: one page, never the whole room. It reads them as headers
/// (row t2-17-start-transfers-what-it-shows): each message's first line and its length, no body; it reads whole only
/// the turns it may show.
const ROOM_TURNS: usize = 64;

/// The turns of the first page an end reads to find the turn its start opened (the room's newest as a rule).
const ROOM_TURNS_FIRST: usize = 8;
/// How many bytes of each message of a turn the start may show a start reads to score the turn by the words (row
/// t3-09-recall-no-match): the turns are scored on a page cut to this many bytes a message, and a turn is read whole
/// only when its cut text holds one of the words (a turn shorter than this is scored whole on the page). A start whose
/// words no turn holds moves no turn's body past these bytes, however long the room's turns are.
const SCORE_BYTES: usize = 4096;

const SMALL_WORDS: &[&str] = &[
    "a", "i", "am", "an", "as", "at", "be", "by", "do", "go", "he", "if", "in", "is", "it", "me",
    "my", "no", "of", "on", "or", "so", "to", "up", "us", "we", "the", "and", "for", "are", "but",
    "not", "you", "all", "any", "can", "had", "her", "was", "one", "our", "out", "has", "his",
    "how", "its", "may", "new", "now", "old", "see", "two", "way", "who", "did", "get", "let",
    "say", "she", "too", "use", "that", "this", "with", "from", "what", "when", "where", "which",
    "will", "would", "there", "their", "them", "then", "than", "they", "have", "been", "were",
    "into", "your", "about", "some", "just", "like", "does", "done", "said", "asked", "should",
    "could", "also", "only", "here", "these", "those", "please",
];

/// One person a hook turn addresses. Serialize the explicit variants directly as Talk's
/// `Addressed` input; the text of the post is never a source of recipients.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
enum AddressedRef {
    Person(String),
    Handle(String),
}

impl AddressedRef {
    fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if trimmed.starts_with('{')
            && let Ok(val) = serde_json::from_str::<Value>(trimmed)
        {
            if let Some(id) = val.get("Person").and_then(Value::as_str)
                && !id.trim().is_empty()
            {
                return Some(Self::Person(id.trim().to_string()));
            }
            if let Some(handle) = val.get("Handle").and_then(Value::as_str)
                && !handle.trim().is_empty()
            {
                return Some(Self::Handle(handle.trim().to_string()));
            }
        }
        let token = trimmed.trim_matches('"').trim();
        if token.is_empty() {
            return None;
        }
        if serde_json::from_value::<core_base::fingerprint::Id>(json!(token)).is_ok() {
            Some(Self::Person(token.to_string()))
        } else {
            Some(Self::Handle(token.to_string()))
        }
    }

    fn parse_env(raw: &str) -> Vec<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        if trimmed.starts_with('[')
            && let Ok(items) = serde_json::from_str::<Vec<Value>>(trimmed)
        {
            return items
                .into_iter()
                .filter_map(|item| match item {
                    Value::String(s) => Self::parse(&s),
                    Value::Object(_) => Self::parse(&item.to_string()),
                    _ => None,
                })
                .collect();
        }
        trimmed.split(',').filter_map(Self::parse).collect()
    }

    /// Whether this names ONE person who is in the room now, by the room's `roster`
    /// (`scope.read_roster`) and the rule a post is judged by: an id, or a handle, less its `@`,
    /// that one of them is shown by, or that none is shown by and one has as an alias.
    fn names_one_of(&self, roster: &Value) -> bool {
        let listed = |field: &str| roster[field].as_array().into_iter().flatten();
        let in_now: Vec<&Value> = listed("members").filter(|m| m["in_now"] == true).collect();
        match self {
            Self::Person(id) => in_now.iter().any(|m| m["who"] == *id),
            Self::Handle(typed) => {
                let handle = typed.strip_prefix('@').unwrap_or(typed);
                let shown = in_now.iter().filter(|m| m["label"] == handle).count();
                let known = listed("aliases")
                    .filter(|alias| alias[1] == handle)
                    .filter(|alias| in_now.iter().any(|m| m["who"] == alias[0]))
                    .count();
                shown == 1 || (shown == 0 && known == 1)
            }
        }
    }
}

/// The explicit turn placing told to a hook start or end: thread anchor, answered message, and
/// addressed people. When empty, the hook places its turn on the trunk exactly as before.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct HookPlacing {
    thread: Option<String>,
    answers: Option<String>,
    addressed: Vec<AddressedRef>,
}

impl HookPlacing {
    fn is_explicit(&self) -> bool {
        self.thread.is_some() || self.answers.is_some() || !self.addressed.is_empty()
    }

    fn thread(&self) -> Option<&str> {
        self.thread.as_deref()
    }

    fn answers(&self) -> Option<&str> {
        self.answers.as_deref()
    }

    fn addressed(&self) -> &[AddressedRef] {
        &self.addressed
    }

    fn new_turn<'a>(&'a self, thread: Option<&'a str>, head: &'a Value) -> PostPlace<'a> {
        let answers = self.answers();
        let addressed = self.addressed();
        match thread {
            Some(thread) => PostPlace::NewInThread {
                thread,
                after: head.as_str().filter(|s| !s.is_empty()).unwrap_or(thread),
                answers,
                addressed,
            },
            None => PostPlace::NewOnTrunk {
                head,
                answers,
                addressed,
            },
        }
    }
}

fn trim_id_opt(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
}

/// A start keeps its provisional deadline until recall answers, and its lifecycle
/// arguments until recovery ends. Other events have neither.
struct StartWindow {
    deadline: Option<Deadline>,
    observed_host_moments: RefCell<Option<BTreeSet<String>>>,
    goes_on: bool,
    is_compact: bool,
    moment_args: Value,
    fired: bool,
}

impl StartWindow {
    fn fire(&self, hook: &Hook, phase: &str) {
        let observed = self.observed_host_moments.borrow();
        let Some(active) = observed.as_ref().filter(|set| !set.is_empty()) else {
            return;
        };
        let fire = |moment: &str| {
            if active.contains(&format!("{moment}:{phase}")) {
                hook.fire_host_moment(moment, phase, self.moment_args.clone());
            }
        };
        if self.is_compact {
            fire("compact");
        } else if !self.goes_on {
            fire("session_open");
        }
        fire("turn_generate");
    }

    fn observe(&mut self, hook: &Hook, moments: Vec<String>) {
        self.observed_host_moments
            .replace(Some(moments.into_iter().collect()));
        if !self.fired {
            self.fired = true;
            self.fire(hook, "before");
        }
    }
}

struct Hook {
    started: Instant,
    count_set: bool,
    initial_limit: RefCell<Option<StartWindow>>,
    /// The start's limit for log recovery, so a slow second read cannot shorten it.
    known_deadline: std::cell::Cell<Option<Duration>>,
    notice: RefCell<Option<String>>,
    /// Whether the path to the door went silent under the last call.
    silent: std::cell::Cell<bool>,
    door: PathBuf,
    key: Option<OwnKey>,
    /// The key folder, where `call` noted the notes each session of the key wrote.
    folder: Option<PathBuf>,
    place: Option<String>,
    room: Option<String>,
    placing: HookPlacing,
    /// The place where the lane's rows stand: a start shows the tasks given to the person there.
    table: Option<String>,
    /// What a start shows of the earlier work on each task given to the person ([`HANDOFF_VAR`]).
    handoff: Handoff,
    /// The harness's working directory as the hook's input names it (`cwd`): where a start keeps the files of the
    /// turns it shows ([`attachments`]).
    cwd: Option<PathBuf>,
    /// The file parts of the turns this start read, and the lines of those it fetched ([`attachments`]).
    attachments: RefCell<attachments::Attachments>,
}

/// `hook <event> ...`, with the key folder `--as` named before it (or `ONEIRON_AS`).
pub fn main(as_folder: Option<&str>, event: &str, rest: &[&str]) -> ExitCode {
    let started = Instant::now();
    let initial_limit = (event == "start")
        .then(|| Deadline::enter(started + Duration::from_millis(stream::DEFAULT_MS)));
    let (mut query, mut place, mut room, mut count) = (
        None,
        std::env::var(PLACE_VAR).ok(),
        std::env::var(ROOM_VAR).ok(),
        None::<usize>,
    );
    let mut thread = std::env::var(THREAD_VAR).ok();
    let mut answers = std::env::var(ANSWERS_VAR).ok();
    let mut addressed_flags: Vec<String> = Vec::new();
    let mut session = None;
    let mut reason = None::<String>;
    let (mut harness_pid, mut mark_scope) = (None::<String>, None::<String>);
    let (mut compact, mut goes_on, mut host_ended) = (false, false, false);
    let mut table = std::env::var(TABLE_VAR).ok();
    let mut flags = rest;
    while let Some(flag) = flags.first() {
        // The two flags that take no value.
        if *flag == "--goes-on" && event == "start" {
            goes_on = true;
            flags = &flags[1..];
            continue;
        }
        if *flag == HOST_ENDED && event == "end" {
            host_ended = true;
            flags = &flags[1..];
            continue;
        }
        let (pair, others) = flags.split_at(flags.len().min(2));
        flags = others;
        match pair {
            ["--query", words] => query = Some(words.to_string()),
            ["--cause", "compact"] if event == "start" => compact = true,
            ["--place", at] => place = Some(at.to_string()),
            ["--room", id] => room = Some(id.to_string()),
            ["--thread", id] if matches!(event, "start" | "end") => thread = Some(id.to_string()),
            ["--answers", id] if matches!(event, "start" | "end") => {
                answers = Some(id.to_string());
            }
            ["--addressed", who] if matches!(event, "start" | "end") => {
                addressed_flags.push(who.to_string());
            }
            ["--session", id] => session = Some(id.to_string()),
            ["--reason", text] if event == "wake" => reason = Some(text.to_string()),
            ["--harness-pid", pid] if event == "start" => harness_pid = Some(pid.to_string()),
            ["--mark-scope", word] if event == "start" && is_scope(word) => {
                mark_scope = Some(word.to_string());
            }
            ["--table", at] => table = Some(at.to_string()),
            ["--count", n] => match n.parse() {
                Ok(n) => count = Some(n),
                Err(_) => return usage(),
            },
            _ => return usage(),
        }
    }
    if event == "start" {
        // Before any mark is written: what this start's marks name as its harness and its scope.
        let _ = MARK_NAMING.set(MarkNaming::named(
            harness_pid.as_deref(),
            mark_scope.as_deref(),
        ));
    }
    let folder = as_folder.map(PathBuf::from).or_else(|| {
        std::env::var_os(AS_VAR)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
    });
    let env_session = || std::env::var(SESSION_VAR).ok();
    if event == "compact" {
        let id = session
            .or_else(|| {
                let raw = read_stdin().ok()?;
                match unframe(&raw) {
                    Unframed::Carried(body) | Unframed::Raw(body) => session_of_input(body),
                    Unframed::Damaged(_) => None,
                }
            })
            .or_else(env_session);
        let place_opt = place.filter(|p| !p.trim().is_empty());
        let door_at = door::found_door();
        let key = folder.as_deref().and_then(|f| OwnKey::open(f).ok());
        let args = json!({ "session": id });
        let door_live = match door_at.as_deref() {
            Some(at) => send_host_moment(
                at,
                key.as_ref(),
                place_opt.as_deref(),
                "compact",
                "before",
                args.clone(),
            )
            .is_ok(),
            None => false,
        };
        standing::epoch(folder.as_deref(), id.as_deref(), true);
        if door_live && let Some(at) = door_at.as_deref() {
            let _ = send_host_moment(
                at,
                key.as_ref(),
                place_opt.as_deref(),
                "compact",
                "after",
                args,
            );
        }
        return ExitCode::SUCCESS;
    }
    let place = place.filter(|p| !p.trim().is_empty());
    let table = table.filter(|p| !p.trim().is_empty());
    if let Some(p) = &table
        && serde_json::from_str::<&serde_json::value::RawValue>(p).is_err()
    {
        return said("the table's place is no JSON (it is what `id` prints)");
    }
    let room = trim_id_opt(room);
    let addressed = if !addressed_flags.is_empty() {
        addressed_flags
            .iter()
            .filter_map(|s| AddressedRef::parse(s))
            .collect()
    } else {
        std::env::var(ADDRESSED_VAR)
            .ok()
            .map(|raw| AddressedRef::parse_env(&raw))
            .unwrap_or_default()
    };
    let placing = HookPlacing {
        thread: trim_id_opt(thread),
        answers: trim_id_opt(answers),
        addressed,
    };
    if let Some(p) = &place
        && serde_json::from_str::<&serde_json::value::RawValue>(p).is_err()
    {
        return said("the place is no JSON (it is what `id` prints)");
    }
    let Some(at) = door::found_door() else {
        return said(&format!(
            "no door: set {} to the door's socket",
            door::DOOR_VAR
        ));
    };
    let key = match folder.as_deref().map(OwnKey::open) {
        None => None,
        Some(Ok(key)) => Some(key),
        Some(Err(e)) => return said(&e),
    };
    let mut hook = Hook {
        started,
        count_set: count.is_some(),
        initial_limit: RefCell::new(None),
        known_deadline: std::cell::Cell::new(None),
        notice: RefCell::new(None),
        silent: Default::default(),
        door: at,
        key,
        folder,
        place,
        room,
        placing,
        table,
        handoff: Handoff::named(std::env::var(HANDOFF_VAR).ok().as_deref()).unwrap_or_default(),
        cwd: None,
        attachments: RefCell::default(),
    };
    match event {
        "start" => {
            let asked = std::env::var(REPLY_VIEW_VAR).ok();
            let full = asked.is_some_and(|word| FULL_VIEWS.contains(&word.as_str()));
            view::open((!full).then_some("model"));
            let input = if query.is_none() {
                match start_stdin() {
                    Ok(input) => input,
                    Err(why) => return said(&format!("{why}: nothing read")),
                }
            } else {
                String::new()
            };
            hook.cwd = cwd_of_input(&input);
            let focus = std::env::var(FOCUS_VAR).ok();
            let focus = focus.filter(|focus| query.is_none() && !words_of(focus).is_empty());
            FOCUS.set(focus);
            // How long the transcript is now, before anything is asked: what follows is this start's turn.
            let transcript = Transcript::of(&input);
            let words = query.unwrap_or_else(|| words_of_input(&input));
            let id = session
                .or_else(|| session_of_input(&input))
                .or_else(env_session);
            // Where the session's log lies is marked before the door is asked anything.
            let logged = live_import::opening(&hook, &input, id.as_deref());
            // Rotate before joining an MCP opening: that turn cannot acknowledge this epoch.
            let is_compact = compact || standing::compact_event(&input);
            let epoch = standing::epoch(hook.folder.as_deref(), id.as_deref(), is_compact);
            let session = session_named(id.clone());
            let count = count.unwrap_or_else(|| start_blocks::Values::shipped().count());
            let session = session.as_deref();
            let log = transcript.as_ref();
            let goes_on = goes_on || standing::goes_on_event(&input);
            let moment_args = json!({
                "session": id,
                "room": hook.room,
                "goes_on": goes_on,
                "compact": is_compact,
            });
            hook.initial_limit.replace(Some(StartWindow {
                deadline: initial_limit,
                observed_host_moments: RefCell::new(None),
                goes_on,
                is_compact,
                moment_args,
                fired: false,
            }));
            let started = resumed::run_start(&hook, &words, count, session, epoch, log, goes_on);
            live_import::recover(&hook, logged.as_deref(), live_import::from_kit(&input));
            hook.finish_start_moments(&words);
            started
        }
        "end" => {
            let raw = match read_stdin() {
                Ok(raw) => raw,
                Err(why) => return said(&format!("{why}: nothing kept")),
            };
            let mut handed = Handed::of(&raw);
            if let Some(why) = handed.rejected {
                return said(&format!("{why}: nothing kept"));
            }
            handed.by_host = host_ended;
            let id = session
                .or_else(|| handed.session.clone())
                .or_else(env_session);
            let closing = resumed::is_killed_closing(&handed);
            let session = session_named(id.clone());
            hook.goes_where_it_died(&handed, session.as_deref());
            handed.log.begin(&hook, id.as_deref(), closing);
            handed.said_since_its_first_ask(&hook, session.as_deref());
            handed.said_until_it_died(hook.folder.as_deref(), session.as_deref());
            let ended = resumed::run_end(&hook, &handed, session.as_deref());
            handed.log.settle(&hook);
            hook.fire_host_moment(
                "session_close",
                "after",
                json!({
                    "session": id,
                    "room": hook.room,
                    "closing": closing,
                    "by_host": handed.by_host,
                }),
            );
            ended
        }
        "wake" => {
            let id = session.or_else(env_session);
            let args = json!({
                "session": id,
                "room": hook.room,
                "reason": reason,
            });
            if let Some(before) = hook.fire_host_moment("wake", "before", args.clone()) {
                if let Some(skipped) = before.get("skipped").and_then(Value::as_str) {
                    println!("skipped: {skipped}");
                    return ExitCode::from(2);
                }
                if let Some(notes) = before.get("notes").and_then(Value::as_array) {
                    for note in notes {
                        if let Some(text) = note.get("note").and_then(Value::as_str) {
                            println!("{text}");
                        }
                    }
                }
            }
            if let Some(after) = hook.fire_host_moment("wake", "after", args)
                && let Some(notes) = after.get("notes").and_then(Value::as_array)
            {
                for note in notes {
                    if let Some(text) = note.get("note").and_then(Value::as_str) {
                        println!("{text}");
                    }
                }
            }
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}

fn send_host_moment(
    door_at: &std::path::Path,
    key: Option<&OwnKey>,
    place: Option<&str>,
    moment: &str,
    phase: &str,
    args: Value,
) -> std::io::Result<Option<Value>> {
    let mut obj = serde_json::Map::new();
    obj.insert("moment".into(), Value::String(moment.to_owned()));
    obj.insert("phase".into(), Value::String(phase.to_owned()));
    obj.insert("args".into(), args);
    if let Some(p) = place
        && let Ok(parsed) = serde_json::from_str::<Value>(p)
    {
        obj.insert("place".into(), parsed);
    }
    if let Some(key) = key {
        let proofs = door::fresh_proofs_as(door_at, key, 1)?;
        let Some((call_name, proof)) = proofs.into_iter().next() else {
            return Ok(None);
        };
        obj.insert("call".into(), Value::String(call_name));
        obj.insert("as".into(), proof);
    }
    let payload = Value::Object(obj).to_string();
    let answer = door::ask_raw(door_at, "host_moment", &payload)?;
    if answer.get("error").is_some() {
        return Ok(None);
    }
    let Some(result) = answer.get("result").cloned() else {
        return Ok(None);
    };
    // Guard against TestDoor returning a dummy challenge object for unknown methods.
    if result.get("challenge").is_some() && result.get("receipt").is_none() {
        return Ok(None);
    }
    Ok(Some(result))
}

fn usage() -> ExitCode {
    eprintln!(
        "usage: [--as <folder>] hook start [--query <words>] [--cause compact] [--place <json>] \
         [--room <id>] [--thread <id>] [--answers <id>] [--addressed <person>] [--count <n>] \
         [--session <id>] [--goes-on] [--table <json>] [--harness-pid <pid>[/<start time>]] \
         [--mark-scope <word>] | \
         [--as <folder>] hook compact [--session <id>] | \
         [--as <folder>] hook end [--place <json>] [--room <id>] [--thread <id>] \
         [--answers <id>] [--addressed <person>] [--session <id>] [--host-ended] < turn | \
         [--as <folder>] hook wake [--session <id>] [--place <json>] [--room <id>] \
         [--reason <text>]"
    );
    ExitCode::from(1)
}

/// The file of a key folder that holds the notes a session of the key wrote.
fn session_file(folder: &std::path::Path, session: &str) -> PathBuf {
    folder
        .join(SESSIONS)
        .join(core_base::hex::encode(session.as_bytes()))
}

/// After a call at the door made with a key folder in a harness session (`ONEIRON_SESSION`): the note it wrote
/// (`notes.create`'s `output.note`) or the document it revised in place (`memory.edit_document`'s top-level
/// `entity`), when it was done, is noted in the folder under that session, so that an end of another session of the
/// key does not book it. A read (`memory.read_document_at`'s `document.entity`, any other read) is no write and is
/// not noted (row t2-11-session-edits-counted-true). Nothing is said when it cannot be noted: the call stands as the
/// door answered it.
pub fn note_session_write(
    folder: &std::path::Path,
    verb: &str,
    args: Option<&str>,
    answer: &Value,
) {
    let Some(session) = session_named(std::env::var(SESSION_VAR).ok()) else {
        return;
    };
    note_write_of(folder, &session, verb, args, answer);
}

/// The MCP server's note of a write (row t06-kit-names-session): under `ONEIRON_SESSION` when its launcher gave one,
/// else under the session whose turn is open in the key folder and whose start shares the server's nearest process
/// ([`open_session`]): a harness starts its server from the kit's config, which names no session, and runs its hooks,
/// which do; the harness's own process is the nearest that the server and that session's start share.
pub fn note_server_write(folder: &std::path::Path, verb: &str, args: Option<&str>, answer: &Value) {
    let Some(session) =
        session_named(std::env::var(SESSION_VAR).ok()).or_else(|| open_session(folder))
    else {
        return;
    };
    note_write_of(folder, &session, verb, args, answer);
}

/// The file of a key folder that marks a session's turn as open.
fn open_file(folder: &std::path::Path, session: &str) -> PathBuf {
    folder
        .join(OPEN_TURNS)
        .join(core_base::hex::encode(session.as_bytes()))
}

/// A start of `session` marks its turn open in the key folder: the session, the moment (nanoseconds since the epoch)
/// and the start's processes ([`lineage`]). Nothing is said when it cannot be marked.
fn mark_open(folder: &std::path::Path, session: &str) {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let _ = std::fs::create_dir_all(folder.join(OPEN_TURNS));
    let file = open_file(folder, session);
    let staged = file.with_extension(format!("{}.part", std::process::id()));
    // the machine line last (row m3-killed-start-is-closed-at-the-next): a later start of the seat tells by it whether
    // the start's processes can be looked at from where it runs
    // and a hook's start names its harness after it (row m3-killed-hook-start-is-closed-at-next): a later start of the
    // seat tells by it whether the harness still lives
    let processes = lineage();
    let harness = harness_lines(session, &processes);
    let made = format!(
        "{session}\n{at}\n{}\n{MACHINE}{}\n{harness}",
        processes.join("\n"),
        this_machine()
    );
    if std::fs::write(&staged, made).is_ok() && std::fs::rename(&staged, &file).is_err() {
        let _ = std::fs::remove_file(&staged);
    }
}

/// An end of `session` takes its turn's mark away.
fn mark_closed(folder: &std::path::Path, session: &str) {
    let _ = std::fs::remove_file(open_file(folder, session));
}

/// THE ROOM OF AN OPEN TURN (row m3-door-start-joins-the-seats-open-turn): the first words of a mark's line that names
/// the room its start opened its turn in, written once the turn is posted there. A door told that room
/// (`ONEIRON_ROOM`) joins that turn, and a hook start told it takes a door's turn there, whatever the processes' kinship.
const ROOM_LINE: &str = "room ";

/// The first words of a hook start's mark's line that names the door's start whose turn the hook took as its own
/// session's (row m3-door-start-joins-the-seats-open-turn): its end goes on with that turn.
const TOOK: &str = "took ";

/// One line more under the open mark of `session`, once; nothing when the mark is gone or it cannot be written.
fn mark_line(folder: &std::path::Path, session: &str, line: &str) {
    use std::io::Write;
    let file = open_file(folder, session);
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    if text.lines().any(|l| l.trim() == line) {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&file) {
        let _ = f.write_all(format!("{line}\n").as_bytes());
    }
}

/// The room a mark's text says its start opened its turn in ([`ROOM_LINE`]), trimmed.
fn mark_room(text: &str) -> Option<&str> {
    text.lines()
        .find_map(|l| l.trim().strip_prefix(ROOM_LINE))
        .map(|r| r.trim().trim_matches('"'))
        .filter(|r| !r.is_empty())
}

/// Whether a mark's text says its start opened its turn in `room`.
fn open_in_room(text: &str, room: &str) -> bool {
    let room = room.trim().trim_matches('"');
    !room.is_empty()
        && text
            .lines()
            .any(|l| l.trim().strip_prefix(ROOM_LINE) == Some(room))
}

/// Whether the turn of `session` (a door's own start) still stands open in the key folder: the mark is there. A hook
/// start that took the door's turn as its session's took its mark away, and the door's server then ends no turn.
pub fn still_open(folder: &std::path::Path, session: &str) -> bool {
    open_file(folder, session).exists()
}

/// The door's starts whose turns an end's session took as its own at its start (row
/// m3-door-start-joins-the-seats-open-turn): the [`TOOK`] lines of its mark; with no session, of the marks of the
/// session-less starts of its asks.
fn doors_taken(
    folder: &std::path::Path,
    session: Option<&str>,
    asked: Option<&str>,
) -> Vec<String> {
    let took = |text: &str| -> Vec<String> {
        text.lines()
            .filter_map(|l| l.trim().strip_prefix(TOOK))
            .map(str::to_string)
            .collect()
    };
    if let Some(session) = session {
        // THE CLOSING END (row hole-closure-finds-the-door-turn-it-took): a later start that closes this session's
        // killed start took its mark first ([`close_killed_starts`]: <mark>.<pid>.closing); the took lines are read there
        let file = open_file(folder, session);
        return std::fs::read_to_string(&file)
            .ok()
            .or_else(|| closing_text(&file))
            .map(|t| took(&t))
            .unwrap_or_default();
    }
    let Some(digest) = asked.map(|a| format!("{HOOK_SESSION}{}-", asks_digest(a))) else {
        return Vec::new();
    };
    let Ok(files) = std::fs::read_dir(folder.join(OPEN_TURNS)) else {
        return Vec::new();
    };
    files
        .flatten()
        .filter(|f| f.path().extension().is_none())
        .filter_map(|f| std::fs::read_to_string(f.path()).ok())
        .filter(|t| {
            t.lines()
                .next()
                .is_some_and(|s| s.trim().starts_with(&digest))
        })
        .flat_map(|t| took(&t))
        .collect()
}

/// The text of the mark `file` as a closing start took it ([`close_killed_starts`] renames it `<file>.<pid>.closing`).
fn closing_text(file: &std::path::Path) -> Option<String> {
    let name = format!("{}.", file.file_name()?.to_str()?);
    std::fs::read_dir(file.parent()?)
        .ok()?
        .flatten()
        .find_map(|f| {
            let other = f.file_name().into_string().ok()?;
            other
                .strip_prefix(&name)?
                .ends_with(".closing")
                .then(|| std::fs::read_to_string(f.path()).ok())?
        })
}

/// THE OPENING NAMES WHAT WAS CARRIED (row m3-opening-names-what-was-carried): the file of a key folder that names the
/// rooms where `session` opened a turn at a start, one room a line.
fn opened_file(folder: &std::path::Path, session: &str) -> PathBuf {
    folder
        .join(SESSIONS_OPENED)
        .join(core_base::hex::encode(session.as_bytes()))
}

/// Whether the key folder holds that `session` opened a turn in `room` at a start before.
fn opened_before(folder: &std::path::Path, session: &str, room: &str) -> bool {
    std::fs::read_to_string(opened_file(folder, session))
        .is_ok_and(|text| text.lines().any(|l| l.trim() == room))
}

/// A start of `session` that opened its turn in `room` notes so in the key folder. Nothing is said when it cannot.
fn mark_opened(folder: &std::path::Path, session: &str, room: &str) {
    use std::io::Write;
    if opened_before(folder, session, room) {
        return;
    }
    let _ = std::fs::create_dir_all(folder.join(SESSIONS_OPENED));
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(opened_file(folder, session))
    {
        let _ = file.write_all(format!("{room}\n").as_bytes());
    }
}

/// The session a write with no session of its own is noted under: of the turns marked open in the key folder, the one
/// whose start shares the nearest of this process's ancestors (the harness that started both), and of those that share
/// the same, the newest; none when no turn is open.
fn open_session(folder: &std::path::Path) -> Option<String> {
    let files = std::fs::read_dir(folder.join(OPEN_TURNS)).ok()?;
    let mine = lineage();
    let mut best: Option<(usize, u128, String)> = None;
    for file in files.flatten() {
        if file.path().extension().is_some() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(file.path()) else {
            continue;
        };
        let mut lines = text.lines();
        let (Some(session), Some(at)) = (
            lines.next(),
            lines.next().and_then(|a| a.trim().parse::<u128>().ok()),
        ) else {
            continue;
        };
        let theirs: BTreeSet<&str> = lines.map(str::trim).filter(|l| !l.is_empty()).collect();
        let near = mine
            .iter()
            .position(|p| theirs.contains(p.as_str()))
            .unwrap_or(usize::MAX);
        if best
            .as_ref()
            .is_none_or(|(n, a, _)| near < *n || (near == *n && at > *a))
        {
            best = Some((near, at, session.to_string()));
        }
    }
    best.and_then(|(_, _, session)| session_named(Some(session)))
}

/// The first words of the session the MCP server names for a start it gives itself (row m3-start-at-the-door-with-no-hook):
/// a turn marked open under such a session is the door's, never a hook's.
pub const DOOR_SESSION: &str = "door-start-";

/// The first words of the session a hook start that names NO session marks its turn open under (row
/// m3-hook-start-no-session-is-one-start): then the digest of what it was asked ([`asks_digest`]), its process and its
/// moment. Such a session is no other session's: its noted writes are the session-less turn's.
pub const HOOK_SESSION: &str = "hook-start-";

/// What was asked, its words joined by one space, as a digest of 16 hex digits (FNV-1a, 64 bits): a start and an end
/// of no session that were handed the same asks give the same.
fn asks_digest(asked: &str) -> String {
    let digest = flat(asked).bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{digest:016x}")
}

/// The session a start that names none marks its turn open under: [`HOOK_SESSION`], the digest of its asks, its
/// process and its moment.
fn sessionless_mark(asked: &str) -> String {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "{HOOK_SESSION}{}-{}-{at}",
        asks_digest(asked),
        std::process::id()
    )
}

/// An end that names no session takes away the marks of the session-less starts it ends ([`sessionless_marks`]).
/// Nothing is said when none is found.
#[cfg(test)]
fn close_sessionless(folder: &std::path::Path, asked: Option<&str>) {
    close_sessionless_in(folder, asked, None, None);
}

fn close_sessionless_in(
    folder: &std::path::Path,
    asked: Option<&str>,
    room: Option<&str>,
    thread: Option<&str>,
) {
    let digest = asked.map(asks_digest);
    for session in sessionless_marks(folder, digest.as_deref(), room, thread) {
        mark_closed(folder, &session);
    }
}

/// The marks of the session-less starts that an end of no session ends, the newest first (row
/// m3-hook-start-no-session-is-one-start): of the marks of its asks (`digest`, their [`asks_digest`]), those whose
/// start shares its harness (a parent or a grandparent of each), else the newest of them; with no asks handed, those
/// whose start shares its harness by a parent ([`same_harness`] either way round). A mark whose turn stands in another
/// room than `room`, or in another thread than `thread`, is another exchange's; one that opened no turn stands in none.
fn sessionless_marks(
    folder: &std::path::Path,
    digest: Option<&str>,
    room: Option<&str>,
    thread: Option<&str>,
) -> Vec<String> {
    let Ok(files) = std::fs::read_dir(folder.join(OPEN_TURNS)) else {
        return Vec::new();
    };
    let mine = lineage();
    let ours: Vec<&str> = mine.iter().skip(1).take(2).map(String::as_str).collect();
    let digest = digest.map(|digest| format!("{HOOK_SESSION}{digest}-"));
    let mut marks: Vec<(String, u128, Vec<String>)> = Vec::new();
    for file in files.flatten().filter(|f| f.path().extension().is_none()) {
        let Ok(text) = std::fs::read_to_string(file.path()) else {
            continue;
        };
        if let Some(stands_in) = mark_room(&text)
            && (room.is_some_and(|room| room != stands_in)
                || !resumed::thread_matches(resumed::mark_thread(&text), thread))
        {
            continue;
        }
        let mut lines = text.lines().map(str::trim);
        let (Some(theirs), Some(at)) = (
            lines.next().filter(|s| s.starts_with(HOOK_SESSION)),
            lines.next().and_then(|a| a.parse::<u128>().ok()),
        ) else {
            continue;
        };
        let processes = lines
            .filter(|l| {
                !l.is_empty()
                    && !l.starts_with(MACHINE)
                    && !l.starts_with(HARNESS)
                    && !l.starts_with(KEPT_BY)
                    && !resumed::is_mark_meta(l)
            })
            .map(str::to_string)
            .collect();
        marks.push((theirs.to_string(), at, processes));
    }
    marks.sort_by_key(|(_, at, _)| std::cmp::Reverse(*at));
    let ends = resumed::closing_sessionless_marks(&marks, digest.as_deref(), &mine, &ours);
    ends.into_iter().cloned().collect()
}

/// The first words of what a hook start prints in place of the start when the door gave it first in the session (row
/// m3-hooked-seat-gets-one-start); the door's session and the rest of the line follow.
pub const GIVEN_AT_DOOR: &str =
    "the start of this session was given at the door (the MCP server's start, its turn ";

/// THE START AT THE DOOR (row m3-start-at-the-door-with-no-hook): whether a hook start already gave this harness session
/// its start, as the key folder's marks of open turns tell it to the kit's MCP server: the mark of `session` (the
/// harness's `ONEIRON_SESSION`, which the wrapper kits hand their harness), or a mark whose start shares the harness
/// with this server ([`same_harness`]: the harness that started the hook and the server, or the wrapper that started
/// the hook and the harness). A mark of the door's own ([`DOOR_SESSION`]) is none. THE SSH FORM (row m3-hooked-seat-gets-one-start):
/// a server started through ssh shares no process with a hook started through ssh, so there any open mark of a hook's
/// start in the seat's key folder on the vault's host is the seat's own start mark, and counts.
///
/// A KILLED HOOK START IS NO START (row m3-killed-hook-start-is-closed-at-next): a mark of a hook start that named no
/// session ([`HOOK_SESSION`]) whose harness is gone ([`harness_gone`]) counts for no session: the start this server
/// gives then closes it. A mark that counts is taken by this server as its harness's start: its process is written
/// under the mark ([`KEPT_BY`]) and it beats the mark while it runs, so that in the SSH form (where the hook's own
/// processes are gone once it printed) a later start tells by this server whether the harness still lives.
///
/// A KILLED NAMED SESSION IS NO START EITHER (row m3-killed-named-session-closed-at-next): the same holds for the mark of
/// a hook start that NAMED its session, unless it is this server's own session (`session`): by the same rule
/// ([`harness_gone`]) it counts for no session once its harness is gone, and a mark that counts is kept and beaten so.
pub fn start_given(folder: &std::path::Path, session: Option<&str>) -> bool {
    start_given_in(folder, session, None)
}

/// THE JOIN KEY IS THE ROOM (row m3-door-start-joins-the-seats-open-turn): [`start_given`] for a server told the seat's
/// room (`room`, its `ONEIRON_ROOM`): a hook start's mark whose turn stands open in that room ([`ROOM_LINE`]) counts
/// too, whatever the processes' kinship (the hook and the server are separate processes of one seat). A killed start
/// is no start here either: its mark counts for no session once its harness is gone. A server told no room keeps the
/// kinship's test alone.
///
/// A START MARK IS KNOWN BY ITS SESSION'S NAME (row hole-start-mark-known-by-session-name): a server handed its session's
/// name (`ONEIRON_SESSION`, which the kit's ssh lines carry across when the loop exports it) takes the mark under that
/// name first, at any age, whenever it asks (at `initialize`, or at its first call when its hook had not started yet);
/// in the SSH form it never takes another session's mark, named or nameless (a dead session's, a stray start's): those
/// are told apart by name there, where no process is shared. A server handed no name is as before.
pub fn start_given_in(folder: &std::path::Path, session: Option<&str>, room: Option<&str>) -> bool {
    start_given_at(folder, session, room, true)
}

/// [`start_given_in`], joining by the room alone only when `by_room`. A server told a room (`room`) never takes a
/// mark open in another room (a fork's server never takes its main thread's mark), nor one already held by a live
/// server ([`KEPT_BY`]). A server handed its session's name (`session`) takes only that session's mark. When several
/// marks match, kinship wins first and then the newest mark.
pub fn start_given_at(
    folder: &std::path::Path,
    session: Option<&str>,
    room: Option<&str>,
    by_room: bool,
) -> bool {
    start_given_for(folder, session, room, by_room, over_ssh())
}

fn start_given_for(
    folder: &std::path::Path,
    session: Option<&str>,
    room: Option<&str>,
    by_room: bool,
    far: bool,
) -> bool {
    let Ok(files) = std::fs::read_dir(folder.join(OPEN_TURNS)) else {
        return false;
    };
    let mine = lineage();
    let session = session.map(str::trim).filter(|s| !s.is_empty());
    let room = room
        .map(|r| r.trim().trim_matches('"'))
        .filter(|r| !r.is_empty());
    let env_thread = trim_id_opt(std::env::var(THREAD_VAR).ok());
    if let Some(own) = session
        && std::fs::read_to_string(open_file(folder, own))
            .is_ok_and(|text| text.lines().next().map(str::trim) == Some(own))
    {
        keep_mark(folder, own, &mine);
        return true;
    }
    if session.is_some() {
        return false;
    }
    let now = std::time::SystemTime::now();
    let found = files
        .flatten()
        .filter(|f| f.path().extension().is_none())
        .filter_map(|file| {
            let text = std::fs::read_to_string(file.path()).ok()?;
            let mut lines = text.lines().map(str::trim);
            let theirs = lines
                .next()
                .filter(|s| !s.is_empty() && !s.starts_with(DOOR_SESSION))?;
            let at = lines
                .next()
                .and_then(|a| a.parse::<u128>().ok())
                .unwrap_or(0);
            let beat_age = file
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|m| now.duration_since(m).ok())
                .map(|d| d.as_secs());
            if harness_gone(&text, beat_age).is_some() {
                return None;
            }
            // the mark's processes: the hook start, its parent, its grandparent
            let hook: Vec<&str> = lines.collect();
            let other_room = room.is_some_and(|r| mark_room(&text).is_some_and(|mr| mr != r));
            let other_thread = env_thread.as_deref() != resumed::mark_thread(&text);
            let free = !kept_by_live(&text);
            // the room joins a turn no other door of the seat holds now: a server that took it and still runs is another
            // session's (a second harness of the seat in its room gets its own start, as the m3-killed-* checks hold)
            let joined = by_room
                && room.is_some_and(|room| open_in_room(&text, room))
                && !other_thread
                && free;
            // the SSH form shares no process: a server told no name takes only a mark not held by another live server
            // and not open in another room
            let far_match = far && !other_room && !other_thread && free;
            let kin = !other_room && !other_thread && free && same_harness(&mine, &hook);
            (far_match || joined || kin).then(|| (kin, at, theirs.to_string()))
        })
        .max_by_key(|(kin, at, _)| (*kin, *at))
        .map(|(_, _, theirs)| theirs);
    let Some(theirs) = found else { return false };
    keep_mark(folder, &theirs, &mine);
    true
}

/// The first words of a hook start's mark's line that names its harness (row m3-killed-hook-start-is-closed-at-next):
/// `<pid>/<its start time>` of a process of the mark's machine, or `far <the ssh client>` in the SSH form.
const HARNESS: &str = "harness ";

/// The first words of a mark's line that names a kit's MCP server which took the hook's start as its harness's: its
/// process `<pid>/<its start time>`, then its machine and boot.
const KEPT_BY: &str = "kept by ";

/// The marks of hook starts this process (a kit's MCP server) took as its harness's start: it beats them.
static KEPT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// This server (`mine`, its lineage) takes the hook start `session` as its harness's: its line under the mark, once.
fn keep_mark(folder: &std::path::Path, session: &str, mine: &[String]) {
    use std::io::Write;
    let Some(me) = mine.first() else { return };
    let line = format!("{KEPT_BY}{me} {}", this_machine());
    let file = open_file(folder, session);
    if std::fs::read_to_string(&file).is_ok_and(|t| t.lines().any(|l| l.trim() == line)) {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&file) {
        let _ = f.write_all(format!("{line}\n").as_bytes());
    }
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if !kept.iter().any(|s| s == session) {
        kept.push(session.to_string());
    }
}

/// Whether a kit's MCP server that took the start of the mark `text` as its harness's ([`KEPT_BY`]) still runs: a
/// process of this machine that lives, or one of another machine, which cannot be looked at from here.
fn kept_by_live(text: &str) -> bool {
    kept_by_live_on(text, &this_machine())
}

fn kept_by_live_on(text: &str, here: &str) -> bool {
    let (ours, our_boot) = here.split_once(' ').unwrap_or((here, "-"));
    text.lines()
        .filter_map(|l| l.trim().strip_prefix(KEPT_BY))
        .filter_map(|k| k.split_once(' '))
        .any(|(process, machine)| {
            let (m, boot) = machine.split_once(' ').unwrap_or((machine, "-"));
            if !same_machine(m, boot, ours, our_boot) {
                return true;
            }
            boot == our_boot && lives(process)
        })
}

/// THE SERVER'S BEAT of the hook starts it took as its harness's (row m3-killed-hook-start-is-closed-at-next).
pub fn beat_kept(folder: &std::path::Path) {
    let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for session in kept {
        beat(folder, &session);
    }
}

/// The harness a hook start runs under, as its mark names it: `far <the ssh client's address and port>` at the far end
/// of an ssh (the SSH form: the harness runs on another machine), else the nearest of the start's ancestors
/// (`processes`, itself first) that is no mere runner of the hook line ([`runner`]); `-` when none is read.
/// AN SSHD IS NO HARNESS (row hook-start-names-its-harness): an ancestor that is an ssh server's ([`sshd`]), met before
/// any other, says the start ran at the far end of an ssh whose environment was not handed on (a forced command that
/// runs the hook with a clean one): the harness is `far sshd`, which no start looks at from here.
fn harness_of(processes: &[String]) -> String {
    if over_ssh() {
        let client = std::env::var("SSH_CONNECTION").unwrap_or_default();
        return format!(
            "far {}",
            client
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    harness_in(processes, ancestor_of)
}

/// What an ancestor of a hook start is to its harness line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ancestor {
    /// A mere runner of the hook line ([`runner`]): the walk goes on above it.
    Runner,
    /// An ssh server's process ([`sshd`]): the harness is at the far end of that ssh.
    Sshd,
    /// The harness.
    Harness,
}

fn ancestor_of(process: &str) -> Ancestor {
    if sshd(process) {
        Ancestor::Sshd
    } else if runner(process) {
        Ancestor::Runner
    } else {
        Ancestor::Harness
    }
}

/// The harness line of a start whose ancestors are `processes` (itself first), each judged by `kind`.
fn harness_in(processes: &[String], kind: impl Fn(&str) -> Ancestor) -> String {
    for process in processes.iter().skip(1).take(4) {
        match kind(process) {
            Ancestor::Runner => continue,
            Ancestor::Sshd => return FAR_SSHD.into(),
            Ancestor::Harness => return process.clone(),
        }
    }
    "-".into()
}

/// The harness line of a start that met an ssh server's process before its harness ([`harness_of`]).
const FAR_SSHD: &str = "far sshd";

/// Whether the process `<pid>/<its start time>` is an ssh server's: its name `sshd`, `sshd-session` or `sshd-auth`, or a
/// command line that sshd set to `sshd: ...` (a connection's own process).
fn sshd(process: &str) -> bool {
    let Some((pid, _)) = process.split_once('/') else {
        return false;
    };
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
    if matches!(comm.trim_end(), "sshd" | "sshd-session" | "sshd-auth") {
        return true;
    }
    std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|cmdline| cmdline.starts_with(b"sshd:"))
}

/// The variable that names the process a hook start's harness is, `<pid>` or `<pid>/<its start time>` (row
/// hook-start-names-its-harness); `--harness-pid` names it too, and wins.
pub const HARNESS_PID_VAR: &str = "ONEIRON_HARNESS_PID";
/// The variable that names the machine of the harness [`HARNESS_PID_VAR`] names: its machine id (`/etc/machine-id`).
/// Another machine's: the mark's harness is `far <that machine>`, never looked at from here.
pub const HARNESS_MACHINE_VAR: &str = "ONEIRON_HARNESS_MACHINE";
/// The variable that names the scope of a start's mark ([`SCOPE_LINE`]); `--mark-scope` names it too, and wins.
pub const MARK_SCOPE_VAR: &str = "ONEIRON_MARK_SCOPE";
/// The scope of a mark that names none.
pub const DEFAULT_SCOPE: &str = "turn";
/// The first words of a mark's line that names its scope: a start closes only the marks of its own scope.
pub const SCOPE_LINE: &str = "scope ";
/// The first words of a mark's line that says its harness was named to the start, not read from its ancestors.
pub const HARNESS_SOURCE: &str = "harness-source ";
/// What [`HARNESS_SOURCE`] says of a harness named to the start.
pub const EXPLICIT: &str = "explicit";
/// THE GRACE (row hook-start-names-its-harness): a mark whose harness was read from the start's ancestors is closed by
/// another session's start only this many seconds after the mark's moment, though that harness is gone.
pub const HARNESS_GONE_GRACE_SECONDS: u64 = 120;

/// Whether `word` is a scope: a short word of `[a-z0-9-]`.
pub fn is_scope(word: &str) -> bool {
    (1..=32).contains(&word.len())
        && word
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// What this process's start marks say of their harness and their scope, as named to it: by the flags of `hook start`
/// (set once, by [`main`], before any mark is written) or by the variables.
#[derive(Debug, Default)]
struct MarkNaming {
    /// The harness line of the harness named and taken.
    harness: Option<String>,
    /// The scope named.
    scope: Option<String>,
}

static MARK_NAMING: std::sync::OnceLock<MarkNaming> = std::sync::OnceLock::new();

impl MarkNaming {
    /// From the flags (`pid`, `scope`), else the variables. A harness or a scope not taken is said in one line on the
    /// standard error, and the start goes on with its ancestors' harness and the default scope.
    fn named(pid: Option<&str>, scope: Option<&str>) -> Self {
        let pid = pid.map(str::to_owned).or_else(|| {
            std::env::var(HARNESS_PID_VAR)
                .ok()
                .filter(|p| !p.trim().is_empty())
        });
        let machine = std::env::var(HARNESS_MACHINE_VAR)
            .ok()
            .filter(|m| !m.trim().is_empty());
        let harness = pid.and_then(|pid| {
            let proc = std::path::Path::new("/proc");
            match named_harness(&pid, machine.as_deref(), &this_machine(), proc) {
                Ok(line) => Some(line),
                Err(why) => {
                    eprintln!(
                        "oneiron hook: the harness named ({pid}) is not taken: {why}; the start's ancestors name it"
                    );
                    None
                }
            }
        });
        let scope = scope.map(str::to_owned).or_else(|| {
            let word = std::env::var(MARK_SCOPE_VAR).ok()?;
            let word = word.trim().to_owned();
            if word.is_empty() {
                return None;
            }
            if !is_scope(&word) {
                eprintln!(
                    "oneiron hook: the mark scope named ({word}) is not taken: a scope is a short word of a-z, 0-9 and -; the mark's scope is {DEFAULT_SCOPE}"
                );
                return None;
            }
            Some(word)
        });
        Self { harness, scope }
    }

    fn get() -> &'static Self {
        MARK_NAMING.get_or_init(|| Self::named(None, None))
    }
}

/// THE HARNESS NAMED TO A START (row hook-start-names-its-harness): the harness line of the process `asked` names
/// (`<pid>` or `<pid>/<its start time>`, looked at in `proc`): `far <machine>` when `machine` names another machine than
/// this one (`here`, its `<machine> <boot>`), never looked at; else `<pid>/<its start time>` of a process of this machine
/// that lives and is this user's. Why not, else.
fn named_harness(
    asked: &str,
    machine: Option<&str>,
    here: &str,
    proc: &std::path::Path,
) -> Result<String, String> {
    let asked = asked.trim();
    let ours = here.split(' ').next().unwrap_or("-");
    if let Some(machine) = machine.map(str::trim) {
        let plain = (1..=64).contains(&machine.len())
            && machine
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if !plain {
            return Err(format!("the machine named ({machine}) is no machine id"));
        }
        if ours == "-" || machine != ours {
            return Ok(format!("far {machine}"));
        }
    }
    let (pid, started) = match asked.split_once('/') {
        Some((pid, started)) => (pid, Some(started)),
        None => (asked, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(pid) || pid.trim_start_matches('0').is_empty() || !started.is_none_or(digits) {
        return Err("it is no process: <pid> or <pid>/<its start time>".into());
    }
    let at = proc.join(pid);
    let stat = std::fs::read_to_string(at.join("stat"))
        .map_err(|_| "no such process lives on this machine".to_owned())?;
    let fields: Vec<&str> = stat
        .rfind(')')
        .map(|i| stat[i + 1..].split_whitespace().collect())
        .unwrap_or_default();
    if fields.first() == Some(&"Z") {
        return Err("it has ended".into());
    }
    let Some(&lived_from) = fields.get(19) else {
        return Err("its start time is not read".into());
    };
    if started.is_some_and(|started| started != lived_from) {
        return Err(format!(
            "it is another process than the one named (it started at {lived_from})"
        ));
    }
    use std::os::unix::fs::MetadataExt;
    let owner = std::fs::metadata(&at).map(|m| m.uid());
    // SAFETY: geteuid takes no arguments, has no preconditions and cannot fail.
    let me = unsafe { libc::geteuid() };
    if owner.ok() != Some(me) {
        return Err("it is not a process of this user".into());
    }
    Ok(format!("{pid}/{lived_from}"))
}

/// The harness a start of this process marks: the one named to it, else the one its ancestors (`processes`) give.
fn marked_harness(processes: &[String]) -> String {
    MarkNaming::get().harness_of(processes)
}

/// The lines a start's mark of `session` names its harness and its scope by ([`MarkNaming::lines`]).
fn harness_lines(session: &str, processes: &[String]) -> String {
    MarkNaming::get().lines(session, processes)
}

impl MarkNaming {
    fn harness_of(&self, processes: &[String]) -> String {
        self.harness
            .clone()
            .unwrap_or_else(|| harness_of(processes))
    }

    /// The harness ([`HARNESS`], none for a door's own start), that it was named ([`HARNESS_SOURCE`]), and the scope
    /// ([`SCOPE_LINE`]) when one was named.
    fn lines(&self, session: &str, processes: &[String]) -> String {
        let mut lines = String::new();
        if !session.starts_with(DOOR_SESSION) {
            lines.push_str(&format!("{HARNESS}{}\n", self.harness_of(processes)));
            if self.harness.is_some() {
                lines.push_str(&format!("{HARNESS_SOURCE}{EXPLICIT}\n"));
            }
        }
        if let Some(scope) = &self.scope {
            lines.push_str(&format!("{SCOPE_LINE}{scope}\n"));
        }
        lines
    }
}

/// Whether a line of a mark is one [`harness_lines`] writes: a rewrite of the mark writes them anew.
fn is_harness_line(line: &str) -> bool {
    line.starts_with(HARNESS_SOURCE) || line.starts_with(SCOPE_LINE)
}

/// The scope of the start whose mark is `text` ([`DEFAULT_SCOPE`] when it names none).
fn mark_scope(text: &str) -> &str {
    text.lines()
        .find_map(|l| l.trim().strip_prefix(SCOPE_LINE))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_SCOPE)
}

/// The scope of this process's starts.
fn own_scope() -> &'static str {
    MarkNaming::get().scope.as_deref().unwrap_or(DEFAULT_SCOPE)
}

/// Whether the harness of the mark `text` was named to its start ([`HARNESS_SOURCE`]).
fn harness_named(text: &str) -> bool {
    text.lines()
        .any(|l| l.trim().strip_prefix(HARNESS_SOURCE) == Some(EXPLICIT))
}

/// Whether the mark `text` names as its harness a process of its machine that its start read from its ancestors, and
/// is within [`HARNESS_GONE_GRACE_SECONDS`] of its moment (its second line) at `now`: no other session's start takes that
/// process's end for the turn's yet. A named harness, a harness at the far end of an ssh (judged by the servers that
/// took the mark) and a mark of long ago are in no grace.
fn in_grace(text: &str, now: std::time::SystemTime) -> bool {
    let Some(at) = text
        .lines()
        .nth(1)
        .and_then(|l| l.trim().parse::<u128>().ok())
    else {
        return false;
    };
    let local = text
        .lines()
        .find_map(|l| l.trim().strip_prefix(HARNESS))
        .is_some_and(|h| h.contains('/') && !h.starts_with("far"));
    let now = now
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let grace = u128::from(HARNESS_GONE_GRACE_SECONDS) * 1_000_000_000;
    local && !harness_named(text) && now.saturating_sub(at) < grace
}

/// This process as a mark names it, `<pid>/<its start time>`.
#[cfg(test)]
fn this_process() -> Option<String> {
    lineage().into_iter().next()
}

/// Whether the process `<pid>/<its start time>` only runs a hook line for its harness and ends with it: a shell given
/// `-c`, or `timeout`, `env`, `nice`, `nohup`, `stdbuf`, `setsid`.
fn runner(process: &str) -> bool {
    let Some((pid, _)) = process.split_once('/') else {
        return false;
    };
    let Ok(cmdline) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let args: Vec<String> = cmdline
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let Some(first) = args.first() else {
        return false;
    };
    let name = first
        .rsplit('/')
        .next()
        .unwrap_or(first)
        .trim_start_matches('-');
    match name {
        "sh" | "bash" | "dash" | "zsh" | "ksh" | "mksh" | "ash" | "fish" => args
            .iter()
            .skip(1)
            .take_while(|a| a.starts_with('-'))
            .any(|a| !a.starts_with("--") && a.contains('c')),
        "timeout" | "env" | "nice" | "nohup" | "stdbuf" | "setsid" => true,
        // a hook line's adapter given as code (row m3-door-start-joins-the-seats-open-turn: Antigravity's hooks run the
        // kit's adapter as `python3 -c <code> start ...`, which ends with its hook; Claude's far hooks run theirs as
        // `python3 -I -c <code> ...`): it is no harness either
        n if n.starts_with("python") => args
            .iter()
            .skip(1)
            .take_while(|a| a.starts_with('-'))
            .any(|a| a == "-c"),
        _ => false,
    }
}

/// What this machine can tell of a hook start mark's harness (row no-clock-closes-a-turn-that-nothing-beats):
/// a clock judges only what promised to beat.
/// - [`HarnessState::Lives`]: a checked local process (the harness or a server that took the mark) lives, or a far
///   server that took the mark beat within [`BEAT_BOUND_SECONDS`].
/// - [`HarnessState::Gone`]: a checked local process is gone (or its machine started again), or a far server that took
///   the mark stopped beating past [`BEAT_BOUND_SECONDS`].
/// - [`HarnessState::Unknown`]: no server took the mark and its harness cannot be looked at from here; nothing promised
///   to beat it, so no clock closes it.
#[derive(Debug, PartialEq, Eq)]
enum HarnessState {
    Lives,
    Gone(String),
    Unknown,
}

/// Why the harness of a hook start (that named no session, or since row m3-killed-named-session-closed-at-next one that
/// named its session), whose mark is `text` (last changed `beat_age` seconds ago), is gone, by a fact this start can
/// check; `None` while it may live or is unknown (row no-clock-closes-a-turn-that-nothing-beats). A clock judges only
/// what promised to beat: the harness the mark names when it is a process of this machine; else the kit's MCP servers
/// that took the start as their harness's ([`KEPT_BY`]), by the look when on this machine or by their beat older than
/// [`BEAT_BOUND_SECONDS`] when on another machine. A mark that no server took whose harness cannot be looked at from
/// here is [`HarnessState::Unknown`]: never gone by its age.
fn harness_gone(text: &str, beat_age: Option<u64>) -> Option<String> {
    harness_gone_on(text, beat_age, &this_machine())
}

fn harness_gone_on(text: &str, beat_age: Option<u64>, here: &str) -> Option<String> {
    match harness_state_on(text, beat_age, here) {
        HarnessState::Gone(why) => Some(why),
        HarnessState::Lives | HarnessState::Unknown => None,
    }
}

fn harness_state_on(text: &str, beat_age: Option<u64>, here: &str) -> HarnessState {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let (ours, our_boot) = here.split_once(' ').unwrap_or((here, "-"));
    // a process of the machine `<machine> <boot>`: Some(Some(why)) gone, Some(None) lives, None when not looked at
    let look = |process: &str, machine: &str, whose: &str| -> Option<Option<String>> {
        let (m, boot) = machine.split_once(' ').unwrap_or((machine, "-"));
        if !same_machine(m, boot, ours, our_boot) {
            return None;
        }
        if boot != our_boot && boot != "-" {
            return Some(Some(format!(
                "its machine has started again since (its {whose} was process {process})"
            )));
        }
        Some(
            (!lives(process))
                .then(|| format!("its {whose}, process {process} on this machine, is gone")),
        )
    };
    let machine = lines.iter().find_map(|l| l.strip_prefix(MACHINE));
    if let (Some(harness), Some(machine)) = (
        lines
            .iter()
            .find_map(|l| l.strip_prefix(HARNESS))
            .filter(|h| !h.starts_with("far") && *h != "-"),
        machine,
    ) && let Some(found) = look(harness, machine, "harness")
    {
        return match found {
            Some(why) => HarnessState::Gone(why),
            None => HarnessState::Lives,
        };
    }
    let mut kept_any = false;
    let mut kept_far = false;
    let mut kept_gone = None;
    for (process, at) in lines
        .iter()
        .filter_map(|l| l.strip_prefix(KEPT_BY))
        .filter_map(|k| k.split_once(' '))
    {
        kept_any = true;
        match look(
            process,
            at,
            "harness's MCP server (which took this start as its harness's)",
        ) {
            Some(None) => return HarnessState::Lives,
            Some(Some(why)) => {
                if kept_gone.is_none() {
                    kept_gone = Some(why);
                }
            }
            None => kept_far = true,
        }
    }
    if !kept_any {
        return HarnessState::Unknown;
    }
    if !kept_far {
        return match kept_gone {
            Some(why) => HarnessState::Gone(why),
            None => HarnessState::Lives,
        };
    }
    match beat_age {
        Some(age) if age > BEAT_BOUND_SECONDS => HarnessState::Gone(format!(
            "its harness's MCP server on another machine cannot be looked at from here, and the mark's beat is {age} s old, over the bound of {BEAT_BOUND_SECONDS} s"
        )),
        Some(_) => HarnessState::Lives,
        None => HarnessState::Unknown,
    }
}

/// An open turn of another session whose mark nobody took and whose harness cannot be looked at from here
/// ([`HarnessState::Unknown`]): no start closes it, so a start names it with its age until one who knows ends it
/// (`hook end --session <id>` with `died`).
struct OpenUnknown {
    label: String,
    session: String,
    place: Option<String>,
    room: String,
    turn: String,
    age: u64,
}

impl OpenUnknown {
    fn args(&self) -> String {
        turn_args(&self.room, &json!(self.turn))
    }
}

/// Age of an open mark in seconds, from both when it began (line 2, nanoseconds) and its file's last change.
fn mark_age_seconds(
    text: &str,
    modified: Option<std::time::SystemTime>,
    now: std::time::SystemTime,
) -> u64 {
    let now_ns = now
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let began_age = text
        .lines()
        .nth(1)
        .and_then(|l| l.trim().parse::<u128>().ok())
        .map(|at| (now_ns.saturating_sub(at) / 1_000_000_000) as u64)
        .unwrap_or(0);
    let beat_age = modified
        .and_then(|m| now.duration_since(m).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    began_age.max(beat_age)
}

/// Open turns in `folder` whose marks nobody took and whose harness cannot be looked at from here
/// ([`HarnessState::Unknown`]): those not already in `elsewhere` (oldest first), plus the ages of those already in
/// `elsewhere` (keyed by turn id) so every such turn is named with its age.
fn open_unknown_turns(
    folder: &std::path::Path,
    session: Option<&str>,
    elsewhere: &[resumed::OpenElsewhere],
) -> (Vec<OpenUnknown>, BTreeMap<String, u64>) {
    let own = session.and_then(|s| resumed::OpenMark::read(folder, s)?.turn);
    let in_elsewhere: BTreeSet<&str> = elsewhere.iter().map(|open| open.turn.as_str()).collect();
    let here = this_machine();
    let now = std::time::SystemTime::now();
    let Ok(files) = std::fs::read_dir(folder.join(OPEN_TURNS)) else {
        return (Vec::new(), BTreeMap::new());
    };
    let mut here_open: Vec<(u128, OpenUnknown)> = Vec::new();
    let mut elsewhere_ages: BTreeMap<String, u64> = BTreeMap::new();
    for file in files.flatten() {
        let path = file.path();
        if path.extension().is_some() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Some(mark) = resumed::OpenMark::parse(&text) else {
            continue;
        };
        if mark.session.starts_with(DOOR_SESSION) || Some(mark.session.as_str()) == session {
            continue;
        }
        let modified = file.metadata().and_then(|m| m.modified()).ok();
        let beat_age = modified
            .and_then(|m| now.duration_since(m).ok())
            .map(|d| d.as_secs());
        if harness_state_on(&text, beat_age, &here) != HarnessState::Unknown {
            continue;
        }
        let (Some(room), Some(turn)) = (mark.room, mark.turn) else {
            continue;
        };
        if Some(&turn) == own.as_ref() {
            continue;
        }
        let age = mark_age_seconds(&text, modified, now);
        if in_elsewhere.contains(turn.as_str()) {
            elsewhere_ages.insert(turn, age);
            continue;
        }
        let at = text
            .lines()
            .nth(1)
            .and_then(|l| l.trim().parse::<u128>().ok())
            .unwrap_or(0);
        here_open.push((
            at,
            OpenUnknown {
                label: format!("unknown.{READ_TURN} {}", mark.session),
                session: mark.session,
                place: mark.place,
                room,
                turn,
                age,
            },
        ));
    }
    here_open.sort_by_key(|(at, _)| *at);
    (
        here_open.into_iter().map(|(_, open)| open).collect(),
        elsewhere_ages,
    )
}

/// The one line naming an open turn whose mark nobody took and whose harness cannot be looked at from here:
/// its session, room, when it began, its age in seconds, and what it was asked.
fn unknown_open_line(session: &str, room: &str, read: &Value, age: u64) -> Option<String> {
    let turn = &read["output"]["turn"];
    let open = turn["end"] == "Incomplete" && !closing::closed(turn);
    let own = open && turn["row"]["author"] == read["receipt"]["actor"]["id"];
    let at = turn["row"]["at"].as_u64().filter(|_| own)?;
    let (_, asked) = opened_of(&whole_text(turn));
    let asked = match asked.filter(|asked| !asked.is_empty()) {
        Some(asked) => format!("asked: {}", one_line(&asked, 400)),
        None => "nothing asked yet".to_string(),
    };
    Some(view::line(format!(
        "- another session of yours ({session}) has its turn open in room {} since {} ({age} s old, no server took it), {asked}",
        view::room(room),
        utc_text(at / 1_000),
    )))
}

#[allow(clippy::too_many_arguments)]
fn append_open_turn_notices(
    elsewhere: &[resumed::OpenElsewhere],
    unknown_here: &[OpenUnknown],
    unknown_ages: &BTreeMap<String, u64>,
    answered: &mut BTreeMap<&str, Result<Value, String>>,
    unread: &mut Vec<Unread>,
    parts: &mut Vec<Part>,
    board: &mut Option<frame::Frame>,
    recalled: &mut Vec<String>,
    lines: &mut Vec<String>,
) {
    let mut emit = |turn_id: &str, room: &str, args: String, at: Option<&str>, line: String| {
        let turn = format!("turn {turn_id}");
        let what = view::line(format!("your open turn in room {}", view::room(room)));
        parts.push(Part::of(&line, 1, what, READ_TURN, &args, at));
        if let Some(b) = board.as_mut() {
            let read = format!("{READ_TURN} {args}");
            let unit = Unit::new("notice", turn_id, std::slice::from_ref(&line), read);
            b.add(unit.with_refs(vec![turn.clone()]));
        }
        recalled.push(turn);
        lines.push(line);
    };
    for open in elsewhere {
        let line = match answered.remove(&*open.label) {
            Some(Ok(read)) => match unknown_ages.get(&open.turn) {
                Some(&age) => {
                    let named = open.label.split_once(' ').map_or("", |(_, named)| named);
                    unknown_open_line(named, &open.room, &read, age)
                }
                None => open.line(&read),
            },
            Some(Err(e)) => {
                if !resumed::is_already_settled_read_error(&e) {
                    unread.push(Unread::of("a turn another session of yours has open", &e));
                }
                None
            }
            None => None,
        };
        if let Some(line) = line {
            emit(
                &open.turn,
                &open.room,
                open.args(),
                open.place.as_deref(),
                line,
            );
        }
    }
    for open in unknown_here {
        let line = match answered.remove(&*open.label) {
            Some(Ok(read)) => unknown_open_line(&open.session, &open.room, &read, open.age),
            Some(Err(e)) => {
                if !resumed::is_already_settled_read_error(&e) {
                    unread.push(Unread::of("a turn another session of yours has open", &e));
                }
                None
            }
            None => None,
        };
        if let Some(line) = line {
            emit(
                &open.turn,
                &open.room,
                open.args(),
                open.place.as_deref(),
                line,
            );
        }
    }
}

/// Whether a server (its lineage, itself first) and a hook start (its lineage, itself first) were started by the same
/// harness: the server's parent is the hook's parent or grandparent (a harness that runs its hooks directly or through
/// a shell), or the hook's parent is the server's grandparent or ANY ancestor above it (a wrapper that ran the hook and
/// then the harness, whose launcher, script, time limit or runner may start the agent that starts the server through
/// as many layers as it has; row m3-wrapper-any-generation-is-one-start, after m3-wrapper-start-reaches-the-model's
/// bound of six). The wrapper is the hook's parent itself, its pid and its start time: an ancestor above it that the
/// wrapper shares with another process (the shell both wrappers run under) is no match, so a start whose wrapper is
/// not an ancestor of the server is never taken. Two harnesses under one shell share only their grandparents, which
/// is no match.
fn same_harness(server: &[impl AsRef<str>], hook: &[impl AsRef<str>]) -> bool {
    fn at(l: &[impl AsRef<str>], i: usize) -> Option<&str> {
        l.get(i).map(AsRef::as_ref)
    }
    let parent = at(server, 1);
    let (their_parent, their_grand) = (at(hook, 1), at(hook, 2));
    let wrapper = their_parent
        .is_some_and(|w| !w.is_empty() && server.iter().skip(2).any(|p| p.as_ref() == w));
    parent.is_some() && (parent == their_parent || parent == their_grand) || wrapper
}

/// Whether this process runs at the far end of an ssh connection (the SSH form of a kit: its server and its hooks run
/// on the vault's host, each started by its own ssh).
fn over_ssh() -> bool {
    std::env::var_os("SSH_CONNECTION").is_some_and(|v| !v.is_empty())
}

/// The door's own start of `session` ended with its server: its mark goes, as an end takes a hook's away.
pub fn close_open(folder: &std::path::Path, session: &str) {
    mark_closed(folder, session);
}

/// Retire only the opening the clock stopped. Another turn now using the session keeps its mark.
pub(crate) fn close_open_turn(folder: &std::path::Path, session: &str, room: &str, turn: &str) {
    if let Some(mark) = resumed::OpenMark::read(folder, session)
        && mark.session == session
        && mark.room.as_deref() == Some(room)
        && mark.turn.as_deref() == Some(turn)
    {
        mark_closed(folder, session);
    }
}

/// The first words of a mark's last line: the machine its start ran on (row m3-killed-start-is-closed-at-the-next).
const MACHINE: &str = "machine ";

/// How often the door's MCP server renews the mark of its own start's open turn (its beat), in seconds.
pub const BEAT_SECONDS: u64 = 60;

/// THE BOUND: a door's start marked by a server on ANOTHER machine (whose process cannot be looked at from here) is
/// taken as ended without an end only when its beat is older than this, in seconds: ten beats.
pub const BEAT_BOUND_SECONDS: u64 = 10 * BEAT_SECONDS;

/// The first words of the ONE line a start says when it closed turns of the seat's door starts whose server was gone.
pub const ENDED_WITHOUT_END: &str = "an earlier session of this seat ended without an end: ";

/// The words a turn so closed is ended with (its end's "done and said"); the finding follows.
pub const ENDED_WITHOUT_END_MARK: &str = "ENDED WITHOUT AN END: ";

/// Whether a mark's `<machine> <boot>` belongs to this machine (`ours`, `our_boot`): matching
/// known machine ids, or matching non-`-` boot ids when either machine id is unknown (`-` or
/// legacy boot-id fallback where `machine == boot`).
fn same_machine(m: &str, boot: &str, ours: &str, our_boot: &str) -> bool {
    let known = |id: &str, b: &str| id != "-" && (b == "-" || id != b);
    if known(m, boot) && known(ours, our_boot) {
        m == ours
    } else {
        boot != "-" && boot == our_boot
    }
}

/// A machine mark `<machine> <boot>` read from `machine_path` and `boot_path` (Linux; `-` when
/// a file is absent or unreadable, keeping unknown machine ids distinct from real ones while
/// retaining the boot id).
fn machine_from(machine_path: &str, boot_path: &str) -> String {
    let read = |path: &str| {
        std::fs::read_to_string(path)
            .map(|t| t.trim().to_string())
            .ok()
            .filter(|t| !t.is_empty() && !t.contains(char::is_whitespace))
    };
    let machine = read(machine_path).unwrap_or_else(|| "-".into());
    let boot = read(boot_path).unwrap_or_else(|| "-".into());
    format!("{machine} {boot}")
}

/// This machine, as a mark names it: its machine id and the id of its boot (Linux; `-` for one
/// not read).
fn this_machine() -> String {
    let machine_path = std::env::var("ONEIRON_MACHINE_ID_PATH")
        .ok()
        .filter(|p| !p.is_empty());
    machine_from(
        machine_path.as_deref().unwrap_or("/etc/machine-id"),
        "/proc/sys/kernel/random/boot_id",
    )
}

/// THE SERVER'S BEAT: the door's MCP server renews the mark of its own start's open turn (the mark's time of change),
/// so a start on another machine can tell a server that lives from one that is gone. Nothing is said when it cannot.
pub fn beat(folder: &std::path::Path, session: &str) {
    if let Ok(file) = std::fs::OpenOptions::new()
        .append(true)
        .open(open_file(folder, session))
    {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
}

/// Whether the process `<pid>/<its start time>` (as [`lineage`] names it) lives on this machine.
fn lives(process: &str) -> bool {
    let Some((pid, started)) = process.split_once('/') else {
        return false;
    };
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    let Some(after) = stat.rfind(')').map(|i| &stat[i + 1..]) else {
        return false;
    };
    let fields: Vec<&str> = after.split_whitespace().collect();
    // a zombie has ended: only its parent has not read its end yet
    fields.first() != Some(&"Z") && fields.get(19) == Some(&started)
}

/// Why the server of a door's start whose mark is `text` (last changed `beat_age` seconds ago) is gone, by a fact this
/// start can check; `None` while it may live. The mark's lines: the session, the moment, the hook start's processes
/// (the hook start, then the server that ran it, then the server's ancestors), and the machine line last.
fn server_gone(text: &str, beat_age: Option<u64>) -> Option<String> {
    server_gone_on(text, beat_age, &this_machine())
}

fn server_gone_on(text: &str, beat_age: Option<u64>, here: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let machine = lines.iter().find_map(|l| l.strip_prefix(MACHINE));
    let processes: Vec<&str> = lines
        .iter()
        .skip(2)
        .copied()
        .filter(|l| !l.starts_with(MACHINE))
        .collect();
    let server = processes.get(1).copied();
    let (ours, our_boot) = here.split_once(' ').unwrap_or((here, "-"));
    let theirs = machine.map(|m| m.split_once(' ').unwrap_or((m, "-")));
    let checkable = match theirs {
        // a mark made before this row: its start ran where its key folder is, as every start did then
        None => true,
        Some((m, b)) => same_machine(m, b, ours, our_boot),
    };
    if !checkable || server.is_none() {
        let age = beat_age?;
        return (age > BEAT_BOUND_SECONDS).then(|| {
            format!("its server on another machine cannot be looked at from here, and its beat is {age} s old, over the bound of {BEAT_BOUND_SECONDS} s")
        });
    }
    let server = server.unwrap_or_default();
    if let Some((_, boot)) = theirs
        && boot != our_boot
        && boot != "-"
    {
        return Some(format!(
            "its machine has started again since (its server was process {server})"
        ));
    }
    (!lives(server)).then(|| format!("its server, process {server} on this machine, is gone"))
}

/// A moment (seconds since the epoch) as UTC text, `YYYY-MM-DDTHH:MM:SSZ`.
pub fn utc_text(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // days to the civil date (H. Hinnant's algorithm, from 1970-01-01)
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// THE KILLED START IS CLOSED AT THE NEXT (row m3-killed-start-is-closed-at-the-next): a start of the seat (`folder`,
/// its key folder), by the door or by a hook, finds the turns the door's own starts opened ([`DOOR_SESSION`]) still
/// marked open whose server is gone ([`server_gone`]: its process is gone from this machine, its machine started again,
/// or, on another machine, its beat is older than [`BEAT_BOUND_SECONDS`]), and ends each by `hook end` of its session,
/// as the server's own end does, with a mark that says it ended without an end and when that was found (the end is
/// kept at that finding; no end time is made up). A server that lives is never touched: two live sessions of one seat
/// stay two. Each mark is taken first (renamed), so two starts at once close it once. The ONE line the start says, or
/// `None` when nothing was closed. The starts of hooks, those that named no session and (row
/// m3-killed-named-session-closed-at-next) those that named one other than this start's, are closed so when their
/// harness is gone ([`harness_gone`]).
///
/// A MARK WITH NO TURN IS CLOSED WITHOUT A TURN (row hole-orphan-start-mark-closed-quietly): a gone start that opened
/// no turn and acted not ([`opened_no_turn`]) is ended with NO turn in the room ([`end_quietly`]): nothing of it is
/// posted, and the start's line does not name it. A start that opened its turn is closed as above, and its closing
/// names when that session began and its mark's last beat, so a reader places it before the turns that began later.
///
/// A TURN IN ANOTHER ROOM IS NOT THIS START'S TO CLOSE (row a-session-that-goes-on-in-a-new-process-keeps-its-one-turn):
/// its end would be posted in this start's room, and the turn itself stay open for good with no mark to find it by. The
/// start names it with its session instead ([`resumed::open_elsewhere`]).
fn close_killed_starts(
    hook: &Hook,
    folder: &std::path::Path,
    session: Option<&str>,
) -> Option<String> {
    let (place, room) = (hook.place.as_deref(), hook.room.as_deref());
    let files = std::fs::read_dir(folder.join(OPEN_TURNS)).ok()?;
    let now = std::time::SystemTime::now();
    let found_at = utc_text(
        now.duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    );
    let mut closed: Vec<String> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    for file in files.flatten() {
        let path = file.path();
        if path.extension().is_some() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        // the door's starts, the starts of hooks that named no session (row m3-killed-hook-start-is-closed-at-next),
        // and the starts of hooks that named their session (row m3-killed-named-session-closed-at-next); never the
        // starting session's own
        let Some(theirs) = text.lines().next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        if Some(theirs) == session {
            continue;
        }
        let door = theirs.starts_with(DOOR_SESSION);
        let nameless = theirs.starts_with(HOOK_SESSION);
        if resumed::held_elsewhere(&text, room).is_some() {
            continue;
        }
        // A START CLOSES THE MARKS OF ITS OWN SCOPE (row hook-start-names-its-harness): a room's quick turn never a work
        // turn's, which the next work start closes.
        if mark_scope(&text) != own_scope() {
            continue;
        }
        let modified = file.metadata().and_then(|m| m.modified()).ok();
        let beat_age = modified
            .and_then(|m| now.duration_since(m).ok())
            .map(|d| d.as_secs());
        let Some(why) = (if door {
            server_gone(&text, beat_age)
        } else {
            harness_gone(&text, beat_age)
        }) else {
            continue;
        };
        // THE GRACE: a harness read from the start's ancestors may have been a process that ended with the start
        // itself, while the turn's real harness goes on; a named one is closed as soon as it is gone.
        if !door && in_grace(&text, now) {
            continue;
        }
        // the mark is taken by this start alone; a start that lost the race leaves it to the one that won
        let taken = path.with_extension(format!("{}.closing", std::process::id()));
        if std::fs::rename(&path, &taken).is_err() {
            continue;
        }
        live_import::killed(hook, folder, &text);
        let (began, last_beat) = (
            mark_began(&text),
            modified
                .map(seconds_of)
                .map(utc_text)
                .unwrap_or_else(|| "not read".into()),
        );
        // THE MARK ALONE: no turn of it stands in the room, so none is posted for it; its end is kept in the vault
        if opened_no_turn(folder, theirs, &text) {
            match end_quietly(hook, theirs, &began, &last_beat, &why, &found_at) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&taken);
                }
                Err(e) => {
                    // kept for a later start, which tries again; the start's page says nothing of it
                    let _ = std::fs::rename(&taken, &path);
                    eprintln!(
                        "oneiron hook: the start mark {theirs}, which opened no turn, is not ended yet (a later start tries again): {e}"
                    );
                }
            }
            continue;
        }
        let by = session
            .map(|s| format!("the start of session {s} of this seat"))
            .unwrap_or_else(|| "a start of this seat".into());
        let when =
            format!("That session began at {began}; its mark's last beat was at {last_beat}.");
        let said = if nameless {
            format!(
                "asked: the start of a hook that named no session\ndone and said: {ENDED_WITHOUT_END_MARK}the harness of the hook start marked {theirs} (it named no session) ended without an end (killed, cut, or its machine lost): {why}. {when} Found at {found_at} by {by}, which closed this turn then; when the harness ended is not known, and this end is kept at the finding.\n"
            )
        } else if !door {
            format!(
                "asked: the start of session {theirs} by its hook\ndone and said: {ENDED_WITHOUT_END_MARK}the harness of session {theirs} (its hook start named it) ended without an end (killed, cut, or its machine lost): {why}. {when} Found at {found_at} by {by}, which closed this turn then; when the harness ended is not known, and this end is kept at the finding.\n"
            )
        } else {
            format!(
                "asked: the start at the door\ndone and said: {ENDED_WITHOUT_END_MARK}the door's MCP server of session {theirs} ended without an end (killed, cut, or its machine lost): {why}. {when} Found at {found_at} by {by}, which closed this turn then; when the server ended is not known, and this end is kept at the finding.\n"
            )
        };
        let killed_thread = resumed::mark_thread(&text);
        match end_session(folder, theirs, place, room, killed_thread, &said) {
            Ok(turn) => {
                let _ = std::fs::remove_file(&taken);
                closed.push(format!(
                    "session {theirs}{} ({why})",
                    turn.map(|t| format!(", turn {t}")).unwrap_or_default()
                ));
            }
            Err(e) => {
                // kept for a later start, which tries again
                let _ = std::fs::rename(&taken, &path);
                failed.push(format!("session {theirs} ({why}) could not be closed: {e}"));
            }
        }
    }
    if closed.is_empty() && failed.is_empty() {
        return None;
    }
    let mut line = String::from(ENDED_WITHOUT_END);
    if !closed.is_empty() {
        line.push_str(&format!(
            "{} closed now, at {found_at}, by this start, marked ended without an end",
            closed.join("; ")
        ));
    }
    if !failed.is_empty() {
        line.push_str(&format!(
            "{}{}",
            if closed.is_empty() { "" } else { "; " },
            failed.join("; ")
        ));
    }
    // Include the closing notice in the frame's byte limit and stdout digest.
    if resumed::find_adoptable_door_in(folder, session, room, hook.placing.thread()).is_some() {
        return Some(line);
    }
    hook.notice.replace(Some(line));
    None
}

/// THE MARK ALONE (row hole-orphan-start-mark-closed-quietly): the tag of the note a start keeps, at the seat's own
/// place, of a start mark it ended with no turn; the seat's own read of its ended marks lists the notes of kind
/// [`ENDED_NO_TURN_KIND`] tagged so.
pub const ENDED_NO_TURN_TAG: &str = "start-mark-ended";
/// The note's kind and level, as the map note's: read only when asked for by name, so no search, no list that does not
/// name its kind and no recall of a later start shows it.
pub const ENDED_NO_TURN_KIND: &str = "research";
/// The first words of the note's title; the mark's session follows.
pub const ENDED_NO_TURN_TITLE: &str = "a start mark of this seat ended with no turn: ";
/// The first words of the note's line that gives why the mark was ended.
pub const ENDED_NO_TURN_REASON: &str = "reason: ended, no turn: ";

/// A moment as seconds since the epoch (0 before it).
fn seconds_of(at: std::time::SystemTime) -> u64 {
    at.duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// When the start of a mark (its text) began, as UTC text: its second line, the moment in nanoseconds since the epoch.
fn mark_began(text: &str) -> String {
    text.lines()
        .nth(1)
        .and_then(|l| l.trim().parse::<u128>().ok())
        .map(|n| utc_text((n / 1_000_000_000) as u64))
        .unwrap_or_else(|| "not read".into())
}

/// Whether the start of the mark of `session` (its text) opened no turn and its session acted not: the mark names no
/// room its turn was opened in ([`ROOM_LINE`]: nothing was said in the room), no door's turn it took ([`TOOK`]), and
/// the key folder notes no write of the session ([`SESSIONS`]).
fn opened_no_turn(folder: &std::path::Path, session: &str, text: &str) -> bool {
    let said = text
        .lines()
        .map(str::trim)
        .any(|l| l.starts_with(ROOM_LINE) || l.starts_with(TOOK));
    let wrote =
        std::fs::read_to_string(session_file(folder, session)).is_ok_and(|t| !t.trim().is_empty());
    !said && !wrote
}

/// THE MARK ALONE IS ENDED WITH NO TURN (row hole-orphan-start-mark-closed-quietly): the end of the start mark of
/// `session`, which opened no turn, kept in the vault as ONE note of the seat at its own place ([`ENDED_NO_TURN_TAG`]):
/// its session, when it began, its last beat, when and why it was ended. Nothing is posted in the room.
fn end_quietly(
    hook: &Hook,
    session: &str,
    began: &str,
    last_beat: &str,
    why: &str,
    found_at: &str,
) -> Result<(), String> {
    if hook.place.is_none() {
        return Err("the start names no place to keep its end at".into());
    }
    let text = format!(
        "session: {session}\nbegan: {began}\nlast beat: {last_beat}\nended: {found_at}, by a later start of this seat\n{ENDED_NO_TURN_REASON}its start opened no turn in the room and its session wrote nothing, so no turn is posted for it; {why}\n"
    );
    let args = json!({
        "kind": ENDED_NO_TURN_KIND, "title": format!("{ENDED_NO_TURN_TITLE}{session}"), "text": text, "tags": [ENDED_NO_TURN_TAG], "about": [],
        "overrides": { "extraction": null, "level": START_MAP_LEVEL, "retention": null, "archive_after_days": null },
        "source": "Observed", "written_from": [], "origin": null
    });
    hook.call(NOTE_WRITE, &args.to_string()).map(|_| ())
}

/// `hook end` of `session` as this program, the seat's key folder `folder`, handed `said`, the host's own words: the
/// turn kept, as it says.
fn end_session(
    folder: &std::path::Path,
    session: &str,
    place: Option<&str>,
    room: Option<&str>,
    thread: Option<&str>,
    said: &str,
) -> Result<Option<String>, String> {
    use std::io::Write;
    let program =
        std::env::current_exe().map_err(|e| format!("this program is not found ({e})"))?;
    let mut end = Command::new(program);
    end.arg("--as")
        .arg(folder)
        .args(["hook", "end", "--session", session, HOST_ENDED])
        .env_remove(SESSION_VAR)
        .env_remove(THREAD_VAR)
        .env_remove(ANSWERS_VAR)
        .env_remove(ADDRESSED_VAR);
    if let Some(place) = place {
        end.args(["--place", place]);
    }
    if let Some(room) = room {
        end.args(["--room", room]);
    }
    if let Some(thread) = thread {
        end.args(["--thread", thread]);
    }
    let mut child = end
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("hook end did not run ({e})"))?;
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(said.as_bytes());
    }
    // A start which closes a dead harness must not wait forever on its
    // child either. The end writes just its single receipt or refusal.
    while let Some(left) = Deadline::remaining() {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        if left.is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("start deadline exceeded closing an earlier turn".into());
        }
        std::thread::sleep(left.min(Duration::from_millis(5)));
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("hook end did not run ({e})"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        return Err(one_line(stderr.trim(), 300));
    }
    // An end that gave up in time exits 0 too, and closed nothing.
    if let Some(late) = stderr.lines().find(|l| l.contains(NOT_KEPT_IN_TIME)) {
        return Err(one_line(late, 300));
    }
    let turn = stdout
        .lines()
        .find_map(|l| l.strip_prefix("kept turn "))
        .and_then(|r| r.split_whitespace().next())
        .unwrap_or("not named");
    // its turn no longer open in the room (closed some other way): the end was kept as a turn of its own, said so
    if stderr.contains("has no open turn of its own") {
        return Ok(Some(format!(
            "{turn}, kept as a turn of its own: its turn was not found open in the room"
        )));
    }
    Ok(Some(turn.to_string()))
}

/// This process's PID as `/proc` names it (`/proc/self`), matching `/proc/<pid>` even inside a
/// child PID namespace sharing an outer `/proc`.
fn self_proc_pid() -> u32 {
    std::fs::read_link("/proc/self")
        .ok()
        .and_then(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse().ok())
        })
        .filter(|&pid| pid > 0)
        .unwrap_or_else(std::process::id)
}

/// This process and its ancestors up to the first, nearest first, each `<pid>/<its start time>` (Linux's /proc; none
/// elsewhere): a pid is given again once its process ended, with its start time it names one process.
fn lineage() -> Vec<String> {
    let mut out = Vec::new();
    let mut pid = self_proc_pid();
    while pid > 1 && out.len() < 64 {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            break;
        };
        let Some(after) = stat.rfind(')').map(|i| &stat[i + 1..]) else {
            break;
        };
        let fields: Vec<&str> = after.split_whitespace().collect();
        let (Some(parent), Some(started)) = (fields.get(1), fields.get(19)) else {
            break;
        };
        out.push(format!("{pid}/{started}"));
        let Ok(parent) = parent.parse() else { break };
        pid = parent;
    }
    out
}

/// The note a done call wrote or revised in place, if any ([`session_written`]), noted under `session` in `folder`.
fn note_write_of(
    folder: &std::path::Path,
    session: &str,
    verb: &str,
    args: Option<&str>,
    answer: &Value,
) {
    let Some(note) = session_written(verb, args, answer) else {
        return;
    };
    use std::io::Write;
    let _ = std::fs::create_dir_all(folder.join(SESSIONS));
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(session_file(folder, session))
    {
        let _ = file.write_all(format!("{note}\n").as_bytes());
    }
}

/// The note a call wrote (`notes.create`) or revised in place (`memory.edit_document`), when the door answered it
/// done; none for a read or any other call.
fn session_written(verb: &str, args: Option<&str>, answer: &Value) -> Option<String> {
    if answer.pointer("/result/answer").and_then(Value::as_str) != Some("done") {
        return None;
    }
    let note = match verb {
        NOTE_WRITE => answer
            .pointer("/result/output/note")
            .and_then(Value::as_str)
            .map(str::to_string),
        DOCUMENT_EDIT => args
            .and_then(|a| serde_json::from_str::<Value>(a).ok())
            .and_then(|a| a.get("entity").and_then(Value::as_str).map(str::to_string)),
        _ => None,
    };
    note.filter(|n| !n.is_empty() && !n.contains('\n'))
}

/// Which notes an end of `session` may book, as `call` and the MCP server noted them in the key folder. When the
/// end's own session noted a write there, it books those alone (row t06-mcp-note-own-session: a note another session
/// wrote through a COPY of the key folder, here or on another machine, is noted in that copy, not in this one, so
/// "every note but the others' noted ones" would book it): `Only(mine)`. Else every note but those another session
/// noted and the end's own did not: `AllBut(others)`. With no session, every noted session is another. A session of the
/// door's own start ([`DOOR_SESSION`]) is no other (row m3-move-in-kept-turn-names-its-notes): the kit's MCP server
/// gives that start when it finds no hook's mark (a hook start that names no session leaves none), and the writes it
/// carries after are the harness session's own; so an end that noted none books them as before the door gave starts,
/// and the door's own end books its own alone. So is the session a hook start that names none marks its turn under
/// ([`HOOK_SESSION`], row m3-hook-start-no-session-is-one-start): the server notes the seat's writes there, and the
/// session-less end books them.
enum Bookable {
    Only(BTreeSet<String>),
    AllBut(BTreeSet<String>),
}

impl Bookable {
    fn books(&self, note: &str) -> bool {
        match self {
            Bookable::Only(mine) => mine.contains(note),
            Bookable::AllBut(others) => !others.contains(note),
        }
    }
}

#[cfg(test)]
fn bookable(folder: Option<&std::path::Path>, session: Option<&str>) -> Bookable {
    bookable_taking(folder, session, &[])
}

/// [`bookable`] for an end whose session took the turns of the door's starts `took` as its own (row
/// m3-door-start-joins-the-seats-open-turn): a session that noted its own writes books those and the writes noted
/// under those door starts.
fn bookable_taking(
    folder: Option<&std::path::Path>,
    session: Option<&str>,
    took: &[String],
) -> Bookable {
    let Some(folder) = folder else {
        return Bookable::AllBut(BTreeSet::new());
    };
    let Ok(files) = std::fs::read_dir(folder.join(SESSIONS)) else {
        return Bookable::AllBut(BTreeSet::new());
    };
    let own = session.map(|s| session_file(folder, s));
    // the door's own start's, and a session-less hook start's (row m3-hook-start-no-session-is-one-start): no other's
    let door = core_base::hex::encode(DOOR_SESSION.as_bytes());
    let sessionless = core_base::hex::encode(HOOK_SESSION.as_bytes());
    let (mut mine, mut others) = (BTreeSet::new(), BTreeSet::new());
    for file in files.flatten() {
        let path = file.path();
        let ours = own.as_ref() == Some(&path);
        if !ours
            && file
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(&door) || name.starts_with(&sessionless))
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let into = if ours { &mut mine } else { &mut others };
        into.extend(
            text.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string),
        );
    }
    if !mine.is_empty() {
        for door in took {
            if let Ok(text) = std::fs::read_to_string(session_file(folder, door)) {
                mine.extend(
                    text.lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .map(str::to_string),
                );
            }
        }
        return Bookable::Only(mine);
    }
    Bookable::AllBut(others)
}

/// THE END WITHOUT A START BOOKS ITS WRITES (row hole-end-without-start-books-its-writes; the Orchestrator's cases D1
/// and D1OLD): the notes an end with NO open turn of its own may name in the turn it keeps, as the key folder noted
/// them. A named end: its own session's (and the door starts' it took). An end that names no session: those noted
/// under its asks' session-less starts ([`HOOK_SESSION`] of their digest) and under the door's own starts
/// ([`DOOR_SESSION`]) whose turn no longer stands open (a door whose mark stands ends its own turn and books them
/// there). The end leaves out every one a turn of the room already names in its `wrote:` line.
fn noted_without_turn(
    folder: &std::path::Path,
    session: Option<&str>,
    asked: Option<&str>,
    took: &[String],
) -> BTreeSet<String> {
    let read = |s: &str| -> Vec<String> {
        std::fs::read_to_string(session_file(folder, s))
            .map(|t| {
                t.lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut mine = BTreeSet::new();
    if let Some(session) = session {
        mine.extend(read(session));
        for door in took {
            mine.extend(read(door));
        }
        return mine;
    }
    let digest = asked.map(|a| format!("{HOOK_SESSION}{}-", asks_digest(a)));
    let Ok(files) = std::fs::read_dir(folder.join(SESSIONS)) else {
        return mine;
    };
    for file in files.flatten() {
        let Some(name) = file
            .file_name()
            .to_str()
            .and_then(core_base::hex::decode_vec)
            .and_then(|b| String::from_utf8(b).ok())
        else {
            continue;
        };
        let of_asks = digest.as_deref().is_some_and(|d| name.starts_with(d));
        if of_asks || (name.starts_with(DOOR_SESSION) && !still_open(folder, &name)) {
            mine.extend(read(&name));
        }
    }
    mine
}

/// Whether a turn of the room names `note` in a `wrote:` line (an end booked it there).
fn books_note(turn: &Value, note: &str) -> bool {
    whole_text(turn)
        .lines()
        .any(|l| l.starts_with(WROTE) && l.contains(note))
}

/// Whether a turn was opened by the door's own start (its opening names a [`DOOR_SESSION`] session).
fn opened_at_door(turn: &Value) -> bool {
    let whole = whole_text(turn);
    whole.starts_with(OPENED)
        && opened_of(&whole)
            .0
            .is_some_and(|s| s.starts_with(DOOR_SESSION))
}

/// A session as a turn names it: one line, none when empty.
fn session_named(session: Option<String>) -> Option<String> {
    session.map(|s| one_line(&s, 200)).filter(|s| !s.is_empty())
}

/// The harness's session in a hook's JSON (Claude Code's `session_id`, Antigravity's `conversationId`), if any.
fn session_of_input(text: &str) -> Option<String> {
    let body = match unframe(text) {
        Unframed::Carried(body) | Unframed::Raw(body) => body.trim(),
        Unframed::Damaged(_) => return None,
    };
    match serde_json::from_str::<Value>(body) {
        Ok(Value::Object(o)) => session_of(&o),
        _ => None,
    }
}

/// The working directory a hook's JSON event names (`cwd`, as Claude Code's hooks give it): absolute, or none.
fn cwd_of_input(text: &str) -> Option<PathBuf> {
    let body = match unframe(text) {
        Unframed::Carried(body) | Unframed::Raw(body) => body.trim(),
        Unframed::Damaged(_) => return None,
    };
    let event = serde_json::from_str::<Value>(body).ok()?;
    let cwd = PathBuf::from(event.get("cwd")?.as_str()?);
    (cwd.is_absolute()
        && !cwd
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir)))
    .then_some(cwd)
}

fn session_of(o: &serde_json::Map<String, Value>) -> Option<String> {
    SESSION_FIELDS
        .iter()
        .find_map(|k| o.get(*k).and_then(Value::as_str))
        .map(str::to_string)
}

/// Whether a turn opened with the message `opened` (its whole text) is of the end's own session: the same session id,
/// or, for an end and a start that name none, the same asks (`asked` whole, its words joined by one space).
fn own_turn(session: Option<&str>, asked: Option<&str>, opened: &str) -> bool {
    if !opened.starts_with(OPENED) {
        return false;
    }
    match (session, opened_of(opened)) {
        (Some(mine), (Some(theirs), their_ask)) => {
            resumed::same_session_and_ask(mine, &theirs, asked, their_ask.as_deref())
        }
        // the session of a hook start's mark that named none ([`HOOK_SESSION`]): the turn opened with no session whose
        // asks have its digest (row m3-killed-hook-start-is-closed-at-next: its killed harness's turn is closed so)
        (Some(mine), (None, Some(theirs))) => mine
            .strip_prefix(HOOK_SESSION)
            .is_some_and(|rest| rest.split('-').next() == Some(asks_digest(&theirs).as_str())),
        (None, (None, Some(theirs))) => asked == Some(theirs.as_str()),
        _ => false,
    }
}

/// What the message a start opened a turn with says of its turn: the session it names (none for a start given no
/// session) and what was asked (whole, after the line that begins `asked: `), its words joined by one space.
fn opened_of(opened: &str) -> (Option<String>, Option<String>) {
    let (head, asked) = match opened.split_once(&format!("\n{ASKED}")) {
        Some((head, asked)) => (head, Some(flat(asked))),
        None => (opened, None),
    };
    (
        head.lines()
            .find_map(|l| l.strip_prefix(SESSION))
            .map(|s| s.trim().to_string()),
        asked,
    )
}

const SEAT_START: &str = "seat start: ";
const SEAT_END: &str = "seat end: ";

/// Reject line breaks and controls before trimming, even at the ends of a name.
fn seat_name(name: &str) -> Option<&str> {
    if name.contains(char::is_control) || name.contains(['\u{2028}', '\u{2029}']) {
        return None;
    }
    let name = name.trim();
    (!name.is_empty()).then_some(name)
}

fn seat_pair(harness: Option<&str>, model: Option<&str>) -> String {
    let harness = harness.and_then(seat_name).unwrap_or("unknown");
    let model = model.and_then(seat_name).unwrap_or("unknown");
    format!("{harness} / {model}")
}

fn current_seat() -> String {
    seat_pair(
        std::env::var("ONEIRON_HARNESS").ok().as_deref(),
        std::env::var("ONEIRON_MODEL").ok().as_deref(),
    )
}

/// Keep the seat before any carried material, within the first-start read of a long opening.
fn opening_text(
    total: usize,
    recalled: &[String],
    session: Option<&str>,
    seat: &str,
    named: &str,
    asked: &str,
) -> String {
    let of = if recalled.is_empty() {
        String::new()
    } else {
        format!(" ({})", recalled.join(", "))
    };
    let bound = session
        .map(|s| format!("{SESSION}{s}\n"))
        .unwrap_or_default();
    format!("{OPENED}: {total} lines{of}\n{bound}{SEAT_START}{seat}\n{named}{ASKED}{asked}")
}

fn completion_text(mut text: String, wrote: &str, seat: &str) -> String {
    text.push_str(wrote);
    text.push('\n');
    text.push_str(SEAT_END);
    text.push_str(seat);
    text
}

/// Read only the complete line after the opening's header and optional session. A cut
/// through the pair, or a lookalike in the task of a legacy opening, tells us nothing.
fn seat_swap(message: &Value, seat: &str) -> Option<String> {
    let (_, rest) = message["text"].as_str()?.split_once('\n')?;
    let (line, rest) = rest.split_once('\n')?;
    let line = if line.starts_with(SESSION) {
        rest.split_once('\n')?.0
    } else {
        line
    };
    let old = stamped_pair(line, SEAT_START)?;
    (old != seat).then(|| format!("seat swap: {old} -> {seat}"))
}

fn stamped_pair<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let pair = line.strip_prefix(prefix)?;
    let (harness, model) = pair.split_once(" / ")?;
    seat_name(harness)?;
    seat_name(model)?;
    Some(pair)
}

/// The part of a start determined by the room page, once both lists and reader are known.
#[derive(Default)]
struct RoomRecall {
    sign: Sign,
    last_turns: Vec<Value>,
    answers: Vec<Value>,
    unkept_lines: Vec<String>,
    head: Option<Value>,
    unread: Vec<Unread>,
    parts: Vec<Part>,
    recalled: Vec<String>,
    lines: Vec<String>,
    owner: owner_words::Words,
    /// The turns it had whole.
    whole: Vec<Value>,
}

/// What came into a room from another machine since the person's last start in it.
#[derive(Default)]
struct Arrived {
    /// Each turn that came in, by its id.
    turns: Vec<Value>,
    /// Those of them that may be answers to the person.
    answers: Vec<Value>,
    /// Nothing tells what came in: the room is read back.
    lost: bool,
    /// The commit they were told up to: kept for the next start once what they hold is kept.
    commit: Option<u64>,
}

/// Whether a start is its session's first in the room (row m3-first-start-shows-what-was-carried), as the room's page
/// of headers tells it: a later start (or one that cannot tell: no session named), a first, or one the opening of the
/// person's newest opened turn (`turn`, read as the one turn before `after`) tells.
#[derive(Default)]
enum Sign {
    #[default]
    Later,
    First,
    Ask {
        turn: Value,
        after: Value,
    },
}

impl Sign {
    /// Only the opening selected for this author and room can announce a change of seat.
    fn first_start(
        &self,
        page: &Value,
        session: Option<&str>,
        seat: &str,
    ) -> (bool, Option<String>) {
        let turn = match self {
            Self::Later => return (false, None),
            Self::First => return (true, None),
            Self::Ask { turn, .. } => turn,
        };
        let prior = &page["turns"][0];
        let message = &prior["messages"][0];
        if prior["turn"] != *turn || !opened_by_another_session(message, session) {
            return (false, None);
        }
        (true, seat_swap(message, seat))
    }
}

/// Whether the opening message of a turn (as a cut page gives it) was told by a start of another session than
/// `session`: its `session:` line names another, or it names none and is read whole. An opening cut before that line,
/// or no opening, tells nothing (false).
fn opened_by_another_session(message: &Value, session: Option<&str>) -> bool {
    let (Some(mine), Some(text)) = (
        session,
        message["text"].as_str().filter(|t| t.starts_with(OPENED)),
    ) else {
        return false;
    };
    match opened_of(text).0 {
        Some(theirs) => theirs != mine,
        None => message["bytes"].is_null() || message["shown"] == message["bytes"],
    }
}

/// The first words of the ONE line a hook prints first when a part of what it reads was refused.
pub const PARTIAL: &str = "partial: ";

/// The code of a refusal in the door's words (`refused (<code>): <why>`); none for an error that is no refusal.
fn refusal_code(e: &str) -> Option<&str> {
    let (_, rest) = e.split_once("refused (")?;
    rest.split_once(')')
        .map(|(code, _)| code)
        .filter(|c| !c.is_empty() && !c.contains(char::is_whitespace))
}

/// A part a hook could not read: what it is, and the call's error (a refusal names its code).
struct Unread {
    part: String,
    error: String,
}

impl Unread {
    fn of(part: impl Into<String>, error: &str) -> Unread {
        Unread {
            part: part.into(),
            error: error.to_string(),
        }
    }
}

/// The ONE line a hook prints first when parts were not read: each part, the call that was refused and its code.
fn partial_line(unread: &[Unread]) -> String {
    let parts: Vec<String> = unread
        .iter()
        .map(|u| {
            let verb = u
                .error
                .split_once(": ")
                .map_or(u.error.as_str(), |(verb, _)| verb);
            match refusal_code(&u.error) {
                Some(code) => format!("{} ({verb} refused: {code})", u.part),
                None => format!("{} ({})", u.part, one_line(&u.error, 160)),
            }
        })
        .collect();
    format!(
        "{PARTIAL}not read: {}; every other part the vault gave is below",
        parts.join(", ")
    )
}

/// One line on the standard error, and exit 0: a hook never blocks its harness.
fn said(line: &str) -> ExitCode {
    eprintln!("oneiron hook: {}", line.replace('\n', " "));
    ExitCode::SUCCESS
}

const CARRIED_FRAME_HEAD: &str = "[oneiron.carried/1 ";
const CARRIED_FRAME_TAIL: &[u8] = b"\n[/oneiron.carried/1]";

#[derive(Debug, PartialEq, Eq)]
enum Unframed<'a> {
    Carried(&'a str),
    Raw(&'a str),
    Damaged(&'static str),
}

/// Unwraps a length- and SHA-256-framed carried event (`tools/m2/session_event.py`).
/// Anything that begins as a carried envelope (even a truncated prefix of its header) is
/// verified whole or refused fail-closed, never passed through as plain text.
fn unframe(input: &str) -> Unframed<'_> {
    const DAMAGED: &str = "the carried event is incomplete or damaged";
    if let Some(after_head) = input.strip_prefix(CARRIED_FRAME_HEAD) {
        let Some((meta, rest)) = after_head.split_once('\n') else {
            return Unframed::Damaged(DAMAGED);
        };
        let Some(meta) = meta.strip_suffix(']') else {
            return Unframed::Damaged(DAMAGED);
        };
        let Some((len_str, sha_hex)) = meta.split_once(' ') else {
            return Unframed::Damaged(DAMAGED);
        };
        if len_str.is_empty()
            || !len_str.bytes().all(|b| b.is_ascii_digit())
            || sha_hex.len() != 64
            || !sha_hex
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Unframed::Damaged(DAMAGED);
        }
        let Ok(len) = len_str.parse::<usize>() else {
            return Unframed::Damaged(DAMAGED);
        };
        let rest_bytes = rest.as_bytes();
        if rest_bytes.len() < len {
            return Unframed::Damaged(DAMAGED);
        }
        let (body_bytes, tail_bytes) = rest_bytes.split_at(len);
        let tail_ok = tail_bytes == CARRIED_FRAME_TAIL
            || tail_bytes
                .strip_prefix(CARRIED_FRAME_TAIL)
                .is_some_and(|after| after == b"\n");
        if !tail_ok {
            return Unframed::Damaged(DAMAGED);
        }
        let Ok(body) = std::str::from_utf8(body_bytes) else {
            return Unframed::Damaged(DAMAGED);
        };
        let actual = core_base::hex::encode(
            ring::digest::digest(&ring::digest::SHA256, body_bytes).as_ref(),
        );
        if actual != sha_hex {
            return Unframed::Damaged(DAMAGED);
        }
        return Unframed::Carried(body);
    }
    let trimmed = input.trim_start();
    if trimmed.starts_with("[oneiron.carried")
        || (!trimmed.is_empty() && CARRIED_FRAME_HEAD.starts_with(trimmed))
    {
        return Unframed::Damaged(DAMAGED);
    }
    Unframed::Raw(input)
}

fn read_stdin() -> Result<String, &'static str> {
    let mut bytes = Vec::new();
    if std::io::stdin().read_to_end(&mut bytes).is_err() {
        return Err("the hook's input was cut before its end");
    }
    String::from_utf8(bytes).map_err(|_| "the hook's input was cut or is not valid UTF-8")
}

fn start_stdin() -> Result<String, &'static str> {
    let raw = read_stdin()?;
    match unframe(&raw) {
        Unframed::Carried(body) => match serde_json::from_str::<Value>(body) {
            Ok(Value::Object(_)) => Ok(body.to_owned()),
            _ => Err("the carried event is not a valid JSON object"),
        },
        Unframed::Raw(raw) => {
            let trimmed = raw.trim();
            if trimmed.starts_with('{') && serde_json::from_str::<Value>(trimmed).is_err() {
                return Err("the hook's JSON event is incomplete or malformed");
            }
            Ok(raw.to_owned())
        }
        Unframed::Damaged(why) => Err(why),
    }
}

thread_local! {
    /// What the turn is about, when the harness names it beside a prompt ([`FOCUS_VAR`]): a hook is one start, on one
    /// thread.
    static FOCUS: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// What a start that was asked `asked` looks up: what the harness says the turn is about, else that.
fn sought(asked: &str) -> String {
    FOCUS.with_borrow(|focus| focus.as_deref().unwrap_or(asked).to_owned())
}

/// The words of a start's input: a hook's JSON gives its `prompt` (or `query`); a JSON with neither (a
/// `SessionStart`) gives none; anything else is the words.
fn words_of_input(text: &str) -> String {
    let body = match unframe(text) {
        Unframed::Carried(body) | Unframed::Raw(body) => body.trim(),
        Unframed::Damaged(_) => return String::new(),
    };
    match serde_json::from_str::<Value>(body) {
        Ok(Value::Object(o)) => ["prompt", "query", "words"]
            .iter()
            .find_map(|k| o.get(*k).and_then(Value::as_str))
            .unwrap_or("")
            .to_string(),
        _ if body.starts_with('{') => String::new(),
        _ => text.to_string(),
    }
}

/// The distinct words of a text, in their order, lowercased. No word is left out for its length: two characters are
/// a word in Japanese.
fn all_words(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
    {
        if !word.is_empty() && !seen.contains(&word) {
            seen.push(word);
        }
    }
    seen
}

/// The words of the turn that are looked up: those that are no small word of English; when the turn has no other
/// word, all of its words, so that every turn that is not empty is looked up.
fn words_of(text: &str) -> Vec<String> {
    let all = all_words(text);
    let carrying: Vec<String> = all
        .iter()
        .filter(|w| !SMALL_WORDS.contains(&w.as_str()))
        .cloned()
        .collect();
    if carrying.is_empty() { all } else { carrying }
}

/// The terms of a text as the vault's word index cuts a note and the note search cuts its words
/// (`core_memory::index::channel_terms`: the analyzer's surface forms, stems and normalised forms and, for text
/// written without spaces, its character n-grams). ONE parse for the notes and the room's turns.
fn terms_of(text: &str) -> BTreeSet<String> {
    channel_terms(text).0.into_keys().collect()
}

/// How many of `terms` (the [`terms_of`] the words the note search is given) the text holds, cut by the same rule.
fn held_of(terms: &BTreeSet<String>, text: &str) -> usize {
    let held = terms_of(text);
    terms.iter().filter(|t| held.contains(*t)).count()
}

/// Whether the hooks kept a turn: its first message opened it at a start, or it is an end's turn of its own (what
/// was asked, then a line of what was done and said). Its harness has it; any other kept turn is the room's talk.
fn kept_by_hooks(turn: &Value) -> bool {
    let first = turn["messages"][0]["text"].as_str().unwrap_or_default();
    first.starts_with(OPENED)
        || first.starts_with(exchange::HEADER)
        || (first.starts_with(ASKED) && first.contains(&format!("\n{DONE}")))
}

fn one_line(text: &str, most: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(most) {
        Some((cut, _)) => format!("{}...", &flat[..cut]),
        None => flat,
    }
}

/// How many characters `text` has as [`one_line`] makes it one line (its whitespace made single spaces).
fn flat_chars(text: &str) -> usize {
    let (chars, words) = text
        .split_whitespace()
        .fold((0usize, 0usize), |(chars, words), word| {
            (chars + word.chars().count(), words + 1)
        });
    chars + words.saturating_sub(1)
}

/// The arguments of `memory.read_document_at` for a slice of the plan's text (row t24-start-hook-plan-bytes): from
/// the character `offset`, one more character than a start shows, at the version `at` (null: the head).
fn plan_slice(id: &Value, at: &Value, offset: u64) -> String {
    format!(
        "{{\"document\":{{\"entity\":{id},\"fork\":null}},\"at\":{at},\"offset\":{offset},\"count\":{}}}",
        PLAN_SHOWN + 1
    )
}

/// The arguments of `memory.read_document_at` for a slice of a document's text: `count` characters from the character
/// `offset`, at the version `at` (row m3-long-charter-shown-whole: the charter's slices after its first).
fn document_slice(id: &Value, at: &Value, offset: u64, count: u64) -> String {
    format!(
        "{{\"document\":{{\"entity\":{id},\"fork\":null}},\"at\":{at},\"offset\":{offset},\"count\":{count}}}"
    )
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    }
}

/// A call of a start that is told with others: its name and, for a hook with a key of its own, the key's proof for
/// it (at the Owner's side of the door there is none, and the door lends this machine's key).
struct Told {
    name: String,
    proof: Option<Value>,
}

/// A call's result (`answer`, `output`, `receipt`), or the refusal in the door's words.
fn result_of(verb: &str, answer: &Value) -> Result<Value, String> {
    answer
        .get("result")
        .cloned()
        .ok_or_else(|| answer_error(verb, answer))
}

fn take_result(verb: &str, answer: &mut Value) -> Result<Value, String> {
    answer
        .get_mut("result")
        .map(Value::take)
        .ok_or_else(|| answer_error(verb, answer))
}

fn answer_error(verb: &str, answer: &Value) -> String {
    let reason = answer.pointer("/error/message").and_then(Value::as_str);
    format!("{verb}: {}", reason.unwrap_or("the door gave no answer"))
}

/// A page of the room's turns, newest first: from the head (`after` null) or before the turn `after` names (a page's
/// `next_after`), `rows` of them (none: the room's own page size). Every page names the head.
fn newest_room_args(room: &str, after: &Value, rows: Option<usize>) -> String {
    format!(
        "{{\"room\":{},\"after\":{after},\"rows\":{},\"order\":\"NewestFirst\"}}",
        json!(room),
        json!(rows)
    )
}

/// A page of the room's `rows` newest turns as headers (`limit` 0: each message's first line, at most 60 characters
/// of it, and its whole length; no body): what a start reads of the room in its one request (row
/// t2-17-start-transfers-what-it-shows). Every page names the head.
fn newest_headers_args(room: &str, rows: usize) -> String {
    newest_cut_args(room, rows, 0)
}

/// A page of the room's `rows` newest turns, each message's body cut to `limit` bytes (0: its first line alone).
fn newest_cut_args(room: &str, rows: usize, limit: usize) -> String {
    format!(
        "{{\"room\":{},\"after\":null,\"rows\":{rows},\"order\":\"NewestFirst\",\"limit\":{limit}}}",
        json!(room)
    )
}

/// Whether a turn as a cut page gives it is whole: each message shows all of its bytes (a page that gives its turns
/// whole names no `bytes`, and a message whose text the reader is not given has neither).
fn shown_whole(turn: &Value) -> bool {
    turn["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .all(|m| m["bytes"].is_null() || m["shown"] == m["bytes"])
}

/// The text of a turn the words are looked up in: its messages but the one that opened it at a start.
fn scored_text(t: &Value) -> String {
    let text: Vec<&str> = t["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .filter(|m| !m.starts_with(OPENED))
        .collect();
    // A hook's new trailer is metadata, not words by which to rank this turn.
    let mut text = text.join(" ");
    if let Some((body, last)) = text.rsplit_once('\n')
        && stamped_pair(last, SEAT_END).is_some()
        && kept_by_hooks(t)
    {
        let log = body.rsplit_once('\n');
        let body = log.map_or(body, |(before, line)| {
            if line.starts_with(TRANSCRIPT) {
                before
            } else {
                body
            }
        });
        text.truncate(body.len());
    }
    text
}

/// A room's page read as headers in the shape of a page read whole: its `turn_headers` as its `turns`, each with
/// `turn`, `row.author` (the header's `seat`), `row.at`, `row.follows`, the answer link, `end`, messages and standing
/// marks.
/// A page that gives its turns whole (a door that gives no headers) stands as it came.
fn headed(mut page: Value) -> Value {
    if let Some(headers) = page.get("turn_headers").and_then(Value::as_array) {
        let turns = headers
            .iter()
            .map(|h| {
                let mut turn = json!({
                    "turn": h["turn"], "end": h["end"], "messages": h["messages"],
                    "row": {
                        "author": h["seat"], "at": h["at"], "follows": h["follows"],
                        "answers": h["answered"]["message"]
                    },
                    "answered": h["answered"]
                });
                if let Some(marks) = h.get("reactions") {
                    turn["reactions"] = marks.clone();
                }
                turn
            })
            .collect();
        page["turns"] = Value::Array(turns);
    }
    page
}

/// Whether a turn's header shows the hooks kept it whatever its body holds: its first message opened it at a start.
/// An end's turn of its own (`asked: ` first) is told only by its body, so its header is no answer.
fn headed_kept_by_hooks(header: &Value) -> bool {
    header["messages"][0]["text"]
        .as_str()
        .is_some_and(|m| m.starts_with(OPENED))
}

/// The arguments of `talk.read.turn`: the turn `turn` of the room, whole.
fn turn_args(room: &str, turn: &Value) -> String {
    format!("{{\"room\":{},\"turn\":{turn}}}", json!(room))
}

const READ_TURN: &str = "talk.read.turn";
const READ_THREAD: &str = "talk.read.thread";

/// Where one `talk.turn.post` places its turn: on the trunk, inside a named thread (where a trunk
/// fallback or null thread is unrepresentable), or continuing an open turn in place.
#[derive(Clone, Copy, Debug)]
enum PostPlace<'a> {
    NewOnTrunk {
        head: &'a Value,
        answers: Option<&'a str>,
        addressed: &'a [AddressedRef],
    },
    NewInThread {
        thread: &'a str,
        after: &'a str,
        answers: Option<&'a str>,
        addressed: &'a [AddressedRef],
    },
    ContinueTurn {
        continues: &'a Value,
        thread: Option<&'a str>,
        head: &'a Value,
        answers: Option<&'a str>,
        addressed: &'a [AddressedRef],
    },
}

/// Which line a retried post re-reads when contended: the room's trunk head, or one thread's tip.
/// A thread retry never reads the trunk head and never retries `talk.shape_refused`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RetryLine<'a> {
    Trunk,
    Thread(&'a str),
}

impl RetryLine<'_> {
    fn retries_word(self, word: &str) -> bool {
        match self {
            Self::Trunk => RACED.contains(&word),
            Self::Thread(_) => word == "gate.stale",
        }
    }

    fn raced(self, answer: &Value) -> bool {
        end_notice::refusal_word(answer).is_some_and(|word| self.retries_word(word))
    }
}

/// The arguments of `talk.turn.post` built from a typed [`PostPlace`].
fn placed_parts_args(
    room: &str,
    place: PostPlace<'_>,
    texts: &[impl AsRef<str>],
    end: &str,
    host_ended: bool,
) -> String {
    let parts: Vec<_> = texts
        .iter()
        .map(|s| json!({"text": s.as_ref(), "quote": null}))
        .collect();
    let (thread, head, continues, answers, addressed) = match place {
        PostPlace::NewOnTrunk {
            head,
            answers,
            addressed,
        } => (Value::Null, head.clone(), Value::Null, answers, addressed),
        PostPlace::NewInThread {
            thread,
            after,
            answers,
            addressed,
        } => (json!(thread), json!(after), Value::Null, answers, addressed),
        PostPlace::ContinueTurn {
            continues,
            thread,
            head,
            answers,
            addressed,
        } => (
            thread.map_or(Value::Null, |t| json!(t)),
            head.clone(),
            continues.clone(),
            answers,
            addressed,
        ),
    };
    let mut post = json!({
        "placing": {
            "room": room, "thread": thread, "head": head, "answers": answers, "addressed": addressed,
            "once_for": null, "continues": continues, "regenerates": null, "started_session": null
        },
        "parts": parts,
        "end": end
    });
    if host_ended {
        post["host_ended"] = json!(true);
    }
    post.to_string()
}

/// The arguments of `talk.read.thread`: one page of replies in `thread`, oldest first.
fn thread_args(room: &str, thread: &str, after: &Value, rows: Option<usize>) -> String {
    json!({
        "room": room,
        "thread": thread,
        "after": after,
        "rows": rows,
    })
    .to_string()
}

/// The turn a new reply in `thread` follows: the thread's last reply, or `thread` itself when none
/// stands yet.
fn thread_tip(thread: &str, replies: &[Value]) -> String {
    replies
        .last()
        .and_then(|t| t["turn"].as_str())
        .filter(|id| !id.is_empty())
        .unwrap_or(thread)
        .to_string()
}

fn turn_has_message(turn: &Value, message: &str) -> bool {
    turn["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|m| m["message"].as_str() == Some(message))
}

/// Verifies that an answered message belongs to the named thread: to one of its `replies`, or else
/// to its trunk anchor, as `anchor` reads it. A read of the anchor that failed shows no message, so
/// its error is the outcome. When the vault says that the anchor is missing, or is itself a reply
/// turn, lets `talk.turn.post` give the room's own word.
fn verify_answers_in_thread(
    replies: &[Value],
    answers: &str,
    anchor: impl FnOnce() -> Result<Value, String>,
) -> Result<(), String> {
    if replies.iter().any(|turn| turn_has_message(turn, answers)) {
        return Ok(());
    }
    let read = anchor()?;
    let anchor = &read["output"]["turn"];
    let on_trunk = !anchor.is_null() && anchor["row"]["thread"].is_null();
    if on_trunk && !turn_has_message(anchor, answers) {
        return Err(format!(
            "{POST}: refused (talk.link_refused): answers names no message in this thread"
        ));
    }
    Ok(())
}

/// Context lines a start in `thread` shows so the post it answers and recent replies stay visible.
fn thread_context_block(
    room: &str,
    thread: &str,
    anchor: &Value,
    replies: &[Value],
    answers: Option<&str>,
) -> Option<(Vec<String>, Vec<String>, String)> {
    if !anchor["row"]["thread"].is_null() {
        return None;
    }
    let anchor_text = one_line(&whole_text(anchor), 400);
    let anchor_author = view::person(text_of(&anchor["row"]["author"]));
    let root_answered = answers.is_some_and(|m| turn_has_message(anchor, m));
    let mark = if root_answered { " [answered]" } else { "" };
    let mut lines = vec![view::line(format!(
        "- thread {} ({} replies; root by {anchor_author}{mark}): {anchor_text}",
        view::thing(thread),
        replies.len()
    ))];
    let mut refs = vec![format!("turn {thread}")];
    let keep = 8usize;
    let tail_from = replies.len().saturating_sub(keep);
    let mut shown_indices: Vec<usize> = Vec::new();
    if let Some(ans) = answers
        && let Some(idx) = replies.iter().position(|r| turn_has_message(r, ans))
        && idx < tail_from
    {
        shown_indices.push(idx);
    }
    shown_indices.extend(tail_from..replies.len());
    for idx in shown_indices {
        let reply = &replies[idx];
        let id = text_of(&reply["turn"]);
        let author = view::person(text_of(&reply["row"]["author"]));
        let answered = answers.is_some_and(|m| turn_has_message(reply, m));
        let tag = if answered { " [answered]" } else { "" };
        lines.push(view::line(format!(
            "  - reply {} by {author}{tag}: {}",
            view::thing(&*id),
            one_line(&whole_text(reply), 300)
        )));
        if !id.is_empty() {
            refs.push(format!("turn {id}"));
        }
    }
    let call = format!(
        "{READ_THREAD} {}",
        thread_args(room, thread, &Value::Null, Some(READ_ROOM_ROWS))
    );
    Some((lines, refs, call))
}

const POST: &str = "talk.turn.post";

/// The words of a post refused for the turn it follows when another session's turn landed in the room between the
/// read of the head and the post: the shape's (no parent where the room now has turns) and the Gate's (two commits
/// made from one reading of the head, one lands). The shape rule and the Gate are right: the post is told again.
const RACED: [&str; 2] = ["talk.shape_refused", "gate.stale"];
/// How many times a post refused so is told again, the room's head read anew before each.
const POST_AGAIN: usize = 5;

#[cfg(test)]
fn raced(answer: &Value) -> bool {
    RetryLine::Trunk.raced(answer)
}

/// The pause before the `n`th post again (from 1): a few tens of milliseconds, apart for each process, never 200.
fn pause_before(n: usize) {
    let spread = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::from(d.subsec_nanos()))
        ^ u64::from(std::process::id());
    let delay = Duration::from_millis((10 * n as u64 + spread % 40).min(150));
    std::thread::sleep(Deadline::remaining().map_or(delay, |left| left.min(delay)));
}

/// A post's answer: done, or what it said instead.
fn posted_done(posted: Result<Value, String>) -> Result<Value, String> {
    match posted {
        Ok(posted) if posted["answer"] == "done" => Ok(posted),
        Ok(posted) => Err(format!(
            "{POST} answered {}, not done",
            one_line(&posted.to_string(), 300)
        )),
        Err(e) => Err(e),
    }
}

/// The notes of `notes.find`'s hits, in its order (score, then newest), save that of two hits of near rank the newer
/// comes first: a band begins at the best hit left and holds every hit whose score is within NEAR_RANK of it.
fn near_rank_newer_first(hits: &[Value]) -> Vec<&Value> {
    let score = |hit: &Value| hit["score"].as_f64().unwrap_or(0.0);
    let written = |hit: &Value| hit["note"]["written"].as_u64().unwrap_or(0);
    let mut out = Vec::with_capacity(hits.len());
    let mut at = 0;
    while at < hits.len() {
        let floor = score(&hits[at]) * (1.0 - NEAR_RANK);
        let end = hits[at..]
            .iter()
            .position(|hit| score(hit) < floor)
            .map_or(hits.len(), |n| at + n.max(1));
        let mut band: Vec<&Value> = hits[at..end].iter().collect();
        band.sort_by(|a, b| written(b).cmp(&written(a)));
        out.extend(band.into_iter().map(|hit| &hit["note"]));
        at = end;
    }
    out
}

/// When the person's turns in a room page began: the time of each turn it opened with a start (newest first or not).
fn openings_of(page: &Value, person: &Value) -> Vec<u64> {
    page["turns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| {
            t["row"]["author"] == *person
                && t["messages"][0]["text"]
                    .as_str()
                    .is_some_and(|m| m.starts_with(OPENED))
        })
        .filter_map(|t| t["row"]["at"].as_u64())
        .collect()
}

/// Whether a listed note is one the starts keep for themselves: the map of a long start ([`START_MAP_TAG`]) or a mark
/// ended with no turn ([`ENDED_NO_TURN_TAG`]). Both are the person's own notes of kind `research`, read only when asked
/// for by name, and a start lists that kind by its name ([`NEWEST_KINDS`]): it leaves them out itself. A note of any
/// other kind tagged so (a plan, a decision, a result) is one the person wrote: its tag does not leave it out.
fn kept_by_starts(note: &Value) -> bool {
    note["tags"].as_array().is_some_and(|tags| {
        let kept = |kind: &str, tag: &str| note["kind"] == kind && tags.iter().any(|t| t == tag);
        kept(START_MAP_KIND, START_MAP_TAG) || kept(ENDED_NO_TURN_KIND, ENDED_NO_TURN_TAG)
    })
}

/// Of the person's own notes of a kind (newest first), those that say where it stands now: the newest, and every
/// other written in the same turn, since the newest start that opened a turn before it. With no such start, the
/// newest alone.
fn same_turn(own: &[Value], openings: &[u64]) -> Vec<Value> {
    let written = |n: &Value| n["written"].as_u64().unwrap_or(0);
    let Some(newest) = own.first() else {
        return Vec::new();
    };
    match openings
        .iter()
        .copied()
        .filter(|at| *at <= written(newest))
        .max()
    {
        None => vec![newest.clone()],
        Some(since) => own
            .iter()
            .take_while(|n| written(n) >= since)
            .cloned()
            .collect(),
    }
}

/// The state the newest earlier try of a task left, from `tasks.tries`' answer: a line that names the try, how it
/// ended and who held it, then every line of its words as they were written, none cut. Nothing when no try that
/// ended left words.
fn left_lines(seen: &Value) -> Vec<String> {
    let tries = seen
        .pointer("/output/tries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let newest = tries
        .iter()
        .filter(|t| {
            t["ended"]["text"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty())
        })
        .max_by_key(|t| t["number"].as_u64().unwrap_or(0));
    let Some(newest) = newest else {
        return Vec::new();
    };
    let how = ended_how(&newest["ended"]["how"]);
    let text = newest["ended"]["text"].as_str().unwrap_or_default();
    let mut lines = vec![view::line(format!(
        "  the state its try {} left ({how} by {}), in full ({} lines, {} tries in all):",
        text_of(&newest["number"]),
        view::person(text_of(&newest["by"])),
        text.lines().count(),
        tries.len()
    ))];
    lines.extend(text.lines().map(|line| format!("  | {line}")));
    lines
}

/// How a try ended (`tasks.tries`' `ended.how`), in a start's words.
fn ended_how(how: &Value) -> &'static str {
    match how.as_str() {
        Some("GivenBack") => "given back",
        Some("Refused") => "refused",
        Some("SetAside") => "set aside",
        Some("Done") => "done",
        Some("Failed") => "failed",
        _ => "ended",
    }
}

/// The earlier work on a task given to the person that the starter's choice shows, from `tasks.tries`' answer (row
/// tasks-repeat-shows-result-and-check): the result kept from an earlier try ([`kept_lines`]), else the state the
/// newest earlier try left ([`left_lines`]), whole; with `history`, every ended try's words and every note left as a
/// result was set aside after it ([`history_lines`]); with `none`, nothing.
fn earlier_lines(seen: &Value, handoff: Handoff) -> Vec<String> {
    if handoff == Handoff::Nothing {
        return Vec::new();
    }
    let mut lines = kept_lines(seen).unwrap_or_else(|| left_lines(seen));
    if handoff == Handoff::History {
        lines.extend(history_lines(seen));
    }
    lines
}

/// The result kept from an earlier try of a live task repeated after `tasks.redo` or a steering reopen, from
/// `tasks.tries`' answer: the result its `prior_check` names, in full and marked set aside; the check recorded with
/// it ([`check_lines`]); and the reason whoever set it aside gave, when they gave one ([`aside_lines`]). Nothing else:
/// no later try's hand-back, no other result, no later revision's done means. `None`: no result is kept.
fn kept_lines(seen: &Value) -> Option<Vec<String>> {
    let check = seen
        .pointer("/output/prior_check")
        .filter(|check| !check.is_null())?;
    let results = seen.pointer("/output/results").and_then(Value::as_array)?;
    let kept = results
        .iter()
        .find(|entry| entry["result"] == check["result"])?;
    let (text, aside) = (text_of(&kept["text"]), &kept["set_aside"]);
    let mut lines = vec![view::line(format!(
        "  the result its try {} left (done by {} at {}), set aside by {} at {}, in full ({} lines):",
        try_number(seen, &kept["attempt"]),
        view::person(text_of(&kept["by"])),
        text_of(&kept["at"]),
        view::person(text_of(&aside["by"])),
        text_of(&aside["at"]),
        text.lines().count()
    ))];
    lines.extend(text.lines().map(|line| format!("  | {line}")));
    lines.extend(check_lines(check));
    lines.extend(aside_lines(aside));
    Some(lines)
}

/// The result of `task` that waits for the word of `whom`, as the page of `tasks.list` that shows the task holds it: who
/// did it and when, and its words in full. Nothing where none waits, or one waits for another's word.
fn waiting_lines(page: &Value, task: &Value, whom: &Value) -> Vec<String> {
    let waits = page["output"]["waits"].as_array().into_iter().flatten();
    let mut of_the_task = waits.filter(|waits| waits["task"] == *task);
    let review = of_the_task.next().map(|waits| &waits["wait"]["Review"]);
    let Some(review) = review.filter(|review| review["reviewer"] == *whom) else {
        return Vec::new();
    };
    let text = text_of(&review["text"]);
    let mut lines = vec![view::line(format!(
        "  its result waits for your word (done by {} at {}), in full ({} lines):",
        view::person(text_of(&review["by"])),
        text_of(&review["at"]),
        text.lines().count()
    ))];
    lines.extend(text.lines().map(|line| format!("  | {line}")));
    lines
}

/// What a start shows under the line of a task given to the person, each with what it is called and the verb that reads
/// it again: the task's result that waits for the person's word, and the state an earlier try left. A closed task's line
/// says why already: the try the close set aside left nothing of its own.
fn under_a_task(
    line: &str,
    result: Vec<String>,
    mut left: Vec<String>,
) -> Vec<(Vec<String>, &'static str, &'static str)> {
    if line.contains(" given to you by name at the table, closed (") {
        left.clear();
    }
    let mut shown = vec![
        (result, "the result that waits for you of task", TASK_VERB),
        (left, "the state an earlier try left on task", TRIES_VERB),
    ];
    shown.retain(|(under, ..)| !under.is_empty());
    shown
}

/// The number of the try `attempt` names in `tasks.tries`' answer; its id, marked for its line, when the answer gives
/// no such try.
fn try_number(seen: &Value, attempt: &Value) -> String {
    let tries = seen.pointer("/output/tries").and_then(Value::as_array);
    tries
        .into_iter()
        .flatten()
        .find(|t| t["attempt"] == *attempt)
        .map_or_else(|| view::thing(text_of(attempt)), |t| text_of(&t["number"]))
}

/// The check recorded with a kept result (`prior_check`), each part only where it was recorded, never a word of one
/// that was not: the ask or the review behind it; the revision of the brief it was judged against and who judged; and
/// that revision's done means, line by line.
fn check_lines(check: &Value) -> Vec<String> {
    let (behind, judged) = (&check["behind"], &check["judged"]);
    let means: Vec<String> = check["done_means"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|means| {
            text_of(means)
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    let mut lines: Vec<String> = Vec::new();
    lines.extend((!behind.is_null()).then(|| {
        view::line(format!(
            "  recorded with it: the ask or the review {}",
            view::thing(text_of(behind))
        ))
    }));
    lines.extend((!judged.is_null()).then(|| {
        view::line(format!(
            "  recorded with it: judged against revision {} of the brief by {}",
            text_of(&judged["brief_revision"]),
            view::person(text_of(&judged["by"]))
        ))
    }));
    lines.extend((!means.is_empty()).then(|| {
        format!(
            "  recorded with it: the done means of revision {}, in full ({} lines):",
            text_of(&judged["brief_revision"]),
            means.len()
        )
    }));
    lines.extend(means.iter().map(|line| format!("  | {line}")));
    lines
}

/// The reason whoever set a kept result aside gave with it (a redo's, a steering reopen's what is left), as that
/// person's word, line by line; nothing when none was given.
fn aside_lines(aside: &Value) -> Vec<String> {
    let words = aside["why"].as_str().unwrap_or_default();
    if words.trim().is_empty() {
        return Vec::new();
    }
    let mut lines = vec![view::line(format!(
        "  the reason given by {}, who set the result aside ({} lines):",
        view::person(text_of(&aside["by"])),
        words.lines().count()
    ))];
    lines.extend(words.lines().map(|line| format!("  reason: {line}")));
    lines
}

/// With `history` (row tasks-repeat-shows-result-and-check): every try of the task that ended with words, in the order
/// of their numbers, how it ended, who held it and when, and its words in full; then every note left as a result was
/// set aside (a redo's reason, a steering reopen's what is left), whose word it is and when. All of the same
/// `tasks.tries` answer: nothing when no try and no setting aside left words.
fn history_lines(seen: &Value) -> Vec<String> {
    let output = &seen["output"];
    let mut lines = Vec::new();
    for t in output["tries"].as_array().into_iter().flatten() {
        let text = t["ended"]["text"].as_str().unwrap_or_default();
        if !text.trim().is_empty() {
            let (how, by, at) = (
                ended_how(&t["ended"]["how"]),
                view::person(text_of(&t["by"])),
                text_of(&t["ended"]["at"]),
            );
            lines.push(view::line(format!(
                "  history: the words its try {} left ({how} by {by} at {at}), in full ({} lines):",
                text_of(&t["number"]),
                text.lines().count()
            )));
            lines.extend(text.lines().map(|line| format!("  | {line}")));
        }
    }
    for entry in output["results"].as_array().into_iter().flatten() {
        let note = entry["set_aside"]["why"].as_str().unwrap_or_default();
        if !note.trim().is_empty() {
            let (by, at) = (
                view::person(text_of(&entry["set_aside"]["by"])),
                text_of(&entry["set_aside"]["at"]),
            );
            let result = view::thing(text_of(&entry["result"]));
            let count = note.lines().count();
            lines.push(view::line(format!(
                "  history: the note {by} left as it set the result {result} aside at {at}, in full ({count} lines):"
            )));
            lines.extend(note.lines().map(|line| format!("  | {line}")));
        }
    }
    lines
}

/// The lines of an answered question (row m3-question-rows-inside): one that names the ask, the row it is about, who
/// answered and when; then the question and the answer, each whole, line by line.
fn answer_lines(question: &Value) -> Vec<String> {
    let answer = &question["answer"];
    let row = view::thing(text_of(&question["row"]));
    let row = match question["row_line"].as_str() {
        Some(line) => format!("{row} ({})", one_line(line, 200)),
        None => row,
    };
    let mut lines = vec![view::line(format!(
        "- your question {} on the row {row} is answered by {} at {}:",
        view::thing(text_of(&question["ask"])),
        view::person(text_of(&answer["by"])),
        text_of(&answer["at"])
    ))];
    lines.push("  the question, in full:".into());
    lines.extend(
        text_of(&question["question"])
            .lines()
            .map(|line| format!("  | {line}")),
    );
    lines.push("  the answer, in full:".into());
    lines.extend(
        text_of(&answer["text"])
            .lines()
            .map(|line| format!("  | {line}")),
    );
    lines
}

/// The file of a key folder that marks an answer as shown; none for an id that is not plain hex.
fn answer_file(folder: &std::path::Path, ask: &str) -> Option<PathBuf> {
    (!ask.is_empty() && ask.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| folder.join(ANSWERS_SHOWN).join(ask))
}

fn answer_shown(folder: &std::path::Path, ask: &str) -> bool {
    answer_file(folder, ask).is_some_and(|file| file.exists())
}

fn mark_answer_shown(folder: &std::path::Path, ask: &str) {
    if let Some(file) = answer_file(folder, ask) {
        let _ = std::fs::create_dir_all(folder.join(ANSWERS_SHOWN));
        let _ = std::fs::write(file, b"shown\n");
    }
}

/// The first words of the Owner's answer to a lead's ask or request (row m3-lead-sees-answers-and-knows-requests; the
/// carrier's `tools/m3/company_asks.sh answer`): ONE turn of his in the lead's room, addressed to who asked, whose first
/// line is `answer to ask <id> (<kind>): ...` or `answer to request <id> (<kind>): ...`.
pub const ANSWER_TO: &str = "answer to ";
/// What an answer answers, the word after [`ANSWER_TO`].
const ANSWERED: [&str; 2] = ["ask ", "request "];

/// Whether a turn (a header or whole) begins as an answer to an ask or a request does.
fn begins_as_answer(t: &Value) -> bool {
    t["messages"][0]["text"]
        .as_str()
        .and_then(|m| m.strip_prefix(ANSWER_TO))
        .is_some_and(|rest| ANSWERED.iter().any(|w| rest.starts_with(w)))
}

/// Of a room's turns NEWEST first, the ids of the answers to asks and requests that stand after the person's newest
/// ended turn (a turn of its harness the hooks kept, begun after them and Complete: they were shown at its start), newest
/// first; and whether that turn of the person was among them (else older turns may hold more). An answer is a Complete
/// turn of another. A turn the person posts itself in the room (an ask of its own, by `talk.turn.post`) ends no turn.
fn answers_since_ended(turns: &[Value], me: &Value) -> (Vec<Value>, bool) {
    let (ids, reach) = answers_until(turns, me, None);
    (ids, reach == Reach::Ended)
}

/// Where a walk of a room's turns, newest first, for the answers to the person stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    /// At the person's newest ended turn: no older answer is shown.
    Ended,
    /// At the turn a former read back began at ([`ROOMS_READ_BACK`]): what lies at or before it, that read found.
    Through,
    /// At neither: older turns may hold more.
    Neither,
}

/// [`answers_since_ended`], stopping also at the turn `through` (before it, which a former read back took).
fn answers_until(turns: &[Value], me: &Value, through: Option<&Value>) -> (Vec<Value>, Reach) {
    let mut ids = Vec::new();
    if me.is_null() {
        return (ids, Reach::Ended);
    }
    let kept = |t: &Value| {
        t["messages"][0]["text"].as_str().is_some_and(|m| {
            m.starts_with(OPENED) || m.starts_with(ASKED) || m.starts_with(exchange::HEADER)
        })
    };
    for t in turns {
        // The saved cursor can itself be an opening that has since completed.
        if t["row"]["author"] == *me && t["end"] == "Complete" && kept(t) {
            return (ids, Reach::Ended);
        }
        if through.is_some_and(|th| t["turn"] == *th) {
            return (ids, Reach::Through);
        }
        if linked_answers::candidate(t, me) {
            ids.push(t["turn"].clone());
        }
    }
    (ids, Reach::Neither)
}

/// The file of a key folder that keeps the commit of the host's store a start in a room read the turns carried in
/// up to (row m3-late-carried-answer-is-recalled); none for a room id that is not plain hex.
fn arrived_file(folder: &std::path::Path, room: &str) -> Option<PathBuf> {
    (!room.is_empty() && room.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| folder.join(ROOMS_ARRIVED).join(room))
}

/// The file of a key folder that keeps a room's read back; none for a room id that is not plain hex.
fn read_back_file(folder: &std::path::Path, room: &str) -> Option<PathBuf> {
    (!room.is_empty() && room.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| folder.join(ROOMS_READ_BACK).join(room))
}

/// What a former read back of `room` for the person `me` found: the turn it began at, the answers at or before it
/// (newest first) and whether it reached the person's newest ended turn. None when there is none of this person.
fn read_back_of(
    folder: &std::path::Path,
    room: &str,
    me: &Value,
) -> Option<(Value, Vec<Value>, bool)> {
    let kept: Value =
        serde_json::from_str(&std::fs::read_to_string(read_back_file(folder, room)?).ok()?).ok()?;
    // A prefix-only walk could have skipped prose replies behind its cursor.
    if kept["person"] != *me || kept["through"].is_null() || kept["linked"] != true {
        return None;
    }
    Some((
        kept["through"].clone(),
        kept["answers"].as_array()?.clone(),
        kept["ended"].as_bool()?,
    ))
}

/// Keeps what a read back of `room` found (written whole, then moved in place: two starts at once never leave half).
fn keep_read_back(
    folder: &std::path::Path,
    room: &str,
    me: &Value,
    through: &Value,
    answers: &[Value],
    ended: bool,
) {
    let Some(file) = read_back_file(folder, room) else {
        return;
    };
    let _ = std::fs::create_dir_all(folder.join(ROOMS_READ_BACK));
    let new = file.with_extension(format!("{}.new", std::process::id()));
    let text = json!({
        "person": me, "through": through, "answers": answers, "ended": ended, "linked": true
    })
    .to_string();
    if std::fs::write(&new, text).is_ok() && std::fs::rename(&new, &file).is_err() {
        let _ = std::fs::remove_file(&new);
    }
}

/// Whether a turn read whole is addressed to the person: an answer to another seat's ask or request never is.
fn addressed_to(t: &Value, me: &Value) -> bool {
    !me.is_null()
        && t["row"]["addressed_to"]
            .as_array()
            .is_some_and(|to| to.contains(me))
}

/// The block of the answers to the person's asks and requests (oldest first) followed by owed
/// job reports in descending page order: one line that names them, then each room answer with
/// its words whole, then each owed job report line.
#[cfg(test)]
fn answer_block(answers: &[Value], room: &str) -> Vec<String> {
    answer_block_with_reports(answers, Some(room), &[], &BTreeMap::new())
}

/// The same, each answer's `[file]` lines (`files`, by the turn's id) under its words.
fn answer_block_with_reports(
    answers: &[Value],
    room: Option<&str>,
    owed_reports: &[pack_gpu_jobs::forms::ReportItem],
    files: &BTreeMap<String, Vec<String>>,
) -> Vec<String> {
    let total = answers.len() + owed_reports.len();
    if total == 0 {
        return Vec::new();
    }
    let mut lines = vec![format!(
        "the answers to your asks and requests ({total}), shown at each start until a turn of yours begun after the answer has ended:"
    )];
    if let Some(room) = room {
        for t in answers {
            let text = whole_text(t);
            let (what, id) = linked_answers::subject(t, &text);
            // A carried answer (talk.turn.carry_answer, q84): its turn is marked Carried, the carrier's own.
            let carried = if t["row"]["mark"].as_str() == Some("Carried") {
                " (carried, not signed by the Owner)"
            } else {
                ""
            };
            lines.push(view::line(format!(
                "- the answer to your {what} {}: turn {} in room {}, by {}{carried} at {}{} ({} lines):",
                view::thing(id),
                view::thing(text_of(&t["turn"])),
                view::room(room),
                view::person(text_of(&t["row"]["author"])),
                text_of(&t["row"]["at"]),
                marks::of(t),
                text.lines().count()
            )));
            lines.extend(text.lines().map(|line| format!("  | {line}")));
            lines.extend_from_slice(attachments::files_of(files, t));
        }
    }
    for item in owed_reports {
        lines.push(view::line(format!(
            "- job report {} order {} result {}",
            view::thing(item.report.to_hex()),
            view::thing(item.order.to_hex()),
            view::thing(item.handle.to_hex()),
        )));
    }
    lines
}

/// The line of a note found or listed: its id, its title, its kind and its writer.
fn note_line(note: &Value) -> String {
    view::line(note_words(note))
}

/// [`note_line`] as a line that says more of the note takes it, its references marked.
fn note_words(note: &Value) -> String {
    let title = one_line(&text_of(&note["title"]), 200);
    format!(
        "- note {}: \"{title}\" (a note of kind {}, written by {})",
        view::titled(text_of(&note["note"]), &title),
        text_of(&note["kind"]),
        view::person(text_of(&note["writer"]))
    )
}

/// [`note_words`] with `more` said of the note inside its last bracket.
fn note_line_with(note: &Value, more: &str) -> String {
    let words = note_words(note);
    view::line(format!(
        "{}; {more}",
        words.strip_suffix(')').unwrap_or(&words)
    ))
}

impl Hook {
    /// The start's allowance, counted from `started` even after the recall has returned. The opening has as much again,
    /// counted from its own beginning ([`Hook::settle_opening`]).
    fn start_budget(&self) -> Duration {
        self.known_deadline
            .get()
            .unwrap_or(Duration::from_millis(stream::DEFAULT_MS))
    }

    /// The params of one call; with `told`, under its name and with its proof.
    fn params(&self, verb: &str, args: &str, told: Option<&Told>) -> String {
        self.params_at(self.place.as_deref(), verb, args, told)
    }

    /// The params of one call at `place`; with `told`, under its name and with its proof.
    fn params_at(
        &self,
        place: Option<&str>,
        verb: &str,
        args: &str,
        told: Option<&Told>,
    ) -> String {
        let place = place.map(|p| format!(",\"place\":{p}")).unwrap_or_default();
        let told = told
            .map(|t| {
                format!(
                    ",\"call\":{}{}",
                    json!(t.name),
                    t.proof
                        .as_ref()
                        .map(|p| format!(",\"as\":{p}"))
                        .unwrap_or_default()
                )
            })
            .unwrap_or_default();
        let view = view::asked();
        format!(
            "{{\"verb\":{}{place}{told}{view},\"args\":{args}}}",
            json!(verb)
        )
    }

    /// Pages `gpu.report.page` without mutating report state and returns all owed (`Unread`)
    /// job reports in descending `(at, report)` page order. Silently yields empty if the pack
    /// is not installed or the caller lacks `gpu.report.page`.
    fn owed_job_reports(
        &self,
        first: Option<Result<Value, String>>,
    ) -> Vec<pack_gpu_jobs::forms::ReportItem> {
        use pack_gpu_jobs::forms::{ReportPageSeen, ReportState};

        let decode = |reply: &Value| -> Option<ReportPageSeen> {
            let raw = reply["output_raw"].as_str()?;
            let bytes = core_base::hex::decode_vec(raw)?;
            postcard::from_bytes(&bytes).ok()
        };
        let Some(Ok(mut current)) = first else {
            return Vec::new();
        };
        let mut owed = Vec::new();
        let mut seen_cursors = BTreeSet::new();
        loop {
            let Some(page) = decode(&current) else {
                break;
            };
            for item in page.items {
                if matches!(item.state, ReportState::Unread(_)) {
                    owed.push(item);
                }
            }
            let Some((at, report)) = page.next else {
                break;
            };
            if Deadline::remaining() == Some(Duration::ZERO) || !seen_cursors.insert((at, report)) {
                break;
            }
            let Ok(args) = serde_json::to_string(&pack_gpu_jobs::forms::ReportPageAsk {
                after: Some((at, report)),
                limit: 64,
            }) else {
                break;
            };
            match self.call("gpu.report.page", &args) {
                Ok(next_page) => current = next_page,
                Err(_) => break,
            }
        }
        owed
    }

    /// One call at the door, as the hook's person: the call's result, or the refusal in the door's words.
    fn call(&self, verb: &str, args: &str) -> Result<Value, String> {
        result_of(verb, &self.call_raw(verb, args)?)
    }

    /// The Code Mode guide's lines for a seat that may run programs at its place, by the Gate's own listing: ONE read,
    /// which a keyframe start asks for where Code Mode is in force. With no listing the start stands as it is, the
    /// standard error says so, and `help {}` gives the guide.
    fn code_mode_guide(&self) -> Option<Vec<String>> {
        if Deadline::remaining() == Some(Duration::ZERO) {
            return None;
        }
        let listed = match self.call("pack.list_verbs", "null") {
            Ok(listed) => listed,
            Err(e) => {
                eprintln!("oneiron hook: the Code Mode guide is not shown: {e}");
                return None;
            }
        };
        let runs = |verb: &Value| verb["name"] == "codemode.execute" && verb["granted"] == true;
        let guide = code_mode_guide::lines().iter().map(|l| l.to_string());
        let may_run = listed["output"].as_array()?.iter().any(runs);
        may_run.then(|| guide.collect())
    }

    /// One call at the door at an explicit place (for reconciling a prior opening in another room).
    fn call_at(&self, place: Option<&str>, verb: &str, args: &str) -> Result<Value, String> {
        let request = self.params_at(place, verb, args, None);
        let raw = match &self.key {
            None => door::ask_raw(&self.door, "call", &request),
            Some(key) => door::call_as(&self.door, key, &request).map(|(answer, _)| answer),
        }
        .map_err(|e| format!("{verb}: {e}"))?;
        view::heard(verb, &raw);
        result_of(verb, &raw)
    }

    /// The first advertisement precedes recall on a seated door and the post on an owner door.
    fn observe_host_moments(&self, moments: Vec<String>) {
        if let Some(start) = self.initial_limit.borrow_mut().as_mut() {
            start.observe(self, moments);
        }
    }

    fn finish_start_moments(&self, words: &str) {
        let Some(mut start) = self.initial_limit.take() else {
            return;
        };
        // A start refused before recall (for example, no place) had no reply to learn from.
        if start.observed_host_moments.borrow().is_none()
            && !self.silent.get()
            && !exchange::sensitive(words)
        {
            let moments = door::ask_raw(&self.door, "status", "{}")
                .map(|reply| host_door_client::answers::host_moments(&reply))
                .unwrap_or_default();
            start.observe(self, moments);
        }
        start.fire(self, "after");
    }

    /// Fires a host lifecycle moment over the door, failing open on older doors, TestDoor,
    /// or elapsed deadlines so existing hook flows never break.
    fn fire_host_moment(&self, moment: &str, phase: &str, args: Value) -> Option<Value> {
        if self.silent.get()
            || Deadline::remaining() == Some(Duration::ZERO)
            || self.known_deadline.get().is_some_and(|limit| {
                Deadline::now().saturating_duration_since(self.started) >= limit
            })
        {
            return None;
        }
        match send_host_moment(
            &self.door,
            self.key.as_ref(),
            self.place.as_deref(),
            moment,
            phase,
            args,
        ) {
            Ok(value) => value,
            Err(err) => {
                if err.to_string().contains(door::PATH_SILENT) {
                    self.silent.set(true);
                }
                None
            }
        }
    }

    /// One call at the door, as the hook's person: the door's answer as it came (`result` or `error`).
    fn call_raw(&self, verb: &str, args: &str) -> Result<Value, String> {
        let request = self.params(verb, args, None);
        let answer = match &self.key {
            None => door::ask_raw(&self.door, "call", &request),
            Some(key) => door::call_as(&self.door, key, &request).map(|(answer, _)| answer),
        };
        let silent = |e: &std::io::Error| e.to_string().contains(door::PATH_SILENT);
        self.silent.set(answer.as_ref().is_err_and(silent));
        answer
            .inspect(|answer| view::heard(verb, answer))
            .map_err(|e| format!("{verb}: {e}"))
    }

    /// The room's head as it stands now: its newest page of one turn.
    fn head_now(&self, room: &str) -> Result<Value, String> {
        let page = self.call(
            "talk.read.room",
            &newest_room_args(room, &Value::Null, Some(1)),
        )?;
        Ok(page.pointer("/output/head").cloned().unwrap_or(Value::Null))
    }

    fn retry_line(&self) -> RetryLine<'_> {
        match self.placing.thread() {
            Some(thread) => RetryLine::Thread(thread),
            None => RetryLine::Trunk,
        }
    }

    fn new_post_args(&self, room: &str, head: &Value, text: &str, end: &str) -> String {
        self.new_post_args_in(room, self.placing.thread(), head, &[text], end, false)
    }

    fn new_post_args_in(
        &self,
        room: &str,
        target_thread: Option<&str>,
        head: &Value,
        texts: &[impl AsRef<str>],
        end: &str,
        host_ended: bool,
    ) -> String {
        let place = self.placing.new_turn(target_thread, head);
        placed_parts_args(room, place, texts, end, host_ended)
    }

    /// Finishes paginating `talk.read.thread` starting from an already-read first page.
    fn read_thread_rest(
        &self,
        room: &str,
        thread: &str,
        mut turns: Vec<Value>,
        mut after: Value,
        mut person: Value,
    ) -> Result<(Vec<Value>, Value), String> {
        while !after.is_null() {
            let page = self.call(
                READ_THREAD,
                &thread_args(room, thread, &after, Some(READ_ROOM_ROWS)),
            )?;
            if person.is_null() {
                person = page
                    .pointer("/receipt/actor/id")
                    .cloned()
                    .unwrap_or(Value::Null);
            }
            let out = page.get("output").cloned().unwrap_or(Value::Null);
            turns.extend(out["turns"].as_array().cloned().unwrap_or_default());
            match &out["next_after"] {
                Value::Null => break,
                next if *next == after => {
                    return Err(format!(
                        "{READ_THREAD} gave the page after {after} again, after {} turns",
                        turns.len()
                    ));
                }
                next => after = next.clone(),
            }
        }
        Ok((turns, person))
    }

    /// Reads all replies in `thread` oldest-first, along with the caller's actor id.
    fn read_thread_all(&self, room: &str, thread: &str) -> Result<(Vec<Value>, Value), String> {
        let page = self.call(
            READ_THREAD,
            &thread_args(room, thread, &Value::Null, Some(READ_ROOM_ROWS)),
        )?;
        self.read_thread_from(room, thread, &page)
    }

    /// [`Self::read_thread_all`] from its first page, already read.
    fn read_thread_from(
        &self,
        room: &str,
        thread: &str,
        page: &Value,
    ) -> Result<(Vec<Value>, Value), String> {
        let person = page
            .pointer("/receipt/actor/id")
            .cloned()
            .unwrap_or(Value::Null);
        let out = &page["output"];
        let turns = out["turns"].as_array().cloned().unwrap_or_default();
        self.read_thread_rest(room, thread, turns, out["next_after"].clone(), person)
    }

    /// The thread's newest turn as it stands now (or `thread` itself when empty).
    fn thread_head_now(&self, room: &str, thread: &str) -> Result<Value, String> {
        let (replies, _) = self.read_thread_all(room, thread)?;
        Ok(json!(thread_tip(thread, &replies)))
    }

    /// The replies of `thread`, NEWEST first for `EndMatcher`, along with the thread's tip (never
    /// the room's trunk head) and the caller's actor id.
    pub(super) fn thread_turns(
        &self,
        room: &str,
        thread: &str,
    ) -> Result<(Vec<Value>, Value, Value), String> {
        let (mut replies, person) = self.read_thread_all(room, thread)?;
        let tip = json!(thread_tip(thread, &replies));
        replies.reverse();
        Ok((replies, tip, person))
    }

    /// Verifies that `answers` belongs to `thread`, whose `replies` were read, reading its trunk
    /// anchor when none of them holds it ([`verify_answers_in_thread`]).
    pub(super) fn check_answers_in_thread(
        &self,
        room: &str,
        thread: &str,
        answers: &str,
        replies: &[Value],
    ) -> Result<(), String> {
        verify_answers_in_thread(replies, answers, || {
            self.call(READ_TURN, &turn_args(room, &json!(thread)))
        })
    }

    /// A START THAT OPENS NO TURN GIVES THE ROOM NO POST TO JUDGE: each name it was told is looked
    /// up, and one that a post would be refused for is refused here in the same word. `anchor` is
    /// the read of the turn its thread hangs off.
    fn look_up_placing(&self, room: &str, anchor: &Result<Value, String>) -> Result<(), String> {
        let refused = |flag: &str, word: &str, names: &str| {
            Err(format!("{flag}: refused ({word}): it names {names}"))
        };
        if self.placing.thread().is_some() {
            let anchor = match anchor {
                Ok(read) => &read["output"]["turn"],
                // The thread's page was read, so the seat is in the room: in this word its read of a
                // turn says that it is not shown that turn there.
                Err(e) if refusal_code(e) == Some("talk.not_in_room") => &Value::Null,
                Err(e) => return Err(e.clone()),
            };
            if anchor.is_null() {
                let none = "no turn shown in this room";
                return refused("--thread", "talk.link_refused", none);
            }
            if !anchor["row"]["thread"].is_null() {
                let reply = "a reply, and a thread hangs off a turn of the trunk";
                return refused("--thread", "talk.shape_refused", reply);
            }
        } else if let Some(answers) = self.placing.answers() {
            let holds = |turn: &Value| turn_has_message(turn, answers);
            let (turns, ..) = self.room_turns(room, |turn, _| holds(turn))?;
            if !turns.iter().any(holds) {
                let none = "no message shown in this room";
                return refused("--answers", "talk.link_refused", none);
            }
        }
        if self.placing.addressed().is_empty() {
            return Ok(());
        }
        let of = json!({"of": room, "within": {"from": null, "until": null}, "labels": true});
        let roster = self.call("scope.read_roster", &of.to_string())?;
        let mut addressed = self.placing.addressed().iter();
        if !addressed.all(|who| who.names_one_of(&roster["output"])) {
            let whom = "somebody who is no one person in this room now";
            return refused("--addressed", "talk.not_in_room", whom);
        }
        Ok(())
    }

    /// A new turn's post in the room or thread, retrying only along `line`.
    fn post_after_head_on(
        &self,
        room: &str,
        line: RetryLine<'_>,
        first: Result<Value, String>,
        args_after: impl Fn(&Value) -> String,
    ) -> (Result<Value, String>, usize) {
        let (answer, tries) = self.post_after_head_raw_on(room, line, first, args_after);
        let posted = posted_done(answer.and_then(|answer| result_of(POST, &answer)));
        (posted, tries)
    }

    /// [`Self::post_after_head_on`] with the last answer as the door gave it (`result` or `error`).
    fn post_after_head_raw_on(
        &self,
        room: &str,
        line: RetryLine<'_>,
        first: Result<Value, String>,
        args_after: impl Fn(&Value) -> String,
    ) -> (Result<Value, String>, usize) {
        let mut answer = first;
        let mut tries = 1;
        while tries <= POST_AGAIN && answer.as_ref().is_ok_and(|a| line.raced(a)) {
            pause_before(tries);
            tries += 1;
            let next_head = match line {
                RetryLine::Trunk => self.head_now(room),
                RetryLine::Thread(thread) => self.thread_head_now(room, thread),
            };
            answer = next_head.and_then(|head| self.call_raw(POST, &args_after(&head)));
        }
        (answer, tries)
    }

    /// THE MAP IS READ AT THE VAULT'S DOOR (row m3-short-start-map-read-at-the-door): keeps the whole map of a start
    /// whose head is shortened in the person's ONE map note at this place ([`START_MAP_TAG`]) and gives the start as
    /// `render` shows it with the read of that note named, and its map. The note is found by a list that names its
    /// kind; none of the person's: it is made with the map (rendered first with an id of the same length, which gives
    /// the same map), else rewritten in place. One write at the door; a second only when the made note's id is of
    /// another length.
    fn keep_map(
        &self,
        whom: &Value,
        render: impl Fn(&str) -> (Vec<String>, Vec<String>),
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let read_of = |note: &Value| {
            let call = Part::document("", 0, String::new(), note, None).call;
            call.strip_prefix(READ_AGAIN).unwrap_or(&call).to_string()
        };
        let text_of_map = |map: &[String]| map.iter().map(|l| format!("{l}\n")).collect::<String>();
        let listed = self.call(
            "notes.list",
            &json!({ "kind": START_MAP_KIND, "tag": START_MAP_TAG, "about": null, "count": 4 })
                .to_string(),
        )?;
        let own = listed["output"].as_array().into_iter().flatten().find(|n| {
            !whom.is_null()
                && n["writer"] == *whom
                && n["tags"]
                    .as_array()
                    .is_some_and(|tags| tags.iter().any(|t| t == START_MAP_TAG))
        });
        let edit = |note: &Value, map: &[String]| {
            let args = json!({ "entity": note, "replace": text_of_map(map), "at": null, "source": "Observed", "written_from": [] });
            self.call(DOCUMENT_EDIT, &args.to_string()).map(|_| ())
        };
        match own {
            Some(own) => {
                let note = own["note"].clone();
                let (shown, map) = render(&read_of(&note));
                edit(&note, &map)?;
                Ok((shown, map))
            }
            None => {
                let (_, first) = render(&read_of(&json!("0".repeat(66))));
                let args = json!({
                    "kind": START_MAP_KIND, "title": START_MAP_TITLE, "text": text_of_map(&first), "tags": [START_MAP_TAG], "about": [],
                    "overrides": { "extraction": null, "level": START_MAP_LEVEL, "retention": null, "archive_after_days": null },
                    "source": "Observed", "written_from": [], "origin": null
                });
                let made = self.call(NOTE_WRITE, &args.to_string())?;
                let note = made
                    .pointer("/output/note")
                    .cloned()
                    .filter(|n| !n.is_null())
                    .ok_or_else(|| format!("{NOTE_WRITE}: no note in its answer"))?;
                let (shown, map) = render(&read_of(&note));
                if map != first {
                    edit(&note, &map)?;
                }
                Ok((shown, map))
            }
        }
    }

    fn told(&self, n: usize) -> Result<Vec<Told>, String> {
        match &self.key {
            None => Ok((0..n)
                .map(|_| Told {
                    name: door::fresh_name(),
                    proof: None,
                })
                .collect()),
            // Fresh names: their challenge needs no beat before it (row hole-hook-start-time-red-on-head).
            Some(key) => {
                let (proofs, moments) = door::fresh_proofs_as_with_moments(&self.door, key, n)
                    .map_err(|e| e.to_string())?;
                self.observe_host_moments(moments);
                Ok(proofs
                    .into_iter()
                    .map(|(name, proof)| Told {
                        name,
                        proof: Some(proof),
                    })
                    .collect())
            }
        }
    }

    /// What the door answered a call told with its proof, as [`Hook::call`] gives it. A call the Gate wants an act
    /// of the key signed for first is told again under its name the long way ([`door::call_as`]).
    fn answered(
        &self,
        verb: &str,
        args: &str,
        told: &Told,
        answer: Value,
    ) -> Result<Value, String> {
        let mut reply = self.answered_raw(verb, args, told, answer)?;
        take_result(verb, &mut reply)
    }

    /// What the door answered a call told with its proof, as it came (`result` or `error`), after any acts the Gate
    /// wanted signed first.
    fn answered_raw(
        &self,
        verb: &str,
        args: &str,
        told: &Told,
        answer: Value,
    ) -> Result<Value, String> {
        let answer = match &self.key {
            Some(key)
                if answer.pointer("/error/data/word").and_then(Value::as_str)
                    == Some(door::SIGN_THIS_FIRST) =>
            {
                let again = self.params(
                    verb,
                    args,
                    Some(&Told {
                        name: told.name.clone(),
                        proof: None,
                    }),
                );
                door::call_as(&self.door, key, &again)
                    .map(|(answer, _)| answer)
                    .map_err(|e| format!("{verb}: {e}"))
            }
            _ => Ok(answer),
        };
        answer.inspect(|answer| view::heard(verb, answer))
    }

    /// The turns of the room, NEWEST first, as `talk.read.room` gives them page by page from the head back (order
    /// NewestFirst; the oldest page is the one with no `next_after`), until a page holds a turn `wanted` (of the turn
    /// and the person the read was answered to) holds of: a recent turn is found on the first page however long the
    /// room is, and only a turn that is not there reads the room to its oldest page. With them, this machine's head
    /// (as the last page read names it) and that person. A page that would start again where the one before it
    /// started is an error that says where the read stopped, never a whole room.
    fn room_turns(
        &self,
        room: &str,
        wanted: impl Fn(&Value, &Value) -> bool,
    ) -> Result<(Vec<Value>, Value, Value), String> {
        let (mut turns, mut after) = (Vec::new(), Value::Null);
        // The first page is small (row m3-talk-turn-plan-flat-in-old-vault): the turn sought is the newest as a rule
        // (a start opened it), so the end reads a few turns, not a page of the room's size; the pages after it are the
        // room's size, and the turns read until the one sought, newest first, are the same.
        let mut rows = Some(ROOM_TURNS_FIRST);
        loop {
            let page = self.call(
                "talk.read.room",
                &newest_room_args(room, &after, rows.take()),
            )?;
            let person = page
                .pointer("/receipt/actor/id")
                .cloned()
                .unwrap_or(Value::Null);
            let page = page.get("output").cloned().unwrap_or(Value::Null);
            let read = page["turns"].as_array().cloned().unwrap_or_default();
            let found = read.iter().any(|t| wanted(t, &person));
            turns.extend(read);
            match &page["next_after"] {
                Value::Null => return Ok((turns, page["head"].clone(), person)),
                _ if found => return Ok((turns, page["head"].clone(), person)),
                next if *next == after => {
                    return Err(format!(
                        "talk.read.room gave the page before {after} again, after {} turns: the turns before it are not read",
                        turns.len()
                    ));
                }
                next => after = next.clone(),
            }
        }
    }

    /// The answers to the person's asks and requests since its newest ended turn, of the room's newest page `newest`
    /// (headers, newest first) and of its older pages (from `after`), read on only until a page holds the person's
    /// newest Complete turn, or the turn a former read back of this seat began at (row
    /// m3-first-start-reads-no-whole-room-back): what that read back found at or before it is taken from the key
    /// folder ([`ROOMS_READ_BACK`]), so a first start reads only the pages written since, however long the room. What
    /// it found is kept there again, from the newest turn now. A room whose newest page holds that turn of the person
    /// reads none of them (and is not called here).
    fn answers_read_back(
        &self,
        room: &str,
        pages: &mut owner_words::Pages,
        me: &Value,
    ) -> Result<Vec<Value>, String> {
        let folder = self.folder.as_deref();
        let former = folder.and_then(|f| read_back_of(f, room, me));
        let through = former.as_ref().map(|(through, _, _)| through);
        let (mut ids, mut reach, mut n) = (Vec::new(), Reach::Neither, 0);
        let mut top = Value::Null;
        while reach == Reach::Neither
            && let Some(page) = pages.page(n)?
        {
            let turns = page["turns"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            if n == 0 {
                top = turns.first().map_or(Value::Null, |t| t["turn"].clone());
            }
            let (more, r) = answers_until(turns, me, through);
            ids.extend(more);
            reach = r;
            n += 1;
        }
        let ended = match (reach, former) {
            (Reach::Through, Some((_, answers, ended))) => {
                ids.extend(answers);
                ended
            }
            (reach, _) => reach == Reach::Ended,
        };
        if let Some(folder) = folder.filter(|_| !top.is_null()) {
            keep_read_back(folder, room, me, &top, &ids, ended);
        }
        Ok(ids)
    }

    /// The params of the door's `arrived` for `room`: after the commit `kept` (none: 0), proved by `told`.
    fn arrived_params(&self, room: &str, kept: Option<u64>, told: &[Told]) -> Value {
        let calls: Vec<Value> = told
            .iter()
            .filter_map(|t| Some(json!({"call": t.name, "as": t.proof.clone()?})))
            .collect();
        let place: Value = self
            .place
            .as_deref()
            .and_then(|p| serde_json::from_str(p).ok())
            .unwrap_or(Value::Null);
        json!({"room": room, "after": kept.unwrap_or(0), "place": place, "calls": calls})
    }

    /// The commit the key folder keeps for `room` ([`ROOMS_ARRIVED`]), whoever it was kept for: what a start asks
    /// `arrived` after in its line of calls (the person is known after it, and [`Hook::arrived_answers`] judges).
    fn arrived_kept(&self, room: &str) -> Option<Option<u64>> {
        let file = self.folder.as_deref().and_then(|f| arrived_file(f, room))?;
        Some(
            std::fs::read_to_string(&file)
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|kept| kept["commit"].as_u64()),
        )
    }

    /// The turns that came into `room` from another machine since this person's last start in it, as the host's
    /// store took them in (its feed by commit: the door's `arrived`, after the commit the key folder keeps in
    /// [`ROOMS_ARRIVED`]), with those of them that may be answers to the person: a turn on the room's newest page
    /// `newest` only when its header shows a possible answer; a turn not on it, by its id (it is read whole and shown
    /// only when it is an answer addressed to the person). The commit now is for [`Hook::keep_arrived`] to keep, so
    /// each comes in once. No commit kept (a first start, a missing or cut-short file): none, and the commit now. A
    /// feed that no longer keeps what follows the kept commit (or a host that does not answer `arrived`): none, and the
    /// room's read back ([`ROOMS_READ_BACK`]) is dropped, so the room is read back once.
    /// `asked`: what the start's line of calls was answered for `arrived` ([`Hook::arrived_params`]), when it was
    /// asked there (row hole-hook-start-time-red-on-head): no request more; a door that answered it not, the request
    /// of its own as before.
    fn arrived_answers(
        &self,
        room: &str,
        newest: &[Value],
        me: &Value,
        unread: &mut Vec<Unread>,
        asked: Option<Value>,
    ) -> Arrived {
        let (Some(folder), Some(file)) = (
            self.folder.as_deref(),
            self.folder.as_deref().and_then(|f| arrived_file(f, room)),
        ) else {
            return Arrived::default();
        };
        if me.is_null() {
            return Arrived::default();
        }
        let kept: Option<u64> = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .filter(|kept| kept["person"] == *me)
            .and_then(|kept| kept["commit"].as_u64());
        let answer = match asked {
            Some(answer) => Ok(answer),
            None => {
                // The door names a turn only to a reader who may read it (row m3-arrived-ids-held-to-the-roster): the
                // key's proofs for the reads it makes as this person, one a turn; more turns than proofs, and the room
                // is read back. With no commit kept no turn is shown (below): the commit alone is asked, with no proof.
                let told = match (self.key.is_some() && kept.is_some())
                    .then(|| self.told(ARRIVED_PROOFS))
                    .transpose()
                {
                    Ok(told) => told.unwrap_or_default(),
                    Err(e) => {
                        unread.push(Unread::of(
                            "the turns carried into the room since your last start",
                            &e,
                        ));
                        return Arrived::default();
                    }
                };
                door::ask(
                    &self.door,
                    "arrived",
                    &self.arrived_params(room, kept, &told),
                )
            }
        };
        let read = match answer {
            Ok(answer) if answer["result"].is_object() => answer["result"].clone(),
            Ok(answer) => {
                let _ = std::fs::remove_file(&file);
                if kept.is_some() {
                    unread.push(Unread::of(
                        "the turns carried into the room since your last start",
                        &text_of(&answer["error"]["message"]),
                    ));
                }
                return Arrived::default();
            }
            Err(e) => {
                unread.push(Unread::of(
                    "the turns carried into the room since your last start",
                    &e.to_string(),
                ));
                return Arrived::default();
            }
        };
        if read["kept"] == false {
            if let Some(file) = read_back_file(folder, room) {
                let _ = std::fs::remove_file(file);
            }
        }
        let commit = read["commit"].as_u64();
        if kept.is_none() {
            return Arrived {
                lost: true,
                commit,
                ..Arrived::default()
            };
        }
        let turns = read["turns"].as_array().cloned().unwrap_or_default();
        let may_answer = |id: &&Value| {
            newest
                .iter()
                .find(|t| t["turn"] == **id)
                .is_none_or(|t| linked_answers::candidate(t, me))
        };
        Arrived {
            answers: turns.iter().filter(may_answer).cloned().collect(),
            turns,
            lost: read["kept"] == false,
            commit,
        }
    }

    /// Keeps the commit the turns that came into `room` were told up to, for this person's next start.
    fn keep_arrived(&self, room: &str, me: &Value, commit: u64) {
        let folder = self.folder.as_deref();
        let Some((folder, file)) = folder.and_then(|f| Some((f, arrived_file(f, room)?))) else {
            return;
        };
        let _ = std::fs::create_dir_all(folder.join(ROOMS_ARRIVED));
        let new = file.with_extension(format!("{}.new", std::process::id()));
        if std::fs::write(&new, json!({"person": me, "commit": commit}).to_string()).is_ok()
            && std::fs::rename(&new, &file).is_err()
        {
            let _ = std::fs::remove_file(&new);
        }
    }

    /// The turns of `room` that `turns` name (their ids), each whole as `talk.read.turn` gives it, in their order: ONE
    /// request at the door for all of them, after the one that gives the key's proofs for them (row
    /// t2-17-start-transfers-what-it-shows: a start reads whole only the turns it may show). A turn the reader is not
    /// shown is left out; none named, no request.
    fn whole_turns(&self, room: &str, turns: &[Value]) -> Result<Vec<Value>, String> {
        if turns.is_empty() {
            return Ok(Vec::new());
        }
        let args: Vec<String> = turns.iter().map(|turn| turn_args(room, turn)).collect();
        let told = self.told(args.len())?;
        let params: Vec<String> = args
            .iter()
            .zip(&told)
            .map(|(args, told)| self.params(READ_TURN, args, Some(told)))
            .collect();
        let answers =
            door::ask_calls(&self.door, &params).map_err(|e| format!("{READ_TURN}: {e}"))?;
        let mut whole = Vec::new();
        for ((args, told), answer) in args.iter().zip(&told).zip(answers) {
            let read = self.answered(READ_TURN, args, told, answer)?;
            if let Some(turn) = read.pointer("/output/turn").filter(|t| !t.is_null()) {
                self.note_turn_files(&read);
                whole.push(turn.clone());
            }
        }
        Ok(whole)
    }

    /// The turns of `may_show` (headers of the room's newest page) scored by `terms` on ONE page of the room's newest
    /// turns cut to [`SCORE_BYTES`] a message (row t3-09-recall-no-match): those the page gives whole, as it gives them
    /// (they are scored as they stand), and the ids of the others to read whole: a cut turn whose cut text holds one of
    /// the terms, and a turn the page does not hold (a turn posted since pushed it off). A cut turn whose cut text holds
    /// none is not read. When the page is refused, every turn is to be read whole.
    fn scored_on_a_cut_page(
        &self,
        room: &str,
        may_show: &[&Value],
        terms: &BTreeSet<String>,
    ) -> (Vec<Value>, Vec<Value>) {
        if may_show.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let page = match self.call(
            "talk.read.room",
            &newest_cut_args(room, ROOM_TURNS, SCORE_BYTES),
        ) {
            Ok(page) => headed(page.get("output").cloned().unwrap_or(Value::Null)),
            Err(_) => {
                return (
                    Vec::new(),
                    may_show.iter().map(|t| t["turn"].clone()).collect(),
                );
            }
        };
        let cut = page["turns"].as_array().cloned().unwrap_or_default();
        self.attachments.borrow_mut().record(page.get("turn_files"));
        let (mut whole, mut to_read) = (Vec::new(), Vec::new());
        for t in may_show {
            match cut.iter().find(|c| c["turn"] == t["turn"]) {
                Some(c) if shown_whole(c) => whole.push(c.clone()),
                Some(c) if held_of(terms, &scored_text(c)) == 0 => {}
                _ => to_read.push(t["turn"].clone()),
            }
        }
        (whole, to_read)
    }

    /// Continues an open turn in place with the hook's explicit placing (`answers`/`addressed`)
    /// and thread preserved.
    #[allow(clippy::too_many_arguments)]
    fn post_continue(
        &self,
        room: &str,
        target_thread: Option<&str>,
        head: &Value,
        continues: &Value,
        texts: &[String],
        end: &str,
        host_ended: bool,
    ) -> EndPost {
        let continue_head = if target_thread.is_some() {
            continues
        } else {
            head
        };
        let place = PostPlace::ContinueTurn {
            continues,
            thread: target_thread,
            head: continue_head,
            answers: self.placing.answers(),
            addressed: self.placing.addressed(),
        };
        let args = placed_parts_args(room, place, texts, end, host_ended);
        EndPost::from_raw(self.call_raw(POST, &args))
    }

    /// Posts the fixed unkept notice onto an open turn (host-ended, no user answers/addressed).
    fn post_continue_notice(
        &self,
        room: &str,
        target_thread: Option<&str>,
        head: &Value,
        continues: &Value,
        texts: &[String],
    ) -> EndPost {
        let continue_head = if target_thread.is_some() {
            continues
        } else {
            head
        };
        let place = PostPlace::ContinueTurn {
            continues,
            thread: target_thread,
            head: continue_head,
            answers: None,
            addressed: &[],
        };
        let args = placed_parts_args(room, place, texts, "Incomplete", true);
        EndPost::from_raw(self.call_raw(POST, &args))
    }

    /// The post that closes a turn its session's next ask cut: whatever it says is the host's own.
    #[allow(clippy::too_many_arguments)]
    fn post_at(
        &self,
        place: Option<&str>,
        room: &str,
        thread: Option<&str>,
        head: &Value,
        continues: &Value,
        texts: &[String],
        end: &str,
    ) -> Result<Value, String> {
        let post_place = PostPlace::ContinueTurn {
            continues,
            thread,
            head,
            answers: None,
            addressed: &[],
        };
        let args = placed_parts_args(room, post_place, texts, end, true);
        posted_done(self.call_at(place, POST, &args))
    }

    /// The plan's text as a start shows it, from `read`, the first slice of it (row t24-start-hook-plan-bytes): the
    /// next slices are read, at the version the first was read at, only while what was read shows no more than
    /// [`PLAN_SHOWN`] characters and text is left (a text of long whitespace). What is shown is what the whole text
    /// shows. An answer with no `next_offset` (a door that gives the whole text) is the whole text.
    fn plan_shown(&self, id: &Value, read: &Value, unread: &mut Vec<Unread>) -> String {
        let mut text = read["text"].as_str().unwrap_or_default().to_owned();
        let mut next = read["next_offset"].as_u64();
        while let Some(offset) = next.filter(|_| flat_chars(&text) <= PLAN_SHOWN) {
            match self.call(
                "memory.read_document_at",
                &plan_slice(id, &read["version"], offset),
            ) {
                Ok(more) => {
                    text.push_str(more["output"]["text"].as_str().unwrap_or_default());
                    next = more["output"]["next_offset"]
                        .as_u64()
                        .filter(|n| *n > offset);
                }
                Err(e) => {
                    unread.push(Unread::of("the rest of the plan's text", &e));
                    return format!("{}...", one_line(&text, PLAN_SHOWN));
                }
            }
        }
        one_line(&text, PLAN_SHOWN)
    }

    /// What the plan's line says after `your newest plan`, from the read of its text (`answer`), its version marked for
    /// that line.
    fn plan_suffix(
        &self,
        id: &Value,
        answer: Result<Value, String>,
        unread: &mut Vec<Unread>,
    ) -> String {
        match answer {
            Ok(read) => {
                let read = &read["output"];
                format!(
                    ", at its version {}): {}",
                    view::thing(text_of(&read["pin"])),
                    self.plan_shown(id, read, unread)
                )
            }
            Err(e) => {
                unread.push(Unread::of("the plan's text", &e));
                ")".into()
            }
        }
    }

    /// The charter's text as a start shows it, from `read`, its first slice (row m3-long-charter-shown-whole): the
    /// slices after it, of [`DIRECTION_SHOWN`] characters each, at the version the first was read at, to its end or to
    /// [`CHARTER_SHOWN`] characters, all in ONE request at the door after the one that gives the key's proofs for them;
    /// joined in their order, so the text is shown in order and once. With it, the character it stops at while text is
    /// left after it (`None`: the whole charter). A slice refused stops the text where it stood, and it is named among
    /// what was not read. An answer with no `next_offset` (a door that gives the whole text) is the whole text.
    fn charter_whole(
        &self,
        id: &Value,
        read: &Value,
        unread: &mut Vec<Unread>,
    ) -> (String, Option<u64>) {
        let first = read["text"].as_str().unwrap_or_default();
        let Some(mut next) = read["next_offset"].as_u64() else {
            let cut = first
                .char_indices()
                .nth(CHARTER_SHOWN as usize)
                .map(|(at, _)| at);
            return (
                first[..cut.unwrap_or(first.len())].to_owned(),
                cut.map(|_| CHARTER_SHOWN),
            );
        };
        let mut text = first.to_owned();
        let end = read["chars"]
            .as_u64()
            .unwrap_or(CHARTER_SHOWN)
            .min(CHARTER_SHOWN);
        let step = DIRECTION_SHOWN as u64;
        let args: Vec<String> = (next..end)
            .step_by(DIRECTION_SHOWN)
            .map(|at| document_slice(id, &read["version"], at, step.min(end - at)))
            .collect();
        if args.is_empty() {
            return (text, Some(next));
        }
        let verb = "memory.read_document_at";
        let answers = self.told(args.len()).and_then(|told| {
            let params: Vec<String> = args
                .iter()
                .zip(&told)
                .map(|(a, t)| self.params_at(self.place.as_deref(), verb, a, Some(t)))
                .collect();
            let answers =
                door::ask_calls(&self.door, &params).map_err(|e| format!("{verb}: {e}"))?;
            Ok(args
                .iter()
                .zip(&told)
                .zip(answers)
                .map(|((a, t), answer)| {
                    self.answered_raw(verb, a, t, answer)
                        .and_then(|answer| result_of(verb, &answer))
                })
                .collect::<Vec<_>>())
        });
        match answers {
            Ok(answers) => {
                for answer in answers {
                    match answer {
                        Ok(more) => {
                            text.push_str(more["output"]["text"].as_str().unwrap_or_default());
                            match more["output"]["next_offset"].as_u64() {
                                Some(at) => next = at,
                                None => return (text, None),
                            }
                        }
                        Err(e) => {
                            unread.push(Unread::of("the rest of the charter's text", &e));
                            return (text, Some(next));
                        }
                    }
                }
                (text, Some(next))
            }
            Err(e) => {
                unread.push(Unread::of("the rest of the charter's text", &e));
                (text, Some(next))
            }
        }
    }

    fn room_recall(
        &self,
        room: &str,
        page: Value,
        me: &Value,
        check_first: bool,
        words: &[String],
        count: usize,
        found_any: bool,
        arrived_asked: Option<Value>,
        board: Option<&mut frame::Frame>,
        cut_page: bool,
    ) -> RoomRecall {
        let mut recalled = Vec::new();
        let mut parts = Vec::new();
        let mut lines = Vec::new();
        let mut unread = Vec::new();
        let mut sign = Sign::Later;
        let mut last_turns = Vec::new();
        let mut unkept_lines = Vec::new();
        let head = Some(page["head"].clone());
        let headers = page["turns"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if check_first && !me.is_null() {
            sign = match headers
                .iter()
                .position(|t| t["row"]["author"] == *me && headed_kept_by_hooks(t))
            {
                None => Sign::First,
                Some(i) => Sign::Ask {
                    turn: headers[i]["turn"].clone(),
                    after: if i == 0 {
                        Value::Null
                    } else {
                        headers[i - 1]["turn"].clone()
                    },
                },
            };
            last_turns = headers
                .iter()
                .filter(|t| t["row"]["author"] == *me && t["end"] == "Complete")
                .take(FIRST_TURNS)
                .cloned()
                .collect();
        }
        // The person's turns that were closed with no answer (the transcript was not read, the next
        // ask cut them, their harness died), since its last Complete turn: the start tells the
        // person so, first, whatever the words.
        let mine = || {
            headers
                .iter()
                .filter(|t| !me.is_null() && t["row"]["author"] == *me)
        };
        let last_complete = mine()
            .filter(|t| t["end"] == "Complete")
            .filter_map(|t| t["row"]["at"].as_u64())
            .max();
        let not_kept: Vec<&Value> = mine()
            .filter(|t| {
                t["end"] == "Incomplete"
                    && last_complete
                        .is_none_or(|c| t["row"]["at"].as_u64().is_some_and(|at| at > c))
            })
            .filter(|t| closing::closed(t))
            .collect();
        // The turns whose text the words may hold: not Incomplete and, when a note holds any of
        // the words, none whose header shows the hooks kept it. No words, no turn is read.
        let terms = terms_of(&words.join(" "));
        let may_show: Vec<&Value> = headers
            .iter()
            .filter(|_| !terms.is_empty())
            .filter(|t| t["end"] != "Incomplete")
            .filter(|t| !found_any || !headed_kept_by_hooks(t))
            .collect();
        // They are scored on a page of them cut to SCORE_BYTES a message (row t3-09-recall-no-
        // match): a turn the page gives whole is scored there; a cut turn is read whole only
        // when its cut text holds one of the words. A page that could not be read leaves every
        // one of them to be read whole, as before.
        let (cut_whole, to_read) = if cut_page {
            let (whole, cut): (Vec<_>, Vec<_>) = may_show.iter().partition(|t| shown_whole(t));
            (
                whole.into_iter().map(|t: &&Value| (*t).clone()).collect(),
                cut.into_iter()
                    .filter(|t| held_of(&terms, &scored_text(t)) > 0)
                    .map(|t| t["turn"].clone())
                    .collect(),
            )
        } else {
            self.scored_on_a_cut_page(room, &may_show, &terms)
        };
        // The answers to the person's asks and requests since its newest Complete turn: from
        // their headers (link or first line), read whole with the turns above, and shown when
        // addressed to the person. Only a page that does not hold that turn of the person reads
        // on toward older turns.
        let reads = owner_words::AtDoor { hook: self, room };
        let mut pages = owner_words::Pages::new(&page, &reads);
        let (mut answer_ids, ended) = answers_since_ended(headers, me);
        if !ended && !page["next_after"].is_null() {
            match self.answers_read_back(room, &mut pages, me) {
                Ok(all) => answer_ids = all,
                Err(e) => unread.push(Unread::of("the answers to your asks and requests", &e)),
            }
        }
        // THE ANSWERS CARRIED IN LATE (row m3-late-carried-answer-is-recalled): an answer
        // written on another machine at a moment older than the person's newest ended turn, or
        // than the kept read back, that came in since the last start; found by its arrival,
        // shown once.
        let arrived = self.arrived_answers(room, headers, me, &mut unread, arrived_asked);
        answer_ids.extend(arrived.answers.iter().cloned());
        // THE OWNER'S WORDS (row m3-opening-puts-owner-words-first): those the person has not had
        // in a turn that ended, from the same pages; the first of them read whole with the turns
        // below.
        let folder = self.folder.as_deref();
        let mut owner =
            owner_words::Words::find(folder, room, me, &mut pages, &arrived, &mut unread);
        let (most, size): (usize, owner_words::Size) = match &board {
            Some(board) => (board.policy.bytes, view::Opening::bytes),
            None => (START_WHOLE, view::Opening::chars),
        };
        let owner_first = owner.next(room, most, size);
        if let Some(board) = board {
            board.pending = frame::Pending::load(self, me, room, headers);
            answer_ids.extend(board.pending.ids());
        }
        linked_answers::distinct(&mut answer_ids);
        let mut ids: Vec<Value> = not_kept
            .iter()
            .map(|t| t["turn"].clone())
            .chain(to_read)
            .chain(answer_ids.iter().cloned())
            .collect();
        linked_answers::distinct(&mut ids);
        let mut to_read: Vec<Value> = ids.iter().chain(&owner_first).cloned().collect();
        linked_answers::distinct(&mut to_read);
        let mut whole = match self.whole_turns(room, &to_read) {
            Ok(whole) => {
                owner.take(&owner_first, &whole, &|turn| {
                    self.attachments.borrow().holds(turn)
                });
                whole
            }
            Err(e) => {
                unread.push(Unread::of("the room's turns", &e));
                Vec::new()
            }
        };
        if let Err(e) = owner.read_on(&reads, room, most, size) {
            unread.push(Unread::of("the Owner's words", &e));
        }
        owner.keep();
        // What came in is owed or shown from here on: the next start asks for what comes after it.
        if let Some(commit) = arrived.commit.filter(|_| !owner.again) {
            self.keep_arrived(room, me, commit);
        }
        // A word is no match of the search by being read here.
        whole.retain(|t| ids.contains(&t["turn"]));
        let answers = linked_answers::select(&answer_ids, &whole, me);
        let whole_of = |t: &Value| {
            whole
                .iter()
                .chain(&cut_whole)
                .find(|w| w["turn"] == t["turn"])
        };
        // Its why and what it holds from the turn read whole; when that read failed, from the header
        // (its first line, cut).
        for t in not_kept {
            let t = whole_of(t).unwrap_or(t);
            if let Some(closing) = Closing::of(t) {
                let (turn, at) = (text_of(&t["turn"]), text_of(&t["row"]["at"]));
                recalled.push(format!("turn {turn}"));
                unkept_lines.push(closing.line(room, &turn, &at));
            }
        }
        let mut best: Vec<(usize, Option<u64>, Value)> = may_show
            .iter()
            .filter_map(|t| whole_of(t))
            .filter(|t| t["end"] != "Incomplete")
            .filter(|t| !found_any || !kept_by_hooks(t))
            .filter(|t| !answers.iter().any(|a| a["turn"] == t["turn"]))
            .filter_map(|t| {
                let n = held_of(&terms, &scored_text(t));
                (n > 0).then(|| (n, t["row"]["at"].as_u64(), t.clone()))
            })
            .collect();
        best.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        best.truncate(count);
        // THE FILES DROPPED INTO A TURN REACH ITS READER (row hook-start-fetches-turn-files): those of the Owner's words,
        // the answers and the recalled turns this start shows, in one go.
        let shown: Vec<&Value> = owner
            .shown_turns()
            .iter()
            .chain(&answers)
            .chain(best.iter().map(|(_, _, t)| t))
            .collect();
        // `fetch` skips reads with less than a second left; still purge withheld or erased files.
        self.attach_files(room, &shown);
        owner.attach(self.attachments.borrow().lines().clone());
        let turns_at = lines.len();
        let recalled_turns = best.len();
        for (_, _, t) in best {
            recalled.push(format!("turn {}", text_of(&t["turn"])));
            lines.push(view::line(format!(
                "- turn {} in room {}, kept by {} at {}{}: {}",
                view::thing(text_of(&t["turn"])),
                view::room(room),
                view::person(text_of(&t["row"]["author"])),
                kept::moment(&t),
                marks::of(&t),
                kept::words(&t, 400)
            )));
            lines.extend_from_slice(self.attachments.borrow().lines_of(&t));
        }
        if lines.len() > turns_at {
            let n = lines.len() - turns_at;
            parts.push(Part::of(
                &lines[turns_at],
                n,
                format!("the {recalled_turns} turns of the room your words find"),
                "talk.read.room",
                &newest_room_args(room, &Value::Null, Some(ROOM_TURNS)),
                None,
            ));
            if !answers.is_empty() {
                lines.insert(turns_at, "recalled:".into());
            }
        }
        if let Some(first) = unkept_lines.first() {
            parts.push(Part::of(
                first,
                unkept_lines.len(),
                closing::UNFINISHED.into(),
                "talk.read.room",
                &newest_room_args(room, &Value::Null, Some(ROOM_TURNS)),
                None,
            ));
        }
        whole.extend(cut_whole);
        RoomRecall {
            sign,
            last_turns,
            answers,
            unkept_lines,
            head,
            unread,
            parts,
            recalled,
            lines,
            owner,
            whole,
        }
    }

    fn start(
        &self,
        asked: &str,
        count: usize,
        session: Option<&str>,
        mark: Option<&str>,
        epoch: Option<standing::Epoch>,
        reconciled: &[resumed::ReconciledNotice],
    ) -> ExitCode {
        if exchange::sensitive(asked) {
            return self.start_failed(&format!(
                "{NOT_KEPT_WHOLE}: the prompt contains private material"
            ));
        }
        // THE SEAT'S FOCUS (row a-fresh-session-start-shows-carried-parts-until-seen): a loop whose prompt is the same
        // every turn names what the turn is about, and that is looked up; what was ASKED stays the prompt.
        let sought = sought(asked);
        if sought != asked && exchange::sensitive(&sought) {
            return self.start_failed("the focus contains private material: nothing is looked up");
        }
        let words: Vec<String> = words_of(&sought).into_iter().take(WORDS).collect();
        if self.placing.is_explicit() && self.room.is_none() {
            return self.start_failed(&format!("no room: give --room <id> or set {ROOM_VAR}"));
        }
        if (!words.is_empty() || self.placing.is_explicit()) && self.place.is_none() {
            return self.start_failed(&format!(
                "no place: give --place <json> or set {PLACE_VAR} (it is what `id` prints)"
            ));
        }
        // The recall is ONE request at the door, whatever the vault holds: the notes' own search for all of the turn's
        // words (the vault's word index ranks them: a note that holds more of the words, or rarer ones, comes first),
        // the place's newest plans (the person's own newest is the recall's first line), one page of the room's
        // newest turns as headers, and the person's open asks. Before it, one request gives the key's proofs for these calls, for
        // the read of the plan's text and for the post that opens the turn; those two are the third and last.
        let slots = count.saturating_mul(2);
        // The room is read and the turn opened in it whenever the start has words OR names its session: a harness's
        // `SessionStart` gives a session and no prompt, and its turn is opened all the same (an end of that session
        // finds it). A start with neither opens no turn, for no end could tell that turn as its own: none in a thread
        // it is told either.
        let read_room = self.room.as_deref();
        let room = read_room.filter(|_| !words_of(asked).is_empty() || session.is_some());
        // Each call under a label of its own (the newest of two kinds are two lists), its verb and its arguments.
        let list_of = |kind: &str| {
            format!(
                "{{\"kind\":{},\"tag\":null,\"about\":null,\"count\":{PLANS}}}",
                json!(kind)
            )
        };
        // THE TURN ANOTHER SESSION HOLDS OPEN: read with the recall, and only where the key folder marks one.
        let elsewhere = self
            .folder
            .as_deref()
            .map(|folder| resumed::open_elsewhere(folder, session, read_room))
            .unwrap_or_default();
        let (unknown_here, unknown_ages) = self
            .folder
            .as_deref()
            .map(|folder| open_unknown_turns(folder, session, &elsewhere))
            .unwrap_or_default();
        let mut calls: Vec<(&str, &str, String)> = Vec::new();
        let find_args = stream::find_args(&words.join(" "), count);
        // A named start can isolate optional reads after learning the rank budget.
        // A sessionless start must share the batch, including the original bare count.
        let shared = session.is_none() && !words.is_empty();
        if shared {
            calls.push(("notes.find", "notes.find", find_args.clone()));
        }
        if self.place.is_some() {
            calls.push((PLAN_KIND, "notes.list", list_of(PLAN_KIND)));
            for kind in NEWEST_KINDS {
                calls.push((kind, "notes.list", list_of(kind)));
            }
        }
        if let Some(read_room) = read_room {
            let args = if shared {
                newest_cut_args(read_room, ROOM_TURNS, SCORE_BYTES)
            } else {
                newest_headers_args(read_room, ROOM_TURNS)
            };
            calls.push(("talk.read.room", "talk.read.room", args));
            if let Some(thread) = self.placing.thread() {
                calls.push((
                    "thread.anchor",
                    READ_TURN,
                    turn_args(read_room, &json!(thread)),
                ));
                calls.push((
                    "thread.replies",
                    READ_THREAD,
                    thread_args(read_room, thread, &Value::Null, Some(READ_ROOM_ROWS)),
                ));
            }
        }
        let open_turns = elsewhere.iter();
        calls.extend(open_turns.map(|open| (&*open.label, READ_TURN, open.args())));
        calls.extend(
            unknown_here
                .iter()
                .map(|open| (&*open.label, READ_TURN, open.args())),
        );
        // The questions of the start's blocks, each where the start always put it.
        calls.extend(start_blocks::question("asks"));
        // THE DIRECTION AT THE TABLE (row m3-look-cycle-inside): with a table, its direction note, the newest note there
        // tagged `direction`, read at the table's place in the same request; its text in the last one.
        if self.table.is_some() {
            calls.push((
                DIRECTION_TAG,
                "notes.list",
                format!(
                    "{{\"kind\":null,\"tag\":{},\"about\":null,\"count\":4}}",
                    json!(DIRECTION_TAG)
                ),
            ));
        }
        // Read the charter metadata, policy, and owed job reports with the recall; and the board's own view of the
        // start, after all that is asked without it.
        let asked_at = start_blocks::now();
        if self.place.is_some() {
            calls.extend(start_blocks::question("conduct"));
            calls.extend(start_blocks::question("charter"));
            calls.extend(standing::policy_calls());
            calls.extend(stream::calls());
            // Not asked of a seat refused it for want of the power within the last six hours ([`gpu_report`]).
            if !gpu_report::skipped(self.folder.as_deref()) {
                calls.push((
                    gpu_report::GPU_REPORT_PAGE,
                    gpu_report::GPU_REPORT_PAGE,
                    r#"{"after":null,"limit":64}"#.into(),
                ));
            }
            calls.push(start_blocks::peek(asked_at));
        }
        // THE FIRST START OF A SESSION: one name more, for the read of the person's newest opened turn, when the start
        // names a session and reads the room.
        let sign_slot = calls.len()
            + 2
            + 3 * usize::from(self.table.is_some())
            + usize::from(self.place.is_some());
        // THE OPENING NAMES WHAT WAS CARRIED (row m3-opening-names-what-was-carried): a start of a named session in a
        // room that the key folder does not note as opened there before may be its session's first: it reads what was
        // carried in its last request (the names of those reads come with these) and opens its turn after it, so the
        // opening names what the start showed. A start the folder notes so is a later one and reads no sign.
        let opened = match (self.folder.as_deref(), session, room) {
            (Some(folder), Some(session), Some(room)) => Some(opened_before(folder, session, room)),
            _ => None,
        };
        let maybe_first = opened == Some(false);
        let carried_slot = sign_slot + 1;
        // THE CARRIED ASKS FROM OUTSIDE THE VAULT (row m3-opening-names-carried-outside-asks): one name more, for the read
        // of the room's oldest turns in the same last request, after the reads of what was carried.
        let outside_slot = carried_slot + 2 + FIRST_TURNS;
        // THE ARRIVED IN THE SAME LINE (row hole-hook-start-time-red-on-head): what came into the room from another
        // machine since the last start is asked in this line of calls, its proofs with theirs, so a start is three
        // lines at the door: the challenge, the calls and the last request.
        let arrived_kept = room.and_then(|room| self.arrived_kept(room));
        let arrived_n = if self.key.is_some() && arrived_kept.flatten().is_some() {
            ARRIVED_PROOFS
        } else {
            0
        };
        let told_n = sign_slot
            + usize::from(room.is_some() && session.is_some())
            + if maybe_first { 3 + FIRST_TURNS } else { 0 };
        let told_n = if session.is_some() {
            told_n.max(outside_slot + 1)
        } else {
            told_n
        };
        // THE NAMES IN THE SAME LINE (row mcp-and-start-show-the-model-view): what names the people and the rooms a
        // sessionless start shows is read after its calls, in this line, its proofs with theirs: one that shows the
        // vault's short numbers asks no more often than one with full ids. A named start isolates this read as it does
        // its other optional ones ([`Hook::read_names`]).
        let names_n = if session.is_none() {
            view::name_reads()
        } else {
            0
        };
        let failed = |why: &str| {
            if why.contains(door::PATH_SILENT) {
                self.silent.set(true);
            }
            self.start_failed(why)
        };
        let mut told = match self.told(told_n + arrived_n + names_n) {
            Ok(told) => told,
            Err(e) => return failed(&e),
        };
        let names_told = told.split_off(told_n + arrived_n);
        let arrived_told = told.split_off(told_n);
        let arrived_args = match (room, arrived_kept) {
            (Some(room), Some(kept)) => Some(self.arrived_params(room, kept, &arrived_told)),
            _ => None,
        };
        let params: Vec<String> = calls
            .iter()
            .zip(&told)
            .map(|((label, verb, args), told)| {
                let open_place = elsewhere
                    .iter()
                    .find(|open| open.label == *label)
                    .and_then(|open| open.place.as_deref())
                    .or_else(|| {
                        unknown_here
                            .iter()
                            .find(|open| open.label == *label)
                            .and_then(|open| open.place.as_deref())
                    });
                let at = if *label == DIRECTION_TAG {
                    self.table.as_deref()
                } else {
                    open_place.or(self.place.as_deref())
                };
                self.params_at(at, verb, args, Some(told))
            })
            .chain(self.name_params(&names_told))
            .collect();
        let reading = Instant::now();
        let reply = door::ask_calls_with_moments(&self.door, &params, arrived_args.as_ref());
        let (mut answers, arrived_asked, moments) = match reply {
            Ok(answers) => answers,
            Err(e) => return failed(&e.to_string()),
        };
        self.observe_host_moments(moments);
        self.take_names(&names_told, answers.split_off(calls.len()));
        let mut answered: BTreeMap<&str, Result<Value, String>> = calls
            .iter()
            .zip(&told)
            .zip(answers)
            .map(|(((label, verb, args), told), answer)| {
                if *label == gpu_report::GPU_REPORT_PAGE {
                    gpu_report::note(self.folder.as_deref(), &answer);
                }
                (*label, self.answered(verb, args, told, answer))
            })
            .collect();
        let elapsed = reading.elapsed();
        self.known_deadline
            .set(stream::active(&answered, "board").then(|| {
                let (deadline_ms, _) = stream::deadline(self, &answered);
                Duration::from_millis(deadline_ms.min(86_400_000))
            }));
        // Replace the provisional guard, keeping the default deadline even without a Board.
        if let Some(start) = self.initial_limit.borrow_mut().as_mut() {
            start.deadline.take();
        }
        let mut recall_limit = Some(Deadline::enter(self.started + self.start_budget()));
        let mut start_view = start_blocks::View::read(self, &answered, asked_at);
        let mut board = stream::Policy::read(self, &answered, count, &start_view)
            .map(|policy| frame::Frame::new(policy, &answered));
        let notice = self.notice.take();
        if board.is_none() {
            if let Some(line) = &notice {
                println!("{line}");
            }
            self.say_last_end();
            if !shared && !words.is_empty() && Deadline::remaining() != Some(Duration::ZERO) {
                answered.insert("notes.find", self.call("notes.find", &find_args));
            }
        }
        // Every read refused (a key the door does not take, a vault that answers nothing): the start fails as ever, one
        // line on the standard error. One read refused, or some: the parts the vault gave, and the ONE line first.
        let reads = || {
            calls
                .iter()
                .filter(|(_, verb, _)| {
                    let policy = ["setting.read", "pack.list_catalogue", "board.frame.peek"];
                    !policy.contains(verb)
                })
                .map(|(label, ..)| &answered[label])
        };
        if let Some(Err(first)) = reads().next()
            && reads().all(Result::is_err)
            && !answered.get("notes.find").is_some_and(Result::is_ok)
        {
            return self.start_failed(first);
        }
        let mut unread: Vec<Unread> = Vec::new();
        // The parts a door call reads again, for the head of a start a harness may cut.
        let mut parts: Vec<Part> = Vec::new();
        let (read_told, post_told) = (&told[calls.len()], &told[calls.len() + 1]);
        let mut person = Value::Null;
        // The room's newest page, read in the same request: its head (for the post) and the person's turns in it.
        let room_read = read_room.and_then(|_| answered.remove("talk.read.room"));
        // The person the room's page was answered to (a start whose notes are not read still knows its own turns).
        let room_actor = room_read
            .as_ref()
            .and_then(|p| p.as_ref().ok())
            .and_then(|p| p.pointer("/receipt/actor/id").cloned())
            .unwrap_or(Value::Null);
        let room_page = room_read.map(|page| {
            page.map(|mut p| headed(p.get_mut("output").map(Value::take).unwrap_or_default()))
        });
        let room_err = room_page.as_ref().and_then(|r| r.as_ref().err().cloned());
        // A TURN IS PLACED IN A THREAD BY WHAT WAS READ OF IT: replies that were not read are no empty thread, whose
        // next turn would follow the anchor, and they show nothing of the message `--answers` names.
        let mut anchor: Result<Value, String> = Ok(Value::Null);
        let mut thread_replies: Vec<Value> = Vec::new();
        if let Some((read_room, thread)) = read_room.zip(self.placing.thread()) {
            let mut read_of = |label: &str, verb: &str| {
                let none = || Err(format!("{verb}: the door gave no answer"));
                answered.remove(label).unwrap_or_else(none)
            };
            anchor = read_of("thread.anchor", READ_TURN);
            let replies = read_of("thread.replies", READ_THREAD)
                .and_then(|page| self.read_thread_from(read_room, thread, &page));
            thread_replies = match replies {
                Ok((replies, _)) => replies,
                Err(e) => return self.start_failed(&e),
            };
            if let Some(answers) = self.placing.answers()
                && let Err(e) =
                    verify_answers_in_thread(&thread_replies, answers, || anchor.clone())
            {
                return self.start_failed(&e);
            }
            if let Err(e) = &anchor {
                unread.push(Unread::of("the turn that the thread hangs off", e));
            }
        }
        if let Some(read_room) = read_room.filter(|_| room.is_none() && self.placing.is_explicit())
            && let Err(e) = self.look_up_placing(read_room, &anchor)
        {
            return self.start_failed(&e);
        }
        let anchor_turn = anchor
            .as_ref()
            .ok()
            .map(|read| &read["output"]["turn"])
            .filter(|turn| !turn.is_null());
        if let Some(b) = &mut board {
            if let Some(line) = notice {
                b.add(Unit::new("notice", "ended", &[line], String::new()));
            }
            if let Some(line) = self.folder.as_deref().and_then(late_end::marked) {
                b.add(Unit::new("notice", END_NOT_KEPT, &[line], String::new()));
            }
            if shared {
                b.batch = Some(stream::Batch {
                    elapsed,
                    notes: answered.remove("notes.find"),
                    page: room_page.as_ref().and_then(|r| r.as_ref().ok()).cloned(),
                });
            }
        }
        // The person's own notes of a kind, newest first, as `notes.list` gives the place's newest of it.
        let mut own_of = |kind: &str, person: &mut Value| -> Vec<Value> {
            match answered.remove(kind) {
                None => Vec::new(),
                Some(Err(e)) => {
                    unread.push(Unread::of(format!("your notes of kind {kind}"), &e));
                    Vec::new()
                }
                Some(Ok(listed)) => {
                    if person.is_null() {
                        *person = listed
                            .pointer("/receipt/actor/id")
                            .cloned()
                            .unwrap_or(Value::Null);
                    }
                    listed["output"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|n| !standing::tagged(n) && !kept_by_starts(n))
                        .filter(|n| {
                            !person.is_null() && n["writer"] == *person && n["kind"] == kind
                        })
                        .cloned()
                        .collect()
                }
            }
        };
        let plans = own_of(PLAN_KIND, &mut person);
        let generation = session
            .zip(self.folder.as_ref())
            .filter(|_| epoch.is_some())
            .map(|(id, folder)| {
                let file = folder
                    .join("start-epochs")
                    .join(core_base::hex::encode(id.as_bytes()));
                std::fs::read_to_string(file).unwrap_or_default()
            });
        let carrying = board.is_some() && session.is_some();
        // WHAT WAS CARRIED IS SHOWN UNTIL IT WAS SEEN (row a-fresh-session-start-shows-carried-parts-until-seen).
        let headers = room_page
            .as_ref()
            .and_then(|page| page.as_ref().ok()?["turns"].as_array())
            .map(Vec::as_slice)
            .unwrap_or_default();
        let reader = if person.is_null() {
            &room_actor
        } else {
            &person
        };
        let may_be_first = session.is_some() && opened != Some(true);
        let mut seen = carried::Seen::find(self, read_room, reader, headers, may_be_first);
        let handover = Handover::of(&plans);
        seen.given = handover.as_ref().is_some_and(|handover| {
            let key = handover.key();
            carrying && frame::given(self, session, reader, generation.as_deref(), &key)
        });
        let mut handover = handover.map(|handover| handover.after(&seen));
        // The handover stands beside the newest plan, but for one that was seen: that is a plan as any other.
        let carried = handover
            .as_ref()
            .filter(|handover| handover.as_plan(plans.first()).is_none())
            .map(Handover::note);
        let mut plan = plans
            .iter()
            .find(|p| !carrying || Some(*p) != carried)
            .cloned();
        // After the plan, where the person stands, whatever the words: of each kind its own newest note, and with it
        // every other note of the kind it wrote in the same turn of its room (since the start that opened that turn).
        let mut standing: Vec<(&str, Value)> = Vec::new();
        for kind in NEWEST_KINDS {
            let own = own_of(kind, &mut person);
            if person.is_null() {
                continue;
            }
            let openings = room_page
                .as_ref()
                .and_then(|p| p.as_ref().ok())
                .map(|p| openings_of(p, &person))
                .unwrap_or_default();
            standing.extend(
                same_turn(&own, &openings)
                    .into_iter()
                    .map(|note| (kind, note)),
            );
        }
        let plan_id = plan.as_ref().map(|p| p["note"].clone());
        let mut shown: Vec<Value> = plan_id.iter().cloned().collect();
        let mut lines = Vec::new();
        let mut recalled: Vec<String> = plan_id
            .iter()
            .map(|id| format!("note {}", text_of(id)))
            .collect();
        // THE TURN ANOTHER SESSION HOLDS OPEN: its one line, before the projects.
        append_open_turn_notices(
            &elsewhere,
            &unknown_here,
            &unknown_ages,
            &mut answered,
            &mut unread,
            &mut parts,
            &mut board,
            &mut recalled,
            &mut lines,
        );
        // THE PROJECTS (row m3-move-in-takes-every-folder-shape): a company moved in with nested project folders has each
        // project's handover or plan as its own note of kind plan, tagged `project` and the project's name. Whatever the
        // words, a line a project names its newest such note, after the person's newest plan.
        let mut named: Vec<String> = Vec::new();
        // EVERY PART HAS ITS READ (row m3-cut-start-every-part-has-a-read): each block of the recall is a part of the
        // head with the ONE call that gives its lines again, the call the start read them by.
        let projects_at = lines.len();
        for note in &plans {
            if carrying && Some(note) == carried {
                continue;
            }
            let tags: Vec<&str> = note["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let Some(name) = tags
                .iter()
                .find(|t| **t != PROJECT_TAG)
                .filter(|_| tags.contains(&PROJECT_TAG))
            else {
                continue;
            };
            if named.iter().any(|n| n == name) {
                continue;
            }
            // The person's newest plan, shown already, is its project's newest too: no older one takes its place.
            named.push(name.to_string());
            if plan_id.as_ref() == Some(&note["note"]) {
                continue;
            }
            shown.push(note["note"].clone());
            recalled.push(format!("note {}", text_of(&note["note"])));
            let words = note_words(note);
            lines.push(view::line(format!(
                "- project {name}: {}",
                words.trim_start_matches("- ")
            )));
            if let Some(b) = &mut board {
                b.add(Unit::note("project", note, &lines[lines.len() - 1..]));
            }
        }
        if lines.len() > projects_at {
            parts.push(Part::of(
                &lines[projects_at],
                lines.len() - projects_at,
                format!("the plans of your {} projects", lines.len() - projects_at),
                "notes.list",
                &list_of(PLAN_KIND),
                None,
            ));
        }
        for kind in NEWEST_KINDS {
            let kind_at = lines.len();
            for (_, note) in standing.iter().filter(|(k, _)| *k == kind) {
                shown.push(note["note"].clone());
                recalled.push(format!("note {}", text_of(&note["note"])));
                lines.push(note_line_with(note, &format!("your newest {kind})")));
                if let Some(b) = &mut board {
                    b.add(Unit::note(kind, note, &lines[lines.len() - 1..]));
                }
            }
            if lines.len() > kind_at {
                parts.push(Part::of(
                    &lines[kind_at],
                    lines.len() - kind_at,
                    format!("your newest notes of kind {kind}"),
                    "notes.list",
                    &list_of(kind),
                    None,
                ));
            }
        }
        // The notes the words find take the slots left; of two of near rank the newer comes first; none stands twice.
        let mut found_any = false;
        match answered.remove("notes.find") {
            None => {}
            Some(Err(e)) => unread.push(Unread::of("the notes the words find", &e)),
            Some(Ok(found)) => {
                if person.is_null() {
                    person = found
                        .pointer("/receipt/actor/id")
                        .cloned()
                        .unwrap_or(Value::Null);
                }
                let notes = found["output"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let mut hits = near_rank_newer_first(notes);
                hits.retain(|n| n["kind"] != "conduct" && !standing::tagged(n));
                found_any = !hits.is_empty();
                let left = slots.saturating_sub(shown.len());
                let found_at = lines.len();
                for note in hits
                    .into_iter()
                    .filter(|n| !shown.contains(&n["note"]))
                    .take(left)
                {
                    recalled.push(format!("note {}", text_of(&note["note"])));
                    lines.push(note_line(note));
                }
                if lines.len() > found_at {
                    parts.push(Part::of(
                        &lines[found_at],
                        lines.len() - found_at,
                        "the notes your words find".into(),
                        "notes.find",
                        &find_args,
                        None,
                    ));
                }
            }
        }
        // The room's newest page: its head, for the post; its kept turns whose text holds the most of the words (cut
        // as the note search cuts them), the newest first. A turn the hooks kept only when no note holds any of the
        // words (the person has those in its harness and pages them); the room's talk whatever the notes hold.
        let me = if person.is_null() {
            &room_actor
        } else {
            &person
        };
        let turns = match read_room.zip(room_page) {
            Some((room, Ok(page))) => self.room_recall(
                room,
                page,
                me,
                may_be_first,
                if board.is_some() { &[] } else { &words },
                count,
                found_any,
                arrived_asked,
                board.as_mut(),
                shared,
            ),
            Some((_, Err(e))) => {
                unread.push(Unread::of("the room's turns", &e));
                RoomRecall::default()
            }
            None => RoomRecall::default(),
        };
        lines.extend(turns.lines);
        recalled.extend(turns.recalled);
        parts.extend(turns.parts);
        unread.extend(turns.unread);
        let RoomRecall {
            head,
            sign,
            last_turns,
            answers,
            mut unkept_lines,
            mut owner,
            whole,
            ..
        } = turns;
        // An opening among the turns read whole says what its start showed of the carried parts, before any is read.
        whole.iter().for_each(|turn| seen.read(turn));
        if !carrying {
            handover = handover.map(|handover| handover.after(&seen));
        }
        if self.placing.is_explicit()
            && self.placing.thread().is_none()
            && mark.is_some()
            && head.is_none()
            && let Some(err) = room_err
        {
            return self.start_failed(&err);
        }
        // A start with no mark to bind goes on with its session's open turn: it opens none after the head.
        let head = match self.placing.thread() {
            Some(thread) => mark.map(|_| json!(thread_tip(thread, &thread_replies))),
            None => head.filter(|_| mark.is_some()),
        };
        let read_to = owner.read_to;
        resumed::merge_reconciled(
            reconciled,
            room,
            &mut unkept_lines,
            &mut recalled,
            &mut parts,
        );
        // Owed job reports from `gpu.report.page` (non-mutating, descending page order, reachable beyond wake cursor).
        let owed_reports = self.owed_job_reports(answered.remove(gpu_report::GPU_REPORT_PAGE));
        // The answers' block, and the turns/reports it shows among what the opening names as recalled.
        if let Some(b) = &mut board {
            b.owner(std::mem::take(&mut owner), read_room);
            b.answers(&answers, read_room, self.attachments.borrow().lines());
            if !owed_reports.is_empty() {
                let reports = answer_block_with_reports(&[], None, &owed_reports, &BTreeMap::new());
                let refs = owed_reports
                    .iter()
                    .map(|r| format!("report {}", r.report.to_hex()))
                    .collect();
                let read = r#"gpu.report.page {"after":null,"limit":64}"#;
                b.add(Unit::new("reports", "owed", &reports, read.into()).with_refs(refs));
            }
            if !unkept_lines.is_empty() {
                let call = read_room
                    .map(|room| {
                        format!(
                            "talk.read.room {}",
                            newest_room_args(room, &Value::Null, Some(ROOM_TURNS))
                        )
                    })
                    .unwrap_or_default();
                let ids = recalled
                    .iter()
                    .filter(|s| s.starts_with("turn "))
                    .cloned()
                    .collect();
                b.add(Unit::new("notice", "unkept", &unkept_lines, call).with_refs(ids));
            }
        }
        let mut thread_lines_shown = Vec::new();
        if let (Some(thread), Some(r), Some(anchor)) =
            (self.placing.thread(), read_room, anchor_turn)
            && let Some((block, refs, call)) =
                thread_context_block(r, thread, anchor, &thread_replies, self.placing.answers())
        {
            if let Some(b) = &mut board {
                b.add(Unit::new("thread", thread, &block, call).with_refs(refs));
            } else {
                if let Some(first) = block.first() {
                    let args_str = call
                        .strip_prefix(&format!("{READ_THREAD} "))
                        .unwrap_or(&call);
                    parts.push(Part::of(
                        first,
                        block.len(),
                        "the thread this turn stands in".into(),
                        READ_THREAD,
                        args_str,
                        None,
                    ));
                }
                recalled.extend(refs);
                thread_lines_shown = block;
            }
        }
        let answer_lines_shown = answer_block_with_reports(
            &answers,
            read_room,
            &owed_reports,
            self.attachments.borrow().lines(),
        );
        if let Some(first) = answer_lines_shown.first() {
            let (verb, args) = match (read_room, answers.is_empty()) {
                (Some(r), false) => (
                    "talk.read.room",
                    newest_room_args(r, &Value::Null, Some(ROOM_TURNS)),
                ),
                _ => ("gpu.report.page", r#"{"after":null,"limit":64}"#.into()),
            };
            parts.push(Part::of(
                first,
                answer_lines_shown.len(),
                "the answers to your asks and requests".into(),
                verb,
                &args,
                None,
            ));
        }
        recalled.extend(
            answers
                .iter()
                .map(|t| format!("turn {}", text_of(&t["turn"]))),
        );
        recalled.extend(
            owed_reports
                .iter()
                .map(|item| format!("report {}", item.report.to_hex())),
        );
        // Without a board the asks and conduct precede the recall heading.
        // With one, these are units of the same fit as the personal note.
        let asker = start_view.reader.clone();
        let mut before_recall = Vec::new();
        let mut page = start_blocks::Page {
            lines: &mut before_recall,
            parts: &mut parts,
            unread: &mut unread,
            board: board.as_mut(),
        };
        start_view.show(&mut page);
        let conduct = start_blocks::charter::conduct(
            self,
            &mut start_view,
            &answered,
            epoch.as_ref(),
            &mut page,
        );
        // The direction note at the table: the newest note there tagged `direction`.
        let direction: Option<Value> = match answered.remove(DIRECTION_TAG) {
            None => None,
            Some(Err(e)) => {
                unread.push(Unread::of("the direction at the table", &e));
                None
            }
            Some(Ok(listed)) => listed["output"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|n| n["kind"] != "conduct" && !standing::tagged(n))
                .find(|n| {
                    n["tags"]
                        .as_array()
                        .is_some_and(|tags| tags.iter().any(|t| t == DIRECTION_TAG))
                })
                .cloned(),
        };
        let first_start = epoch.as_ref().map(|e| e.first_start(self));
        let mut charter = start_blocks::charter::select(
            self,
            &mut start_view,
            &answered,
            epoch,
            &mut recalled,
            &mut unread,
        );
        let charter_block = charter.as_ref().map(|charter| (charter.id(), charter.at));
        let total = lines.len()
            + before_recall.len()
            + unkept_lines.len()
            + thread_lines_shown.len()
            + usize::from(plan.is_some())
            + usize::from(charter.is_some())
            + answers.len()
            + owed_reports.len();
        // The third request: the plan's text as it reads now, with its pin, and the post that opens the turn in the
        // room (what was recalled for it, by id, and what was asked).
        let mut late = Vec::new();
        let mut read_args = plan.as_ref().map(|note| {
            let pin = if board.is_some() {
                &note["version"]
            } else {
                &Value::Null
            };
            plan_slice(&note["note"], pin, 0)
        });
        // Rebuild the same opening with what was carried, keeping the asks whole both times.
        // THE OWNER'S WORDS (row m3-opening-puts-owner-words-first): the opening names each one the start showed before
        // all else it recalled, for a turn that ends acknowledges those and no other. How many it shows is known once
        // all else it shows is, so a start that has any opens its turn after it, as its session's first start does.
        let seat = current_seat();
        let opening_text = |named: &str, shown: usize| {
            let refs = [owner.refs(shown), recalled.clone()].concat();
            opening_text(total + shown, &refs, session, &seat, named, asked)
        };
        let mut opening = match (room.filter(|_| board.is_none()), head.clone()) {
            (Some(room), Some(head)) => Some((room, head, opening_text("", 0))),
            _ => None,
        };
        let opens_last = maybe_first || owner.any();
        let post = opening
            .as_ref()
            .map(|(room, head, text)| self.new_post_args(room, head, text, "Incomplete"));
        // THE OPENING NAMES WHAT WAS CARRIED: a start that may be its session's first reads what was carried in this
        // request, and opens its turn after it, in one request of its own.
        // NO QUERY IS NO NO-MATCH (row door-start-no-query-shows-old-turns): a first start carries the person's last
        // turns when a handover was carried for it, or when it names no query at all (the door's start for a session
        // no hook started, a hook start with no words): there are no words to recall by. A start whose words match
        // nothing shows no earlier turn (TEAM3-09).
        let kept_turns: &[Value] = if handover.is_some() || sought.trim().is_empty() {
            &last_turns
        } else {
            &[]
        };
        let to_carry: Vec<Value> = if maybe_first && !matches!(sign, Sign::Later) {
            carried_turns(room, kept_turns, &recalled)
        } else {
            Vec::new()
        };
        let carry_calls: Vec<(&str, String)> = if carrying {
            handover
                .as_ref()
                .and_then(Handover::text)
                .iter()
                .map(|n| {
                    (
                        "memory.read_document_at",
                        document_slice(&n["note"], &n["version"], 0, DIRECTION_SHOWN as u64),
                    )
                })
                .collect()
        } else if board.is_none() && maybe_first && !matches!(sign, Sign::Later) {
            carried_calls(room, handover.as_ref(), &to_carry)
        } else {
            Vec::new()
        };
        // The tasks given to the person at the table, read with them once the person is known.
        let whom = [&person, &room_actor, &asker]
            .into_iter()
            .find(|p| !p.is_null())
            .cloned()
            .unwrap_or(Value::Null);
        let given_args = match (&self.table, told.get(calls.len() + 2)) {
            (Some(_), Some(_)) if !whom.is_null() => Some(format!(
                "{{\"asked\":{whom},\"origin\":null,\"role\":null,\"live_only\":false,\"count\":{GIVEN},\"after\":null}}"
            )),
            _ => None,
        };
        let given_told = told.get(calls.len() + 2);
        // The person's questions at the table and their answers (row m3-question-rows-inside), in the same request.
        let questions_told = told.get(calls.len() + 3);
        let questions_args = match (&self.table, questions_told) {
            (Some(_), Some(_)) if !whom.is_null() => {
                Some(json!({ "asker": whom, "open_only": false }).to_string())
            }
            _ => None,
        };
        // The direction note's text, whole, at the table's place (row m3-look-cycle-inside), in the same request.
        let direction_told = told.get(calls.len() + 4);
        let charter_told = told.get(calls.len() + 2 + 3 * usize::from(self.table.is_some()));
        let mut charter_args = charter.as_ref().and_then(|charter| charter.first_slice());
        // Even without a post, read the sessionless charter in one batch.
        if shared
            && board.is_some()
            && let Some(args) = &mut charter_args
        {
            let mut slice: Value = serde_json::from_str(args).expect("a charter document slice");
            slice["count"] = json!(CHARTER_SHOWN);
            *args = slice.to_string();
        }
        // Only a room opening can carry reads after fitting. Under a tight cap,
        // fit the actual text before committing to any optional recall IDs.
        let can_batch = shared && room.is_some() && head.is_some();
        if can_batch
            && let (Some(b), Some(told), Some((id, at))) =
                (&mut board, charter_told, &charter_block)
            && b.policy.bytes >= CHARTER_SHOWN as usize * 4 + 32_768 + b.owner_bytes()
            // One kept to a room of its own is fitted by its text, not by its reference.
            && charter.as_ref().is_some_and(|charter| !charter.sized)
            && let Some(args) = charter_args.take()
        {
            let read = format!("memory.read_document_at {args}");
            let lines = [view::line(format!(
                "{PERSONAL_NOTE}{}: {}",
                view::aside(&**id),
                view::call(&*read)
            ))];
            b.add(
                Unit::new("charter", id, &lines, read)
                    .with_refs(vec![format!("note {id}")])
                    .of_block(*at),
            );
            late.push(frame::Late {
                group: "charter",
                args,
                told,
                charter: charter.take(),
            });
        }
        // If the charter already needs a pre-read, fit the plan beside its
        // actual size in that same request, not against the entire byte cap.
        if can_batch
            && charter_args.is_none()
            && board
                .as_ref()
                .is_some_and(|b| b.policy.bytes >= 16_384 + b.owner_bytes())
            && let Some(args) = read_args.take()
        {
            late.push(frame::Late {
                group: "plan",
                args,
                told: read_told,
                charter: None,
            });
        }
        let direction_args = direction.as_ref().map(|note| format!("{{\"document\":{{\"entity\":{},\"fork\":null}},\"at\":null,\"offset\":0,\"count\":{DIRECTION_SHOWN}}}", note["note"]));
        // THE FIRST START OF A SESSION: the person's newest opened turn, its messages cut, read FIRST in the last request
        // (before this start's own post): one turn, before the one newer than it on the page.
        let sign_args = match (&sign, room) {
            (Sign::Ask { after, .. }, Some(room)) => Some(format!(
                "{{\"room\":{},\"after\":{after},\"rows\":1,\"order\":\"NewestFirst\",\"limit\":{SCORE_BYTES}}}",
                json!(room)
            )),
            _ => None,
        };
        let sign_told = told.get(sign_slot);
        // A recall that used up its time leaves none for this request: the post is left out of it and told once, after
        // it, in the opening's own time.
        let opens_last = opens_last || Deadline::remaining() == Some(Duration::ZERO);
        let mut last: Vec<(&str, &str, &String, &Told, Option<&str>)> = sign_args
            .iter()
            .zip(sign_told)
            .map(|(a, t)| (FIRST_SIGN, "talk.read.room", a, t, self.place.as_deref()))
            .chain(read_args.iter().map(|a| {
                (
                    "memory.read_document_at",
                    "memory.read_document_at",
                    a,
                    read_told,
                    self.place.as_deref(),
                )
            }))
            .chain(
                post.iter()
                    .filter(|_| !opens_last)
                    .map(|a| (POST, POST, a, post_told, self.place.as_deref())),
            )
            .chain(
                given_args
                    .iter()
                    .zip(given_told)
                    .map(|(a, t)| (GIVEN_VERB, GIVEN_VERB, a, t, self.table.as_deref())),
            )
            .chain(
                questions_args
                    .iter()
                    .zip(questions_told)
                    .map(|(a, t)| (QUESTIONS_VERB, QUESTIONS_VERB, a, t, self.table.as_deref())),
            )
            .chain(direction_args.iter().zip(direction_told).map(|(a, t)| {
                (
                    DIRECTION_READ,
                    "memory.read_document_at",
                    a,
                    t,
                    self.table.as_deref(),
                )
            }))
            .chain(charter_args.iter().zip(charter_told).map(|(a, t)| {
                (
                    CHARTER_READ,
                    "memory.read_document_at",
                    a,
                    t,
                    self.place.as_deref(),
                )
            }))
            .collect();
        let carried_from = last.len();
        last.extend(
            carry_calls
                .iter()
                .zip(told.get(carried_slot..).unwrap_or_default())
                .map(|((verb, args), t)| (CARRIED_READ, *verb, args, t, self.place.as_deref())),
        );
        // THE CARRIED ASKS FROM OUTSIDE THE VAULT: the room's oldest turns, cut, last in the same request (no request more).
        let outside_args = match (
            room,
            carrying || (maybe_first && !matches!(sign, Sign::Later)),
        ) {
            (Some(room), true) => Some(format!(
                "{{\"room\":{},\"after\":null,\"rows\":{READ_ROOM_ROWS},\"order\":\"OldestFirst\",\"limit\":{OUTSIDE_CUT}}}",
                json!(room)
            )),
            _ => None,
        };
        let outside_read = outside_args
            .as_ref()
            .zip(told.get(outside_slot))
            .map(|(args, t)| ("talk.read.room", args, t));
        if let Some((verb, args, t)) = outside_read {
            last.push((OUTSIDE_READ, verb, args, t, self.place.as_deref()));
        }
        let mut last_answers: BTreeMap<&str, Result<Value, String>> = BTreeMap::new();
        let mut carried_answers: Vec<Result<Value, String>> = Vec::new();
        let mut outside_answer: Option<Result<Value, String>> = None;
        if !last.is_empty() {
            let params: Vec<String> = last
                .iter()
                .map(|(_, verb, args, told, at)| self.params_at(*at, verb, args, Some(told)))
                .collect();
            let mut all: Vec<(&str, &str, Result<Value, String>)> =
                match door::ask_calls(&self.door, &params) {
                    Ok(answers) => last
                        .iter()
                        .zip(answers)
                        .map(|((label, verb, args, told, _), answer)| {
                            (*label, *verb, self.answered_raw(verb, args, told, answer))
                        })
                        .collect(),
                    Err(e) => last
                        .iter()
                        .map(|(label, verb, ..)| (*label, *verb, Err(format!("{verb}: {e}"))))
                        .collect(),
                };
            if outside_read.is_some()
                && let Some((_, verb, answer)) = all.pop()
            {
                outside_answer = Some(answer.and_then(|mut a| take_result(verb, &mut a)));
            }
            carried_answers = all
                .split_off(carried_from.min(all.len()))
                .into_iter()
                .map(|(_, verb, answer)| answer.and_then(|mut a| take_result(verb, &mut a)))
                .collect();
            last_answers = all
                .into_iter()
                .map(|(label, _, answer)| (label, answer))
                .collect();
        }
        // Reuse the first-session read from before the post. A refused read gives no sign.
        let sign_page = last_answers
            .remove(FIRST_SIGN)
            .and_then(Result::ok)
            .and_then(|mut answer| take_result("talk.read.room", &mut answer).ok())
            .map(|read| headed(read["output"].clone()))
            .unwrap_or_default();
        let (first, swap) = sign.first_start(&sign_page, session, &seat);
        // The sign's opening says what its start showed of the carried parts. Where the key folder did not, a Board read
        // the handover's text in the same request: seen, it is the newest plan's.
        for turn in sign_page["turns"].as_array().into_iter().flatten() {
            seen.read(turn);
        }
        let mut plan_read = last_answers
            .remove("memory.read_document_at")
            .map(|answer| answer.and_then(|a| result_of("memory.read_document_at", &a)));
        if carrying {
            handover = handover.map(|handover| handover.after(&seen));
            if let Some(Handover::Seen(note)) = &handover
                && let Some(read) = carried_answers.pop()
                && plans.first() == Some(note)
            {
                plan = Some(note.clone());
                plan_read = Some(read);
            }
        }
        if let Some(plan) = &plan {
            let now = plan_read
                .map(|read| self.plan_suffix(&plan["note"], read, &mut unread))
                .unwrap_or_else(|| ")".into());
            let line = note_line_with(plan, &format!("your newest plan{now}"));
            // The plan's list gives its id, title, kind and writer again.
            let plan_note = view::thing(text_of(&plan["note"]));
            let what = view::line(format!("your newest plan, note {plan_note}"));
            parts.push(Part::of(
                &line,
                1,
                what,
                "notes.list",
                &list_of(PLAN_KIND),
                None,
            ));
            if let Some(b) = &mut board {
                let named = handover.as_ref().filter(|_| carrying);
                let named = named.and_then(|handover| handover.as_plan(Some(plan)));
                let unit = Unit::note("plan", plan, std::slice::from_ref(&line));
                b.add(named.into_iter().fold(unit, Unit::carried));
            }
            lines.insert(0, line);
        }
        // THE DIRECTION AT THE TABLE (row m3-look-cycle-inside): one line that names the note, who wrote it and who last
        // rewrote it, then its text whole, line by line.
        if let Some(note) = &direction {
            match last_answers
                .remove(DIRECTION_READ)
                .map(|read| read.and_then(|read| result_of("memory.read_document_at", &read)))
            {
                Some(Ok(read)) => {
                    let read = read.get("output").cloned().unwrap_or(Value::Null);
                    let text = text_of(&read["text"]);
                    let more = read["next_offset"].as_u64().map(|at| format!("; more of it from character {at}, which memory.read_document_at reads")).unwrap_or_default();
                    let first = view::line(format!(
                        "- the direction at the table, note {} at its version {}, written by {}, rewritten last by {} ({} lines{more}):",
                        view::thing(text_of(&note["note"])),
                        view::thing(text_of(&read["pin"])),
                        view::person(text_of(&note["writer"])),
                        view::person(text_of(&note["editor"])),
                        text.lines().count()
                    ));
                    let what = view::line(format!(
                        "the direction at the table, note {}",
                        view::thing(text_of(&note["note"]))
                    ));
                    let table = self.table.as_deref();
                    let count = 1 + text.lines().count();
                    parts.push(Part::document(&first, count, what, &note["note"], table));
                    let start = lines.len();
                    lines.push(first);
                    lines.extend(text.lines().map(|line| format!("  | {line}")));
                    if let Some(b) = &mut board {
                        if !b.reserved.contains(&text_of(&note["note"])) {
                            b.add(Unit::note(DIRECTION_TAG, note, &lines[start..]));
                        }
                    }
                }
                Some(Err(e)) => {
                    if let Some(b) = &mut board {
                        b.complete.remove(DIRECTION_TAG);
                    }
                    unread.push(Unread::of("the direction's text", &e));
                }
                None => {}
            }
        }
        let charter_at = lines.len();
        let delivery = charter.and_then(|page| {
            page.render(
                self,
                last_answers.remove(CHARTER_READ),
                &mut unread,
                &mut lines,
                &mut parts,
            )
        });
        if let (Some(b), Some((id, at)), Some(part)) = (&mut board, &charter_block, parts.last())
            && lines.len() > charter_at
        {
            let read = part.call.trim_start_matches(READ_AGAIN).to_owned();
            b.add(
                Unit::new("charter", id, &lines[charter_at..], read)
                    .with_refs(vec![format!("note {id}")])
                    .of_block(*at),
            );
        }
        // The tasks given to the person by name at the table, each with its state and its line.
        let mut given: Vec<(Value, String)> = Vec::new();
        // For each of them, its result that waits for the person's word.
        let mut results: Vec<Vec<String>> = Vec::new();
        match last_answers
            .remove(GIVEN_VERB)
            .map(|listed| listed.and_then(|listed| result_of(GIVEN_VERB, &listed)))
        {
            Some(Ok(listed)) => {
                if let Some(b) = &mut board
                    && listed["output"]["tasks"].is_array()
                    && listed["output"]["more"] == false
                    && listed["output"]["next"].is_null()
                    && listed["output"]["unreadable"] == 0
                {
                    b.complete.insert("task");
                }
                for seen in listed
                    .pointer("/output/tasks")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    // A page's item is the task as it is seen, or a pair of a number and it.
                    let task = seen.as_array().and_then(|pair| pair.last()).unwrap_or(seen);
                    if task["assignee"] == whom && task["role"] != "Ask" {
                        // A task closed by another's hand while your try stands (row m3-table-close-is-closed-in-the-vault):
                        // closed, by whom and why (its closing result with no try), not its bare state.
                        let state = text_of(&task["state"]).to_lowercase();
                        let closed = task["result"].as_object().filter(|result| {
                            ["done", "failed", "cancelled"].contains(&state.as_str())
                                && result.get("attempt").is_none_or(Value::is_null)
                        });
                        let state = match closed {
                            Some(result) => format!(
                                "closed ({state}) by {}, why: {}",
                                view::person(text_of(&result["by"])),
                                one_line(&text_of(&result["text"]), 400)
                            ),
                            None if state == "cancelled" => "closed (cancelled)".to_string(),
                            None => state,
                        };
                        let line = view::line(format!(
                            "- task {} given to you by name at the table, {state}: {}",
                            view::thing(text_of(&task["task"])),
                            one_line(&text_of(&task["line"]), 200)
                        ));
                        results.push(waiting_lines(&listed, &task["task"], &whom));
                        given.push((task["task"].clone(), line));
                    }
                }
            }
            Some(Err(e)) => unread.push(Unread::of("the tasks given to you", &e)),
            None => {}
        }
        // THE STATE AN EARLIER TRY LEFT (row m3-handover-to-next-seat): a builder that ends mid-row writes its state on
        // the row as it gives it back; the next seat that takes the row reads that state here, whole, under the task.
        let left = if given.is_empty() {
            Vec::new()
        } else {
            self.earlier_work(&given, &mut unread)
        };
        // The tasks' lines are parts read again by the list of them; the result that waits under one, by that task; the
        // state a try left under one, by its tries.
        let tasks_part = |lines: &[String], from: usize| {
            let n = lines.len() - from;
            (n > 0).then(|| {
                Part::of(
                    &lines[from],
                    n,
                    format!("{n} tasks given to you at the table"),
                    GIVEN_VERB,
                    given_args.as_deref().unwrap_or("null"),
                    self.table.as_deref(),
                )
            })
        };
        let mut run_at = lines.len();
        for (((task, line), result), left) in given.into_iter().zip(results).zip(left) {
            let start = lines.len();
            let under = under_a_task(&line, result, left);
            lines.push(line);
            for (under, what, verb) in under {
                parts.extend(tasks_part(&lines, run_at));
                let (under_at, count) = (lines.len(), under.len());
                lines.extend(under);
                let what = view::line(format!("{what} {}", view::thing(text_of(&task))));
                let (args, table) = (json!({ "task": task }).to_string(), self.table.as_deref());
                let first = &lines[under_at];
                parts.push(Part::of(first, count, what, verb, &args, table));
                run_at = lines.len();
            }
            if let Some(b) = &mut board {
                let read = format!("{GIVEN_VERB} {}", given_args.as_deref().unwrap_or("null"));
                b.add(Unit::new("task", &text_of(&task), &lines[start..], read).state(&task));
            }
        }
        parts.extend(tasks_part(&lines, run_at));
        // THE ANSWERS TO THE PERSON'S QUESTIONS (row m3-question-rows-inside): a question the person asked on a row at
        // the table that the steering one answered is shown here, the question and the answer in full, once: the key
        // folder keeps a mark of each answer shown.
        match last_answers
            .remove(QUESTIONS_VERB)
            .map(|read| read.and_then(|read| result_of(QUESTIONS_VERB, &read)))
        {
            Some(Ok(read)) => {
                let questions_at = lines.len();
                for question in read
                    .pointer("/output/questions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let ask = text_of(&question["ask"]);
                    if question["answer"].is_null()
                        || question["asker"] != whom
                        || self
                            .folder
                            .as_deref()
                            .is_some_and(|folder| answer_shown(folder, &ask))
                    {
                        continue;
                    }
                    let block = answer_lines(question);
                    if let Some(b) = &mut board {
                        let read = format!(
                            "{QUESTIONS_VERB} {}",
                            questions_args.as_deref().unwrap_or("null")
                        );
                        b.add(Unit::new("question", &ask, &block, read));
                    } else if let Some(folder) = self.folder.as_deref() {
                        mark_answer_shown(folder, &ask);
                    }
                    lines.extend(block);
                }
                if lines.len() > questions_at {
                    parts.push(Part::of(
                        &lines[questions_at],
                        lines.len() - questions_at,
                        "the answers to your questions at the table".into(),
                        QUESTIONS_VERB,
                        questions_args.as_deref().unwrap_or("null"),
                        self.table.as_deref(),
                    ));
                }
            }
            Some(Err(e)) => unread.push(Unread::of("the answers to your questions", &e)),
            None => {}
        }
        // THE FIRST START OF A SESSION: what was carried for the person, after its newest plan, whatever the words.
        if let Some(mut b) = board {
            if let Some(line) = swap {
                b.add(Unit::new("notice", "swap", &[line], String::new()));
            }
            // Shown as the newest plan it has no unit of its own: a session given its one line is not told it is gone.
            b.still.extend(handover.as_ref().map(Handover::key));
            if let Some(handover) = handover.as_ref().filter(|_| carrying)
                && let Some((part, named)) = handover.in_one_line(plan.as_ref())
            {
                b.add(
                    Unit::note("handover", handover.note(), &[part.first])
                        .carried(named)
                        .once(),
                );
            }
            if let (Some(Handover::Whole(note)), Some(read)) = (&handover, carried_answers.pop()) {
                match read {
                    Ok(value) => {
                        let data = &value["output"];
                        let (text, stopped) = self.charter_whole(&note["note"], data, &mut unread);
                        let id = text_of(&note["note"]);
                        let title = one_line(&text_of(&note["title"]), 200);
                        let mut block = vec![view::line(format!(
                            "- note {}: {title} (the handover carried for you, at its version {}):",
                            view::titled(&*id, &title),
                            view::thing(text_of(&data["pin"]))
                        ))];
                        block.extend(text.lines().map(|line| format!("  | {line}")));
                        if let Some(at) = stopped {
                            let rest = json!({ "document": { "entity": id, "fork": null }, "at": data["version"], "offset": at });
                            let read = view::call(format!("memory.read_document_at {rest}"));
                            block.push(view::line(format!("- the rest: {read}")));
                        }
                        let named = format!(
                            "the handover {title} (note {id}, {} lines)",
                            text.lines().count()
                        );
                        b.add(Unit::note("handover", note, &block).carried(named));
                        seen.shows_handover(note);
                    }
                    Err(e) => {
                        b.complete.remove("handover");
                        b.reserved.insert(text_of(&note["note"]));
                        unread.push(Unread::of("the handover carried for you", &e));
                    }
                }
            }
            match (outside_answer, room) {
                (Some(Ok(read)), Some(room)) => {
                    let page = headed(read["output"].clone());
                    b.outside(room, &page);
                }
                (Some(Err(e)), _) => unread.push(Unread::of(
                    "the asks and letters carried from outside the vault",
                    &e,
                )),
                _ => {}
            }
            b.seen = seen;
            standing::frame_conduct(conduct.filter(|_| unread.is_empty()));
            return b.finish(
                self, start_view, session, mark, room, head, asked, &words, &whom, post_told,
                unread, delivery, generation, late,
            );
        }
        let plan_at = unkept_lines.len();
        let carried_at = plan_at + usize::from(plan.is_some());
        lines.splice(0..0, unkept_lines);
        let stands = handover.as_ref().map(|handover| handover.note().clone());
        let mut outside_lines: Vec<String> = Vec::new();
        let mut carried_named = String::new();
        if let (true, Some(session)) = (first, session) {
            let (carried, mut named) = if maybe_first {
                self.carried_shown(
                    room,
                    session,
                    &whom,
                    plan.as_ref(),
                    handover,
                    &mut seen,
                    &recalled,
                    carried_answers,
                    &mut unread,
                    &mut parts,
                )
            } else {
                self.carried_lines(
                    room,
                    session,
                    &whom,
                    plan.as_ref(),
                    handover,
                    &mut seen,
                    kept_turns,
                    &recalled,
                    &mut unread,
                    &mut parts,
                )
            };
            lines.splice(carried_at..carried_at, carried);
            // A NOTE STANDS ONCE IN A START: the newest plan that is the handover shown whole is no line of its own.
            if seen.handover_shown() && plan == stands {
                let line = lines.remove(plan_at);
                parts.retain(|part| part.first != line);
            }
            // THE CARRIED ASKS FROM OUTSIDE THE VAULT: their block, before the recall, and one part more the opening names.
            match (outside_answer, room) {
                (Some(Ok(read)), Some(room)) => {
                    if let Some((block, part, call)) = outside_block(
                        room,
                        &headed(read.get("output").cloned().unwrap_or(Value::Null)),
                    ) {
                        parts.push(Part {
                            first: block[0].clone(),
                            lines: block.len(),
                            name: "the asks and letters carried from outside the vault".into(),
                            call: format!("{READ_AGAIN}{call}"),
                        });
                        named = Some(match named {
                            Some(named) => format!("{named}; {part}"),
                            None => format!("{CARRIED_SHOWN}{part}"),
                        });
                        outside_lines = block;
                    }
                }
                (Some(Err(e)), _) => unread.push(Unread::of(
                    "the asks and letters carried from outside the vault",
                    &e,
                )),
                _ => {}
            }
            // THE OPENING NAMES WHAT WAS CARRIED: the opening, not posted yet, names each carried part the start shows.
            if let Some(named) = named.filter(|_| maybe_first) {
                carried_named = format!("{named}\n");
            }
        }
        // THE CODE MODE GUIDE (row code-mode-guide-at-the-start-and-in-verbs): with no Board there is no frame to tell a
        // keyframe by, so the key folder notes the session's first start and its first after a compaction. The guide
        // stands first under the recall's head, which counts its lines: a start the door cuts still shows it.
        let mut noted: Vec<_> = delivery.into_iter().collect();
        if stream::active(&answered, "codemode")
            && !first_start.as_ref().is_some_and(standing::Stamp::noted)
        {
            if let Some(guide) = self.code_mode_guide() {
                parts.push(Part {
                    first: guide[0].clone(),
                    lines: guide.len(),
                    name: code_mode_guide::NAME.into(),
                    call: guide_call(),
                });
                lines.splice(0..0, guide);
            }
            noted.extend(first_start);
        }
        // The ONE line that says the picture is partial comes first, before every part the vault gave.
        let mut out: Vec<String> = Vec::new();
        if !unread.is_empty() {
            out.push(partial_line(&unread));
        }
        let owner_at = out.len();
        out.extend(swap);
        // THE CARRIED ASKS FROM OUTSIDE THE VAULT: first after those (and the head of a long start): what a harness
        // that cuts the start at its first 2,000 characters still shows.
        out.extend(outside_lines);
        // THE ANSWERS TO THE PERSON'S ASKS AND REQUESTS (row m3-lead-sees-answers-and-knows-requests): a block of its own,
        // before the recall; none, no line.
        out.extend(thread_lines_shown);
        out.extend(answer_lines_shown);
        out.extend(before_recall);
        if !lines.is_empty() {
            let who = match &person {
                Value::Null => String::new(),
                person => format!(" for {}", view::person(text_of(person))),
            };
            out.push(view::line(format!(
                "the vault recalls{who} ({} lines):",
                lines.len()
            )));
            out.extend(lines);
        }
        // THE OWNER'S WORDS (row m3-opening-puts-owner-words-first): first of all the start shows, as many of them as
        // leave it whole for a harness that cuts a long one.
        let spoken = read_room.map_or_else(Vec::new, |room| owner.said(room));
        let shown = out.iter().chain(spoken.iter().flatten());
        let read_by = parts.iter().flat_map(|p| [&*p.name, &*p.call]);
        self.read_names(shown.map(String::as_str).chain(read_by));
        let rest = view::Opening::default().chars(&out);
        let block = read_room.and_then(|room| owner.block(room, spoken, rest));
        let mut owner_shown = 0;
        if let Some((block, part, shown)) = block {
            out.splice(owner_at..owner_at, block);
            parts.push(part);
            owner_shown = shown;
        }
        if let Some((_, _, text)) = &mut opening {
            *text = opening_text(&carried_named, owner_shown);
        }
        let settled_early = self.placing.is_explicit();
        if settled_early {
            recall_limit.take();
            if let Err(e) = self.settle_opening(
                session,
                mark,
                room,
                asked,
                &opening,
                opens_last,
                post_told,
                read_to,
                last_answers.remove(POST),
            ) {
                return self.start_failed(&e);
            }
            // The map is optional: it has what is left of the recall's time, if any.
            recall_limit = Some(Deadline::enter(self.started + self.start_budget()));
        }
        // A START A HARNESS CUTS (row m3-start-cut-by-a-harness-still-whole): a long one names its length and its parts.
        // EVERY PART HAS ITS READ (row m3-cut-start-every-part-has-a-read): a head shortened to stand inside what a
        // harness shows leaves the whole map in the key folder, where the kit's own tool prints it.
        // THE MAP IS READ AT THE VAULT'S DOOR (row m3-short-start-map-read-at-the-door): the whole map is kept in the
        // vault, in the person's ONE map note at its place, and the shortened head names its read; the key folder's
        // copy stays as the quick way.
        let start_shown = start_shown_from_setting(
            answered
                .get(START_SHOWN_KEY)
                .and_then(|res| res.as_ref().ok())
                .and_then(|v| v.get("output")),
        );
        let partial = !unread.is_empty();
        let quick = format!("{MAP_TOOL} {{}}");
        let (mut shown_lines, mut map) =
            with_map_within(out.clone(), &parts, partial, &quick, start_shown);
        if !map.is_empty() && self.place.is_some() && Deadline::remaining() != Some(Duration::ZERO)
        {
            match self.keep_map(&whom, |call| {
                with_map_within(out.clone(), &parts, partial, call, start_shown)
            }) {
                Ok((shown, kept)) => (shown_lines, map) = (shown, kept),
                Err(e) => eprintln!(
                    "oneiron hook: the whole map of this start is not kept in the vault, the head names the key folder's copy: {e}"
                ),
            }
        }
        if let Some(folder) = self.folder.as_deref().filter(|_| !map.is_empty()) {
            let text: String = map.iter().map(|l| format!("{l}\n")).collect();
            if let Err(e) = std::fs::write(folder.join(START_MAP), text) {
                eprintln!(
                    "oneiron hook: the whole map of this start is not left in the key folder: {e}"
                );
            }
        }
        if !partial {
            noted.extend(conduct);
        }
        if let Err(e) = standing::emit(&shown_lines, noted) {
            return said(&format!("the start was not written: {e}"));
        }
        if !settled_early {
            recall_limit.take();
            let _ = self.settle_opening(
                session,
                mark,
                room,
                asked,
                &opening,
                opens_last,
                post_told,
                read_to,
                last_answers.remove(POST),
            );
        }
        seen.keep(self.opened_turn(session, mark, room));
        ExitCode::SUCCESS
    }

    /// THE OPENING HAS A TIME OF ITS OWN (row fix-hook-start-opening-post-after-recall-deadline): posts the start's turn
    /// and binds its mark, however late the recall was: without its opening a session has no turn. The post, and what a
    /// newer head has it tell again, have one [`Hook::start_budget`] together, counted from now, so a door that does not
    /// answer holds no start for longer. The caller lifts the recall's deadline first: no inner one outlasts it.
    #[allow(clippy::too_many_arguments)]
    fn settle_opening(
        &self,
        session: Option<&str>,
        mark: Option<&str>,
        room: Option<&str>,
        asked: &str,
        opening: &Option<(&str, Value, String)>,
        opens_last: bool,
        post_told: &Told,
        read_to: u64,
        from_last: Option<Result<Value, String>>,
    ) -> Result<(), String> {
        let _opening_limit = Deadline::enter(Deadline::now() + self.start_budget());
        let posted_now = match (opening, opens_last) {
            (Some((room, head, text)), true) => {
                let args = self.new_post_args(room, head, text, "Incomplete");
                Some(
                    match door::ask_calls(&self.door, &[self.params(POST, &args, Some(post_told))])
                    {
                        Ok(answers) => answers
                            .into_iter()
                            .next()
                            .ok_or_else(|| format!("{POST}: no answer"))
                            .and_then(|answer| self.answered_raw(POST, &args, post_told, answer)),
                        Err(e) => Err(format!("{POST}: {e}")),
                    },
                )
            }
            _ => None,
        };
        let first = posted_now.or(from_last);
        resumed::finish_opening(self, session, mark, room, asked, opening, read_to, first)
    }

    /// The turn a session's first start in `room` opened there, as its mark in the key folder names it once the room
    /// has it.
    fn opened_turn(
        &self,
        session: Option<&str>,
        mark: Option<&str>,
        room: Option<&str>,
    ) -> Option<String> {
        let folder = self.folder.as_deref()?;
        opened_before(folder, session?, room?)
            .then(|| resumed::OpenMark::read(folder, mark?)?.turn)
            .flatten()
    }

    /// The notes the person wrote at the place since `at`, oldest first, as the line an end adds: `wrote: <kind>
    /// <note>, ...`; nothing when there is none (or the notes are not read). A note written before `at` whose text
    /// the person revised in place since (row turn-names-plan: its newest version is theirs, from `at` on) is one of
    /// them, at the moment of that version. Row t29-turn-end-notes-since-start: the list asked for is bounded to the
    /// notes whose newest version is from `at` on (`since`), so the door gives those and not the place's history.
    /// For each task given to the person (its id, in `given`'s order): the lines of the state the newest earlier try
    /// left on it (row m3-handover-to-next-seat), none when no earlier try left words. An earlier try is one that
    /// ended (given back, refused, set aside or with a result) while the task lives on; its words are the text its
    /// holder left at that end (`tasks.tries`). The state is shown whole, line by line, as it was written: a seat that
    /// ended mid-row wrote there what is done, what runs, what to check next, the files, its branch and newest commit.
    /// Of a task repeated after a redo or a reopen, the result kept from an earlier try stands in its place, as the
    /// starter's choice shows it ([`earlier_lines`], row tasks-repeat-shows-result-and-check).
    /// Two requests at the door, only when tasks are given: the proofs for the reads and the reads of every try.
    fn left_by_earlier_tries(
        &self,
        given: &[(Value, String)],
        unread: &mut Vec<Unread>,
    ) -> Vec<Vec<String>> {
        let args: Vec<String> = given
            .iter()
            .map(|(task, _)| json!({ "task": task }).to_string())
            .collect();
        let read = self.told(args.len()).and_then(|told| {
            let params: Vec<String> = args
                .iter()
                .zip(&told)
                .map(|(a, t)| self.params_at(self.table.as_deref(), TRIES_VERB, a, Some(t)))
                .collect();
            let answers =
                door::ask_calls(&self.door, &params).map_err(|e| format!("{TRIES_VERB}: {e}"))?;
            Ok(args
                .iter()
                .zip(&told)
                .zip(answers)
                .map(|((a, t), answer)| self.answered(TRIES_VERB, a, t, answer))
                .collect::<Vec<_>>())
        });
        let answers = match read {
            Ok(answers) => answers,
            Err(e) => {
                unread.push(Unread::of("the state earlier tries left", &e));
                return vec![Vec::new(); given.len()];
            }
        };
        answers
            .into_iter()
            .map(|answer| match answer {
                Ok(seen) => earlier_lines(&seen, self.handoff),
                Err(e) => {
                    unread.push(Unread::of("the state earlier tries left", &e));
                    Vec::new()
                }
            })
            .collect()
    }

    /// For each task given to the person (its id, in `given`'s order): the lines of the earlier work on it that the
    /// starter's choice shows ([`earlier_lines`], row tasks-repeat-shows-result-and-check). With `none` there are none,
    /// and nothing is read at the door for them.
    fn earlier_work(
        &self,
        given: &[(Value, String)],
        unread: &mut Vec<Unread>,
    ) -> Vec<Vec<String>> {
        match self.handoff {
            Handoff::Nothing => vec![Vec::new(); given.len()],
            Handoff::Result | Handoff::History => self.left_by_earlier_tries(given, unread),
        }
    }

    /// THE FIRST START OF A SESSION (row m3-first-start-shows-what-was-carried): the lines of what was carried for
    /// `person`, ONE request at the door after the one that gives the key's proofs: the newest handover carried for it
    /// (`handover`, its own newest plan titled [`CARRIED`]) whole, as the charter is shown, or its ONE line when a newer
    /// plan of the person's own stands over it or it was seen ([`Handover`]; as the `plan` the start shows, no line);
    /// the titles of its carried memory notes, each with the one call that reads it, or the ONE line of those `seen`
    /// already; its last Complete turns of the room's page (`turns`, newest
    /// first, at most [`FIRST_TURNS`]) read whole, shown oldest first. A note or turn the recall already shows
    /// (`recalled`) is not shown twice. A memory list refused says nothing (a place with no kind `memory`); the
    /// handover's text or a turn refused is named among what was not read. Nothing carried: no line.
    #[allow(clippy::too_many_arguments)]
    fn carried_lines(
        &self,
        room: Option<&str>,
        session: &str,
        person: &Value,
        plan: Option<&Value>,
        handover: Option<Handover>,
        seen: &mut carried::Seen,
        turns: &[Value],
        recalled: &[String],
        unread: &mut Vec<Unread>,
        parts: &mut Vec<Part>,
    ) -> (Vec<String>, Option<String>) {
        if person.is_null() {
            return (Vec::new(), None);
        }
        let handover = handover.map(|handover| handover.after(seen));
        let turns = carried_turns(room, turns, recalled);
        let calls = carried_calls(room, handover.as_ref(), &turns);
        let answered = self.told(calls.len()).and_then(|told| {
            let params: Vec<String> = calls
                .iter()
                .zip(&told)
                .map(|((verb, args), t)| self.params(verb, args, Some(t)))
                .collect();
            let answers = door::ask_calls(&self.door, &params).map_err(|e| e.to_string())?;
            Ok(calls
                .iter()
                .zip(&told)
                .zip(answers)
                .map(|(((verb, args), t), answer)| self.answered(verb, args, t, answer))
                .collect::<Vec<_>>())
        });
        match answered {
            Ok(answered) => self.carried_shown(
                room, session, person, plan, handover, seen, recalled, answered, unread, parts,
            ),
            Err(e) => {
                unread.push(Unread::of("what was carried for you", &e));
                (Vec::new(), None)
            }
        }
    }

    /// The lines of what was carried for `person` from the answers to [`carried_calls`] (in their order), and the ONE
    /// line the opening names them by (row m3-opening-names-what-was-carried): each carried part the lines show, with
    /// its count, after [`CARRIED_SHOWN`]: the handover by its title, the memory notes and the kept turns, each by its
    /// ids. A part not shown (refused, or none) is not named, and one given in one line is named as that; nothing shown,
    /// no line. Among the turns read whole are openings that say what the person has seen, where the key folder does not:
    /// they are asked before a part is shown.
    #[allow(clippy::too_many_arguments)]
    fn carried_shown(
        &self,
        room: Option<&str>,
        session: &str,
        person: &Value,
        plan: Option<&Value>,
        handover: Option<Handover>,
        seen: &mut carried::Seen,
        recalled: &[String],
        answered: Vec<Result<Value, String>>,
        unread: &mut Vec<Unread>,
        parts: &mut Vec<Part>,
    ) -> (Vec<String>, Option<String>) {
        if person.is_null() {
            return (Vec::new(), None);
        }
        let room_id = room.unwrap_or_default();
        let mut answered = answered.into_iter();
        let listed = answered.next();
        let text = handover.as_ref().and_then(Handover::text);
        let text = text.and_then(|_| answered.next());
        let answered: Vec<Result<Value, String>> = answered.collect();
        for read in answered.iter().flatten() {
            seen.read(&read["output"]["turn"]);
        }
        let handover = handover.map(|handover| handover.after(seen));
        let mut lines = Vec::new();
        let mut named: Vec<String> = Vec::new();
        let listed = listed.and_then(Result::ok).unwrap_or_default();
        let listed = listed["output"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let (had, news): (Vec<&Value>, Vec<&Value>) = listed
            .iter()
            .filter(|n| !standing::tagged(n))
            .filter(|n| {
                n["writer"] == *person
                    && n["kind"] == MEMORY_KIND
                    && n["title"].as_str().is_some_and(|t| t.starts_with(CARRIED))
            })
            .partition(|n| seen.memory(n));
        named.extend(handover.as_ref().and_then(|h| h.as_plan(plan)));
        if let Some((part, name)) = handover.as_ref().and_then(|h| h.in_one_line(plan)) {
            named.push(name);
            lines.push(part.first.clone());
            parts.push(part);
        }
        if let Some(Handover::Whole(note)) = &handover {
            match text {
                Some(Ok(read)) => {
                    let read = read.get("output").cloned().unwrap_or(Value::Null);
                    let (text, stopped) = self.charter_whole(&note["note"], &read, unread);
                    let title = one_line(&text_of(&note["title"]), 200);
                    let first = view::line(format!(
                        "- note {}: \"{title}\" (the handover carried for you, at its version {}, {} lines; a note of kind {}, written by {}):",
                        view::titled(text_of(&note["note"]), &title),
                        view::thing(text_of(&read["pin"])),
                        text.lines().count(),
                        text_of(&note["kind"]),
                        view::person(text_of(&note["writer"]))
                    ));
                    seen.shows_handover(note);
                    named.push(format!(
                        "{HANDOVER_NAMED}\"{}\" (note {}, {} lines)",
                        one_line(&text_of(&note["title"]), 200),
                        text_of(&note["note"]),
                        text.lines().count()
                    ));
                    let what = view::line(format!(
                        "the handover carried for you, note {}",
                        view::thing(text_of(&note["note"]))
                    ));
                    let count = 1 + text.lines().count() + usize::from(stopped.is_some());
                    parts.push(Part::document(&first, count, what, &note["note"], None));
                    lines.push(first);
                    lines.extend(text.lines().map(|line| format!("  | {line}")));
                    if let Some(at) = stopped {
                        let rest = json!({ "document": { "entity": note["note"], "fork": null }, "at": read["version"], "offset": at });
                        lines.push(view::line(format!(
                            "- the handover is shown to its first {at} of {} characters; the rest: {}",
                            text_of(&read["chars"]),
                            view::call(format!("memory.read_document_at {rest}"))
                        )));
                    }
                }
                Some(Err(e)) => unread.push(Unread::of("the handover carried for you", &e)),
                None => {}
            }
        }
        // Those the person has seen are ONE line, which counts them all; a note carried since is shown by its title.
        if !had.is_empty() {
            let count = had.len() + news.len();
            let (part, name) = carried::memory_line(count, listed.len() == MEMORY_LISTED);
            named.push(name);
            lines.push(part.first.clone());
            parts.push(part);
        }
        for note in &news {
            seen.shows_memory(note);
        }
        let memory: Vec<&Value> = news
            .into_iter()
            .filter(|n| !recalled.contains(&format!("note {}", text_of(&n["note"]))))
            .collect();
        let memory_at = lines.len();
        for note in &memory {
            let title = one_line(&text_of(&note["title"]), 200);
            let read = json!({ "note": note["note"] });
            lines.push(view::line(format!(
                "- note {}: \"{title}\" (a memory carried for you, written by {}; {} reads it whole)",
                view::titled(text_of(&note["note"]), &title),
                view::person(text_of(&note["writer"])),
                view::call(format!("notes.brief.view {read}"))
            )));
        }
        if !memory.is_empty() {
            named.push(format!(
                "{}{MEMORY_NAMED}{})",
                memory.len(),
                memory
                    .iter()
                    .map(|n| text_of(&n["note"]))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let mut kept = Vec::new();
        let mut kept_ids = Vec::new();
        for answer in answered {
            match answer {
                Ok(read) => {
                    if let Some(t) = read.pointer("/output/turn").filter(|t| !t.is_null()) {
                        kept_ids.push(text_of(&t["turn"]));
                        kept.push(view::line(format!(
                            "- turn {} in room {}, kept by {} at {}{}, before this session: {}",
                            view::thing(text_of(&t["turn"])),
                            view::room(room_id),
                            view::person(text_of(&t["row"]["author"])),
                            kept::moment(t),
                            marks::of(t),
                            kept::words(t, 400)
                        )));
                    }
                }
                Err(e) => unread.push(Unread::of("your last turns", &e)),
            }
        }
        if !kept_ids.is_empty() {
            kept_ids.reverse();
            named.push(format!(
                "{} kept turns ({})",
                kept_ids.len(),
                kept_ids.join(", ")
            ));
        }
        // The carried memory notes are one part, read again by the one list of them (each line names its own read too);
        // the last turns one part, read again by the room's newest page of them.
        if let Some(first) = lines.get(memory_at) {
            let call = format!("{READ_AGAIN}notes.list {}", memory_args());
            parts.push(Part {
                first: first.clone(),
                lines: memory.len(),
                name: format!("the {} memory notes carried for you", memory.len()),
                call,
            });
        }
        if let Some(first) = kept.last() {
            let call = format!(
                "{READ_AGAIN}talk.read.room {}",
                newest_room_args(room_id, &Value::Null, Some(FIRST_TURNS))
            );
            parts.push(Part {
                first: first.clone(),
                lines: kept.len(),
                name: format!("your last {} turns before this session", kept.len()),
                call,
            });
        }
        lines.extend(kept.into_iter().rev());
        if lines.is_empty() {
            return (lines, None);
        }
        lines.insert(0, format!("- the first start of session {session} in this room: what was carried for you, once, whatever the task says (a later start of the session recalls by its words):"));
        let named = (!named.is_empty()).then(|| format!("{CARRIED_SHOWN}{}", named.join("; ")));
        (lines, named)
    }
}

/// The word an end says when the turn it was handed is not kept whole: then it marks no turn Complete.
pub const NOT_KEPT_WHOLE: &str = "hook.turn_not_kept_whole";

/// The flag of an end that says the words it is handed are the host's own and not the person's: the turn is kept with
/// them as they are, and with the mark that says so.
pub const HOST_ENDED: &str = "--host-ended";

/// The first words of what an end keeps of what was asked, and of what was done and said.
const ASKED: &str = "asked: ";
const DONE: &str = "done and said: ";
/// The first words of the line an end keeps in place of what was done and said when the harness's transcript could
/// not be read: the turn stays not Complete, and the next start of the person tells it so.
pub const UNREAD: &str = "the end of this turn is not kept: ";
/// The word an end says when the harness's transcript could not be read: it keeps the turn, not Complete.
pub const TRANSCRIPT_UNREAD: &str = "hook.transcript_unread";

/// A turn's whole text: its messages' texts, in order (a long text is kept in several messages, each the next piece).
fn whole_text(t: &Value) -> String {
    t["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .collect()
}

/// Why a turn's end is not kept, when an end kept it so: the first line of a message of the turn that begins with
/// UNREAD (an end that could not read its transcript posts its text so; a start's message begins with OPENED).
fn unkept(t: &Value) -> Option<String> {
    t["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .find_map(|text| text.strip_prefix(UNREAD))
        .map(|why| why.lines().next().unwrap_or_default().to_string())
}

/// What an end is handed: what was asked and what was said, when the input names them; else the turn as it is.
#[derive(Default)]
struct Handed {
    asked: Option<String>,
    /// Whether the latest user ask row carried an image and no text: distinct from an event that
    /// handed no ask at all, so a named open turn is not completed by an image-only prompt.
    asked_image: bool,
    work: exchange::Work,
    /// What its transcript holds before the last input: each input's words and its work, for the end of a turn that
    /// began at an earlier one.
    before: Vec<(Option<String>, exchange::Work)>,
    plain: String,
    /// The harness's session, when its JSON names one.
    session: Option<String>,
    /// Why the harness's transcript could not be read, when it could not (and no field gave what was said): the
    /// end of the turn is not known, so the turn is kept as not Complete, with this reason.
    unread: Option<String>,
    /// Its adapter says that the turn ended and said nothing: an end as any other.
    no_words: bool,
    /// How the turn was broken off, when it has no answer for that: it is kept with what it did, not Complete.
    broken: Option<Broken>,
    /// Whoever ended the turn says that the words handed in are the host's own ([`HOST_ENDED`]).
    by_host: bool,
    /// The transcript the end names, until it is known which part of it is the open turn's.
    transcript: Option<Transcript>,
    /// Single-pass scan of `transcript` (user ask rows with byte offsets/timestamps and work
    /// timestamps), kept immutable across `said_since_its_first_ask` so the one walker always
    /// sees the exact transcript order.
    transcript_scan: Option<turn_walk::TranscriptScan>,
    /// The log of the whole session, whatever of its last exchange stands above.
    log: live_import::SessionLog,
    /// Fail-closed reason when the hook received a cut/damaged carried envelope, truncated JSON,
    /// or malformed carried payload: posts ZERO turns and leaks ZERO bytes.
    rejected: Option<&'static str>,
}

impl Handed {
    pub(super) fn rejected(why: &'static str) -> Self {
        Self {
            rejected: Some(why),
            ..Self::default()
        }
    }

    /// Claude Code's `Stop` JSON gives what was last asked and what was said after it (from its transcript, or its
    /// `last_assistant_message`); a JSON with `asked` and `said` (or `prompt` and `response`) gives those; plain text
    /// of a company's loop, `asked: ...` then a line `done and said: ...`, gives those; anything else is the turn as
    /// it is. A truncated or damaged carried envelope or JSON event is refused fail-closed, never posted as plain text.
    fn of(input: &str) -> Handed {
        match unframe(input) {
            Unframed::Damaged(why) => return Self::rejected(why),
            Unframed::Carried(body) => {
                return match serde_json::from_str::<Value>(body) {
                    Ok(Value::Object(event)) => resumed::handed_from_event(event),
                    _ => Self::rejected("the carried event is not a valid JSON object"),
                };
            }
            Unframed::Raw(raw) => {
                let plain = raw.trim();
                if plain.starts_with('{') {
                    return match serde_json::from_str::<Value>(plain) {
                        Ok(Value::Object(event)) => resumed::handed_from_event(event),
                        _ => Self::rejected("the hook's JSON event is incomplete or malformed"),
                    };
                }
                let mut end = Self::default();
                if let Some((asked, said)) = plain
                    .strip_prefix(ASKED.trim_end())
                    .and_then(|s| s.split_once(&format!("\n{}", DONE.trim_end())))
                {
                    end.asked = Some(asked.trim().to_owned());
                    end.work.text(said.trim());
                } else {
                    end.plain = plain.to_owned();
                }
                end
            }
        }
    }

    /// Whether the words that end the turn are the host's own: whoever ended it says so, or it has no answer and a fixed
    /// line of this hook stands in the answer's place.
    fn host_ended(&self) -> bool {
        self.by_host || self.no_words || self.broken.is_some() || self.unread.is_some()
    }

    /// The readable fallback for a plain turn, a turn that was broken off or an unread transcript. How it ended comes
    /// first so a later start can find that without inspecting a prompt.
    fn whole(&self) -> String {
        if let Some(broken) = &self.broken {
            return broken.message(self.asked.as_deref(), &self.work.spoken());
        }
        if self.unread.is_some() {
            let prompt = self.asked.as_deref().map(|a| format!("\n{ASKED}{a}"));
            return format!("{}{}", self.tail(), prompt.unwrap_or_default());
        }
        if !self.plain.is_empty() || self.empty() {
            return self.plain.clone();
        }
        format!(
            "{ASKED}{}\n{}",
            self.asked.as_deref().unwrap_or_default(),
            self.tail()
        )
    }

    /// What the end says of the turn besides what was asked: what was done and said, after how the turn was broken off
    /// when it was, or, when the transcript could not be read, the line that says the turn's end is not kept and why.
    fn tail(&self) -> String {
        match (&self.broken, &self.unread) {
            (Some(broken), _) => broken.message(None, &self.work.spoken()),
            (None, Some(why)) => format!("{UNREAD}{why}"),
            (None, None) => format!("{DONE}{}", self.work.spoken()),
        }
    }

    /// The text an end adds to the turn a start opened with `opened` (its whole text): what was done and said alone
    /// when that start wrote the same asks, ALL of them (they stand in the turn once), else the whole turn. The asks
    /// are compared whole, never cut: an ask longer than the start kept is carried whole by the end.
    fn going_on(&self, opened: &str) -> String {
        // A seat name containing `asked: ` is not part of the task.
        let opened = opened
            .find(&format!("\n{ASKED}"))
            .map_or("", |at| &opened[at..]);
        match &self.asked {
            Some(asked) if flat(opened).contains(&format!("{ASKED}{}", flat(asked))) => self.tail(),
            _ => self.whole(),
        }
    }
}

/// A text's words joined by one space each, whole (no cut).
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
fn turn_of(input: &str) -> String {
    Handed::of(input).whole()
}

#[cfg(test)]
mod tests {
    use super::*;
    use host_door_client::ManualClock;
    use proofs_host::native::StandInDoor;

    fn turn(texts: &[&str]) -> Value {
        let messages = texts.iter().map(|text| json!({"text": text}));
        json!({"turn": "t", "end": "Complete", "row": {"author": "me", "at": 1}, "messages": messages.collect::<Vec<_>>()})
    }

    /// A key folder whose sessions noted these writes.
    fn noted(sessions: &[(&str, &str)]) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder.path().join(SESSIONS)).unwrap();
        for (session, notes) in sessions {
            std::fs::write(session_file(folder.path(), session), notes).unwrap();
        }
        folder
    }

    /// The seat's runner and model are safe for one line each; a swap is told once, at the first start of another session
    /// whose opening before it names another pair.
    #[test]
    fn seat_swap_only_on_the_first_start_with_a_changed_pair() {
        for (runner, model, pair) in [
            (None, None, "unknown / unknown"),
            (Some("  "), Some("m"), "unknown / m"),
            (Some(" r "), Some("model A"), "r / model A"),
            (Some("r\nx"), Some("a\u{2028}b"), "unknown / unknown"),
        ] {
            assert_eq!(seat_pair(runner, model), pair);
        }
        let (turn, after) = (json!("t"), Value::Null);
        let sign = Sign::Ask { turn, after };
        let page = |text: &str| json!({"turns": [{"turn": "t", "messages": [{"text": text}]}]});
        let opened = page(&opening_text(
            1,
            &[],
            Some("old"),
            "h / a",
            "carried\n",
            "task",
        ));
        let cut = page(&format!(
            "{OPENED}: 0 lines\nsession: old\nseat start: h / cu"
        ));
        let told = page(&format!(
            "{OPENED}: 0 lines\nsession: old\nasked: task\nseat start: k / a\n"
        ));
        let swap = Some("seat swap: h / a -> h / b".to_owned());
        for (page, session, pair, first) in [
            (&opened, "new", "h / b", (true, swap)),
            (&opened, "new", "h / a", (true, None)),
            (&opened, "old", "h / b", (false, None)),
            (&cut, "new", "h / b", (true, None)),
            (&told, "new", "h / b", (true, None)),
            (&Value::Null, "new", "h / b", (false, None)),
        ] {
            assert_eq!(sign.first_start(page, Some(session), pair), first);
        }
        assert_eq!(
            Sign::First.first_start(&Value::Null, Some("new"), "h / b"),
            (true, None)
        );
    }

    /// An end goes on with the turn its own session opened, or with one that no session opened and that names its asks; it
    /// adds what was said, what it wrote and its seat, and does not ask again.
    #[test]
    fn an_end_goes_on_only_with_a_turn_of_its_own_session() {
        let opened = |session| opening_text(0, &[], session, "r / m", "", "read page 3");
        let (one, none) = (opened(Some("s-1")), opened(None));
        for (session, asked, turn, own) in [
            (Some("s-1"), None, &one, true),
            (Some("s-2"), Some("read page 3"), &one, false),
            (Some("s-1"), Some("read page 3"), &none, false),
            (None, Some("read page 3"), &none, true),
            (None, Some("read page"), &none, false),
            (None, Some("read page 3"), &one, false),
            (None, None, &none, false),
        ] {
            assert_eq!(own_turn(session, asked, turn), own, "{session:?} {asked:?}");
        }
        for (input, session) in [
            (r#"{"session_id":"cc-1","prompt":"x"}"#, Some("cc-1")),
            (
                r#"{"conversationId":"agy-1","lastUserInput":"x"}"#,
                Some("agy-1"),
            ),
            ("read page 3", None),
        ] {
            assert_eq!(session_of_input(input).as_deref(), session);
        }
        assert_eq!(session_named(Some(" s\n1 ".into())).as_deref(), Some("s 1"));
        let handed = Handed::of("asked: read page 3\ndone and said: filed");
        let closing = completion_text(handed.going_on(&one), "\nwrote: plan n", "r / m");
        assert_eq!(
            closing,
            "done and said: filed\nwrote: plan n\nseat end: r / m"
        );
        assert_eq!(
            scored_text(&turn(&[&one, &closing])),
            "done and said: filed\nwrote: plan n"
        );
        let other = opening_text(0, &[], None, "r / m", "", "other task");
        assert_eq!(
            handed.going_on(&other),
            "asked: read page 3\ndone and said: filed"
        );
    }

    /// Row start-omits-carried-handover-under-plan: a plan of the person's own written after the newest carried handover
    /// leaves it one line; a wake, an older plan and a handover carried since do not.
    #[test]
    fn a_handover_is_whole_until_a_plan_stands_over_it() {
        let [today, yesterday, handover, again, wake] = [
            ("today", "Today", vec![]),
            ("yesterday", "Yesterday", vec![]),
            ("handover", "carried HANDOVER.md", vec![]),
            ("again", "carried STATE.md", vec![]),
            ("wake", "wake not before 1", vec!["wake", "wake-entry:gull"]),
        ]
        .map(|(note, title, tags)| json!({"note": note, "title": title, "tags": tags}));
        let given = |plans: &[&Value]| {
            let plans: Vec<Value> = plans.iter().map(|p| (*p).clone()).collect();
            Handover::of(&plans).map(|h| (text_of(&h.note()["note"]), h.text().is_some()))
        };
        let whole = |id: &str| Some((id.to_string(), true));
        let named = |id: &str| Some((id.to_string(), false));
        assert_eq!(given(&[]), None);
        assert_eq!(given(&[&today, &wake]), None);
        assert_eq!(given(&[&handover]), whole("handover"));
        assert_eq!(given(&[&handover, &yesterday]), whole("handover"));
        assert_eq!(given(&[&wake, &handover]), whole("handover"));
        assert_eq!(given(&[&today, &handover]), named("handover"));
        assert_eq!(given(&[&wake, &today, &handover]), named("handover"));
        assert_eq!(given(&[&today, &wake, &handover]), named("handover"));
        assert_eq!(given(&[&again, &today, &handover]), whole("again"));
    }

    /// The line is ONE whatever the title holds, and it ends with the call of its own part, as it is run.
    #[test]
    fn a_handovers_one_line_ends_with_the_call_that_reads_it() {
        let note = json!({"note": "h1", "title": "carried HANDOVER.md\n(of the quay)"});
        let (part, named) = Handover::line(&note);
        assert_eq!((part.lines, part.first.lines().count()), (1, 1));
        let head = "- note h1: \"carried HANDOVER.md (of the quay)\" (";
        assert!(part.first.starts_with(head), "{}", part.first);
        let read = r#"memory.read_document_at {"document":{"entity":"h1","fork":null},"at":null}"#;
        assert!(part.first.ends_with(&format!(": {read}")), "{}", part.first);
        assert_eq!(part.call, format!("{READ_AGAIN}{read}"));
        // The same read a part shown whole names, whatever the order its fields are printed in.
        let asked = |call: &str| {
            let (_, args) = call.rsplit_once("memory.read_document_at ").unwrap();
            serde_json::from_str::<Value>(args).unwrap()
        };
        let whole = Part::document("", 1, String::new(), &note["note"], None);
        assert_eq!(asked(&part.call), asked(&whole.call));
        assert!(!named.contains(" lines"), "{named}");
    }

    /// In the model view the line gives the note's number in both of its places and the title once, so the call is run
    /// as it stands there too; the opening the start posts names the note by its full id in every view.
    #[test]
    fn a_handovers_one_line_holds_its_number_alone_in_the_model_view() {
        view::open(Some("model"));
        let id = "ab".repeat(33);
        let listed = |note: &str| json!([{"note": note, "title": "carried HANDOVER.md"}]);
        let (full, shown) = (listed(&id), listed("no7"));
        let answer = json!({"result": {"output": &full, "model_output": shown}});
        view::heard("notes.list", &answer);
        let (part, named) = Handover::line(&full[0]);
        let mut opening = view::Opening::default();
        let line = opening.line(&part.first);
        assert!(
            line.starts_with("- note no7: \"carried HANDOVER.md\" ("),
            "{line}"
        );
        let read = r#"memory.read_document_at {"document":{"entity":"no7","fork":null},"at":null}"#;
        assert!(line.ends_with(&format!(": {read}")), "{line}");
        assert!(!line.contains(&id), "{line}");
        // The line has given the title: a head that comes after it says the number alone, and the same call.
        assert_eq!(
            opening.part(&part.name, &part.call),
            format!("the one line of the handover carried for you, note no7{READ_AGAIN}{read}")
        );
        assert!(part.first.contains(&id) && named.contains(&id), "{named}");
        view::open(None);
    }

    /// The newest ask and the last words of a transcript are kept; one that could not be read is said to be unread, and is
    /// no empty answer.
    #[test]
    fn a_transcript_that_could_not_be_read_is_no_empty_answer() {
        assert_eq!(turn_of("  the walnuts go north  "), "the walnuts go north");
        let dir = tempfile::tempdir().unwrap();
        let (log, gone) = (dir.path().join("t.jsonl"), dir.path().join("gone.jsonl"));
        let said = |who: &str, content: Value| {
            format!(
                "{}\n",
                json!({"type": who, "message": {"content": content}})
            )
        };
        let lines = [
            said("user", json!("first")),
            said("assistant", json!([{"type": "text", "text": "old"}])),
            said("user", json!([{"type": "text", "text": "where"}])),
            said("assistant", json!([{"type": "tool_use", "name": "Read"}])),
            said("user", json!([{"type": "tool_result", "content": "x"}])),
            said("assistant", json!([{"type": "text", "text": "north"}])),
        ];
        std::fs::write(&log, lines.concat()).unwrap();
        let whole = "asked: where\ndone and said: north";
        for input in [
            json!({"session_id": "s", "transcript_path": log}),
            json!({"asked": "where", "said": "north"}),
            json!({"session_id": "s", "transcript_path": gone, "prompt": "where", "last_assistant_message": "north"}),
        ] {
            assert_eq!(turn_of(&input.to_string()), whole);
        }
        assert_eq!(
            turn_of(r#"{"asked":"where","said":""}"#),
            "asked: where\ndone and said: "
        );
        let unread = Handed::of(
            &json!({"session_id": "s", "transcript_path": gone, "prompt": "where"}).to_string(),
        );
        let why = unread.unread.clone().unwrap();
        assert!(
            why.starts_with("the transcript ") && why.contains("could not be read"),
            "{why}"
        );
        assert_eq!(unread.whole(), format!("{UNREAD}{why}\nasked: where"));
        let opened = format!("{OPENED}: 0 lines\n{SESSION}s\n{ASKED}where");
        let going_on = format!("{}\nwrote: plan n1", unread.going_on(&opened));
        assert_eq!(unkept(&turn(&[&opened, &going_on])), Some(why));
        let asks_so = format!("{OPENED}: 0 lines\n{ASKED}{UNREAD}is a phrase in my ask");
        assert_eq!(unkept(&turn(&[&asks_so])), None);
    }

    /// The turns the move carried from outside are counted by kind, the asks to the seat named newest first within the
    /// block's characters, and one call reads exactly them.
    #[test]
    fn carried_outside_turns_are_counted_and_capped() {
        let carried = |first: String| {
            let mut turn = turn(&[&format!("{first}, carried in at the move:\n\nthe text")]);
            turn["turn"] = json!("a");
            turn
        };
        let mut turns = vec![turn(&[&format!("{OPENED}: 0 lines")])];
        turns.extend((1..=7).map(|day| {
            carried(format!(
                "ASK-{day}.md, an ask to you from the bindery, dated 2026-12-0{day}"
            ))
        }));
        turns.push(carried(
            "ANSWER.md, your letter to the bindery, dated 2026-12-03".into(),
        ));
        turns.push(carried(
            "ASK.md, your ask to the printer, dated 2026-12-04".into(),
        ));
        turns.push(turn(&["and the talk goes on"]));
        let (block, named, call) = outside_block("r1", &json!({"turns": turns})).unwrap();
        let counted = "7 asks to you, 1 letter of yours, 1 ask of yours";
        assert!(
            block[0].starts_with(OUTSIDE_HEAD)
                && block[0].contains(counted)
                && named.ends_with(counted)
        );
        assert_eq!(
            call,
            r#"talk.read.room {"room":"r1","after":"t","rows":9,"order":"OldestFirst"}"#
        );
        assert!(chars_of(&block) <= OUTSIDE_SHOWN);
        assert_eq!(
            block[1],
            "  - ask to you: ASK-7.md, from the bindery, dated 2026-12-07"
        );
        let shown = block
            .iter()
            .filter(|line| line.starts_with("  - ask to you: "))
            .count();
        let more = format!(
            "  - and {} more asks to you, which that call reads",
            7 - shown
        );
        assert!(shown < 7 && block.last() == Some(&more), "{block:#?}");
        assert!(outside_block("r1", &json!({"turns": [turns[0], turns[10]]})).is_none());
    }

    /// The answers since the person's newest kept turn that ended, newest first, each shown whole with what it answers; what
    /// one start read back is kept for the next, of one person.
    #[test]
    fn answers_stand_until_a_kept_turn_of_the_person_ends() {
        let said = |id: &str, author: &str, end: &str, text: &str| json!({"turn": id, "row": {"author": author, "at": 1, "addressed_to": ["me"]}, "end": end, "messages": [{"text": text}]});
        let me = json!("me");
        let opened = format!("{OPENED}: 1 lines");
        let page = [
            said("t7", "me", "Incomplete", &opened),
            said("t6", "me", "Complete", "and the third column"),
            said(
                "t5",
                "owner",
                "Complete",
                "answer to request 01aa (publish): the publish",
            ),
            said(
                "t4",
                "owner",
                "Complete",
                "answer to ask 01bb (ask): which scale\n\nthe old one",
            ),
            said("t3", "owner", "Complete", "answer to nothing"),
            said("t2", "me", "Complete", &opened),
            said("t1", "owner", "Complete", "answer to ask 01cc (ask): older"),
        ];
        let both = || vec![json!("t5"), json!("t4")];
        assert_eq!(answers_since_ended(&page, &me), (both(), true));
        assert_eq!(answers_since_ended(&page[..4], &me), (both(), false));
        assert_eq!(
            answers_until(&page[2..], &me, Some(&json!("t4"))),
            (vec![json!("t5")], Reach::Through)
        );
        assert_eq!(
            answers_until(&page[2..], &me, Some(&json!("t9"))),
            (both(), Reach::Ended)
        );
        assert_eq!(
            answers_until(&page[2..4], &me, None),
            (both(), Reach::Neither)
        );
        assert!(addressed_to(&page[3], &me) && !addressed_to(&page[3], &json!("other")));
        let block = answer_block(&page[3..4], "r1");
        assert_eq!(
            block[1..],
            [
                "- the answer to your ask 01bb: turn t4 in room r1, by owner at 1 (3 lines):",
                "  | answer to ask 01bb (ask): which scale",
                "  | ",
                "  | the old one"
            ]
        );
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        assert!(read_back_of(folder, "01ab", &me).is_none());
        keep_read_back(folder, "01ab", &me, &json!("t4"), &[json!("t1")], false);
        assert_eq!(
            read_back_of(folder, "01ab", &me),
            Some((json!("t4"), vec![json!("t1")], false))
        );
        assert!(
            read_back_of(folder, "01ab", &json!("other")).is_none()
                && read_back_file(folder, "../x").is_none()
        );
        let question = json!({"ask": "01ab", "row": "01cd", "row_line": "one", "question": "which port?\nthe second line", "asker": "p", "answer": {"text": "port 7\nand why", "by": "look", "at": 42}});
        let whole = "- your question 01ab on the row 01cd (one) is answered by look at 42:\n  the question, in full:\n  | which port?\n  | the second line\n  the answer, in full:\n  | port 7\n  | and why";
        assert_eq!(answer_lines(&question).join("\n"), whole);
        assert!(!answer_shown(folder, "01ab"));
        mark_answer_shown(folder, "01ab");
        assert!(answer_shown(folder, "01ab") && answer_file(folder, "../x").is_none());
    }

    /// Of a task tried before, a start shows the kept result whole with its check and the reason it was set aside; `none`
    /// shows nothing and `history` every try's words too. With no kept result it shows the state the newest try left.
    #[test]
    fn the_state_an_earlier_try_left_is_shown_whole_or_the_kept_result_with_its_check() {
        let mut seen = json!({"output": {
            "tries": [
                {"attempt": "t1", "number": 1, "by": "p-a", "at": 1, "ended": {"how": "Done", "at": 4, "text": "it balances\nsummed"}},
                {"attempt": "t2", "number": 2, "by": "p-a", "at": 6, "ended": {"how": "GivenBack", "at": 7, "text": "branch: row/x\nplace: /w/a"}},
                {"attempt": "t3", "number": 3, "by": "p-b", "at": 8, "ended": null}
            ],
            "results": [{"result": "r1", "attempt": "t1", "outcome": "Done", "by": "p-a", "at": 4, "text": "it balances\nsummed", "closes": false, "set_aside": {"by": "own", "at": 5, "why": "off by one"}}],
            "prior_check": {"result": "r1", "behind": "ask1", "judged": {"brief_revision": 2, "by": "judge"}, "done_means": ["green tests", "no lint"]}
        }});
        let result = "  the result its try 1 left (done by p-a at 4), set aside by own at 5, in full (2 lines):
  | it balances
  | summed
  recorded with it: the ask or the review ask1
  recorded with it: judged against revision 2 of the brief by judge
  recorded with it: the done means of revision 2, in full (2 lines):
  | green tests
  | no lint";
        let reason =
            "  the reason given by own, who set the result aside (1 lines):\n  reason: off by one";
        let history = "  history: the words its try 1 left (done by p-a at 4), in full (2 lines):
  | it balances
  | summed
  history: the words its try 2 left (given back by p-a at 7), in full (2 lines):
  | branch: row/x
  | place: /w/a
  history: the note own left as it set the result r1 aside at 5, in full (1 lines):
  | off by one";
        let shown = |seen: &Value, choice| earlier_lines(seen, choice).join("\n");
        assert_eq!(shown(&seen, Handoff::Result), format!("{result}\n{reason}"));
        assert_eq!(
            shown(&seen, Handoff::History),
            format!("{result}\n{reason}\n{history}")
        );
        assert_eq!(shown(&seen, Handoff::Nothing), "");
        seen["output"]["results"][0]["set_aside"]["why"] = json!("");
        assert_eq!(shown(&seen, Handoff::Result), result);
        seen["output"]["prior_check"] = Value::Null;
        let state = "  the state its try 2 left (given back by p-a), in full (2 lines, 3 tries in all):\n  | branch: row/x\n  | place: /w/a";
        assert_eq!(shown(&seen, Handoff::Result), state);
        for choice in [Handoff::Result, Handoff::Nothing, Handoff::History] {
            assert_eq!(Handoff::named(Some(choice.word())), Some(choice));
        }
        assert_eq!(
            (Handoff::named(Some("everything")), Handoff::default()),
            (None, Handoff::Result)
        );
        assert!(left_lines(&json!({"output": {"tries": [{"attempt": "t1", "number": 1, "by": "p-a", "ended": null}]}})).is_empty());
    }

    /// A create and an edit in place are writes of the session that made them; a read and a refused call are none.
    #[test]
    fn a_session_notes_its_edit_and_not_its_read() {
        let done = json!({"result": {"answer": "done", "output": {"note": "n-made"}}});
        let refused = json!({"result": {"answer": "refused"}});
        let edit = Some(r#"{"entity":"n-p","offset":0,"remove":0,"insert":"x"}"#);
        let read = Some(r#"{"document":{"entity":"n-p","fork":null},"at":null}"#);
        for (verb, args, answer, written) in [
            ("notes.create", None, &done, Some("n-made")),
            ("memory.edit_document", edit, &done, Some("n-p")),
            ("memory.edit_document", edit, &refused, None),
            ("memory.read_document_at", read, &done, None),
        ] {
            assert_eq!(session_written(verb, args, answer).as_deref(), written);
        }
        let folder = noted(&[]);
        note_write_of(folder.path(), "delta", "memory.edit_document", edit, &done);
        assert!(bookable(Some(folder.path()), Some("delta")).books("n-p"));
    }

    /// An end books the writes its session noted, and none of another named session's; a session that noted none, or no
    /// session, books what nobody noted and what the door noted for it.
    #[test]
    fn an_end_whose_session_noted_writes_books_those_alone() {
        let door = format!("{DOOR_SESSION}42-abcdef");
        let folder = noted(&[
            ("alpha", "n-alpha\n"),
            ("beta", "n-beta\n"),
            (&door, "n-door\n"),
        ]);
        for (session, books) in [
            (Some("alpha"), "n-alpha"),
            (Some("gamma"), "n-door n-unnoted"),
            (None, "n-door n-unnoted"),
            (Some(door.as_str()), "n-door"),
        ] {
            let end = bookable(Some(folder.path()), session);
            let booked = ["n-alpha", "n-beta", "n-door", "n-unnoted"]
                .into_iter()
                .filter(|note| end.books(note));
            assert_eq!(booked.collect::<Vec<_>>().join(" "), books, "{session:?}");
        }
        assert!(bookable(None, Some("alpha")).books("n-anything"));
    }

    /// An end with no open turn names the writes of its own session; with no session, those of its asks' starts and of the
    /// door's starts that are no longer open.
    #[test]
    fn an_end_without_a_start_names_its_sessions_writes() {
        let (gone, live) = (
            format!("{DOOR_SESSION}41-aaaaaa"),
            format!("{DOOR_SESSION}42-bbbbbb"),
        );
        let asks = format!("{HOOK_SESSION}{}-7-1", asks_digest("count the ledger"));
        let folder = noted(&[
            ("named", "n-named\n"),
            ("other", "n-other\n"),
            (&gone, "n-gone\n"),
            (&live, "n-live\n"),
            (&asks, "n-asks\n"),
        ]);
        mark_open(folder.path(), &live);
        let took = [gone.clone()];
        for (session, asked, took, names) in [
            (Some("named"), None, &[][..], "n-named"),
            (Some("named"), None, &took[..], "n-gone n-named"),
            (Some("fresh"), None, &[], ""),
            (None, Some("count the ledger"), &[], "n-asks n-gone"),
            (None, Some("other words"), &[], "n-gone"),
        ] {
            let named = noted_without_turn(folder.path(), session, asked, took);
            assert_eq!(named.into_iter().collect::<Vec<_>>().join(" "), names);
        }
        let wrote = turn(&[
            "asked: x\ndone and said: I wrote n-named\nwrote: observation n-gone, plan n-p",
        ]);
        assert!(
            books_note(&wrote, "n-gone")
                && books_note(&wrote, "n-p")
                && !books_note(&wrote, "n-named")
        );
        let door = turn(&[&format!(
            "{OPENED}: 0 lines\n{SESSION}{live}\nasked: the start at the door"
        )]);
        assert!(opened_at_door(&door) && !opened_at_door(&wrote));
    }

    /// The room is read as headers: an opening and an end that was not kept are told by the header alone, and a turn whose
    /// text was cut is read whole only where the cut text holds a word of the task.
    #[test]
    fn a_page_of_headers_tells_what_a_start_may_show_without_the_bodies() {
        let header = |turn: &str, at: u64, end: &str, first: &str| json!({"room": "r", "turn": turn, "at": at, "seat": "me", "end": end, "follows": null, "messages": [{"order": 0, "bytes": 70000, "shown": first.len(), "text": first}]});
        let page = headed(
            json!({"head": "t3", "more": false, "turns": [], "turn_headers": [
                header("t3", 30, "Complete", &format!("{OPENED}: 0 lines")),
                header("t2", 20, "Incomplete", &format!("{UNREAD}the transcript /x could")),
                header("t1", 10, "Complete", "asked: where the walnuts go"),
            ]}),
        );
        let turns = page["turns"].as_array().unwrap();
        assert_eq!(openings_of(&page, &json!("me")), [30]);
        assert_eq!((turns.len(), &turns[1]["row"]["author"]), (3, &json!("me")));
        assert!(unkept(&turns[1]).is_some() && unkept(&turns[0]).is_none());
        assert!(headed_kept_by_hooks(&turns[0]) && !headed_kept_by_hooks(&turns[2]));
        let whole = json!({"turns": [{"turn": "t1"}]});
        assert_eq!(headed(whole.clone()), whole);
        let text = "done: the walnuts";
        let cut = |bytes: usize| json!({"messages": [{"order": 0, "bytes": 9, "shown": 9, "text": format!("{OPENED}: 0")}, {"order": 1, "bytes": bytes, "shown": text.len(), "text": text}]});
        assert!(
            shown_whole(&cut(text.len()))
                && !shown_whole(&cut(70_000))
                && shown_whole(&turn(&["whole"]))
        );
        assert_eq!(scored_text(&cut(70_000)), text);
        let args = r#"{"room":"r","after":null,"rows":64,"order":"NewestFirst","limit""#;
        assert_eq!(
            newest_cut_args("r", 64, SCORE_BYTES),
            format!("{args}:4096}}")
        );
        assert_eq!(newest_headers_args("r", 64), format!("{args}:0}}"));
        assert_eq!(turn_args("r", &json!("t1")), r#"{"room":"r","turn":"t1"}"#);
        // A slice of a plan shows what the whole plan would.
        for plan in [
            "mile ".repeat(400),
            " \n".repeat(900) + &"word ".repeat(300),
            "short".into(),
            "x".repeat(1201),
        ] {
            let mut slice = String::new();
            let mut rest = plan.chars();
            while slice.len() < plan.len() && flat_chars(&slice) <= PLAN_SHOWN {
                slice.extend(rest.by_ref().take(PLAN_SHOWN + 1));
            }
            assert_eq!(one_line(&slice, PLAN_SHOWN), one_line(&plan, PLAN_SHOWN));
        }
        assert!(
            plan_slice(&json!("n1"), &Value::Null, 0)
                .contains(&format!("\"count\":{}", PLAN_SHOWN + 1))
        );
    }

    /// A task is looked up by the words that carry it, in any script, and a turn is found by the terms a note is found by.
    #[test]
    fn a_start_looks_up_the_words_that_carry_the_turn() {
        for (task, words) in [
            (
                "Where do the grafted WALNUTS go, and the quince?",
                "grafted walnuts quince",
            ),
            ("漢字 の 印刷", "漢字 の 印刷"),
            ("the CI of it", "ci"),
            ("who is it?", "who is it"),
            (" ?! ", ""),
        ] {
            assert_eq!(words_of(task).join(" "), words);
        }
        for (input, words) in [
            (r#"{"prompt":"walnut","session_id":"s"}"#, "walnut"),
            (r#"{"hook_event_name":"SessionStart"}"#, ""),
            ("walnut", "walnut"),
        ] {
            assert_eq!(words_of_input(input), words);
        }
        for (task, turn, held) in [
            ("漢字 walnut", "The Walnut, 漢字", true),
            ("漢字 walnut", "the quince hedge", false),
            (
                "低信頼の行を拾い直す",
                "MMFlash の領収書を読んだ。低信頼の行が 12 件あった。",
                true,
            ),
        ] {
            assert_eq!(held_of(&terms_of(task), turn) > 0, held);
        }
        let opened = format!("{OPENED}: 0 lines\n{ASKED}read page 3");
        for (first, kept) in [
            (opened.as_str(), true),
            ("asked: read page 3\ndone and said: kept", true),
            ("領収書を読んだ。", false),
        ] {
            assert_eq!(kept_by_hooks(&turn(&[first, "done and said: x"])), kept);
        }
    }

    /// Where a person stands: every note of the kind that its newest turn wrote.
    #[test]
    fn where_a_person_stands_is_every_note_of_the_kind_its_newest_turn_wrote() {
        let own = [400, 390, 200].map(|written| json!({"note": written, "written": written}));
        for (openings, notes) in [(&[][..], 1), (&[150, 380, 500], 2), (&[150], 3)] {
            assert_eq!(same_turn(&own, openings), own[..notes]);
        }
        assert!(same_turn(&[], &[150]).is_empty());
    }

    /// The variable that makes the test below one start.
    const AS_ONE_START: &str = "ONEIRON_TEST_AS_ONE_START";

    /// One whole `hook start` at a door whose place holds these notes, the newest first: it shows the person's newest plan,
    /// decision, result and research, and the newest plan of every other project. What the starts keep for themselves is
    /// research alone, and never the person's.
    #[test]
    fn a_start_shows_the_newest_research_with_the_newest_decision_and_result() {
        if std::env::var_os(AS_ONE_START).is_some() {
            main(None, "start", &["--query", "", "--place", "{}"]);
            return;
        }
        let held = [
            ("map every start by its door", "plan", "me", "start-map"),
            ("map every start", "plan", "me", "start-map"),
            ("ship the beta in spring", "plan", "me", "beta"),
            ("ship the beta", "plan", "me", "beta"),
            ("walnuts go north", "decision", "me", START_MAP_TAG),
            ("walnuts go south", "decision", "me", ""),
            ("nine sacks", "result", "me", ENDED_NO_TURN_TAG),
            ("two sacks", "result", "me", ""),
            (ENDED_NO_TURN_TITLE, "research", "me", ENDED_NO_TURN_TAG),
            (START_MAP_TITLE, "research", "me", START_MAP_TAG),
            ("where figs keep", "research", "you", ""),
            ("where walnuts keep", "research", "me", ""),
        ];
        let held = held.map(|(id, kind, writer, tag)| json!({"note": id, "title": id, "kind": kind, "writer": writer, "tags": ["project", tag]}));
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("door");
        let _door = crate::test_door::TestDoor::open(&at, move |verb, call| {
            let listed =
                |note: &&Value| verb == "notes.list" && note["kind"] == call["args"]["kind"];
            let output: Vec<&Value> = held.iter().filter(listed).collect();
            Some(json!({"result": {"output": output, "receipt": {"actor": {"id": "me"}}}}))
        });
        let mut start = Command::new(std::env::current_exe().unwrap());
        for var in [AS_VAR, PLACE_VAR, ROOM_VAR, SESSION_VAR, TABLE_VAR] {
            start.env_remove(var);
        }
        let test =
            "hook::tests::a_start_shows_the_newest_research_with_the_newest_decision_and_result";
        start.env(door::DOOR_VAR, &at).env(AS_ONE_START, "1");
        let ran = start
            .args(["--exact", test, "--nocapture"])
            .output()
            .unwrap();
        let shown = String::from_utf8(ran.stdout).unwrap();
        assert!(ran.status.success(), "{shown}");
        let of = |head: &str| {
            shown
                .lines()
                .filter(|line| line.starts_with(head))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let newest = |title: &str, kind: &str| {
            format!(
                "- note {title}: \"{title}\" (a note of kind {kind}, written by me; your newest {kind}"
            )
        };
        let notes = of("- note ");
        assert!(
            notes[0].starts_with(&newest("map every start by its door", "plan")),
            "{shown}"
        );
        let standing = [
            ("walnuts go north", "decision"),
            ("nine sacks", "result"),
            ("where walnuts keep", "research"),
        ];
        assert_eq!(
            notes[1..],
            standing.map(|(title, kind)| newest(title, kind) + ")")
        );
        let beta = "- project beta: note ship the beta in spring: \"ship the beta in spring\" (a note of kind plan, written by me)";
        assert_eq!(of("- project "), [beta]);
    }

    #[test]
    fn posting_hook_forwards_explicit_typed_addressed_and_keeps_prose_inert() {
        use pack_talk::forms::{Addressed, PostArgs};
        use proofs_host::seats::id;

        let prose = "Ask @other about this, not @everyone";
        let post = |placing: HookPlacing| -> PostArgs {
            let room = id("room").to_hex();
            let head = Value::Null;
            let place = placing.new_turn(placing.thread(), &head);
            let raw = placed_parts_args(&room, place, &[prose], "Incomplete", false);
            serde_json::from_str(&raw).unwrap()
        };
        let explicit = json!([{"Person": id("member")}, {"Handle": "@lead"}]);
        let told = post(HookPlacing {
            thread: Some(id("thread").to_hex()),
            answers: Some(id("message").to_hex()),
            addressed: AddressedRef::parse_env(&explicit.to_string()),
        });
        assert_eq!(told.placing.thread, Some(id("thread")));
        assert_eq!(told.placing.answers, Some(id("message")));
        assert_eq!(
            told.placing.addressed,
            [
                Addressed::Person(id("member")),
                Addressed::Handle("@lead".into())
            ]
        );
        let plain = post(HookPlacing::default());
        assert!(plain.placing.addressed.is_empty());
        assert_eq!(plain.parts[0].text, prose);
    }

    /// A post is told again where another turn landed since the head was read, and stands refused otherwise.
    #[test]
    fn a_post_is_told_again_only_when_another_turn_landed_since_the_head_was_read() {
        for (word, again) in [
            ("talk.shape_refused", true),
            ("gate.stale", true),
            ("gate.denied", false),
            (door::SIGN_THIS_FIRST, false),
        ] {
            let refused = json!({"error": {"code": 1, "message": "refused", "data": {"word": word, "why": "x"}}});
            assert_eq!(raced(&refused), again, "{word}");
        }
        assert!(!raced(&json!({"result": {"answer": "done"}})));
    }

    /// A start that names no session leaves a mark of its asks, under which the kit's server finds it and notes its writes;
    /// the end of the same asks takes it away. A mark alone opened no turn.
    #[test]
    fn a_start_with_no_session_is_marked_and_its_end_takes_the_mark() {
        let folder = noted(&[("beta", "n-beta\n"), ("w", "n-1\n")]);
        let folder = folder.path();
        let (mine, other) = (
            sessionless_mark("the  lead's\ntask"),
            sessionless_mark("another task"),
        );
        assert!(mine.starts_with(&format!(
            "{HOOK_SESSION}{}-",
            asks_digest("the lead's task")
        )));
        mark_open(folder, &mine);
        mark_open(folder, &other);
        assert!(
            start_given(folder, None) && open_session(folder).unwrap().starts_with(HOOK_SESSION)
        );
        std::fs::write(session_file(folder, &mine), "n-plan\n").unwrap();
        let end = bookable(Some(folder), None);
        assert!(end.books("n-plan") && !end.books("n-beta"));
        let open = || {
            (
                open_file(folder, &mine).exists(),
                open_file(folder, &other).exists(),
            )
        };
        close_sessionless(folder, Some("the lead's task"));
        assert_eq!(open(), (false, true));
        close_sessionless(folder, None);
        assert_eq!(open(), (false, false));

        let bare = "s\n1796769480198241222\n1/1\n";
        for (session, mark, none) in [
            ("s", bare.to_owned(), true),
            ("s", format!("s\n1\n{ROOM_LINE}r-1\n"), false),
            ("s", format!("s\n1\n{TOOK}{DOOR_SESSION}1-2\n"), false),
            ("w", "w\n1\n".to_owned(), false),
        ] {
            assert_eq!(opened_no_turn(folder, session, &mark), none, "{mark}");
        }
        assert_eq!(
            (
                mark_began(bare).as_str(),
                mark_began("s\nno moment\n").as_str()
            ),
            ("2026-12-08T22:38:00Z", "not read")
        );
    }

    /// A process that lives and is no ancestor of this test's, by its name in a mark: `<pid>/<its start time>`.
    struct Stranger(std::process::Child, String);

    impl Stranger {
        fn start() -> Stranger {
            let child = Command::new("sleep")
                .arg("600")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            let pid = child.id();
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
            let started = stat
                .rsplit_once(')')
                .unwrap()
                .1
                .split_whitespace()
                .nth(19)
                .unwrap()
                .to_owned();
            Stranger(child, format!("{pid}/{started}"))
        }
    }

    impl Drop for Stranger {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// A door joins the open turn of a hook in its own room, whatever the kinship of the two, and a hook takes a door's turn
    /// there; not in another room, not where a live server has it, and not where the harness was killed.
    #[test]
    fn the_room_joins_a_door_and_a_hook_of_one_seat() {
        let folder = noted(&[]);
        let folder = folder.path();
        let (here, me) = (this_machine(), lineage().remove(0));
        std::fs::create_dir_all(folder.join(OPEN_TURNS)).unwrap();
        // Over ssh every live mark counts, and with no machine's id a dead process cannot be told.
        let (near, known) = (!over_ssh(), !here.starts_with('-'));
        let mark = |harness: &str, more: &str| {
            format!("beta\n1\n111111111/1\n{MACHINE}{here}\n{HARNESS}{harness}\n{more}")
        };
        let room = format!("{ROOM_LINE}r-1\n");
        let kept_by = |server: &str| format!("{room}{KEPT_BY}{server} {here}\n");
        let dead = "999999999/1";
        for (mark, session, asked, looked_at, joins) in [
            (mark(&me, ""), None, Some("r-1"), near, false),
            (mark(&me, &room), None, None, near, false),
            (mark(&me, &room), None, Some("r-2"), near, false),
            (mark(&me, &room), None, Some("r-1"), true, true),
            (mark(&me, &room), Some("zeta"), Some("r-1"), near, false),
            (mark(&me, &kept_by(&me)), None, Some("r-1"), near, false),
            (mark(&me, &kept_by(dead)), None, Some("r-1"), known, true),
            (mark(dead, &room), None, Some("r-1"), known, false),
        ] {
            std::fs::write(open_file(folder, "beta"), &mark).unwrap();
            assert!(
                !looked_at || start_given_in(folder, session, asked) == joins,
                "{mark}{session:?} {asked:?}"
            );
        }
        mark_closed(folder, "beta");

        let server = Stranger::start();
        assert!(lives(&server.1) && !lineage().contains(&server.1));
        let door = format!("{DOOR_SESSION}7-abc");
        std::fs::write(
            open_file(folder, &door),
            format!(
                "{door}\n1\n444444444/1\n{}\n{MACHINE}{here}\n{room}",
                server.1
            ),
        )
        .unwrap();
        for (asked, looked_at, taken) in [
            (None, near, false),
            (Some("r-2"), near, false),
            (Some("r-1"), true, true),
        ] {
            let found = resumed::find_adoptable_door(folder, None, asked);
            assert!(
                !looked_at || found == taken.then(|| door.clone()),
                "{asked:?}"
            );
        }
        mark_open(folder, "gamma");
        mark_line(folder, "gamma", &format!("{TOOK}{door}"));
        mark_closed(folder, &door);
        assert!(!still_open(folder, &door));
        // A later start may have taken the mark to close it.
        let gamma = open_file(folder, "gamma");
        for rename in [false, true] {
            if rename {
                std::fs::rename(&gamma, gamma.with_extension("4242.closing")).unwrap();
            }
            assert_eq!(doors_taken(folder, Some("gamma"), None), [door.as_str()]);
            assert!(doors_taken(folder, Some("gam"), None).is_empty());
        }
        let mark = sessionless_mark("fold the heron");
        mark_open(folder, &mark);
        mark_line(folder, &mark, &format!("{TOOK}{door}"));
        assert_eq!(
            doors_taken(folder, None, Some("fold  the heron")),
            [door.as_str()]
        );
        assert!(doors_taken(folder, None, Some("another task")).is_empty());
    }

    /// A long start names its whole length and each of its parts, with the call that reads it again, inside the characters a
    /// harness shows, and ends with its length; its parts tile it. A short one stands as it is.
    #[test]
    fn a_long_start_names_its_length_and_parts_and_ends_with_the_mark() {
        let short = vec![
            "the vault recalls for p (1 lines):".to_owned(),
            "- note n: a plan".to_owned(),
        ];
        assert_eq!(with_head(short.clone(), &[], false), short);
        let id = "1".repeat(66);
        let place = r#"{"facet":"Whole","project":"Whole","relationship":"Whole","world":"01aa"}"#;
        for (blocks, lines, partial, within) in [
            (1, 600, 20, START_HEAD_WITHIN),
            (5, 400, 0, START_HEAD_WITHIN),
            (30, 40, 400, START_SHOWN),
        ] {
            let mut out = vec![
                format!("{PARTIAL}not read: {}", "x".repeat(partial));
                usize::from(partial > 0)
            ];
            let before = out.len();
            out.push("the vault recalls for p (9 lines):".into());
            let mut parts = Vec::new();
            for block in 0..blocks {
                let first = format!("- block {block} of the recall, a line that names it");
                out.push(first.clone());
                out.extend((0..lines).map(|line| format!("  | line {line} of block {block}")));
                let name = format!(
                    "the block {block} of the recall, with a long name that a short head cuts"
                );
                parts.push(match block % 2 {
                    0 => Part::document(&first, lines + 1, name, &json!(id), None),
                    _ => Part::of(
                        &first,
                        lines + 1,
                        name,
                        "tasks.list",
                        &format!("{{\"asked\":\"{id}\"}}"),
                        Some(place),
                    ),
                });
            }
            let read = "memory.read_document_at {}";
            let (shown, map) = with_map(out.clone(), &parts, partial > 0, read);
            let total = shown
                .iter()
                .map(|line| line.chars().count() + 1)
                .sum::<usize>();
            assert_eq!(shown[..before], out[..before]);
            assert!(
                shown[before].starts_with(&format!("{START_HEAD}{total} characters in all")),
                "{}",
                shown[before]
            );
            assert_eq!(
                shown.last().unwrap(),
                &format!("{START_END}{total} characters in all")
            );
            let heads: Vec<&String> = shown
                .iter()
                .filter(|line| line.starts_with(START_PART))
                .collect();
            let length = |head: &&String| {
                head.split(", ")
                    .nth(1)
                    .unwrap()
                    .split(' ')
                    .next()
                    .unwrap()
                    .parse::<usize>()
                    .unwrap()
            };
            assert_eq!(heads.iter().map(length).sum::<usize>(), total);
            let end = before + 1 + heads.len();
            assert!(
                shown[..end]
                    .iter()
                    .map(|line| line.chars().count() + 1)
                    .sum::<usize>()
                    <= within
            );
            assert_eq!(shown[end..shown.len() - 1], out[before..]);
            assert_eq!(map.len(), if blocks == 1 { 0 } else { 1 + heads.len() });
            assert!(
                blocks == 1 || shown[before].ends_with(read),
                "{}",
                shown[before]
            );
            let again = format!("{READ_AGAIN}tasks.list --place {place} {{\"asked\":\"{id}\"}}");
            assert!(
                blocks == 1 || map.iter().any(|line| line.ends_with(&again)),
                "{map:#?}"
            );
        }
    }

    /// A machine is told by its own id, or by its boot where it has none; a process of this machine that is gone is told
    /// so, and one of another machine is nobody's to judge.
    #[test]
    fn machine_fallback_and_proc_self_lineage_identify_local_dead_harness() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, text: Option<&str>| {
            let path = dir.path().join(name);
            text.map(|text| std::fs::write(&path, text).unwrap());
            path.to_str().unwrap().to_owned()
        };
        let (missing, empty) = (file("missing", None), file("empty", Some("  \n")));
        let (fixed, boot) = (
            file("fixed", Some("abc123\n")),
            file("boot", Some("boot-1\n")),
        );
        for (id, boot, machine) in [
            (&missing, &boot, "- boot-1"),
            (&empty, &boot, "- boot-1"),
            (&fixed, &boot, "abc123 boot-1"),
            (&fixed, &missing, "abc123 -"),
        ] {
            assert_eq!(machine_from(id, boot), machine);
        }
        for (a, b, same) in [
            (("m1", "b1"), ("m1", "b2"), true),
            (("m1", "b1"), ("m2", "b1"), false),
            (("-", "b1"), ("m1", "b1"), true),
            (("b1", "b1"), ("m1", "b1"), true),
            (("-", "b1"), ("m1", "b2"), false),
            (("-", "-"), ("-", "-"), false),
        ] {
            assert_eq!(same_machine(a.0, a.1, b.0, b.1), same, "{a:?} {b:?}");
            assert_eq!(same_machine(b.0, b.1, a.0, a.1), same, "{b:?} {a:?}");
        }
        let here = this_machine();
        let boot = here.split_once(' ').unwrap().1;
        assert_ne!(boot, "-");
        let me = lineage().remove(0);
        assert_eq!(
            me.split_once('/').unwrap().0.parse::<u32>().unwrap(),
            self_proc_pid()
        );
        let known = |machine: &str| format!("{machine} {boot}");
        for (of, seen_from, told) in [
            (known("-"), known("machine-1"), true),
            (known(boot), known("machine-1"), true),
            (known("machine-1"), known("-"), true),
            (known("machine-1"), known("machine-2"), false),
            ("- other-boot".into(), here.clone(), false),
        ] {
            let harness = format!("s1\n1\n{me}\n{MACHINE}{of}\n{HARNESS}999999999/1\n");
            assert_eq!(
                harness_gone_on(&harness, Some(0), &seen_from).is_some(),
                told,
                "{of}"
            );
            let server = format!("{DOOR_SESSION}1\n1\n{me}\n999999999/1\n{MACHINE}{of}\n");
            assert_eq!(
                server_gone_on(&server, Some(0), &seen_from).is_some(),
                told,
                "{of}"
            );
            let keeper = format!("{KEPT_BY}999999999/1 {of}\n");
            assert_eq!(kept_by_live_on(&keeper, &seen_from), !told, "{of}");
        }
    }

    #[test]
    fn start_shown_setting_decodes_default_custom_and_unbounded() {
        assert_eq!(
            START_SHOWN_KEY,
            core_machine::KEY_START_SHOWN_CHARS.as_str()
        );
        assert_eq!(start_shown_from_setting(None), Some(START_SHOWN));
        assert_eq!(
            start_shown_from_setting(Some(&json!({"value": {"Int": 6_000}}))),
            Some(6_000)
        );
        assert_eq!(
            start_shown_from_setting(Some(&json!({"value": {"Int": 0}}))),
            None
        );
        assert_eq!(
            start_shown_from_setting(Some(&json!({"value": "Absent"}))),
            None
        );
    }

    fn carried_frame(body: &str) -> String {
        let sha = core_base::hex::encode(
            ring::digest::digest(&ring::digest::SHA256, body.as_bytes()).as_ref(),
        );
        format!(
            "{CARRIED_FRAME_HEAD}{} {sha}]\n{body}\n[/oneiron.carried/1]\n",
            body.len()
        )
    }

    #[test]
    fn carried_frame_and_truncated_json_fail_closed() {
        let payload = json!({
            "session_id": "s-1",
            "session_log": [{"name": "s-1.jsonl", "base64": "eyJ0eXBlIjoidXNlciJ9"}]
        })
        .to_string();
        let framed = carried_frame(&payload);
        assert_eq!(unframe(&framed), Unframed::Carried(payload.as_str()));
        let intact = Handed::of(&framed);
        assert!(intact.rejected.is_none() && intact.log.alone() && intact.empty());

        // Every strict prefix of a framed carried event up to the closing bracket is refused fail-closed.
        let end_bracket = framed.len() - 1;
        for cut in 1..end_bracket {
            if !framed.is_char_boundary(cut) {
                continue;
            }
            let prefix = &framed[..cut];
            assert!(matches!(unframe(prefix), Unframed::Damaged(_)), "cut={cut}");
            let handed = Handed::of(prefix);
            assert!(
                handed.rejected.is_some() && handed.empty() && handed.whole().is_empty(),
                "cut={cut}"
            );
        }

        // Corrupted digest or trailing bytes after the closing marker are refused fail-closed.
        let bad_sha = framed.replacen(" ", " ", 1);
        let mut flipped = framed.clone();
        let at = flipped.find("]\n").unwrap() - 1;
        let replacement = if &flipped[at..at + 1] == "0" {
            "1"
        } else {
            "0"
        };
        flipped.replace_range(at..at + 1, replacement);
        assert!(Handed::of(&flipped).rejected.is_some(), "{bad_sha}");
        assert!(Handed::of(&format!("{framed}extra")).rejected.is_some());

        // Every strict non-empty prefix of an unframed JSON event is refused fail-closed, never plain text.
        for cut in 1..payload.len() {
            if !payload.is_char_boundary(cut) {
                continue;
            }
            let prefix = &payload[..cut];
            let handed = Handed::of(prefix);
            assert!(
                handed.rejected.is_some() && handed.empty() && handed.whole().is_empty(),
                "unframed cut={cut}"
            );
            assert!(words_of_input(prefix).is_empty(), "words cut={cut}");
        }
    }

    proptest::proptest! {
        #[test]
        fn any_cut_of_any_framed_or_json_carried_event_fails_closed(
            session in "[a-zA-Z0-9_-]{1,32}",
            secret in "[a-zA-Z0-9_+/= -]{1,128}",
            cut_frac in 0_usize..1000,
        ) {
            use base64::Engine;
            let b64 = base64::engine::general_purpose::STANDARD.encode(secret.as_bytes());
            let body = json!({
                "session_id": session,
                "session_log": [{"name": "s.jsonl", "base64": b64}]
            }).to_string();
            let framed = carried_frame(&body);
            // Cut strictly before the closing `]` of `[/oneiron.carried/1]`.
            let max_cut = framed.len() - 2;
            let mut cut = 1 + (cut_frac % max_cut);
            while !framed.is_char_boundary(cut) {
                cut -= 1;
            }
            let h = Handed::of(&framed[..cut]);
            proptest::prop_assert!(h.rejected.is_some());
            proptest::prop_assert!(h.empty());
            proptest::prop_assert!(h.whole().is_empty());

            // Same for an unframed JSON cut.
            let mut jcut = 1 + (cut_frac % (body.len() - 1));
            while !body.is_char_boundary(jcut) {
                jcut -= 1;
            }
            let jh = Handed::of(&body[..jcut]);
            proptest::prop_assert!(jh.rejected.is_some());
            proptest::prop_assert!(jh.empty());
            proptest::prop_assert!(jh.whole().is_empty());
        }
    }

    // Guards against a transcript holding private material being posted whole to the room.
    /// An ancestor that is an ssh server's, met before the harness, says the start ran at the far end of an ssh: its
    /// line is `far sshd`, never the server's own process, which ends with the ssh command.
    #[test]
    fn a_start_under_an_sshd_names_no_process_of_it_as_its_harness() {
        use Ancestor::{Harness, Runner, Sshd};
        let lineage: Vec<String> = ["10/1", "11/1", "12/1", "13/1", "14/1", "15/1"]
            .map(String::from)
            .to_vec();
        let kinds = |kinds: &'static [Ancestor]| {
            move |p: &str| {
                let n: usize = p.split('/').next().unwrap().parse().unwrap();
                kinds.get(n - 11).copied().unwrap_or(Harness)
            }
        };
        // The gate's shape on the door host: the hook, then the sshd session of its own ssh.
        assert_eq!(harness_in(&lineage, kinds(&[Sshd])), FAR_SSHD);
        // A shell given -c between them is a runner: the walk goes on to the sshd.
        assert_eq!(harness_in(&lineage, kinds(&[Runner, Sshd])), FAR_SSHD);
        // A harness before any sshd is the harness, as before (a harness started in an ssh session).
        assert_eq!(
            harness_in(&lineage, kinds(&[Runner, Harness, Sshd])),
            "12/1"
        );
        assert_eq!(harness_in(&lineage, kinds(&[Harness])), "11/1");
        // Runners alone: none read.
        let runners: &[Ancestor] = &[Runner, Runner, Runner, Runner, Runner];
        assert_eq!(harness_in(&lineage, kinds(runners)), "-");
        // This test's own process is no sshd.
        assert!(!sshd(&this_process().unwrap()));
        assert!(!sshd("not a process"));
    }

    /// A harness named to a start is taken when it is a live process of this user on this machine, or named on another
    /// machine; else why not is said.
    #[test]
    fn a_named_harness_is_taken_when_it_lives_here_or_runs_elsewhere() {
        let here = this_machine();
        let proc = std::path::Path::new("/proc");
        let me = this_process().unwrap();
        let (pid, started) = me.split_once('/').unwrap();
        assert_eq!(named_harness(pid, None, &here, proc), Ok(me.clone()));
        assert_eq!(named_harness(&me, None, &here, proc), Ok(me.clone()));
        let ours = here.split(' ').next().unwrap();
        if ours != "-" {
            assert_eq!(named_harness(pid, Some(ours), &here, proc), Ok(me.clone()));
        }
        // Another machine's process is never looked at from here.
        let far = "0123456789abcdef0123456789abcdef";
        if ours != far {
            assert_eq!(
                named_harness("999999999", Some(far), &here, proc),
                Ok(format!("far {far}"))
            );
        }
        assert!(named_harness(pid, Some("not a machine"), &here, proc).is_err());
        // The pid given again to another process, a process that ended, one that never was, no process at all.
        let other = format!("{pid}/{}", started.parse::<u64>().unwrap() + 1);
        assert!(named_harness(&other, None, &here, proc).is_err());
        let mut child = std::process::Command::new("/bin/true").spawn().unwrap();
        let gone = child.id().to_string();
        child.wait().unwrap();
        assert!(named_harness(&gone, None, &here, proc).is_err());
        for not in ["999999999", "0", "", "abc", "12/x", "-5"] {
            assert!(named_harness(not, None, &here, proc).is_err(), "{not}");
        }
        // Not this user's: any live process in /proc owned by another uid (e.g. PID 1 outside a user/PID namespace).
        // SAFETY: geteuid takes no arguments, has no preconditions and cannot fail.
        let me = unsafe { libc::geteuid() };
        if let Some(foreign_pid) = std::fs::read_dir(proc).ok().and_then(|entries| {
            entries.flatten().find_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                if !name.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                use std::os::unix::fs::MetadataExt;
                let meta = std::fs::metadata(entry.path()).ok()?;
                (meta.uid() != me).then_some(name)
            })
        }) {
            assert!(named_harness(&foreign_pid, None, &here, proc).is_err());
        }
    }

    /// The lines a mark names its harness and its scope by: a named harness says so; a scope stands when named.
    #[test]
    fn a_marks_harness_and_scope_lines_say_how_it_was_named() {
        let processes: Vec<String> = vec![this_process().unwrap()];
        let named = MarkNaming {
            harness: Some("4242/7".into()),
            scope: Some("work".into()),
        };
        assert_eq!(
            named.lines("s1", &processes),
            format!("{HARNESS}4242/7\n{HARNESS_SOURCE}{EXPLICIT}\n{SCOPE_LINE}work\n")
        );
        // A door's own start names no harness, but its scope.
        assert_eq!(
            named.lines(&format!("{DOOR_SESSION}x"), &processes),
            format!("{SCOPE_LINE}work\n")
        );
        let none = MarkNaming::default();
        let lines = none.lines("s1", &processes);
        assert!(
            lines.starts_with(HARNESS)
                && !lines.contains(HARNESS_SOURCE)
                && !lines.contains(SCOPE_LINE)
        );
        for scope in ["turn", "work", "room-talk", "a1"] {
            assert!(is_scope(scope), "{scope}");
        }
        for scope in ["", "Work", "work turn", "work_turn", &"w".repeat(33)] {
            assert!(!is_scope(scope), "{scope}");
        }
    }

    /// A mark of no scope line is of the default scope; one whose harness was read from the start's ancestors waits out
    /// the grace from its moment, and one whose harness was named does not.
    #[test]
    fn the_scope_of_a_mark_and_the_grace_of_an_inferred_harness() {
        let here = this_machine();
        let now = std::time::SystemTime::now();
        let ns = |ago: u64| {
            (now - Duration::from_secs(ago))
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        };
        let mark = |ago: u64, more: &str| {
            format!(
                "s\n{}\n111/1\n{MACHINE}{here}\n{HARNESS}999999999/1\n{more}",
                ns(ago)
            )
        };
        assert_eq!(mark_scope(&mark(0, "")), DEFAULT_SCOPE);
        assert_eq!(mark_scope(&mark(0, &format!("{SCOPE_LINE}work\n"))), "work");
        assert_eq!(own_scope(), DEFAULT_SCOPE);
        // The parse of a mark is the same with the new lines as without.
        let old = resumed::OpenMark::parse(&mark(0, "room r\n")).unwrap();
        let new = resumed::OpenMark::parse(&mark(
            0,
            &format!("{HARNESS_SOURCE}{EXPLICIT}\n{SCOPE_LINE}work\nroom r\n"),
        ))
        .unwrap();
        assert_eq!(old, new);
        // Inferred: in the grace until its moment is HARNESS_GONE_GRACE_SECONDS old.
        assert!(in_grace(&mark(0, ""), now));
        assert!(in_grace(&mark(HARNESS_GONE_GRACE_SECONDS - 5, ""), now));
        assert!(!in_grace(&mark(HARNESS_GONE_GRACE_SECONDS + 1, ""), now));
        assert!(!in_grace("s\n1\n111/1\n", now), "a mark of long ago");
        // A harness at the far end of an ssh is judged by the servers that took its mark, never by the grace.
        let far = |line: &str| format!("s\n{}\n111/1\n{MACHINE}{here}\n{HARNESS}{line}\n", ns(0));
        for line in ["far sshd", "far 10.0.0.7 4001", "-"] {
            assert!(!in_grace(&far(line), now), "{line}");
        }
        // Named: never in the grace; its harness is gone, and so is its turn.
        let named = mark(0, &format!("{HARNESS_SOURCE}{EXPLICIT}\n"));
        assert!(!in_grace(&named, now));
        assert!(harness_gone_on(&named, Some(0), &here).is_some());
        assert!(harness_named(&named) && !harness_named(&mark(0, "")));
        // The lines the start writes are no processes of it and stand among a mark's other lines.
        assert!(resumed::is_mark_meta(&format!("{SCOPE_LINE}work")));
        assert!(resumed::is_mark_meta(&format!(
            "{HARNESS_SOURCE}{EXPLICIT}"
        )));
    }

    #[test]
    fn private_material_in_an_end_is_never_posted_to_the_room() {
        let done = |output: Value| json!({"result": {"answer": "done", "output": output, "receipt": {"actor": {"id": "me"}}}});
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("door");
        let door = crate::test_door::TestDoor::open(&at, move |verb, _call| {
            Some(match verb {
                "setting.read" => done(json!({"value": {"Int": 1000}})),
                "talk.read.room" => done(json!({"turns": [], "head": null, "next_after": null})),
                POST => done(json!({"turn": "ab12"})),
                _ => done(json!([])),
            })
        });
        let hook = Hook {
            started: Instant::now(),
            count_set: false,
            initial_limit: RefCell::new(None),
            known_deadline: std::cell::Cell::new(None),
            notice: RefCell::new(None),
            silent: Default::default(),
            door: at,
            key: None,
            folder: None,
            place: Some("{}".to_string()),
            room: Some("r1".to_string()),
            placing: HookPlacing::default(),
            table: None,
            handoff: Handoff::default(),
            cwd: None,
            attachments: RefCell::default(),
        };
        let event = json!({"asked": "read", "said": "done", "session": "s1", "exchange_parts": [
            {"type": "tool_call", "id": "one", "name": "read", "input": {"password": "hunter2"}}
        ]});
        let handed = Handed::of(&event.to_string());
        assert!(handed.restricted());
        let (_code, kept) = hook.end(&handed, Some("s1"), &[]);
        assert!(!kept);
        assert!(door.told(POST).is_empty(), "{:?}", door.told(POST));
    }

    proptest::proptest! {
        /// Law (row no-clock-closes-a-turn-that-nothing-beats): a clock judges only what
        /// promised to beat. An unkept mark whose harness cannot be looked at from here is
        /// always `HarnessState::Unknown` (never gone) at any age; a mark taken by a far server
        /// is gone iff its beat exceeds `BEAT_BOUND_SECONDS`; a local harness or local keeper
        /// is judged strictly by the look regardless of beat age.
        #[test]
        fn no_clock_closes_an_unkept_far_mark_and_only_a_kept_far_mark_is_judged_by_its_beat(
            age in proptest::option::of(proptest::prop_oneof![
                0_u64..=(BEAT_BOUND_SECONDS + 3_000),
                proptest::num::u64::ANY,
            ]),
        ) {
            let here = this_machine();
            let me = lineage().remove(0);
            let dead = "999999999/1";
            let other = "other-machine other-boot";

            // Unkept marks whose harness cannot be looked at from here are always Unknown.
            for unkept in [
                format!("s\n1\n111/1\n{MACHINE}{here}\n{HARNESS}far 10.0.0.7 4001\n"),
                format!("s\n1\n111/1\n{MACHINE}{here}\n{HARNESS}-\n"),
                format!("s\n1\n111/1\n{MACHINE}{other}\n{HARNESS}{dead}\n"),
                "s\n1\n111/1\n".to_string(),
            ] {
                let state = harness_state_on(&unkept, age, &here);
                proptest::prop_assert_eq!(state, HarnessState::Unknown);
                proptest::prop_assert_eq!(harness_gone_on(&unkept, age, &here), None);
            }

            // A far mark taken by a server on another machine promised to beat.
            let kept_far = format!(
                "s\n1\n111/1\n{MACHINE}{here}\n{HARNESS}far 10.0.0.7 4001\n\
                 {KEPT_BY}12345/67 {other}\n"
            );
            let state = harness_state_on(&kept_far, age, &here);
            match age {
                Some(a) if a > BEAT_BOUND_SECONDS => {
                    proptest::prop_assert!(matches!(state, HarnessState::Gone(_)));
                }
                Some(_) => proptest::prop_assert_eq!(state, HarnessState::Lives),
                None => proptest::prop_assert_eq!(state, HarnessState::Unknown),
            }

            // Local harness or local keeper: judged strictly by the look, never by age.
            let local_dead = format!("s\n1\n111/1\n{MACHINE}{here}\n{HARNESS}{dead}\n");
            let dead_state = harness_state_on(&local_dead, age, &here);
            proptest::prop_assert!(matches!(dead_state, HarnessState::Gone(_)));
            let local_live = format!("s\n1\n111/1\n{MACHINE}{here}\n{HARNESS}{me}\n");
            let live_state = harness_state_on(&local_live, age, &here);
            proptest::prop_assert_eq!(live_state, HarnessState::Lives);
            let kept_local_dead = format!(
                "s\n1\n111/1\n{MACHINE}{here}\n{HARNESS}far 10.0.0.7 4001\n\
                 {KEPT_BY}{dead} {here}\n"
            );
            let kdead = harness_state_on(&kept_local_dead, age, &here);
            proptest::prop_assert!(matches!(kdead, HarnessState::Gone(_)));
            let kept_local_live = format!(
                "s\n1\n111/1\n{MACHINE}{here}\n{HARNESS}far 10.0.0.7 4001\n\
                 {KEPT_BY}{me} {here}\n"
            );
            let klive = harness_state_on(&kept_local_live, age, &here);
            proptest::prop_assert_eq!(klive, HarnessState::Lives);
        }

        /// Law (row the-hook-places-its-turn-in-a-thread): a turn placed in a thread never
        /// produces a null thread or null head (cannot fall back to trunk), a thread retry line
        /// never retries `talk.shape_refused` or any non-`gate.stale` refusal, and `thread_tip`
        /// follows the thread's last reply or its anchor when empty.
        #[test]
        fn thread_post_place_never_falls_back_to_trunk_or_retries_shape_refusal(
            room in "[a-f0-9]{8,16}",
            thread in "[a-f0-9]{8,16}",
            replies in proptest::collection::vec("[a-f0-9]{8,16}", 0..6),
            answers in proptest::option::of("[a-f0-9]{8,16}"),
            handles in proptest::collection::vec("[a-z0-9_-]{1,12}", 0..4),
            host_ended in proptest::bool::ANY,
            word in proptest::prop_oneof![
                proptest::strategy::Just("talk.shape_refused".to_string()),
                proptest::strategy::Just("talk.link_refused".to_string()),
                proptest::strategy::Just("talk.not_in_room".to_string()),
                proptest::strategy::Just("gate.stale".to_string()),
                proptest::strategy::Just("grant.missing_power".to_string()),
                r"[a-z]{3,8}\.[a-z_]{3,12}",
            ],
        ) {
            let reply_vals: Vec<Value> = replies.iter().map(|id| json!({"turn": id})).collect();
            let tip = thread_tip(&thread, &reply_vals);
            if let Some(last) = replies.last() {
                proptest::prop_assert_eq!(&tip, last);
            } else {
                proptest::prop_assert_eq!(&tip, &thread);
            }

            let addressed: Vec<AddressedRef> = handles
                .into_iter()
                .map(AddressedRef::Handle)
                .collect();
            let raw = placed_parts_args(
                &room,
                PostPlace::NewInThread {
                    thread: &thread,
                    after: &tip,
                    answers: answers.as_deref(),
                    addressed: &addressed,
                },
                &["hello"],
                "Incomplete",
                host_ended,
            );
            let parsed: Value = serde_json::from_str(&raw).unwrap();
            proptest::prop_assert_eq!(parsed["placing"]["room"].as_str(), Some(room.as_str()));
            proptest::prop_assert_eq!(parsed["placing"]["thread"].as_str(), Some(thread.as_str()));
            proptest::prop_assert_eq!(parsed["placing"]["head"].as_str(), Some(tip.as_str()));
            proptest::prop_assert!(parsed["placing"]["continues"].is_null());
            proptest::prop_assert_eq!(parsed["placing"]["answers"].as_str(), answers.as_deref());
            proptest::prop_assert_eq!(
                parsed["placing"]["addressed"].as_array().map(Vec::len),
                Some(addressed.len())
            );

            let trunk_raw = placed_parts_args(
                &room,
                PostPlace::NewOnTrunk {
                    head: &Value::Null,
                    answers: None,
                    addressed: &[],
                },
                &["hello"],
                "Incomplete",
                false,
            );
            let trunk_parsed: Value = serde_json::from_str(&trunk_raw).unwrap();
            proptest::prop_assert!(trunk_parsed["placing"]["thread"].is_null());
            proptest::prop_assert!(trunk_parsed["placing"]["answers"].is_null());
            proptest::prop_assert_eq!(&trunk_parsed["placing"]["addressed"], &json!([]));

            let line = RetryLine::Thread(&thread);
            proptest::prop_assert!(!line.retries_word("talk.shape_refused"));
            proptest::prop_assert!(!line.retries_word("talk.link_refused"));
            proptest::prop_assert!(!line.retries_word("talk.not_in_room"));
            proptest::prop_assert_eq!(line.retries_word(&word), word == "gate.stale");
        }
    }

    #[test]
    fn start_given_for_respects_room_over_ssh_and_takes_newest_unkept_far_mark_at_any_age() {
        let folder = noted(&[]);
        let folder = folder.path();
        std::fs::create_dir_all(folder.join(OPEN_TURNS)).unwrap();
        let here = this_machine();
        let aged = std::time::SystemTime::now() - std::time::Duration::from_secs(2_190);
        let write_far = |session: &str, at: u128, room: &str| {
            let path = open_file(folder, session);
            std::fs::write(
                &path,
                format!(
                    "{session}\n{at}\n111111111/1\n{MACHINE}{here}\n\
                     {HARNESS}far 10.0.0.7 4001\n{ROOM_LINE}{room}\n"
                ),
            )
            .unwrap();
            std::fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(aged)
                .unwrap();
        };
        write_far("older-far", 100, "r-main");
        write_far("newer-far", 200, "r-main");

        // A fork's server in another room takes no mark of the main room, even over ssh or at
        // initialize.
        assert!(!start_given_for(folder, None, Some("r-fork"), false, true));
        assert!(!start_given_for(folder, None, Some("r-fork"), true, true));
        assert!(!start_given_for(
            folder,
            Some("fork"),
            Some("r-main"),
            true,
            true,
        ));
        assert!(
            !std::fs::read_to_string(open_file(folder, "older-far"))
                .unwrap()
                .contains(KEPT_BY)
        );
        assert!(
            !std::fs::read_to_string(open_file(folder, "newer-far"))
                .unwrap()
                .contains(KEPT_BY)
        );

        // A server in the main room takes the newest unkept far mark at 2,190 s age.
        assert!(start_given_for(folder, None, Some("r-main"), true, true));
        assert!(
            !std::fs::read_to_string(open_file(folder, "older-far"))
                .unwrap()
                .contains(KEPT_BY)
        );
        assert!(
            std::fs::read_to_string(open_file(folder, "newer-far"))
                .unwrap()
                .contains(KEPT_BY)
        );
    }

    /// How long the recall of a late start takes: longer than the start has for it.
    const LATE: Duration = Duration::from_millis(stream::DEFAULT_MS + 1_000);
    /// How long the door takes to refuse a post that another's turn came before.
    const REFUSES: Duration = Duration::from_secs(4);

    /// A start of the session `s2` in the room `r1`, and what it asked its door after the recall.
    struct Started {
        hook: Hook,
        /// It holds the key folder.
        _door: StandInDoor,
        /// Each request: its verbs, and how long the start would have waited for its answer.
        asked: Vec<(String, Option<Duration>)>,
    }

    impl Started {
        /// Runs it, once `before` has set it up, at a door that lets `recall` pass while it answers the recall: on the
        /// one clock that both go by, which the door alone moves. By the time of the post the room's head is `head`. All
        /// that a start may ask for after its recall is due: it has words to look up, Code Mode is in force, and its
        /// notes make it long enough for a map.
        fn after(recall: Duration, head: Value, before: impl FnOnce(&mut Hook)) -> Started {
            let clock = ManualClock::default();
            let _entered = clock.enter();
            let (heard, asked) = std::sync::mpsc::channel();
            let door = StandInDoor::new(move |method, params| {
                let calls: &[Value] = match method {
                    "call" => std::slice::from_ref(params),
                    "calls" => params["calls"].as_array().unwrap(),
                    _ => return json!({"result": {}}),
                };
                let verbs: Vec<String> = calls.iter().map(|call| text_of(&call["verb"])).collect();
                heard.send((verbs.join(" "), clock.awaited())).unwrap();
                let mut answers = calls.iter().map(|call| {
                    let args = &call["args"];
                    let kind = args["kind"].as_str().unwrap_or_default();
                    let output = match call["verb"].as_str().unwrap() {
                        // The recall alone asks for it.
                        "pack.list_catalogue" => {
                            clock.advance(recall);
                            json!({"packs": [{"name": "codemode", "state": "Active"}]})
                        }
                        "pack.list_verbs" => json!([{"name": "codemode.execute", "granted": true}]),
                        "notes.list" if kind == PLAN_KIND || NEWEST_KINDS.contains(&kind) => {
                            let note = |n: usize| {
                                json!({
                                    "note": format!("{kind}{n}"), "kind": kind, "writer": "me",
                                    "title": "walnuts ".repeat(25),
                                    "tags": [PROJECT_TAG, n.to_string()]
                                })
                            };
                            (0..48).map(note).collect()
                        }
                        "talk.read.room" if args["rows"] == 1 => json!({"turns": [], "head": head}),
                        "talk.read.room" => json!({"turns": [], "head": null}),
                        POST if args["placing"]["head"] != head => {
                            clock.advance(REFUSES);
                            let refusal = json!({
                                "message": "another came before", "data": {"word": "gate.stale"}
                            });
                            return json!({"error": refusal});
                        }
                        POST => json!({"turn": "ab12"}),
                        NOTE_WRITE => json!({"note": "a1"}),
                        _ => json!([]),
                    };
                    let receipt = json!({"actor": {"id": "me"}});
                    json!({"result": {"answer": "done", "output": output, "receipt": receipt}})
                });
                match method {
                    "call" => answers.next().unwrap(),
                    _ => json!({"result": {"answers": answers.collect::<Vec<_>>()}}),
                }
            });
            let mut hook = Hook {
                started: Deadline::now(),
                count_set: false,
                initial_limit: RefCell::new(None),
                known_deadline: std::cell::Cell::new(None),
                notice: RefCell::new(None),
                silent: Default::default(),
                door: door.door.clone(),
                key: None,
                folder: Some(door.key_folder()),
                place: Some("{}".to_string()),
                room: Some("r1".to_string()),
                placing: HookPlacing::default(),
                table: None,
                handoff: Handoff::default(),
                cwd: None,
                attachments: RefCell::default(),
            };
            before(&mut hook);
            let session = Some("s2");
            let ended = hook.start("how do walnuts keep?", 3, session, session, None, &[]);
            assert_eq!(ended, ExitCode::SUCCESS);
            Started {
                hook,
                _door: door,
                asked: asked.try_iter().skip(1).collect(),
            }
        }

        /// The turn that both marks of the key folder give the session: the room it opened one in, and that turn.
        fn opened(&self) -> Option<String> {
            self.hook.opened_turn(Some("s2"), Some("s2"), Some("r1"))
        }
    }

    /// Runs `body` as the test `name` of this module in a process of its own: what a start prints goes past the lines a
    /// test's runner keeps to itself.
    fn apart(name: &str, body: impl FnOnce()) {
        proofs_host::seats::apart(&format!("hook::tests::{name}"), body);
    }

    #[test]
    fn a_stopped_turn_never_retires_another_opening_of_the_session() {
        let name = "a_stopped_turn_never_retires_another_opening_of_the_session";
        apart(name, || {
            let start = Started::after(Duration::ZERO, Value::Null, |_| ());
            let folder = start.hook.folder.as_deref().unwrap();
            let turn = start.opened().unwrap();
            close_open_turn(folder, "s2", "r1", "earlier");
            close_open_turn(folder, "s2", "another", &turn);
            assert_eq!(start.opened(), Some(turn));
        });
    }

    /// A recall that used up its time takes none from the opening, which is all that a start then asks for: the post has
    /// the whole of its own, and the marks that a native opening looks for are bound.
    #[test]
    fn hook_opening_post_after_recall_deadline_posts_opening_and_binds_mark() {
        let name = "hook_opening_post_after_recall_deadline_posts_opening_and_binds_mark";
        apart(name, || {
            let in_time = Started::after(Duration::ZERO, Value::Null, |_| ());
            for optional in ["notes.find", "pack.list_verbs", NOTE_WRITE] {
                let mut asked = in_time.asked.iter();
                assert!(asked.any(|(verbs, _)| verbs == optional), "{optional}");
            }

            let late = Started::after(LATE, Value::Null, |_| ());
            let own = Some(late.hook.start_budget());
            assert_eq!(late.asked, [(POST.to_owned(), own)]);
            assert_eq!(late.opened().as_deref(), Some("ab12"));
        });
    }

    /// A turn told where it goes is opened before the start's map is kept. The opening's own time is not the map's: that
    /// one stays in the key folder alone when the recall used up its time.
    #[test]
    fn hook_opening_post_after_recall_deadline_settled_early_still_bounds_keep_map() {
        let name = "hook_opening_post_after_recall_deadline_settled_early_still_bounds_keep_map";
        apart(name, || {
            let late = Started::after(LATE, Value::Null, |hook| {
                hook.placing.addressed = vec![AddressedRef::Handle("ann".to_string())];
            });
            let own = Some(late.hook.start_budget());
            assert_eq!(late.asked, [(POST.to_owned(), own)]);
            assert_eq!(late.opened().as_deref(), Some("ab12"));
            let folder = late.hook.folder.as_deref().unwrap();
            assert!(folder.join(START_MAP).exists(), "it had a map to keep");
        });
    }

    /// A later start of a session tells its post beside the read of the plan, in the last request of its recall. With no
    /// time left for that request it tells the post after it, alone. Either way it is told once.
    #[test]
    fn hook_opening_post_after_recall_deadline_non_first_defers_post_without_duplicate() {
        let name =
            "hook_opening_post_after_recall_deadline_non_first_defers_post_without_duplicate";
        apart(name, || {
            let opened_before =
                |hook: &mut Hook| mark_opened(hook.folder.as_deref().unwrap(), "s2", "r1");
            let beside_the_plan = format!("memory.read_document_at {POST}");
            for (recall, request) in [(Duration::ZERO, &*beside_the_plan), (LATE, POST)] {
                let later = Started::after(recall, Value::Null, opened_before);
                let posts = later.asked.iter().filter(|(verbs, _)| verbs.contains(POST));
                let whole = Some(later.hook.start_budget());
                assert_eq!(posts.collect::<Vec<_>>(), [&(request.to_owned(), whole)]);
                assert_eq!(later.opened().as_deref(), Some("ab12"));
            }
        });
    }

    /// A post that another's turn came before is told again after the new head, in what is left of the opening's time.
    #[test]
    fn hook_opening_post_after_recall_deadline_retries_a_stale_head_in_the_same_time() {
        let name = "hook_opening_post_after_recall_deadline_retries_a_stale_head_in_the_same_time";
        apart(name, || {
            let raced = Started::after(LATE, json!("0d"), |_| ());
            let own = raced.hook.start_budget();
            let left = own - REFUSES;
            let told = [(POST, own), ("talk.read.room", left), (POST, left)];
            let told = told.map(|(verb, waits)| (verb.to_owned(), Some(waits)));
            assert_eq!(raced.asked, told);
            assert_eq!(raced.opened().as_deref(), Some("ab12"));
        });
    }

    const B8_HOOK_CHILD: &str = "ONEIRON_TEST_B8_HOOK_CHILD";

    #[test]
    fn b8_hook_start_skips_rpcs_without_observers_and_fires_before_and_after_when_installed() {
        use core_base::register::Name;
        use core_gate::commit::every_receipt;
        use core_gate::host_moment_verb;
        use core_pack_api::decls::grant::powers;
        use core_pack_api::{HookAt, HookDecl, HostMoment, OutcomeKind, Phase};
        use proofs_host::between::Between;
        use proofs_host::calling_pack::calling_any;
        use proofs_host::seats::Served;
        use proofs_host::{Steered, output_of};
        use std::sync::Arc;

        let (mut decl, body) = calling_any([powers::READ]);
        let observe = |name, moment, phase| HookDecl {
            name: Name::new(name),
            at: HookAt::Host { moment, phase },
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![OutcomeKind::Continue],
        };
        decl.hooks = vec![
            observe("caller.open", HostMoment::SessionOpen, Phase::Before),
            observe("caller.opened", HostMoment::SessionOpen, Phase::After),
            observe("caller.turn", HostMoment::TurnGenerate, Phase::Before),
            observe("caller.generated", HostMoment::TurnGenerate, Phase::After),
        ];
        let encoded = core_base::hex::encode(&decl.encode());
        let body = Arc::new(Steered::pinned(decl.pin(), body, Default::default()));
        let mut home = Served::opening_bare(move |opening| {
            opening.compiled.push(decl.clone());
            opening.bodies.push(body.clone());
        });
        let seat = home.owner_key("starter");
        let start = |home: &Served| {
            let wire = Between::new(&home.seats, |_| None);
            let args = json!([
                "start",
                "--place",
                home.place.to_string(),
                "--query",
                "hello"
            ]);
            let output = output_of(
                Command::new(std::env::current_exe().unwrap())
                    .env_clear()
                    .env(door::DOOR_VAR, &wire.door)
                    .env(AS_VAR, &seat.folder)
                    .env(B8_HOOK_CHILD, args.to_string())
                    .args([
                        "--exact",
                        "hook::tests::b8_door_host_moment_rpc_and_hook_cli_fire_session_open_close_and_wake",
                        "--nocapture",
                    ]),
            );
            assert!(output.status.success(), "{output:?}");
            let requests = wire.asked();
            assert_eq!(requests[0]["method"], "challenge");
            assert!(!requests.iter().any(|r| r["method"] == "status"));
            let recall = requests
                .iter()
                .position(|r| r["method"] == "calls")
                .unwrap();
            requests
                .iter()
                .enumerate()
                .filter(|(_, r)| r["method"] == "host_moment")
                .map(|(i, r)| {
                    let p = &r["params"];
                    (i < recall, p["moment"].clone(), p["phase"].clone())
                })
                .collect::<Vec<_>>()
        };

        // Linked, not yet installed: neither the wire nor the start sees observers.
        let probes = [
            ("status", json!({})),
            ("challenge", json!({"call": "single"})),
            ("challenge", json!({"calls": ["batch"]})),
            ("calls", json!({"calls": []})),
            ("calls", json!({"calls": [], "arrived": {}})),
        ];
        for (method, params) in &probes {
            let reply = home.ask(method, params.clone());
            assert!(reply["result"].is_object(), "{reply}");
            assert!(reply["result"].get("host_moments").is_none(), "{reply}");
        }
        assert!(start(&home).is_empty());

        let install = home.ask("call", json!({"verb": "pack.install", "args_raw": encoded}));
        assert_eq!(install["result"]["answer"], "done", "{install}");
        home.machine.later(100);
        home.stop().tick(Default::default());
        home.serve();
        for (method, params) in probes {
            let reply = home.ask(method, params);
            let mut advertised = host_door_client::answers::host_moments(&reply);
            advertised.sort();
            assert_eq!(
                advertised,
                [
                    "session_open:after",
                    "session_open:before",
                    "turn_generate:after",
                    "turn_generate:before",
                ],
                "{method}: {reply}"
            );
        }
        assert_eq!(
            start(&home),
            [
                (true, json!("session_open"), json!("before")),
                (true, json!("turn_generate"), json!("before")),
                (false, json!("session_open"), json!("after")),
                (false, json!("turn_generate"), json!("after")),
            ]
        );
        home.reopen();
        let receipts = every_receipt(&home.stop().gate().store_snapshot());
        for moment in [HostMoment::SessionOpen, HostMoment::TurnGenerate] {
            let verb = host_moment_verb(moment);
            assert_eq!(
                receipts.iter().filter(|r| r.verb == verb).count(),
                2,
                "{verb}"
            );
        }
    }

    #[test]
    fn b8_door_host_moment_rpc_and_hook_cli_fire_session_open_close_and_wake() {
        use core_base::register::{Name, Refusal};
        use core_gate::commit::every_receipt;
        use core_gate::host_moment_verb;
        use core_pack_api::decls::grant::{Holder, powers};
        use core_pack_api::rows::store::View;
        use core_pack_api::{
            ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookDecl,
            HookOutcome, HookPoint, HostMoment, OutcomeKind, Phase, Pin, Version,
        };
        use proofs_host::{Build, Vault};
        use std::io::Write as _;
        use std::process::Stdio;

        if let Ok(raw) = std::env::var(B8_HOOK_CHILD) {
            let _deadline = Deadline::enter(Instant::now() + Duration::from_secs(30));
            let args: Vec<String> = serde_json::from_str(&raw).expect("child args JSON");
            let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
            let code = main(None, &args[0], &rest);
            let _ = std::io::stdout().flush();
            let _ = std::io::stderr().flush();
            if code == ExitCode::SUCCESS {
                std::process::exit(0);
            }
            std::process::exit(2);
        }

        let pack_name = Name::new("b8door");
        let mut decl = Declaration::new(pack_name, Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.grant_asked.powers.insert(powers::READ);
        decl.hooks = vec![
            HookDecl {
                name: Name::new("b8door.session_open"),
                at: HookAt::Host {
                    moment: HostMoment::SessionOpen,
                    phase: Phase::After,
                },
                actors: Vec::new(),
                priority: 0,
                outcomes: vec![OutcomeKind::Continue, OutcomeKind::AddNote],
            },
            HookDecl {
                name: Name::new("b8door.session_close"),
                at: HookAt::Host {
                    moment: HostMoment::SessionClose,
                    phase: Phase::After,
                },
                actors: Vec::new(),
                priority: 0,
                outcomes: vec![OutcomeKind::Continue, OutcomeKind::Annotate],
            },
            HookDecl {
                name: Name::new("b8door.compact"),
                at: HookAt::Host {
                    moment: HostMoment::Compact,
                    phase: Phase::After,
                },
                actors: Vec::new(),
                priority: 0,
                outcomes: vec![OutcomeKind::Continue, OutcomeKind::AddNote],
            },
            HookDecl {
                name: Name::new("b8door.wake_before"),
                at: HookAt::Host {
                    moment: HostMoment::Wake,
                    phase: Phase::Before,
                },
                actors: Vec::new(),
                priority: 0,
                outcomes: vec![
                    OutcomeKind::Continue,
                    OutcomeKind::Skip,
                    OutcomeKind::AddNote,
                ],
            },
            HookDecl {
                name: Name::new("b8door.wake_after"),
                at: HookAt::Host {
                    moment: HostMoment::Wake,
                    phase: Phase::After,
                },
                actors: Vec::new(),
                priority: 0,
                outcomes: vec![OutcomeKind::Continue, OutcomeKind::AddNote],
            },
        ];

        struct B8DoorBody(Pin);
        impl CompiledBody for B8DoorBody {
            fn pin(&self) -> Pin {
                self.0.clone()
            }
            fn call(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &[u8],
                _: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                Ok(Answer::default())
            }
            fn hook(
                &self,
                hook: &Name,
                _: &ActContext,
                _: &dyn View,
                point: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                let parsed: Value = serde_json::from_slice(&point.args).unwrap_or(Value::Null);
                if hook.as_str() == "b8door.wake_before"
                    && parsed.get("reason").and_then(Value::as_str) == Some("block-me")
                {
                    return Ok(vec![HookOutcome::Skip {
                        reason: "blocked-by-hook".into(),
                    }]);
                }
                if hook.as_str() == "b8door.session_close" {
                    return Ok(vec![HookOutcome::Annotate("door-session-closed".into())]);
                }
                Ok(vec![HookOutcome::AddNote(format!(
                    "fired:{}",
                    hook.as_str()
                ))])
            }
        }

        let body = B8DoorBody(decl.pin());
        let mut vault = Vault::open(Build::default().with_pack(decl.clone(), body));
        vault.install(&decl);
        let owner_id = vault.owner_person();
        let bob = vault.let_in("Bob", None);
        let bob_signer = vault.signer(bob.key);

        use std::os::unix::fs::PermissionsExt as _;
        use std::path::Path;
        use std::sync::atomic::{AtomicBool, Ordering};

        const RPC_WAIT: Duration = Duration::from_secs(10);
        const READY_WAIT: Duration = Duration::from_secs(30);
        const CHILD_WAIT: Duration = Duration::from_secs(30);
        const STOP_WAIT: Duration = Duration::from_secs(15);

        let dir = tempfile::tempdir().unwrap();
        let owner_door = dir.path().join("owner.door");
        let seats_door = dir.path().join("seats.door");
        let owner_listener =
            std::os::unix::net::UnixListener::bind(&owner_door).expect("bind owner door");
        std::fs::set_permissions(&owner_door, std::fs::Permissions::from_mode(0o600))
            .expect("chmod owner door 0600");
        let seats_listener =
            std::os::unix::net::UnixListener::bind(&seats_door).expect("bind seats door");
        std::fs::set_permissions(&seats_door, std::fs::Permissions::from_mode(0o600))
            .expect("chmod seats door 0600");

        let server_exited = AtomicBool::new(false);
        let test_name =
            "hook::tests::b8_door_host_moment_rpc_and_hook_cli_fire_session_open_close_and_wake";
        let run_cli = |args: &[&str], stdin_bytes: Option<&[u8]>| -> std::process::Output {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            for (k, _) in std::env::vars_os() {
                if k.to_string_lossy().starts_with("ONEIRON_") {
                    cmd.env_remove(k);
                }
            }
            cmd.env(door::DOOR_VAR, &owner_door)
                .env(B8_HOOK_CHILD, json!(args).to_string())
                .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            if stdin_bytes.is_some() {
                cmd.stdin(Stdio::piped());
            } else {
                cmd.stdin(Stdio::null());
            }
            let mut child = cmd.spawn().expect("spawn hook child");
            let mut stdout_pipe = child.stdout.take().expect("child stdout");
            let mut stderr_pipe = child.stderr.take().expect("child stderr");
            let stdout_reader = std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = Read::read_to_end(&mut stdout_pipe, &mut buf);
                buf
            });
            let stderr_reader = std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = Read::read_to_end(&mut stderr_pipe, &mut buf);
                buf
            });
            if let Some(bytes) = stdin_bytes
                && let Some(mut stdin) = child.stdin.take()
                && let Err(err) = stdin.write_all(bytes)
            {
                assert_eq!(
                    err.kind(),
                    std::io::ErrorKind::BrokenPipe,
                    "write stdin to hook child {args:?}: {err}"
                );
            }
            let deadline = Instant::now() + CHILD_WAIT;
            let status = loop {
                if let Some(status) = child.try_wait().expect("try_wait hook child") {
                    break status;
                }
                if server_exited.load(Ordering::Acquire) {
                    let _ = child.kill();
                    let _ = child.wait();
                    let stdout = stdout_reader.join().unwrap_or_default();
                    let stderr = stderr_reader.join().unwrap_or_default();
                    panic!(
                        "door server exited while hook child {args:?} was running; stdout={} stderr={}",
                        String::from_utf8_lossy(&stdout),
                        String::from_utf8_lossy(&stderr),
                    );
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let stdout = stdout_reader.join().unwrap_or_default();
                    let stderr = stderr_reader.join().unwrap_or_default();
                    panic!(
                        "hook child {args:?} timed out after {CHILD_WAIT:?}; stdout={} stderr={}",
                        String::from_utf8_lossy(&stdout),
                        String::from_utf8_lossy(&stderr),
                    );
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let stdout = stdout_reader.join().unwrap_or_default();
            let stderr = stderr_reader.join().unwrap_or_default();
            std::process::Output {
                status,
                stdout,
                stderr,
            }
        };

        struct ExitFlag<'a>(&'a AtomicBool);
        impl Drop for ExitFlag<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }

        // Declared after `server` inside `std::thread::scope` so it ALWAYS drops (and sends
        // `stop`) before `std::thread::scope` joins `server`, even on assertion/RPC panic.
        struct DoorStopGuard<'a> {
            owner_door: &'a Path,
            server_exited: &'a AtomicBool,
            disarmed: bool,
        }
        impl Drop for DoorStopGuard<'_> {
            fn drop(&mut self) {
                if self.disarmed || self.server_exited.load(Ordering::Acquire) {
                    return;
                }
                let deadline = Instant::now() + STOP_WAIT;
                while !self.server_exited.load(Ordering::Acquire) && Instant::now() < deadline {
                    if door::ask_waiting(
                        self.owner_door,
                        "stop",
                        &json!({}),
                        Duration::from_secs(2),
                    )
                    .is_ok()
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }

        std::thread::scope(|scope| {
            let host = vault.host();
            let owner_door_srv = owner_door.as_path();
            let seats_door_srv = seats_door.as_path();
            let server_exited_srv = &server_exited;
            let server = std::thread::Builder::new()
                .name("b8-door-server".into())
                .spawn_scoped(scope, move || {
                    let _exit = ExitFlag(server_exited_srv);
                    host.serve_listeners(
                        owner_door_srv,
                        Some(seats_door_srv),
                        vec![owner_listener, seats_listener],
                    )
                    .expect("serve door");
                })
                .expect("spawn door server");
            let mut stop_guard = DoorStopGuard {
                owner_door: &owner_door,
                server_exited: &server_exited,
                disarmed: false,
            };

            // Both listeners are already bound and non-blocking; wait until the loop answers
            // status on both sides (aborting immediately if the server exits early).
            let ready_by = Instant::now() + READY_WAIT;
            let mut ready = false;
            while Instant::now() < ready_by {
                assert!(
                    !server_exited.load(Ordering::Acquire),
                    "door server exited before answering status"
                );
                let seats_ok =
                    door::ask_waiting(&seats_door, "status", &json!({}), Duration::from_secs(2))
                        .is_ok();
                let owner_ok = seats_ok
                    && door::ask_waiting(&owner_door, "status", &json!({}), Duration::from_secs(2))
                        .is_ok();
                if owner_ok {
                    ready = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(
                ready,
                "door server did not become ready within {READY_WAIT:?}"
            );

            // 1. Seats side without caller proof is refused.
            let unauth = door::ask_waiting(
                &seats_door,
                "host_moment",
                &json!({"moment": "wake", "phase": "after"}),
                RPC_WAIT,
            )
            .expect("seats unauth rpc");
            assert_eq!(
                unauth["error"]["data"]["word"],
                door::NOT_THE_OWNERS_SIDE,
                "unauthenticated seats host_moment must refuse: {unauth}"
            );

            // 2. Seats side with valid Bob signature attempting to spoof Owner actor is refused.
            let ch_spoof = door::ask_waiting(
                &seats_door,
                "challenge",
                &json!({"call": "spoof-wake"}),
                RPC_WAIT,
            )
            .expect("spoof challenge");
            let challenge_spoof: core_people::Challenge =
                serde_json::from_value(ch_spoof["result"]["challenge"].clone()).unwrap();
            let core_people::Presented::Key { key, signature } = bob_signer(&challenge_spoof)
            else {
                panic!("expected key proof");
            };
            let spoofed = door::ask_waiting(
                &seats_door,
                "host_moment",
                &json!({
                    "moment": "wake",
                    "phase": "after",
                    "call": "spoof-wake",
                    "as": {"key": key, "signature": signature},
                    "actor": owner_id.0.to_hex(),
                }),
                RPC_WAIT,
            )
            .expect("spoof rpc");
            assert!(
                spoofed.get("error").is_some(),
                "spoofed actor on host_moment must refuse: {spoofed}"
            );

            // 3. Seats side with valid Bob signature (no spoofing) succeeds as Bob.
            let ch_bob = door::ask_waiting(
                &seats_door,
                "challenge",
                &json!({"call": "bob-wake"}),
                RPC_WAIT,
            )
            .expect("bob challenge");
            let challenge_bob: core_people::Challenge =
                serde_json::from_value(ch_bob["result"]["challenge"].clone()).unwrap();
            let core_people::Presented::Key { key, signature } = bob_signer(&challenge_bob) else {
                panic!("expected key proof");
            };
            let bob_ok = door::ask_waiting(
                &seats_door,
                "host_moment",
                &json!({
                    "moment": "wake",
                    "phase": "after",
                    "call": "bob-wake",
                    "as": {"key": key, "signature": signature},
                    "args": {"reason": "bob-seat-wake"},
                }),
                RPC_WAIT,
            )
            .expect("bob rpc");
            assert!(
                bob_ok["result"]["receipt"].is_string(),
                "authenticated seat host_moment must commit receipt: {bob_ok}"
            );

            // 4. Real hook CLI: start, compact, end, wake (allowed + skipped).
            let out_start = run_cli(&["start", "--query", "hello", "--session", "s-b8"], None);
            assert!(
                out_start.status.success(),
                "hook start failed: {}",
                String::from_utf8_lossy(&out_start.stderr)
            );
            let out_compact = run_cli(&["compact", "--session", "s-b8"], None);
            assert!(
                out_compact.status.success(),
                "hook compact failed: {}",
                String::from_utf8_lossy(&out_compact.stderr)
            );
            let _out_end = run_cli(
                &["end", "--session", "s-b8"],
                Some(b"asked: hi\ndone and said: ok\n"),
            );
            let out_wake_ok = run_cli(&["wake", "--session", "s-b8", "--reason", "check-in"], None);
            assert!(
                out_wake_ok.status.success(),
                "hook wake failed: {}",
                String::from_utf8_lossy(&out_wake_ok.stderr)
            );
            let out_wake_skip =
                run_cli(&["wake", "--session", "s-b8", "--reason", "block-me"], None);
            assert!(
                !out_wake_skip.status.success(),
                "skipped wake must exit non-zero"
            );
            let skip_stdout = String::from_utf8_lossy(&out_wake_skip.stdout);
            assert!(
                skip_stdout.contains("blocked-by-hook"),
                "skipped wake must print skip reason: {skip_stdout}"
            );

            let stopped =
                door::ask_waiting(&owner_door, "stop", &json!({}), RPC_WAIT).expect("stop door");
            stop_guard.disarmed = true;
            assert!(stopped.get("error").is_none(), "{stopped}");
            server.join().expect("door server exited cleanly");
        });

        let snap = vault.host().gate().store_snapshot();
        let receipts = every_receipt(&snap);
        for moment in [
            HostMoment::SessionOpen,
            HostMoment::SessionClose,
            HostMoment::Compact,
            HostMoment::Wake,
        ] {
            let expected = host_moment_verb(moment);
            assert!(
                receipts.iter().any(|r| r.verb == expected),
                "expected durable receipt for {expected}"
            );
        }
        assert!(
            receipts
                .iter()
                .any(|r| r.verb == host_moment_verb(HostMoment::Wake)
                    && r.actor == Holder::person(bob.person)),
            "expected durable host.wake receipt attributed to Bob's proved Holder"
        );
    }

    #[test]
    fn b8_host_moment_fails_open_on_dead_door_and_respects_silent_flag() {
        let dir = tempfile::tempdir().unwrap();
        let dead_door = dir.path().join("missing.door");
        let err = send_host_moment(&dead_door, None, None, "compact", "before", json!({}))
            .expect_err("unreachable door surfaces transport error so compact skips repeat probe");
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);

        let hook = Hook {
            started: Instant::now(),
            count_set: false,
            initial_limit: RefCell::new(None),
            known_deadline: std::cell::Cell::new(None),
            notice: RefCell::new(None),
            silent: std::cell::Cell::new(false),
            door: dead_door,
            key: None,
            folder: None,
            place: None,
            room: None,
            placing: HookPlacing::default(),
            table: None,
            handoff: Handoff::default(),
            cwd: None,
            attachments: RefCell::default(),
        };
        assert_eq!(hook.fire_host_moment("wake", "before", json!({})), None);
        hook.silent.set(true);
        assert_eq!(hook.fire_host_moment("wake", "after", json!({})), None);
    }
}
