//! Secret's pending deposits (card T27): a value is deposited in the keystore before the act that
//! puts it is committed, and stays marked pending until a committed custody record names it. At
//! `open` and at every `tick` the Gate has Secret settle them (`custody::sweep_deposits`): a deposit
//! a committed record names is kept, one that nothing names is dropped with its key. The sweep
//! writes no row: it costs the tick no step and leaves no receipt.

use crate::Gate;
use crate::call::{HeldAct, hands};
use crate::kinds::TABLE_HELD;
use core_base::register::Refusal;
use core_rows::store::{RowKey, View};
use core_secret::custody::{DepositsSwept, TABLE_CUSTODY};

/// Settles this keystore's pending deposits against the committed custody rows, each read by key,
/// while protecting every deposit named by a held `secret.put` or `secret.rotate` act in
/// [`TABLE_HELD`] or an in-flight renewal. A custody row or held row that is there and cannot be
/// read stops the sweep with nothing dropped (Secret's rule).
pub(crate) fn sweep(gate: &mut Gate) -> Result<DepositsSwept, Refusal> {
    if gate.keystore.pending_deposits().is_empty() {
        return Ok(DepositsSwept::default());
    }
    let mut waiting = gate.renewed.pending_deposits();
    let view = gate.store.snapshot();
    for (_, row) in view.scan(&TABLE_HELD, &[]) {
        let Some(act) = row.read::<HeldAct>() else {
            return Err(Refusal::new(
                core_secret::words::ROW_UNREADABLE,
                "a held row cannot be read; pending deposit sweep stopped with nothing dropped",
            ));
        };
        if let Some(pending) = hands::deposit_named_by(&act.verb, &act.input) {
            waiting.insert(pending);
        }
    }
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

    #[test]
    fn held_secret_put_and_rotate_deposits_survive_sweep_and_unreadable_held_fails_closed() {
        use crate::call::{FrozenActor, FrozenOrigin, held_key};
        use crate::core_body::part_b::secret::{
            PUT, PutDepositedArgs, ROTATE, RotateDepositedArgs, USE,
        };
        use crate::kinds::KIND_HELD;
        use crate::types::HeldId;
        use core_checkin::AskId;
        use core_secret::{SecretId, SecretValue};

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
        let owner = gate
            .folded
            .people
            .first_person()
            .expect("the first person")
            .0;
        let place = crate::open::vault_place();
        let binding = Binding {
            account: Id::of(Purpose::new("test.gate.deposits"), &[b"held account"]),
            destination: Destination {
                host: "mail.example".into(),
                subdomains: false,
            },
            purpose: USE,
        };

        let put_pending = core_secret::custody::deposit(
            &mut gate.keystore,
            SecretValue::new(b"held-put-value-never-dropped-0001".to_vec()),
            None,
        )
        .expect("put deposit");
        let rotated_secret = SecretId::of(&[b"existing secret rotated while held"]);
        let rotate_pending = core_secret::custody::deposit(
            &mut gate.keystore,
            SecretValue::new(b"held-rotate-value-never-dropped-0002".to_vec()),
            Some(rotated_secret),
        )
        .expect("rotate deposit");
        assert_eq!(gate.keystore.pending_deposits().len(), 2);

        let put_input = ActInput {
            args: postcard::to_allocvec(&PutDepositedArgs {
                bindings: vec![binding],
                placement: Placement::BearerHeader,
                paid: false,
                pending: put_pending,
            })
            .expect("put deposited args encode"),
            ..ActInput::default()
        }
        .encode();
        let rotate_input = ActInput {
            args: postcard::to_allocvec(&RotateDepositedArgs {
                secret: rotated_secret,
                pending: rotate_pending,
            })
            .expect("rotate deposited args encode"),
            ..ActInput::default()
        }
        .encode();

        let make_held = |tag: &[u8], verb: Name, input: Vec<u8>| {
            let id = HeldId::of(&[tag]);
            let call = CallId::of(&[tag]);
            let effect = Id::of(Purpose::new("test.gate.deposits"), &[b"effect", tag]);
            HeldAct {
                id,
                call,
                verb,
                input,
                place,
                actor: FrozenActor::Machine(gate.machine),
                for_whom: None,
                origin: FrozenOrigin::Host,
                request: Id::of(Purpose::new("test.gate.deposits"), &[b"req", tag]),
                effect,
                ask: AskId::of(&[tag]),
                under: Vec::new(),
                reaches: Vec::new(),
                seq: gate.seq(),
            }
        };
        let put_held = make_held(b"held-put", PUT, put_input);
        let rotate_held = make_held(b"held-rotate", ROTATE, rotate_input);
        let put_key = held_key(&put_held.id);
        let rotate_key = held_key(&rotate_held.id);

        let commit_batch = |gate: &mut Gate, tag: &[u8], batch: Batch, ms: u64| {
            let plan = CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[tag]),
                    verb: Name::new("test.set_up"),
                    actor: Holder::person(owner),
                    for_whom: Holder::person(owner),
                    place,
                    under: Vec::new(),
                    origin: Origin::Host,
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch,
                arrived: Vec::new(),
                acts: Vec::new(),
                clear: Vec::new(),
                keep_answer: None,
            };
            crate::commit::commit_at(gate, plan, at(ms)).expect("test commit lands");
        };

        commit_batch(
            &mut gate,
            b"plant held put and rotate",
            Batch::new()
                .put(Draft::of(put_key.clone(), KIND_HELD, place, &put_held))
                .put(Draft::of(
                    rotate_key.clone(),
                    KIND_HELD,
                    place,
                    &rotate_held,
                )),
            2_000,
        );

        let swept = sweep(&mut gate).expect("sweep protects held put and rotate deposits");
        assert_eq!(swept.waiting, 2);
        assert_eq!(swept.kept, 0);
        assert_eq!(swept.dropped, 0);

        let report = gate.tick(at(2_500), TickBudget::default());
        assert!(
            report.refused.is_empty(),
            "tick refused: {:?}",
            report.refused
        );
        let pending = gate.keystore.pending_deposits();
        assert_eq!(pending.len(), 2);
        assert!(pending.iter().any(|d| d.handle == put_pending));
        assert!(pending.iter().any(|d| d.handle == rotate_pending));

        // Remove the held put without committing a custody record: its orphaned deposit drops,
        // while the still-held rotate deposit stays protected.
        commit_batch(
            &mut gate,
            b"remove held put",
            Batch::new().delete(put_key),
            3_000,
        );
        let swept = sweep(&mut gate).expect("sweep drops orphaned put and keeps held rotate");
        assert_eq!(swept.dropped, 1);
        assert_eq!(swept.waiting, 1);
        assert_eq!(swept.kept, 0);
        let remaining = gate.keystore.pending_deposits();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].handle, rotate_pending);

        // Add an unreferenced orphan deposit alongside a corrupted TABLE_HELD row:
        // fail closed with ROW_UNREADABLE and drop NOTHING from the keystore.
        let orphan_pending = core_secret::custody::deposit(
            &mut gate.keystore,
            SecretValue::new(b"orphan-deposit-protected-on-corrupt-held-0003".to_vec()),
            None,
        )
        .expect("orphan deposit");
        let before_corrupt = gate.keystore.pending_deposits();
        assert_eq!(before_corrupt.len(), 2);
        assert!(before_corrupt.iter().any(|d| d.handle == orphan_pending));

        let bad_key = held_key(&HeldId::of(&[b"corrupt-held-row"]));
        commit_batch(
            &mut gate,
            b"plant unreadable held row",
            Batch::new().put(Draft::new(
                bad_key.clone(),
                KIND_HELD,
                place,
                vec![0xff; 64],
            )),
            3_500,
        );
        let report = gate.tick(at(4_000), TickBudget::default());
        assert!(
            report
                .refused
                .iter()
                .any(|r| r.word == core_secret::words::ROW_UNREADABLE),
            "expected ROW_UNREADABLE in tick report: {:?}",
            report.refused
        );
        assert_eq!(
            gate.keystore.pending_deposits(),
            before_corrupt,
            "corrupted TABLE_HELD row must drop zero pending deposits"
        );

        // Once both the unreadable row and the held rotate row are gone, all orphaned deposits drop.
        commit_batch(
            &mut gate,
            b"remove corrupt and held rotate rows",
            Batch::new().delete(bad_key).delete(rotate_key),
            4_500,
        );
        let swept = sweep(&mut gate).expect("sweep drops remaining orphaned deposits");
        assert_eq!(swept.dropped, 2);
        assert_eq!(swept.waiting, 0);
        assert_eq!(swept.kept, 0);
        assert!(gate.keystore.pending_deposits().is_empty());
    }
}
