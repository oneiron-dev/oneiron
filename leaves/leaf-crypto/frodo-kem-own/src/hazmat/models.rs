use super::{Expanded, Kem, Params, Sample};
use crate::{Error, FrodoResult};
use alloc::{boxed::Box, vec::Vec};
use core::marker::PhantomData;
use zeroize::{Zeroize, ZeroizeOnDrop};

macro_rules! from_slice_impl {
    ($name:ident) => {
        impl<P: Params> TryFrom<&[u8]> for $name<P> {
            type Error = Error;

            fn try_from(bytes: &[u8]) -> FrodoResult<Self> {
                Self::from_slice(bytes)
            }
        }

        impl<P: Params> TryFrom<Box<[u8]>> for $name<P> {
            type Error = Error;

            fn try_from(bytes: Box<[u8]>) -> FrodoResult<Self> {
                Self::from_slice(bytes.as_ref())
            }
        }

        impl<P: Params> TryFrom<Vec<u8>> for $name<P> {
            type Error = Error;

            fn try_from(bytes: Vec<u8>) -> FrodoResult<Self> {
                Self::from_slice(bytes.as_ref())
            }
        }

        impl<P: Params> TryFrom<&Vec<u8>> for $name<P> {
            type Error = Error;

            fn try_from(bytes: &Vec<u8>) -> FrodoResult<Self> {
                Self::from_slice(bytes.as_ref())
            }
        }
    };
}

/// A FrodoKEM ciphertext
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Ciphertext<P: Params>(pub(crate) Vec<u8>, pub(crate) PhantomData<P>);

impl<P: Params> AsRef<[u8]> for Ciphertext<P> {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl<P: Params> Default for Ciphertext<P> {
    fn default() -> Self {
        Self(vec![0u8; P::CIPHERTEXT_LENGTH], PhantomData)
    }
}

from_slice_impl!(Ciphertext);

impl<P: Params> Ciphertext<P> {
    /// Convert a slice of bytes into a ciphertext
    pub fn from_slice(bytes: &[u8]) -> FrodoResult<Self> {
        if bytes.len() != P::CIPHERTEXT_LENGTH {
            return Err(Error::InvalidCiphertextLength(bytes.len()));
        }
        Ok(Self(bytes.to_vec(), PhantomData))
    }

    /// Returns a reference to the c1 component
    #[allow(dead_code)]
    #[must_use]
    pub fn c1(&self) -> &[u8] {
        &self.0[..P::LOG_Q_X_N_X_N_BAR_DIV_8]
    }

    /// Returns a mutable reference to the c1 component
    pub fn c1_mut(&mut self) -> &mut [u8] {
        &mut self.0[..P::LOG_Q_X_N_X_N_BAR_DIV_8]
    }

    /// Returns a reference to the c2 component
    #[allow(dead_code)]
    #[must_use]
    pub fn c2(&self) -> &[u8] {
        &self.0[P::LOG_Q_X_N_X_N_BAR_DIV_8..P::CIPHERTEXT_LENGTH - P::BYTES_SALT]
    }

    /// Returns a mutable reference to the c2 component
    pub fn c2_mut(&mut self) -> &mut [u8] {
        &mut self.0[P::LOG_Q_X_N_X_N_BAR_DIV_8..P::CIPHERTEXT_LENGTH - P::BYTES_SALT]
    }

    /// Returns a reference to the salt
    #[allow(dead_code)]
    #[must_use]
    pub fn salt(&self) -> &[u8] {
        &self.0[P::CIPHERTEXT_LENGTH - P::BYTES_SALT..]
    }

    /// Returns a mutable reference to the salt
    pub fn salt_mut(&mut self) -> &mut [u8] {
        &mut self.0[P::CIPHERTEXT_LENGTH - P::BYTES_SALT..]
    }
}

/// A FrodoKEM ciphertext reference
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct CiphertextRef<'a, P: Params>(pub(crate) &'a [u8], pub(crate) PhantomData<P>);

impl<P: Params> AsRef<[u8]> for CiphertextRef<'_, P> {
    fn as_ref(&self) -> &[u8] {
        self.0
    }
}

impl<'a, P: Params> From<&'a Ciphertext<P>> for CiphertextRef<'a, P> {
    fn from(value: &'a Ciphertext<P>) -> Self {
        Self(value.0.as_slice(), value.1)
    }
}

impl<'a, P: Params> CiphertextRef<'a, P> {
    /// Create a ciphertext reference
    #[allow(dead_code)]
    pub fn from_slice(bytes: &'a [u8]) -> FrodoResult<Self> {
        if bytes.len() != P::CIPHERTEXT_LENGTH {
            return Err(Error::InvalidCiphertextLength(bytes.len()));
        }
        Ok(Self(bytes, PhantomData))
    }

    /// Returns a reference to the c1 component
    #[must_use]
    pub fn c1(&self) -> &[u8] {
        &self.0[..P::LOG_Q_X_N_X_N_BAR_DIV_8]
    }

    /// Returns a reference to the c2 component
    #[must_use]
    pub fn c2(&self) -> &[u8] {
        &self.0[P::LOG_Q_X_N_X_N_BAR_DIV_8..P::CIPHERTEXT_LENGTH - P::BYTES_SALT]
    }

    /// Returns a reference to the salt
    #[must_use]
    pub fn salt(&self) -> &[u8] {
        &self.0[P::CIPHERTEXT_LENGTH - P::BYTES_SALT..]
    }

    /// Convert the ciphertext reference into an owned ciphertext
    #[allow(dead_code)]
    #[must_use]
    pub fn to_owned(&self) -> Ciphertext<P> {
        Ciphertext(self.0.to_vec(), PhantomData)
    }
}

/// A FrodoKEM public key
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EncryptionKey<P: Params>(pub(crate) Vec<u8>, pub(crate) PhantomData<P>);

impl<P: Params> AsRef<[u8]> for EncryptionKey<P> {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl<P: Params> Default for EncryptionKey<P> {
    fn default() -> Self {
        Self(vec![0u8; P::PUBLIC_KEY_LENGTH], PhantomData)
    }
}

impl<P: Params> From<&DecryptionKey<P>> for EncryptionKey<P> {
    fn from(value: &DecryptionKey<P>) -> Self {
        Self(value.public_key().to_vec(), PhantomData)
    }
}

impl<'a, P: Params> From<&'a EncryptionKey<P>> for EncryptionKeyRef<'a, P> {
    fn from(value: &'a EncryptionKey<P>) -> Self {
        Self(value.0.as_slice(), value.1)
    }
}

from_slice_impl!(EncryptionKey);

impl<P: Params> EncryptionKey<P> {
    /// Convert a slice of bytes into a public key
    pub fn from_slice(bytes: &[u8]) -> FrodoResult<Self> {
        if bytes.len() != P::PUBLIC_KEY_LENGTH {
            return Err(Error::InvalidPublicKeyLength(bytes.len()));
        }
        Ok(Self(bytes.to_vec(), PhantomData))
    }

    /// Returns a reference to the seed A
    #[must_use]
    pub fn seed_a(&self) -> &[u8] {
        &self.0[..P::BYTES_SEED_A]
    }

    /// Returns a mutable reference to the seed A
    pub fn seed_a_mut(&mut self) -> &mut [u8] {
        &mut self.0[..P::BYTES_SEED_A]
    }

    /// Returns a reference to the matrix B
    #[allow(dead_code)]
    #[must_use]
    pub fn matrix_b(&self) -> &[u8] {
        &self.0[P::BYTES_SEED_A..]
    }

    /// Returns a mutable reference to the matrix B
    pub fn matrix_b_mut(&mut self) -> &mut [u8] {
        &mut self.0[P::BYTES_SEED_A..]
    }
}

/// A FrodoKEM public key reference
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct EncryptionKeyRef<'a, P: Params>(pub(crate) &'a [u8], pub(crate) PhantomData<P>);

impl<'a, P: Params> EncryptionKeyRef<'a, P> {
    /// Create a public key reference
    pub fn from_slice(bytes: &'a [u8]) -> FrodoResult<Self> {
        if bytes.len() != P::PUBLIC_KEY_LENGTH {
            return Err(Error::InvalidPublicKeyLength(bytes.len()));
        }
        Ok(Self(bytes, PhantomData))
    }

    /// Returns a reference to the seed A
    #[must_use]
    pub fn seed_a(&self) -> &[u8] {
        &self.0[..P::BYTES_SEED_A]
    }

    /// Returns a reference to the matrix B
    #[must_use]
    pub fn matrix_b(&self) -> &[u8] {
        &self.0[P::BYTES_SEED_A..]
    }

    /// Convert the public key reference into an owned public key
    #[allow(dead_code)]
    #[must_use]
    pub fn to_owned(&self) -> EncryptionKey<P> {
        EncryptionKey(self.0.to_vec(), PhantomData)
    }
}

/// A FrodoKEM secret key; wipes its bytes on drop.
#[derive(Clone, Eq, PartialEq)]
pub struct DecryptionKey<P: Params>(pub(crate) Vec<u8>, pub(crate) PhantomData<P>);

impl<P: Params> core::fmt::Debug for DecryptionKey<P> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DecryptionKey([REDACTED])")
    }
}

impl<P: Params> AsRef<[u8]> for DecryptionKey<P> {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl<P: Params> Default for DecryptionKey<P> {
    fn default() -> Self {
        Self(vec![0u8; P::SECRET_KEY_LENGTH], PhantomData)
    }
}

impl<P: Params> Zeroize for DecryptionKey<P> {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

impl<P: Params> Drop for DecryptionKey<P> {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl<P: Params> ZeroizeOnDrop for DecryptionKey<P> {}

from_slice_impl!(DecryptionKey);

impl<P: Params> DecryptionKey<P> {
    /// Convert a slice of bytes into a secret key
    pub fn from_slice(bytes: &[u8]) -> FrodoResult<Self> {
        if bytes.len() != P::SECRET_KEY_LENGTH {
            return Err(Error::InvalidSecretKeyLength(bytes.len()));
        }
        Ok(Self(bytes.to_vec(), PhantomData))
    }

    /// Returns a reference to the shared secret
    #[allow(dead_code)]
    #[must_use]
    pub fn random_s(&self) -> &[u8] {
        &self.0[..P::SHARED_SECRET_LENGTH]
    }

    /// Returns a mutable reference to the shared secret
    pub fn random_s_mut(&mut self) -> &mut [u8] {
        &mut self.0[..P::SHARED_SECRET_LENGTH]
    }

    /// Returns a reference to the public key
    #[must_use]
    pub fn public_key(&self) -> &[u8] {
        &self.0[P::SHARED_SECRET_LENGTH..P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH]
    }

    /// Returns a mutable reference to the public key
    pub fn public_key_mut(&mut self) -> &mut [u8] {
        &mut self.0[P::SHARED_SECRET_LENGTH..P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH]
    }

    /// Returns a reference to the matrix s
    #[allow(dead_code)]
    #[must_use]
    pub fn matrix_s(&self) -> &[u8] {
        &self.0[P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH
            ..P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH + P::TWO_N_X_N_BAR]
    }

    /// Returns a mutable reference to the matrix s
    pub fn matrix_s_mut(&mut self) -> &mut [u8] {
        &mut self.0[P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH
            ..P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH + P::TWO_N_X_N_BAR]
    }

    /// Returns a reference to the hash of the public key
    #[allow(dead_code)]
    #[must_use]
    pub fn hpk(&self) -> &[u8] {
        &self.0[P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH + P::TWO_N_X_N_BAR..]
    }

    /// Returns a mutable reference to the hash of the public key
    pub fn hpk_mut(&mut self) -> &mut [u8] {
        &mut self.0[P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH + P::TWO_N_X_N_BAR..]
    }
}

/// A FrodoKEM secret key reference
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct DecryptionKeyRef<'a, P: Params>(pub(crate) &'a [u8], pub(crate) PhantomData<P>);

impl<P: Params> AsRef<[u8]> for DecryptionKeyRef<'_, P> {
    fn as_ref(&self) -> &[u8] {
        self.0
    }
}

impl<'a, P: Params> From<&'a DecryptionKey<P>> for DecryptionKeyRef<'a, P> {
    fn from(value: &'a DecryptionKey<P>) -> Self {
        Self(value.0.as_slice(), value.1)
    }
}

impl<'a, P: Params> DecryptionKeyRef<'a, P> {
    /// Create a secret key reference
    pub fn from_slice(bytes: &'a [u8]) -> FrodoResult<Self> {
        if bytes.len() != P::SECRET_KEY_LENGTH {
            return Err(Error::InvalidSecretKeyLength(bytes.len()));
        }
        Ok(Self(bytes, PhantomData))
    }

    /// Returns a reference to the shared secret
    #[allow(dead_code)]
    #[must_use]
    pub fn random_s(&self) -> &[u8] {
        &self.0[..P::SHARED_SECRET_LENGTH]
    }

    /// Returns a reference to the public key
    #[must_use]
    pub fn public_key(&self) -> &[u8] {
        &self.0[P::SHARED_SECRET_LENGTH..P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH]
    }

    /// Returns a reference to the matrix s
    #[must_use]
    pub fn matrix_s(&self) -> &[u8] {
        &self.0[P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH
            ..P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH + P::TWO_N_X_N_BAR]
    }

    /// Returns a reference to the hash of the public key
    #[must_use]
    pub fn hpk(&self) -> &[u8] {
        &self.0[P::SHARED_SECRET_LENGTH + P::PUBLIC_KEY_LENGTH + P::TWO_N_X_N_BAR..]
    }

    /// Convert the secret key reference into an owned secret key
    #[allow(dead_code)]
    #[must_use]
    pub fn to_owned(&self) -> DecryptionKey<P> {
        DecryptionKey(self.0.to_vec(), PhantomData)
    }
}

/// A FrodoKEM shared secret; wipes its bytes on drop.
#[derive(Clone, Eq, PartialEq)]
pub struct SharedSecret<P: Params>(pub(crate) Vec<u8>, pub(crate) PhantomData<P>);

impl<P: Params> core::fmt::Debug for SharedSecret<P> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("SharedSecret([REDACTED])")
    }
}

impl<P: Params> AsRef<[u8]> for SharedSecret<P> {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl<P: Params> Default for SharedSecret<P> {
    fn default() -> Self {
        Self(vec![0u8; P::SHARED_SECRET_LENGTH], PhantomData)
    }
}

impl<P: Params> Zeroize for SharedSecret<P> {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

impl<P: Params> Drop for SharedSecret<P> {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl<P: Params> ZeroizeOnDrop for SharedSecret<P> {}

from_slice_impl!(SharedSecret);

impl<P: Params> SharedSecret<P> {
    /// Convert a slice of bytes into a shared secret
    pub fn from_slice(bytes: &[u8]) -> FrodoResult<Self> {
        if bytes.len() != P::SHARED_SECRET_LENGTH {
            return Err(Error::InvalidSharedSecretLength(bytes.len()));
        }
        Ok(Self(bytes.to_vec(), PhantomData))
    }
}

/// A FrodoKEM shared secret reference
#[allow(dead_code)]
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct SharedSecretRef<'a, P: Params>(pub(crate) &'a [u8], pub(crate) PhantomData<P>);

impl<P: Params> AsRef<[u8]> for SharedSecretRef<'_, P> {
    fn as_ref(&self) -> &[u8] {
        self.0
    }
}

impl<'a, P: Params> From<&'a SharedSecret<P>> for SharedSecretRef<'a, P> {
    fn from(value: &'a SharedSecret<P>) -> Self {
        Self(value.0.as_slice(), value.1)
    }
}

impl<'a, P: Params> SharedSecretRef<'a, P> {
    /// Create a shared secret reference
    #[allow(dead_code)]
    pub fn from_slice(bytes: &'a [u8]) -> FrodoResult<Self> {
        if bytes.len() != P::SHARED_SECRET_LENGTH {
            return Err(Error::InvalidSharedSecretLength(bytes.len()));
        }
        Ok(Self(bytes, PhantomData))
    }

    /// Convert the shared secret reference into an owned shared secret
    #[allow(dead_code)]
    #[must_use]
    pub fn to_owned(&self) -> SharedSecret<P> {
        SharedSecret(self.0.to_vec(), PhantomData)
    }
}

#[cfg(any(
    feature = "frodo640aes",
    feature = "frodo976aes",
    feature = "frodo1344aes",
    feature = "frodo640shake",
    feature = "frodo976shake",
    feature = "frodo1344shake",
))]
/// The FrodoKEM scheme
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct FrodoKem<P: Params, E: Expanded, S: Sample>(pub PhantomData<(P, E, S)>);

#[cfg(any(
    feature = "frodo640aes",
    feature = "frodo976aes",
    feature = "frodo1344aes",
    feature = "frodo640shake",
    feature = "frodo976shake",
    feature = "frodo1344shake",
))]
impl<P: Params, E: Expanded, S: Sample> Params for FrodoKem<P, E, S> {
    type Shake = P::Shake;

    const BYTES_SALT: usize = P::BYTES_SALT;
    const BYTES_SEED_SE: usize = P::BYTES_SEED_SE;
    const CDF_TABLE: &'static [u16] = P::CDF_TABLE;
    const CLAIMED_NIST_LEVEL: usize = P::CLAIMED_NIST_LEVEL;
    const EXTRACTED_BITS: usize = P::EXTRACTED_BITS;
    const LOG_Q: usize = P::LOG_Q;
    const N: usize = P::N;
    const SHARED_SECRET_LENGTH: usize = P::SHARED_SECRET_LENGTH;
}

#[cfg(any(
    feature = "frodo640aes",
    feature = "frodo976aes",
    feature = "frodo1344aes",
    feature = "frodo640shake",
    feature = "frodo976shake",
    feature = "frodo1344shake",
))]
impl<P: Params, E: Expanded, S: Sample> Expanded for FrodoKem<P, E, S> {
    const METHOD: &'static str = E::METHOD;
    type RowState = E::RowState;

    fn prepare_rows(&self, seed_a: &[u8]) -> Self::RowState {
        E::prepare_rows(&E::default(), seed_a)
    }

    fn expand_rows_with(&self, state: &mut Self::RowState, first: usize, rows: &mut [u16]) {
        E::expand_rows_with(&E::default(), state, first, rows);
    }

    fn try_expand_and_mul_sa_plus_e(
        &self,
        seed_a: &[u8],
        s: &[u16],
        e: &[u16],
        out: &mut [u16],
    ) -> bool {
        E::try_expand_and_mul_sa_plus_e(&E::default(), seed_a, s, e, out)
    }
}

#[cfg(any(
    feature = "frodo640aes",
    feature = "frodo976aes",
    feature = "frodo1344aes",
    feature = "frodo640shake",
    feature = "frodo976shake",
    feature = "frodo1344shake",
))]
impl<P: Params, E: Expanded, S: Sample> Sample for FrodoKem<P, E, S> {
    fn sample(&self, s: &mut [u16]) {
        S::sample(&S::default(), s);
    }
}

#[cfg(any(
    feature = "frodo640aes",
    feature = "frodo976aes",
    feature = "frodo1344aes",
    feature = "frodo640shake",
    feature = "frodo976shake",
    feature = "frodo1344shake",
))]
impl<P: Params, E: Expanded, S: Sample> Kem for FrodoKem<P, E, S> {
    const NAME: &'static str = "FrodoKEM";
}

#[cfg(any(
    feature = "efrodo640aes",
    feature = "efrodo976aes",
    feature = "efrodo1344aes",
    feature = "efrodo640shake",
    feature = "efrodo976shake",
    feature = "efrodo1344shake",
))]
/// The eFrodoKEM scheme
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct EphemeralFrodoKem<P: Params, E: Expanded, S: Sample>(pub PhantomData<(P, E, S)>);

#[cfg(any(
    feature = "efrodo640aes",
    feature = "efrodo976aes",
    feature = "efrodo1344aes",
    feature = "efrodo640shake",
    feature = "efrodo976shake",
    feature = "efrodo1344shake",
))]
impl<P: Params, E: Expanded, S: Sample> Params for EphemeralFrodoKem<P, E, S> {
    type Shake = P::Shake;

    const BYTES_SALT: usize = P::BYTES_SALT;
    const BYTES_SEED_SE: usize = P::BYTES_SEED_SE;
    const CDF_TABLE: &'static [u16] = P::CDF_TABLE;
    const CLAIMED_NIST_LEVEL: usize = P::CLAIMED_NIST_LEVEL;
    const EXTRACTED_BITS: usize = P::EXTRACTED_BITS;
    const LOG_Q: usize = P::LOG_Q;
    const N: usize = P::N;
    const SHARED_SECRET_LENGTH: usize = P::SHARED_SECRET_LENGTH;
}

#[cfg(any(
    feature = "efrodo640aes",
    feature = "efrodo976aes",
    feature = "efrodo1344aes",
    feature = "efrodo640shake",
    feature = "efrodo976shake",
    feature = "efrodo1344shake",
))]
impl<P: Params, E: Expanded, S: Sample> Expanded for EphemeralFrodoKem<P, E, S> {
    const METHOD: &'static str = E::METHOD;
    type RowState = E::RowState;

    fn prepare_rows(&self, seed_a: &[u8]) -> Self::RowState {
        E::prepare_rows(&E::default(), seed_a)
    }

    fn expand_rows_with(&self, state: &mut Self::RowState, first: usize, rows: &mut [u16]) {
        E::expand_rows_with(&E::default(), state, first, rows);
    }

    fn try_expand_and_mul_sa_plus_e(
        &self,
        seed_a: &[u8],
        s: &[u16],
        e: &[u16],
        out: &mut [u16],
    ) -> bool {
        E::try_expand_and_mul_sa_plus_e(&E::default(), seed_a, s, e, out)
    }
}

#[cfg(any(
    feature = "efrodo640aes",
    feature = "efrodo976aes",
    feature = "efrodo1344aes",
    feature = "efrodo640shake",
    feature = "efrodo976shake",
    feature = "efrodo1344shake",
))]
impl<P: Params, E: Expanded, S: Sample> Sample for EphemeralFrodoKem<P, E, S> {
    fn sample(&self, s: &mut [u16]) {
        S::sample(&S::default(), s);
    }
}

#[cfg(any(
    feature = "efrodo640aes",
    feature = "efrodo976aes",
    feature = "efrodo1344aes",
    feature = "efrodo640shake",
    feature = "efrodo976shake",
    feature = "efrodo1344shake",
))]
impl<P: Params, E: Expanded, S: Sample> Kem for EphemeralFrodoKem<P, E, S> {
    const NAME: &'static str = "eFrodoKEM";
}

#[cfg(any(
    feature = "efrodo640aes",
    feature = "frodo640aes",
    feature = "efrodo640shake",
    feature = "frodo640shake",
))]
struct InnerFrodo640;

#[cfg(any(
    feature = "efrodo640aes",
    feature = "frodo640aes",
    feature = "efrodo640shake",
    feature = "frodo640shake",
))]
impl InnerFrodo640 {
    const CDF_TABLE: &'static [u16] = &[
        4643, 13363, 20579, 25843, 29227, 31145, 32103, 32525, 32689, 32745, 32762, 32766, 32767,
    ];
    const CLAIMED_NIST_LEVEL: usize = 1;
    const EXTRACTED_BITS: usize = 2;
    const LOG_Q: usize = 15;
    const N: usize = 640;
    const SHARED_SECRET_LENGTH: usize = 16;
}

#[cfg(any(feature = "frodo640aes", feature = "frodo640shake"))]
/// Frodo640 parameters
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Frodo640;

#[cfg(any(feature = "frodo640aes", feature = "frodo640shake"))]
impl Params for Frodo640 {
    type Shake = sha3::Shake128;

    const CDF_TABLE: &'static [u16] = InnerFrodo640::CDF_TABLE;
    const CLAIMED_NIST_LEVEL: usize = InnerFrodo640::CLAIMED_NIST_LEVEL;
    const EXTRACTED_BITS: usize = InnerFrodo640::EXTRACTED_BITS;
    const LOG_Q: usize = InnerFrodo640::LOG_Q;
    const N: usize = InnerFrodo640::N;
    const SHARED_SECRET_LENGTH: usize = InnerFrodo640::SHARED_SECRET_LENGTH;
}

#[cfg(any(feature = "efrodo640aes", feature = "efrodo640shake"))]
/// Frodo640 parameters
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct EphemeralFrodo640;

#[cfg(any(feature = "efrodo640aes", feature = "efrodo640shake"))]
impl Params for EphemeralFrodo640 {
    type Shake = sha3::Shake128;

    const BYTES_SALT: usize = 0;
    const BYTES_SEED_SE: usize = Self::SHARED_SECRET_LENGTH;
    const CDF_TABLE: &'static [u16] = InnerFrodo640::CDF_TABLE;
    const CLAIMED_NIST_LEVEL: usize = InnerFrodo640::CLAIMED_NIST_LEVEL;
    const EXTRACTED_BITS: usize = InnerFrodo640::EXTRACTED_BITS;
    const LOG_Q: usize = InnerFrodo640::LOG_Q;
    const N: usize = InnerFrodo640::N;
    const SHARED_SECRET_LENGTH: usize = InnerFrodo640::SHARED_SECRET_LENGTH;
}

#[cfg(any(
    feature = "efrodo976aes",
    feature = "frodo976aes",
    feature = "efrodo976shake",
    feature = "frodo976shake",
))]
struct InnerFrodo976;

#[cfg(any(
    feature = "efrodo976aes",
    feature = "frodo976aes",
    feature = "efrodo976shake",
    feature = "frodo976shake",
))]
impl InnerFrodo976 {
    const CDF_TABLE: &'static [u16] = &[
        5638, 15915, 23689, 28571, 31116, 32217, 32613, 32731, 32760, 32766, 32767,
    ];
    const CLAIMED_NIST_LEVEL: usize = 3;
    const EXTRACTED_BITS: usize = 3;
    const LOG_Q: usize = 16;
    const N: usize = 976;
    const SHARED_SECRET_LENGTH: usize = 24;
}

#[cfg(any(feature = "frodo976aes", feature = "frodo976shake"))]
/// Frodo976 parameters
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Frodo976;

#[cfg(any(feature = "frodo976aes", feature = "frodo976shake"))]
impl Params for Frodo976 {
    type Shake = sha3::Shake256;

    const CDF_TABLE: &'static [u16] = InnerFrodo976::CDF_TABLE;
    const CLAIMED_NIST_LEVEL: usize = InnerFrodo976::CLAIMED_NIST_LEVEL;
    const EXTRACTED_BITS: usize = InnerFrodo976::EXTRACTED_BITS;
    const LOG_Q: usize = InnerFrodo976::LOG_Q;
    const N: usize = InnerFrodo976::N;
    const SHARED_SECRET_LENGTH: usize = InnerFrodo976::SHARED_SECRET_LENGTH;
}

#[cfg(any(feature = "efrodo976aes", feature = "efrodo976shake"))]
/// Frodo976 parameters
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct EphemeralFrodo976;

#[cfg(any(feature = "efrodo976aes", feature = "efrodo976shake"))]
impl Params for EphemeralFrodo976 {
    type Shake = sha3::Shake256;

    const BYTES_SALT: usize = 0;
    const BYTES_SEED_SE: usize = InnerFrodo976::SHARED_SECRET_LENGTH;
    const CDF_TABLE: &'static [u16] = InnerFrodo976::CDF_TABLE;
    const CLAIMED_NIST_LEVEL: usize = InnerFrodo976::CLAIMED_NIST_LEVEL;
    const EXTRACTED_BITS: usize = InnerFrodo976::EXTRACTED_BITS;
    const LOG_Q: usize = InnerFrodo976::LOG_Q;
    const N: usize = InnerFrodo976::N;
    const SHARED_SECRET_LENGTH: usize = InnerFrodo976::SHARED_SECRET_LENGTH;
}

#[cfg(any(
    feature = "efrodo1344aes",
    feature = "frodo1344aes",
    feature = "efrodo1344shake",
    feature = "frodo1344shake",
))]
struct InnerFrodo1344;

#[cfg(any(
    feature = "efrodo1344aes",
    feature = "frodo1344aes",
    feature = "efrodo1344shake",
    feature = "frodo1344shake",
))]
impl InnerFrodo1344 {
    const CDF_TABLE: &'static [u16] = &[9142, 23462, 30338, 32361, 32725, 32765, 32767];
    const CLAIMED_NIST_LEVEL: usize = 5;
    const EXTRACTED_BITS: usize = 4;
    const LOG_Q: usize = 16;
    const N: usize = 1344;
    const SHARED_SECRET_LENGTH: usize = 32;
}

#[cfg(any(feature = "frodo1344aes", feature = "frodo1344shake"))]
/// Frodo1344 parameters
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Frodo1344;

#[cfg(any(feature = "frodo1344aes", feature = "frodo1344shake"))]
impl Params for Frodo1344 {
    type Shake = sha3::Shake256;

    const CDF_TABLE: &'static [u16] = InnerFrodo1344::CDF_TABLE;
    const CLAIMED_NIST_LEVEL: usize = InnerFrodo1344::CLAIMED_NIST_LEVEL;
    const EXTRACTED_BITS: usize = InnerFrodo1344::EXTRACTED_BITS;
    const LOG_Q: usize = InnerFrodo1344::LOG_Q;
    const N: usize = InnerFrodo1344::N;
    const SHARED_SECRET_LENGTH: usize = InnerFrodo1344::SHARED_SECRET_LENGTH;
}

#[cfg(any(feature = "efrodo1344aes", feature = "efrodo1344shake"))]
/// Frodo1344 parameters
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct EphemeralFrodo1344;

#[cfg(any(feature = "efrodo1344aes", feature = "efrodo1344shake"))]
impl Params for EphemeralFrodo1344 {
    type Shake = sha3::Shake256;

    const BYTES_SALT: usize = 0;
    const BYTES_SEED_SE: usize = Self::SHARED_SECRET_LENGTH;
    const CDF_TABLE: &'static [u16] = InnerFrodo1344::CDF_TABLE;
    const CLAIMED_NIST_LEVEL: usize = InnerFrodo1344::CLAIMED_NIST_LEVEL;
    const EXTRACTED_BITS: usize = InnerFrodo1344::EXTRACTED_BITS;
    const LOG_Q: usize = InnerFrodo1344::LOG_Q;
    const N: usize = InnerFrodo1344::N;
    const SHARED_SECRET_LENGTH: usize = InnerFrodo1344::SHARED_SECRET_LENGTH;
}

#[cfg(any(
    feature = "efrodo640aes",
    feature = "frodo640aes",
    feature = "efrodo976aes",
    feature = "frodo976aes",
    feature = "efrodo1344aes",
    feature = "frodo1344aes",
))]
/// Generate matrix A using AES-128
///
/// See Algorithm 7 in the [spec](https://frodokem.org/files/FrodoKEM-specification-20190215.pdf)
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct FrodoAes<P: Params>(pub(crate) PhantomData<P>);

#[cfg(any(
    feature = "efrodo640aes",
    feature = "frodo640aes",
    feature = "efrodo976aes",
    feature = "frodo976aes",
    feature = "efrodo1344aes",
    feature = "frodo1344aes",
))]
/// Prepared AES-128 state for `FrodoAes` row expansion.
#[derive(Debug)]
pub struct FrodoAesRowState {
    inner: FrodoAesRowStateInner,
}

#[derive(Debug)]
enum FrodoAesRowStateInner {
    #[cfg(all(target_arch = "x86_64", feature = "std"))]
    AesNi {
        round_keys: [core::arch::x86_64::__m128i; 11],
    },
    Portable {
        enc: aes::Aes128Enc,
        in_blocks: Vec<aes::Block>,
        out_blocks: Vec<aes::Block>,
    },
}

#[cfg(any(
    feature = "efrodo640aes",
    feature = "frodo640aes",
    feature = "efrodo976aes",
    feature = "frodo976aes",
    feature = "efrodo1344aes",
    feature = "frodo1344aes",
))]
impl<P: Params> Expanded for FrodoAes<P> {
    const METHOD: &'static str = "AES";
    type RowState = FrodoAesRowState;

    fn prepare_rows(&self, seed_a: &[u8]) -> Self::RowState {
        use aes::{
            Aes128Enc, Block,
            cipher::{KeyInit, KeySizeUser},
        };

        const BATCH_ROWS: usize = 8;
        debug_assert_eq!(seed_a.len(), P::BYTES_SEED_A);
        debug_assert_eq!(seed_a.len(), <Aes128Enc as KeySizeUser>::key_size());

        #[cfg(all(target_arch = "x86_64", feature = "std"))]
        if P::STRIPE_STEP == 8 && std::arch::is_x86_feature_detected!("aes") {
            let key: [u8; 16] = seed_a.try_into().expect("a valid key size of 16 bytes");
            // SAFETY: `is_x86_feature_detected!("aes")` confirmed AES-NI on this CPU.
            #[allow(unsafe_code)]
            let round_keys = unsafe { aes_ni::expand_key(&key) };
            return FrodoAesRowState {
                inner: FrodoAesRowStateInner::AesNi { round_keys },
            };
        }

        let per_row = P::N / P::STRIPE_STEP;
        let enc = Aes128Enc::new_from_slice(seed_a).expect("a valid key size of 16 bytes");
        let mut in_blocks = vec![Block::default(); BATCH_ROWS * per_row];
        for row_blocks in in_blocks.chunks_exact_mut(per_row) {
            for (j, b) in row_blocks.iter_mut().enumerate() {
                b[2..4].copy_from_slice(&((j * P::STRIPE_STEP) as u16).to_le_bytes());
            }
        }
        let out_blocks = vec![Block::default(); BATCH_ROWS * per_row];
        FrodoAesRowState {
            inner: FrodoAesRowStateInner::Portable {
                enc,
                in_blocks,
                out_blocks,
            },
        }
    }

    fn expand_rows_with(&self, state: &mut Self::RowState, first: usize, rows: &mut [u16]) {
        use aes::cipher::BlockCipherEncrypt;

        debug_assert_eq!(rows.len() % P::N, 0);
        match &mut state.inner {
            #[cfg(all(target_arch = "x86_64", feature = "std"))]
            FrodoAesRowStateInner::AesNi { round_keys } => {
                // SAFETY: `FrodoAesRowStateInner::AesNi` is only constructed after
                // `is_x86_feature_detected!("aes")` succeeds.
                #[allow(unsafe_code)]
                unsafe {
                    aes_ni::expand_rows::<P>(round_keys, first, rows);
                }
            }
            FrodoAesRowStateInner::Portable {
                enc,
                in_blocks,
                out_blocks,
            } => {
                let per_row = P::N / P::STRIPE_STEP;
                let max_rows = in_blocks.len() / per_row;
                let mut row_idx = first;

                for chunk in rows.chunks_mut(max_rows * P::N) {
                    let n_rows = chunk.len() / P::N;
                    let n_blocks = n_rows * per_row;
                    for (r, row_blocks) in
                        in_blocks[..n_blocks].chunks_exact_mut(per_row).enumerate()
                    {
                        let i = ((row_idx + r) as u16).to_le_bytes();
                        for b in row_blocks {
                            b[0] = i[0];
                            b[1] = i[1];
                        }
                    }
                    enc.encrypt_blocks_b2b(&in_blocks[..n_blocks], &mut out_blocks[..n_blocks])
                        .expect("matching block slice lengths");
                    for (to, b) in chunk.chunks_exact_mut(8).zip(&out_blocks[..n_blocks]) {
                        to[0] = u16::from_le_bytes([b[0], b[1]]) & P::Q_MASK;
                        to[1] = u16::from_le_bytes([b[2], b[3]]) & P::Q_MASK;
                        to[2] = u16::from_le_bytes([b[4], b[5]]) & P::Q_MASK;
                        to[3] = u16::from_le_bytes([b[6], b[7]]) & P::Q_MASK;
                        to[4] = u16::from_le_bytes([b[8], b[9]]) & P::Q_MASK;
                        to[5] = u16::from_le_bytes([b[10], b[11]]) & P::Q_MASK;
                        to[6] = u16::from_le_bytes([b[12], b[13]]) & P::Q_MASK;
                        to[7] = u16::from_le_bytes([b[14], b[15]]) & P::Q_MASK;
                    }
                    row_idx += n_rows;
                }
            }
        }
    }

    #[cfg_attr(
        not(all(target_arch = "x86_64", feature = "std")),
        allow(unused_variables)
    )]
    fn try_expand_and_mul_sa_plus_e(
        &self,
        seed_a: &[u8],
        s: &[u16],
        e: &[u16],
        out: &mut [u16],
    ) -> bool {
        #[cfg(all(target_arch = "x86_64", feature = "std"))]
        if P::N_BAR == 8
            && P::STRIPE_STEP == 8
            && P::BYTES_SEED_A == 16
            && P::N % 64 == 0
            && seed_a.len() == 16
            && s.len() == 8 * P::N
            && e.len() == 8 * P::N
            && out.len() == 8 * P::N
            && std::arch::is_x86_feature_detected!("aes")
            && std::arch::is_x86_feature_detected!("avx2")
        {
            let key: [u8; 16] = seed_a.try_into().expect("16-byte AES-128 seed");
            // SAFETY: `is_x86_feature_detected!` confirmed AES-NI and AVX2 support on
            // this CPU, and all slice lengths and parameter invariants were verified above.
            #[allow(unsafe_code)]
            unsafe {
                aes_ni::fused_expand_and_mul_sa_plus_e_avx2::<P>(&key, s, e, out);
            }
            return true;
        }
        false
    }
}

#[cfg(all(
    target_arch = "x86_64",
    feature = "std",
    any(
        feature = "efrodo640aes",
        feature = "frodo640aes",
        feature = "efrodo976aes",
        feature = "frodo976aes",
        feature = "efrodo1344aes",
        feature = "frodo1344aes",
    )
))]
#[allow(unsafe_code)]
mod aes_ni {
    use super::Params;
    use alloc::vec::Vec;
    use core::arch::x86_64::*;
    use zeroize::Zeroizing;

    #[inline]
    #[target_feature(enable = "aes")]
    pub(super) unsafe fn expand_key(key: &[u8; 16]) -> [__m128i; 11] {
        #[inline]
        #[target_feature(enable = "aes")]
        fn expand_round<const RCON: i32>(prev: __m128i) -> __m128i {
            let t2 = _mm_shuffle_epi32(_mm_aeskeygenassist_si128(prev, RCON), 0xff);
            let mut t1 = prev;
            let t3 = _mm_slli_si128(t1, 0x4);
            t1 = _mm_xor_si128(t1, t3);
            let t3 = _mm_slli_si128(t3, 0x4);
            t1 = _mm_xor_si128(t1, t3);
            let t3 = _mm_slli_si128(t3, 0x4);
            t1 = _mm_xor_si128(t1, t3);
            _mm_xor_si128(t1, t2)
        }

        // SAFETY: `key` is a 16-byte array; `_mm_loadu_si128` supports unaligned reads.
        let k0 = unsafe { _mm_loadu_si128(key.as_ptr().cast::<__m128i>()) };
        let k1 = expand_round::<0x01>(k0);
        let k2 = expand_round::<0x02>(k1);
        let k3 = expand_round::<0x04>(k2);
        let k4 = expand_round::<0x08>(k3);
        let k5 = expand_round::<0x10>(k4);
        let k6 = expand_round::<0x20>(k5);
        let k7 = expand_round::<0x40>(k6);
        let k8 = expand_round::<0x80>(k7);
        let k9 = expand_round::<0x1B>(k8);
        let k10 = expand_round::<0x36>(k9);
        [k0, k1, k2, k3, k4, k5, k6, k7, k8, k9, k10]
    }

    macro_rules! aes128_rounds {
        ($rk:expr, $($b:expr),+ $(,)?) => {{
            let k0 = $rk[0];
            $($b = _mm_xor_si128($b, k0);)+
            let k1 = $rk[1];
            $($b = _mm_aesenc_si128($b, k1);)+
            let k2 = $rk[2];
            $($b = _mm_aesenc_si128($b, k2);)+
            let k3 = $rk[3];
            $($b = _mm_aesenc_si128($b, k3);)+
            let k4 = $rk[4];
            $($b = _mm_aesenc_si128($b, k4);)+
            let k5 = $rk[5];
            $($b = _mm_aesenc_si128($b, k5);)+
            let k6 = $rk[6];
            $($b = _mm_aesenc_si128($b, k6);)+
            let k7 = $rk[7];
            $($b = _mm_aesenc_si128($b, k7);)+
            let k8 = $rk[8];
            $($b = _mm_aesenc_si128($b, k8);)+
            let k9 = $rk[9];
            $($b = _mm_aesenc_si128($b, k9);)+
            let k10 = $rk[10];
            $($b = _mm_aesenclast_si128($b, k10);)+
        }};
    }

    #[inline]
    #[target_feature(enable = "aes")]
    fn encrypt_1(rk: &[__m128i; 11], mut b0: __m128i) -> __m128i {
        aes128_rounds!(rk, b0);
        b0
    }

    #[inline]
    #[target_feature(enable = "aes")]
    fn encrypt_8(rk: &[__m128i; 11], mut b: [__m128i; 8]) -> [__m128i; 8] {
        aes128_rounds!(rk, b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]);
        b
    }

    #[inline]
    #[target_feature(enable = "aes,avx2")]
    fn encrypt_8_avx(rk: &[__m128i; 11], mut b: [__m128i; 8]) -> [__m128i; 8] {
        aes128_rounds!(rk, b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]);
        b
    }

    #[inline]
    #[target_feature(enable = "aes")]
    fn expand_row<P: Params>(rk: &[__m128i; 11], row_i: u32, row: &mut [u16]) {
        let mut col = 0usize;
        while col + 64 <= P::N {
            let mut blocks = encrypt_8(
                rk,
                [
                    _mm_cvtsi32_si128((row_i | ((col as u32) << 16)) as i32),
                    _mm_cvtsi32_si128((row_i | (((col + 8) as u32) << 16)) as i32),
                    _mm_cvtsi32_si128((row_i | (((col + 16) as u32) << 16)) as i32),
                    _mm_cvtsi32_si128((row_i | (((col + 24) as u32) << 16)) as i32),
                    _mm_cvtsi32_si128((row_i | (((col + 32) as u32) << 16)) as i32),
                    _mm_cvtsi32_si128((row_i | (((col + 40) as u32) << 16)) as i32),
                    _mm_cvtsi32_si128((row_i | (((col + 48) as u32) << 16)) as i32),
                    _mm_cvtsi32_si128((row_i | (((col + 56) as u32) << 16)) as i32),
                ],
            );
            if P::Q_MASK != u16::MAX {
                let q_mask = _mm_set1_epi16(P::Q_MASK as i16);
                for b in &mut blocks {
                    *b = _mm_and_si128(*b, q_mask);
                }
            }
            // SAFETY: `col + 64 <= P::N == row.len()`, so 8 contiguous 16-byte stores
            // (64 `u16`s) lie strictly within `row` (x86_64 is little-endian).
            unsafe {
                let ptr = row.as_mut_ptr().add(col);
                for (idx, b) in blocks.into_iter().enumerate() {
                    _mm_storeu_si128(ptr.add(idx * 8).cast::<__m128i>(), b);
                }
            }
            col += 64;
        }
        while col + 8 <= P::N {
            let mut b = encrypt_1(rk, _mm_cvtsi32_si128((row_i | ((col as u32) << 16)) as i32));
            if P::Q_MASK != u16::MAX {
                let q_mask = _mm_set1_epi16(P::Q_MASK as i16);
                b = _mm_and_si128(b, q_mask);
            }
            // SAFETY: `col + 8 <= P::N == row.len()`, so one 16-byte store lies within `row`.
            unsafe {
                _mm_storeu_si128(row.as_mut_ptr().add(col).cast::<__m128i>(), b);
            }
            col += 8;
        }
    }

    #[target_feature(enable = "aes")]
    pub(super) unsafe fn expand_rows<P: Params>(
        rk: &[__m128i; 11],
        first: usize,
        rows: &mut [u16],
    ) {
        debug_assert_eq!(rows.len() % P::N, 0);
        debug_assert_eq!(P::STRIPE_STEP, 8);
        for (r, row) in rows.chunks_exact_mut(P::N).enumerate() {
            expand_row::<P>(rk, (first + r) as u32, row);
        }
    }

    /// Expands one 64x32 tile of public matrix `A` (4 KB, L1d-resident) using 8-way
    /// pipelined VEX AES-NI with all 16 XMM registers dedicated to AES (zero spills).
    #[inline(never)]
    #[target_feature(enable = "aes,avx2")]
    fn expand_tile_64x32<P: Params>(
        rk: &[__m128i; 11],
        r_base: usize,
        col: usize,
        tile: &mut [[u16; 32]; 64],
    ) {
        let w_c0 = (col as u32) << 16;
        let w_c1 = ((col + 8) as u32) << 16;
        let w_c2 = ((col + 16) as u32) << 16;
        let w_c3 = ((col + 24) as u32) << 16;

        for (pair_idx, rows2) in tile.chunks_exact_mut(2).enumerate() {
            let r0 = (r_base + pair_idx * 2) as u32;
            let r1 = r0 + 1;
            let mut blocks = encrypt_8_avx(
                rk,
                [
                    _mm_cvtsi32_si128((w_c0 | r0) as i32),
                    _mm_cvtsi32_si128((w_c1 | r0) as i32),
                    _mm_cvtsi32_si128((w_c2 | r0) as i32),
                    _mm_cvtsi32_si128((w_c3 | r0) as i32),
                    _mm_cvtsi32_si128((w_c0 | r1) as i32),
                    _mm_cvtsi32_si128((w_c1 | r1) as i32),
                    _mm_cvtsi32_si128((w_c2 | r1) as i32),
                    _mm_cvtsi32_si128((w_c3 | r1) as i32),
                ],
            );
            if P::Q_MASK != u16::MAX {
                let q_mask = _mm_set1_epi16(P::Q_MASK as i16);
                for b in &mut blocks {
                    *b = _mm_and_si128(*b, q_mask);
                }
            }
            // SAFETY: each `rows2[i]` has 32 `u16`s (64 bytes = 4 x 16-byte stores).
            unsafe {
                let p0 = rows2[0].as_mut_ptr();
                _mm_storeu_si128(p0.cast::<__m128i>(), blocks[0]);
                _mm_storeu_si128(p0.add(8).cast::<__m128i>(), blocks[1]);
                _mm_storeu_si128(p0.add(16).cast::<__m128i>(), blocks[2]);
                _mm_storeu_si128(p0.add(24).cast::<__m128i>(), blocks[3]);

                let p1 = rows2[1].as_mut_ptr();
                _mm_storeu_si128(p1.cast::<__m128i>(), blocks[4]);
                _mm_storeu_si128(p1.add(8).cast::<__m128i>(), blocks[5]);
                _mm_storeu_si128(p1.add(16).cast::<__m128i>(), blocks[6]);
                _mm_storeu_si128(p1.add(24).cast::<__m128i>(), blocks[7]);
            }
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn mul_add_half_4x32<const K_BASE: usize>(
        tile: &[[u16; 32]; 64],
        s_chunk: &[[u16; 8]; 64],
        acc_half: &mut [[u16; 32]; 4],
    ) {
        // SAFETY: every row in `acc_half` holds 32 `u16`s (two 32-byte AVX2 vectors).
        let (
            mut a0_lo,
            mut a0_hi,
            mut a1_lo,
            mut a1_hi,
            mut a2_lo,
            mut a2_hi,
            mut a3_lo,
            mut a3_hi,
        ) = unsafe {
            (
                _mm256_loadu_si256(acc_half[0].as_ptr().cast::<__m256i>()),
                _mm256_loadu_si256(acc_half[0].as_ptr().add(16).cast::<__m256i>()),
                _mm256_loadu_si256(acc_half[1].as_ptr().cast::<__m256i>()),
                _mm256_loadu_si256(acc_half[1].as_ptr().add(16).cast::<__m256i>()),
                _mm256_loadu_si256(acc_half[2].as_ptr().cast::<__m256i>()),
                _mm256_loadu_si256(acc_half[2].as_ptr().add(16).cast::<__m256i>()),
                _mm256_loadu_si256(acc_half[3].as_ptr().cast::<__m256i>()),
                _mm256_loadu_si256(acc_half[3].as_ptr().add(16).cast::<__m256i>()),
            )
        };

        for (a_row, sr) in tile.iter().zip(s_chunk.iter()) {
            // SAFETY: `a_row` holds 32 `u16`s (two 32-byte AVX2 vectors).
            let (x_lo, x_hi) = unsafe {
                (
                    _mm256_loadu_si256(a_row.as_ptr().cast::<__m256i>()),
                    _mm256_loadu_si256(a_row.as_ptr().add(16).cast::<__m256i>()),
                )
            };
            let m0 = _mm256_set1_epi16(sr[K_BASE] as i16);
            a0_lo = _mm256_add_epi16(a0_lo, _mm256_mullo_epi16(x_lo, m0));
            a0_hi = _mm256_add_epi16(a0_hi, _mm256_mullo_epi16(x_hi, m0));

            let m1 = _mm256_set1_epi16(sr[K_BASE + 1] as i16);
            a1_lo = _mm256_add_epi16(a1_lo, _mm256_mullo_epi16(x_lo, m1));
            a1_hi = _mm256_add_epi16(a1_hi, _mm256_mullo_epi16(x_hi, m1));

            let m2 = _mm256_set1_epi16(sr[K_BASE + 2] as i16);
            a2_lo = _mm256_add_epi16(a2_lo, _mm256_mullo_epi16(x_lo, m2));
            a2_hi = _mm256_add_epi16(a2_hi, _mm256_mullo_epi16(x_hi, m2));

            let m3 = _mm256_set1_epi16(sr[K_BASE + 3] as i16);
            a3_lo = _mm256_add_epi16(a3_lo, _mm256_mullo_epi16(x_lo, m3));
            a3_hi = _mm256_add_epi16(a3_hi, _mm256_mullo_epi16(x_hi, m3));
        }

        // SAFETY: every row in `acc_half` holds 32 `u16`s (two 32-byte AVX2 vectors).
        unsafe {
            _mm256_storeu_si256(acc_half[0].as_mut_ptr().cast::<__m256i>(), a0_lo);
            _mm256_storeu_si256(acc_half[0].as_mut_ptr().add(16).cast::<__m256i>(), a0_hi);
            _mm256_storeu_si256(acc_half[1].as_mut_ptr().cast::<__m256i>(), a1_lo);
            _mm256_storeu_si256(acc_half[1].as_mut_ptr().add(16).cast::<__m256i>(), a1_hi);
            _mm256_storeu_si256(acc_half[2].as_mut_ptr().cast::<__m256i>(), a2_lo);
            _mm256_storeu_si256(acc_half[2].as_mut_ptr().add(16).cast::<__m256i>(), a2_hi);
            _mm256_storeu_si256(acc_half[3].as_mut_ptr().cast::<__m256i>(), a3_lo);
            _mm256_storeu_si256(acc_half[3].as_mut_ptr().add(16).cast::<__m256i>(), a3_hi);
        }
    }

    /// Multiplies one L1d-resident 64x32 tile of `A` by secret rows `s_chunk` into 8x32
    /// accumulators with 2x4 register blocking (13 YMM registers, zero spills, halved broadcasts).
    #[inline(never)]
    #[target_feature(enable = "avx2")]
    fn mul_add_tile_8x32(
        tile: &[[u16; 32]; 64],
        s_chunk: &[[u16; 8]; 64],
        acc: &mut [[u16; 32]; 8],
    ) {
        let (lo_half, hi_half) = acc.split_at_mut(4);
        let lo_half: &mut [[u16; 32]; 4] = lo_half.try_into().expect("4 rows");
        let hi_half: &mut [[u16; 32]; 4] = hi_half.try_into().expect("4 rows");
        mul_add_half_4x32::<0>(tile, s_chunk, lo_half);
        mul_add_half_4x32::<4>(tile, s_chunk, hi_half);
    }

    /// Transposes secret `s` (`8 x N`) into `N x 8` inside a `Zeroizing` buffer so every
    /// row's 8 secret multipliers sit contiguously and are wiped before freeing.
    #[inline(never)]
    fn transpose_s<P: Params>(s: &[u16]) -> Zeroizing<Vec<[u16; 8]>> {
        let mut s_t = Zeroizing::new(vec![[0u16; 8]; P::N]);
        for r in 0..P::N {
            s_t[r] = [
                s[r],
                s[P::N + r],
                s[2 * P::N + r],
                s[3 * P::N + r],
                s[4 * P::N + r],
                s[5 * P::N + r],
                s[6 * P::N + r],
                s[7 * P::N + r],
            ];
        }
        s_t
    }

    /// L1-tiled constant-time `out = s * A + e`: expands 64x32 tiles of public matrix `A`
    /// with 8-way pipelined VEX AES-NI into a 4 KB stack tile and accumulates into 8x32
    /// AVX2 register blocks (zero secret-dependent branch or index; `A` never leaves L1d).
    #[target_feature(enable = "aes,avx2")]
    pub(super) unsafe fn fused_expand_and_mul_sa_plus_e_avx2<P: Params>(
        key: &[u8; 16],
        s: &[u16],
        e: &[u16],
        out: &mut [u16],
    ) {
        assert_eq!(P::N_BAR, 8);
        assert_eq!(P::STRIPE_STEP, 8);
        assert_eq!(P::N % 64, 0);
        assert_eq!(s.len(), 8 * P::N);
        assert_eq!(e.len(), 8 * P::N);
        assert_eq!(out.len(), 8 * P::N);

        // SAFETY: caller confirmed AES-NI and AVX2 support on this CPU.
        let rk = unsafe { expand_key(key) };
        let s_t = transpose_s::<P>(s);
        let mut a_tile = [[0u16; 32]; 64];
        let mut acc_tile = Zeroizing::new([[0u16; 32]; 8]);

        for col in (0..P::N).step_by(32) {
            for (k, acc_row) in acc_tile.iter_mut().enumerate() {
                acc_row.copy_from_slice(&e[k * P::N + col..k * P::N + col + 32]);
            }

            for (tile_r, s_chunk) in s_t.chunks_exact(64).enumerate() {
                let s_arr: &[[u16; 8]; 64] = s_chunk.try_into().expect("64-row chunk");
                expand_tile_64x32::<P>(&rk, tile_r * 64, col, &mut a_tile);
                mul_add_tile_8x32(&a_tile, s_arr, &mut acc_tile);
            }

            for (k, acc_row) in acc_tile.iter().enumerate() {
                out[k * P::N + col..k * P::N + col + 32].copy_from_slice(acc_row);
            }
        }
    }
}
#[cfg(any(
    feature = "efrodo640shake",
    feature = "frodo640shake",
    feature = "efrodo976shake",
    feature = "frodo976shake",
    feature = "efrodo1344shake",
    feature = "frodo1344shake",
))]
/// Generate matrix A using SHAKE-128
///
/// See Algorithm 8 in the [spec](https://frodokem.org/files/FrodoKEM-specification-20190215.pdf)
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct FrodoShake<P: Params>(pub PhantomData<P>);

#[cfg(any(
    feature = "efrodo640shake",
    feature = "frodo640shake",
    feature = "efrodo976shake",
    feature = "frodo976shake",
    feature = "efrodo1344shake",
    feature = "frodo1344shake",
))]
/// Prepared SHAKE-128 state for `FrodoShake`.
#[derive(Debug)]
pub struct FrodoShakeRowState {
    seed_separated: Vec<u8>,
    row_bytes: Vec<u8>,
    shake: sha3::Shake128,
}

#[cfg(any(
    feature = "efrodo640shake",
    feature = "frodo640shake",
    feature = "efrodo976shake",
    feature = "frodo976shake",
    feature = "efrodo1344shake",
    feature = "frodo1344shake",
))]
impl<P: Params> Expanded for FrodoShake<P> {
    const METHOD: &'static str = "SHAKE";
    type RowState = FrodoShakeRowState;

    fn prepare_rows(&self, seed_a: &[u8]) -> Self::RowState {
        debug_assert_eq!(seed_a.len(), P::BYTES_SEED_A);

        let mut seed_separated = vec![0u8; P::TWO_PLUS_BYTES_SEED_A];
        seed_separated[2..].copy_from_slice(seed_a);
        FrodoShakeRowState {
            seed_separated,
            row_bytes: vec![0u8; P::TWO_N],
            shake: sha3::Shake128::default(),
        }
    }

    fn expand_rows_with(&self, state: &mut Self::RowState, first: usize, rows: &mut [u16]) {
        use sha3::digest::{ExtendableOutputReset, Update};

        debug_assert_eq!(rows.len() % P::N, 0);

        for (r, row) in rows.chunks_exact_mut(P::N).enumerate() {
            state.seed_separated[0..2].copy_from_slice(&((first + r) as u16).to_le_bytes());
            state.shake.update(&state.seed_separated);
            state.shake.finalize_xof_reset_into(&mut state.row_bytes);
            for (x, y) in row.iter_mut().zip(state.row_bytes.chunks_exact(2)) {
                *x = u16::from_le_bytes([y[0], y[1]]) & P::Q_MASK;
            }
        }
    }
}

/// Generate sample noise using a CDF
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct FrodoCdfSample<P: Params>(pub PhantomData<P>);

impl<P: Params> Sample for FrodoCdfSample<P> {
    fn sample(&self, s: &mut [u16]) {
        for s_i in s.iter_mut() {
            let mut sample = 0u16;
            let prnd = *s_i >> 1; // Drop the least significant bit
            let sign = *s_i & 1; // Get the least significant bit

            for cdf in P::CDF_TABLE {
                sample = sample.wrapping_add(cdf.wrapping_sub(prnd) >> 15);
            }

            *s_i = (sign.wrapping_neg() ^ sample).wrapping_add(sign);
        }
    }
}
