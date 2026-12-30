//! A program built without the feature `iroh`: the host keeps the door-to-door path alone, and a flag of the iroh
//! path is refused with the reason.

use super::{DoorPath, Given, SharedPath};
use core_machine::MachineId;
use std::path::Path;

#[derive(Default)]
pub struct MeshWiring;

impl MeshWiring {
    pub fn new() -> MeshWiring {
        MeshWiring
    }
    pub fn read_flag(&mut self, flag: &str, _value: &str) -> Option<Result<(), String>> {
        flag.starts_with("--iroh").then(|| {
            Err(format!(
                "{flag}: this program is built without the iroh path (feature iroh)"
            ))
        })
    }
    pub fn peer_machines(&self) -> Vec<MachineId> {
        Vec::new()
    }
    pub fn path_beside(&mut self, door: &DoorPath, _keys: &Path) -> SharedPath {
        SharedPath::new(door.clone())
    }
    pub fn attach(&self, _host: &mut crate::Host, _given: Given) {}
}
