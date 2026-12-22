//! The doors a second reading asked for: the advance folds its chain, a file past the ceiling is not read, a
//! hearer of `code.blob` is told nothing, a walk past its ceiling says so, a restore checks its row.
//! After the erase of an actor `code.blame` and `code.read` name them no more; the versions entry (its form is the
//! pack `artifacts`' and holds an id) and the row's stamp still do (need CODEH-N2).

use super::*;
use core_pack_api::decls::setting::Value;

fn set(vault: &mut Vault, key: Name, value: i64) {
    proofs_host::done(vault.set(None, key, Value::Int(value)), &Name::new("setting.set"));
}
