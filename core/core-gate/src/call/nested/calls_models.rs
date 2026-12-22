macro_rules! slot_made_with_of_version {
    () => {
        // Need CORR-MADE-WITH: the row through the act's OWN view (asking serves it), the receipt through the Gate's.
        fn made_with_of_version(
            &self,
            _view: &dyn View,
            row: &RowKey,
            version: core_base::fingerprint::Id,
        ) -> Option<core_rows::act::MadeWith> {
            if self.stopped.borrow().is_some() {
                return None;
            }
            let shown = self
                .header
                .memory
                .act_view()
                .get(row)
                .filter(|shown| shown.version() == version)?;
            let gate = self.gate.try_borrow().ok()?;
            model_reads::made_with_of_receipt(&gate.store.snapshot(), shown.stamp.basis)
        }
    };
}
pub(super) use slot_made_with_of_version;

macro_rules! slot_models_of_persons_acts {
    () => {
        // Need PERSONA-N5-RECEIPT-READ: judged on the act's proved actor, the packs the Gate proved and the folded state it holds, never on the input.
        fn models_of_persons_acts(
            &self,
            person: core_base::fingerprint::Id,
            after: Option<(core_rows::scope::Moment, core_base::fingerprint::Id)>,
        ) -> Result<Vec<core_pack_api::ModelOfAct>, Refusal> {
            if let Some(refusal) = self.stopped.borrow().clone() {
                return Err(refusal);
            }
            let gate = self.gate.try_borrow().map_err(|_| {
                Refusal::new(
                    super::words::NESTED_TOO_DEEP,
                    "the Gate is already lent to a call of this body",
                )
            })?;
            model_reads::may_read_models_of(
                &gate.folded,
                &self.header.act.actor,
                &self.pack,
                self.calling.as_ref(),
                person,
                self.place,
            )?;
            Ok(model_reads::models_of_acts(
                &gate.store.snapshot(),
                person,
                after,
            ))
        }
    };
}
pub(super) use slot_models_of_persons_acts;
