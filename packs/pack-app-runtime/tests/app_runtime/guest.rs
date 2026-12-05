//! Sentence 1 through a guest (G23-JOIN, its first half): with the base host's in-program runner handed to the
//! vault, `app.handle` calls the core's runner port with NO filler named, the call reaches a guest of the staged
//! handler, the guest's import comes back to the act, and its answer returns to the caller.

use super::*;
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use pack_app_runtime::forms::{self, AppResponse, GuestRequest, Header, StateWrite, StateWritten};
use pack_app_runtime::imports;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const CODE: &[u8] = b"export default (request) => 'marker-heron handler code'";

/// The test's interpreter, handed to the host under the contract's in-program fence: a guest of it writes the key
/// `count` through the app's import, then answers the code it was loaded with, the target it was handed, the
/// revision its write was answered with and whether a cookie reached it, with a `set-cookie` of its own.
#[derive(Default)]
struct Echo {
    loaded: AtomicUsize,
}

struct EchoGuest {
    code: Vec<u8>,
    request: GuestRequest,
}

impl InProgramFence for Echo {
    fn load(&self, code: &[u8], input: &[u8], _fuel: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        self.loaded.fetch_add(1, Ordering::SeqCst);
        let request = forms::read::<GuestRequest>(input).ok_or(Name::new("test.not_a_request"))?;
        Ok(Box::new(EchoGuest { code: code.to_vec(), request }))
    }
}

impl InProgramGuest for EchoGuest {
    fn step(&mut self, answer: Option<ImportAnswer>, _fuel: &mut u64) -> GuestStep {
        let Some(answer) = answer else {
            let write = StateWrite { key: "count".into(), value: b"1".to_vec() };
            return GuestStep::Import { import: imports::STATE_WRITE, args: forms::encode(&write) };
        };
        let ImportAnswer::Answered { output } = answer else { return GuestStep::Trapped { word: Name::new("test.import_refused") } };
        let revision = forms::read::<StateWritten>(&output).map(|written| written.revision);
        let cookie = self.request.headers.iter().any(|header| header.name.eq_ignore_ascii_case("cookie"));
        let body = format!("{} | {} | revision {revision:?} | cookie {cookie}", String::from_utf8_lossy(&self.code), self.request.target);
        let headers = vec![Header { name: "Set-Cookie".into(), value: b"guest=stand-in-cookie-0002".to_vec() }];
        GuestStep::Done { output: forms::encode(&AppResponse { status: 200, headers, body: body.into_bytes() }) }
    }
}

/// Sentence 1 (G23-JOIN, first half): the owner's request to an app that is on reaches ONE guest of the handler's
/// staged code through the runner port, which the call names no filler for; the guest's write comes back to the act
/// as an import and lands in its commit; the guest's answer is the act's answer, with no cookie either way.
#[test]
fn with_the_hosts_in_program_runner_app_handle_reaches_a_guest_and_its_answer_returns() {
    let echo = Arc::new(Echo::default());
    let mut vault = vault_of(build().with_in_program_runner(runner::FENCE_IN_PROGRAM, echo.clone()));
    let (artifact, _) = artifact(&mut vault, "<p>counter</p>");
    enable(&mut vault, &artifact, "server/handler.js", CODE);

    let response: AppResponse = vault.owner(verbs::HANDLE, &request(&artifact), home());
    assert_eq!(echo.loaded.load(Ordering::SeqCst), 1, "one guest was started");
    assert_eq!(response.status, 200);
    let expected = format!("{} | /count?n=1 | revision Some(1) | cookie false", String::from_utf8_lossy(CODE));
    assert_eq!(String::from_utf8(response.body).expect("the guest's text"), expected, "the guest ran the staged handler on the request it may see");
    assert!(response.headers.iter().all(|header| !header.name.eq_ignore_ascii_case("set-cookie")), "the guest sets no cookie on the host");
    let seen = state(&mut vault, &artifact);
    assert_eq!(seen.iter().map(|s| (s.key.as_str(), s.revision, s.value.as_slice())).collect::<Vec<_>>(), [("count", 1, b"1".as_slice())], "the guest's write landed");
}
