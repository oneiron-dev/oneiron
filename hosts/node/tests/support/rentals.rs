//! A provider is paid on one named line. Each change replaces the previous signed limit.
use crate::{laboratory::id, seats::place};
use core_base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_budget_presets::{policy, verbs::LIMITS_CHANGE};
use pack_gpu_jobs::{declaration::UNIT_OF_PAYER, forms::RentArgs, keys};
use proofs_host::{LineId, Vault, done};

pub fn account() -> Id {
    id("the account at the provider")
}

pub struct Cash {
    pub line: LineId,
    provider: Name,
    revision: u64,
    signed: Option<Id>,
}

impl Cash {
    pub fn open(vault: &mut Vault, provider: Name, cap: i64) -> Self {
        let line = crate::laboratory::rent::line(vault, place(), cap);
        Self {
            line,
            provider,
            revision: 0,
            signed: None,
        }
    }

    pub fn request(&self, order: Id, n: u16) -> RentArgs {
        RentArgs {
            order,
            n,
            provider: self.provider.clone(),
            account: account(),
            class: String::new(),
            region: String::new(),
        }
    }

    pub fn accounts(&self, vault: &mut Vault, accounts: &[Id]) {
        let line = Value::List(vec![Value::Text(self.line.0.to_hex())]);
        let named = accounts
            .iter()
            .map(|a| (format!("{}/{}", self.provider, a.to_hex()), line.clone()));
        vault.put_setting(keys::RENT_ACCOUNTS, Value::Map(named.collect()));
    }

    pub fn sign(&mut self, vault: &mut Vault, cap: u64) {
        let owner = vault.owner_person().0;
        let line = policy::LineKey {
            provider: self.provider.to_string(),
            payer: owner,
            class: policy::Class::Cash,
            unit: UNIT_OF_PAYER,
        };
        let limit = crate::limit::authority(line, place(), cap, id("the Owner's word"));
        let change = policy::Change {
            source: "rented cards".into(),
            place: place(),
            revision: self.revision + 1,
            replaces: self.signed,
            words: format!("up to {cap} for rented cards"),
            spoken_at: Moment(vault.now()),
            limits: vec![limit],
        };
        let answer = vault.owner_answer(LIMITS_CHANGE, &change, place());
        self.signed = Some(done(answer, &LIMITS_CHANGE).1.call.0);
        self.revision = change.revision;
    }
}
