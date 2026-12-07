# Inject the documented successful-transport but pending `held` answer at just one call.
import json, pathlib, subprocess, tempfile, unittest
ROOT=pathlib.Path(__file__).resolve().parents[2]
class Pending(unittest.TestCase):
    def test_pending_take_is_not_recorded_as_an_acquired_claim(self):
        with tempfile.TemporaryDirectory() as tmp:
            d=pathlib.Path(tmp);(d/'lead-seat.made').write_text('person=builder\nplace=office\nroom=room\n');(d/'rows').write_text(json.dumps([dict(id='work',state='claimed',claimed_by='seat',kind='build')]))
            code=r'''. tools/m2/lane.sh
FA=$T; PA=fixture; TB=$T; TABLE='"Vault"'; A_VAULT=fixture; M1_CONFIG=/dev/null
oa() { case "$2" in tasks.create) echo '{"answer":"done","output":{"task":"example","state":"Open"}}';; tasks.revise) echo '{"answer":"done","output":{}}';; *) return 2;; esac; }
lead_a() { [ "$2" = tasks.take ] || return 3; echo '{"answer":"held","held":"pending","receipt":{"end":"Held"}}'; }
lane_import seat "$T/rows"; echo "import status=$? $WHY"'''
            r=subprocess.run(['bash','-c',code],cwd=ROOT,env=dict(PATH='/usr/bin:/bin',T=tmp,HOME=tmp),capture_output=True,text=True,timeout=20); self.assertEqual(r.returncode,0,r.stderr); record=(d/'imported').read_text();print(r.stdout.strip());self.assertNotIn('moved work Taken',record,'the take has not run: a resume must not skip the claim as already made')
if __name__=='__main__':unittest.main()
