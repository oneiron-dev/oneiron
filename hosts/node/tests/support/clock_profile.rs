use proofs_host::native::{House, protected};
use proofs_host::program::{program, with};
use serde_json::{Value, json};
use std::path::PathBuf;

pub fn profile(h: &House, name: &str, more: Value) -> PathBuf {
    let runs = json!({"program":program(),"harness":h.harness(),"resume":"local-fixed"});
    let path = h.file(name);
    protected(&path, &with(&with(&h.profile(), runs), more).to_string());
    path
}
