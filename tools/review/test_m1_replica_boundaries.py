"""Contract comparison on source; no messages, files of a vault, or remote endpoints are used."""
from pathlib import Path
import unittest

def code(path):
    return '\n'.join(l for l in Path(path).read_text().splitlines() if not l.lstrip().startswith('//'))

class ReplicaBoundaries(unittest.TestCase):
    def test_peer_binding_survives_the_handoff(self):
        source = code('hosts/node/src/outside/door_path.rs')
        send = source[source.index('fn send(&mut self'):source.index('fn take(&mut self')]
        self.assertFalse('give(&door, from, &units)' in send and
                         'BTreeMap<MachineId, PathBuf>' in source and
                         'pub fn give(door: &Path, from: MachineId, messages:' in source,
                         'the transport has a path and an unverified name, not an authenticated peer binding')

    def test_both_row_capsule_entries_observe_vault_end(self):
        s = code('core/core-gate/src/sealed_row.rs')
        for method in ('pub fn seal_row_for', 'pub fn open_sealed_row'):
            body = s.split(method, 1)[1].split('\n    }',1)[0]
            with self.subTest(method=method):
                self.assertIn('self.serves()?', body, 'no end-state check at the row capsule entry')

if __name__ == '__main__':
    unittest.main()
