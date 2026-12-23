//! The pack in a real, rooted vault on disk through the base host's Gate (the set-up of
//! `proofs-host`): ONE test binary. Every row is written through a verb; no test gives a Grant or
//! lifts a hold by hand.

mod fixtures;
mod gate;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_b::line as line_verbs;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{Source, TABLE_RECORD};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use pack_critic_review::forms::{CriticAsked, ReviewArgs, ReviewStarted};
use pack_critic_review::{body, declaration, others, verbs};
use proofs_host::{Build, Vault, decode, done};
use core_gate::CallAnswer;
use serde::Serialize;

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("critic.tests"), &[b"home"]))
}

pub fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// A vault with the fixture pack for `dispatch`, the landed pack `tasks` and this one, each installed with the
/// core's verb and a tick.
pub fn open() -> Vault {
    let mut vault = Vault::open(
        Build::default()
            .with_pack(fixtures::dispatch(), fixtures::DispatchBody::new())
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(declaration(), body()),
    );
    vault.install(&fixtures::dispatch());
    vault.install(&pack_tasks::declaration());
    vault.install(&declaration());
    vault
}

/// A piece of finished work: a record of Memory's, put by the Owner at home with the core's verb.
pub fn put_work(vault: &mut Vault, text: &str) -> RowKey {
    let args = PutRecordInput {
        kind: TABLE_RECORD,
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: vec![],
        origin: format!("critic-test-work-{}", text.len()).into_bytes(),
        occurred: None,
    };
    let frame = ActInput { place: Some(home()), args: encode(&args), ..ActInput::default() };
    decode(&done(vault.owner_frame(PUT_RECORD, frame, home()), &PUT_RECORD).0)
}

/// The Owner's line in the unit a critic's calls are counted in, at home.
pub fn open_line(vault: &mut Vault) -> Id {
    let payer = vault.owner_person();
    let spec = LineSpec { payer: payer.0, unit: Unit::new(UnitClass::Credit, others::UNIT_MICRO_USD), place: home(), issuer: None };
    let line: LineId = vault.owner(line_verbs::OPEN, &spec, vault_place());
    line.0
}

/// A task of one line, made by the Owner at home through the real pack's `tasks.create`.
pub fn create_task(vault: &mut Vault, line: &str) -> Id {
    let created: pack_tasks::forms::Created = vault.owner(pack_tasks::verbs::CREATE, &pack_tasks::forms::CreateArgs { open_to_take: Some(true), ..pack_tasks::forms::CreateArgs::line(line) }, home());
    created.task
}

pub fn three_critics() -> Vec<CriticAsked> {
    ["correctness", "scope", "groundedness"]
        .into_iter()
        .enumerate()
        .map(|(n, lens)| CriticAsked { definition: Id::of(Purpose::new("critic.tests"), &[b"definition", &[n as u8]]), lens: lens.into(), hard_check: false })
        .collect()
}

/// `critic.review.run` by the Owner at the reviewed row's place, quoting `amount` on `payer`.
pub fn run_review(vault: &mut Vault, subject: &RowKey, payer: Id, amount: u64) -> CallAnswer {
    run_review_of(vault, subject, three_critics(), payer, amount)
}

pub fn run_review_of(vault: &mut Vault, subject: &RowKey, critics: Vec<CriticAsked>, payer: Id, amount: u64) -> CallAnswer {
    let args = ReviewArgs { subject: subject.clone(), critics, prompt: "prompt-artifact-0001".into() };
    let frame = ActInput { place: Some(home()), payer: Some(payer), amount: Some(amount), args: encode(&args), ..ActInput::default() };
    vault.owner_frame(verbs::REVIEW_RUN, frame, home())
}

pub fn review(vault: &mut Vault, subject: &RowKey) -> ReviewStarted {
    let line = open_line(vault);
    decode(&done(run_review(vault, subject, line, 1_000), &verbs::REVIEW_RUN).0)
}

pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// How many stored rows one table holds, read after a close; the vault is opened again.
pub fn rows_in(vault: &mut Vault, table: &Name) -> usize {
    let count = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).count();
    vault.reopen();
    count
}

/// The tables whose stored rows hold `value`, read after a close; the vault is opened again.
pub fn tables_holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let tables = vault.tables_holding(value);
    vault.reopen();
    tables
}
