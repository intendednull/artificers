# Match transcript

map `drowned_apothecary`, seed 21, seats ["llm", "bot:easy"], books [None, None], hp 120, sim_version 5

## new

```
created match in target/playtest/dogfood-1
match drowned_apothecary seed 21 | turn 2 round 1 | wind -0.06 | tick 450
  W1 seat 1 (llm) team A: hp 120/120 at [34, 163]
  W2 seat 2 (bot:easy) team B: hp 120/120 at [500, 163]
  plans accepted [0, 0], rejected [0, 0] (per seat); invariant violations 0; errors 0
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
New to the game? Run: artificers-cli match rules
```

## observe seat 1 (turn 2)

```
== seat 1 observation, turn 2 round 1: YOUR TURN ==
{"v":1,"turn":2,"round":1,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.06,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[34,163],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Dirt","walk_room":{"left":18,"right":15}},{"id":"W2","team":"B","pos":[500,163],"hp":120,"mana":80,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":466,"up":0,"dist":466,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Metal","at":[222,163]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 63 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 179 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 199 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"}],"events":["T1 wind now -0.06","T1 W2 to act","T1 W2 cast wand 2 at 135.6° power 100%","T1 impact [458, 261] on Stone","T1 chaos resolves","T2 W1 to act"]}

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 0°):
    artificers-cli match preview target/playtest/dogfood-1 --wand 1 --aim 20 --power 0.7
    artificers-cli match act target/playtest/dogfood-1 --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 1 at 3.0° power 100% from [34, 163]:
  path: [88, 161] [142, 160] [196, 161] [221, 161]
  impact after 21 ticks at [221, 161] on Metal
  closest to W2 (at [500, 163]): 279 px, at [221, 161]
```

## preview

```
preview wand 1 at 6.0° power 100% from [34, 163]:
  path: [88, 158] [141, 155] [195, 152] [221, 152]
  impact after 21 ticks at [221, 152] on Metal
  closest to W2 (at [500, 163]): 279 px, at [221, 152]
```

## preview

```
preview wand 1 at 9.0° power 100% from [34, 163]:
  path: [87, 155] [141, 149] [194, 144] [217, 142]
  impact after 21 ticks at [217, 142] on Stone
  closest to W2 (at [500, 163]): 283 px, at [217, 142]
```

## preview

```
preview wand 1 at 12.0° power 100% from [34, 163]:
  path: [87, 153] [140, 143] [192, 135] [217, 133]
  impact after 21 ticks at [217, 133] on Stone
  closest to W2 (at [500, 163]): 284 px, at [217, 133]
```

## preview

```
preview wand 1 at 14.0° power 100% from [34, 163]:
  path: [86, 151] [139, 140] [191, 130] [244, 121] [296, 114] [334, 110]
  impact after 35 ticks at [334, 110] on Metal
  closest to W2 (at [500, 163]): 174 px, at [334, 110]
```

## preview

```
preview wand 1 at 16.0° power 100% from [34, 163]:
  path: [86, 149] [138, 136] [171, 129]
  impact after 16 ticks at [171, 129] on Stone
  closest to W2 (at [500, 163]): 330 px, at [171, 129]
```

## preview

```
preview wand 1 at 18.0° power 100% from [34, 163]:
  path: [85, 147] [137, 133] [170, 124]
  impact after 16 ticks at [170, 124] on Wood
  closest to W2 (at [500, 163]): 332 px, at [170, 124]
```

## preview

```
preview wand 1 at 20.0° power 100% from [34, 163]:
  path: [85, 145] [135, 129] [154, 124]
  impact after 15 ticks at [154, 124] on Wood
  closest to W2 (at [500, 163]): 348 px, at [154, 124]
```

## preview

```
preview wand 1 at 13.0° power 100% from [34, 163]:
  path: [87, 152] [139, 142] [192, 133] [244, 125] [297, 119] [334, 116]
  impact after 35 ticks at [334, 116] on Metal
  closest to W2 (at [500, 163]): 172 px, at [334, 116]
```

## preview

```
preview wand 1 at 13.5° power 100% from [34, 163]:
  path: [87, 151] [139, 141] [192, 131] [244, 123] [297, 117] [334, 113]
  impact after 35 ticks at [334, 113] on Metal
  closest to W2 (at [500, 163]): 173 px, at [334, 113]
```

## preview

```
preview wand 1 at 14.0° power 80% from [34, 163]:
  path: [76, 153] [118, 145] [160, 138] [202, 132] [244, 127] [285, 124]
  no impact within the first 0.6 s (36 ticks); the shot flies on from the last point
  closest to W2 (at [500, 163]): 218 px, at [285, 124]
```

## preview

```
preview wand 1 at 15.0° power 70% from [34, 163]:
  path: [70, 154] [107, 146] [143, 140] [180, 135] [216, 131] [253, 128]
  no impact within the first 0.6 s (36 ticks); the shot flies on from the last point
  closest to W2 (at [500, 163]): 249 px, at [253, 128]
```

## preview

```
preview wand 1 at 14.0° power 90% from [34, 163]:
  path: [81, 152] [128, 142] [175, 134] [223, 127] [270, 121] [317, 116]
  no impact within the first 0.6 s (36 ticks); the shot flies on from the last point
  closest to W2 (at [500, 163]): 188 px, at [317, 116]
```

## act seat 1 turn 2

plan: `{"steps":[{"cast":{"aim_deg":14.0,"overcast":false,"power":0.8,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 2: plan accepted (1 steps) ==
your steps:
  1. cast ok (ended at [34, 163])
what happened since:
  T2 W1 cast wand 1 at 14.0° power 80%
  T2 W1 is now Burning
  T2 W1 took 4 Burn
  T2 impact [332, 122] on Wood
  T2 chaos resolves
  T2 wind now -0.14
  T3 W2 to act
  T3 W2 cast wand 1 at 167.6° power 84%
  T3 W2 is now Burning
  T3 W2 took 3 Burn
  T3 impact [350, 138] on Ember
  T3 chaos resolves
  T3 W1 took 10 Burn
  T4 W1 to act
hp: W1 120 -> 106, W2 120 -> 117
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## observe seat 1 (turn 4)

```
== seat 1 observation, turn 4 round 2: YOUR TURN ==
{"v":1,"turn":4,"round":2,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.14,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[34,163],"hp":106,"mana":100,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Dirt","walk_room":{"left":18,"right":15}},{"id":"W2","team":"B","pos":[500,163],"hp":117,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":100},"status":["Burning"],"standing_on":"Dirt","rel":{"dx":466,"up":0,"dist":466,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Metal","at":[222,163]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[392,220,459,239],"cells":178,"near":"W2, 70 px"},{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 63 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 179 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 199 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"}],"events":["T2 W1 took 4 Burn","T2 impact [332, 122] on Wood","T2 chaos resolves","T2 wind now -0.14","T3 W2 to act","T3 W2 cast wand 1 at 167.6° power 84%","T3 W2 is now Burning","T3 W2 took 3 Burn","T3 impact [350, 138] on Ember","T3 chaos resolves","T3 W1 took 10 Burn","T4 W1 to act"]}

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 0°):
    artificers-cli match preview target/playtest/dogfood-1 --wand 1 --aim 20 --power 0.7
    artificers-cli match act target/playtest/dogfood-1 --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## act seat 1 turn 4

plan: `{"steps":[{"move_to":{"max_ticks":900,"x":256,"y":136}},{"cast":{"aim_deg":20.0,"overcast":false,"power":0.9,"retreat":"flee","wand":3}}]}`

```
== seat 1 turn 4: plan accepted (2 steps) ==
your steps:
  1. move_to FAILED: blocked: no way forward and no hover fuel (ended at [228, 265])
  2. cast ok (ended at [228, 265])
what happened since:
  T4 W1 is now Wet
  T4 W1 cast wand 3 at 20.0° power 90%
  T4 impact [232, 265] on Stone
  T4 explosion r12 at [231, 265]
  T4 W1 took 15 Blast
  T4 impact [225, 251] on Metal
  T4 explosion r4 at [233, 258]
  T4 chaos resolves
  T4 wind now -0.32
  T4 W2 took 10 Burn
  T5 W2 to act
  T5 W2 cast wand 3 at 150.6° power 96%
  T5 impact [377, 195] on Ash
  T5 explosion r12 at [378, 194]
  T5 impact [399, 11] on Stone
  T5 chaos resolves
  T6 W1 to act
hp: W1 106 -> 91, W2 117 -> 107
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## observe seat 1 (turn 6)

```
== seat 1 observation, turn 6 round 3: YOUR TURN ==
{"v":1,"turn":6,"round":3,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.32,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[235,264],"hp":91,"mana":60,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Brimstone","walk_room":{"left":64,"right":0},"near":["Water 0 px here","Oil 24 px up-left"]},{"id":"W2","team":"B","pos":[500,163],"hp":107,"mana":35,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Dirt","rel":{"dx":265,"up":101,"dist":283,"bearing_deg":21},"los":{"clear":false,"blocked_by":"Stone","at":[243,261]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":2,"ready":false,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 207 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 196 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 199 px"},{"mat":"Acid","bbox":[424,108,431,119],"cells":44,"near":"W2, 81 px"}],"skyline":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"events":["T4 W1 is now Wet","T4 W1 cast wand 3 at 20.0° power 90%","T4 impact [232, 265] on Stone","T4 explosion r12 at [231, 265]","T4 W1 took 15 Blast","T4 impact [225, 251] on Metal","T4 explosion r4 at [233, 258]","T4 chaos resolves","T4 wind now -0.32","T4 W2 took 10 Burn","T5 W2 to act","T5 W2 cast wand 3 at 150.6° power 96%","T5 impact [377, 195] on Ash","T5 explosion r12 at [378, 194]","T5 impact [399, 11] on Stone","T5 chaos resolves","T6 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone ,=Ash .=Air 1=W1 2=W2 :=Sand B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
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
  ........wwwwwwwwwwwwwww..................##...........##........
  ........##...........##....##......##....##...........##........
  ...........................##......##...........................
  ..........................mmmmmmmmmmmm..........................
  #..........................mm######mm..........................#
  #..........................mm######mm.........................2#
  ddddddd....................mm######mm....................ddddddd
  #######....................mm######mm....................#######
  #######....................mm######mm....................#######
  #######....................mm######mm...........y,.......#######
  #######.......#####........mm######mm........#:yy#.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  #######.......#####........mm######mm........#####.......#######
  ######ooooooooo###oooooooooom######om........####~~~~~~~~~######
  ######ooooooooo###oooooooooom######o~~o~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~#####~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~~####~~~~~~~~~~~###yy~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~yy1~####~~~~~~~~~~~###yyy~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [187,232], row 0 is the top. Legend: #=Stone .=Air 1=W1 :=Sand B=Bedrock m=Metal o=Oil y=Brimstone ~=Water
  .................mmm..#########################.
  .................mmm..########################oo
  oooooooooooooooooomm..########################oo
  oooooooooooooooooomm..########################oo
  oooooooooooooooooomm..########################oo
  oooooooooooooooooomm..########################~~
  oooooooooooooooooomm..########################~~
  ~~~~~~~~~~~~~~~~~~mm..########################~~
  ~~~~~~~~~~~~~~~~~~mm..########################~~
  ~~~~~~~~~~~~~~~~~~mm..########################~~
  ~~~~~~~~~~~~~~~~~~mm..########################~~
  ~~~~~~~~~~~~~~~~~~~m..~.#~####################~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~###################~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~##################~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~##################~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~##################~~
  ~~~~~~~~~~~~~~~~~~~~~~~~1~~~~#################~~
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~##################~~
  ~~~~~~~~~~~~~~~~y~~~~~~~~~~~##################~~
  ~~~~~~~~~~~~~~~yy:yyyyyyyy::##################~~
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
  example (illustrative, not advice: W2 is at bearing 21°):
    artificers-cli match preview target/playtest/dogfood-1 --wand 1 --aim 41 --power 0.7
    artificers-cli match act target/playtest/dogfood-1 --plan '{"steps":[{"cast":{"wand":1,"aim_deg":41,"power":0.7,"retreat":"flee"}}]}'
```

## act seat 1 turn 6

plan: `{"steps":[{"hover":{"dir":"left","ticks":25}},{"hover":{"ticks":70}},"end_turn"]}`

```
== seat 1 turn 6: plan accepted (3 steps) ==
your steps:
  1. hover ok (ended at [230, 261])
  2. hover ok (ended at [230, 261])
  3. end_turn ok (ended at [230, 261])
what happened since:
  T6 wind now -0.09
  T6 W2 took 10 Burn
  T7 W2 to act
  T7 W2 cast wand 2 at 154.5° power 88%
  T7 impact [458, 220] on Stone
  T7 chaos resolves
  T8 W1 to act
hp: W1 91 -> 91, W2 107 -> 97
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 8

plan: `{"steps":[{"walk":{"dir":"left","px":30}},{"hover":{"ticks":90}},"end_turn"]}`

```
== seat 1 turn 8: plan accepted (3 steps) ==
your steps:
  1. walk ok (ended at [200, 265])
  2. hover ok (ended at [198, 134])
  3. end_turn ok (ended at [198, 134])
what happened since:
  T8 W1 is now Oiled
  T8 wind now +0.05
  T9 W2 to act
  T9 W2 cast wand 1 at 181.0° power 41%
  T9 W2 is now Burning
  T9 impact [289, 224] on Metal
  T9 chaos resolves
  T10 W1 to act
hp: W1 91 -> 91, W2 97 -> 97
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 10

plan: `{"steps":[{"move_to":{"max_ticks":900,"x":256,"y":136}},"end_turn"]}`

```
== seat 1 turn 10: plan accepted (2 steps) ==
your steps:
  1. move_to FAILED: blocked: no way forward and no hover fuel (ended at [218, 157])
  2. end_turn ok (ended at [218, 157])
what happened since:
  T10 W1 is now Oiled
  T10 wind now +0.10
  T10 W2 took 10 Burn
  T11 W2 to act
  T11 W2 cast wand 1 at 180.0° power 39%
  T11 W2 is now Burning
  T11 W2 took 4 Burn
  T11 impact [289, 227] on Metal
  T11 chaos resolves
  T12 W1 to act
hp: W1 91 -> 91 now at [218, 262]; W2 97 -> 83 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 12

plan: `{"steps":[{"move_to":{"max_ticks":1100,"x":34,"y":161}},"end_turn"]}`

```
== seat 1 turn 12: plan accepted (2 steps) ==
your steps:
  1. move_to FAILED: blocked: no way forward and no hover fuel (ended at [58, 265])
  2. end_turn ok (ended at [58, 265])
what happened since:
  T12 W1 is now Oiled
  T12 wind now -0.07
  T12 W2 took 10 Burn
  T13 W2 to act
  T13 W2 cast wand 2 at 139.7° power 100%
  T13 impact [279, 235] on Stone
  T13 chaos resolves
  T14 W1 to act
hp: W1 91 -> 91 now at [58, 265]; W2 83 -> 73 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 14

plan: `{"steps":[{"walk":{"dir":"right","px":16}},{"hover":{"ticks":80}},{"hover":{"dir":"left","ticks":40}},{"wait":{"ticks":40}},"end_turn"]}`

```
== seat 1 turn 14: plan accepted (5 steps) ==
your steps:
  1. walk ok (ended at [74, 265])
  2. hover ok (ended at [74, 157])
  3. hover FAILED: hover gauge empty after 38 ticks (ended at [43, 110])
  4. wait ok (ended at [9, 147])
  5. end_turn ok (ended at [9, 147])
what happened since:
  T14 W1 is now Oiled
  T14 wind now -0.22
  T14 W2 took 10 Burn
  T15 W2 to act
  T15 W2 cast wand 2 at 135.3° power 93%
  T15 impact [330, 270] on Ash
  T15 chaos resolves
  T15 sudden death begins (round 8)
  T16 W1 to act
hp: W1 91 -> 91 now at [9, 147]; W2 73 -> 63 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 16

plan: `{"steps":["end_turn"]}`

```
== seat 1 turn 16: plan accepted (1 steps) ==
your steps:
  1. end_turn ok (ended at [9, 147])
what happened since:
  T16 wind now -0.35
  T17 W2 to act
  T17 W2 cast wand 2 at 137.4° power 89%
  T17 impact [331, 269] on Ash
  T17 chaos resolves
  T18 W1 to act
hp: W1 91 -> 91 now at [9, 147]; W2 63 -> 63 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 18

plan: `{"steps":["end_turn"]}`

```
== seat 1 turn 18: plan accepted (1 steps) ==
your steps:
  1. end_turn ok (ended at [9, 147])
what happened since:
  T18 wind now -0.56
  T19 W2 to act
  T19 W2 cast wand 2 at 135.3° power 83%
  T19 impact [458, 214] on Stone
  T19 chaos resolves
  T20 W1 to act
hp: W1 91 -> 91 now at [9, 147]; W2 63 -> 63 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 20

plan: `{"steps":["end_turn"]}`

```
== seat 1 turn 20: plan accepted (1 steps) ==
your steps:
  1. end_turn ok (ended at [9, 147])
what happened since:
  T20 wind now -0.47
  T21 W2 to act
  T21 W2 cast wand 2 at 139.0° power 97%
  T21 impact [366, 243] on Stone
  T21 chaos resolves
  T22 W1 to act
hp: W1 91 -> 91 now at [9, 147]; W2 63 -> 63 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 22

plan: `{"steps":["end_turn"]}`

```
== seat 1 turn 22: plan accepted (1 steps) ==
your steps:
  1. end_turn ok (ended at [9, 147])
what happened since:
  T22 wind now -0.52
  T23 W2 to act
  T23 W2 cast wand 1 at 167.5° power 78%
  T23 W2 is now Burning
  T23 impact [293, 134] on Stone
  T23 chaos resolves
  T24 W1 to act
hp: W1 91 -> 91 now at [9, 147]; W2 63 -> 63 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 24

plan: `{"steps":["end_turn"]}`

```
== seat 1 turn 24: plan accepted (1 steps) ==
your steps:
  1. end_turn ok (ended at [9, 147])
what happened since:
  T24 wind now -0.32
  T24 W2 took 10 Burn
  T25 W2 to act
  T25 W2 cast wand 1 at 159.1° power 75%
  T25 W2 took 1 Burn
  T25 impact [361, 119] on Stone
  T25 chaos resolves
  T26 W1 to act
hp: W1 91 -> 91 now at [9, 147]; W2 63 -> 52 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 26

plan: `{"steps":["end_turn"]}`

```
== seat 1 turn 26: plan accepted (1 steps) ==
your steps:
  1. end_turn ok (ended at [9, 147])
what happened since:
  T26 wind now -0.47
  T26 W2 took 10 Burn
  T27 W2 to act
  T27 W2 cast wand 1 at 164.8° power 82%
  T27 impact [339, 129] on Stone
  T27 chaos resolves
  T28 W1 to act
  T28 explosion r4 at [384, 202]
hp: W1 91 -> 91 now at [9, 147]; W2 52 -> 42 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## observe seat 1 (turn 28)

```
== seat 1 observation, turn 28 round 14: YOUR TURN ==
{"v":1,"turn":28,"round":14,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.47,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[9,147],"hp":91,"mana":100,"hover":100,"grounded":true,"standing_on":"Stone","walk_room":{"left":0,"right":2}},{"id":"W2","team":"B","pos":[500,163],"hp":42,"mana":78,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Dirt","rel":{"dx":491,"up":-16,"dist":491,"bearing_deg":358},"los":{"clear":false,"blocked_by":"Metal","at":[222,153]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Lava","bbox":[144,204,243,271],"cells":5722,"near":"W1, 146 px"},{"mat":"Lava","bbox":[280,204,367,271],"cells":5476,"near":"W2, 139 px"},{"mat":"Lava","bbox":[52,204,119,271],"cells":4224,"near":"W1, 71 px"},{"mat":"Lava","bbox":[392,204,459,271],"cells":4224,"near":"W2, 57 px"},{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 76 px"}],"events":["T26 wind now -0.47","T26 W2 took 10 Burn","T27 W2 to act","T27 W2 cast wand 1 at 164.8° power 82%","T27 impact [339, 129] on Stone","T27 chaos resolves","T28 W1 to act","T28 explosion r4 at [384, 202]"]}

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  example (illustrative, not advice: W2 is at bearing 358°):
    artificers-cli match preview target/playtest/dogfood-1 --wand 1 --aim 378 --power 0.7
    artificers-cli match act target/playtest/dogfood-1 --plan '{"steps":[{"cast":{"wand":1,"aim_deg":378,"power":0.7,"retreat":"flee"}}]}'
```

## act seat 1 turn 28

plan: `{"steps":["end_turn"]}`

```
== seat 1 turn 28: plan accepted (1 steps) ==
your steps:
  1. end_turn ok (ended at [9, 147])
what happened since:
  T28 wind now -0.32
  T28 W2 took 10 Burn
  T29 W2 to act
  T29 W2 cast wand 1 at 160.6° power 71%
  T29 W2 is now Burning
  T29 W2 took 1 Burn
  T29 impact [336, 119] on Metal
  T29 chaos resolves
  T30 W1 to act
hp: W1 91 -> 91 now at [9, 147]; W2 42 -> 31 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 30

plan: `{"steps":["end_turn"]}`

```
== seat 1 turn 30: plan accepted (1 steps) ==
your steps:
  1. end_turn ok (ended at [9, 147])
what happened since:
  T30 wind now -0.29
  T30 W2 took 10 Burn
  T31 W2 to act
  T31 W2 cast wand 3 at 143.1° power 100%
  T31 impact [327, 246] on Stone
  T31 explosion r12 at [328, 245]
  T31 impact [326, 73] on Wood
  T31 chaos resolves
  T31 explosion r4 at [318, 192]
  T31 explosion r4 at [334, 192]
  T31 explosion r4 at [330, 191]
  T31 explosion r4 at [321, 192]
  T31 explosion r4 at [324, 193]
  T31 explosion r4 at [331, 183]
  T31 explosion r4 at [327, 193]
  T32 W1 to act
hp: W1 91 -> 91 now at [9, 147]; W2 31 -> 21 now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## act seat 1 turn 32

plan: `{"steps":["end_turn"]}`

```
== seat 1 turn 32: plan accepted (1 steps) ==
your steps:
  1. end_turn ok (ended at [9, 147])
what happened since:
  T32 wind now -0.43
  T32 W2 took 10 Burn
  T33 W2 to act
  T33 W2 cast wand 2 at 136.8° power 92%
  T33 impact [279, 253] on Stone
  T33 chaos resolves
  T34 W1 to act
  T34 W2 is now Burning
  T34 W2 took 30 Burn
hp: W1 91 -> 91 now at [9, 147]; W2 21 -> 0 (down) now at [500, 163]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe target/playtest/dogfood-1
```

## observe seat 1 (turn 34)

```
== seat 1 observation, turn 34 round 17: YOUR TURN ==
{"v":1,"turn":34,"round":17,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.43,"gravity":1.0,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":true},"wizards":[{"id":"W1","team":"A","you":true,"pos":[9,147],"hp":91,"mana":100,"hover":100,"grounded":true,"standing_on":"Stone","walk_room":{"left":0,"right":0},"below":"Lava, 9 px down","near":["Lava 16 px below"]},{"id":"W2","team":"B","pos":[500,163],"hp":0,"mana":40,"hover":100,"knocked_out":true,"grounded":true,"stains":{"Burning":100},"status":["Burning"],"standing_on":"Dirt","rel":{"dx":491,"up":-16,"dist":491,"bearing_deg":358},"los":{"clear":false,"blocked_by":"Metal","at":[222,153]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":5.0,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":5.5,"gravity_pct":150,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Lava","bbox":[8,160,243,271],"cells":17521,"near":"W1, 13 px"},{"mat":"Lava","bbox":[280,160,503,271],"cells":16904,"near":"W2 is in it"},{"mat":"Acid","bbox":[80,108,87,119],"cells":44,"near":"W1, 76 px"},{"mat":"Acid","bbox":[188,60,199,71],"cells":44,"near":"W1, 194 px"},{"mat":"Acid","bbox":[312,60,323,71],"cells":44,"near":"W2, 199 px"}],"events":["T32 wind now -0.43","T32 W2 took 10 Burn","T33 W2 to act","T33 W2 cast wand 2 at 136.8° power 92%","T33 impact [279, 253] on Stone","T33 chaos resolves","T34 W1 to act","T34 W2 is now Burning","T34 W2 took 30 Burn"]}

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 5 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 5.5 px/tick, gravity 150%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  (not your turn: wait for the other seat)
```

## act seat 1 turn 34

plan: `{"steps":["end_turn"]}`

```
== seat 1 turn 34: plan accepted (1 steps) ==
your steps:
  1. end_turn ok (ended at [9, 147])
what happened since:
  T34 W2 knocked out at [500, 163]
  T34 match over: team A wins
hp: W1 91 -> 91 now at [9, 147]; W2 0 -> 0 (down) now at [500, 163]
MATCH OVER: team A wins (seat 1 llm). Report your findings (see docs/playtest/llm-playtest.md).
```

