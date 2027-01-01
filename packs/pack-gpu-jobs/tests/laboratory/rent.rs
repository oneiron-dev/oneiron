//! A stand-in account can use several cash lines. Only the order’s own line may fund its rent.
use super::{RATE, Rented, STAND_IN, Scope, bytes, frame};
use core_pack_api::{ActInput, base::fingerprint::Id, decls::setting::Value, rows::scope::Place};
use pack_gpu_jobs::{
    declaration::UNIT_OF_PAYER,
    forms::{BoxQuote, RentArgs, RentState},
    keys, verbs,
};
use proofs_host::{LineId, Unit, UnitClass, Vault};

pub fn line(v: &mut Vault, at: Place, cap: i64) -> LineId {
    let payer = v.owner_person();
    v.open_line_with_cap(payer, Unit::new(UnitClass::Cash, UNIT_OF_PAYER), at, cap)
}

pub fn accounts(v: &mut Vault, lines: &[LineId], accounts: &[Id]) {
    let lines = Value::List(
        lines
            .iter()
            .map(|line| Value::Text(line.0.to_hex()))
            .collect(),
    );
    let entry = |account: &Id| (format!("{STAND_IN}/{}", account.to_hex()), lines.clone());
    v.put_setting(
        keys::RENT_ACCOUNTS,
        Value::Map(accounts.iter().map(entry).collect()),
    );
}

pub fn first(order: Id, account: Id, class: &str, region: &str) -> RentArgs {
    RentArgs {
        order,
        n: 1,
        provider: STAND_IN,
        account,
        class: class.into(),
        region: region.into(),
    }
}

pub fn payment(args: &RentArgs, line: LineId, amount: u64) -> ActInput {
    ActInput {
        payer: Some(line.0),
        amount: Some(amount),
        ..frame(bytes(args))
    }
}

pub fn at_quote(
    v: &mut Vault,
    at: Place,
    args: &RentArgs,
    line: LineId,
) -> core_gate::types::CallAnswer {
    let quote: BoxQuote = v.owner(verbs::BOX_QUOTE, args, at);
    v.owner_frame(verbs::BOX_RENT, payment(args, line, quote.amount), at)
}

impl Scope {
    pub fn rental<T>(&self, f: impl FnOnce(&mut Rented) -> T) -> T {
        let mut known = self.known();
        assert_eq!(known.boxes.len(), 1);
        f(known.boxes.values_mut().next().unwrap())
    }
}

pub fn up(resource: &str, machine: Option<Id>) -> RentState {
    RentState::Up {
        resource: resource.into(),
        rate: RATE,
        machine,
    }
}
