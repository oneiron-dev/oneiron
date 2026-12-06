"""No grader session or vault. Exercise only the grade predicate on an isolated record."""
from pathlib import Path
import os
import re
import subprocess
import tempfile
import unittest

TWO = Path('tools/m1/two_machines.sh')

def func(name):
    return re.search(r'^'+name+r'\(\) \{.*?^\}', TWO.read_text(), re.M|re.S)[0]

class GradeEvidence(unittest.TestCase):
    def test_step8_record_without_a_build_identity_cannot_grade_a_build(self):
        with tempfile.TemporaryDirectory() as d:
            Path(d, 'result').write_text('green: fixture over 24 h with both hosts\n')
            r = subprocess.run(['bash','-c',func('step8')+'\nstep8'], env={'PATH':os.environ['PATH'],'M1_DAY_DIR':d},capture_output=True)
        self.assertNotEqual(r.returncode,0,'record without any commit received green')

    def test_step6_cannot_count_a_local_fallback_as_a_second_machine(self):
        lib = Path('tools/m1/lib.sh').read_text()
        self.assertFalse('TB=$T/b' in lib and 'need_b' in func('step6') and
                         'if [ -z "$M1_HOST_B" ]' not in func('step6'),
                         'the single-machine fallback reaches the success line')

    def test_the_number_of_model_requests_is_measured_when_reported(self):
        f = func('step5')
        self.assertFalse('if [ -n "${M1_MODEL_SEEN:-}" ]' in f and 'was asked once$posts' in f,
                         'the count is optional but the once claim is unconditional')

    def test_move_in_has_all_seven_checks(self):
        missing = [i for i in range(1,8) if not Path(f'tools/m2/step{i}.sh').exists()]
        self.assertEqual(missing,[])

    def test_move_in_deadline_includes_the_final_kill_grace(self):
        wrapper=Path('tools/m2/move_in.sh').read_text()
        self.assertFalse('SECS=${M2_STEP_SECS:-3600}' in wrapper and 'timeout -k 30 "$SECS"' in wrapper,
                         'default kill deadline is 3600+30 seconds')

if __name__=='__main__':
    unittest.main()
