//! Run heap probes in a separate test binary with a counting allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[path = "shared/replay.rs"]
mod shared;

use shared::{replay, slice_rng};

use leaf_crypto::{Algorithm, AlgorithmId, Error, SuiteId, algorithm};

thread_local! {
    /// While set, this thread's allocations are counted and its freed blocks searched.
    static WATCHING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATED: Cell<usize> = const { Cell::new(0) };
    /// The bytes searched for in the byte buffers this thread frees, and how many
    /// freed buffers held them.
    static SOUGHT: Cell<(*const u8, usize)> = const { Cell::new((std::ptr::null(), 0)) };
    static LEFT_BEHIND: Cell<usize> = const { Cell::new(0) };
    /// The byte buffers (alignment 1) this thread was handed under the watch and
    /// has not freed: address and size, `(0, 0)` for a free place. Each was handed
    /// out zeroed, so every byte of it is initialised, written by its owner or not.
    static BORN: [Cell<(usize, usize)>; 1024] = const { [const { Cell::new((0, 0)) }; 1024] };
    /// Byte buffers the table had no place for: a watch that lost one proves nothing.
    static UNTRACKED: Cell<usize> = const { Cell::new(0) };
}

/// Whether the block is in the table; `take` removes it.
fn born(ptr: *mut u8, size: usize, take: bool) -> bool {
    BORN.with(|born| {
        let slot = born.iter().find(|slot| slot.get() == (ptr as usize, size));
        if let (Some(slot), true) = (slot, take) {
            slot.set((0, 0));
        }
        slot.is_some()
    })
}

struct Watching;

// The system's allocator, with a look at each byte buffer on its way out. A freed
// block is live storage and not, as such, initialised bytes: spare capacity nobody
// wrote and the padding of a value are not to be read. So the look is only at
// blocks that are known to be initialised to their last byte: handed out zeroed
// under the watch, and of alignment 1, which is a buffer of bytes and has no
// padding. Every other freed block goes back unread.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Watching {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let watching = WATCHING.get();
        // SAFETY: the caller's contract is the system allocator's.
        let ptr = unsafe {
            if watching {
                System.alloc_zeroed(layout)
            } else {
                System.alloc(layout)
            }
        };
        BORN.with(|born| {
            // An entry at this address is of a block another thread freed: it says
            // nothing of the block handed out now.
            let stale = born.iter().filter(|slot| slot.get().0 == ptr as usize);
            stale.for_each(|slot| slot.set((0, 0)));
            if !watching || ptr.is_null() {
                return;
            }
            ALLOCATED.set(ALLOCATED.get() + layout.size());
            if layout.align() == 1 {
                match born.iter().find(|slot| slot.get().1 == 0) {
                    Some(slot) => slot.set((ptr as usize, layout.size())),
                    None => UNTRACKED.set(UNTRACKED.get() + 1),
                }
            }
        });
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let (sought, len) = SOUGHT.get();
        if born(ptr, layout.size(), true) && WATCHING.get() && len != 0 && layout.size() >= len {
            // SAFETY: `ptr` is a live block of `layout.size()` bytes until the call
            // below, and every byte of it is initialised: it was in the table, so it
            // was handed out zeroed and is a buffer of bytes. `sought` points at
            // `len` bytes its test keeps alive.
            let (block, sought) = unsafe {
                (
                    std::slice::from_raw_parts(ptr, layout.size()),
                    std::slice::from_raw_parts(sought, len),
                )
            };
            if block.windows(len).any(|window| window == sought) {
                LEFT_BEHIND.set(LEFT_BEHIND.get() + 1);
            }
        }
        // SAFETY: the caller's contract is the system allocator's.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let known = born(ptr, layout.size(), false);
        // SAFETY: the caller's contract: `new_size` with this alignment is a layout.
        let new =
            unsafe { self.alloc(Layout::from_size_align_unchecked(new_size, layout.align())) };
        if !new.is_null() {
            // SAFETY: both blocks are live, at least this long, and apart.
            unsafe { std::ptr::copy_nonoverlapping(ptr, new, layout.size().min(new_size)) };
            // What grows out of a block that was not handed out zeroed may hold
            // bytes nobody wrote: it is not searched either.
            if !known {
                born(new, new_size, true);
            }
            // SAFETY: the caller's contract is the system allocator's.
            unsafe { self.dealloc(ptr, layout) };
        }
        new
    }
}

#[global_allocator]
static HEAP: Watching = Watching;

/// Runs `step` and gives what it returned, the bytes it allocated, and how many
/// byte buffers it made and freed that still held `sought`. A buffer made before
/// the watch, and a block of wider alignment, is not searched.
fn watched<T>(sought: &[u8], step: impl FnOnce() -> T) -> (T, usize, usize) {
    SOUGHT.set((sought.as_ptr(), sought.len()));
    ALLOCATED.set(0);
    LEFT_BEHIND.set(0);
    WATCHING.set(true);
    let out = step();
    WATCHING.set(false);
    SOUGHT.set((std::ptr::null(), 0));
    assert_eq!(UNTRACKED.replace(0), 0, "byte buffers the watch lost");
    (out, ALLOCATED.get(), LEFT_BEHIND.get())
}

fn pattern(len: usize, salt: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 13 + salt) as u8).collect()
}

/// Where the secret matrix stands in a FrodoKEM-1344 private key: after the value
/// `s` (32 bytes), the seed of the public matrix (16) and the public matrix (21,504).
const FRODO_SECRET_MATRIX: usize = 32 + 16 + 21_504;

#[test]
fn the_frodokem_provider_frees_no_key_and_no_secret_unwiped() {
    let frodo: &Algorithm<'_> = algorithm(AlgorithmId::FRODO_KEM_1344_AES).expect("row");
    let (key_draw, draw) = (pattern(112, 3), pattern(96, 5));
    let keys = frodo.generate_key(&mut replay(&key_draw)).expect("key");
    let private = keys.secret_key.expose().to_vec();
    let (s, matrix) = (&private[..32], &private[FRODO_SECRET_MATRIX..][..32]);
    let sealed = frodo
        .encapsulate(&keys.public_key, &mut replay(&draw))
        .expect("encapsulate");
    let (secret, message) = (sealed.shared_secret.expose().to_vec(), &draw[..32]);

    // Key generation, from the same draw: the same key is made and dropped.
    for sought in [s, matrix] {
        let (made, _, left) = watched(sought, || {
            frodo.generate_key(&mut replay(&key_draw)).map(drop)
        });
        assert_eq!((made, left), (Ok(()), 0), "key generation");
    }
    // Key generation with a draw that fails: the provider's adapter fills with
    // zeros, a key is made of them, and it is thrown away wiped.
    let zeros = frodo.generate_key(&mut replay(&[0; 112])).expect("key");
    let of_zeros = &zeros.secret_key.expose()[FRODO_SECRET_MATRIX..][..32];
    let (made, _, left) = watched(of_zeros, || frodo.generate_key(&mut replay(&[])).map(drop));
    assert_eq!((made, left), (Err(Error::Rng), 0), "a failed draw");

    for sought in [&secret[..], message] {
        let (made, _, left) = watched(sought, || {
            frodo
                .encapsulate(&keys.public_key, &mut replay(&draw))
                .map(drop)
        });
        assert_eq!((made, left), (Ok(()), 0), "encapsulation");
    }
    for sought in [s, matrix, &secret[..], message] {
        let (made, _, left) = watched(sought, || {
            frodo.decapsulate(&private, &sealed.encapsulation).map(drop)
        });
        assert_eq!((made, left), (Ok(()), 0), "decapsulation");
    }

    let mut rejected = sealed.encapsulation.clone();
    rejected[100] ^= 0x01;
    let (made, _, left) = watched(s, || frodo.decapsulate(&private, &rejected).map(drop));
    assert_eq!(made, Ok(()));
    assert_eq!(
        left, 0,
        "in-tree FrodoKEM wipes fin_k before freeing on rejected decapsulation"
    );
}

/// One byte over or under ML-DSA-87's public key is refused before a byte is
/// allocated for it: the length is checked on the borrowed slice.
#[test]
fn an_mldsa87_key_one_byte_off_allocates_nothing() {
    for len in [2_591, 2_593] {
        let bytes = vec![0u8; len];
        let (read, allocated, _) = watched(&[], || {
            leaf_crypto::VerifyingKey::from_bytes(SuiteId::SIG_MLDSA87_V1, &bytes).is_err()
        });
        assert!(read, "a key of {len} bytes is refused");
        assert_eq!(
            allocated, 0,
            "a key of {len} bytes made the reader allocate"
        );
    }
}

/// Proof (C-18): `frodo-kem-own`'s `DecryptionKey` and `SharedSecret` wipe their
/// own heap buffers on `Drop` even without an external `Zeroizing` holder.
#[test]
fn frodokem_own_copy_types_wipe_on_drop() {
    let alg = frodo_kem_own::Algorithm::FrodoKem1344Aes;
    let (key_draw, draw) = (pattern(112, 11), pattern(96, 13));
    let (pk, sk) = alg.generate_keypair(&mut slice_rng(&key_draw));
    let private = sk.value().to_vec();
    let (s, matrix) = (&private[..32], &private[FRODO_SECRET_MATRIX..][..32]);
    let (ct, ss) = alg
        .encapsulate(&pk, &draw[..32], &draw[32..])
        .expect("encapsulate");
    let secret = ss.value().to_vec();
    let mut bad_bytes = ct.value().to_vec();
    bad_bytes[100] ^= 0x01;
    let bad_ct = alg.ciphertext_from_bytes(&bad_bytes).expect("bad ct");

    for sought in [s, matrix] {
        let (_, _, left) = watched(sought, || {
            let (_pk, sk) = alg.generate_keypair(&mut slice_rng(&key_draw));
            drop(sk);
        });
        assert_eq!(left, 0, "DecryptionKey Drop wipes secret bytes");
    }

    let (_, _, left) = watched(&secret, || {
        let (_ct, ss) = alg
            .encapsulate(&pk, &draw[..32], &draw[32..])
            .expect("encapsulate");
        drop(ss);
    });
    assert_eq!(left, 0, "SharedSecret Drop wipes encapsulated secret");

    for (ciphertext, sought) in [(&ct, s), (&ct, secret.as_slice()), (&bad_ct, s)] {
        let (_, _, left) = watched(sought, || {
            let (ss, mut mu) = alg.decapsulate(&sk, ciphertext).expect("decapsulate");
            drop(ss);
            zeroize::Zeroize::zeroize(&mut mu);
        });
        assert_eq!(left, 0, "decapsulation wipes fin_k and SharedSecret");
    }
}
