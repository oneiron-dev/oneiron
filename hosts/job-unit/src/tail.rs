//! Byte cursors over a host's protected capture. Each replacement publishes both streams and
//! their absolute lengths together. The journal's separate, durable end is the only end signal.

use crate::{End, Error, Id, JobControl, Moment, journal};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    pub job: Id,
    pub attempt: Id,
    pub grant: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub head: usize,
    pub tail: usize,
    pub wait_ms: u64,
    pub retain_ms: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            head: 32 << 20,
            tail: 32 << 20,
            wait_ms: 30_000,
            retain_ms: 43_200_000,
        }
    }
}

/// Retained bytes in order, omitting `gap` (an absolute half-open interval).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub bytes: Vec<u8>,
    pub next: u64,
    pub gap: Option<(u64, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TailReply {
    Data {
        stdout: Chunk,
        stderr: Chunk,
        end: Option<End>,
    },
    TimedOut([u64; 2]),
    Denied,
    Unavailable,
    HistoryLost,
}

/// Append stdout and stderr, even when both are empty. The first capture binds the access and
/// settings to this unit. A later append cannot clear or postpone the first acknowledgement.
pub fn capture(
    control: &JobControl,
    access: Access,
    settings: Settings,
    streams: [&[u8]; 2],
    acked: Option<Moment>,
) -> Result<(), Error> {
    let dir = control.journal.dir();
    let path = dir.join(format!("{}.tail", access.attempt.to_hex()));
    // Serialize read-modify-replace across reopened controls, not just within this process.
    let guard = File::open(dir).map_err(|_| Error::Io)?;
    guard.lock().map_err(|_| Error::Io)?;
    let mut previous = load(&path)?;
    let mut empty = io::empty();
    let (mut record, input): (_, &mut dyn Read) = match &mut previous {
        Some((record, file)) => (*record, file),
        None => (
            Record {
                access,
                settings,
                acked,
                totals: [0; 2],
            },
            &mut empty,
        ),
    };
    if record.access != access || record.settings != settings {
        return Err(Error::Exists);
    }
    record.acked = record.acked.or(acked);
    let before = record.windows();
    for (total, bytes) in record.totals.iter_mut().zip(streams) {
        *total = total.checked_add(bytes.len() as u64).ok_or(Error::Bounds)?;
    }
    publish(&path, |out| {
        record.write_header(out)?;
        for ((old, bytes), new) in before.into_iter().zip(streams).zip(record.windows()) {
            new.write(input, old.kept(), bytes, out)?;
        }
        Ok(())
    })
    .and_then(|()| guard.sync_all())
    .map_err(|_| Error::Io)
}

/// `check` waits the indicated milliseconds (initially zero), then supplies the host's time and
/// current access. No journal lock is held while waiting. Each step reads a fresh snapshot.
pub fn read(
    control: &JobControl,
    attempt: Id,
    offsets: [u64; 2],
    wait_ms: u64,
    mut check: impl FnMut(u64) -> (Moment, Option<Access>),
) -> Result<TailReply, Error> {
    const STEP_MS: u64 = 50;
    let path = control
        .journal
        .dir()
        .join(format!("{}.tail", attempt.to_hex()));
    let mut left = wait_ms;
    let mut delay = 0;
    loop {
        let (now, access) = check(delay);
        let Some(access) = access.filter(|a| a.attempt == attempt) else {
            return Ok(TailReply::Denied);
        };
        // Sample the end first: never pair a new end with a stale pre-drain snapshot.
        let end = control.end(attempt);
        let Some((record, mut file)) = load(&path)? else {
            return Ok(TailReply::Unavailable);
        };
        if access != record.access {
            return Ok(TailReply::Denied);
        }
        if let Some(reply) = record.reply(&mut file, offsets, now, end?)? {
            return Ok(reply);
        }
        left = left.min(record.settings.wait_ms);
        if left == 0 {
            return Ok(TailReply::TimedOut(offsets));
        }
        delay = left.min(STEP_MS);
        left -= delay;
    }
}

/// On disk each stream is just its head followed by its non-overlapping tail. Their sizes can
/// always be recovered from the absolute length, without persisting any reader's cursor.
struct Window {
    total: u64,
    head: u64,
    tail: u64,
}

impl Window {
    fn kept(&self) -> u64 {
        self.head + self.tail
    }

    /// The old retained bytes followed by the append still contain the entire new head and
    /// tail. Skip the middle rather than staging an unbounded stream, even for a large append.
    fn write(
        &self,
        input: &mut dyn Read,
        old: u64,
        bytes: &[u8],
        out: &mut File,
    ) -> io::Result<()> {
        let mut joined = input.take(old).chain(bytes);
        let discard = old + bytes.len() as u64 - self.kept();
        io::copy(&mut joined.by_ref().take(self.head), out)?;
        io::copy(&mut joined.by_ref().take(discard), &mut io::sink())?;
        io::copy(&mut joined, out)?;
        Ok(())
    }

    fn chunk(&self, file: &mut BufReader<File>, offset: u64) -> Result<Chunk, Error> {
        let tail_start = self.total - self.tail;
        let clip = offset.max(self.head);
        let skip = offset.min(self.head) + offset.min(self.total).saturating_sub(tail_start);
        let mut bytes = Vec::new();
        file.seek_relative(skip.try_into().map_err(|_| Error::Io)?)
            .and_then(|()| file.take(self.kept() - skip).read_to_end(&mut bytes))
            .map_err(|_| Error::Io)?;
        Ok(Chunk {
            bytes,
            next: offset.max(self.total),
            gap: (clip < tail_start).then_some((clip, tail_start)),
        })
    }
}

#[derive(Clone, Copy)]
struct Record {
    access: Access,
    settings: Settings,
    acked: Option<Moment>,
    totals: [u64; 2],
}

impl Record {
    /// Only a live attempt with neither bytes nor a gap still needs to wait.
    fn reply(
        &self,
        file: &mut BufReader<File>,
        offsets: [u64; 2],
        now: Moment,
        end: Option<End>,
    ) -> Result<Option<TailReply>, Error> {
        let age = self.acked.and_then(|at| now.0.checked_sub(at.0));
        if age.is_some_and(|ms| ms >= self.settings.retain_ms) {
            return Ok(Some(TailReply::HistoryLost));
        }
        if end.is_none() && self.totals[0] <= offsets[0] && self.totals[1] <= offsets[1] {
            return Ok(None);
        }
        let [stdout, stderr] = self.windows();
        Ok(Some(TailReply::Data {
            stdout: stdout.chunk(file, offsets[0])?,
            stderr: stderr.chunk(file, offsets[1])?,
            end,
        }))
    }

    fn windows(&self) -> [Window; 2] {
        self.totals.map(|total| {
            let head = total.min(self.settings.head as u64);
            let tail = (total - head).min(self.settings.tail as u64);
            Window { total, head, tail }
        })
    }

    fn write_header(&self, out: &mut File) -> io::Result<()> {
        let Access {
            job,
            attempt,
            grant,
        } = self.access;
        let Settings {
            head,
            tail,
            wait_ms,
            retain_ms,
        } = self.settings;
        let ack = self.acked.map_or_else(|| "-".into(), |at| at.0.to_string());
        let [stdout, stderr] = self.totals;
        writeln!(
            out,
            "oneiron-job-tail 1 {} {} {} {head} {tail} {wait_ms} {retain_ms} {ack} {stdout} {stderr}",
            job.to_hex(),
            attempt.to_hex(),
            grant.to_hex()
        )
    }

    fn parse(header: &str) -> Result<Self, Error> {
        let fields: Vec<_> = header.split_ascii_whitespace().collect();
        let [
            "oneiron-job-tail",
            "1",
            job,
            attempt,
            grant,
            head,
            tail,
            wait,
            retain,
            ack,
            stdout,
            stderr,
        ] = fields[..]
        else {
            return Err(Error::Io);
        };
        Ok(Self {
            access: Access {
                job: journal::id_of(job)?,
                attempt: journal::id_of(attempt)?,
                grant: journal::id_of(grant)?,
            },
            settings: Settings {
                head: head.parse().map_err(|_| Error::Io)?,
                tail: tail.parse().map_err(|_| Error::Io)?,
                wait_ms: wait.parse().map_err(|_| Error::Io)?,
                retain_ms: retain.parse().map_err(|_| Error::Io)?,
            },
            acked: match ack {
                "-" => None,
                n => Some(Moment(n.parse().map_err(|_| Error::Io)?)),
            },
            totals: [
                stdout.parse().map_err(|_| Error::Io)?,
                stderr.parse().map_err(|_| Error::Io)?,
            ],
        })
    }
}

fn load(path: &Path) -> Result<Option<(Record, BufReader<File>)>, Error> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Error::Io),
        Ok(meta) if !meta.is_file() => return Err(Error::Path),
        Ok(_) => {}
    }
    let file = File::open(path).map_err(|_| Error::Io)?;
    let len = file.metadata().map_err(|_| Error::Io)?.len();
    let mut file = BufReader::new(file);
    let mut header = String::new();
    let size = file.read_line(&mut header).map_err(|_| Error::Io)?;
    let record = Record::parse(&header)?;
    let expected = record
        .windows()
        .iter()
        .try_fold(size as u64, |n, w| n.checked_add(w.kept()));
    if expected != Some(len) {
        return Err(Error::Io);
    }
    Ok(Some((record, file)))
}

/// The writer holds the directory lock, so a leftover stage can only be from a stopped writer.
fn publish(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let stage = path.with_extension("tail.new");
    let _ = fs::remove_file(&stage);
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&stage)?;
    let result = write(&mut file)
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&stage, path));
    if result.is_err() {
        let _ = fs::remove_file(stage);
    }
    result
}
