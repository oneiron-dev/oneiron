"""Audit the actual seat chosen by the move-in checks; no host, account or keys needed."""
from pathlib import Path
import re
import unittest

class MoveIn(unittest.TestCase):
    def test_steps_do_not_hand_the_owner_socket_to_the_attached_company(self):
        offenders = []
        for step in (1, 3, 4):
            p = Path(f'tools/m2/step{step}.sh')
            for n, line in enumerate(p.read_text().splitlines(), 1):
                if 'env -i' in line and '--as' in line and re.search(r'ONEIRON_DOOR=[^ ]*\.keys/door', line):
                    offenders.append(f'{p}:{n}')
        self.assertEqual(offenders, [], 'agent session config must point only to its own side of the door')

if __name__ == '__main__':
    unittest.main()
