//! Validation and build-time tables for declared room bindings (`Declaration::room_bindings`) and
//! bound verbs (`Declaration::bound_verbs`).

use crate::declaration::Declaration;
use crate::validate::{Seen, duplicate, is_reserved, prefixes, under_own};
use crate::{CORE, words};
use core_base::register::{Name, Refusal};
use core_pack_api::room_binding::{EventShape, words as relay_words};
use core_rows::store::Shape;
use std::collections::{BTreeMap, BTreeSet};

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
pub(crate) fn check<'a>(decl: &'a Declaration, seen: &mut Seen<'a>) -> Result<(), Refusal> {
    let pack = &decl.name;
    let prefixes = prefixes(pack);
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
        seen.own("room binding kind", &rb.kind)?;
        seen.own("room binding verb", &rb.bind_verb)?;
        if rb.conversation_purpose.as_str().len() > 64 {
            return bad(format!(
                "the room binding {} names a conversation purpose {} longer than 64 bytes",
                rb.kind, rb.conversation_purpose
            ));
        }
        seen.once("room binding", &rb.kind)?;
        if !bind_verbs.insert(&rb.bind_verb) {
            return Err(duplicate(pack, &format!("room binding verb {}", rb.bind_verb)));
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
        if kind.shape != Shape::Table || !under_own(prefixes, &kind.table) {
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

    let mut bound_by_verb: BTreeMap<&Name, &Name> = BTreeMap::new();
    for bv in &decl.bound_verbs {
        seen.declare("bound verb", &bv.verb)?;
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
        if under_own(prefixes, &bv.binding_kind)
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
        bound_by_verb.insert(&bv.verb, &bv.binding_kind);
    }

    check_bound_powers(decl, &bound_by_verb)
}

/// Ensures every bound verb declares a non-reserved power and that no bound verb's power is shared
/// with an unbound verb (including a bind verb) or a verb bound to a different `binding_kind`.
fn check_bound_powers(
    decl: &Declaration,
    bound_by_verb: &BTreeMap<&Name, &Name>,
) -> Result<(), Refusal> {
    if bound_by_verb.is_empty() {
        return Ok(());
    }
    let pack = &decl.name;
    let bad = |why: String| {
        Err(Refusal::new(
            words::ROOM_BINDING,
            format!("the pack {pack}: {why}"),
        ))
    };
    let mut bound_powers: BTreeMap<&Name, (&Name, &Name)> = BTreeMap::new();
    for (&verb_name, &binding_kind) in bound_by_verb {
        let verb = decl
            .verbs
            .iter()
            .find(|v| &v.name == verb_name)
            .expect("bound verb checked above");
        if is_reserved(&verb.power) {
            return bad(format!(
                "the bound verb {verb_name} declares the reserved power {}, which cannot be admitted onto a room-seat grant",
                verb.power
            ));
        }
        let (first_verb, first_kind) = *bound_powers
            .entry(&verb.power)
            .or_insert((verb_name, binding_kind));
        if first_kind != binding_kind {
            return bad(format!(
                "the power {} is shared by bound verb {first_verb} (under {first_kind}) and bound verb {verb_name} (under {binding_kind})",
                verb.power
            ));
        }
    }
    for verb in &decl.verbs {
        let Some(&(bound_verb, binding_kind)) = bound_powers.get(&verb.power) else {
            continue;
        };
        if bound_by_verb.get(&verb.name).copied() != Some(binding_kind) {
            return bad(format!(
                "the power {} is shared by bound verb {bound_verb} (under {binding_kind}) and unbound verb {}",
                verb.power, verb.name
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::tests::{core, n, refused_with, rejects};
    use crate::{
        BodyForm, Declaration, EffectDecl, RoomSeatVerb, Undo, VerbDecl, Version, put_together,
        validate, words,
    };
    use core_decls::checkin::classes::REVERSIBLE_WORK;
    use core_decls::setting::{CompareRule, KeyDecl, Value};
    use core_pack_api::room_binding::{
        BoundVerbDecl, EventShape, RoomBindingDecl, words as relay_words,
    };
    use core_rows::store::{DocumentForm, KindDecl, Shape};

    fn write(verb: &'static str, effect: &'static str) -> VerbDecl {
        VerbDecl::write(
            n(verb),
            n(verb),
            n(verb),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[n(effect)],
        )
    }

    fn read(verb: &'static str) -> VerbDecl {
        VerbDecl::read(n(verb), n(verb), n(verb))
    }

    fn bound(verb: &'static str, kind: &'static str, event: Option<EventShape>) -> BoundVerbDecl {
        BoundVerbDecl {
            verb: n(verb),
            binding_kind: n(kind),
            event,
        }
    }

    fn porch() -> Declaration {
        let mut d = Declaration::new(n("porch"), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        for kind in ["porch.binding", "porch.side", "porch.plain"] {
            d.kinds.push(KindDecl::new(n(kind), n(kind), Shape::Table));
        }
        d.effects.push(EffectDecl {
            name: n("porch.rows"),
            guarded: false,
        });
        for (kind, bind) in [
            ("porch.binding", "porch.bind"),
            ("porch.side", "porch.side_bind"),
        ] {
            d.room_bindings.push(RoomBindingDecl {
                kind: n(kind),
                bind_verb: n(bind),
                conversation_purpose: n("porch.conversation"),
            });
            d.verbs.push(write(bind, "porch.rows"));
        }
        d.verbs.extend([
            read("porch.read"),
            write("porch.say", "porch.rows"),
            write("porch.press", "porch.rows"),
        ]);
        d.bound_verbs = vec![
            bound("porch.read", "porch.binding", None),
            bound("porch.say", "porch.binding", Some(EventShape::Text)),
            bound("porch.press", "porch.side", Some(EventShape::RowAndText)),
        ];
        d.words.error_words = relay_words::ALL.to_vec();
        d
    }

    fn bell(binding: &'static str) -> Declaration {
        let mut d = Declaration::new(n("bell"), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects.push(EffectDecl {
            name: n("bell.rows"),
            guarded: false,
        });
        d.verbs.push(write("bell.stop", "bell.rows"));
        d.bound_verbs
            .push(bound("bell.stop", binding, Some(EventShape::Bare)));
        d.words.error_words = vec![
            relay_words::RELAY_DENIED,
            relay_words::RELAY_BAD_SOURCE,
            relay_words::RELAY_SOURCE_CONFLICT,
        ];
        d
    }

    #[test]
    fn valid_room_bindings_and_cross_pack_bound_verbs_build_and_share_relay_words() {
        let tables = put_together(&core(), &[porch(), bell("porch.binding")]).unwrap();
        assert!(tables.waiting.is_empty());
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
        for (verb, event) in [
            ("porch.read", None),
            ("porch.say", Some(EventShape::Text)),
            ("bell.stop", Some(EventShape::Bare)),
        ] {
            assert_eq!(
                tables.verbs.get(&n(verb)).unwrap().room_seat,
                Some(RoomSeatVerb::Bound {
                    binding_kind: n("porch.binding"),
                    event
                }),
                "{verb}"
            );
        }
    }

    #[test]
    fn bell_waits_for_a_missing_pack_or_binding_but_cannot_bind_a_core_kind() {
        for (kind, packs) in [
            ("porch.binding", vec![bell("porch.binding")]),
            ("porch.plain", vec![porch(), bell("porch.plain")]),
        ] {
            let tables = put_together(&core(), &packs).unwrap();
            assert!(
                tables
                    .waiting
                    .iter()
                    .any(|u| u.name == n(kind) && u.by == n("bell.stop"))
            );
        }
        refused_with(validate(&bell("memory.entity")), words::UNKNOWN_REFERENCE);
    }

    #[test]
    fn room_binding_validation_refuses_undeclared_wrong_shape_and_mismatched_verbs() {
        use words::{NOT_UNDER_OWN_NAME, ROOM_BINDING, UNKNOWN_REFERENCE};
        rejects(porch(), UNKNOWN_REFERENCE, |d| {
            d.room_bindings[0].kind = n("porch.ghost");
            for v in &mut d.bound_verbs[..2] {
                v.binding_kind = n("porch.ghost");
            }
        });
        rejects(porch(), NOT_UNDER_OWN_NAME, |d| {
            d.room_bindings[0].kind = n("talk.relay.binding")
        });
        rejects(porch(), ROOM_BINDING, |d| {
            d.kinds[0] = KindDecl::new(
                n("porch.binding"),
                core_rows::memory::TABLE_ENTITY,
                Shape::Entity {
                    document: Some(DocumentForm::Text),
                },
            );
        });
        rejects(porch(), ROOM_BINDING, |d| {
            d.room_bindings[0].bind_verb = n("porch.read");
            d.bound_verbs.remove(0);
        });
        rejects(porch(), ROOM_BINDING, |d| {
            d.bound_verbs[0].event = Some(EventShape::Bare)
        });
        rejects(porch(), ROOM_BINDING, |d| d.bound_verbs[1].event = None);
        rejects(porch(), ROOM_BINDING, |d| {
            d.bound_verbs
                .push(bound("porch.bind", "porch.side", Some(EventShape::Bare)));
        });
        rejects(porch(), NOT_UNDER_OWN_NAME, |d| {
            d.words.error_words.clear();
            d.words.receipt_words.push(relay_words::RELAY_DENIED);
        });
        let mut plain = Declaration::new(n("plain"), Version::new(0, 1, 0));
        plain.words.error_words.push(relay_words::RELAY_DENIED);
        refused_with(validate(&plain), NOT_UNDER_OWN_NAME);
    }

    fn set_power(d: &mut Declaration, verb: &'static str, power: &'static str) {
        d.verbs
            .iter_mut()
            .find(|v| v.name == n(verb))
            .unwrap()
            .power = n(power);
    }

    #[test]
    fn a_risky_setting_power_is_refused_for_bound_but_allowed_for_unbound_verbs() {
        let mut d = porch();
        d.keys.push(
            KeyDecl::new(
                n("porch.risky"),
                Value::Bool(false),
                Value::Bool(false),
                CompareRule::NotComparable,
            )
            .risky(),
        );
        let power = "setting.key.porch.risky";
        d.verbs.push(write("porch.tweak", "porch.rows"));
        set_power(&mut d, "porch.tweak", power);
        validate(&d).expect("unbound verb");
        d.verbs.pop();
        set_power(&mut d, "porch.say", power);
        refused_with(validate(&d), words::ROOM_BINDING);
    }

    #[test]
    fn bound_verb_powers_refuse_reserved_and_cross_boundary_sharing_and_allow_same_binding_sharing()
    {
        rejects(porch(), words::ROOM_BINDING, |d| {
            d.verbs.push(read("porch.other"));
            set_power(d, "porch.other", "porch.read");
        });
        for verb in ["porch.bind", "porch.press"] {
            rejects(porch(), words::ROOM_BINDING, |d| {
                set_power(d, verb, "porch.say")
            });
        }
        let mut same = porch();
        set_power(&mut same, "porch.say", "porch.read");
        validate(&same).unwrap();
        let tables = put_together(&core(), &[same]).unwrap();
        for verb in ["porch.read", "porch.say"] {
            assert_eq!(
                tables.verbs.get(&n(verb)).unwrap().decl.power,
                n("porch.read")
            );
        }
    }
}
