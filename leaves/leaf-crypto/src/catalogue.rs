//! The catalogue: the one closed table of the algorithms a capsule's parts may name.
//!
//! A *part* is one method of locking that takes part in a capsule; each part yields a
//! secret of its own. A row of the catalogue is an [`Algorithm`]: its facts (id, kind,
//! family, every size, what the combiner takes of its key) and its provider, the five
//! functions that are the algorithm's code. No caller holds a size: every length is
//! read from a row, and [`Algorithm`]'s own methods check every length before the
//! provider is called.
//!
//! The table is closed. [`catalogue`] is the only door to the engine's rows and it
//! returns a `'static` slice: no function, `cfg`, feature or environment variable
//! adds a row. The seal and the open of a list take rows and nothing else: a part a
//! caller made ([`Algorithm::new`]) under an id of no row is an unknown algorithm to
//! them and to every reader of a list. A stand-in that is not a row (a test's megabyte
//! part, a test's shared-secret part) is made by this crate's own tests alone, with
//! a constructor that only its test build holds.
//!
//! Design: the adaptive switch, version 2, part 7 ("The catalogue, our marks, and
//! what counts in his vault") and part 3 ("The record a capsule carries").

use crate::error::{Error, Result};
use crate::keys::PartSecret;
use crate::stack_wipe::WipeBelowOnDrop;
use crate::suite::SuiteId;

mod known_answers;
pub(crate) mod mldsa87;
mod providers;

pub use self::mldsa87::{
    FASTPQ_EXCLUDED_TARGETS, FastPqTarget, MLDSA87_FIRST_PROVIDER_TARGET, MLDSA87_PUBLIC_KEY_LEN,
    MLDSA87_SECRET_KEY_LEN, MLDSA87_SIGNATURE_LEN, MlDsa87ProviderEntry, MlDsa87ProviderId,
    MlDsa87ProviderStatus, activate_mldsa87_provider, activate_mldsa87_provider_with_kat,
    active_mldsa87_provider, fastpq_check_excluded_target, fastpq_kat_has_run,
    fastpq_keygen_for_target, fastpq_prepared_roundtrip_for_target, fastpq_raw_target_compiled,
    fastpq_raw_target_supported, fastpq_sign_for_target, fastpq_verify_for_target,
    mldsa87_provider, mldsa87_providers, mldsa87_startup_status, rustcrypto_kat_has_run,
    select_mldsa87_provider, select_mldsa87_provider_with_kat, take_last_mldsa87_sign_provider,
    take_last_mldsa87_verify_provider, with_mldsa87_provider,
};

use self::providers::StackWipe;
pub(crate) use self::providers::{
    ML_KEM_1024_SIZES, ML_KEM_1024_WIPE, ROWS, X25519_SIZES, ml_kem_decapsulate,
    ml_kem_encapsulate, x25519_exchange,
};

/// The id of one algorithm. Wire form: big-endian `u16`. Any value can be constructed;
/// only the ids of [`catalogue`] select code. Ids are never reused, and they share
/// one number space with [`SuiteId`]: the range `0x03xx` is the parts'.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AlgorithmId(pub u16);

impl AlgorithmId {
    /// X25519 (RFC 7748).
    pub const X25519: AlgorithmId = AlgorithmId(0x0301);
    /// ML-KEM-1024 (FIPS 203).
    pub const ML_KEM_1024: AlgorithmId = AlgorithmId(0x0302);
    /// FrodoKEM-1344 with AES, the standard and not the ephemeral kind, backed by
    /// the in-tree `frodo-kem-own` copy (derived from `frodo-kem` 0.1.0), which
    /// wipes `fin_k` and all intermediate secret heap buffers before freeing,
    /// implements `Drop` on secret types, and multiplies `s * A + e` row-wise.
    /// Nothing fills this row in by default (`0x0101` stays the default capsule
    /// list).
    pub const FRODO_KEM_1344_AES: AlgorithmId = AlgorithmId(0x0303);
    /// HQC-5.
    pub const HQC_5: AlgorithmId = AlgorithmId(0x0304);
}

/// What a part rests on in the broadest sense.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PartKind {
    /// A public-key method that a large quantum computer breaks.
    Classical,
    /// A public-key method meant to stand against one.
    PostQuantum,
    /// No public-key method: a secret that both ends already hold.
    SharedSecret,
}

/// The kind of maths problem a part rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Family {
    EllipticCurve,
    /// A lattice with a ring structure (ML-KEM).
    ModuleLattice,
    /// A lattice with no ring structure (FrodoKEM).
    PlainLattice,
    /// A quasi-cyclic code (HQC).
    QuasiCyclicCode,
    /// A Goppa code (Classic McEliece). No row of the catalogue has it; a test's
    /// megabyte part does.
    GoppaCode,
    /// None: a secret both ends hold.
    SharedSecret,
}

/// A set of related families. Every family belongs to exactly one group
/// ([`Family::group`]), so two families never "cover" two groups by a row's say-so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    Curves,
    Lattices,
    Codes,
    SharedSecrets,
}

/// What the combiner takes of a part's public key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CombinerKey {
    /// The key's bytes.
    Whole,
    /// The SHA3-256 digest of the key's bytes: for a very large key, so that a
    /// capsule is combined without the megabyte in hand.
    Digest,
}

/// Every size of one algorithm, in bytes. Each is exact: one byte over or under is
/// refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PartSizes {
    /// The recipient's public key.
    pub public_key: usize,
    /// The recipient's private key in the form the provider makes and takes.
    pub secret_key: usize,
    /// What the part puts into each capsule.
    pub encapsulation: usize,
    /// The secret the part yields.
    pub shared_secret: usize,
}

/// The facts of one row. They come with the build and never change for an id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AlgorithmFacts {
    pub id: AlgorithmId,
    /// The stored name: lower case, never renamed.
    pub name: &'static str,
    pub kind: PartKind,
    pub family: Family,
    pub sizes: PartSizes,
    pub combiner_key: CombinerKey,
}

/// A recipient's key pair for one part, as its provider made it.
pub struct PartKeyPair {
    pub public_key: Vec<u8>,
    pub secret_key: PartSecret,
}

/// What one part gives a sender: the bytes for the capsule and the part's secret.
pub struct PartEncapsulation {
    pub encapsulation: Vec<u8>,
    pub shared_secret: PartSecret,
}

/// Where a provider draws its randomness: fills the whole buffer or fails with
/// [`Error::Rng`]. [`draw_from`] makes one from a CSPRNG.
pub type Draw<'a> = dyn FnMut(&mut [u8]) -> Result<()> + 'a;

/// The code of one algorithm: five functions. A provider is called only through
/// [`Algorithm`], which has checked every length against the row first; a provider
/// keeps the checks of its own inputs (an all-zero X25519 result, a malformed
/// ML-KEM encapsulation key). It draws its own randomness from `draw` and takes no
/// salt from its caller. It holds no state and can reach nothing but its arguments.
pub trait PartProvider: Sync {
    /// The sizes as the provider's own code has them. A row whose facts differ from
    /// its provider's sizes fails the catalogue's test.
    fn sizes(&self) -> PartSizes;
    /// Makes a recipient's key pair.
    fn generate_key(&self, draw: &mut Draw<'_>) -> Result<PartKeyPair>;
    /// Sender side. A public key the algorithm refuses is [`Error::KemKeyRejected`].
    fn encapsulate(&self, public_key: &[u8], draw: &mut Draw<'_>) -> Result<PartEncapsulation>;
    /// Recipient side. A failure the algorithm can see is [`Error::OpenFailed`]; one
    /// it cannot (implicit rejection) gives a secret that opens nothing.
    fn decapsulate(&self, secret_key: &[u8], encapsulation: &[u8]) -> Result<PartSecret>;
    /// Runs the algorithm against known answers that are part of the provider.
    fn self_test(&self) -> Result<()>;
}

/// One part as a value: the facts of a row and its provider. The rows of
/// [`catalogue`] are the engine's; any other value is its maker's own
/// ([`Algorithm::new`]), is never found by an id, and neither seals a list nor
/// opens one ([`Algorithm::require_the_row`]). The provider is private: its
/// code is reached only through the methods here, and every length that goes in and
/// every length that comes out is the row's, or the call is refused. A row is
/// neither `Clone` nor `Copy`, and the catalogue hands it out by shared reference,
/// so no caller holds a row whose facts it could change.
pub struct Algorithm<'a> {
    pub facts: AlgorithmFacts,
    provider: &'a dyn PartProvider,
    wipe: StackWipe,
    /// A stand-in of this crate's own tests: the one part beside the rows that the
    /// seal and the open of a list take.
    #[cfg(test)]
    stand_in: bool,
}

/// The parts a capsule of exchange `0x0101` is read as, in the order its bytes carry
/// them. The one place that names the pair: the default list of every class.
pub const KEM_X25519_MLKEM1024_V1_PARTS: [AlgorithmId; 2] =
    [AlgorithmId::X25519, AlgorithmId::ML_KEM_1024];

/// The engine's catalogue: every row, in rising order of id. The only door to it;
/// nothing adds a row.
pub fn catalogue() -> &'static [Algorithm<'static>] {
    &ROWS
}

/// The row of this id, or [`Error::UnknownAlgorithm`].
pub fn algorithm(id: AlgorithmId) -> Result<&'static Algorithm<'static>> {
    ROWS.iter()
        .find(|row| row.facts.id == id)
        .ok_or(Error::UnknownAlgorithm(id.0))
}

/// The facts of this id, or [`Error::UnknownAlgorithm`].
pub fn facts_of(id: AlgorithmId) -> Result<&'static AlgorithmFacts> {
    algorithm(id).map(|row| &row.facts)
}

/// The parts of a capsule written under a numbered exchange id, in the order its
/// bytes carry them: `0x0101` is read as X25519, ML-KEM-1024. The id of the list
/// form ([`SuiteId::KEM_PART_LIST_V1`]) names no parts of its own and is
/// [`Error::UnknownSuite`] here, as every other id is.
pub fn parts_of(exchange: SuiteId) -> Result<&'static [AlgorithmId]> {
    match exchange {
        SuiteId::KEM_X25519_MLKEM1024_V1 => Ok(&KEM_X25519_MLKEM1024_V1_PARTS),
        other => Err(Error::UnknownSuite(other.0)),
    }
}

/// A [`Draw`] over a CSPRNG; a generator failure is [`Error::Rng`].
pub fn draw_from<R: rand_core::TryCryptoRng + ?Sized>(
    rng: &mut R,
) -> impl FnMut(&mut [u8]) -> Result<()> + '_ {
    move |buf| crate::keys::fill(rng, buf)
}

impl PartKind {
    /// The stored name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Classical => "classical",
            Self::PostQuantum => "post-quantum",
            Self::SharedSecret => "shared-secret",
        }
    }
}

impl Family {
    /// The one group this family belongs to.
    pub const fn group(self) -> Group {
        match self {
            Self::EllipticCurve => Group::Curves,
            Self::ModuleLattice | Self::PlainLattice => Group::Lattices,
            Self::QuasiCyclicCode | Self::GoppaCode => Group::Codes,
            Self::SharedSecret => Group::SharedSecrets,
        }
    }

    /// The stored name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::EllipticCurve => "elliptic-curve",
            Self::ModuleLattice => "module-lattice",
            Self::PlainLattice => "plain-lattice",
            Self::QuasiCyclicCode => "quasi-cyclic-code",
            Self::GoppaCode => "goppa-code",
            Self::SharedSecret => "shared-secret",
        }
    }
}

impl Group {
    /// The stored name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Curves => "curves",
            Self::Lattices => "lattices",
            Self::Codes => "codes",
            Self::SharedSecrets => "shared-secrets",
        }
    }
}

impl AlgorithmFacts {
    /// The group of the row's family.
    pub const fn group(&self) -> Group {
        self.family.group()
    }

    /// Refuses an encapsulation length that is not the row's, before anything is
    /// read or allocated for it. The one place this length is checked.
    pub fn check_encapsulation(&self, len: usize) -> Result<()> {
        exact("part encapsulation", len, self.sizes.encapsulation)
    }

    /// Refuses a public key length that is not the row's. The one place this length
    /// is checked.
    pub(crate) fn check_public_key(&self, len: usize) -> Result<()> {
        exact("part public key", len, self.sizes.public_key)
    }

    /// Refuses a private key length that is not the row's. The one place this
    /// length is checked.
    pub(crate) fn check_secret_key(&self, len: usize) -> Result<()> {
        exact("part secret key", len, self.sizes.secret_key)
    }
}

impl<'a> Algorithm<'a> {
    /// A part that is no row of the catalogue: its maker's facts and provider. Its
    /// maker runs its steps through the methods here; no read of the catalogue finds
    /// it, and the seal and the open of a list refuse it
    /// ([`Self::require_the_row`]).
    pub const fn new(facts: AlgorithmFacts, provider: &'a dyn PartProvider) -> Self {
        Self {
            facts,
            provider,
            wipe: StackWipe::NONE,
            #[cfg(test)]
            stand_in: false,
        }
    }

    /// [`Self::new`] for this crate's own tests: a stand-in that a list's seal and
    /// open take under an id no row has. Only the crate's test build holds it.
    #[cfg(test)]
    pub(crate) const fn stand_in(facts: AlgorithmFacts, provider: &'a dyn PartProvider) -> Self {
        let mut part = Self::new(facts, provider);
        part.stand_in = true;
        part
    }

    /// Whether this is a stand-in of the crate's own tests; never, in any other build.
    pub(crate) const fn is_stand_in(&self) -> bool {
        #[cfg(test)]
        return self.stand_in;
        #[cfg(not(test))]
        false
    }

    /// The judge of every part a list is sealed to or opened with: it is a row of
    /// the catalogue. A part under an id no row has is [`Error::UnknownAlgorithm`];
    /// one under the id of a row that is not that row itself is
    /// [`Error::PartNotTheRow`]: a known id always runs the catalogue's own code. A
    /// row is neither `Clone` nor `Copy`, so the catalogue's row is the one value
    /// at the row's address.
    pub fn require_the_row(&self) -> Result<()> {
        let at = |part: &Algorithm<'_>| std::ptr::from_ref(part).cast::<()>();
        match algorithm(self.facts.id) {
            Ok(row) if at(row) != at(self) => Err(Error::PartNotTheRow(self.facts.id.0)),
            Err(unknown) if !self.is_stand_in() => Err(unknown),
            _ => Ok(()),
        }
    }

    /// One step of the provider, then the row's stack wipe, on a guard: it runs when
    /// the step returns and when a draw or the provider unwinds. The provider's steps
    /// are out of line (a call through its table), so their frames lie below this one.
    fn step<T>(&self, step: impl FnOnce(&dyn PartProvider) -> T) -> T {
        let _wipe = WipeBelowOnDrop(self.wipe.run);
        step(self.provider)
    }

    /// Makes a recipient's key pair for this part.
    pub fn generate_key(&self, draw: &mut Draw<'_>) -> Result<PartKeyPair> {
        let keys = self.step(|provider| provider.generate_key(draw))?;
        made(keys.public_key.len(), self.facts.sizes.public_key)?;
        made(keys.secret_key.expose().len(), self.facts.sizes.secret_key)?;
        Ok(keys)
    }

    /// Sender side: the bytes for the capsule and the part's secret. A public key one
    /// byte over or under the row's size is refused before the provider is called.
    pub fn encapsulate(&self, public_key: &[u8], draw: &mut Draw<'_>) -> Result<PartEncapsulation> {
        let sizes = self.facts.sizes;
        self.facts.check_public_key(public_key.len())?;
        let sealed = self.step(|provider| provider.encapsulate(public_key, draw))?;
        made(sealed.encapsulation.len(), sizes.encapsulation)?;
        made(sealed.shared_secret.expose().len(), sizes.shared_secret)?;
        Ok(sealed)
    }

    /// Recipient side: the part's secret. A private key or an encapsulation one byte
    /// over or under the row's size is refused before the provider is called.
    pub fn decapsulate(&self, secret_key: &[u8], encapsulation: &[u8]) -> Result<PartSecret> {
        let sizes = self.facts.sizes;
        self.facts.check_secret_key(secret_key.len())?;
        self.facts.check_encapsulation(encapsulation.len())?;
        let shared_secret =
            self.step(|provider| provider.decapsulate(secret_key, encapsulation))?;
        made(shared_secret.expose().len(), sizes.shared_secret)?;
        Ok(shared_secret)
    }

    /// Runs the provider against its known answers, after the sizes its own code
    /// states: a part whose facts differ from its provider's sizes fails here.
    pub fn self_test(&self) -> Result<()> {
        if self.provider.sizes() != self.facts.sizes {
            return Err(Error::Primitive(
                "a part's sizes differ from its provider's",
            ));
        }
        self.provider.self_test()
    }
}

fn exact(field: &'static str, len: usize, exact: usize) -> Result<()> {
    crate::codec::check_len(field, len, exact, exact)
}

/// What a provider made is of the row's size, or nothing of it leaves the door: a
/// capsule's bytes and the combiner's inputs never carry a length a row does not
/// state.
fn made(len: usize, exact: usize) -> Result<()> {
    if len == exact {
        Ok(())
    } else {
        Err(Error::Primitive("a part's provider made a wrong size"))
    }
}

#[cfg(all(
    test,
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
mod tests;
