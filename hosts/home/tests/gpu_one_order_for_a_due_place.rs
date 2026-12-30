//! A due wake of a lead becomes ONE open order, bound to what the carrier read: the control, the clock's deadline and
//! the due token. It claims no wake; a changed control or deadline replaces it while nothing ran, a cancel stands, and
//! no other member of the place sees it.
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::decls::grant::pack_holder;
use pack_talk::forms::WakeArgs;
use pack_talk::placed::{GuardedWake, encode_read_args};
use proofs_host::program::{Home, Seat, read, text, with};
use proofs_host::seats::{id, raw};
use proofs_host::shows;
use serde_json::{Value, json};

const ENTRY: &str = "orchid-2";
const PLACE: &str = "gpu.order.place_bound";

struct Rig {
    home: Home,
    lead: Seat,
    carrier: Seat,
    room: Value,
}

fn rig() -> Rig {
    let home = Home::with(&["gpu", "talk", "notes"]);
    home.never_ask();
    let [lead, carrier] = ["lead", "carrier"].map(|label| home.seat(label));
    home.member(&lead);
    let room = home.room(&[&lead, &carrier]);
    let own = "gpu.order.place_bound talk.wake.read talk.wake.take memory.read";
    let authority = home.grant_of(&carrier, own, json!({}));
    let jobs = pack_holder(&pack_gpu_jobs::PACK);
    home.give(json!(jobs), &["talk.wake.read", "memory.read"]);
    let spec = raw(&(ENTRY, "a".repeat(40), "b".repeat(64), id("epoch")));
    let request = json!({"threads": 2, "memory_mib": 256, "disk_mib": 64, "devices": [], "tools": [{"name": "resident-kit", "version": ENTRY}], "whole_machine": false});
    let pin = json!({"spec": hex::decode_vec(&spec), "scope_form": "gpu.resident", "args": [], "request": request, "network": "none", "require": [], "outputs": [], "retry_safe": false, "resumable": false});
    let workload = home.owner("gpu.workload.pin", pin)["workload"].take();
    let placement = json!({"room": {"Text": room}, "lead": {"Text": lead.id}, "carrier": {"Text": carrier.id}, "workload": {"Text": workload}, "authority": {"Text": authority}});
    let world = text(&home.place["world"]);
    home.set(
        "talk.wake.placement",
        json!({"Map": {(world): {"Map": placement}}}),
    );
    let rig = Rig {
        home,
        lead,
        carrier,
        room,
    };
    rig.deadline(37);
    rig.home.wakes("resumed");
    let words = "a timer that is due";
    rig.home.note("observation", "timer 0", words, &["wake"]);
    rig
}

impl Rig {
    fn deadline(&self, seconds: u64) {
        let clock =
            json!({"gap_s": {"Int": 2}, "per_hour": {"Int": 4}, "deadline_s": {"Int": seconds}});
        let clocks = json!({"Map": {(text(&self.home.place["world"])): {"Map": clock}}});
        self.home.set("talk.wake.clock", clocks);
    }

    /// The carrier's guarded read of the due wake.
    fn read(&self) -> GuardedWake {
        let (room, lead, page) = (read(&self.room), read(&self.lead.id), None);
        let expect_entry = None;
        let args = encode_read_args(&WakeArgs {
            room,
            lead,
            page,
            expect_entry,
            filter: None,
        });
        let ask = json!({"verb": "talk.wake.read", "place": self.home.place, "args_raw": hex::encode(&args)});
        let answer = self.home.tell_as(&self.carrier, ask);
        let bytes = hex::decode_vec(text(&answer["result"]["output_raw"]));
        proofs_host::decode(&bytes.unwrap())
    }

    fn wake(&self, seen: &GuardedWake) -> Value {
        let clock = seen.line.clock.as_ref().unwrap();
        json!({"wake": {"room": seen.binding.room, "lead": seen.binding.lead, "revision": seen.revision, "control": clock.stop_revision, "prior": seen.line.takes, "token": clock.due_token, "entry": ENTRY, "workload": seen.binding.workload}})
    }

    /// The order that stands for what was read, and its state.
    fn open(&self, seen: &GuardedWake) -> (Id, Value) {
        let home = &self.home;
        let placed = home.by(&self.carrier, PLACE, self.wake(seen));
        (read(&placed["order"]), placed["state"].clone())
    }

    fn refused(&self, args: Value) -> String {
        self.home.refused(&self.carrier, PLACE, args)
    }

    fn state(&self, order: Id) -> Value {
        self.home.owner("gpu.order.read", json!({"order": order}))["state"]["state"].take()
    }

    fn controlled_again(&self) {
        self.home.wakes("paused");
        self.home.wakes("resumed");
    }
}

#[test]
fn changed_control_replaces_only_an_unused_plan() {
    let r = rig();
    let before = r.read();
    let (old, _) = r.open(&before);
    r.controlled_again();
    let after = r.read();
    assert_eq!(before.line.takes, after.line.takes);
    r.refused(r.wake(&before));
    let (new, state) = r.open(&after);
    assert!(old != new && state["Open"].is_object(), "{state}");
    assert!(r.state(old)["GivenUp"].is_object());
    assert_eq!(r.open(&after).0, new);
    r.home.wakes("paused");
    r.refused(r.wake(&after));
}

#[test]
fn two_due_reads_one_open_order() {
    let mut r = rig();
    let (first, second) = (r.read(), r.read());
    assert!(first.admitted && first.active.is_none());
    for (field, value) in [
        ("entry", json!("different")),
        ("prior", json!(17)),
        ("path", json!("/x")),
    ] {
        let mut wrong = r.wake(&first);
        wrong["wake"][field] = value;
        r.refused(wrong);
    }
    let (order, _) = r.open(&first);
    r.home.restart();
    assert_eq!(r.open(&second).0, order);
    let row = json!({"cutoff_ms": 37_000, "wait": "Open", "wishes": {"role": "agents"}, "request": {"threads": 2}});
    shows!(r.home.owner("gpu.order.read", json!({"order": order})), {"row": row, "placements": []});
    // A newer due token of the same control is the same order.
    let (words, entry) = ("another timer that is due", format!("wake-entry:{ENTRY}"));
    r.home
        .note("observation", "later 0", words, &["wake", &entry]);
    let newer = r.read();
    assert_ne!(first.line.clock, newer.line.clock);
    r.refused(r.wake(&first));
    assert_eq!(r.open(&newer).0, order);
    shows!(r.home.owner("gpu.order.list", Value::Null), [{"order": order}]);
    assert_eq!(r.read().line.takes, first.line.takes);
}

#[test]
fn cancelled_unused_wake_order_allows_replacement_and_blocks_member_cancel() {
    let r = rig();
    let first = r.read();
    let (order, _) = r.open(&first);
    let named = json!({"order": order});
    let cancel = with(&named, json!({"why": "gpu.stopped", "key": null}));
    let output = with(&named, json!({"n": 1, "name": null, "from": 0, "len": 0}));
    let member = r.home.seat("member");
    r.home.member(&member);
    r.home.refused_each(
        &member,
        json!([
            ["gpu.order.cancel", cancel, "gpu.no_such_order"],
            ["gpu.order.read", named, "gpu.no_such_order"],
            ["gpu.output.read", output, "gpu.no_such_order"]
        ]),
    );
    assert_eq!(r.home.by(&member, "gpu.order.list", Value::Null), json!([]));
    shows!(r.home.by(&r.lead, "gpu.order.read", named), {"order": order});
    shows!(r.home.by(&r.lead, "gpu.order.list", Value::Null), [{"order": order}]);

    r.home.owner("gpu.order.cancel", cancel);
    assert_eq!(r.open(&first), (order, json!("Cancelled")));
    r.controlled_again();
    let after = r.read();
    assert_eq!(after.line.takes, first.line.takes);
    let (next, state) = r.open(&after);
    assert!(next != order && state["Open"].is_object(), "{state}");
    assert_eq!(r.state(order), "Cancelled");
}

#[test]
fn updated_wake_clock_deadline_supersedes_unused_wake_order() {
    let r = rig();
    let first = r.read();
    let (old, _) = r.open(&first);
    r.deadline(60);
    let after = r.read();
    assert_eq!(after.revision, first.revision);
    assert_eq!(after.line.takes, first.line.takes);
    r.home.owner("gpu.loop.place", Value::Null);
    let stale = r.home.owner("gpu.order.read", json!({"order": old}));
    let blocked = json!([{"word": "gpu.invalid_binding"}]);
    shows!(stale, {"placements": [], "state": {"state": {"Open": {"blocked": blocked}}}});
    let (new, _) = r.open(&after);
    assert_ne!(new, old);
    shows!(r.state(old), {"GivenUp": {"why": "gpu.invalid_binding"}});
    let order = r.home.owner("gpu.order.read", json!({"order": new}));
    shows!(order, {"row": {"cutoff_ms": 60_000}});
}
