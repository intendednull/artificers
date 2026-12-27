"""Two friends in the Lab: do they see each other, and does one understand where the other is?"""
from player import *
mara,nina=Player('host'),Player('nina',touch=True)
mara.look(); mara.click('station.hub.simulator','btn.party.open'); mara.type('input.party.name','Maximiliana'); mara.click('btn.party.create')
code=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']; mara.click('btn.party.close'); mara.film('alone',1500,500)
first_visit(nina,'Nina','/#p='+code,(800,360)); nina.film('arrived',3000,300); mara.film('friend-arrives',3000,300); mara.shot('together'); nina.shot('together')
mara.send(op='key',key='KeyD',hold_ms=900); nina.film('friend-walks',2500,250)
nina.send(op='drag',**{'from':[90,290],'to':[150,290],'steps':6,'step_ms':40,'hold_end_ms':900}); mara.film('phone-walks',2000,250)
def busy(p,q,what,go,back):
    go(p); q.send(op='wait',ms=1500); q.film('friend-'+what,1500,300); q.shot('friend-'+what); back(p); q.send(op='wait',ms=1500); q.film('back-from-'+what,1500,300)
busy(mara,nina,'crafting',lambda p:p.click('station.hub.crafting'),lambda p:p.click('btn.craft.cancel'))
busy(mara,nina,'mirror',lambda p:p.click('station.hub.customize'),lambda p:p.click('btn.wardrobe.cancel'))
def practice(p): p.click('station.hub.simulator','btn.title.sandbox'); p.until(lambda h,u:'match_hud' in h['screen'],40)
busy(mara,nina,'practice',practice,lambda p:p.send(op='open',path='/'))
nina.send(op='close'); time.sleep(4); mara.film('friend-gone',2000,400); mara.shot('friend-gone')
nina.send(op='open',path='/'); nina.send(op='wait',ms=2500); mara.film('friend-returns',2500,300); mara.shot('friend-returns'); nina.shot('returned')
done(mara,nina)
