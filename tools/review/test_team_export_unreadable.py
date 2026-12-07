# A valid tasks.list page reports one row of an unknown form. No damaged or live vault is accessed.
import json, pathlib, subprocess, tempfile, unittest
class Export(unittest.TestCase):
    def test_one_unreadable_task_does_not_publish_an_empty_whole_table(self):
        root=pathlib.Path(__file__).resolve().parents[2]
        with tempfile.TemporaryDirectory() as tmp:
            d=pathlib.Path(tmp); rc=subprocess.run(['bash','-c',r'''. tools/m2/lane.sh
FA=$T; TABLE='"Vault"'; mkdir "$T/out"; printf '[{"id":"last-good"}]\n' > "$T/out/prior.json"; ln -s prior.json "$T/out/table.json"
oa() { [ "$2" = tasks.list ] || return 3; echo '{"answer":"done","output":{"tasks":[],"next":null,"more":false,"unreadable":1}}'; }
lane_export "$T/out"'''],cwd=root,env=dict(PATH='/usr/bin:/bin',HOME=tmp,T=tmp,M1_CONFIG='/dev/null'),capture_output=True,text=True)
            got=json.loads((d/'out/table.json').read_text());self.assertTrue(rc.returncode!=0 and got==[{'id':'last-good'}],f'unreadable=1: export rc={rc.returncode}, current table={got}')
if __name__=='__main__':unittest.main()
