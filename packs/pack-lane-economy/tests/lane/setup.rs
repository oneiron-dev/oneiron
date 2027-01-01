use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_pack_api::{
    base::{Id, register::Name},
    decls::setting::Value,
    rows::scope::{Axis, Place},
};
use pack_lane_economy::{body, declaration, keys};
use proofs_host::{Build, SettingPlace, Vault};

pub fn installed() -> Vault {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v
}

pub fn project(at: Place) -> Id {
    let Axis::One(project) = at.project else { panic!("not a project {at:?}") };
    project
}

pub fn set(v: &mut Vault, at: Place, key: Name, value: Value) {
    let slot = SlotValue { key, place: SettingPlace::Project(project(at)), value };
    let answer = v.owner_answer(SET, &slot, at);
    v.done_or_confirmed(answer, &SET);
}

pub fn configure(v: &mut Vault, at: Place, allowance: i64, cap: i64, reserve: i64) {
    for (key, value) in [
        (keys::PERIOD, Value::Int(86_400)),
        (keys::ALLOWANCE, Value::Int(allowance)),
        (keys::RUNGS, Value::List(vec![Value::Int(1_000), Value::Int(4_000)])),
        (keys::PINNED, Value::Int(250)),
        (keys::FLOOR_ARMS, Value::Int(2)),
        (keys::SEAT_CAP, Value::Int(cap)),
        (keys::RESERVE, Value::Int(reserve)),
    ] {
        set(v, at, key, value);
    }
}
