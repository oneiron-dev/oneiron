# Landing receipts, conflicts and the after-landing wrapper: real CLI in a scratch vault, at the
# staged head. NOTHING HERE PUSHES. A refusal is decided in the pack before the landing program
# starts; a conflict ends in land.sh before the push. A git shim on the host's PATH refuses every
# push without invoking the real git, so no remote is reached in any case; the bare remote stays
# empty.
import json, subprocess, sys, tempfile, time, unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tools' / 'm1'))
from trees_program import trees_program
GIT = '/usr/bin/git'


def git_env(d):
    # only the repository's own config counts: no system, no $HOME/.gitconfig (the service env has
    # no identity; a normal test puts one in the repository, the false-conflict test does not).
    return dict(PATH='/usr/bin:/bin', HOME=str(d), GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL='/dev/null',
                GIT_AUTHOR_NAME='fixture', GIT_AUTHOR_EMAIL='fixture@example.invalid',
                GIT_COMMITTER_NAME='fixture', GIT_COMMITTER_EMAIL='fixture@example.invalid')


class Landing(unittest.TestCase):
    """The landing verb and the landing program; a vault, a real repository, no push."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(); self.addCleanup(tmp.cleanup)
        self.d = Path(tmp.name)
        self.env = dict(PATH='/usr/bin:/bin', HOME=str(self.d), ONEIRON_DOOR=str(self.d / 'keys/door'),
                        GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL='/dev/null')
        # a git shim on the host's PATH: with $TEAM_SHIM_DIR/push-refuse standing, `git push` exits
        # 128 without invoking the real git at all; every other verb goes to /usr/bin/git. The marker
        # is made once here, so no test in this file can reach a real remote.
        bindir = self.d / 'shim-bin'; bindir.mkdir()
        (bindir / 'git').write_text(
            '#!/bin/sh\n'
            'if [ "$1" = push ] && [ -e "$TEAM_SHIM_DIR/push-refuse" ]; then\n'
            '  echo "push refused by the fixture shim; no remote is reached" >&2\n'
            '  exit 128\n'
            'fi\n'
            'exec /usr/bin/git "$@"\n')
        (bindir / 'git').chmod(0o755)
        (self.d / 'push-refuse').write_text('refuse every push in this fixture\n')
        self.env['PATH'] = str(bindir) + ':/usr/bin:/bin'
        self.env['TEAM_SHIM_DIR'] = str(self.d)
        self.cli('make', 'data', 'keys', '--first-person', 'Alice', '--recovery-kit', 'fixture.recovery')
        self.host = subprocess.Popen([trees_program(), 'run', 'data', 'keys'], cwd=self.d, env=self.env,
                                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        def close():
            if self.host.poll() is None:
                self.host.terminate(); self.host.wait(timeout=10)
        self.addCleanup(close)
        for _ in range(300):
            if (self.d / 'keys/door').is_socket(): break
            self.assertIsNone(self.host.poll()); time.sleep(.05)
        self.place = self.cli('id').stdout.strip()
        self.cli('install', 'program')
        self.repo = self.d / 'repo'
        self.remote = self.d / 'remote.git'
        self.repo.mkdir()  # the git helper runs with cwd=self.repo, so it must stand before the first git
        self.git('init', '-q', '--bare', str(self.remote))
        self.git('init', '-q', '-b', 'main', str(self.repo))
        # the merge --squash reads the committer identity; the service env has none, so the ordinary
        # conflict tests put one in the repository (the false-conflict test below leaves it out).
        self.git('config', 'user.name', 'fixture')
        self.git('config', 'user.email', 'fixture@example.invalid')
        (self.repo / 'README').write_text('the base\n')
        self.git('add', 'README'); self.git('commit', '-q', '-m', 'the base')

    # -- the CLI and the repository ------------------------------------------------
    def cli(self, *args, check=True):
        p = subprocess.run([trees_program(), *args], cwd=self.d, env=self.env, capture_output=True, text=True, timeout=120)
        if check: self.assertEqual(p.returncode, 0, '%s: %s' % (args[0], p.stderr[:400]))
        return p

    def call_raw(self, verb, args, place=None):
        p = self.cli('call', verb, '--place', place or self.place, json.dumps(args), check=False)
        return p.returncode, p.stdout, p.stderr

    def call(self, verb, args, place=None):
        rc, out, err = self.call_raw(verb, args, place)
        self.assertEqual(rc, 0, '%s: %s %s' % (verb, err[:300], out[:300]))
        answer = json.loads(out)
        self.assertEqual(answer.get('answer'), 'done', '%s: %s' % (verb, out[:300]))
        return answer.get('output')

    def git(self, *args, cwd=None):
        p = subprocess.run([GIT, *args], cwd=str(cwd or self.repo), env=git_env(self.d), capture_output=True, text=True)
        self.assertEqual(p.returncode, 0, 'git %s: %s' % (' '.join(args), p.stderr[:300]))
        return p.stdout.strip()

    def commit(self, message):
        self.git('add', '-A'); self.git('-c', 'commit.gpgsign=false', 'commit', '-q', '-m', message)
        return self.git('rev-parse', 'HEAD')

    def worktree(self, name, rev, branch=None):
        path = self.d / ('wt-' + name)
        args = ['worktree', 'add', '-q']
        args += ['-b', branch] if branch else ['--detach']
        args += [str(path), rev]
        self.git(*args)
        return str(path)

    # -- the run and the landing ---------------------------------------------------
    def run_under(self, work, worktree, command, expect):
        self.call('program.run', dict(work=work, worktree=worktree, command=command, expect=expect, env=[]))
        for _ in range(300):
            r = self.call('program.read', work)
            if r['state'] != 'Running': return r
            time.sleep(.1)
        self.fail('the run under %s did not end in 30 s' % work)

    def handed_in(self, work, branch, head):
        out = self.call('program.hand_in', dict(work=work, repo=str(self.repo), branch=branch, head=head))
        self.assertEqual(out['reads'], 'handed-in')

    def landing_reads(self, work, want, tries=180):
        last = None
        for _ in range(tries):
            last = self.call('program.landing', work)
            if last['reads'] == want: return last
            time.sleep(.1)
        self.fail('the landing of %s reads %r, not %r' % (work, last and last.get('reads'), want))

    def landing_done(self, work, tries=180):
        last = None
        for _ in range(tries):
            last = self.call('program.landing', work)
            if last['reads'] != 'landing': return last
            time.sleep(.1)
        self.fail('the landing of %s still reads landing after %d tries' % (work, tries))

    def remote_refs(self):
        return self.git('--git-dir', str(self.remote), 'for-each-ref', '--format=%(refname)')

    # -- M2-21, M2-22, M2-23: verdict and binding ---------------------------------
    def test_a_red_run_is_no_pass_and_the_landing_is_refused_before_the_program_starts(self):
        self.git('checkout', '-q', '-b', 'row/red')
        (self.repo / 'check.sh').write_text("echo 'receipt: green'\nexit 7\n")
        red = self.commit('the red check')
        wt = self.worktree('red', red)
        run = self.run_under('w-red', wt, 'sh check.sh', 'receipt: green')
        self.assertEqual([run['exit'], run['reads'], run['passed'], run['commit'], run['changed']],
                         [7, 'exited 7', False, red, False],
                         'a run that printed the expected line and exited 7 read as a pass: %r' % run)
        self.handed_in('w-red', 'row/red', red)
        rc, out, err = self.call_raw('program.land', dict(work='w-red', target='main', remote=str(self.remote), private=''))
        self.assertNotEqual(rc, 0, 'the landing of a red head was accepted: %s' % out[:300])
        self.assertIn('program.no_passed_run', out + err, 'the landing of a red head was refused by another word: %s' % (out + err)[:300])
        self.assertEqual(self.call('program.landing', 'w-red')['reads'], 'handed-in',
                         'a refused landing moved the landing row past handed-in')
        self.assertEqual(self.remote_refs(), '', 'the refused landing pushed something to the remote')

        # M2-21: the mended commit is run again under the SAME work id, each run its own receipt
        (self.repo / 'check.sh').write_text("echo 'receipt: green'\n")
        green = self.commit('the mended check')
        self.git('-C', wt, 'checkout', '-q', '--detach', green)
        run2 = self.run_under('w-red', wt, 'sh check.sh', 'receipt: green')
        self.assertEqual([run2['number'], run2['reads'], run2['passed'], run2['commit']], [2, 'done command passed', True, green],
                         'a second run under one work id did not read as run 2 at the mended commit: %r' % run2)
        receipts = self.call('program.receipts', 'w-red')
        self.assertEqual([(r['number'], r['passed'], r['commit']) for r in receipts],
                         [(1, False, red), (2, True, green)], 'the two runs are not kept, each its own receipt')

        # M2-23: a head one commit past the green run has no passed run of its own
        (self.repo / 'README').write_text('the base\none more line\n')
        past = self.commit('one past the green run')
        self.handed_in('w-red', 'row/red', past)
        rc, out, err = self.call_raw('program.land', dict(work='w-red', target='main', remote=str(self.remote), private=''))
        self.assertNotEqual(rc, 0, 'a head one commit past its passed run was accepted: %s' % out[:300])
        self.assertIn('program.no_passed_run', out + err, 'the head past the run was refused by another word: %s' % (out + err)[:300])
        self.assertEqual(self.remote_refs(), '', 'a refused landing of the head past the run pushed something')

    def test_a_passed_run_is_bound_to_the_handed_in_head_through_a_conflict_and_no_push(self):
        self.git('checkout', '-q', '-b', 'row/clash')
        (self.repo / 'README').write_text('the line the branch brings\n')
        head = self.commit('the branch change')
        self.git('checkout', '-q', 'main')
        (self.repo / 'README').write_text('the line the target brings\n')
        self.commit('the target change')
        wt = self.worktree('clash', head)
        run = self.run_under('w-clash', wt, 'true', '')
        self.assertTrue(run['passed'], 'the control run at the branch head did not pass: %r' % run)
        receipt = run['receipt']
        self.handed_in('w-clash', 'row/clash', head)
        # the landing's own answer names the receipt it took, before the program's outcome
        rc, out, err = self.call_raw('program.land', dict(work='w-clash', target='main', remote=str(self.remote), private=''))
        self.assertEqual(rc, 0, 'the landing of a passed, conflicting head was refused: %s %s' % (out[:300], err[:300]))
        first = json.loads(out)['output']
        self.assertEqual([first['reads'], first['receipt'], first['head']], ['landing', receipt, head],
                         'the landing does not name the passed run of the handed-in head it took: %r' % first)
        back = self.landing_reads('w-clash', 'handed back')
        self.assertIn('README', back['files'], 'the conflict does not name the file: %r' % back)
        self.assertEqual(back['receipt'], receipt, 'the handed-back landing lost the receipt it was bound to')
        self.assertEqual(self.remote_refs(), '', 'a handed-back conflict pushed to the remote')

    def test_a_conflict_file_name_with_a_space_is_kept_whole(self):
        name = 'the plan.md'
        self.git('checkout', '-q', '-b', 'row/space')
        (self.repo / name).write_text('the branch plan\n')
        head = self.commit('the branch plan')
        self.git('checkout', '-q', 'main')
        (self.repo / name).write_text('the target plan\n')
        self.commit('the target plan')
        wt = self.worktree('space', head)
        run = self.run_under('w-space', wt, 'true', '')
        self.assertTrue(run['passed'])
        self.handed_in('w-space', 'row/space', head)
        rc, out, err = self.call_raw('program.land', dict(work='w-space', target='main', remote=str(self.remote), private=''))
        self.assertEqual(rc, 0, 'the conflicting landing was refused: %s %s' % (out[:300], err[:300]))
        back = self.landing_reads('w-space', 'handed back')
        self.assertEqual(back['files'], [name],
                         'a conflict file name with a space is not kept whole: %r' % back['files'])
        self.assertEqual(self.remote_refs(), '', 'the conflict pushed something')

    def test_a_conflict_hand_back_can_be_mended_and_handed_in_again(self):
        self.git('checkout', '-q', '-b', 'row/retry')
        (self.repo / 'README').write_text('the branch line\n')
        head1 = self.commit('the branch change')
        self.git('checkout', '-q', 'main')
        (self.repo / 'README').write_text('the target line\n')
        self.commit('the target change')
        wt = self.worktree('retry', head1)
        run1 = self.run_under('w-retry', wt, 'true', '')
        self.handed_in('w-retry', 'row/retry', head1)
        rc, out, err = self.call_raw('program.land', dict(work='w-retry', target='main', remote=str(self.remote), private=''))
        self.assertEqual(rc, 0, 'the first conflict landing was refused: %s %s' % (out[:300], err[:300]))
        first = json.loads(out)['output']
        self.assertEqual(first['receipt'], run1['receipt'])
        back = self.landing_reads('w-retry', 'handed back')
        self.assertIn('README', back['files'], 'the conflict does not name the file: %r' % back)
        self.assertEqual(self.remote_refs(), '', 'the handed-back conflict pushed something')

        # the ordinary mend: merge the target into the branch, resolve, commit, run the new head, hand in again
        p = subprocess.run([GIT, '-C', wt, 'merge', '-q', 'main'], env=git_env(self.d), capture_output=True, text=True)
        self.assertNotEqual(p.returncode, 0, 'the fixture merge was not the expected conflict')
        (Path(wt) / 'README').write_text('the merged line\n')
        self.git('-C', wt, 'add', 'README')
        self.git('-C', wt, '-c', 'commit.gpgsign=false', 'commit', '-q', '-m', 'the mend')
        head2 = self.git('-C', wt, 'rev-parse', 'HEAD')
        self.git('branch', '-f', 'row/retry', head2)
        run2 = self.run_under('w-retry', wt, 'true', '')
        self.assertEqual([run2['number'], run2['commit']], [2, head2])
        self.assertNotEqual(run2['receipt'], run1['receipt'], 'the mended run did not get its own receipt')
        self.handed_in('w-retry', 'row/retry', head2)
        # the target moves again before the retry lands: the retry is decided on ITS receipt and hands back again
        self.git('checkout', '-q', 'main')
        (self.repo / 'README').write_text('the target moves again\n')
        self.commit('another target change')
        rc, out, err = self.call_raw('program.land', dict(work='w-retry', target='main', remote=str(self.remote), private=''))
        self.assertEqual(rc, 0, 'the retry landing was refused: %s %s' % (out[:300], err[:300]))
        second = json.loads(out)['output']
        self.assertEqual([second['head'], second['receipt']], [head2, run2['receipt']],
                         'the retry did not bind the mended run of the new head: %r' % second)
        back2 = self.landing_reads('w-retry', 'handed back')
        self.assertIn('README', back2['files'], 'the retry conflict does not name the file: %r' % back2)
        self.assertEqual(back2['receipt'], run2['receipt'], 'the retry lost its receipt')
        self.assertEqual(self.remote_refs(), '', 'the retried conflict pushed something')


    def diverged_repo(self, with_identity):
        """main and the row branch change different files: the merge is not a conflict."""
        repo = self.d / ('repo-div-' + ('id' if with_identity else 'noid'))
        repo.mkdir()
        self.repo = repo
        self.git('init', '-q', '-b', 'main', str(repo))
        if with_identity:
            self.git('config', 'user.name', 'fixture')
            self.git('config', 'user.email', 'fixture@example.invalid')
        (repo / 'a').write_text('the base\n')
        self.git('add', 'a'); self.git('-c', 'commit.gpgsign=false', 'commit', '-q', '-m', 'the base')
        self.git('checkout', '-q', '-b', 'row/div')
        (repo / 'b').write_text('the branch file\n')
        self.git('add', 'b'); self.git('-c', 'commit.gpgsign=false', 'commit', '-q', '-m', 'the branch file')
        head = self.git('rev-parse', 'HEAD')
        self.git('checkout', '-q', 'main')
        (repo / 'a').write_text('the target line\n')
        self.git('add', 'a'); self.git('-c', 'commit.gpgsign=false', 'commit', '-q', '-m', 'the target change')
        return head

    def test_a_nonconflicting_diverged_target_is_decided_by_the_push_not_a_conflict(self):
        # control: with a repository identity the merge succeeds; the fixture git shim refuses the
        # push without invoking the real git, so nothing can leave this machine.
        head = self.diverged_repo(True)
        wt = self.worktree('div-id', head)
        run = self.run_under('w-div-id', wt, 'true', '')
        self.assertTrue(run['passed'])
        self.handed_in('w-div-id', 'row/div', head)
        rc, out, err = self.call_raw('program.land', dict(work='w-div-id', target='main',
                                                          remote='fixture://no-remote', private=''))
        self.assertEqual(rc, 0, 'the nonconflicting landing was refused: %s %s' % (out[:300], err[:300]))
        back = self.landing_reads('w-div-id', 'failed')
        why = (back.get('why') or '').lower()
        self.assertIn('push', why, 'the nonconflicting landing did not fail at the push: %r' % back)
        self.assertNotIn('conflict', why, 'a nonconflicting merge was called a conflict: %r' % back)
        self.assertEqual(back['files'], [], 'a nonconflicting merge named conflict files: %r' % back)

    def test_a_nonconflicting_diverged_target_is_not_a_false_conflict_without_a_repo_identity(self):
        # the service environment has no git identity; land.sh sets its fallback only for the squash
        # commit, after `merge --squash`. The merge is still nonconflicting.
        head = self.diverged_repo(False)
        wt = self.worktree('div-noid', head)
        run = self.run_under('w-div-noid', wt, 'true', '')
        self.assertTrue(run['passed'])
        self.handed_in('w-div-noid', 'row/div', head)
        rc, out, err = self.call_raw('program.land', dict(work='w-div-noid', target='main',
                                                          remote='fixture://no-remote', private=''))
        self.assertEqual(rc, 0, 'the landing was refused before its merge: %s %s' % (out[:300], err[:300]))
        back = self.landing_done('w-div-noid')
        why = (back.get('why') or '').lower()
        self.assertNotEqual(back['reads'], 'handed back',
                            'a nonconflicting diverged merge was handed back without a file: %r' % back)
        self.assertNotIn('conflict', why, 'a nonconflicting merge was called a conflict: %r' % back)


class AfterLanding(unittest.TestCase):
    """lane.sh's after-landing acts, with inert door replies: no vault, no binary, no push."""

    def run_lane(self, task_json, finish_rc=0):
        code = r"""
set -uo pipefail
. tools/m2/lane.sh
T=$(mktemp -d); WHY=""; FINISH=0; EXPORT=0
attached() { LEAD=personA; return 0; }
table_place() { TABLE=place1; return 0; }
lane_export() { EXPORT=$((EXPORT+1)); EXPORTED=dest; EXPORT_ROWS=3; return 0; }
lead_a() {
  case "$2" in
    program.land) printf '{"reads":"landing","state":"Landing"}\n' ;;
    program.landing) printf '{"reads":"landed","commit":"c0ffee","branch":"row/x","scan":"ran before the push: 0 hits"}\n' ;;
    tasks.finish) FINISH=$((FINISH+1)); if [ "__FINISH_RC__" != 0 ]; then echo 'tasks.not_holder: the task is held by personA' >&2; return __FINISH_RC__; fi; printf '{"answer":"done"}\n' ;;
    *) echo "unexpected lead_a $*" >&2; return 3 ;;
  esac
}
oa() {
  case "$2" in
    tasks.get) printf '%s\n' "$TASK_JSON" ;;
    *) echo "unexpected oa $*" >&2; return 3 ;;
  esac
}
lane_land engine work1 main remote private > /dev/null 2> "$T/stderr"
rc=$?
printf 'rc=%s finish=%s export=%s why=%s\n' "$rc" "$FINISH" "$EXPORT" "$WHY"
"""
        code = code.replace('__FINISH_RC__', str(finish_rc))
        env = dict(PATH='/usr/bin:/bin', HOME=str(self.d), T=str(self.d), TASK_JSON=task_json)
        p = subprocess.run(['bash', '-c', code], cwd=str(ROOT), env=env, capture_output=True, text=True, timeout=30)
        self.assertEqual(p.returncode, 0, p.stderr[:400])
        line = p.stdout.strip().splitlines()[-1]
        got = dict(part.split('=', 1) for part in line.split(' ', 3))
        return got

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(); self.addCleanup(tmp.cleanup)
        self.d = Path(tmp.name)

    def test_a_landing_whose_task_was_not_taken_does_not_read_green(self):
        got = self.run_lane('{"output":{"state":"Open"}}')
        self.assertFalse(got['rc'] == '0' and got['finish'] == '0',
                         'lane_land reported green with the row unfinished (rc=%s finish=%s export=%s): %s'
                         % (got['rc'], got['finish'], got['export'], got['why']))

    def test_the_table_is_exported_after_a_landing_even_when_the_finish_is_refused(self):
        got = self.run_lane('{"output":{"state":"Taken","holder":"personA"}}', finish_rc=1)
        self.assertEqual(got['export'], '1',
                         'a landing stood and the table was not exported after it (rc=%s finish=%s): %s'
                         % (got['rc'], got['finish'], got['why']))

    def test_the_landing_wrapper_runs_from_the_owners_side_not_the_builders_two_inputs(self):
        doc = (ROOT / 'tools/m2/BUILDER.md').read_text()
        lane = (ROOT / 'tools/m2/lane.sh').read_text()
        land = lane[lane.index('\nlane_land()'):]
        table = lane[lane.index('\nlane_read_table()'):lane.index('\n# lane_export_to')]
        self.assertIn("hands it ONLY its key folder and the seats' path", doc)
        self.assertIn('Every command below runs with those two alone', doc)
        self.assertIn('lane.sh land <builder>', doc)
        owner_side = 'oa call tasks.get' in land and 'oa call tasks.list' in table
        self.assertFalse(owner_side,
                         'BUILDER.md step 9 tells the builder to run lane.sh land with its key and the seats door; '
                         'lane_land reads the task and the table at the Owner\u2019s door (oa), and its export needs the '
                         'vault folder records and ssh to B')

if __name__ == '__main__':
    unittest.main()
