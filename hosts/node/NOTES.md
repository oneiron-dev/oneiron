# host-node: notes of the base host (builder b26-host-1, core wave; builders p2-host-1, p2-host-2 and j1-join-1, mail wave, Tue 1 Dec 2026)

Three numbers: `cargo check -p host-node` after a warm one-line edit **0.30 s** | `cargo test -p host-node` **5.02 s** | **2,503** lines of Rust (the second core wave, TLS in the outside port: five more tests, each of which makes keys and certificates at test time. Before TLS the same tree measured 0.37 s, 4.68 s and 2,164 lines; the join of the mail wave 0.25 s, 4.04 s and 2,005 lines; its second run 0.26 s, 3.84 s and 1,731 lines; its first run 0.27 s, 1.82 s and 1,268 lines).
Measured with `JOBS=6 tools/crate_seconds.sh host-node` on the builders' host, other builders building beside it; the same edit costs `cargo check --workspace` 0.28 s. In the second core wave the tests' binary was run several hundred times in a row, with two and three copies side by side: two rare failures older than that wave were found and mended in the tests' equipment (a freed port handed to another test's service; a keystore a started process still held; `proofs/proofs-host/NOTES.md`, ph-10, and `proofs/proofs-outside-service/NOTES.md`, os-4). Twenty runs of the tests in a row, three times in the join (before its mends, after them, after its last test): 20 of 20 green each time. The first run of this crate measured 0.20 s, 2.07 s and 594 lines.

What this crate is: the one program that carries calls to the Gate (the design, chapter 2, "Ports the core declares and works
without", and chapter 16). A library and one small program. `Host::open` opens a vault in a folder on disk through the Gate's
`open` with the Store's engine; `Host::call` carries a call in and its answer out; `Host::tick` ticks with the time the host
reads; `Host::receive` hands what the path holds for this machine to the Gate's `receive`; `Host::close` lets the two locks
go. `Host::run` is the one loop. `Host::answer_pairing` carries the one door of the Gate beside its entries that a machine needs to join. No server, no MCP, no command line beyond `host-node <data folder> <keys folder> <turns>`,
which the test of the second process needs: those are generated from the verbs' declarations. No rule of a notion is here:
the host has no word of its own, every refusal it gives back is the Gate's, Secret's, the Store's or Replica's. A send that fails over TLS is told with the Gate's word like every failed send; its why starts with one of the port's two words (`outside.certificate_refused`, `outside.no_tls_session`).

Every value the engine reads from outside itself is a field of `Opening`, handed in at open: the two folders, the clock
(`outside::SystemClock`), the random numbers (`outside::OsRandom`), the path between machines (`outside::SharedPath` around a
driver), the network (`outside::Network`: where each destination's name leads, a deadline, a largest answer), and the
Gate's other ports as the Gate's own `Ports`. `src/outside.rs` and `src/outside/http.rs` are the only files of the workspace
outside Secret that read a clock or a random number, and the only ones outside the test equipment that open a socket.

The port through which a declared request leaves (the mail wave): `outside::HttpPort` is ONE value that implements the Gate's
`OutsidePort`. `Host::open` hands it to the Gate for every declared port with an operation that leaves the vault
(`PortOperation::leaves_vault`, read from the declarations handed in) and for the core's own port of a login's use
(`secret.outside_use`), unless the opener filled that name in `Opening::ports`: no list of ports is kept by hand. A send is one
HTTP/1.1 request over a socket of the standard library, written by one function (`head_of`: method, path, query, headers);
the act's id travels in the header `Idempotency-Key`. `Sent` carries the far side's status and body whatever the status;
`Failed` means no byte left (no address for the name, a request that is not one request, a refused connection); `Unknown`
means bytes left and no whole answer came back inside the deadline or under the largest answer. The host also fills the
steady clock (`outside::SteadyStd`) unless one is handed in. The sandbox of a lend and the recipient of a reveal are the
opener's to hand in (`Opening::ports.sandbox`, `.reveal_recipient`); the base host hands in none, and the Gate then refuses
a lend and a reveal with Secret's words before a row is written.

The first run came before the mend of the Gate's entries (brief 22) and of Replica's path port (brief 16): the host is built
on the four entries as the trial left them, and the marks `TRIAL[host-2]` to `TRIAL[host-6]` say what each mend changes.
`TRIAL[host-1]` is gone: the outside port is handed in.

Where a stopwatch or a counter of the engine will hang in this crate (named, not built; the meter is a value handed in at
open beside the ports, and the host owns the stopwatch because nothing below it reads a clock):
- `Host::open`: seconds to open, and to make, a vault in a folder (the Gate's own figure of `open` is inside it);
- `Host::call`, `Host::tick`, `Host::receive`: seconds per entry as the host sees them, the Gate's seconds apart from the host's;
- `Host::run`: seconds asleep and seconds at work per turn, turns per wake, turns made because work was owed at once;
- `SharedPath::send` and `SharedPath::take`: units and bytes sent and taken per peer, sends refused;
- `OsRandom::draw` and `SystemClock::now`: draws and readings (counts only);
- `HttpPort::perform`: seconds per request, bytes out and in, and how each ended (sent by status, failed, unknown), per destination.

Tests of the mail wave (ten; `tests/outside/` is a module of the one test binary `tests/host.rs`; the service is
`proofs-outside-service` on this machine's loopback, the login is made up):
- `outside::a_kept_login_reaches_the_service_in_the_header_once_and_a_reopen_sends_nothing_again`: the broker's promise
  through `open`, `call`, `tick`: one request, the login in the header, no byte of it in the answer or in any row (every
  row of the closed Store is scanned), still one request after a close, a reopen and two ticks;
- `outside::a_service_that_never_answers_leaves_the_outcome_unknown_and_a_second_tick_sends_nothing`: a deadline after
  the dispatch is unknown, never failed;
- `outside::an_answer_lost_on_the_way_is_found_by_a_look_up_of_the_acts_id`: the door of `look_up`;
- `outside::a_refused_connection_and_a_name_with_no_address_fail_the_send_before_any_byte_leaves`: failed means no byte left;
- `outside::a_port_the_opener_hands_in_under_a_declared_name_is_kept`, and in `src/lib.rs`
  `the_ports_that_leave_the_vault_are_filled_from_the_declarations`: the host fills its ports from the declarations;
- `outside::handing::a_lend_with_no_sandbox_and_a_reveal_with_no_recipient_are_refused_with_secrets_words`,
  `...::a_lends_bytes_reach_the_sandbox_only_and_its_clean_up_is_seen_done_through_it`,
  `...::a_reveals_bytes_reach_the_recipient_only`: the doors of a lend and of a reveal;
- in `src/outside/http.rs`, `a_request_is_written_in_one_place_and_a_part_that_breaks_its_line_makes_none`.

Tests of the second run of the mail wave (eleven more, in `tests/outside/`; five of them are the renewal's, in the note host-18):
- `ends::a_length_the_host_cannot_hold_ends_the_send_as_outcome_unknown_and_the_host_goes_on` and
  `ends::an_answer_too_large_in_a_transfer_coding_or_cut_short_is_unknown_and_one_with_no_length_ends_at_close`: every
  end of an answer the port's file promises, against a route whose bytes the service writes as they are;
- `a_host_that_reaches_nothing_fills_no_leaving_port_and_a_use_is_refused_at_the_call` and
  `a_host_that_reaches_one_destination_fills_the_leaving_ports_and_a_use_leaves_as_an_intent`: the fill, each way;
- `said_back::a_far_side_that_says_the_login_back_leaves_an_answer_in_the_contracts_form_with_no_byte_of_the_login`: the
  broker's strip from the host's side, for a send and for a look-up;
- `pack_port::a_packs_read_outside_answers_inside_the_act_and_its_effects_outcome_is_heard_once_across_a_reopen`: a small
  pack compiled into the build drives its own declared port end to end (install, tick, a read outside, an effect
  outside, a reopen). A pack whose requests leave the vault's machines stands on this proof; its file is the model
  of such a pack's test (`tests/outside/pack_port.rs`).
The recording sandbox and recipient and the byte search of these tests are `proofs_harness::recording`.

Tests of the first run (eight, `tests/host.rs`, all through the real Gate on a vault in a temporary folder):
- `a_vault_is_made_closed_opened_again_and_answers_the_same`: the promise that a vault outlives its host's close;
- `a_tick_with_nothing_due_changes_nothing`: the promise that a quiet tick writes nothing;
- `a_second_process_cannot_open_the_same_folder_as_a_writer`: never two writers on one data folder, with the host's own
  program as the second process and three keystores (one of its own, the same one, a copy of the same one's files);
- `a_call_is_carried_in_and_the_gates_refusal_is_carried_out`: the door of `call` for a caller that signs the host's challenge;
- `the_one_owner_of_a_vault_with_no_root_is_answered_without_a_key`: the door of `call` with no key, in a vault started
  with no root;
- `what_arrives_from_another_machine_is_handed_to_receive`: the door of `receive`, with bytes the Gate refuses;
- `a_machine_that_joins_takes_the_vault_in_through_the_path_and_receive`: the same door with a second host: paired through
  `call` and `answer_pairing`, then `send_to` and `receive` both ways over the driver in memory until a round takes nothing in;
- `a_host_with_no_path_refuses_a_send_with_replicas_word`: the stand-in of the path is honest.

host-17 | CONTRACT-GAP | medium | TLS is built (the second core wave): a destination whose row says `Reached::over_tls` leaves inside a TLS session of its own (`rustls` with the one provider `ring`, TLS 1.2 and 1.3, no async runtime, no thread), the far side's certificate checked against the roots built in (`webpki-roots`) and `Network::more_trusted_roots` and against the destination's name before a byte of the request is written. LEFT for a real provider: the opener's table still needs a socket address for each name (the host resolves no name), there is no proxy, no client certificate, and HTTP/1.1 with one request for each connection is all the port speaks.
host-2 | CONTRACT-GAP | medium | The path between machines is `outside::NoPath` (TRIAL[host-2]): a send is refused with `replica.peer_unreachable`, nothing arrives. The driver is brief 16's. A test hands the driver in memory in `Opening::path`.
host-3 | CONTRACT-GAP | medium | Both clocks of `Times` are this machine's one wall clock (TRIAL[host-3]). The design names a recording clock and an authority clock and does not say where a host reads the second. A wall clock can step back; the host does not mend that.
host-4 | CONTRACT-GAP | heavy | The Gate keeps nothing between a challenge and its call (the mark gate-g6-1 of `core-gate`), and both must carry the same moment, so the host keeps the moment of each challenge handed out until its call comes in (`Host::asked`, TRIAL[host-4]). A challenge whose call never comes stays in that map for the life of the process: the mend of the entries must give it an end.
host-5 | CONTRACT-GAP | heavy | The Owner's key of a vault made with the owner's key lives inside the keystore the host handed to `open`, and no handle comes back (the mark gate-j1-12 of `core-gate`). A host proves the Owner only by `Gate::present_signing_key`, carried as `Host::call_with_this_machines_key` (TRIAL[host-5]). A caller with a key of its own signs `Host::challenge` and is proved once that key is bound to a person.
host-6 | CONTRACT-GAP | heavy | A machine joins only through `Gate::answer_pairing`, a public door beside the four entries; the host carries it as `Host::answer_pairing` (TRIAL[host-6]). Three more such doors take `&mut Gate` and are not carried: `root` (a vault started with no root is rooted later), `say_follows`, `bring_in_archive`. `Host::gate` lends the Gate for reading only. The mend of the entries says which become verbs of `call`.
host-7 | CROSS-NOTION | medium | A host must tick again at once when `TickReport::more` is true or `Gate::owes_work` says so, and otherwise sleep until `TickReport::next_wake`, which is on the authority clock (the mark gate-j2-18 of `core-gate`). `Host::run` does exactly this. A host that drives calls itself (the generated server) must turn after a call the same way, or a held act that was answered waits for the next due row.
host-8 | TYPE-GAP | medium | `Ports::path` is a `Box` the Gate owns, and the host must take from the same driver what arrived: the host hands the Gate one clone of `SharedPath` (an `Arc` and a `Mutex` around the driver) and keeps the other. If `tick` gave the units to send back in its report, the Gate would hold no path and this type would fall away.
host-9 | SILENT | medium | The first tick after the making of a vault makes two commits: the first commit leaves the marker `pack.rebuild_verb_table`, the tick drains it and writes a receipt of `gate.tick`. `Gate::owes_work` is true straight after `open`. Later ticks write nothing. The test of the quiet tick therefore ticks once first.
host-10 | SILENT | light | A second process is refused at three places, in this order: Secret when its keystore keeps no key of the data folder (`secret.file_key_unknown`), the keystore's lock when it names the same keystore (`secret.keystore_locked`), the Store's writer lock when it brings a copy of the keystore's files (`store.writer_locked`). The copy of an open keystore's folder opens as a keystore.
host-11 | ORDER | light | The layer of this crate is `host` (`tools/check_order.py` knows it; a host takes no row). It names eight core crates and `getrandom`, which was in the workspace already; `core-grant`, `core-vault`, `postcard` and `tempfile` only in its tests.
host-12 | CONTRACT-GAP | medium | CLOSED in the second run: `OutsidePort::look_up` is handed its request again (card T12), so the port keeps nothing between a send and its look-up and a look-up works after a reopen. It asks `GET <look-up path><id>` at the request's own destination, with the login placed as for the send, when the opener's table gives that destination a look-up path: 200 is "sent", 404 is "not there", anything else "cannot tell". The look-up tells no status of the first answer: an answer found by a look-up is kept with the status 200.
host-13 | TYPE-GAP | medium | CLOSED in the second run: the answer is the pack contract's `FarAnswer` and the twin is gone; a request's query (percent-encoded by Secret's one encoder) and its own headers are sent, the header the login was placed in last.
host-14 | SILENT | medium | An answer in a transfer coding (chunked) is not read: it ends the send as "unknown". An answer that names no length is read until the far side closes. An answer larger than the largest answer handed in at open, and one whose head names a length the host cannot hold (above the largest answer, or no number this machine counts to), end the send as "unknown", although the far side took the request; no sum is made of the far side's number unchecked. What is read of an answer, and a request's payload, are wiped after the send.
host-15 | SILENT | light | `Opening::on_this_machine` hands in a network that reaches nothing, with a deadline and a largest answer of zero: every bound is a value of the opener, and no number of them is written in this crate. A host whose network reaches nothing fills NO leaving port (the lead's ruling in the mail wave): the Gate refuses a verb that needs one at the call with `gate.not_available_here`. A host that reaches at least one destination fills them all; a send to a name with no address then fails before any byte leaves and is recorded as `gate.send_failed`.
host-16 | CROSS-NOTION | medium | A sandbox whose host is opened again without it leaves an ended lend's clean-up owed for good: with no sandbox the Gate sees no clean-up done and the marker stays (it asks again at each tick). A lend is refused on such a machine, so no new one arises there.
host-18 | CONTRACT-GAP | medium | A login that renews itself (the mail design's gap mail-4) is built in Secret and in the Gate (`core/core-gate/src/effect/renewal.rs`); this host needed nothing new: the issuer's request leaves through the same port as the request it serves, so the opener's table must lead the issuer's name somewhere. Five tests here drive it against an issuer route of the loopback service (`tests/outside/renewal.rs`): a forced renewal leaves neither value in a row, in the body's answer or in a receipt; after a reopen the short-lived value is bought again; a failed renewal keeps the value that still works and the receipt says so; an effect that may not be repeated is told as it is; one declared safe to repeat is sent once more with the new value.
host-19 | SILENT | heavy | What a row that does not say `over_tls` sends leaves in the clear: for this machine's loopback only, unless the destination's row says `Reached::leaves_in_the_clear_beyond_this_machine` (default: no); otherwise the send ends failed before any connect and the why names both fields, and no look-up is made. The rule holds EVERY request for such a destination, with or without a placed login: the port cannot tell an issuer's request, whose body carries the kept value, from any other. A row that says `over_tls` never leaves in the clear: a certificate that is refused, a far side that speaks no TLS or closes in the handshake, and a deadline that runs out inside it all end the send as failed, and nothing is tried again.
host-24 | SILENT | medium | Whether a certificate is in its time is read from this machine's wall clock inside `rustls`, not from the clock handed in at open (a test sets that one to the year 1970). A machine whose clock is far off refuses every certificate, with the certificate's word.
host-25 | SILENT | medium | A root handed in at open (`Network::more_trusted_roots`) that is no certificate does not refuse the open: every send over TLS then fails with `outside.no_tls_session` and the number of the root. The host has no word of its own to refuse an open with.
host-26 | SILENT | medium | The bytes of a request sent over TLS pass through buffers of `rustls` that this host does not wipe: the head it writes and the answer it reads are wiped as before, the session's own copies are freed unwiped when the request ends.
host-27 | SILENT | light | Every request makes a new session with a whole handshake and a whole check (`Resumption::disabled`): nothing of one session is kept for the next, as the port keeps nothing between a send and its look-up. A pack that sends many requests to one real provider pays one handshake for each; what that costs is not measured.
host-28 | SILENT | light | An answer with no length ends, over TLS, where the far side closes its session; a connection cut without that close is "outcome unknown" like a body cut short, where a plain socket cannot tell the two apart.
host-29 | SILENT | light | The hello of every session names the destination in the clear (the server name a far side picks its certificate by), as every TLS client's does: who watches the wire learns which destination a vault's machine speaks to, and nothing of the request.
host-20 | SILENT | medium | A request whose own headers name, in any letter case, a header this port writes (`Host`, `Content-Length`, `Connection`, `Transfer-Encoding`, the act's id header) or the header its login is placed in is not sent: failed before any connect, the why names the header. The Gate refuses the login's header earlier, at the body's call; the port holds the same rule for whoever hands it a wire request.
host-21 | SILENT | medium | An answer whose head names a content coding other than `identity` is not read: it ends the send as "unknown", like a transfer coding. The port decodes nothing, and the broker strips a login from the bytes as they are; a coded answer could carry one past the strip.
host-22 | SILENT | light | The tests of what leaves the vault (`tests/outside/`) read an intent's row by the one strict reader of stored forms, and a row of the intents' table that does not read fails the test. A test whose promise is what the far side answered switches the normal Setting `gate.keep_what_was_sent` on by the Owner's own call of `setting.set`; every other test expects what the default leaves, the status alone. The test pack declares its table of request classes.
host-23 | SILENT | light | A look-up is the port's own second request (`GET <look-up path><id>`), and the Gate asks for it only when the request's operation declares `look_up: true` or the request is the Gate's own (`secret.use`): `tests/outside/looked_up.rs` drives a pack's send both ways against a far side that offers a look-up. A destination's row that offers one changes nothing for an operation that declares none.
