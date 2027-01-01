// COPIED FROM crates/oneiron-keystore/tests/linux_tpm_auth_bound.rs @ fc850abbb26
//! The scripted TPM checks command framing, authentication and writer holds.
//! Optional tests need swtpm or a real TPM. The latter spends one wrong try.
#![cfg(target_os = "linux")]
// The software TPM is a subprocess of a test.
#![allow(clippy::disallowed_methods)]

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use leaf_keystore::{
    AuthBoundError, DEVICE_PIN_WAIT_SECS, DeviceKeystore, KeystoreError::Corrupt, KeystoreSlot,
    LinuxTpmKeystore, SlotKind,
};
use zeroize::Zeroizing;

const AUTH: [u8; 32] = [0xa5; 32];
const OTHER_AUTH: [u8; 32] = [0x3c; 32];
const SECRET: [u8; 32] = [0x5a; 32];
const OTHER_SECRET: [u8; 32] = [0x77; 32];

const CC_CREATE_PRIMARY: u32 = 0x131;
const CC_CREATE: u32 = 0x153;
const CC_LOAD: u32 = 0x157;
const CC_UNSEAL: u32 = 0x15e;
const CC_FLUSH_CONTEXT: u32 = 0x165;
const CC_GET_CAPABILITY: u32 = 0x17a;

/// `TPM_RC_AUTH_FAIL` and `TPM_RC_BAD_AUTH` as the first session's.
const RC_AUTH_FAIL_SESSION_1: u32 = 0x98e;
const RC_BAD_AUTH_SESSION_1: u32 = 0x9a2;
const RC_LOCKOUT: u32 = 0x921;
/// `TPM_RC_INTEGRITY` as the first parameter's.
const RC_INTEGRITY_PARAMETER_1: u32 = 0x1df;
const RC_COMMAND_CODE: u32 = 0x143;
const RC_HANDLE_1: u32 = 0x18b;

/// `TPMA_OBJECT.noDA`.
const NO_DA: u32 = 1 << 10;

fn owner_slot(vault: u8) -> KeystoreSlot {
    KeystoreSlot {
        vault_id: [vault; 32],
        install: [3; 16],
        kind: SlotKind::OwnerSigning,
    }
}

// Parse big-endian TPM2B fields independently of the command encoder.
struct Fields<'b>(&'b [u8]);

impl<'b> Fields<'b> {
    fn take(&mut self, len: usize) -> &'b [u8] {
        let (head, rest) = self.0.split_at(len);
        self.0 = rest;
        head
    }

    fn u16(&mut self) -> u16 {
        u16::from_be_bytes(self.take(2).try_into().unwrap())
    }

    fn u32(&mut self) -> u32 {
        u32::from_be_bytes(self.take(4).try_into().unwrap())
    }

    /// A `TPM2B`'s body.
    fn sized(&mut self) -> &'b [u8] {
        let len = usize::from(self.u16());
        self.take(len)
    }

    fn password(&mut self) -> &'b [u8] {
        let len = usize::try_from(self.u32()).unwrap();
        let mut area = Fields(self.take(len));
        assert_eq!(area.u32(), 0x4000_0009, "not a password session");
        assert!(area.sized().is_empty(), "a password session has no nonce");
        assert_eq!(area.take(1), [1], "the session is not continued");
        let password = area.sized();
        assert!(area.0.is_empty(), "bytes follow the one session");
        password
    }
}

fn push_sized(bytes: &mut Vec<u8>, value: &[u8]) {
    bytes.extend_from_slice(&u16::try_from(value.len()).unwrap().to_be_bytes());
    bytes.extend_from_slice(value);
}

fn response(tag: u16, code: u32, body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(10 + body.len());
    bytes.extend_from_slice(&tag.to_be_bytes());
    bytes.extend_from_slice(&u32::try_from(10 + body.len()).unwrap().to_be_bytes());
    bytes.extend_from_slice(&code.to_be_bytes());
    bytes.extend_from_slice(body);
    bytes
}

fn refusal(code: u32) -> Vec<u8> {
    response(0x8001, code, &[])
}

// The script returns an opaque object number as its private area and
// accepts it on Load only with the complete original public area.
struct ChipObject {
    public: Vec<u8>,
    counted: bool,
    auth: Vec<u8>,
    data: Vec<u8>,
}

/// As a TPM compares an auth value: without its trailing zero bytes.
fn trimmed(auth: &[u8]) -> &[u8] {
    let len = auth
        .iter()
        .rposition(|byte| *byte != 0)
        .map_or(0, |last| last + 1);
    &auth[..len]
}

#[derive(Default)]
struct ChipState {
    /// What is loaded, by handle. `None` is the storage key.
    loaded: HashMap<u32, Option<usize>>,
    handles_given: u32,
    wrong_tries: u32,
    interval_secs: Option<u32>,
    created: Vec<ChipObject>,
    lock: PathBuf,
    probe_held: Vec<bool>,
}

impl ChipState {
    fn load(&mut self, object: Option<usize>) -> Vec<u8> {
        let handle = 0x8000_0000 + self.handles_given;
        self.handles_given += 1;
        self.loaded.insert(handle, object);
        let mut body = handle.to_be_bytes().to_vec();
        body.extend_from_slice(&0u32.to_be_bytes());
        response(0x8002, 0, &body)
    }

    fn create(&mut self, mut fields: Fields<'_>) -> Vec<u8> {
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.lock)
            .unwrap();
        self.probe_held.push(file.try_lock_shared().is_ok());
        drop(file);
        let mut sensitive = Fields(fields.sized());
        let public = fields.sized();
        let mut template = Fields(public);
        assert_eq!(template.u16(), 0x0008, "keyed hash");
        assert_eq!(template.u16(), 0x000b, "SHA-256");
        let object = ChipObject {
            public: public.to_vec(),
            counted: template.u32() & NO_DA == 0,
            auth: sensitive.sized().to_vec(),
            data: sensitive.sized().to_vec(),
        };
        assert!(sensitive.0.is_empty(), "bytes follow the sensitive area");
        assert_eq!(
            object.counted,
            !object.auth.is_empty(),
            "only PIN objects are counted"
        );
        let id = u32::try_from(self.created.len()).unwrap();
        self.created.push(object);
        let mut body = 0u32.to_be_bytes().to_vec();
        push_sized(&mut body, &id.to_be_bytes());
        push_sized(&mut body, public);
        response(0x8002, 0, &body)
    }

    fn load_object(&mut self, mut fields: Fields<'_>) -> Vec<u8> {
        let number = fields.sized().try_into().ok().map(u32::from_be_bytes);
        let public = fields.sized();
        if let Some(index) = number.map(|n| n as usize)
            && let Some(object) = self.created.get(index)
            && object.public == public
        {
            return self.load(Some(index));
        }
        refusal(RC_INTEGRITY_PARAMETER_1)
    }

    fn unseal(&mut self, mut fields: Fields<'_>) -> Vec<u8> {
        let handle = fields.u32();
        let password = fields.password();
        let Some(Some(index)) = self.loaded.get(&handle) else {
            return refusal(RC_HANDLE_1);
        };
        let object = &self.created[*index];
        if object.counted && self.wrong_tries != 0 {
            return refusal(RC_LOCKOUT);
        }
        if trimmed(password) != trimmed(&object.auth) {
            if !object.counted {
                return refusal(RC_BAD_AUTH_SESSION_1);
            }
            self.wrong_tries += 1;
            return refusal(RC_AUTH_FAIL_SESSION_1);
        }
        let mut body = 0u32.to_be_bytes().to_vec();
        push_sized(&mut body, &object.data);
        response(0x8002, 0, &body)
    }

    fn capability(&self, mut fields: Fields<'_>) -> Vec<u8> {
        let capability = fields.u32();
        let property = fields.u32();
        assert_eq!(
            (capability, property, fields.u32()),
            (6, 0x210, 1),
            "not the one lockout-interval property"
        );
        let Some(interval) = self.interval_secs else {
            return refusal(RC_COMMAND_CODE);
        };
        // moreData, the capability, one property and its value.
        let mut body = vec![0];
        for field in [capability, 1, property, interval] {
            body.extend_from_slice(&field.to_be_bytes());
        }
        response(0x8001, 0, &body)
    }

    fn answer(&mut self, code: u32, body: &[u8]) -> Vec<u8> {
        let mut fields = Fields(body);
        match code {
            CC_CREATE_PRIMARY => {
                assert_eq!(fields.u32(), 0x4000_0001, "not the owner hierarchy");
                assert!(fields.password().is_empty());
                self.load(None)
            }
            CC_CREATE | CC_LOAD => {
                assert_eq!(self.loaded.get(&fields.u32()), Some(&None));
                assert!(
                    fields.password().is_empty(),
                    "the storage key has the empty password"
                );
                if code == CC_CREATE {
                    self.create(fields)
                } else {
                    self.load_object(fields)
                }
            }
            CC_UNSEAL => self.unseal(fields),
            CC_FLUSH_CONTEXT => {
                self.loaded.remove(&fields.u32());
                response(0x8001, 0, &[])
            }
            CC_GET_CAPABILITY => self.capability(fields),
            _ => refusal(RC_COMMAND_CODE),
        }
    }
}

// A connection with no command ends the script, even when the client panics.
struct Stop(PathBuf);

impl Drop for Stop {
    fn drop(&mut self) {
        let _ = UnixStream::connect(&self.0);
    }
}

fn scripted(interval_secs: Option<u32>, run: impl FnOnce(&LinuxTpmKeystore, &Path)) -> Vec<bool> {
    let root = tempfile::tempdir().unwrap();
    let socket = root.path().join("chip.sock");
    let dir = root.path().join("keys");
    let listener = UnixListener::bind(&socket).unwrap();
    let mut chip = ChipState {
        interval_secs,
        lock: dir.join("temp-writers.lock"),
        ..ChipState::default()
    };
    std::thread::scope(|scope| {
        let server = scope.spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut header = [0; 10];
                let mut used = false;
                while stream.read_exact(&mut header).is_ok() {
                    used = true;
                    let mut fields = Fields(&header);
                    let _tag = fields.u16();
                    let size = usize::try_from(fields.u32()).unwrap();
                    let mut body = vec![0; size - header.len()];
                    stream.read_exact(&mut body).unwrap();
                    let answer = chip.answer(fields.u32(), &body);
                    // Socket responses may split in the middle of the size field.
                    let (first, rest) = answer.split_at(3);
                    stream.write_all(first).unwrap();
                    stream.flush().unwrap();
                    std::thread::sleep(Duration::from_millis(2));
                    stream.write_all(rest).unwrap();
                }
                assert!(chip.loaded.is_empty(), "the tier left a handle loaded");
                if !used {
                    break;
                }
            }
            chip.probe_held
        });
        let stop = Stop(socket);
        run(
            &LinuxTpmKeystore::open_on_socket(&dir, &[], &stop.0).unwrap(),
            &dir,
        );
        drop(stop);
        server.join().unwrap()
    })
}

#[test]
fn a_chip_that_gives_no_interval_answers_the_gates_wait() {
    for (interval, expected) in [(None, 900), (Some(0), 900), (Some(600), 600)] {
        scripted(interval, |keys, _| {
            let store = keys.auth_bound_secret().unwrap();
            store.put_auth_bound(&AUTH, &SECRET).unwrap();
            assert_eq!(
                store.open_auth_bound(&OTHER_AUTH),
                Err(AuthBoundError::WrongAuth)
            );
            assert_eq!(
                store.open_auth_bound(&AUTH),
                Err(AuthBoundError::LockedOut {
                    wait_secs: expected
                }),
                "interval {interval:?}"
            );
        });
    }
}

#[test]
fn a_replace_and_a_put_hold_the_key_directory_from_their_sweep_until_their_file_is_in_place() {
    let probes = scripted(Some(600), |keys, dir| {
        let store = keys.auth_bound_secret().unwrap();
        let slot = owner_slot(7);
        keys.create(&slot, &SECRET).unwrap();
        assert_eq!(keys.replace(&slot, &OTHER_SECRET), Ok(true));
        store.put_auth_bound(&AUTH, &SECRET).unwrap();
        assert_eq!(keys.get(&slot), Ok(Some(Zeroizing::new(OTHER_SECRET))));
        assert_eq!(
            store.open_auth_bound(&AUTH),
            Ok(Some(Zeroizing::new(SECRET)))
        );

        // Neither file can serve as the other, even with real TPM2B areas.
        let pin = dir.join("device-pin-key.tpm2");
        let seed = dir.join(format!("{}.tpm2", slot.name()));
        let mut bytes = fs::read(&pin).unwrap();
        let unparsed =
            || AuthBoundError::Keystore(Corrupt("the sealed device PIN key does not parse"));
        fs::copy(&seed, &pin).unwrap();
        assert_eq!(store.open_auth_bound(&AUTH), Err(unparsed()));
        fs::write(&seed, &bytes).unwrap();
        assert_eq!(
            keys.get(&slot),
            Err(Corrupt("the sealed slot does not parse"))
        );
        bytes.push(0);
        fs::write(&pin, &bytes).unwrap();
        assert_eq!(store.open_auth_bound(&AUTH), Err(unparsed()));
    });
    assert_eq!(
        probes[1..],
        [false, false],
        "a writer took the lock during a replace or put"
    );
}

/// A software TPM (`swtpm`) on a socket of its own, with fresh state. It is
/// stopped when this drops.
struct SoftwareTpm {
    child: std::process::Child,
    root: tempfile::TempDir,
}

impl SoftwareTpm {
    fn start() -> Self {
        let root = tempfile::tempdir().unwrap();
        let state = root.path().join("state");
        fs::create_dir(&state).unwrap();
        let socket = root.path().join("tpm.sock");
        let child = std::process::Command::new("swtpm")
            .arg("socket")
            .arg("--tpm2")
            .arg("--tpmstate")
            .arg(format!("dir={}", state.display()))
            .arg("--server")
            .arg(format!("type=unixio,path={}", socket.display()))
            .arg("--ctrl")
            .arg(format!(
                "type=unixio,path={}",
                root.path().join("ctrl.sock").display()
            ))
            .arg("--flags")
            .arg("startup-clear")
            .spawn()
            .unwrap();
        let started = Instant::now();
        while !socket.exists() {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "swtpm made no socket in 20 s"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        // The socket's name appears before swtpm listens on it.
        std::thread::sleep(Duration::from_millis(500));
        Self { child, root }
    }

    fn keystore(&self) -> LinuxTpmKeystore {
        LinuxTpmKeystore::open_on_socket(
            &self.root.path().join("keys"),
            &[],
            &self.root.path().join("tpm.sock"),
        )
        .unwrap()
    }
}

impl Drop for SoftwareTpm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The same tier against a TPM this file did not write. It asserts what any
/// TPM 2.0 must do and prints what this one's settings are: how many wrong
/// auth values it counts before its lockout, and its recovery interval.
#[test]
#[ignore = "needs swtpm on the path: run with -- --ignored a_software_tpm"]
fn a_software_tpm_opens_for_the_right_auth_value_counts_wrong_ones_and_locks_out() {
    let tpm = SoftwareTpm::start();
    let keys = tpm.keystore();
    let store = keys.auth_bound_secret().unwrap();
    let slot = owner_slot(7);

    // A slot, as before this row: sealed and opened with the empty password.
    keys.create(&slot, &OTHER_SECRET).unwrap();
    assert_eq!(keys.get(&slot), Ok(Some(Zeroizing::new(OTHER_SECRET))));

    assert_eq!(store.open_auth_bound(&AUTH), Ok(None));
    store.put_auth_bound(&AUTH, &SECRET).unwrap();
    assert_eq!(
        store.open_auth_bound(&AUTH),
        Ok(Some(Zeroizing::new(SECRET)))
    );
    // An auth value that ends in zeros is the same value to the TPM.
    let mut ends_in_zeros = [0x42; 32];
    ends_in_zeros[31] = 0;
    store.put_auth_bound(&ends_in_zeros, &SECRET).unwrap();
    assert_eq!(
        store.open_auth_bound(&ends_in_zeros),
        Ok(Some(Zeroizing::new(SECRET)))
    );
    store.put_auth_bound(&AUTH, &SECRET).unwrap();

    // Wrong auth values, until the TPM's own limit. Each one before it is a
    // wrong auth value; none opens the secret.
    let mut wrong_tries = 0;
    let wait_secs = loop {
        match store.open_auth_bound(&OTHER_AUTH) {
            Err(AuthBoundError::WrongAuth) => wrong_tries += 1,
            Err(AuthBoundError::LockedOut { wait_secs }) => break wait_secs,
            other => panic!("a wrong auth value answered {other:?}"),
        }
        assert!(wrong_tries <= 64, "the TPM never locked out");
    };
    assert!(
        wrong_tries >= 1,
        "the TPM was in lockout before one wrong auth value"
    );
    println!(
        "## SWTPM-LOCKOUT wrong auth values counted before the lockout: {wrong_tries}; recovery interval reported: {wait_secs} s"
    );
    assert!(wait_secs > 0);
    assert_ne!(
        wait_secs, DEVICE_PIN_WAIT_SECS,
        "the wait is the gate's, not the TPM's own interval"
    );

    // In lockout the right auth value is refused too, and stays refused.
    for _ in 0..2 {
        assert_eq!(
            store.open_auth_bound(&AUTH),
            Err(AuthBoundError::LockedOut { wait_secs })
        );
    }
    // The slots are not counted: they open, fill and empty in lockout.
    assert_eq!(keys.get(&slot), Ok(Some(Zeroizing::new(OTHER_SECRET))));
    let second = owner_slot(8);
    keys.create(&second, &SECRET).unwrap();
    assert_eq!(keys.get(&second), Ok(Some(Zeroizing::new(SECRET))));
    // A new object is made in lockout (its parent is not counted), and it
    // does not open until the TPM forgets.
    store.put_auth_bound(&OTHER_AUTH, &OTHER_SECRET).unwrap();
    assert_eq!(
        store.open_auth_bound(&OTHER_AUTH),
        Err(AuthBoundError::LockedOut { wait_secs })
    );
    store.delete_auth_bound().unwrap();
    assert_eq!(store.open_auth_bound(&AUTH), Ok(None));
}

/// This machine's own TPM, through the kernel's resource manager. It spends
/// one of the chip's wrong tries and leaves nothing behind.
#[test]
#[ignore = "needs this machine's TPM 2.0 and spends one of its wrong tries: run with -- --ignored this_machines_tpm"]
fn this_machines_tpm_opens_for_the_right_auth_value_and_counts_one_wrong_one() {
    let root = tempfile::tempdir().unwrap();
    let keys = LinuxTpmKeystore::open(&root.path().join("keys"), &[]).unwrap();
    let store = keys.auth_bound_secret().unwrap();
    store.put_auth_bound(&AUTH, &SECRET).unwrap();
    assert_eq!(
        store.open_auth_bound(&AUTH),
        Ok(Some(Zeroizing::new(SECRET)))
    );
    assert_eq!(
        store.open_auth_bound(&OTHER_AUTH),
        Err(AuthBoundError::WrongAuth)
    );
    assert_eq!(
        store.open_auth_bound(&AUTH),
        Ok(Some(Zeroizing::new(SECRET))),
        "one wrong try put this TPM in lockout: its count was near its limit"
    );
    store.delete_auth_bound().unwrap();
}
