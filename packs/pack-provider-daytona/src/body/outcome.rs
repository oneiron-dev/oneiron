//! The word of the core on a request that left. A create's is handed to the scheduler, which decides what it means;
//! here it is only written down, so that no second request follows.

use super::look_up::{as_offered, resource};
use super::{Entry, answer, request_id, unreadable};
use crate::forms::{About, RequestRow};
use crate::wire::{self, evidence};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, Expected};
use core_pack_api::{Answer, FarAnswer, OutcomeTold, OutsideOutcome, PortCall};
use forms_compute::kit::label;
use forms_compute::names::{PACK_COMPUTE, RENT, op, words as said};
use forms_compute::rent::{Ack, UpOutcome, UpTold};
use forms_compute::{V1, encode, read_whole};

/// The core's word for a request that was answered with a 4xx, and for one that found no connection. It carries neither
/// the status nor the reason (need RP-1), and a 4xx may also follow a box that was made: nobody can tell.
const FAR_SIDE_REFUSED: &str = "gate.send_failed";

impl Entry<'_> {
    pub(super) fn outcome(&self, args: &[u8]) -> Result<Answer, Refusal> {
        let told: OutcomeTold =
            postcard::from_bytes(args).map_err(|_| unreadable("the core's word"))?;
        let id = request_id(&told.act, told.request);
        let mut read = self.requests().into_iter();
        let Some((key, version, mut row)) = read.find(|(_, _, row)| row.request == id) else {
            return answer(&(), Batch::new());
        };
        let word = Word::of(&told.outcome);
        row.told = Some(match &row.about {
            About::Create { .. } => self.tell_create(&mut row, &word)?,
            About::End { .. } => word.sent_or_not(),
        });
        let draft = Draft::in_form(key.clone(), kinds::REQUEST, self.cx.place, &row);
        let draft = draft.map_err(|_| unreadable("the request's row"))?;
        let batch = Batch::new()
            .expect(key, Expected::Version(version))
            .put(draft);
        answer(&(), batch)
    }

    /// Tells the scheduler of a create; the box it made, when the answer names it, is kept with the word.
    fn tell_create(&self, row: &mut RequestRow, word: &Word) -> Result<UpOutcome, Refusal> {
        let About::Create {
            ctx,
            create_key,
            effect,
            offer_digest,
        } = &row.about
        else {
            return Err(unreadable("the create's row"));
        };
        let name = label::key_label(create_key);
        // An answer that names a box of another create says nothing of this one.
        let made = word.far.as_ref().and_then(wire::box_seen);
        let made = made.filter(|one| one.lease_tag == name);
        let resource = made.as_ref().map(|one| resource(one, *create_key, *effect));
        let (outcome, why) = match (word.sent_or_not(), &made) {
            (UpOutcome::Sent, Some(one)) if as_offered(one) => (UpOutcome::Sent, None),
            // It stands, and it is not the box that was offered: nobody may use it, and it is there to be deleted.
            (UpOutcome::Sent, Some(_)) => (UpOutcome::NotConfirmed, Some(words::NOT_AS_OFFERED)),
            (UpOutcome::Sent, None) => (UpOutcome::NotConfirmed, Some(said::NOT_CONFIRMED)),
            (other, _) => (other, Some(word.why.clone())),
        };
        let told = UpTold {
            v: V1,
            ctx: ctx.clone(),
            create_key: *create_key,
            effect: *effect,
            offer_digest: *offer_digest,
            intent_id: row.request,
            outcome,
            word: why,
            resource,
            as_of: self.cx.at,
            evidence: word.evidence,
        };
        self.tell(op::UP_TOLD, &encode(&told))?;
        row.sandbox = made.map(|one| one.id);
        Ok(outcome)
    }

    /// Hands a word to the scheduler. While it does not take it, the row stays untold and the core tells it again.
    fn tell(&self, operation: Name, told: &[u8]) -> Result<(), Refusal> {
        let call = PortCall::new(RENT, operation).filled_by(PACK_COMPUTE);
        let bytes = self.core.call_port(&call, told, None).answered()?;
        let ack: Option<Ack> = read_whole(&bytes);
        ack.map(drop)
            .ok_or_else(|| unreadable("the scheduler's answer"))
    }
}

/// The core's word, read once.
struct Word {
    far: Option<FarAnswer>,
    left: Option<bool>,
    why: Name,
    evidence: Id,
}

impl Word {
    fn of(outcome: &OutsideOutcome) -> Word {
        let (far, left, why) = match outcome {
            OutsideOutcome::Sent { answer } => {
                (FarAnswer::read(answer), Some(true), said::RECORDED)
            }
            OutsideOutcome::Failed { word } if word.as_str() == FAR_SIDE_REFUSED => {
                (None, None, word.clone())
            }
            // The core refused it before it left.
            OutsideOutcome::Failed { word } => (None, Some(false), word.clone()),
            OutsideOutcome::NotConfirmed => (None, None, said::NOT_CONFIRMED),
        };
        Word {
            far,
            left,
            why,
            evidence: evidence(&encode(outcome)),
        }
    }

    fn sent_or_not(&self) -> UpOutcome {
        match self.left {
            Some(true) => UpOutcome::Sent,
            Some(false) => UpOutcome::DefinitelyUnsent,
            None => UpOutcome::NotConfirmed,
        }
    }
}
