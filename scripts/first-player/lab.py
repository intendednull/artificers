from journey import *
n=Player('nina',True)
first_visit(n,'Nina','/',(640,360))
for w,h,c in (small,medium):
    for x,button in ([(126,'wardrobe'),(129,'craft')] if w==640 else [(126,'wardrobe'),(140,'craft')]):
        sizes(n,(w,h,c));record(n,'lab-'+str(w)+'-'+str(x))
        n.send(op='click_at',x=x,y=268 if w==640 else 279);n.send(op='wait',ms=1200)
        state_now=n.look()[0];tell(n.name,'station',x=x,expected=button,screen=state_now['screen'])
        n.shot('land-'+str(w)+'-'+str(x))
        if button not in state_now['screen']: n.problem('wrong station at '+str((w,x)))
        reload(n)
done(n)
