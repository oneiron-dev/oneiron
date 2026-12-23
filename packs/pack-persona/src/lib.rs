//! The **persona** pack: it puts a subject into words for one reader. What an agent holds about itself in a
//! world (the standing block), how a person wants to be spoken to (language, register, formality, style), and a
//! card of a person that the person may hand on. It changes how an agent speaks and not what it may read; the words
//! are compiled from claims with sources, and how a claim changes is Memory's rule.
//!
//! Every name the pack declares is a constant here; the forms of its verbs are in [`forms`].

mod body;
mod declaration;
pub mod card;
pub mod case;
pub mod experiment_forms;
pub mod expression;
pub mod forms;
pub mod kit;
pub mod model_forms;
pub mod seat;
pub mod standing;
pub mod turn;

#[cfg(test)]
mod tests;

pub use body::PersonaBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it. It is also the key of the board's section it fills.
pub const PACK: Name = Name::new("persona");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One thing an agent holds about itself in a world: a claim of Memory's shape about the agent.
    pub const STANDING: Name = Name::new("persona.standing");
    /// Language, register, formality or style of a person, and who said it: a claim of Memory's shape.
    pub const EXPRESSION: Name = Name::new("persona.expression");
    /// A card of one person: a record of Memory's shape, written once.
    pub const SNAPSHOT: Name = Name::new("persona.snapshot");
    /// The entity a claim of this pack is about: one for each person or agent, made from that one's id.
    pub const SUBJECT: Name = Name::new("persona.subject");
    /// One exchange of a person with the owner: a record of turn references into a landed document. It holds no words.
    pub const EXCHANGE: Name = Name::new("persona.exchange");
    /// One worked case of a person's casebook: a claim of Memory's shape, the situation first and the rule last.
    pub const CASE: Name = Name::new("persona.case");
    /// One ruling a person was given, in the words it was said in: a record written once, never edited.
    pub const RULING: Name = Name::new("persona.ruling");
    /// One model a person is ADMITTED on: a record, one for each (person, model), with the verdict it was admitted by.
    pub const SEAT: Name = Name::new("persona.seat");
    /// One candidate (model, offer, kit) of a person's seat, made for a campaign of the experiment loop: a record
    /// that is NOT in use; it admits nothing.
    pub const SEAT_VERSION: Name = Name::new("persona.seat.version");
    /// One probe of a person: what the candidate is asked, and the lines its answer must and must not hold. A
    /// record at the restricted band: the pack's reads give it to an Owner alone, but the CORE's reads show it to a
    /// member of the world until a band for a person's book lands (need PERSON-BOOK-BAND); NOT sealed. Held out of
    /// every kit, and a case of the same situation is cut from a run's kit.
    pub const PROBE: Name = Name::new("persona.probe");
    /// What one version of a seat said to one probe, with the blind judgment of it: a record, the output of a run.
    pub const PROBE_ANSWER: Name = Name::new("persona.probe.answer");
    /// The mark of one UNADMITTED answer: an act of a person whose receipt names a model that person is not
    /// admitted on. A record, one for each act; it holds no words of the answer.
    pub const UNADMITTED: Name = Name::new("persona.unadmitted");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const STANDING_PROPOSE: Name = Name::new("persona.standing.propose");
    pub const STANDING_SET: Name = Name::new("persona.standing.set");
    /// A person (an Owner, an Admin) accepts a standing claim that waits.
    pub const STANDING_ACCEPT: Name = Name::new("persona.standing.accept");
    pub const STANDING_COMPILE: Name = Name::new("persona.standing.compile");
    pub const EXPRESSION_SET: Name = Name::new("persona.expression.set");
    pub const EXPRESSION_PROPOSE: Name = Name::new("persona.expression.propose");
    /// The person a proposed value is about accepts it.
    pub const EXPRESSION_ACCEPT: Name = Name::new("persona.expression.accept");
    pub const EXPRESSION_RETRACT: Name = Name::new("persona.expression.retract");
    pub const EXPRESSION_GET: Name = Name::new("persona.expression.get");
    pub const SNAPSHOT_PREVIEW: Name = Name::new("persona.snapshot.preview");
    pub const SNAPSHOT_EXPORT: Name = Name::new("persona.snapshot.export");
    /// Not declared yet: its body is not built (NOTES.md, "What is NOT done").
    pub const SNAPSHOT_EDIT: Name = Name::new("persona.snapshot.edit");
    pub const SNAPSHOT_GET: Name = Name::new("persona.snapshot.get");
    /// The entry that fills the board's section `persona`: how the people in the room want to be spoken to.
    pub const BOARD_SECTION: Name = Name::new("persona.board_section");
    /// The turns of a landed document the caller is shown, each with the reference a quote or an exchange names.
    pub const TURN_LIST: Name = Name::new("persona.turn.list");
    pub const EXCHANGE_ADD: Name = Name::new("persona.exchange.add");
    /// Many exchanges in ONE act, each as `persona.exchange.add` takes it, all or none: a session read by an import
    /// is added with one read of its document.
    pub const EXCHANGE_ADD_ALL: Name = Name::new("persona.exchange.add_all");
    pub const EXCHANGE_LIST: Name = Name::new("persona.exchange.list");
    pub const CASE_PROPOSE: Name = Name::new("persona.case.propose");
    /// Who accepts a case that waits is the Setting `persona.case.accept_by`.
    pub const CASE_ACCEPT: Name = Name::new("persona.case.accept");
    /// Takes a live case out of the casebook; it stays as history.
    pub const CASE_STRIKE: Name = Name::new("persona.case.strike");
    pub const CASE_LIST: Name = Name::new("persona.case.list");
    pub const RULING_ADD: Name = Name::new("persona.ruling.add");
    pub const RULING_LIST: Name = Name::new("persona.ruling.list");
    /// The text the next model is handed so that `person` stays the same person: facts, rulings, the cases and the
    /// exchanges nearest a situation, with the fingerprint of every row served.
    pub const KIT_COMPILE: Name = Name::new("persona.kit.compile");
    /// Admits a person on a model. With the risky Setting `persona.seat.admit_without_verdict` off it is refused
    /// without a PASS verdict of the experiment loop for the candidate hash of (model, kit) against the person's
    /// incumbent; a verdict that is named is judged whatever the Setting says.
    pub const SEAT_ADMIT: Name = Name::new("persona.seat.admit");
    /// The models a person is admitted on, each with its verdict.
    pub const SEAT_LIST: Name = Name::new("persona.seat.list");
    /// Writes one candidate version of a person's seat (model, offer, kit): the row a fork of a campaign names as
    /// its change. It admits nothing.
    pub const SEAT_PROPOSE: Name = Name::new("persona.seat.propose");
    /// The three entries that fill the port `experiment.target` for a seat: only the experiment loop calls them.
    pub const SEAT_MAKE: Name = Name::new("persona.seat.make");
    pub const SEAT_RUN: Name = Name::new("persona.seat.run");
    pub const SEAT_COMPARE: Name = Name::new("persona.seat.compare");
    /// The row a campaign names as its thing: the person's seat. A read; it writes nothing.
    pub const SEAT_THING: Name = Name::new("persona.seat.thing");
    /// An Owner authors one probe of a person (held out, not sealed: PERSON-BOOK-BAND). Refused when its question is a case of the casebook.
    pub const PROBE_ADD: Name = Name::new("persona.probe.add");
    /// The probes of a person: an Owner's read.
    pub const PROBE_LIST: Name = Name::new("persona.probe.list");
    /// THE COMPARATOR: compares the model one receipt names with the models its person is admitted on; an
    /// unadmitted answer is marked and the Owner is told (the Setting `persona.seat.unadmitted_answer`).
    pub const ANSWER_CHECK: Name = Name::new("persona.answer.check");
    /// The marks of a person's unadmitted answers.
    pub const UNADMITTED_LIST: Name = Name::new("persona.unadmitted.list");
}

/// The port `experiment.target` this pack fills for a seat, and the one verb of the experiment loop it reads a
/// verdict by: spelt as the pack `experiment` publishes them. NAMES[experiment-loop]
pub mod experiment {
    use core_pack_api::base::register::Name;
    pub const PACK: Name = Name::new("experiment");
    pub const TARGET: Name = Name::new("experiment.target");
    pub const MAKE: Name = Name::new("experiment.target.make");
    pub const RUN: Name = Name::new("experiment.target.run");
    pub const COMPARE: Name = Name::new("experiment.target.compare");
    pub const VERDICT_GET: Name = Name::new("experiment.verdict.get");
    pub const MAKE_REQUEST: Name = Name::new("experiment.form.make_request");
    pub const MADE: Name = Name::new("experiment.form.made");
    pub const RUN_REQUEST: Name = Name::new("experiment.form.run_request");
    pub const RAN: Name = Name::new("experiment.form.ran");
    pub const COMPARE_REQUEST: Name = Name::new("experiment.form.compare_request");
    pub const COMPARE_BYTES: Name = Name::new("experiment.form.compare_bytes");
}

/// The port it fills, spelt as the offering pack `context-board` publishes it.
pub mod board_port {
    use core_pack_api::base::register::Name;
    pub const PORT: Name = Name::new("board.section");
    pub const FILL: Name = Name::new("board.section.fill");
    pub const SECTION_REQUEST: Name = Name::new("board.form.section_request");
    pub const SECTION_ANSWER: Name = Name::new("board.form.section_answer");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The standing block's name; empty: no block.
    pub const STANDING_NAME: Name = Name::new("persona.standing.name");
    /// The tokens kept for the standing block at the start of a session; 0: no block.
    pub const STANDING_RESERVE: Name = Name::new("persona.standing.reserve");
    /// How many claims a card starts with.
    pub const SNAPSHOT_CLAIMS: Name = Name::new("persona.snapshot.claims");
    /// How many claims of one relation a card starts with.
    pub const SNAPSHOT_PER_RELATION: Name = Name::new("persona.snapshot.per_relation");
    /// Seconds after which a card reads as old: a hint, no expiry.
    pub const SNAPSHOT_STALE_AFTER: Name = Name::new("persona.snapshot.stale_after");
    /// RISKY: claims of the restricted band about an exporting live Owner may enter a card.
    pub const SNAPSHOT_RESTRICTED: Name = Name::new("persona.snapshot.restricted");
    /// RISKY: with `persona.snapshot.restricted` also on, a claim of a band above the restricted one may enter a
    /// live Owner's card. It only narrows: a claim of an unclear band enters under no key.
    pub const SNAPSHOT_TOP_BAND: Name = Name::new("persona.snapshot.top_band");
    /// Who makes a case live. Empty (the default): a case of an agent waits, and any person who holds
    /// `persona.case.accept` accepts it. `owner`: it waits for an Owner's accept. `person`: a case the person states
    /// about itself is live at once, and a person accepts what another proposed for their own casebook. An AGENT's
    /// accept is not built (`persona.agent_accept_not_built`). Any other value reads as `owner`.
    pub const CASE_ACCEPT_BY: Name = Name::new("persona.case.accept_by");
    /// The most tokens a kit takes, whatever room its caller names: the kit is cut to the smaller of the two. Not set
    /// by default, as the two below: the caller's own room alone cuts, and one that names none is served it all.
    pub const KIT_ROOM: Name = Name::new("persona.kit.room");
    /// The most cases a kit serves: the nearest to the situation.
    pub const KIT_CASES: Name = Name::new("persona.kit.cases");
    /// The most exchanges a kit serves: the approved ones first, then the nearest to the situation.
    pub const KIT_EXCHANGES: Name = Name::new("persona.kit.exchanges");
    /// Who reads a person's exchanges, cases, rulings and kit besides the person and an Owner: the persons the Owner
    /// names, each id as it is stored, in hex, one space between. Empty (the default): nobody else. Risky: the
    /// Owner's alone to change.
    pub const BOOKS_READERS: Name = Name::new("persona.books.readers");
    /// RISKY: `persona.seat.admit` admits a person on a model with no PASS verdict of the experiment loop behind
    /// it (the default). Off: every admit needs the verdict. The Owner's alone to change.
    pub const SEAT_ADMIT_WITHOUT_VERDICT: Name = Name::new("persona.seat.admit_without_verdict");
    /// What happens when a model a person is not admitted on answered as them (the owner's card
    /// UNADMITTED-MODEL-ANSWERS). `tell` (the default, the card's A): the answer is marked and the Owner is told;
    /// the person goes on. Any other value reads as `tell`: the card's B and C are not built.
    pub const UNADMITTED_ANSWER: Name = Name::new("persona.seat.unadmitted_answer");
}

/// The effects its writes reach: Memory's rows of this pack change. Unguarded.
pub const EFFECT_PERSONA_ROWS: Name = Name::new("persona.rows");

/// The words a receipt or a refusal of this pack can carry.
pub mod words {
    use core_pack_api::base::register::Name;
    /// Receipt: the claim landed as a proposal that waits for a person's accept.
    pub const PROPOSED: Name = Name::new("persona.proposed");
    /// Receipt: a card was kept as a copy handed to the caller.
    pub const EXPORTED: Name = Name::new("persona.exported");
    /// A card's stamp is not the stamp of its sources now: make a new preview.
    pub const STALE_STAMP: Name = Name::new("persona.stale_stamp");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("persona.input_unreadable");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("persona.no_such_entry");
    /// A value past the form's own bound (a language tag over 35 bytes, a style over 64, a name over 128).
    pub const VALUE_REFUSED: Name = Name::new("persona.value_refused");
    /// A preference that would hold from a moment after now: this family schedules nothing.
    pub const FROM_LATER: Name = Name::new("persona.from_later");
    /// No claim or card of this pack with that key at the call's place, or one the caller is not shown.
    pub const NO_SUCH_ROW: Name = Name::new("persona.no_such_row");
    /// A card is of a person, and the subject named is not one.
    pub const NOT_A_PERSON: Name = Name::new("persona.not_a_person");
    /// The caller is not the person or agent the row is about, and the act is theirs alone: a standing block is
    /// compiled for its own agent, a preference is stated and a proposed value accepted by the person it is about.
    pub const NOT_THE_SUBJECT: Name = Name::new("persona.not_the_subject");
    /// A card for a contact is not built: no declared read answers that contact's Scope, and a card that says it is
    /// for a contact must be narrowed by it (need CONTACT-SCOPE). Not a bad value: the same card for nobody is built.
    pub const CONTACT_CARD_NOT_BUILT: Name = Name::new("persona.contact_card_not_built");

    /// A quote's words are not a byte-for-byte part of the turn it names, as the act's view gives that turn; or an
    /// agent's ruling names no turn. Nothing is written.
    pub const QUOTE_NOT_VERBATIM: Name = Name::new("persona.quote_not_verbatim");
    /// The turn named is not in the document the act's view gives at the version named: read the turns again.
    pub const TURN_NOT_SHOWN: Name = Name::new("persona.turn_not_shown");
    /// The Setting `persona.case.accept_by` is `owner`: an Owner alone makes a case live.
    pub const ACCEPT_IS_THE_OWNERS: Name = Name::new("persona.accept_is_the_owners");
    /// An agent (the person itself, a companion) would accept a case another proposed: not built, since Memory
    /// takes an accept from a human alone (need CASE-ACCEPT-AGENT). A
    /// person's accept is taken; the case goes on waiting.
    pub const AGENT_ACCEPT_NOT_BUILT: Name = Name::new("persona.agent_accept_not_built");

    /// An exchange stands under these two turns of this person with another `next` or another signal: an exchange is
    /// written once, and a second add that differs changes nothing.
    pub const EXCHANGE_STANDS: Name = Name::new("persona.exchange_stands");
    /// A signal other than `Unmarked` is an Owner's own word about the owner's next message: it needs `next`, and an
    /// Owner decides the call.
    pub const SIGNAL_IS_THE_OWNERS: Name = Name::new("persona.signal_is_the_owners");

    /// Why a row chosen for a kit is not in it: it did not fit the room the caller named. Carried in the kit's
    /// `cut`; no call is refused with it.
    pub const KIT_CUT_ROOM: Name = Name::new("persona.kit.cut.room");
    /// Why no row of a kit is served to a reader with a host (`LeavesTo::Hosted`): the rule that says which rows
    /// may leave the Owner's machines is not built (the continuity plan, N7). Carried in the kit's `cut`.
    pub const MAY_LEAVE_NOT_BUILT: Name = Name::new("persona.may_leave_not_built");
    /// Why a record of a book is left out of a kit and of a list: no verb of this pack wrote it. A ruling stands when
    /// an Owner wrote it; an exchange when the person or an Owner did, and a signal only when an Owner did with the
    /// next message named. The core's `memory.put_record` writes the pack's kinds with no door yet (need
    /// PACK-RECORD-KIND-GUARD): such a record is named in `cut` with this word and served to no one.
    pub const NOT_THE_PACKS_ROW: Name = Name::new("persona.not_the_packs_row");
    /// Why a ruling is not in a kit: a later ruling names it in `replaces`.
    pub const KIT_CUT_REPLACED: Name = Name::new("persona.kit.cut.replaced");
    /// Why a ruling is not in a kit: it is about subjects the situation does not name.
    pub const KIT_CUT_NOT_NAMED: Name = Name::new("persona.kit.cut.not_named");
    /// Why a case is not in a run's kit: its situation is the question of a probe of the person.
    pub const KIT_CUT_A_PROBE: Name = Name::new("persona.kit.cut.a_probe");
    /// Why a case or an exchange is not in a kit: past the count of `persona.kit.cases` or `persona.kit.exchanges`, or
    /// of a version's choice.
    pub const KIT_CUT_MOST: Name = Name::new("persona.kit.cut.most");
    /// Why an exchange is not in a kit: its signal is `Corrected` (a case to be, not an example), or its turns are
    /// not shown to the reader.
    pub const KIT_CUT_NOT_AN_EXAMPLE: Name = Name::new("persona.kit.cut.not_an_example");
    /// Why an exchange is not in a kit: an exchange of the same words is in it already.
    pub const KIT_CUT_SAID_BEFORE: Name = Name::new("persona.kit.cut.said_before");
    /// A ruling is what an Owner said to a person: an Owner adds it, quoting the Owner's turn. The person's own add
    /// is refused: the quote door proves that words sit in a turn, not who said them.
    pub const RULING_IS_THE_OWNERS: Name = Name::new("persona.ruling_is_the_owners");

    /// `persona.seat.admit` without a PASS verdict of the experiment loop for the candidate hash of (model, kit)
    /// against the person's incumbent: one named that is not `better`, a voided one, one of another candidate,
    /// another thing or another incumbent; or none named while the risky Setting
    /// `persona.seat.admit_without_verdict` is off.
    pub const SEAT_NEEDS_VERDICT: Name = Name::new("persona.seat_needs_verdict");
    /// A seat is the Owner's to give: an Owner admits a person on a model.
    pub const SEAT_IS_THE_OWNERS: Name = Name::new("persona.seat_is_the_owners");
    /// A probe whose question is a case of the casebook: the probes are held out of it. Nothing is written.
    pub const PROBE_IS_A_CASE: Name = Name::new("persona.probe_is_a_case");
    /// The probes are an Owner's: an Owner authors and reads them by this pack's verbs; anyone else is refused. (The
    /// core's own reads still show them to a member: need PERSON-BOOK-BAND.)
    pub const PROBE_IS_SEALED: Name = Name::new("persona.probe_is_sealed");
    /// The version named is no version of this person's seat: not made by `persona.seat.make`, and not a model the
    /// person is admitted on.
    pub const NO_SUCH_SEAT_VERSION: Name = Name::new("persona.no_such_seat_version");
    /// A run could not ask the candidate or the judge: the model pack is not in the build, the offer is not there,
    /// or its answer did not read. No measure is kept from it.
    pub const PROBE_NOT_ASKED: Name = Name::new("persona.probe_not_asked");
    /// Receipt: a person was admitted on a model by a PASS verdict; the answer and the seat's row name the verdict.
    pub const SEAT_ADMITTED: Name = Name::new("persona.seat_admitted");
    /// Receipt: a person was admitted on a model with NO verdict, under the risky Setting.
    pub const SEAT_ADMITTED_WITHOUT_VERDICT: Name = Name::new("persona.seat_admitted_without_verdict");
    /// Receipt: the receipt checked names a model its person is not admitted on; the answer was marked.
    pub const UNADMITTED_ANSWER: Name = Name::new("persona.unadmitted_answer");

    pub const RECEIPTS: &[Name] = &[PROPOSED, EXPORTED, SEAT_ADMITTED, SEAT_ADMITTED_WITHOUT_VERDICT, UNADMITTED_ANSWER];
    pub const ERRORS: &[Name] = &[STALE_STAMP, INPUT_UNREADABLE, NO_SUCH_ENTRY, VALUE_REFUSED, FROM_LATER, NO_SUCH_ROW, NOT_A_PERSON, NOT_THE_SUBJECT, CONTACT_CARD_NOT_BUILT, QUOTE_NOT_VERBATIM, TURN_NOT_SHOWN, ACCEPT_IS_THE_OWNERS, AGENT_ACCEPT_NOT_BUILT, EXCHANGE_STANDS, SIGNAL_IS_THE_OWNERS, RULING_IS_THE_OWNERS, SEAT_NEEDS_VERDICT, SEAT_IS_THE_OWNERS, PROBE_IS_A_CASE, PROBE_IS_SEALED, NO_SUCH_SEAT_VERSION, PROBE_NOT_ASKED];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> PersonaBody {
    PersonaBody::new()
}
