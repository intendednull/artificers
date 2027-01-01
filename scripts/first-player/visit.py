from player import *
device=sys.argv[2]
p=Player('visitor',device!='desktop')
def wait(ms=300):p.send(op='wait',ms=ms)
def shot(tag):
    wait()
    p.shot(tag)
    u=p.nodes()
    tell(device,tag,nodes={k:v for k,v in u.items() if k.startswith(('btn.combo','select.combo','btn.craft.try','btn.craft.clear','meter.craft','slot.craft.rune','readout.combo'))})
    return u
def key(k):p.send(op='key',key=k);wait()
def act(k):p.click(k,wait=5000);wait()
def choose(id,label):
    r=p.send(op='select',id=id,option=label)
    if not r.get('ok'):p.problem('could not select '+label)
    wait()
def storage():
    p.send(op='eval',js="JSON.stringify(Object.entries(localStorage).filter(([k])=>/book|codex|profile/i.test(k)).sort())")
    return json.load(open(p.d+'/eval.json'))
first_visit(p,'Mica')
if device=='cut':p.send(op='cutouts',side=59,bottom=16)
act('station.hub.crafting')
wait(2000)
original=shot('anvil')
before=storage()
try:
    trial='btn.craft.try_swap'
    select='select.combo.lesson'
    keep='btn.combo.use'
    clear='btn.craft.clear_spell'
    back='btn.combo.back'
    target='select.combo.rune'
    assert trial in original
    if p.touch:act(trial)
    else:key('KeyS')
    u=shot('swap')
    assert u[select]['value']=='Bounce' and 'enabled' in u[keep]['flags']
    act('btn.combo.a')
    shot('fire-a')
    p.film('compare-b',2400,145,dict(op='click',id='btn.combo.b'))
    shot('fire-b')
    act('canvas.craft.testbox')
    shot('aim')
    act('btn.combo.next')
    shot('next')
    act('btn.combo.prev')
    act(select)
    shot('picker')
    choose(select,'Explode')
    u=shot('over')
    assert 'Over by' in u['readout.combo.rule']['value'] and 'disabled' in u[keep]['flags']
    key('KeyK')
    assert 'disabled' in p.nodes()[keep]['flags']
    choose(select,'Fire')
    shot('element')
    act(target)
    shot('targets')
    choose(target,'1 · Ball')
    shot('emitter')
    if p.touch:act(back)
    else:key('Escape')
    u=shot('put-back')
    assert original['slot.craft.rune.1']['label']==u['slot.craft.rune.1']['label']
    if storage()!=before:p.problem('profile mutated')
    act(trial)
    if p.touch:act(keep)
    else:
        key('KeyA');key('KeyB');key('ArrowRight');key('ArrowLeft');key('KeyK')
    u=shot('kept')
    assert 'Bounce' in u['slot.craft.rune.1']['label'] and u[clear]['label'].startswith('Undo')
    act(clear)
    u=shot('undone')
    assert original['slot.craft.rune.1']['label']==u['slot.craft.rune.1']['label']
    act(trial);key('Escape');act('btn.craft.cancel')
    shot('exit')
    assert 'station.hub.crafting' in p.nodes()
except Exception:
    import traceback
    p.problem(traceback.format_exc()[-460:]);shot('failed')
done(p)
