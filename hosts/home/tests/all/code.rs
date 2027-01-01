use host_home::linked::linked;
use host_node::typecheck::{DEFAULT_TSRS_REL_PATH, default_tsrs_path};
use proofs_host::mcp::Mcp;
use proofs_host::program::{Home, Seat, in_a_home_of_its_own, output, read, text};
use proofs_host::seats::{Served, runs_programs};
use serde_json::{Value, json};
use std::path::PathBuf;

pub(crate) const BUDGET: &str = "machine.code_guest.budget";

pub(crate) fn isolated(module: &str, name: &str, packs: &str, test: impl FnOnce(&Home)) {
    in_a_home_of_its_own(module, name, |_| {
        let home = Served::changed(linked, packs, runs_programs);
        home.never_ask();
        test(&home);
    });
}

pub(crate) fn checker() -> PathBuf {
    let path = default_tsrs_path();
    if path.is_file() {
        return path;
    }
    // A subprocess with a fresh HOME can still see tools beside Cargo.
    let cargo = PathBuf::from(std::env::var_os("CARGO_HOME").expect("a type checker beside Cargo"));
    cargo.parent().unwrap().join(DEFAULT_TSRS_REL_PATH)
}

pub(crate) fn program(code: &str, language: &str, imports: &[&str]) -> Value {
    json!({"source":"Vault","code":code,"language":language,
        "input":[],"imports":imports,"framed":[]})
}

pub(crate) fn written(run: &Value) -> String {
    String::from_utf8(read(&run["output"])).expect("text output")
}

pub(crate) struct Desk {
    pub home: Home,
    pub seat: Seat,
}

impl Desk {
    pub fn tell(&self, args: Value) -> Value {
        self.home
            .call_as(&self.seat, &self.home.place, "codemode.execute", args)
    }

    pub fn run(&self, args: Value) -> (Value, String) {
        let run = output(self.tell(args));
        let words = written(&run);
        (run, words)
    }

    pub fn resume(&self, run: &Value) -> Value {
        self.home
            .by(&self.seat, "codemode.resume", json!({"run":run["run"]}))
    }
}

pub(crate) fn recall(home: &Home, process: Value) -> Value {
    let gather = json!([{"read":"recall.arm.words","rows":10}]);
    let round = json!({"gather":gather,"process":process});
    home.owner(
        "recall.ask",
        json!({
            "question":"heron weir", "kinds":[], "seeds":[], "effort":"medium",
            "rows":10, "reader_tokens":0, "plan":{"Written":{"name":"clock","rounds":[round]}}
        }),
    )
}

pub(crate) fn shown(code: &str) -> Value {
    json!({"ProgramShown":{"characters":1200,"program":{"code":code}}})
}

pub(crate) fn example(guide: &str) -> &str {
    let (_, rest) = guide.split_once("\n```js\n").expect("guide program");
    rest.split_once("\n```\n").expect("end of example").0
}

pub(crate) fn execute(mcp: &mut Mcp, code: &str) -> Value {
    let mut reply = mcp.call("execute", json!({"code": code}));
    let run = reply["structuredContent"]["output"].take();
    assert!(run.is_object(), "{code}: {reply}");
    run
}

#[track_caller]
pub(crate) fn finished(mcp: &mut Mcp, code: &str) -> String {
    let run = execute(mcp, code);
    assert_eq!(run["state"], "Finished", "{code}: {run}");
    text(&run["output"]).to_owned()
}
