//! Record session pieces and links while the real vault processes room posts.
use super::{Door, Imports, SentImport as Sent, done};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::os::unix::net::UnixStream;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Clone, Debug, Default)]
pub(crate) struct Kept {
    pub(crate) id: String,
    pub(crate) parent: Option<String>,
    pub(crate) bytes: Vec<u8>,
    pub(crate) links: Vec<(String, String)>,
    pub(crate) added: Vec<usize>,
}

#[derive(Default)]
pub(crate) struct Service {
    person: Value,
    import: Import,
    posts: usize,
    post_unheard: bool,
    // Keep unanswered sockets open until the hook times out.
    unanswered: Vec<UnixStream>,
    sent: Vec<Sent>,
    kept: BTreeMap<(String, String), Kept>,
    pieces: BTreeMap<String, Vec<u8>>,
}

impl Service {
    pub(crate) const WAIT: Duration = Duration::from_secs(60);

    pub(crate) fn new(person: Value) -> Self {
        Self {
            person,
            ..Self::default()
        }
    }

    fn silence(&mut self, hook: &UnixStream) -> Option<String> {
        self.unanswered.push(hook.try_clone().unwrap());
        None
    }

    fn take(&mut self, sent: Sent) -> Value {
        self.sent.push(sent.clone());
        let mut bytes = sent.bytes;
        if let (Some(version), Some(offset), Some(total)) = (sent.snapshot, sent.offset, sent.total)
        {
            let got = self.pieces.entry(version).or_default();
            if offset == got.len() {
                got.append(&mut bytes);
            }
            if got.len() < total {
                return json!({"next": got.len()});
            }
            bytes.clone_from(got);
        }
        let id = format!("session-{:04}", self.kept.len());
        let kept = self
            .kept
            .entry((sent.harness, sent.native))
            .or_insert_with(|| Kept {
                id,
                parent: sent.parent,
                ..Kept::default()
            });
        fn lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
            bytes
                .split_inclusive(|b| *b == b'\n')
                .filter(|s| s.ends_with(b"\n"))
        }
        let added = {
            let mut old = lines(&kept.bytes);
            lines(&bytes)
                .filter(|line| old.next() != Some(*line))
                .count()
        };
        kept.bytes = bytes;
        kept.added.push(added);
        if let Some(link) = sent.room.zip(sent.turn)
            && !kept.links.contains(&link)
        {
            kept.links.push(link);
        }
        json!({"session": kept.id, "added": added})
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Import {
    #[default]
    Taken,
    Forward,
    Refused,
    Silent,
    Cut,
}

impl Imports for Mutex<Service> {
    const READ_TIMEOUT: Option<Duration> = Some(Service::WAIT);

    fn forwarded(&self, hook: &UnixStream, line: &str, answer: String) -> Option<String> {
        let posts = line.matches(r#""verb":"talk.turn.post""#).count();
        let mut service = self.lock().unwrap();
        service.posts += posts;
        if posts > 0 && service.post_unheard {
            return service.silence(hook);
        }
        Some(answer)
    }

    fn import(
        &self,
        hook: &mut UnixStream,
        id: Value,
        sent: Sent,
        forward: impl FnOnce() -> Option<String>,
    ) -> Option<String> {
        let mut service = self.lock().unwrap();
        match service.import {
            Import::Forward => {
                drop(service);
                forward()
            }
            Import::Refused => {
                let error =
                    json!({"code":-32000, "message":"not now", "data":{"word":"import.not_taken"}});
                Some(format!(
                    "{}\n",
                    json!({"jsonrpc":"2.0", "id":id, "error":error})
                ))
            }
            Import::Silent => service.silence(hook),
            Import::Cut if !service.pieces.is_empty() => service.silence(hook),
            Import::Cut | Import::Taken => {
                let output = service.take(sent);
                let receipt = json!({"actor":{"kind":"Person","id":service.person}});
                Some(done(id, output, receipt))
            }
        }
    }
}

impl Door<Mutex<Service>> {
    pub(crate) fn withhold_post_reply(&self, withhold: bool) {
        self.state.lock().unwrap().post_unheard = withhold;
    }

    pub(crate) fn nothing_kept(&self) -> bool {
        self.state.lock().unwrap().kept.is_empty()
    }

    pub(crate) fn does(&self, import: Import) {
        self.state.lock().unwrap().import = import;
    }

    pub(crate) fn sent(&self) -> Vec<Sent> {
        std::mem::take(&mut self.state.lock().unwrap().sent)
    }

    pub(crate) fn kept(&self, harness: &str, native: &str) -> Kept {
        let service = self.state.lock().unwrap();
        let kept = service.kept.get(&(harness.into(), native.into()));
        kept.unwrap_or_else(|| panic!("nothing kept of {harness} {native}: {:?}", service.kept))
            .clone()
    }

    pub(crate) fn posts(&self) -> usize {
        self.state.lock().unwrap().posts
    }
}
