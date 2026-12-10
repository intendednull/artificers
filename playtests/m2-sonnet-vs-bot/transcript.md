# Match transcript

map `gallows_bridges`, seed 12, seats ["llm", "bot:tactical"], books [None, None], hp 120, sim_version 6

## new

```
created match in /storage/projects/spellpaint-qa1/playtests/m2-sonnet-vs-bot
match gallows_bridges seed 12 | turn 1 round 1 | wind +0.19 | tick 60
  W1 seat 1 (llm) team A: hp 120/120 at [36, 143]
  W2 seat 2 (bot:tactical) team B: hp 120/120 at [476, 143]
  plans accepted [0, 0], rejected [0, 0] (per seat); invariant violations 0; errors 0
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m2-sonnet-vs-bot
New to the game? Run: sp match rules
```

## observe seat 1 (turn 1)

```
== seat 1 observation, turn 1 round 1: YOUR TURN ==
{"v":1,"turn":1,"round":1,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.19,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[36,143],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Dirt","walk_room":{"left":6,"right":39},"near":["Wood 21 px right"]},{"id":"W2","team":"B","pos":[476,143],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":440,"up":0,"dist":440,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Wood","at":[98,143]},"near":["Wood 23 px left"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Gunpowder","bbox":[156,140,163,151],"cells":64,"near":"W1, 120 px"},{"mat":"Gunpowder","bbox":[348,140,355,151],"cells":64,"near":"W2, 121 px"}],"skyline":[207,160,136,136,150,150,150,150,151,146,146,145,141,135,128,114,114,124,124,124,125,126,125,124,121,117,113,107,100,62,62,62,62,62,62,100,107,113,117,121,124,125,126,125,124,124,124,114,114,128,135,141,145,146,146,151,150,150,150,150,136,136,160,207],"events":["T1 wind now +0.19","T1 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal d=Dirt g=Gunpowder m=Metal o=Oil w=Wood ~=Water
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  .............................wwwwww.............................
  .............................wwCoww.............................
  .............................wwoo...............................
  .............................ww.................................
  .............................w..................................
  ............................wwddddww............................
  ...........................ww######ww...........................
  ...............ww........www########www........ww...............
  ...............wwddwwwwwww..########..wwwwwwwddww...............
  .............www####wwww....########....wwww####www.............
  ..##1.......www####gg.......########.......gg####www.......2##..
  ..#ddddwwwwwwm#####gg.......########.......gg#####mwwwwwwdddd#..
  ..#####wwCC..m#######.......########.......#######m..CCww#####..
  .#######.oo..m#######......##########......#######m..oo.#######.
  .#######.CC.~~~######......##########......######~~~.CC.#######.
  .#######....#########......##########......#########....#######.
  .#######......#######......##########......#######......#######.
  .#######......#######......##########......#######......#######.
  #########....#########.....##########.....#########....#########
  #########....#########.....##########.....#########....#########
  #########....#########....############....#########....#########
  #########....#########....############....#########....#########
  #########....#########....############....#########....#########
  #########....#########....############....#########....#########
  ##########...#########....############....#########...##########
  ##########...#########....############....#########...##########
  ##########..###########..##############..###########..##########
  ##BBBBB###..###BBBBB###..####BBBBBB####..###BBBBB###..###BBBBB##
  ##BBBBB###..###BBBBB###..####BBBBBB####..###BBBBB###..###BBBBB##
local: 1 char = 2x2 px, top-left at [-12,111], row 0 is the top. Legend: #=Stone .=Air 1=W1 C=Crystal d=Dirt m=Metal o=Oil w=Wood
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ........#####.............................
        ........#####.............................
        ........#####.............................
        ........#####.............................
        ........#####.....1.......................
        ........#####..........................mm.
        ........#####..........................mm.
        ........#####dddddddddddddddww........wwww
        ........ddddddddddddddddddddwwwwwwwwwwwwww
        ........dddddddddddddddddddd.wwwwwwwwwwmm.
        ........####################...........mm.
        ........####################...........CC.
        ......########################.........Co.
        ......########################........oooo
        .......######################.........oooo
        ......########################........oooo
        ......########################........oooo
        ......########################............
        .....##########################...........
        .....##########################...........

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 0°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m2-sonnet-vs-bot --wand 1 --aim 20 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m2-sonnet-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 3 at 45.0° power 100% from [36, 143]:
  path: [59, 126] [83, 118] [107, 121] [120, 127]
  impact after 22 ticks at [120, 127] on Wood
  closest to W2 (at [476, 143]): 356 px, at [120, 127]
```

## preview

```
preview wand 1 at 30.0° power 100% from [36, 143]:
  path: [83, 117] [130, 92] [176, 68] [223, 46] [270, 24] [317, 5]
  no impact within the first 0.6 s (36 ticks); the shot flies on from the last point
  closest to W2 (at [476, 143]): 210 px, at [317, 5]
```

## preview

```
preview wand 1 at 10.0° power 100% from [36, 143]:
  path: [89, 134] [114, 132]
  impact after 9 ticks at [114, 132] on Wood
  closest to W2 (at [476, 143]): 362 px, at [114, 132]
```

## preview

```
preview wand 1 at 18.0° power 100% from [36, 143]:
  path: [87, 127] [123, 117]
  impact after 11 ticks at [123, 117] on Wood
  closest to W2 (at [476, 143]): 353 px, at [123, 117]
```

## preview

```
preview wand 1 at 14.0° power 100% from [36, 143]:
  path: [88, 131] [123, 123]
  impact after 11 ticks at [123, 123] on Wood
  closest to W2 (at [476, 143]): 353 px, at [123, 123]
```

## act seat 1 turn 1

plan: `{"steps":[{"cast":{"aim_deg":14.0,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 1: plan accepted (1 steps) ==
your steps:
  1. cast ok (ended at [36, 143])
what happened since:
  T1 W1 cast wand 1 at 14.0° power 100%
  T1 impact [124, 123] on Wood
  T1 chaos resolves
  T2 W2 to act
  T2 W2 cast wand 1 at 116.0° power 50%
  T2 chaos resolves
  T2 impact [25, 144] on Stone
  T2 wind now +0.20
  T3 W1 to act
hp: W1 120 -> 120 now at [36, 143]; W2 120 -> 120 now at [496, 129]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m2-sonnet-vs-bot
```

## observe seat 1 (turn 3)

```
== seat 1 observation, turn 3 round 2: YOUR TURN ==
{"v":1,"turn":3,"round":2,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.2,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[36,143],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Dirt","walk_room":{"left":6,"right":39},"near":["Wood 21 px right"]},{"id":"W2","team":"B","pos":[496,129],"hp":120,"mana":78,"hover":85,"grounded":true,"standing_on":"Stone","rel":{"dx":460,"up":14,"dist":460,"bearing_deg":2},"los":{"clear":false,"blocked_by":"Wood","at":[101,142]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Gunpowder","bbox":[156,140,163,151],"cells":64,"near":"W1, 120 px"},{"mat":"Gunpowder","bbox":[348,140,355,151],"cells":64,"near":"W2, 141 px"}],"skyline":[207,160,136,136,150,150,150,150,151,146,146,145,141,136,145,122,119,124,124,124,125,126,125,124,121,117,113,107,100,62,62,62,62,62,62,100,107,113,117,121,124,125,126,125,124,124,124,114,114,128,135,141,145,146,146,151,150,150,150,150,136,136,160,207],"events":["T1 W1 cast wand 1 at 14.0° power 100%","T1 impact [124, 123] on Wood","T1 chaos resolves","T2 W2 to act","T2 W2 cast wand 1 at 116.0° power 50%","T2 chaos resolves","T2 impact [25, 144] on Stone","T2 wind now +0.20","T3 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal d=Dirt g=Gunpowder m=Metal o=Oil s=Smoke w=Wood ~=Water
  ...........sssssssssss.s........................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  .............................wwwwww.............................
  .............................wwCoww.............................
  .............................wwoo...............................
  .............................ww.................................
  .............................w..................................
  ............................wwddddww............................
  ...........................ww######ww...........................
  ................,........www########www........ww...............
  ...............ddddwwwwwww..########..wwwwwwwddww...............
  ...............#####wwww....########....wwww####www...........2.
  ..##1.......wm.####gg.......########.......gg####www........##..
  ..#ddddwwwwwwm#####gg.......########.......gg#####mwwwwwwdddd#..
  ..#####wwCC..m#######.......########.......#######m..CCww#####..
  .#######.oo..~~######......##########......#######m..oo.#######.
  .#######.CC.~~~######......##########......######~~~.CC.#######.
  .#######....#########......##########......#########....#######.
  .#######......#######......##########......#######......#######.
  .#######......#######......##########......#######......#######.
  #########....#########.....##########.....#########....#########
  #########....#########.....##########.....#########....#########
  #########....#########....############....#########....#########
  #########....#########....############....#########....#########
  #########....#########....############....#########....#########
  #########....#########....############....#########....#########
  ##########...#########....############....#########...##########
  ##########...#########....############....#########...##########
  ##########..###########..##############..###########..##########
  ##BBBBB###..###BBBBB###..####BBBBBB####..###BBBBB###..###BBBBB##
  ##BBBBB###..###BBBBB###..####BBBBBB####..###BBBBB###..###BBBBB##
local: 1 char = 2x2 px, top-left at [-12,111], row 0 is the top. Legend: #=Stone .=Air 1=W1 C=Crystal d=Dirt m=Metal o=Oil w=Wood
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ..........................................
        ........#####.............................
        ........#####.............................
        ........#####.............................
        ........#####.............................
        ........#####.....1.......................
        ........#####..........................mm.
        ........#####..........................mm.
        ........#####dddddddddddddddww........wwww
        ........ddddddddddddddddddddwwwwwwwwwwwwww
        ........dddddddddddddddddddd.wwwwwwwwwwmm.
        ........####################...........mm.
        ........####################...........CC.
        ......########################.........Co.
        ......########################........oooo
        .......######################.........oooo
        ......########################........oooo
        ......########################........oooo
        ......########################............
        .....##########################...........
        .....##########################...........

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 2°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m2-sonnet-vs-bot --wand 1 --aim 22 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m2-sonnet-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":22,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 3 at 55.0° power 100% from [36, 143]:
  path: [55, 122] [74, 111] [93, 110] [113, 119] [123, 128]
  impact after 28 ticks at [123, 128] on Dirt
  closest to W2 (at [496, 129]): 373 px, at [123, 128]
```

## preview

```
preview wand 3 at 65.0° power 100% from [36, 143]:
  path: [50, 119] [64, 105] [79, 101] [93, 108] [108, 124] [118, 144]
  impact after 35 ticks at [118, 144] on Stone
  closest to W2 (at [496, 129]): 378 px, at [118, 144]
```

## preview

```
preview wand 1 at 24.0° power 100% from [36, 143]:
  path: [85, 122] [135, 102] [184, 83] [233, 66] [235, 66]
  impact after 25 ticks at [235, 66] on Wood
  closest to W2 (at [496, 129]): 268 px, at [235, 66]
```

## act seat 1 turn 3

plan: `{"steps":[{"move_to":{"max_ticks":300,"x":110,"y":100}},{"cast":{"aim_deg":5.0,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 3: plan accepted (2 steps) ==
your steps:
  1. move_to ok (ended at [108, 101])
  2. cast ok (ended at [108, 101])
what happened since:
  T3 W1 cast wand 1 at 5.0° power 100%
  T3 impact [236, 94] on Wood
  T3 chaos resolves
  T4 W2 to act
  T4 W2 cast wand 1 at 108.0° power 50%
  T4 chaos resolves
  T4 impact [162, 125] on Wood
  T4 wind now +0.35
  T5 W1 to act
hp: W1 120 -> 120 now at [125, 114]; W2 120 -> 120 now at [496, 129]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m2-sonnet-vs-bot
```

## observe seat 1 (turn 5)

```
== seat 1 observation, turn 5 round 3: YOUR TURN ==
{"v":1,"turn":5,"round":3,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.35,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[125,114],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Ash","walk_room":{"left":0,"right":36}},{"id":"W2","team":"B","pos":[496,129],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Stone","rel":{"dx":371,"up":-15,"dist":371,"bearing_deg":357},"los":{"clear":false,"blocked_by":"Stone","at":[230,118]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Gunpowder","bbox":[156,140,163,151],"cells":64,"near":"W1, 40 px"},{"mat":"Gunpowder","bbox":[348,140,355,151],"cells":64,"near":"W2, 141 px"},{"mat":"Fire","bbox":[156,116,199,131],"cells":43,"near":"W1, 31 px"},{"mat":"Ember","bbox":[200,188,207,203],"cells":8,"near":"W1, 105 px"},{"mat":"Ember","bbox":[196,156,203,171],"cells":7,"near":"W1, 82 px"},{"mat":"Ember","bbox":[204,208,211,215],"cells":6,"near":"W1, 122 px"},{"mat":"Ember","bbox":[188,120,199,127],"cells":5,"near":"W1, 63 px"},{"mat":"Fire","bbox":[192,112,203,119],"cells":5,"near":"W1, 67 px"},{"mat":"Ember","bbox":[196,136,207,151],"cells":5,"near":"W1, 74 px"},{"mat":"Ember","bbox":[200,176,203,179],"cells":3,"near":"W1, 97 px"}],"skyline":[207,160,136,136,150,150,150,150,151,146,146,145,141,136,145,122,119,124,124,124,125,126,125,124,122,130,213,161,108,93,89,65,65,94,95,100,107,113,117,121,124,125,126,125,124,124,124,114,114,128,135,141,145,146,146,151,150,150,150,150,136,136,160,207],"events":["T3 W1 cast wand 1 at 5.0° power 100%","T3 impact [236, 94] on Wood","T3 chaos resolves","T4 W2 to act","T4 W2 cast wand 1 at 108.0° power 50%","T4 chaos resolves","T4 impact [162, 125] on Wood","T4 wind now +0.35","T5 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal d=Dirt f=Fire g=Gunpowder m=Metal o=Oil s=Smoke w=Wood ~=Water
  ...............s....ssssssssssssssssssssss......................
  ....................s.s.ss......................................
  .....................s.s........................................
  ...................sss.ss.s.....................................
  .......................s.s.s....................................
  ....................ss.s.s......................................
  .....................s.sss......................................
  ...................ssssssss.....................................
  ....................sssss......Co...............................
  ...................ss.....s....oo...............................
  ....................ssss..s.....................................
  ...................sss...s...,,,,,,.............................
  ....................ssss.s...dddddww............................
  ....................sssss...#######ww...........................
  ...............1,..sfffsff..########www........ww...............
  ...............ddddffffff...########..wwwwwwwddww...............
  ...............#####fffw**..########....wwww####www...........2.
  ..##........wm.####gg....*..########.......gg####www........##..
  ..#ddddwwwwwwm#####gg...**..########.......gg#####mwwwwwwdddd#..
  ..#####wwCC..m#######....*..########.......#######m..CCww#####..
  .#######.oo..~~######...*..##########......#######m..oo.#######.
  .#######.CC.~~~######...**.##########......######~~~.CC.#######.
  .#######....#########....*.##########......#########....#######.
  .#######......#######....*.##########......#######......#######.
  .#######......#######....*.##########......#######......#######.
  #########....#########...*.##########.....#########....#########
  #########....#########...**##########.....#########....#########
  #########....#########....*###########....#########....#########
  #########....#########....############....#########....#########
  #########....#########....############....#########....#########
  #########....#########....*###########....#########....#########
  ##########...#########....*###########....#########...##########
  ##########...#########....*###########....#########...##########
  ##########..###########..##############..###########..##########
  ##BBBBB###..###BBBBB###..*###BBBBBB####..###BBBBB###..###BBBBB##
  ##BBBBB###..###BBBBB###..####BBBBBB####..###BBBBB###..###BBBBB##
local: 1 char = 2x2 px, top-left at [77,82], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 d=Dirt f=Fire g=Gunpowder m=Metal s=Smoke w=Wood
  ................................................
  ................................................
  ...........................................s....
  ...........................................s....
  ................................................
  .........................................s......
  .......................................s........
  ..........................................s.....
  ................................................
  ................................................
  ................................................
  ..............................................s.
  ................................................
  ................................................
  ...........................................s..s.
  ............................................s...
  ........................1.......................
  ...............................................f
  ..........................,,...........s....f...
  .........................,,,,...........fff.....
  ........................,,,,,,...........ffff..f
  ........................dddddddddddddddwwwwwf.s.
  .......................ddddddddddddddddwwwwwwwww
  .......................ddddddddddddddddd...ffwwf
  .......................#################........
  ......................,#################........
  ......................###################.......
  ..............mm......###################.......
  ..............mm......###################.......
  ............wwwm......################wwwwwww...
  ..........wwwwmm......################wgggggw...
  ........wwww..mm.....#################wgggggw...

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 357°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m2-sonnet-vs-bot --wand 1 --aim 377 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m2-sonnet-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":377,"power":0.7,"retreat":"flee"}}]}'
```

## act seat 1 turn 5

plan: `{"steps":[{"move_to":{"max_ticks":400,"x":200,"y":40}},{"cast":{"aim_deg":-3.0,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 5: plan accepted (2 steps) ==
your steps:
  1. move_to ok (ended at [198, 50])
  2. cast ok (ended at [198, 50])
what happened since:
  T5 explosion r4 at [162, 142]
  T5 explosion r4 at [163, 142]
  T5 explosion r4 at [163, 147]
  T5 explosion r4 at [162, 146]
  T5 explosion r4 at [160, 145]
  T5 explosion r4 at [159, 145]
  T5 explosion r4 at [158, 144]
  T5 explosion r4 at [159, 143]
  T5 explosion r4 at [158, 142]
  T5 explosion r4 at [157, 148]
  T5 W1 cast wand 1 at 357.0° power 100%
  T5 W1 took 20 Impact
  T5 W1 rang out at [199, 297]
  T5 chaos resolves
  T5 match over: team B wins
hp: W1 120 -> 0 (down) now at [199, 297]; W2 120 -> 120 now at [496, 129]
MATCH OVER: team B wins (seat 2 bot:tactical). Report your findings (see docs/playtest/llm-playtest.md).
```

