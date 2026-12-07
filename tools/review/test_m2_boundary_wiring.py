"""Defensive, read-only checks of wiring. No client connects or runs a workload."""
import unittest
from pathlib import Path
ROOT = Path(__file__).resolve().parents[2]
def read(p): return (ROOT/p).read_text()

class Boundary(unittest.TestCase):
    def test_scoped_seat_launch_has_a_scoped_os_principal(self):
        decl=read('packs/pack-program/src/lib.rs'); port=read('hosts/node/src/outside/process.rs')
        member=decl.split('role_presets: vec![RolePreset { role: MEMBER',1)[1].split('}',1)[0]
        launch=port.split('let mut command = Command::new(',1)[1].split('match command.spawn()',1)[0]
        # A seat bound to a place is not itself a host-OS account. The scope must survive the transition.
        unscoped='verbs::RUN' in member and 'command.arg("-c").arg(&asked.command)' in launch and '.uid(' not in launch and '.pre_exec(' not in launch
        self.assertFalse(unscoped, 'place-scoped member launch uses the vault process identity')

    def test_pending_signatures_use_the_seat_identity_for_readout(self):
        src=read('hosts/node/src/door.rs');gate=read('core/core-gate/src/call.rs')
        branch=src.split('"acts_to_sign" =>',1)[1].split('\n',1)[0]
        readout=src.split('fn door_acts_to_sign(',1)[1].split('\n    }',1)[0]
        bare=('self.door_acts_to_sign(&params)' in branch and 'self.gate.acts_to_sign(call_id(params))' in readout
              and 'acts_to_sign(&self, call: CallId)' in gate)
        self.assertFalse(bare, 'pending act readout uses a call identifier but no seat principal')

    def test_landing_binds_a_run_receipt_to_the_hand_in(self):
        src=read('packs/pack-program/src/body.rs'); hand=src.split('fn hand_in(',1)[1].split('fn land(',1)[0]
        before_dispatch=src.split('fn land(',1)[1].split('core.call_port(',1)[0]
        self.assertFalse('let _ = view;' in hand and 'view.get(&landing_key(' in before_dispatch and 'run_key(' not in before_dispatch and 'receipt' not in before_dispatch,
                         'hand-in and dispatch consult no run or test receipt')

if __name__=='__main__': unittest.main()
