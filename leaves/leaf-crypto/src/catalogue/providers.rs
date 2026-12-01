//! The rows of the catalogue and their providers. One provider per algorithm; a new
//! algorithm is one provider and one row here, never a new path through the callers.

use zeroize::Zeroizing;

use super::{
    Algorithm, AlgorithmFacts, AlgorithmId, CombinerKey, Draw, Family, PartEncapsulation,
    PartKeyPair, PartKind, PartProvider, PartSizes,
};
use crate::error::{Error, Result};

const fn row(
    id: AlgorithmId,
    name: &'static str,
    kind: PartKind,
    family: Family,
    sizes: PartSizes,
    provider: &'static dyn PartProvider,
) -> Algorithm<'static> {
    Algorithm {
        facts: AlgorithmFacts {
            id,
            name,
            kind,
            family,
            sizes,
            combiner_key: CombinerKey::Whole,
        },
        provider,
    }
}

const fn sizes(
    public_key: usize,
    secret_key: usize,
    encapsulation: usize,
    shared_secret: usize,
) -> PartSizes {
    PartSizes {
        public_key,
        secret_key,
        encapsulation,
        shared_secret,
    }
}

/// Every row, in rising order of id.
pub(super) static ROWS: [Algorithm<'static>; 4] = [
    row(
        AlgorithmId::X25519,
        "x25519",
        PartKind::Classical,
        Family::EllipticCurve,
        sizes(32, 32, 32, 32),
        &NotCarried("x25519", sizes(32, 32, 32, 32)),
    ),
    // The private key is the FIPS 203 seed `d || z`.
    row(
        AlgorithmId::ML_KEM_1024,
        "ml-kem-1024",
        PartKind::PostQuantum,
        Family::ModuleLattice,
        sizes(1568, 64, 1568, 32),
        &NotCarried("ml-kem-1024", sizes(1568, 64, 1568, 32)),
    ),
    row(
        AlgorithmId::FRODO_KEM_1344_AES,
        "frodokem-1344-aes",
        PartKind::PostQuantum,
        Family::PlainLattice,
        sizes(21_520, 43_088, 21_696, 32),
        &NotCarried("frodokem-1344-aes", sizes(21_520, 43_088, 21_696, 32)),
    ),
    row(
        AlgorithmId::HQC_5,
        "hqc-5",
        PartKind::PostQuantum,
        Family::QuasiCyclicCode,
        sizes(7_237, 7_333, 14_421, 32),
        &NotCarried("hqc-5", sizes(7_237, 7_333, 14_421, 32)),
    ),
];

/// The provider of a row whose code this build does not carry: it gives its sizes
/// and refuses the rest with [`Error::AlgorithmNotCarried`].
struct NotCarried(&'static str, PartSizes);

impl PartProvider for NotCarried {
    fn sizes(&self) -> PartSizes {
        self.1
    }

    fn generate_key(&self, _: &mut Draw<'_>) -> Result<PartKeyPair> {
        Err(Error::AlgorithmNotCarried(self.0))
    }

    fn encapsulate(&self, _: &[u8], _: &mut Draw<'_>) -> Result<PartEncapsulation> {
        Err(Error::AlgorithmNotCarried(self.0))
    }

    fn decapsulate(&self, _: &[u8], _: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        Err(Error::AlgorithmNotCarried(self.0))
    }

    fn self_test(&self) -> Result<()> {
        Err(Error::AlgorithmNotCarried(self.0))
    }
}
