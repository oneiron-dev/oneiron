//! Vault's verbs (DESIGN.md 3.1; step 3, 1.4; "What a bare node can do" item 1): delete the vault
//! and erase it (guarded effects: with two or more Owners they wait out the veto window; the
//! declaration names the effect and Check-in does the rest); hand the root on; read the vault's
//! identity and how it is rooted.

use super::{draft, effects, needs_root, output, read, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_checkin::{classes, effects as guarded};
use core_decls::grant::powers;
use core_pack_api::{ActContext, Undo};
use core_base::register::{Name, Refusal};
use core_secret::PublicKey;
use core_decls::setting::Loss;
use core_rows::store::{Batch, View};
use core_vault::end::EndAct;
use core_vault::{ActId, RootedBy, VaultId};
use serde::{Deserialize, Serialize};

pub const DELETE: Name = Name::new("vault.delete");
pub const ERASE: Name = Name::new("vault.erase");
pub const HAND_ROOT_ON: Name = Name::new("vault.hand_root_on");
pub const READ: Name = Name::new("vault.read");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandRootOnArgs {
    pub to: PublicKey,
}

/// `vault.hand_root_on` in a vault whose root is PINNED (every vault rooted since signature format 2): the next root's
/// key with ITS OWN proof of the post-quantum keys it pins, made where that key is kept
/// (`core_vault::signer_pinned(&keystore, &key, vault)`). The Gate can NOT make this proof for a key it does not keep.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandPinnedRootOnArgs {
    pub to: PublicKey,
    pub pinned: core_vault::part::SignerPinned,
}

/// `vault.read`: the vault's identity and how it is rooted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultSeen {
    pub vault: Option<VaultId>,
    pub first: Option<ActId>,
    pub rooted: bool,
    pub rooted_by: Option<RootedBy>,
    pub root: Option<PublicKey>,
    pub state: core_vault::life::RootState,
}

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let gone = [Loss::DataWithNoCopy];
    vec![
        // "delete, fully delete. erase, meganuke" [his, 9 Oct 2026]. Check-in's classes carry the
        // veto window with two or more Owners (`veto_window_with_two_owners`).
        CoreVerb { decl: write(DELETE, "vault.nothing", "vault.nothing", classes::VAULT_DELETE, Undo::OneWay, &[effects::END, guarded::VAULT_DELETE], &gone, powers::VAULT_DELETE), run: delete },
        CoreVerb { decl: write(ERASE, "vault.nothing", "vault.nothing", classes::ERASE, Undo::OneWay, &[effects::END, guarded::ERASE], &gone, ERASE), run: erase },
        // Handing the root on hands over ownership and changes the vault's keys; one way to own
        // and one way to open must both remain (DESIGN.md part 5: locked out).
        CoreVerb {
            decl: write(
                HAND_ROOT_ON,
                "vault.hand_root_on_args",
                "vault.nothing",
                classes::OWNERSHIP_TRANSFER,
                Undo::OneWay,
                &[effects::ROOT, guarded::OWNERSHIP_TRANSFER, guarded::KEYS_OR_RECOVERY_CHANGE],
                &[Loss::OwnerLockedOut],
                HAND_ROOT_ON,
            ),
            run: hand_root_on,
        },
        CoreVerb { decl: read(READ, "vault.nothing", "vault.vault_seen", powers::READ), run: read_vault },
    ]
}

/// The end of the vault, asked. The body runs after Check-in let the act go: with two or more
/// Owners after the veto window, with one at once. The vault's own wait therefore starts and ends
/// at the act's moment; the Gate writes Schedule's due row at `VaultEnd::wait_ends` and lands it at
/// `tick` (`core_vault::end::land`).
// TRIAL[verbs-b-27]: the veto window and the Owners' objections are carried twice: by Check-in (the class's delay window, `object`, `end_objection`) and by Vault's own end row (`wait_ends`, `object`, `objections_end`, END_LIFE's Held). Built: Check-in carries them, and Vault's wait is zero; one of the two must go.
fn end(cx: &ActContext, view: &dyn View, act: EndAct) -> Result<CoreAnswer, Refusal> {
    // The ruling ERASE-WAIT: the entry of the vault's activity, in the act's own commit; it ends with the vault.
    let verb = match act { EndAct::Delete => DELETE, EndAct::Erase => ERASE };
    let batch = core_vault::end::ask(view, act, cx.at)?.and(crate::core_body::erase_entry(cx, verb, core_checkin::Erased::WholeVault, None));
    Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() })
}

fn delete(cx: &ActContext, view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    end(cx, view, EndAct::Delete)
}

fn erase(cx: &ActContext, view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    end(cx, view, EndAct::Erase)
}

/// Hand the root on (step 3, 1.4). Signed by the root key in force, not by the acting key: `call::sign` names that
/// signer for this act kind (gate-ja-1), and signs it under the root's own rule where the root is pinned. A pinned
/// root hands over ONLY with the next root's proved pins in the same act (Vault's `PinnedRootHandedOn`): asked for
/// here with Vault's own word, before anything is signed, since Vault's fold counts a bare hand-over of a pinned
/// root for nothing. A vault rooted before pins hands over as before.
fn hand_root_on(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&HAND_ROOT_ON, facts)?;
    let vault = &facts.folded.vault;
    let root_is_pinned = vault.root().is_some_and(|root| vault.pins_of(&root.key).is_some());
    let payload = match super::args::<HandPinnedRootOnArgs>(&HAND_ROOT_ON, input) {
        Ok(a) => draft(core_vault::part::KIND_ROOT_HANDED_ON, &core_vault::part::PinnedRootHandedOn { handed: core_vault::part::RootHandedOn { to: a.to }, pinned: a.pinned }),
        Err(_) if root_is_pinned => {
            return Err(Refusal::new(core_vault::words::ROOT_HAND_OVER_UNPROVEN, "this vault's root is pinned: the next root comes with its own proof of the keys it pins (HandPinnedRootOnArgs), made where its key is kept"));
        }
        Err(_) => draft(core_vault::part::KIND_ROOT_HANDED_ON, &core_vault::part::RootHandedOn { to: super::args::<HandRootOnArgs>(&HAND_ROOT_ON, input)?.to }),
    };
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![payload] })
}

fn read_vault(_cx: &ActContext, _view: &dyn View, _input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let v = &facts.folded.vault;
    let seen = VaultSeen {
        vault: v.vault(),
        first: v.first(),
        rooted: facts.folded.rooted,
        rooted_by: v.rooted_by(),
        root: v.root().map(|r| r.key),
        state: v.state(),
    };
    Ok(CoreAnswer { output: output(&seen), batch: Batch::new(), acts: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    #[test]
    fn deleting_and_erasing_ask_the_end_of_the_vault_once() {
        let mut bed = Bed::with_owner("ann");
        let asked_at = bed.at;
        let a = bed.run(&verb("vault.erase"), person("ann"), "erase", &()).expect("the ask");
        bed.apply(a.batch);
        let e = core_vault::end::end(&bed.store.snapshot()).expect("the end row");
        assert_eq!(e.act, EndAct::Erase);
        assert_eq!(e.wait_ends.0, asked_at, "the act's moment: Check-in carried the veto window before the body ran");
        // A second ask finds the end already asked.
        assert!(bed.run(&verb("vault.delete"), person("ann"), "delete", &()).is_err());
    }

    #[test]
    fn the_root_is_handed_on_only_in_a_rooted_vault() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = core_secret::Keystore::in_memory();
        let h = ks.generate();
        let to = ks.public(&h).unwrap();
        assert_eq!(word(bed.run(&verb("vault.hand_root_on"), person("ann"), "h", &HandRootOnArgs { to })), super::super::words::NEEDS_ROOT);
        bed.folded.rooted = true;
        let a = bed.run(&verb("vault.hand_root_on"), person("ann"), "h", &HandRootOnArgs { to }).unwrap();
        assert_eq!(a.acts[0].kind, core_vault::part::KIND_ROOT_HANDED_ON);
    }

    #[test]
    fn read_says_how_the_vault_is_rooted() {
        let bed = Bed::with_owner("ann");
        let a = bed.run(&verb("vault.read"), person("ann"), "r", &()).unwrap();
        let seen: VaultSeen = postcard::from_bytes(&a.output).unwrap();
        assert!(!seen.rooted);
        assert_eq!(seen.root, None);
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<()>(Name::new("vault.nothing"));
    // A pinned root (every vault rooted since signature format 2) hands on only with the next root's proof; the bare
    // `HandRootOnArgs` is read for a vault rooted before pins.
    w.form::<HandPinnedRootOnArgs>(Name::new("vault.hand_root_on_args"));
    w.form::<VaultSeen>(Name::new("vault.vault_seen"));
}
