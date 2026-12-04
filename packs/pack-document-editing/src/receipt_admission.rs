// PORTED FROM crates/oneiron/src/edit_distance/proposal_text/receipts.rs @ fc850abbb26
//! How a change of a fork's text was made, over plain values: the class a writer's own change is of (a person
//! states, any other writer concludes), and which change's record of its making is admitted when a fork's
//! history is read. A record that is missing or does not hold every rule here excludes its change: an
//! unreceipted text is never guessed to be a person's statement (old lines 60 to 62). Reading the record, the
//! stamp, its token and the rows it names are the core's.

/// How a text was made (old `MadeByClass`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessClass {
    /// A person's own statement.
    Stated,
    /// What any other writer made.
    Concluded,
}

/// The class of a change its writer wrote itself (old lines 217 to 221): a person states, any other writer
/// concludes.
pub fn class_of_writer(writer_is_a_person: bool) -> ProcessClass {
    if writer_is_a_person { ProcessClass::Stated } else { ProcessClass::Concluded }
}

/// One change's record of its making, as the caller read it from the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRecord<A> {
    /// The record's moment is the change's own moment (old line 76).
    pub dated_at_its_change: bool,
    /// The stamp's token is the actor the record names (old line 79).
    pub stamp_names_its_actor: bool,
    /// The stamp is of a person's class.
    pub stamp_is_a_persons: bool,
    pub class: ProcessClass,
    /// The change opens the text (its birth), and is no later edit.
    pub opens_the_text: bool,
    /// The record names a prompt among its inputs.
    pub names_a_prompt: bool,
    /// Every prompt row it names is there (old lines 97 to 106).
    pub prompt_rows_are_there: bool,
    /// The trigger it names: `None` for none, else whether it is a row of the kind it says (old lines 88 to 96).
    pub trigger_is_valid: Option<bool>,
    /// The actor the stamp's token resolves to, of the stamp's class; `None`: no one (an erased actor, or one
    /// of another class; old lines 123 to 133, FIX 10930).
    pub actor: Option<A>,
    /// The actor was bound to the writing machine at the change's moment (old lines 134 to 146).
    pub stamp_is_honored: bool,
}

/// The writer an admitted record names, or `None` for a change that is excluded (old lines 71 to 150). Every
/// rule excludes; none guesses.
pub fn admit_record<A>(record: Option<ChangeRecord<A>>) -> Option<A> {
    let record = record?;
    // Only a person states: a record of a statement under another writer's stamp is excluded (old line 80).
    let class_fits = record.stamp_is_a_persons || record.class != ProcessClass::Stated;
    // A generated birth names a prompt and a trigger; a later edit may omit both (FIX 9810).
    let generated_birth = record.opens_the_text && record.class == ProcessClass::Concluded;
    let birth_is_named = !generated_birth || (record.names_a_prompt && record.trigger_is_valid.is_some());
    let admitted = record.dated_at_its_change && record.stamp_names_its_actor && class_fits && record.trigger_is_valid != Some(false) && record.prompt_rows_are_there && birth_is_named && record.stamp_is_honored;
    record.actor.filter(|_| admitted)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A later edit by an agent, whose record holds every rule.
    fn sound() -> ChangeRecord<u8> {
        ChangeRecord { dated_at_its_change: true, stamp_names_its_actor: true, stamp_is_a_persons: false, class: ProcessClass::Concluded, opens_the_text: false, names_a_prompt: false, prompt_rows_are_there: true, trigger_is_valid: None, actor: Some(7), stamp_is_honored: true }
    }

    #[test]
    fn a_person_states_and_any_other_writer_concludes() {
        assert_eq!((class_of_writer(true), class_of_writer(false)), (ProcessClass::Stated, ProcessClass::Concluded));
    }

    #[test]
    fn a_sound_record_names_its_writer_and_a_missing_one_names_no_one() {
        assert_eq!(admit_record(Some(sound())), Some(7));
        assert_eq!(admit_record::<u8>(None), None, "an unreceipted change is never guessed to be a person's");
        assert_eq!(admit_record(Some(ChangeRecord { stamp_is_a_persons: true, class: ProcessClass::Stated, ..sound() })), Some(7));
    }

    /// Each rule excludes on its own.
    #[test]
    fn each_broken_rule_excludes_the_change() {
        let broken = [
            ChangeRecord { dated_at_its_change: false, ..sound() },
            ChangeRecord { stamp_names_its_actor: false, ..sound() },
            ChangeRecord { class: ProcessClass::Stated, ..sound() },
            ChangeRecord { trigger_is_valid: Some(false), ..sound() },
            ChangeRecord { prompt_rows_are_there: false, ..sound() },
            ChangeRecord { stamp_is_honored: false, ..sound() },
        ];
        for record in broken {
            assert_eq!(admit_record(Some(record.clone())), None, "{record:?}");
        }
    }

    /// FIX 9810: a generated birth names a prompt and a valid trigger; a later edit may omit both; a person's
    /// birth needs neither.
    #[test]
    fn fix_9810_a_generated_birth_names_a_prompt_and_a_trigger() {
        let birth = ChangeRecord { opens_the_text: true, ..sound() };
        assert_eq!(admit_record(Some(birth.clone())), None);
        assert_eq!(admit_record(Some(ChangeRecord { names_a_prompt: true, ..birth.clone() })), None, "a prompt with no trigger");
        assert_eq!(admit_record(Some(ChangeRecord { trigger_is_valid: Some(true), ..birth.clone() })), None, "a trigger with no prompt");
        assert_eq!(admit_record(Some(ChangeRecord { names_a_prompt: true, trigger_is_valid: Some(true), ..birth.clone() })), Some(7));
        assert_eq!(admit_record(Some(ChangeRecord { stamp_is_a_persons: true, class: ProcessClass::Stated, ..birth })), Some(7));
    }

    /// FIX 10930: a stamp whose token resolves to no one (an erased actor, or one of another class) names no
    /// one, whatever else the record says.
    #[test]
    fn fix_10930_a_token_that_resolves_to_no_one_names_no_one() {
        assert_eq!(admit_record(Some(ChangeRecord { actor: None, ..sound() })), None);
    }
}
