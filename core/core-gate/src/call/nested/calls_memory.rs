macro_rules! slot_memory {
    () => {
        // CHOICE[T14]: a pack's body reaches Memory's rules through the contract; the Gate hands it Memory's own moves over the act's own view.
        fn memory(&self) -> &dyn core_rows::memory::MemoryCalls {
            &self.header.memory
        }
    };
}
pub(super) use slot_memory;

macro_rules! slot_question_vector {
    () => {
        fn question_vector(&self, question: &str, within_ms: u64) -> Option<(Vec<f32>, Id)> {
            let gate = self.gate.try_borrow().ok()?;
            gate.question_vector(self.place, question, within_ms)
        }
    };
}
pub(super) use slot_question_vector;

macro_rules! slot_has_embedder {
    () => {
        fn has_embedder(&self) -> bool {
            let gate = self.gate.try_borrow();
            gate.is_ok_and(|gate| gate.has_bound_embedder_for(self.place))
        }
    };
}
pub(super) use slot_has_embedder;

macro_rules! slot_supersede_own_claim {
    () => {
        fn supersede_own_claim(
            &self,
            _view: &dyn View,
            kind: &core_rows::store::KindDecl,
            cx: &core_rows::memory::WriteContext,
            old: &RowKey,
            new: core_rows::memory::NewClaim,
        ) -> Result<(core_rows::memory::ClaimId, Batch), Refusal> {
            self.header.memory.supersede_own_claim(kind, cx, old, new)
        }
    };
}
pub(super) use slot_supersede_own_claim;

macro_rules! slot_delete_own_kind_picked {
    () => {
        /// Need TASK-DEL: the field comes from the CALLING pack's own `Declaration::parent_fields` for the row's kind; a
        /// kind it does not name there is deleted as `delete_own_kind` deletes it, and the pick is not read.
        fn delete_own_kind_picked(
            &self,
            view: &dyn View,
            cx: &core_rows::memory::WriteContext,
            key: &RowKey,
            pick: Option<core_pack_api::ChildPick>,
        ) -> Result<Batch, Refusal> {
            let kind = self
                .header
                .memory
                .act_view()
                .whole()
                .get(key)
                .map(|row| row.kind);
            let field = {
                let gate = self.gate.try_borrow().map_err(|_| {
                    Refusal::new(
                        super::words::NESTED_TOO_DEEP,
                        "the Gate is already lent to a call of this body",
                    )
                })?;
                gate.compiled
                    .iter()
                    .filter(|d| d.name == self.pack)
                    .flat_map(|d| d.parent_fields.iter())
                    .find(|(named, _)| Some(named) == kind.as_ref())
                    .map(|(_, field)| field.clone())
            };
            match field {
                Some(field) => self
                    .header
                    .memory
                    .delete_own_kind_picked(cx, key, &field, pick),
                None => core_rows::memory::MemoryCalls::delete_own_kind(
                    &self.header.memory,
                    view,
                    cx,
                    key,
                ),
            }
        }
    };
}
pub(super) use slot_delete_own_kind_picked;

macro_rules! slot_bind_goes_with {
    () => {
        /// Need TASK-ABOUT-READ: Memory's bind over the act's own view (`ActMemory::bind_goes_with`).
        fn bind_goes_with(
            &self,
            _view: &dyn View,
            entity: &RowKey,
            rows: &[RowKey],
        ) -> Result<Batch, Refusal> {
            self.header.memory.bind_goes_with(entity, rows)
        }
    };
}
pub(super) use slot_bind_goes_with;

macro_rules! slot_row_writer_class {
    () => {
        /// By the act's own view, never by the one the body hands in ([`view_read::row_writer_class`]).
        fn row_writer_class(
            &self,
            _view: &dyn View,
            key: &RowKey,
        ) -> Option<core_rows::memory::WriterClass> {
            view_read::row_writer_class(self, key)
        }
    };
}
pub(super) use slot_row_writer_class;
