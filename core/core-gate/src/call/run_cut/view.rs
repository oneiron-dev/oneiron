//! What a start changes of the view its child is given, as the run it opens carries it: of each change where it is kept,
//! its digest and whose it is, and no word of any. The words stand in the version of the definition that keeps them, and
//! those of a call in the protected row of the run it opened. Both are read again each time the child is shown its view,
//! so an erase of either reaches it, and nothing that is saved or set later does.

use super::ActiveCut;
use super::layout::view_seed;
use crate::judge::Judged;
use crate::types::ReadState;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_pack_api::ContentHash;
use core_pack_api::definition::{Cut, ForkedContext, Layer, Reference, digest_of};
use core_rows::memory::TABLE_ENTITY;
use core_rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The change a run was opened with. It is written with the run and never again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ViewCut {
    /// The kind of view that is changed.
    pub(super) view: Name,
    /// The version of a view it is made on, in place of the one the starter was shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) pin: Option<Cut>,
    /// In the order they are laid in.
    pub(super) parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Part {
    pub(super) layer: Layer,
    pub(super) kept: KeptIn,
    pub(super) digest: ContentHash,
}

/// Where the words of a part stand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum KeptIn {
    /// In this version of a definition.
    Definition(Reference),
    /// In the protected row of this run: the call that opened it said them.
    Run(Id),
}

impl ViewCut {
    /// What a start opens its child `child` with; `None`: the view as it is given. `chosen` is the answer the start was
    /// chosen by. What the definitions keep counts only where one of them was `picked`: a start of the starter's own
    /// definition is a fork of nothing. The change the starter itself was opened with goes on under the child's own as a
    /// part of the starter's view, unless the child's is made on another version.
    pub(super) fn of_start(
        chosen: Option<&ForkedContext>,
        picked: bool,
        handed: Option<&ViewCut>,
        child: Id,
    ) -> Option<ViewCut> {
        let kept = chosen.filter(|_| picked).map(|chosen| &chosen.kept);
        let kept = kept.into_iter().flatten();
        let call = chosen.and_then(|chosen| chosen.call.as_ref());
        let said = kept.clone().flat_map(|kept| &kept.says).chain(call);
        let mut pin = said.rev().find_map(|change| change.pin.clone());
        let mut parts = Vec::new();
        let same = |handed: &&ViewCut| chosen.is_none_or(|chosen| chosen.view == handed.view);
        let handed = handed.filter(same).filter(|_| pin.is_none());
        if let Some(handed) = handed {
            pin.clone_from(&handed.pin);
            let of_the_starter = handed.parts.iter().cloned().map(|part| Part {
                layer: Layer::Agent,
                ..part
            });
            parts.extend(of_the_starter);
        }
        parts.extend(kept.map(|kept| Part {
            layer: Layer::Template,
            kept: KeptIn::Definition(kept.at.clone()),
            digest: digest_of(&kept.says),
        }));
        parts.extend(call.map(|call| Part {
            layer: Layer::Call,
            kept: KeptIn::Run(child),
            digest: digest_of(std::slice::from_ref(call)),
        }));
        let view = chosen.map(|chosen| &chosen.view);
        let view = view.or(handed.map(|handed| &handed.view))?.clone();
        (pin.is_some() || !parts.is_empty()).then_some(ViewCut { view, pin, parts })
    }

    /// What `parent`, the run a start is made in, hands on of the change it was opened with itself.
    pub(super) fn handed_on<'p>(
        read: &ReadState,
        judged: &Judged,
        parent: Option<&'p ActiveCut>,
    ) -> Option<&'p ViewCut> {
        let parent = parent?;
        let own = parent.record.spawn.as_ref()?.fork.as_ref()?.view()?;
        let stands = !view_seed::made_its_own(read, judged, parent, &own.view);
        (stands && parent.record.launch_place == judged.input.place).then_some(own)
    }

    /// The rows of Memory it is read from.
    pub(super) fn rows(&self) -> impl Iterator<Item = RowKey> {
        let kept = self.parts.iter().filter_map(|part| match &part.kept {
            KeptIn::Definition(at) => Some(at.line),
            KeptIn::Run(_) => None,
        });
        let lines = self.pin.iter().map(|pin| pin.line).chain(kept);
        lines.map(|line| RowKey::by_id(TABLE_ENTITY, line.entity.0))
    }

    /// Where the chosen definitions keep theirs, and the digest of each.
    pub(super) fn of_definitions(&self) -> Vec<(&Reference, &ContentHash)> {
        let of_the_choice = |part: &&Part| part.layer == Layer::Template;
        let parts = self.parts.iter().filter(of_the_choice);
        let kept = parts.filter_map(|part| match &part.kept {
            KeptIn::Definition(at) => Some((at, &part.digest)),
            KeptIn::Run(_) => None,
        });
        kept.collect()
    }

    /// The digest of what the call that opened `run` said; `None`: nothing.
    pub(super) fn said_by(&self, run: Id) -> Option<&ContentHash> {
        let parts = self.parts.iter();
        let mut own = parts.filter(|part| part.kept == KeptIn::Run(run));
        own.next().map(|part| &part.digest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use core_pack_api::definition::{Basis, ContextPatch, Field, Frontiers, KeptPatches, Sparse};
    use core_rows::document::{DocumentId, Version};
    use core_rows::memory::EntityId;

    const TRIAL: Purpose = Purpose::new("gate.trial.view");

    fn line(of: &str) -> DocumentId {
        DocumentId::head(EntityId::of(&[of.as_bytes()]))
    }

    fn stands() -> Frontiers {
        let nothing = Version::of(std::iter::empty());
        Frontiers::of(&nothing, &nothing)
    }

    fn at_a_cut(of: &str) -> Cut {
        Cut {
            line: line(of),
            at: stands(),
        }
    }

    fn a_change(pin: Option<&str>) -> ContextPatch {
        let says = Sparse::default().deleting("now", Field::Rows);
        ContextPatch {
            pin: pin.map(at_a_cut),
            deleted: says.deleted,
            ..ContextPatch::default()
        }
    }

    fn chosen(kept: &[(&str, Option<&str>)], call: Option<ContextPatch>) -> ForkedContext {
        let kept = kept.iter().map(|(of, pin)| KeptPatches {
            at: Reference {
                kind: Name::new("trial.definition"),
                line: line(of),
                basis: Basis::Pinned(stands()),
            },
            says: vec![a_change(*pin)],
        });
        ForkedContext {
            view: Name::new("trial.view"),
            kept: kept.collect(),
            call,
        }
    }

    fn layers(cut: &Option<ViewCut>) -> Vec<Layer> {
        let parts = cut.iter().flat_map(|cut| &cut.parts);
        parts.map(|part| part.layer).collect()
    }

    /// What is handed on is of the starter's view, under what this start picked and said; a pin of its own takes the
    /// place of all of it, and what a definition keeps that nobody picked is not laid.
    #[test]
    fn a_start_lays_its_own_change_over_the_one_its_starter_was_opened_with() {
        let run = |of: &str| Id::of(TRIAL, &[of.as_bytes()]);
        let own = chosen(&[("root", None), ("leaf", None)], Some(a_change(None)));
        let first = ViewCut::of_start(Some(&own), true, None, run("child"));
        let of_the_choice = [Layer::Template, Layer::Template, Layer::Call];
        assert_eq!(layers(&first), of_the_choice);

        let handed = ViewCut::of_start(None, false, first.as_ref(), run("grandchild"));
        assert_eq!(layers(&handed), [Layer::Agent; 3]);
        let said = handed.as_ref().and_then(|cut| cut.said_by(run("child")));
        assert!(
            said.is_some(),
            "its words stay where the run it was said for has them"
        );

        let more = ViewCut::of_start(Some(&own), true, first.as_ref(), run("grandchild"));
        let all = [vec![Layer::Agent; 3], of_the_choice.to_vec()].concat();
        assert_eq!(layers(&more), all);

        let not_picked = ViewCut::of_start(Some(&own), false, None, run("child"));
        assert_eq!(layers(&not_picked), [Layer::Call]);
        let kept_alone = chosen(&[("own", None)], None);
        assert_eq!(
            ViewCut::of_start(Some(&kept_alone), false, None, run("child")),
            None
        );

        let pinned = chosen(&[("root", Some("old"))], Some(a_change(Some("new"))));
        let pinned = ViewCut::of_start(Some(&pinned), true, first.as_ref(), run("grandchild"));
        assert_eq!(layers(&pinned), [Layer::Template, Layer::Call]);
        let pin = pinned.and_then(|cut| cut.pin);
        assert_eq!(
            pin,
            Some(at_a_cut("new")),
            "the last word on the basis is the call's"
        );
    }
}
