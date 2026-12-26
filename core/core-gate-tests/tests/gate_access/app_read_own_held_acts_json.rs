//! A person reads their own waiting acts, in order and nobody else's, as the JSON of the form the verb names.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_decls::grant::powers;
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::checkin::OWN_HELD_ACTS;
use core_pack_api::forms::FormWalker;
use laboratory::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Reads the bytes as the type the core's walk registers for the verb's output form.
struct Json(Vec<u8>, Vec<Value>);

impl FormWalker for Json {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        if name.as_str() == "checkin.own_held_acts_seen" {
            let seen = serde_json::to_value(decode::<T>(&self.0)).unwrap();
            let back: T = serde_json::from_value(seen.clone()).unwrap();
            assert_eq!(encode(&back), self.0);
            self.1.push(seen);
        }
    }
    fn bytes(&mut self, _: Name) {}
}

fn own_held(lab: &mut Lab, who: Option<&Device>) -> Value {
    let mut json = Json(done(lab.call(who, OWN_HELD_ACTS, &())).0, Vec::new());
    core_gate_bodies::forms::all(&mut json);
    let [seen] = json.1.try_into().unwrap();
    seen
}

#[test]
fn walked_json_shows_only_the_callers_waiting_acts_in_order() {
    let mut lab = Lab::rooted();
    let own = [powers::WORK, powers::ERASE, powers::READ];
    let [x, y] = ["X", "Y"].map(|name| lab.let_in(name, &own));
    let mut held_erase = |who: &Device, text: &str| {
        let kind = core_memory::shapes::KIND_RECORD;
        let key = lab.keep(who, kind, text, world(text));
        let ask = held(lab.call_at(who, memory::ERASE, &key, world(text))).0;
        let act = core_gate::call::read_held(&lab.rows(), &ask).unwrap().0;
        let place = world(text);
        serde_json::json!({"verb": memory::ERASE, "place": place, "since": lab.clock, "ask": act.ask})
    };
    let first = held_erase(&x, "x first");
    held_erase(&y, "y only");
    let second = held_erase(&x, "x second");
    assert_eq!(
        own_held(&mut lab, Some(&x)),
        Value::Array(vec![first, second])
    );
    assert_eq!(own_held(&mut lab, OWNER), serde_json::json!([]));
}
