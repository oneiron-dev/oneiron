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
