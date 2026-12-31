//! The pack's tests through the Gate and the base host, in ONE test binary. `harness`: the vault with the notes
//! pack (the rows a set is cut from) and this pack; `gate`: one test per sentence of the brief's section 6 that can
//! pass on the core as it is; `owed`: the four tests every pack owes; `take` with `connector`: the custody of what
//! comes back through the port `train.compute`; `recipe_folder`: a recipe taken from its folder at run time.

mod connector;
mod gate;
mod harness;
mod owed;
mod take;
mod trainer_scope;
mod base;
mod dispatch;
mod gpu;
mod lineage;
mod recipe_folder;
mod owner_key_training;
mod train_drafter;
mod train_file_custody;
mod train_ordered_rows;
mod train_receipt_tails;
mod train_skill_dispatch;
