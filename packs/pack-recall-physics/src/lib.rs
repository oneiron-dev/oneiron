#![forbid(unsafe_code)]
//! Opt-in, stateless readers of the recall ARM forms.

mod corpus;
mod math;
mod partitions;
mod spinor;
#[cfg(test)]
mod tests;
mod triband;

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::roles::{DELEGATE, MEMBER, STEWARD};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, FileDecl,
    HookOutcome, HookPoint, Pin, PlaceFrom, RolePreset, ShownTo, VerbDecl, VerbMark, Version,
};
use forms_recall_ranking::{ArmAsked, ArmFinds, names};
pub use partitions::{PartitionedPhysicsVault, RowAccessMeta, ScopePartitionKey, ViewerSight};

pub const PACK: Name = Name::new("recall_physics");
pub const VERSION: Version = Version::new(0, 1, 0);
pub const INPUT_REFUSED: Name = Name::new("recall_physics.input_refused");
const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub mod arms {
    use super::Name;
    pub const PHYS_EMBED: Name = Name::new("recall_physics.arm.phys_embed");
    pub const PHYS_EMBED_SLATER: Name = Name::new("recall_physics.arm.phys_embed_slater");
    pub const PHYS_MAXSIM: Name = Name::new("recall_physics.arm.phys_maxsim");
    pub const PHYS_PRF_R2: Name = Name::new("recall_physics.arm.phys_prf_r2");
    pub const PHYS_RIDGE: Name = Name::new("recall_physics.arm.phys_ridge");
    pub const PHYSICS_TRIBAND: Name = Name::new("recall_physics.arm.physics_triband");
    pub const PHYSICS_SLEEP: Name = Name::new("recall_physics.arm.physics_sleep");
    pub const PHYSICS_SEEDED: Name = Name::new("recall_physics.arm.physics_seeded");
    pub const PHYSICS_FAST: Name = Name::new("recall_physics.arm.physics_fast");
    pub const LOCAL_RIDGE_QPROJ: Name = Name::new("recall_physics.arm.local_ridge_qproj");
    pub const CAUSAL_CHOL_RIDGE: Name = Name::new("recall_physics.arm.causal_chol_ridge");
    pub const ALL: [Name; 11] = [
        PHYS_EMBED,
        PHYS_EMBED_SLATER,
        PHYS_MAXSIM,
        PHYS_PRF_R2,
        PHYS_RIDGE,
        PHYSICS_TRIBAND,
        PHYSICS_SLEEP,
        PHYSICS_SEEDED,
        PHYSICS_FAST,
        LOCAL_RIDGE_QPROJ,
        CAUSAL_CHOL_RIDGE,
    ];
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.verbs = arms::ALL
        .map(|verb| VerbDecl {
            place: PlaceFrom::Input,
            shows_to: ShownTo::Input {
                people: true,
                contacts: true,
            },
            answer_not_kept: true,
            ..VerbDecl::read(verb, names::ARM_ASKED, names::ARM_ROWS)
        })
        .into();
    d.verb_marks = arms::ALL
        .map(|verb| (verb, VerbMark::RequiresReadSight))
        .into();
    d.words.role_presets = [MEMBER, STEWARD, DELEGATE]
        .map(|role| RolePreset {
            role,
            powers: arms::ALL.into(),
        })
        .into();
    d.words.error_words = vec![INPUT_REFUSED];
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<ArmAsked>(names::ARM_ASKED);
    w.form::<ArmFinds>(names::ARM_ROWS);
}

/// No stored corpus, derived operators, or reader state survives a call.
pub struct PhysicsBody;

pub fn body() -> PhysicsBody {
    PhysicsBody
}

fn refused() -> Refusal {
    Refusal::new(
        INPUT_REFUSED,
        "expected a physics arm and its recall input".to_owned(),
    )
}

fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Ok(value),
        _ => Err(refused()),
    }
}

impl CompiledBody for PhysicsBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = decode(input)?;
        if !arms::ALL.contains(name)
            || frame.place.is_none()
            || frame.amount.is_some()
            || frame.payer.is_some()
            || !frame.recipients.is_empty()
        {
            return Err(refused());
        }
        let asked: ArmAsked = decode(&frame.args)?;
        core.reads_end_by(None);
        let found = corpus::read(name, view, core, &asked);
        Ok(Answer {
            output: postcard::to_allocvec(&found).map_err(|_| refused())?,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(refused())
    }
}
