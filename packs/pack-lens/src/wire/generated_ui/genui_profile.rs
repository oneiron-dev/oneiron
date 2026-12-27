//! The host supplies the installed inventory and proved byte provenance. Neither
//! that inventory nor the effective Settings can be deserialized from a reply.
use crate::keys;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub struct ByteAuthor {
    pub author: String,
    pub artifact: String,
    pub authored_in_vault: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Capability {
    Install,
    Bridge(String),
    Export(String),
    ReplaceRenderer(String),
    Network(String),
}

/// A snapshot of live Grants scoped to immutable artifact IDs, not to the
/// caller who referenced them. The host refreshes this for the act's place.
#[derive(Clone, Debug, Default)]
pub struct ExecutionAuthority {
    pub admitted: BTreeSet<String>,
    pub declared_bridges: BTreeMap<String, BTreeSet<String>>,
    pub chains: BTreeMap<String, Vec<ByteAuthor>>,
    pub grants: BTreeMap<(String, Capability), String>,
    pub setting_grants: BTreeMap<Name, String>,
}

/// Untrusted intent. A bridge operation also needs to be in the installed
/// declaration for this artifact, not just the list the reply asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionRequest {
    pub artifact: String,
    #[serde(default)]
    pub bridge: BTreeSet<String>,
    #[serde(default)]
    pub exports: BTreeSet<String>,
    #[serde(default)]
    pub replace_renderer: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "discard_claim"
    )]
    pub profile: Option<ExecutionProfile>,
}

fn discard_claim<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<ExecutionProfile>, D::Error> {
    serde::de::IgnoredAny::deserialize(d)?;
    Ok(None)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum SettingBasis {
    Seed,
    InForce,
    Granted(String),
    Refused,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SettingEvidence {
    pub value: String,
    pub basis: SettingBasis,
    pub requested: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExecutionProfile {
    pub run_on_open: bool,
    pub network: String,
    pub tainted_actions: String,
    pub bridge: BTreeSet<String>,
    pub exports: BTreeSet<String>,
    pub replacement: Option<String>,
    pub settings: BTreeMap<String, SettingEvidence>,
    pub grants: BTreeMap<String, String>,
    /// Links admitted on local authorship rather than an installation Grant.
    pub vault_authored: Vec<String>,
    pub untrusted_bytes: Vec<String>,
    pub refused: Vec<String>,
}

impl ExecutionAuthority {
    fn grant(&self, artifact: &str, capability: Capability) -> Option<&String> {
        self.grants
            .get(&(artifact.to_owned(), capability))
            .filter(|id| !id.is_empty())
    }

    pub fn resolve(
        &self,
        request: &ExecutionRequest,
        in_force: &BTreeMap<Name, Value>,
        attempt: &BTreeMap<Name, Value>,
    ) -> ExecutionProfile {
        let mut settings = BTreeMap::new();
        let mut read = |key: Name, choices: &[&str], safe: &str| {
            let seed = choices[0];
            let mut basis = SettingBasis::Seed;
            let mut value = seed.to_owned();
            if let Some(v) = in_force.get(&key) {
                let current = v.as_text().unwrap_or("");
                if !choices.contains(&current) {
                    value = safe.into();
                    basis = SettingBasis::Refused;
                } else if current != seed {
                    value = current.into();
                    basis = SettingBasis::InForce;
                }
            }
            let requested = attempt
                .get(&key)
                .map(|v| v.as_text().unwrap_or("").to_owned());
            if let Some(s) = &requested {
                if let Some(grant) = self.setting_grants.get(&key).filter(|g| !g.is_empty())
                    && choices.contains(&s.as_str())
                {
                    value = s.clone();
                    basis = SettingBasis::Granted(grant.clone());
                } else {
                    basis = SettingBasis::Refused;
                }
            }
            settings.insert(
                key.to_string(),
                SettingEvidence {
                    value: value.clone(),
                    basis,
                    requested,
                },
            );
            value
        };
        let run = read(
            keys::ISLAND_RUN_DEFAULT,
            &[
                "run_if_vault_authored_or_f05_installed",
                "run_button",
                "allow",
            ],
            "run_button",
        );
        let network = read(keys::ISLAND_NETWORK, &["none", "broker", "direct"], "none");
        let tainted_actions = read(
            keys::TAINTED_ACTIONS,
            &["confirm_in_s", "allow", "refuse"],
            "refuse",
        );
        let mut grants = BTreeMap::new();
        let mut vault_authored = Vec::new();
        let mut untrusted_bytes = Vec::new();
        let artifact = &request.artifact;
        let chain = self
            .chains
            .get(artifact)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if !chain.iter().any(|link| &link.artifact == artifact) {
            untrusted_bytes.push(artifact.clone());
        }
        for link in chain {
            if let Some(id) = self.grant(&link.artifact, Capability::Install) {
                grants.insert(format!("install:{}", link.artifact), id.clone());
            } else if link.authored_in_vault && self.admitted.contains(&link.author) {
                vault_authored.push(link.artifact.clone());
            } else {
                untrusted_bytes.push(link.artifact.clone());
            }
        }
        let run_on_open = match run.as_str() {
            "allow" => true,
            "run_button" => false,
            _ => untrusted_bytes.is_empty(),
        };
        let installed = grants.contains_key(&format!("install:{artifact}"));
        let mut refused = Vec::new();
        let mut permit = |cap: Capability, eligible: bool| {
            let label = format!("{cap:?}");
            if !eligible {
                let missing = match cap {
                    Capability::Bridge(_) => "not declared",
                    _ => "not installed",
                };
                refused.push(format!("{label}: {missing}"));
                return false;
            }
            if let Some(id) = self.grant(artifact, cap) {
                grants.insert(label, id.clone());
                true
            } else {
                refused.push(format!("{label}: no Grant"));
                false
            }
        };
        let network = if network != "none" && !permit(Capability::Network(network.clone()), true) {
            "none".into()
        } else {
            network
        };
        let bridge = request
            .bridge
            .iter()
            .filter(|op| {
                let declared = self
                    .declared_bridges
                    .get(artifact)
                    .is_some_and(|ops| ops.contains(*op));
                permit(Capability::Bridge((*op).clone()), declared)
            })
            .cloned()
            .collect();
        let exports = request
            .exports
            .iter()
            .filter(|name| permit(Capability::Export((*name).clone()), installed))
            .cloned()
            .collect();
        let replacement = request
            .replace_renderer
            .clone()
            .filter(|name| permit(Capability::ReplaceRenderer(name.clone()), installed));
        ExecutionProfile {
            run_on_open,
            network,
            tainted_actions,
            settings,
            bridge,
            exports,
            replacement,
            grants,
            vault_authored,
            untrusted_bytes,
            refused,
        }
    }
}

impl super::UiDefine {
    /// A local declaration alone never installs a native component. Bind consent
    /// to both the exact definition bytes and the renderer slot being replaced.
    pub fn platform_binding(
        &self,
        authority: &ExecutionAuthority,
    ) -> crate::Result<super::GeneratedUiComponentSchema> {
        let artifact = self.artifact_id();
        if authority.grant(&artifact, Capability::Install).is_none()
            || authority
                .grant(
                    &artifact,
                    Capability::ReplaceRenderer(self.name.as_str().into()),
                )
                .is_none()
        {
            return Err(crate::Error::InvalidConfig(
                "platform binding requires install consent and a renderer Grant".into(),
            ));
        }
        Ok(self.component())
    }

    pub fn artifact_id(&self) -> String {
        let bytes = serde_json::to_vec(self).expect("definition is data");
        core_pack_api::base::fingerprint::Id::of(
            crate::PURPOSE_FINGERPRINT,
            &[b"ui.define", &bytes],
        )
        .to_hex()
    }
}
