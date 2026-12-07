//! The declaration and the pure parts on their own. Each old numbered fix a ported rule keeps is a case a property
//! produces.

use crate::cut::{Bounds, SizeRefusal, cut};
use crate::declaration::{declaration, requests};
use crate::forms::{BatchRow, BatchState, Reason, ReceiptRow, ReceiptState, Span, StagedMessage, StagedPiece};
use crate::receipts::{Applied, apply, withdrawal_done};
use crate::select::{Author, Judge, Part, Source, Speaker, Subject, select, speaker};
use crate::{batch, keys, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::decls::setting::SetBy;
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;
use std::collections::BTreeSet;

const T: Purpose = Purpose::new("share.unit_test");

fn id(n: u8) -> Id {
    Id::of(T, &[&[n]])
}

/// The declaration's pin is stable, and the one key that stands before a secret leaving is RISKY and off.
#[test]
fn the_declaration_pins_the_same_and_only_share_on_is_risky() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    let risky: Vec<_> = d.keys.iter().filter(|k| k.set_by == SetBy::Risky).map(|k| k.name.clone()).collect();
    assert_eq!(risky, vec![keys::ON]);
}

/// What the declaration says is true of the verbs: the assemble names no undo (the skip withdraws no hold of the
/// Gate's yet, SHARE-DELAY-WINDOW); the send shows to a contact (the intake); the install's one ask names `share.on`.
#[test]
fn the_declaration_says_only_what_the_verbs_do() {
    use core_pack_api::{Access, ShownTo, Undo};
    let d = declaration();
    let verb = |name| d.verbs.iter().find(|v| v.name == name).unwrap();
    assert!(matches!(&verb(crate::verbs::ASSEMBLE).access, Access::Write { undo: Undo::Unstated, .. }));
    assert_eq!(verb(crate::verbs::SEND).shows_to, ShownTo::Input { people: false, contacts: true });
    assert_eq!(d.risky_asked.iter().map(|a| a.key.clone()).collect::<Vec<_>>(), vec![keys::ON]);
}

/// Sentence 9, the loss "money leaving": no request pays and no verb makes money leave; the tag model is the pack
/// `model`'s nested call, and no request of this pack goes to a model.
#[test]
fn the_losses_money_leaving_no_request_pays_and_no_verb_moves_money() {
    let d = declaration();
    assert!(d.verbs.iter().all(|v| v.money.is_none()));
    assert!(requests().iter().all(|r| r.class != RequestClass::Pay && r.host == crate::intake::HOST));
}

struct Vaults {
    private: BTreeSet<Id>,
    out: BTreeSet<Id>,
    gone: BTreeSet<Id>,
}

impl Judge for Vaults {
    fn world_reads_everywhere(&self, world: &Id) -> bool {
        !self.private.contains(world)
    }
    fn person_is_live(&self, person: &Id) -> bool {
        !self.gone.contains(person)
    }
    fn person_is_out(&self, person: &Id) -> bool {
        self.out.contains(person)
    }
}

fn part(n: u8, speaker: Speaker) -> Part {
    Part { message: vec![n], speaker, imported: false, visible: true, carries_metadata: false, world: Some(id(100)) }
}

fn room(parts: Vec<Part>, members: Vec<Id>) -> Source {
    Source { key: b"room".to_vec(), hidden_or_unreadable: false, imported: false, world: Some(id(100)), off_the_record: false, member_persons: members, parts }
}

/// Old `source.rs` 185 to 196 and 371 to 421: a hidden, deleted, foreign or unreadable room gives nothing; an
/// imported room imports every message; a message is imported when its turn has no stamp or an imported one, its room
/// is imported, or it is not the system's and has no writer.
#[test]
fn a_hidden_unreadable_or_imported_room_gives_nothing_and_unstamped_turns_import() {
    use crate::select::imported;
    let shared = room(vec![part(1, Speaker::Person(id(1))), part(2, Speaker::Agent)], vec![id(1)]);
    let whole = |reason| vec![crate::forms::Removal { source: b"room".to_vec(), message: None, span: None, reason }];
    assert_eq!(select(&Source { hidden_or_unreadable: true, ..shared.clone() }, &open()), (None, whole(Reason::HiddenOrImported)));
    let (none, removals) = select(&Source { imported: true, ..shared.clone() }, &open());
    assert!(none.is_none() && removals.len() == 2 && removals.iter().all(|r| r.reason == Reason::HiddenOrImported));
    assert!(select(&shared, &open()).0.is_some(), "the same room, readable and not imported, gives");
    let one = [id(1)];
    assert!(imported(None, false, Author::User, &one), "a turn with no stamp, or one that does not read");
    assert!(imported(Some(true), false, Author::User, &one), "a turn stamped imported");
    assert!(imported(Some(false), true, Author::Companion, &one), "an imported room");
    assert!(imported(Some(false), false, Author::User, &[]), "no writer");
    assert!(!imported(Some(false), false, Author::System, &[]), "the system's own message needs no writer");
    assert!(!imported(Some(false), false, Author::User, &one));
}

fn open() -> Vaults {
    Vaults { private: BTreeSet::new(), out: BTreeSet::new(), gone: BTreeSet::new() }
}

/// FIX 7129: a person's `user` message counts only in a turn stamped by that person or by no actor; an unstamped
/// turn, another person's stamp, several writers, a counterparty and a system row are unproven.
#[test]
fn a_speaker_is_proved_by_one_writer_and_the_turns_own_stamp() {
    let (ann, bob) = (id(1), id(2));
    let p = Some(Subject::Person(ann));
    assert_eq!(speaker(Author::User, &[ann], p, Some(Some(ann))), Speaker::Person(ann));
    assert_eq!(speaker(Author::User, &[ann], p, Some(None)), Speaker::Person(ann));
    assert_eq!(speaker(Author::User, &[ann], p, None), Speaker::Unproven);
    assert_eq!(speaker(Author::User, &[ann], p, Some(Some(bob))), Speaker::Unproven);
    assert_eq!(speaker(Author::User, &[ann, bob], p, Some(None)), Speaker::Unproven);
    assert_eq!(speaker(Author::User, &[ann, ann], p, Some(None)), Speaker::Person(ann), "the same writer twice is one writer");
    assert_eq!(speaker(Author::Counterparty, &[ann], p, Some(None)), Speaker::Unproven);
    assert_eq!(speaker(Author::System, &[ann], p, Some(None)), Speaker::System);
    assert_eq!(speaker(Author::Companion, &[ann], Some(Subject::Agent), None), Speaker::Agent);
    assert_eq!(speaker(Author::Companion, &[ann], None, None), Speaker::Unproven, "no live actor");
}

/// A person who left: their one-on-one with agents drops whole, agents' replies included; in a room with two
/// humans only their own messages drop. A private world gives nothing; talk off the record gives nothing.
#[test]
fn a_person_out_a_private_world_and_talk_off_the_record_give_what_the_rules_say() {
    let (ann, bob) = (id(1), id(2));
    let mut judge = open();
    judge.out.insert(ann);
    let alone = room(vec![part(1, Speaker::Person(ann)), part(2, Speaker::Agent)], vec![ann]);
    let (picked, removals) = select(&alone, &judge);
    assert!(picked.is_none() && removals.len() == 1 && removals[0].message.is_none() && removals[0].reason == Reason::PersonOut);
    let shared = room(vec![part(1, Speaker::Person(ann)), part(2, Speaker::Person(bob)), part(3, Speaker::Agent)], vec![ann, bob]);
    let (picked, removals) = select(&shared, &judge);
    assert_eq!(picked.unwrap().messages, vec![vec![2], vec![3]]);
    assert_eq!(removals.iter().map(|r| (r.message.clone(), r.reason)).collect::<Vec<_>>(), vec![(Some(vec![1]), Reason::PersonOut)]);
    let mut private = open();
    private.private.insert(id(100));
    assert_eq!(select(&shared, &private).1[0].reason, Reason::PrivateWorld);
    let off = Source { off_the_record: true, ..shared.clone() };
    assert_eq!(select(&off, &open()).1[0].reason, Reason::OffTheRecord);
    let unplaced = Source { world: None, ..shared };
    assert_eq!(select(&unplaced, &open()).1[0].reason, Reason::PrivateWorld, "a source with no world: whether it is private is unknown");
}

fn any_speaker() -> impl Strategy<Value = Speaker> {
    prop_oneof![(0u8..4).prop_map(|n| Speaker::Person(id(n))), Just(Speaker::Agent), Just(Speaker::Unproven), Just(Speaker::System)]
}

fn any_part() -> impl Strategy<Value = (Speaker, bool, bool, bool, bool)> {
    (any_speaker(), any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>())
}

/// A batch is one UTC calendar month; a moment past the four-digit calendar reads as the last month.
#[test]
fn a_batch_is_named_by_its_utc_month() {
    assert_eq!(batch::month_of(Moment(0)), "1970-01");
    assert_eq!(batch::month_of(Moment(1_796_083_199_999)), "2026-11", "the last millisecond of November 2026");
    assert_eq!(batch::month_of(Moment(1_796_083_200_000)), "2026-12");
    assert_eq!(batch::month_of(Moment(u64::MAX)), "9999-12");
    assert_ne!(batch::batch_id("2026-11"), batch::batch_id("2026-12"));
}

proptest! {
    /// Months sort as the moments they come from.
    #[test]
    fn months_sort_as_their_moments(a in 0u64..300_000_000_000_000, b in 0u64..300_000_000_000_000) {
        let (ma, mb) = (batch::month_of(Moment(a)), batch::month_of(Moment(b)));
        prop_assert_eq!(ma.len(), 7);
        if a <= b { prop_assert!(ma <= mb); }
    }

    /// Every message of a source is either selected or removed with a reason, never both and never lost; nothing
    /// imported, hidden, with a passenger, unproven, of the system or of a person out is selected.
    #[test]
    fn every_message_is_selected_or_removed_with_its_reason(parts in prop::collection::vec(any_part(), 0..12), out in prop::collection::btree_set(0u8..4, 0..3)) {
        let parts: Vec<Part> = parts.into_iter().enumerate().map(|(i, (speaker, imported, hidden, passenger, unplaced))| Part {
            message: vec![i as u8], speaker, imported, visible: !hidden, carries_metadata: passenger, world: (!unplaced).then(|| id(100)),
        }).collect();
        let judge = Vaults { private: BTreeSet::new(), out: out.iter().map(|n| id(*n)).collect(), gone: BTreeSet::new() };
        let source = room(parts.clone(), vec![]);
        let (picked, removals) = select(&source, &judge);
        let whole = removals.iter().any(|r| r.message.is_none());
        let picked = picked.map(|p| p.messages).unwrap_or_default();
        for p in &parts {
            let removed = removals.iter().any(|r| r.message.as_ref() == Some(&p.message));
            let chosen = picked.contains(&p.message);
            prop_assert!(!(removed && chosen));
            prop_assert!(whole || removed || chosen, "a message vanished without a reason");
            if chosen {
                prop_assert!(!p.imported && p.visible && !p.carries_metadata && p.world.is_some());
                prop_assert!(matches!(p.speaker, Speaker::Agent) || matches!(p.speaker, Speaker::Person(x) if !judge.out.contains(&x)));
            }
        }
    }

    /// The cut puts every piece in exactly one request, in order; a request holds at most the bound of pieces, and
    /// keeps within the bound of bytes unless it holds one piece alone (there is none smaller).
    #[test]
    fn the_cut_puts_every_piece_once_in_order_within_the_bounds(sizes in prop::collection::vec(0u64..500, 0..40), base in 0u64..50, bytes in 1u64..1500, pieces in 1u64..8) {
        let bounds = Bounds { request_bytes: bytes, pieces_per_request: pieces, ..Bounds::OPEN };
        let requests = cut(&sizes, base, bounds);
        let flat: Vec<usize> = requests.iter().flatten().copied().collect();
        prop_assert_eq!(flat, (0..sizes.len()).collect::<Vec<_>>());
        for r in &requests {
            prop_assert!(!r.is_empty() && r.len() as u64 <= pieces);
            let total = base + r.iter().map(|i| sizes[*i]).sum::<u64>() + (r.len() as u64 - 1);
            prop_assert!(r.len() == 1 || total <= bytes);
        }
    }

    /// A bound only tightens, never below 1; a refusal that advertises nothing stricter halves the dimension it
    /// names, the request bytes when it names none.
    #[test]
    fn a_bound_only_tightens_after_a_refusal_for_size(start in 1u64..1_000_000, n in 1u64..64, advertised in prop::option::of(1u64..2_000_000), named in prop::option::of(prop_oneof![Just("max_pieces_per_batch".to_string()), Just("max_part_bytes".to_string()), Just("max_items_per_page".to_string()), Just("request_bytes".to_string()), Just("other".to_string())])) {
        // Old `window.rs` `split`: the four bounds advertised are taken where stricter; when nothing tightened, the
        // dimension named halves (the request bytes when it names none it knows); never below 1.
        let mut bounds = Bounds { request_bytes: start, part_bytes: start, items_per_page: n, pieces_per_request: n };
        let before = bounds;
        let refusal = SizeRefusal { max_request_bytes: advertised, dimension: named.clone(), ..SizeRefusal::default() };
        let moved = bounds.split(&refusal);
        prop_assert!(bounds.request_bytes <= before.request_bytes && bounds.part_bytes <= before.part_bytes && bounds.items_per_page <= before.items_per_page && bounds.pieces_per_request <= before.pieces_per_request);
        prop_assert!(bounds.request_bytes >= 1 && bounds.part_bytes >= 1 && bounds.items_per_page >= 1 && bounds.pieces_per_request >= 1);
        prop_assert_eq!(moved, bounds != before);
        if advertised.is_none_or(|a| a >= start) {
            match named.as_deref() {
                Some("max_pieces_per_batch") => prop_assert_eq!(bounds.pieces_per_request, (n / 2).max(1)),
                Some("max_part_bytes") => prop_assert_eq!(bounds.part_bytes, (start / 2).max(1)),
                Some("max_items_per_page") => prop_assert_eq!(bounds.items_per_page, (n / 2).max(1)),
                _ => prop_assert_eq!(bounds.request_bytes, (start / 2).max(1)),
            }
        }
    }
}

proptest! {
    /// Old `stream.rs` `within_cap` (FIX 7415, FIX 7468): a head that fits stays as it is; one over the cap digests
    /// the model first, cut on a character boundary, then the stack; a stack no longer than its digest keeps its own
    /// value; nothing is dropped, and the head fits whenever the smallest form fits.
    #[test]
    fn a_head_over_the_cap_digests_its_model_then_its_stack(model in "\\PC{0,300}", stack in prop::option::of("\\PC{0,300}"), base in 0usize..9_000) {
        use crate::cut::{HEAD_JSON_MAX, MODEL_PREVIEW_CHARS, digest_form, head_within_cap};
        let len = |m: &str, s: Option<&str>| base + m.len() + s.map_or(0, str::len);
        let (m, s) = head_within_cap(model.clone(), stack.clone(), len);
        if len(&model, stack.as_deref()) <= HEAD_JSON_MAX {
            prop_assert_eq!((&m, &s), (&model, &stack));
        } else {
            prop_assert!(m.starts_with("blake3:") && m.len() >= 72 && model.starts_with(&m[72..]) && m[72..].chars().count() <= MODEL_PREVIEW_CHARS);
            prop_assert!(m.starts_with(&digest_form(&model, 0)));
            if s != stack {
                prop_assert_eq!(&m, &digest_form(&model, 0), "the stack is cut only after the model's preview is gone");
                let st = stack.clone().unwrap();
                prop_assert!(st.len() > digest_form(&st, 0).len() && s.as_deref().unwrap().starts_with(&digest_form(&st, 0)));
            }
            let smallest = len(&digest_form(&model, 0), stack.as_deref().map(|st| if st.len() > digest_form(st, 0).len() { digest_form(st, 0) } else { st.to_string() }).as_deref());
            if smallest <= HEAD_JSON_MAX {
                prop_assert!(len(&m, s.as_deref()) <= HEAD_JSON_MAX);
            }
        }
    }
}

fn receipt(state: ReceiptState, revision: u64, at: u64) -> ReceiptRow {
    ReceiptRow { batch: id(9), code: "c".into(), state, signed_by: "k".into(), at, revision, reason: None, fenced: false }
}

/// Only a strictly newer revision moves a piece; an exact repeat is idempotent; another receipt at an applied
/// revision applies nothing; a receipt for a scope this vault did not use is refused; FIX 7469: `Unknown` at a lower
/// revision, signed no earlier, is the new baseline; `unknown` never stands in for `removed`; FIX 7414: rejected,
/// conflict and invalid are final.
#[test]
fn a_signed_receipt_moves_a_piece_only_by_the_old_rules() {
    let mut held = None;
    assert_eq!(apply(&mut held, &receipt(ReceiptState::Accepted, 3, 10), true), Applied::Applied);
    assert_eq!(apply(&mut held, &receipt(ReceiptState::Accepted, 3, 10), true), Applied::Repeated);
    assert_eq!(apply(&mut held, &receipt(ReceiptState::Stored, 3, 10), true), Applied::Contradicted);
    assert_eq!(apply(&mut held, &receipt(ReceiptState::Stored, 2, 11), true), Applied::Repeated);
    assert_eq!(apply(&mut held, &receipt(ReceiptState::Unknown, 1, 9), true), Applied::Repeated, "signed earlier: not a baseline");
    assert_eq!(apply(&mut held, &receipt(ReceiptState::Unknown, 1, 10), true), Applied::Applied, "FIX 7469");
    assert_eq!(held.as_ref().map(|h| (h.state, h.revision)), Some((ReceiptState::Unknown, 1)));
    assert_eq!(apply(&mut held, &receipt(ReceiptState::Removed, 9, 12), false), Applied::ForeignScope);
    assert!(!withdrawal_done(held.as_ref().map(|h| h.state)), "unknown is not removed");
    assert_eq!(apply(&mut held, &receipt(ReceiptState::Removed, 9, 12), true), Applied::Applied);
    assert!(withdrawal_done(held.as_ref().map(|h| h.state)));
    assert!(ReceiptState::Rejected.is_final() && ReceiptState::Conflict.is_final() && ReceiptState::InvalidSubmission.is_final() && !ReceiptState::Accepted.is_final());
}

/// A code the intake signed final is never uploaded again (old `shipper.rs`, FIX 7414), even when a later lower
/// `Unknown` (FIX 7469) moves its state back; a signed removal after it is still taken.
#[test]
fn a_code_signed_final_is_never_uploaded_again() {
    use crate::receipts::may_upload;
    let mut held = None;
    assert!(may_upload(held.as_ref()));
    apply(&mut held, &receipt(ReceiptState::Rejected, 3, 10), true);
    assert!(!may_upload(held.as_ref()));
    assert_eq!(apply(&mut held, &receipt(ReceiptState::Unknown, 1, 11), true), Applied::Applied);
    assert_eq!(held.as_ref().map(|r| r.state), Some(ReceiptState::Unknown));
    assert!(!may_upload(held.as_ref()), "the fence stands apart from the receipts' order");
    assert_eq!(apply(&mut held, &receipt(ReceiptState::Removed, 4, 12), true), Applied::Applied, "a signed removal is taken");
    assert!(!may_upload(held.as_ref()));
}

/// The job's cadence misses no UTC month: from the last day of January, its looks reach February (a fixed
/// thirty-day period went from 31 Jan to 2 Mar).
#[test]
fn the_jobs_looks_reach_every_utc_month() {
    use crate::declaration::defaults::LOOK_MS;
    use core_pack_api::decls::schedule::When;
    let jan_31 = 1_769_817_600_000u64; // 2026-01-31T00:00:00Z
    let months: BTreeSet<String> = (0..40).map(|n| batch::month_of(Moment(jan_31 + n * LOOK_MS))).collect();
    assert_eq!(months.into_iter().collect::<Vec<_>>(), vec!["2026-01", "2026-02", "2026-03"]);
    let d = declaration();
    assert_eq!(d.jobs[0].when, When::Every { period_ms: LOOK_MS }, "the daily look is the job's own, not a person's key");
    let every = d.keys.iter().find(|k| k.name == keys::EVERY).unwrap();
    assert_eq!(every.default, core_pack_api::decls::setting::Value::Text("month".into()), "the brief's key: Text, one month");
}

/// A turn stamped for a known agent reads as a stamp with no actor, so its person's message is proved; an actor the
/// vault does not know yet is kept, and a person's message under it stays unproven (old `source.rs`, FIX 7129).
#[test]
fn a_stamp_naming_a_known_non_person_reads_as_no_actor_and_an_unknown_id_is_kept() {
    use crate::select::person_stamp;
    let (person, agent, unknown) = (id(1), id(2), id(3));
    let known_agent = |a: &Id| *a == agent;
    let stamped = |actor| speaker(Author::User, &[person], Some(Subject::Person(person)), person_stamp(Some(Some(actor)), known_agent));
    assert_eq!(stamped(agent), Speaker::Person(person));
    assert_eq!(stamped(unknown), Speaker::Unproven);
    assert_eq!(stamped(person), Speaker::Person(person));
    assert_eq!(person_stamp(None, known_agent), None, "an unstamped turn stays unstamped");
}

/// The rows as the brief has them: a piece holds content and is a record of Memory's (an erase reaches it, the view
/// narrows it), with no reader rule of its own; a batch and a code name keys of the vault and stay on the home
/// machine; a receipt travels.
#[test]
fn a_piece_is_a_record_of_memorys_and_a_batch_and_a_code_stay_home() {
    use crate::kinds;
    use core_pack_api::rows::memory::TABLE_RECORD;
    use core_pack_api::rows::store::{ReaderRule, Shape};
    let decl = declaration();
    let kind = |name| decl.kinds.iter().find(|k| k.name == name).unwrap().clone();
    let piece = kind(kinds::PIECE);
    assert_eq!((piece.shape, piece.table, piece.readers), (Shape::Record, TABLE_RECORD, ReaderRule::Undeclared));
    assert!(!kind(kinds::BATCH).travels() && !kind(kinds::CODE).travels(), "a batch and a code stay on the home machine");
    assert!(kind(kinds::RECEIPT).travels());
}

fn staged(piece: &[u8], source: &[u8], messages: &[(&[u8], u32)]) -> StagedPiece {
    StagedPiece { piece: piece.to_vec(), source: source.to_vec(), messages: messages.iter().map(|(m, len)| StagedMessage { message: m.to_vec(), len: *len }).collect() }
}

fn a_batch() -> BatchRow {
    let pieces = vec![staged(b"p1", b"s1", &[(b"m1", 22), (b"m2", 9)]), staged(b"p2", b"s2", &[(b"m3", 5)])];
    BatchRow { month: "2026-12".into(), state: BatchState::InPreview, sources: vec![b"s1".to_vec(), b"s2".to_vec()], removals: vec![], pieces, assembled_at: Moment(0), sends_at: Some(Moment(7)), held_send: None, intake_batch: None, withdrawal: None, purge_owed: vec![] }
}

/// What an Admin takes out is taken out of the batch in preview, judged against the staged pieces; no verb adds
/// text; a batch out of preview takes no change; a skip owes every piece to the purge; a sent batch is not sent
/// again; "sent" needs the intake's proof.
#[test]
fn a_batch_changes_only_in_preview_and_is_settled_sent_only_on_proof() {
    let mut row = a_batch();
    assert_eq!(batch::take_out(&mut row, b"s1", Some(b"m9")), Err(words::NOT_IN_BATCH), "a message no staged piece holds");
    assert_eq!(batch::redact(&mut row, b"s2", b"m1", Span { from: 0, len: 1 }), Err(words::NOT_IN_BATCH), "a message of another source");
    assert_eq!(batch::redact(&mut row, b"s1", b"m2", Span { from: 3, len: 0 }), Err(words::BAD_SPAN));
    assert_eq!(batch::redact(&mut row, b"s1", b"m2", Span { from: 3, len: 7 }), Err(words::BAD_SPAN), "past the end of its text");
    assert_eq!(row, a_batch(), "a refused change changes nothing");
    batch::take_out(&mut row, b"s1", Some(b"m1")).unwrap();
    batch::take_out(&mut row, b"s1", Some(b"m1")).unwrap();
    assert_eq!((row.removals.len(), row.purge_owed.clone()), (1, vec![b"p1".to_vec()]), "taken out twice is taken out once");
    batch::take_out(&mut row, b"s2", None).unwrap();
    assert_eq!(row.sources, vec![b"s1".to_vec()]);
    assert_eq!(batch::take_out(&mut row, b"s9", None), Err(words::NOT_IN_BATCH));
    let mut skipped = a_batch();
    batch::end(&mut skipped, BatchState::Skipped).unwrap();
    assert_eq!((skipped.state, skipped.pieces.len(), skipped.purge_owed.clone()), (BatchState::Skipped, 0, vec![b"p1".to_vec(), b"p2".to_vec()]));
    assert_eq!(batch::take_out(&mut skipped, b"s1", None), Err(words::WRONG_STATE));
    assert_eq!(batch::may_go(&skipped), Err(words::WRONG_STATE));
    let mut going = BatchRow { state: BatchState::Going, ..a_batch() };
    batch::settle(&mut going, false).unwrap();
    assert_eq!(going.state, BatchState::Uncertain, "not confirmed is not sent");
    batch::settle(&mut going, false).unwrap();
    assert_eq!(going.state, BatchState::Uncertain, "no outcome told settles it sent: that needs verified receipts");
    assert_eq!(batch::may_go(&going), Err(words::WRONG_STATE), "a replay makes no second send");
}

/// What was removed does not leave: after a drop or a redaction, the bytes a send would take (the staged pieces
/// the batch still lists) hold none of the removed words, and the piece that held them is owed to the purge.
#[test]
fn after_a_drop_or_a_redaction_the_bytes_to_send_hold_none_of_the_removed_words() {
    let texts = [(b"p1".to_vec(), "my card is 4111-0000 ok"), (b"p2".to_vec(), "hello")];
    let to_send = |row: &BatchRow| row.pieces.iter().filter_map(|p| texts.iter().find(|(k, _)| *k == p.piece)).map(|(_, t)| *t).collect::<String>();
    let mut row = a_batch();
    assert!(to_send(&row).contains("4111-0000"), "the canary is staged first");
    batch::redact(&mut row, b"s1", b"m1", Span { from: 11, len: 9 }).unwrap();
    assert!(!to_send(&row).contains("4111-0000"), "{}", to_send(&row));
    assert_eq!(row.purge_owed, vec![b"p1".to_vec()]);
    let mut dropped = a_batch();
    batch::take_out(&mut dropped, b"s2", Some(b"m3")).unwrap();
    assert!(!to_send(&dropped).contains("hello"));
}

/// HIGH 2 of the reading: a drop of ONE message or a redaction of ONE span takes out only the pieces that hold that
/// message; every other piece of the same source stays, under the same held send and the same start of its window.
#[test]
fn a_drop_or_a_redaction_takes_out_only_the_pieces_that_hold_the_message() {
    let mut row = a_batch();
    row.pieces.push(staged(b"p3", b"s1", &[(b"m4", 12)]));
    row.held_send = Some(id(7));
    let kept = |row: &BatchRow| row.pieces.iter().map(|p| p.piece.clone()).collect::<Vec<_>>();
    batch::take_out(&mut row, b"s1", Some(b"m2")).unwrap();
    assert_eq!(kept(&row), vec![b"p2".to_vec(), b"p3".to_vec()], "the other piece of s1 stays");
    batch::redact(&mut row, b"s1", b"m4", Span { from: 0, len: 3 }).unwrap();
    assert_eq!(kept(&row), vec![b"p2".to_vec()]);
    assert_eq!((row.held_send, row.sends_at, row.state), (Some(id(7)), Some(Moment(7)), BatchState::InPreview), "the same held send and deadline");
    assert_eq!(row.purge_owed, vec![b"p1".to_vec(), b"p3".to_vec()]);
}

/// HIGH 3 of the reading: `share.withdraw` in preview takes out the sources it names and keeps the month in preview;
/// with no source it skips the month; a source not in the batch is refused and changes nothing.
#[test]
fn a_withdrawal_in_preview_takes_out_only_the_sources_it_names() {
    let mut row = a_batch();
    assert_eq!(batch::withdraw_in_preview(&mut row, &[b"s9".to_vec()]), Err(words::NOT_IN_BATCH));
    assert_eq!(row, a_batch());
    batch::withdraw_in_preview(&mut row, &[b"s2".to_vec()]).unwrap();
    assert_eq!((row.state, row.sources.clone(), row.purge_owed.clone()), (BatchState::InPreview, vec![b"s1".to_vec()], vec![b"p2".to_vec()]));
    assert_eq!(row.pieces.len(), 1, "the pieces of s1 stay");
    let mut month = a_batch();
    batch::withdraw_in_preview(&mut month, &[]).unwrap();
    assert_eq!(month.state, BatchState::Skipped);
}

/// A withdrawal after the send is ONE pending piece of work keyed to its codes: a second call joins it; the
/// journal's admission and a success told by the core move nothing ("withdrawn" needs the intake's checked
/// "removed", SHARE-SEAL); a failure leaves it pending and the next call asks again for the SAME codes.
#[test]
fn a_withdrawal_is_one_pending_work_and_never_withdrawn_on_admission() {
    let codes = vec!["code-a".to_string(), "code-b".to_string()];
    let mut row = BatchRow { state: BatchState::Sent, ..a_batch() };
    assert_eq!(batch::withdrawal_to_ask(&a_batch(), &codes), Err(words::WRONG_STATE));
    assert_eq!(batch::withdrawal_to_ask(&row, &codes), Ok(Some(codes.clone())));
    batch::withdrawal_asked(&mut row, codes.clone(), id(1));
    assert_eq!(row.state, BatchState::Sent, "the journal's admission is not a withdrawal");
    assert_eq!(batch::withdrawal_to_ask(&row, &["code-b".to_string()]), Ok(None), "a second call on its codes joins the pending one");
    assert_eq!(batch::withdrawal_to_ask(&row, &["code-c".to_string()]), Err(words::WRONG_STATE), "a code the pending one does not name is not dropped");
    assert!(!batch::withdrawal_told(&mut row, id(2), true), "the outcome of another act");
    assert!(!batch::withdrawal_told(&mut row, id(1), false), "a success told moves nothing");
    assert_eq!(row.state, BatchState::Sent);
    assert!(batch::withdrawal_told(&mut row, id(1), true));
    assert_eq!(row.state, BatchState::Sent, "a failure leaves it pending");
    assert_eq!(batch::withdrawal_to_ask(&row, &["code-c".to_string()]), Ok(Some(codes)), "asked again for its own codes");
}

mod wire_shapes {
    use crate::cut::Bounds;
    use crate::forms::ReceiptState;
    use crate::wire::{self, ErrorAnswer, PieceState, ReceiptPage, TrainingKeys};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::{FarAnswer, LookUpVerdict};

    /// The intake's own spelling, as the old contract's serde shapes write it (old
    /// `crates/oneiron-vault-contract/src/lib/conversation_training/piece.rs`).
    const PAGE: &str = r#"{"entries":[{"code":"c1","receipts":[{"body":{"code":"c1","revision":1,"state":{"uploading":{"cursor":{"next_index":0,"next_offset":0,"persons_next":0,"worlds_next":0,"chunks_next":0,"head_received":true}}},"at":10},"signature":"00"},{"body":{"code":"c1","revision":2,"state":"accepted","at":11},"signature":"00"}],"more":false},{"code":"c2","receipts":[{"body":{"code":"c2","revision":4,"state":{"rejected":{"reason":"filter"}},"at":12},"signature":"00"}],"more":false}]}"#;

    fn answer(status: u16, body: &str) -> FarAnswer {
        FarAnswer { status, body: body.as_bytes().to_vec(), ..Default::default() }
    }

    /// The intake's answers read in its own JSON, as strictly as the old contract: an unknown field is refused.
    #[test]
    fn the_intakes_answers_read_in_its_own_json_and_nothing_else() {
        let page: ReceiptPage = serde_json::from_str(PAGE).unwrap();
        assert_eq!(page.entries[1].receipts[0].body.state, PieceState::Rejected { reason: "filter".into() });
        assert!(serde_json::from_str::<ReceiptPage>(&PAGE.replace("\"more\":false}]}", "\"more\":false,\"vault\":\"v\"}]}")).is_err());
        let keys: TrainingKeys = serde_json::from_str(r#"{"generation":3,"recipient":"AAAA","recipient_blake3":"ab","receipt_keys":["BBBB"]}"#).unwrap();
        assert_eq!(keys.generation, 3);
        let refused: ErrorAnswer = serde_json::from_str(r#"{"error":{"code":"split_required","bound":"request","dimension":"max_request_bytes","retry_after_secs":null,"bounds":{"max_request_bytes":1000,"max_part_bytes":900,"max_items_per_page":8,"max_pieces_per_batch":4}}}"#).unwrap();
        let mut bounds = Bounds::OPEN;
        assert!(bounds.split(&wire::size_refusal(&refused.error).unwrap()));
        assert_eq!(bounds, Bounds { request_bytes: 1000, part_bytes: 900, items_per_page: 8, pieces_per_request: 4 }, "a 413's four bounds are taken where stricter");
        assert_eq!(wire::receipt_state(&PieceState::Unknown), Some((ReceiptState::Unknown, None)));
        assert_eq!(wire::receipt_state(&PieceState::Refused { reason: "r".into() }), Some((ReceiptState::Refused, Some("r".into()))));
    }

    /// Every request is a row of the declared table, with no login, cookie, authorization or install header, and no
    /// vault id; a withdrawal's bytes are the same for a repeat of its act.
    #[test]
    fn every_request_is_a_declared_row_and_names_no_account_or_vault() {
        let act = Id::of(Purpose::new("share.unit_test"), &[b"act"]);
        let code = "ab".repeat(32);
        let frames = [wire::keys_request(), wire::receipts_request(&[(code.clone(), 2)]), wire::withdrawals_request(&act, std::slice::from_ref(&code))];
        let rows = crate::declaration::requests();
        for f in &frames {
            assert!(rows.iter().any(|r| r.host == f.host && r.method == f.method && r.path == f.path), "{} {}", f.method, f.path);
            assert!(f.login.is_none() && f.look_up.is_none());
            assert!(f.headers.iter().all(|(name, _)| name == "content-type"), "{:?}", f.headers);
        }
        assert_eq!(String::from_utf8(frames[1].body.clone()).unwrap(), format!(r#"{{"codes":[{{"code":"{code}","after_revision":2}}]}}"#));
        let body = String::from_utf8(frames[2].body.clone()).unwrap();
        assert!(body.contains(&format!(r#"{{"version":1,"pieces":[],"withdrawals":[{{"code":"{code}"}}],"install_check":null}}"#)), "{body}");
        assert_eq!(wire::withdrawals_request(&act, std::slice::from_ref(&code)), frames[2]);
    }

    /// The intake's descriptor and receipt pages are taken only in the shape the old contract checks
    /// (`piece_check.rs`): the earlier fixtures (`ab`, codes `c1`, signature `00`) are refused.
    #[test]
    fn a_descriptor_and_a_receipt_page_are_taken_only_in_the_intakes_shape() {
        let keys = |blake: &str, receipt_keys: &str| -> TrainingKeys { serde_json::from_str(&format!(r#"{{"generation":3,"recipient":"stand-in-recipient-0001","recipient_blake3":"{blake}","receipt_keys":{receipt_keys}}}"#)).unwrap() };
        let blake = "cd".repeat(32);
        assert!(wire::keys_are_valid(&keys(&blake, r#"["stand-in-receipt-key-0001"]"#)));
        assert!(wire::keys_are_valid(&keys(&blake, r#"["stand-in-receipt-key-0002","stand-in-receipt-key-0001"]"#)));
        assert!(!wire::keys_are_valid(&keys("ab", r#"["stand-in-receipt-key-0001"]"#)), "a short digest");
        assert!(!wire::keys_are_valid(&keys(&blake, r#"["k1","k2","k3"]"#)), "more than the current key and the one before");
        assert!(!wire::keys_are_valid(&keys(&blake, "[]")));
        assert!(!wire::page_is_valid(&serde_json::from_str(PAGE).unwrap()), "codes c1, c2 and signature 00");
        let (code, sig) = ("12".repeat(32), "34".repeat(64));
        let receipt = |rev: u64, about: &str| format!(r#"{{"body":{{"code":"{about}","revision":{rev},"state":"accepted","at":1}},"signature":"{sig}"}}"#);
        let page = |receipts: Vec<String>| -> ReceiptPage { serde_json::from_str(&format!(r#"{{"entries":[{{"code":"{code}","receipts":[{}],"more":false}}]}}"#, receipts.join(","))).unwrap() };
        assert!(wire::page_is_valid(&page(vec![receipt(1, &code), receipt(2, &code)])));
        assert!(!wire::page_is_valid(&page(vec![receipt(2, &code), receipt(2, &code)])), "revisions do not rise");
        assert!(!wire::page_is_valid(&page(vec![receipt(1, &"56".repeat(32))])), "a receipt about another code");
    }

    /// A withdrawal names only codes the intake takes (old `piece_check.rs`): 64 lower-case hex, none twice.
    #[test]
    fn a_withdrawal_names_only_codes_the_intake_takes() {
        let code = "0f".repeat(32);
        assert!(wire::codes_are_valid(&[code.clone(), "1e".repeat(32)]));
        assert!(!wire::codes_are_valid(&["c1".into()]), "too short");
        assert!(!wire::codes_are_valid(&["0F".repeat(32)]), "upper case");
        assert!(!wire::codes_are_valid(&[code.clone(), code]), "named twice");
    }

    /// "Taken" and "not there" only on proof: the send asks no look-up, and the body reads every answer as "cannot
    /// tell", a whole page of `unknown` or of `accepted` too: no signature is checked (SHARE-SEAL), and the intake's
    /// `unknown` never says a code was not seen.
    #[test]
    fn a_look_up_answers_cannot_tell_while_no_signature_is_checked() {
        use core_pack_api::CompiledBody;
        let send = crate::declaration().ports_offered.into_iter().flat_map(|p| p.operations).find(|o| o.name == crate::ports::SEND).unwrap();
        assert!(!send.look_up, "the send asks no look-up");
        let unknown = r#"{"entries":[{"code":"c1","receipts":[{"body":{"code":"c1","revision":1,"state":"unknown","at":1},"signature":"00"}],"more":false}]}"#;
        for body in [unknown, PAGE] {
            assert_eq!(crate::body().read_look_up(&crate::ports::SEND, &answer(200, body)), LookUpVerdict::CannotTell, "{body}");
        }
    }
}

/// The core as a body's inner calls see it: every verb asked is recorded with its input and answered by `answer`.
mod with_the_core {
    use crate::body::{filter_is_there, purge};
    use crate::forms::BatchRow;
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::grant::powers::DELETE_OWN;
    use core_pack_api::rows::memory::TABLE_RECORD;
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
    use core_pack_api::{ActInput, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall};
    use serde::Serialize;
    use std::cell::RefCell;

    const NOT_HERE: Name = Name::new("share.unit_test_not_here");

    struct Calls<F: Fn(&[u8]) -> InnerCall>(F, RefCell<Vec<(Name, Vec<u8>)>>);

    impl<F: Fn(&[u8]) -> InnerCall> CoreCalls for Calls<F> {
        fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
            self.1.borrow_mut().push((verb.clone(), input.to_vec()));
            (self.0)(input)
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            PortAnswer::Refused(Refusal::new(NOT_HERE, "no port in this test"))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(NOT_HERE, "no large bytes in this test"))
        }
        fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(NOT_HERE, "no large bytes in this test"))
        }
        fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
            panic!("no row of Memory's is read in this test")
        }
    }

    #[derive(Serialize)]
    enum Locality {
        OnDevice,
        OwnServer,
    }
    #[derive(Serialize)]
    enum PaidBy {
        #[allow(dead_code)]
        Use,
        #[allow(dead_code)]
        Plan,
        Free,
    }
    #[derive(Serialize)]
    struct OfferAble {
        offer: String,
        model: String,
        provider: String,
        locality: Locality,
        paid: PaidBy,
    }
    #[derive(Serialize)]
    struct OffersShown {
        role: String,
        able: Vec<OfferAble>,
        unable: Vec<()>,
    }

    /// HIGH 5 of the reading: an offer LABELLED on the vault's machines and free (whose provider may still fall back
    /// off the vault: the label is derived from a host and proves no route, G35) is no filter, and no offer is even
    /// asked: nothing is assembled until the tag call is bound to a local route not paid per use.
    #[test]
    fn an_offer_labelled_local_is_no_filter_while_no_route_is_bound() {
        let able = [Locality::OnDevice, Locality::OwnServer].into_iter().map(|locality| OfferAble { offer: "offer-1".into(), model: "model-1".into(), provider: "provider-1".into(), locality, paid: PaidBy::Free }).collect();
        let shown = postcard::to_allocvec(&OffersShown { role: "extraction_encoder".into(), able, unable: vec![] }).unwrap();
        let core = Calls(move |_: &[u8]| InnerCall::Done(shown.clone()), RefCell::default());
        assert!(!filter_is_there(&core));
        assert!(core.1.borrow().is_empty(), "no offer is asked: a label binds no later call");
    }

    /// HIGH 1 of the reading: a piece taken out is deleted by the core's `memory.delete_own` (one inner call per
    /// piece, at the act's place, naming the record's key), never by a raw delete in the act's batch; a piece gone or
    /// not shown is owed no more; a refused delete leaves the piece owed (it still stands); a held one waits.
    #[test]
    fn a_piece_owed_to_the_purge_is_deleted_by_the_cores_delete_own() {
        let place = Place::whole_world(core_pack_api::base::fingerprint::Id::of(super::T, &[b"world"]));
        let core = Calls(
            |input: &[u8]| {
                let key: RowKey = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).unwrap().args).unwrap();
                match key.key.as_slice() {
                    b"p1" => InnerCall::Done(Vec::new()),
                    b"p2" => InnerCall::Refused(Refusal::new(Name::new("memory.not_shown"), "gone")),
                    _ => InnerCall::Refused(Refusal::new(Name::new("gate.not_own_row"), "another's")),
                }
            },
            RefCell::default(),
        );
        let mut row = BatchRow { purge_owed: vec![b"p1".to_vec(), b"p2".to_vec(), b"p3".to_vec()], ..super::a_batch() };
        purge(place, &core, &mut row).unwrap();
        assert_eq!(row.purge_owed, vec![b"p3".to_vec()], "the refused piece still stands and stays owed");
        let asked = core.1.borrow();
        assert!(asked.iter().all(|(verb, _)| *verb == DELETE_OWN));
        let first: ActInput = postcard::from_bytes(&asked[0].1).unwrap();
        assert_eq!((first.place, postcard::from_bytes::<RowKey>(&first.args).unwrap()), (Some(place), RowKey::new(TABLE_RECORD, b"p1".to_vec())));
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 17ef5532568614418827fc43de496e691bdbe77ae9349874258609ace16840ee");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
