"""Exercise concurrent *local* publication by lane_export, without a vault, git or network.
Only the table read is modeled. Each reader gets one whole valid source state, in source order.
"""
import json, os, pathlib, subprocess, tempfile, unittest
ROOT=pathlib.Path(__file__).resolve().parents[2]
class ExportOrder(unittest.TestCase):
    def test_delayed_first_snapshot_does_not_replace_later_landing(self):
        with tempfile.TemporaryDirectory() as tmp:
            d=pathlib.Path(tmp); shared=d/'backups'
            code=r'''. tools/m2/lane.sh
lane_read_table() { cp "$F" "$1" || return 1; printf 'captured\n'; read -r release; }
lane_export "$DEST"'''
            def start(name,rows):
                t=d/name;t.mkdir();f=t/'source';f.write_text(json.dumps(rows))
                p=subprocess.Popen(['bash','-c',code],cwd=ROOT,env=dict(PATH='/usr/bin:/bin',HOME=tmp,T=str(t),F=str(f),DEST=str(shared)),stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
                self.addCleanup(lambda:p.poll() is None and p.kill());self.assertEqual(p.stdout.readline(),'captured\n');return p
            def publish(p):
                _,err=p.communicate(input='go\n',timeout=10);self.assertEqual(p.returncode,0,err)
            def state():return [r['state'] for r in json.loads((shared/'table.json').read_text())]
            rows=[{'id':'A','state':'landed'},{'id':'B','state':'open'}];first=start('first',rows)
            rows[1]['state']='landed';second=start('second',rows);publish(second);self.assertEqual(state(),['landed','landed']);publish(first)
            self.assertEqual(len(list(shared.glob('table-*.json'))),2)
            self.assertEqual(state(),['landed','landed'],'both dated copies exist, but table.json now restores B as open')
if __name__=='__main__':unittest.main()
