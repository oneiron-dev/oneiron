//! Validation and build-time tables for declared room bindings (`Declaration::room_bindings`) and
//! bound verbs (`Declaration::bound_verbs`).

use crate::declaration::Declaration;
use crate::validate::{Seen, is_reserved, own_prefixes, under_own};
use crate::{CORE, words};
use core_base::register::{Name, Refusal};
use core_pack_api::room_binding::{EventShape, words as relay_words};
use core_rows::store::Shape;
use std::collections::BTreeSet;

/// How a verb participates in the Gate's room-seat guard, derived from `Declaration::room_bindings`
/// and `Declaration::bound_verbs` and stored on [`crate::VerbEntry`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomSeatVerb {
    /// Makes a binding row of `kind` in `table` under `conversation_purpose`.
    Bind {
        kind: Name,
        table: Name,
        conversation_purpose: Name,
    },
    /// Runs under a binding of `binding_kind`.
    Bound {
        binding_kind: Name,
        /// `None` for a read verb; `Some(shape)` for an inward event write verb.
        event: Option<EventShape>,
    },
}

/// One declared kind of room binding in [`crate::Tables`], keyed by its `kind`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomBindingEntry {
    pub owner: Name,
    pub kind: Name,
    pub table: Name,
    pub bind_verb: Name,
    pub conversation_purpose: Name,
}

/// True for the five shared room-seat refusal words (`relay.denied`, `relay.bad_source`,
/// `relay.source_conflict`, `relay.bad_option`, `relay.closed`).
pub(crate) fn is_room_binding_error_word(word: &Name) -> bool {
    relay_words::ALL.contains(word)
}

/// True when `decl` declares at least one room binding or bound verb, which entitles it to use the
/// shared room-seat refusal words in `error_words`.
pub(crate) fn decl_uses_room_binding(decl: &Declaration) -> bool {
    !decl.room_bindings.is_empty() || !decl.bound_verbs.is_empty()
}

/// Single-declaration checks for `room_bindings` and `bound_verbs`.
///
/// Cross-pack references (a bound verb naming another pack's binding kind) are checked when a
/// build or install puts declarations together (`crate::build`).
pub(crate) fn check(decl: &Declaration, seen: &mut Seen<'_>) -> Result<(), Refusal> {
    let pack = &decl.name;
    let prefixes = own_prefixes(decl);
    let not_own = |sort: &str, name: &Name| {
        Err(Refusal::new(
            words::NOT_UNDER_OWN_NAME,
            format!("the pack {pack} declares the {sort} {name}, which is not under its own name"),
        ))
    };
    let bad = |why: String| {
        Err(Refusal::new(
            words::ROOM_BINDING,
            format!("the pack {pack}: {why}"),
        ))
    };

    if *pack == CORE && decl_uses_room_binding(decl) {
        return bad("the core declares no room bindings or bound verbs".into());
    }

    let mut bind_verbs = BTreeSet::new();
    for rb in &decl.room_bindings {
        if !under_own(&prefixes, &rb.kind) {
            return not_own("room binding kind", &rb.kind);
        }
        if !under_own(&prefixes, &rb.bind_verb) {
            return not_own("room binding verb", &rb.bind_verb);
        }
        if rb.conversation_purpose.as_str().len() > 64 {
            return bad(format!(
                "the room binding {} names a conversation purpose {} longer than 64 bytes",
                rb.kind, rb.conversation_purpose
            ));
        }
        seen.once("room binding", &rb.kind)?;
        if !bind_verbs.insert(&rb.bind_verb) {
            return Err(seen.twice(&format!("room binding verb {}", rb.bind_verb)));
        }
        let Some(kind) = decl.kinds.iter().find(|k| k.name == rb.kind) else {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!(
                    "the pack {pack} keeps room bindings in {}, which it does not declare among its kinds",
                    rb.kind
                ),
            ));
        };
        if kind.shape != Shape::Table || !under_own(&prefixes, &kind.table) {
            return bad(format!(
                "the room binding kind {} is not a plain table of {pack}",
                rb.kind
            ));
        }
        let Some(verb) = decl.verbs.iter().find(|v| v.name == rb.bind_verb) else {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!(
                    "the pack {pack} declares {} to make room bindings of {}, which is not among its verbs",
                    rb.bind_verb, rb.kind
                ),
            ));
        };
        if !verb.is_write() || !verb.callers.is_holders_of_power() || verb.fills.is_some() {
            return bad(format!(
                "the room binding verb {} must be a write called by holders of its power",
                rb.bind_verb
            ));
        }
    }

    for bv in &decl.bound_verbs {
        if !under_own(&prefixes, &bv.verb) {
            return not_own("bound verb", &bv.verb);
        }
        seen.once("bound verb", &bv.verb)?;
        if bind_verbs.contains(&bv.verb) {
            return bad(format!(
                "the verb {} both makes a room binding and runs under one",
                bv.verb
            ));
        }
        let Some(verb) = decl.verbs.iter().find(|v| v.name == bv.verb) else {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!(
                    "the pack {pack} declares {} as a bound verb, which is not among its verbs",
                    bv.verb
                ),
            ));
        };
        if !verb.callers.is_holders_of_power() || verb.fills.is_some() {
            return bad(format!(
                "the bound verb {} must be called by holders of its power",
                bv.verb
            ));
        }
        match (verb.is_write(), bv.event) {
            (false, Some(_)) => {
                return bad(format!(
                    "the read verb {} is declared as a bound verb with an event shape; a read carries no event",
                    bv.verb
                ));
            }
            (true, None) => {
                return bad(format!(
                    "the write verb {} is declared as a bound verb with no event shape",
                    bv.verb
                ));
            }
            _ => {}
        }
        if is_reserved(&bv.binding_kind) {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!(
                    "the bound verb {} names the core kind {}, which is not a room binding",
                    bv.verb, bv.binding_kind
                ),
            ));
        }
        if under_own(&prefixes, &bv.binding_kind)
            && !decl
                .room_bindings
                .iter()
                .any(|rb| rb.kind == bv.binding_kind)
        {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!(
                    "the bound verb {} names {}, which {pack} does not declare in room_bindings",
                    bv.verb, bv.binding_kind
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::put_together;
    use crate::declaration::{BodyForm, EffectDecl, Undo, VerbDecl, Version};
    use crate::tests::core;
    use crate::validate::validate;
    use core_pack_api::room_binding::{BoundVerbDecl, RoomBindingDecl};
    use core_rows::store::{DocumentForm, KindDecl};

    fn n(s: &'static str) -> Name {
        Name::new(s)
    }

    fn write(name: &'static str, effect: &'static str) -> VerbDecl {
        VerbDecl::write(
            n(name),
            n(name),
            n(name),
            core_decls::checkin::classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[n(effect)],
        )
    }

    fn read(name: &'static str) -> VerbDecl {
        VerbDecl::read(n(name), n(name), n(name))
    }

    fn porch() -> Declaration {
        let mut d = Declaration::new(n("porch"), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![
            KindDecl::new(n("porch.binding"), n("porch.binding"), Shape::Table),
            KindDecl::new(n("porch.side"), n("porch.side"), Shape::Table),
            KindDecl::new(n("porch.plain"), n("porch.plain"), Shape::Table),
        ];
        d.effects = vec![EffectDecl {
            name: n("porch.rows"),
            guarded: false,
        }];
        d.verbs = vec![
            write("porch.bind", "porch.rows"),
            write("porch.side_bind", "porch.rows"),
            read("porch.read"),
            write("porch.say", "porch.rows"),
            write("porch.press", "porch.rows"),
        ];
        d.room_bindings = vec![
            RoomBindingDecl {
                kind: n("porch.binding"),
                bind_verb: n("porch.bind"),
                conversation_purpose: n("porch.conversation"),
            },
            RoomBindingDecl {
                kind: n("porch.side"),
                bind_verb: n("porch.side_bind"),
                conversation_purpose: n("porch.conversation"),
            },
        ];
        d.bound_verbs = vec![
            BoundVerbDecl {
                verb: n("porch.read"),
                binding_kind: n("porch.binding"),
                event: None,
            },
            BoundVerbDecl {
                verb: n("porch.say"),
                binding_kind: n("porch.binding"),
                event: Some(EventShape::Text),
            },
            BoundVerbDecl {
                verb: n("porch.press"),
                binding_kind: n("porch.side"),
                event: Some(EventShape::RowAndText),
            },
        ];
        d.words.error_words = relay_words::ALL.to_vec();
        d
    }

    fn bell() -> Declaration {
        let mut d = Declaration::new(n("bell"), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: n("bell.rows"),
            guarded: false,
        }];
        d.verbs = vec![write("bell.stop", "bell.rows")];
        d.bound_verbs = vec![BoundVerbDecl {
            verb: n("bell.stop"),
            binding_kind: n("porch.binding"),
            event: Some(EventShape::Bare),
        }];
        d.words.error_words = vec![
            relay_words::RELAY_DENIED,
            relay_words::RELAY_BAD_SOURCE,
            relay_words::RELAY_SOURCE_CONFLICT,
        ];
        d
    }

    #[test]
    fn valid_room_bindings_and_cross_pack_bound_verbs_build_and_share_relay_words() {
        let tables = put_together(&core(), &[porch(), bell()]).expect("puts together");
        assert_eq!(tables.room_bindings.len(), 2);
        let entry = &tables.room_bindings[&n("porch.binding")];
        assert_eq!(entry.owner, n("porch"));
        assert_eq!(entry.bind_verb, n("porch.bind"));
        assert_eq!(entry.conversation_purpose, n("porch.conversation"));
        assert_eq!(
            tables.verbs.get(&n("porch.bind")).unwrap().room_seat,
            Some(RoomSeatVerb::Bind {
                kind: n("porch.binding"),
                table: n("porch.binding"),
                conversation_purpose: n("porch.conversation"),
            })
        );
        assert_eq!(
            tables.verbs.get(&n("porch.read")).unwrap().room_seat,
            Some(RoomSeatVerb::Bound {
                binding_kind: n("porch.binding"),
                event: None,
            })
        );
        assert_eq!(
            tables.verbs.get(&n("bell.stop")).unwrap().room_seat,
            Some(RoomSeatVerb::Bound {
                binding_kind: n("porch.binding"),
                event: Some(EventShape::Bare),
            })
        );
        assert!(tables.waiting.is_empty());

        // Cross-pack bound verb waits cleanly when the binding owner is not in the build.
        let alone = put_together(&core(), &[bell()]).expect("bell alone builds");
        assert!(
            alone
                .waiting
                .iter()
                .any(|u| u.name == n("porch.binding") && u.by == n("bell.stop"))
        );
    }

    #[test]
    fn room_binding_validation_refuses_undeclared_wrong_shape_and_mismatched_verbs() {
        // Undeclared kind in room_bindings.
        let mut missing_kind = porch();
        missing_kind.room_bindings[0].kind = n("porch.ghost");
        missing_kind.bound_verbs[0].binding_kind = n("porch.ghost");
        missing_kind.bound_verbs[1].binding_kind = n("porch.ghost");
        assert_eq!(
            validate(&missing_kind).unwrap_err().word,
            words::UNKNOWN_REFERENCE
        );

        // Foreign kind in room_bindings.
        let mut foreign_kind = porch();
        foreign_kind.room_bindings[0].kind = n("talk.relay.binding");
        assert_eq!(
            validate(&foreign_kind).unwrap_err().word,
            words::NOT_UNDER_OWN_NAME
        );

        // Non-table kind in room_bindings.
        let mut entity_kind = porch();
        entity_kind.kinds[0] = KindDecl::new(
            n("porch.binding"),
            core_rows::memory::TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        );
        assert_eq!(
            validate(&entity_kind).unwrap_err().word,
            words::ROOM_BINDING
        );

        // Read verb as bind_verb.
        let mut read_bind = porch();
        read_bind.room_bindings[0].bind_verb = n("porch.read");
        read_bind.bound_verbs.remove(0);
        assert_eq!(validate(&read_bind).unwrap_err().word, words::ROOM_BINDING);

        // Read bound verb carrying an event, and write bound verb carrying none.
        let mut read_with_event = porch();
        read_with_event.bound_verbs[0].event = Some(EventShape::Bare);
        assert_eq!(
            validate(&read_with_event).unwrap_err().word,
            words::ROOM_BINDING
        );

        let mut write_without_event = porch();
        write_without_event.bound_verbs[1].event = None;
        assert_eq!(
            validate(&write_without_event).unwrap_err().word,
            words::ROOM_BINDING
        );

        // Bind verb also listed in bound_verbs.
        let mut dual = porch();
        dual.bound_verbs.push(BoundVerbDecl {
            verb: n("porch.bind"),
            binding_kind: n("porch.side"),
            event: Some(EventShape::Bare),
        });
        assert_eq!(validate(&dual).unwrap_err().word, words::ROOM_BINDING);

        // Bound verb naming a kind of another pack not yet in room_bindings waits (e.g. an older
        // version of the other pack before it declared room bindings); a core kind is refused.
        let mut waiting_foreign = bell();
        waiting_foreign.bound_verbs[0].binding_kind = n("porch.plain");
        let built = put_together(&core(), &[porch(), waiting_foreign]).expect("waits for upgrade");
        assert!(
            built
                .waiting
                .iter()
                .any(|u| u.name == n("porch.plain") && u.by == n("bell.stop"))
        );

        let mut core_kind = bell();
        core_kind.bound_verbs[0].binding_kind = n("memory.entity");
        assert_eq!(
            validate(&core_kind).unwrap_err().word,
            words::UNKNOWN_REFERENCE
        );

        // Pack declaring neither list cannot claim relay refusal words.
        let mut plain = Declaration::new(n("plain"), Version::new(0, 1, 0));
        plain.words.error_words = vec![relay_words::RELAY_DENIED];
        assert_eq!(
            validate(&plain).unwrap_err().word,
            words::NOT_UNDER_OWN_NAME
        );

        // Nor can a room-binding pack put a relay refusal word in receipt_words.
        let mut receipt = porch();
        receipt.words.error_words.clear();
        receipt.words.receipt_words = vec![relay_words::RELAY_DENIED];
        assert_eq!(
            validate(&receipt).unwrap_err().word,
            words::NOT_UNDER_OWN_NAME
        );
    }
}
