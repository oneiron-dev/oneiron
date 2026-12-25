"""A SessionStart without prompt text opens its turn, and the end of the same session completes that turn (row
t07-start-opens-turn). Public CLI, a scratch host of its own (tools/review/test_m2_builder.py's harness): no trial vault,
no standing vault. The program is tools/m1/trees_program.py's: M1_PROGRAM, else this tree's."""
import importlib.util, json, subprocess, sys, unittest
from pathlib import Path

here = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('m2builder', here.parent / 'review' / 'test_m2_builder.py')
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)

OPENED = "turn started with the vault's recall"


class StartOpensTurn(unittest.TestCase):
    setUp = m.Builder.setUp; cli = m.Builder.cli; call = m.Builder.call

    def hook(self, event, room, payload):
        r = subprocess.run([m.trees_program(), 'hook', event, '--place', self.place, '--room', room], cwd=self.d, env=self.env,
                           input=json.dumps(payload), capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 0, 'hook %s exited %d' % (event, r.returncode))
        self.assertFalse(r.stderr, 'hook %s said: %s' % (event, r.stderr[:240]))
        return r.stdout

    def turns(self, room):
        return self.call('talk.read.room', dict(room=room, after=None, rows=8))['turns']

    def test_the_end_of_the_session_completes_the_turn_its_start_opened(self):
        for pack in ('notes', 'talk'): self.cli('install', pack)
        room = self.call('scope.make_room', None)
        session = 'cc-session-without-prompt'
        self.hook('start', room, {'hook_event_name': 'SessionStart', 'session_id': session, 'source': 'startup'})
        turns = self.turns(room)
        self.assertEqual(len(turns), 1, 'the start without prompt opened %d turns, not one' % len(turns))
        opened = turns[0]['messages'][0]['text']
        self.assertEqual(turns[0]['end'], 'Incomplete')
        self.assertTrue(opened.startswith(OPENED), 'the open turn does not begin as a start opens it: %r' % opened[:120])
        self.assertIn('\nsession: %s\n' % session, opened, 'the open turn does not name its session: %r' % opened[:200])
        said = 'the receipts of page 3 are read, 19 lines kept'
        out = self.hook('end', room, {'hook_event_name': 'Stop', 'session_id': session, 'last_assistant_message': said})
        self.assertIn('kept turn %s in room' % turns[0]['turn'], out, 'the end did not keep the turn its start opened: %r' % out[:200])
        after = self.turns(room)
        self.assertEqual(len(after), 1, 'after the end the room holds %d turns, not one' % len(after))
        self.assertEqual(after[0]['turn'], turns[0]['turn'])
        self.assertEqual(after[0]['end'], 'Complete', 'the end left the turn %s' % after[0]['end'])
        self.assertIn(said, ' '.join(x.get('text') or '' for x in after[0]['messages']))


if __name__ == '__main__':
    unittest.main()
