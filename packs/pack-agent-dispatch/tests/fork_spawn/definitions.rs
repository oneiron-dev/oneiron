//! Observe resolution through the saved definitions pack.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::{ActInput, CompiledBody};
pub use forms_agentdef::{Patch, ResolveInput as Asked, Resolved};
pub use pack_agent_definitions::verbs::RESOLVE;
use proofs_host::{Build, openings::overlaid};
pub use proofs_host::{decode as read, models::encode as bytes};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct Desk {
    answers: Arc<Mutex<Vec<(Asked, Option<Resolved>)>>>,
}

impl Desk {
    pub fn observe(&self, build: Build) -> Build {
        let declaration = pack_agent_definitions::declaration();
        let log = self.answers.clone();
        let body = overlaid(
            &declaration,
            pack_agent_definitions::body(),
            move |real, name, cx, view, input, core| {
                if name != &RESOLVE {
                    return None;
                }
                Some(real.call(name, cx, view, input, core).inspect(|answer| {
                    let frame: ActInput = read(input);
                    log.lock()
                        .unwrap()
                        .push((read(&frame.args), read(&answer.output)));
                }))
            },
        );
        build.with_pack(declaration, body)
    }

    fn answers(&self) -> Vec<(Asked, Option<Resolved>)> {
        self.answers.lock().expect("one thread").clone()
    }

    pub fn choices(&self) -> Vec<(Option<String>, Option<Patch>)> {
        let choice = |(asked, _)| match asked {
            Asked::Select {
                template, one_shot, ..
            } => Some((template, one_shot)),
            _ => None,
        };
        self.answers().into_iter().filter_map(choice).collect()
    }

    pub fn chosen(&self) -> Vec<Resolved> {
        let chosen = |(asked, answer)| match asked {
            Asked::Select { .. } => answer,
            _ => None,
        };
        self.answers().into_iter().filter_map(chosen).collect()
    }

    pub fn traces(&self, child: Id) -> Vec<Resolved> {
        let of_child = |(asked, answer)| (asked == Asked::Run { child }).then_some(answer);
        let answers = self.answers().into_iter().filter_map(of_child);
        answers.flatten().collect()
    }
}
