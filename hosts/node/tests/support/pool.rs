//! A provider with two card prices and one owner-funded credit line.
//! The carrier needs both its own grant and the owner's signed spending limit.
#[path = "limit.rs"]
mod limit;
#[path = "fleet/sample.rs"]
mod sample;

use core_gate::{meter::Stage, types::Times};
use core_grant::Reach;
use core_line::{Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_vault::log::log_place;
use pack_budget_presets::{policy, verbs::LIMITS_CHANGE};
use pack_gpu_jobs::fleet::{
    self,
    admission::Generation,
    pool::{self, Account, Cash, Ended, Ending, Period, Reading},
};
use proofs_host::{Build, Vault, done};
pub use sample::stamp;
use std::collections::BTreeMap;

pub const MINUTE: u64 = 60_000;
// 19:40 in Japan, twenty minutes before the evening window.
pub const DAWN: u64 = 1_000_000 * MINUTE;
pub const BIG: Name = Name::new("big");
pub const SMALL: Name = Name::new("small");
pub const FIRST_BOOT: Generation = Generation {
    membership: 1,
    boot: 1,
};
const UNIT: Name = Name::new("unit");

pub(super) fn vault(extend: impl FnOnce(Build) -> Build) -> Vault {
    let budget = Build::default().with_pack(
        pack_budget_presets::declaration(),
        pack_budget_presets::BudgetBody::new(),
    );
    let build = extend(budget).with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body());
    let packs = build.compiled.clone();
    let mut vault = Vault::open(build);
    vault.machine.at(DAWN - 30 * MINUTE);
    for pack in &packs {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    vault
}

pub fn account(name: &str) -> Account {
    Account {
        provider: "prov".into(),
        name: name.into(),
    }
}

pub fn day(n: u64) -> Period {
    let from = DAWN - 60 * MINUTE + n * 1440 * MINUTE;
    Period {
        from: Moment(from),
        until: Moment(from + 1440 * MINUTE),
    }
}

pub fn grant(name: &str, granted: u64, balance: u64) -> Reading {
    Reading {
        account: account(name),
        at: Moment(0),
        period: day(0),
        unit: UNIT,
        granted,
        balance,
        slots: 2,
        cash: Cash::Impossible,
        runtimes: vec![],
        letting_go: vec![],
        ended: vec![],
    }
}

pub(super) fn ended(mut reading: Reading, key: &str, at: u64, why: Ending) -> Reading {
    reading.ended.push(Ended {
        key: key.into(),
        at: Moment(at),
        why,
    });
    reading
}

pub fn allow(v: &mut Vault, line: Id, accounts: &[&str]) {
    let line = Value::List(vec![Value::Text(line.to_hex())]);
    let accounts = accounts
        .iter()
        .map(|name| (account(name).text(), line.clone()))
        .collect();
    v.put_setting(pool::ACCOUNTS, Value::Map(accounts));
}

pub fn configure(v: &mut Vault, place: Place, accounts: &[&str], extra: &[Name]) -> Id {
    let owner = v.owner_person();
    let unit = Unit::new(UnitClass::Credit, UNIT);
    let line = v.open_line_with_cap(owner, unit, place, 1_000_000).0;
    allow(v, line, accounts);
    let rates =
        [("prov/big", 3), ("prov/small", 1)].map(|(key, value)| (key.into(), Value::Int(value)));
    v.put_setting(pool::RATES, Value::Map(BTreeMap::from(rates)));
    let me = v.this_machine();
    let mut powers = vec![
        fleet::REPORT,
        pool::READ,
        pool::ASK,
        pool::REPORT,
        pool::CLAIM,
        pool::TOLD,
        pool::SETTLED,
    ];
    powers.extend_from_slice(extra);
    v.give_with_line_maxima(
        me,
        None,
        &powers,
        Reach::Vault,
        BTreeMap::from([(line, 1_000_000)]),
    );
    v.put_setting(pool::CARRIER, Value::Text(me.id.to_hex()));
    line
}

pub fn enrol(v: &mut Vault, generation: Generation) {
    let sample = sample::idle(stamp(v, generation, 1), vec![]);
    done(
        v.as_the_machine(fleet::REPORT, &sample, log_place()),
        &fleet::REPORT,
    );
    for _ in 0..3 {
        v.tick_after(31_000);
    }
}

pub fn sign(v: &mut Vault, place: Place, account: Option<&str>, today: Option<u64>) {
    let owner = v.owner_person().0;
    let line = policy::LineKey {
        provider: "prov".into(),
        payer: owner,
        class: policy::Class::Credit,
        unit: UNIT,
    };
    let permission = Id::of(Purpose::new("test.fleet_pool"), &[b"permission"]);
    let mut limit = limit::authority(line, place, 100_000, permission);
    limit.scope.account = account.map(str::to_owned);
    limit.windows = today
        .into_iter()
        .map(|cap| policy::Window {
            label: "the first day".into(),
            from: day(0).from,
            until: day(0).until,
            cap,
        })
        .collect();
    limit.until = if today.is_some() {
        day(1).until
    } else {
        Moment(DAWN + 48 * 60 * MINUTE)
    };
    let change = policy::Change {
        source: "pool".into(),
        place,
        revision: 1,
        replaces: None,
        words: "The pool may spend the grant".into(),
        spoken_at: Moment(v.now()),
        limits: vec![limit],
    };
    let answer = v.owner_answer(LIMITS_CHANGE, &change, place);
    v.done_or_confirmed(answer, &LIMITS_CHANGE);
}

pub fn metered(v: &mut Vault, key: Id) -> (Stage, u64, u64) {
    let now = Moment(v.now());
    let times = Times {
        recording: now,
        authority: now,
    };
    let reading = v
        .host()
        .gate()
        .read_metered(key, times)
        .unwrap()
        .expect("a hold");
    (reading.stage, reading.hold.amount, reading.hold.charged)
}
