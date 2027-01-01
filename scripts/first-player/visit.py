from player import *
device=sys.argv[2]
p=Player('visitor',device!='desktop')
def wait(ms=300):p.send(op='wait',ms=ms)
def shot(tag):
    wait()
    p.shot(tag)
    u=p.nodes()
    tell(device,tag,nodes={k:v for k,v in u.items() if k.startswith(('btn.combo','select.combo','btn.craft.try','btn.craft.clear','meter.craft','slot.craft.rune','readout.combo','err.craft'))})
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
    assert u[select]['value']=='Acid' and 'enabled' in u[keep]['flags']
    choose(select,'Bounce')
    shot('bounce')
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
    if p.touch:
        w,h={'small':(568,320),'cut':(640,360),'phone':(667,375),'wide':(844,390)}[device]
        p.send(op='drag',**{'from':[w//2,h-65],'to':[w//2,45],'steps':11,'step_ms':36})
        shot('scrolled')
        p.send(op='drag',**{'from':[w//2,45],'to':[w//2,h-20],'steps':11,'step_ms':36})
        wait(800)
    choose(select,'Explode')
    u=shot('over')
    assert 'Over by' in u['readout.combo.rule']['value'] and 'disabled' in u[keep]['flags']
    for action in ('tap','key'):
        if action=='tap':
            p.send(op='click',id=keep,force=True)
        else:
            act('btn.combo.next');act('btn.combo.prev')
            key('KeyK')
        u=shot('blocked-'+action)
        assert 'disabled' in u[keep]['flags']
        assert 'Free 1 pt to keep B' in u['err.craft.budget']['value'], u.get('err.craft.budget')
    assert before==storage()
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
    assert original['slot.craft.rune.1']['label']!=u['slot.craft.rune.1']['label'] and u[clear]['label'].startswith('Undo')
    if storage()!=before:p.problem('saved before Save')
    act(clear)
    u=shot('undone')
    assert original['slot.craft.rune.1']['label']==u['slot.craft.rune.1']['label']
    act(trial);key('Escape');act('btn.craft.cancel')
    shot('exit')
    assert 'station.hub.crafting' in p.nodes()
    act('station.hub.crafting')
    act(trial)
    act(keep)
    act('btn.craft.save_back')
    wait(1200)
    p.send(op='open',path='/')
    act('station.hub.crafting')
    u=shot('reloaded')
    assert original['slot.craft.rune.1']['label']!=u['slot.craft.rune.1']['label']
except Exception:
    import traceback
    p.problem(traceback.format_exc()[-460:]);shot('failed')
done(p)
