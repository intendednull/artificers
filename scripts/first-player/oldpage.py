"""A real old page served by the candidate relay. Three separate first visits."""
from journey import *
def attempt(p,size,kind):
    if size:
        first_visit(p,'Nina',turned=size[:2])
        sizes(p,size)
    else:p.look()
    p.click('station.hub.simulator')
    if kind=='party':
        p.click('btn.party.open'); p.type('input.party.name','Ada');p.click('btn.party.create')
    elif kind=='join':
        p.click('btn.title.join_room'); p.type('input.join.player_name','Nina')
        code=js(p,"fetch('/api/rooms',{method:'POST'}).then(r=>r.json()).then(r=>r.room)")
        assert code and len(code)>=5
        p.type('input.join.room_code',code);p.click('btn.join.confirm')
    else:
        p.click('btn.title.create_room'); p.type('input.create.player_name','Mara')
        p.click('btn.create.confirm')
    if kind=='party':
        # The party uses a separate protocol. Joining the actual match has a version gate.
        p.shot('party-created')
        if p.until(lambda h,u:'btn.party.play' in u,12):p.click('btn.party.play')
    for dt in [1,4,10]:
        time.sleep(dt)
        h,u,_=p.look()
        shown={k:[v['label'],v['value'],v.get('bounds')] for k,v in u.items() if any(w in k for w in ['err.','toast.','failed','retry','error','notice','modal.','outdated'])}
        tell(p.name,kind+' result',screen=h['screen'],modals=h['modals'],messages=shown)
        p.shot(kind+'-'+str(dt))
        if any(x in str(shown).lower() for x in ['reload','refresh','version','out of date','older','outdated','newer']):return
    p.problem('no clear version message after '+kind)
p,q,r=Player('host'),Player('nina',True),Player('ada',True)
run_parallel(lambda:attempt(p,None,'create'),lambda:attempt(q,medium,'join'),lambda:attempt(r,small,'party'))
done(p,q,r)
