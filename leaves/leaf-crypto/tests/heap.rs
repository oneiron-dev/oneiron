//! Proofs that need to see the heap: what a refused capsule makes the parser
//! allocate, and what the FrodoKEM provider leaves in the blocks it frees. This test
//! binary runs on an allocator that counts and looks, which is why it is a binary of
//! its own.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[path = "shared/replay.rs"]
mod shared;
use shared::replay;

use leaf_crypto::{
    Algorithm, AlgorithmId, CapsuleClass, Envelope, Error, PartRecipient, Purpose, SealKey,
    SealParams, SuiteId, algorithm, seal,
};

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

struct Zeros;

impl rand_core::TryRng for Zeros {
    type Error = core::convert::Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        Ok(0)
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Ok(0)
    }
    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        dst.fill(0);
        Ok(())
    }
}

impl rand_core::TryCryptoRng for Zeros {}

const KEY_ID: &[u8] = b"recipient-key-1";
const RECIPIENT: &[u8] = b"escrow-e";
const VAULT: &[u8] = b"vault-1";

/// The promise: a capsule in the list form is judged on the borrowed bytes, and
/// nothing is allocated for one that is refused, wherever the fault stands: the
/// reader's class, the count, the extent, the last part's id, order or length, the
/// nonce, the length of the ciphertext. A list that is accepted is then copied.
#[test]
fn a_refused_list_allocates_nothing() {
    let rows = [
        AlgorithmId::X25519,
        AlgorithmId::ML_KEM_1024,
        AlgorithmId::FRODO_KEM_1344_AES,
    ]
    .map(|id| algorithm(id).expect("row"));
    let keys = rows.map(|row| {
        row.generate_key(&mut replay(&pattern(112, 1)))
            .expect("key")
    });
    let to: Vec<PartRecipient<'_>> = rows
        .iter()
        .zip(&keys)
        .map(|(part, keys)| PartRecipient {
            part,
            public_key: &keys.public_key,
            key_record: [7; 16],
        })
        .collect();
    let params = SealParams {
        suite: SuiteId::XCHACHA20POLY1305_V1,
        purpose: Purpose::EscrowRecipient,
        epoch: 2,
        key_id: KEY_ID,
        recipient: RECIPIENT,
        vault_id: VAULT,
    };
    let class = CapsuleClass::KeptForYears;
    let key = SealKey::Parts {
        class,
        recipients: &to,
    };
    let bytes = seal(&params, key, b"payload", &mut Zeros)
        .expect("seal")
        .to_bytes();

    // Where the fields stand: after the fixed fields (19 bytes), the three ids with
    // their length bytes, the KDF byte and its salt comes the exchange id, then the
    // class, the count, the extent and the parts (22 bytes of framing each).
    let exchange = 19 + 3 + KEY_ID.len() + RECIPIENT.len() + VAULT.len() + 1 + 32;
    let (count, extent, first) = (exchange + 3, exchange + 4, exchange + 8);
    let last = first + (22 + 32) + (22 + 1568);
    let end = last + 22 + rows[2].facts.sizes.encapsulation;
    assert_eq!(bytes[exchange..exchange + 2], [0x01, 0x10]);
    assert_eq!(bytes[last..last + 2], [0x03, 0x03]);
    assert_eq!(bytes.len(), end + 24 + 4 + 7 + 16);

    let (parsed, allocated, _) = watched(&[], || Envelope::parse(&bytes));
    assert!(parsed.is_ok());
    assert!(
        allocated > 2 * 23 * 1024,
        "an accepted list is copied: {allocated}"
    );

    let edited = |at: usize, with: &[u8]| {
        let mut edited = bytes.clone();
        edited[at..at + with.len()].copy_from_slice(with);
        edited
    };
    let refused: Vec<(&str, Vec<u8>)> = vec![
        ("one part fewer counted", edited(count, &[2])),
        (
            "an extent one byte over",
            edited(extent + 3, &[bytes[extent + 3] + 1]),
        ),
        ("the last part unknown", edited(last, &[0x7f, 0x7f])),
        ("the last part a repeat", edited(last, &[0x03, 0x02])),
        ("the last part out of order", edited(last, &[0x03, 0x01])),
        (
            "the last part's length",
            edited(last + 18, &[0xff, 0xff, 0xff, 0xff]),
        ),
        ("cut inside the last part", bytes[..end - 1].to_vec()),
        ("cut inside the nonce", bytes[..end + 5].to_vec()),
        ("a ciphertext of no length", edited(end + 24, &[0, 0, 0, 0])),
        (
            "a ciphertext one byte short",
            bytes[..bytes.len() - 1].to_vec(),
        ),
        ("a ciphertext one byte long", [&bytes[..], &[0]].concat()),
    ];
    for (what, bytes) in &refused {
        let (parsed, allocated, _) = watched(&[], || Envelope::parse(bytes).is_err());
        assert!(parsed, "{what}: refused");
        assert_eq!(allocated, 0, "{what}: allocated before the refusal");
    }
    // The reader's class is judged first: nothing is allocated for another's capsule.
    let other = CapsuleClass::BetweenYourMachines;
    let (parsed, allocated, _) = watched(&[], || Envelope::parse_as_class(&bytes, other, &[]));
    let mismatch = Error::ClassMismatch {
        expected: other,
        found: class,
    };
    assert_eq!((parsed.err(), allocated), (Some(mismatch), 0));
}

/// Where the secret matrix stands in a FrodoKEM-1344 private key: after the value
/// `s` (32 bytes), the seed of the public matrix (16) and the public matrix (21,504).
const FRODO_SECRET_MATRIX: usize = 32 + 16 + 21_504;

/// The promise: the FrodoKEM provider frees no block that still holds the private
/// key, the part's secret or the drawn message. Its crate's own key and secret
/// values state a wipe on drop and run none; the provider holds each in a wiping
/// holder.
///
/// And the limit the leaf cannot mend, pinned so that it is seen when it ends: in
/// the crate's decapsulation one buffer (`fin_k`) is freed unwiped. For an
/// encapsulation the algorithm rejects it holds `s`, the private key's rejection
/// value, so exactly one freed block holds `s` then. The day that count is 0, the
/// pinned crate wipes the buffer, and the row's doc line and the notes change.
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

    // The limit: a rejected encapsulation leaves `s` in one freed block of the crate.
    let mut rejected = sealed.encapsulation.clone();
    rejected[100] ^= 0x01;
    let (made, _, left) = watched(s, || frodo.decapsulate(&private, &rejected).map(drop));
    assert_eq!(made, Ok(()));
    assert_eq!(
        left, 1,
        "the crate's one unwiped buffer (see this test's doc)"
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
        assert_eq!(allocated, 0, "a key of {len} bytes made the reader allocate");
    }
}
