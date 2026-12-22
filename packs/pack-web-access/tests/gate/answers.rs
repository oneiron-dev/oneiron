//! Sentence 1 and the brief's DROP invariant ("nothing that records a call holds its query, its address or its
//! results"), against the Gate's kept answers: `web.fetch` and `web.search` are declared writes (the lead's ruling),
//! and the Gate keeps a write's answer for a repeat in a row no erase reaches (the guide, part 3). Both say
//! `answer_not_kept`, as `web.crawl` does: a look's page and a search's hits are handed to the caller and kept in no
//! row. A test pack, `birdsource`, fills `web.source` as a pack inside the vault would.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};
use pack_web_access::forms::{Hit, Hits};

const SOURCE: Name = Name::new("birdsource");
const QUERY: Name = Name::new("birdsource.query");

/// The source: one hit for every question.
struct Source {
    declaration: Declaration,
}

impl CompiledBody for Source {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let hit = Hit { title: "Kingfisher Ledger".into(), address: "https://birds.example.net/kingfisher".into(), snippet: "the blue flash over the millpond".into() };
        let hits = Hits {
            provider: SOURCE,
            hits: vec![hit],
            cost_millionths: None,
            cost_estimated: false,
        };
        Ok(Answer { output: postcard::to_allocvec(&hits).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
