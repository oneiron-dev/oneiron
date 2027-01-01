//! Stage pinned training or evaluation inputs in the local scope mirror. A unit sees
//! only a verified, complete stage. Disk data must stay linked to the pinned files.

use core_pack_api::base::fingerprint::{FileHasher, Id};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::{BlobHash, ByteRange};
use host_node::door::{self, OwnKey};
use host_node::hook::AS_VAR;
use host_node::outside::local_scope::LocalScope;
use host_node::outside::local_scope::training::{
    ENTRY, FOLDER, START, files_in, lay_out_on_disk, mountable, on_disk_holds, stage,
};
use pack_model_training::forms::{DiskData, FilePin, InputsAsk, InputsSeen};
use pack_model_training::verbs;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str =
    "usage: oneiron [--as <folder>] train-stage <run> --local-scope <file> [--evaluation]";

/// The most bytes of one read: the door writes each of them as a number and in hex, all in one answer.
const STRETCH: u64 = 1 << 20;

/// The unit runs under an account of its own, so the bits for others are all it has here. Who else gets as far as a
/// stage is told by the mirror's own mode.
const READ_ONLY: u32 = 0o444;
const STARTED: u32 = 0o555;
const ENTERED: u32 = 0o755;

pub(crate) fn command_args<'a>(
    args: &'a [String],
    name: &str,
) -> Option<(Option<PathBuf>, &'a [String])> {
    match args {
        [verb, rest @ ..] if verb == name => Some((None, rest)),
        [flag, key, verb, rest @ ..] if flag == "--as" && verb == name => {
            Some((Some(key.into()), rest))
        }
        _ => None,
    }
}

pub fn command(args: &[String]) -> Option<ExitCode> {
    let (key, rest) = command_args(args, "train-stage")?;
    let (run, scope, evaluation) = match rest {
        [run, flag, scope] if flag == "--local-scope" => (run, scope, false),
        [run, flag, scope, mode] if flag == "--local-scope" && mode == "--evaluation" => {
            (run, scope, true)
        }
        _ => {
            eprintln!("{USAGE}");
            return Some(ExitCode::from(2));
        }
    };
    Some(match staged(key, run, Path::new(scope), evaluation) {
        Ok(stage) => {
            println!("{}", stage.display());
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("train-stage: {why}");
            ExitCode::from(1)
        }
    })
}

fn staged(
    key: Option<PathBuf>,
    run: &str,
    scope: &Path,
    evaluation: bool,
) -> Result<PathBuf, String> {
    let text = fs::read_to_string(scope).map_err(|e| failed(scope, &e))?;
    let scope: LocalScope = serde_json::from_str(&text).map_err(|e| failed(scope, &e))?;
    let run = serde_json::from_value(json!(run)).map_err(|_| "a run is named by its full id")?;
    let inputs = Inputs {
        caller: Caller::found(key)?,
        place: json!(scope.place),
        run,
        evaluation,
    };
    let InputsSeen {
        spec,
        manifest,
        data,
        ..
    } = inputs.read(None, ByteRange { from: 0, len: 0 })?;
    let on_disk = data.iter().flat_map(|data| &data.files);
    if let Some(pin) = manifest
        .iter()
        .chain(on_disk)
        .find(|pin| !mountable(&pin.name))
    {
        return Err(format!(
            "no unit can be shown {:?}: a file's path there is made of letters, digits and `/._-`",
            pin.name
        ));
    }
    let data = data.as_ref();
    let to = scope.mirror.join(stage(spec));
    if to.exists() {
        return holds(&to, &manifest, data).map(|()| to);
    }
    let making = to.with_file_name(format!(".{}", door::fresh_name()));
    let made = inputs
        .lay_out(&manifest, &scope.mirror, &making)
        .and_then(|()| data.map_or(Ok(()), |data| lay_out_on_disk(data, &making.join(FOLDER))))
        .and_then(|()| holds(&making, &manifest, data))
        .and_then(|()| fs::rename(&making, &to).map_err(|e| failed(&to, &e)));
    if made.is_err() {
        let _ = fs::remove_dir_all(&making);
    }
    made.map(|()| to)
}

fn failed(at: &Path, why: &dyn std::fmt::Display) -> String {
    format!("{}: {why}", at.display())
}

pub(crate) struct Caller {
    door: PathBuf,
    key: Option<OwnKey>,
}

impl Caller {
    /// The door of this seat, and the caller whose key stands in `folder` or in the one that [`AS_VAR`] names. With
    /// neither, the door's own caller.
    pub(crate) fn found(folder: Option<PathBuf>) -> Result<Caller, String> {
        let door = door::found_door().ok_or_else(|| {
            let var = door::DOOR_VAR;
            format!(
                "host.no_door: set {var} to the socket of a seat that `run <data> <keys>` serves"
            )
        })?;
        let from_env = || std::env::var_os(AS_VAR).filter(|folder| !folder.is_empty());
        let folder = folder.or_else(|| from_env().map(PathBuf::from));
        let key = folder.map(|folder| OwnKey::open(&folder)).transpose()?;
        Ok(Caller { door, key })
    }

    pub(crate) fn ask<T: DeserializeOwned>(
        &self,
        verb: &Name,
        place: &Value,
        args: &impl Serialize,
    ) -> Result<T, String> {
        let args = hex::encode(&postcard::to_allocvec(args).expect("an ask encodes"));
        let call = json!({"verb": verb, "place": place, "args_raw": args});
        let told = match &self.key {
            Some(key) => door::call_as(&self.door, key, &call.to_string()).map(|told| told.0),
            None => door::ask(&self.door, "call", &call),
        };
        let reply = told.map_err(|e| failed(&self.door, &e))?;
        if reply["result"]["answer"] == "held" {
            return Err(format!("the door holds {verb} until it is approved"));
        }
        let refused = &reply["error"]["data"];
        if let (Some(word), Some(why)) = (refused["word"].as_str(), refused["why"].as_str()) {
            return Err(format!("{word}: {why}"));
        }
        let output = reply["result"]["output_raw"].as_str();
        output
            .and_then(hex::decode_vec_any_case)
            .and_then(|bytes| postcard::from_bytes(&bytes).ok())
            .ok_or_else(|| "the door's answer is none this program knows".into())
    }
}

/// What one run pinned, read at the door as its starter reads it.
struct Inputs {
    caller: Caller,
    place: Value,
    run: Id,
    /// The inputs of the run's evaluation, not of its training.
    evaluation: bool,
}

impl Inputs {
    /// The manifest, or a stretch of the input of this name.
    fn read(&self, input: Option<&str>, range: ByteRange) -> Result<InputsSeen, String> {
        let ask = InputsAsk {
            run: self.run,
            input: input.map(str::to_string),
            range,
            evaluation: self.evaluation,
        };
        self.caller.ask(&verbs::INPUTS, &self.place, &ask)
    }

    fn lay_out(&self, manifest: &[FilePin], mirror: &Path, making: &Path) -> Result<(), String> {
        for pin in manifest {
            let at = making.join(FOLDER).join(&pin.name);
            let mut file = new_file(mirror, &at).map_err(|e| failed(&at, &e))?;
            let mut from = 0;
            while from < pin.bytes {
                let len = STRETCH.min(pin.bytes - from);
                let seen = self.read(Some(&pin.name), ByteRange { from, len })?;
                file.write_all(&seen.bytes).map_err(|e| failed(&at, &e))?;
                from += len;
            }
            mode(&at, READ_ONLY).map_err(|e| failed(&at, &e))?;
        }
        let at = making.join(ENTRY);
        new_file(mirror, &at)
            .and_then(|mut file| file.write_all(START.as_bytes()))
            .and_then(|()| mode(&at, STARTED))
            .map_err(|e| failed(&at, &e))
    }
}

/// A new file below `root`, with the folders on its way that are not there yet. Two files of a run by one name, or one
/// where the other needs a folder, are refused here.
fn new_file(root: &Path, at: &Path) -> io::Result<File> {
    let above: Vec<_> = at
        .ancestors()
        .skip(1)
        .take_while(|dir| *dir != root && dir.starts_with(root))
        .collect();
    for folder in above.into_iter().rev() {
        if !folder.is_dir() {
            fs::create_dir(folder)?;
            mode(folder, ENTERED)?;
        }
    }
    File::create_new(at)
}

fn mode(at: &Path, bits: u32) -> io::Result<()> {
    fs::set_permissions(at, Permissions::from_mode(bits))
}

fn holds(stage: &Path, manifest: &[FilePin], data: Option<&DiskData>) -> Result<(), String> {
    let folder = stage.join(FOLDER);
    if let Some(data) = data {
        on_disk_holds(data, &folder)?;
    }
    let on_disk = data.map_or(0, |data| data.files.len());
    let as_pinned = |pin: &FilePin| {
        let mut hash = FileHasher::new();
        let read = File::open(folder.join(&pin.name)).and_then(|mut f| io::copy(&mut f, &mut hash));
        read.is_ok_and(|bytes| bytes == pin.bytes) && BlobHash(hash.finish()) == pin.hash
    };
    let whole = fs::read(stage.join(ENTRY)).is_ok_and(|entry| entry == START.as_bytes())
        && files_in(&folder).is_some_and(|files| files.len() == manifest.len() + on_disk)
        && manifest.iter().all(as_pinned);
    if whole {
        return Ok(());
    }
    let why = "it does not hold the files the run pinned: take it away, and stage the run again";
    Err(failed(stage, &why))
}
