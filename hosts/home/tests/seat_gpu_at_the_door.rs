//! A pack the program links is inert until the Owner installs it; a seat then finds its keyed order again after a
//! restart, by the key alone.
use proofs_host::program::Home;
use proofs_host::{refuses, shows};
use serde_json::{Value, json};

#[test]
fn inert_link_and_forms() {
    let mut home = Home::with(&[]);
    let linked = home.ask("linked", json!({}))["result"].to_string();
    let verbs = [
        ("gpu", "gpu.order.list"),
        ("budget", "budget.limits.read"),
        ("library", "library.plan.read"),
        ("dispatch", "dispatch.wake"),
        ("fold", "fold.read"),
    ];
    for (pack, verb) in verbs {
        assert!(linked.contains(&format!("\"name\":\"{pack}\"")), "{pack}");
        refuses!(home.owner_refused(verb, Value::Null) => "gate.no_such_verb");
    }
    home.stop();
    for (key, row) in home.machine.stored_rows() {
        let names = format!("{} {}", key.table, row.kind);
        let of_a_pack = |(pack, _): &(&str, &str)| names.contains(&format!("{pack}."));
        assert!(!verbs.iter().any(of_a_pack), "{names}");
    }
    // Installed, the budget's own entry is still the core's to call.
    let home = Home::with(&["budget"]);
    let told = home.ask("call", json!({"verb": "budget.tell", "args_raw": ""}));
    shows!(told, {"error": {"data": {"word": "gate.no_such_verb", "why": "budget.tell is an entry only the core calls"}}});
}

#[test]
fn keyed_seat_round_trip() {
    let mut home = Home::with(&["gpu"]);
    let seat = home.seat("orderer");
    home.member(&seat);
    let request = json!({"threads": 1, "memory_mib": 16, "disk_mib": 0, "devices": [], "tools": [], "whole_machine": false});
    let pin = json!({"spec": [1], "scope_form": "cpu", "args": [], "request": request, "network": "none", "require": [], "outputs": [], "retry_safe": false, "resumable": false});
    let workload = home.by(&seat, "gpu.workload.pin", pin)["workload"].take();
    let key = json!([1, 2, 3]);
    let place = json!({"workload": workload, "request": null, "cutoff_ms": null, "limits": {"machines": [], "devices": [], "caps": []}, "wishes": {"machine": null, "warm": [], "role": ""},
        "class": "Normal", "wait": "Open", "retry_on": [], "rent_from": null, "after": null, "output_to": null, "key": key});
    home.by(&seat, "gpu.order.place", place.clone());
    home.restart();
    let found = home.by(&seat, "gpu.order.by_key", key);
    shows!(found, {"row": {"workload": workload, "request": request}, "cancelled": null});
    let order = &found["order"];
    assert_eq!(&home.by(&seat, "gpu.order.place", place)["order"], order);
    shows!(home.by(&seat, "gpu.order.list", Value::Null), [{"order": order}]);
    let cancel = json!({"order": order, "why": "gpu.stopped", "key": null});
    home.by(&seat, "gpu.order.cancel", cancel);
    let closed = home.by(&seat, "gpu.order.read", json!({"order": order}));
    shows!(closed, {"state": {"state": "Cancelled"}, "cancelled": {"why": "gpu.stopped"}, "placements": [], "attempts": []});
    assert_eq!(home.setting("gpu.machine.execution"), "off");
}
