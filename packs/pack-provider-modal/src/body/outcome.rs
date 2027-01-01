//! The word of the core on a request that left. A create's and a command's is handed to the scheduler, which decides
//! what it means; here it is only written down, so that no second request follows.

use super::exec::without_output;
use super::look_up::{refusal_word, resource};
use super::*;

/// The core's word for a request that was answered with a 4xx, and for one that found no connection. It carries neither
/// the status nor the reason (need RP-1), and a 4xx may also follow a box that was made: nobody can tell.
const FAR_SIDE_REFUSED: &str = "gate.send_failed";

/// What the scheduler was told, and whether a box stood for it.
type Told = Result<(UpOutcome, bool), Refusal>;

impl Entry<'_> {
    pub(super) fn outcome(&self, args: &[u8]) -> Result<Answer, Refusal> {
        let told: OutcomeTold =
            postcard::from_bytes(args).map_err(|_| unreadable("the core's word"))?;
        let id = request_id(&told.act, told.request);
        let Some((key, version, mut row)) = self.requests().find(|(_, _, row)| row.request == id)
        else {
            return say(&());
        };
        let word = Word::of(&told.outcome);
        let (outcome, stood) = match &mut row.about {
            About::Create(one) => self.tell_create(one, row.request, &word)?,
            About::Exec(one) => self.tell_exec(one, &word)?,
            About::End(_) => (word.outcome, false),
        };
        (row.told, row.stood) = (Some(outcome), stood);
        answer(&(), self.keep(key, Expected::Version(version), &row)?)
    }

    fn tell_create(&self, create: &mut CreateRow, intent_id: Id, word: &Word) -> Told {
        let ours = label::vault_tag(&create.ctx.scope, &create.ctx.account);
        let name = label::key_label(&create.create_key);
        let its_own = |one: &BoxSeen| one.seen.lease_tag == name && one.seen.vault_tag == ours;
        let made = match word.far.as_ref().and_then(wire::made) {
            // An answer that names a box of another create, or of another vault, says nothing of this one.
            Some(Made::Box(one)) if !its_own(&one) => None,
            other => other,
        };
        let mut named = None;
        let (outcome, why) = match (word.outcome, made) {
            (UpOutcome::Sent, Some(Made::Box(one))) => {
                named = Some(resource(&one.seen, create));
                // From here on its volumes are counted as they stand.
                if one.confirms(&create.reserved) {
                    create.reserved.clear();
                }
                (UpOutcome::Sent, None)
            }
            (UpOutcome::Sent, Some(Made::Refused(reason))) => {
                (UpOutcome::RejectedFinal, Some(refusal_word(&reason)))
            }
            // Taken, and the answer names no box: it may stand.
            (UpOutcome::Sent, _) => (UpOutcome::NotConfirmed, Some(said::NOT_CONFIRMED)),
            (other, _) => (other, Some(word.why.clone())),
        };
        let stood = named.is_some();
        let told = UpTold {
            v: V1,
            ctx: create.ctx.clone(),
            create_key: create.create_key,
            effect: create.effect,
            offer_digest: create.offer_digest,
            intent_id,
            outcome,
            word: why,
            resource: named,
            as_of: self.cx.at,
            evidence: word.evidence,
        };
        self.tell(op::UP_TOLD, &encode(&told))?;
        Ok((outcome, stood))
    }

    fn tell_exec(&self, exec: &ExecRow, word: &Word) -> Told {
        let far = word.far.as_ref();
        let seen = far.and_then(|far| wire::exec_seen(far, exec.exec_id, 0));
        let seen = seen.unwrap_or_else(|| without_output(exec.exec_id, ExecState::CannotTell, 0));
        let state = match word.outcome {
            UpOutcome::DefinitelyUnsent => ExecState::Refused,
            UpOutcome::Sent => seen.state,
            _ => ExecState::CannotTell,
        };
        let told = ExecTold {
            v: V1,
            ctx: exec.ctx.clone(),
            lease_key: exec.lease.clone(),
            exec_id: exec.exec_id,
            state,
            exit: seen.exit,
            took_ms: seen.took_ms,
            out_len: seen.out_len,
            evidence: word.evidence,
        };
        self.tell(op::EXEC_TOLD, &encode(&told))?;
        Ok((word.outcome, false))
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
    outcome: UpOutcome,
    why: Name,
    evidence: Id,
}

impl Word {
    fn of(outcome: &OutsideOutcome) -> Word {
        let evidence = wire::evidence(&encode(outcome));
        let (far, outcome, why) = match outcome {
            OutsideOutcome::Sent { answer } => {
                (FarAnswer::read(answer), UpOutcome::Sent, said::RECORDED)
            }
            OutsideOutcome::Failed { word } if word.as_str() == FAR_SIDE_REFUSED => {
                (None, UpOutcome::NotConfirmed, word.clone())
            }
            // The core refused it before it left.
            OutsideOutcome::Failed { word } => (None, UpOutcome::DefinitelyUnsent, word.clone()),
            OutsideOutcome::NotConfirmed => (None, UpOutcome::NotConfirmed, said::NOT_CONFIRMED),
        };
        Word {
            far,
            outcome,
            why,
            evidence,
        }
    }
}
