//! A definition is one document, and each of its versions is a cut of it: who may save the next one, what two machines
//! that did not know of each other make of it together, what a fork follows, what a run was started on, and that what
//! was saved, asked and answered before is read as it was. In real vaults of the shared laboratory.

#[path = "definition_lines/calls.rs"]
mod calls;
#[path = "definition_lines/contexts.rs"]
mod contexts;
#[path = "definition_lines/earlier.rs"]
mod earlier;
#[path = "definition_lines/forks.rs"]
mod forks;
#[path = "definition_lines/forms.rs"]
mod forms;
#[path = "definition_lines/machines.rs"]
mod machines;
#[path = "definition_lines/rows.rs"]
mod rows;
#[path = "definition_lines/saves.rs"]
mod saves;
