//! A pack that HEARS `mail.outgoing`, mail's plain table read by the readers of its sources
//! (`ReaderRule::ReadersOfSources`: the outgoing row is written from its current revision's record). The hearer is
//! told of an outgoing message and reads its state where its own act may read the row by that rule (the row's
//! place and the revision's record), and is told nothing where it may not. Install, call, tick.

use crate::harness::*;
use core_gate::types::{Receipt, ReceiptEnd};
use core_grant::fold::TakeBack;
use core_grant::{GrantId, Reach};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{HolderKind, powers};
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HeardChanges, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_secret::broker::Placement;
use pack_mail::forms::{OutgoingRow, OutgoingState};
use pack_mail::kinds;

const PACK: Name = Name::new("sendwatch");
const HEARD: Name = Name::new("sendwatch.heard");
/// One row per outgoing message it was told of and could read, under that row's own key: the state it read.
const KIND_TOLD: Name = Name::new("sendwatch.told");
const EFFECT_ROWS: Name = Name::new("sendwatch.rows");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_TOLD, KIND_TOLD, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.hears = vec![kinds::OUTGOING];
    d.jobs = vec![JobDecl::hearing(HEARD).under_power(powers::WORK)];
    d.verbs = vec![VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(HEARD, Name::new("sendwatch.form.heard"), Name::new("sendwatch.form.count"), classes::STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS]) }];
    d.grant_asked.powers = [powers::WORK, powers::READ].into_iter().collect();
    d
}

struct SendWatch(Declaration);

impl CompiledBody for SendWatch {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut batch = Batch::new();
        for change in &heard.changes {
            // The outgoing row as it stands, read through this act's own view: mail's row, given by its reader rule.
            if let Some((row, outgoing)) = view.get(&change.key).and_then(|row| row.read::<OutgoingRow>().map(|read| (row, read))) {
                batch = batch.put(Draft::of(RowKey::new(KIND_TOLD, change.key.key.clone()), KIND_TOLD, row.place, &outgoing.state));
            }
        }
        Ok(Answer { output: postcard::to_allocvec(&(heard.changes.len() as u64)).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Mail and the hearer installed, an account connected and copied.
fn vault() -> Vault {
    let mut vault = Vault::open_beside(Mailbox::with(&[]), Build::default().with_pack(declaration(), SendWatch(declaration())));
    vault.install();
    vault.vault_mut().install(&declaration());
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    vault
}

/// The Owner drafts and sends one message; the ticks carry the send and its outcome, and the hearer's turn.
fn sent(vault: &mut Vault) -> (RowKey, Vec<Receipt>) {
    let draft = vault.draft(None, None, "bob@example.org", "Sunday at the lake", "Fourteen it is.");
    let answer = vault.send(None, &draft);
    vault.done_or_confirmed(answer, &pack_mail::verbs::MESSAGE_SEND);
    let receipts = vault.ticks(8);
    assert_eq!(vault.read_draft(draft.outgoing).state, OutgoingState::Sent, "the send left and settled");
    (RowKey::by_id(kinds::TABLE_OUTGOING, draft.outgoing), receipts)
}

/// What the hearer kept: for each outgoing row it was told of, the state it read there.
fn told(vault: &mut Vault, outgoing: &RowKey) -> Option<OutgoingState> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().find(|(key, _)| key.table == KIND_TOLD && key.key == outgoing.key).and_then(|(_, row)| row.read::<OutgoingState>())
}

fn own_acts(receipts: &[Receipt]) -> Vec<&Receipt> {
    receipts.iter().filter(|receipt| receipt.verb == HEARD && receipt.end == ReceiptEnd::Applied && receipt.actor.kind == HolderKind::Pack).collect()
}

/// A hearer whose Grant reaches the outgoing row's place and its revision's record is told of the send's end, and
/// reads the state Sent through its own act's view.
#[test]
fn a_hearer_that_may_read_the_outgoing_is_told_its_send_ended() {
    let mut vault = vault();
    let (outgoing, _) = sent(&mut vault);
    assert_eq!(told(&mut vault, &outgoing), Some(OutgoingState::Sent), "the hearer was told of the outgoing and read its end");
}

/// A hearer whose read the Owner narrowed to another world may not read the outgoing row: it is told nothing of a
/// later send, where it was told of the one before.
#[test]
fn a_hearer_that_may_not_read_the_outgoing_is_told_nothing() {
    let mut vault = vault();
    let (first, receipts) = sent(&mut vault);
    assert_eq!(told(&mut vault, &first), Some(OutgoingState::Sent), "told while its Grant reaches the outgoing");
    let own_act = *own_acts(&receipts).first().expect("the hearer's own act, which names the pack and its Grant");
    let (pack, grant) = (own_act.actor, GrantId(own_act.under[0]));
    let taken = vault.owner_answer(Name::new("grant.take_back"), &TakeBack { grant }, core_vault::log::log_place());
    vault.done_or_confirmed(taken, &Name::new("grant.take_back"));
    vault.give(pack, None, &[powers::WORK], Reach::Vault);
    vault.give(pack, None, &[powers::READ], Reach::At(elsewhere()));
    let (second, _) = sent(&mut vault);
    assert_eq!(told(&mut vault, &second), None, "an outgoing the hearer may not read is not told to it");
}
