//! The positional layout a signed act had before its body could name an actor (card T23): the body's seven
//! entries in order, then the signature. Archives and units written before then hold an act in these bytes, so
//! an act that names no actor is still written in them, and what was written in them still reads.

use crate::{ActBody, SignedAct};

impl SignedAct {
    /// This act in the layout from before an act could name an actor. `None` for an act that names one: that
    /// layout has no place for an actor, and such an act is never written in it.
    pub fn to_layout_before_actor(&self) -> Option<Vec<u8>> {
        let signature = postcard::to_allocvec(&self.signature).expect("a signature encodes");
        self.body.actor.is_none().then(|| [self.body.canonical(), signature].concat())
    }

    /// Reads an act written in the layout from before an act could name an actor; the act it gives names
    /// none. `None` when the bytes are not that layout. It checks no signature: the caller verifies.
    pub fn from_layout_before_actor(bytes: &[u8]) -> Option<SignedAct> {
        let (vault, kind, payload, signer, seq, parents, at, signature) = postcard::from_bytes(bytes).ok()?;
        Some(SignedAct { body: ActBody { vault, kind, payload, signer, seq, parents, at, actor: None }, signature })
    }
}

#[cfg(test)]
mod tests {
    use crate::{ActBody, ActId, SignedAct, VaultId};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_rows::scope::Moment;
    use core_secret::{Keystore, PublicKey, Signature};

    /// The body and the act as they were declared before the actor, written out by hand.
    #[derive(serde::Serialize)]
    struct BodyBefore<'a> {
        vault: Option<VaultId>,
        kind: &'a Name,
        payload: &'a Vec<u8>,
        signer: PublicKey,
        seq: u64,
        parents: &'a Vec<ActId>,
        at: Moment,
    }
    #[derive(serde::Serialize)]
    struct ActBefore<'a> {
        body: BodyBefore<'a>,
        signature: &'a Signature,
    }

    /// The promise to every archive and unit made before card T23: an act that names no actor has the bytes it
    /// had then, and those bytes read back as the same act. The door: an act that names an actor never takes them.
    #[test]
    fn an_act_that_names_no_actor_keeps_the_bytes_it_had_before_an_act_could_name_one() {
        let mut ks = Keystore::in_memory();
        let h = ks.generate();
        let some = |s: &[u8]| Id::of(Purpose::new("vault.test_layout"), &[s]);
        let body = ActBody {
            vault: Some(VaultId(some(b"a vault"))),
            kind: Name::new("vault.test"),
            payload: vec![200, 7, 255],
            signer: ks.public(&h).unwrap(),
            seq: 3,
            parents: vec![ActId(some(b"a parent")), ActId(some(b"another"))],
            at: Moment(5),
            actor: None,
        };
        let act = SignedAct::sign(body.clone(), &ks, &h).unwrap();
        let b = &act.body;
        let before = BodyBefore { vault: b.vault, kind: &b.kind, payload: &b.payload, signer: b.signer, seq: b.seq, parents: &b.parents, at: b.at };
        let by_hand = postcard::to_allocvec(&ActBefore { body: before, signature: &act.signature }).unwrap();
        assert_eq!(act.to_layout_before_actor(), Some(by_hand.clone()));
        assert_eq!(postcard::to_allocvec(&act).unwrap().len(), by_hand.len() + 1, "control: the derived bytes of today's type are not that layout");
        let back = SignedAct::from_layout_before_actor(&by_hand).expect("bytes written before the actor read");
        assert!(back == act && back.verify() && back.id() == act.id());

        let named = SignedAct::sign(ActBody { actor: Some(some(b"a person")), ..body }, &ks, &h).unwrap();
        assert_eq!(named.to_layout_before_actor(), None, "an act that names an actor is not written in that layout");
        let misread = SignedAct::from_layout_before_actor(&postcard::to_allocvec(&named).unwrap());
        assert!(!misread.is_some_and(|a| a.verify()), "and its own bytes, read in that layout, give no act that verifies");
    }
}
