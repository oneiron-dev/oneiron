//! What the word of a refusal means, for a seat that asks `help` about one it was handed (`e.word` of a `Denied`).
//!
//! The table is closed, and a word is looked up whole. A name that only begins like one of them (`grant.give_role`) is
//! none of them: it is refused as any name that is not there, so nothing tells a seat of a verb it was not granted. No
//! line names a verb, for the same reason.

/// What `word` says of the call it refused, and what to do about it.
pub(super) fn meaning(word: &str) -> Option<&'static str> {
    let known = REFUSALS.iter().find(|(known, _)| *known == word);
    known.map(|(_, says)| *says)
}

pub(super) const REFUSALS: &[(&str, &str)] = &[
    (
        "checkin.already_settled",
        "This ask was answered before; the first valid answer stands.",
    ),
    (
        "checkin.held",
        "The call waits for a person's answer, and nothing is done yet. It is no failure: do not \
        send it again.",
    ),
    (
        "checkin.no_such_ask",
        "No ask of that name waits. Read the asks that are open, and take the name from there.",
    ),
    (
        "checkin.not_own_ask",
        "Only an Owner, or the one who made an ask, may take it back.",
    ),
    (
        "checkin.sudo_lapsed",
        "The act needs a fresh proof of who you are, and the last one has lapsed. The person signs \
        in again.",
    ),
    (
        "codemode.diverged",
        "On its resume, the program made a call that differs from the one the run had made at that \
        number. Start a new run; a program that is resumed must make the same calls in the same \
        order.",
    ),
    (
        "codemode.input_unreadable",
        "The fields of the run do not read as its input form, or the program is no text.",
    ),
    (
        "codemode.no_result",
        "The run has not finished, so it has no output yet.",
    ),
    (
        "codemode.not_your_run",
        "You may see this run, but another started it: only they may resume or cancel it.",
    ),
    (
        "codemode.program_failed",
        "The program threw an error, or ran out of time or memory. The run's output says why.",
    ),
    (
        "codemode.review_needed",
        "The code comes from outside the vault, so a reviewer must pass it before it runs. The \
        Setting codemode.outside_code.review decides that.",
    ),
    (
        "codemode.run_ended",
        "The run has ended, so there is nothing to resume. Start a new one.",
    ),
    (
        "codemode.script_refused",
        "The program was refused before it ran: it does not parse, or it uses what a program may \
        not.",
    ),
    (
        "codemode.unknown_run",
        "No run of that id is shown to you at this place. Check the id and the place.",
    ),
    (
        "gate.actor_not_a_person",
        "Only a person may make this call, not a machine or a pack.",
    ),
    (
        "gate.actor_not_in",
        "Whoever made the call is not a member of this vault, or is one no more.",
    ),
    (
        "gate.ask_denied",
        "A person was asked about this call and said no. Do not send it again unchanged.",
    ),
    (
        "gate.call_id_reused",
        "Another request was sent under this call's name before. Give a new request a name of its \
        own.",
    ),
    (
        "gate.direct_only",
        "This verb must be called directly by its caller: neither a program nor a bridge may call \
        it.",
    ),
    (
        "gate.input_unreadable",
        "The input does not read as the verb's input form. Compare its fields with the type that \
        help shows for the verb.",
    ),
    (
        "gate.needs_root",
        "The act belongs in the log of who may do what, and this vault has no root key to begin \
        that log with.",
    ),
    (
        "gate.nested_act_held",
        "A call made inside this one waits for a person's answer, so this one could not go on.",
    ),
    (
        "gate.nested_too_deep",
        "Too many calls stood inside one another. Make fewer of them from within another call.",
    ),
    (
        "gate.no_key_here",
        "The key that must sign this act is not kept on this machine. Make the call where that key \
        is.",
    ),
    (
        "gate.no_such_verb",
        "No verb of that name is in force, or only the vault itself calls it. Search help for the \
        name.",
    ),
    (
        "gate.not_available_here",
        "The verb is declared, but its code is not on this machine. Try another machine, or ask an \
        Owner to update the pack.",
    ),
    (
        "gate.not_own_row",
        "The call changes only what you wrote yourself, and another wrote this.",
    ),
    (
        "gate.opening_required",
        "Only an Owner may do this until an Owner opens it. The message names the Setting that \
        opens it.",
    ),
    (
        "gate.outside_the_place",
        "What the input names lies outside the place the call was made at. Call at a place that \
        holds it.",
    ),
    (
        "gate.owners_only",
        "Only an Owner of the vault is given this.",
    ),
    (
        "gate.power_ended",
        "Your Grant for this ended before the write was made. Ask an Owner for a new one.",
    ),
    (
        "gate.row_missing",
        "The row that the input names is not on this machine, or does not read. Check its id.",
    ),
    (
        "gate.row_of_a_packs_kind",
        "The row belongs to a pack. Archive or delete it with that pack's own verbs.",
    ),
    (
        "gate.run_narrowed",
        "This run was given fewer rights than its agent has, and the call lies outside them.",
    ),
    (
        "gate.runner_answer_not_kept",
        "On the resume, the answer of an earlier call was no longer kept. What that call did is \
        done: read it anew.",
    ),
    (
        "gate.runner_answer_withheld",
        "On the resume, the answer of an earlier call may not be shown to you now. What that call \
        did is done.",
    ),
    (
        "gate.runner_import_held",
        "A call of the program waits for a person's answer: a hold, not a refusal. Catch Held, or \
        resume the run once it is answered.",
    ),
    (
        "gate.runner_import_not_named",
        "The program called a verb that its imports do not name. Add its dotted name to imports; \
        where a run names none, it may call every verb you are granted, and no other.",
    ),
    (
        "gate.send_outcome_unknown",
        "The call was sent out, and nobody can tell whether it arrived. Look before you send it \
        again.",
    ),
    (
        "gate.stale",
        "The vault changed between the read and the write, so nothing was written. Read again, \
        then call again.",
    ),
    (
        "gate.unknown_kind",
        "The input names a kind of row that this vault does not declare. Check how the kind is \
        spelled, and that the pack which declares it is installed.",
    ),
    (
        "gate.verb_input_unreadable",
        "The input does not read as the verb's input form. Compare its fields with the type that \
        help shows for the verb.",
    ),
    (
        "grant.giver_lacks_power",
        "You can give only what you hold there yourself and may pass on.",
    ),
    (
        "grant.missing_power",
        "Your Grant does not give you this verb at the place you called it at. Call at a place \
        where you hold it, or ask an Owner for it.",
    ),
    (
        "grant.not_standing",
        "The one who called, or the one who was to be given something, is not in the vault.",
    ),
    (
        "grant.outside_place",
        "Your Grant does not reach the place you called at. Call at a place it covers, or ask an \
        Owner to widen it.",
    ),
    ("grant.own_widening", "Nobody may widen their own Grant."),
    ("grant.owner_only", "Only an Owner may do this."),
    (
        "grant.paused",
        "Your Grant was paused because it went unused for long. An Owner can give it again.",
    ),
    (
        "help.refused",
        "What help was asked does not read, or names nothing you hold. Its message says which. Ask \
        help with no field for your branches.",
    ),
    (
        "host.code_guest_trapped",
        "The program ended with an error it did not catch, such as a refused call. The run's \
        output holds the message and the line.",
    ),
    (
        "host.door_frame",
        "The input was not the verb's input form, so the call was not made. The message names the \
        field.",
    ),
    (
        "memory.changed_since",
        "What you meant to change has changed since you read it. Read it again, then decide.",
    ),
    (
        "memory.no_such_row",
        "No such row is there, or you may not see it; the two are answered alike. Check the id and \
        the place.",
    ),
    (
        "memory.not_found",
        "Nothing is there by that id, or you may not see it. Check the id and the place.",
    ),
    (
        "memory.not_shown",
        "The row is not shown any more: it was archived, deleted, erased or sealed.",
    ),
    (
        "memory.row_exists",
        "A row of that id is there already, and a record is never written twice.",
    ),
    (
        "setting.place_not_admitted",
        "This Setting cannot be set at that kind of place.",
    ),
    (
        "setting.risky_needs_owner",
        "This Setting is risky: only an Owner, or whoever an Owner gave it to by name, may change \
        it.",
    ),
    (
        "setting.unknown_key",
        "No Setting of that name is declared. Check how the key is spelled.",
    ),
    (
        "setting.wrong_type",
        "The value is not of the type this Setting takes.",
    ),
];
