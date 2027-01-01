//! The parts of a signed act, as one plain value, and the one form of a notion's fold rule.
//!
//! Owner: Vault (`core-vault`), which keeps the frame, signs and verifies it. Here is only what a rule further down
//! the order needs to read an act of its own kind: ids, the kind, the parents and the payload. Vault verifies the
//! enclosing signature before it makes an [`ActParts`]; each owner reads only the payload of its own kinds. A rule
//! written against this value names neither Vault nor a key, and gains no writer.

use crate::scope::Moment;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use serde::{Deserialize, Serialize};

// CHOICE[T1]: one read-only value for the parts of a signed act, at the bottom of the order; every notion's fold rule takes it in one form.
/// The parts of one signed act whose signature Vault has verified. Read-only data: making one proves nothing, so
/// only Vault's verification hands it on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActParts {
    /// The act's own id: the fingerprint of what was signed.
    pub id: Id,
    /// The vault the act belongs to. `None` only in the first signed act, whose id is the vault's.
    pub vault: Option<VaultRef>,
    /// The kind of act: a declared name. The notion that declared it reads the payload; no other does.
    pub kind: Name,
    /// The signer, by the id of its key. The key's bytes stay with Secret.
    pub signer: Id,
    /// This signer's count of acts: 1 for its first, then one more each time.
    pub seq: u64,
    /// The acts this one was written after, in the order they were signed.
    pub parents: Vec<ParentRef>,
    /// The authority clock at signing.
    pub at: Moment,
    /// The payload, in the form its kind declares.
    #[serde(with = "crate::form::bytes")]
    pub payload: Vec<u8>,
}

/// The id of the vault an act belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct VaultRef(pub Id);

/// The id of an act another act was written after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ParentRef(pub Id);

/// What made the words of one act (need N4 of the continuity plan; needs G61 and G114): the model that answered,
/// the model the answer itself named when that was another one, and the kit of a person's rows the model was
/// handed. The Gate alone writes it, on a receipt (`Receipt::made_with`), from what the bodies of declared verbs
/// answered in the act's own try; it holds two names and an id, never a word of a request, an answer or a kit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeWith {
    /// The model that was asked, by the id its pack keeps it under (`family/name@revision`).
    pub model: String,
    /// The model the answer itself said had answered, when it is not `model`: a switch nobody asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered: Option<String>,
    /// The kit the model was handed: the id its compiling verb gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kit: Option<Id>,
}

/// What an act paid a far side (needs WEB-N2 and G21), as the far side stated it or as its list price estimates.
/// A body states it with its answer (`core_pack_api::Answer::cost`), and the Gate alone writes it on the act's
/// receipt (`Receipt::cost`) and settles the act's hold at it. It is a name, a number and whether it is estimated:
/// never a word of a request, of an answer or of a key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    /// The unit the amount is in, by its declared name, as the unit of a line is.
    pub unit: Name,
    pub amount: u64,
    /// `true` when `amount` is an estimated list/fallback price recorded because a valid paid response omitted
    /// provider billing evidence; `false` when the provider stated its actual billed cost. Left out of stored
    /// bytes when `false` so actual-cost receipts keep their exact canonical bytes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub estimated: bool,
}

impl Cost {
    /// A provider-billed actual cost.
    pub fn actual(unit: Name, amount: u64) -> Cost {
        Cost {
            unit,
            amount,
            estimated: false,
        }
    }

    /// An estimated list-price cost recorded when a valid paid response omits provider billing.
    pub fn estimated(unit: Name, amount: u64) -> Cost {
        Cost {
            unit,
            amount,
            estimated: true,
        }
    }
}

/// The one form of a notion's fold rule: the notion's folded part and the next act of one of its kinds go in with
/// the values the Gate hands down, and the part is moved on or the act is refused. The rule reads no Store, signs
/// nothing and starts nothing (rules 2 and 3); the Gate folds the acts in order and keeps what comes of it.
pub trait FoldRule {
    /// The notion's folded state: what its acts so far amount to.
    type Part;
    /// What the Gate hands this rule from the notions below it, as values.
    type Handed<'a>;
    /// The kinds of act this rule reads. An act of another kind never reaches it.
    fn kinds(&self) -> &[Name];
    /// Folds one act into the part. A refusal leaves the part as it was.
    fn fold_act(&self, part: &mut Self::Part, act: &ActParts, handed: &Self::Handed<'_>) -> Result<(), Refusal>;
    /// Card T2: the standing an act of `kind` ends (a key, a membership, a machine, a Grant), or `None` when all it
    /// does is not to take standing away. The Gate proves an end on its own branch and judges every other act
    /// against the proved ends.
    fn ends(&self, kind: &Name) -> Option<Name> {
        let _ = kind;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;

    #[test]
    fn a_stored_act_keeps_its_signed_parent_order_and_payload() {
        let id = |n: u8| Id::of(Purpose::new("test.rows.act"), &[&[n]]);
        let act = ActParts {
            id: id(2),
            vault: Some(VaultRef(id(0))),
            kind: Name::new("counter.add"),
            signer: id(3),
            seq: 2,
            parents: vec![ParentRef(id(1)), ParentRef(id(0))],
            at: Moment(2),
            payload: vec![0, 255],
        };
        let stored = crate::form::encode(&act).unwrap();
        assert_eq!(crate::form::decode::<ActParts>(&stored), Ok(act));
    }

    #[test]
    fn cost_marks_estimated_distinctly_while_actual_keeps_prior_canonical_bytes() {
        let prior = b"\x01\x82\xa4unit\xb2web.unit.micro_usd\xa6amount\xcd\x1f\x40";
        let unit = Name::new("web.unit.micro_usd");
        let actual = Cost::actual(unit.clone(), 8_000);
        let estimated = Cost::estimated(unit, 8_000);
        assert_eq!(crate::form::encode(&actual).unwrap(), prior.as_slice());
        assert_eq!(crate::form::decode::<Cost>(prior), Ok(actual));
        let bytes = crate::form::encode(&estimated).unwrap();
        assert_ne!(bytes, prior.as_slice());
        assert_eq!(crate::form::decode::<Cost>(&bytes), Ok(estimated));
    }
}
