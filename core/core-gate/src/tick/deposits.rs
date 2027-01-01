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
    use crate::call::{FrozenActor, FrozenOrigin, held_key};
    use crate::core_body::part_b::secret::{
        PUT, PutArgs, PutDepositedArgs, PutDone, ROTATE, RotateDepositedArgs, USE,
    };
    use crate::kinds::KIND_HELD;
    use crate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
    use crate::types::{CallId, HeldId, Origin, ReceiptEnd};
    use crate::walk::bench::{at, done_as, owner};
    use core_base::{Id, Purpose, register::Name};
    use core_checkin::AskId;
    use core_decls::grant::Holder;
    use core_rows::store::{Batch, Draft, Expected};
    use core_secret::broker::{Binding, Destination, Placement};
    use core_secret::custody::{KIND_CUSTODY_RECORD, deposit};
    use core_secret::{Keystore, SecretId, SecretValue};
    use proofs_host::openings::plain;

    const PURPOSE: Purpose = Purpose::new("test.gate.deposits");

    fn fixture() -> (Gate, Binding) {
        let gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1000))
            .start(Start::OwnersKey)
            .first_person("owner")
            .open()
            .unwrap();
        let binding = Binding {
            account: Id::of(PURPOSE, &[b"an account"]),
            destination: Destination {
                host: "mail.example".into(),
                subdomains: false,
            },
            purpose: USE,
        };
        (gate, binding)
    }

    fn write(gate: &mut Gate, batch: Batch, ms: u64) {
        let call = CallId::of(&[&ms.to_le_bytes()]);
        let actor = Holder::person(gate.first_person().unwrap());
        let plan = plan_of(
            call,
            Name::new("test.set_up"),
            actor,
            Origin::Host,
            ReceiptEnd::Applied,
            batch,
        );
        crate::commit::commit_at(gate, plan, at(ms)).unwrap();
    }

    fn unreadable(gate: &mut Gate, ms: u64) {
        let before = gate.keystore.pending_deposits();
        assert!(!before.is_empty());
        let report = gate.tick(at(ms), Default::default());
        assert!(
            report
                .refused
                .iter()
                .any(|r| r.word == core_secret::words::ROW_UNREADABLE),
            "{:?}",
            report.refused
        );
        assert_eq!(gate.keystore.pending_deposits(), before);
    }

    #[test]
    fn an_unreadable_custody_row_stops_the_deposit_sweep_and_drops_nothing() {
        let (mut gate, binding) = fixture();
        let ask = PutArgs {
            bindings: vec![binding],
            placement: Placement::BearerHeader,
            paid: false,
            value: b"a made-up value, never a real token".to_vec(),
        };
        let _: PutDone = done_as(owner(&mut gate, PUT, plain(&ask), 2000));
        let pending = gate.keystore.pending_deposits();
        assert_eq!(pending.len(), 1);
        let key = RowKey::by_id(TABLE_CUSTODY, pending[0].secret.0);
        let row = gate.store.snapshot().get(&key).unwrap();
        let broken = Batch::new()
            .expect(key.clone(), Expected::Version(row.version()))
            .put(Draft::new(
                key,
                KIND_CUSTODY_RECORD,
                row.place,
                vec![0xff; 64],
            ));
        write(&mut gate, broken, 2500);
        assert_eq!(gate.keystore.pending_deposits(), pending);
        unreadable(&mut gate, 3000);
    }

    #[test]
    fn held_secret_put_and_rotate_deposits_survive_sweep_and_unreadable_held_fails_closed() {
        let (mut gate, binding) = fixture();
        let save = |gate: &mut Gate, bytes: &[u8], rotates| {
            deposit(
                &mut gate.keystore,
                SecretValue::new(bytes.to_vec()),
                rotates,
            )
            .unwrap()
        };
        let secret = SecretId::of(&[b"existing secret rotated while held"]);
        let put = save(&mut gate, b"held-put-value-never-dropped-0001", None);
        let rotate = save(
            &mut gate,
            b"held-rotate-value-never-dropped-0002",
            Some(secret),
        );
        assert_eq!(gate.keystore.pending_deposits().len(), 2);
        let place = vault_place();
        let held = |verb: Name, input: core_pack_api::ActInput| {
            let tag = verb.as_str().as_bytes();
            let act = HeldAct {
                id: HeldId::of(&[tag]),
                call: CallId::of(&[tag]),
                request: Id::of(PURPOSE, &[b"req", tag]),
                effect: Id::of(PURPOSE, &[b"effect", tag]),
                ask: AskId::of(&[tag]),
                verb,
                input: input.encode(),
                place,
                actor: FrozenActor::Machine(gate.machine),
                for_whom: None,
                origin: FrozenOrigin::Host,
                under: Vec::new(),
                reaches: Vec::new(),
                seq: gate.seq(),
            };
            Draft::of(held_key(&act.id), KIND_HELD, place, &act)
        };
        let putting = held(
            PUT,
            plain(&PutDepositedArgs {
                bindings: vec![binding],
                placement: Placement::BearerHeader,
                paid: false,
                pending: put,
            }),
        );
        let rotating = held(
            ROTATE,
            plain(&RotateDepositedArgs {
                secret,
                pending: rotate,
            }),
        );
        let (put_key, rotate_key) = (putting.key.clone(), rotating.key.clone());
        write(&mut gate, Batch::new().put(putting).put(rotating), 2000);
        let check = |gate: &mut Gate, waiting, dropped| {
            assert_eq!(
                sweep(gate).unwrap(),
                DepositsSwept {
                    kept: 0,
                    waiting,
                    dropped
                }
            )
        };
        check(&mut gate, 2, 0);
        let report = gate.tick(at(2500), Default::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        let pending = gate.keystore.pending_deposits();
        assert_eq!(pending.len(), 2);
        for handle in [put, rotate] {
            assert!(pending.iter().any(|d| d.handle == handle));
        }

        write(&mut gate, Batch::new().delete(put_key), 3000);
        check(&mut gate, 1, 1);
        let remaining = gate.keystore.pending_deposits();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].handle, rotate);

        let orphan = save(
            &mut gate,
            b"orphan-deposit-protected-on-corrupt-held-0003",
            None,
        );
        let before = gate.keystore.pending_deposits();
        assert_eq!(before.len(), 2);
        assert!(before.iter().any(|d| d.handle == orphan));
        let key = held_key(&HeldId::of(&[b"corrupt-held-row"]));
        let bad = Draft::new(key.clone(), KIND_HELD, place, vec![0xff; 64]);
        write(&mut gate, Batch::new().put(bad), 3500);
        assert_eq!(gate.keystore.pending_deposits(), before);
        unreadable(&mut gate, 4000);

        write(&mut gate, Batch::new().delete(key).delete(rotate_key), 4500);
        check(&mut gate, 0, 2);
        assert!(gate.keystore.pending_deposits().is_empty());
    }
}
