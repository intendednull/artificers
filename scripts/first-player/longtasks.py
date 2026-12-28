"""The longest stops in a Chrome trace, on every thread, and what lies in them."""
import gzip,json,sys,collections
def report(path,least_ms=250,top=6):
    E=json.load(gzip.open(path)); names={}; procs={}
    for e in E:
        if e.get('name')=='thread_name': names[(e['pid'],e['tid'])]=e['args']['name']
        if e.get('name')=='process_name': procs[e['pid']]=e['args']['name']
    by=collections.defaultdict(list)
    for e in E:
        if e.get('ph')=='X' and 'dur' in e: by[(e['pid'],e['tid'])].append(e)
    stacks=collections.defaultdict(list)
    for e in E:   # begin/end pairs
        k=(e.get('pid'),e.get('tid'))
        if e.get('ph')=='B': stacks[k].append(e)
        elif e.get('ph')=='E' and stacks[k]: b=stacks[k].pop(); by[k].append({**b,'dur':e['ts']-b['ts']})
    t0=min((e['ts'] for e in E if e.get('ts',0)>0),default=0); out=[]
    for k,L in by.items():
        L=[e for e in L if e['dur']>=least_ms*1000]
        for e in sorted(L,key=lambda e:-e['dur'])[:top]:
            out.append(dict(ms=round(e['dur']/1000),at_ms=round((e['ts']-t0)/1000),thread=f"{procs.get(k[0],'?')}/{names.get(k,'?')}",name=e['name'],cat=e.get('cat','')[:50],args=json.dumps(e.get('args',{}))[:160]))
    out.sort(key=lambda o:(o['at_ms'],-o['ms'])); gc=[e for L in by.values() for e in L if 'GC' in e['name'] and e['dur']>30000]
    # What V8's sampler saw during the longest stop of the page.
    page=[o for o in out if 'CrRendererMain' in o['thread']]; samples=None
    if page:
        w=max(page,key=lambda o:o['ms']); a,b=t0+w['at_ms']*1000,t0+(w['at_ms']+w['ms'])*1000; nodes={}; hits=collections.Counter(); clock={}
        for e in sorted((e for e in E if e.get('name') in('Profile','ProfileChunk')),key=lambda e:e['ts']):
            pid=(e['pid'],e.get('id')); d=e['args']['data']
            if e['name']=='Profile': clock[pid]=d.get('startTime',e['ts']); continue
            p=d.get('cpuProfile',{})
            for n in p.get('nodes',[]): nodes[(pid,n['id'])]=n
            for s,dt in zip(p.get('samples',[]),d.get('timeDeltas',[])):
                clock[pid]=clock.get(pid,0)+dt
                if a<=clock[pid]<=b: f=nodes.get((pid,s),{}).get('callFrame',{}); hits[(f.get('functionName') or '?')+' '+str(f.get('url',''))[-28:]]+=1
        samples=hits.most_common(14)
    return dict(stops=out,gc_over_30ms=[(e['name'],round(e['dur']/1000)) for e in gc][:8],sampler=samples)
if __name__=='__main__':
    r=report(sys.argv[1]); [print(o) for o in r['stops']]; print('GC',r['gc_over_30ms']); print('SAMPLER',r['sampler'])
