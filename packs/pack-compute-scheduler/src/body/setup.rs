//! What the Owner would do to let an account in, step by step. It is written from the ask alone: it reads no row, names
//! no secret, and does none of it.

use super::{Entry, answer, refuse};
use crate::forms::kit::whole;
use crate::forms::seen::{SetupAsk, SetupDraft, SetupStep};
use crate::forms::{BillUnitClass, FundingTier, V1};
use crate::names::{key, verb, words};
use crate::owner_acts;
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::Batch;

const MISSING: &str = "missing: the Owner enters it himself";

fn step(verb: Name, why: &str, fields: &[(&str, &str)]) -> SetupStep {
    let fields = fields.iter();
    SetupStep {
        verb,
        why: why.into(),
        fields: fields
            .map(|(name, is)| ((*name).into(), (*is).into()))
            .collect(),
    }
}

impl Entry<'_> {
    pub(super) fn draft_setup(&self) -> Result<Answer, Refusal> {
        let a: SetupAsk = self.args()?;
        let bad = |why: &str| refuse(words::BAD_FORM, why);
        whole::text(&a.label, super::catalog::LABEL_MAX)
            .ok_or_else(|| bad("the label is empty, too long or holds a control character"))?;
        if !super::catalog::unit_fits(&a.funding, &a.unit) {
            return Err(bad("this funding is not counted in this unit"));
        }
        let connect = Name::parse(&format!("{}.account.connect", a.provider))
            .map_err(|_| bad("no pack has this name"))?;
        let (provider, unit) = (a.provider.as_str(), a.unit.name.as_str());
        let cash = matches!(a.funding, FundingTier::OnDemandCash { .. });
        let class = match a.unit.class {
            BillUnitClass::Cash => "cash",
            BillUnitClass::Credit => "credit",
            BillUnitClass::ComputeSeconds => "compute seconds",
        };
        let ends = match &a.funding {
            FundingTier::GrantPool { period_end } | FundingTier::FreeMonthly { period_end, .. } => {
                Some(*period_end)
            }
            FundingTier::PromoGrant { expires_at, .. } => Some(*expires_at),
            _ => None,
        };
        let ends = ends.map_or_else(|| MISSING.to_string(), |at| at.0.to_string());
        let mut steps = vec![
            step(
                owner_acts::SECRET_PUT,
                "the login of the account, bound to the provider's own address. No agent sees it",
                &[
                    ("value", MISSING),
                    ("bindings", "every use the provider's pack names"),
                ],
            ),
            step(
                connect,
                "the provider's pack checks the login and says which account it opens",
                &[
                    ("login", "the handle the step before answered"),
                    ("workspace", MISSING),
                ],
            ),
            step(
                owner_acts::LINE_OPEN,
                "the line that pays: one for each balance, never cash and credit on one",
                &[("class", class), ("unit", unit)],
            ),
            step(
                verb::POLICY_PUT,
                "the floors, the longest run and the caps every draw is held to",
                &[
                    ("cash_allowed", if cash { "true" } else { "false" }),
                    ("stop_new_floor", MISSING),
                    ("end_all_floor", MISSING),
                    ("volume_cap_bytes", MISSING),
                ],
            ),
            step(
                verb::ACCOUNT_BIND,
                "the account as the scheduler may use it; accounts that share a balance share its billing domain",
                &[
                    ("provider", provider),
                    ("label", &a.label),
                    ("account", "the id the connect answered"),
                    ("provider_binding_commit", "the commit the connect answered"),
                ],
            ),
            step(
                verb::BUCKET_ENROLL,
                "the credit itself, and what the Owner saw with his own eyes: no card, no automatic top-up",
                &[
                    ("provider", provider),
                    ("unit", unit),
                    ("granted", MISSING),
                    ("closes_at", &ends),
                    ("owner_attests", MISSING),
                ],
            ),
        ];
        if !cash {
            steps.push(step(
                verb::DRAW_RULE_PUT,
                "who may draw on it with no further ask, and how much in one act",
                &[("subject", MISSING), ("per_act_max", MISSING)],
            ));
        }
        let mut settings = vec![(key::PROVIDERS_ALLOWED, provider), (key::ENABLED, "true")];
        if cash {
            settings.push((key::CASH_CAP, MISSING));
            settings.push((key::CASH_ENABLED, "true"));
        }
        steps.extend(settings.into_iter().map(|(name, is)| {
            let why = "nothing is placed there until this is set";
            step(
                owner_acts::SETTING_SET,
                why,
                &[("key", name.as_str()), ("value", is)],
            )
        }));
        Ok(answer(&SetupDraft { v: V1, steps }, Batch::new()))
    }
}
