# Match transcript

map `drowned_apothecary`, seed 11, seats ["llm", "bot:tactical"], books [None, None], hp 120, sim_version 6

## new

```
created match in /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
match drowned_apothecary seed 11 | turn 2 round 1 | wind -0.19 | tick 450
  W1 seat 1 (llm) team A: hp 120/120 at [34, 163]
  W2 seat 2 (bot:tactical) team B: hp 120/120 at [459, 163]
  plans accepted [0, 0], rejected [0, 0] (per seat); invariant violations 0; errors 0
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
New to the game? Run: sp match rules
```

## observe seat 1 (turn 2)

```
== seat 1 observation, turn 2 round 1: YOUR TURN ==
{"v":1,"turn":2,"round":1,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.19,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[34,163],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Dirt","walk_room":{"left":18,"right":15}},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":425,"up":0,"dist":425,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Metal","at":[222,163]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 63 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 179 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T1 wind now -0.19","T1 W2 to act","T1 W2 cast wand 1 at 0.0° power 35%","T1 impact [504, 164] on Stone","T1 chaos resolves","T2 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wwaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmo##.......a.m........
  ........m.aC......##oom..................moo##......Ca.m........
  ........wwwwwwwwwwwwwww..................wwwwwwwwwwwwwww........
  ........##...........##....##......##....##...........##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #...1......................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [-14,131], row 0 is the top. Legend: #=Stone .=Air 1=W1 d=Dirt
         .........................................
         .........................................
         .........................................
         .........................................
         .........................................
         .........................................
         .........................................
         .........................................
         .........................................
         .........................................
         .........................................
         ####.....................................
         ####.....................................
         ####.....................................
         ####.....................................
         ####.....................................
         ####.............1.......................
         ####.....................................
         ####.....................................
         ####ddddddddddddddddddd.dd...............
         ddddddddddddddddddddddddddd..............
         ddddddddddddddddddddddddddd..............
         ###########################..............
         ###########################..............
         ###########################..............
         ###########################..............
         ###########################..............
         ###########################..............
         ###########################..............
         ###########################..............
         ###########################..............
         ###########################..............

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 0°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 20 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 3 at 40.0° power 90% from [34, 163]:
  path: [57, 150] [79, 147] [102, 154] [124, 171] [146, 198] [168, 236]
  no impact within the first 0.6 s (36 ticks); the shot flies on from the last point
  closest to W2 (at [459, 163]): 300 px, at [168, 236]
```

## act seat 1 turn 2

plan: `{"steps":[{"cast":{"aim_deg":50.0,"overcast":false,"power":0.9,"retreat":"flee","wand":3}}]}`

```
== seat 1 turn 2: plan accepted (1 steps) ==
your steps:
  1. cast ok (ended at [34, 163])
what happened since:
  T2 W1 cast wand 3 at 50.0° power 90%
  T2 impact [139, 200] on Dirt
  T2 explosion r12 at [138, 199]
  T2 impact [138, 123] on Wood
  T2 chaos resolves
  T2 wind now -0.12
  T3 W2 to act
  T3 W2 cast wand 1 at 0.0° power 35%
  T3 impact [504, 167] on Stone
  T3 chaos resolves
  T4 W1 to act
hp: W1 120 -> 120 now at [12, 163]; W2 120 -> 120 now at [459, 163]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
```

## observe seat 1 (turn 4)

```
== seat 1 observation, turn 4 round 2: YOUR TURN ==
{"v":1,"turn":4,"round":2,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.12,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[12,163],"hp":120,"mana":60,"hover":100,"grounded":true,"standing_on":"Dirt","walk_room":{"left":0,"right":37}},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":447,"up":0,"dist":447,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Metal","at":[222,163]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":2,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 80 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 198 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T2 W1 cast wand 3 at 50.0° power 90%","T2 impact [139, 200] on Dirt","T2 explosion r12 at [138, 199]","T2 impact [138, 123] on Wood","T2 chaos resolves","T2 wind now -0.12","T3 W2 to act","T3 W2 cast wand 1 at 0.0° power 35%","T3 impact [504, 167] on Stone","T3 chaos resolves","T4 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wwaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmo##.......a.m........
  ........m.aC....yy##oom..................moo##......Ca.m........
  ........wwwwwwwwwwwwwww..................wwwwwwwwwwwwwww........
  ........##...........##....##......##....##...........##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #1.........................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [-36,131], row 0 is the top. Legend: #=Stone .=Air 1=W1 d=Dirt
                    ..............................
                    ..............................
                    ..............................
                    ..............................
                    ..............................
                    ..............................
                    ..............................
                    ..............................
                    ..............................
                    ..............................
                    ..............................
                    ####..........................
                    ####..........................
                    ####..........................
                    ####..........................
                    ####..........................
                    ####..1.......................
                    ####..........................
                    ####..........................
                    ####ddddddddddddddddddd.dd....
                    ddddddddddddddddddddddddddd...
                    ddddddddddddddddddddddddddd...
                    ###########################...
                    ###########################...
                    ###########################...
                    ###########################...
                    ###########################...
                    ###########################...
                    ###########################...
                    ###########################...
                    ###########################...
                    ###########################...

YOUR OPTIONS (W1: mana 60, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 2 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 0°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 20 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## act seat 1 turn 4

plan: `{"steps":[{"hover":{"dir":"right","ticks":30}},"end_turn"]}`

```
== seat 1 turn 4: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [42, 118])
  2. end_turn ok (ended at [42, 118])
what happened since:
  T4 W1 is now Wet
  T4 wind now -0.03
  T5 W2 to act
  T5 W2 cast wand 1 at 0.0° power 35%
  T5 impact [504, 167] on Stone
  T5 chaos resolves
  T6 W1 to act
hp: W1 120 -> 120 now at [62, 265]; W2 120 -> 120 now at [459, 163]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
```

## observe seat 1 (turn 6)

```
== seat 1 observation, turn 6 round 3: YOUR TURN ==
{"v":1,"turn":6,"round":3,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.03,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[62,265],"hp":120,"mana":95,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Bedrock","walk_room":{"left":4,"right":52},"near":["Water 0 px here","Oil 24 px above"]},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":397,"up":102,"dist":409,"bearing_deg":15},"los":{"clear":false,"blocked_by":"Stone","at":[118,251]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":1,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 147 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 231 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T4 W1 is now Wet","T4 wind now -0.03","T5 W2 to act","T5 W2 cast wand 1 at 0.0° power 35%","T5 impact [504, 167] on Stone","T5 chaos resolves","T6 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wwaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmo##.......a.m........
  ........m.aC....yy##oom..................moo##......Ca.m........
  ........wwwwwwwwwwwwwww..................wwwwwwwwwwwwwww........
  ........##...........##....##......##....##...........##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~1~~~~~~~###y~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [14,233], row 0 is the top. Legend: #=Stone 1=W1 B=Bedrock o=Oil ~=Water
  ####################oooooooooooooooooooooooooooo
  ####################oooooooooooooooooooooooooooo
  ####################oooooooooooooooooooooooooooo
  ####################oooooooooooooooooooooooooooo
  ####################oooooooooooooooooooooooooooo
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~1~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ####################~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
                                                  
                                                  
                                                  
                                                  

YOUR OPTIONS (W1: mana 95, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 1 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 15°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 35 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":35,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 1 at 14.0° power 100% from [62, 265]:
  path: [114, 253] [117, 253]
  impact after 7 ticks at [117, 253] on Stone
  closest to W2 (at [459, 163]): 353 px, at [117, 253]
```

## preview

```
preview wand 2 at 14.0° power 100% from [62, 265]:
  path: [91, 262] [117, 264] [96, 270] [75, 266] [66, 266]
  impact after 27 ticks at [66, 266] on wizard W1
  closest to W2 (at [459, 163]): 356 px, at [117, 264]
```

## act seat 1 turn 6

plan: `{"steps":[{"hover":{"ticks":60}},{"hover":{"dir":"right","ticks":30}}]}`

```
== seat 1 turn 6: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [62, 191])
  2. hover ok (ended at [85, 137])
what happened since:
  T6 W1 is now Oiled
  T6 wind now +0.12
  T7 W2 to act
  T7 W2 cast wand 1 at 0.0° power 35%
  T7 impact [504, 167] on Stone
  T7 chaos resolves
  T8 W1 to act
hp: W1 120 -> 120 now at [118, 193]; W2 120 -> 120 now at [459, 163]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
```

## observe seat 1 (turn 8)

```
== seat 1 observation, turn 8 round 4: YOUR TURN ==
{"v":1,"turn":8,"round":4,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.12,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[118,193],"hp":120,"mana":100,"hover":100,"grounded":true,"stains":{"Oiled":26,"Wet":50},"status":["Wet"],"standing_on":"Dirt","walk_room":{"left":0,"right":12}},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":341,"up":30,"dist":342,"bearing_deg":5},"los":{"clear":false,"blocked_by":"Metal","at":[222,184]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 80 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 140 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T6 W1 is now Oiled","T6 wind now +0.12","T7 W2 to act","T7 W2 cast wand 1 at 0.0° power 35%","T7 impact [504, 167] on Stone","T7 chaos resolves","T8 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wwaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmo##.......a.m........
  ........m.aC....yy##oom..................moo##......Ca.m........
  ........wwwwwwwwwwwwwww..................wwwwwwwwwwwwwww........
  ........##...........##....##......##....##...........##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######.......1............mm######mm....................#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [70,161], row 0 is the top. Legend: #=Stone .=Air 1=W1 :=Sand d=Dirt y=Brimstone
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
  ........................ddddd...................
  ........................#####...................
  ........................#####.....y.............
  ........................#####yyyyyyy............
  ........................######yyyyyyyy..........
  ........................#######:yyyyy:..........
  ........................##########:###..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........
  ........................##############..........

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 5°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 25 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":25,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 3 at 35.0° power 100% from [118, 193]:
  path: [145, 180] [172, 177] [199, 184] [221, 197]
  impact after 23 ticks at [221, 197] on Metal
  closest to W2 (at [459, 163]): 240 px, at [221, 197]
```

## preview

```
preview wand 4 at 5.0° power 100% from [118, 193] (instant ray):
  path: [125, 193] [133, 192] [141, 191] [149, 191] [157, 190] [165, 189] [173, 189] [179, 188]
  no impact within the first 0.6 s (36 ticks); the shot flies on from the last point
  closest to W2 (at [459, 163]): 281 px, at [179, 188]
```

## act seat 1 turn 8

plan: `{"steps":[{"hover":{"ticks":50}},{"hover":{"dir":"right","ticks":50}}]}`

```
== seat 1 turn 8: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [118, 131])
  2. hover ok (ended at [160, 131])
what happened since:
  T8 W1 is now Oiled
  T8 wind now +0.25
  T9 W2 to act
  T9 W2 cast wand 1 at 0.0° power 35%
  T9 impact [504, 167] on Stone
  T9 chaos resolves
  T10 W1 to act
hp: W1 120 -> 120 now at [200, 265]; W2 120 -> 120 now at [459, 163]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
```

## observe seat 1 (turn 10)

```
== seat 1 observation, turn 10 round 5: YOUR TURN ==
{"v":1,"turn":10,"round":5,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.25,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[200,265],"hp":120,"mana":100,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Bedrock","walk_room":{"left":50,"right":28},"near":["Water 0 px here","Oil 24 px above"]},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":259,"up":102,"dist":278,"bearing_deg":22},"los":{"clear":false,"blocked_by":"Stone","at":[232,253]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 184 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 194 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T8 W1 is now Oiled","T8 wind now +0.25","T9 W2 to act","T9 W2 cast wand 1 at 0.0° power 35%","T9 impact [504, 167] on Stone","T9 chaos resolves","T10 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wwaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmo##.......a.m........
  ........m.aC....yy##oom..................moo##......Ca.m........
  ........wwwwwwwwwwwwwww..................wwwwwwwwwwwwwww........
  ........##...........##....##......##....##...........##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~~~~1~~~######~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [152,233], row 0 is the top. Legend: #=Stone 1=W1 B=Bedrock m=Metal o=Oil ~=Water
  ooooooooooooooooooooooooooooooooooommooo########
  ooooooooooooooooooooooooooooooooooommooo########
  ooooooooooooooooooooooooooooooooooommooo########
  ooooooooooooooooooooooooooooooooooommooo########
  ooooooooooooooooooooooo~ooooooooooommooo########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~1~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
                                                  
                                                  
                                                  
                                                  

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 22°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 42 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":42,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 10)

```
== seat 1 observation, turn 10 round 5: YOUR TURN ==
{"v":1,"turn":10,"round":5,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.25,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[200,265],"hp":120,"mana":100,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Bedrock","walk_room":{"left":50,"right":28},"near":["Water 0 px here","Oil 24 px above"]},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":259,"up":102,"dist":278,"bearing_deg":22},"los":{"clear":false,"blocked_by":"Stone","at":[232,253]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 184 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 194 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T8 W1 is now Oiled","T8 wind now +0.25","T9 W2 to act","T9 W2 cast wand 1 at 0.0° power 35%","T9 impact [504, 167] on Stone","T9 chaos resolves","T10 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wwaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmo##.......a.m........
  ........m.aC....yy##oom..................moo##......Ca.m........
  ........wwwwwwwwwwwwwww..................wwwwwwwwwwwwwww........
  ........##...........##....##......##....##...........##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~~~~1~~~######~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [152,233], row 0 is the top. Legend: #=Stone 1=W1 B=Bedrock m=Metal o=Oil ~=Water
  ooooooooooooooooooooooooooooooooooommooo########
  ooooooooooooooooooooooooooooooooooommooo########
  ooooooooooooooooooooooooooooooooooommooo########
  ooooooooooooooooooooooooooooooooooommooo########
  ooooooooooooooooooooooo~ooooooooooommooo########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~mm~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~1~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
                                                  
                                                  
                                                  
                                                  

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 22°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 42 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":42,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 1 at 22.0° power 100% from [200, 265]:
  path: [231, 253]
  impact after 4 ticks at [231, 253] on Stone
  closest to W2 (at [459, 163]): 245 px, at [231, 253]
```

## preview

```
preview wand 1 at 30.0° power 100% from [200, 265]:
  path: [221, 254]
  impact after 3 ticks at [221, 254] on Metal
  closest to W2 (at [459, 163]): 254 px, at [221, 254]
```

## preview

```
preview wand 1 at 40.0° power 100% from [200, 265]:
  path: [221, 248]
  impact after 4 ticks at [221, 248] on Metal
  closest to W2 (at [459, 163]): 252 px, at [221, 248]
```

## preview

```
preview wand 3 at 45.0° power 100% from [200, 265]:
  path: [221, 250]
  impact after 6 ticks at [221, 250] on Metal
  closest to W2 (at [459, 163]): 253 px, at [221, 250]
```

## act seat 1 turn 10

plan: `{"steps":[{"hover":{"ticks":90}},{"hover":{"dir":"right","ticks":60}},{"cast":{"aim_deg":5.0,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 10: plan accepted (3 steps) ==
your steps:
  1. hover ok (ended at [200, 138])
  2. hover FAILED: hover gauge empty after 28 ticks (ended at [220, 88])
  3. cast ok (ended at [220, 88])
what happened since:
  T10 W1 is now Oiled
  T10 W1 cast wand 1 at 5.0° power 100%
  T10 impact [335, 82] on Metal
  T10 chaos resolves
  T10 wind now +0.46
  T11 W2 to act
  T11 W2 cast wand 1 at 160.0° power 50%
  T11 impact [252, 131] on Air
  T11 W1 took 12 Impact
  T11 chaos resolves
  T12 W1 to act
hp: W1 120 -> 108 now at [247, 138]; W2 120 -> 120 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
```

## observe seat 1 (turn 12)

```
== seat 1 observation, turn 12 round 6: YOUR TURN ==
{"v":1,"turn":12,"round":6,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.46,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[247,138],"hp":108,"mana":100,"hover":100,"grounded":true,"stains":{"Oiled":16,"Wet":50},"status":["Wet"],"standing_on":"Metal","walk_room":{"left":17,"right":35}},{"id":"W2","team":"B","pos":[500,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":253,"up":-25,"dist":254,"bearing_deg":355},"los":{"clear":false,"blocked_by":"Stone","at":[286,141]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 161 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 82 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W1, 93 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T10 W1 is now Oiled","T10 W1 cast wand 1 at 5.0° power 100%","T10 impact [335, 82] on Metal","T10 chaos resolves","T10 wind now +0.46","T11 W2 to act","T11 W2 cast wand 1 at 160.0° power 50%","T11 impact [252, 131] on Air","T11 W1 took 12 Impact","T11 chaos resolves","T12 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wwaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmo##.......a.m........
  ........m.aC....yy##oom..................moo##......Ca.m........
  ........wwwwwwwwwwwwwww..................wwwwwwwwwwwwwww........
  ........##...........##....##......##....##...........##........
  ...........................##.1....##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm.........................2#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [199,106], row 0 is the top. Legend: #=Stone .=Air 1=W1 m=Metal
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
  .........#####.............................#####
  .........#####.............................#####
  .........#####.............................#####
  .........#####..........1..................#####
  .........#####.............................#####
  .........#####.............................#####
  .......mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm
  .......mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm
  .......mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 355°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 375 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":375,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 12)

```
== seat 1 observation, turn 12 round 6: YOUR TURN ==
{"v":1,"turn":12,"round":6,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.46,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[247,138],"hp":108,"mana":100,"hover":100,"grounded":true,"stains":{"Oiled":16,"Wet":50},"status":["Wet"],"standing_on":"Metal","walk_room":{"left":17,"right":35}},{"id":"W2","team":"B","pos":[500,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":253,"up":-25,"dist":254,"bearing_deg":355},"los":{"clear":false,"blocked_by":"Stone","at":[286,141]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 161 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 82 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W1, 93 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T10 W1 is now Oiled","T10 W1 cast wand 1 at 5.0° power 100%","T10 impact [335, 82] on Metal","T10 chaos resolves","T10 wind now +0.46","T11 W2 to act","T11 W2 cast wand 1 at 160.0° power 50%","T11 impact [252, 131] on Air","T11 W1 took 12 Impact","T11 chaos resolves","T12 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wwaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmo##.......a.m........
  ........m.aC....yy##oom..................moo##......Ca.m........
  ........wwwwwwwwwwwwwww..................wwwwwwwwwwwwwww........
  ........##...........##....##......##....##...........##........
  ...........................##.1....##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm.........................2#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [199,106], row 0 is the top. Legend: #=Stone .=Air 1=W1 m=Metal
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
  .........#####.............................#####
  .........#####.............................#####
  .........#####.............................#####
  .........#####..........1..................#####
  .........#####.............................#####
  .........#####.............................#####
  .......mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm
  .......mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm
  .......mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 355°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 375 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":375,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 12)

```
== seat 1 observation, turn 12 round 6: YOUR TURN ==
{"v":1,"turn":12,"round":6,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.46,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[247,138],"hp":108,"mana":100,"hover":100,"grounded":true,"stains":{"Oiled":16,"Wet":50},"status":["Wet"],"standing_on":"Metal","walk_room":{"left":17,"right":35}},{"id":"W2","team":"B","pos":[500,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":253,"up":-25,"dist":254,"bearing_deg":355},"los":{"clear":false,"blocked_by":"Stone","at":[286,141]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 161 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 82 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W1, 93 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T10 W1 is now Oiled","T10 W1 cast wand 1 at 5.0° power 100%","T10 impact [335, 82] on Metal","T10 chaos resolves","T10 wind now +0.46","T11 W2 to act","T11 W2 cast wand 1 at 160.0° power 50%","T11 impact [252, 131] on Air","T11 W1 took 12 Impact","T11 chaos resolves","T12 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wwaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmo##.......a.m........
  ........m.aC....yy##oom..................moo##......Ca.m........
  ........wwwwwwwwwwwwwww..................wwwwwwwwwwwwwww........
  ........##...........##....##......##....##...........##........
  ...........................##.1....##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm.........................2#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooo######ooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [199,106], row 0 is the top. Legend: #=Stone .=Air 1=W1 m=Metal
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
  .........#####.............................#####
  .........#####.............................#####
  .........#####.............................#####
  .........#####..........1..................#####
  .........#####.............................#####
  .........#####.............................#####
  .......mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm
  .......mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm
  .......mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..
  ...........mmm..#########################..mmm..

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 355°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 375 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":375,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 1 at 4.0° power 100% from [247, 138]:
  path: [285, 136]
  impact after 5 ticks at [285, 136] on Stone
  closest to W2 (at [500, 163]): 216 px, at [285, 136]
```

## preview

```
preview wand 1 at 8.0° power 100% from [247, 138]:
  path: [285, 133]
  impact after 5 ticks at [285, 133] on Stone
  closest to W2 (at [500, 163]): 217 px, at [285, 133]
```

## preview

```
preview wand 1 at 12.0° power 100% from [247, 138]:
  path: [300, 128] [331, 122]
  impact after 10 ticks at [331, 122] on Wood
  closest to W2 (at [500, 163]): 173 px, at [331, 122]
```

## preview

```
preview wand 1 at 16.0° power 100% from [247, 138]:
  path: [299, 124] [334, 115]
  impact after 11 ticks at [334, 115] on Metal
  closest to W2 (at [500, 163]): 172 px, at [334, 115]
```

## act seat 1 turn 12

plan: `{"steps":[{"cast":{"aim_deg":40.0,"overcast":false,"power":1.0,"retreat":"flee","wand":3}}]}`

```
== seat 1 turn 12: plan accepted (1 steps) ==
your steps:
  1. cast ok (ended at [247, 138])
what happened since:
  T12 W1 cast wand 3 at 40.0° power 100%
  T12 impact [332, 125] on Stone
  T12 explosion r12 at [331, 124]
  T12 impact [309, 77] on Stone
  T12 chaos resolves
  T12 wind now +0.66
  T13 W2 to act
  T13 W2 cast wand 1 at 164.0° power 65%
  T13 impact [218, 127] on Air
  T13 W1 took 12 Impact
  T13 chaos resolves
  T14 W1 to act
hp: W1 108 -> 96 now at [181, 265]; W2 120 -> 120 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
```

## observe seat 1 (turn 14)

```
== seat 1 observation, turn 14 round 7: YOUR TURN ==
{"v":1,"turn":14,"round":7,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.66,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[181,265],"hp":96,"mana":60,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Bedrock","walk_room":{"left":31,"right":47},"near":["Water 0 px here","Oil 24 px above"]},{"id":"W2","team":"B","pos":[500,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":319,"up":102,"dist":334,"bearing_deg":18},"los":{"clear":false,"blocked_by":"Metal","at":[222,252]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":2,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[392,220,459,239],"cells":149,"near":"W2, 70 px"},{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 173 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 194 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 199 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"},{"mat":"Ember","bbox":[412,128,427,175],"cells":35,"near":"W2, 73 px"},{"mat":"Fire","bbox":[432,108,447,119],"cells":15,"near":"W2, 68 px"},{"mat":"Ember","bbox":[404,212,411,227],"cells":10,"near":"W2, 101 px"},{"mat":"Fire","bbox":[420,116,427,123],"cells":9,"near":"W2, 83 px"},{"mat":"Ember","bbox":[408,192,415,199],"cells":5,"near":"W2, 89 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T12 W1 cast wand 3 at 40.0° power 100%","T12 impact [332, 125] on Stone","T12 explosion r12 at [331, 124]","T12 impact [309, 77] on Stone","T12 chaos resolves","T12 wind now +0.66","T13 W2 to act","T13 W2 cast wand 1 at 164.0° power 65%","T13 impact [218, 127] on Air","T13 W1 took 12 Impact","T13 chaos resolves","T14 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#.s#....##.sm........
  ........m............mm..m............m..mm...s......ssm........
  ........m............mm..m............m..mm..........s.m........
  ........m............mm..m............m..mm........s.ssm........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.......ssm........
  ........m.........wwwwwwwww..........wwwwwwwww......ss.m........
  ........m............mm..................mm...........sm........
  ........m............mm..................mm............m........
  ........m............mm..................mm.........s.sm........
  ........m.a.......##omm..................mmC##.......afm........
  ........m.aC....yy##oom..................mCC##......faff........
  ........wwwwwwwwwwwwwww...........................s.ffww........
  ........##...........##....##......##..............s**##........
  ...........................##......##..............s**..........
  ..........................mmmmmmmmmmmm..............*ss.........
  #..........................mm######mm...............**ss.......#
  #..........................mm######mm.............s**s.ss.....2#
  ddddddd....................mm######mm.............s**.ss.ddddddd
  #######....................mm######mm.............s**.ss.#######
  #######....................mm######mm.............s**.sss#######
  #######....................mm######mm........,,,,,s*.ss.s#######
  #######.......##yy.........mm######mm........#####***sss.#######
  #######.......##yyy........mm######mm........#####s*s.sss#######
  #######.......#####........mm######mm........#####f*ss.ss#######
  #######.......#####........mm######mm........####fffffffff######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~o###fffffffff######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~~###*oooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~1~~~~~~######~~yyyy~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [133,233], row 0 is the top. Legend: #=Stone 1=W1 B=Bedrock m=Metal o=Oil y=Brimstone ~=Water
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooo~oooooooooo~oooomoo
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~1~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######yy~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######yyy~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
                                                  
                                                  
                                                  
                                                  

YOUR OPTIONS (W1: mana 60, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 2 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 18°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 38 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":38,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 14)

```
== seat 1 observation, turn 14 round 7: YOUR TURN ==
{"v":1,"turn":14,"round":7,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.66,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[181,265],"hp":96,"mana":60,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Bedrock","walk_room":{"left":31,"right":47},"near":["Water 0 px here","Oil 24 px above"]},{"id":"W2","team":"B","pos":[500,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":319,"up":102,"dist":334,"bearing_deg":18},"los":{"clear":false,"blocked_by":"Metal","at":[222,252]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":2,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[392,220,459,239],"cells":149,"near":"W2, 70 px"},{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 173 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 194 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 199 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"},{"mat":"Ember","bbox":[412,128,427,175],"cells":35,"near":"W2, 73 px"},{"mat":"Fire","bbox":[432,108,447,119],"cells":15,"near":"W2, 68 px"},{"mat":"Ember","bbox":[404,212,411,227],"cells":10,"near":"W2, 101 px"},{"mat":"Fire","bbox":[420,116,427,123],"cells":9,"near":"W2, 83 px"},{"mat":"Ember","bbox":[408,192,415,199],"cells":5,"near":"W2, 89 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T12 W1 cast wand 3 at 40.0° power 100%","T12 impact [332, 125] on Stone","T12 explosion r12 at [331, 124]","T12 impact [309, 77] on Stone","T12 chaos resolves","T12 wind now +0.66","T13 W2 to act","T13 W2 cast wand 1 at 164.0° power 65%","T13 impact [218, 127] on Air","T13 W1 took 12 Impact","T13 chaos resolves","T14 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#.s#....##.sm........
  ........m............mm..m............m..mm...s......ssm........
  ........m............mm..m............m..mm..........s.m........
  ........m............mm..m............m..mm........s.ssm........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.......ssm........
  ........m.........wwwwwwwww..........wwwwwwwww......ss.m........
  ........m............mm..................mm...........sm........
  ........m............mm..................mm............m........
  ........m............mm..................mm.........s.sm........
  ........m.a.......##omm..................mmC##.......afm........
  ........m.aC....yy##oom..................mCC##......faff........
  ........wwwwwwwwwwwwwww...........................s.ffww........
  ........##...........##....##......##..............s**##........
  ...........................##......##..............s**..........
  ..........................mmmmmmmmmmmm..............*ss.........
  #..........................mm######mm...............**ss.......#
  #..........................mm######mm.............s**s.ss.....2#
  ddddddd....................mm######mm.............s**.ss.ddddddd
  #######....................mm######mm.............s**.ss.#######
  #######....................mm######mm.............s**.sss#######
  #######....................mm######mm........,,,,,s*.ss.s#######
  #######.......##yy.........mm######mm........#####***sss.#######
  #######.......##yyy........mm######mm........#####s*s.sss#######
  #######.......#####........mm######mm........#####f*ss.ss#######
  #######.......#####........mm######mm........####fffffffff######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~o###fffffffff######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~~###*oooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~1~~~~~~######~~yyyy~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [133,233], row 0 is the top. Legend: #=Stone 1=W1 B=Bedrock m=Metal o=Oil y=Brimstone ~=Water
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooo~oooooooooo~oooomoo
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~1~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######yy~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######yyy~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
                                                  
                                                  
                                                  
                                                  

YOUR OPTIONS (W1: mana 60, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 2 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 18°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 38 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":38,"power":0.7,"retreat":"flee"}}]}'
```

## act seat 1 turn 14

plan: `{"steps":[{"hover":{"ticks":80}},{"cast":{"aim_deg":0.0,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 14: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [181, 156])
  2. cast ok (ended at [181, 156])
what happened since:
  T14 W1 is now Oiled
  T14 W1 cast wand 1 at 0.0° power 100%
  T14 impact [222, 156] on Metal
  T14 chaos resolves
  T14 wind now +0.86
  T15 W2 to act
  T15 W2 cast wand 1 at 0.0° power 35%
  T15 impact [504, 163] on Stone
  T15 chaos resolves
  T15 sudden death begins (round 8)
  T16 W1 to act
hp: W1 96 -> 96 now at [181, 265]; W2 120 -> 120 now at [459, 163]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
```

## observe seat 1 (turn 16)

```
== seat 1 observation, turn 16 round 8: YOUR TURN ==
{"v":1,"turn":16,"round":8,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.86,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[181,265],"hp":96,"mana":63,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Bedrock","walk_room":{"left":31,"right":47},"near":["Water 0 px here","Oil 24 px above"]},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":278,"up":102,"dist":296,"bearing_deg":20},"los":{"clear":false,"blocked_by":"Metal","at":[222,250]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":1,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 173 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 194 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T14 W1 is now Oiled","T14 W1 cast wand 1 at 0.0° power 100%","T14 impact [222, 156] on Metal","T14 chaos resolves","T14 wind now +0.86","T15 W2 to act","T15 W2 cast wand 1 at 0.0° power 35%","T15 impact [504, 163] on Stone","T15 chaos resolves","T15 sudden death begins (round 8)","T16 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmC##.......a.m........
  ........m.aC....yy##oom..................mCC##......Ca.m........
  ........wwwwwwwwwwwwwww...............................##........
  ........##...........##....##......##.................##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm........,,,,,.......#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~o###~~~~~~~~~######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~1~~~~~~######~~yyyy~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [133,233], row 0 is the top. Legend: #=Stone 1=W1 B=Bedrock m=Metal o=Oil y=Brimstone ~=Water
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######~ooooooooooooooo~oooooooooooooooooooooomoo
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~1~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######yy~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######yyy~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
                                                  
                                                  
                                                  
                                                  

YOUR OPTIONS (W1: mana 63, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 1 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 20°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 40 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":40,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 16)

```
== seat 1 observation, turn 16 round 8: YOUR TURN ==
{"v":1,"turn":16,"round":8,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.86,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[181,265],"hp":96,"mana":63,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Bedrock","walk_room":{"left":31,"right":47},"near":["Water 0 px here","Oil 24 px above"]},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":278,"up":102,"dist":296,"bearing_deg":20},"los":{"clear":false,"blocked_by":"Metal","at":[222,250]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":1,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 173 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 194 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T14 W1 is now Oiled","T14 W1 cast wand 1 at 0.0° power 100%","T14 impact [222, 156] on Metal","T14 chaos resolves","T14 wind now +0.86","T15 W2 to act","T15 W2 cast wand 1 at 0.0° power 35%","T15 impact [504, 163] on Stone","T15 chaos resolves","T15 sudden death begins (round 8)","T16 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmC##.......a.m........
  ........m.aC....yy##oom..................mCC##......Ca.m........
  ........wwwwwwwwwwwwwww...............................##........
  ........##...........##....##......##.................##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm........,,,,,.......#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~o###~~~~~~~~~######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~1~~~~~~######~~yyyy~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [133,233], row 0 is the top. Legend: #=Stone 1=W1 B=Bedrock m=Metal o=Oil y=Brimstone ~=Water
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######~ooooooooooooooo~oooooooooooooooooooooomoo
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~1~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######yy~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######yyy~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
                                                  
                                                  
                                                  
                                                  

YOUR OPTIONS (W1: mana 63, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 1 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 20°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 40 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":40,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 16)

```
== seat 1 observation, turn 16 round 8: YOUR TURN ==
{"v":1,"turn":16,"round":8,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.86,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[181,265],"hp":96,"mana":63,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Bedrock","walk_room":{"left":31,"right":47},"near":["Water 0 px here","Oil 24 px above"]},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":278,"up":102,"dist":296,"bearing_deg":20},"los":{"clear":false,"blocked_by":"Metal","at":[222,250]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":1,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 173 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 194 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T14 W1 is now Oiled","T14 W1 cast wand 1 at 0.0° power 100%","T14 impact [222, 156] on Metal","T14 chaos resolves","T14 wind now +0.86","T15 W2 to act","T15 W2 cast wand 1 at 0.0° power 35%","T15 impact [504, 163] on Stone","T15 chaos resolves","T15 sudden death begins (round 8)","T16 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmC##.......a.m........
  ........m.aC....yy##oom..................mCC##......Ca.m........
  ........wwwwwwwwwwwwwww...............................##........
  ........##...........##....##......##.................##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm........,,,,,.......#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~o###~~~~~~~~~######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~1~~~~~~######~~yyyy~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [133,233], row 0 is the top. Legend: #=Stone 1=W1 B=Bedrock m=Metal o=Oil y=Brimstone ~=Water
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######ooooooooooooooooooooooooooooooooooooooomoo
  ######~ooooooooooooooo~oooooooooooooooooooooomoo
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~m~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~1~~~~~~~~~~~~~~~~~~~~~~~
  ######~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######yy~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  ######yyy~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
                                                  
                                                  
                                                  
                                                  

YOUR OPTIONS (W1: mana 63, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 1 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 20°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 40 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":40,"power":0.7,"retreat":"flee"}}]}'
```

## act seat 1 turn 16

plan: `{"steps":[{"hover":{"ticks":80}},{"cast":{"aim_deg":-5.0,"overcast":false,"power":0.9,"retreat":"hover_right","wand":1}}]}`

```
== seat 1 turn 16: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [181, 156])
  2. cast ok (ended at [181, 156])
what happened since:
  T16 W1 is now Oiled
  T16 W1 cast wand 1 at 355.0° power 90%
  T16 impact [222, 160] on Metal
  T16 chaos resolves
  T16 wind now +0.70
  T17 W2 to act
  T17 W2 cast wand 1 at 0.0° power 35%
  T17 impact [504, 167] on Stone
  T17 chaos resolves
  T18 W1 to act
hp: W1 96 -> 96 now at [228, 265]; W2 120 -> 120 now at [459, 163]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
```

## observe seat 1 (turn 18)

```
== seat 1 observation, turn 18 round 9: YOUR TURN ==
{"v":1,"turn":18,"round":9,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.7,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[228,265],"hp":96,"mana":66,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Bedrock","walk_room":{"left":64,"right":0},"near":["Water 0 px here","Oil 24 px above"]},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":231,"up":102,"dist":252,"bearing_deg":24},"los":{"clear":false,"blocked_by":"Stone","at":[232,264]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 202 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 196 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T16 W1 is now Oiled","T16 W1 cast wand 1 at 355.0° power 90%","T16 impact [222, 160] on Metal","T16 chaos resolves","T16 wind now +0.70","T17 W2 to act","T17 W2 cast wand 1 at 0.0° power 35%","T17 impact [504, 167] on Stone","T17 chaos resolves","T18 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmC##.......a.m........
  ........m.aC....yy##oom..................mCC##......Ca.m........
  ........wwwwwwwwwwwwwww...............................##........
  ........##...........##....##......##.................##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm........,,,,,.......#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~o###~~~~~~~~~######
  ######ooooooooo###ooooooooooo######o~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~######~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###y~~~~~~~~~1######~~yyyy~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [180,233], row 0 is the top. Legend: #=Stone 1=W1 B=Bedrock m=Metal o=Oil ~=Water
  ooooooooooooooooooooommooo######################
  ooooooooooooooooooooommooo######################
  ooooooooooooooooooooommooo######################
  ooooooooooooooooooooommooo######################
  ooooooooooooooooo~ooommooo######################
  ~~~~~~~~~~~~~~~~~~~~~mm~~~######################
  ~~~~~~~~~~~~~~~~~~~~~mm~~~######################
  ~~~~~~~~~~~~~~~~~~~~~mm~~~######################
  ~~~~~~~~~~~~~~~~~~~~~mm~~~######################
  ~~~~~~~~~~~~~~~~~~~~~mm~~~######################
  ~~~~~~~~~~~~~~~~~~~~~mm~~~######################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~######################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~######################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~######################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~######################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~######################
  ~~~~~~~~~~~~~~~~~~~~~~~~1~######################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~######################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~######################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~######################
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
                                                  
                                                  
                                                  
                                                  

YOUR OPTIONS (W1: mana 66, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 24°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 44 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":44,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 3 at 45.0° power 100% from [228, 265]:
  path: [231, 262]
  impact after 1 ticks at [231, 262] on Stone
  closest to W2 (at [459, 163]): 248 px, at [231, 262]
```

## preview

```
preview wand 3 at 60.0° power 100% from [228, 265]:
  path: [231, 260]
  impact after 2 ticks at [231, 260] on Stone
  closest to W2 (at [459, 163]): 247 px, at [231, 260]
```

## preview

```
preview wand 3 at 70.0° power 100% from [228, 265]:
  path: [231, 257]
  impact after 2 ticks at [231, 257] on Stone
  closest to W2 (at [459, 163]): 246 px, at [231, 257]
```

## act seat 1 turn 18

plan: `{"steps":[{"hover":{"ticks":85}},{"cast":{"aim_deg":60.0,"overcast":false,"power":1.0,"retreat":"stay","wand":3}}]}`

```
== seat 1 turn 18: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [228, 262])
  2. cast ok (ended at [228, 262])
what happened since:
  T18 W1 cast wand 3 at 60.0° power 100%
  T18 impact [232, 256] on Stone
  T18 explosion r12 at [231, 257]
  T18 W1 took 31 Blast
  T18 impact [228, 248] on Sand
  T18 explosion r4 at [240, 257]
  T18 explosion r4 at [233, 253]
  T18 explosion r4 at [238, 250]
  T18 explosion r4 at [227, 232]
  T18 explosion r4 at [231, 251]
  T18 explosion r4 at [229, 249]
  T18 explosion r4 at [231, 259]
  T18 explosion r4 at [228, 245]
  T18 explosion r4 at [235, 261]
  T18 explosion r4 at [228, 258]
  T18 explosion r4 at [231, 236]
  T18 chaos resolves
  T18 wind now +0.48
  T19 W2 to act
  T19 W2 cast wand 1 at 0.0° power 35%
  T19 impact [504, 167] on Stone
  T19 chaos resolves
  T20 W1 to act
hp: W1 96 -> 65 now at [230, 253]; W2 120 -> 120 now at [459, 163]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
```

## observe seat 1 (turn 20)

```
== seat 1 observation, turn 20 round 10: YOUR TURN ==
{"v":1,"turn":20,"round":10,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.48,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[230,253],"hp":65,"mana":26,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Stone","walk_room":{"left":0,"right":2},"below":"Lava, 2 px down","near":["Water 2 px here","Steam 6 px right","Lava 8 px below","Oil 12 px up-left"]},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":229,"up":90,"dist":246,"bearing_deg":21},"los":{"clear":false,"blocked_by":"Stone","at":[241,249]},"near":["Steam 22 px below"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":2,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":false,"overcast_only":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Lava","bbox":[144,260,243,271],"cells":1011,"near":"W1, 7 px"},{"mat":"Lava","bbox":[280,260,367,271],"cells":946,"near":"W1, 50 px"},{"mat":"Lava","bbox":[52,260,119,271],"cells":704,"near":"W1, 111 px"},{"mat":"Lava","bbox":[392,260,459,271],"cells":704,"near":"W2, 97 px"},{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 195 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 184 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"},{"mat":"ToxicGas","bbox":[228,148,231,151],"cells":1,"near":"W1, 102 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T18 W1 cast wand 3 at 60.0° power 100%","T18 impact [232, 256] on Stone","T18 explosion r12 at [231, 257]","T18 W1 took 31 Blast","T18 impact [228, 248] on Sand","T18 explosion r4 at [240, 257]","T18 explosion r4 at [233, 253]","T18 explosion r4 at [238, 250]","T18 explosion r4 at [227, 232]","T18 explosion r4 at [231, 251]","T18 explosion r4 at [229, 249]","T18 explosion r4 at [231, 259]","T18 explosion r4 at [228, 245]","T18 explosion r4 at [235, 261]","T18 explosion r4 at [228, 258]","T18 explosion r4 at [231, 236]","T18 chaos resolves","T18 wind now +0.48","T19 W2 to act","T19 W2 cast wand 1 at 0.0° power 35%","T19 impact [504, 167] on Stone","T19 chaos resolves","T20 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal L=Lava ^=Steam a=Acid d=Dirt m=Metal o=Oil t=ToxicGas w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmC##.......a.m........
  ........m.aC....yy##oom..................mCC##......Ca.m........
  ........wwwwwwwwwwwwwww...............................##........
  ........##...........##....##......##.................##........
  ...........................##......##...........................
  ..........................mmtmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######............^^...^^^mm######mm...........^.^^^.^^.#######
  #######...........^^^^^^^^^mm######mm^^^^^^^^^^..^^^^^^^^#######
  #######...........^^.......mm######mm.......^^,,,,^...^^^#######
  #######^^^^^^^##yy.........mm######mm........#####......^#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###oooooooooom######om.......~#####~.~~~~.#######
  ######ooooooooo###oooooooooom######o~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~1~~####~~~~~~~~~~~###~~~~~~~~~######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [182,221], row 0 is the top. Legend: #=Stone .=Air 1=W1 B=Bedrock L=Lava ^=Steam m=Metal o=Oil ~=Water
  ....................mm...#######################
  ....................mm..^#######################
  ....................mm...#######################
  ....................mm...#######################
  ....................mm..^#######################
  ....................mm..^#######################
  ....................mm...#######################
  ....................mm...#######################
  ooo..ooo..oo..o..o..mm..^#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  ~~~~~~~~~~~~~~~~~~~~mm......####################
  ~~~~~~~~~~~~~~~~~~~~mm.......###################
  ~~~~~~~~~~~~~~~~~~~~mm........##################
  ~~~~~~~~~~~~~~~~~~~~mm..1.....##################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLL###################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLL####################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB

YOUR OPTIONS (W1: mana 26, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 2 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, only with overcast: true (costs 10 HP + Burning, aim wobbles); dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 21°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 41 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":41,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 20)

```
== seat 1 observation, turn 20 round 10: YOUR TURN ==
{"v":1,"turn":20,"round":10,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.48,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[230,253],"hp":65,"mana":26,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Stone","walk_room":{"left":0,"right":2},"below":"Lava, 2 px down","near":["Water 2 px here","Steam 6 px right","Lava 8 px below","Oil 12 px up-left"]},{"id":"W2","team":"B","pos":[459,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":229,"up":90,"dist":246,"bearing_deg":21},"los":{"clear":false,"blocked_by":"Stone","at":[241,249]},"near":["Steam 22 px below"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":2,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":false,"overcast_only":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Lava","bbox":[144,260,243,271],"cells":1011,"near":"W1, 7 px"},{"mat":"Lava","bbox":[280,260,367,271],"cells":946,"near":"W1, 50 px"},{"mat":"Lava","bbox":[52,260,119,271],"cells":704,"near":"W1, 111 px"},{"mat":"Lava","bbox":[392,260,459,271],"cells":704,"near":"W2, 97 px"},{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 195 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 184 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 164 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 52 px"},{"mat":"ToxicGas","bbox":[228,148,231,151],"cells":1,"near":"W1, 102 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T18 W1 cast wand 3 at 60.0° power 100%","T18 impact [232, 256] on Stone","T18 explosion r12 at [231, 257]","T18 W1 took 31 Blast","T18 impact [228, 248] on Sand","T18 explosion r4 at [240, 257]","T18 explosion r4 at [233, 253]","T18 explosion r4 at [238, 250]","T18 explosion r4 at [227, 232]","T18 explosion r4 at [231, 251]","T18 explosion r4 at [229, 249]","T18 explosion r4 at [231, 259]","T18 explosion r4 at [228, 245]","T18 explosion r4 at [235, 261]","T18 explosion r4 at [228, 258]","T18 explosion r4 at [231, 236]","T18 chaos resolves","T18 wind now +0.48","T19 W2 to act","T19 W2 cast wand 1 at 0.0° power 35%","T19 impact [504, 167] on Stone","T19 chaos resolves","T20 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal L=Lava ^=Steam a=Acid d=Dirt m=Metal o=Oil t=ToxicGas w=Wood y=Brimstone ~=Water
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmC##.......a.m........
  ........m.aC....yy##oom..................mCC##......Ca.m........
  ........wwwwwwwwwwwwwww...............................##........
  ........##...........##....##......##.................##........
  ...........................##......##...........................
  ..........................mmtmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm....................2.....#
  ddddddd....................mm######mm....................ddddddd
  #######............^^...^^^mm######mm...........^.^^^.^^.#######
  #######...........^^^^^^^^^mm######mm^^^^^^^^^^..^^^^^^^^#######
  #######...........^^.......mm######mm.......^^,,,,^...^^^#######
  #######^^^^^^^##yy.........mm######mm........#####......^#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###oooooooooom######om.......~#####~.~~~~.#######
  ######ooooooooo###oooooooooom######o~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~1~~####~~~~~~~~~~~###~~~~~~~~~######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [182,221], row 0 is the top. Legend: #=Stone .=Air 1=W1 B=Bedrock L=Lava ^=Steam m=Metal o=Oil ~=Water
  ....................mm...#######################
  ....................mm..^#######################
  ....................mm...#######################
  ....................mm...#######################
  ....................mm..^#######################
  ....................mm..^#######################
  ....................mm...#######################
  ....................mm...#######################
  ooo..ooo..oo..o..o..mm..^#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  ~~~~~~~~~~~~~~~~~~~~mm......####################
  ~~~~~~~~~~~~~~~~~~~~mm.......###################
  ~~~~~~~~~~~~~~~~~~~~mm........##################
  ~~~~~~~~~~~~~~~~~~~~mm..1.....##################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#################
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLL###################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLL####################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB

YOUR OPTIONS (W1: mana 26, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 2 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, only with overcast: true (costs 10 HP + Burning, aim wobbles); dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 21°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 41 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":41,"power":0.7,"retreat":"flee"}}]}'
```

## act seat 1 turn 20

plan: `{"steps":[{"hover":{"ticks":90}},{"cast":{"aim_deg":8.0,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 20: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [230, 253])
  2. cast ok (ended at [230, 253])
what happened since:
  T20 W1 cast wand 1 at 8.0° power 100%
  T20 impact [242, 252] on Stone
  T20 chaos resolves
  T20 wind now +0.47
  T21 W2 to act
  T21 W2 cast wand 1 at 180.0° power 35%
  T21 impact [289, 215] on Metal
  T21 chaos resolves
  T22 W1 to act
hp: W1 65 -> 65 now at [230, 253]; W2 120 -> 120 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
```

## observe seat 1 (turn 22)

```
== seat 1 observation, turn 22 round 11: YOUR TURN ==
{"v":1,"turn":22,"round":11,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.47,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[230,253],"hp":65,"mana":29,"hover":100,"grounded":true,"stains":{"Wet":50},"status":["Wet"],"standing_on":"Stone","walk_room":{"left":0,"right":2},"below":"Lava, 2 px down","near":["Lava 0 px here","Oil 12 px up-left","Fire 18 px up-left"]},{"id":"W2","team":"B","pos":[500,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":270,"up":90,"dist":284,"bearing_deg":18},"los":{"clear":false,"blocked_by":"Stone","at":[241,250]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":1,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":false,"overcast_only":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Lava","bbox":[144,244,243,271],"cells":2311,"near":"W1 is in it"},{"mat":"Lava","bbox":[280,244,367,271],"cells":2032,"near":"W1, 50 px"},{"mat":"Lava","bbox":[52,244,119,271],"cells":1536,"near":"W1, 111 px"},{"mat":"Lava","bbox":[392,244,459,271],"cells":1536,"near":"W2, 90 px"},{"mat":"Fire","bbox":[144,228,223,239],"cells":147,"near":"W1, 15 px"},{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 195 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 184 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W1, 199 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"},{"mat":"Fire","bbox":[280,228,287,239],"cells":10,"near":"W1, 51 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T20 W1 cast wand 1 at 8.0° power 100%","T20 impact [242, 252] on Stone","T20 chaos resolves","T20 wind now +0.47","T21 W2 to act","T21 W2 cast wand 1 at 180.0° power 35%","T21 impact [289, 215] on Metal","T21 chaos resolves","T22 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal L=Lava ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood y=Brimstone
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmC##.......a.m........
  ........m.aC....yy##oom..................mCC##......Ca.m........
  ........wwwwwwwwwwwwwww...............................##........
  ........##...........##....##......##.................##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm.........................2#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm^^^.^.......^^^^..^^#######
  #######^^^^^^^^...........smm######mm^^^..^^^^^..^^^...^^#######
  #######......^^.....sssss.smm######mm^......^^,,,,^.....^#######
  #######.......##yy.ss.ss...mm######mm........#####.......#######
  #######.......##yyyssssss..mm######mm........#####.......#######
  #######.......#####s.ssssssmm######mm........#####.......#######
  #######.......####f.fffffsffm######fm........#####.......#######
  ######ooooooooo###ffffffffffm######fm........#####.......#######
  ######LLLLLLLLL###LLLLLLLLLLLL#####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLL1LL####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [182,221], row 0 is the top. Legend: #=Stone .=Air 1=W1 B=Bedrock L=Lava f=Fire m=Metal o=Oil s=Smoke
  ss..............s...mm...#######################
  ...s.........s......mm...#######################
  .......s...........smm...#######################
  .......f..s........smm...#######################
  .f.ff...............mm...#######################
  f..f............f.f.mm...#######################
  f.ffffff...fs.ff.ff.mm...#######################
  sfff.ffff.fffff.ffffmm...#######################
  ffffoff.ffffffffffffmm...#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  LLLLLLLLLLLLLLLLLLLLmmLLLLL#####################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLL###################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLmmLL1LLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLL###################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLL####################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB

YOUR OPTIONS (W1: mana 29, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 1 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, only with overcast: true (costs 10 HP + Burning, aim wobbles); dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 18°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 38 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":38,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 22)

```
== seat 1 observation, turn 22 round 11: YOUR TURN ==
{"v":1,"turn":22,"round":11,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.47,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[230,253],"hp":65,"mana":29,"hover":100,"grounded":true,"stains":{"Wet":50},"status":["Wet"],"standing_on":"Stone","walk_room":{"left":0,"right":2},"below":"Lava, 2 px down","near":["Lava 0 px here","Oil 12 px up-left","Fire 18 px up-left"]},{"id":"W2","team":"B","pos":[500,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":270,"up":90,"dist":284,"bearing_deg":18},"los":{"clear":false,"blocked_by":"Stone","at":[241,250]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":1,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":false,"overcast_only":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Lava","bbox":[144,244,243,271],"cells":2311,"near":"W1 is in it"},{"mat":"Lava","bbox":[280,244,367,271],"cells":2032,"near":"W1, 50 px"},{"mat":"Lava","bbox":[52,244,119,271],"cells":1536,"near":"W1, 111 px"},{"mat":"Lava","bbox":[392,244,459,271],"cells":1536,"near":"W2, 90 px"},{"mat":"Fire","bbox":[144,228,223,239],"cells":147,"near":"W1, 15 px"},{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 195 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 184 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W1, 199 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"},{"mat":"Fire","bbox":[280,228,287,239],"cells":10,"near":"W1, 51 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T20 W1 cast wand 1 at 8.0° power 100%","T20 impact [242, 252] on Stone","T20 chaos resolves","T20 wind now +0.47","T21 W2 to act","T21 W2 cast wand 1 at 180.0° power 35%","T21 impact [289, 215] on Metal","T21 chaos resolves","T22 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal L=Lava ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood y=Brimstone
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmC##.......a.m........
  ........m.aC....yy##oom..................mCC##......Ca.m........
  ........wwwwwwwwwwwwwww...............................##........
  ........##...........##....##......##.................##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm.........................2#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm^^^.^.......^^^^..^^#######
  #######^^^^^^^^...........smm######mm^^^..^^^^^..^^^...^^#######
  #######......^^.....sssss.smm######mm^......^^,,,,^.....^#######
  #######.......##yy.ss.ss...mm######mm........#####.......#######
  #######.......##yyyssssss..mm######mm........#####.......#######
  #######.......#####s.ssssssmm######mm........#####.......#######
  #######.......####f.fffffsffm######fm........#####.......#######
  ######ooooooooo###ffffffffffm######fm........#####.......#######
  ######LLLLLLLLL###LLLLLLLLLLLL#####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLL1LL####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [182,221], row 0 is the top. Legend: #=Stone .=Air 1=W1 B=Bedrock L=Lava f=Fire m=Metal o=Oil s=Smoke
  ss..............s...mm...#######################
  ...s.........s......mm...#######################
  .......s...........smm...#######################
  .......f..s........smm...#######################
  .f.ff...............mm...#######################
  f..f............f.f.mm...#######################
  f.ffffff...fs.ff.ff.mm...#######################
  sfff.ffff.fffff.ffffmm...#######################
  ffffoff.ffffffffffffmm...#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  LLLLLLLLLLLLLLLLLLLLmmLLLLL#####################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLL###################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLmmLL1LLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLL###################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLL####################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB

YOUR OPTIONS (W1: mana 29, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 1 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, only with overcast: true (costs 10 HP + Burning, aim wobbles); dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 18°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 38 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":38,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 22)

```
== seat 1 observation, turn 22 round 11: YOUR TURN ==
{"v":1,"turn":22,"round":11,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.47,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[230,253],"hp":65,"mana":29,"hover":100,"grounded":true,"stains":{"Wet":50},"status":["Wet"],"standing_on":"Stone","walk_room":{"left":0,"right":2},"below":"Lava, 2 px down","near":["Lava 0 px here","Oil 12 px up-left","Fire 18 px up-left"]},{"id":"W2","team":"B","pos":[500,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":270,"up":90,"dist":284,"bearing_deg":18},"los":{"clear":false,"blocked_by":"Stone","at":[241,250]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":1,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":false,"overcast_only":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Lava","bbox":[144,244,243,271],"cells":2311,"near":"W1 is in it"},{"mat":"Lava","bbox":[280,244,367,271],"cells":2032,"near":"W1, 50 px"},{"mat":"Lava","bbox":[52,244,119,271],"cells":1536,"near":"W1, 111 px"},{"mat":"Lava","bbox":[392,244,459,271],"cells":1536,"near":"W2, 90 px"},{"mat":"Fire","bbox":[144,228,223,239],"cells":147,"near":"W1, 15 px"},{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 195 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 184 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W1, 199 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"},{"mat":"Fire","bbox":[280,228,287,239],"cells":10,"near":"W1, 51 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T20 W1 cast wand 1 at 8.0° power 100%","T20 impact [242, 252] on Stone","T20 chaos resolves","T20 wind now +0.47","T21 W2 to act","T21 W2 cast wand 1 at 180.0° power 35%","T21 impact [289, 215] on Metal","T21 chaos resolves","T22 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal L=Lava ^=Steam a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood y=Brimstone
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmC##.......a.m........
  ........m.aC....yy##oom..................mCC##......Ca.m........
  ........wwwwwwwwwwwwwww...............................##........
  ........##...........##....##......##.................##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm.........................2#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm^^^.^.......^^^^..^^#######
  #######^^^^^^^^...........smm######mm^^^..^^^^^..^^^...^^#######
  #######......^^.....sssss.smm######mm^......^^,,,,^.....^#######
  #######.......##yy.ss.ss...mm######mm........#####.......#######
  #######.......##yyyssssss..mm######mm........#####.......#######
  #######.......#####s.ssssssmm######mm........#####.......#######
  #######.......####f.fffffsffm######fm........#####.......#######
  ######ooooooooo###ffffffffffm######fm........#####.......#######
  ######LLLLLLLLL###LLLLLLLLLLLL#####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLL1LL####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [182,221], row 0 is the top. Legend: #=Stone .=Air 1=W1 B=Bedrock L=Lava f=Fire m=Metal o=Oil s=Smoke
  ss..............s...mm...#######################
  ...s.........s......mm...#######################
  .......s...........smm...#######################
  .......f..s........smm...#######################
  .f.ff...............mm...#######################
  f..f............f.f.mm...#######################
  f.ffffff...fs.ff.ff.mm...#######################
  sfff.ffff.fffff.ffffmm...#######################
  ffffoff.ffffffffffffmm...#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  oooooooooooooooooooomm...#######################
  LLLLLLLLLLLLLLLLLLLLmmLLLLL#####################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLL###################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLmmLL1LLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLL###################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLL####################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB

YOUR OPTIONS (W1: mana 29, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 1 more turn(s); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, only with overcast: true (costs 10 HP + Burning, aim wobbles); dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 18°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 38 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":38,"power":0.7,"retreat":"flee"}}]}'
```

## act seat 1 turn 22

plan: `{"steps":[{"move_to":{"max_ticks":240,"x":200,"y":200}}]}`

```
== seat 1 turn 22: plan accepted (1 steps) ==
your steps:
  1. move_to FAILED: blocked: no way forward and no hover fuel (ended at [230, 253])
what happened since:
  T22 wind now +0.51
  T23 W2 to act
  T23 W2 cast wand 1 at 180.0° power 35%
  T23 impact [289, 243] on Metal
  T23 chaos resolves
  T24 W1 to act
  T24 W1 is now Burning
  T24 W1 took 30 Burn
hp: W1 65 -> 35 now at [230, 253]; W2 120 -> 120 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot
```

## observe seat 1 (turn 24)

```
== seat 1 observation, turn 24 round 12: YOUR TURN ==
{"v":1,"turn":24,"round":12,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.51,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[230,253],"hp":35,"mana":64,"hover":100,"grounded":true,"stains":{"Burning":100},"status":["Burning"],"standing_on":"Stone","walk_room":{"left":0,"right":2},"below":"Lava, 2 px down","near":["Lava 0 px here"]},{"id":"W2","team":"B","pos":[500,163],"hp":120,"mana":78,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":270,"up":90,"dist":284,"bearing_deg":18},"los":{"clear":false,"blocked_by":"Stone","at":[241,250]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":false,"overcast_only":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Lava","bbox":[144,232,243,271],"cells":3459,"near":"W1 is in it"},{"mat":"Lava","bbox":[280,232,367,271],"cells":3180,"near":"W1, 50 px"},{"mat":"Lava","bbox":[52,232,119,271],"cells":2432,"near":"W1, 111 px"},{"mat":"Lava","bbox":[392,232,459,271],"cells":2432,"near":"W2, 80 px"},{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 195 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 184 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W1, 199 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T22 wind now +0.51","T23 W2 to act","T23 W2 cast wand 1 at 180.0° power 35%","T23 impact [289, 243] on Metal","T23 chaos resolves","T24 W1 to act","T24 W1 is now Burning","T24 W1 took 30 Burn"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 B=Bedrock C=Crystal L=Lava a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone
  ################################################################
  #####################mm##m############m##mm#####################
  ........m..##....#..#mm#.m#.##.##.##.#m.#mm#..#....##..m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m............mm..m............m..mm............m........
  ........m..........oommaam............maammoo..........m........
  ........m.........woowwaaww..........wyaawwoow.........m........
  ........m.........wwwwwwwww..........wwwwwwwww.........m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m............mm..................mm............m........
  ........m.a.......##omm..................mmC##.......a.m........
  ........m.aC....yy##oom..................mCC##......Ca.m........
  ........wwwwwwwwwwwwwww...............................##........
  ........##...........##....##......##.................##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm.........................2#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm........,,,,,.......#######
  #######.......##yy.........mm######mm........#####.......#######
  #######.......##yyy........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######LLLLLLLLL###LLLLLLLLLLL######LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLLLL#####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLL1LL####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  ######LLLLLLLLL###LLLLLLLLLLLLL####LLLLLLLLLLL###LLLLLLLLL######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [182,221], row 0 is the top. Legend: #=Stone .=Air 1=W1 B=Bedrock L=Lava m=Metal
  ....................mm...#######################
  ....................mm...#######################
  ....................mm...#######################
  ....................mm...#######################
  ....................mm...#######################
  LLLLLLLLLLLLLLLLLLLLmmLLL#######################
  LLLLLLLLLLLLLLLLLLLLmmLLL#######################
  LLLLLLLLLLLLLLLLLLLLmmLLL#######################
  LLLLLLLLLLLLLLLLLLLLmmLLL#######################
  LLLLLLLLLLLLLLLLLLLLmmLLL#######################
  LLLLLLLLLLLLLLLLLLLLmmLLL#######################
  LLLLLLLLLLLLLLLLLLLLmmLLL#######################
  LLLLLLLLLLLLLLLLLLLLmmLLLLL#####################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLL###################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLmmLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLmmLL1LLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLLL##################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLLL###################
  LLLLLLLLLLLLLLLLLLLLLLLLLLLL####################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  LLLLLLLLLLLLLLLLLLLLLLLLL#######################
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB

YOUR OPTIONS (W1: mana 64, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, only with overcast: true (costs 10 HP + Burning, aim wobbles); dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 18°):
    sp match preview /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --wand 1 --aim 38 --power 0.7
    sp match act /storage/projects/spellpaint-qa1/playtests/m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":38,"power":0.7,"retreat":"flee"}}]}'
```

## act seat 1 turn 24

plan: `{"steps":[{"hover":{"dir":"left","ticks":40}}]}`

```
== seat 1 turn 24: plan accepted (1 steps) ==
your steps:
  1. hover ok (ended at [230, 253])
what happened since:
  T24 W1 knocked out at [230, 253]
  T24 match over: team B wins
hp: W1 35 -> 0 (down) now at [230, 253]; W2 120 -> 120 now at [500, 163]
MATCH OVER: team B wins (seat 2 bot:tactical). Report your findings (see docs/playtest/llm-playtest.md).
```

