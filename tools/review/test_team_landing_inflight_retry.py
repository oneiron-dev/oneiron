"""A retry of program.land while the first landing is still in flight must not start a second landing that
overwrites the landed record. The first landing's program is held at its push by a git shim; the second program.land
call is made while the landing row reads `landing` (as after a lost reply), then the held push is let go. The second
landing draws turn 2 behind the first, finds the branch already on the target, and hands back (`adds nothing`). Nothing
is pushed; the target stands at the first landing's squash commit and holds the branch's file. Green when the landing
record still reads landed at that commit and one push was acknowledged. No real remote is reached: the shim answers the
push itself."""
import importlib.util, json, os, subprocess, time, unittest
from pathlib import Path
spec = importlib.util.spec_from_file_location('teamlanding', Path(__file__).with_name('test_team_landing.py'))
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class Inflight(m.Landing):
    def test_a_retry_while_the_landing_is_in_flight_keeps_the_landed_record(self):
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
        self.git('checkout', '-q', '-b', 'row/inflight')
        (self.repo / 'slow.txt').write_text('a change landed once\n')
        head = self.commit('the change')
        wt = self.worktree('inflight', head)
        run = self.run_under('w-inflight', wt, 'true', '')
        self.assertTrue(run['passed'], 'the control run did not pass: %r' % run)
        self.handed_in('w-inflight', 'row/inflight', head)
        args = dict(work='w-inflight', target='main', remote=str(self.remote), private='')
        # the first landing: its call returns at once, its program waits at the push
        first = subprocess.run([m.trees_program(), 'call', 'program.land', '--place', self.place, json.dumps(args)],
                               cwd=self.d, env=self.env, capture_output=True, text=True, timeout=120)
        self.assertEqual(first.returncode, 0, 'the first landing was refused: %s' % (first.stderr[:300] + first.stdout[:300]))
        for _ in range(300):
            if (self.d / 'push-started').exists():
                break
            time.sleep(.1)
        self.assertTrue((self.d / 'push-started').exists(), 'the first landing never reached its push')
        landing = self.call('program.landing', 'w-inflight')
        self.assertEqual(landing['reads'], 'landing', 'the first landing is not in flight: %r' % landing)
        # the retry, while the first is in flight: the same work, target and remote, as after a lost reply
        rc, out, err = self.call_raw('program.land', args)
        retry = 'rc=%d %s' % (rc, (out + err)[:200].replace('\n', ' '))
        (self.d / 'push-go').write_text('go')
        last, stable = None, 0
        for _ in range(600):
            last = self.call('program.landing', 'w-inflight')
            if last['reads'] != 'landing':
                stable += 1
                if stable >= 20:
                    break
            else:
                stable = 0
            time.sleep(.1)
        main = self.git('rev-parse', 'main')
        content = self.git('show', 'main:slow.txt')
        acks = (self.d / 'acks').read_text().splitlines() if (self.d / 'acks').exists() else []
        print('after an in-flight retry: %s; reads=%r commit=%r why=%r; main=%s slow.txt=%r acks=%d'
              % (retry, last['reads'], last.get('commit'), last.get('why'), main[:12], content, len(acks)))
        self.assertEqual(len(acks), 1, 'the two landings pushed %d times' % len(acks))
        self.assertEqual(content, 'a change landed once', 'the branch\'s file is not on the target')
        self.assertEqual((last['reads'], last.get('commit')), ('landed', main),
                         'a retry while the first landing was in flight left the landing record %r (%r), not '
                         'landed at the target %s; the second landing drew a turn behind the first and found the '
                         'branch already on the target (land.sh:92 sends it back). The work stands on main; the '
                         'record needs the Owner to reconcile it.'
                         % (last['reads'], last.get('why'), main[:12]))


if __name__ == '__main__':
    unittest.main()
