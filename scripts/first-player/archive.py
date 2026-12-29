from weather import *
def inspect(p,size):
    if size:
        first_visit(p,'Nina',turned=size[:2]);sizes(p,size)
    else:p.look()
    for kind in ['turns','live']:
        path=os.path.abspath('archives/'+kind+'.artreplay')
        assert os.path.getsize(path)
        p.click('station.hub.simulator','btn.title.replay_import')
        time.sleep(.65)
        response=p.send(op='file',id='btn.import.replay_file',path=path,accept='.artreplay')
        if not response.get('ok'):p.problem('picker '+str(response)[:120])
        if not p.until(lambda h,u:'readout.replay.status' in u,20):
            record(p,kind+'-rejected');p.problem('old '+kind+' replay did not open');return
        u=record(p,kind+'-archive')
        status=u.get('readout.replay.status',[])
        if '46' not in str(status) or 'summary' not in str(status).lower():p.problem('no explanation for '+kind)
        if 'panel.replay.cast_log' not in u or not u['panel.replay.cast_log'][1]:p.problem('no summary for '+kind)
        if 'btn.replay.builds' in u:p.click('btn.replay.builds');time.sleep(.5);record(p,kind+'-builds')
        out(p)
p,q,r=Player('host'),Player('nina',True),Player('ada',True)
parallel(lambda:inspect(p,None),lambda:inspect(q,medium),lambda:inspect(r,small))
done(p,q,r)
