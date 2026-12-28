//! Read one member of an unordered map. Project *slots*, not the winning map:
//! neither a missing member nor a disagreement about another member decides this one.

use super::*;
use crate::{CompareRule, ValueType, words};

impl ReadAt {
    /// The member's own value and deciding source. Only a healthy default with no
    /// such member gives `Absent`; unreadable rows and conflicts keep the key's
    /// strictest value and the ordinary walk's evidence.
    pub fn member_in_force(
        &self,
        view: &dyn View,
        keys: &KeyTable,
        key: &Name,
        member: &str,
    ) -> Result<InForce, Refusal> {
        let decl = keys.require(key)?;
        if decl.value_type != ValueType::Map || decl.rule != CompareRule::NotComparable {
            return Err(Refusal::new(
                words::WRONG_TYPE,
                format!("{key} is not an unordered map"),
            ));
        }
        let project = |(read, standing): (SlotRead, SlotStanding)| {
            let projected = match read {
                SlotRead::Value(_) if standing == SlotStanding::Conflict => {
                    // Even an empty strictest map here is not an invitation to walk on.
                    SlotRead::Value(decl.strictest.clone())
                }
                SlotRead::Value(Value::Map(mut map)) => {
                    map.remove(member).map_or(SlotRead::NoRow, SlotRead::Value)
                }
                other => other,
            };
            (projected, standing)
        };
        let slot = |place: &SettingPlace| project(read_slot(view, decl, place));
        let pin = |place: &SettingPlace| project(read_pin_slot(view, decl, place));
        let default = match read_default(view, decl) {
            DefaultRead::Accepted(Value::Map(mut map)) => {
                DefaultRead::Accepted(map.remove(member).unwrap_or(Value::Absent))
            }
            other => other,
        };
        Ok(walk(decl, self, &[], slot, pin, default))
    }
}
