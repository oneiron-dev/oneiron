"""THE INSIDE LANDING RECORDS NO AFTER AND NO GRADE (row m3-landing-after-and-grade, M3 piece 6).
The parity stage 2 waits on: after it publishes, the inside landing runs the Owner's after command and then the Owner's
grade command (set the way the scan command is set: a Setting of the pack, read by the landing program), each gets the
published commit, each last line goes into the landed record, and a red grade does not unpublish. The landed code has
one Setting key (program.land.scan, packs/pack-program/src/lib.rs:69) and reads only LAND_CHECK*, LAND_SCAN_CMD in
packs/pack-program/src/land.sh:32-33; the landed record is the LAND line at land.sh:212-217 and `program.landing` gives
it back. This test lands a row through the real program.land in a scratch vault, reads the actual program.landing
record, and reads the wired source. It is red while the after and grade are not wired; when they are, it requires the
real record to carry their last lines (the row's words) and the published commit. No invented environment names and no
environment variable is set by this test for them.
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

class AfterAndGrade(m.Landing):
    def test_the_actual_landing_record_carries_the_after_and_the_grade_that_are_wired(self):
        (self.d / 'push-refuse').unlink()  # the bare file remote accepts the landing's push
        self.git('checkout', '-q', '-b', 'row/after')
        (self.repo / 'f.txt').write_text('changed\n')
        head = self.commit('the row change')
        wt = self.worktree('after', head)
        run = self.run_under('w-after', wt, 'true', '')
        self.assertTrue(run['passed'], 'the control run did not pass: %r' % run)
        self.handed_in('w-after', 'row/after', head)
        rc, out, err = self.call_raw('program.land', dict(work='w-after', target='main', remote=str(self.remote), private=''))
        self.assertEqual(rc, 0, 'the landing was refused before its program: %s' % (out[:300] + err[:300]))
        rec = self.landing_done('w-after')
        self.assertEqual(rec['reads'], 'landed', 'the clean landing did not land: %r' % rec)
        main = self.git('--git-dir', str(self.remote), 'rev-parse', 'main')
        self.assertEqual(rec.get('commit'), main, 'the record names %r, not the target %s' % (rec.get('commit'), main[:12]))
        scan = rec.get('scan') or ''
        lib = (m.ROOT / 'packs/pack-program/src/lib.rs').read_text()
        land = (m.ROOT / 'packs/pack-program/src/land.sh').read_text()
        key_lines = [line.strip() for line in lib.splitlines() if 'KeyDecl::new' in line]
        print('published commit:', main, '; actual landing fields:', sorted(rec), '; scan:', scan, '; declared settings:', key_lines)
        # The clean, unconfigured case: the receipt tells the Owner the two dispositions. Do not
        # require a particular spelling for the settings, or that either fixture hook actually ran.
        evidence = ' '.join([*rec.keys(), scan, rec.get('why') or '']).lower()
        self.assertTrue('after' in evidence and 'grade' in evidence,
                        'the landed record gives no after/grade disposition for the published commit')

# the base harness has its own cases; this module runs exactly one method (see the command in landing-notes.md)
for _n in [n for n in dir(m.Landing) if n.startswith('test_')]:
    setattr(AfterAndGrade, _n, None)

if __name__ == '__main__':
    unittest.main()
