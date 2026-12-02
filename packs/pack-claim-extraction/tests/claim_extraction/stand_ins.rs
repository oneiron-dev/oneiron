//! A small test pack in the place of the pack whose claims the hints hang on (`memory-consolidation` is not
//! built): it states one claim about a topic by Memory's own move, as a settled candidate would land.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{
    ClaimId, EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewClaim, NewEntity, Source, Stake,
    TABLE_CLAIM, TABLE_ENTITY, WriteContext, Writer, WriterClass, claim_key,
};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Indexed, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, Undo, VerbDecl, Version, read_input,
};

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
    claim.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    claim.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    d.kinds = vec![topic, claim];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        STATE,
        Name::new("fact.form.state"),
        Name::new("fact.form.stated"),
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[ROWS],
    )];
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

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame = read_input(&self.d.verbs[0], &cx.place, input)?;
        let (topic, value): (String, String) = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(Name::new("fact.unreadable"), "args"))?;
        assert_eq!(name, &STATE);
        let kind = |n: &Name| {
            self.d
                .kinds
                .iter()
                .find(|k| &k.name == n)
                .expect("declared")
        };
        let writer = WriteContext {
            writer: core.memory().writer().unwrap_or(Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            }),
            at: cx.at,
        };
        let entity = NewEntity {
            origin: format!("topic/{topic}").into_bytes(),
            place: cx.place,
            label: topic,
            fields: Default::default(),
            level: level::PRIVATE,
            document: None,
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let claim = NewClaim {
            subject: EntityId(Id::of(
                core_pack_api::base::fingerprint::Purpose::new("fact.none"),
                &[],
            )),
            predicate: Name::new("fact.says"),
            value,
            holds: Window::ALWAYS,
            place: cx.place,
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: cx.act.to_stored().to_vec(),
        };
        let (EntityId(topic), claims, batch) = core.memory().put_entity_with_claims(
            view,
            kind(&TOPIC),
            &writer,
            entity,
            vec![(kind(&CLAIM), claim)],
        )?;
        Ok(Answer {
            output: postcard::to_allocvec(&(topic, claims[0].0)).expect("plain"),
            batch,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        hook: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(Name::new("fact.no_hook"), format!("{hook}")))
    }
}

/// The stand-in `talk` (the pack is not built): a turn and its messages in the form `tagging` reads, as that pack's
/// own tests write them (`packs/pack-tagging/tests/tagging/standins.rs`, module `talk`).
pub mod talk {
    use super::*;
    use core_pack_api::rows::memory::read_entity;
    use core_pack_api::rows::store::DocumentForm;
    use serde::{Deserialize, Serialize};

    pub const TURN: Name = Name::new("talk.turn");
    pub const MESSAGE: Name = Name::new("talk.message");
    pub const POST: Name = Name::new("talk.turn.post");
    const ROWS: Name = Name::new("talk.rows");
    const FORM: Name = Name::new("talk.form.any");

    /// A turn with one message: its origin, its side, its text.
    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct Post {
        pub origin: String,
        pub side: String,
        pub text: String,
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn talk() -> (Declaration, TalkBody) {
        let mut d = Declaration::new(Name::new("talk"), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![
            KindDecl::new(TURN, TABLE_ENTITY, Shape::Entity { document: None }),
            KindDecl::new(
                MESSAGE,
                TABLE_ENTITY,
                Shape::Entity {
                    document: Some(DocumentForm::Text),
                },
            ),
        ];
        d.effects = vec![EffectDecl {
            name: ROWS,
            guarded: false,
        }];
        d.verbs = vec![VerbDecl::write(
            POST,
            FORM,
            FORM,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[ROWS],
        )];
        let pin = d.pin();
        (d.clone(), TalkBody { d, pin })
    }

    pub struct TalkBody {
        d: Declaration,
        pin: Pin,
    }

    impl CompiledBody for TalkBody {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }

        fn call(
            &self,
            _name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let frame = read_input(&self.d.verbs[0], &cx.place, input)?;
            let post: Post = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(Name::new("talk.unreadable"), "args"))?;
            let kind = |n: &Name| {
                self.d
                    .kinds
                    .iter()
                    .find(|k| &k.name == n)
                    .expect("declared")
            };
            let writer = WriteContext {
                writer: Writer {
                    id: cx.actor.id,
                    class: WriterClass::Human,
                },
                at: cx.at,
            };
            let entity = |origin: String, fields, document| NewEntity {
                origin: origin.into_bytes(),
                place: cx.place,
                label: "talk".into(),
                fields,
                level: level::PRIVATE,
                document,
                source: Source::UserStated,
                written_from: Vec::new(),
            };
            let fields = [("side".to_string(), post.side.clone())]
                .into_iter()
                .collect();
            let (EntityId(turn), batch) = core.memory().put_entity(
                view,
                kind(&TURN),
                &writer,
                entity(post.origin.clone(), fields, None),
            )?;
            let turn_key = RowKey::by_id(TABLE_ENTITY, turn);
            let message_fields = [("turn".to_string(), hex(&turn_key.key))]
                .into_iter()
                .collect();
            let (EntityId(message), more) = core.memory().put_entity(
                view,
                kind(&MESSAGE),
                &writer,
                entity(
                    format!("{}/0", post.origin),
                    message_fields,
                    Some(post.text),
                ),
            )?;
            let message_key = RowKey::by_id(TABLE_ENTITY, message);
            let _ = read_entity;
            let fields = [
                ("side".to_string(), post.side),
                ("messages".to_string(), hex(&message_key.key)),
            ]
            .into_iter()
            .collect();
            let (_, again) = core.memory().put_entity(
                view,
                kind(&TURN),
                &writer,
                entity(post.origin, fields, None),
            )?;
            Ok(Answer {
                output: postcard::to_allocvec(&turn_key).expect("plain"),
                batch: batch.and(more).and(again),
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            hook: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Err(Refusal::new(Name::new("talk.no_hook"), format!("{hook}")))
        }
    }
}
