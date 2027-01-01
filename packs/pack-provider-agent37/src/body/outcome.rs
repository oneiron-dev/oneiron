//! The word of the core on a request that left. A create's is handed to the scheduler, which decides what it means; here
//! it is only written down, so that no second request follows.

use super::{Entry, answer, box_ref, evidence, request_id, say, unreadable};
use crate::forms::{About, Create, RequestRow};
use crate::kinds;
use crate::wire;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::RowKey;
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
        // The core tells it in the pack's own act, which runs in no account's place: the id alone finds the row.
        let mut rows = self.view.scan(&kinds::REQUEST, b"").into_iter();
        let found = rows.find_map(|(key, row)| {
            let form = row.read_in_form::<RequestRow>().ok()?;
            (form.request == id).then_some((key, row, form))
        });
        let Some((key, before, mut row)) = found else {
            return say(&());
        };
        let key = RowKey {
            table: kinds::REQUEST,
            key,
        };
        let (far, outcome, why) = read(&told.outcome);
        row.told = Some(match &row.about {
            About::Create(create) => {
                let proof = evidence(&encode(&told.outcome));
                let told = self.tell_create(create, id, far.as_ref(), (outcome, why), proof)?;
                row.made = told.1;
                told.0
            }
            About::End(_) => outcome,
        });
        let batch = self.write(key, Some(&before), &row)?;
        answer(&(), batch)
    }

    fn tell_create(
        &self,
        create: &Create,
        intent_id: Id,
        far: Option<&FarAnswer>,
        (outcome, why): (UpOutcome, Name),
        evidence: Id,
    ) -> Result<(UpOutcome, Option<String>), Refusal> {
        let (ctx, key) = (&create.ctx, &create.create_key);
        let name = label::key_label(key);
        let tag = label::vault_tag(&ctx.scope, &ctx.account);
        let made = far.and_then(|far| wire::made(far, &tag, &name));
        let resource = made.as_ref();
        let resource = resource.map(|id| box_ref(id, &tag, key, &create.effect));
        let (outcome, word, resource) = match (outcome, resource) {
            (UpOutcome::Sent, Some(made)) => (UpOutcome::Sent, None, Some(made)),
            // Its answer names no instance of ours: one may stand all the same, or come.
            (UpOutcome::Sent, None) => (UpOutcome::NotConfirmed, Some(said::NOT_CONFIRMED), None),
            (other, _) => (other, Some(why), None),
        };
        let told = UpTold {
            v: V1,
            ctx: ctx.clone(),
            create_key: *key,
            effect: create.effect,
            offer_digest: create.offer_digest,
            intent_id,
            outcome,
            word,
            resource,
            as_of: self.cx.at,
            evidence,
        };
        // While the scheduler does not take it, the row stays untold and the core tells it again.
        let call = PortCall::new(RENT, op::UP_TOLD).filled_by(PACK_COMPUTE);
        let told = encode(&told);
        let bytes = self.core.call_port(&call, &told, None).answered()?;
        let ack: Option<Ack> = read_whole(&bytes);
        ack.map(|_| (outcome, made))
            .ok_or_else(|| unreadable("the scheduler's answer"))
    }
}

/// The core's word: what Agent37 answered, what became of the request, and why.
fn read(told: &OutsideOutcome) -> (Option<FarAnswer>, UpOutcome, Name) {
    match told {
        OutsideOutcome::Sent { answer } => {
            (FarAnswer::read(answer), UpOutcome::Sent, said::RECORDED)
        }
        // The core refused it before it left.
        OutsideOutcome::Failed { word } if word.as_str() != FAR_SIDE_REFUSED => {
            (None, UpOutcome::DefinitelyUnsent, word.clone())
        }
        OutsideOutcome::Failed { word } => (None, UpOutcome::NotConfirmed, word.clone()),
        OutsideOutcome::NotConfirmed => (None, UpOutcome::NotConfirmed, said::NOT_CONFIRMED),
    }
}
