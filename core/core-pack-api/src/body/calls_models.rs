macro_rules! methods {
    () => {
    /// Need CORR-MADE-WITH of the core wave: the model named on the receipt of the act that wrote `row` at
    /// `version` ([`core_rows::store::Row::version`]), as that receipt names it (`Receipt::made_with`, need N4).
    /// `None` alike for a row this act's own narrowed view does not give, a row that stands at another version
    /// now, a version that was erased or withheld, and an act whose receipt names no model: the answer never tells
    /// "no model" apart from "not shown". The row then counts among what the act was shown.
    /// It can NOT reach a row the act's view hides (the core judges the row by the view it made for this act; the
    /// `view` handed in is not what decides), a word of the receipt but its model, kit and answered names, or the
    /// receipt of any other act. The default body says `None`.
    fn made_with_of_version(
        &self,
        view: &dyn View,
        row: &RowKey,
        version: Id,
    ) -> Option<core_rows::act::MadeWith> {
        let _ = (view, row, version);
        None
    }
    /// Need PERSONA-N5-RECEIPT-READ of the core wave: the acts of `person` (the proved actor, or the one the act
    /// was for) whose receipts name a model, oldest first by (moment, receipt), strictly after `after` (a page's last
    /// `(at, receipt)`; `None` from the first), at most [`MODELS_OF_ACTS_PAGE`] of them. Judged as the person's
    /// own data, whoever's hand started the act: answered only when this pack, and the pack whose body called this
    /// act if one did ([`CoreCalls::calling_pack`]), each hold a standing yes of `person`'s over their own data that
    /// names [`READ_MODELS_OF_ACTS`] for the whole vault (no Owner gives that yes for them, and the person's own
    /// hand does not stand in for it), and the act is `person`'s own or this pack's own work; otherwise refused
    /// `pack.persons_models_not_shown`, alike for a person who is not in the vault. A receipt that arrives later from another machine with an
    /// earlier moment sorts before a page already read: read again from a moment back to see it.
    /// It can NOT tell anything of the acts of anyone else, nor a row an act wrote, its input, its answer or any word
    /// of its receipt but the verb, the moment and the model's names. The default body refuses
    /// (`pack.no_receipt_read`): a stand-in of a test hands its own.
    fn models_of_persons_acts(
        &self,
        person: Id,
        after: Option<(Moment, Id)>,
    ) -> Result<Vec<ModelOfAct>, Refusal> {
        let _ = (person, after);
        Err(Refusal::new(
            words::NO_RECEIPT_READ,
            "this core reads no receipt for a body",
        ))
    }
    };
}
pub(super) use methods;
