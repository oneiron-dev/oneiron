//! A small test pack in the place of the pack whose claims the hints hang on (`memory-consolidation` is not
//! built): it states one claim about a topic by Memory's own move, as a settled candidate would land.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{ClaimId, EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewClaim, NewEntity, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, WriteContext, Writer, WriterClass, claim_key};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Indexed, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input};

pub const STATE: Name = Name::new("fact.state");
const TOPIC: Name = Name::new("fact.topic");
const CLAIM: Name = Name::new("fact.claim");
const ROWS: Name = Name::new("fact.rows");

pub fn fact() -> (Declaration, FactBody) {
    let mut d = Declaration::new(Name::new("fact"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let mut topic = KindDecl::new(TOPIC, TABLE_ENTITY, Shape::Entity { document: None });
    topic.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let mut claim = KindDecl::new(CLAIM, TABLE_CLAIM, Shape::Claim);
    claim.indexed = Indexed { words: true, vector: false, graph: false };
    claim.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    d.kinds = vec![topic, claim];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.verbs = vec![VerbDecl::write(STATE, Name::new("fact.form.state"), Name::new("fact.form.stated"), classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS])];
    let pin = d.pin();
    (d.clone(), FactBody { d, pin })
}

pub struct FactBody {
    d: Declaration,
    pin: Pin,
}

/// The key of the claim `fact.state` answers.
pub fn stated_claim((topic, claim): (Id, Id)) -> RowKey {
    claim_key(EntityId(topic), ClaimId(claim))
}

impl CompiledBody for FactBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame = read_input(&self.d.verbs[0], &cx.place, input)?;
        let (topic, value): (String, String) = postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(Name::new("fact.unreadable"), "args"))?;
        assert_eq!(name, &STATE);
        let kind = |n: &Name| self.d.kinds.iter().find(|k| &k.name == n).expect("declared");
        let writer = WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Human }), at: cx.at };
        let entity = NewEntity { origin: format!("topic/{topic}").into_bytes(), place: cx.place, label: topic, fields: Default::default(), level: level::PRIVATE, document: None, source: Source::UserStated, written_from: Vec::new() };
        let claim = NewClaim { subject: EntityId(Id::of(core_pack_api::base::fingerprint::Purpose::new("fact.none"), &[])), predicate: Name::new("fact.says"), value, holds: Window::ALWAYS, place: cx.place, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin: cx.act.to_stored().to_vec() };
        let (EntityId(topic), claims, batch) = core.memory().put_entity_with_claims(view, kind(&TOPIC), &writer, entity, vec![(kind(&CLAIM), claim)])?;
        Ok(Answer { output: postcard::to_allocvec(&(topic, claims[0].0)).expect("plain"), batch, ..Answer::default() })
    }

    fn hook(&self, hook: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(Name::new("fact.no_hook"), format!("{hook}")))
    }
}
