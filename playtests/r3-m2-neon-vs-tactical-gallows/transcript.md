# Match transcript

map `gallows_bridges`, seed 12, seats ["llm", "bot:tactical"], books [None, None], hp 120, sim_version 10

## new

```
created match in playtests/r3-m2-neon-vs-tactical-gallows
match gallows_bridges seed 12 | turn 1 round 1 | wind +0.19 | tick 60
  W1 seat 1 (llm) team A: hp 120/120 at [142, 119]
  W2 seat 2 (bot:tactical) team B: hp 120/120 at [370, 119]
  plans accepted [0, 0], rejected [0, 0] (per seat); invariant violations 0; errors 0
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe playtests/r3-m2-neon-vs-tactical-gallows
New to the game? Run: artificers-cli match rules
```

## observe seat 1 (turn 1)

```
== seat 1 observation, turn 1 round 1: YOUR TURN ==
{"v":2,"turn":1,"round":1,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.19,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[142,119],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Dirt","walk_room":{"left":64,"right":64},"near":["Wood 19 px left"]},{"id":"W2","team":"B","pos":[370,119],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":228,"up":0,"dist":228,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Wood","at":[235,119]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"instant":"Oil stream ~55 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Gunpowder","bbox":[156,144,167,151],"cells":64,"near":"W1, 28 px"},{"mat":"Gunpowder","bbox":[344,144,355,151],"cells":64,"near":"W2, 29 px"}],"events":["T1 wind now +0.19","T1 round 1 begins","T1 W1 to act"]}

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  example (illustrative, not advice: W2 is at bearing 0°):
    artificers-cli match preview playtests/r3-m2-neon-vs-tactical-gallows --wand 1 --aim 20 --power 0.7
    artificers-cli match act playtests/r3-m2-neon-vs-tactical-gallows --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 1)

```
== seat 1 observation, turn 1 round 1: YOUR TURN ==
{"v":2,"turn":1,"round":1,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.19,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[142,119],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Dirt","walk_room":{"left":64,"right":64},"near":["Wood 19 px left"]},{"id":"W2","team":"B","pos":[370,119],"hp":120,"mana":100,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":228,"up":0,"dist":228,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Wood","at":[235,119]},"near":["Wood 19 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"instant":"Oil stream ~55 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Gunpowder","bbox":[156,144,167,151],"cells":64,"near":"W1, 28 px"},{"mat":"Gunpowder","bbox":[344,144,355,151],"cells":64,"near":"W2, 29 px"}],"skyline":[134,134,144,144,144,144,144,144,145,146,145,143,141,135,130,126,126,126,126,126,126,129,131,132,131,131,128,125,121,84,84,84,84,84,118,121,125,128,131,131,132,131,129,126,126,126,126,126,126,130,135,141,143,145,146,145,144,144,144,144,144,144,134,134],"events":["T1 wind now +0.19","T1 round 1 begins","T1 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal d=Dirt g=Gunpowder m=Metal o=Oil w=Wood ~=Water
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  .............................wwwww..............................
  .............................wwoo...............................
  .............................wwoo...............................
  .............................ww.................................
  .................1...........wwdddw...........2.................
  ...............wddddw......www####www......wddddw...............
  ##...........www####wwwwwwww.######.wwwwwwww####www...........##
  ##.........wwww####ww.......########.......ww####wwww.........##
  dddddddwwwwwwm.####gg.......########.......gg####.mwwwwwwddddddd
  #########CC..m#####ww.......########.......ww#####m..CC#########
  #########oo..m#######.......########.......#######m..oo#########
  #########CC.~~~#######......########......#######~~~.CC#########
  #########...##########......########......##########...#########
  #########.....########......########......########.....#########
  #########.....########.....##########.....########.....#########
  #########.....########.....##########.....########.....#########
  ##########...#########.....##########.....#########...##########
  ##########...#########.....##########.....#########...##########
  ##########...#########.....##########.....#########...##########
  ##########...#########.....##########.....#########...##########
  ##########...##########....##########....##########...##########
  ##########...##########...############...##########...##########
  ###########.###########...############...###########.###########
  ##########..###########...############...###########..##########
  BBBBBBBB###.###BBBBB###...###BBBBBB###...###BBBBB###.###BBBBBBBB
  BBBBBBBB###.###BBBBB###...###BBBBBB###...###BBBBB###.###BBBBBBBB
local: 1 char = 2x2 px, top-left at [94,87], row 0 is the top. Legend: #=Stone .=Air 1=W1 d=Dirt g=Gunpowder m=Metal w=Wood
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
  ...............wdddddddddddddddddw..............
  .............wwwdddddddddddddddddwwww...........
  ............wwwdddddddddddddddddd.wwwwww........
  ...........www.##################...wwwwwwwwww.w
  ..........www..##################.......wwwwwwww
  ........wwww..####################............ww
  ......wwww...######################.............
  .....wmww....######################.............
  .wwwwwm......##################wwwwww...........
  wwwww.m......##################wggggw...........
  ww....m.......#################wggggw...........
  ......m......##################wggggw...........
  ......m......##################wggggw...........

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY; dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; instant: Oil stream ~55 px along aim, 0.7 s; 1.5 s later spark_bolt from its end
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 0°):
    artificers-cli match preview playtests/r3-m2-neon-vs-tactical-gallows --wand 1 --aim 20 --power 0.7
    artificers-cli match act playtests/r3-m2-neon-vs-tactical-gallows --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 3 at 50.0° power 85% from [142, 119]:
  path: [167, 94] [192, 78] [217, 70] [243, 71] [269, 80] [294, 97] [320, 123] [326, 131]
  impact after 44 ticks at [326, 131] on Wood
  closest to W2 (at [370, 119]): 45 px, at [326, 131]
```

## preview

```
preview wand 3 at 45.0° power 80% from [142, 119]:
  path: [168, 98] [194, 86] [220, 82] [237, 83]
  impact after 22 ticks at [237, 83] on Wood
  closest to W2 (at [370, 119]): 137 px, at [237, 83]
```

## preview

```
preview wand 3 at 50.0° power 94% from [142, 119]:
  path: [170, 91] [197, 72] [225, 61] [254, 58] [282, 64] [310, 78] [339, 101] [360, 125]
  impact after 47 ticks at [360, 125] on Dirt
  closest to W2 (at [370, 119]): 11 px, at [360, 125]
```

## preview

```
preview wand 3 at 51.0° power 92% from [142, 119]:
  path: [168, 91] [195, 72] [222, 61] [249, 59] [276, 65] [303, 80] [330, 103] [350, 125]
  impact after 47 ticks at [350, 125] on Wood
  closest to W2 (at [370, 119]): 20 px, at [350, 125]
```

## preview

```
preview wand 3 at 53.0° power 94% from [142, 119]:
  path: [168, 90] [194, 69] [220, 56] [246, 52] [273, 57] [299, 70] [326, 91] [353, 121] [355, 125]
  impact after 49 ticks at [355, 125] on Dirt
  closest to W2 (at [370, 119]): 16 px, at [355, 125]
```

## preview

```
preview wand 3 at 50.0° power 96% from [142, 119]:
  path: [170, 90] [199, 70] [227, 59] [256, 55] [285, 61] [314, 74] [343, 96] [365, 119]
  impact after 47 ticks at [365, 119] on wizard W2
  closest to W2 (at [370, 119]): 5 px, at [365, 119]
```

## preview

```
preview wand 3 at 50.0° power 97% from [142, 119]:
  path: [171, 90] [199, 70] [228, 58] [257, 54] [286, 59] [315, 72] [345, 94] [365, 114]
  impact after 47 ticks at [365, 114] on wizard W2
  closest to W2 (at [370, 119]): 7 px, at [365, 114]
```

## act seat 1 turn 1

plan: `{"steps":[{"cast":{"aim_deg":50.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":0.96,"retreat":"left","wand":3}}]}`

```
== seat 1 turn 1: plan accepted (1 steps) ==
your steps:
  1. cast ok (ended at [142, 119], moved [+0, +0])
after your turn: W1 at [70, 138] hp 120; W2 at [496, 137] hp 87
what happened since:
  T1 W1 stayed at [142, 119] in its action
  T1 W1 cast wand 3 at 50.0° power 96%
  T1 impact [366, 120] on W2
  T1 W2 took 24 Impact (direct hit, by seat 1)
  T1 explosion r12 at [365, 119]
  T1 W2 took 9 Blast (blast, by seat 1)
  T1 impact [395, 133] on Wood
  T1 W1 retreated [142, 119] -> [70, 138]
  T1 chaos resolves
  T1 settled: W1 at [70, 138] hp 120; W2 at [496, 137] hp 87
  T2 W2 to act
  T2 W2 stayed at [496, 137] in its action
  T2 W2 cast wand 2 at 112.0° power 100%
  T2 chaos resolves
  T2 impact [66, 131] on W1
  T2 W1 took 6 Impact (direct hit, by seat 2)
  T2 W1 is now Oiled
  T2 settled: W1 at [70, 138] hp 114; W2 at [496, 137] hp 87
  T2 wind now +0.20
  T3 round 2 begins
  T3 W1 to act
hp: W1 120 -> 114 now at [70, 138]; W2 120 -> 87 now at [496, 137]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe playtests/r3-m2-neon-vs-tactical-gallows
```

## observe seat 1 (turn 3)

```
== seat 1 observation, turn 3 round 2: YOUR TURN ==
{"v":2,"turn":3,"round":2,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.2,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[70,138],"hp":114,"mana":60,"hover":100,"grounded":true,"stains":{"Oiled":100},"status":["Oiled"],"standing_on":"Wood","walk_room":{"left":54,"right":64},"below":"Oil, 1 px down","near":["Oil 6 px below","Wood 8 px below"]},{"id":"W2","team":"B","pos":[496,137],"hp":87,"mana":80,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":426,"up":1,"dist":426,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Wood","at":[107,138]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":2,"ready":false,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"instant":"Oil stream ~55 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Gunpowder","bbox":[156,144,167,151],"cells":64,"near":"W1, 86 px"},{"mat":"Gunpowder","bbox":[344,144,355,151],"cells":64,"near":"W2, 141 px"}],"events":["T1 settled: W1 at [70, 138] hp 120; W2 at [496, 137] hp 87","T2 W2 to act","T2 W2 stayed at [496, 137] in its action","T2 W2 cast wand 2 at 112.0° power 100%","T2 chaos resolves","T2 impact [66, 131] on W1","T2 W1 took 6 Impact (direct hit, by seat 2)","T2 W1 is now Oiled","T2 settled: W1 at [70, 138] hp 114; W2 at [496, 137] hp 87","T2 wind now +0.20","T3 round 2 begins","T3 W1 to act"]}

YOUR OPTIONS (W1: mana 60, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 2 more turn(s)
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  example (illustrative, not advice: W2 is at bearing 0°):
    artificers-cli match preview playtests/r3-m2-neon-vs-tactical-gallows --wand 1 --aim 20 --power 0.7
    artificers-cli match act playtests/r3-m2-neon-vs-tactical-gallows --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [130, 119])
preview wand 1 at 22.0° power 90% from [132, 119]:
  path: [177, 102] [222, 85] [267, 71] [312, 57] [357, 45] [402, 33] [447, 24] [492, 15] [507, 12]
  impact after 51 ticks at [507, 12] on nothing: it leaves the map
  closest to W2 (at [496, 137]): 120 px, at [462, 21]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [130, 119])
preview wand 1 at 18.0° power 85% from [132, 119]:
  path: [176, 106] [219, 94] [237, 90]
  impact after 15 ticks at [237, 90] on Wood
  closest to W2 (at [496, 137]): 263 px, at [237, 90]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [130, 119])
preview wand 2 at 45.0° power 100% from [132, 119]:
  path: [163, 92] [194, 72] [225, 59] [256, 52] [288, 52] [319, 59] [351, 73] [383, 94] [415, 121] [442, 141] [475, 119] [507, 104]
  impact after 73 ticks at [507, 104] on nothing: it leaves the map
  closest to W2 (at [496, 137]): 26 px, at [480, 116]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [130, 119])
preview wand 2 at 48.0° power 100% from [132, 119]:
  path: [161, 91] [191, 69] [220, 54] [250, 46] [279, 45] [309, 50] [339, 62] [369, 81] [400, 107] [430, 139] [455, 128] [486, 109] [507, 99]
  impact after 77 ticks at [507, 99] on nothing: it leaves the map
  closest to W2 (at [496, 137]): 29 px, at [486, 109]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [130, 119])
preview wand 1 at 25.0° power 45% from [132, 119]:
  path: [154, 109] [176, 101] [198, 94] [220, 89] [237, 85]
  impact after 29 ticks at [237, 85] on Wood
  closest to W2 (at [496, 137]): 264 px, at [237, 85]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [130, 119])
preview wand 1 at 30.0° power 40% from [132, 119]:
  path: [151, 109] [169, 100] [188, 93] [207, 86] [225, 81] [244, 78] [263, 75] [281, 74] [300, 74] [319, 76] [337, 78] [356, 82] [375, 87] [394, 94] [412, 101] [431, 110] [450, 120] [468, 132] [485, 143]
  impact after 114 ticks at [485, 143] on Dirt
  closest to W2 (at [496, 137]): 12 px, at [485, 143]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [130, 119])
preview wand 1 at 30.0° power 41% from [132, 119]:
  path: [151, 109] [170, 100] [189, 92] [209, 85] [228, 80] [247, 76] [266, 73] [285, 72] [304, 72] [323, 73] [343, 75] [362, 79] [381, 84] [400, 90] [419, 97] [438, 106] [458, 116] [477, 127] [491, 136]
  impact after 113 ticks at [491, 136] on wizard W2
  closest to W2 (at [496, 137]): 5 px, at [491, 136]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [130, 119])
preview wand 1 at 30.0° power 42% from [132, 119]:
  path: [152, 108] [171, 99] [191, 91] [210, 84] [230, 79] [250, 74] [269, 72] [289, 70] [309, 69] [328, 70] [348, 72] [367, 76] [387, 80] [407, 86] [426, 93] [446, 102] [465, 111] [485, 122] [497, 129]
  impact after 112 ticks at [497, 129] on wizard W2
  closest to W2 (at [496, 137]): 8 px, at [497, 129]
```

## act seat 1 turn 3

plan: `{"steps":[{"walk":{"dir":"right","px":60}},{"cast":{"aim_deg":30.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":0.41,"retreat":"right","wand":1}}]}`

```
== seat 1 turn 3: plan accepted (2 steps) ==
your steps:
  1. walk ok (ended at [130, 119], moved [+60, -19])
  2. cast ok (ended at [132, 119], moved [+0, +0])
after your turn: W1 at [204, 124] hp 114; W2 at [496, 137] hp 75
what happened since:
  T3 W1 moved [70, 138] -> [132, 119] in its action
  T3 W1 cast wand 1 at 30.0° power 41%
  T3 impact [492, 137] on W2
  T3 W2 took 12 Impact (direct hit, by seat 1)
  T3 W1 retreated [132, 119] -> [204, 124]
  T3 chaos resolves
  T3 settled: W1 at [204, 124] hp 114; W2 at [496, 137] hp 75
  T4 W2 to act
  T4 W2 stayed at [496, 137] in its action
  T4 W2 cast wand 2 at 112.0° power 100%
  T4 impact [207, 117] on W1
  T4 W1 took 6 Impact (direct hit, by seat 2)
  T4 chaos resolves
  T4 settled: W1 at [204, 124] hp 108; W2 at [496, 137] hp 75
  T4 wind now +0.35
  T5 round 3 begins
  T5 W1 to act
hp: W1 114 -> 108 now at [204, 124]; W2 87 -> 75 now at [496, 137]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe playtests/r3-m2-neon-vs-tactical-gallows
```

## observe seat 1 (turn 5)

```
== seat 1 observation, turn 5 round 3: YOUR TURN ==
{"v":2,"turn":5,"round":3,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.35,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[204,124],"hp":108,"mana":63,"hover":100,"grounded":true,"stains":{"Oiled":100},"status":["Oiled"],"standing_on":"Wood","walk_room":{"left":64,"right":30},"near":["Oil 6 px below","Wood 7 px down-right"]},{"id":"W2","team":"B","pos":[496,137],"hp":75,"mana":80,"hover":100,"grounded":true,"standing_on":"Dirt","rel":{"dx":292,"up":-13,"dist":292,"bearing_deg":357},"los":{"clear":false,"blocked_by":"Wood","at":[225,124]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":1,"ready":false,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"instant":"Oil stream ~55 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Gunpowder","bbox":[156,144,167,151],"cells":64,"near":"W1, 42 px"},{"mat":"Gunpowder","bbox":[344,144,355,151],"cells":64,"near":"W1, 141 px"}],"events":["T3 chaos resolves","T3 settled: W1 at [204, 124] hp 114; W2 at [496, 137] hp 75","T4 W2 to act","T4 W2 stayed at [496, 137] in its action","T4 W2 cast wand 2 at 112.0° power 100%","T4 impact [207, 117] on W1","T4 W1 took 6 Impact (direct hit, by seat 2)","T4 chaos resolves","T4 settled: W1 at [204, 124] hp 108; W2 at [496, 137] hp 75","T4 wind now +0.35","T5 round 3 begins","T5 W1 to act"]}

YOUR OPTIONS (W1: mana 63, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 1 more turn(s)
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  example (illustrative, not advice: W2 is at bearing 357°):
    artificers-cli match preview playtests/r3-m2-neon-vs-tactical-gallows --wand 1 --aim 17 --power 0.7
    artificers-cli match act playtests/r3-m2-neon-vs-tactical-gallows --plan '{"steps":[{"cast":{"wand":1,"aim_deg":17,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 2 at 55.0° power 90% from [204, 124]:
  path: [227, 96] [228, 75] [212, 61] [195, 53] [179, 52] [163, 57] [147, 70] [132, 89] [116, 115] [104, 134] [89, 113] [75, 99] [61, 92] [47, 92] [33, 98] [20, 111] [7, 131] [0, 125]
  impact after 107 ticks at [0, 125] on nothing: it leaves the map
  closest to W2 (at [496, 137]): 264 px, at [237, 85]
```

## preview

```
preview wand 2 at 60.0° power 85% from [204, 124]:
  path: [223, 96] [242, 75] [261, 60] [280, 52] [300, 51] [320, 57] [341, 70] [361, 89] [382, 115] [383, 117] [368, 100] [352, 90] [337, 87] [323, 90] [308, 101] [294, 117] [282, 117] [269, 107] [255, 104] [242, 108] [249, 117] [249, 117]
  impact after 127 ticks at [249, 117] on Dirt
  closest to W2 (at [496, 137]): 105 px, at [391, 128]
```

## preview

```
preview wand 2 at 65.0° power 90% from [204, 124]:
  path: [221, 93] [238, 68] [255, 50] [273, 39] [290, 34] [309, 36] [327, 45] [346, 61] [365, 84] [384, 113] [402, 115] [422, 96] [442, 83] [462, 77] [483, 78] [504, 86] [511, 90]
  impact after 99 ticks at [511, 90] on nothing: it leaves the map
  closest to W2 (at [496, 137]): 49 px, at [511, 90]
```

## preview

```
preview wand 2 at 58.0° power 100% from [204, 124]:
  path: [227, 91] [251, 65] [275, 46] [299, 33] [323, 27] [348, 28] [373, 35] [398, 50] [423, 71] [449, 99] [475, 133] [491, 133]
  impact after 71 ticks at [491, 133] on wizard W2
  closest to W2 (at [496, 137]): 5 px, at [491, 134]
```

## preview

```
preview wand 2 at 62.0° power 100% from [204, 124]:
  path: [225, 90] [245, 62] [267, 41] [288, 27] [310, 19] [332, 19] [354, 25] [377, 37] [400, 57] [423, 83] [446, 116] [466, 138] [490, 112] [510, 95]
  impact after 84 ticks at [510, 95] on nothing: it leaves the map
  closest to W2 (at [496, 137]): 22 px, at [478, 124]
```

## preview

```
preview wand 2 at 60.0° power 96% from [204, 124]:
  path: [225, 92] [246, 66] [268, 48] [290, 36] [312, 31] [335, 32] [357, 40] [380, 56] [404, 77] [427, 106] [451, 141] [472, 121] [497, 101] [509, 94]
  impact after 82 ticks at [509, 94] on nothing: it leaves the map
  closest to W2 (at [496, 137]): 27 px, at [476, 118]
```

## act seat 1 turn 5

plan: `{"steps":[{"cast":{"aim_deg":58.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":1.0,"retreat":{"to":[142,119]},"wand":2}}]}`

```
== seat 1 turn 5: plan accepted (1 steps) ==
your steps:
  1. cast ok (ended at [204, 124], moved [+0, +0])
after your turn: W1 at [140, 119] hp 108; W2 at [496, 137] hp 69
what happened since:
  T5 W1 stayed at [204, 124] in its action
  T5 W1 cast wand 2 at 58.0° power 100%
  T5 impact [492, 132] on W2
  T5 W2 took 6 Impact (direct hit, by seat 1)
  T5 W2 is now Oiled
  T5 W1 retreated [204, 124] -> [140, 119]
  T5 chaos resolves
  T5 settled: W1 at [140, 119] hp 108; W2 at [496, 137] hp 69
  T6 W2 to act
  T6 W2 moved [496, 137] -> [446, 137] in its action
  T6 W2 cast wand 2 at 120.0° power 100%
  T6 impact [136, 112] on W1
  T6 W1 took 6 Impact (direct hit, by seat 2)
  T6 W2 retreated [446, 137] -> [496, 137]
  T6 chaos resolves
  T6 settled: W1 at [140, 119] hp 102; W2 at [496, 137] hp 69
  T6 wind now +0.16
  T7 round 4 begins
  T7 W1 to act
hp: W1 108 -> 102 now at [140, 119]; W2 75 -> 69 now at [496, 137]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe playtests/r3-m2-neon-vs-tactical-gallows
```

## observe seat 1 (turn 7)

```
== seat 1 observation, turn 7 round 4: YOUR TURN ==
{"v":2,"turn":7,"round":4,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":0.16,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[140,119],"hp":102,"mana":68,"hover":100,"grounded":true,"stains":{"Oiled":66},"status":["Oiled"],"standing_on":"Dirt","walk_room":{"left":64,"right":64},"near":["Wood 17 px left"]},{"id":"W2","team":"B","pos":[496,137],"hp":69,"mana":80,"hover":100,"grounded":true,"stains":{"Oiled":100},"status":["Oiled"],"standing_on":"Dirt","rel":{"dx":356,"up":-18,"dist":356,"bearing_deg":357},"los":{"clear":false,"blocked_by":"Wood","at":[227,123]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"instant":"Oil stream ~55 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Gunpowder","bbox":[156,144,167,151],"cells":64,"near":"W1, 29 px"},{"mat":"Gunpowder","bbox":[344,144,355,151],"cells":64,"near":"W2, 141 px"}],"events":["T5 settled: W1 at [140, 119] hp 108; W2 at [496, 137] hp 69","T6 W2 to act","T6 W2 moved [496, 137] -> [446, 137] in its action","T6 W2 cast wand 2 at 120.0° power 100%","T6 impact [136, 112] on W1","T6 W1 took 6 Impact (direct hit, by seat 2)","T6 W2 retreated [446, 137] -> [496, 137]","T6 chaos resolves","T6 settled: W1 at [140, 119] hp 102; W2 at [496, 137] hp 69","T6 wind now +0.16","T7 round 4 begins","T7 W1 to act"]}

YOUR OPTIONS (W1: mana 68, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  example (illustrative, not advice: W2 is at bearing 357°):
    artificers-cli match preview playtests/r3-m2-neon-vs-tactical-gallows --wand 1 --aim 17 --power 0.7
    artificers-cli match act playtests/r3-m2-neon-vs-tactical-gallows --plan '{"steps":[{"cast":{"wand":1,"aim_deg":17,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [200, 124])
preview wand 3 at 50.0° power 100% from [202, 124]:
  path: [231, 94] [237, 90]
  impact after 8 ticks at [237, 90] on Wood
  closest to W2 (at [496, 137]): 263 px, at [237, 90]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [200, 124])
preview wand 3 at 55.0° power 100% from [202, 124]:
  path: [228, 92] [255, 68] [281, 52] [308, 45] [335, 46] [362, 56] [389, 74] [416, 101] [444, 136] [448, 143]
  impact after 56 ticks at [448, 143] on Wood
  closest to W2 (at [496, 137]): 48 px, at [448, 143]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [180, 124])
preview wand 3 at 45.0° power 100% from [182, 124]:
  path: [214, 97] [247, 78] [279, 67] [312, 65] [345, 72] [378, 87] [411, 110] [445, 142] [446, 144]
  impact after 49 ticks at [446, 144] on Wood
  closest to W2 (at [496, 137]): 50 px, at [446, 144]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [282, 113])
preview wand 3 at 45.0° power 90% from [280, 112]:
  path: [309, 88] [338, 72] [368, 65] [397, 66] [427, 76] [457, 94] [487, 121] [495, 129]
  impact after 44 ticks at [495, 129] on wizard W2
  closest to W2 (at [496, 137]): 8 px, at [495, 129]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [263, 77])
preview wand 3 at 45.0° power 95% from [265, 77]:
  path: [296, 51] [327, 34] [357, 25] [389, 25] [420, 33] [451, 49] [483, 74] [509, 102]
  impact after 48 ticks at [509, 102] on nothing: it leaves the map
  closest to W2 (at [496, 137]): 37 px, at [509, 102]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [180, 124])
preview wand 1 at 25.0° power 45% from [182, 124]:
  path: [204, 114] [226, 106] [237, 103]
  impact after 16 ticks at [237, 103] on Wood
  closest to W2 (at [496, 137]): 261 px, at [237, 103]
```

## act seat 1 turn 7

plan: `{"steps":[{"move_to":{"max_ticks":240,"x":280,"y":118}},{"cast":{"aim_deg":45.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":0.9,"retreat":"left","wand":3}}]}`

```
== seat 1 turn 7: plan accepted (2 steps) ==
your steps:
  1. move_to ok (ended at [282, 113], moved [+142, -6])
  2. cast ok (ended at [280, 112], moved [+0, +0])
after your turn: W1 at [245, 111] hp 102; W2 down
what happened since:
  T7 W1 moved [140, 119] -> [280, 112] in its action
  T7 W1 cast wand 3 at 45.0° power 90%
  T7 impact [496, 130] on W2
  T7 W2 took 30 Impact (direct hit, by seat 1)
  T7 explosion r12 at [495, 129]
  T7 W2 took 8 Blast (blast, by seat 1)
  T7 W2 took 24 Burn (Inferno: fire on an Oiled coat)
  T7 W2 is now Burning
  T7 impact [495, 128] on W2
  T7 8 chain explosions r4 between [487, 134] and [502, 141] (explosive material set off by fire, sparks or a blast)
  T7 W2 took 11 Blast (chain reaction blast)
  T7 W2 took 2 Burn (touching Fire)
  T7 W2 is now Oiled
  T7 W1 retreated [280, 112] -> [245, 111]
  T7 chaos resolves
  T7 W2 knocked out at [483, 136]
  T7 match over: team A wins
  T7 settled: W1 at [245, 111] hp 102; W2 down
hp: W1 102 -> 102 now at [245, 111]; W2 69 -> 0 (down) now at [483, 136]
MATCH OVER: team A wins (seat 1 llm). Report your findings (see docs/playtest/llm-playtest.md).
```

## observe seat 1 (turn 7)

```
MATCH OVER: team A wins (seat 1 llm). Report your findings (see docs/playtest/llm-playtest.md).
```

