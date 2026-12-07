"""Defensive wiring check of the shared-table handoff. No vault, keys, clients, or writes."""
from pathlib import Path
import unittest
ROOT=Path(__file__).resolve().parents[2]
class Handoff(unittest.TestCase):
    def test_shared_table_hand_in_checks_a_standing_assignment(self):
        prog=(ROOT/'packs/pack-program/src/body.rs').read_text(); decl=(ROOT/'packs/pack-program/src/lib.rs').read_text()
        hand=prog.split('fn hand_in(',1)[1].split('fn land(',1)[0]
        presets=decl.split('role_presets: vec![RolePreset { role: MEMBER',1)[1].split('}',1)[0]
        records=hand[hand.index('let landing ='):];
        no_assignment=('let _ = view;' in hand and 'core:' not in hand.split('Result<Answer',1)[0] and
                       'handed_in_by: cx.actor.id' in records and 'Batch::new().put(' in records)
        self.assertFalse('verbs::HAND_IN' in presets and no_assignment,
                         'table member can submit work; the hand-in body records the signer but consumes no standing assignment or previous hand-in')
if __name__=='__main__':unittest.main()
