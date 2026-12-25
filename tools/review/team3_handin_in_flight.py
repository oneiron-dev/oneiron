"""A LANDING OUTCOME OVERWRITES A HAND-IN REPLACED IN FLIGHT (inside landing, after t2-08).
While program.land runs for head H1, the holder hands the same work id in again at head H2 (the ordinary move after a
failed run). program.hand_in writes a fresh landing row for H2 (target and remote cleared, receipt none:
packs/pack-program/src/body.rs:260-284). The first landing's outcome then writes THAT row (body.rs:451-468): state
landed, commit C1 (H1's squash), while the row's head and branch are H2's, its receipt is gone and its target is none.
So the record that stands after the first acknowledgement, before any retry, claims H2 landed at a commit whose tree
does not hold H2. This test takes that standing record first, and only then makes the explicit retry. Because hand_in
cleared target/remote, the retry is NOT deduplicated by landed_already (body.rs:399-404): it should land H2 and repair
the record. The test checks both: the intermediate record is not false, and the retry really lands the replacement
(commit, receipt and the file on the target), rather than claiming that a retry is harmless.
Scratch vault only; the push is acknowledged by a shim, no remote is reached.
"""
import importlib.util, json, os, subprocess, time, unittest
from pathlib import Path

def landing_module():
    here = Path(__file__).resolve()
    for parent in here.parents:
        f = parent / 'tools' / 'review' / 'test_team_landing.py'
        if f.exists():
            spec = importlib.util.spec_from_file_location('teamlanding', f)
            m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m); return m
    tree = os.environ.get('ONEIRON_TREE')
    if tree:
        f = Path(tree) / 'tools' / 'review' / 'test_team_landing.py'
        spec = importlib.util.spec_from_file_location('teamlanding', f)
        m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m); return m
    raise SystemExit('no tools/review/test_team_landing.py: set ONEIRON_TREE to the tree')

m = landing_module()

class HandInInFlight(m.Landing):
    def test_the_standing_record_does_not_claim_the_replacement_and_the_retry_lands_it(self):
        shim = self.d / 'shim-bin' / 'git'
        shim.write_text(
            '#!/bin/sh\n'
            'if [ "$1" = push ]; then\n'
            '  : > "$TEAM_SHIM_DIR/push-started"\n'
            '  i=0\n'
            '  while [ ! -e "$TEAM_SHIM_DIR/push-go" ] && [ "$i" -lt 1200 ]; do i=$((i+1)); sleep 0.1; done\n'
            '  echo ack >> "$TEAM_SHIM_DIR/acks"\n'
            '  exit 0\n'
            'fi\n'
            'exec /usr/bin/git "$@"\n')
        shim.chmod(0o755)
        self.git('checkout', '-q', '-b', 'row/one')
        (self.repo / 'one.txt').write_text('one\n')
        h1 = self.commit('the first head')
        wt1 = self.worktree('one', h1)
        run1 = self.run_under('w-replace', wt1, 'true', '')
        self.assertTrue(run1['passed'], 'the first control run did not pass: %r' % run1)
        self.handed_in('w-replace', 'row/one', h1)
        self.git('checkout', '-q', 'main')
        self.git('checkout', '-q', '-b', 'row/two')
        (self.repo / 'two.txt').write_text('two\n')
        h2 = self.commit('the second head')
        wt2 = self.worktree('two', h2)
        run2 = self.run_under('w-replace', wt2, 'true', '')
        self.assertTrue(run2['passed'], 'the replacement run did not pass: %r' % run2)
        args = dict(work='w-replace', target='main', remote=str(self.remote), private='')
        first = subprocess.run([m.trees_program(), 'call', 'program.land', '--place', self.place, json.dumps(args)],
                               cwd=self.d, env=self.env, capture_output=True, text=True, timeout=120)
        self.assertEqual(first.returncode, 0, 'the first landing was refused: %s' % (first.stderr[:300] + first.stdout[:300]))
        for _ in range(300):
            if (self.d / 'push-started').exists(): break
            time.sleep(.1)
        self.assertTrue((self.d / 'push-started').exists(), 'the first landing never reached its push')
        rc, out, err = self.call_raw('program.hand_in', dict(work='w-replace', repo=str(self.repo), branch='row/two', head=h2))
        accepted = rc == 0 and json.loads(out).get('output', {}).get('reads') == 'handed-in'
        # release the first acknowledgement only; take the standing record BEFORE any retry
        (self.d / 'push-go').write_text('go')
        mid, stable = None, 0
        for _ in range(600):
            mid = self.call('program.landing', 'w-replace')
            if mid['reads'] != 'landing':
                stable += 1
                if stable >= 20: break
            else:
                stable = 0
            time.sleep(.1)
        self.assertNotEqual(mid['reads'], 'landing', 'the first landing did not end in 60 s: %r' % mid)
        main_mid = self.git('rev-parse', 'main')
        two_mid = subprocess.run(['/usr/bin/git', '-C', str(self.repo), 'show', 'main:two.txt'], capture_output=True, text=True)
        print('standing record after the first acknowledgement, before any retry: reads=%r commit=%r head=%r branch=%r '
              'target=%r receipt=%r; main=%s two.txt=%r'
              % (mid['reads'], mid.get('commit'), mid.get('head'), mid.get('branch'), mid.get('target'), mid.get('receipt'),
                 main_mid[:12], two_mid.stdout.strip() if two_mid.returncode == 0 else None))
        wrong_mid = (mid['reads'] == 'landed' and mid.get('head') == h2 and
                     (mid.get('commit') != main_mid or two_mid.returncode != 0))
        if not accepted:
            self.handed_in('w-replace', 'row/two', h2)  # refusing the concurrent replacement is safe, too
        # Only after reading the standing record do we land the second hand-in.
        rc, out, err = self.call_raw('program.land', args)
        self.assertEqual(rc, 0, 'the explicit retry of the replacement was refused: %s' % (out[:300] + err[:300]))
        retry = json.loads(out).get('output', {}) if out.strip().startswith('{') else {}
        last = None
        for _ in range(600):
            last = self.call('program.landing', 'w-replace')
            if last['reads'] != 'landing': break
            time.sleep(.1)
        main_after = self.git('rev-parse', 'main')
        two_after = subprocess.run(['/usr/bin/git', '-C', str(self.repo), 'show', 'main:two.txt'], capture_output=True, text=True)
        print('after the explicit retry: retry_reads=%r reads=%r commit=%r head=%r target=%r receipt=%r; main=%s two.txt=%r'
              % (retry.get('reads'), last['reads'], last.get('commit'), last.get('head'), last.get('target'),
                 last.get('receipt'), main_after[:12], two_after.stdout.strip() if two_after.returncode == 0 else None))
        self.assertEqual(two_after.returncode, 0,
                         'the explicit retry of the replacement did not land it: main holds no two.txt (record=%r, retry=%r).'
                         % (last, retry))
        self.assertEqual(last['reads'], 'landed')
        self.assertEqual(last.get('commit'), main_after,
                         'the record names %r, not the target %s that now holds the replacement' % (last.get('commit'), main_after[:12]))
        self.assertEqual(last.get('receipt'), run2['receipt'],
                         'the landed record does not name the replacement run\'s receipt %r: %r' % (run2['receipt'], last))
        self.assertFalse(wrong_mid, 'before the retry, the record said H2 landed but its tree was H1')

# the base harness has its own cases; this module runs exactly one method (see the command in landing-notes.md)
for _n in [n for n in dir(m.Landing) if n.startswith('test_')]:
    setattr(HandInInFlight, _n, None)

if __name__ == '__main__':
    unittest.main()
