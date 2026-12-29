from weather import *
host,nina=Player('host'),Player('nina',True)
setup(host,nina)
party(host,((nina,'Nina',(640,360)),))
sizes(nina,small)
host.shot('two-here')
host.click('btn.party.play')
time.sleep(4)
for p in [host,nina]:
    p.shot('party-start')
    g=js(p,"""Object.fromEntries(Object.entries(window.__artificers_ui.snapshot().nodes).filter(([k,v])=>k.startsWith('err.')||v.role==='Toast'||/out of date|version|reload/i.test(v.value+' '+v.label)).map(([k,v])=>[k,v.label,v.value]))""")
    tell(p.name,'party launch outcome',view=g,screen=p.look()[0]['screen'])
    if p==host and not any(x in str(g).lower() for x in ['reload','out of date','version']):p.problem('missing mismatch notice')
done(host,nina)
