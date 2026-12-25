"""start_recall_current's own case (row hole-start-recall-current; ja-ocr's line of 11:04: the 10:54 start, its words the
order's file name, left out the two result notes its newest turn wrote). Public CLI, its own scratch vault, as the
booked check of M2-15 makes it (tools/review/test_m2_builder.py). Never prints key material."""
import json, subprocess, sys, tempfile, time, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'm1'))
from trees_program import trees_program

QUERY = 'ORDER-BATCH-RUN'

class StartRecallCurrent(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(); self.addCleanup(tmp.cleanup)
        self.d = Path(tmp.name)
        self.env = dict(PATH='/usr/bin:/bin', HOME=str(self.d), ONEIRON_DOOR=str(self.d/'keys/door'))
        self.cli('make', 'data', 'keys', '--first-person', 'Alice', '--recovery-kit', 'fixture.recovery')
        host = subprocess.Popen([trees_program(), 'run', 'data', 'keys'], cwd=self.d, env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        def close():
            host.terminate(); host.wait(timeout=10)
        self.addCleanup(close)
        for _ in range(300):
            if (self.d/'keys/door').is_socket(): break
            self.assertIsNone(host.poll()); time.sleep(.05)
        self.place = self.cli('id').stdout.strip()

    def cli(self, *args, input=None):
        p = subprocess.run([trees_program(), *args], cwd=self.d, env=self.env, input=input, capture_output=True, text=True, timeout=60)
        self.assertEqual(p.returncode, 0, '%s: %s' % (args[0], p.stderr[:300]))
        return p

    def call(self, verb, args):
        ans = json.loads(self.cli('call', verb, '--place', self.place, json.dumps(args)).stdout)
        self.assertEqual(ans['answer'], 'done', verb)
        return ans['output']

    def note(self, kind, title, text):
        return self.call('notes.create', dict(kind=kind, title=title, text=text, tags=[], about=[], source='Observed', written_from=[], origin=None,
                                              overrides={'extraction': None, 'level': None, 'retention': None, 'archive_after_days': None}))['note']

    def start(self, words):
        return self.cli('hook', 'start', '--query', words, '--place', self.place, '--room', self.room)

    def test_a_start_by_the_file_name_recalls_every_result_of_the_newest_turn(self):
        for pack in ('notes', 'talk'): self.cli('install', pack)
        for kind in ('plan', 'decision', 'result'):
            self.call('notes.kind.register', dict(kind=kind, name=kind.title(), extraction='allowed', level='vault', retention='durable', archive_after_days=None))
        self.room = self.call('scope.make_room', None)
        old = self.note('decision', 'Decision 0505 on ' + QUERY, QUERY + ': start from the trial instructions')
        older = self.note('result', 'JO-109c: first tally', 'the first tally of the sample')
        plan = self.note('plan', 'The plan', 'train the small model on the sorted pages, then publish the card')
        for i in range(8):
            self.note('observation', '%s page %d' % (QUERY, i), '%s: page %d of the order read' % (QUERY, i))
        # one turn, opened and kept with the two hook lines, writes a decision and two results that share no word with the start
        self.assertFalse(self.start(QUERY + ' turn 1032').stderr)
        decision = self.note('decision', 'Decision 1032: kanji head first', 'kanji head trains before furigana head')
        results = [self.note('result', 'JO-109d: kanji head accuracy', 'kanji head accuracy rose to 0.93'),
                   self.note('result', 'JO-123: furigana tally', 'furigana recall stayed at 0.84')]
        end = self.cli('hook', 'end', '--place', self.place, '--room', self.room, input='asked: %s turn 1032\ndone and said: two results kept' % QUERY)
        self.assertIn('kept turn', end.stdout)
        res = self.start(QUERY)
        self.assertFalse(res.stderr, res.stderr[:200])
        lines = [l for l in res.stdout.splitlines() if l.startswith('- note ')]
        def line_of(note): return next((l for l in lines if l.startswith('- note %s:' % note)), '')
        self.assertIn('your newest plan', line_of(plan), 'the plan is not recalled as the newest plan: %s' % res.stdout[:600])
        self.assertIn('your newest decision', line_of(decision), 'the newest decision is not recalled: %s' % res.stdout[:600])
        missed = [r for r in results if 'your newest result' not in line_of(r)]
        self.assertFalse(missed, '%d of the 2 results of the newest turn are not recalled as current: %s' % (len(missed), res.stdout[:800]))
        self.assertNotIn('your newest', line_of(older), 'a result written before the newest turn is recalled as current')
        self.assertNotIn('your newest', line_of(old), 'the old decision is recalled as current')
        self.assertEqual(len(lines), len({l.split(':')[0] for l in lines}), 'a note stands twice')

if __name__ == '__main__': unittest.main()
