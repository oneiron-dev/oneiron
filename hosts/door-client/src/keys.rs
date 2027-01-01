//! A caller's key folder, recovery kit and signatures.

use core_people::acts::{EnrolKeyArgs, KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use core_vault::{ActBody, SignedAct};
use serde_json::Value;
use std::io;
use std::path::Path;

/// The first line of a recovery kit's text. The second line is the kit's seed, 64 hex characters:
/// the seed alone gives the authority key and the second key of the recovery root
/// (`core_secret::Keystore::hold_kit`).
pub const RECOVERY_KIT_HEAD: &str = "oneiron recovery kit 1";

/// A caller proved by its own key: the key, and its signature over the challenge of the call. With
/// `second`, the caller is a recovery kit: `key` is its authority key, and `second` the kit's
/// second key's signature over the same challenge.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Caller {
    pub key: PublicKey,
    pub signature: Signature,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<Signature>,
}

/// The file beside a caller's keystore that names its key (the public half: no secret).
pub const OWN_KEY_FILE: &str = "key.public";

/// A caller's own key: one signing key in a sealed keystore of its own folder (Secret's keystore:
/// the key file at 0600 in a folder at 0700), with the public half named in [`OWN_KEY_FILE`]. An
/// agent's seat holds one; the Owner enrols its public half for the agent with `people.enrol_key`,
/// and the agent's calls are proved by it.
pub struct OwnKey {
    keystore: Keystore,
    handle: KeyHandle,
    public: PublicKey,
    /// The kit's second key, when this is a recovery kit's authority key ([`OwnKey::of_kit`]).
    second: Option<KeyHandle>,
}

impl OwnKey {
    /// Makes the key in `folder`. A folder that names a key already keeps it: nothing is made over
    /// it.
    pub fn make(folder: &Path) -> Result<OwnKey, String> {
        if folder.join(OWN_KEY_FILE).exists() {
            return Err(format!(
                "host.key_here: {} holds a key already",
                folder.display()
            ));
        }
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("host.key_folder: {}: {e}", folder.display()))?;
        let mut keystore = Keystore::open(folder).map_err(|r| r.to_string())?;
        let handle = keystore.try_generate().map_err(|r| r.to_string())?;
        let public = keystore
            .public(&handle)
            .ok_or("host.key_folder: the keystore keeps no key it made")?;
        let named = serde_json::to_string(&public).map_err(|e| e.to_string())?;
        std::fs::write(folder.join(OWN_KEY_FILE), named + "\n")
            .map_err(|e| format!("host.key_folder: {}: {e}", folder.display()))?;
        // The folder's lock is held for this write and no longer: the key is read back as every
        // later use reads it.
        drop(keystore);
        OwnKey::open(folder)
    }

    /// Generates a fresh signing key in memory without touching disk. Persisted to a fresh folder
    /// only via [`OwnKey::persist_to_fresh`] after the outside door admits a joining box.
    pub fn in_memory() -> OwnKey {
        let mut keystore = Keystore::in_memory();
        let handle = keystore.generate();
        let public = keystore
            .public(&handle)
            .expect("in-memory keystore holds generated key");
        OwnKey {
            keystore,
            handle,
            public,
            second: None,
        }
    }

    /// Persists an in-memory key made by [`OwnKey::in_memory`] into a fresh `folder` on disk,
    /// writing `key.public` beside the sealed keystore. Refuses if `folder` already holds a key
    /// or keystore (never overwrites an existing key).
    pub fn persist_to_fresh(&mut self, folder: &Path) -> Result<(), String> {
        if self.second.is_some() {
            return Err("host.key_folder: a recovery kit is never persisted to disk".into());
        }
        if folder.join(OWN_KEY_FILE).exists() {
            return Err(format!(
                "host.key_here: {} holds a key already",
                folder.display()
            ));
        }
        self.keystore
            .bind_fresh_folder(folder)
            .map_err(|r| format!("host.key_folder: {r}"))?;
        let named = serde_json::to_string(&self.public).map_err(|e| e.to_string())?;
        std::fs::write(folder.join(OWN_KEY_FILE), named + "\n")
            .map_err(|e| format!("host.key_folder: {}: {e}", folder.display()))?;
        // Release the folder lock so the host opened on the same folder can take it,
        // keeping a read-only handle here as `OwnKey::make` does.
        self.keystore = Keystore::in_memory();
        self.keystore = Keystore::read(folder).map_err(|r| format!("host.key_folder: {r}"))?;
        Ok(())
    }

    /// The keystore handle of this signing key.
    pub fn handle(&self) -> KeyHandle {
        self.handle
    }

    /// Opens the key already standing in `folder`, or makes a fresh one if none stands there yet.
    /// Returns `(key, true)` when a new key was created and `(key, false)` when an existing key was
    /// opened. A folder whose `key.public` exists (or whose standing cannot be read) fails closed
    /// and is never overwritten.
    pub fn open_or_make(folder: &Path) -> Result<(OwnKey, bool), String> {
        let key_path = folder.join(OWN_KEY_FILE);
        match key_path.try_exists() {
            Ok(true) => OwnKey::open(folder).map(|k| (k, false)),
            Ok(false) => OwnKey::make(folder).map(|k| (k, true)),
            Err(e) => Err(format!("host.key_folder: {}: {e}", folder.display())),
        }
    }

    /// Opens the key `make` made in `folder`, to sign with it. The folder is read and nothing of
    /// it is held (`Keystore::read`): the hooks, the MCP server and every call of one seat sign
    /// with its key at the same time.
    pub fn open(folder: &Path) -> Result<OwnKey, String> {
        let named = zeroize::Zeroizing::new(
            std::fs::read_to_string(folder.join(OWN_KEY_FILE)).map_err(|e| {
                format!(
                    "host.no_key: {} names no key ({}); `key new` makes one",
                    folder.display(),
                    e.kind()
                )
            })?,
        );
        let public: PublicKey = serde_json::from_str(named.trim()).map_err(|_| {
            format!(
                "host.no_key: {OWN_KEY_FILE} in {} does not read",
                folder.display()
            )
        })?;
        let keystore = Keystore::read(folder).map_err(|r| r.to_string())?;
        let handle = KeyHandle(public.id());
        if keystore.public(&handle) != Some(public) {
            return Err(format!(
                "host.no_key: the keystore in {} does not keep the key it names",
                folder.display()
            ));
        }
        Ok(OwnKey {
            keystore,
            handle,
            public,
            second: None,
        })
    }

    /// The recovery kit in the file `at`, as `make --recovery-kit` wrote it (its first line
    /// [`RECOVERY_KIT_HEAD`], its second the seed): the kit's two keys, made from the seed in
    /// memory alone and kept in no file. A call proved by it presents the kit (both keys sign the
    /// challenge: People's `Presented::Kit`), and each act the Gate asks of it carries the kit's
    /// second signature. The way back in when every key of the Owner's own is lost: the kit enrols
    /// a fresh key (`people.enrol_key`). No word of the file's text is ever in an error.
    pub fn of_kit(at: &Path) -> Result<OwnKey, String> {
        let text =
            zeroize::Zeroizing::new(std::fs::read_to_string(at).map_err(|e| {
                format!("host.no_kit: {} does not read: {}", at.display(), e.kind())
            })?);
        let mut lines = text.lines();
        if lines.next() != Some(RECOVERY_KIT_HEAD) {
            return Err(format!(
                "host.no_kit: {} is no recovery kit (its first line is not \"{}\")",
                at.display(),
                RECOVERY_KIT_HEAD
            ));
        }
        let seed = zeroize::Zeroizing::new(
            lines
                .next()
                .and_then(|hex| core_base::hex::decode_vec_any_case(hex.trim()))
                .unwrap_or_default(),
        );
        let Ok(seed) = <&[u8; 32]>::try_from(seed.as_slice()) else {
            return Err(format!(
                "host.no_kit: the second line of {} is no seed of 64 hex characters",
                at.display()
            ));
        };
        let mut keystore = Keystore::in_memory();
        let (handle, second) = keystore.hold_kit(seed);
        let public = keystore
            .public(&handle)
            .ok_or("host.no_kit: the kit's keys were not made")?;
        Ok(OwnKey {
            keystore,
            handle,
            public,
            second: Some(second),
        })
    }

    pub fn public(&self) -> PublicKey {
        self.public
    }

    /// The arguments of `people.enrol_key` that bind this key to `person` in the vault `vault`,
    /// with this key's proof that it is held (People's possession statement).
    pub fn enrol_args(
        &self,
        vault: Option<core_vault::VaultId>,
        person: core_people::PersonId,
    ) -> EnrolKeyArgs {
        let possession = self.keystore.sign(
            &self.handle,
            PURPOSE_KEY_POSSESSION,
            &possession_message(vault, person, self.public, KeyClass::Device),
        );
        EnrolKeyArgs {
            person,
            key: self.public,
            class: KeyClass::Device,
            possession,
        }
    }

    /// This key's proof for a call: its signature over the challenge the door handed out
    /// (`challenge` as the door gave it), under People's caller-proof purpose. The message is made
    /// here from the challenge, never taken as bytes from the door.
    pub fn prove(&self, challenge: &Value) -> Result<Value, String> {
        let challenge: core_people::Challenge = serde_json::from_value(challenge.clone())
            .map_err(|e| format!("host.door: the challenge does not read: {e}"))?;
        let message = challenge.message();
        let signature = self
            .keystore
            .sign(
                &self.handle,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &message,
            )
            .ok_or("host.no_key: the keystore does not sign with the key")?;
        let second = match self.second {
            None => None,
            Some(second) => Some(
                self.keystore
                    .sign(&second, core_people::proof::PURPOSE_KIT_CALLER, &message)
                    .ok_or("host.no_kit: the kit's second key does not sign")?,
            ),
        };
        serde_json::to_value(Caller {
            key: self.public,
            signature,
            second,
        })
        .map_err(|e| e.to_string())
    }

    /// This key's standing proof on a sealed TLS 1.3 outside-door channel: signs `challenge`
    /// paired with this channel's RFC 9266 `binding` under
    /// [`core_people::proof::PURPOSE_SEALED_CALLER_PROOF`]. Only a sealed channel may call this.
    pub fn prove_sealed(
        &self,
        challenge: &core_people::Challenge,
        binding: &crate::ws::ChannelBinding,
    ) -> Result<Caller, String> {
        if self.second.is_some() {
            return Err("host.no_key: a recovery kit cannot bind a sealed WebSocket door".into());
        }
        let message = challenge.sealed_message(binding.as_bytes());
        let signature = self
            .keystore
            .sign(
                &self.handle,
                core_people::proof::PURPOSE_SEALED_CALLER_PROOF,
                &message,
            )
            .ok_or("host.no_key: the keystore does not sign with the key")?;
        Ok(Caller {
            key: self.public,
            signature,
            second: None,
        })
    }

    /// This key's invitee proof over `challenge` and `invitation` on a plain channel under
    /// People's invitee-proof purpose (`core_people::invitee::PURPOSE_INVITEE_PROOF`).
    pub fn prove_invitee(
        &self,
        challenge: &core_people::Challenge,
        invitation: &core_people::InvitationId,
    ) -> Result<Signature, String> {
        if self.second.is_some() {
            return Err("host.no_key: a recovery kit cannot accept an invitation".into());
        }
        let message = core_people::invitee::invitee_message(challenge, invitation);
        self.keystore
            .sign(
                &self.handle,
                core_people::invitee::PURPOSE_INVITEE_PROOF,
                &message,
            )
            .ok_or_else(|| "host.no_key: the keystore does not sign with the key".into())
    }

    /// This key's invitee proof on a sealed TLS 1.3 outside-door channel: signs `challenge`,
    /// `invitation`, and this channel's RFC 9266 `binding` under
    /// [`core_people::invitee::PURPOSE_SEALED_INVITEE_PROOF`]. Only a sealed channel may call this.
    pub fn prove_invitee_sealed(
        &self,
        challenge: &core_people::Challenge,
        invitation: &core_people::InvitationId,
        binding: &crate::ws::ChannelBinding,
    ) -> Result<Signature, String> {
        if self.second.is_some() {
            return Err("host.no_key: a recovery kit cannot accept an invitation".into());
        }
        let message =
            core_people::invitee::sealed_invitee_message(challenge, invitation, binding.as_bytes());
        self.keystore
            .sign(
                &self.handle,
                core_people::invitee::PURPOSE_SEALED_INVITEE_PROOF,
                &message,
            )
            .ok_or_else(|| "host.no_key: the keystore does not sign with the key".into())
    }

    /// Verifies that `body` is this key's first act accepting the exact invitation carried by
    /// `line`, then signs it. Refuses any other kind, sequence number, vault, machine, invitation,
    /// secret, or key.
    pub fn sign_invitee_act(
        &self,
        body: ActBody,
        line: &crate::invite::InviteLine,
    ) -> Result<SignedAct, String> {
        if self.second.is_some() {
            return Err("a recovery kit cannot sign an invitee accept".into());
        }
        if body.signer != self.public {
            return Err("the accept body names another signing key".into());
        }
        if body.seq != 1 {
            return Err("the invitee accept must be this key's first act (seq 1)".into());
        }
        if body.actor.is_some() {
            return Err("the invitee accept must be signed as this key's own act".into());
        }
        if body.kind != core_people::acts::KIND_INVITEE_ACCEPTED {
            return Err("the prepared act is not people.invitee_accepted".into());
        }
        if body.vault != line.vault() {
            return Err("the prepared act names another vault".into());
        }
        let payload: core_people::invitee::InviteeAccepted = postcard::from_bytes(&body.payload)
            .map_err(|_| "the prepared accept payload does not decode".to_owned())?;
        if payload.key != self.public
            || payload.secret != *line.secret()
            || payload.admission.terms.invitation != line.invitation()
            || payload.admission.terms.machine != line.machine()
            || payload.admission.terms.vault != line.vault()
        {
            return Err("the prepared accept does not match this invitation line".into());
        }
        SignedAct::sign(body, &self.keystore, &self.handle)
            .ok_or_else(|| "the keystore does not sign with the key".into())
    }

    /// Proves this box's key over the outside door's upgrade `challenge` and signs the pairing
    /// answer over `offer` (`core_machine::pairing::answer_pin_as`) for a joining-machine upgrade.
    pub fn prove_machine_join(
        &self,
        challenge: &core_people::Challenge,
        offer: &core_machine::pairing::ChallengeBoundPin,
        device: core_machine::DeviceClass,
    ) -> Result<
        (
            crate::machine::MachineJoinProof,
            core_machine::pairing::PairingAnswer,
        ),
        String,
    > {
        self.prove_machine_join_channel(challenge, offer, device, None)
    }

    /// Like [`OwnKey::prove_machine_join`], binding the upgrade proof to `channel_binding` under
    /// [`crate::machine::PURPOSE_SEALED_MACHINE_JOIN_PROOF`] when upgrading over sealed TLS 1.3.
    pub fn prove_machine_join_channel(
        &self,
        challenge: &core_people::Challenge,
        offer: &core_machine::pairing::ChallengeBoundPin,
        device: core_machine::DeviceClass,
        channel_binding: Option<&[u8; 32]>,
    ) -> Result<
        (
            crate::machine::MachineJoinProof,
            core_machine::pairing::PairingAnswer,
        ),
        String,
    > {
        if self.second.is_some() {
            return Err("a recovery kit cannot join as a machine".into());
        }
        let (purpose, msg) = match channel_binding {
            Some(binding) => (
                crate::machine::PURPOSE_SEALED_MACHINE_JOIN_PROOF,
                crate::machine::sealed_machine_join_challenge_message(
                    challenge,
                    &offer.link,
                    binding,
                ),
            ),
            None => (
                crate::machine::PURPOSE_MACHINE_JOIN_PROOF,
                crate::machine::machine_join_challenge_message(challenge, &offer.link),
            ),
        };
        let challenge_signature = self
            .keystore
            .sign(&self.handle, purpose, &msg)
            .ok_or("the keystore does not sign with the key")?;
        let answer =
            core_machine::pairing::answer_pin_as(&self.keystore, &self.handle, offer, device)
                .ok_or("the keystore did not sign the pairing answer")?;
        let proof = crate::machine::MachineJoinProof {
            link: offer.link,
            key: self.public,
            challenge_signature,
            device,
            possession: answer.possession.clone(),
        };
        Ok((proof, answer))
    }

    /// Another key's act is not ours to sign: the Gate's answer stands as it came.
    pub(crate) fn sign_act(&self, mut body: ActBody) -> Result<Option<SignedAct>, String> {
        if body.signer != self.public {
            return Ok(None);
        }
        if let Some(second) = self.second {
            // The kit's second key signs the frame and payload before the authority key signs.
            let message = core_people::acts::kit_message(&body, &body.payload);
            let by_kit = self
                .keystore
                .sign(&second, core_people::acts::PURPOSE_KIT_SECOND, &message)
                .ok_or("the kit's second key does not sign")?;
            core_people::acts::kit_add_second(&mut body, &by_kit);
        }
        let act = SignedAct::sign(body, &self.keystore, &self.handle)
            .ok_or("the keystore does not sign with the key")?;
        Ok(Some(act))
    }
}

/// One call through the door at `door`, proved by the existing caller key in `folder`.
///
/// Opens `folder` via [`OwnKey::open`] for each invocation without creating, repairing, caching
/// or falling back to another key, then delegates `params` unchanged to
/// [`crate::answers::call_as`]. Missing, unreadable, corrupt or mismatched key folders fail with
/// [`io::ErrorKind::InvalidInput`] before any request is sent.
pub fn call_from_folder(door: &Path, folder: &Path, params: &str) -> io::Result<(Value, usize)> {
    let key = OwnKey::open(folder)
        .map_err(|reason| io::Error::new(io::ErrorKind::InvalidInput, reason))?;
    crate::answers::call_as(door, &key, params)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A remade key would lock out every grant enrolled for the key it replaces.
    #[test]
    fn making_a_key_where_one_is_named_keeps_the_existing_key() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("seat");
        let first = OwnKey::make(&folder).unwrap();
        assert_eq!(OwnKey::open(&folder).unwrap().public(), first.public());
        let named = std::fs::read_to_string(folder.join(OWN_KEY_FILE)).unwrap();
        assert!(
            OwnKey::make(&folder).is_err(),
            "a second key was made over the first"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join(OWN_KEY_FILE)).unwrap(),
            named,
            "the named key was rewritten"
        );
        assert_eq!(OwnKey::open(&folder).unwrap().public(), first.public());
    }
}
