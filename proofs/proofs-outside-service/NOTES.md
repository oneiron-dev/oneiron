# proofs-outside-service: notes of the build (builder p2-host-1, mail wave, Tue 1 Dec 2026)

Three numbers: `cargo check -p proofs-outside-service` after a warm one-line edit **0.24 s** | `cargo test -p proofs-outside-service` **0.66 s** | **626** lines of Rust (the second core wave, after the stop's wording was made exact, note os-9: no code changed, 8 tests, 1 more; measured with `JOBS=5` at a load average of 44 to 62 on the builders' host. Before it 0.23 s, 0.72 s and 591 lines, after the doc line of the stop, note os-9: no code changed, 7 tests; measured with `JOBS=5` at a load average of 31 on the builders' host. Before it 0.18 s, 1.50 s and 589 lines, after the mend of the stop's second reading, note os-7: 7 tests, two of them over TLS; measured at a load average of 22 on the builders' host. Before that mend 0.15 s, 0.52 s and 560 lines, after the mend of the TLS side's second reading: 6 tests; with the TLS side alone 0.14 s, 0.44 s and 472 lines; before it 0.10 s, 0.35 s and 302 lines).
Measured with `JOBS=5 tools/crate_seconds.sh proofs-outside-service` on the builders' host, other builders building beside it.

What this crate is: test equipment. A deterministic HTTP/1.1 service on this machine's loopback that stands for the far
side of a request that leaves a vault through the base host's outside port. It names no crate of the workspace and is
a dev-dependency only; for its TLS side it names two outside crates, `rustls` (the service's end of a session) and
`rcgen` (a throw-away authority and its certificates, made at test time and kept in memory alone). It stands for no old code. One thread, one request per connection, no clock and no
sleep: where it waits, it waits for the client's side of the connection to close.

How a pack's test uses it (the routes of a provider's wire are the pack's own, in the pack's tests):
1. `proofs-outside-service = { workspace = true }` under `[dev-dependencies]`, beside `host-node`.
2. Write the provider's routes as values: `Route::new("POST", "/messages/send", |seen| Answer::new(200, body))`. A path
   ending in `*` is a prefix; the query is not part of the match; the first route that fits answers; none: 404.
3. A route's function may capture the test's own state (an `Arc<Mutex<..>>`): what the far side "has" after a request.
4. `let service = Service::start(routes);` listens on a loopback port the system picks.
5. Hand the host the address under the destination's name:
   `Opening { network: Network { leads_to: [(name, Reached { address: service.address().into(), look_up: None, over_tls: false, leaves_in_the_clear_beyond_this_machine: false })].into(), deadline, largest_answer, more_trusted_roots: Vec::new(), resolver: Resolver::Fixed(Default::default()) }, .. }`.
   A destination whose name is resolved when a request leaves: `address: Address::ResolvedAtPort(service.address().port())` with
   `resolver: Resolver::Fixed([(name, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])].into())`; such a row says `over_tls` or the long word.
6. Drive the vault by `Host::open`, `call`, `tick` only; nothing of the pack talks to the service directly.
7. Read what arrived with `service.seen()`: each request's method, path with its query, headers (`seen.header("authorization")`) and body, in the order taken.
8. To fail: `service.set(Mode::NeverAnswer)` (taken, recorded, no route runs, never answered), `service.set(Mode::AnswerTooLate)`
   (the route runs, the answer is written after the client gave up), `service.set_for_next(mode)` for the next request alone,
   `service.refuse_connections()` (nobody listens any more). The client's deadline is the host's (`Network::deadline`): keep it short in a test.
9. To be a far side that breaks the rules of an answer, let a route answer `Answer::as_written(bytes)`: the bytes are written as they are, head and all, and the connection is closed (a length that is not the body's, a transfer coding, no length, a body cut short).
10. Count requests, never time: "exactly one send" is `service.seen().len() == 1` after a reopen and a tick.
11. The service and every login in a test are made up; no request goes to any other machine.
12. Over TLS: `let authority = Authority::new(); let service = Service::start_over_tls(routes, authority.certificate_for(name));`
    and hand the host `authority.root()` in `Network::more_trusted_roots` with a row that says `over_tls` (`proofs-host`:
    `Build::reaching_over_tls`). A far side the host must refuse: `certificate_for("other.example")`,
    `expired_certificate_for(name)`, or a certificate of another `Authority::new()`.
    `service.heard_without_a_session()` gives the raw bytes of each connection whose handshake did not end well (it waits
    until the service let that connection go); `Mode::CloseInTheHandshake` closes after the client's first bytes.
13. A test of "a refused connection" leads its destination to `an_address_that_refuses()`, not to a service it stopped.

Tests (four, `tests/service.rs`, each a door of the service through a plain socket): a route answers and every request is
recorded; a service told to refuse refuses the connection; a request taken and never answered is recorded and no route
runs; an answer written too late ran its route and the client reads nothing.

Where a meter would hang (not built): `serve`, the one place a request is taken: requests taken per route and per mode.

os-1 | CONTRACT-GAP | medium | One request per connection and one connection at a time: a request that is held (`NeverAnswer`, `AnswerTooLate`) holds every later one until its client gives up. That is what makes the order of `seen()` certain; a test of two requests in flight at once needs a second service.
os-2 | SILENT | light | The service reads a body by `Content-Length` only, and answers with a status, a length and `Connection: close` (or with the bytes of `Answer::as_written` as they are); it sends no other header. A provider's wire that needs an answer header (a content type, a retry hint) needs `Answer` to carry headers.
os-4 | SILENT | medium | `refuse_connections` frees the port, and the system may hand it to another test's service before a test connects to it: the request then reaches that service (seen in the host's tests, once from each side in about 140 runs). `an_address_that_refuses()` is port 1 of the loopback, below the ports the system hands out.
os-5 | SILENT | light | The TLS side has two tests of its own in this crate, with a client's side of a session made by `rustls` in the test: a stop while a client is connected, and the handshake's mode. Its other doors are the tests of `hosts/node/tests/outside/tls.rs` and `named.rs` and one of `proofs/proofs-host/tests/set_up.rs`, which drive it with the base host as the client. Four tests here drive the plain side through a socket.
os-6 | SILENT | light | A throw-away authority's key and each certificate's key are made new for each test (`rcgen`, ECDSA P-256) and never written to disk; every authority bears the same name, so that a test can show a certificate of an authority that only bears the trusted one's name.
os-3 | ORDER | light | The layer is `proof`. `tools/lint_boundaries.py` already lets `proofs/` hold a socket and start a thread; since the TLS side it also lets a member under `proofs/` reach a network crate (`rustls`), as it lets the host.
os-7 | SILENT | medium | Stopping waits for no client: the service's thread keeps a second handle of the connection it took, a stop shuts that connection down, and the handle is let go after each connection (a handle kept longer would hold the connection open towards the client after the service closed its own); a connection the thread takes after the stop began, the stop's own wake or a client that waited behind the one being served, is let go before the thread ends. Before this a stop, and so the drop of a `Service` at the end of a test, hung for as long as a client stayed connected and silent.
os-8 | SILENT | light | `Mode::CloseInTheHandshake` set for the next one alone is spent by the next handshake; a request of a session that was already made does not spend it. `refuse_connections` is proved by the thread's end (a route that nobody asks keeps one end of a channel, and the test sees it dropped when the call returns) and by what was seen staying readable; the refused connection itself is proved at `an_address_that_refuses()`, never at the freed port (os-4).
os-9 | SILENT | light | Stopping waits for a route that runs (the second reading of the port in the second core wave, a LOW line): a route is called on the service's own thread, and a stop joins that thread, so a stop shuts down at its start ONLY the one connection being served (the socket of the route that runs: its client reads the close while the route still runs) and returns only after the route has returned. A client that waits behind that one, connected and not yet taken, is NOT closed at the start: the service's thread still holds the listener, and that client reads its close when the stop returns (the thread takes it and lets it go as it ends). `tests/service.rs` holds both halves with a route held on a channel. A route that waits for a word of its client holds the stop for as long; no route of the workspace does. The doc line of `Service::refuse_connections` says so; the code is as it was.
