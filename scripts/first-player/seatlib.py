"""Drives QA seats (scripts/qa-seat.mjs) from Python: Seat.send(...) waits for its answer, Seat.ui() reads ui.md."""
import json,os,re,shutil,time
class Seat:
    def __init__(s,d,name): s.d=d; s.name=name; s.log=open(os.path.join(d,'play.log'),'a') if os.path.isdir(d) else None; s.shots=0
    def acks(s):
        try: return [json.loads(l) for l in open(s.d+'/acks.jsonl') if l.strip()]
        except FileNotFoundError: return []
    def post(s,**c):
        s.n0=len(s.acks()); open(s.d+'/commands.jsonl','a').write(json.dumps(c)+'\n'); s.cmd=c
    def answer(s,limit=60):
        t=time.time()
        while time.time()-t<limit:
            a=s.acks()
            if len(a)>s.n0:
                if not a[-1].get('ok'): s.note(f"NOT OK {s.cmd} {a[-1].get('error','')[:160]}")
                return a[-1]
            time.sleep(.04)
        s.note(f'NO ANSWER {s.cmd}'); return {'ok':False,'error':'no answer'}
    def send(s,**c): s.post(**c); return s.answer(c.get('timeout_ms',20000)/1000+30)
    def note(s,m):
        l=f"{time.strftime('%T')} [{s.name}] {m}"; print(l,flush=True)
        if s.log: s.log.write(l+'\n'); s.log.flush()
    def ui(s):
        txt=open(s.d+'/ui.md').read(); h={k:v for k,v in re.findall(r'^- ([a-z_]+): (.*)$',txt,re.M)}; n={}
        for l in txt.split('\n'):
            m=re.match(r'\| `([^`]+)` \| (.*) \|$',l)
            if m:
                p=[x.strip() for x in m[2].split(' | ')]; n[m[1]]=dict(role=p[0],label=p[1],value=p[2],flags=p[3],bounds=p[4])
        return h,n,txt
    def shot(s,tag):
        s.shots+=1; p=f'{s.d}/pics'; os.makedirs(p,exist_ok=True); shutil.copy(s.d+'/screen.png',f'{p}/{s.shots:03d}-{tag}.png'); shutil.copy(s.d+'/ui.md',f'{p}/{s.shots:03d}-{tag}.md')
