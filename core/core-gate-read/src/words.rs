//! The words a refusal of the Gate can end in. A builder adds words for its own module here only
//! through its notes; inside its module it may declare more `pub const` words and list them in
//! its own `words()`; `words()` below joins them at the merge.

use core_base::register::Name;

/// The part is not built yet (the trial's placeholder; no built path may end in it).
pub const NOT_BUILT: Name = Name::new("gate.not_built");
/// No verb of this name is in the table of verbs.
pub const NO_SUCH_VERB: Name = Name::new("gate.no_such_verb");
/// The verb is declared, but its body is not on this machine (it is passed on, or reported).
pub const NOT_AVAILABLE_HERE: Name = Name::new("gate.not_available_here");
/// The same call id came again with a different request (GA-3).
pub const CALL_ID_REUSED: Name = Name::new("gate.call_id_reused");
/// The body's batch no longer matches the vault (GA-6): refused, not merged.
pub const STALE: Name = Name::new("gate.stale");
/// The power was not live any more at the moment of the write (GA-2).
pub const POWER_ENDED: Name = Name::new("gate.power_ended");
/// This copy has not joined a live machine: no send leaves, no work of the image is claimed (GA-10).
pub const COPY_NOT_JOINED: Name = Name::new("gate.copy_not_joined");
/// A body's batch touched a table or a kind that is not its pack's own.
pub const NOT_YOUR_TABLE: Name = Name::new("gate.not_your_table");
/// A read answered with a batch that is not empty.
pub const READ_WROTE: Name = Name::new("gate.read_wrote");
/// The held act is not there, or was already admitted (GA-4).
pub const HELD_ACT_GONE: Name = Name::new("gate.held_act_gone");
/// The key that must sign this act is not kept on this machine.
pub const NO_KEY_HERE: Name = Name::new("gate.no_key_here");
/// "Sign this first": the act is signed by a key on the caller's own device, which this machine does not keep. The
/// Gate keeps the bytes to sign under the call's id; the caller signs exactly those and tells the same call again.
pub const SIGN_THIS_FIRST: Name = Name::new("gate.sign_this_first");
/// The route out may not carry what the call would send (step 2, seam 4).
pub const ROUTE_REFUSED: Name = Name::new("gate.route_refused");
/// The store on disk is not a vault this build can open.
pub const CANNOT_OPEN: Name = Name::new("gate.cannot_open");

/// A pack's body drafted a row of Memory's claim or edge table by hand: such a row enters only as a move of
/// Memory's made it in this act (`state_claim`, `put_entity_with_claims`).
pub const NOT_MEMORYS_MOVE: Name = Name::new("gate.not_memorys_move");
/// A hook before a verb rewrote the input into an act its own pack's Grant does not reach (another place, read
/// from the rewritten input): the act is refused as rewritten.
pub const HOOK_REWROTE_OUT_OF_REACH: Name = Name::new("gate.hook_rewrote_out_of_reach");
/// A blocking hook that had passed an act, asked again for the act as another hook rewrote it, rewrote it once more:
/// the blocking hooks are asked again once, with no loop, and the act is refused.
pub const HOOK_REWROTE_AGAIN: Name = Name::new("gate.hook_rewrote_again");
/// A body's answer names a word for its done act's receipt that its pack did not declare in `words.receipt_words`.
pub const RECEIPT_WORD_NOT_DECLARED: Name = Name::new("gate.receipt_word_not_declared");
/// A body's answer names the model that made its words, or a kit it compiled, and its verb's declaration does not list
/// the effect that allows it (`core_pack_api::body::EFFECT_A_MODEL_ANSWERS`, `EFFECT_COMPILES_A_KIT`; need N4).
pub const MADE_WITH_NOT_DECLARED: Name = Name::new("gate.made_with_not_declared");
/// A body answered with a name of a model that is empty, or longer than a name of the catalogue of models: the act
/// is refused, and no receipt and no try keeps the name (need N4).
pub const MODEL_NAME_OUT_OF_BOUNDS: Name = Name::new("gate.model_name_out_of_bounds");

/// A body's answer states what its act paid (`core_pack_api::Answer::cost`), and the act made no paid read and holds
/// no money on a line: nothing was paid, so no receipt says a cost (need G21).
pub const COST_NOT_PAID: Name = Name::new("gate.cost_not_paid");

/// A held or waiting act that a body started ended because the act of that body ended without waiting on it
/// (refused, done or dropped): an inner act ends with its outer act, and its ask is withdrawn.
pub const OUTER_ACT_ENDED: Name = Name::new("gate.outer_act_ended");

/// TRUST-N7: the verb's own pack cannot read the frame as the verb's input form; the act is refused before it is held,
/// and nothing of the frame is kept.
pub const INPUT_UNREADABLE: Name = Name::new("gate.input_unreadable");

/// Ruling 0015: a write ended in its Owner-only branch, which is closed for this caller, and the risky Setting key `K`
/// opens it (`core_decls::grant::owner_open_key` of the verb called). Its plain why is exactly
/// `An Owner opening is required for <K>.` and names nothing else of the act or its target. A read never ends in it,
/// and no act ends in it while `K` is `true` in force. The caller has `K` back from this word and the verb it called
/// (`core_gate::call::opening_key`), never from the why.
pub const OPENING_REQUIRED: Name = Name::new("gate.opening_required");

pub fn words() -> Vec<Name> {
    vec![
        INPUT_UNREADABLE,
        OPENING_REQUIRED,
        NOT_BUILT, NO_SUCH_VERB, NOT_AVAILABLE_HERE, CALL_ID_REUSED, STALE, POWER_ENDED, COPY_NOT_JOINED,
        NOT_YOUR_TABLE, READ_WROTE, HELD_ACT_GONE, NO_KEY_HERE, SIGN_THIS_FIRST, ROUTE_REFUSED, CANNOT_OPEN,
        NOT_MEMORYS_MOVE, RECEIPT_WORD_NOT_DECLARED, HOOK_REWROTE_OUT_OF_REACH, HOOK_REWROTE_AGAIN,
        OUTER_ACT_ENDED, MADE_WITH_NOT_DECLARED, MODEL_NAME_OUT_OF_BOUNDS, COST_NOT_PAID,
    ]
}
