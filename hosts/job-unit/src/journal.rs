//! The journal directory: one claim, at most one bar or one failure and at most one end per key,
//! each published once, complete and synced before it counts, and the host recorder's release
//! evidence beside them.
//!
//! A record is text: a head line, then one `<tag> <value>` line per field; names, paths and
//! words are written as lowercase hex of their bytes, so no value holds a space or a line break.

use crate::{Bounds, Cause, End, Error, Plan, Request};
use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, hex};
use core_pack_api::{ContentHash, rows::scope::Moment};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

const CLAIM: &str = "oneiron-job-claim 1";
const END: &str = "oneiron-job-end 1";
const BARRED: &str = "oneiron-job-barred 1";
const FAILED: &str = "oneiron-job-failed 1";

/// Tells apart the staging files of one process.
static STAGED: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub(crate) struct Journal {
    dir: PathBuf,
}

impl Journal {
    pub(crate) fn open(dir: &Path) -> Result<Journal, Error> {
        match fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
        {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => return Err(Error::Io),
        }
        let meta = fs::symlink_metadata(dir).map_err(|_| Error::Io)?;
        if !meta.is_dir() {
            return Err(Error::Path);
        }
        let dir = dir.canonicalize().map_err(|_| Error::Io)?;
        Ok(Journal { dir })
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Claims the plan's key: `Exists` when it was claimed before.
    pub(crate) fn claim(&self, plan: &Plan) -> Result<(), Error> {
        let name = format!("{}.claim", plan.request.key.to_hex());
        if self.publish(&name, claim_text(plan).as_bytes())? {
            Ok(())
        } else {
            Err(Error::Exists)
        }
    }

    /// The plan the key was claimed with.
    pub(crate) fn plan(&self, key: Id) -> Result<Option<Plan>, Error> {
        let Some(text) = self.read(&format!("{}.claim", key.to_hex()))? else {
            return Ok(None);
        };
        let (request, start) = claim_of(&text)?;
        if request.key != key {
            return Err(Error::Io);
        }
        crate::bind(request, start).map(Some)
    }

    pub(crate) fn end(&self, key: Id) -> Result<Option<End>, Error> {
        let text = self.read(&format!("{}.end", key.to_hex()))?;
        text.map(|text| end_of(&text)).transpose()
    }

    /// Records `end` as the one end of its key, or returns the end recorded before.
    pub(crate) fn record(&self, end: End) -> Result<End, Error> {
        let name = format!("{}.end", end.key.to_hex());
        if self.publish(&name, end_text(&end).as_bytes())? {
            return Ok(end);
        }
        self.end(end.key)?.ok_or(Error::Io)
    }

    /// Records why the start of the plan's key is barred; the first word stands.
    pub(crate) fn bar(&self, plan: &Plan, why: &Name) -> Result<(), Error> {
        let mut text = format!("{BARRED}\n");
        put(&mut text, "why", &hex::encode(why.as_str().as_bytes()));
        let name = format!("{}.barred", plan.request.key.to_hex());
        self.publish(&name, text.as_bytes()).map(drop)
    }

    pub(crate) fn barred(&self, key: Id) -> Result<Option<Name>, Error> {
        let Some(text) = self.read(&format!("{}.barred", key.to_hex()))? else {
            return Ok(None);
        };
        let why = text_of(Fields::of(&text, BARRED)?.one("why")?)?;
        Name::parse(&why).map(Some).map_err(|_| Error::Io)
    }

    /// Records what the host said when it failed to make or start the unit of the plan's key; the
    /// first words stand.
    pub(crate) fn fail(&self, plan: &Plan, said: &str) -> Result<(), Error> {
        let mut text = format!("{FAILED}\n");
        put(&mut text, "said", &hex::encode(said.as_bytes()));
        let name = format!("{}.failed", plan.request.key.to_hex());
        self.publish(&name, text.as_bytes()).map(drop)
    }

    pub(crate) fn failed(&self, key: Id) -> Result<Option<String>, Error> {
        let Some(text) = self.read(&format!("{}.failed", key.to_hex()))? else {
            return Ok(None);
        };
        text_of(Fields::of(&text, FAILED)?.one("said")?).map(Some)
    }

    /// The release evidence id the host recorder wrote for `unit`, once it wrote one.
    pub(crate) fn release(&self, unit: &str) -> Result<Option<Id>, Error> {
        let Some(text) = self.read(&format!("{unit}.release"))? else {
            return Ok(None);
        };
        let first = text.lines().next().unwrap_or_default();
        id_of(first).map(Some).map_err(|_| Error::InvalidEnd)
    }

    fn read(&self, name: &str) -> Result<Option<String>, Error> {
        match fs::read_to_string(self.dir.join(name)) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Error::Io),
        }
    }

    /// Publishes `bytes` under `name` once: written and synced aside, then linked to its name.
    /// False when the name was taken before.
    fn publish(&self, name: &str, bytes: &[u8]) -> Result<bool, Error> {
        let staged = STAGED.fetch_add(1, Ordering::Relaxed);
        let aside = self
            .dir
            .join(format!(".{name}.{}.{staged}", std::process::id()));
        let linked = write_synced(&aside, bytes).and_then(|()| {
            match fs::hard_link(&aside, self.dir.join(name)) {
                Ok(()) => Ok(true),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
                Err(_) => Err(Error::Io),
            }
        });
        let removed = fs::remove_file(&aside);
        let fresh = linked?;
        removed.map_err(|_| Error::Io)?;
        let dir = File::open(&self.dir).map_err(|_| Error::Io)?;
        dir.sync_all().map_err(|_| Error::Io)?;
        Ok(fresh)
    }
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let mut file = File::create_new(path).map_err(|_| Error::Io)?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| Error::Io)
}

/// Appends one `<tag> <value>` line.
fn put(text: &mut String, tag: &str, value: &str) {
    text.push_str(tag);
    text.push(' ');
    text.push_str(value);
    text.push('\n');
}

fn path_hex(path: &Path) -> String {
    hex::encode(path.as_os_str().as_bytes())
}

fn claim_text(plan: &Plan) -> String {
    let req = &plan.request;
    let bounds = &req.bounds;
    let mut text = format!("{CLAIM}\n");
    put(&mut text, "key", &req.key.to_hex());
    put(&mut text, "start", &plan.start.0.to_string());
    put(&mut text, "mirror", &path_hex(&req.mirror));
    put(&mut text, "entry", &path_hex(&req.entry));
    put(&mut text, "pin", &hex::encode(&req.pin.0));
    for arg in &req.args {
        put(&mut text, "arg", &hex::encode(arg.as_bytes()));
    }
    for (path, pin) in &req.inputs {
        put(
            &mut text,
            "input",
            &format!("{} {}", path_hex(path), hex::encode(&pin.0)),
        );
    }
    put(&mut text, "scratch", &path_hex(&req.scratch));
    for output in &req.outputs {
        put(&mut text, "output", &path_hex(output));
    }
    put(&mut text, "account", &hex::encode(req.account.as_bytes()));
    put(&mut text, "memory", &bounds.memory_bytes.to_string());
    put(&mut text, "tasks", &bounds.tasks.to_string());
    put(&mut text, "disk", &bounds.disk_bytes.to_string());
    if let Some(device) = &bounds.device {
        put(&mut text, "device", &hex::encode(device.as_bytes()));
    }
    put(&mut text, "maximum", &bounds.maximum_ms.to_string());
    put(&mut text, "grace", &bounds.grace_ms.to_string());
    text
}

fn end_text(end: &End) -> String {
    let mut text = format!("{END}\n");
    put(&mut text, "key", &end.key.to_hex());
    put(&mut text, "unit", &hex::encode(end.unit.as_bytes()));
    put(&mut text, "start", &end.start.0.to_string());
    put(&mut text, "empty", &end.empty.0.to_string());
    put(&mut text, "cause", cause_word(end.cause));
    if let Some(exit) = end.exit {
        put(&mut text, "exit", &exit.to_string());
    }
    put(&mut text, "release", &end.release.to_hex());
    text
}

fn cause_word(cause: Cause) -> &'static str {
    match cause {
        Cause::Exited => "exited",
        Cause::Cutoff => "cutoff",
        Cause::Stopped => "stopped",
        Cause::Barred => "barred",
        Cause::Failed => "failed",
    }
}

fn cause_of(word: &str) -> Result<Cause, Error> {
    match word {
        "exited" => Ok(Cause::Exited),
        "cutoff" => Ok(Cause::Cutoff),
        "stopped" => Ok(Cause::Stopped),
        "barred" => Ok(Cause::Barred),
        "failed" => Ok(Cause::Failed),
        _ => Err(Error::Io),
    }
}

/// The fields of one record, in their order.
struct Fields<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Fields<'a> {
    fn of(text: &'a str, head: &str) -> Result<Self, Error> {
        let mut lines = text.lines();
        if lines.next() != Some(head) {
            return Err(Error::Io);
        }
        let fields = lines.map(|line| line.split_once(' ').ok_or(Error::Io));
        fields.collect::<Result<_, _>>().map(Fields)
    }

    fn all(&self, tag: &'static str) -> impl Iterator<Item = &'a str> + '_ {
        self.0
            .iter()
            .filter(move |(name, _)| *name == tag)
            .map(|(_, value)| *value)
    }

    fn optional(&self, tag: &'static str) -> Result<Option<&'a str>, Error> {
        let mut values = self.all(tag);
        let first = values.next();
        if values.next().is_some() {
            Err(Error::Io)
        } else {
            Ok(first)
        }
    }

    fn one(&self, tag: &'static str) -> Result<&'a str, Error> {
        self.optional(tag)?.ok_or(Error::Io)
    }

    fn number<T: FromStr>(&self, tag: &'static str) -> Result<T, Error> {
        self.one(tag)?.parse().map_err(|_| Error::Io)
    }
}

fn bytes_of(text: &str) -> Result<Vec<u8>, Error> {
    hex::decode_vec(text).ok_or(Error::Io)
}

fn path_of(text: &str) -> Result<PathBuf, Error> {
    bytes_of(text).map(|bytes| PathBuf::from(OsString::from_vec(bytes)))
}

fn text_of(text: &str) -> Result<String, Error> {
    String::from_utf8(bytes_of(text)?).map_err(|_| Error::Io)
}

fn hash_of(text: &str) -> Result<ContentHash, Error> {
    hex::decode::<32>(text).map(ContentHash).ok_or(Error::Io)
}

/// An id from its 66 lowercase hex characters.
pub(crate) fn id_of(text: &str) -> Result<Id, Error> {
    let stored = hex::decode::<33>(text).ok_or(Error::Io)?;
    Id::from_stored(&stored).ok_or(Error::Io)
}

fn input_of(text: &str) -> Result<(PathBuf, ContentHash), Error> {
    let (path, pin) = text.split_once(' ').ok_or(Error::Io)?;
    Ok((path_of(path)?, hash_of(pin)?))
}

fn claim_of(text: &str) -> Result<(Request, Moment), Error> {
    let fields = Fields::of(text, CLAIM)?;
    let bounds = Bounds {
        memory_bytes: fields.number("memory")?,
        tasks: fields.number("tasks")?,
        disk_bytes: fields.number("disk")?,
        device: fields.optional("device")?.map(text_of).transpose()?,
        maximum_ms: fields.number("maximum")?,
        grace_ms: fields.number("grace")?,
    };
    let request = Request {
        key: id_of(fields.one("key")?)?,
        mirror: path_of(fields.one("mirror")?)?,
        entry: path_of(fields.one("entry")?)?,
        pin: hash_of(fields.one("pin")?)?,
        args: fields.all("arg").map(text_of).collect::<Result<_, _>>()?,
        inputs: fields
            .all("input")
            .map(input_of)
            .collect::<Result<_, _>>()?,
        scratch: path_of(fields.one("scratch")?)?,
        outputs: fields
            .all("output")
            .map(path_of)
            .collect::<Result<_, _>>()?,
        account: text_of(fields.one("account")?)?,
        bounds,
    };
    Ok((request, Moment(fields.number("start")?)))
}

fn end_of(text: &str) -> Result<End, Error> {
    let fields = Fields::of(text, END)?;
    let exit = fields
        .optional("exit")?
        .map(|exit| exit.parse().map_err(|_| Error::Io));
    Ok(End {
        key: id_of(fields.one("key")?)?,
        unit: text_of(fields.one("unit")?)?,
        start: Moment(fields.number("start")?),
        empty: Moment(fields.number("empty")?),
        cause: cause_of(fields.one("cause")?)?,
        exit: exit.transpose()?,
        release: id_of(fields.one("release")?)?,
    })
}
