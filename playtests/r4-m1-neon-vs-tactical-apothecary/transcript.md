# Match transcript

map `drowned_apothecary`, seed 41, seats ["llm", "bot:tactical"], books [Some("ignis"), Some("ignis")], hp 120, sim_version 11

## new

```
created match in playtests/r4-m1-neon-vs-tactical-apothecary
match drowned_apothecary seed 41 | turn 2 round 1 | wind -0.21 | tick 450
  W1 seat 1 (llm) team A: hp 82/120 at [100, 94]
  W2 seat 2 (bot:tactical) team B: hp 120/120 at [399, 121]
  plans accepted [0, 0], rejected [0, 0] (per seat); invariant violations 0; errors 0
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe playtests/r4-m1-neon-vs-tactical-apothecary
New to the game? Run: artificers-cli match rules
```

## observe seat 1 (turn 2)

```
== seat 1 observation, turn 2 round 1: YOUR TURN ==
{"v":2,"turn":2,"round":1,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.21,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[100,94],"hp":82,"hover":100,"grounded":false,"stains":{"Burning":100},"status":["Burning"],"below":"Ember, 126 px down","near":["Fire 4 px left","Wood 6 px left","Ember 18 px below","Smoke 24 px above"],"danger":"Fire 0 px"},{"id":"W2","team":"B","pos":[399,121],"hp":120,"hover":62,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":299,"up":-27,"dist":300,"bearing_deg":355},"los":{"clear":false,"blocked_by":"Crystal","at":[358,117]},"near":["Acid 6 px right","Wood 8 px below"],"danger":"Acid 2 px"}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","cooldown":0,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","cooldown":0,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","cooldown":3,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":14},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","cooldown":0,"cd":0,"ready":true,"instant":"Oil stream ~65 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","cooldown":1,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[52,224,119,239],"cells":216,"near":"W1, 130 px"},{"mat":"Acid","bbox":[80,56,87,67],"cells":44,"near":"W1, 29 px"},{"mat":"Acid","bbox":[100,116,107,127],"cells":44,"near":"W1, 22 px"},{"mat":"Acid","bbox":[192,32,203,43],"cells":44,"near":"W1, 105 px"},{"mat":"Acid","bbox":[308,32,319,43],"cells":44,"near":"W2, 111 px"},{"mat":"Acid","bbox":[404,116,411,127],"cells":44,"near":"W2, 5 px"},{"mat":"Acid","bbox":[424,56,431,67],"cells":44,"near":"W2, 59 px"},{"mat":"Ember","bbox":[160,196,179,235],"cells":30,"near":"W1, 118 px"},{"mat":"Fire","bbox":[88,72,99,111],"cells":27,"near":"W1, 1 px"},{"mat":"Ember","bbox":[96,188,103,231],"cells":27,"near":"W1, 94 px"}],"skyline":[158,170,170,170,170,66,66,55,58,66,55,58,66,117,201,197,197,199,117,117,120,120,130,44,33,36,38,33,33,175,175,171,171,175,175,33,33,38,36,33,44,122,120,120,117,117,128,128,128,128,117,66,58,55,66,58,55,66,66,170,170,170,170,158],"events":["T1 round 1 begins","T1 wind now -0.21","T1 W2 to act","T1 W2 stayed at [386, 121] in its action","T1 W2 cast wand 3 at 136.0° power 100%","T1 impact [133, 128] on Wood","T1 explosion r14 at [134, 127]","T1 W1 took 7 Blast (blast, by seat 2)","T1 impact [134, 7] on Stone","T1 W2 retreated [386, 121] -> [399, 121]","T1 chaos resolves","T1 W1 is now Burning","T1 16 chain explosions r6-7 between [122, 124] and [181, 191] (explosive material set off by fire, sparks or a blast)","T1 W1 took 15 Burn (touching Fire)","T1 settled: W1 at [100, 109] hp 98; W2 at [399, 121] hp 120","T2 W1 took 10 Burn (Burning status)","T2 W1 to act","T2 W1 took 6 Burn (touching Fire)"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone *=Ember ,=Ash .=Air 1=W1 2=W2 :=Sand B=Bedrock C=Crystal ^=Steam a=Acid d=Dirt f=Fire g=Gunpowder m=Metal o=Oil s=Smoke t=ToxicGas w=Wood y=Brimstone ~=Water
  ################################################################
  ######w####w##t#t#t#######w##########w##############w####w######
  ......w....w...sss.s.s....w..........w..............w....w......
  ......w....w.s....ss.ss...w..........w..............w....w......
  ......w....w......ss....aagoo......oogaa............w....w......
  ......w....ws......s.sswaagoo......oogaaw...........w....w......
  ......wC..Cw.....s.sssss.sss........................wC..Cw......
  ......woo.aC.s..s.sssss.s.s..s......................Ca.oow......
  .....wwoowaCws.....ssssss.s........................wCawooww.....
  ...........ff....s.s.sssss.s........................w...........
  ..........sff....s.ssssssss.s.......................w...........
  ...........f1...ss.sss..............................w...........
  ...........ff.....sss...ssss........................w...........
  ...........ff.....sss..s.s..........................w...........
  ...........f*a...sCCss.s.s..................oC....aCw...........
  ..........s**a...^CC##..ss.s.............g##oo...2aaw...........
  ..........s**ss..^ssss**...s............wwwwwwwwwwwww...........
  .......ss..**s...^^^s.s^s.......................................
  ......sss..**.....^.^..s.s^.....................................
  #......s..s**.....s.ss.sssss...................................#
  #.....sssss**s...^...*...sss...................................#
  dddddddsss...s.........*..^mwmmyymmwm....................ddddddd
  #######ssss**.s......*.*..^mmmmmmmmmm....................#######
  #######s.ss**s.......*.......m####m......................#######
  #######.sss**ss**,...*.......m####m......................#######
  #######.s.s**s#:**#.**.......m####m..........#####.......#######
  #######sss.**.#####.**.......m####m..........#####.......#######
  #######.s.s**s#####.**.......m####m..........#####.......#######
  ######fffffffff####.***......m####m..........#####.......#######
  ######fffffffff####.**.......m####mooooooooooo###ooooooooo######
  ######ooooo~~oo###~~*~~~~~~~~m####mooooooooooo###ooooooooo######
  ######~~~~~~~~~###~~~~~~~~~~~m####m~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [52,62], row 0 is the top. Legend: *=Ember .=Air 1=W1 C=Crystal a=Acid f=Fire o=Oil s=Smoke w=Wood
  ...ooooC......aaaaC..w..........................
  ...ooooC......aaaaC..w..........................
  wwwwwwwwwwwwwwwwwwwwwwwwww......................
  wwwwwwwwwwwwwwwwwwwwwwwwwws.....................
  .....s.....s..s..s..swsss.......................
  ....................fw......................s...
  ....................fwf.........................
  .....................w..........................
  ....................fw..........................
  ....................fw..........................
  ...................ffw..........................
  ....................fw......................s...
  .................s..fwf.........................
  .....................w.....................ss...
  ...................ffwf.........................
  ....................fwf...............s....s....
  ....................fw..1.......................
  .....................wf.........................
  ....................fw.........................s
  .....................wf.........................
  .....................f*.........................
  ....................*wff........................
  ...................sfw..........................
  ....................**f.........................
  .....................f..........................
  .....................f..........................
  ......................*...................s.....
  ......................*..CC.....................
  .........................Ca.....................
  ..............s.......*.aaaaC...................
  ........................aaaaC...................
  .....................**.aaaaCs..................

YOUR OPTIONS (W1: hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), cooldown 0, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), cooldown 0, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), cooldown 3, READY; dmg 24, blast r14, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), cooldown 0, READY; instant: Oil stream ~65 px along aim, 0.7 s; 1.5 s later spark_bolt from its end
  swift (once a turn, does not end it): gust_wave, cooldown 1, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 355°):
    artificers-cli match preview playtests/r4-m1-neon-vs-tactical-apothecary --wand 1 --aim 15 --power 0.7
    artificers-cli match act playtests/r4-m1-neon-vs-tactical-apothecary --plan '{"steps":[{"cast":{"wand":1,"aim_deg":15,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 2)

```
== seat 1 observation, turn 2 round 1: YOUR TURN ==
{"v":2,"turn":2,"round":1,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.21,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[100,94],"hp":82,"hover":100,"grounded":false,"stains":{"Burning":100},"status":["Burning"],"below":"Ember, 126 px down","near":["Fire 4 px left","Wood 6 px left","Ember 18 px below","Smoke 24 px above"],"danger":"Fire 0 px"},{"id":"W2","team":"B","pos":[399,121],"hp":120,"hover":62,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":299,"up":-27,"dist":300,"bearing_deg":355},"los":{"clear":false,"blocked_by":"Crystal","at":[358,117]},"danger":"Acid 2 px"}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","cooldown":0,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","cooldown":0,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","cooldown":3,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":14},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","cooldown":0,"cd":0,"ready":true,"instant":"Oil stream ~65 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","cooldown":1,"cd":0,"ready":true},"hazards":[{"mat":"Fire","bbox":[52,224,119,239],"cells":216,"near":"W1, 130 px"},{"mat":"Acid","bbox":[80,56,87,67],"cells":44,"near":"W1, 29 px"},{"mat":"Acid","bbox":[100,116,107,127],"cells":44,"near":"W1, 22 px"},{"mat":"Acid","bbox":[192,32,203,43],"cells":44,"near":"W1, 105 px"},{"mat":"Acid","bbox":[308,32,319,43],"cells":44,"near":"W2, 111 px"}],"events":["T1 explosion r14 at [134, 127]","T1 W1 took 7 Blast (blast, by seat 2)","T1 impact [134, 7] on Stone","T1 W2 retreated [386, 121] -> [399, 121]","T1 chaos resolves","T1 W1 is now Burning","T1 16 chain explosions r6-7 between [122, 124] and [181, 191] (explosive material set off by fire, sparks or a blast)","T1 W1 took 15 Burn (touching Fire)","T1 settled: W1 at [100, 109] hp 98; W2 at [399, 121] hp 120","T2 W1 took 10 Burn (Burning status)","T2 W1 to act","T2 W1 took 6 Burn (touching Fire)"]}

YOUR OPTIONS (W1: hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt, cd 0, READY
  wand 2: bouncy + flask[Oil], cd 0, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone], cd 3, READY
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt, cd 0, READY
  swift: gust_wave, cd 1, READY
  example (illustrative, not advice: W2 is at bearing 355°):
    artificers-cli match preview playtests/r4-m1-neon-vs-tactical-apothecary --wand 1 --aim 15 --power 0.7
    artificers-cli match act playtests/r4-m1-neon-vs-tactical-apothecary --plan '{"steps":[{"cast":{"wand":1,"aim_deg":15,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: stopped 120 px from target: a drop of more than 60 px, the abyss or a hazard is ahead, and no footing across it within hover reach (0 px with 0 fuel), so it did not try to hover across; hover fuel 100 -> 0 (ends at [100, 58])
preview wand 3 at 42.0° power 100% from [100, 58]:
  path: [134, 32] [168, 15] [183, 11]
  impact after 15 ticks at [183, 11] on Stone
  closest to W2 (at [399, 121]): 242 px, at [183, 11]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [118, 60])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss); your retreat will try to reach footing first
preview wand 3 at 38.0° power 100% from [118, 60]:
  path: [154, 37] [190, 22] [208, 18]
  impact after 16 ticks at [208, 18] on Wood
  closest to W2 (at [399, 121]): 217 px, at [207, 18]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [226, 162])
preview wand 3 at 35.0° power 80% from [226, 162]:
  path: [256, 146] [285, 138] [315, 139] [344, 149] [373, 166] [403, 193] [431, 227] [457, 267]
  impact after 48 ticks at [457, 267] on Stone
  closest to W2 (at [399, 121]): 51 px, at [369, 163]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [226, 162])
preview wand 3 at 52.0° power 95% from [226, 162]:
  path: [253, 133] [279, 112] [305, 100] [332, 96] [358, 100] [384, 113] [394, 121]
  impact after 39 ticks at [394, 121] on wizard W2
  closest to W2 (at [399, 121]): 5 px, at [394, 121]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [226, 162])
preview wand 3 at 58.0° power 95% from [226, 162]:
  path: [249, 130] [272, 107] [294, 92] [317, 86] [339, 88] [361, 98] [383, 117] [392, 127]
  impact after 45 ticks at [392, 127] on Wood
  closest to W2 (at [399, 121]): 8 px, at [391, 125]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [226, 162])
preview wand 3 at 62.0° power 90% from [226, 162]:
  path: [245, 131] [264, 108] [283, 93] [302, 87] [321, 90] [339, 101] [356, 119] [352, 118] [348, 124]
  impact after 54 ticks at [348, 124] on Stone
  closest to W2 (at [399, 121]): 42 px, at [357, 119]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [226, 162])
preview wand 3 at 55.0° power 85% from [226, 162]:
  path: [248, 135] [270, 117] [292, 107] [314, 105] [336, 112] [354, 125] [354, 127]
  impact after 37 ticks at [354, 127] on Wood
  closest to W2 (at [399, 121]): 45 px, at [354, 125]
```

> **Playtester reasoning (Turn 2):** W2 opened with a Turn-1 Brimstone Mortar (`r14`) + 16 chain explosions that destroyed W1's entire left wooden deck, leaving W1 airborne at `[100, 94]` (`82 HP`, Burning, `Fire 0 px`) over a 126 px drop. Moving left failed (`move_to PARTIAL`), so I `move_to` the safe center deck `[228, 160]` (`ends at [226, 162]`) and lob Wand 3 (`Brimstone Mortar`, 3 CD) at `52.0° power 95%` for a direct hit on W2 at `[394, 121]` to ignite W2's wooden shelf and inner gunpowder keg, retreating `stay` on the deck lip.

## act seat 1 turn 2

plan: `{"steps":[{"move_to":{"max_ticks":240,"x":228,"y":160}},{"cast":{"aim_deg":52.0,"allow_self_blast":false,"only_if_arrived":true,"power":0.95,"retreat":"stay","wand":3}}]}`

```
== seat 1 turn 2: plan accepted (2 steps) ==
your steps:
  1. move_to ok (ended at [226, 162], moved [+126, +68])
  2. cast ok (ended at [226, 162], moved [+0, +0])
after your turn: W1 at [226, 162] hp 82; W2 at [403, 259] hp 69
what happened since:
  T2 W1 moved [100, 94] -> [226, 162] in its action
  T2 W1 cast wand 3 at 52.0° power 95%
  T2 impact [395, 122] on W2
  T2 W2 took 24 Impact (direct hit, by seat 1)
  T2 explosion r14 at [394, 121]
  T2 W2 took 10 Blast (blast, by seat 1)
  T2 impact [394, 9] on Stone
  T2 W2 is now Burning
  T2 W2 took 11 Burn (touching Fire)
  T2 W2 took 1 Burn (touching Ember)
  T2 14 chain explosions r6-7 between [329, 124] and [403, 172] (explosive material set off by fire, sparks or a blast)
  T2 W2 took 5 Blast (chain reaction blast)
  T2 chaos resolves
  T2 W2 is now Wet
  T2 settled: W1 at [226, 162] hp 82; W2 at [403, 259] hp 69
  T3 round 2 begins
  T3 wind now -0.20
  T3 W2 to act
  T3 W2 fell 71 px ([370, 189] -> [338, 260]) with no fall damage: hover thrust or liquid on the way breaks a fall (only an unbroken drop of more than 70 px hurts)
  T3 W2 moved [403, 259] -> [338, 260] in its action
  T3 W2 cast wand 2 at 96.0° power 100%
  T3 impact [229, 165] on W1
  T3 W1 took 6 Impact (direct hit, by seat 2)
  T3 W1 is now Oiled
  T3 W2 retreated [338, 260] -> [362, 259]
  T3 chaos resolves
  T3 settled: W1 at [225, 162] hp 76; W2 at [362, 259] hp 69
  T4 W1 took 20 Burn (Burning status)
  T4 W1 to act
hp: W1 82 -> 56 now at [225, 162]; W2 120 -> 69 now at [362, 259]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe playtests/r4-m1-neon-vs-tactical-apothecary
```

## observe seat 1 (turn 4)

```
== seat 1 observation, turn 4 round 2: YOUR TURN ==
{"v":2,"turn":4,"round":2,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.2,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[225,162],"hp":56,"hover":100,"grounded":true,"stains":{"Burning":50,"Oiled":66},"status":["Oiled","Burning"],"standing_on":"Wood","walk_room":{"left":0,"right":8},"below":"Oil, 71 px down","near":["Wood 8 px below","Oil 11 px down-right"]},{"id":"W2","team":"B","pos":[362,259],"hp":69,"hover":28,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Ash","rel":{"dx":137,"up":-97,"dist":167,"bearing_deg":324},"los":{"clear":false,"blocked_by":"Metal","at":[244,175]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","cooldown":0,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","cooldown":0,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","cooldown":3,"cd":3,"ready":false,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":14},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","cooldown":0,"cd":0,"ready":true,"instant":"Oil stream ~65 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","cooldown":1,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,56,87,67],"cells":44,"near":"W1, 167 px"},{"mat":"Acid","bbox":[100,116,107,127],"cells":44,"near":"W1, 123 px"},{"mat":"Acid","bbox":[192,32,203,43],"cells":44,"near":"W1, 121 px"},{"mat":"Acid","bbox":[308,32,319,43],"cells":44,"near":"W1, 145 px"},{"mat":"Acid","bbox":[396,268,455,271],"cells":44,"near":"W2, 35 px"}],"events":["T3 W2 to act","T3 W2 fell 71 px ([370, 189] -> [338, 260]) with no fall damage: hover thrust or liquid on the way breaks a fall (only an unbroken drop of more than 70 px hurts)","T3 W2 moved [403, 259] -> [338, 260] in its action","T3 W2 cast wand 2 at 96.0° power 100%","T3 impact [229, 165] on W1","T3 W1 took 6 Impact (direct hit, by seat 2)","T3 W1 is now Oiled","T3 W2 retreated [338, 260] -> [362, 259]","T3 chaos resolves","T3 settled: W1 at [225, 162] hp 76; W2 at [362, 259] hp 69","T4 W1 took 20 Burn (Burning status)","T4 W1 to act"]}

YOUR OPTIONS (W1: hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt, cd 0, READY
  wand 2: bouncy + flask[Oil], cd 0, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone], cd 3, on cooldown 3 more turn(s)
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt, cd 0, READY
  swift: gust_wave, cd 1, READY
  example (illustrative, not advice: W2 is at bearing 324°):
    artificers-cli match preview playtests/r4-m1-neon-vs-tactical-apothecary --wand 1 --aim 344 --power 0.7
    artificers-cli match act playtests/r4-m1-neon-vs-tactical-apothecary --plan '{"steps":[{"cast":{"wand":1,"aim_deg":344,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 1 at 58.0° power 100% from [225, 162]:
  path: [254, 117] [282, 73] [299, 47]
  impact after 16 ticks at [299, 47] on Wood
  closest to W2 (at [362, 259]): 168 px, at [230, 154]
```

## preview

```
preview wand 1 at 60.0° power 100% from [225, 162]:
  path: [252, 116] [279, 71] [294, 47]
  impact after 16 ticks at [294, 47] on Wood
  closest to W2 (at [362, 259]): 168 px, at [230, 154]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [283, 162])
preview wand 1 at 312.0° power 100% from [285, 162]:
  path: [321, 203] [357, 245] [362, 251]
  impact after 13 ticks at [362, 251] on wizard W2
  closest to W2 (at [362, 259]): 8 px, at [362, 251]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [283, 162])
preview wand 1 at 315.0° power 100% from [285, 162]:
  path: [323, 201] [361, 241] [365, 245]
  impact after 13 ticks at [365, 245] on Stone
  closest to W2 (at [362, 259]): 14 px, at [365, 245]
```

> **Playtester reasoning (Turn 4):** Turn 2's mortar + 14 chain explosions knocked W2 down to `69 HP` and into the lower Oil/Water basin (`[362, 259]`, Wet), while W2 oiled W1 on T3 (`56 HP`, Burning + Oiled). Wand 3 is now on cooldown (`cd 3` left; note `--detail brief` confusingly reads `cd 3, on cooldown 3 more turn(s)`). I advance across the center deck to `[285, 162]` and fire 0-CD Wand 1 (`Ember Dart`) downward at `312.0° power 100%` for a direct hit on W2 while trailing Fire toward the basin, then retreat left to `[225, 162]`.

## act seat 1 turn 4

plan: `{"steps":[{"move_to":{"max_ticks":240,"x":285,"y":162}},{"cast":{"aim_deg":312.0,"allow_self_blast":false,"only_if_arrived":true,"power":1.0,"retreat":"left","wand":1}}]}`

```
== seat 1 turn 4: plan accepted (2 steps) ==
your steps:
  1. move_to ok (ended at [283, 162], moved [+58, +0])
  2. cast ok (ended at [285, 162], moved [+0, +0])
after your turn: W1 at [225, 162] hp 56; W2 at [362, 259] hp 57
what happened since:
  T4 W1 moved [225, 162] -> [285, 162] in its action
  T4 W1 cast wand 1 at 312.0° power 100%
  T4 impact [363, 252] on W2
  T4 W2 took 12 Impact (direct hit, by seat 1)
  T4 W1 retreated [285, 162] -> [225, 162]
  T4 chaos resolves
  T4 settled: W1 at [225, 162] hp 56; W2 at [362, 259] hp 57
  T5 round 3 begins
  T5 wind now -0.35
  T5 W2 to act
  T5 W2 stayed at [362, 259] in its action
  T5 W2 cast wand 2 at 64.0° power 100%
  T5 impact [228, 166] on W1
  T5 W1 took 6 Impact (direct hit, by seat 2)
  T5 W2 retreated [362, 259] -> [294, 265]
  T5 chaos resolves
  T5 settled: W1 at [223, 162] hp 50; W2 at [294, 265] hp 57
  T6 W1 took 20 Burn (Burning status)
  T6 W1 to act
hp: W1 56 -> 30 now at [223, 162]; W2 69 -> 57 now at [294, 265]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe playtests/r4-m1-neon-vs-tactical-apothecary
```

## observe seat 1 (turn 6)

```
== seat 1 observation, turn 6 round 3: YOUR TURN ==
{"v":2,"turn":6,"round":3,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.35,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[223,162],"hp":30,"hover":100,"grounded":true,"stains":{"Oiled":66},"status":["Oiled"],"standing_on":"Wood","walk_room":{"left":0,"right":10},"below":"Water, 72 px down","near":["Wood 8 px below","Oil 12 px down-right"],"danger":"low hp"},{"id":"W2","team":"B","pos":[294,265],"hp":57,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Bedrock","rel":{"dx":71,"up":-103,"dist":125,"bearing_deg":305},"los":{"clear":false,"blocked_by":"Wood","at":[227,169]}}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","cooldown":0,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","cooldown":0,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","cooldown":3,"cd":2,"ready":false,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":14},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","cooldown":0,"cd":0,"ready":true,"instant":"Oil stream ~65 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","cooldown":1,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,56,87,67],"cells":44,"near":"W1, 165 px"},{"mat":"Acid","bbox":[100,116,107,127],"cells":44,"near":"W1, 121 px"},{"mat":"Acid","bbox":[192,32,203,43],"cells":44,"near":"W1, 120 px"},{"mat":"Acid","bbox":[308,32,319,43],"cells":44,"near":"W1, 146 px"},{"mat":"Acid","bbox":[396,268,455,271],"cells":44,"near":"W2, 102 px"}],"events":["T5 round 3 begins","T5 wind now -0.35","T5 W2 to act","T5 W2 stayed at [362, 259] in its action","T5 W2 cast wand 2 at 64.0° power 100%","T5 impact [228, 166] on W1","T5 W1 took 6 Impact (direct hit, by seat 2)","T5 W2 retreated [362, 259] -> [294, 265]","T5 chaos resolves","T5 settled: W1 at [223, 162] hp 50; W2 at [294, 265] hp 57","T6 W1 took 20 Burn (Burning status)","T6 W1 to act"]}

YOUR OPTIONS (W1: hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt, cd 0, READY
  wand 2: bouncy + flask[Oil], cd 0, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone], cd 3, on cooldown 2 more turn(s)
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt, cd 0, READY
  swift: gust_wave, cd 1, READY
  example (illustrative, not advice: W2 is at bearing 305°):
    artificers-cli match preview playtests/r4-m1-neon-vs-tactical-apothecary --wand 1 --aim 325 --power 0.7
    artificers-cli match act playtests/r4-m1-neon-vs-tactical-apothecary --plan '{"steps":[{"cast":{"wand":1,"aim_deg":325,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 1 at 56.0° power 100% from [223, 162]:
  path: [253, 118] [283, 75] [304, 47]
  impact after 17 ticks at [304, 47] on Wood
  closest to W2 (at [294, 265]): 128 px, at [228, 155]
```

## preview

```
preview wand 1 at 54.0° power 100% from [223, 162]:
  path: [255, 119] [287, 77] [310, 47]
  impact after 17 ticks at [310, 47] on Wood
  closest to W2 (at [294, 265]): 128 px, at [228, 155]
```

## preview

```
preview wand 1 at 62.0° power 100% from [223, 162]:
  path: [248, 115] [274, 69] [286, 47]
  impact after 16 ticks at [286, 47] on Wood
  closest to W2 (at [294, 265]): 129 px, at [227, 154]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [283, 162])
preview wand 1 at 83.0° power 100% from [285, 162]:
  path: [292, 109] [298, 58] [299, 47]
  impact after 14 ticks at [299, 47] on Wood
  closest to W2 (at [294, 265]): 112 px, at [286, 153]
```

## preview

```
preview wand 1 at 64.0° power 100% from [223, 162]:
  path: [247, 114] [270, 68] [281, 46]
  impact after 15 ticks at [281, 46] on Wood
  closest to W2 (at [294, 265]): 129 px, at [227, 154]
```

## preview

```
preview wand 1 at 65.0° power 100% from [223, 162]:
  path: [246, 114] [269, 67] [275, 22] [270, 9]
  impact after 20 ticks at [270, 9] on Stone
  closest to W2 (at [294, 265]): 129 px, at [227, 154]
```

## preview

```
preview wand 1 at 66.0° power 100% from [223, 162]:
  path: [245, 113] [267, 66] [289, 20] [294, 9]
  impact after 20 ticks at [294, 9] on Stone
  closest to W2 (at [294, 265]): 129 px, at [227, 154]
```

## preview

```
preview wand 1 at 67.0° power 100% from [223, 162]:
  path: [244, 113] [265, 65] [286, 19] [291, 8]
  impact after 20 ticks at [291, 8] on Stone
  closest to W2 (at [294, 265]): 129 px, at [227, 154]
```

## preview

```
preview wand 1 at 64.5° power 100% from [223, 162]:
  path: [246, 114] [270, 67] [275, 24] [267, 8]
  impact after 21 ticks at [267, 8] on Stone
  closest to W2 (at [294, 265]): 129 px, at [227, 154]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [223, 109])
preview wand 1 at 54.0° power 100% from [223, 109]:
  path: [255, 66] [287, 24] [299, 8]
  impact after 15 ticks at [299, 8] on Stone
  closest to W2 (at [294, 265]): 175 px, at [228, 102]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [223, 109])
preview wand 1 at 50.0° power 100% from [223, 109]:
  path: [258, 68] [277, 34] [255, 9]
  impact after 16 ticks at [255, 9] on Stone
  closest to W2 (at [294, 265]): 175 px, at [229, 102]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [223, 109])
preview wand 1 at 46.0° power 100% from [223, 109]:
  path: [261, 71] [285, 47]
  impact after 10 ticks at [285, 47] on Wood
  closest to W2 (at [294, 265]): 174 px, at [229, 103]
```

> **Playtester reasoning (Turn 6):** W2 retreated directly under the intact right overhead chandelier rig (`x=282..322, y=32..47`: Oil + 6×6 Gunpowder Keg + Acid Vat) at `[294, 265]`, while W1 is at `30 HP` (`Oiled`, Burning expired) and Wand 3 still has `cd 2` left. I deliberately test the overhead rig by firing 0-CD Wand 1 (`Ember Dart`) at `64.0° power 100%` into the chandelier's Wood plank (`[281, 46]`), staying on cover at `[223, 162]` — triggering 7 chain explosions from the chandelier down to the center deck Brimstone mound (which unfortunately also spreads fire back onto our Oiled deck on T7!).

## act seat 1 turn 6

plan: `{"steps":[{"cast":{"aim_deg":64.0,"allow_self_blast":false,"only_if_arrived":true,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 1 turn 6: plan accepted (1 steps) ==
your steps:
  1. cast ok (ended at [223, 162], moved [+0, +0])
after your turn: W1 at [223, 162] hp 30; W2 still falling at [294, 260] hp 57 (a 'landed' line follows)
what happened since:
  T6 W1 stayed at [223, 162] in its action
  T6 W1 cast wand 1 at 64.0° power 100%
  T6 impact [282, 45] on Wood
  T6 7 chain explosions r6-7 between [255, 39] and [303, 170] (explosive material set off by fire, sparks or a blast)
  T6 chaos resolves
  T6 settled: W1 at [223, 162] hp 30; W2 still falling at [294, 260] hp 57 (a 'landed' line follows)
  T7 round 4 begins
  T7 wind now -0.29
  T7 W2 to act
  T7 W2 landed at [294, 261]
  T7 W1 took 24 Burn (Inferno: fire on an Oiled coat)
  T7 W1 is now Burning
  T7 W1 took 20 Burn (touching Fire)
  T7 W2 stayed at [294, 261] in its action
  T7 W2 cast wand 1 at 0.0° power 35%
  T7 impact [354, 268] on Ash
  T7 W2 retreated [294, 261] -> [284, 264]
  T7 chaos resolves
  T7 W1 knocked out at [223, 163]
  T7 match over: team B wins
  T7 settled: W1 down; W2 at [284, 264] hp 57
hp: W1 30 -> 0 (down) now at [223, 163]; W2 57 -> 57 now at [284, 264]
MATCH OVER: team B wins (seat 2 bot:tactical). Report your findings (see docs/playtest/llm-playtest.md).
```

