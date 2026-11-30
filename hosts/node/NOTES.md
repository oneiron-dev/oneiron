# host-node: notes of the first run of the base host (builder b26-host-1, core wave, Tue 1 Dec 2026)

Three numbers: `cargo check -p host-node` after a warm one-line edit **0.20 s** | `cargo test -p host-node` **2.07 s** | **594** lines of Rust (314 without tests).
Measured with `tools/crate_seconds.sh host-node` (JOBS=4, on the shared build machine, other builders building beside it); the same edit costs `cargo check --workspace` 0.32 s.

What this crate is: the one program that carries calls to the Gate (the design, chapter 2, "Ports the core declares and works
without", and chapter 16). A library and one small program. `Host::open` opens a vault in a folder on disk through the Gate's
`open` with the Store's engine; `Host::call` carries a call in and its answer out; `Host::tick` ticks with the time the host
reads; `Host::receive` hands what the path holds for this machine to the Gate's `receive`; `Host::close` lets the two locks
go. `Host::run` is the one loop. `Host::answer_pairing` carries the one door of the Gate beside its entries that a machine needs to join. No server, no MCP, no command line beyond `host-node <data folder> <keys folder> <turns>`,
which the test of the second process needs: those are generated from the verbs' declarations. No rule of a notion is here:
the host has no word of its own, every refusal it gives back is the Gate's, Secret's, the Store's or Replica's.

Every value the engine reads from outside itself is a field of `Opening`, handed in at open: the two folders, the clock
(`outside::SystemClock`), the random numbers (`outside::OsRandom`), the path between machines (`outside::SharedPath` around a
driver), and the Gate's other ports as the Gate's own `Ports`. `src/outside.rs` is the only file of the workspace outside
Secret that reads a clock or a random number.

This run came before the mend of the Gate's entries (brief 22), of Secret's broker (brief 05) and of Replica's path port
(brief 16): the host is built on the four entries as the trial left them, and the six marks (`TRIAL[host-1]` to `TRIAL[host-6]`, the first six points below) say what each mend changes.

Where a stopwatch or a counter of the engine will hang in this crate (named, not built; the meter is a value handed in at
open beside the ports, and the host owns the stopwatch because nothing below it reads a clock):
- `Host::open`: seconds to open, and to make, a vault in a folder (the Gate's own figure of `open` is inside it);
- `Host::call`, `Host::tick`, `Host::receive`: seconds per entry as the host sees them, the Gate's seconds apart from the host's;
- `Host::run`: seconds asleep and seconds at work per turn, turns per wake, turns made because work was owed at once;
- `SharedPath::send` and `SharedPath::take`: units and bytes sent and taken per peer, sends refused;
- `OsRandom::draw` and `SystemClock::now`: draws and readings (counts only).

Tests (eight, `tests/host.rs`, all through the real Gate on a vault in a temporary folder):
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

host-1 | CONTRACT-GAP | medium | No outside port is handed in (`Opening::on_this_machine`, TRIAL[host-1]): the far side of a pack's declared outside request is Secret's broker (brief 05). The Gate itself reports a verb that needs a port as not available here. A test hands a port of its own in `Opening::ports`.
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
