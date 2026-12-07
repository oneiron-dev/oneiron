"""Exercise only the first-row readback predicate. No unit, real vault, key or remote."""
import json, pathlib, subprocess,tempfile
root=pathlib.Path(__file__).resolve().parents[2]; grader=(root/'tools/m2/first_row.sh').read_text();the_row=grader[grader.index('the_row() {'):grader.index('\nfirst_row()')]; fields=grader[grader.index('fld() {'):grader.index('\nunits_run()')]
expect='printed first\nprinted last'; commit='a'*40
with tempfile.TemporaryDirectory() as tmp:
    d=pathlib.Path(tmp); answers={'tasks.list':{'tasks':[[0,{'state':'Done','task':'work'}]]},'tasks.get':{'state':'Done','line':'w','brief':{'done_means':['cat output',expect]}},'tasks.tries':{'tries':[{'by':'builder'}]},'program.read':{'reads':'done command passed','who':'builder','command':'cat output','expect':expect,'seconds':1},'program.landing':{'reads':'landed','handed_in_by':'builder','landed_by':'builder','commit':commit}}
    for k,value in answers.items():(d/k).write_text(json.dumps(value))
    predicate='\n'.join(['. tools/m2/lane.sh',fields,the_row,'LEAD=builder; ROOT=$T; TABLE=fixture; M2_LIST_TASKS="{}"','lead_a() { cat "$T/$2"; }; lead_b() { lead_a "$@"; }','the_row'])
    def run(lines):
        (d/'output').write_text(lines+'\n');return subprocess.run(['bash','-c',predicate],cwd=root,env={'T':tmp,'HOME':tmp,'PATH':'/usr/bin:/bin'},capture_output=True,text=True).returncode
    outcomes=[run(expect),run('printed first\nother line'),run(expect+'\nother line')]
    print('first_row current-tree recheck exits [exact tail, missing second line, correct lines not last]:', outcomes)
    assert outcomes[0]==0,'control failed'; assert outcomes[1]!=0 and outcomes[2]!=0,'grader accepts output the recorded done-command rule rejects'
