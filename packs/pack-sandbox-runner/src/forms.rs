//! The forms of the pack: the guest format of the in-program interpreter (what a caller stages and names in
//! `RunnerStart::guest`), the input and output of `sandbox.fences`, and the manifest's form. Every form is postcard,
//! read strictly (a byte after the form is refused).

use crate::words;
use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;
use core_pack_api::declaration::ContentHash;
use serde::{Deserialize, Serialize};

/// The names of the forms.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const FENCES_ASKED: Name = Name::new("sandbox.form.fences_asked");
    pub const FENCES_ANSWER: Name = Name::new("sandbox.form.fences_answer");
    pub const GUEST_PROGRAM: Name = Name::new("sandbox.form.guest_program");
    pub const MANIFEST: Name = Name::new("sandbox.form.manifest");
}

/// The format version of [`GuestProgram`] this interpreter runs; any other is `sandbox.guest_unknown`.
pub const GUEST_FORMAT_VERSION: u32 = 1;

/// The bound of a program's bytes: the old bound on an interpreter's component file (`MAX_COMPONENT_BYTES`, kept as
/// a bound of the parser, brief section 9).
pub const MAX_PROGRAM_BYTES: usize = crate::guest_frame::MAX_COMPONENT_BYTES;

/// The bound of one import's arguments and of the output: the guest protocol's frame (`MAX_FRAME_BYTES`).
pub const MAX_FRAME_BYTES: usize = crate::guest_frame::MAX_FRAME_BYTES;

/// The ceiling of a program's ops and of its import table, counted while the bytes are read (rule 5 of the core's
/// page: a ceiling that keeps the process alive, no policy). Each op costs a unit of fuel at the load, and the
/// Gate's runner gives a step 100,000: no program past this ceiling could load. Without it 64 MiB of one-byte ops
/// would be read into about 2 GiB of ops before any fuel is spent.
pub const MAX_PROGRAM_ITEMS: usize = 1 << 20;

/// A sequence read one item at a time, refused at its [`MAX_PROGRAM_ITEMS`]-th item plus one (the length the bytes
/// claim is never trusted for an allocation).
fn bounded<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(reader: D) -> Result<Vec<T>, D::Error> {
    struct Items<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Items<T> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(f, "at most {MAX_PROGRAM_ITEMS} items")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
            let mut items = Vec::new();
            while let Some(item) = seq.next_element()? {
                if items.len() == MAX_PROGRAM_ITEMS {
                    return Err(serde::de::Error::custom("past the ceiling of a program's items"));
                }
                items.push(item);
            }
            Ok(items)
        }
    }
    reader.deserialize_seq(Items(std::marker::PhantomData))
}

/// A guest of the in-program fence: the bytes a caller stages (`core.stage_blob(&program.encode())`) and names by
/// their hash in `RunnerStart::guest`, with `RunnerStart::fence = runner::FENCE_IN_PROGRAM`. The guest is a stack
/// machine: each op takes and puts byte strings on its stack; it reaches nothing but its imports.
///
/// ```text
/// let program = GuestProgram::new(vec![tool], vec![Op::Input, Op::Import(tool.clone()), Op::Import(tool), Op::Done]);
/// let guest = ContentHash(core.stage_blob(&program.encode())?.0);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestProgram {
    /// [`GUEST_FORMAT_VERSION`].
    pub format: u32,
    /// The imports the guest links, each once. An op that asks another is refused at the load
    /// (`sandbox.import_not_allowed`). The caller's `RunnerStart::imports` must name each one it asks, else the
    /// Gate ends the guest `gate.runner_import_not_named`.
    #[serde(deserialize_with = "bounded")]
    pub imports: Vec<Name>,
    #[serde(deserialize_with = "bounded")]
    pub ops: Vec<Op>,
}

/// One op of a guest. Fuel: one unit per op, and one more per KiB of bytes the op puts on the stack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    /// Puts the START's input.
    Input,
    /// Puts these bytes.
    Bytes(Vec<u8>),
    /// Takes `b`, then `a`; puts `a` followed by `b`.
    Concat,
    /// Takes the arguments and asks the import; the step ends with `GuestStep::Import`. Its answer's output is put
    /// on the stack when the guest is resumed; a refused import or one done and not at hand ends the guest trapped
    /// with the caller's word.
    Import(Name),
    /// Takes the output; the guest ends with it.
    Done,
}

impl GuestProgram {
    /// A program of this format.
    pub fn new(imports: Vec<Name>, ops: Vec<Op>) -> GuestProgram {
        GuestProgram { format: GUEST_FORMAT_VERSION, imports, ops }
    }

    pub fn encode(&self) -> Vec<u8> {
        encode(self)
    }

    /// The program these bytes are, checked as the load checks it: within [`MAX_PROGRAM_BYTES`], this format
    /// version, read strictly (`sandbox.guest_unknown`); its import table each name once and every `Import` op naming
    /// one of them (`sandbox.import_not_allowed`).
    pub fn read(bytes: &[u8]) -> Result<GuestProgram, Name> {
        if bytes.len() > MAX_PROGRAM_BYTES {
            return Err(words::GUEST_UNKNOWN);
        }
        let program: GuestProgram = read(bytes).ok_or(words::GUEST_UNKNOWN)?;
        if program.format != GUEST_FORMAT_VERSION {
            return Err(words::GUEST_UNKNOWN);
        }
        let mut table = program.imports.clone();
        table.sort();
        table.dedup();
        if table.len() != program.imports.len() {
            return Err(words::GUEST_UNKNOWN);
        }
        let unlinked = program.ops.iter().any(|op| matches!(op, Op::Import(name) if table.binary_search(name).is_err()));
        if unlinked {
            return Err(words::IMPORT_NOT_ALLOWED);
        }
        Ok(program)
    }
}

/// Whose code a guest is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    /// The vault's own code (a program its agent wrote under the vault's own Grant, a pack's sandboxed body).
    Own,
    /// Code from outside (a repository's tests, a downloaded tool).
    Foreign,
}

/// `sandbox.fences`: the origin of the guest the caller would run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FencesAsked {
    pub origin: Origin,
}

/// One fence and whether it is proved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FenceHere {
    /// `microvm`, `container`, `in_program` or `none`.
    pub fence: Name,
    pub proved: bool,
}

/// What a guest of the asked origin gets here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FenceFor {
    /// It may run behind `fence` (the runner's fence name to ask in `RunnerStart::fence`; `sandbox.fence.none` is
    /// no fence, the host's own check, which nothing of this pack starts), with these labels
    /// (`sandbox.fence_unproven`, `sandbox.foreign_code_reaches_the_engine`), the network it may be relayed (`none`,
    /// `relay`, `direct`; own code: `none`) and whether a payment key may be lent to it.
    Runs { fence: Name, labels: Vec<Name>, network: Name, payment_keys_lent: bool },
    /// It runs nowhere here: the word (`sandbox.no_fence_here`, `sandbox.unproven_fence_refused`) and the key that
    /// would let it through.
    Refused { word: Name, key: Name },
}

/// The answer of `sandbox.fences`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FencesAnswer {
    /// The fences a guest of this core can run behind, each with whether it is proved.
    pub here: Vec<FenceHere>,
    pub for_origin: FenceFor,
}

/// The form of a `sandbox.manifest` record: one admitted guest start (SBX-N1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The runner's fence name that really ran the guest.
    pub fence: Name,
    pub proved: bool,
    /// The plain hash of the guest's code, as `RunnerStart::guest` named it.
    pub guest: ContentHash,
    /// The fuel of one step and the memory of the guest, as the runner bounded them.
    pub fuel: u64,
    pub memory_bytes: u64,
    pub network: Name,
    pub labels: Vec<Name>,
}

impl Manifest {
    pub fn encode(&self) -> Vec<u8> {
        encode(self)
    }

    pub fn read(bytes: &[u8]) -> Option<Manifest> {
        read(bytes)
    }
}

impl From<core_pack_api::runner::RunnerManifest> for Manifest {
    fn from(m: core_pack_api::runner::RunnerManifest) -> Manifest {
        Manifest {
            fence: m.fence,
            proved: m.proved,
            guest: m.guest,
            fuel: m.fuel,
            memory_bytes: m.memory_bytes,
            network: m.network,
            labels: m.labels,
        }
    }
}

impl From<&Manifest> for core_pack_api::runner::RunnerManifest {
    fn from(m: &Manifest) -> core_pack_api::runner::RunnerManifest {
        core_pack_api::runner::RunnerManifest {
            fence: m.fence.clone(),
            proved: m.proved,
            guest: m.guest,
            fuel: m.fuel,
            memory_bytes: m.memory_bytes,
            network: m.network.clone(),
            labels: m.labels.clone(),
        }
    }
}

/// The form these bytes are, read strictly: a byte after the form is refused.
pub fn read<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, [])) => Some(value),
        _ => None,
    }
}

pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of this pack is plain data")
}

/// The input and output of `sandbox.fences`.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<FencesAsked>(names::FENCES_ASKED);
    w.form::<FencesAnswer>(names::FENCES_ANSWER);
}
