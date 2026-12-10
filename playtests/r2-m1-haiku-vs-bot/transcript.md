# Match transcript

map `drowned_apothecary`, seed 11, seats ["llm", "bot:tactical"], books [None, None], hp 120, sim_version 8

## new

```
created match in playtests/r2-m1-haiku-vs-bot
match drowned_apothecary seed 11 | turn 2 round 1 | wind -0.19 | tick 450
  W1 seat 1 (llm) team A: hp 108/120 at [109, 121]
  W2 seat 2 (bot:tactical) team B: hp 120/120 at [413, 121]
  plans accepted [0, 0], rejected [0, 0] (per seat); invariant violations 0; errors 0
NEXT: seat 1 (W1, llm) to act. Run: sp match observe playtests/r2-m1-haiku-vs-bot
New to the game? Run: sp match rules
```

## observe seat 1 (turn 2)

```
== seat 1 observation, turn 2 round 1: YOUR TURN ==
{"v":2,"turn":2,"round":1,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.19,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[109,121],"hp":108,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","walk_room":{"left":10,"right":35},"below":"Oil, 107 px down","near":["Wood 8 px below","Acid 16 px left"]},{"id":"W2","team":"B","pos":[413,121],"hp":120,"mana":78,"hover":62,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":304,"up":0,"dist":304,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Stone","at":[148,121]},"near":["Acid 6 px right","Wood 8 px below"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 14 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 85 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 95 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 3 px"}],"skyline":[158,170,170,170,170,170,170,272,272,128,120,117,128,128,128,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T1 wind now -0.19","T1 W2 to act","T1 W2 cast wand 1 at 164.0° power 50%","T1 W2 stayed at [400, 121]","T1 impact [115, 116] on W1","T1 W1 took 12 Impact (direct hit, by seat 2)","T1 chaos resolves","T2 W1 to act","T1 settled (after retreat and chaos): W1 at [109, 121] hp 108; W2 at [413, 121] hp 120"]}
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
  .........waa.1....#oo......................oo#.....2aaw.........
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
local: 1 char = 2x2 px, top-left at [61,89], row 0 is the top. Legend: #=Stone .=Air 1=W1 C=Crystal a=Acid w=Wood
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww......................................
  ........ww....CC...........................#####
  ........ww..CCaCC..........................#####
  ........ww..Caaaa.......1..................#####
  ........ww..Caaaa..........................#####
  ........ww..Caaaa..........................#####
  .......wwwwwCCCCCwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  .......wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  .......wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  .......####.....................................
  .......####.....................................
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
  example (illustrative, not advice: W2 is at bearing 0°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot --wand 1 --aim 20 --power 0.7
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 3 at 45.0° power 80% from [109, 121]:
  path: [135, 100] [160, 88] [186, 84] [211, 88] [236, 101] [261, 122] [286, 152] [311, 190] [335, 237] [350, 271]
  impact after 58 ticks at [350, 271] on Bedrock
  closest to W2 (at [413, 121]): 122 px, at [307, 183]
```

## preview

```
preview wand 3 at 50.0° power 90% from [109, 121]:
  path: [135, 95] [154, 82]
  impact after 11 ticks at [154, 82] on Wood
  closest to W2 (at [413, 121]): 261 px, at [154, 82]
```

## preview

```
preview wand 3 at 40.0° power 60% from [109, 121]:
  path: [130, 108] [151, 104] [171, 108] [192, 121] [212, 142] [232, 172] [233, 174]
  impact after 37 ticks at [233, 174] on Metal
  closest to W2 (at [413, 121]): 187 px, at [233, 174]
```

## preview

```
preview wand 3 at 40.0° power 70% from [109, 121]:
  path: [133, 105] [158, 98] [182, 100] [206, 109] [229, 127] [253, 154] [267, 174]
  impact after 40 ticks at [267, 174] on Metal
  closest to W2 (at [413, 121]): 155 px, at [267, 174]
```

## preview

```
preview wand 3 at 40.0° power 100% from [109, 121]:
  path: [144, 97] [178, 82]
  impact after 12 ticks at [178, 82] on Wood
  closest to W2 (at [413, 121]): 238 px, at [178, 82]
```

## preview

```
preview wand 3 at 45.0° power 60% from [109, 121]:
  path: [128, 107] [147, 101] [166, 103] [185, 114] [204, 133] [222, 161] [225, 168]
  impact after 38 ticks at [225, 168] on Wood
  closest to W2 (at [413, 121]): 193 px, at [225, 167]
```

## preview

```
preview wand 3 at 45.0° power 70% from [109, 121]:
  path: [131, 103] [154, 94] [176, 93] [198, 101] [220, 117] [242, 142] [262, 174]
  impact after 42 ticks at [262, 174] on Metal
  closest to W2 (at [413, 121]): 160 px, at [260, 169]
```

## preview

```
preview wand 3 at 45.0° power 100% from [109, 121]:
  path: [141, 94] [160, 82]
  impact after 10 ticks at [160, 82] on Wood
  closest to W2 (at [413, 121]): 255 px, at [160, 82]
```

## preview

```
preview wand 3 at 55.0° power 60% from [109, 121]:
  path: [125, 104] [140, 95] [155, 94] [171, 102] [186, 118] [201, 143] [215, 176] [230, 218] [231, 224]
  impact after 49 ticks at [231, 224] on Metal
  closest to W2 (at [413, 121]): 204 px, at [218, 182]
```

## preview

```
preview wand 3 at 55.0° power 70% from [109, 121]:
  path: [127, 100] [145, 87] [163, 83] [181, 87] [199, 99] [216, 120] [234, 150] [245, 174]
  impact after 47 ticks at [245, 174] on Metal
  closest to W2 (at [413, 121]): 176 px, at [245, 174]
```

## preview

```
preview wand 3 at 55.0° power 100% from [109, 121]:
  path: [135, 89] [143, 81]
  impact after 8 ticks at [143, 81] on Wood
  closest to W2 (at [413, 121]): 272 px, at [143, 81]
```

## preview

```
preview wand 3 at 35.0° power 74% from [109, 121]:
  path: [137, 107] [164, 101] [191, 103] [218, 114] [245, 133] [272, 161] [281, 173]
  impact after 39 ticks at [281, 173] on Wood
  closest to W2 (at [413, 121]): 141 px, at [281, 172]
```

## preview

```
preview wand 3 at 35.0° power 76% from [109, 121]:
  path: [137, 106] [165, 100] [193, 102] [221, 112] [249, 131] [277, 158] [285, 168]
  impact after 38 ticks at [285, 168] on Wood
  closest to W2 (at [413, 121]): 136 px, at [285, 168]
```

## preview

```
preview wand 3 at 35.0° power 78% from [109, 121]:
  path: [138, 106] [167, 99] [196, 100] [224, 110] [253, 128] [281, 155] [309, 190] [337, 234] [358, 271]
  impact after 53 ticks at [358, 271] on Bedrock
  closest to W2 (at [413, 121]): 124 px, at [309, 190]
```

## preview

```
preview wand 3 at 45.0° power 74% from [109, 121]:
  path: [133, 102] [156, 92] [180, 90] [203, 96] [226, 111] [250, 134] [272, 166] [277, 174]
  impact after 44 ticks at [277, 174] on Metal
  closest to W2 (at [413, 121]): 145 px, at [277, 174]
```

## preview

```
preview wand 3 at 45.0° power 76% from [109, 121]:
  path: [133, 101] [158, 90] [182, 88] [206, 93] [230, 108] [253, 130] [277, 161] [281, 168]
  impact after 44 ticks at [281, 168] on Wood
  closest to W2 (at [413, 121]): 139 px, at [281, 167]
```

## preview

```
preview wand 3 at 45.0° power 78% from [109, 121]:
  path: [134, 101] [159, 89] [184, 86] [208, 91] [233, 104] [257, 126] [281, 157] [305, 196] [329, 243] [341, 271]
  impact after 58 ticks at [341, 271] on Bedrock
  closest to W2 (at [413, 121]): 131 px, at [293, 175]
```

## preview

```
preview wand 1 at 20.0° power 100% from [109, 121]:
  path: [160, 103] [210, 87] [261, 72] [312, 58] [361, 46]
  impact after 30 ticks at [361, 46] on Wood
  closest to W2 (at [413, 121]): 91 px, at [361, 46]
```

## preview

```
preview wand 1 at 35.0° power 100% from [109, 121]:
  path: [153, 91] [167, 82]
  impact after 8 ticks at [167, 82] on Wood
  closest to W2 (at [413, 121]): 249 px, at [167, 82]
```

## preview

```
preview wand 1 at 55.0° power 100% from [109, 121]:
  path: [140, 78] [147, 66]
  impact after 8 ticks at [147, 66] on Wood
  closest to W2 (at [413, 121]): 271 px, at [147, 66]
```

## preview

```
preview wand 2 at 10.0° power 100% from [109, 121]:
  path: [147, 118] [115, 121] [113, 121]
  impact after 13 ticks at [113, 121] on wizard W1
  closest to W2 (at [413, 121]): 266 px, at [147, 118]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [109, 94])
preview wand 1 at -4.0° power 100% from [109, 94]:
  path: [163, 99] [217, 104] [271, 111] [324, 120] [317, 128] [263, 139] [209, 151] [155, 164] [102, 179] [54, 193]
  impact after 60 ticks at [54, 193] on Stone
  closest to W2 (at [413, 121]): 69 px, at [344, 123]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [109, 94])
preview wand 1 at 356.0° power 100% from [109, 94]:
  path: [163, 99] [217, 104] [271, 111] [324, 120] [317, 128] [263, 139] [209, 151] [155, 164] [102, 179] [54, 193]
  impact after 60 ticks at [54, 193] on Stone
  closest to W2 (at [413, 121]): 69 px, at [344, 123]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [109, 94])
preview wand 1 at 0.0° power 100% from [109, 94]:
  path: [163, 95] [217, 97] [271, 100] [325, 105] [379, 110] [408, 114]
  impact after 34 ticks at [408, 114] on wizard W2
  closest to W2 (at [413, 121]): 8 px, at [408, 114]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [109, 94])
preview wand 1 at 2.0° power 100% from [109, 94]:
  path: [163, 93] [217, 93] [271, 95] [325, 97] [379, 101] [431, 106]
  impact after 36 ticks at [431, 106] on Wood
  closest to W2 (at [413, 121]): 16 px, at [415, 105]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [109, 94])
preview wand 1 at 4.0° power 100% from [109, 94]:
  path: [163, 91] [217, 89] [271, 89] [324, 90] [378, 92] [431, 95]
  impact after 36 ticks at [431, 95] on Wood
  closest to W2 (at [413, 121]): 27 px, at [414, 94]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [109, 94])
preview wand 1 at 6.0° power 100% from [109, 94]:
  path: [163, 89] [216, 86] [270, 83] [324, 82] [377, 82] [431, 84] [431, 84]
  impact after 37 ticks at [431, 84] on Wood
  closest to W2 (at [413, 121]): 38 px, at [413, 83]
```

## act seat 1 turn 2

plan: `{"steps":[{"hover":{"ticks":20}},{"cast":{"aim_deg":0.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 2: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [109, 94], moved [+0, -27])
  2. cast ok (ended at [109, 94], moved [+0, +0])
after your turn: W1 at [109, 121] hp 108; W2 at [413, 121] hp 108
what happened since:
  T2 W1 cast wand 1 at 0.0° power 100%
  T2 W1 moved [109, 121] -> [109, 92] in its action
  T2 impact [409, 114] on W2
  T2 W2 took 12 Impact (direct hit, by seat 1)
  T2 chaos resolves
  T2 wind now -0.12
  T3 W2 to act
  T2 settled (after retreat and chaos): W1 at [109, 121] hp 108; W2 at [413, 121] hp 108
  T3 W2 cast wand 1 at 164.0° power 50%
  T3 W2 stayed at [413, 121]
  T3 impact [112, 120] on W1
  T3 W1 took 12 Impact (direct hit, by seat 2)
  T3 chaos resolves
  T4 W1 to act
  T3 settled (after retreat and chaos): W1 at [107, 121] hp 96; W2 at [413, 121] hp 108
hp: W1 108 -> 96 now at [107, 121]; W2 120 -> 108 now at [413, 121]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot
```

## observe seat 1 (turn 4)

```
== seat 1 observation, turn 4 round 2: YOUR TURN ==
{"v":2,"turn":4,"round":2,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.12,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[107,121],"hp":96,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","walk_room":{"left":8,"right":37},"below":"Oil, 107 px down","near":["Wood 8 px below","Acid 14 px left"]},{"id":"W2","team":"B","pos":[413,121],"hp":108,"mana":78,"hover":62,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":306,"up":0,"dist":306,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Stone","at":[148,121]},"near":["Acid 6 px right","Wood 8 px below"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 12 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 87 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 95 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 3 px"}],"skyline":[158,170,170,170,170,170,170,272,272,128,120,117,128,128,128,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T2 W1 cast wand 1 at 0.0° power 100%","T2 W1 moved [109, 121] -> [109, 92] in its action","T2 impact [409, 114] on W2","T2 W2 took 12 Impact (direct hit, by seat 1)","T2 chaos resolves","T2 wind now -0.12","T3 W2 to act","T2 settled (after retreat and chaos): W1 at [109, 121] hp 108; W2 at [413, 121] hp 108","T3 W2 cast wand 1 at 164.0° power 50%","T3 W2 stayed at [413, 121]","T3 impact [112, 120] on W1","T3 W1 took 12 Impact (direct hit, by seat 2)","T3 chaos resolves","T4 W1 to act","T3 settled (after retreat and chaos): W1 at [107, 121] hp 96; W2 at [413, 121] hp 108"]}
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
  .........waa.1....#oo......................oo#.....2aaw.........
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
local: 1 char = 2x2 px, top-left at [59,89], row 0 is the top. Legend: #=Stone .=Air 1=W1 C=Crystal a=Acid w=Wood
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww....CC...........................####
  .........ww..CCaCC..........................####
  .........ww..Caaaa......1...................####
  .........ww..Caaaa..........................####
  .........ww..Caaaa..........................####
  ........wwwwwCCCCCwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ........wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ........wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ........####....................................
  ........####....................................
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
  example (illustrative, not advice: W2 is at bearing 0°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot --wand 1 --aim 20 --power 0.7
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 4)

```
== seat 1 observation, turn 4 round 2: YOUR TURN ==
{"v":2,"turn":4,"round":2,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.12,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[107,121],"hp":96,"mana":100,"hover":100,"grounded":true,"standing_on":"Wood","walk_room":{"left":8,"right":37},"below":"Oil, 107 px down","near":["Wood 8 px below","Acid 14 px left"]},{"id":"W2","team":"B","pos":[413,121],"hp":108,"mana":78,"hover":62,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":306,"up":0,"dist":306,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Stone","at":[148,121]},"near":["Acid 6 px right","Wood 8 px below"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[84,116,95,127],"cells":44,"near":"W1, 12 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 87 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 95 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 3 px"}],"skyline":[158,170,170,170,170,170,170,272,272,128,120,117,128,128,128,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T2 W1 cast wand 1 at 0.0° power 100%","T2 W1 moved [109, 121] -> [109, 92] in its action","T2 impact [409, 114] on W2","T2 W2 took 12 Impact (direct hit, by seat 1)","T2 chaos resolves","T2 wind now -0.12","T3 W2 to act","T2 settled (after retreat and chaos): W1 at [109, 121] hp 108; W2 at [413, 121] hp 108","T3 W2 cast wand 1 at 164.0° power 50%","T3 W2 stayed at [413, 121]","T3 impact [112, 120] on W1","T3 W1 took 12 Impact (direct hit, by seat 2)","T3 chaos resolves","T4 W1 to act","T3 settled (after retreat and chaos): W1 at [107, 121] hp 96; W2 at [413, 121] hp 108"]}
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
  .........waa.1....#oo......................oo#.....2aaw.........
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
local: 1 char = 2x2 px, top-left at [59,89], row 0 is the top. Legend: #=Stone .=Air 1=W1 C=Crystal a=Acid w=Wood
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww.....................................
  .........ww....CC...........................####
  .........ww..CCaCC..........................####
  .........ww..Caaaa......1...................####
  .........ww..Caaaa..........................####
  .........ww..Caaaa..........................####
  ........wwwwwCCCCCwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ........wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ........wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ........####....................................
  ........####....................................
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
  example (illustrative, not advice: W2 is at bearing 0°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot --wand 1 --aim 20 --power 0.7
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [107, 95])
preview wand 1 at 0.0° power 100% from [107, 95]:
  path: [161, 96] [215, 98] [269, 101] [323, 106] [377, 111] [408, 115]
  impact after 34 ticks at [408, 115] on wizard W2
  closest to W2 (at [413, 121]): 7 px, at [408, 115]
```

## act seat 1 turn 4

plan: `{"steps":[{"hover":{"ticks":20}},{"cast":{"aim_deg":0.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 4: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [107, 95], moved [+0, -26])
  2. cast ok (ended at [107, 95], moved [+0, +0])
after your turn: W1 at [107, 121] hp 96; W2 at [413, 121] hp 96
what happened since:
  T4 W1 cast wand 1 at 0.0° power 100%
  T4 W1 moved [107, 121] -> [107, 93] in its action
  T4 impact [409, 115] on W2
  T4 W2 took 12 Impact (direct hit, by seat 1)
  T4 chaos resolves
  T4 wind now -0.03
  T5 W2 to act
  T4 settled (after retreat and chaos): W1 at [107, 121] hp 96; W2 at [413, 121] hp 96
  T5 W2 cast wand 1 at 164.0° power 50%
  T5 W2 stayed at [413, 121]
  T5 impact [110, 121] on W1
  T5 W1 took 12 Impact (direct hit, by seat 2)
  T5 chaos resolves
  T6 W1 to act
  T5 settled (after retreat and chaos): W1 at [106, 121] hp 84; W2 at [413, 121] hp 96
hp: W1 96 -> 84 now at [106, 121]; W2 108 -> 96 now at [413, 121]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot
```

## preview

```
preview wand 3 at 60.0° power 70% from [106, 121]:
  path: [122, 98] [138, 84] [143, 81]
  impact after 15 ticks at [143, 81] on Wood
  closest to W2 (at [413, 121]): 272 px, at [143, 81]
```

## preview

```
preview wand 3 at 60.0° power 80% from [106, 121]:
  path: [124, 94] [143, 76] [147, 74]
  impact after 14 ticks at [147, 74] on Wood
  closest to W2 (at [413, 121]): 270 px, at [147, 74]
```

## preview

```
preview wand 3 at 60.0° power 90% from [106, 121]:
  path: [127, 90] [147, 68] [147, 68]
  impact after 13 ticks at [147, 68] on Wood
  closest to W2 (at [413, 121]): 271 px, at [147, 68]
```

## preview

```
preview wand 3 at 70.0° power 70% from [106, 121]:
  path: [117, 96] [128, 79] [139, 71] [147, 70]
  impact after 23 ticks at [147, 70] on Wood
  closest to W2 (at [413, 121]): 270 px, at [147, 70]
```

## preview

```
preview wand 3 at 70.0° power 80% from [106, 121]:
  path: [118, 92] [131, 71] [143, 58] [147, 57]
  impact after 20 ticks at [147, 57] on Wood
  closest to W2 (at [413, 121]): 273 px, at [147, 57]
```

## preview

```
preview wand 3 at 70.0° power 90% from [106, 121]:
  path: [120, 87] [134, 62] [147, 46]
  impact after 18 ticks at [147, 46] on Wood
  closest to W2 (at [413, 121]): 276 px, at [146, 48]
```

## preview

```
preview wand 3 at 75.0° power 70% from [106, 121]:
  path: [114, 95] [123, 78] [131, 69] [139, 68] [147, 76] [147, 76]
  impact after 31 ticks at [147, 76] on Wood
  closest to W2 (at [413, 121]): 269 px, at [147, 76]
```

## preview

```
preview wand 3 at 75.0° power 80% from [106, 121]:
  path: [115, 91] [125, 69] [134, 55] [144, 51] [147, 51]
  impact after 27 ticks at [147, 51] on Wood
  closest to W2 (at [413, 121]): 275 px, at [147, 51]
```

## preview

```
preview wand 3 at 75.0° power 90% from [106, 121]:
  path: [117, 86] [127, 60] [138, 42] [147, 34]
  impact after 24 ticks at [147, 34] on Wood
  closest to W2 (at [413, 121]): 279 px, at [147, 34]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [106, 95])
preview wand 3 at 30.0° power 70% from [106, 95]:
  path: [134, 84] [151, 82]
  impact after 10 ticks at [151, 82] on Wood
  closest to W2 (at [413, 121]): 264 px, at [151, 82]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [106, 95])
preview wand 3 at 30.0° power 80% from [106, 95]:
  path: [138, 82] [143, 80]
  impact after 8 ticks at [143, 80] on Wood
  closest to W2 (at [413, 121]): 273 px, at [143, 80]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [106, 95])
preview wand 3 at 30.0° power 90% from [106, 95]:
  path: [142, 79] [143, 79]
  impact after 7 ticks at [143, 79] on Wood
  closest to W2 (at [413, 121]): 273 px, at [143, 79]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [106, 95])
preview wand 3 at 38.0° power 70% from [106, 95]:
  path: [131, 80] [147, 76]
  impact after 10 ticks at [147, 76] on Wood
  closest to W2 (at [413, 121]): 269 px, at [147, 76]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [106, 95])
preview wand 3 at 38.0° power 80% from [106, 95]:
  path: [135, 77] [147, 73]
  impact after 9 ticks at [147, 73] on Wood
  closest to W2 (at [413, 121]): 270 px, at [147, 73]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [106, 95])
preview wand 3 at 38.0° power 90% from [106, 95]:
  path: [138, 75] [147, 71]
  impact after 8 ticks at [147, 71] on Wood
  closest to W2 (at [413, 121]): 270 px, at [147, 71]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [106, 95])
preview wand 3 at 42.0° power 70% from [106, 95]:
  path: [130, 79] [147, 72]
  impact after 11 ticks at [147, 72] on Wood
  closest to W2 (at [413, 121]): 270 px, at [147, 72]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [106, 95])
preview wand 3 at 42.0° power 80% from [106, 95]:
  path: [133, 76] [147, 69]
  impact after 10 ticks at [147, 69] on Wood
  closest to W2 (at [413, 121]): 271 px, at [147, 69]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [106, 95])
preview wand 3 at 42.0° power 90% from [106, 95]:
  path: [137, 73] [147, 67]
  impact after 9 ticks at [147, 67] on Wood
  closest to W2 (at [413, 121]): 271 px, at [147, 67]
```

## act seat 1 turn 6

plan: `{"steps":[{"hover":{"ticks":20}},{"cast":{"aim_deg":0.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 6: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [106, 95], moved [+0, -26])
  2. cast ok (ended at [106, 95], moved [+0, +0])
after your turn: W1 at [106, 121] hp 84; W2 at [413, 121] hp 84
what happened since:
  T6 W1 cast wand 1 at 0.0° power 100%
  T6 W1 moved [106, 121] -> [106, 93] in its action
  T6 impact [409, 115] on W2
  T6 W2 took 12 Impact (direct hit, by seat 1)
  T6 chaos resolves
  T6 wind now +0.12
  T7 W2 to act
  T6 settled (after retreat and chaos): W1 at [106, 121] hp 84; W2 at [413, 121] hp 84
  T7 W2 cast wand 1 at 164.0° power 50%
  T7 W2 stayed at [413, 121]
  T7 impact [109, 121] on W1
  T7 W1 took 12 Impact (direct hit, by seat 2)
  T7 chaos resolves
  T8 W1 to act
  T7 settled (after retreat and chaos): W1 at [104, 121] hp 72; W2 at [413, 121] hp 84
hp: W1 84 -> 72 now at [104, 121]; W2 96 -> 84 now at [413, 121]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot
```

## act seat 1 turn 8

plan: `{"steps":[{"hover":{"ticks":20}},{"cast":{"aim_deg":0.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 8: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [104, 95], moved [+0, -26])
  2. cast ok (ended at [104, 95], moved [+0, +0])
after your turn: W1 at [104, 121] hp 72; W2 at [413, 121] hp 72
what happened since:
  T8 W1 cast wand 1 at 0.0° power 100%
  T8 W1 moved [104, 121] -> [104, 93] in its action
  T8 impact [409, 115] on W2
  T8 W2 took 12 Impact (direct hit, by seat 1)
  T8 chaos resolves
  T8 wind now +0.25
  T9 W2 to act
  T8 settled (after retreat and chaos): W1 at [104, 121] hp 72; W2 at [413, 121] hp 72
  T9 W2 cast wand 1 at 164.0° power 50%
  T9 W2 stayed at [413, 121]
  T9 impact [107, 121] on W1
  T9 W1 took 12 Impact (direct hit, by seat 2)
  T9 chaos resolves
  T10 W1 to act
  T9 settled (after retreat and chaos): W1 at [102, 121] hp 60; W2 at [413, 121] hp 72
hp: W1 72 -> 60 now at [102, 121]; W2 84 -> 72 now at [413, 121]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot
```

## act seat 1 turn 10

plan: `{"steps":[{"hover":{"ticks":20}},{"cast":{"aim_deg":0.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":1.0,"retreat":{"to":[104,92]},"wand":1}}]}`

```
== seat 1 turn 10: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [102, 95], moved [+0, -26])
  2. cast ok (ended at [102, 95], moved [+0, +0])
after your turn: W1 at [102, 121] hp 60; W2 at [413, 121] hp 60
what happened since:
  T10 W1 cast wand 1 at 0.0° power 100%
  T10 W1 moved [102, 121] -> [102, 93] in its action
  T10 impact [409, 116] on W2
  T10 W2 took 12 Impact (direct hit, by seat 1)
  T10 chaos resolves
  T10 wind now +0.46
  T11 W2 to act
  T10 settled (after retreat and chaos): W1 at [102, 121] hp 60; W2 at [413, 121] hp 60
  T11 W2 cast wand 1 at 172.0° power 80%
  T11 W2 stayed at [413, 121]
  T11 impact [79, 113] on Wood
  T11 chaos resolves
  T11 W1 is now Burning
  T11 W1 took 3 Burn (touching Fire)
  T11 W1 took 10 Burn (Burning status)
  T12 W1 to act
  T11 settled (after retreat and chaos): W1 at [102, 121] hp 47; W2 at [413, 121] hp 60
  T12 W1 took 12 Burn (touching Fire)
hp: W1 60 -> 35 now at [102, 121]; W2 72 -> 60 now at [413, 121]
NEXT: seat 1 (W1, llm) to act. Run: sp match observe /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot
```

## observe seat 1 (turn 12)

```
== seat 1 observation, turn 12 round 6: YOUR TURN ==
{"v":2,"turn":12,"round":6,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.46,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[102,121],"hp":35,"mana":100,"hover":100,"grounded":true,"stains":{"Burning":100},"status":["Burning"],"standing_on":"Wood","walk_room":{"left":3,"right":42},"below":"Oil, 107 px down","near":["Fire 4 px left","Smoke 5 px down-left","Wood 8 px below","Acid 10 px left"]},{"id":"W2","team":"B","pos":[413,121],"hp":60,"mana":78,"hover":62,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":311,"up":0,"dist":311,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Stone","at":[148,121]},"near":["Acid 6 px right","Wood 8 px below"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Ember","bbox":[72,120,87,175],"cells":73,"near":"W1, 15 px"},{"mat":"Fire","bbox":[56,224,99,235],"cells":49,"near":"W1, 103 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 92 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 95 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 3 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":41,"near":"W1, 7 px"},{"mat":"Fire","bbox":[72,64,83,91],"cells":37,"near":"W1, 35 px"},{"mat":"Ember","bbox":[76,92,83,115],"cells":9,"near":"W1, 19 px"},{"mat":"Fire","bbox":[96,120,103,127],"cells":8,"near":"W1 is in it"},{"mat":"Ember","bbox":[72,196,79,207],"cells":4,"near":"W1, 78 px"}],"skyline":[158,170,170,170,170,170,170,272,272,95,93,117,128,128,128,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T10 W1 cast wand 1 at 0.0° power 100%","T10 W1 moved [102, 121] -> [102, 93] in its action","T10 impact [409, 116] on W2","T10 W2 took 12 Impact (direct hit, by seat 1)","T10 chaos resolves","T10 wind now +0.46","T11 W2 to act","T10 settled (after retreat and chaos): W1 at [102, 121] hp 60; W2 at [413, 121] hp 60","T11 W2 cast wand 1 at 172.0° power 80%","T11 W2 stayed at [413, 121]","T11 impact [79, 113] on Wood","T11 chaos resolves","T11 W1 is now Burning","T11 W1 took 3 Burn (touching Fire)","T11 W1 took 10 Burn (Burning status)","T12 W1 to act","T11 settled (after retreat and chaos): W1 at [102, 121] hp 47; W2 at [413, 121] hp 60","T12 W1 took 12 Burn (touching Fire)"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  #########w########w##########################w########w#########
  .........w.ss.....w..........................w........w.........
  ........sw...s....w..........................w........w.........
  .........w........w..........................w........w.........
  .........ws.......w..........................w........w.........
  .........w..ss....w..........................w........w.........
  .........ffs......w..........................w........w.........
  .........ff.......woo..aC..............Ca..oow........w.........
  .........ffs......woowwaCw............wCawwoow........w.........
  .........ff..s....wwwwwwww............wwwwwwww........w.........
  .........f*.s.........................................w.........
  .........*..ss........................................w.........
  .........*..s.........................................w.........
  .........*fass....##o......................o##......a.w.........
  .........f*a1s....#oo......................oo#.....2aaw.........
  .........*fwwwwwwwwww......................wwwwwwwwwwww.........
  .........**.....................................................
  .........*......................................................
  #........*.....................................................#
  #........**....................................................#
  ddddddd..*.................mwmmmmmmwm....................ddddddd
  #######....................mmmmmmmmmm....................#######
  #######..*...................m####m......................#######
  #######..*...................m####m......................#######
  #######..*....#####..........m####m..........#####.......#######
  #######.sss...#####..........m####m..........#####.......#######
  #######.ssss..#####..........m####m..........#####.......#######
  #######sffffff#####..........m####m..........#####.......#######
  ######offffffoo###ooooooooooom####mooooooooooo###ooooooooo######
  ######ooo*ooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [54,89], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 C=Crystal a=Acid f=Fire s=Smoke w=Wood
  ............w...................................
  ................................................
  ............**.........s........................
  ...........*..........s.........................
  ................................................
  ............*...................................
  ...........*....................................
  ......................s....s....................
  ............*...................................
  ................................................
  ............*...................................
  .....................s..........................
  .......................s........................
  ............**............s.....................
  ..............f..CC............................#
  ................CCaCC..........................#
  ................aaaaCs..1......................#
  ............f,*.aaaaCffff..s...................#
  ............****aaaaCfs........................#
  ...........*****CCCCCfwfwwwwwwwwwwwwwwwwwwwwwwww
  ...........*****wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ..........*ww*wfwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ..........*###..................................
  ..........*###..................................
  ..........*.....................................
  ..........*.....................................
  ..........*.....*...............................
  ..........*.....................................
  ..........*.....................................
  ..........*.....................................
  ..........*.....................................
  ..........*.....................................

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 0°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot --wand 1 --aim 20 --power 0.7
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 12)

```
== seat 1 observation, turn 12 round 6: YOUR TURN ==
{"v":2,"turn":12,"round":6,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.46,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[102,121],"hp":35,"mana":100,"hover":100,"grounded":true,"stains":{"Burning":100},"status":["Burning"],"standing_on":"Wood","walk_room":{"left":3,"right":42},"below":"Oil, 107 px down","near":["Fire 4 px left","Smoke 5 px down-left","Wood 8 px below","Acid 10 px left"]},{"id":"W2","team":"B","pos":[413,121],"hp":60,"mana":78,"hover":62,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":311,"up":0,"dist":311,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Stone","at":[148,121]},"near":["Acid 6 px right","Wood 8 px below"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"speed":4.0,"gravity_pct":40,"wind_pct":50,"damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Ember","bbox":[72,120,87,175],"cells":73,"near":"W1, 15 px"},{"mat":"Fire","bbox":[56,224,99,235],"cells":49,"near":"W1, 103 px"},{"mat":"Acid","bbox":[184,68,191,79],"cells":44,"near":"W1, 92 px"},{"mat":"Acid","bbox":[320,68,327,79],"cells":44,"near":"W2, 95 px"},{"mat":"Acid","bbox":[416,116,427,127],"cells":44,"near":"W2, 3 px"},{"mat":"Acid","bbox":[84,116,95,127],"cells":41,"near":"W1, 7 px"},{"mat":"Fire","bbox":[72,64,83,91],"cells":37,"near":"W1, 35 px"},{"mat":"Ember","bbox":[76,92,83,115],"cells":9,"near":"W1, 19 px"},{"mat":"Fire","bbox":[96,120,103,127],"cells":8,"near":"W1 is in it"},{"mat":"Ember","bbox":[72,196,79,207],"cells":4,"near":"W1, 78 px"}],"skyline":[158,170,170,170,170,170,170,272,272,95,93,117,128,128,128,128,128,128,78,67,70,78,78,67,70,78,272,175,169,175,175,175,175,175,175,169,175,272,78,70,67,78,78,70,67,78,128,128,128,128,128,128,117,120,128,272,272,170,170,170,170,170,170,158],"events":["T10 W1 cast wand 1 at 0.0° power 100%","T10 W1 moved [102, 121] -> [102, 93] in its action","T10 impact [409, 116] on W2","T10 W2 took 12 Impact (direct hit, by seat 1)","T10 chaos resolves","T10 wind now +0.46","T11 W2 to act","T10 settled (after retreat and chaos): W1 at [102, 121] hp 60; W2 at [413, 121] hp 60","T11 W2 cast wand 1 at 172.0° power 80%","T11 W2 stayed at [413, 121]","T11 impact [79, 113] on Wood","T11 chaos resolves","T11 W1 is now Burning","T11 W1 took 3 Burn (touching Fire)","T11 W1 took 10 Burn (Burning status)","T12 W1 to act","T11 settled (after retreat and chaos): W1 at [102, 121] hp 47; W2 at [413, 121] hp 60","T12 W1 took 12 Burn (touching Fire)"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt f=Fire m=Metal o=Oil s=Smoke w=Wood ~=Water
  ################################################################
  #########w########w##########################w########w#########
  .........w.ss.....w..........................w........w.........
  ........sw...s....w..........................w........w.........
  .........w........w..........................w........w.........
  .........ws.......w..........................w........w.........
  .........w..ss....w..........................w........w.........
  .........ffs......w..........................w........w.........
  .........ff.......woo..aC..............Ca..oow........w.........
  .........ffs......woowwaCw............wCawwoow........w.........
  .........ff..s....wwwwwwww............wwwwwwww........w.........
  .........f*.s.........................................w.........
  .........*..ss........................................w.........
  .........*..s.........................................w.........
  .........*fass....##o......................o##......a.w.........
  .........f*a1s....#oo......................oo#.....2aaw.........
  .........*fwwwwwwwwww......................wwwwwwwwwwww.........
  .........**.....................................................
  .........*......................................................
  #........*.....................................................#
  #........**....................................................#
  ddddddd..*.................mwmmmmmmwm....................ddddddd
  #######....................mmmmmmmmmm....................#######
  #######..*...................m####m......................#######
  #######..*...................m####m......................#######
  #######..*....#####..........m####m..........#####.......#######
  #######.sss...#####..........m####m..........#####.......#######
  #######.ssss..#####..........m####m..........#####.......#######
  #######sffffff#####..........m####m..........#####.......#######
  ######offffffoo###ooooooooooom####mooooooooooo###ooooooooo######
  ######ooo*ooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [54,89], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 C=Crystal a=Acid f=Fire s=Smoke w=Wood
  ............w...................................
  ................................................
  ............**.........s........................
  ...........*..........s.........................
  ................................................
  ............*...................................
  ...........*....................................
  ......................s....s....................
  ............*...................................
  ................................................
  ............*...................................
  .....................s..........................
  .......................s........................
  ............**............s.....................
  ..............f..CC............................#
  ................CCaCC..........................#
  ................aaaaCs..1......................#
  ............f,*.aaaaCffff..s...................#
  ............****aaaaCfs........................#
  ...........*****CCCCCfwfwwwwwwwwwwwwwwwwwwwwwwww
  ...........*****wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ..........*ww*wfwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww
  ..........*###..................................
  ..........*###..................................
  ..........*.....................................
  ..........*.....................................
  ..........*.....*...............................
  ..........*.....................................
  ..........*.....................................
  ..........*.....................................
  ..........*.....................................
  ..........*.....................................

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; dmg 4, speed 4 px/tick, gravity 40%, wind 50%
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 0°):
    sp match preview /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot --wand 1 --aim 20 --power 0.7
    sp match act /storage/projects/spellpaint-qa2/playtests/r2-m1-haiku-vs-bot --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## act seat 1 turn 12

plan: `{"steps":[{"swift":{"aim_deg":180.0,"power":1.0}},{"hover":{"ticks":20}},{"cast":{"aim_deg":0.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 12: plan accepted (3 steps) ==
your steps:
  1. swift ok: gust_wave at 180.0° power 100% (ended at [102, 121], moved [+0, +0])
  2. hover ok (ended at [102, 95], moved [+0, -26])
  3. cast ok (ended at [102, 95], moved [+0, +0])
after your turn: W1 down; W2 at [413, 121] hp 48
what happened since:
  T12 W1 used swift gust_wave
  T12 W1 cast wand 1 at 0.0° power 100%
  T12 W1 moved [102, 121] -> [102, 93] in its action
  T12 impact [409, 116] on W2
  T12 W2 took 12 Impact (direct hit, by seat 1)
  T12 chaos resolves
  T12 W1 is now Wet
  T12 W1 knocked out at [102, 234]
  T12 match over: team B wins
  T12 settled (after retreat and chaos): W1 down; W2 at [413, 121] hp 48
hp: W1 35 -> 0 (down) now at [102, 234]; W2 60 -> 48 now at [413, 121]
MATCH OVER: team B wins (seat 2 bot:tactical). Report your findings (see docs/playtest/llm-playtest.md).
```

