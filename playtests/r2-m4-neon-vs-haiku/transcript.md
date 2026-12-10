# Match transcript

map `drowned_apothecary`, seed 14, seats ["llm", "llm"], books [None, None], hp 120, sim_version 8

## new

```
created match in playtests/r2-m4-neon-vs-haiku
match drowned_apothecary seed 14 | turn 1 round 1 | wind +0.20 | tick 60
  W1 seat 1 (llm) team A: hp 120/120 at [112, 121]
  W2 seat 2 (llm) team B: hp 120/120 at [400, 121]
  plans accepted [0, 0], rejected [0, 0] (per seat); invariant violations 0; errors 0
NEXT: seat 1 (W1, llm) to act. Run: sp match observe playtests/r2-m4-neon-vs-haiku --seat 1
New to the game? Run: sp match rules
```

## observe seat 1 (turn 1)

```
== seat 1 observation, turn 1 round 1: YOUR TURN ==
{"v":2,"turn":1,"round":1,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.2,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[112,121],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","walk_room":{"left":13,"right":32},"below":"Oil, 107 px down","near":["Wood 8 px below","Acid 20 px left"]},{"id":"W2","team":"B","pos":[400,121],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":288,"up":0,"dist":288,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Stone","at":[148,121]},"near":["Wood 8 px below","Acid 18 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 17 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 83 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 84 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 16 px"}],"skyline":[158,170,170,170,170,170,170,272,272,128,120,117,128,128,128,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T1 wind now +0.20","T1 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood ~=Water
  ################################################################
  #########w########w##########################w########w#########
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........woo..aC..............Ca..oow........w.........
  .........w........woowwaCw............wCawwoow........w.........
  .........w........wwwwwwww............wwwwwwww........w.........
  .........w............................................w.........
  .........w............................................w.........
  .........w............................................w.........
  .........w.a......##o......................o##......a.w.........
  .........waa..1...#oo......................oo#....2.aaw.........
  .........wwwwwwwwwwww......................wwwwwwwwwwww.........
  ................................................................
  ................................................................
  #..............................................................#
  #..............................................................#
  ddddddd....................mwmmmmmmwm....................ddddddd
  #######....................mmmmmmmmmm....................#######
  #######......................m####m......................#######
  #######......................m####m......................#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  ######ooooooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [64,89], row 0 is the top. Legend: #=Stone .=Air 1=W1 C=Crystal a=Acid o=Oil w=Wood
  .......w........................................
  .......w........................................
  .......w........................................
  .......w........................................
  .......w........................................
  .......w........................................
  .......w........................................
  .......w........................................
  .......w........................................
  .......w........................................
  .......w........................................
  .......w........................................
  .......w........................................
  .......w........................................
  .......w....CC............................####..
  .......w...CCaCC..........................####.C
  .......w...aaaaC........1.................####.o
  .......w...aaaaC..........................####.o
  .......w...aaaaC..........................####.o
  ......wwwwwCCCCCwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwC
  ......wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ......wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ......###.......................................
  ......###.......................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example plan (illustrative, not advice: W2 is at bearing 0°):
    {"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}
```

## observe seat 2 (turn 1)

```
== seat 2 observation, turn 1 round 1: not your turn ==
{"v":2,"turn":1,"round":1,"phase":"Action","you":"W2","your_turn":false,"ticks_left":1200,"wind":0.2,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[112,121],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":-288,"up":0,"dist":288,"bearing_deg":180},"los":{"clear":false,"blocked_by":"Stone","at":[363,121]},"near":["Wood 8 px below","Acid 20 px left"]},{"id":"W2","team":"B","you":true,"pos":[400,121],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","walk_room":{"left":32,"right":13},"below":"Oil, 107 px down","near":["Wood 8 px below","Acid 18 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 17 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 83 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 84 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 16 px"}],"skyline":[158,170,170,170,170,170,170,272,272,128,120,117,128,128,128,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T1 wind now +0.20","T1 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood ~=Water
  ################################################################
  #########w########w##########################w########w#########
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........woo..aC..............Ca..oow........w.........
  .........w........woowwaCw............wCawwoow........w.........
  .........w........wwwwwwww............wwwwwwww........w.........
  .........w............................................w.........
  .........w............................................w.........
  .........w............................................w.........
  .........w.a......##o......................o##......a.w.........
  .........waa..1...#oo......................oo#....2.aaw.........
  .........wwwwwwwwwwww......................wwwwwwwwwwww.........
  ................................................................
  ................................................................
  #..............................................................#
  #..............................................................#
  ddddddd....................mwmmmmmmwm....................ddddddd
  #######....................mmmmmmmmmm....................#######
  #######......................m####m......................#######
  #######......................m####m......................#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  ######ooooooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [352,89], row 0 is the top. Legend: #=Stone .=Air 2=W2 C=Crystal a=Acid o=Oil w=Wood
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ........................................w.......
  ..####............................CC....w.......
  C.####..........................CCaCC...w.......
  o.####..................2.......Caaaa...w.......
  o.####..........................Caaaa...w.......
  o.####..........................Caaaa...w.......
  CwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwCCCCCwwwww......
  wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww......
  wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww......
  .......................................###......
  .......................................###......
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................

YOUR OPTIONS (W2: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  (not your turn: wait for the other seat)
```

## act seat 1 turn 1

plan: `{"steps":[{"cast":{"aim_deg":15.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":0.52,"retreat":{"to":[105,121]},"wand":1}}]}`

```
== seat 1 turn 1: plan accepted (1 steps) ==
your steps:
  1. cast ok (ended at [112, 121], moved [+0, +0])
after your turn: W1 at [103, 121] hp 120; W2 at [402, 121] hp 108
what happened since:
  T1 W1 cast wand 1 at 15.0° power 52%
  T1 W1 stayed at [112, 121]
  T1 impact [396, 115] on W2
  T1 W2 took 12 Impact (direct hit, by seat 1)
  T1 chaos resolves
  T2 W2 to act
  T1 settled (after retreat and chaos): W1 at [103, 121] hp 120; W2 at [402, 121] hp 108
hp: W1 120 -> 120 now at [103, 121]; W2 120 -> 108 now at [402, 121]
NEXT: seat 2 (W2, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 2
```

## observe seat 1 (turn 2)

```
== seat 1 observation, turn 2 round 1: not your turn ==
{"v":2,"turn":2,"round":1,"phase":"Action","you":"W1","your_turn":false,"ticks_left":1200,"wind":0.2,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[103,121],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Wood","walk_room":{"left":4,"right":41},"below":"Oil, 107 px down","near":["Wood 8 px below","Acid 10 px left"]},{"id":"W2","team":"B","pos":[402,121],"hp":108,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":299,"up":0,"dist":299,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Stone","at":[148,121]},"near":["Wood 8 px below","Acid 16 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 8 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 91 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 85 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 14 px"}],"skyline":[158,170,170,170,170,170,170,272,272,128,120,117,128,128,128,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T1 W1 cast wand 1 at 15.0° power 52%","T1 W1 stayed at [112, 121]","T1 impact [396, 115] on W2","T1 W2 took 12 Impact (direct hit, by seat 1)","T1 chaos resolves","T2 W2 to act","T1 settled (after retreat and chaos): W1 at [103, 121] hp 120; W2 at [402, 121] hp 108"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood ~=Water
  ################################################################
  #########w########w##########################w########w#########
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........woo..aC..............Ca..oow........w.........
  .........w........woowwaCw............wCawwoow........w.........
  .........w........wwwwwwww............wwwwwwww........w.........
  .........w............................................w.........
  .........w............................................w.........
  .........w............................................w.........
  .........w.a......##o......................o##......a.w.........
  .........waa1.....#oo......................oo#....2.aaw.........
  .........wwwwwwwwwwww......................wwwwwwwwwwww.........
  ................................................................
  ................................................................
  #..............................................................#
  #..............................................................#
  ddddddd....................mwmmmmmmwm....................ddddddd
  #######....................mmmmmmmmmm....................#######
  #######......................m####m......................#######
  #######......................m####m......................#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  ######ooooooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [55,89], row 0 is the top. Legend: #=Stone .=Air 1=W1 C=Crystal a=Acid w=Wood
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww...................................
  ...........ww....CC...........................##
  ...........ww..CCaCC..........................##
  ...........ww..Caaaa....1.....................##
  ...........ww..Caaaa..........................##
  ...........ww..Caaaa..........................##
  ..........wwwwwCCCCCwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ..........wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ..........wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ..........####..................................
  ..........####..................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................

YOUR OPTIONS (W1: mana 78, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  (not your turn: wait for the other seat)
```

## observe seat 2 (turn 2)

```
== seat 2 observation, turn 2 round 1: YOUR TURN ==
{"v":2,"turn":2,"round":1,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":0.2,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[103,121],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":-299,"up":0,"dist":299,"bearing_deg":180},"los":{"clear":false,"blocked_by":"Stone","at":[363,121]},"near":["Wood 8 px below","Acid 10 px left"]},{"id":"W2","team":"B","you":true,"pos":[402,121],"hp":108,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","walk_room":{"left":34,"right":11},"below":"Oil, 107 px down","near":["Wood 8 px below","Acid 16 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 8 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 91 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 85 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 14 px"}],"skyline":[158,170,170,170,170,170,170,272,272,128,120,117,128,128,128,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T1 wind now +0.20","T1 W1 to act","T1 W1 cast wand 1 at 15.0° power 52%","T1 W1 stayed at [112, 121]","T1 impact [396, 115] on W2","T1 W2 took 12 Impact (direct hit, by seat 1)","T1 chaos resolves","T2 W2 to act","T1 settled (after retreat and chaos): W1 at [103, 121] hp 120; W2 at [402, 121] hp 108"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood ~=Water
  ################################################################
  #########w########w##########################w########w#########
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........w..........................w........w.........
  .........w........woo..aC..............Ca..oow........w.........
  .........w........woowwaCw............wCawwoow........w.........
  .........w........wwwwwwww............wwwwwwww........w.........
  .........w............................................w.........
  .........w............................................w.........
  .........w............................................w.........
  .........w.a......##o......................o##......a.w.........
  .........waa1.....#oo......................oo#....2.aaw.........
  .........wwwwwwwwwwww......................wwwwwwwwwwww.........
  ................................................................
  ................................................................
  #..............................................................#
  #..............................................................#
  ddddddd....................mwmmmmmmwm....................ddddddd
  #######....................mmmmmmmmmm....................#######
  #######......................m####m......................#######
  #######......................m####m......................#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  ######ooooooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [354,89], row 0 is the top. Legend: #=Stone .=Air 2=W2 C=Crystal a=Acid w=Wood
  .......................................w........
  .......................................w........
  .......................................w........
  .......................................w........
  .......................................w........
  .......................................w........
  .......................................w........
  .......................................w........
  .......................................w........
  .......................................w........
  .......................................w........
  .......................................w........
  .......................................w........
  .......................................w........
  .####............................CC....w........
  .####..........................CCaCC...w........
  .####...................2......Caaaa...w........
  .####..........................Caaaa...w........
  .####..........................Caaaa...w........
  wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwCCCCCwwwww.......
  wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww.......
  wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww.......
  ......................................###.......
  ......................................###.......
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................

YOUR OPTIONS (W2: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W1 is at bearing 180°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --wand 1 --aim 160 --power 0.7 --seat 2
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 2 --plan '{"steps":[{"cast":{"wand":1,"aim_deg":160,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 3 at 150.0° power 70% from [402, 121]:
  path: [374, 110] [347, 107] [320, 113] [293, 127] [266, 150] [244, 174]
  impact after 35 ticks at [244, 174] on Metal
  closest to W1 (at [103, 121]): 150 px, at [244, 174]
```

## preview

```
preview wand 3 at 160.0° power 70% from [402, 121]:
  path: [372, 115] [342, 117] [313, 128] [283, 148] [255, 174]
  impact after 30 ticks at [255, 174] on Metal
  closest to W1 (at [103, 121]): 160 px, at [255, 174]
```

## preview

```
preview wand 1 at 160.0° power 90% from [402, 121]:
  path: [356, 105] [311, 90] [265, 77] [219, 65] [174, 54] [150, 49]
  impact after 34 ticks at [150, 49] on Wood
  closest to W1 (at [103, 121]): 85 px, at [150, 49]
```

## preview

```
preview wand 3 at 130.0° power 100% from [402, 121]:
  path: [373, 91] [361, 82]
  impact after 9 ticks at [361, 82] on Wood
  closest to W1 (at [103, 121]): 260 px, at [361, 82]
```

## preview

```
preview wand 3 at 125.0° power 90% from [402, 121]:
  path: [379, 92] [368, 82]
  impact after 9 ticks at [368, 82] on Wood
  closest to W1 (at [103, 121]): 267 px, at [368, 82]
```

## preview

```
preview wand 3 at 135.0° power 100% from [402, 121]:
  path: [370, 94] [351, 82]
  impact after 10 ticks at [351, 82] on Wood
  closest to W1 (at [103, 121]): 251 px, at [351, 82]
```

## preview

```
preview wand 3 at 120.0° power 100% from [402, 121]:
  path: [379, 86] [364, 68]
  impact after 11 ticks at [364, 68] on Wood
  closest to W1 (at [103, 121]): 266 px, at [364, 68]
```

## preview

```
preview wand 3 at 135.0° power 40% from [402, 121]:
  path: [389, 113] [377, 114] [364, 122] [364, 123]
  impact after 19 ticks at [364, 123] on Stone
  closest to W1 (at [103, 121]): 261 px, at [364, 122]
```

## preview

```
preview wand 3 at 140.0° power 50% from [402, 121]:
  path: [385, 111] [367, 110] [351, 116] [355, 117]
  impact after 24 ticks at [355, 117] on Stone
  closest to W1 (at [103, 121]): 248 px, at [351, 116]
```

## preview

```
preview wand 3 at 145.0° power 55% from [402, 121]:
  path: [382, 112] [361, 111] [341, 118] [321, 134] [301, 158] [291, 174]
  impact after 34 ticks at [291, 174] on Metal
  closest to W1 (at [103, 121]): 195 px, at [291, 173]
```

## preview

```
preview wand 3 at 150.0° power 60% from [402, 121]:
  path: [378, 112] [355, 112] [332, 120] [308, 137] [285, 162] [277, 174]
  impact after 33 ticks at [277, 174] on Metal
  closest to W1 (at [103, 121]): 181 px, at [277, 174]
```

## preview

```
preview wand 3 at 135.0° power 50% from [402, 121]:
  path: [386, 110] [370, 107] [354, 113] [341, 115] [326, 121] [310, 134] [295, 156] [288, 171]
  impact after 46 ticks at [288, 171] on Wood
  closest to W1 (at [103, 121]): 191 px, at [288, 170]
```

## preview

```
preview wand 1 at 170.0° power 100% from [402, 121]:
  path: [349, 112] [296, 105] [243, 99] [189, 94] [136, 90] [83, 88] [80, 88]
  impact after 37 ticks at [80, 88] on Wood
  closest to W1 (at [103, 121]): 32 px, at [110, 89]
```

## preview

```
preview wand 1 at 165.0° power 100% from [402, 121]:
  path: [350, 108] [298, 96] [246, 85] [193, 76] [236, 69] [289, 62] [341, 57] [361, 55]
  impact after 45 ticks at [361, 55] on Wood
  closest to W1 (at [103, 121]): 100 px, at [193, 76]
```

## preview

```
preview wand 1 at 175.0° power 100% from [402, 121]:
  path: [364, 118]
  impact after 5 ticks at [364, 118] on Stone
  closest to W1 (at [103, 121]): 261 px, at [364, 118]
```

## preview

```
preview wand 1 at 168.0° power 80% from [402, 121]:
  path: [360, 113] [318, 106] [275, 100] [233, 96] [191, 92] [149, 90] [106, 90] [80, 90]
  impact after 46 ticks at [80, 90] on Wood
  closest to W1 (at [103, 121]): 31 px, at [106, 90]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [372, 121])
preview wand 1 at 170.0° power 100% from [372, 121]:
  path: [364, 120]
  impact after 1 ticks at [364, 120] on Stone
  closest to W1 (at [103, 121]): 261 px, at [364, 120]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [372, 121])
preview wand 3 at 140.0° power 50% from [372, 121]:
  path: [355, 111] [337, 110] [320, 117] [303, 133] [287, 157] [278, 174]
  impact after 34 ticks at [278, 174] on Metal
  closest to W1 (at [103, 121]): 182 px, at [278, 172]
```

## preview

```
preview wand 2 at 170.0° power 100% from [402, 121]:
  path: [364, 118] [396, 121] [397, 121]
  impact after 13 ticks at [397, 121] on wizard W2
  closest to W1 (at [103, 121]): 261 px, at [364, 118]
```

## preview

```
preview wand 2 at 160.0° power 100% from [402, 121]:
  path: [361, 110] [321, 106] [280, 108] [240, 118] [200, 134] [159, 157] [120, 186] [80, 222] [64, 264] [93, 244] [113, 220] [91, 201] [69, 189] [54, 185]
  impact after 83 ticks at [54, 185] on Stone
  closest to W1 (at [103, 121]): 62 px, at [146, 166]
```

## preview

```
preview wand 2 at 150.0° power 60% from [402, 121]:
  path: [380, 112] [357, 110] [335, 114] [313, 125] [291, 143] [269, 168] [251, 161] [229, 147] [208, 140] [186, 140] [165, 146] [144, 159] [124, 179] [103, 206] [82, 239] [64, 266] [62, 241] [77, 221] [92, 208] [108, 202] [117, 202]
  impact after 124 ticks at [117, 202] on Dirt
  closest to W1 (at [103, 121]): 55 px, at [144, 159]
```

## preview

```
preview wand 2 at 200.0° power 100% from [402, 121]:
  path: [367, 121] [389, 116] [397, 116]
  impact after 14 ticks at [397, 116] on wizard W2
  closest to W1 (at [103, 121]): 261 px, at [364, 121]
```

## act seat 2 turn 2

plan: `{"steps":[{"cast":{"aim_deg":170.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 2 turn 2: plan accepted (1 steps) ==
your steps:
  1. cast ok (ended at [402, 121], moved [+0, +0])
after your turn: W1 at [103, 121] hp 120; W2 at [402, 121] hp 108
what happened since:
  T2 W2 cast wand 1 at 170.0° power 100%
  T2 W2 stayed at [402, 121]
  T2 impact [79, 88] on Wood
  T2 chaos resolves
  T2 wind now +0.36
  T3 W1 to act
  T2 settled (after retreat and chaos): W1 at [103, 121] hp 120; W2 at [402, 121] hp 108
hp: W1 120 -> 120 now at [103, 121]; W2 108 -> 108 now at [402, 121]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 1
```

## observe seat 1 (turn 3)

```
== seat 1 observation, turn 3 round 2: YOUR TURN ==
{"v":2,"turn":3,"round":2,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.36,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[103,121],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","walk_room":{"left":4,"right":41},"below":"Oil, 107 px down","near":["Wood 8 px below","Acid 10 px left","Ember 18 px left"]},{"id":"W2","team":"B","pos":[402,121],"hp":108,"mana":78,"hover":100,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":299,"up":0,"dist":299,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Stone","at":[148,121]},"near":["Wood 8 px below","Acid 16 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[72,24,87,67],"cells":63,"near":"W1, 56 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 91 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 85 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 14 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":41,"near":"W1, 8 px"},{"mat":"Ember","bbox":[72,112,87,139],"cells":35,"near":"W1, 16 px"},{"mat":"Fire","bbox":[72,96,83,115],"cells":27,"near":"W1, 20 px"},{"mat":"Fire","bbox":[56,228,79,235],"cells":16,"near":"W1, 109 px"},{"mat":"Ember","bbox":[76,76,83,95],"cells":10,"near":"W1, 32 px"},{"mat":"Ember","bbox":[72,144,75,147],"cells":4,"near":"W1, 36 px"}],"skyline":[158,170,170,170,170,170,170,272,272,80,85,117,128,128,128,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T1 W1 cast wand 1 at 15.0° power 52%","T1 W1 stayed at [112, 121]","T1 impact [396, 115] on W2","T1 W2 took 12 Impact (direct hit, by seat 1)","T1 chaos resolves","T2 W2 to act","T1 settled (after retreat and chaos): W1 at [103, 121] hp 120; W2 at [402, 121] hp 108","T2 W2 cast wand 1 at 170.0° power 100%","T2 W2 stayed at [402, 121]","T2 impact [79, 88] on Wood","T2 chaos resolves","T2 wind now +0.36","T3 W1 to act","T2 settled (after retreat and chaos): W1 at [103, 121] hp 120; W2 at [402, 121] hp 108"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  #########w########w##########################w########w#########
  .........ws.......w..........................w........w.........
  .........ff.......w..........................w........w.........
  .........ff.......w..........................w........w.........
  .........ff.......w..........................w........w.........
  .........ff.......w..........................w........w.........
  .........ff.......w..........................w........w.........
  .........fs.......woo..aC..............Ca..oow........w.........
  .........*........woowwaCw............wCawwoow........w.........
  .........**.......wwwwwwww............wwwwwwww........w.........
  .........f*...........................................w.........
  .........ff...........................................w.........
  .........ff...........................................w.........
  .........ffa......##o......................o##......a.w.........
  .........f*a1.....#oo......................oo#....2.aaw.........
  .........fwwwwwwwwwww......................wwwwwwwwwwww.........
  .........*......................................................
  .........*......................................................
  #........*.....................................................#
  #........*.....................................................#
  ddddddd..*.................mwmmmmmmwm....................ddddddd
  #######..*.................mmmmmmmmmm....................#######
  #######..*...................m####m......................#######
  #######..*...................m####m......................#######
  #######..,....#####..........m####m..........#####.......#######
  #######..*....#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  #######.ff....#####..........m####m..........#####.......#######
  ######offfooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [55,89], row 0 is the top. Legend: #=Stone *=Ember .=Air 1=W1 C=Crystal a=Acid f=Fire s=Smoke w=Wood
  ................................................
  ...........*....................................
  ...........f*...................................
  ...........ff...................................
  ...........ff...................................
  .........ffff...................................
  ..........ff.f..................................
  ...........*f...................................
  ..........ffwf..................................
  ...........ff...................................
  ..........ff*f..................................
  ...........*w...................................
  .........fsfff..................................
  ...........*w...................................
  ...........f*....CC...........................##
  ...........**..CCaCC..........................##
  ..........f***.Caaaa....1.....................##
  ...........w***Caaaa..........................##
  ...........f****aaaa..........................##
  ..........*ww***CCCCwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ..........fwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ..........wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ..........*###..................................
  ..........*###..................................
  ..........*.....................................
  ................................................
  ................................................
  ..........*.....................................
  ..........*.....................................
  ..........*.....................................
  ................................................
  ................................................

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example plan (illustrative, not advice: W2 is at bearing 0°):
    {"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}
```

## act seat 1 turn 3

plan: `{"steps":[{"walk":{"dir":"right","px":20}},{"cast":{"aim_deg":18.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":0.46,"retreat":{"to":[138,121]},"wand":1}}]}`

```
== seat 1 turn 3: plan accepted (2 steps) ==
your steps:
  1. walk ok (ended at [123, 121], moved [+20, +0])
  2. cast ok (ended at [123, 121], moved [+0, +0])
after your turn: W1 at [140, 121] hp 104; W2 at [404, 121] hp 96
  W1 took 16 Burn (touching Fire)
what happened since:
  T3 W1 cast wand 1 at 18.0° power 46%
  T3 W1 moved [103, 121] -> [124, 121] in its action
  T3 impact [398, 119] on W2
  T3 W2 took 12 Impact (direct hit, by seat 1)
  T3 chaos resolves
  T3 W1 is now Burning
  T3 W1 took 16 Burn (touching Fire)
  T4 W2 to act
  T3 settled (after retreat and chaos): W1 at [140, 121] hp 104; W2 at [404, 121] hp 96
  T4 W1 took 12 Burn (touching Fire)
hp: W1 120 -> 92 now at [140, 121]; W2 108 -> 96 now at [404, 121]
NEXT: seat 2 (W2, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 2
```

## observe seat 1 (turn 4)

```
== seat 1 observation, turn 4 round 2: not your turn ==
{"v":2,"turn":4,"round":2,"phase":"Action","you":"W1","your_turn":false,"ticks_left":1200,"wind":0.36,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[140,121],"hp":92,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":100},"status":["Burning"],"standing_on":"Wood","walk_room":{"left":3,"right":4},"near":["Smoke 4 px below","Fire 4 px left","Wood 8 px below","Ember 13 px below"]},{"id":"W2","team":"B","pos":[404,121],"hp":96,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":264,"up":0,"dist":264,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Stone","at":[148,121]},"near":["Wood 8 px below","Acid 14 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 45 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 60 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 87 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 12 px"},{"mat":"Fire","bbox":[116,116,147,131],"cells":31,"near":"W1 is in it"},{"mat":"Ember","bbox":[116,148,131,171],"cells":21,"near":"W1, 28 px"},{"mat":"Ember","bbox":[108,176,123,215],"cells":19,"near":"W1, 57 px"},{"mat":"Ember","bbox":[104,220,119,235],"cells":15,"near":"W1, 101 px"},{"mat":"Ember","bbox":[120,128,135,139],"cells":14,"near":"W1, 8 px"},{"mat":"Ember","bbox":[120,140,127,143],"cells":3,"near":"W1, 23 px"}],"skyline":[158,170,170,170,170,170,170,271,263,81,102,117,248,199,154,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T3 W1 cast wand 1 at 18.0° power 46%","T3 W1 moved [103, 121] -> [124, 121] in its action","T3 impact [398, 119] on W2","T3 W2 took 12 Impact (direct hit, by seat 1)","T3 chaos resolves","T3 W1 is now Burning","T3 W1 took 16 Burn (touching Fire)","T4 W2 to act","T3 settled (after retreat and chaos): W1 at [140, 121] hp 104; W2 at [404, 121] hp 96","T4 W1 took 12 Burn (touching Fire)"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  .......s.....s.sssw..........................w........w.........
  .............^s.ssw..........................w........w.........
  ..............s.ssw..........................w........w.........
  ..............^^..w..........................w........w.........
  .............s.sssw..........................w........w.........
  ..............s.s.w..........................w........w.........
  ..............sssswoo..aC..............Ca..oow........w.........
  ........^...^..ssswoowwaCw............wCawwoow........w.........
  .........*s...ss.swwwwwwww............wwwwwwww........w.........
  ...............sssss..................................w.........
  ..........*...^ssss...................................w.........
  ...............sss....................................w.........
  ...........a..sfsf##o......................o##......a.w.........
  .........**a..fff1foo......................oo#....2.aaw.........
  .........##....f*wwww......................wwwwwwwwwwww.........
  ...............**...............................................
  .........*.....*................................................
  #........*....**...............................................#
  #.........*...***..............................................#
  ddddddd...*...**...........mwmmmmmmwm....................ddddddd
  #######...,...***..........mmmmmmmmmm....................#######
  #######..,....*..............m####m......................#######
  #######..*...***.............m####m......................#######
  #######..,,..**####..........m####m..........#####.......#######
  #######..,,..**####..........m####m..........#####.......#######
  #######..,....*####..........m####m..........#####.......#######
  #######..,,..**####..........m####m..........#####.......#######
  ######~~~~~~~**###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [92,89], row 0 is the top. Legend: #=Stone *=Ember .=Air 1=W1 C=Crystal ^=Steam a=Acid f=Fire o=Oil s=Smoke w=Wood
  .....................s..........................
  ..............s.........ss......................
  ...............................s................
  ..................s....s.....s..................
  ..............s..........s...s..................
  ..........^...s.....s.s.........................
  ................................................
  ...................s............................
  ................................................
  ......................s.s.......................
  ....................s....s......................
  ..............s.................................
  ..............s............s....................
  ..........s..........s......s...................
  ................s...........####..CC............
  CC..............f.....fff...####.CCoCC..........
  aC...........^..f......f1.f.####.ooooC..........
  aC..........fff..f..f...ff.f####.ooooC..........
  aC............ffff.f.f...s..####.ooooC..........
  CC............fffff*wfwwffwwwwwwwCCCCC..........
  .................f*wwwwwwwwwwwwwwwwwww..........
  ................*wsww*wwwwwwwwwwwwwwww..........
  .....................*.............###..........
  ..............*...*..*.............###..........
  ................................................
  ..............*.*...............................
  ................*...............................
  ................................................
  ................................................
  ................................................
  ................*...............................
  ..............*.................................

YOUR OPTIONS (W1: mana 78, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  (not your turn: wait for the other seat)
```

## observe seat 1 (turn 4)

```
== seat 1 observation, turn 4 round 2: not your turn ==
{"v":2,"turn":4,"round":2,"phase":"Action","you":"W1","your_turn":false,"ticks_left":1200,"wind":0.36,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[140,121],"hp":92,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":100},"status":["Burning"],"standing_on":"Wood","walk_room":{"left":3,"right":4},"near":["Smoke 4 px below","Fire 4 px left","Wood 8 px below","Ember 13 px below"]},{"id":"W2","team":"B","pos":[404,121],"hp":96,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":264,"up":0,"dist":264,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Stone","at":[148,121]},"near":["Wood 8 px below","Acid 14 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 45 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 60 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 87 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 12 px"},{"mat":"Fire","bbox":[116,116,147,131],"cells":31,"near":"W1 is in it"},{"mat":"Ember","bbox":[116,148,131,171],"cells":21,"near":"W1, 28 px"},{"mat":"Ember","bbox":[108,176,123,215],"cells":19,"near":"W1, 57 px"},{"mat":"Ember","bbox":[104,220,119,235],"cells":15,"near":"W1, 101 px"},{"mat":"Ember","bbox":[120,128,135,139],"cells":14,"near":"W1, 8 px"},{"mat":"Ember","bbox":[120,140,127,143],"cells":3,"near":"W1, 23 px"}],"skyline":[158,170,170,170,170,170,170,271,263,81,102,117,248,199,154,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T3 W1 cast wand 1 at 18.0° power 46%","T3 W1 moved [103, 121] -> [124, 121] in its action","T3 impact [398, 119] on W2","T3 W2 took 12 Impact (direct hit, by seat 1)","T3 chaos resolves","T3 W1 is now Burning","T3 W1 took 16 Burn (touching Fire)","T4 W2 to act","T3 settled (after retreat and chaos): W1 at [140, 121] hp 104; W2 at [404, 121] hp 96","T4 W1 took 12 Burn (touching Fire)"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  .......s.....s.sssw..........................w........w.........
  .............^s.ssw..........................w........w.........
  ..............s.ssw..........................w........w.........
  ..............^^..w..........................w........w.........
  .............s.sssw..........................w........w.........
  ..............s.s.w..........................w........w.........
  ..............sssswoo..aC..............Ca..oow........w.........
  ........^...^..ssswoowwaCw............wCawwoow........w.........
  .........*s...ss.swwwwwwww............wwwwwwww........w.........
  ...............sssss..................................w.........
  ..........*...^ssss...................................w.........
  ...............sss....................................w.........
  ...........a..sfsf##o......................o##......a.w.........
  .........**a..fff1foo......................oo#....2.aaw.........
  .........##....f*wwww......................wwwwwwwwwwww.........
  ...............**...............................................
  .........*.....*................................................
  #........*....**...............................................#
  #.........*...***..............................................#
  ddddddd...*...**...........mwmmmmmmwm....................ddddddd
  #######...,...***..........mmmmmmmmmm....................#######
  #######..,....*..............m####m......................#######
  #######..*...***.............m####m......................#######
  #######..,,..**####..........m####m..........#####.......#######
  #######..,,..**####..........m####m..........#####.......#######
  #######..,....*####..........m####m..........#####.......#######
  #######..,,..**####..........m####m..........#####.......#######
  ######~~~~~~~**###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [92,89], row 0 is the top. Legend: #=Stone *=Ember .=Air 1=W1 C=Crystal ^=Steam a=Acid f=Fire o=Oil s=Smoke w=Wood
  .....................s..........................
  ..............s.........ss......................
  ...............................s................
  ..................s....s.....s..................
  ..............s..........s...s..................
  ..........^...s.....s.s.........................
  ................................................
  ...................s............................
  ................................................
  ......................s.s.......................
  ....................s....s......................
  ..............s.................................
  ..............s............s....................
  ..........s..........s......s...................
  ................s...........####..CC............
  CC..............f.....fff...####.CCoCC..........
  aC...........^..f......f1.f.####.ooooC..........
  aC..........fff..f..f...ff.f####.ooooC..........
  aC............ffff.f.f...s..####.ooooC..........
  CC............fffff*wfwwffwwwwwwwCCCCC..........
  .................f*wwwwwwwwwwwwwwwwwww..........
  ................*wsww*wwwwwwwwwwwwwwww..........
  .....................*.............###..........
  ..............*...*..*.............###..........
  ................................................
  ..............*.*...............................
  ................*...............................
  ................................................
  ................................................
  ................................................
  ................*...............................
  ..............*.................................

YOUR OPTIONS (W1: mana 78, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  (not your turn: wait for the other seat)
```

## observe seat 2 (turn 4)

```
== seat 2 observation, turn 4 round 2: YOUR TURN ==
{"v":2,"turn":4,"round":2,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":0.36,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[140,121],"hp":92,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":100},"status":["Burning"],"standing_on":"Wood","rel":{"dx":-264,"up":0,"dist":264,"bearing_deg":180},"los":{"clear":false,"blocked_by":"Stone","at":[363,121]},"near":["Smoke 4 px below","Fire 4 px left","Wood 8 px below","Ember 13 px below"]},{"id":"W2","team":"B","you":true,"pos":[404,121],"hp":96,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","walk_room":{"left":36,"right":9},"below":"Oil, 107 px down","near":["Wood 8 px below","Acid 14 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 45 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 60 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 87 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 12 px"},{"mat":"Fire","bbox":[116,116,147,131],"cells":31,"near":"W1 is in it"},{"mat":"Ember","bbox":[116,148,131,171],"cells":21,"near":"W1, 28 px"},{"mat":"Ember","bbox":[108,176,123,215],"cells":19,"near":"W1, 57 px"},{"mat":"Ember","bbox":[104,220,119,235],"cells":15,"near":"W1, 101 px"},{"mat":"Ember","bbox":[120,128,135,139],"cells":14,"near":"W1, 8 px"},{"mat":"Ember","bbox":[120,140,127,143],"cells":3,"near":"W1, 23 px"}],"skyline":[158,170,170,170,170,170,170,271,263,81,102,117,248,199,154,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T2 W2 cast wand 1 at 170.0° power 100%","T2 W2 stayed at [402, 121]","T2 impact [79, 88] on Wood","T2 chaos resolves","T2 wind now +0.36","T3 W1 to act","T2 settled (after retreat and chaos): W1 at [103, 121] hp 120; W2 at [402, 121] hp 108","T3 W1 cast wand 1 at 18.0° power 46%","T3 W1 moved [103, 121] -> [124, 121] in its action","T3 impact [398, 119] on W2","T3 W2 took 12 Impact (direct hit, by seat 1)","T3 chaos resolves","T3 W1 is now Burning","T3 W1 took 16 Burn (touching Fire)","T4 W2 to act","T3 settled (after retreat and chaos): W1 at [140, 121] hp 104; W2 at [404, 121] hp 96","T4 W1 took 12 Burn (touching Fire)"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  .......s.....s.sssw..........................w........w.........
  .............^s.ssw..........................w........w.........
  ..............s.ssw..........................w........w.........
  ..............^^..w..........................w........w.........
  .............s.sssw..........................w........w.........
  ..............s.s.w..........................w........w.........
  ..............sssswoo..aC..............Ca..oow........w.........
  ........^...^..ssswoowwaCw............wCawwoow........w.........
  .........*s...ss.swwwwwwww............wwwwwwww........w.........
  ...............sssss..................................w.........
  ..........*...^ssss...................................w.........
  ...............sss....................................w.........
  ...........a..sfsf##o......................o##......a.w.........
  .........**a..fff1foo......................oo#....2.aaw.........
  .........##....f*wwww......................wwwwwwwwwwww.........
  ...............**...............................................
  .........*.....*................................................
  #........*....**...............................................#
  #.........*...***..............................................#
  ddddddd...*...**...........mwmmmmmmwm....................ddddddd
  #######...,...***..........mmmmmmmmmm....................#######
  #######..,....*..............m####m......................#######
  #######..*...***.............m####m......................#######
  #######..,,..**####..........m####m..........#####.......#######
  #######..,,..**####..........m####m..........#####.......#######
  #######..,....*####..........m####m..........#####.......#######
  #######..,,..**####..........m####m..........#####.......#######
  ######~~~~~~~**###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [356,89], row 0 is the top. Legend: #=Stone .=Air 2=W2 C=Crystal a=Acid w=Wood
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ......................................w.........
  ####............................CC....w.........
  ####..........................CCaCC...w.........
  ####....................2.....Caaaa...w.........
  ####..........................Caaaa...w.........
  ####..........................Caaaa...w.........
  wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwCCCCCwwwww........
  wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww........
  wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww........
  .....................................###........
  .....................................###........
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................

YOUR OPTIONS (W2: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W1 is at bearing 180°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --wand 1 --aim 160 --power 0.7 --seat 2
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 2 --plan '{"steps":[{"cast":{"wand":1,"aim_deg":160,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 1 at 150.0° power 30% from [404, 121]:
  path: [390, 114] [376, 108] [362, 103] [348, 99] [334, 97] [320, 96] [306, 96] [292, 97] [278, 100] [264, 104] [250, 110] [236, 116] [222, 124] [208, 133] [194, 143] [180, 155] [166, 168] [152, 182] [138, 197] [135, 201]
  impact after 116 ticks at [135, 201] on Dirt
  closest to W1 (at [140, 121]): 51 px, at [177, 157]
```

## preview

```
preview wand 1 at 150.0° power 45% from [404, 121]:
  path: [383, 110] [362, 99] [341, 91] [320, 83] [314, 82]
  impact after 26 ticks at [314, 82] on Wood
  closest to W1 (at [140, 121]): 178 px, at [314, 82]
```

## preview

```
preview wand 1 at 150.0° power 60% from [404, 121]:
  path: [376, 106] [348, 91] [327, 82]
  impact after 17 ticks at [327, 82] on Wood
  closest to W1 (at [140, 121]): 191 px, at [327, 82]
```

## preview

```
preview wand 1 at 150.0° power 80% from [404, 121]:
  path: [367, 100] [331, 82]
  impact after 12 ticks at [331, 82] on Wood
  closest to W1 (at [140, 121]): 194 px, at [331, 82]
```

## preview

```
preview wand 1 at 150.0° power 100% from [404, 121]:
  path: [357, 95] [333, 82]
  impact after 10 ticks at [333, 82] on Wood
  closest to W1 (at [140, 121]): 196 px, at [333, 82]
```

## preview

```
preview wand 1 at 160.0° power 30% from [404, 121]:
  path: [389, 116] [374, 113] [358, 110] [343, 109] [328, 110] [313, 111] [298, 114] [282, 118] [267, 123] [252, 130] [237, 138] [221, 147] [206, 157] [191, 169] [176, 182] [161, 196] [146, 211]
  impact after 102 ticks at [146, 211] on Stone
  closest to W1 (at [140, 121]): 69 px, at [186, 173]
```

## preview

```
preview wand 1 at 160.0° power 45% from [404, 121]:
  path: [381, 113] [358, 107] [336, 102] [313, 98] [290, 96] [267, 95] [244, 95] [222, 96] [199, 99] [176, 102] [153, 107] [130, 114] [108, 121] [103, 129] [125, 139] [148, 151] [171, 163] [194, 177] [217, 193] [231, 202]
  impact after 118 ticks at [231, 202] on Metal
  closest to W1 (at [140, 121]): 9 px, at [138, 112]
```

## preview

```
preview wand 1 at 160.0° power 60% from [404, 121]:
  path: [374, 111] [343, 102] [313, 94] [282, 87] [252, 82] [221, 78] [193, 76] [223, 75] [254, 74] [284, 75] [314, 77]
  impact after 66 ticks at [314, 77] on Wood
  closest to W1 (at [140, 121]): 69 px, at [193, 76]
```

## preview

```
preview wand 1 at 160.0° power 80% from [404, 121]:
  path: [363, 107] [323, 94] [282, 83] [242, 72] [201, 63] [161, 56] [150, 54]
  impact after 38 ticks at [150, 54] on Wood
  closest to W1 (at [140, 121]): 67 px, at [154, 55]
```

## preview

```
preview wand 1 at 160.0° power 100% from [404, 121]:
  path: [353, 103] [303, 87] [252, 72] [201, 58] [150, 45] [150, 45]
  impact after 31 ticks at [150, 45] on Wood
  closest to W1 (at [140, 121]): 76 px, at [167, 49]
```

## preview

```
preview wand 1 at 170.0° power 30% from [404, 121]:
  path: [388, 119] [372, 118] [364, 118]
  impact after 16 ticks at [364, 118] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 118]
```

## preview

```
preview wand 1 at 170.0° power 45% from [404, 121]:
  path: [380, 118] [356, 115] [332, 114] [308, 115] [284, 116] [261, 119] [237, 123] [213, 129] [189, 135] [165, 143] [141, 152] [125, 159]
  impact after 71 ticks at [125, 159] on Ember
  closest to W1 (at [140, 121]): 29 px, at [153, 148]
```

## preview

```
preview wand 1 at 170.0° power 60% from [404, 121]:
  path: [372, 116] [340, 112] [308, 110] [277, 109] [245, 109] [213, 111] [181, 113] [149, 117] [144, 118]
  impact after 50 ticks at [144, 118] on wizard W1
  closest to W1 (at [140, 121]): 5 px, at [144, 118]
```

## preview

```
preview wand 1 at 170.0° power 80% from [404, 121]:
  path: [361, 114] [319, 109] [276, 105] [234, 102] [191, 100] [149, 99] [106, 100] [64, 102] [21, 106] [0, 108]
  impact after 58 ticks at [0, 108] on nothing: it leaves the map
  closest to W1 (at [140, 121]): 21 px, at [135, 100]
```

## preview

```
preview wand 1 at 170.0° power 100% from [404, 121]:
  path: [351, 112] [298, 105] [245, 99] [191, 94] [138, 90] [85, 88] [32, 87] [5, 87]
  impact after 46 ticks at [5, 87] on nothing: it leaves the map
  closest to W1 (at [140, 121]): 30 px, at [147, 91]
```

## preview

```
preview wand 1 at 175.0° power 30% from [404, 121]:
  path: [388, 120] [372, 121] [364, 122]
  impact after 16 ticks at [364, 122] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 122]
```

## preview

```
preview wand 1 at 175.0° power 45% from [404, 121]:
  path: [380, 120] [364, 119]
  impact after 11 ticks at [364, 119] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 119]
```

## preview

```
preview wand 1 at 175.0° power 60% from [404, 121]:
  path: [372, 119] [364, 119]
  impact after 8 ticks at [364, 119] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 119]
```

## preview

```
preview wand 1 at 175.0° power 80% from [404, 121]:
  path: [364, 118]
  impact after 6 ticks at [364, 118] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 118]
```

## preview

```
preview wand 1 at 175.0° power 100% from [404, 121]:
  path: [364, 118]
  impact after 5 ticks at [364, 118] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 118]
```

## preview

```
preview wand 1 at 180.0° power 30% from [404, 121]:
  path: [388, 122] [372, 124] [364, 125]
  impact after 16 ticks at [364, 125] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 125]
```

## preview

```
preview wand 1 at 180.0° power 45% from [404, 121]:
  path: [380, 122] [364, 123]
  impact after 11 ticks at [364, 123] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 123]
```

## preview

```
preview wand 1 at 180.0° power 60% from [404, 121]:
  path: [372, 122] [364, 122]
  impact after 8 ticks at [364, 122] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 122]
```

## preview

```
preview wand 1 at 180.0° power 80% from [404, 121]:
  path: [364, 122]
  impact after 6 ticks at [364, 122] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 122]
```

## preview

```
preview wand 1 at 180.0° power 100% from [404, 121]:
  path: [364, 121]
  impact after 5 ticks at [364, 121] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 121]
```

## preview

```
preview wand 1 at 185.0° power 30% from [404, 121]:
  path: [388, 123] [372, 127] [367, 127]
  impact after 14 ticks at [367, 127] on Wood
  closest to W1 (at [140, 121]): 227 px, at [367, 127]
```

## preview

```
preview wand 1 at 185.0° power 45% from [404, 121]:
  path: [380, 124] [364, 126]
  impact after 11 ticks at [364, 126] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 126]
```

## preview

```
preview wand 1 at 185.0° power 60% from [404, 121]:
  path: [372, 125] [364, 125]
  impact after 8 ticks at [364, 125] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 125]
```

## preview

```
preview wand 1 at 185.0° power 80% from [404, 121]:
  path: [364, 125]
  impact after 6 ticks at [364, 125] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 125]
```

## preview

```
preview wand 1 at 185.0° power 100% from [404, 121]:
  path: [364, 124]
  impact after 5 ticks at [364, 124] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 124]
```

## preview

```
preview wand 1 at 190.0° power 30% from [404, 121]:
  path: [388, 125] [378, 127]
  impact after 10 ticks at [378, 127] on Wood
  closest to W1 (at [140, 121]): 238 px, at [378, 127]
```

## preview

```
preview wand 1 at 190.0° power 45% from [404, 121]:
  path: [380, 126] [373, 127]
  impact after 8 ticks at [373, 127] on Wood
  closest to W1 (at [140, 121]): 233 px, at [373, 127]
```

## preview

```
preview wand 1 at 190.0° power 60% from [404, 121]:
  path: [372, 127] [368, 127]
  impact after 7 ticks at [368, 127] on Wood
  closest to W1 (at [140, 121]): 228 px, at [368, 127]
```

## preview

```
preview wand 1 at 190.0° power 80% from [404, 121]:
  path: [370, 127]
  impact after 5 ticks at [370, 127] on Wood
  closest to W1 (at [140, 121]): 230 px, at [370, 127]
```

## preview

```
preview wand 1 at 190.0° power 100% from [404, 121]:
  path: [370, 127]
  impact after 4 ticks at [370, 127] on Wood
  closest to W1 (at [140, 121]): 230 px, at [370, 127]
```

## preview

```
preview wand 1 at 200.0° power 30% from [404, 121]:
  path: [389, 127] [387, 127]
  impact after 7 ticks at [387, 127] on Wood
  closest to W1 (at [140, 121]): 247 px, at [387, 127]
```

## preview

```
preview wand 1 at 200.0° power 45% from [404, 121]:
  path: [386, 127]
  impact after 5 ticks at [386, 127] on Wood
  closest to W1 (at [140, 121]): 246 px, at [386, 127]
```

## preview

```
preview wand 1 at 200.0° power 60% from [404, 121]:
  path: [387, 127]
  impact after 4 ticks at [387, 127] on Wood
  closest to W1 (at [140, 121]): 247 px, at [387, 127]
```

## preview

```
preview wand 1 at 200.0° power 80% from [404, 121]:
  path: [387, 127]
  impact after 3 ticks at [387, 127] on Wood
  closest to W1 (at [140, 121]): 247 px, at [387, 127]
```

## preview

```
preview wand 1 at 200.0° power 100% from [404, 121]:
  path: [385, 127]
  impact after 3 ticks at [385, 127] on Wood
  closest to W1 (at [140, 121]): 245 px, at [385, 127]
```

## preview

```
preview wand 3 at 150.0° power 30% from [404, 121]:
  path: [392, 119] [381, 126] [380, 127]
  impact after 13 ticks at [380, 127] on Wood
  closest to W1 (at [140, 121]): 240 px, at [380, 127]
```

## preview

```
preview wand 3 at 150.0° power 45% from [404, 121]:
  path: [386, 116] [369, 119] [364, 121]
  impact after 14 ticks at [364, 121] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 121]
```

## preview

```
preview wand 3 at 150.0° power 60% from [404, 121]:
  path: [380, 112] [357, 112] [334, 120] [312, 137] [289, 162] [286, 168]
  impact after 32 ticks at [286, 168] on Wood
  closest to W1 (at [140, 121]): 153 px, at [286, 167]
```

## preview

```
preview wand 3 at 150.0° power 80% from [404, 121]:
  path: [373, 108] [342, 103] [311, 106] [280, 118] [250, 139] [220, 168] [190, 205] [161, 251] [150, 271]
  impact after 51 ticks at [150, 271] on Bedrock
  closest to W1 (at [140, 121]): 90 px, at [210, 179]
```

## preview

```
preview wand 3 at 150.0° power 100% from [404, 121]:
  path: [365, 103] [326, 94] [287, 93] [248, 100] [210, 116] [172, 140] [135, 173] [111, 198]
  impact after 46 ticks at [111, 198] on Ember
  closest to W1 (at [140, 121]): 35 px, at [166, 145]
```

## preview

```
preview wand 3 at 160.0° power 30% from [404, 121]:
  path: [391, 121] [382, 127]
  impact after 11 ticks at [382, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [382, 127], 22 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 242 px, at [382, 127]
```

## preview

```
preview wand 3 at 160.0° power 45% from [404, 121]:
  path: [385, 119] [366, 125] [364, 126]
  impact after 13 ticks at [364, 126] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 126]
```

## preview

```
preview wand 3 at 160.0° power 60% from [404, 121]:
  path: [378, 117] [364, 118]
  impact after 10 ticks at [364, 118] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 118]
```

## preview

```
preview wand 3 at 160.0° power 80% from [404, 121]:
  path: [370, 113] [336, 114] [303, 124] [269, 141] [236, 168] [230, 174]
  impact after 32 ticks at [230, 174] on Metal
  closest to W1 (at [140, 121]): 104 px, at [231, 173]
```

## preview

```
preview wand 3 at 160.0° power 100% from [404, 121]:
  path: [361, 110] [319, 108] [277, 114] [235, 129] [193, 152] [152, 183] [133, 201]
  impact after 39 ticks at [133, 201] on Dirt
  closest to W1 (at [140, 121]): 56 px, at [173, 167]
```

## preview

```
preview wand 3 at 170.0° power 30% from [404, 121]:
  path: [391, 124] [385, 127]
  impact after 9 ticks at [385, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [385, 127], 19 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 245 px, at [385, 127]
```

## preview

```
preview wand 3 at 170.0° power 45% from [404, 121]:
  path: [384, 122] [372, 127]
  impact after 10 ticks at [372, 127] on Wood
  closest to W1 (at [140, 121]): 232 px, at [372, 127]
```

## preview

```
preview wand 3 at 170.0° power 60% from [404, 121]:
  path: [377, 121] [364, 124]
  impact after 10 ticks at [364, 124] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 124]
```

## preview

```
preview wand 3 at 170.0° power 80% from [404, 121]:
  path: [368, 120] [364, 120]
  impact after 7 ticks at [364, 120] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 120]
```

## preview

```
preview wand 3 at 170.0° power 100% from [404, 121]:
  path: [364, 118]
  impact after 6 ticks at [364, 118] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 118]
```

## preview

```
preview wand 3 at 175.0° power 30% from [404, 121]:
  path: [391, 125] [387, 127]
  impact after 8 ticks at [387, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [387, 127], 18 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 247 px, at [387, 127]
```

## preview

```
preview wand 3 at 175.0° power 45% from [404, 121]:
  path: [384, 124] [376, 127]
  impact after 9 ticks at [376, 127] on Wood
  closest to W1 (at [140, 121]): 236 px, at [376, 127]
```

## preview

```
preview wand 3 at 175.0° power 60% from [404, 121]:
  path: [377, 124] [365, 127]
  impact after 9 ticks at [365, 127] on Wood
  closest to W1 (at [140, 121]): 225 px, at [365, 127]
```

## preview

```
preview wand 3 at 175.0° power 80% from [404, 121]:
  path: [368, 123] [364, 123]
  impact after 7 ticks at [364, 123] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 123]
```

## preview

```
preview wand 3 at 175.0° power 100% from [404, 121]:
  path: [364, 121]
  impact after 6 ticks at [364, 121] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 121]
```

## preview

```
preview wand 3 at 180.0° power 30% from [404, 121]:
  path: [391, 126] [389, 127]
  impact after 7 ticks at [389, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [389, 127], 16 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 249 px, at [389, 127]
```

## preview

```
preview wand 3 at 180.0° power 45% from [404, 121]:
  path: [384, 126] [381, 127]
  impact after 7 ticks at [381, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [381, 127], 23 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 241 px, at [381, 127]
```

## preview

```
preview wand 3 at 180.0° power 60% from [404, 121]:
  path: [377, 126] [373, 127]
  impact after 7 ticks at [373, 127] on Wood
  closest to W1 (at [140, 121]): 233 px, at [373, 127]
```

## preview

```
preview wand 3 at 180.0° power 80% from [404, 121]:
  path: [368, 126] [364, 127]
  impact after 7 ticks at [364, 127] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 127]
```

## preview

```
preview wand 3 at 180.0° power 100% from [404, 121]:
  path: [364, 125]
  impact after 6 ticks at [364, 125] on Stone
  closest to W1 (at [140, 121]): 224 px, at [364, 125]
```

## preview

```
preview wand 3 at 185.0° power 30% from [404, 121]:
  path: [391, 127] [390, 127]
  impact after 7 ticks at [390, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [390, 127], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 250 px, at [390, 127]
```

## preview

```
preview wand 3 at 185.0° power 45% from [404, 121]:
  path: [385, 127]
  impact after 6 ticks at [385, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [385, 127], 19 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 245 px, at [385, 127]
```

## preview

```
preview wand 3 at 185.0° power 60% from [404, 121]:
  path: [378, 127]
  impact after 6 ticks at [378, 127] on Wood
  closest to W1 (at [140, 121]): 238 px, at [378, 127]
```

## preview

```
preview wand 3 at 185.0° power 80% from [404, 121]:
  path: [372, 127]
  impact after 6 ticks at [372, 127] on Wood
  closest to W1 (at [140, 121]): 232 px, at [372, 127]
```

## preview

```
preview wand 3 at 185.0° power 100% from [404, 121]:
  path: [367, 127]
  impact after 5 ticks at [367, 127] on Wood
  closest to W1 (at [140, 121]): 227 px, at [367, 127]
```

## preview

```
preview wand 3 at 190.0° power 30% from [404, 121]:
  path: [392, 127]
  impact after 6 ticks at [392, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [392, 127], 13 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 252 px, at [392, 127]
```

## preview

```
preview wand 3 at 190.0° power 45% from [404, 121]:
  path: [386, 127]
  impact after 6 ticks at [386, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [386, 127], 18 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 246 px, at [386, 127]
```

## preview

```
preview wand 3 at 190.0° power 60% from [404, 121]:
  path: [383, 127]
  impact after 5 ticks at [383, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [383, 127], 21 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 243 px, at [383, 127]
```

## preview

```
preview wand 3 at 190.0° power 80% from [404, 121]:
  path: [381, 127]
  impact after 4 ticks at [381, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [381, 127], 23 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 241 px, at [381, 127]
```

## preview

```
preview wand 3 at 190.0° power 100% from [404, 121]:
  path: [377, 127]
  impact after 4 ticks at [377, 127] on Wood
  closest to W1 (at [140, 121]): 237 px, at [377, 127]
```

## preview

```
preview wand 3 at 200.0° power 30% from [404, 121]:
  path: [394, 127]
  impact after 5 ticks at [394, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [394, 127], 11 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 254 px, at [394, 127]
```

## preview

```
preview wand 3 at 200.0° power 45% from [404, 121]:
  path: [392, 127]
  impact after 4 ticks at [392, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [392, 127], 13 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 252 px, at [392, 127]
```

## preview

```
preview wand 3 at 200.0° power 60% from [404, 121]:
  path: [390, 127]
  impact after 4 ticks at [390, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [390, 127], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 250 px, at [390, 127]
```

## preview

```
preview wand 3 at 200.0° power 80% from [404, 121]:
  path: [390, 127]
  impact after 3 ticks at [390, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [390, 127], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 250 px, at [390, 127]
```

## preview

```
preview wand 3 at 200.0° power 100% from [404, 121]:
  path: [388, 127]
  impact after 3 ticks at [388, 127] on Wood
  WARNING (self-blast guard, the cast would be refused): the shot would land at [388, 127], 17 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [140, 121]): 248 px, at [388, 127]
```

## preview

```
preview wand 1 at 170.0° power 60% from [404, 121]:
  path: [372, 116] [340, 112] [308, 110] [277, 109] [245, 109] [213, 111]
  no impact within 36 ticks (0.6 s); the shot flies on from the last point (--ticks up to 180 looks further)
  closest to W1 (at [140, 121]): 73 px, at [213, 111]
```

## act seat 2 turn 4

plan: `{"steps":[{"cast":{"aim_deg":170.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":0.6,"retreat":"stay","wand":1}}]}`

```
== seat 2 turn 4: plan accepted (1 steps) ==
your steps:
  1. cast ok (ended at [404, 121], moved [+0, +0])
after your turn: W1 at [138, 191] hp 30; W2 at [404, 121] hp 96
what happened since:
  T4 W2 cast wand 1 at 170.0° power 60%
  T4 W2 stayed at [404, 121]
  T4 impact [143, 118] on W1
  T4 W1 took 12 Impact (direct hit, by seat 2)
  T4 chaos resolves
  T4 W1 took 7 Burn (touching Ember)
  T4 wind now +0.57
  T4 W1 took 10 Burn (Burning status)
  T5 W1 to act
  T4 settled (after retreat and chaos): W1 at [138, 191] hp 30; W2 at [404, 121] hp 96
hp: W1 92 -> 30 now at [138, 191]; W2 96 -> 96 now at [404, 121]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 1
```

## observe seat 1 (turn 5)

```
== seat 1 observation, turn 5 round 3: YOUR TURN ==
{"v":2,"turn":5,"round":3,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.57,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[138,191],"hp":30,"mana":100,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Ash","walk_room":{"left":15,"right":3},"near":["Smoke 14 px right"]},{"id":"W2","team":"B","pos":[404,121],"hp":96,"mana":78,"hover":100,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":266,"up":70,"dist":275,"bearing_deg":15},"los":{"clear":false,"blocked_by":"Wood","at":[224,169]},"near":["Wood 8 px below","Acid 14 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[184,228,231,243],"cells":81,"near":"W1, 59 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 77 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 121 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 87 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 12 px"},{"mat":"Ember","bbox":[164,128,167,131],"cells":5,"near":"W1, 65 px"},{"mat":"Ember","bbox":[168,200,171,211],"cells":4,"near":"W1, 31 px"},{"mat":"Ember","bbox":[160,220,163,227],"cells":3,"near":"W1, 36 px"},{"mat":"Ember","bbox":[160,240,163,243],"cells":1,"near":"W1, 53 px"},{"mat":"Ember","bbox":[168,188,171,191],"cells":1,"near":"W1, 30 px"}],"skyline":[158,170,170,170,170,170,170,269,262,130,120,117,267,268,201,198,198,198,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T3 W1 cast wand 1 at 18.0° power 46%","T3 W1 moved [103, 121] -> [124, 121] in its action","T3 impact [398, 119] on W2","T3 W2 took 12 Impact (direct hit, by seat 1)","T3 chaos resolves","T3 W1 is now Burning","T3 W1 took 16 Burn (touching Fire)","T4 W2 to act","T3 settled (after retreat and chaos): W1 at [140, 121] hp 104; W2 at [404, 121] hp 96","T4 W1 took 45 Burn (touching Fire)","T4 W2 cast wand 1 at 170.0° power 60%","T4 W2 stayed at [404, 121]","T4 impact [143, 118] on W1","T4 W1 took 12 Impact (direct hit, by seat 2)","T4 chaos resolves","T4 W1 took 7 Burn (touching Ember)","T4 wind now +0.57","T4 W1 took 10 Burn (Burning status)","T5 W1 to act","T4 settled (after retreat and chaos): W1 at [138, 191] hp 30; W2 at [404, 121] hp 96"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  ..................w..........................w........w.........
  ..................w..........................w........w.........
  ..................w..........................w........w.........
  ..................w......s...................w........w.........
  ..................w..........................w........w.........
  ..................w..........................w........w.........
  ..................woo..aC.s............Ca..oow........w.........
  ..................woowwaCw.s..........wCawwoow........w.........
  ..................wwwwwwww.s.s........wwwwwwww........w.........
  ....................sss.sss...........................w.........
  ...................ssssss..s..........................w.........
  ..................s..s.s.sss..........................w.........
  ...........a......##os.s.ss................o##......a.w.........
  ..........aa......#ooss..ss................oo#....2.aaw.........
  .........##........s*s.ss.sss..............wwwwwwwwwwww.........
  ...................s....sss.s...................................
  .................s..s.s..ssss...................................
  #...................s..s.ss....................................#
  #...................ss..ssss...................................#
  ddddddd...........sss..s..smwmmmmmmwm....................ddddddd
  #######............^sss.sssmmmmmmmmmm....................#######
  #######..........1...*ss.ssssm####m......................#######
  #######........,,,.s^s.s.sss.m####m......................#######
  #######.......#####^s*^ss..s.m####m..........#####.......#######
  #######.......#####..*^^sssssm####m..........#####.......#######
  #######.......#####.*ss^s^.s.m####m..........#####.......#######
  #######.......#####.f.^^sfsffm####m..........#####.......#######
  ######~~~~~~~~~####.~.fffffffm####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~o*o~o~ffffm####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [90,159], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 ^=Steam d=Dirt s=Smoke
  ................................................
  .....................................s..........
  .........................................s......
  ................................................
  ....................................s...........
  ..............................s...s.............
  .............................s..................
  .................................s..............
  ......................................s.........
  ...............................^................
  ............................................s.s.
  ...................................^............
  ...................................ss.....s.....
  ................................................
  ................................................
  ................................................
  ........................1..........s.^.*.....s..
  ...............................s................
  ................................................
  .................,,,,,,,,,............^..s......
  ...............,,,,,,,,,,,,.s............s......
  ..............dddddddddddddd.......s....^......^
  ..............##############...^.....s.*...^....
  ..............##############.........s..^.....^.
  ..............##############...........*.^......
  ..............##############...........*........
  ..............##############...................^
  ..............##############....................
  ..............##############...............s..^.
  ..............##############...........s........
  ..............##############.......*...........^
  ..............##############.......*.........^..

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example plan (illustrative, not advice: W2 is at bearing 15°):
    {"steps":[{"cast":{"wand":1,"aim_deg":35,"power":0.7,"retreat":"flee"}}]}
```

## act seat 1 turn 5

plan: `{"steps":[{"walk":{"dir":"left","px":12}},{"cast":{"aim_deg":15.5,"allow_self_blast":false,"only_if_arrived":false,"overcast":false,"power":1.0,"retreat":"left","wand":1}}]}`

```
== seat 1 turn 5: plan accepted (2 steps) ==
your steps:
  1. walk ok (ended at [126, 191], moved [-12, +0])
  2. cast ok (ended at [126, 191], moved [+0, +0])
after your turn: W1 at [118, 192] hp 30; W2 at [404, 145] hp 34
what happened since:
  T5 W1 cast wand 1 at 15.5° power 100%
  T5 W1 moved [138, 191] -> [125, 191] in its action
  T5 impact [417, 131] on Wood
  T5 W2 is now Burning
  T5 W2 took 52 Burn (touching Fire)
  T5 chaos resolves
  T5 W2 took 10 Burn (Burning status)
  T6 W2 to act
  T5 settled (after retreat and chaos): W1 at [118, 192] hp 30; W2 at [404, 145] hp 34
hp: W1 30 -> 30 now at [118, 192]; W2 96 -> 34 now at [404, 205]
NEXT: seat 2 (W2, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 2
```

## observe seat 1 (turn 6)

```
== seat 1 observation, turn 6 round 3: not your turn ==
{"v":2,"turn":6,"round":3,"phase":"Action","you":"W1","your_turn":false,"ticks_left":1200,"wind":0.57,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[118,192],"hp":30,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Ash","walk_room":{"left":0,"right":23}},{"id":"W2","team":"B","pos":[404,205],"hp":34,"mana":100,"hover":100,"grounded":false,"stains":{"Burning":50},"status":["Burning"],"below":"Fire, 14 px down","rel":{"dx":286,"up":-13,"dist":286,"bearing_deg":357},"los":{"clear":false,"blocked_by":"Metal","at":[232,197]},"near":["Ember 6 px left","Smoke 7 px up-left","Fire 17 px down-left"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[392,220,459,235],"cells":133,"near":"W2, 15 px"},{"mat":"Ember","bbox":[348,180,399,223],"cells":99,"near":"W2, 5 px"},{"mat":"Fire","bbox":[320,224,367,235],"cells":61,"near":"W2, 41 px"},{"mat":"Fire","bbox":[428,96,439,131],"cells":47,"near":"W2, 77 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 68 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 130 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 147 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 78 px"},{"mat":"Ember","bbox":[348,152,359,195],"cells":20,"near":"W2, 46 px"},{"mat":"Ember","bbox":[416,196,431,215],"cells":17,"near":"W2, 12 px"}],"skyline":[158,170,170,170,170,170,170,269,262,130,120,117,267,268,201,198,198,198,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,130,157,198,201,214,233,117,120,126,272,272,170,170,170,170,170,170,158],"events":["T5 W1 cast wand 1 at 15.5° power 100%","T5 W1 moved [138, 191] -> [125, 191] in its action","T5 impact [417, 131] on Wood","T5 W2 is now Burning","T5 W2 took 52 Burn (touching Fire)","T5 chaos resolves","T5 W2 took 10 Burn (Burning status)","T6 W2 to act","T5 settled (after retreat and chaos): W1 at [118, 192] hp 30; W2 at [404, 145] hp 34"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  ..................w.......s..................wsssss..sw.........
  ..................w...........^..............w..s....sw.........
  ..................w.......^s.................w...s....w.........
  ..................w..........................ws.ss..s.w.........
  ..................w........^.................wss.....sw.s.......
  ..................w.......^..................wsss.....w.........
  ..................woo..aC....s.........Ca..oows.......w.........
  ..................woowwaCw............wCawwoow........w.........
  ..................wwwwwwww............wwwwwwwws.......w.........
  .....................................................sw.........
  ..............................................s......ffs........
  .....................................................ff.........
  ...........a......##o......................o##......aff.........
  ..........aa......#oo.....................soo#f.....aff.........
  .........##.........#.....................**..f......ff.........
  ...........................................*.........*..........
  ...........................................*......ss.*..........
  #...........................................*..*....s**........#
  #..........................^................*..*...ss*.........#
  ddddddd....................mwmmmmmmwm.....***..*....**s..ddddddd
  #######....................mmmmmmmmmm.....***.*......*s..#######
  #######......................m####m........*****..s.s*s.s#######
  #######.......1,,,...........m####m........*.****sss**.ss#######
  #######.......#####..........m####m........*******2s**.ss#######
  #######.......#####..........m####m.........**####*s**sss#######
  #######.......#####..........m####m........s*f###fffs*sss#######
  #######.......#####..........m####m.....fsffff###fffffffff######
  ######~~~~~~~~~####..........m####mooooofffff*###fffffffff######
  ######~~~~~~~~~###~~~~~~~~~~~m####mooooooooo*o###~~~*ooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [70,160], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 d=Dirt
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ........................1.......................
  ................................................
  ................................................
  .........................,,,,,,,,,,,,...........
  ........................,,,,,,,,,,,,,,..........
  ........................dddddddddddddd..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........

YOUR OPTIONS (W1: mana 78, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  (not your turn: wait for the other seat)
```

## observe seat 1 (turn 6)

```
== seat 1 observation, turn 6 round 3: not your turn ==
{"v":2,"turn":6,"round":3,"phase":"Action","you":"W1","your_turn":false,"ticks_left":1200,"wind":0.57,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[118,192],"hp":30,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Ash","walk_room":{"left":0,"right":23}},{"id":"W2","team":"B","pos":[404,205],"hp":34,"mana":100,"hover":100,"grounded":false,"stains":{"Burning":50},"status":["Burning"],"below":"Fire, 14 px down","rel":{"dx":286,"up":-13,"dist":286,"bearing_deg":357},"los":{"clear":false,"blocked_by":"Metal","at":[232,197]},"near":["Ember 6 px left","Smoke 7 px up-left","Fire 17 px down-left"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[392,220,459,235],"cells":133,"near":"W2, 15 px"},{"mat":"Ember","bbox":[348,180,399,223],"cells":99,"near":"W2, 5 px"},{"mat":"Fire","bbox":[320,224,367,235],"cells":61,"near":"W2, 41 px"},{"mat":"Fire","bbox":[428,96,439,131],"cells":47,"near":"W2, 77 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 68 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 130 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 147 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 78 px"},{"mat":"Ember","bbox":[348,152,359,195],"cells":20,"near":"W2, 46 px"},{"mat":"Ember","bbox":[416,196,431,215],"cells":17,"near":"W2, 12 px"}],"skyline":[158,170,170,170,170,170,170,269,262,130,120,117,267,268,201,198,198,198,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,130,157,198,201,214,233,117,120,126,272,272,170,170,170,170,170,170,158],"events":["T5 W1 cast wand 1 at 15.5° power 100%","T5 W1 moved [138, 191] -> [125, 191] in its action","T5 impact [417, 131] on Wood","T5 W2 is now Burning","T5 W2 took 52 Burn (touching Fire)","T5 chaos resolves","T5 W2 took 10 Burn (Burning status)","T6 W2 to act","T5 settled (after retreat and chaos): W1 at [118, 192] hp 30; W2 at [404, 145] hp 34"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  ..................w.......s..................wsssss..sw.........
  ..................w...........^..............w..s....sw.........
  ..................w.......^s.................w...s....w.........
  ..................w..........................ws.ss..s.w.........
  ..................w........^.................wss.....sw.s.......
  ..................w.......^..................wsss.....w.........
  ..................woo..aC....s.........Ca..oows.......w.........
  ..................woowwaCw............wCawwoow........w.........
  ..................wwwwwwww............wwwwwwwws.......w.........
  .....................................................sw.........
  ..............................................s......ffs........
  .....................................................ff.........
  ...........a......##o......................o##......aff.........
  ..........aa......#oo.....................soo#f.....aff.........
  .........##.........#.....................**..f......ff.........
  ...........................................*.........*..........
  ...........................................*......ss.*..........
  #...........................................*..*....s**........#
  #..........................^................*..*...ss*.........#
  ddddddd....................mwmmmmmmwm.....***..*....**s..ddddddd
  #######....................mmmmmmmmmm.....***.*......*s..#######
  #######......................m####m........*****..s.s*s.s#######
  #######.......1,,,...........m####m........*.****sss**.ss#######
  #######.......#####..........m####m........*******2s**.ss#######
  #######.......#####..........m####m.........**####*s**sss#######
  #######.......#####..........m####m........s*f###fffs*sss#######
  #######.......#####..........m####m.....fsffff###fffffffff######
  ######~~~~~~~~~####..........m####mooooofffff*###fffffffff######
  ######~~~~~~~~~###~~~~~~~~~~~m####mooooooooo*o###~~~*ooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [70,160], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 d=Dirt
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ........................1.......................
  ................................................
  ................................................
  .........................,,,,,,,,,,,,...........
  ........................,,,,,,,,,,,,,,..........
  ........................dddddddddddddd..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........

YOUR OPTIONS (W1: mana 78, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  (not your turn: wait for the other seat)
```

## observe seat 2 (turn 6)

```
== seat 2 observation, turn 6 round 3: YOUR TURN ==
{"v":2,"turn":6,"round":3,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":0.57,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[118,192],"hp":30,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Ash","rel":{"dx":-286,"up":13,"dist":286,"bearing_deg":177},"los":{"clear":false,"blocked_by":"Stone","at":[393,205]}},{"id":"W2","team":"B","you":true,"pos":[404,205],"hp":34,"mana":100,"hover":100,"grounded":false,"stains":{"Burning":50},"status":["Burning"],"below":"Fire, 14 px down","near":["Ember 6 px left","Smoke 7 px up-left","Fire 17 px down-left"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[392,220,459,235],"cells":133,"near":"W2, 15 px"},{"mat":"Ember","bbox":[348,180,399,223],"cells":99,"near":"W2, 5 px"},{"mat":"Fire","bbox":[320,224,367,235],"cells":61,"near":"W2, 41 px"},{"mat":"Fire","bbox":[428,96,439,131],"cells":47,"near":"W2, 77 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 68 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 130 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 147 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 78 px"},{"mat":"Ember","bbox":[348,152,359,195],"cells":20,"near":"W2, 46 px"},{"mat":"Ember","bbox":[416,196,431,215],"cells":17,"near":"W2, 12 px"}],"skyline":[158,170,170,170,170,170,170,269,262,130,120,117,267,268,201,198,198,198,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,130,157,198,201,214,233,117,120,126,272,272,170,170,170,170,170,170,158],"events":["T4 W2 cast wand 1 at 170.0° power 60%","T4 W2 stayed at [404, 121]","T4 impact [143, 118] on W1","T4 W1 took 12 Impact (direct hit, by seat 2)","T4 chaos resolves","T4 W1 took 7 Burn (touching Ember)","T4 wind now +0.57","T4 W1 took 10 Burn (Burning status)","T5 W1 to act","T4 settled (after retreat and chaos): W1 at [138, 191] hp 30; W2 at [404, 121] hp 96","T5 W1 cast wand 1 at 15.5° power 100%","T5 W1 moved [138, 191] -> [125, 191] in its action","T5 impact [417, 131] on Wood","T5 W2 is now Burning","T5 W2 took 52 Burn (touching Fire)","T5 chaos resolves","T5 W2 took 10 Burn (Burning status)","T6 W2 to act","T5 settled (after retreat and chaos): W1 at [118, 192] hp 30; W2 at [404, 145] hp 34"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  ..................w.......s..................wsssss..sw.........
  ..................w...........^..............w..s....sw.........
  ..................w.......^s.................w...s....w.........
  ..................w..........................ws.ss..s.w.........
  ..................w........^.................wss.....sw.s.......
  ..................w.......^..................wsss.....w.........
  ..................woo..aC....s.........Ca..oows.......w.........
  ..................woowwaCw............wCawwoow........w.........
  ..................wwwwwwww............wwwwwwwws.......w.........
  .....................................................sw.........
  ..............................................s......ffs........
  .....................................................ff.........
  ...........a......##o......................o##......aff.........
  ..........aa......#oo.....................soo#f.....aff.........
  .........##.........#.....................**..f......ff.........
  ...........................................*.........*..........
  ...........................................*......ss.*..........
  #...........................................*..*....s**........#
  #..........................^................*..*...ss*.........#
  ddddddd....................mwmmmmmmwm.....***..*....**s..ddddddd
  #######....................mmmmmmmmmm.....***.*......*s..#######
  #######......................m####m........*****..s.s*s.s#######
  #######.......1,,,...........m####m........*.****sss**.ss#######
  #######.......#####..........m####m........*******2s**.ss#######
  #######.......#####..........m####m.........**####*s**sss#######
  #######.......#####..........m####m........s*f###fffs*sss#######
  #######.......#####..........m####m.....fsffff###fffffffff######
  ######~~~~~~~~~####..........m####mooooofffff*###fffffffff######
  ######~~~~~~~~~###~~~~~~~~~~~m####mooooooooo*o###~~~*ooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [356,173], row 0 is the top. Legend: #=Stone *=Ember .=Air 2=W2 ^=Steam d=Dirt f=Fire o=Oil s=Smoke
  ....................................*..s........
  ...................................**...........
  ...................................**...........
  .*....*...........................*s............
  *.....**.*...............................s......
  .....................................s...s......
  .....*.*.*.......................s.*............
  .......**...*......................*.s........s.
  *.......**.*.*........s..s.........*....s.......
  .....*.....*..........s.........................
  ..........*.......s......s.........s............
  ........*.......................s............s..
  ...........*.****......s..s.......*.*...........
  ....s.************..............*...............
  .....*********ddd**..s.s.......*.s**.........s..
  ...*.##############............s...s............
  .s...##############.....2....s.**...*.....s.....
  s*.s.##############.s*.....s...*s..*............
  **...##############........s..s....*..s.s...s...
  *ss.*##############..........s...*..........s...
  ..*.*##############....*........*...........s...
  *....##############...s....s.s..*...........s...
  *...*##############...^..............s...s....ss
  ..*..##############f*..........s..*.............
  s...*##############...*.........................
  ..f.f##############f*...f.fs.....f..............
  ..s.s##############*...ff.ffffff.ff*.ss.........
  .ff.f##############f.ffffff.fff..*ffff.f...fffs.
  f.fff##############fffff.fffffffff.fffffff.ffff.
  fffoo##############ffffofoo.f.ffffffffff.fff.ffs
  ooooo##############ff*oooo*foo**ooooooooooooooff
  *oo**##############*oooooooooooooooooooooooooooo

YOUR OPTIONS (W2: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W1 is at bearing 177°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --wand 1 --aim 157 --power 0.7 --seat 2
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 2 --plan '{"steps":[{"cast":{"wand":1,"aim_deg":157,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 2 (turn 6)

```
== seat 2 observation, turn 6 round 3: YOUR TURN ==
{"v":2,"turn":6,"round":3,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":0.57,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[118,192],"hp":30,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Ash","rel":{"dx":-286,"up":13,"dist":286,"bearing_deg":177},"los":{"clear":false,"blocked_by":"Stone","at":[393,205]}},{"id":"W2","team":"B","you":true,"pos":[404,205],"hp":34,"mana":100,"hover":100,"grounded":false,"stains":{"Burning":50},"status":["Burning"],"below":"Fire, 14 px down","near":["Ember 6 px left","Smoke 7 px up-left","Fire 17 px down-left"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[392,220,459,235],"cells":133,"near":"W2, 15 px"},{"mat":"Ember","bbox":[348,180,399,223],"cells":99,"near":"W2, 5 px"},{"mat":"Fire","bbox":[320,224,367,235],"cells":61,"near":"W2, 41 px"},{"mat":"Fire","bbox":[428,96,439,131],"cells":47,"near":"W2, 77 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 68 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 130 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 147 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 78 px"},{"mat":"Ember","bbox":[348,152,359,195],"cells":20,"near":"W2, 46 px"},{"mat":"Ember","bbox":[416,196,431,215],"cells":17,"near":"W2, 12 px"}],"skyline":[158,170,170,170,170,170,170,269,262,130,120,117,267,268,201,198,198,198,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,130,157,198,201,214,233,117,120,126,272,272,170,170,170,170,170,170,158],"events":["T4 W2 cast wand 1 at 170.0° power 60%","T4 W2 stayed at [404, 121]","T4 impact [143, 118] on W1","T4 W1 took 12 Impact (direct hit, by seat 2)","T4 chaos resolves","T4 W1 took 7 Burn (touching Ember)","T4 wind now +0.57","T4 W1 took 10 Burn (Burning status)","T5 W1 to act","T4 settled (after retreat and chaos): W1 at [138, 191] hp 30; W2 at [404, 121] hp 96","T5 W1 cast wand 1 at 15.5° power 100%","T5 W1 moved [138, 191] -> [125, 191] in its action","T5 impact [417, 131] on Wood","T5 W2 is now Burning","T5 W2 took 52 Burn (touching Fire)","T5 chaos resolves","T5 W2 took 10 Burn (Burning status)","T6 W2 to act","T5 settled (after retreat and chaos): W1 at [118, 192] hp 30; W2 at [404, 145] hp 34"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  ..................w.......s..................wsssss..sw.........
  ..................w...........^..............w..s....sw.........
  ..................w.......^s.................w...s....w.........
  ..................w..........................ws.ss..s.w.........
  ..................w........^.................wss.....sw.s.......
  ..................w.......^..................wsss.....w.........
  ..................woo..aC....s.........Ca..oows.......w.........
  ..................woowwaCw............wCawwoow........w.........
  ..................wwwwwwww............wwwwwwwws.......w.........
  .....................................................sw.........
  ..............................................s......ffs........
  .....................................................ff.........
  ...........a......##o......................o##......aff.........
  ..........aa......#oo.....................soo#f.....aff.........
  .........##.........#.....................**..f......ff.........
  ...........................................*.........*..........
  ...........................................*......ss.*..........
  #...........................................*..*....s**........#
  #..........................^................*..*...ss*.........#
  ddddddd....................mwmmmmmmwm.....***..*....**s..ddddddd
  #######....................mmmmmmmmmm.....***.*......*s..#######
  #######......................m####m........*****..s.s*s.s#######
  #######.......1,,,...........m####m........*.****sss**.ss#######
  #######.......#####..........m####m........*******2s**.ss#######
  #######.......#####..........m####m.........**####*s**sss#######
  #######.......#####..........m####m........s*f###fffs*sss#######
  #######.......#####..........m####m.....fsffff###fffffffff######
  ######~~~~~~~~~####..........m####mooooofffff*###fffffffff######
  ######~~~~~~~~~###~~~~~~~~~~~m####mooooooooo*o###~~~*ooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [356,173], row 0 is the top. Legend: #=Stone *=Ember .=Air 2=W2 ^=Steam d=Dirt f=Fire o=Oil s=Smoke
  ....................................*..s........
  ...................................**...........
  ...................................**...........
  .*....*...........................*s............
  *.....**.*...............................s......
  .....................................s...s......
  .....*.*.*.......................s.*............
  .......**...*......................*.s........s.
  *.......**.*.*........s..s.........*....s.......
  .....*.....*..........s.........................
  ..........*.......s......s.........s............
  ........*.......................s............s..
  ...........*.****......s..s.......*.*...........
  ....s.************..............*...............
  .....*********ddd**..s.s.......*.s**.........s..
  ...*.##############............s...s............
  .s...##############.....2....s.**...*.....s.....
  s*.s.##############.s*.....s...*s..*............
  **...##############........s..s....*..s.s...s...
  *ss.*##############..........s...*..........s...
  ..*.*##############....*........*...........s...
  *....##############...s....s.s..*...........s...
  *...*##############...^..............s...s....ss
  ..*..##############f*..........s..*.............
  s...*##############...*.........................
  ..f.f##############f*...f.fs.....f..............
  ..s.s##############*...ff.ffffff.ff*.ss.........
  .ff.f##############f.ffffff.fff..*ffff.f...fffs.
  f.fff##############fffff.fffffffff.fffffff.ffff.
  fffoo##############ffffofoo.f.ffffffffff.fff.ffs
  ooooo##############ff*oooo*foo**ooooooooooooooff
  *oo**##############*oooooooooooooooooooooooooooo

YOUR OPTIONS (W2: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W1 is at bearing 177°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --wand 1 --aim 157 --power 0.7 --seat 2
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 2 --plan '{"steps":[{"cast":{"wand":1,"aim_deg":157,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [299, 160])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss); retreat "stay" will try to hover to footing, but if fuel runs out you fall
preview wand 1 at 167.0° power 60% from [299, 160]:
  path: [267, 153] [236, 148] [204, 144] [173, 141] [141, 140] [110, 140] [78, 141] [47, 143] [15, 147] [5, 148]
  impact after 57 ticks at [5, 148] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 52 px, at [125, 140]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [262, 168])
preview wand 1 at 167.0° power 60% from [262, 168]:
  path: [230, 161] [199, 156] [167, 152] [136, 149] [104, 148] [73, 148] [41, 149] [10, 151] [4, 152]
  impact after 50 ticks at [4, 152] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 43 px, at [125, 149]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 18 px from target; hover fuel 100 -> 0 (ends at [250, 168])
preview wand 1 at 167.0° power 60% from [250, 168]:
  path: [218, 161] [187, 156] [155, 152] [124, 149] [92, 148] [61, 148] [29, 149] [3, 151]
  impact after 48 ticks at [3, 151] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 43 px, at [129, 150]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [282, 159])
preview wand 1 at 167.0° power 60% from [282, 159]:
  path: [250, 152] [219, 147] [187, 143] [156, 140] [124, 139] [93, 139] [61, 140] [30, 142] [3, 145]
  impact after 54 ticks at [3, 145] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 53 px, at [124, 139]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 180.0° power 30% from [294, 253]:
  path: [280, 254]
  impact after 6 ticks at [280, 254] on Metal
  closest to W1 (at [118, 192]): 173 px, at [280, 254]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 180.0° power 45% from [294, 253]:
  path: [280, 253]
  impact after 4 ticks at [280, 253] on Metal
  closest to W1 (at [118, 192]): 173 px, at [280, 253]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 180.0° power 60% from [294, 253]:
  path: [280, 253]
  impact after 3 ticks at [280, 253] on Metal
  closest to W1 (at [118, 192]): 173 px, at [280, 253]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 180.0° power 80% from [294, 253]:
  path: [280, 253]
  impact after 3 ticks at [280, 253] on Metal
  closest to W1 (at [118, 192]): 173 px, at [280, 253]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 180.0° power 100% from [294, 253]:
  path: [280, 253]
  impact after 2 ticks at [280, 253] on Metal
  closest to W1 (at [118, 192]): 173 px, at [280, 253]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 185.0° power 30% from [294, 253]:
  path: [278, 255] [276, 255]
  impact after 7 ticks at [276, 255] on Stone
  closest to W1 (at [118, 192]): 170 px, at [276, 255]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 185.0° power 45% from [294, 253]:
  path: [280, 254]
  impact after 4 ticks at [280, 254] on Metal
  closest to W1 (at [118, 192]): 173 px, at [280, 254]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 185.0° power 60% from [294, 253]:
  path: [280, 254]
  impact after 3 ticks at [280, 254] on Metal
  closest to W1 (at [118, 192]): 173 px, at [280, 254]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 185.0° power 80% from [294, 253]:
  path: [280, 254]
  impact after 3 ticks at [280, 254] on Metal
  closest to W1 (at [118, 192]): 173 px, at [280, 254]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 185.0° power 100% from [294, 253]:
  path: [280, 254]
  impact after 2 ticks at [280, 254] on Metal
  closest to W1 (at [118, 192]): 173 px, at [280, 254]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 190.0° power 30% from [294, 253]:
  path: [278, 257] [276, 257]
  impact after 7 ticks at [276, 257] on Stone
  closest to W1 (at [118, 192]): 170 px, at [276, 257]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 190.0° power 45% from [294, 253]:
  path: [276, 256]
  impact after 5 ticks at [276, 256] on Stone
  closest to W1 (at [118, 192]): 170 px, at [276, 256]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 190.0° power 60% from [294, 253]:
  path: [276, 256]
  impact after 4 ticks at [276, 256] on Stone
  closest to W1 (at [118, 192]): 170 px, at [276, 256]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 190.0° power 80% from [294, 253]:
  path: [276, 256]
  impact after 3 ticks at [276, 256] on Stone
  closest to W1 (at [118, 192]): 170 px, at [276, 256]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 190.0° power 100% from [294, 253]:
  path: [276, 256]
  impact after 3 ticks at [276, 256] on Stone
  closest to W1 (at [118, 192]): 170 px, at [276, 256]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 195.0° power 30% from [294, 253]:
  path: [278, 258] [276, 259]
  impact after 8 ticks at [276, 259] on Stone
  closest to W1 (at [118, 192]): 171 px, at [276, 259]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 195.0° power 45% from [294, 253]:
  path: [276, 258]
  impact after 5 ticks at [276, 258] on Stone
  closest to W1 (at [118, 192]): 171 px, at [276, 258]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 195.0° power 60% from [294, 253]:
  path: [276, 257]
  impact after 4 ticks at [276, 257] on Stone
  closest to W1 (at [118, 192]): 170 px, at [276, 257]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 195.0° power 80% from [294, 253]:
  path: [276, 258]
  impact after 3 ticks at [276, 258] on Stone
  closest to W1 (at [118, 192]): 171 px, at [276, 258]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 195.0° power 100% from [294, 253]:
  path: [276, 258]
  impact after 3 ticks at [276, 258] on Stone
  closest to W1 (at [118, 192]): 171 px, at [276, 258]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 200.0° power 30% from [294, 253]:
  path: [279, 259] [276, 260]
  impact after 8 ticks at [276, 260] on Stone
  closest to W1 (at [118, 192]): 172 px, at [276, 260]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 200.0° power 45% from [294, 253]:
  path: [276, 259]
  impact after 5 ticks at [276, 259] on Stone
  closest to W1 (at [118, 192]): 171 px, at [276, 259]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 200.0° power 60% from [294, 253]:
  path: [276, 260]
  impact after 4 ticks at [276, 260] on Stone
  closest to W1 (at [118, 192]): 172 px, at [276, 260]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 200.0° power 80% from [294, 253]:
  path: [276, 260]
  impact after 3 ticks at [276, 260] on Stone
  closest to W1 (at [118, 192]): 172 px, at [276, 260]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 200.0° power 100% from [294, 253]:
  path: [276, 259]
  impact after 3 ticks at [276, 259] on Stone
  closest to W1 (at [118, 192]): 171 px, at [276, 259]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 120.0° power 30% from [294, 253]:
  path: [288, 246] [282, 248] [280, 251]
  impact after 15 ticks at [280, 251] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 251], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 172 px, at [281, 249]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 120.0° power 40% from [294, 253]:
  path: [285, 242] [280, 240]
  impact after 11 ticks at [280, 240] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 240], 19 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 168 px, at [280, 240]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 120.0° power 50% from [294, 253]:
  path: [283, 238] [280, 236]
  impact after 8 ticks at [280, 236] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 236], 22 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 167 px, at [280, 236]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 120.0° power 60% from [294, 253]:
  path: [281, 234] [280, 234]
  impact after 7 ticks at [280, 234] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 234], 23 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 167 px, at [280, 234]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 120.0° power 70% from [294, 253]:
  path: [280, 232]
  impact after 6 ticks at [280, 232] on Metal
  closest to W1 (at [118, 192]): 166 px, at [280, 232]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 120.0° power 80% from [294, 253]:
  path: [280, 231]
  impact after 5 ticks at [280, 231] on Metal
  closest to W1 (at [118, 192]): 166 px, at [280, 231]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 130.0° power 30% from [294, 253]:
  path: [286, 247] [280, 248]
  impact after 11 ticks at [280, 248] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 248], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 171 px, at [280, 248]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 130.0° power 40% from [294, 253]:
  path: [283, 244] [280, 243]
  impact after 8 ticks at [280, 243] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 243], 17 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 169 px, at [280, 243]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 130.0° power 50% from [294, 253]:
  path: [280, 240] [280, 240]
  impact after 7 ticks at [280, 240] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 240], 19 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 168 px, at [280, 240]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 130.0° power 60% from [294, 253]:
  path: [280, 239]
  impact after 6 ticks at [280, 239] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 239], 19 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 168 px, at [280, 239]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 130.0° power 70% from [294, 253]:
  path: [280, 239]
  impact after 5 ticks at [280, 239] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 239], 19 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 168 px, at [280, 239]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 130.0° power 80% from [294, 253]:
  path: [280, 238]
  impact after 4 ticks at [280, 238] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 238], 20 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 168 px, at [280, 238]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 140.0° power 30% from [294, 253]:
  path: [284, 249] [280, 250]
  impact after 9 ticks at [280, 250] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 250], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 172 px, at [280, 250]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 140.0° power 40% from [294, 253]:
  path: [280, 246] [280, 246]
  impact after 7 ticks at [280, 246] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 246], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 170 px, at [280, 246]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 140.0° power 50% from [294, 253]:
  path: [280, 244]
  impact after 6 ticks at [280, 244] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 244], 16 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 170 px, at [280, 244]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 140.0° power 60% from [294, 253]:
  path: [280, 244]
  impact after 5 ticks at [280, 244] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 244], 16 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 170 px, at [280, 244]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 140.0° power 70% from [294, 253]:
  path: [280, 243]
  impact after 4 ticks at [280, 243] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 243], 17 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 169 px, at [280, 243]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 140.0° power 80% from [294, 253]:
  path: [280, 243]
  impact after 4 ticks at [280, 243] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 243], 17 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 169 px, at [280, 243]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 30% from [294, 253]:
  path: [283, 251] [280, 252]
  impact after 8 ticks at [280, 252] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 252], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 172 px, at [280, 252]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 40% from [294, 253]:
  path: [280, 249]
  impact after 6 ticks at [280, 249] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 249], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 171 px, at [280, 249]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 50% from [294, 253]:
  path: [280, 248]
  impact after 5 ticks at [280, 248] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 248], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 171 px, at [280, 248]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 60% from [294, 253]:
  path: [280, 247]
  impact after 4 ticks at [280, 247] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 247], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 171 px, at [280, 247]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 70% from [294, 253]:
  path: [280, 246]
  impact after 4 ticks at [280, 246] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 246], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 170 px, at [280, 246]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 80% from [294, 253]:
  path: [280, 246]
  impact after 3 ticks at [280, 246] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 246], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 170 px, at [280, 246]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 160.0° power 30% from [294, 253]:
  path: [282, 253] [280, 253]
  impact after 7 ticks at [280, 253] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 253], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 173 px, at [280, 253]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 160.0° power 40% from [294, 253]:
  path: [280, 251]
  impact after 6 ticks at [280, 251] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 251], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 172 px, at [280, 251]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 160.0° power 50% from [294, 253]:
  path: [280, 250]
  impact after 5 ticks at [280, 250] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 250], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 172 px, at [280, 250]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 160.0° power 60% from [294, 253]:
  path: [280, 250]
  impact after 4 ticks at [280, 250] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 250], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 172 px, at [280, 250]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 160.0° power 70% from [294, 253]:
  path: [280, 250]
  impact after 3 ticks at [280, 250] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 250], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 172 px, at [280, 250]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 160.0° power 80% from [294, 253]:
  path: [280, 249]
  impact after 3 ticks at [280, 249] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 249], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 171 px, at [280, 249]
```

## observe seat 1 (turn 6)

```
== seat 1 observation, turn 6 round 3: not your turn ==
{"v":2,"turn":6,"round":3,"phase":"Action","you":"W1","your_turn":false,"ticks_left":1200,"wind":0.57,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[118,192],"hp":30,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Ash","walk_room":{"left":0,"right":23}},{"id":"W2","team":"B","pos":[404,205],"hp":34,"mana":100,"hover":100,"grounded":false,"stains":{"Burning":50},"status":["Burning"],"below":"Fire, 14 px down","rel":{"dx":286,"up":-13,"dist":286,"bearing_deg":357},"los":{"clear":false,"blocked_by":"Metal","at":[232,197]},"near":["Ember 6 px left","Smoke 7 px up-left","Fire 17 px down-left"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[392,220,459,235],"cells":133,"near":"W2, 15 px"},{"mat":"Ember","bbox":[348,180,399,223],"cells":99,"near":"W2, 5 px"},{"mat":"Fire","bbox":[320,224,367,235],"cells":61,"near":"W2, 41 px"},{"mat":"Fire","bbox":[428,96,439,131],"cells":47,"near":"W2, 77 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 68 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 130 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 147 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 78 px"},{"mat":"Ember","bbox":[348,152,359,195],"cells":20,"near":"W2, 46 px"},{"mat":"Ember","bbox":[416,196,431,215],"cells":17,"near":"W2, 12 px"}],"skyline":[158,170,170,170,170,170,170,269,262,130,120,117,267,268,201,198,198,198,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,130,157,198,201,214,233,117,120,126,272,272,170,170,170,170,170,170,158],"events":["T5 W1 cast wand 1 at 15.5° power 100%","T5 W1 moved [138, 191] -> [125, 191] in its action","T5 impact [417, 131] on Wood","T5 W2 is now Burning","T5 W2 took 52 Burn (touching Fire)","T5 chaos resolves","T5 W2 took 10 Burn (Burning status)","T6 W2 to act","T5 settled (after retreat and chaos): W1 at [118, 192] hp 30; W2 at [404, 145] hp 34"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  ..................w.......s..................wsssss..sw.........
  ..................w...........^..............w..s....sw.........
  ..................w.......^s.................w...s....w.........
  ..................w..........................ws.ss..s.w.........
  ..................w........^.................wss.....sw.s.......
  ..................w.......^..................wsss.....w.........
  ..................woo..aC....s.........Ca..oows.......w.........
  ..................woowwaCw............wCawwoow........w.........
  ..................wwwwwwww............wwwwwwwws.......w.........
  .....................................................sw.........
  ..............................................s......ffs........
  .....................................................ff.........
  ...........a......##o......................o##......aff.........
  ..........aa......#oo.....................soo#f.....aff.........
  .........##.........#.....................**..f......ff.........
  ...........................................*.........*..........
  ...........................................*......ss.*..........
  #...........................................*..*....s**........#
  #..........................^................*..*...ss*.........#
  ddddddd....................mwmmmmmmwm.....***..*....**s..ddddddd
  #######....................mmmmmmmmmm.....***.*......*s..#######
  #######......................m####m........*****..s.s*s.s#######
  #######.......1,,,...........m####m........*.****sss**.ss#######
  #######.......#####..........m####m........*******2s**.ss#######
  #######.......#####..........m####m.........**####*s**sss#######
  #######.......#####..........m####m........s*f###fffs*sss#######
  #######.......#####..........m####m.....fsffff###fffffffff######
  ######~~~~~~~~~####..........m####mooooofffff*###fffffffff######
  ######~~~~~~~~~###~~~~~~~~~~~m####mooooooooo*o###~~~*ooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [70,160], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 d=Dirt
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ........................1.......................
  ................................................
  ................................................
  .........................,,,,,,,,,,,,...........
  ........................,,,,,,,,,,,,,,..........
  ........................dddddddddddddd..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........

YOUR OPTIONS (W1: mana 78, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  (not your turn: wait for the other seat)
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 110.0° power 40% from [294, 253]:
  path: [288, 241] [283, 237] [280, 239]
  impact after 17 ticks at [280, 239] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 239], 19 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 168 px, at [280, 238]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 110.0° power 60% from [294, 253]:
  path: [285, 232] [280, 224]
  impact after 10 ticks at [280, 224] on Metal
  closest to W1 (at [118, 192]): 165 px, at [280, 224]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 110.0° power 80% from [294, 253]:
  path: [282, 224] [280, 219]
  impact after 8 ticks at [280, 219] on Metal
  closest to W1 (at [118, 192]): 164 px, at [280, 220]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 110.0° power 100% from [294, 253]:
  path: [280, 216]
  impact after 6 ticks at [280, 216] on Metal
  closest to W1 (at [118, 192]): 163 px, at [280, 216]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 130.0° power 40% from [294, 253]:
  path: [283, 244] [280, 243]
  impact after 8 ticks at [280, 243] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 243], 17 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 169 px, at [280, 243]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 130.0° power 60% from [294, 253]:
  path: [280, 239]
  impact after 6 ticks at [280, 239] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 239], 19 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 168 px, at [280, 239]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 130.0° power 80% from [294, 253]:
  path: [280, 238]
  impact after 4 ticks at [280, 238] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 238], 20 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 168 px, at [280, 238]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 130.0° power 100% from [294, 253]:
  path: [280, 238]
  impact after 3 ticks at [280, 238] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 238], 20 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 168 px, at [280, 238]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 40% from [294, 253]:
  path: [280, 249]
  impact after 6 ticks at [280, 249] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 249], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 171 px, at [280, 249]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 60% from [294, 253]:
  path: [280, 247]
  impact after 4 ticks at [280, 247] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 247], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 171 px, at [280, 247]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 80% from [294, 253]:
  path: [280, 246]
  impact after 3 ticks at [280, 246] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 246], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 170 px, at [280, 246]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 100% from [294, 253]:
  path: [280, 246]
  impact after 3 ticks at [280, 246] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 246], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 170 px, at [280, 246]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 165.0° power 40% from [294, 253]:
  path: [280, 253]
  impact after 6 ticks at [280, 253] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 253], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 173 px, at [280, 253]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 165.0° power 60% from [294, 253]:
  path: [280, 251]
  impact after 4 ticks at [280, 251] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 251], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 172 px, at [280, 251]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 165.0° power 80% from [294, 253]:
  path: [280, 251]
  impact after 3 ticks at [280, 251] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 251], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 172 px, at [280, 251]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 165.0° power 100% from [294, 253]:
  path: [280, 251]
  impact after 2 ticks at [280, 251] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 251], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 172 px, at [280, 251]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 100% from [294, 253]:
  path: [280, 246]
  impact after 3 ticks at [280, 246] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 246], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 170 px, at [280, 246]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 100% from [294, 253]:
  path: [280, 246]
  impact after 3 ticks at [280, 246] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 246], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 170 px, at [280, 246]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 3 at 150.0° power 100% from [294, 253]:
  path: [280, 246]
  impact after 3 ticks at [280, 246] on Metal
  WARNING (self-blast guard, the cast would be refused): the shot would land at [280, 246], 15 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 170 px, at [280, 246]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 167.0° power 60% from [294, 253]:
  path: [280, 251]
  impact after 3 ticks at [280, 251] on Metal
  closest to W1 (at [118, 192]): 172 px, at [280, 251]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 167.0° power 60% from [294, 253]:
  path: [280, 251]
  impact after 3 ticks at [280, 251] on Metal
  closest to W1 (at [118, 192]): 172 px, at [280, 251]
```

## observe seat 2 (turn 6)

```
== seat 2 observation, turn 6 round 3: YOUR TURN ==
{"v":2,"turn":6,"round":3,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":0.57,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[118,192],"hp":30,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Ash","rel":{"dx":-286,"up":13,"dist":286,"bearing_deg":177},"los":{"clear":false,"blocked_by":"Stone","at":[393,205]}},{"id":"W2","team":"B","you":true,"pos":[404,205],"hp":34,"mana":100,"hover":100,"grounded":false,"stains":{"Burning":50},"status":["Burning"],"below":"Fire, 14 px down","near":["Ember 6 px left","Smoke 7 px up-left","Fire 17 px down-left"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[392,220,459,235],"cells":133,"near":"W2, 15 px"},{"mat":"Ember","bbox":[348,180,399,223],"cells":99,"near":"W2, 5 px"},{"mat":"Fire","bbox":[320,224,367,235],"cells":61,"near":"W2, 41 px"},{"mat":"Fire","bbox":[428,96,439,131],"cells":47,"near":"W2, 77 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 68 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 130 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 147 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 78 px"},{"mat":"Ember","bbox":[348,152,359,195],"cells":20,"near":"W2, 46 px"},{"mat":"Ember","bbox":[416,196,431,215],"cells":17,"near":"W2, 12 px"}],"skyline":[158,170,170,170,170,170,170,269,262,130,120,117,267,268,201,198,198,198,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,130,157,198,201,214,233,117,120,126,272,272,170,170,170,170,170,170,158],"events":["T4 W2 cast wand 1 at 170.0° power 60%","T4 W2 stayed at [404, 121]","T4 impact [143, 118] on W1","T4 W1 took 12 Impact (direct hit, by seat 2)","T4 chaos resolves","T4 W1 took 7 Burn (touching Ember)","T4 wind now +0.57","T4 W1 took 10 Burn (Burning status)","T5 W1 to act","T4 settled (after retreat and chaos): W1 at [138, 191] hp 30; W2 at [404, 121] hp 96","T5 W1 cast wand 1 at 15.5° power 100%","T5 W1 moved [138, 191] -> [125, 191] in its action","T5 impact [417, 131] on Wood","T5 W2 is now Burning","T5 W2 took 52 Burn (touching Fire)","T5 chaos resolves","T5 W2 took 10 Burn (Burning status)","T6 W2 to act","T5 settled (after retreat and chaos): W1 at [118, 192] hp 30; W2 at [404, 145] hp 34"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  ..................w.......s..................wsssss..sw.........
  ..................w...........^..............w..s....sw.........
  ..................w.......^s.................w...s....w.........
  ..................w..........................ws.ss..s.w.........
  ..................w........^.................wss.....sw.s.......
  ..................w.......^..................wsss.....w.........
  ..................woo..aC....s.........Ca..oows.......w.........
  ..................woowwaCw............wCawwoow........w.........
  ..................wwwwwwww............wwwwwwwws.......w.........
  .....................................................sw.........
  ..............................................s......ffs........
  .....................................................ff.........
  ...........a......##o......................o##......aff.........
  ..........aa......#oo.....................soo#f.....aff.........
  .........##.........#.....................**..f......ff.........
  ...........................................*.........*..........
  ...........................................*......ss.*..........
  #...........................................*..*....s**........#
  #..........................^................*..*...ss*.........#
  ddddddd....................mwmmmmmmwm.....***..*....**s..ddddddd
  #######....................mmmmmmmmmm.....***.*......*s..#######
  #######......................m####m........*****..s.s*s.s#######
  #######.......1,,,...........m####m........*.****sss**.ss#######
  #######.......#####..........m####m........*******2s**.ss#######
  #######.......#####..........m####m.........**####*s**sss#######
  #######.......#####..........m####m........s*f###fffs*sss#######
  #######.......#####..........m####m.....fsffff###fffffffff######
  ######~~~~~~~~~####..........m####mooooofffff*###fffffffff######
  ######~~~~~~~~~###~~~~~~~~~~~m####mooooooooo*o###~~~*ooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [356,173], row 0 is the top. Legend: #=Stone *=Ember .=Air 2=W2 ^=Steam d=Dirt f=Fire o=Oil s=Smoke
  ....................................*..s........
  ...................................**...........
  ...................................**...........
  .*....*...........................*s............
  *.....**.*...............................s......
  .....................................s...s......
  .....*.*.*.......................s.*............
  .......**...*......................*.s........s.
  *.......**.*.*........s..s.........*....s.......
  .....*.....*..........s.........................
  ..........*.......s......s.........s............
  ........*.......................s............s..
  ...........*.****......s..s.......*.*...........
  ....s.************..............*...............
  .....*********ddd**..s.s.......*.s**.........s..
  ...*.##############............s...s............
  .s...##############.....2....s.**...*.....s.....
  s*.s.##############.s*.....s...*s..*............
  **...##############........s..s....*..s.s...s...
  *ss.*##############..........s...*..........s...
  ..*.*##############....*........*...........s...
  *....##############...s....s.s..*...........s...
  *...*##############...^..............s...s....ss
  ..*..##############f*..........s..*.............
  s...*##############...*.........................
  ..f.f##############f*...f.fs.....f..............
  ..s.s##############*...ff.ffffff.ff*.ss.........
  .ff.f##############f.ffffff.fff..*ffff.f...fffs.
  f.fff##############fffff.fffffffff.fffffff.ffff.
  fffoo##############ffffofoo.f.ffffffffff.fff.ffs
  ooooo##############ff*oooo*foo**ooooooooooooooff
  *oo**##############*oooooooooooooooooooooooooooo

YOUR OPTIONS (W2: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W1 is at bearing 177°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --wand 1 --aim 157 --power 0.7 --seat 2
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 2 --plan '{"steps":[{"cast":{"wand":1,"aim_deg":157,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 2 (turn 6)

```
== seat 2 observation, turn 6 round 3: YOUR TURN ==
{"v":2,"turn":6,"round":3,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":0.57,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[118,192],"hp":30,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Ash","rel":{"dx":-286,"up":13,"dist":286,"bearing_deg":177},"los":{"clear":false,"blocked_by":"Stone","at":[393,205]}},{"id":"W2","team":"B","you":true,"pos":[404,205],"hp":34,"mana":100,"hover":100,"grounded":false,"stains":{"Burning":50},"status":["Burning"],"below":"Fire, 14 px down","near":["Ember 6 px left","Smoke 7 px up-left","Fire 17 px down-left"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[392,220,459,235],"cells":133,"near":"W2, 15 px"},{"mat":"Ember","bbox":[348,180,399,223],"cells":99,"near":"W2, 5 px"},{"mat":"Fire","bbox":[320,224,367,235],"cells":61,"near":"W2, 41 px"},{"mat":"Fire","bbox":[428,96,439,131],"cells":47,"near":"W2, 77 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 68 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 130 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 147 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 78 px"},{"mat":"Ember","bbox":[348,152,359,195],"cells":20,"near":"W2, 46 px"},{"mat":"Ember","bbox":[416,196,431,215],"cells":17,"near":"W2, 12 px"}],"skyline":[158,170,170,170,170,170,170,269,262,130,120,117,267,268,201,198,198,198,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,130,157,198,201,214,233,117,120,126,272,272,170,170,170,170,170,170,158],"events":["T4 W2 cast wand 1 at 170.0° power 60%","T4 W2 stayed at [404, 121]","T4 impact [143, 118] on W1","T4 W1 took 12 Impact (direct hit, by seat 2)","T4 chaos resolves","T4 W1 took 7 Burn (touching Ember)","T4 wind now +0.57","T4 W1 took 10 Burn (Burning status)","T5 W1 to act","T4 settled (after retreat and chaos): W1 at [138, 191] hp 30; W2 at [404, 121] hp 96","T5 W1 cast wand 1 at 15.5° power 100%","T5 W1 moved [138, 191] -> [125, 191] in its action","T5 impact [417, 131] on Wood","T5 W2 is now Burning","T5 W2 took 52 Burn (touching Fire)","T5 chaos resolves","T5 W2 took 10 Burn (Burning status)","T6 W2 to act","T5 settled (after retreat and chaos): W1 at [118, 192] hp 30; W2 at [404, 145] hp 34"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  ..................w.......s..................wsssss..sw.........
  ..................w...........^..............w..s....sw.........
  ..................w.......^s.................w...s....w.........
  ..................w..........................ws.ss..s.w.........
  ..................w........^.................wss.....sw.s.......
  ..................w.......^..................wsss.....w.........
  ..................woo..aC....s.........Ca..oows.......w.........
  ..................woowwaCw............wCawwoow........w.........
  ..................wwwwwwww............wwwwwwwws.......w.........
  .....................................................sw.........
  ..............................................s......ffs........
  .....................................................ff.........
  ...........a......##o......................o##......aff.........
  ..........aa......#oo.....................soo#f.....aff.........
  .........##.........#.....................**..f......ff.........
  ...........................................*.........*..........
  ...........................................*......ss.*..........
  #...........................................*..*....s**........#
  #..........................^................*..*...ss*.........#
  ddddddd....................mwmmmmmmwm.....***..*....**s..ddddddd
  #######....................mmmmmmmmmm.....***.*......*s..#######
  #######......................m####m........*****..s.s*s.s#######
  #######.......1,,,...........m####m........*.****sss**.ss#######
  #######.......#####..........m####m........*******2s**.ss#######
  #######.......#####..........m####m.........**####*s**sss#######
  #######.......#####..........m####m........s*f###fffs*sss#######
  #######.......#####..........m####m.....fsffff###fffffffff######
  ######~~~~~~~~~####..........m####mooooofffff*###fffffffff######
  ######~~~~~~~~~###~~~~~~~~~~~m####mooooooooo*o###~~~*ooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [356,173], row 0 is the top. Legend: #=Stone *=Ember .=Air 2=W2 ^=Steam d=Dirt f=Fire o=Oil s=Smoke
  ....................................*..s........
  ...................................**...........
  ...................................**...........
  .*....*...........................*s............
  *.....**.*...............................s......
  .....................................s...s......
  .....*.*.*.......................s.*............
  .......**...*......................*.s........s.
  *.......**.*.*........s..s.........*....s.......
  .....*.....*..........s.........................
  ..........*.......s......s.........s............
  ........*.......................s............s..
  ...........*.****......s..s.......*.*...........
  ....s.************..............*...............
  .....*********ddd**..s.s.......*.s**.........s..
  ...*.##############............s...s............
  .s...##############.....2....s.**...*.....s.....
  s*.s.##############.s*.....s...*s..*............
  **...##############........s..s....*..s.s...s...
  *ss.*##############..........s...*..........s...
  ..*.*##############....*........*...........s...
  *....##############...s....s.s..*...........s...
  *...*##############...^..............s...s....ss
  ..*..##############f*..........s..*.............
  s...*##############...*.........................
  ..f.f##############f*...f.fs.....f..............
  ..s.s##############*...ff.ffffff.ff*.ss.........
  .ff.f##############f.ffffff.fff..*ffff.f...fffs.
  f.fff##############fffff.fffffffff.fffffff.ffff.
  fffoo##############ffffofoo.f.ffffffffff.fff.ffs
  ooooo##############ff*oooo*foo**ooooooooooooooff
  *oo**##############*oooooooooooooooooooooooooooo

YOUR OPTIONS (W2: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W1 is at bearing 177°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --wand 1 --aim 157 --power 0.7 --seat 2
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 2 --plan '{"steps":[{"cast":{"wand":1,"aim_deg":157,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 90 px from target; hover fuel 100 -> 0 (ends at [294, 253])
preview wand 1 at 167.0° power 60% from [294, 253]:
  path: [280, 251]
  impact after 3 ticks at [280, 251] on Metal
  closest to W1 (at [118, 192]): 172 px, at [280, 251]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [262, 168])
preview wand 1 at 167.0° power 60% from [262, 168]:
  path: [230, 161] [199, 156] [167, 152] [136, 149] [104, 148] [73, 148] [41, 149] [10, 151] [4, 152]
  impact after 50 ticks at [4, 152] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 43 px, at [125, 149]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [282, 159])
preview wand 1 at 167.0° power 60% from [282, 159]:
  path: [250, 152] [219, 147] [187, 143] [156, 140] [124, 139] [93, 139] [61, 140] [30, 142] [3, 145]
  impact after 54 ticks at [3, 145] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 53 px, at [124, 139]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [299, 160])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss); retreat "stay" will try to hover to footing, but if fuel runs out you fall
preview wand 1 at 167.0° power 60% from [299, 160]:
  path: [267, 153] [236, 148] [204, 144] [173, 141] [141, 140] [110, 140] [78, 141] [47, 143] [15, 147] [5, 148]
  impact after 57 ticks at [5, 148] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 52 px, at [125, 140]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [262, 168])
preview wand 1 at 167.0° power 60% from [262, 168]:
  path: [230, 161] [199, 156] [167, 152] [136, 149] [104, 148] [73, 148] [41, 149] [10, 151] [4, 152]
  impact after 50 ticks at [4, 152] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 43 px, at [125, 149]
```

## act seat 2 turn 6

plan: `{"steps":[{"move_to":{"max_ticks":240,"x":260,"y":158}},"end_turn"]}`

```
== seat 2 turn 6: plan accepted (2 steps) ==
your steps:
  1. move_to ok (ended at [262, 168], moved [-142, -37])
  2. end_turn ok (ended at [262, 168], moved [+0, +0])
after your turn: W1 at [118, 192] hp 20; W2 at [260, 168] hp 34
what happened since:
  T6 W2 moved [404, 205] -> [261, 168] in its action
  T6 wind now +0.38
  T6 W1 took 10 Burn (Burning status)
  T7 W1 to act
  T6 settled (after retreat and chaos): W1 at [118, 192] hp 20; W2 at [260, 168] hp 34
hp: W1 30 -> 20 now at [118, 192]; W2 34 -> 34 now at [260, 168]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 1
```

## observe seat 1 (turn 7)

```
== seat 1 observation, turn 7 round 4: YOUR TURN ==
{"v":2,"turn":7,"round":4,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.38,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[118,192],"hp":20,"mana":100,"hover":100,"grounded":true,"standing_on":"Ash","walk_room":{"left":0,"right":23}},{"id":"W2","team":"B","pos":[260,168],"hp":34,"mana":100,"hover":1,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Metal","rel":{"dx":142,"up":24,"dist":144,"bearing_deg":10},"los":{"clear":false,"blocked_by":"Metal","at":[220,175]},"near":["Wood 22 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[428,36,439,79],"cells":60,"near":"W2, 190 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 68 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W2, 112 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 107 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 161 px"},{"mat":"Ember","bbox":[428,84,435,99],"cells":6,"near":"W2, 181 px"},{"mat":"Ember","bbox":[428,128,435,143],"cells":5,"near":"W2, 169 px"},{"mat":"Ember","bbox":[432,104,435,111],"cells":4,"near":"W2, 181 px"},{"mat":"Ember","bbox":[428,188,431,195],"cells":3,"near":"W2, 169 px"},{"mat":"Ember","bbox":[436,136,439,147],"cells":3,"near":"W2, 177 px"}],"skyline":[158,170,170,170,170,170,170,269,262,130,120,117,267,268,201,198,198,198,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,198,197,198,201,267,267,117,88,73,270,272,170,170,170,170,170,170,158],"events":["T5 W1 cast wand 1 at 15.5° power 100%","T5 W1 moved [138, 191] -> [125, 191] in its action","T5 impact [417, 131] on Wood","T5 W2 is now Burning","T5 W2 took 52 Burn (touching Fire)","T5 chaos resolves","T5 W2 took 10 Burn (Burning status)","T6 W2 to act","T5 settled (after retreat and chaos): W1 at [118, 192] hp 30; W2 at [404, 145] hp 34","T6 W2 moved [404, 205] -> [261, 168] in its action","T6 wind now +0.38","T6 W1 took 10 Burn (Burning status)","T7 W1 to act","T6 settled (after retreat and chaos): W1 at [118, 192] hp 20; W2 at [260, 168] hp 34"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  ##################w##########################w########w#########
  ..................w..........................w.^......w.........
  ..................w.................^.s......ws.......w.s..s....
  ..................w...................ss.....w.......ff..s^.....
  ..................w..................s.......w^......ff.........
  ..................w.................^........w^s.....ff.........
  ..................w...................s......w^......ff.........
  ..................woo..aC.............sCa..oows......ff.........
  ..................woowwaCw............wCawwoow.......ff.........
  ..................wwwwwwww...........swwwwwwww........*.........
  ......................................s...........^..**.........
  ...........................................^..........*.........
  ......................................................*.........
  ...........a......##o................^.....o##......a.*.........
  ..........aa......#oo......................oo#......a*..........
  .........##.........#......................#.........**.........
  ......................................^..............**.........
  .......................................s.............**.........
  #......................................s.............*.........#
  #....................................................*.........#
  ddddddd....................mwmmm2mmwms................*..ddddddd
  #######....................mmmmmmmmmm................**..#######
  #######......................m####m.^................**..#######
  #######.......1,,,...........m####m...........,,,....**..#######
  #######.......#####..........m####m..........#####...**..#######
  #######.......#####..........m####m^.........#####...*...#######
  #######.......#####..........m####m^.........#####...*...#######
  #######.......#####..........m####m..........#####...,*..#######
  ######~~~~~~~~~####..........m####m..........####~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~m####mo~~~~~~~~~~###~~~~~*~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [70,160], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 d=Dirt
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ........................1.......................
  ................................................
  ................................................
  .........................,,,,,,,,,,,,...........
  ........................,,,,,,,,,,,,,,..........
  ........................dddddddddddddd..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example plan (illustrative, not advice: W2 is at bearing 10°):
    {"steps":[{"cast":{"wand":1,"aim_deg":30,"power":0.7,"retreat":"flee"}}]}
```

## act seat 1 turn 7

plan: `{"steps":[{"walk":{"dir":"right","px":19}},{"cast":{"aim_deg":38.0,"allow_self_blast":false,"only_if_arrived":false,"overcast":false,"power":0.77,"retreat":"left","wand":3}}]}`

```
== seat 1 turn 7: plan accepted (2 steps) ==
your steps:
  1. walk ok (ended at [137, 191], moved [+19, -1])
  2. cast ok (ended at [137, 191], moved [+0, +0])
after your turn: W1 at [118, 192] hp 20; W2 at [354, 260] hp 28
what happened since:
  T7 W1 cast wand 3 at 38.0° power 77%
  T7 W1 moved [118, 192] -> [138, 191] in its action
  T7 impact [251, 175] on Metal
  T7 explosion r12 at [250, 174]
  T7 W2 took 6 Blast (blast, by seat 1)
  T7 impact [252, 7] on Stone
  T7 W2 is now Wet
  T7 chaos resolves
  T8 W2 to act
  T7 settled (after retreat and chaos): W1 at [118, 192] hp 20; W2 at [354, 260] hp 28
hp: W1 20 -> 20 now at [118, 192]; W2 34 -> 28 now at [354, 260]
NEXT: seat 2 (W2, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 2
```

## observe seat 1 (turn 8)

```
== seat 1 observation, turn 8 round 4: not your turn ==
{"v":2,"turn":8,"round":4,"phase":"Action","you":"W1","your_turn":false,"ticks_left":1200,"wind":0.38,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[118,192],"hp":20,"mana":35,"hover":100,"grounded":true,"standing_on":"Ash","walk_room":{"left":0,"right":23}},{"id":"W2","team":"B","pos":[354,260],"hp":28,"mana":100,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Ash","rel":{"dx":236,"up":-68,"dist":245,"bearing_deg":344},"los":{"clear":false,"blocked_by":"Ash","at":[139,198]},"near":["Water 0 px here"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":2,"ready":false,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 68 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 130 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 183 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 146 px"},{"mat":"Ember","bbox":[428,116,439,139],"cells":12,"near":"W2, 141 px"},{"mat":"Ember","bbox":[428,76,435,79],"cells":2,"near":"W2, 195 px"},{"mat":"Ember","bbox":[428,104,435,107],"cells":2,"near":"W2, 169 px"},{"mat":"Ember","bbox":[432,88,435,91],"cells":2,"near":"W2, 186 px"},{"mat":"Ember","bbox":[428,140,431,143],"cells":1,"near":"W2, 138 px"},{"mat":"Ember","bbox":[428,156,431,159],"cells":1,"near":"W2, 125 px"}],"skyline":[158,170,170,170,170,170,170,269,262,130,120,117,267,268,201,198,198,198,78,67,70,78,78,67,70,78,272,175,169,175,171,168,171,174,175,169,175,272,78,70,67,78,78,70,67,78,198,197,198,201,267,267,117,79,79,264,272,170,170,170,170,170,170,158],"events":["T7 W1 cast wand 3 at 38.0° power 77%","T7 W1 moved [118, 192] -> [138, 191] in its action","T7 impact [251, 175] on Metal","T7 explosion r12 at [250, 174]","T7 W2 took 6 Blast (blast, by seat 1)","T7 impact [252, 7] on Stone","T7 W2 is now Wet","T7 chaos resolves","T8 W2 to act","T7 settled (after retreat and chaos): W1 at [118, 192] hp 20; W2 at [354, 260] hp 28"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 :=Sand B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil s=Smoke w=Wood y=Brimstone ~=Water
  ################################################################
  ##################w##########################w##################
  ..................w..........................w..................
  ..................w..........................w..................
  ..................w..........................w..................
  ..................w..........................w..................
  ..................w..........................w..................
  ..................w..........................w..................
  ..................woo..aC..............Ca..oow..................
  ..................woowwaCw............wCawwoow.......**.........
  ..................wwwwwwww............wwwwwwwws.................
  ......................................................*.........
  ......................................................*.........
  .....................................................**.........
  ...........a......##o......................o##......a.*.........
  ..........aa......#oo......................oo#......aa*.........
  .........##.........#......................#.........**.........
  .....................................................**.........
  ................................................................
  #....................................................**........#
  #..............................................................#
  ddddddd....................mwmyyyymwm................*...ddddddd
  #######....................mmmmmmmmmm................*...#######
  #######......................m:::#m..................*,..#######
  #######.......1,,,...........m####m...........,,,....,,..#######
  #######.......#####..........m####m..........#####...,*..#######
  #######.......#####..........m####m..........#####...,...#######
  #######.......#####..........m####m..........#####...,*..#######
  #######.......#####..........m####m..........#####...,...#######
  ######~~~~~~~~~####..........m####m..........####~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~m####m~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~2~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~,,~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [70,160], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 d=Dirt
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................
  ........................1.......................
  ................................................
  ................................................
  .........................,,,,,,,,,,,,...........
  ........................,,,,,,,,,,,,,,..........
  ........................dddddddddddddd..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........

YOUR OPTIONS (W1: mana 35, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 2 more turn(s); dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  (not your turn: wait for the other seat)
```

## observe seat 2 (turn 8)

```
== seat 2 observation, turn 8 round 4: YOUR TURN ==
{"v":2,"turn":8,"round":4,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":0.38,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[118,192],"hp":20,"mana":35,"hover":100,"grounded":true,"standing_on":"Ash","rel":{"dx":-236,"up":68,"dist":245,"bearing_deg":164},"los":{"clear":false,"blocked_by":"Metal","at":[279,239]}},{"id":"W2","team":"B","you":true,"pos":[354,260],"hp":28,"mana":100,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Ash","walk_room":{"left":64,"right":8},"near":["Water 0 px here"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 68 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 130 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 183 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 146 px"},{"mat":"Ember","bbox":[428,116,439,139],"cells":12,"near":"W2, 141 px"},{"mat":"Ember","bbox":[428,76,435,79],"cells":2,"near":"W2, 195 px"},{"mat":"Ember","bbox":[428,104,435,107],"cells":2,"near":"W2, 169 px"},{"mat":"Ember","bbox":[432,88,435,91],"cells":2,"near":"W2, 186 px"},{"mat":"Ember","bbox":[428,140,431,143],"cells":1,"near":"W2, 138 px"},{"mat":"Ember","bbox":[428,156,431,159],"cells":1,"near":"W2, 125 px"}],"skyline":[158,170,170,170,170,170,170,269,262,130,120,117,267,268,201,198,198,198,78,67,70,78,78,67,70,78,272,175,169,175,171,168,171,174,175,169,175,272,78,70,67,78,78,70,67,78,198,197,198,201,267,267,117,79,79,264,272,170,170,170,170,170,170,158],"events":["T6 W2 moved [404, 205] -> [261, 168] in its action","T6 wind now +0.38","T6 W1 took 10 Burn (Burning status)","T7 W1 to act","T6 settled (after retreat and chaos): W1 at [118, 192] hp 20; W2 at [260, 168] hp 34","T7 W1 cast wand 3 at 38.0° power 77%","T7 W1 moved [118, 192] -> [138, 191] in its action","T7 impact [251, 175] on Metal","T7 explosion r12 at [250, 174]","T7 W2 took 6 Blast (blast, by seat 1)","T7 impact [252, 7] on Stone","T7 W2 is now Wet","T7 chaos resolves","T8 W2 to act","T7 settled (after retreat and chaos): W1 at [118, 192] hp 20; W2 at [354, 260] hp 28"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 :=Sand B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil s=Smoke w=Wood y=Brimstone ~=Water
  ################################################################
  ##################w##########################w##################
  ..................w..........................w..................
  ..................w..........................w..................
  ..................w..........................w..................
  ..................w..........................w..................
  ..................w..........................w..................
  ..................w..........................w..................
  ..................woo..aC..............Ca..oow..................
  ..................woowwaCw............wCawwoow.......**.........
  ..................wwwwwwww............wwwwwwwws.................
  ......................................................*.........
  ......................................................*.........
  .....................................................**.........
  ...........a......##o......................o##......a.*.........
  ..........aa......#oo......................oo#......aa*.........
  .........##.........#......................#.........**.........
  .....................................................**.........
  ................................................................
  #....................................................**........#
  #..............................................................#
  ddddddd....................mwmyyyymwm................*...ddddddd
  #######....................mmmmmmmmmm................*...#######
  #######......................m:::#m..................*,..#######
  #######.......1,,,...........m####m...........,,,....,,..#######
  #######.......#####..........m####m..........#####...,*..#######
  #######.......#####..........m####m..........#####...,...#######
  #######.......#####..........m####m..........#####...,*..#######
  #######.......#####..........m####m..........#####...,...#######
  ######~~~~~~~~~####..........m####m..........####~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~m####m~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~2~###~~~~~~~~~######
  ######~~~,,~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~,,~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [306,224], row 0 is the top. Legend: #=Stone ,=Ash .=Air 2=W2 B=Bedrock ~=Water
  ..............................##############....
  ..............................##############....
  ..............................##############....
  ..............................##############....
  ..............................##############....
  ..............................##############....
  ..............................##############~~~~
  ..............................##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~2~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~##############~~~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~,##############,~~~
  ~~~~~~~~~~~~~~~~~~~~~~,,,,,,,,##############,,,,
  ~~~~~~~~~~~~~~~~~~,~~,,,,,,,,,##############,,,,
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB

YOUR OPTIONS (W2: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W1 is at bearing 164°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --wand 1 --aim 144 --power 0.7 --seat 2
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m4-neon-vs-haiku --seat 2 --plan '{"steps":[{"cast":{"wand":1,"aim_deg":144,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 170.0° power 60% from [264, 165]:
  path: [232, 160] [200, 156] [168, 154] [137, 153] [105, 153] [73, 155] [41, 157] [9, 161] [8, 161]
  impact after 49 ticks at [8, 161] on Stone
  closest to W1 (at [118, 192]): 39 px, at [126, 153]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [302, 179])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss); retreat "stay" will try to hover to footing, but if fuel runs out you fall
preview wand 1 at 170.0° power 60% from [302, 179]:
  path: [292, 178]
  impact after 2 ticks at [292, 178] on Metal
  closest to W1 (at [118, 192]): 174 px, at [292, 178]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: stuck for 40 ticks 116 px from target (hover fuel used up); hover fuel 100 -> 0 (ends at [280, 265])
preview wand 1 at 170.0° power 60% from [280, 265]:
  path: [276, 265]
  impact after 1 ticks at [276, 265] on Stone
  closest to W1 (at [118, 192]): 174 px, at [276, 265]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 100.0° power 30% from [264, 165]:
  path: [262, 156] [260, 156] [260, 157]
  impact after 14 ticks at [260, 157] on wizard W2
  WARNING (self-blast guard, the cast would be refused): the shot would land at [260, 157], 8 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 146 px, at [260, 156]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 100.0° power 50% from [264, 165]:
  path: [260, 147] [257, 138] [254, 138] [252, 146] [250, 162] [250, 168]
  impact after 32 ticks at [250, 168] on Brimstone
  WARNING (self-blast guard, the cast would be refused): the shot would land at [250, 168], 14 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 134 px, at [250, 165]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 100.0° power 70% from [264, 165]:
  path: [259, 138] [254, 120] [250, 111] [246, 110] [242, 117] [239, 133] [236, 157] [235, 174]
  impact after 46 ticks at [235, 174] on Metal
  closest to W1 (at [118, 192]): 118 px, at [235, 172]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 100.0° power 90% from [264, 165]:
  path: [257, 130] [251, 102] [245, 84] [239, 74] [234, 72] [229, 79] [225, 94] [221, 117] [218, 149] [215, 190] [212, 239] [211, 271]
  impact after 70 ticks at [211, 271] on Bedrock
  closest to W1 (at [118, 192]): 96 px, at [214, 197]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 100.0° power 100% from [264, 165]:
  path: [256, 125] [249, 93] [242, 70] [236, 56] [230, 49] [225, 52] [220, 62] [215, 81] [211, 109] [207, 145] [204, 189] [201, 242] [200, 271]
  impact after 75 ticks at [200, 271] on Bedrock
  closest to W1 (at [118, 192]): 85 px, at [203, 197]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 110.0° power 30% from [264, 165]:
  path: [260, 157] [256, 158] [252, 167] [252, 167]
  impact after 19 ticks at [252, 167] on Brimstone
  WARNING (self-blast guard, the cast would be refused): the shot would land at [252, 167], 12 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 136 px, at [252, 167]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 110.0° power 50% from [264, 165]:
  path: [256, 149] [249, 140] [243, 141] [236, 150] [231, 167] [230, 174]
  impact after 32 ticks at [230, 174] on Metal
  closest to W1 (at [118, 192]): 113 px, at [230, 171]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 110.0° power 70% from [264, 165]:
  path: [253, 140] [243, 123] [233, 115] [224, 115] [215, 124] [207, 141] [198, 167] [191, 201] [184, 243] [180, 271]
  impact after 58 ticks at [180, 271] on Bedrock
  closest to W1 (at [118, 192]): 73 px, at [191, 201]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 110.0° power 90% from [264, 165]:
  path: [250, 131] [237, 106] [224, 89] [212, 81] [202, 80]
  impact after 29 ticks at [202, 80] on Wood
  closest to W1 (at [118, 192]): 140 px, at [203, 80]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 110.0° power 100% from [264, 165]:
  path: [249, 127] [234, 98] [219, 76] [205, 64] [192, 60] [178, 64] [166, 77] [166, 77]
  impact after 43 ticks at [166, 77] on Wood
  closest to W1 (at [118, 192]): 124 px, at [166, 77]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 120.0° power 30% from [264, 165]:
  path: [257, 158] [251, 160] [246, 170] [246, 171]
  impact after 19 ticks at [246, 171] on Brimstone
  WARNING (self-blast guard, the cast would be refused): the shot would land at [246, 171], 18 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 129 px, at [246, 170]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 120.0° power 50% from [264, 165]:
  path: [253, 150] [242, 144] [232, 146] [222, 156] [212, 175] [203, 203] [195, 239] [189, 271]
  impact after 47 ticks at [189, 271] on Bedrock
  closest to W1 (at [118, 192]): 85 px, at [203, 203]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 120.0° power 70% from [264, 165]:
  path: [248, 142] [233, 128] [218, 122] [204, 125] [190, 136] [176, 155] [163, 183] [150, 220] [146, 237]
  impact after 51 ticks at [146, 237] on Stone
  closest to W1 (at [118, 192]): 39 px, at [157, 200]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 120.0° power 90% from [264, 165]:
  path: [244, 134] [224, 112] [205, 98] [186, 93] [167, 96] [149, 108] [131, 128] [114, 156] [97, 193] [81, 239] [75, 257]
  impact after 63 ticks at [75, 257] on Ash
  closest to W1 (at [118, 192]): 18 px, at [100, 187]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 120.0° power 100% from [264, 165]:
  path: [241, 130] [219, 104] [198, 87] [188, 82]
  impact after 21 ticks at [188, 82] on Wood
  closest to W1 (at [118, 192]): 130 px, at [188, 82]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 130.0° power 30% from [264, 165]:
  path: [255, 159] [247, 162] [241, 173]
  impact after 18 ticks at [241, 173] on Brimstone
  closest to W1 (at [118, 192]): 124 px, at [241, 171]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 130.0° power 50% from [264, 165]:
  path: [250, 152] [236, 148] [222, 153] [209, 165] [196, 187] [184, 216] [172, 254] [168, 269]
  impact after 45 ticks at [168, 269] on Ash
  closest to W1 (at [118, 192]): 70 px, at [186, 211]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 130.0° power 70% from [264, 165]:
  path: [244, 145] [224, 134] [204, 132] [185, 138] [167, 152] [149, 174] [136, 197]
  impact after 41 ticks at [136, 197] on Ash
  closest to W1 (at [118, 192]): 18 px, at [136, 197]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 130.0° power 90% from [264, 165]:
  path: [238, 138] [212, 120] [187, 111] [162, 110] [138, 117] [114, 133] [90, 157] [67, 189] [54, 213]
  impact after 52 ticks at [54, 213] on Stone
  closest to W1 (at [118, 192]): 43 px, at [82, 167]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 130.0° power 100% from [264, 165]:
  path: [235, 135] [206, 113] [178, 100] [150, 96] [123, 99] [96, 112] [70, 132] [43, 161] [38, 169]
  impact after 50 ticks at [38, 169] on Dirt
  closest to W1 (at [118, 192]): 76 px, at [70, 132]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 140.0° power 30% from [264, 165]:
  path: [254, 161] [244, 166] [238, 174]
  impact after 17 ticks at [238, 174] on Metal
  closest to W1 (at [118, 192]): 121 px, at [238, 173]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 140.0° power 50% from [264, 165]:
  path: [247, 155] [230, 154] [214, 161] [198, 177] [182, 201] [167, 233] [156, 266]
  impact after 41 ticks at [156, 266] on Ash
  closest to W1 (at [118, 192]): 61 px, at [177, 211]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 140.0° power 70% from [264, 165]:
  path: [240, 149] [216, 142] [193, 143] [170, 153] [147, 171] [126, 197]
  impact after 36 ticks at [126, 197] on Ash
  closest to W1 (at [118, 192]): 9 px, at [126, 197]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 140.0° power 90% from [264, 165]:
  path: [233, 144] [202, 130] [172, 126] [173, 129] [183, 142] [193, 162] [203, 192] [214, 229] [224, 271]
  impact after 54 ticks at [224, 271] on Bedrock
  closest to W1 (at [118, 192]): 80 px, at [186, 148]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 140.0° power 100% from [264, 165]:
  path: [229, 141] [195, 125] [164, 118] [174, 119] [185, 128] [196, 146] [208, 172] [220, 207] [231, 249]
  impact after 54 ticks at [231, 249] on Metal
  closest to W1 (at [118, 192]): 87 px, at [164, 118]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 150.0° power 30% from [264, 165]:
  path: [252, 163] [241, 170] [238, 174]
  impact after 15 ticks at [238, 174] on Metal
  closest to W1 (at [118, 192]): 121 px, at [238, 174]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 150.0° power 50% from [264, 165]:
  path: [245, 159] [225, 160] [207, 171] [189, 190] [171, 217] [153, 253] [149, 265]
  impact after 38 ticks at [149, 265] on Ash
  closest to W1 (at [118, 192]): 58 px, at [171, 217]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 150.0° power 70% from [264, 165]:
  path: [237, 154] [210, 151] [183, 157] [157, 171] [131, 194] [129, 197]
  impact after 31 ticks at [129, 197] on Ash
  closest to W1 (at [118, 192]): 12 px, at [129, 197]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 150.0° power 90% from [264, 165]:
  path: [229, 149] [194, 142] [159, 143] [125, 153] [92, 171] [59, 198] [54, 202]
  impact after 37 ticks at [54, 202] on Stone
  closest to W1 (at [118, 192]): 31 px, at [103, 164]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 150.0° power 100% from [264, 165]:
  path: [225, 147] [186, 138] [148, 137] [110, 144] [72, 160] [52, 171]
  impact after 34 ticks at [52, 171] on Dirt
  closest to W1 (at [118, 192]): 48 px, at [110, 144]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 160.0° power 30% from [264, 165]:
  path: [251, 165] [239, 174] [239, 174]
  impact after 13 ticks at [239, 174] on Metal
  closest to W1 (at [118, 192]): 122 px, at [239, 174]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 160.0° power 50% from [264, 165]:
  path: [243, 162] [222, 168] [202, 182] [182, 204] [162, 235] [148, 265]
  impact after 35 ticks at [148, 265] on Ash
  closest to W1 (at [118, 192]): 59 px, at [172, 218]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 160.0° power 70% from [264, 165]:
  path: [234, 159] [205, 161] [176, 172] [148, 192] [140, 198]
  impact after 26 ticks at [140, 198] on Ash
  closest to W1 (at [118, 192]): 22 px, at [140, 198]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 160.0° power 90% from [264, 165]:
  path: [226, 156] [188, 155] [150, 163] [113, 179] [77, 204] [54, 224]
  impact after 34 ticks at [54, 224] on Stone
  closest to W1 (at [118, 192]): 13 px, at [113, 179]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 160.0° power 100% from [264, 165]:
  path: [221, 154] [179, 152] [137, 158] [96, 173] [55, 196] [54, 196]
  impact after 31 ticks at [54, 196] on Stone
  closest to W1 (at [118, 192]): 26 px, at [110, 167]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 170.0° power 30% from [264, 165]:
  path: [252, 167]
  impact after 6 ticks at [252, 167] on Brimstone
  WARNING (self-blast guard, the cast would be refused): the shot would land at [252, 167], 12 px from you, inside its blast reach (23 px); set allow_self_blast: true to cast anyway
  closest to W1 (at [118, 192]): 136 px, at [252, 167]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 170.0° power 50% from [264, 165]:
  path: [242, 166] [230, 170]
  impact after 10 ticks at [230, 170] on Wood
  closest to W1 (at [118, 192]): 114 px, at [230, 170]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 170.0° power 70% from [264, 165]:
  path: [233, 164] [202, 172] [172, 188] [146, 209]
  impact after 24 ticks at [146, 209] on Stone
  closest to W1 (at [118, 192]): 32 px, at [146, 209]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 170.0° power 90% from [264, 165]:
  path: [224, 163] [184, 169] [145, 184] [122, 196]
  impact after 22 ticks at [122, 196] on wizard W1
  closest to W1 (at [118, 192]): 5 px, at [122, 196]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 170.0° power 100% from [264, 165]:
  path: [219, 162] [175, 167] [131, 181] [122, 185]
  impact after 20 ticks at [122, 185] on wizard W1
  closest to W1 (at [118, 192]): 8 px, at [122, 185]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 100.0° power 30% from [264, 165]:
  path: [261, 150] [258, 136] [256, 123] [253, 112] [250, 102] [247, 93] [244, 85] [242, 79] [239, 74] [236, 70] [233, 67] [231, 66] [228, 66] [225, 67] [222, 70] [219, 74] [217, 79] [214, 85] [211, 93] [208, 101] [205, 112] [203, 123] [200, 136] [197, 150] [194, 165] [191, 181] [189, 199] [186, 218] [183, 238] [180, 260]
  no impact within 180 ticks (3.0 s); the shot flies on from the last point
  closest to W1 (at [118, 192]): 70 px, at [188, 202]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 100.0° power 50% from [264, 165]:
  path: [259, 139] [255, 115] [250, 91] [245, 69] [241, 48] [236, 29] [232, 11] [232, 9]
  impact after 43 ticks at [232, 9] on Stone
  closest to W1 (at [118, 192]): 148 px, at [263, 161]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 100.0° power 70% from [264, 165]:
  path: [257, 129] [251, 93] [244, 59] [238, 27] [235, 9]
  impact after 28 ticks at [235, 9] on Stone
  closest to W1 (at [118, 192]): 148 px, at [263, 159]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 100.0° power 90% from [264, 165]:
  path: [256, 118] [247, 72] [239, 28] [236, 8]
  impact after 21 ticks at [236, 8] on Stone
  closest to W1 (at [118, 192]): 149 px, at [263, 157]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 100.0° power 100% from [264, 165]:
  path: [255, 113] [245, 61] [236, 11] [236, 8]
  impact after 19 ticks at [236, 8] on Stone
  closest to W1 (at [118, 192]): 148 px, at [262, 156]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 110.0° power 30% from [264, 165]:
  path: [258, 151] [253, 137] [247, 125] [242, 115] [236, 105] [231, 97] [225, 90] [220, 85] [214, 80] [209, 77] [203, 75] [198, 75] [193, 75] [199, 77] [199, 77]
  impact after 86 ticks at [199, 77] on Wood
  closest to W1 (at [118, 192]): 138 px, at [193, 75]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 110.0° power 50% from [264, 165]:
  path: [255, 140] [246, 117] [236, 95] [227, 74] [218, 55] [209, 36] [200, 19] [193, 9]
  impact after 47 ticks at [193, 9] on Stone
  closest to W1 (at [118, 192]): 146 px, at [259, 153]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 110.0° power 70% from [264, 165]:
  path: [251, 130] [238, 97] [225, 64] [212, 34] [202, 9]
  impact after 30 ticks at [202, 9] on Stone
  closest to W1 (at [118, 192]): 145 px, at [255, 142]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 110.0° power 90% from [264, 165]:
  path: [247, 120] [231, 76] [214, 34] [205, 9]
  impact after 22 ticks at [205, 9] on Stone
  closest to W1 (at [118, 192]): 146 px, at [258, 150]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 110.0° power 100% from [264, 165]:
  path: [246, 115] [227, 66] [209, 19] [206, 9]
  impact after 20 ticks at [206, 9] on Stone
  closest to W1 (at [118, 192]): 146 px, at [258, 148]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 120.0° power 30% from [264, 165]:
  path: [256, 152] [248, 140] [240, 129] [232, 119] [224, 111] [215, 104] [207, 99] [199, 94] [191, 91] [183, 89] [175, 89] [167, 89] [159, 91] [151, 94] [143, 99] [135, 104] [127, 111] [118, 120] [110, 129] [102, 140] [94, 152] [86, 165] [78, 180] [70, 196] [62, 213] [54, 231] [54, 232]
  impact after 157 ticks at [54, 232] on Stone
  closest to W1 (at [118, 192]): 40 px, at [85, 168]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 120.0° power 50% from [264, 165]:
  path: [251, 142] [237, 121] [224, 101] [210, 82] [197, 65] [183, 48] [170, 33] [156, 19] [150, 14]
  impact after 51 ticks at [150, 14] on Wood
  closest to W1 (at [118, 192]): 138 px, at [239, 124]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 120.0° power 70% from [264, 165]:
  path: [245, 133] [226, 102] [207, 73] [189, 45] [170, 18] [165, 11]
  impact after 32 ticks at [165, 11] on Stone
  closest to W1 (at [118, 192]): 139 px, at [242, 128]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 120.0° power 90% from [264, 165]:
  path: [240, 124] [215, 84] [191, 45] [169, 9]
  impact after 24 ticks at [169, 9] on Stone
  closest to W1 (at [118, 192]): 139 px, at [240, 124]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 120.0° power 100% from [264, 165]:
  path: [237, 119] [210, 74] [183, 31] [170, 8]
  impact after 22 ticks at [170, 8] on Stone
  closest to W1 (at [118, 192]): 139 px, at [237, 119]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 130.0° power 30% from [264, 165]:
  path: [254, 153] [243, 143] [233, 134] [222, 126] [212, 119] [202, 114] [191, 110] [181, 107] [170, 106] [160, 105] [150, 106] [139, 109] [129, 112] [118, 117] [108, 123] [98, 130] [87, 139] [77, 149] [66, 160] [56, 172] [54, 175]
  impact after 122 ticks at [54, 175] on Stone
  closest to W1 (at [118, 192]): 59 px, at [77, 149]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 130.0° power 50% from [264, 165]:
  path: [247, 145] [229, 126] [212, 109] [195, 93] [182, 82]
  impact after 29 ticks at [182, 82] on Wood
  closest to W1 (at [118, 192]): 124 px, at [203, 101]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 130.0° power 70% from [264, 165]:
  path: [240, 137] [215, 110] [191, 84] [189, 82]
  impact after 19 ticks at [189, 82] on Wood
  closest to W1 (at [118, 192]): 127 px, at [215, 110]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 130.0° power 90% from [264, 165]:
  path: [233, 129] [202, 93] [191, 82]
  impact after 15 ticks at [191, 82] on Wood
  closest to W1 (at [118, 192]): 127 px, at [217, 111]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 130.0° power 100% from [264, 165]:
  path: [229, 124] [195, 85] [192, 82]
  impact after 13 ticks at [192, 82] on Wood
  closest to W1 (at [118, 192]): 128 px, at [218, 111]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 140.0° power 30% from [264, 165]:
  path: [252, 155] [239, 147] [227, 140] [215, 134] [202, 129] [190, 126] [177, 124] [167, 123] [179, 123] [192, 125] [204, 128] [217, 132] [229, 138] [241, 145] [254, 153] [260, 157]
  impact after 94 ticks at [260, 157] on wizard W2
  closest to W1 (at [118, 192]): 84 px, at [167, 123]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 140.0° power 50% from [264, 165]:
  path: [243, 148] [223, 133] [202, 119] [181, 106] [161, 95] [140, 84] [119, 75] [99, 67] [78, 61] [58, 56] [37, 52] [16, 49] [2, 48]
  impact after 77 ticks at [2, 48] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 106 px, at [181, 106]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 140.0° power 70% from [264, 165]:
  path: [235, 141] [206, 119] [177, 98] [152, 82]
  impact after 24 ticks at [152, 82] on Wood
  closest to W1 (at [118, 192]): 110 px, at [182, 102]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 140.0° power 90% from [264, 165]:
  path: [227, 134] [190, 105] [158, 82]
  impact after 18 ticks at [158, 82] on Wood
  closest to W1 (at [118, 192]): 112 px, at [190, 105]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 140.0° power 100% from [264, 165]:
  path: [223, 131] [181, 98] [160, 82]
  impact after 16 ticks at [160, 82] on Wood
  closest to W1 (at [118, 192]): 112 px, at [188, 104]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 150.0° power 30% from [264, 165]:
  path: [250, 158] [236, 152] [222, 147] [208, 143] [194, 141] [180, 140] [166, 140] [152, 141] [138, 144] [124, 148] [110, 154] [96, 160] [82, 168] [68, 177] [54, 187] [54, 187]
  impact after 91 ticks at [54, 187] on Stone
  closest to W1 (at [118, 192]): 38 px, at [110, 154]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 150.0° power 50% from [264, 165]:
  path: [241, 152] [217, 141] [194, 130] [171, 121] [183, 115] [206, 109] [229, 103] [253, 99] [276, 97] [299, 95] [323, 95] [346, 96] [370, 99] [393, 102] [416, 107] [440, 114] [463, 121] [486, 130] [510, 140]
  impact after 115 ticks at [510, 140] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 87 px, at [167, 120]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 150.0° power 70% from [264, 165]:
  path: [231, 147] [199, 130] [166, 114] [133, 100] [101, 87] [68, 75] [35, 64] [2, 55]
  impact after 49 ticks at [2, 55] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 90 px, at [160, 112]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 150.0° power 90% from [264, 165]:
  path: [222, 141] [180, 119] [138, 98] [96, 78] [54, 60] [12, 42] [5, 40]
  impact after 38 ticks at [5, 40] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 93 px, at [166, 112]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 150.0° power 100% from [264, 165]:
  path: [217, 139] [171, 114] [124, 90] [77, 67] [30, 46] [7, 36]
  impact after 34 ticks at [7, 36] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 93 px, at [163, 110]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 160.0° power 30% from [264, 165]:
  path: [249, 160] [234, 157] [218, 154] [203, 153] [188, 154] [173, 155] [158, 158] [142, 162] [127, 167] [112, 174] [97, 182] [81, 191] [66, 201] [54, 211]
  impact after 84 ticks at [54, 211] on Stone
  closest to W1 (at [118, 192]): 18 px, at [112, 174]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 160.0° power 50% from [264, 165]:
  path: [239, 157] [213, 149] [188, 143] [163, 139] [137, 135] [112, 133] [86, 132] [82, 132]
  impact after 44 ticks at [82, 132] on Stone
  closest to W1 (at [118, 192]): 58 px, at [133, 135]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 160.0° power 70% from [264, 165]:
  path: [229, 153] [193, 142] [168, 135]
  impact after 17 ticks at [168, 135] on Stone
  closest to W1 (at [118, 192]): 75 px, at [168, 135]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 160.0° power 90% from [264, 165]:
  path: [218, 149] [173, 134] [168, 133]
  impact after 13 ticks at [168, 133] on Stone
  closest to W1 (at [118, 192]): 77 px, at [168, 133]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 160.0° power 100% from [264, 165]:
  path: [213, 147] [168, 133]
  impact after 12 ticks at [168, 133] on Stone
  closest to W1 (at [118, 192]): 77 px, at [168, 133]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 170.0° power 30% from [264, 165]:
  path: [248, 163] [232, 162] [216, 163] [200, 164] [184, 167] [168, 172] [152, 177] [137, 184] [122, 191]
  impact after 54 ticks at [122, 191] on wizard W1
  closest to W1 (at [118, 192]): 4 px, at [122, 191]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 170.0° power 50% from [264, 165]:
  path: [237, 161] [211, 158] [184, 157] [158, 157] [131, 158] [105, 160] [78, 164] [51, 169] [46, 170]
  impact after 50 ticks at [46, 170] on Dirt
  closest to W1 (at [118, 192]): 33 px, at [122, 159]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 170.0° power 70% from [264, 165]:
  path: [227, 159] [190, 155] [152, 151] [115, 149] [78, 149] [41, 149] [4, 151]
  impact after 43 ticks at [4, 151] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 42 px, at [121, 150]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 170.0° power 90% from [264, 165]:
  path: [216, 157] [168, 151] [120, 146] [73, 142] [25, 139] [1, 138]
  impact after 34 ticks at [1, 138] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 46 px, at [120, 146]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 1 at 170.0° power 100% from [264, 165]:
  path: [211, 156] [158, 149] [105, 143] [51, 138] [7, 135]
  impact after 30 ticks at [7, 135] on nothing: it leaves the map
  closest to W1 (at [118, 192]): 47 px, at [131, 146]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 100.0° power 30% from [264, 165]:
  path: [262, 156] [260, 154] [259, 159] [259, 170] [259, 164] [259, 162] [259, 167] [259, 168]
  impact after 43 ticks at [259, 168] on wizard W2
  closest to W1 (at [118, 192]): 142 px, at [259, 170]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 100.0° power 50% from [264, 165]:
  path: [260, 148] [257, 137] [255, 133] [253, 136] [251, 145] [249, 161] [249, 161] [248, 151] [248, 148] [248, 152] [249, 163] [250, 163] [251, 157] [253, 159] [256, 167] [258, 165] [259, 164]
  impact after 99 ticks at [259, 164] on wizard W2
  closest to W1 (at [118, 192]): 133 px, at [249, 165]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 100.0° power 70% from [264, 165]:
  path: [259, 139] [254, 120] [250, 107] [247, 101] [243, 102] [240, 110] [238, 124] [236, 146] [234, 174] [233, 157] [232, 143] [232, 135] [232, 134] [232, 140] [233, 153] [235, 172] [236, 162] [239, 154] [241, 153] [244, 159] [247, 170] [245, 163] [243, 162] [241, 168] [240, 173]
  impact after 147 ticks at [240, 173] on Brimstone
  closest to W1 (at [118, 192]): 117 px, at [234, 174]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 100.0° power 90% from [264, 165]:
  path: [257, 130] [251, 103] [246, 81] [241, 67] [236, 60] [231, 59] [227, 65] [224, 77] [221, 97] [218, 123] [216, 156] [214, 195] [212, 242] [212, 258] [211, 224] [211, 197] [211, 176] [212, 162] [213, 155] [214, 155] [216, 161] [219, 174] [222, 194] [225, 221] [228, 254] [232, 257] [235, 271]
  impact after 162 ticks at [235, 271] on Bedrock
  closest to W1 (at [118, 192]): 93 px, at [211, 205]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 100.0° power 100% from [264, 165]:
  path: [257, 126] [250, 94] [244, 69] [238, 50] [232, 38] [227, 33] [222, 34] [218, 43] [214, 58] [210, 80] [207, 108] [205, 144] [203, 186] [201, 235] [200, 264] [199, 226] [198, 195] [198, 171] [199, 153] [199, 142] [201, 138] [202, 140] [204, 150] [207, 166] [210, 189] [213, 218] [217, 255] [220, 256] [225, 232] [230, 214]
  no impact within 180 ticks (3.0 s); the shot flies on from the last point
  closest to W1 (at [118, 192]): 80 px, at [198, 200]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 110.0° power 30% from [264, 165]:
  path: [260, 157] [256, 155] [253, 160] [250, 164] [248, 161] [246, 165] [244, 170] [243, 166] [242, 169] [241, 171] [241, 170] [241, 173]
  impact after 71 ticks at [241, 173] on Brimstone
  closest to W1 (at [118, 192]): 124 px, at [241, 173]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 110.0° power 50% from [264, 165]:
  path: [257, 149] [250, 139] [244, 136] [238, 140] [232, 150] [227, 167] [223, 158] [219, 151] [215, 152] [212, 159] [209, 173] [206, 193] [204, 221] [203, 255] [201, 257] [201, 234] [200, 218] [200, 208] [201, 206] [201, 210] [203, 221] [204, 238] [207, 262] [209, 258] [212, 245] [215, 238] [219, 238] [223, 244] [228, 258] [231, 271]
  impact after 179 ticks at [231, 271] on Bedrock
  closest to W1 (at [118, 192]): 83 px, at [200, 210]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 110.0° power 70% from [264, 165]:
  path: [254, 140] [244, 122] [235, 111] [226, 107] [218, 109] [210, 118] [202, 134] [195, 157] [188, 186] [182, 222] [176, 265] [171, 245] [166, 219] [162, 200] [157, 188] [154, 183] [150, 185] [147, 193] [146, 207] [148, 229] [151, 257] [153, 251] [156, 234] [160, 224] [165, 221] [169, 225] [174, 235] [180, 252] [185, 271]
  impact after 174 ticks at [185, 271] on Bedrock
  closest to W1 (at [118, 192]): 28 px, at [146, 197]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 110.0° power 90% from [264, 165]:
  path: [251, 132] [238, 106] [226, 87] [214, 74] [203, 68] [192, 69] [192, 69] [195, 73] [199, 74] [204, 74] [209, 80] [214, 93] [220, 113] [226, 140] [233, 173] [239, 154] [246, 135] [254, 124] [263, 119] [272, 121] [281, 129] [290, 145] [300, 167] [311, 196] [322, 231] [332, 271] [344, 241] [356, 218] [365, 205]
  impact after 173 ticks at [365, 205] on Stone
  closest to W1 (at [118, 192]): 116 px, at [232, 167]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 110.0° power 100% from [264, 165]:
  path: [249, 128] [235, 98] [221, 74] [208, 58] [195, 48] [183, 45] [171, 48] [159, 59] [150, 73] [152, 69] [150, 61] [151, 60] [153, 65] [155, 68] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69] [156, 69]
  no impact within 180 ticks (3.0 s); the shot flies on from the last point
  closest to W1 (at [118, 192]): 119 px, at [151, 77]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 120.0° power 30% from [264, 165]:
  path: [258, 158] [252, 157] [247, 163] [242, 169] [238, 163] [234, 164] [230, 172] [232, 170] [235, 168] [239, 174] [239, 174]
  impact after 61 ticks at [239, 174] on Metal
  closest to W1 (at [118, 192]): 113 px, at [230, 172]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 120.0° power 50% from [264, 165]:
  path: [253, 150] [243, 142] [233, 141] [224, 146] [215, 158] [207, 177] [199, 203] [191, 235] [185, 271] [178, 244] [172, 223] [166, 209] [160, 202] [155, 201] [150, 207] [146, 220] [148, 239] [152, 265] [155, 250] [160, 237] [164, 230] [170, 230] [175, 237] [181, 251] [188, 271] [188, 271]
  impact after 151 ticks at [188, 271] on Bedrock
  closest to W1 (at [118, 192]): 35 px, at [151, 206]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 120.0° power 70% from [264, 165]:
  path: [249, 143] [235, 127] [220, 118] [207, 116] [194, 120] [181, 132] [168, 150] [156, 175] [146, 205] [155, 243] [162, 256] [172, 228] [182, 207] [192, 192] [203, 185] [214, 184] [226, 189] [227, 201] [218, 220] [210, 246] [204, 271]
  impact after 125 ticks at [204, 271] on Bedrock
  closest to W1 (at [118, 192]): 30 px, at [147, 200]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 120.0° power 90% from [264, 165]:
  path: [245, 135] [226, 112] [207, 95] [189, 86] [172, 83] [155, 87] [138, 97] [121, 114] [105, 138] [90, 169] [75, 207] [60, 251] [58, 254] [69, 224] [80, 200] [92, 183] [104, 173] [117, 169] [130, 172] [144, 182] [158, 199] [172, 222] [187, 253] [199, 262] [215, 240] [231, 225] [231, 225]
  impact after 157 ticks at [231, 225] on Metal
  closest to W1 (at [118, 192]): 22 px, at [113, 170]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 120.0° power 100% from [264, 165]:
  path: [243, 131] [221, 104] [201, 84] [181, 95] [162, 116] [143, 113] [124, 116] [105, 126] [87, 143] [69, 166] [54, 194] [67, 231] [80, 246] [93, 219] [108, 199] [113, 193]
  impact after 93 ticks at [113, 193] on wizard W1
  closest to W1 (at [118, 192]): 5 px, at [113, 194]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 130.0° power 30% from [264, 165]:
  path: [256, 159] [248, 160] [241, 167] [235, 171] [228, 166] [222, 168] [217, 176] [212, 192] [207, 214] [202, 243] [199, 267] [196, 244] [193, 227] [190, 218] [188, 215] [186, 220] [185, 230] [184, 248] [183, 271] [183, 255] [183, 245] [184, 242] [185, 246] [187, 256] [188, 271]
  impact after 150 ticks at [188, 271] on Bedrock
  closest to W1 (at [118, 192]): 72 px, at [186, 218]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 130.0° power 50% from [264, 165]:
  path: [250, 152] [237, 146] [224, 147] [212, 155] [200, 169] [188, 190] [177, 218] [166, 252] [158, 254] [148, 231] [151, 215] [159, 205] [167, 202] [175, 206] [184, 216] [194, 234] [204, 258] [213, 261] [224, 245] [231, 239]
  impact after 119 ticks at [231, 239] on Metal
  closest to W1 (at [118, 192]): 39 px, at [152, 213]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 130.0° power 70% from [264, 165]:
  path: [245, 146] [226, 133] [207, 127] [189, 128] [172, 136] [155, 150] [138, 171] [122, 198] [122, 197]
  impact after 49 ticks at [122, 197] on wizard W1
  closest to W1 (at [118, 192]): 6 px, at [124, 194]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 130.0° power 90% from [264, 165]:
  path: [239, 139] [215, 120] [191, 107] [167, 101] [144, 102] [121, 110] [99, 124] [77, 146] [55, 174] [67, 206] [84, 248] [99, 247] [116, 219] [106, 199] [94, 185] [81, 176] [70, 175] [58, 180] [54, 185]
  impact after 111 ticks at [54, 185] on Stone
  closest to W1 (at [118, 192]): 13 px, at [106, 199]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 130.0° power 100% from [264, 165]:
  path: [236, 136] [209, 113] [182, 97] [156, 88] [130, 86] [104, 90] [79, 101] [54, 119] [30, 143] [10, 169] [23, 149] [41, 134] [60, 126] [79, 125] [81, 129] [85, 127] [84, 130] [83, 139] [83, 155] [83, 178] [83, 208] [84, 244] [85, 260]
  impact after 135 ticks at [85, 260] on Ash
  closest to W1 (at [118, 192]): 35 px, at [83, 187]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 140.0° power 30% from [264, 165]:
  path: [254, 161] [245, 163] [236, 172] [230, 170] [236, 168] [242, 171] [237, 169] [233, 174]
  impact after 48 ticks at [233, 174] on Metal
  closest to W1 (at [118, 192]): 114 px, at [230, 170]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 140.0° power 50% from [264, 165]:
  path: [248, 155] [232, 152] [216, 155] [201, 165] [186, 182] [172, 206] [158, 236] [146, 260] [154, 239] [165, 222] [176, 211] [187, 208] [199, 211] [211, 220] [224, 237] [228, 258] [224, 271]
  impact after 99 ticks at [224, 271] on Bedrock
  closest to W1 (at [118, 192]): 54 px, at [167, 215]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 140.0° power 70% from [264, 165]:
  path: [241, 149] [218, 140] [196, 138] [174, 143] [153, 154] [132, 172] [122, 184]
  impact after 40 ticks at [122, 184] on wizard W1
  closest to W1 (at [118, 192]): 8 px, at [122, 184]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 140.0° power 90% from [264, 165]:
  path: [234, 144] [205, 129] [176, 121] [171, 120] [180, 126] [190, 139] [200, 158] [210, 184] [220, 217] [232, 256] [232, 259] [224, 232] [216, 211] [209, 198] [202, 191] [195, 191] [189, 198] [183, 212] [178, 232] [173, 259] [169, 260] [165, 242] [161, 231] [158, 227] [155, 230] [153, 239] [151, 255] [150, 266]
  impact after 166 ticks at [150, 266] on Ash
  closest to W1 (at [118, 192]): 52 px, at [157, 227]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 140.0° power 100% from [264, 165]:
  path: [231, 141] [198, 124] [166, 113] [134, 109] [103, 112] [72, 122] [42, 138] [12, 161] [26, 157] [49, 144] [72, 138] [96, 139] [120, 146] [145, 161] [170, 182] [196, 209] [222, 244] [233, 271]
  impact after 107 ticks at [233, 271] on Bedrock
  closest to W1 (at [118, 192]): 41 px, at [133, 153]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 150.0° power 30% from [264, 165]:
  path: [253, 162] [242, 167] [233, 173] [234, 169] [242, 171] [237, 170] [233, 174]
  impact after 42 ticks at [233, 174] on Metal
  closest to W1 (at [118, 192]): 114 px, at [230, 170]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 150.0° power 50% from [264, 165]:
  path: [245, 158] [227, 158] [210, 164] [192, 178] [175, 198] [159, 225] [148, 257] [158, 249] [171, 228] [184, 214] [198, 207] [212, 207] [226, 213] [226, 224] [215, 244] [205, 271] [205, 271]
  impact after 97 ticks at [205, 271] on Bedrock
  closest to W1 (at [118, 192]): 51 px, at [164, 215]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 150.0° power 70% from [264, 165]:
  path: [238, 154] [212, 149] [187, 151] [162, 160] [138, 176] [122, 190]
  impact after 35 ticks at [122, 190] on wizard W1
  closest to W1 (at [118, 192]): 4 px, at [122, 190]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 150.0° power 90% from [264, 165]:
  path: [230, 149] [197, 140] [164, 138] [132, 143] [100, 154] [69, 172] [66, 196] [90, 228] [113, 265] [95, 238] [77, 218] [60, 204] [60, 199] [73, 199] [87, 205] [101, 219] [115, 239] [117, 244]
  impact after 104 ticks at [117, 244] on Stone
  closest to W1 (at [118, 192]): 30 px, at [94, 211]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 150.0° power 100% from [264, 165]:
  path: [227, 147] [190, 136] [177, 132] [205, 135] [233, 144] [259, 158]
  impact after 36 ticks at [259, 158] on wizard W2
  closest to W1 (at [118, 192]): 77 px, at [168, 133]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 160.0° power 30% from [264, 165]:
  path: [252, 164] [240, 171] [231, 170] [236, 169] [241, 171] [235, 172] [232, 174]
  impact after 40 ticks at [232, 174] on Metal
  closest to W1 (at [118, 192]): 114 px, at [230, 170]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 160.0° power 50% from [264, 165]:
  path: [244, 162] [224, 165] [205, 175] [186, 192] [167, 215] [149, 245] [152, 261] [166, 237] [180, 220] [195, 210] [210, 206] [226, 209] [225, 218] [214, 234] [203, 258] [198, 271]
  impact after 93 ticks at [198, 271] on Bedrock
  closest to W1 (at [118, 192]): 53 px, at [164, 220]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 160.0° power 70% from [264, 165]:
  path: [236, 159] [208, 159] [180, 166] [153, 180] [129, 197] [149, 183] [170, 177] [191, 177] [212, 183] [231, 194] [215, 214] [199, 241] [186, 271] [171, 248] [157, 231] [146, 223]
  impact after 95 ticks at [146, 223] on Stone
  closest to W1 (at [118, 192]): 12 px, at [129, 197]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 160.0° power 90% from [264, 165]:
  path: [227, 156] [191, 153] [156, 157] [121, 168] [86, 185] [54, 207] [80, 238] [97, 262] [77, 238] [58, 220] [63, 210] [78, 206] [93, 209] [109, 218] [117, 226]
  impact after 88 ticks at [117, 226] on Stone
  closest to W1 (at [118, 192]): 21 px, at [109, 173]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 160.0° power 100% from [264, 165]:
  path: [223, 154] [183, 150] [143, 152] [104, 162] [65, 178] [73, 199] [103, 229] [106, 264] [87, 245] [65, 224] [54, 216]
  impact after 64 ticks at [54, 216] on Stone
  closest to W1 (at [118, 192]): 32 px, at [111, 160]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 170.0° power 30% from [264, 165]:
  path: [251, 167] [240, 169] [229, 168] [218, 170] [207, 179] [196, 195] [186, 218] [177, 247] [168, 265] [160, 242] [151, 226] [146, 218]
  impact after 71 ticks at [146, 218] on Stone
  closest to W1 (at [118, 192]): 38 px, at [146, 219]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 170.0° power 50% from [264, 165]:
  path: [243, 165] [235, 167] [251, 167] [259, 170]
  impact after 22 ticks at [259, 170] on wizard W2
  closest to W1 (at [118, 192]): 114 px, at [230, 168]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 170.0° power 70% from [264, 165]:
  path: [234, 164] [205, 169] [176, 181] [148, 200] [164, 190] [186, 182] [208, 181] [230, 187] [217, 198] [200, 218] [184, 244] [171, 271] [156, 248] [146, 237]
  impact after 83 ticks at [146, 237] on Stone
  closest to W1 (at [118, 192]): 29 px, at [146, 201]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 170.0° power 90% from [264, 165]:
  path: [226, 162] [188, 166] [150, 177] [122, 190]
  impact after 23 ticks at [122, 190] on wizard W1
  closest to W1 (at [118, 192]): 4 px, at [122, 190]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 2 at 170.0° power 100% from [264, 165]:
  path: [221, 161] [179, 165] [138, 174] [96, 191] [55, 214] [80, 240] [107, 262] [101, 240] [78, 223] [56, 212] [54, 212]
  impact after 61 ticks at [54, 212] on Stone
  closest to W1 (at [118, 192]): 10 px, at [117, 182]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [264, 165])
preview wand 3 at 170.0° power 90% from [264, 165]:
  path: [224, 163] [184, 169] [145, 184] [122, 196]
  impact after 22 ticks at [122, 196] on wizard W1
  closest to W1 (at [118, 192]): 5 px, at [122, 196]
```

## act seat 2 turn 8

plan: `{"steps":[{"move_to":{"max_ticks":240,"x":262,"y":158}},{"cast":{"aim_deg":170.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":0.9,"retreat":"stay","wand":3}}]}`

```
== seat 2 turn 8: plan accepted (2 steps) ==
your steps:
  1. move_to ok (ended at [264, 165], moved [-90, -95])
  2. cast ok (ended at [264, 165], moved [+0, +0])
after your turn: W1 down; W2 at [262, 165] hp 28
what happened since:
  T8 W2 cast wand 3 at 170.0° power 90%
  T8 W2 moved [354, 260] -> [263, 165] in its action
  T8 impact [121, 196] on W1
  T8 W1 took 24 Impact (direct hit, by seat 2)
  T8 explosion r12 at [122, 196]
  T8 W1 took 9 Blast (blast, by seat 2)
  T8 impact [124, 8] on Stone
  T8 chaos resolves
  T8 W1 knocked out at [4, 151]
  T8 match over: team B wins
  T8 settled (after retreat and chaos): W1 down; W2 at [262, 165] hp 28
hp: W1 20 -> 0 (down) now at [4, 151]; W2 28 -> 28 now at [262, 165]
MATCH OVER: team B wins (seat 2 llm). Report your findings (see docs/playtest/llm-playtest.md).
```

