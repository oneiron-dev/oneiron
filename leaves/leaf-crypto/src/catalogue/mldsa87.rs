//! The two compiled-in ML-DSA-87 (FIPS 204) providers in the catalogue:
//! - First provider: `ml-dsa` 0.1.2 (pure Rust).
//! - Second provider (default): vendored note 3 C + assembly (`fastpq`, commit
//!   `a9d52cd52f439085d5bcb306a8c318cd258878e9`), compiled with four targets only
//!   (`zen`, `avx2`, `apple`, `portable`).
//!
//! At startup (or when switched via Setting), the serving provider runs its known-answer
//! self-tests and names the target that serves; on a KAT failure of the second provider,
//! the first provider serves and the failure is told by name.

use std::alloc::{Layout, alloc_zeroed, dealloc, handle_alloc_error};
use std::cell::Cell;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use ml_dsa::{B32, EncodedVerifyingKey, ExpandedSigningKey, MlDsa87, Signature, VerifyingKey};
use sha3::{Digest, Sha3_256};
use zeroize::{Zeroize, Zeroizing};

use crate::error::{Error, Result};

/// Exact byte length of an ML-DSA-87 public key (FIPS 204, Table 2).
pub const MLDSA87_PUBLIC_KEY_LEN: usize = 2_592;
/// Exact byte length of an ML-DSA-87 expanded secret key (FIPS 204, Table 2).
pub const MLDSA87_SECRET_KEY_LEN: usize = 4_896;
/// Exact byte length of an ML-DSA-87 signature (FIPS 204, Table 2).
pub const MLDSA87_SIGNATURE_LEN: usize = 4_627;

/// Exact byte size of `fastpq_mldsa87_signer` (verified by `_Static_assert` in `api_4target.c`).
const FASTPQ_SIGNER_LEN: usize = 83_264;
/// Exact byte size of `fastpq_mldsa87_verifier` (verified by `_Static_assert` in `api_4target.c`).
const FASTPQ_VERIFIER_LEN: usize = 70_784;
/// Required alignment of prepared fastpq keys.
const FASTPQ_ALIGN: usize = 64;
/// Seal tag bit written into the first `u32` of a prepared key by `api_4target.c`.
const FASTPQ_MADE: u32 = 0x8000_0000;

/// Target name reported when the first provider (`ml-dsa` 0.1.2) serves.
pub const MLDSA87_FIRST_PROVIDER_TARGET: &str = "ml-dsa-0.1.2";

/// Excluded upstream targets that MUST NOT be compiled into the four-target build.
pub const FASTPQ_EXCLUDED_TARGETS: [(&str, u32); 5] = [
    ("avx512y", 2),
    ("avx512", 3),
    ("neon", 4),
    ("sha3", 5),
    ("v2", 8),
];

/// LAMPS ML-DSA-87 seed (`00 01 .. 1f`, matching `tests/vectors/kat.json::mldsa87_keygen_lamps`).
const KAT_SEED: [u8; 32] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
    0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f,
];
/// SHA3-256 of the LAMPS ML-DSA-87 public key for `KAT_SEED`.
const KAT_PK_SHA3_256: [u8; 32] = [
    0xe6, 0xcf, 0x50, 0xa9, 0xc2, 0xfa, 0x52, 0x34, 0xf5, 0x99, 0x49, 0xff, 0x61, 0xf8, 0x16, 0x1d,
    0xb4, 0xd6, 0x29, 0x53, 0x21, 0x27, 0xf4, 0xae, 0xfa, 0x8b, 0xb1, 0x08, 0x11, 0xec, 0xfb, 0x1e,
];
const KAT_MSG: &[u8] = b"oneiron-mldsa87-startup-kat";
const KAT_RND: [u8; 32] = [0u8; 32];

unsafe extern "C" {
    fn fastpq_cpu() -> u32;
    fn fastpq_target_supported(target: u32) -> i32;
    fn fastpq_target_compiled(target: u32) -> i32;
    fn fastpq_mldsa87_keygen(cpu: u32, pk: *mut u8, sk: *mut u8, seed: *const u8) -> i32;
    fn fastpq_mldsa87_sign(
        cpu: u32,
        sig: *mut u8,
        sk: *const u8,
        message: *const u8,
        len: usize,
        context: *const u8,
        context_len: usize,
        rnd: *const u8,
    ) -> i32;
    fn fastpq_mldsa87_verify(
        cpu: u32,
        pk: *const u8,
        sig: *const u8,
        message: *const u8,
        len: usize,
        context: *const u8,
        context_len: usize,
    ) -> i32;
    fn fastpq_mldsa87_keygen_prepared(cpu: u32, pk: *mut u8, key: *mut u8, seed: *const u8) -> i32;
    fn fastpq_mldsa87_sign_prepared(
        sig: *mut u8,
        key: *const u8,
        message: *const u8,
        len: usize,
        context: *const u8,
        context_len: usize,
        rnd: *const u8,
    ) -> i32;
    fn fastpq_mldsa87_prepare_pk(cpu: u32, key: *mut u8, pk: *const u8) -> i32;
    fn fastpq_mldsa87_verify_prepared(
        key: *const u8,
        sig: *const u8,
        message: *const u8,
        len: usize,
        context: *const u8,
        context_len: usize,
    ) -> i32;
}

/// 64-byte-aligned heap buffer that zeroizes every byte before deallocation.
pub(crate) struct AlignedBuf<const N: usize> {
    ptr: NonNull<u8>,
}

// SAFETY: `AlignedBuf` owns an exclusive heap allocation with no interior mutability or thread-local state.
unsafe impl<const N: usize> Send for AlignedBuf<N> {}
// SAFETY: Shared references to `AlignedBuf` expose only immutable bytes (matching `fastpq.h`: prepared keys
// contain no pointers and may be shared between threads).
unsafe impl<const N: usize> Sync for AlignedBuf<N> {}

impl<const N: usize> AlignedBuf<N> {
    fn layout() -> Layout {
        Layout::from_size_align(N, FASTPQ_ALIGN).expect("valid 64-byte aligned layout")
    }

    pub(crate) fn new_zeroed() -> Self {
        let layout = Self::layout();
        // SAFETY: `N > 0` and alignment is 64 (power of two).
        let raw = unsafe { alloc_zeroed(layout) };
        let Some(ptr) = NonNull::new(raw) else {
            handle_alloc_error(layout);
        };
        Self { ptr }
    }

    pub(crate) fn as_ptr(&self) -> *const u8 {
        self.ptr.as_ptr()
    }

    pub(crate) fn as_mut_ptr(&mut self) -> *mut u8 {
        self.ptr.as_ptr()
    }

    fn as_bytes(&self) -> &[u8] {
        // SAFETY: `self.ptr` points to `N` initialized bytes owned exclusively by `self`.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), N) }
    }

    fn as_bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: `self.ptr` points to `N` initialized bytes owned exclusively by `self`.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), N) }
    }
}

impl<const N: usize> Drop for AlignedBuf<N> {
    fn drop(&mut self) {
        self.as_bytes_mut().zeroize();
        // SAFETY: `self.ptr` was allocated with `Self::layout()` and is freed once here.
        unsafe { dealloc(self.ptr.as_ptr(), Self::layout()) };
    }
}

/// Prepared ML-DSA-87 signing key held by the second provider (`fastpq`): keeps the expanded
/// matrix on the heap (64-byte aligned, wiped on drop) alongside its 2,592-byte public key.
pub(crate) struct FastPqSigningKey {
    pk: [u8; MLDSA87_PUBLIC_KEY_LEN],
    signer: AlignedBuf<FASTPQ_SIGNER_LEN>,
}

impl FastPqSigningKey {
    pub(crate) fn from_seed(seed: &[u8; 32]) -> Result<Self> {
        Self::from_seed_cpu(cached_cpu(), seed)
    }

    pub(crate) fn from_seed_cpu(cpu: u32, seed: &[u8; 32]) -> Result<Self> {
        let mut pk = [0u8; MLDSA87_PUBLIC_KEY_LEN];
        let mut signer = AlignedBuf::<FASTPQ_SIGNER_LEN>::new_zeroed();
        // SAFETY: `pk` is 2,592 bytes, `signer` is 64-byte aligned and `FASTPQ_SIGNER_LEN` bytes,
        // `seed` is 32 bytes, none overlap.
        let ok = unsafe {
            fastpq_mldsa87_keygen_prepared(cpu, pk.as_mut_ptr(), signer.as_mut_ptr(), seed.as_ptr())
        };
        if ok == 1 {
            Ok(Self { pk, signer })
        } else {
            Err(Error::Primitive("fastpq ml-dsa-87 keygen"))
        }
    }

    pub(crate) fn pk(&self) -> &[u8; MLDSA87_PUBLIC_KEY_LEN] {
        &self.pk
    }

    pub(crate) fn sign_into(
        &self,
        message: &[u8],
        context: &[u8],
        rnd: &[u8; 32],
        sig: &mut [u8],
    ) -> Result<()> {
        if context.len() > 255 || sig.len() != MLDSA87_SIGNATURE_LEN {
            return Err(Error::Primitive("fastpq ml-dsa-87 sign argument"));
        }
        let msg_ptr = if message.is_empty() {
            ptr::null()
        } else {
            message.as_ptr()
        };
        let ctx_ptr = if context.is_empty() {
            ptr::null()
        } else {
            context.as_ptr()
        };
        // SAFETY: `sig` is 4,627 bytes, `self.signer` is a valid prepared signer, `rnd` is 32 bytes,
        // and `msg_ptr`/`ctx_ptr` are valid for `message.len()`/`context.len()` (or null when 0).
        let ok = unsafe {
            fastpq_mldsa87_sign_prepared(
                sig.as_mut_ptr(),
                self.signer.as_ptr(),
                msg_ptr,
                message.len(),
                ctx_ptr,
                context.len(),
                rnd.as_ptr(),
            )
        };
        if ok == 1 {
            Ok(())
        } else {
            Err(Error::Primitive("fastpq ml-dsa-87 sign"))
        }
    }

    pub(crate) fn sign(
        &self,
        message: &[u8],
        context: &[u8],
        rnd: &[u8; 32],
    ) -> Result<[u8; MLDSA87_SIGNATURE_LEN]> {
        let mut sig = [0u8; MLDSA87_SIGNATURE_LEN];
        self.sign_into(message, context, rnd, &mut sig)?;
        Ok(sig)
    }

    pub(crate) fn sign_to_vec(
        &self,
        message: &[u8],
        context: &[u8],
        rnd: &[u8; 32],
    ) -> Result<Vec<u8>> {
        let mut sig = vec![0u8; MLDSA87_SIGNATURE_LEN];
        self.sign_into(message, context, rnd, &mut sig)?;
        Ok(sig)
    }
}

/// Closed identifier of the two ML-DSA-87 providers compiled into the catalogue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MlDsa87ProviderId {
    /// First provider: pure-Rust `ml-dsa` 0.1.2.
    RustCrypto = 0,
    /// Second provider: vendored note 3 C + assembly (4 targets only).
    FastPq = 1,
}

impl MlDsa87ProviderId {
    /// The default provider: the second provider (`fastpq`).
    pub const DEFAULT: Self = Self::FastPq;
    /// Both compiled-in providers, in catalogue order.
    pub const ALL: [Self; 2] = [Self::RustCrypto, Self::FastPq];

    /// Canonical Setting name of this provider.
    pub const fn name(self) -> &'static str {
        match self {
            Self::RustCrypto => "ml-dsa",
            Self::FastPq => "fastpq",
        }
    }

    /// Parses a Setting text value; returns `None` for any unknown name.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "fastpq" => Some(Self::FastPq),
            "ml-dsa" => Some(Self::RustCrypto),
            _ => None,
        }
    }
}

/// Closed enum of the four targets compiled into the second provider (`fastpq`).
/// All other upstream targets (`avx512`, `avx512y`, `neon`, `sha3`, `v2`) are omitted from the build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FastPqTarget {
    Portable,
    Avx2,
    Zen,
    Apple,
}

impl FastPqTarget {
    /// All four compiled targets.
    pub const ALL: [Self; 4] = [Self::Portable, Self::Avx2, Self::Zen, Self::Apple];

    /// Human-readable target name reported at startup.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Portable => "portable",
            Self::Avx2 => "avx2",
            Self::Zen => "zen",
            Self::Apple => "apple",
        }
    }

    /// Upstream `fastpq.h` enum value for this target.
    pub const fn cpu_id(self) -> u32 {
        match self {
            Self::Portable => 0,
            Self::Avx2 => 1,
            Self::Apple => 6,
            Self::Zen => 7,
        }
    }

    /// Target detected for the current processor by the four-target `fastpq_cpu()`.
    pub fn detected() -> Self {
        match cached_cpu() & 255 {
            7 => Self::Zen,
            1 => Self::Avx2,
            6 => Self::Apple,
            _ => Self::Portable,
        }
    }

    /// Whether the current processor can safely execute this target.
    pub fn is_supported_here(self) -> bool {
        // SAFETY: `fastpq_target_supported` reads processor capabilities with no pointers.
        unsafe { fastpq_target_supported(self.cpu_id()) != 0 }
    }

    /// Whether this target is compiled into the current architecture's binary.
    pub fn is_compiled(self) -> bool {
        // SAFETY: pure query over compile-time macros.
        unsafe { fastpq_target_compiled(self.cpu_id()) != 0 }
    }
}

/// Outcome of selecting and self-testing the ML-DSA-87 provider (at startup or on a live Setting change).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MlDsa87ProviderStatus {
    /// Provider requested by the Setting (default: `FastPq`).
    pub requested: MlDsa87ProviderId,
    /// Provider actually serving after known-answer self-tests.
    pub serving: MlDsa87ProviderId,
    /// Target name serving ML-DSA-87 (`"zen"`, `"avx2"`, `"apple"`, `"portable"`, or `"ml-dsa-0.1.2"`).
    pub target: &'static str,
    /// Set when the requested second provider failed its KAT and fell back to the first provider,
    /// naming the provider, target, and failure.
    pub fallback_reason: Option<String>,
}

impl MlDsa87ProviderStatus {
    /// One-line startup / switch summary naming provider, target, and any fallback failure.
    pub fn summary(&self) -> String {
        match &self.fallback_reason {
            Some(reason) => format!(
                "ml-dsa-87 provider={} target={} fallback={reason}",
                self.serving.name(),
                self.target
            ),
            None => format!(
                "ml-dsa-87 provider={} target={}",
                self.serving.name(),
                self.target
            ),
        }
    }
}

/// One ML-DSA-87 provider entry in the catalogue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MlDsa87ProviderEntry {
    pub id: MlDsa87ProviderId,
    pub name: &'static str,
}

static MLDSA87_PROVIDERS: [MlDsa87ProviderEntry; 2] = [
    MlDsa87ProviderEntry {
        id: MlDsa87ProviderId::RustCrypto,
        name: "ml-dsa",
    },
    MlDsa87ProviderEntry {
        id: MlDsa87ProviderId::FastPq,
        name: "fastpq",
    },
];

/// Both ML-DSA-87 providers in the catalogue (first provider: `ml-dsa` 0.1.2; second provider: `fastpq`).
pub fn mldsa87_providers() -> &'static [MlDsa87ProviderEntry] {
    &MLDSA87_PROVIDERS
}

/// Looks up one ML-DSA-87 provider entry in the catalogue.
pub fn mldsa87_provider(id: MlDsa87ProviderId) -> &'static MlDsa87ProviderEntry {
    match id {
        MlDsa87ProviderId::RustCrypto => &MLDSA87_PROVIDERS[0],
        MlDsa87ProviderId::FastPq => &MLDSA87_PROVIDERS[1],
    }
}

impl MlDsa87ProviderEntry {
    /// Names the target that serves when this provider is active.
    pub fn serving_target(&self) -> &'static str {
        match self.id {
            MlDsa87ProviderId::RustCrypto => MLDSA87_FIRST_PROVIDER_TARGET,
            MlDsa87ProviderId::FastPq => FastPqTarget::detected().name(),
        }
    }

    /// Runs this provider's known-answer self-test (key generation, deterministic signing,
    /// verification, and invalid-signature refusal).
    pub fn self_test(&self) -> Result<()> {
        match self.id {
            MlDsa87ProviderId::RustCrypto => self_test_rustcrypto(),
            MlDsa87ProviderId::FastPq => self_test_fastpq(cached_cpu()),
        }
    }

    /// Key generation from a 32-byte seed (`xi`), returning encoded `(pk, sk)`.
    pub fn keygen_from_seed(
        &self,
        seed: &[u8; 32],
    ) -> Result<(
        [u8; MLDSA87_PUBLIC_KEY_LEN],
        Zeroizing<[u8; MLDSA87_SECRET_KEY_LEN]>,
    )> {
        match self.id {
            MlDsa87ProviderId::RustCrypto => {
                let xi = Zeroizing::new(B32::from(*seed));
                let sk = ExpandedSigningKey::<MlDsa87>::from_seed(&xi);
                let mut pk = [0u8; MLDSA87_PUBLIC_KEY_LEN];
                pk.copy_from_slice(sk.verifying_key().encode().as_slice());
                let mut sk_bytes = Zeroizing::new([0u8; MLDSA87_SECRET_KEY_LEN]);
                #[expect(
                    deprecated,
                    reason = "cross-provider byte-equality check uses expanded key form"
                )]
                let expanded = sk.to_expanded();
                sk_bytes.copy_from_slice(expanded.as_slice());
                Ok((pk, sk_bytes))
            }
            MlDsa87ProviderId::FastPq => fastpq_keygen_cpu(cached_cpu(), seed),
        }
    }

    /// Signs `message` with `context` and explicit 32-byte `rnd` using an encoded secret key.
    pub fn sign_with_sk(
        &self,
        sk: &[u8; MLDSA87_SECRET_KEY_LEN],
        message: &[u8],
        context: &[u8],
        rnd: &[u8; 32],
    ) -> Result<[u8; MLDSA87_SIGNATURE_LEN]> {
        if context.len() > 255 {
            return Err(Error::Primitive("ml-dsa-87 context too long"));
        }
        match self.id {
            MlDsa87ProviderId::RustCrypto => {
                let encoded = ml_dsa::ExpandedSigningKeyBytes::<MlDsa87>::try_from(sk.as_slice())
                    .map_err(|_| Error::Primitive("ml-dsa-87 sk length"))?;
                #[expect(
                    deprecated,
                    reason = "cross-provider signing check uses expanded key form"
                )]
                let expanded = ExpandedSigningKey::<MlDsa87>::from_expanded(&encoded);
                let prefix = [0u8, context.len() as u8];
                let rnd_b32 = B32::from(*rnd);
                let sig = expanded.sign_internal(&[&prefix, context, message], &rnd_b32);
                let mut out = [0u8; MLDSA87_SIGNATURE_LEN];
                out.copy_from_slice(sig.encode().as_slice());
                Ok(out)
            }
            MlDsa87ProviderId::FastPq => fastpq_sign_cpu(cached_cpu(), sk, message, context, rnd),
        }
    }

    /// Verifies `signature` over `(message, context)` against an encoded 2,592-byte `pk`.
    pub fn verify(
        &self,
        pk: &[u8; MLDSA87_PUBLIC_KEY_LEN],
        message: &[u8],
        context: &[u8],
        signature: &[u8],
    ) -> bool {
        if context.len() > 255 || signature.len() != MLDSA87_SIGNATURE_LEN {
            return false;
        }
        match self.id {
            MlDsa87ProviderId::RustCrypto => rustcrypto_verify(pk, message, context, signature),
            MlDsa87ProviderId::FastPq => {
                fastpq_verify_cpu(cached_cpu(), pk, message, context, signature)
            }
        }
    }
}

pub(crate) fn rustcrypto_verify(
    pk: &[u8; MLDSA87_PUBLIC_KEY_LEN],
    message: &[u8],
    context: &[u8],
    signature: &[u8],
) -> bool {
    let Ok(encoded) = EncodedVerifyingKey::<MlDsa87>::try_from(pk.as_slice()) else {
        return false;
    };
    let vk = VerifyingKey::<MlDsa87>::decode(&encoded);
    Signature::<MlDsa87>::try_from(signature)
        .is_ok_and(|sig| vk.verify_with_context(message, context, &sig))
}

pub(crate) fn fastpq_verify_active(
    pk: &[u8; MLDSA87_PUBLIC_KEY_LEN],
    message: &[u8],
    context: &[u8],
    signature: &[u8],
) -> bool {
    fastpq_verify_cpu(cached_cpu(), pk, message, context, signature)
}

fn cached_cpu() -> u32 {
    static CPU: OnceLock<u32> = OnceLock::new();
    // SAFETY: `fastpq_cpu` reads CPU features without side effects or pointer dereferences.
    *CPU.get_or_init(|| unsafe { fastpq_cpu() })
}

fn cpu_with_target(target_id: u32) -> u32 {
    (cached_cpu() & !255u32) | (target_id & 255u32)
}

fn fastpq_keygen_cpu(
    cpu: u32,
    seed: &[u8; 32],
) -> Result<(
    [u8; MLDSA87_PUBLIC_KEY_LEN],
    Zeroizing<[u8; MLDSA87_SECRET_KEY_LEN]>,
)> {
    let mut pk = [0u8; MLDSA87_PUBLIC_KEY_LEN];
    let mut sk = Zeroizing::new([0u8; MLDSA87_SECRET_KEY_LEN]);
    // SAFETY: disjoint arrays of exact FIPS 204 sizes.
    let ok = unsafe { fastpq_mldsa87_keygen(cpu, pk.as_mut_ptr(), sk.as_mut_ptr(), seed.as_ptr()) };
    if ok == 1 {
        Ok((pk, sk))
    } else {
        Err(Error::Primitive("fastpq ml-dsa-87 keygen"))
    }
}

fn fastpq_sign_cpu(
    cpu: u32,
    sk: &[u8; MLDSA87_SECRET_KEY_LEN],
    message: &[u8],
    context: &[u8],
    rnd: &[u8; 32],
) -> Result<[u8; MLDSA87_SIGNATURE_LEN]> {
    if context.len() > 255 {
        return Err(Error::Primitive("fastpq ml-dsa-87 context too long"));
    }
    let mut sig = [0u8; MLDSA87_SIGNATURE_LEN];
    let msg_ptr = if message.is_empty() {
        ptr::null()
    } else {
        message.as_ptr()
    };
    let ctx_ptr = if context.is_empty() {
        ptr::null()
    } else {
        context.as_ptr()
    };
    // SAFETY: disjoint arrays of exact FIPS 204 sizes; empty slices pass null with len 0.
    let ok = unsafe {
        fastpq_mldsa87_sign(
            cpu,
            sig.as_mut_ptr(),
            sk.as_ptr(),
            msg_ptr,
            message.len(),
            ctx_ptr,
            context.len(),
            rnd.as_ptr(),
        )
    };
    if ok == 1 {
        Ok(sig)
    } else {
        Err(Error::Primitive("fastpq ml-dsa-87 sign"))
    }
}

fn fastpq_verify_cpu(
    cpu: u32,
    pk: &[u8; MLDSA87_PUBLIC_KEY_LEN],
    message: &[u8],
    context: &[u8],
    signature: &[u8],
) -> bool {
    if context.len() > 255 || signature.len() != MLDSA87_SIGNATURE_LEN {
        return false;
    }
    let msg_ptr = if message.is_empty() {
        ptr::null()
    } else {
        message.as_ptr()
    };
    let ctx_ptr = if context.is_empty() {
        ptr::null()
    } else {
        context.as_ptr()
    };
    // SAFETY: `pk` is 2,592 bytes, `signature` is 4,627 bytes, `msg_ptr`/`ctx_ptr` are valid or null for len 0.
    unsafe {
        fastpq_mldsa87_verify(
            cpu,
            pk.as_ptr(),
            signature.as_ptr(),
            msg_ptr,
            message.len(),
            ctx_ptr,
            context.len(),
        ) == 1
    }
}

/// Forces `target` on `fastpq_mldsa87_keygen` (preserving processor flags such as `FASTPQ_DIT`/`FASTPQ_SB`).
/// Caller must check `target.is_supported_here()` first.
pub fn fastpq_keygen_for_target(
    target: FastPqTarget,
    seed: &[u8; 32],
) -> Result<(
    [u8; MLDSA87_PUBLIC_KEY_LEN],
    Zeroizing<[u8; MLDSA87_SECRET_KEY_LEN]>,
)> {
    if !target.is_supported_here() {
        return Err(Error::Primitive(
            "fastpq target unsupported on this processor",
        ));
    }
    fastpq_keygen_cpu(cpu_with_target(target.cpu_id()), seed)
}

/// Forces `target` on `fastpq_mldsa87_sign` (preserving processor flags).
pub fn fastpq_sign_for_target(
    target: FastPqTarget,
    sk: &[u8; MLDSA87_SECRET_KEY_LEN],
    message: &[u8],
    context: &[u8],
    rnd: &[u8; 32],
) -> Result<[u8; MLDSA87_SIGNATURE_LEN]> {
    if !target.is_supported_here() {
        return Err(Error::Primitive(
            "fastpq target unsupported on this processor",
        ));
    }
    fastpq_sign_cpu(cpu_with_target(target.cpu_id()), sk, message, context, rnd)
}

/// Forces `target` on `fastpq_mldsa87_verify` (preserving processor flags).
pub fn fastpq_verify_for_target(
    target: FastPqTarget,
    pk: &[u8; MLDSA87_PUBLIC_KEY_LEN],
    message: &[u8],
    context: &[u8],
    signature: &[u8],
) -> bool {
    if !target.is_supported_here() {
        return false;
    }
    fastpq_verify_cpu(
        cpu_with_target(target.cpu_id()),
        pk,
        message,
        context,
        signature,
    )
}

/// Forces `target` through the prepared key path (`keygen_prepared`, `sign_prepared`, `prepare_pk`,
/// `verify_prepared`), returning `(pk, sig, verified)`.
pub fn fastpq_prepared_roundtrip_for_target(
    target: FastPqTarget,
    seed: &[u8; 32],
    message: &[u8],
    context: &[u8],
    rnd: &[u8; 32],
) -> Result<(
    [u8; MLDSA87_PUBLIC_KEY_LEN],
    [u8; MLDSA87_SIGNATURE_LEN],
    bool,
)> {
    if !target.is_supported_here() {
        return Err(Error::Primitive(
            "fastpq target unsupported on this processor",
        ));
    }
    let cpu = cpu_with_target(target.cpu_id());
    let key = FastPqSigningKey::from_seed_cpu(cpu, seed)?;
    let sig = key.sign(message, context, rnd)?;
    let mut verifier = AlignedBuf::<FASTPQ_VERIFIER_LEN>::new_zeroed();
    // SAFETY: `verifier` is 64-byte aligned and `FASTPQ_VERIFIER_LEN` bytes; `key.pk()` is 2,592 bytes.
    let prepared =
        unsafe { fastpq_mldsa87_prepare_pk(cpu, verifier.as_mut_ptr(), key.pk().as_ptr()) };
    if prepared != 1 {
        return Err(Error::Primitive("fastpq ml-dsa-87 prepare_pk"));
    }
    let msg_ptr = if message.is_empty() {
        ptr::null()
    } else {
        message.as_ptr()
    };
    let ctx_ptr = if context.is_empty() {
        ptr::null()
    } else {
        context.as_ptr()
    };
    // SAFETY: `verifier` was sealed by `prepare_pk`, `sig` is 4,627 bytes, slices match lengths.
    let ok = unsafe {
        fastpq_mldsa87_verify_prepared(
            verifier.as_ptr(),
            sig.as_ptr(),
            msg_ptr,
            message.len(),
            ctx_ptr,
            context.len(),
        ) == 1
    };
    Ok((*key.pk(), sig, ok))
}

/// Returns whether a raw `fastpq.h` target number is compiled into this build.
pub fn fastpq_raw_target_compiled(target_id: u32) -> bool {
    // SAFETY: pure query over compile-time macros.
    unsafe { fastpq_target_compiled(target_id) != 0 }
}

/// Returns whether a raw `fastpq.h` target number is supported on this processor.
pub fn fastpq_raw_target_supported(target_id: u32) -> bool {
    // SAFETY: reads processor feature bits without side effects.
    unsafe { fastpq_target_supported(target_id) != 0 }
}

/// Verifies how an omitted target id (`avx512`, `avx512y`, `neon`, `sha3`, `v2`) behaves:
/// 1. Direct `keygen`/`sign`/`verify` fall back to `FASTPQ_PORTABLE` and return `(pk, sig)`.
/// 2. `keygen_prepared`/`prepare_pk` seal the prepared key with `FASTPQ_PORTABLE` (`0`).
/// 3. A prepared signer/verifier whose tag is forged with `MADE | target_id` is refused (`0`).
pub fn fastpq_check_excluded_target(
    target_id: u32,
    seed: &[u8; 32],
    message: &[u8],
    rnd: &[u8; 32],
) -> Result<(
    [u8; MLDSA87_PUBLIC_KEY_LEN],
    [u8; MLDSA87_SIGNATURE_LEN],
    bool,
    bool,
)> {
    let cpu = cpu_with_target(target_id);
    let (pk, sk) = fastpq_keygen_cpu(cpu, seed)?;
    let sig = fastpq_sign_cpu(cpu, &sk, message, &[], rnd)?;
    if !fastpq_verify_cpu(cpu, &pk, message, &[], &sig) {
        return Err(Error::Primitive("excluded target portable fallback verify"));
    }

    let mut signer = FastPqSigningKey::from_seed_cpu(cpu, seed)?;
    let signer_tag = u32::from_ne_bytes(signer.signer.as_bytes()[..4].try_into().unwrap());
    let mut verifier = AlignedBuf::<FASTPQ_VERIFIER_LEN>::new_zeroed();
    // SAFETY: valid aligned verifier buffer and 2,592-byte pk.
    let ok_pk = unsafe { fastpq_mldsa87_prepare_pk(cpu, verifier.as_mut_ptr(), pk.as_ptr()) };
    let verifier_tag = u32::from_ne_bytes(verifier.as_bytes()[..4].try_into().unwrap());
    let stamped_portable = ok_pk == 1 && (signer_tag & 255) == 0 && (verifier_tag & 255) == 0;

    // Forge the tag low byte to the excluded target id: prepared sign and verify must refuse it.
    let forged = FASTPQ_MADE | (cpu & !255u32) | (target_id & 255u32);
    signer.signer.as_bytes_mut()[..4].copy_from_slice(&forged.to_ne_bytes());
    verifier.as_bytes_mut()[..4].copy_from_slice(&forged.to_ne_bytes());

    let signer_refused = signer.sign(message, &[], rnd).is_err();
    let msg_ptr = if message.is_empty() {
        ptr::null()
    } else {
        message.as_ptr()
    };
    // SAFETY: forged tag causes `api_4target.c` to return 0 before reading body.
    let verifier_refused = unsafe {
        fastpq_mldsa87_verify_prepared(
            verifier.as_ptr(),
            sig.as_ptr(),
            msg_ptr,
            message.len(),
            ptr::null(),
            0,
        ) == 0
    };
    Ok((
        pk,
        sig,
        stamped_portable,
        signer_refused && verifier_refused,
    ))
}

fn self_test_rustcrypto() -> Result<()> {
    RUSTCRYPTO_KAT_RUNS.fetch_add(1, Ordering::Release);
    let entry = mldsa87_provider(MlDsa87ProviderId::RustCrypto);
    let (pk, sk) = entry.keygen_from_seed(&KAT_SEED)?;
    let pk_digest: [u8; 32] = Sha3_256::digest(pk).into();
    if pk_digest != KAT_PK_SHA3_256 {
        return Err(Error::Primitive(
            "ml-dsa-87 rustcrypto kat public key mismatch",
        ));
    }
    let mut sig = entry.sign_with_sk(&sk, KAT_MSG, &[], &KAT_RND)?;
    if !entry.verify(&pk, KAT_MSG, &[], &sig) {
        return Err(Error::Primitive("ml-dsa-87 rustcrypto kat verify failed"));
    }
    sig[0] ^= 0x01;
    if entry.verify(&pk, KAT_MSG, &[], &sig) {
        return Err(Error::Primitive(
            "ml-dsa-87 rustcrypto kat accepted tampered sig",
        ));
    }
    Ok(())
}

fn self_test_fastpq(cpu: u32) -> Result<()> {
    FASTPQ_KAT_RUNS.fetch_add(1, Ordering::Release);
    let key = FastPqSigningKey::from_seed_cpu(cpu, &KAT_SEED)?;
    let pk_digest: [u8; 32] = Sha3_256::digest(key.pk()).into();
    if pk_digest != KAT_PK_SHA3_256 {
        return Err(Error::Primitive("ml-dsa-87 fastpq kat public key mismatch"));
    }
    let mut sig = key.sign(KAT_MSG, &[], &KAT_RND)?;
    if !fastpq_verify_cpu(cpu, key.pk(), KAT_MSG, &[], &sig) {
        return Err(Error::Primitive("ml-dsa-87 fastpq kat verify failed"));
    }
    if !rustcrypto_verify(key.pk(), KAT_MSG, &[], &sig) {
        return Err(Error::Primitive("ml-dsa-87 fastpq kat cross-verify failed"));
    }
    sig[0] ^= 0x01;
    if fastpq_verify_cpu(cpu, key.pk(), KAT_MSG, &[], &sig) {
        return Err(Error::Primitive(
            "ml-dsa-87 fastpq kat accepted tampered sig",
        ));
    }
    Ok(())
}

const PROVIDER_TAG_UNINITIALIZED: u8 = 0;
const PROVIDER_TAG_RUSTCRYPTO: u8 = 1;
const PROVIDER_TAG_FASTPQ: u8 = 2;

fn provider_to_tag(id: MlDsa87ProviderId) -> u8 {
    match id {
        MlDsa87ProviderId::RustCrypto => PROVIDER_TAG_RUSTCRYPTO,
        MlDsa87ProviderId::FastPq => PROVIDER_TAG_FASTPQ,
    }
}

fn tag_to_provider(tag: u8) -> Option<MlDsa87ProviderId> {
    match tag {
        PROVIDER_TAG_RUSTCRYPTO => Some(MlDsa87ProviderId::RustCrypto),
        PROVIDER_TAG_FASTPQ => Some(MlDsa87ProviderId::FastPq),
        _ => None,
    }
}

static ACTIVE_PROVIDER_TAG: AtomicU8 = AtomicU8::new(PROVIDER_TAG_UNINITIALIZED);
static GLOBAL_PROVIDER_STATE: Mutex<Option<MlDsa87ProviderStatus>> = Mutex::new(None);
static STARTUP_STATUS: OnceLock<MlDsa87ProviderStatus> = OnceLock::new();
static FASTPQ_KAT_ONCE: OnceLock<std::result::Result<(), String>> = OnceLock::new();
static RUSTCRYPTO_KAT_ONCE: OnceLock<std::result::Result<(), String>> = OnceLock::new();
static FASTPQ_KAT_RUNS: AtomicUsize = AtomicUsize::new(0);
static RUSTCRYPTO_KAT_RUNS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static SCOPED_PROVIDER: Cell<Option<MlDsa87ProviderId>> = const { Cell::new(None) };
    static LAST_SIGN_PROVIDER: Cell<Option<MlDsa87ProviderId>> = const { Cell::new(None) };
    static LAST_VERIFY_PROVIDER: Cell<Option<MlDsa87ProviderId>> = const { Cell::new(None) };
}

/// Returns `true` if `fastpq`'s C/assembly known-answer self-test has executed in this process.
pub fn fastpq_kat_has_run() -> bool {
    FASTPQ_KAT_RUNS.load(Ordering::Acquire) > 0
}

/// Returns `true` if `ml-dsa` 0.1.2's known-answer self-test has executed in this process.
pub fn rustcrypto_kat_has_run() -> bool {
    RUSTCRYPTO_KAT_RUNS.load(Ordering::Acquire) > 0
}

pub(crate) fn record_mldsa87_sign_provider(id: MlDsa87ProviderId) {
    LAST_SIGN_PROVIDER.with(|slot| slot.set(Some(id)));
}

/// Returns and clears the ML-DSA-87 provider that executed the most recent record signing on the
/// current thread (zero-contention thread-local probe).
pub fn take_last_mldsa87_sign_provider() -> Option<MlDsa87ProviderId> {
    LAST_SIGN_PROVIDER.with(|slot| slot.replace(None))
}

pub(crate) fn record_mldsa87_verify_provider(id: MlDsa87ProviderId) {
    LAST_VERIFY_PROVIDER.with(|slot| slot.set(Some(id)));
}

/// Returns and clears the ML-DSA-87 provider that executed the most recent record verification on
/// the current thread (zero-contention thread-local probe).
pub fn take_last_mldsa87_verify_provider() -> Option<MlDsa87ProviderId> {
    LAST_VERIFY_PROVIDER.with(|slot| slot.replace(None))
}

fn scoped_mldsa87_provider() -> Option<MlDsa87ProviderId> {
    SCOPED_PROVIDER.with(Cell::get)
}

/// Runs `f` with this thread's active ML-DSA-87 provider pinned to `provider`, without reading
/// or mutating process-global provider state. Restores the previous thread-local scope on return
/// or unwind (supports nesting).
pub fn with_mldsa87_provider<R>(provider: MlDsa87ProviderId, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<MlDsa87ProviderId>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SCOPED_PROVIDER.with(|slot| slot.set(self.0));
        }
    }
    let prev = SCOPED_PROVIDER.with(|slot| slot.replace(Some(provider)));
    let _restore = Restore(prev);
    f()
}

fn run_cached_kat(id: MlDsa87ProviderId) -> std::result::Result<(), String> {
    let slot = match id {
        MlDsa87ProviderId::FastPq => &FASTPQ_KAT_ONCE,
        MlDsa87ProviderId::RustCrypto => &RUSTCRYPTO_KAT_ONCE,
    };
    slot.get_or_init(|| mldsa87_provider(id).self_test().map_err(|e| e.to_string()))
        .clone()
}

/// Pure per-instance provider selection using a caller-supplied KAT check: runs ONLY the
/// requested provider's KAT (falling back to `RustCrypto` on `FastPq` KAT failure) and returns
/// the resulting status WITHOUT reading or mutating process-global provider state.
pub fn select_mldsa87_provider_with_kat(
    requested: MlDsa87ProviderId,
    mut run_kat: impl FnMut(MlDsa87ProviderId) -> std::result::Result<(), String>,
) -> MlDsa87ProviderStatus {
    match requested {
        MlDsa87ProviderId::FastPq => {
            let detected = FastPqTarget::detected().name();
            match run_kat(MlDsa87ProviderId::FastPq) {
                Ok(()) => MlDsa87ProviderStatus {
                    requested,
                    serving: MlDsa87ProviderId::FastPq,
                    target: detected,
                    fallback_reason: None,
                },
                Err(why) => {
                    let _ = run_cached_kat(MlDsa87ProviderId::RustCrypto);
                    MlDsa87ProviderStatus {
                        requested,
                        serving: MlDsa87ProviderId::RustCrypto,
                        target: MLDSA87_FIRST_PROVIDER_TARGET,
                        fallback_reason: Some(format!(
                            "fastpq ({detected}) known-answer self-test failed: {why}; serving {MLDSA87_FIRST_PROVIDER_TARGET}"
                        )),
                    }
                }
            }
        }
        MlDsa87ProviderId::RustCrypto => {
            let kat = run_kat(MlDsa87ProviderId::RustCrypto);
            MlDsa87ProviderStatus {
                requested,
                serving: MlDsa87ProviderId::RustCrypto,
                target: MLDSA87_FIRST_PROVIDER_TARGET,
                fallback_reason: kat.err().map(|why| {
                    format!("{MLDSA87_FIRST_PROVIDER_TARGET} known-answer self-test failed: {why}")
                }),
            }
        }
    }
}

/// Pure per-instance provider selection: runs/reads ONLY `requested`'s cached KAT (falling back
/// to `RustCrypto` on `FastPq` KAT failure) and returns the resulting status WITHOUT mutating
/// process-global provider state.
pub fn select_mldsa87_provider(requested: MlDsa87ProviderId) -> MlDsa87ProviderStatus {
    select_mldsa87_provider_with_kat(requested, run_cached_kat)
}

/// Runs the startup/switch KAT with a caller-supplied KAT check, atomically updates the
/// process-global ML-DSA-87 provider and startup status (if unset) under one lock, and returns
/// the resulting status. When `requested` is `FastPq` and its KAT fails, the first provider
/// (`ml-dsa` 0.1.2) serves and `fallback_reason` names the failure.
pub fn activate_mldsa87_provider_with_kat(
    requested: MlDsa87ProviderId,
    run_kat: impl FnMut(MlDsa87ProviderId) -> std::result::Result<(), String>,
) -> MlDsa87ProviderStatus {
    let mut guard = GLOBAL_PROVIDER_STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let status = select_mldsa87_provider_with_kat(requested, run_kat);
    let startup = guard.get_or_insert_with(|| status.clone());
    let _ = STARTUP_STATUS.set(startup.clone());
    ACTIVE_PROVIDER_TAG.store(provider_to_tag(status.serving), Ordering::Release);
    status
}

/// Selects `requested` as the process-global active ML-DSA-87 provider after running its
/// known-answer self-test. On KAT failure of `FastPq`, falls back to `RustCrypto` (`ml-dsa`
/// 0.1.2) and names the failure.
pub fn activate_mldsa87_provider(requested: MlDsa87ProviderId) -> MlDsa87ProviderStatus {
    activate_mldsa87_provider_with_kat(requested, run_cached_kat)
}

/// Returns the startup status of the process-global ML-DSA-87 provider (running the default
/// provider's KAT once under the global state lock if no caller has activated a provider yet).
pub fn mldsa87_startup_status() -> &'static MlDsa87ProviderStatus {
    if let Some(status) = STARTUP_STATUS.get() {
        return status;
    }
    let mut guard = GLOBAL_PROVIDER_STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(status) = STARTUP_STATUS.get() {
        return status;
    }
    let status = guard
        .get_or_insert_with(|| {
            select_mldsa87_provider_with_kat(MlDsa87ProviderId::DEFAULT, run_cached_kat)
        })
        .clone();
    let published = STARTUP_STATUS.get_or_init(|| status.clone());
    ACTIVE_PROVIDER_TAG.store(provider_to_tag(status.serving), Ordering::Release);
    published
}

/// Returns the ML-DSA-87 provider currently serving: checks the zero-contention thread-local
/// scope (`with_mldsa87_provider`) first, then the process-global atomic tag, initializing via
/// `MlDsa87ProviderId::DEFAULT` under the global lock only if still uninitialized.
pub fn active_mldsa87_provider() -> MlDsa87ProviderId {
    if let Some(scoped) = scoped_mldsa87_provider() {
        return scoped;
    }
    if let Some(id) = tag_to_provider(ACTIVE_PROVIDER_TAG.load(Ordering::Acquire)) {
        return id;
    }
    let mut guard = GLOBAL_PROVIDER_STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(id) = tag_to_provider(ACTIVE_PROVIDER_TAG.load(Ordering::Acquire)) {
        return id;
    }
    let status = guard
        .get_or_insert_with(|| {
            select_mldsa87_provider_with_kat(MlDsa87ProviderId::DEFAULT, run_cached_kat)
        })
        .clone();
    let _ = STARTUP_STATUS.set(status.clone());
    ACTIVE_PROVIDER_TAG.store(provider_to_tag(status.serving), Ordering::Release);
    status.serving
}
