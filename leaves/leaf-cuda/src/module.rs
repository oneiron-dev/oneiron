//! A built module as the crate takes it: bytes, with the arch they were built for. Text work only; no driver here.

use std::fmt;

use crate::refusal::Refusal;

/// The arch a module was built for, or a card's compute capability: `sm_89` is major 8, minor 9.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arch {
    major: u32,
    minor: u32,
}

impl Arch {
    /// The house's card (RTX 4090).
    pub const SM_89: Arch = Arch::new(8, 9);

    pub const fn new(major: u32, minor: u32) -> Arch {
        Arch { major, minor }
    }

    /// Reads the name a build is given, `sm_89`: the last digit is the minor, the digits before it the major.
    pub fn named(name: &str) -> Option<Arch> {
        let digits = name.strip_prefix("sm_")?;
        if digits.len() < 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (major, minor) = digits.split_at(digits.len() - 1);
        Some(Arch::new(major.parse().ok()?, minor.parse().ok()?))
    }
}

impl fmt::Display for Arch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sm_{}{}", self.major, self.minor)
    }
}

/// One kernel of a PTX module, as its text declares it: the name the driver finds it by and the type of each
/// parameter in order (`.u64`, `.u32`, `.f32`, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub parameters: Vec<String>,
}

/// A built module: PTX text or a cubin, with the arch it was built for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    arch: Arch,
    /// What the driver is handed: a cubin as it came, PTX text with the NUL the driver reads up to.
    image: Vec<u8>,
    text: bool,
}

/// A cubin is an ELF file.
const CUBIN_START: &[u8] = b"\x7fELF";

/// The room the driver is given for its error log of one module load.
const ERROR_LOG_BYTES: usize = 16 * 1024;

impl Module {
    /// Takes the bytes of a built module with the arch they were built for.
    ///
    /// PTX text names its arch itself (its `.target` line): text handed in with another arch than it names is
    /// refused here, with no driver in sight. A cubin's arch is the one it is handed in with.
    pub fn new(bytes: &[u8], arch: Arch) -> Result<Module, Refusal> {
        if bytes.starts_with(CUBIN_START) {
            return Ok(Module {
                arch,
                image: bytes.to_vec(),
                text: false,
            });
        }
        let text = std::str::from_utf8(bytes)
            .ok()
            .filter(|text| !text.contains('\0'))
            .ok_or(Refusal::NotAModule {
                why: "neither a cubin nor PTX text",
            })?;
        let built_for = target_of(text).ok_or(Refusal::NotAModule {
            why: "PTX text with no .target line",
        })?;
        if built_for != arch {
            return Err(Refusal::OtherArch {
                built_for,
                wanted: arch,
            });
        }
        let mut image = bytes.to_vec();
        image.push(0);
        Ok(Module {
            arch,
            image,
            text: true,
        })
    }

    pub fn arch(&self) -> Arch {
        self.arch
    }

    /// PTX text (true) or a cubin (false).
    pub fn is_text(&self) -> bool {
        self.text
    }

    /// Whether a card of that arch takes this module: only the arch it was built for. `Card::load` asks this before
    /// it asks the driver.
    pub fn fits(&self, card: Arch) -> Result<(), Refusal> {
        if self.arch == card {
            Ok(())
        } else {
            Err(Refusal::OtherArch {
                built_for: self.arch,
                wanted: card,
            })
        }
    }

    /// The kernels a PTX module declares, in the order of its text. A cubin answers none: its table is the driver's
    /// to read.
    pub fn entries(&self) -> Vec<Entry> {
        if !self.text {
            return Vec::new();
        }
        let text = String::from_utf8_lossy(&self.image[..self.image.len() - 1]);
        let code = without_comments(&text);
        let mut entries = Vec::new();
        let mut rest = code.as_str();
        while let Some(at) = rest.find(".entry") {
            rest = &rest[at + ".entry".len()..];
            if !rest.starts_with([' ', '\t']) {
                continue;
            }
            let head = &rest[..rest.find(['{', ';']).unwrap_or(rest.len())];
            let (name, list) = match head.split_once('(') {
                Some((name, list)) => (name, list.split_once(')').map_or(list, |(list, _)| list)),
                None => (head, ""),
            };
            let Some(name) = name.split_whitespace().next() else {
                continue;
            };
            let parameters = list.split(',').filter_map(parameter_type).collect();
            entries.push(Entry {
                name: name.to_owned(),
                parameters,
            });
        }
        entries
    }

    /// Hands `load` what the driver's module load takes: the image (a cubin as it came; PTX text ending in the one
    /// zero byte the driver reads up to) and zeroed room for the driver's error log. `load` is the driver's load
    /// on a card (`Card::load`), or a stand-in for it in a test.
    ///
    /// A load the driver refuses ([`Refusal::Driver`]) is answered as [`Refusal::Load`], which carries what the
    /// driver printed into the room: its own error log, up to the zero byte that ends it.
    pub fn load_with_log<T>(
        &self,
        load: impl FnOnce(&[u8], &mut [u8]) -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        let mut room = vec![0u8; ERROR_LOG_BYTES];
        match load(&self.image, &mut room) {
            Err(Refusal::Driver { call, code, name }) => {
                let printed = room.split(|byte| *byte == 0).next().unwrap_or(&[]);
                let log = String::from_utf8_lossy(printed).trim_end().to_owned();
                Err(Refusal::Load {
                    call,
                    code,
                    name,
                    log,
                })
            }
            other => other,
        }
    }
}

/// The arch a PTX text names: the first word after `.target` (`.target sm_89, debug` names `sm_89`).
fn target_of(text: &str) -> Option<Arch> {
    let code = without_comments(text);
    let line = code
        .lines()
        .find_map(|line| line.trim_start().strip_prefix(".target"))?;
    Arch::named(line.split(',').next()?.trim())
}

/// The text without its `//` comments (a comment may hold any word, a directive's too).
fn without_comments(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .collect();
    lines.join("\n")
}

/// The type of one declared parameter: `.param .u64 .ptr .align 2 name` is `.u64`, `.param .align 4 .b8 name[4]`
/// is `.b8`.
fn parameter_type(declared: &str) -> Option<String> {
    let mut words = declared
        .split_whitespace()
        .skip_while(|word| *word == ".param");
    let mut word = words.next()?;
    if word == ".align" {
        words.next()?;
        word = words.next()?;
    }
    Some(word.to_owned())
}
