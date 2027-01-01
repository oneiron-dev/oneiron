//! `compute.rent.meter`: one page of the account's meter, as the service states it. Nothing in it is worked out here.

use super::{Entry, answer, unreadable};
use crate::wire;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;
use forms_compute::rent::MeterAsk;

impl Entry<'_> {
    pub(super) fn meter(&self, ask: MeterAsk) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        let request = wire::meter(ask.period_start, ask.after_sequence, &ask.cursor);
        let far = self.get(bound.with_login(request))?;
        let page = wire::meter_page(&far, super::evidence(&far.body));
        answer(
            &page.ok_or_else(|| unreadable("the service's meter"))?,
            Batch::new(),
        )
    }
}
