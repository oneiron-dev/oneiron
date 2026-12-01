# proofs-outside-service: notes of the build (builder p2-host-1, mail wave, Tue 1 Dec 2026)

Three numbers: `cargo check -p proofs-outside-service` after a warm one-line edit **0.14 s** | `cargo test -p proofs-outside-service` **0.44 s** | **472** lines of Rust (the second core wave: the service's TLS side; before it 0.10 s, 0.35 s and 302 lines).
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
   `Opening { network: Network { leads_to: [(name, Reached { address: service.address(), look_up: None, over_tls: false, leaves_in_the_clear_beyond_this_machine: false })].into(), deadline, largest_answer, more_trusted_roots: Vec::new() }, .. }`.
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
os-5 | SILENT | light | The TLS side has no test of its own in this crate: its doors are the five tests of `hosts/node/tests/outside/tls.rs` and one of `proofs/proofs-host/tests/set_up.rs`, which drive it with the base host as the client. The four tests here drive the plain side through a socket.
os-6 | SILENT | light | A throw-away authority's key and each certificate's key are made new for each test (`rcgen`, ECDSA P-256) and never written to disk; every authority bears the same name, so that a test can show a certificate of an authority that only bears the trusted one's name.
os-3 | ORDER | light | The layer is `proof`. `tools/lint_boundaries.py` already lets `proofs/` hold a socket and start a thread; since the TLS side it also lets a member under `proofs/` reach a network crate (`rustls`), as it lets the host.
