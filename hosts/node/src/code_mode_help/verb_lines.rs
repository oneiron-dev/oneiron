//! The words `help` shows beside a name: what a branch of verbs holds, and what a verb does. Neither a pack's declaration
//! nor the Gate's listing says it. A name the table does not hold, as of a pack that came later, is told by its own
//! words, so no verb is shown without any. The verbs that only the core calls are left out: no seat is granted one.
//!
//! No line names another verb: `help` shows it to a seat that may not hold that one.

use std::borrow::Cow;

/// A branch, what it holds, and its verbs: the rest of each name, and what the verb does.
type Branch = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// What the verbs of `branch` are for. Where the table does not say it, `leaves` do: the rest of their names.
pub(super) fn of_branch<'a>(
    branch: &str,
    leaves: impl Iterator<Item = &'a str>,
) -> Cow<'static, str> {
    match BRANCHES.iter().find(|(name, ..)| *name == branch) {
        Some((_, says, _)) => (*says).into(),
        None => leaves.collect::<Vec<_>>().join(", ").into(),
    }
}

/// What the verb `name` does.
pub(super) fn of_verb(name: &str) -> Cow<'static, str> {
    let (branch, leaf) = name.split_once('.').unwrap_or((name, name));
    let verbs = BRANCHES.iter().filter(|(name, ..)| *name == branch);
    let mut verbs = verbs.flat_map(|(_, _, verbs)| *verbs);
    if let Some((_, says)) = verbs.find(|(name, _)| *name == leaf) {
        return (*says).into();
    }
    let mut words = leaf.replace(['.', '_', '-'], " ");
    if let Some(first) = words.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    format!("{words} ({branch})").into()
}

pub(super) const BRANCHES: &[Branch] = &[
    (
        "agentdef",
        "Agent definitions and versions",
        &[
            ("admit", "Admit a resident agent made from a saved version"),
            ("bind", "Bind a live resident agent to a saved version"),
            (
                "fork",
                "Copy a version of an agent definition under a new name",
            ),
            ("get", "Read one agent definition at a version"),
            ("list", "List agent definitions, by words if given"),
            ("made_from", "List the agents made from a definition"),
            (
                "resolve",
                "Read what a run was started with: instructions, models, connectors",
            ),
            ("retire", "Retire an agent definition"),
            (
                "save",
                "Save an agent definition, new or as its next version",
            ),
            (
                "seat_of",
                "Read which definition, version and seat an agent runs from",
            ),
            (
                "set_off",
                "Stop new agents from being made from a definition",
            ),
            ("set_on", "Let agents be made from a definition again"),
        ],
    ),
    (
        "app",
        "Rows and streams of small apps",
        &[
            ("intent.undo", "Undo one earlier write of an app"),
            (
                "row.batch",
                "Put and delete several rows of an app in one commit",
            ),
            ("row.delete", "Delete one row of an app's collection"),
            ("row.get", "Read one row of an app's collection"),
            ("row.put", "Write one row of an app's collection"),
            ("row.query", "Query the rows of an app's collection"),
            ("schema.get", "Read the collections an app declares"),
            ("schema.put", "Declare the collections of an app"),
            ("stream.push", "Push items onto a stream of an app"),
            (
                "stream.read",
                "Read the items of an app's stream after a point",
            ),
        ],
    ),
    (
        "artifacts",
        "Files, versions, comments, shares",
        &[
            ("admits", "Check whether a pointer's tier lets you through"),
            (
                "broadcast",
                "Send a passing signal on an artifact's channel",
            ),
            (
                "comment",
                "Comment on a part of a file, or answer in a thread",
            ),
            ("comment.remove", "Take a comment out of its thread"),
            ("comment.restore", "Put a removed comment back"),
            ("copy", "Copy one version of a file to a new file here"),
            ("data.get", "Read one data slot of an artifact"),
            ("data.list", "List the data slots of an artifact"),
            ("data.set", "Set one data slot of an artifact"),
            ("export", "Make a file of one version and keep it"),
            ("list", "List the files you may see"),
            ("page.read", "Read the page of a file, or of a share of it"),
            ("presence", "Read the signals sent on an artifact's channel"),
            ("publish", "Publish a version of a file under a pointer"),
            ("read", "Read a stretch of a file's bytes, at any version"),
            ("repoint", "Move a published pointer to another version"),
            (
                "review.batch.deliver",
                "Deliver a settled batch of review picks",
            ),
            ("review.batch.settle", "Settle review picks as one batch"),
            ("review.pick", "Record your decision on one review thread"),
            (
                "review.view",
                "Read the review of an artifact: picks, batches, defaults",
            ),
            ("revise", "Keep a new revision of a page, by its blocks"),
            (
                "revision",
                "Read one revision of a page with its blocks and hashes",
            ),
            ("serve", "Read what a published pointer shows now"),
            ("share", "Share a file with a scope"),
            ("thread.assign", "Record the task made for a comment thread"),
            (
                "thread.brief",
                "Read the briefing of a comment thread's task",
            ),
            ("thread.carry", "Carry a comment thread to another version"),
            ("thread.reopen", "Reopen a resolved comment thread"),
            ("thread.resolve", "Resolve a comment thread"),
            (
                "threads",
                "List a file's comment threads with their comments",
            ),
            ("tree.read", "Read one file of a pinned tree by its path"),
            (
                "units",
                "List the parts of a version, each with its locator",
            ),
            ("unpublish", "Take a published pointer away"),
            ("upload", "Upload a file, new or as the next version of one"),
            ("version.archive", "Archive one version of a file"),
            (
                "version.restore",
                "Bring an archived version of a file back",
            ),
            ("versions", "List the versions of a file"),
        ],
    ),
    (
        "asr",
        "Your own speech model",
        &[
            (
                "adapter.back",
                "Go back to the speech adapter that was in force before",
            ),
            ("adapter.promote", "Put a better speech adapter in force"),
            (
                "adapters.list",
                "List your speech adapters with their numbers",
            ),
            (
                "clip.correct",
                "Correct the text of one of your speech clips",
            ),
            ("clip.drop", "Drop one of your speech clips"),
            ("clip.keep", "Keep a clip of your own speech"),
            ("clips.list", "List your speech clips with their texts"),
            (
                "label.owed",
                "Regular job: write the texts of clips that have none",
            ),
            ("run.read", "Read one tuning run of your speech adapter"),
            (
                "run.settle",
                "Regular job: finish the tuning runs whose orders ended",
            ),
            ("tune", "Ask for one tuning run of your speech adapter now"),
            (
                "tune.due",
                "Regular job: start the tuning runs that are due",
            ),
            (
                "vocabulary.read",
                "Read the words your speech model listens for",
            ),
        ],
    ),
    (
        "board",
        "The board a run starts from",
        &[
            ("expand", "Read one line of a kept board in full"),
            ("frame.build", "Build the board of a step and keep it"),
            ("frame.drop", "Drop one kept board"),
            (
                "frame.fold",
                "Fold the kept boards of turns that were folded",
            ),
            (
                "frame.peek",
                "Build the board as it would stand now and keep nothing",
            ),
            ("frame.read", "Read a kept board again"),
            (
                "layout.set",
                "Change your board's layout from the next turn on",
            ),
            ("pin.drop", "Take a row off your board"),
            ("pin.put", "Hold a row you may read on your board"),
            ("room_pin.drop", "Take a shared pin out of a room"),
            ("room_pin.put", "Pin a row for everyone in a room"),
            ("room_pin.read", "List the shared pins of a room"),
            ("room_pin_policy.read", "Read who may pin in a room"),
            ("room_pin_policy.set", "Set who may pin in a room"),
        ],
    ),
    (
        "budget",
        "Provider spending limits",
        &[
            (
                "limits.change",
                "Sign one change of your provider spending limits",
            ),
            (
                "limits.read",
                "Read the provider spending limits and their history",
            ),
        ],
    ),
    (
        "checkin",
        "Asks, approvals, held acts",
        &[
            ("answer", "Answer an ask that waits for you"),
            (
                "decide",
                "Ask this host's decision model a question: yes, no or unsure",
            ),
            (
                "erase_entries",
                "List what was erased from the vault, by whom and when",
            ),
            ("give_more_time", "Give an ask more time before it lapses"),
            ("handover", "Ask an Owner to add a key for you"),
            ("let_go", "Let an ask lapse once its time has passed"),
            ("object", "Object to an act in the time it leaves for that"),
            ("open_asks", "List the asks that wait for you"),
            (
                "open_sudo",
                "Open your sudo mode with a fresh login or a key",
            ),
            ("own_ask_state", "Read how one ask of yours stands"),
            (
                "own_held_acts",
                "List your held acts that still wait for a yes",
            ),
            ("request_opening", "Ask for a power you do not hold"),
            (
                "settled_ask",
                "Read how an ask was settled, by whom and when",
            ),
            ("withdraw", "Withdraw an ask"),
            ("write_mode_row", "Set or clear a check-in mode of yours"),
        ],
    ),
    (
        "codemode",
        "Programs, runs and output",
        &[
            (
                "calls.read",
                "Read the calls a run made and how each was answered",
            ),
            ("cancel", "Cancel a run that has not ended"),
            ("execute", "Run a program in JavaScript or TypeScript"),
            ("result.read", "Read a stretch of a finished run's output"),
            ("resume", "Run a stopped run again from its journal"),
            ("status", "Read where a run is"),
            ("view", "Read the source of a saved program"),
        ],
    ),
    (
        "consolidate",
        "Claims settled and weakened",
        &[
            ("archive", "Archive your own generated claim"),
            ("cohorts", "Group the claims about a subject by likeness"),
            ("conflict.page", "List the open conflicts between claims"),
            ("conflict.settle", "Settle one conflict between claims"),
            ("demote", "Weaken one claim by the least step that fits"),
            ("health", "Count the claims by age and by dispute"),
            ("restore", "Bring an archived claim back"),
            (
                "revert",
                "Take back one item of a round, or the whole round",
            ),
            ("settle", "Settle candidate claims into memory"),
            ("strength.page", "List how strong each claim stands"),
            (
                "upkeep",
                "Regular job: keep the strengths and mark conflicts",
            ),
        ],
    ),
    (
        "dispatch",
        "Child agents and wakes",
        &[
            ("advance", "Advance your own woken run by one try"),
            ("cursor.move", "Internal: move the cursor of a run"),
            ("exhaust", "List the streams and open wakes one try left"),
            ("inbox", "List the wakes that wait for an agent"),
            ("seat_info", "Read the seat set up for an agent"),
            ("seat_note", "Send a note to the seat of an agent's run"),
            ("spawn", "Start a child agent on a prompt"),
            ("wake", "Wake an agent with a cause"),
        ],
    ),
    (
        "documents",
        "Document edits and rewrites",
        &[
            (
                "accept",
                "Accept a fork: its text becomes the document's head",
            ),
            (
                "anchor",
                "Anchor a quoted span, or find where an anchor stands now",
            ),
            ("edit", "Edit a document: replace, insert or append text"),
            ("fork", "Fork a document to work beside its head"),
            (
                "read",
                "Read a document, one of its versions or its version tree",
            ),
            ("reject", "Reject a fork; the head stays"),
            ("reopen", "Reopen a rejected or withdrawn fork"),
            ("rewrite", "Propose a whole new text as a fork"),
            (
                "stage_bundle",
                "Stage a whole tree and settle its documents together",
            ),
            (
                "undo_accept",
                "Put the head back to where it was before an accept",
            ),
            ("withdraw", "Withdraw a fork you opened"),
            (
                "write_whole",
                "Write a document's whole text; only what differs changes",
            ),
        ],
    ),
    (
        "experiment",
        "Improvement campaigns",
        &[
            ("advance", "Move the open campaigns on by one pass"),
            ("cases.audit", "Read the near-copy audit of a set of cases"),
            ("cases.author", "Write test cases for a thing you may see"),
            ("cases.get", "Read a set of cases"),
            ("cases.retire", "Retire a set of cases"),
            (
                "cases.seal",
                "Seal a set of cases, so no candidate sees them",
            ),
            ("close", "Close a campaign"),
            ("confirm", "Judge a candidate on sealed cases"),
            (
                "expose",
                "Record that sealed cases are served to a candidate",
            ),
            ("fork", "Make a candidate from one parent"),
            ("mark_invalid", "Mark a candidate invalid, with a reason"),
            ("measure", "Run a candidate and the incumbent on open cases"),
            ("open", "Open a campaign to improve a thing"),
            (
                "output.digest",
                "Internal: read the fingerprint of a run's output",
            ),
            ("pick.record", "Record the Owner's pick in a trade-off"),
            ("prune", "Prune a candidate, with a reason"),
            ("ready", "Mark a candidate ready to be confirmed"),
            ("run.keep", "Internal: keep one run of a candidate"),
            (
                "select",
                "List a campaign's candidates, the best measured first",
            ),
            (
                "tradeoff",
                "Settle a trade-off by the goal, or ask the Owners",
            ),
            ("verdict.get", "Read the verdicts on a candidate"),
            ("verdict.void", "Void a verdict"),
            ("weave", "Make a candidate from two parents"),
        ],
    ),
    (
        "extract",
        "Claims drawn from texts",
        &[
            ("candidates", "Find candidate claims in source texts"),
            ("hint.drop", "Delete one hint of a claim"),
            ("hint.put", "Add hints to a claim"),
            ("owed.done", "Mark spans of text as read"),
            (
                "owed.page",
                "List the spans still to be read, the best first",
            ),
            ("owed.reopen", "Mark spans as unread again"),
            ("phrase.read", "Turn a time phrase into a date range"),
            ("screen", "Score how much one text is worth reading"),
        ],
    ),
    (
        "fed",
        "Pacts with other vaults",
        &[
            (
                "accept",
                "Accept a pact offer; closed for now, so it refuses",
            ),
            ("end", "End a pact; closed for now, so it refuses"),
            ("invite.make", "Make an invite link for another vault"),
            ("invite.redeem", "Redeem an invite link into a draft pact"),
            ("invite.revoke", "Revoke an invite link"),
            (
                "link.confirm",
                "Confirm that two people of two vaults are one",
            ),
            ("link.put", "Propose that two people of two vaults are one"),
            ("link.remove", "Remove a link between two people"),
            ("offer.make", "Open an offer of pact terms to another vault"),
            ("offer.withdraw", "Withdraw an offer or a draft pact"),
            (
                "read",
                "List the offers, invites, links and guests of other vaults",
            ),
        ],
    ),
    (
        "fold",
        "Long runs folded short",
        &[
            (
                "compact",
                "Ask to fold your run's old turns at the next break",
            ),
            ("describe", "Read one fold: its line, sources and handles"),
            (
                "idle.check",
                "Decide whether to fold a parked run before its cache expires",
            ),
            (
                "idle.note",
                "Note that a run is parked and when its cache expires",
            ),
            (
                "idle.rebuild",
                "Work out anew how soon parked runs come back",
            ),
            ("land", "Land the epoch a fold wrote, or try it again"),
            ("list", "List the folds of a run"),
            ("mark", "Mark a span or a kind of your run to be folded"),
            (
                "output.read",
                "Read a tool output that was folded away, by its handle",
            ),
            (
                "packet.put",
                "Keep a text for a run, with the rows it was read from",
            ),
            (
                "stub.put",
                "Fold marked outputs into a stub that keeps their handles",
            ),
            (
                "unfold",
                "Bring the original of a fold back to the end of the run",
            ),
            ("unmark", "Take a mark back before it is folded"),
            (
                "window",
                "Read which turns of a run stand and which are folded",
            ),
        ],
    ),
    (
        "gpu",
        "GPU jobs, machines, rented boxes",
        &[
            (
                "attempt.write_off",
                "Close an attempt whose end cannot be confirmed",
            ),
            (
                "box.history",
                "Read what rented machines cost, by account and box",
            ),
            (
                "box.let_go",
                "End a rented machine; what is only on it is lost",
            ),
            ("box.quote", "Ask a provider what a machine would cost"),
            (
                "box.refusal",
                "Record that a machine refused a start, to wait before the next",
            ),
            ("box.rent", "Rent a machine for an order; this spends money"),
            ("box.retire", "Ask to retire the lanes on rented machines"),
            (
                "box.retire.pass",
                "Regular job: take the retire requests one step on",
            ),
            (
                "box.retire.read",
                "List the retire requests and what stands at each machine",
            ),
            (
                "box.retire.report",
                "Say how a machine's retire step went, as that machine",
            ),
            (
                "box.retire.targeted",
                "Regular job: take one new retire request a step on",
            ),
            ("box.retire.work", "Read what this machine may retire now"),
            (
                "box.write_off",
                "Close a rented machine whose start was never confirmed",
            ),
            (
                "cache.inventory",
                "List the build caches of a machine by size and use",
            ),
            (
                "cache.maintain",
                "Regular job: reclaim cache space where it is due",
            ),
            (
                "cache.prune",
                "Plan what caches to remove, or ask that they go",
            ),
            ("cache.report", "Report the build caches a machine measured"),
            ("card.book", "Book a job of a ticket on a card of the pool"),
            ("card.claim", "Take a card of the pool for one lane alone"),
            (
                "card.due",
                "List what the machine that carries the pool must see to",
            ),
            (
                "card.start",
                "Give or refuse the last word before a booked job runs",
            ),
            (
                "card.turn",
                "Move one booking on by what its machine learned",
            ),
            ("card.withdraw", "Take a booked job back, with a reason"),
            (
                "loop.place",
                "Regular job: place the orders that wait on machines",
            ),
            (
                "loop.serve",
                "Regular job: start, follow and end this machine's orders",
            ),
            (
                "machine.admission",
                "Check whether a machine admits a job now, and what blocks it",
            ),
            (
                "machine.clear_drain",
                "Let a drained machine take orders again",
            ),
            (
                "machine.clear_incident",
                "Clear a safety incident of a machine",
            ),
            (
                "machine.drained",
                "List the safety incidents that keep machines drained",
            ),
            (
                "machine.inventory",
                "Read a machine's last reading: load and free space",
            ),
            ("machine.list", "List the machines with what each offers"),
            (
                "machine.observe",
                "Regular job: take in this machine's newest reading",
            ),
            (
                "machine.pick",
                "Find the machines that could take a workload now",
            ),
            (
                "machine.report",
                "Report a machine's load and free space, as that machine",
            ),
            (
                "machine.switch",
                "Ask a machine to pause its work or take it up again",
            ),
            (
                "machine.switch_ack",
                "Confirm a pause or a resume, as the machine asked",
            ),
            (
                "order.approved",
                "Read an order an operator approved for you, by its name",
            ),
            (
                "order.authorize",
                "Allow the job of a ticket, with its limits",
            ),
            ("order.bound", "Read the ticket behind an order you lead"),
            (
                "order.by_key",
                "Find the order that stands under your own key",
            ),
            ("order.cancel", "Cancel an order, whether it waits or runs"),
            (
                "order.for_ticket",
                "Find the order made for a ticket you lead",
            ),
            (
                "order.history",
                "List past runs, the newest first, with their notes",
            ),
            ("order.list", "List the orders with their states"),
            ("order.note", "Add a note to a run, in your own words"),
            ("order.place", "Place an order to run a pinned workload"),
            (
                "order.place_bound",
                "Place the order of an authorised ticket",
            ),
            (
                "order.place_open",
                "Place an order whose workload may use the network",
            ),
            ("order.read", "Read an order: its attempts, or why it waits"),
            (
                "order.status",
                "Read how far an order is, in one line of facts",
            ),
            (
                "order.steer",
                "Change a waiting order's priority, or withdraw it",
            ),
            (
                "order.submit",
                "Submit an order that was approved, by its name",
            ),
            ("output.read", "Read an output that a run brought home"),
            (
                "pool.ask",
                "Ask for a runtime of the pool, once or kept filled",
            ),
            (
                "pool.claim",
                "Take the gate of an account for one ask, as the carrier",
            ),
            ("pool.drop", "Take back what you asked of the pool"),
            (
                "pool.read",
                "Read the pool: accounts, cards, bookings and wants",
            ),
            (
                "pool.report",
                "Report what the pool's accounts hold, as the carrier",
            ),
            ("pool.settled", "Record what an ask of the pool was charged"),
            (
                "pool.start",
                "Give the last word before an ask leaves for an account",
            ),
            ("pool.told", "Record what an account answered to an ask"),
            ("pool.watch", "Regular job: call one round of the pool"),
            ("report.ack", "Confirm that you took a job's report in"),
            (
                "report.handover",
                "Hand a job's report over to another lead",
            ),
            (
                "report.intake",
                "Record that a job's report reached its lead",
            ),
            ("report.page", "List the job reports that wait for you"),
            (
                "result.delivery",
                "Read the report of an order you carry, to deliver it",
            ),
            (
                "result.finish",
                "Finish an order's result with its verdict and costs",
            ),
            (
                "result.observe",
                "Record how an attempt ended: outputs, times and charge",
            ),
            (
                "result.read",
                "Read the result and the report of an order you lead",
            ),
            (
                "result.reconcile",
                "Settle whether an order's report was delivered",
            ),
            (
                "storage.check",
                "Check that bytes fit on a machine; refuses if they do not",
            ),
            ("storage.fit", "Plan where bytes would go on a machine"),
            (
                "unknown_box.let_go",
                "End a machine at a provider that no order knows",
            ),
            (
                "unknown_box.list",
                "List the machines at providers that no order knows",
            ),
            (
                "workload.pin",
                "Pin a workload: what runs, what it needs, what it returns",
            ),
            ("workload.read", "Read a pinned workload"),
            (
                "workload.withdraw",
                "Withdraw a workload, so no new order names it",
            ),
        ],
    ),
    (
        "grant",
        "Who may do what",
        &[
            (
                "badges",
                "List the badges shown for a person, machine or pack",
            ),
            ("bind", "Put a person, machine or pack into a circle"),
            ("block", "Block or limit what a holder may do"),
            (
                "circle",
                "Make or change a circle: who it is for and what it asks",
            ),
            ("give", "Give someone named powers that you hold"),
            ("give_own_data", "Let someone use your own data"),
            ("give_role", "Give someone a role at a place"),
            ("give_v2", "Give powers as part of a named change"),
            (
                "hosted_guests",
                "List the guests of other vaults and their pacts",
            ),
            ("leave", "Leave a circle, keeping what you name"),
            ("make_owner", "Make someone an Owner of the vault"),
            ("make_pass", "Give a one-time pass for one effect"),
            (
                "materialize",
                "Record what a circle's membership gave someone",
            ),
            ("move", "Move a holder from one circle to another"),
            ("owners", "List the Owners of the vault"),
            (
                "pact_disconnect",
                "End a pact with another vault, and all it shares",
            ),
            ("pact_resign", "Sign new terms of a standing pact"),
            (
                "pact_scoped",
                "Read one pact: its ceiling, shares and open offers",
            ),
            (
                "preview",
                "Show what a change of circles would do; changes nothing",
            ),
            ("release", "Lift a limit, or what a circle restricts"),
            ("resume", "Resume a paused grant of an app or agent"),
            (
                "set_power",
                "Switch one power on or off for a holder or a role",
            ),
            ("show", "Show the grants you may see and how they ended"),
            ("take_back", "Take a grant back"),
            ("who_may", "Read who may do what here"),
        ],
    ),
    (
        "hubs",
        "Packages from hubs",
        &[
            (
                "discover",
                "List the packages of a hub, sifted here by your words",
            ),
            ("drop", "Drop a package that was fetched"),
            ("fetch", "Fetch a package from a hub, to be looked at"),
            ("list", "List the hubs with the packages followed at each"),
            ("origin", "Read which hub a package came from, by its hash"),
            ("put", "Add a hub"),
            (
                "ref.set",
                "Follow a package at a hub, and set how it updates",
            ),
            ("remove", "Remove a hub"),
            ("scan", "Scan a fetched package for risks"),
            ("search", "Search a hub; your words are sent to it"),
            ("signals", "Read what the scanners said of a package"),
            ("take", "Take a fetched package into use"),
            ("update", "Regular job: look for newer packages at the hubs"),
            ("update.check", "Look now for a newer package at one hub"),
            ("update.settle", "Take or refuse a proposed update"),
            ("updates", "List the updates proposed for a hub's packages"),
        ],
    ),
    (
        "import",
        "Files and sessions brought in",
        &[
            (
                "archive.check",
                "Check an uploaded archive before it is unpacked",
            ),
            (
                "batch.undo",
                "Undo one import: what it brought in goes back out",
            ),
            (
                "okf.write",
                "Write what you may see here as one knowledge bundle",
            ),
            ("plan", "Show what an import would do; writes nothing"),
            (
                "read",
                "Read the sources, batches and items of your imports",
            ),
            ("rescan", "Import again from every standing source"),
            ("run", "Import an uploaded file or a source into the vault"),
            (
                "session",
                "Import a coding agent's session as a conversation",
            ),
            ("source.attach", "Name where imports come from"),
            ("source.detach", "Detach a source; what it brought stays"),
            ("upload.discard", "Discard an uploaded file for good"),
            ("upload.put", "Upload a file to import"),
        ],
    ),
    (
        "judge",
        "Judges and their fit",
        &[
            (
                "fit.read",
                "Read how well the answers to a question fit the labels",
            ),
            (
                "fit.run",
                "Regular job: fit the questions that have enough labels",
            ),
            ("rungs", "List which judges are seated here, in order"),
        ],
    ),
    (
        "lane",
        "Research arms and reviews",
        &[
            ("arm.admit", "Admit an arm to a family by its contract"),
            (
                "arm.forecast",
                "State the chance that an arm passes its rung",
            ),
            ("arm.hold", "Hold an arm at its rung, with evidence"),
            (
                "arm.invalid",
                "Declare an arm's verdict invalid, with a reason",
            ),
            ("arm.kill", "End an arm that failed its rung, with evidence"),
            ("arm.list", "List the arms with their rungs and reviews"),
            (
                "arm.promote",
                "Propose an arm for the next rung; a review decides",
            ),
            ("family.seat", "Seat a family of arms in the lane"),
            ("family.unseat", "End a family's seat from the next period"),
            (
                "forecast.score",
                "Score how good each runner's forecasts were",
            ),
            ("get", "Read the lane: its period, seats and notices"),
            (
                "plan.propose",
                "Propose the families' ceilings for the next period",
            ),
            ("preview", "Show how the next period would be divided"),
            (
                "review.overdue",
                "Regular job: note a review that is overdue",
            ),
            (
                "review.settle",
                "Settle the review of an arm, as its independent reviewer",
            ),
        ],
    ),
    (
        "lens",
        "Views and cards of rows",
        &[
            (
                "action.resolve",
                "Turn a click on a drawn lens into the call it stands for",
            ),
            ("card.archive", "Archive a card you sent"),
            ("card.emit", "Send a card into a conversation, part by part"),
            ("card.patch", "Change a card you sent"),
            ("card.read", "Read a card as it is drawn"),
            ("card.respond", "Answer a card"),
            (
                "check",
                "Check a lens before it is proposed; writes nothing",
            ),
            ("export", "Export a lens as a file, with who proposed it"),
            ("list", "List the versions of a lens that stand at a slot"),
            (
                "propose",
                "Propose a lens: a view drawn from the vault's rows",
            ),
            (
                "ref.make",
                "Make a reference to a row or to a span of its text",
            ),
            ("ref.resolve", "Read what a reference points at"),
            ("render", "Draw a lens with what you may see"),
            ("slots", "List the slots that have a lens"),
            ("withdraw", "Withdraw a version of a lens"),
        ],
    ),
    (
        "library",
        "Model copies and jobs",
        &[
            ("copy.report", "Report a copy of a model a machine keeps"),
            (
                "copy.verify",
                "Regular job: ask a machine to read its copy again",
            ),
            ("copy.where", "Read where the copies of the models are"),
            ("job.approve", "Approve a run a lead asked for"),
            ("job.read", "Read the library's jobs, limits and counts"),
            ("job.request", "Ask an operator for a run of the library"),
            ("job.return", "Bring back the end of an approved run"),
            (
                "plan.put",
                "Set which models the library wants and its budget",
            ),
            (
                "plan.read",
                "Read which models the library wants and its budget",
            ),
        ],
    ),
    (
        "line",
        "Money held and spent",
        &[
            ("give_back", "Give back money held on a line"),
            ("move_issuer", "Move a line to another issuer"),
            ("open", "Open a line that holds and counts spending"),
            ("read", "Read a line: what is held and what is spent"),
            ("spend", "List the spending of a line over a time"),
            ("write_off", "Write off money held on a line"),
        ],
    ),
    (
        "local",
        "Models on this machine",
        &[
            (
                "status",
                "Read which local models are wanted, here or failed",
            ),
            (
                "weights.drop",
                "Delete a local model's files, or take a want back",
            ),
            (
                "weights.fetch",
                "Regular job: download the files of a wanted model",
            ),
            (
                "weights.want",
                "Ask for a model on this machine; shows its licence first",
            ),
        ],
    ),
    (
        "loop",
        "Agent runs and steps",
        &[
            (
                "moment.generate",
                "The moment a run asks its model; it does nothing yet",
            ),
            (
                "moment.reply",
                "The moment a run replies; it does nothing yet",
            ),
            ("moment.rest", "The moment a run rests; it does nothing yet"),
            ("moment.wake", "The moment a run wakes; it does nothing yet"),
            ("steps", "List the steps of an agent's run"),
            ("try", "Make one try of an agent at a turn"),
            (
                "window",
                "Read the messages a run's next model call would see",
            ),
        ],
    ),
    (
        "machine",
        "This vault's machines",
        &[
            (
                "activate_key_record",
                "Put a machine's staged key record in force",
            ),
            ("answer", "Say whose a machine is and what it is for"),
            ("name_agent", "Name a machine for an agent"),
            ("pick_home", "Pick the machine that is the vault's home"),
            ("publish_key_record", "Publish a machine's key record"),
            ("read", "List the machines of the vault and its home"),
            ("redeem", "Join a new machine with a pairing link"),
            ("remove", "Remove a machine from the vault"),
            ("retire_key_record", "Retire a machine's key record"),
            ("set_name", "Name a machine"),
            (
                "set_residence",
                "Set which level of data a machine may hold",
            ),
            ("show_link", "Show a link that pairs a new machine"),
        ],
    ),
    (
        "mcp",
        "Apps signed in over MCP",
        &[
            (
                "issuer.change",
                "Register the MCP issuer or move one of its sign-ins on",
            ),
            (
                "issuer.status",
                "Read how the MCP issuer stands, or one sign-in of it",
            ),
            (
                "oauth.approve",
                "Approve an app's request to sign in over MCP",
            ),
            (
                "oauth.consent_code",
                "Make a one-time code that lets an app sign in over MCP",
            ),
            ("oauth.deny", "Deny an app's request to sign in over MCP"),
            (
                "oauth.list",
                "List the apps that signed in over MCP and their requests",
            ),
            ("oauth.revoke", "End an app's MCP connection"),
            (
                "oauth.rotate",
                "Sign an app's MCP connection out, so it signs in again",
            ),
            (
                "oauth.update",
                "Change which projects an MCP connection sees and for how long",
            ),
        ],
    ),
    (
        "memory",
        "Records, claims, documents",
        &[
            ("archive", "Archive a row of memory; it can be restored"),
            (
                "archive_claim_checked",
                "Archive a claim you made, while nothing waits on it",
            ),
            ("delete", "Delete a row of memory"),
            ("delete_own", "Delete a row of memory that you wrote"),
            (
                "delete_picked",
                "Delete a thing and say what becomes of what is under it",
            ),
            (
                "derive_batch",
                "Settle a batch of derived claims in one commit",
            ),
            ("edit_document", "Edit a stretch of a document's text"),
            (
                "erase",
                "Erase a row of memory for good, everywhere it is kept",
            ),
            (
                "erase_picked",
                "Erase a thing and say what becomes of what is under it",
            ),
            ("open_held", "Open a row that was held back for its readers"),
            (
                "owner_access",
                "List what the Owner read of rows kept from others",
            ),
            ("put_edge", "Link two rows of memory by a relation"),
            (
                "put_entity",
                "Remember a thing by its kind, label and fields",
            ),
            ("put_record", "Remember a text with its source and time"),
            ("read_by_kind", "Read the rows of one kind"),
            ("read_by_place", "Read the rows of one table at this place"),
            (
                "read_by_time",
                "Read the rows of one table written in a time window",
            ),
            ("read_document", "Read the text of a document"),
            (
                "read_document_at",
                "Read a document at a version, or a stretch of it",
            ),
            ("read_erase", "Read how far an erase has come"),
            ("read_row", "Read one row of memory by its key"),
            ("redact", "Replace the text of a row, keeping the row"),
            ("restore", "Bring an archived row back"),
            (
                "revert_claim",
                "Undo one settled claim and what it replaced",
            ),
            ("search", "Search memory by words or by a vector"),
            ("set_edge_weight", "Set how strongly a link counts"),
            ("state_claim", "Remember a claim about someone or something"),
            ("supersede_claim", "Replace a claim with a newer one"),
            (
                "vector_status",
                "Count the vectors that stand and those still owed",
            ),
            ("withdraw_claim", "Withdraw a claim"),
        ],
    ),
    (
        "model",
        "Model calls and catalogue",
        &[
            (
                "attempt.free",
                "Try one model offer that costs nothing per call",
            ),
            (
                "attempt.free.unkept",
                "Try one free model offer; the answer is not kept",
            ),
            ("attempt.paid", "Try one model offer that is paid per call"),
            (
                "attempt.paid.unkept",
                "Try one paid model offer; the answer is not kept",
            ),
            ("bind", "Find which model offers would answer a call"),
            ("choose", "Choose the model that fits a task"),
            ("cooldown.clear", "Put a resting model offer back to work"),
            ("embed", "Turn texts into vectors with a model"),
            ("generate", "Ask a model for text"),
            (
                "generate.unkept",
                "Ask a model for text; the answer is not kept",
            ),
            (
                "heal.count",
                "Read how often a model's replies had to be mended",
            ),
            (
                "heal.report",
                "Report that a model's reply had to be mended",
            ),
            (
                "here.report",
                "Regular job: list the models this machine serves",
            ),
            ("image", "Make an image with a model"),
            ("model.put", "Add a model to the catalogue, or change it"),
            ("model.remove", "Remove a model from the catalogue"),
            (
                "offer.put",
                "Add a provider's offer of a model, or change it",
            ),
            ("offer.remove", "Remove a provider's offer of a model"),
            ("offers", "List the offers that can answer a kind of call"),
            ("provider.put", "Add a model provider, or change it"),
            ("provider.remove", "Remove a model provider"),
            ("rerank", "Order texts by how well they fit a question"),
            ("score", "Score texts with a model"),
            (
                "season.put",
                "Set which offers each model role uses for a season",
            ),
            ("season.remove", "Remove a season's choice of models"),
            ("speak", "Turn text into speech with a model"),
            (
                "speak.unkept",
                "Turn text into speech; the audio is not kept",
            ),
            ("tag", "Tag a text with a model"),
            ("transcribe", "Turn speech into text with a model"),
            (
                "transcribe.unkept",
                "Turn speech into text; the words are not kept",
            ),
        ],
    ),
    (
        "notes",
        "Markdown notes with history and citations",
        &[
            (
                "age",
                "Regular job: archive the notes past their kind's time",
            ),
            ("approve", "Approve a note whose kind needs a granted seal"),
            ("archive", "Archive a note; it can be restored"),
            (
                "archived.view",
                "Read an archived note; the read is recorded",
            ),
            ("brief.view", "Read a note with its citations checked"),
            (
                "citations",
                "Read a note with its citations checked, for many at once",
            ),
            ("cite", "Cite what a stretch of a note rests on"),
            (
                "create",
                "Write a note, to remember it: a title, a text and tags",
            ),
            (
                "diary.clear_reads",
                "Clear the record of who opened your locked note",
            ),
            ("diary.read", "Open a locked note, with a reason"),
            ("diary.reads", "List who opened your locked note and why"),
            ("edit", "Replace the text of a note"),
            ("find", "Find notes by their words, each with an excerpt"),
            ("kind.archive", "Retire a kind of note; its notes stay"),
            ("kind.list", "List the kinds of notes"),
            ("kind.register", "Add a kind of note"),
            ("kinds", "List the kinds of notes, for many reads at once"),
            ("list", "List notes, by kind, tag, time or subject"),
            (
                "locked_access.record",
                "Internal: record that a locked note was opened",
            ),
            ("pad.line", "Add a line to a run's scratch pad"),
            (
                "pad.mark",
                "Mark a line of a scratch pad to keep, pin or drop",
            ),
            ("pad.open", "Open the scratch pad of a run"),
            ("pad.recall", "Find lines in a scratch pad"),
            (
                "relay_stop",
                "Stop the work an agent does for you from the phone",
            ),
            ("restore", "Bring an archived note back"),
            (
                "review.next",
                "List the notes that wait for the nightly review",
            ),
            ("review.record", "Record what the review found in a note"),
            ("seal", "Seal a note, so its text changes no more"),
            ("tombstone.proposed", "List the notes proposed for deletion"),
            (
                "tombstone.review",
                "Regular job: propose notes long archived for deletion",
            ),
            ("uncite", "Take a citation out of a note"),
        ],
    ),
    (
        "pack",
        "Packs this vault runs",
        &[
            (
                "accept_non_widening_upgrades",
                "Accept the waiting pack upgrades that ask nothing new",
            ),
            ("accept_upgrade", "Accept a pack's changed declaration"),
            ("admit_agent", "Internal: admit an agent that a pack brings"),
            (
                "admit_agent_of_act",
                "Internal: admit an agent made from a saved definition",
            ),
            (
                "agents_brought",
                "List the agents a pack would bring, before its install",
            ),
            (
                "give_grant",
                "Give a pack the powers its declaration asks for",
            ),
            ("install", "Install a pack from its declaration"),
            ("lift_hold", "Lift the hold on a pack"),
            ("list_catalogue", "List the packs with their states"),
            (
                "list_verbs",
                "List the verbs in force, and which are granted to you",
            ),
            ("record_verdict", "Record whether a pack's test run passed"),
            ("remove", "Remove a pack"),
            ("replace", "Replace a pack with another declaration"),
            ("switch_off", "Switch a pack off"),
            ("switch_on", "Switch a pack on again"),
            ("upgrade", "Upgrade a pack to a newer declaration"),
        ],
    ),
    (
        "people",
        "People, agents, keys, invitations",
        &[
            ("accept", "Accept an invitation to the vault"),
            (
                "accept_invite",
                "Accept an invitation with its secret and join",
            ),
            (
                "bind_companion",
                "Make an agent the companion of one person",
            ),
            ("bind_own_key", "Bind a key of your own to yourself"),
            ("cancel_way_back", "Cancel a way back in that waits"),
            ("decline", "Decline an invitation"),
            ("edit_aliases", "Add or remove other names of a person"),
            ("enrol_key", "Add a key for a person"),
            ("invite", "Invite a person or an agent to the vault"),
            ("let_back_in", "Let someone who left or was put out back in"),
            ("put_out", "Put someone out of the vault"),
            ("read", "List the people and agents of the vault"),
            ("read_invitations", "List the invitations that wait"),
            ("read_own", "Read who you are in this vault"),
            ("remove_key", "Remove a key of a person"),
            ("rename", "Change the name shown for a person"),
            ("set_own_face", "Set or clear a person's face"),
            ("set_recovery_root", "Set the recovery key of a person"),
            ("start_way_back", "Start the way back in with a new key"),
            (
                "unbind_companion",
                "End an agent's companionship with a person",
            ),
            ("withdraw_invitation", "Withdraw an invitation"),
        ],
    ),
    (
        "program",
        "Commands, hand-ins, landings",
        &[
            ("builder.check", "Run the check of your building task"),
            ("builder.claim", "Claim your building task and see it"),
            (
                "builder.edit",
                "Replace a stretch of text in your building task",
            ),
            ("builder.end", "End your building task without a hand-in"),
            ("builder.hand_in", "Hand in the work of your building task"),
            ("builder.plan", "Write down the plan of your building task"),
            (
                "builder.stood",
                "Read where your last building act left the work",
            ),
            (
                "builder.within",
                "Internal: the inner step of a building act",
            ),
            ("file_read", "Read a file of a repository at a commit"),
            (
                "hand_in",
                "Hand in a branch at a commit for a piece of work",
            ),
            ("hand_in_cut", "Read the acceptances of the hand-ins here"),
            ("land", "Merge a handed-in branch, scan it and push it"),
            ("landing", "Read how the landing of a piece of work stands"),
            ("read", "Read the newest run of a piece of work"),
            (
                "reading",
                "Read the second reading of a hand-in and its findings",
            ),
            ("receipts", "List every run of a piece of work"),
            (
                "restore_landing",
                "Record a landing again when a table is restored",
            ),
            ("review", "Ask for a decision on work, or file one"),
            (
                "review_read",
                "Read a review: its subject, history and status",
            ),
            ("run", "Run a command in a worktree"),
            ("second_reading", "Have another model read a hand-in"),
            ("stop", "Stop a running program"),
        ],
    ),
    (
        "project",
        "Projects, seats, goals",
        &[
            ("archive", "Archive a project"),
            ("dismiss", "Dismiss a proposed project"),
            (
                "draft_revision",
                "Draft the change of a project that its seats must sign",
            ),
            ("propose", "Propose a project on a card"),
            ("read", "Read one project: name, goal, lead and status"),
            ("read_children", "List the projects under a project"),
            (
                "read_goal_spec",
                "Read a project's structured goal axes, revision, and preferences",
            ),
            (
                "read_parent_chain",
                "List the projects a project stands under",
            ),
            ("read_root_lead", "Read who leads the vault's root project"),
            (
                "read_seats",
                "Read who sits in a project: lead, board and members",
            ),
            ("rename", "Rename a project"),
            ("restore", "Bring an archived project back"),
            ("revise", "Change a project: its goal, seats or place"),
            ("set_face", "Set the face of a project"),
            (
                "set_goal_spec",
                "Set or revise a project's structured goal axes and preferences",
            ),
            ("set_symbol", "Set the symbol of a project"),
            ("start", "Start a proposed project; it gets a home room"),
        ],
    ),
    (
        "recall",
        "Questions to memory",
        &[
            (
                "arm.ranked",
                "Rank what memory holds on a question, as one list",
            ),
            (
                "arm.sources",
                "Find the sources that given rows were written from",
            ),
            ("arm.time", "Find rows of a time window, the nearest first"),
            ("arm.vector", "Find rows by meaning"),
            ("arm.walk", "Find rows linked to given rows"),
            ("arm.words", "Find rows by their words"),
            ("ask", "Ask memory a question and get what bears on it"),
            (
                "floor.calibrate",
                "Measure how near a match must be to count",
            ),
            ("plan.get", "Read a recall plan"),
            (
                "plan.save",
                "Save a recall plan, new or as its next version",
            ),
            (
                "prewarm",
                "Get a search ready while its question is still being written",
            ),
            (
                "question.put",
                "Keep a question with the rows that answer it",
            ),
            ("step", "Take one step in a longer look through memory"),
        ],
    ),
    (
        "recall_graph",
        "Recall by links and words",
        &[
            ("arm.dfr_rare_anchor", "Find rows by their rarest words"),
            (
                "arm.directive_rule",
                "Find standing instructions and preferences",
            ),
            (
                "arm.exact_lemma_fuzzy",
                "Find rows by words, whatever their endings",
            ),
            (
                "arm.exchange_session_ppr",
                "Find rows through the turns of their conversations",
            ),
            ("arm.gar_corpus_graph", "Find rows and those next to them"),
            (
                "arm.graph_heat",
                "Find rows by spreading heat over their links",
            ),
            ("arm.graph_ppr", "Find rows by a walk over their links"),
            (
                "arm.graph_ppr_discover",
                "Find rows linked to the best hits, without those hits",
            ),
            (
                "arm.rm3_lexical_r2",
                "Find rows by words, widened by the first hits",
            ),
            (
                "arm.span_proximity",
                "Find rows where the words stand close together",
            ),
            (
                "arm.subword_ngram_bm25",
                "Find rows by parts of words, so spelling may vary",
            ),
            (
                "arm.temporal_phase_ppr",
                "Find what came before or after something",
            ),
            (
                "arm.temporal_strata_ppr",
                "Find rows spread over different times",
            ),
        ],
    ),
    (
        "recall_physics",
        "Recall by meaning",
        &[
            (
                "arm.causal_chol_ridge",
                "Find rows by meaning, without repeats, best first",
            ),
            (
                "arm.local_ridge_qproj",
                "Find rows by meaning, tuned on the first hits",
            ),
            ("arm.phys_embed", "Find rows by meaning"),
            (
                "arm.phys_embed_slater",
                "Find rows by meaning, each unlike the others",
            ),
            ("arm.phys_maxsim", "Find rows by their best passages"),
            (
                "arm.phys_prf_r2",
                "Find rows by meaning, widened by given rows",
            ),
            ("arm.phys_ridge", "Find rows by meaning, weighed twice"),
            ("arm.physics_fast", "Find rows by meaning in one fast pass"),
            ("arm.physics_seeded", "Find rows near given rows"),
            (
                "arm.physics_sleep",
                "Find rows through consolidated memories",
            ),
            (
                "arm.physics_triband",
                "Find rows by words, meaning and time together",
            ),
        ],
    ),
    (
        "rented",
        "Rented machines",
        &[
            (
                "gce.account.connect",
                "Connect a Google Cloud project with its kept login",
            ),
            (
                "gce.account.list",
                "List the connected Google Cloud projects",
            ),
            ("gce.box.list", "List the vault's machines at Google Cloud"),
            (
                "gce.box.sweep",
                "Regular job: report the machines that stand at Google Cloud",
            ),
            ("nebius.statement", "Read what a machine at Nebius cost"),
            (
                "runpod.guard",
                "Regular job: end a RunPod machine past its time",
            ),
            ("runpod.statement", "Read what a machine at RunPod cost"),
        ],
    ),
    (
        "replica",
        "Exports, copies, versions",
        &[
            (
                "export",
                "Export the vault as an archive, without its secrets",
            ),
            (
                "export_with_secrets",
                "Export the vault as an archive, with its secrets",
            ),
            (
                "hand_over_home",
                "Hand the vault's home over to another machine",
            ),
            ("import", "Import the files of an exported vault"),
            (
                "no_other_machine_left",
                "Say that no other machine of the vault is left",
            ),
            (
                "say_follows",
                "Say which worlds this machine keeps a copy of",
            ),
            ("seal_image", "Make a sealed image of the vault"),
            (
                "settle_versions",
                "Keep one of the versions that two machines wrote",
            ),
            (
                "thin_index",
                "List what exists by title and time, without the texts",
            ),
            (
                "versions_beside",
                "List the rows that two machines changed at once",
            ),
        ],
    ),
    (
        "resolve",
        "Who a mention is",
        &[
            ("need", "Check who a mention means before you act on it"),
            ("read", "Read who the mentions in a turn are"),
            (
                "recheck",
                "Regular job: look again at mentions that are not settled",
            ),
            ("settle", "Say who a mention is"),
            ("unsettle", "Undo a settled mention"),
        ],
    ),
    (
        "room",
        "Who answers in a room",
        &[
            (
                "claim",
                "Claim the answer to a turn, so only one agent speaks",
            ),
            ("offer.age", "Regular job: let an offer in a room lapse"),
            ("offer.answer", "Say yes or no to an agent's offer to join"),
            ("offer.post", "Offer in a room to help with a thread"),
            ("offer.reopen", "Open a lapsed offer again"),
            ("offer.vote", "Vote on an offer in a room"),
            ("offer.withdraw", "Withdraw your offer from a room"),
            ("release", "Give up the claim on a turn"),
            (
                "threads",
                "List a room's threads with their state and counts",
            ),
            (
                "who",
                "Read who has a turn to answer in a room, and its offers",
            ),
        ],
    ),
    (
        "sandbox",
        "Fences for running code",
        &[(
            "fences",
            "Read which fences this machine has for running code",
        )],
    ),
    (
        "schedule",
        "Jobs that are due",
        &[
            ("arm", "Set a pack's job to run"),
            ("disarm", "Stop a job that is set to run"),
            ("read_due", "List the jobs that are due"),
            ("run_now", "Run a job now"),
        ],
    ),
    (
        "scope",
        "Rooms, threads, members",
        &[
            ("add_to_room", "Add someone to a room"),
            ("add_to_thread", "Add someone to a private thread"),
            ("archive_room", "Archive a room"),
            ("give_contact_scope", "Set what an outside contact may see"),
            ("leave_room", "Leave a room"),
            ("leave_thread", "Leave a private thread"),
            ("link_room_project", "Link a room to a project"),
            ("make_room", "Make a room"),
            ("read_rooms", "List your rooms"),
            (
                "read_roster",
                "List the people of a room or a private thread",
            ),
            (
                "release",
                "Release a text made from private rows to a wider place",
            ),
            ("remove_from_room", "Remove someone from a room"),
            ("remove_from_thread", "Remove someone from a private thread"),
            ("restore_room", "Bring an archived room back"),
            ("set_room_role", "Change what someone may do in a room"),
            ("start_thread", "Start a private thread"),
        ],
    ),
    (
        "seatattach",
        "Attached harnesses",
        &[
            ("alive", "Say that a harness still works on its try"),
            ("attach", "Attach a harness to an agent on this machine"),
            ("detach", "Detach an agent's harness"),
            ("result", "Report how a harness's try ended"),
            ("wakes.ack", "Confirm the wakes a harness took"),
            ("wakes.take", "Read the wakes of the try a harness carries"),
        ],
    ),
    (
        "seatendpoint",
        "Agents at model endpoints",
        &[(
            "describe",
            "List the model endpoints an agent's seat can reach",
        )],
    ),
    (
        "secret",
        "Passwords and keys",
        &[
            ("erase", "Erase a secret for good"),
            ("lend", "Lend a secret to someone until a time"),
            ("list", "List the secrets by name, never their values"),
            ("put", "Keep a secret, such as a password or a key"),
            ("reveal", "Show the value of a secret, with a reason"),
            ("rotate", "Replace the value of a secret"),
            ("take_back", "Take a lent secret back"),
            ("use", "Send a request with a secret placed in it, unseen"),
            ("use_paid", "Send a request with a secret that costs money"),
        ],
    ),
    (
        "setting",
        "Settings",
        &[
            ("clear", "Set a setting back to its default"),
            ("clear_at_row", "Clear a setting of one row"),
            ("list", "List the settings with their values here"),
            ("list_item", "List the settings of one item"),
            ("move_mark", "Mark a setting as risky or as normal"),
            ("read", "Read a setting's value here"),
            ("read_at_row", "Read a setting's value at one row"),
            ("read_item", "Read a setting's value for one item"),
            (
                "read_slot",
                "Read what one place itself sets, without defaults",
            ),
            (
                "seat_slot",
                "Internal: change which offers one model role uses",
            ),
            ("set", "Change a setting"),
            ("set_at_row", "Change a setting at one row"),
        ],
    ),
    (
        "skills",
        "Skills and versions",
        &[
            ("admit", "Admit a skill, so it may be used"),
            ("archive", "Retire a version of a skill"),
            ("call", "Get a skill's script, ready to run"),
            ("find", "Find skills that fit the words of a task"),
            ("fork", "Save a changed copy of a skill"),
            ("get", "Read one version of a skill whole"),
            ("list", "List the skills"),
            ("load", "Record that a run was shown a skill"),
            ("loads", "List which runs were shown which skill"),
            ("mark_stale", "Mark a skill as out of date"),
            ("reject", "Reject a proposed skill"),
            ("restore", "Bring a retired or stale skill back"),
            (
                "revert",
                "Go back to the version of a skill before this one",
            ),
            ("save", "Save a skill, new or as its next version"),
        ],
    ),
    (
        "slate",
        "What bounds a new actor",
        &[
            (
                "accept",
                "Accept a slate: its rows bound what an actor may do",
            ),
            (
                "charter.compile",
                "Turn an agent's charter into rows for a yes",
            ),
            ("diff", "Draft what changed since the slate in force"),
            ("discard", "Discard a drafted slate or a charter's proposal"),
            (
                "draft",
                "Draft the rows that bound a new actor; grants nothing",
            ),
            ("edit", "Change rows of a drafted slate"),
            ("read", "Read a slate, a charter or the rulings under one"),
        ],
    ),
    (
        "storage",
        "Where data is kept",
        &[
            ("pin.drop", "Take a storage pin away"),
            (
                "pin.put",
                "Pin where things of a kind or a project are kept",
            ),
            ("pins", "List the storage pins in force here"),
            ("preview", "Show what a storage policy would move and free"),
        ],
    ),
    (
        "tag",
        "Names and topics in turns",
        &[
            ("forget", "Drop the tags of a turn"),
            ("pay", "Regular job: tag one waiting turn"),
            ("read", "Read the tags of turns"),
            ("remark", "Regular job: find turns with old tags or none"),
            ("status", "Read which turns still wait for tags"),
            ("turn", "Tag a turn now"),
        ],
    ),
    (
        "talk",
        "Rooms, threads, and turns",
        &[
            (
                "head.move",
                "Make another branch the main line of a room here",
            ),
            ("reaction.put", "React to a turn or to one message of it"),
            ("reaction.take_back", "Take your reaction back"),
            (
                "read.asks",
                "List the questions put to you that wait for an answer",
            ),
            ("read.last_activity", "Read when each room was last active"),
            (
                "read.place_asks",
                "List the open asks and decisions at this place",
            ),
            ("read.replies", "Read the answers to a turn"),
            ("read.room", "Read the turns of a room, a page at a time"),
            ("read.session", "Read an imported session as it was"),
            ("read.span", "Read the turns between two turns"),
            ("read.thread", "Read a thread from its first turn"),
            (
                "read.threads",
                "List the threads of a room, the newest activity first",
            ),
            ("read.turn", "Read one turn"),
            ("read.turn_file", "Read a file that a turn carries"),
            ("read.turn_models", "Read which model answered each turn"),
            (
                "relay.bind",
                "Let the phone relay speak for you to one lead",
            ),
            (
                "relay.press",
                "Answer a choice card through the phone relay",
            ),
            (
                "relay.read",
                "Read a lead's mail to you through the phone relay",
            ),
            (
                "relay.say",
                "Say something in a room through the phone relay",
            ),
            (
                "room.link_origin",
                "Link a project's room to the turn it grew from",
            ),
            (
                "session.close",
                "Close a room's session; the next turn opens a new one",
            ),
            (
                "session.ingest",
                "Keep a coding session's log as a conversation",
            ),
            (
                "session.ingest.keep",
                "Internal: keep the rows of an ingested session",
            ),
            (
                "stream.append",
                "Add the next part to a turn that is being written",
            ),
            ("stream.begin", "Begin a turn that arrives in parts"),
            ("stream.cancel", "Break a turn off; what was written stays"),
            (
                "stream.end_idle",
                "Regular job: end a turn whose parts stopped coming",
            ),
            ("stream.finish", "Finish a turn that arrived in parts"),
            (
                "turn.ask_again",
                "Ask a turn's author to go on, or to try again",
            ),
            (
                "turn.carry_answer",
                "Carry the Owner's answer back to one ask",
            ),
            (
                "turn.choice",
                "Ask an Owner to choose, on a card with options",
            ),
            (
                "turn.file.take_out",
                "Take a file out of a turn; the file itself stays",
            ),
            ("turn.job_end", "Post that a job ended, from where it ran"),
            ("turn.post", "Post a turn in a room or a thread"),
            (
                "wake.read",
                "Read what waits for a room's lead; takes nothing",
            ),
            ("wake.take", "Take what waits for a room's lead"),
            (
                "watch.sample",
                "Hand in one reading of what a watch looks at",
            ),
        ],
    ),
    (
        "tasks",
        "Tasks, asks and results",
        &[
            ("accept", "Accept a finished task's result"),
            ("answer", "Answer a question that a task asked"),
            ("ask", "Ask someone to decide, with options and a deadline"),
            (
                "ask.cutoff",
                "Regular job: settle an ask whose time has passed",
            ),
            ("ask.withdraw", "Withdraw an ask of yours"),
            ("assign", "Give a task to someone"),
            ("brief", "Read the brief of a task, at any revision"),
            (
                "by_origin",
                "List the tasks made from a thread or a message",
            ),
            ("cancel", "Cancel a task of yours"),
            ("cancel.force", "Cancel a task that is someone else's"),
            ("checkin", "Check in on a habit"),
            ("consult", "Ask someone for advice on a task"),
            ("create", "Create a task with its brief"),
            ("decline", "Decline a task that was given to you"),
            ("dispatch", "Give several tasks to several people at once"),
            (
                "due",
                "Regular job: wake whoever has a task at its due moment",
            ),
            ("fail", "Say that a task failed, and why"),
            ("finish", "Finish a task with its result"),
            ("get", "Read one task or ask"),
            (
                "give_back",
                "Give a task back undone, with what you learned",
            ),
            ("list", "List the tasks here"),
            (
                "pause",
                "Pause a try at a task, so it can be taken up again",
            ),
            ("pause_handed_in", "Pause a try whose work was handed in"),
            (
                "questions",
                "List the questions of the tasks here, with answers",
            ),
            ("reassign", "Give a task or its review to someone else"),
            ("redo", "Send a finished task back to be done again"),
            ("refuse", "Refuse a task, as the agent it was given to"),
            ("report", "Report progress on a task, or what blocks it"),
            (
                "revise",
                "Change a task's brief, priority or what it waits on",
            ),
            (
                "steer",
                "Steer a table of tasks: add, change, order or close rows",
            ),
            ("take", "Take a task to work on"),
            ("tree", "List tasks with the tasks under them"),
            ("tries", "List every try at a task and how it ended"),
            ("wait", "Say what a task waits on"),
            (
                "watch",
                "Regular job: end a watch or a review whose time has come",
            ),
        ],
    ),
    (
        "themes",
        "Themes and avatars",
        &[
            ("avatar.add", "Add an avatar to a theme"),
            ("avatar.pick", "Pick someone's avatar in a theme"),
            ("avatar.remove", "Remove an avatar from a theme"),
            ("can_draft", "Read whether a model can draft themes here"),
            ("can_paint", "Read whether a model can paint avatars here"),
            ("list", "List the themes you may wear here"),
            ("place.take_off", "Take off the theme everyone wears here"),
            ("place.wear", "Set the theme that everyone wears here"),
            ("read", "Read one theme with its avatars"),
            ("register", "Add a theme: its name, look and style"),
            ("restore", "Bring a withdrawn theme back"),
            ("take_off", "Take off your own theme here"),
            ("wear", "Wear a theme here yourself"),
            ("withdraw", "Withdraw a theme"),
            ("worn", "Read the look you wear here now"),
        ],
    ),
    (
        "timers",
        "Timers and watches",
        &[
            ("arm", "Set a timer that wakes you with your words"),
            (
                "arm_watch",
                "Set a timer that runs a kept program each time",
            ),
            ("change", "Change a timer's words or time"),
            ("disarm", "End a timer"),
            ("fire", "Regular job: fire one timer"),
            ("fire_watch", "Regular job: run the program of one timer"),
            ("list", "List the timers here"),
            ("pause", "Pause a timer"),
            ("read", "Read one timer"),
            ("resume", "Start a paused or ended timer again"),
        ],
    ),
    (
        "train",
        "Training of your models",
        &[
            (
                "base.keep",
                "Keep a starting model once all its files are here",
            ),
            ("base.keep_file", "Keep one file of a starting model"),
            (
                "bind",
                "Put a trained model to work in the seat it was made for",
            ),
            ("cancel", "Cancel a training run"),
            ("discard", "Discard a training run and its files"),
            ("evaluate", "Test a run's result on the examples held back"),
            ("give_up", "End a run that cannot be settled"),
            ("inputs", "Read what a run is trained on"),
            ("judge", "Compare two trained models by a goal"),
            ("list", "List the training runs"),
            (
                "mark_discarding",
                "Internal: mark a run before its files go",
            ),
            ("pin_dispatch", "Internal: fix a start before it is sent"),
            ("pin_seat", "Internal: record what a seat held"),
            ("pin_test", "Internal: fix what a test is made of"),
            ("prepare", "Cut a training set from rows you may see"),
            ("read", "Read one training run"),
            (
                "records",
                "Read what a run counted and what the machine measured",
            ),
            ("result.file", "Read a file that a run made"),
            ("start", "Start a training run on your own machines"),
            ("start.outside", "Start a training run at a service outside"),
            ("take", "Take a run's result home and check it"),
            ("test", "Test a trained model by its answers"),
            ("unbind", "Take a trained model off its seat again"),
        ],
    ),
    (
        "vault",
        "The vault and its log",
        &[
            (
                "commit",
                "Remember records, claims and links in one act: all or none",
            ),
            ("delete", "Delete the vault"),
            ("erase", "Erase the whole vault for good"),
            (
                "hand_root_on",
                "Ask to hand the vault's root over to another person",
            ),
            ("read", "Read the vault's identity and state"),
            (
                "receipts",
                "List what was done in the vault, by whom and when",
            ),
        ],
    ),
];
