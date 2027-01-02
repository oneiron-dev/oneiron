//! The facet a frame is drawn for: what of its person's memory and skills it is shown, and what tells its frames from
//! those of its siblings. Two facets are one reader, so the reader alone does not tell them apart.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::carry::facet_policy::{
    MemoryLane, MemoryLanePolicy, MemorySharingMode, facet_key, is_facet_slug,
};
use core_pack_api::rows::scope::Place;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const PURPOSE_FACET: Purpose = Purpose::new("board.facet");

/// A facet as the caller resolved it (`agentdef.facet.resolve`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardFacetOverlay {
    /// The reader of the frame.
    pub core_person: Id,
    pub facet_id: String,
    pub facet_key: Id,
    pub display_name: String,
    pub role_prompt: String,
    /// `None`: every skill of the person. Empty: none.
    pub skill_filter: Option<BTreeSet<String>>,
    pub memory_sharing: MemorySharingMode,
    pub policy_revision: u32,
}

/// What a facet is given at one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FacetContextResult {
    /// What stands after the instructions of the person's definition.
    pub prompt_overlay: String,
    pub visible_skills: Vec<String>,
    /// Empty: it recalls nothing here. Siblings' places can lie inside one of these: each row recalled is judged again
    /// ([`MemoryLanePolicy::admits_row_place`]).
    pub recall_places: Vec<Place>,
    /// Where a note it makes belongs. In the person's own lane the note still says which facet made it.
    pub write_lane: MemoryLane,
    /// Another for every other facet, revision of its policy, place, skill and word of it.
    pub cache_key_material: [u8; 32],
}

impl BoardFacetOverlay {
    /// True when the facet is one of `reader`'s, by its own key.
    pub fn is_of(&self, reader: Id) -> bool {
        self.core_person == reader
            && is_facet_slug(&self.facet_id)
            && self.facet_key == facet_key(reader, &self.facet_id)
    }

    pub fn lanes(&self) -> MemoryLanePolicy {
        MemoryLanePolicy {
            person: self.core_person,
            facet_key: self.facet_key,
            mode: self.memory_sharing,
        }
    }

    /// What the facet is given at `base_place`, of a person with `core_skills`.
    pub fn context(&self, core_skills: &[String], base_place: &Place) -> FacetContextResult {
        let lanes = self.lanes();
        let passes = |skill: &&String| {
            self.skill_filter
                .as_ref()
                .is_none_or(|filter| filter.contains(*skill))
        };
        let visible_skills: Vec<String> = core_skills.iter().filter(passes).cloned().collect();
        let of = postcard::to_allocvec(&(self, &visible_skills, base_place)).expect("plain data");
        FacetContextResult {
            prompt_overlay: self.role_prompt.clone(),
            visible_skills,
            recall_places: lanes.recall_scope_places(base_place),
            write_lane: lanes.write_target(),
            cache_key_material: *Id::of(PURPOSE_FACET, &[&of]).as_bytes(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::rows::scope::Axis;

    fn mira() -> Id {
        Id::of(Purpose::new("test.facet_overlay"), &[b"mira"])
    }
    fn home() -> Place {
        Place::whole_world(Id::of(Purpose::new("test.facet_overlay"), &[b"home"]))
    }
    fn facet(facet_id: &str, memory_sharing: MemorySharingMode) -> BoardFacetOverlay {
        BoardFacetOverlay {
            core_person: mira(),
            facet_id: facet_id.into(),
            facet_key: facet_key(mira(), facet_id),
            display_name: format!("Mira · {facet_id}"),
            role_prompt: "Be kind.".into(),
            skill_filter: None,
            memory_sharing,
            policy_revision: 1,
        }
    }
    fn key(of: &BoardFacetOverlay) -> [u8; 32] {
        of.context(&[], &home()).cache_key_material
    }

    #[test]
    fn two_miras_never_share_a_frame_and_a_change_of_either_makes_another() {
        use MemorySharingMode::*;
        let (lab, daily) = (
            facet("lab", SharedCoreReadWrite),
            facet("daily", SharedCoreReadWrite),
        );
        assert_eq!(key(&lab), key(&lab.clone()));
        let others = [
            daily,
            BoardFacetOverlay {
                policy_revision: 2,
                ..lab.clone()
            },
            BoardFacetOverlay {
                memory_sharing: IsolatedNotes,
                ..lab.clone()
            },
            BoardFacetOverlay {
                role_prompt: "Be brief.".into(),
                ..lab.clone()
            },
            BoardFacetOverlay {
                skill_filter: Some([].into()),
                ..lab.clone()
            },
        ];
        let keys: BTreeSet<_> = others.iter().chain([&lab]).map(key).collect();
        assert_eq!(keys.len(), others.len() + 1);
        let elsewhere = Place {
            project: Axis::One(mira()),
            ..home()
        };
        assert_ne!(lab.context(&[], &elsewhere).cache_key_material, key(&lab));
        assert_ne!(
            lab.context(&["papers".into()], &home()).cache_key_material,
            key(&lab)
        );
    }

    #[test]
    fn each_mode_recalls_and_writes_where_it_may() {
        use MemorySharingMode::*;
        let own = Place {
            facet: Axis::One(facet_key(mira(), "lab")),
            ..home()
        };
        let core = MemoryLane::Core { person: mira() };
        let local = MemoryLane::FacetLocal {
            person: mira(),
            facet_key: facet_key(mira(), "lab"),
        };
        for (mode, places, lane) in [
            (SharedCoreReadWrite, vec![home(), own], core),
            (SharedCoreReadOnlyLocalWrite, vec![home(), own], local),
            (IsolatedNotes, vec![own], local),
        ] {
            let given = facet("lab", mode).context(&[], &home());
            assert_eq!((given.recall_places, given.write_lane), (places, lane));
        }
    }

    #[test]
    fn skills_are_those_of_the_person_that_the_filter_names() {
        let core = ["papers".to_string(), "calendar".to_string()];
        let skills = |filter: Option<&[&str]>| {
            let skill_filter =
                filter.map(|names| names.iter().map(|name| name.to_string()).collect());
            let of = BoardFacetOverlay {
                skill_filter,
                ..facet("lab", MemorySharingMode::IsolatedNotes)
            };
            of.context(&core, &home()).visible_skills
        };
        assert_eq!(skills(None), core);
        assert_eq!(skills(Some(&["papers", "lasers"])), ["papers"]);
        assert!(skills(Some(&[])).is_empty());
    }

    #[test]
    fn a_facet_is_of_its_person_by_its_own_key() {
        let lab = facet("lab", MemorySharingMode::IsolatedNotes);
        assert!(lab.is_of(mira()));
        assert!(!lab.is_of(home().world));
        assert!(
            !BoardFacetOverlay {
                facet_id: "daily".into(),
                ..lab.clone()
            }
            .is_of(mira())
        );
        assert!(
            !BoardFacetOverlay {
                facet_id: "Lab".into(),
                facet_key: facet_key(mira(), "Lab"),
                ..lab
            }
            .is_of(mira())
        );
    }
}
