//! Secret's pending deposits (card T27): a value is deposited in the keystore before the act that
//! puts it is committed, and stays marked pending until a committed custody record names it. At
//! `open` and at every `tick` the Gate has Secret settle them (`custody::sweep_deposits`): a deposit
//! a committed record names is kept, one that nothing names is dropped with its key. The sweep
//! writes no row: it costs the tick no step and leaves no receipt.

use crate::Gate;
use core_base::register::Refusal;
use core_rows::store::{RowKey, View};
use core_secret::custody::{DepositsSwept, TABLE_CUSTODY};

/// Settles this keystore's pending deposits against the committed custody rows, each read by key. A
/// row that is there and cannot be read stops the sweep with nothing dropped (Secret's rule).
// TRIAL[join-T27-open-acts]: no act names a deposit while it waits (a put carries its value and is never held, `gate.value_never_held`; nothing runs between two entries), so the set of open acts is empty. When `secret.put_args` carries a pending handle, a held put's handle and a handle the host was given and has not called with yet belong in it.
pub(crate) fn sweep(gate: &mut Gate) -> Result<DepositsSwept, Refusal> {
    if gate.keystore.pending_deposits().is_empty() {
        return Ok(DepositsSwept::default());
    }
    let waiting = gate.renewed.pending_deposits();
    let view = gate.store.snapshot();
    let record_of = |secret: &core_secret::SecretId| match view.get(&RowKey::by_id(TABLE_CUSTODY, secret.0)) {
        None => Ok(None),
        // TRIAL[join-b05-3]: the core's verbs still write a custody row in the positional form and Secret's one reader reads the stored form; a row is read in either, and one that reads in neither is Secret's refusal.
        Some(row) => match row.read::<core_secret::CustodyRecord>() {
            Some(record) => Ok(Some(record)),
            None => core_secret::custody::read_custody_record(&row.body).map(Some),
        },
    };
    core_secret::custody::sweep_deposits(&mut gate.keystore, &waiting, &record_of)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_body::part_b::secret::{PutArgs, PutDone};
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::tick::TickBudget;
    use crate::types::{ActHeader, CallAnswer, CallId, CallReq, CommitPlan, Origin, Ports, ReceiptEnd, Times};
    use crate::Gate;
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_decls::grant::Holder;
    use core_pack_api::ActInput;
    use core_rows::scope::Moment;
    use core_rows::store::{Batch, Draft, Expected};
    use core_secret::broker::{Binding, Destination, Placement};
    use core_secret::custody::KIND_CUSTODY_RECORD;

    fn at(ms: u64) -> Times {
        Times { recording: Moment(ms), authority: Moment(ms) }
    }

    /// Guards a committed secret being lost for good when its custody row cannot be read.
    #[test]
    fn an_unreadable_custody_row_stops_the_deposit_sweep_and_drops_nothing() {
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: core_secret::Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "owner".into(),
            times: at(1_000),
        })
        .expect("a vault of start A");
        let binding = Binding {
            account: Id::of(Purpose::new("test.gate.deposits"), &[b"an account"]),
            destination: Destination { host: "mail.example".into(), subdomains: false },
            purpose: crate::core_body::part_b::secret::USE,
        };
        let put = PutArgs { bindings: vec![binding], placement: Placement::BearerHeader, paid: false, value: b"a made-up value, never a real token".to_vec() };
        let call = CallId::of(&[b"put a secret"]);
        let presented = gate.present_signing_key(call, at(2_000)).expect("the Owner's key is on this machine");
        let input = ActInput { args: postcard::to_allocvec(&put).expect("the arguments encode"), ..ActInput::default() }.encode();
        let req = CallReq { call, verb: Name::new("secret.put"), input, presented, for_whom: None, place: crate::open::vault_place() };
        let CallAnswer::Done { output, .. } = gate.call(req, at(2_000)) else { panic!("the Owner puts a secret") };
        let _kept: PutDone = postcard::from_bytes(&output).expect("the put's answer decodes");
        let pending = gate.keystore.pending_deposits();
        assert_eq!(pending.len(), 1, "the put left its deposit pending");
        // The committed custody row is there but cannot be read, in either form.
        let key = RowKey::by_id(TABLE_CUSTODY, pending[0].secret.0);
        let row = gate.store.snapshot().get(&key).expect("the committed custody row");
        let owner = gate.folded.people.first_person().expect("the first person").0;
        let plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"make the custody row unreadable"]),
                verb: Name::new("test.set_up"),
                actor: Holder::person(owner),
                for_whom: Holder::person(owner),
                place: crate::open::vault_place(),
                under: Vec::new(),
                origin: Origin::Host,
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: Batch::new()
                .expect(key.clone(), Expected::Version(row.version()))
                .put(Draft::new(key, KIND_CUSTODY_RECORD, row.place, vec![0xff; 64])),
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        crate::commit::commit_at(&mut gate, plan, at(2_500)).expect("the custody row is made unreadable");
        let report = gate.tick(at(3_000), TickBudget::default());
        assert!(report.refused.iter().any(|r| r.word == core_secret::words::ROW_UNREADABLE), "the sweep stopped on the unreadable row: {:?}", report.refused);
        assert_eq!(gate.keystore.pending_deposits(), pending, "nothing was dropped: the deposit is still pending");
    }
}
