macro_rules! methods {
    () => {
    /// What the body may ask of Memory: its reads through the narrowed view and the record moves a pack may
    /// propose. The rules are Memory's; the body names only this trait.
    // CHOICE[T14]: Memory's own code makes the index, mark and lineage rows of a pack's record; the body gets the batch back.
    fn memory(&self) -> &dyn MemoryCalls;
    /// The vector of a question in the space of the vault's own index, with that space, for a body whose caller
    /// handed none: the two go into [`core_rows::memory::Query`] as they are, and a caller's own vector stands before
    /// them. The embedder bound at home makes it, so no word leaves the machine. `None`: none is bound, or it gave
    /// none within `within_ms` and its own short bound; the words then answer alone.
    fn question_vector(&self, _question: &str, _within_ms: u64) -> Option<(Vec<f32>, Id)> {
        None
    }
    /// Whether an embedder is bound at home, whether it answers now or not: where none is, no question gets a vector
    /// from [`CoreCalls::question_vector`]. It asks the embedder nothing.
    fn has_embedder(&self) -> bool {
        false
    }
    /// Who wrote the row at `key` as it stands, by the class the Gate proved at the write and by no word or field of the
    /// row. A record, a claim and an edge hold it in their body; of any other row it is the kind of the person its stamp
    /// names, as the vault's People know them, and `Outside` for one they do not know. `None`: the act's own view does
    /// not give the row (not there, withheld and not shown are one answer), or its body holds no writer and this core
    /// reads no People for the body it serves: whoever asks for one class leaves such a row out. It can NOT reach: who the
    /// writer is, by id or name; a row the act's reader is not given.
    fn row_writer_class(
        &self,
        view: &dyn View,
        key: &RowKey,
    ) -> Option<core_rows::memory::WriterClass> {
        let row = self.memory().read_row(view, key)?;
        core_rows::memory::writer_held(key, &row).map(|writer| writer.class)
    }
    /// Need TASK-ABOUT-READ: an ERASE-ONLY bind. The entity or the Record at `entity` (need LANE-N2: a row about a
    /// project goes with the project's erase), of the calling pack's own kind and shown to the act's reader, goes
    /// with the erase of each row of `rows` (each shown to that reader too); else ONE word,
    /// `memory.not_shown`. The batch joins the body's answer. Binding again writes nothing. Unlike
    /// [`crate::rows::memory::NewEntity::written_from`], it does NOT narrow who reads the entity. A core that does not
    /// make this move refuses it (`memory.move_not_made`).
    /// It can NOT: reach a row by its delete, narrow or widen any reader, bind a row of another pack's kind or of
    /// the core's, bind a row of a plain table (a plain kind declares `KindDecl::goes_with` by key instead), or name a
    /// row its reader is not shown.
    fn bind_goes_with(
        &self,
        _view: &dyn View,
        _entity: &RowKey,
        _rows: &[RowKey],
    ) -> Result<Batch, Refusal> {
        Err(Refusal::new(
            core_rows::memory::MOVE_NOT_MADE,
            "this core does not make the move bind_goes_with",
        ))
    }
    /// Need TASK-DEL: the delete of an entity of the calling pack's own kind ([`MemoryCalls::delete_own_kind`],
    /// with its checks) whose kind the pack declares with a parent field ([`crate::Declaration::parent_fields`]),
    /// with the caller's pick for its children: [`ChildPick::Cascade`], the whole subtree goes in the same batch, each
    /// row judged as its own delete; [`ChildPick::Promote`], each child is handed to the deleted one's parent (or
    /// none). A leaf goes whatever the pick; a parent with no pick is refused (`memory.children_need_a_pick`). A core
    /// that does not make this move refuses it (`memory.move_not_made`).
    /// It can NOT reach a row of another pack's kind or of the core's, nor a child the act's reader is not shown.
    fn delete_own_kind_picked(
        &self,
        _view: &dyn View,
        _cx: &core_rows::memory::WriteContext,
        _key: &RowKey,
        _pick: Option<ChildPick>,
    ) -> Result<Batch, Refusal> {
        Err(Refusal::new(
            core_rows::memory::MOVE_NOT_MADE,
            "this core does not make the move delete_own_kind_picked",
        ))
    }
    /// Need C-7: supersedes the claim at `old` ([`core_rows::memory::claim_key`]), a believed claim of the calling
    /// pack's OWN claim kind `kind` that the act's reader is shown, with `new`, of that kind and the same subject and
    /// predicate: the new claim names the old ([`core_rows::memory::ClaimBody::supersedes`]) and the old reads as
    /// superseded (closed as replaced, `replaced_by` the new id) once the new one is believed. The answer is the new
    /// claim's id and the batch, which joins the body's answer. Else ONE word, `memory.not_shown`, for an old claim
    /// that is not there, not shown, of another kind than `kind` or about another subject; a `kind` the calling pack
    /// does not declare is refused `memory.wrong_shape`. A core that does not make this move refuses it
    /// (`memory.move_not_made`).
    /// It can NOT reach a claim of another pack's kind or of the core's, nor one the reader is not shown, nor change a
    /// word of the old claim; a model's claim never replaces what a person stated.
    fn supersede_own_claim(
        &self,
        _view: &dyn View,
        _kind: &core_rows::store::KindDecl,
        _cx: &core_rows::memory::WriteContext,
        _old: &RowKey,
        _new: core_rows::memory::NewClaim,
    ) -> Result<(core_rows::memory::ClaimId, Batch), Refusal> {
        Err(Refusal::new(
            core_rows::memory::MOVE_NOT_MADE,
            "this core does not make the move supersede_own_claim",
        ))
    }
    };
}
pub(super) use methods;
