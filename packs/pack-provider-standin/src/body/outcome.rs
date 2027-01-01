//! The word of the core on a request that left. A create's and a command's is handed to the scheduler, which decides
//! what it means; here it is only written down, so that no second request follows.

use super::look_up::resource;
use super::{Entry, answer, evidence, request_id, unreadable};
use crate::forms::{About, RequestRow};
use crate::wire::{self, Made};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey};
use core_pack_api::{Answer, FarAnswer, OutcomeTold, OutsideOutcome, PortCall};
use forms_compute::names::{PACK_COMPUTE, RENT, op, words as said};
use forms_compute::rent::{Ack, ExecState, ExecTold, UpOutcome, UpTold};
use forms_compute::{V1, encode, read_whole};

/// The core's word for a request that was answered with a 4xx, and for one that found no connection. It carries neither
/// the status nor the reason (need RP-1), and a 4xx may also follow a box that was made: nobody can tell.
const FAR_SIDE_REFUSED: &str = "gate.send_failed";

impl Entry<'_> {
    pub(super) fn outcome(&self, args: &[u8]) -> Result<Answer, Refusal> {
        let told: OutcomeTold =
            postcard::from_bytes(args).map_err(|_| unreadable("the core's word"))?;
        let id = request_id(&told.act, told.request);
        let rows = self.view.scan(&kinds::REQUEST, b"").into_iter();
        let here = rows.filter(|(_, row)| row.place.is_inside(&self.cx.place));
        let mut read = here.filter_map(|(key, row)| {
            let form = row.read_in_form::<RequestRow>().ok()?;
            Some((
                RowKey {
                    table: kinds::REQUEST,
                    key,
                },
                row.version(),
                form,
            ))
        });
        let Some((key, version, mut row)) = read.find(|(_, _, row)| row.request == id) else {
            return answer(&(), Batch::new());
        };
        let word = Word::of(&told.outcome);
        row.told = Some(match &row.about {
            About::Create { .. } => self.tell_create(&row, &word)?,
            About::Exec { .. } => self.tell_exec(&row.about, &word)?,
            About::End { .. } => word.sent_or_not(),
        });
        let draft = Draft::in_form(key.clone(), kinds::REQUEST, self.cx.place, &row);
        let draft = draft.map_err(|_| unreadable("the request's row"))?;
        let batch = Batch::new()
            .expect(key, Expected::Version(version))
            .put(draft);
        answer(&(), batch)
    }

    fn tell_create(&self, row: &RequestRow, word: &Word) -> Result<UpOutcome, Refusal> {
        let About::Create {
            ctx,
            create_key,
            effect,
            offer_digest,
        } = &row.about
        else {
            return Err(unreadable("the create's row"));
        };
        let made = word.far.as_ref().and_then(wire::made);
        let (outcome, why, resource) = match (word.sent_or_not(), made) {
            (UpOutcome::Sent, Some(Made::Box(one))) => {
                let made = resource(&one, *create_key, *effect);
                (UpOutcome::Sent, None, Some(made))
            }
            (UpOutcome::Sent, Some(Made::Refused)) => {
                let why = words::PROVIDER_REFUSED;
                (UpOutcome::RejectedFinal, Some(why), None)
            }
            // Taken, and the answer names no box: it may stand.
            (UpOutcome::Sent, None) => {
                let why = said::NOT_CONFIRMED;
                (UpOutcome::NotConfirmed, Some(why), None)
            }
            (other, _) => (other, Some(word.why.clone()), None),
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
        Ok(outcome)
    }

    fn tell_exec(&self, about: &About, word: &Word) -> Result<UpOutcome, Refusal> {
        let About::Exec {
            ctx,
            exec_id,
            lease,
        } = about
        else {
            return Err(unreadable("the command's row"));
        };
        let outcome = word.sent_or_not();
        let far = word.far.as_ref();
        let seen = far.and_then(|far| wire::exec_seen(far, *exec_id, 0, 0));
        let state = match (outcome, &seen) {
            (UpOutcome::DefinitelyUnsent, _) => ExecState::Refused,
            (UpOutcome::Sent, Some(seen)) => seen.state,
            _ => ExecState::CannotTell,
        };
        let told = ExecTold {
            v: V1,
            ctx: ctx.clone(),
            lease_key: lease.clone(),
            exec_id: *exec_id,
            state,
            exit: seen.as_ref().and_then(|seen| seen.exit),
            took_ms: seen.as_ref().and_then(|seen| seen.took_ms),
            out_len: seen.as_ref().map_or(0, |seen| seen.out_len),
            evidence: word.evidence,
        };
        self.tell(op::EXEC_TOLD, &encode(&told))?;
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
