//! Home's paired-result and winning-seat tests use this same trainer.

#[path = "../../../test_trainer_scope.rs"]
mod scope;

pub use scope::{FILLER, FINISH, Finish};

pub fn filler() -> (core_pack_api::Declaration, scope::TrainerScope) {
    scope::filler(core_pack_api::base::register::Name::new("train.scope.trainer"))
}
