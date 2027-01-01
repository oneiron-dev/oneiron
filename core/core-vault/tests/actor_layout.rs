//! T23 retains the seven-field signature and archive layout for acts without an actor.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::Moment;
use core_secret::{Keystore, verify};
use core_vault::{ActBody, ActId, PURPOSE_ACT_SIGNATURE, SignedAct, VaultId};

#[test]
fn only_actorless_acts_keep_the_legacy_signature_and_archive_layout() {
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let signer = ks.public(&key).unwrap();
    let id = |s: &[u8]| Id::of(Purpose::new("vault.test_layout"), &[s]);
    let person = id(b"person");
    let vault = VaultId(id(b"vault"));
    let parents = vec![ActId(id(b"parent")), ActId(id(b"another"))];
    for (vault, seq, parents, payload) in [
        (None, 1, vec![], postcard::to_allocvec(&7u32).unwrap()),
        (Some(vault), 3, parents, vec![200, 7, 255]),
    ] {
        let mut body = ActBody {
            vault, kind: Name::new("vault.test"), payload, signer, seq, parents, at: Moment(5), actor: None,
        };
        let own = SignedAct::sign(body.clone(), &ks, &key).unwrap();
        let fields = (vault, &body.kind, &body.payload, signer, seq, &body.parents, body.at);
        let legacy = postcard::to_allocvec(&(fields, &own.signature)).unwrap();
        let bare = postcard::to_allocvec(&fields).unwrap();
        let named = postcard::to_allocvec(&(fields, Some(person))).unwrap();
        assert!(named.starts_with(&bare) && named.len() > bare.len());
        assert_eq!(own.to_layout_before_actor().as_ref(), Some(&legacy));
        let restored = SignedAct::from_layout_before_actor(&legacy).unwrap();
        assert_eq!(restored, own);
        assert!(restored.verify() && restored.id() == own.id());
        assert_eq!(postcard::to_allocvec(&own).unwrap().len(), legacy.len() + 1);
        body.actor = Some(person);
        let delegated = SignedAct::sign(body, &ks, &key).unwrap();
        assert_ne!(own.id(), delegated.id());
        assert_eq!(delegated.to_layout_before_actor(), None);
        let misread = SignedAct::from_layout_before_actor(&postcard::to_allocvec(&delegated).unwrap());
        assert!(!misread.is_some_and(|other| other.verify()));
        for (act, bytes) in [(own, bare), (delegated, named)] {
            assert!(act.verify());
            assert!(verify(&signer, PURPOSE_ACT_SIGNATURE, &bytes, &act.signature));
            assert_eq!(act.id(), ActId::of(&[&bytes, &postcard::to_allocvec(&act.signature).unwrap()]));
            let row = core_rows::form::encode(&act).unwrap();
            assert_eq!(core_rows::form::decode::<SignedAct>(&row).unwrap(), act);
            let wire = postcard::to_allocvec(&act).unwrap();
            assert_eq!(postcard::from_bytes::<SignedAct>(&wire).unwrap(), act);
            for actor in [None, Some(person), Some(id(b"other"))] {
                let mut edited = act.clone();
                edited.body.actor = actor;
                assert_eq!(edited.verify(), actor == act.body.actor);
            }
        }
    }
}
