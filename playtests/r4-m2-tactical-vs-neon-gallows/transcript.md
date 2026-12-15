# Match transcript

map `gallows_bridges`, seed 42, seats ["bot:tactical", "llm"], books [Some("ignis"), Some("volta")], hp 120, sim_version 11

## new

```
created match in playtests/r4-m2-tactical-vs-neon-gallows
match gallows_bridges seed 42 | turn 2 round 1 | wind -0.12 | tick 450
  W1 seat 1 (bot:tactical) team A: hp 120/120 at [70, 138]
  W2 seat 2 (llm) team B: hp 50/120 at [508, 127]
  plans accepted [0, 0], rejected [0, 0] (per seat); invariant violations 0; errors 0
NEXT: seat 2 (W2, llm) to act. Run: artificers-cli match observe playtests/r4-m2-tactical-vs-neon-gallows
New to the game? Run: artificers-cli match rules
```

## observe seat 2 (turn 2)

```
== seat 2 observation, turn 2 round 1: YOUR TURN ==
{"v":2,"turn":2,"round":1,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":-0.12,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[70,138],"hp":120,"hover":100,"grounded":true,"standing_on":"Wood","rel":{"dx":-438,"up":-11,"dist":438,"bearing_deg":182},"los":{"clear":false,"blocked_by":"Wood","at":[390,129]},"near":["Wood 8 px below","Oil 24 px below"]},{"id":"W2","team":"B","you":true,"pos":[508,127],"hp":50,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Stone","walk_room":{"left":11,"right":0}}],"wands":[{"slot":1,"modules":["cryo","spark_bolt"],"delivery":"spark_bolt","cooldown":0,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["triple_cast","flask[Water]"],"delivery":"flask","cooldown":1,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":3},{"slot":3,"modules":["knockback_surge","lightning_arc"],"delivery":"lightning_arc","cooldown":1,"cd":0,"ready":true,"instant":"ray up to 140 px along aim","damage":14},{"slot":4,"modules":["spark_bolt","airburst","flask[Water]","on_impact","lightning_arc"],"delivery":"spark_bolt","cooldown":3,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12}],"swift":{"name":"blink_step","cooldown":2,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[88,84,95,95],"cells":44,"near":"W1, 46 px"},{"mat":"Acid","bbox":[256,84,267,95],"cells":44,"near":"W1, 190 px"},{"mat":"Acid","bbox":[416,84,423,95],"cells":44,"near":"W2, 90 px"},{"mat":"Gunpowder","bbox":[164,120,171,127],"cells":16,"near":"W1, 94 px"},{"mat":"Gunpowder","bbox":[252,112,259,119],"cells":16,"near":"W1, 182 px"},{"mat":"Gunpowder","bbox":[340,120,347,127],"cells":16,"near":"W2, 161 px"},{"mat":"ToxicGas","bbox":[372,0,375,3],"cells":1,"near":"W2, 181 px"}],"skyline":[134,134,144,144,144,144,144,144,145,146,72,72,72,135,130,126,126,126,126,126,122,122,131,132,131,131,128,125,121,76,76,76,76,76,76,121,125,128,131,131,132,131,122,122,123,122,124,125,124,130,135,72,72,72,146,145,144,144,144,144,144,144,134,134],"events":["T1 round 1 begins","T1 wind now -0.12","T1 W1 to act","T1 W1 stayed at [142, 119] in its action","T1 W1 cast wand 3 at 40.0° power 100%","T1 impact [371, 112] on W2","T1 W2 took 24 Impact (direct hit, by seat 1)","T1 explosion r14 at [370, 111]","T1 W2 took 8 Blast (blast, by seat 1)","T1 impact [370, 98] on Ember","T1 W2 is now Burning","T1 5 chain explosions r7 between [368, 92] and [377, 124] (explosive material set off by fire, sparks or a blast)","T1 W2 took 17 Blast (chain reaction blast)","T1 W2 took 2 Burn (touching Fire)","T1 W2 took 9 Impact (fall)","T1 W1 retreated [142, 119] -> [70, 138]","T1 chaos resolves","T1 settled: W1 at [70, 138] hp 120; W2 at [508, 127] hp 60","T2 W2 took 10 Burn (Burning status)","T2 W2 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt g=Gunpowder m=Metal o=Oil t=ToxicGas w=Wood ~=Water
  ..............................................t.................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ................................................................
  ..........#w#................wwwwww................#w#..........
  ...........aC................wCoaC.................Ca...........
  ...........aC................wooaa.................Ca...........
  .............................w..................................
  .............................w..................................
  .............................wdggdw.............................
  ...............mmdddgg.....www####www.....ggdddmm..............2
  ##...........wwm####wwwwwwww.######.wwwwwwww####mww...........##
  ##......1..wwwwm#####.......########.......#####mwwww.........##
  dddddddwwwwwwm.m#####.......########.......#####m.mwwwwwwddddddd
  #########CC..m#m#####.......########.......#####m#m..CC#########
  #########oo..m#m#####.......########.......#####m#m..oo#########
  #########CC.~~~m######......########......######m~~~.CC#########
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
local: 1 char = 2x2 px, top-left at [416,95], row 0 is the top. Legend: #=Stone .=Air 2=W2 C=Crystal d=Dirt m=Metal w=Wood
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
  ..............................................2.
  ................................................
  ................................................
  ..........................................####..
  ..........................................####..
  ..........................................####..
  ..........................................####..
  ..........................................####..
  www.............wddddddddddddddddddddddddd####dd
  wwwwwwwwwwwwwwwwwddddddddddddddddddddddddddddddd
  ...wwwwwwwwwwwww.ddddddddddddddddddddddddddddddd
  .......mw........###############################
  .......mm........###############################
  .......mm......#################################
  .......mm......#################################
  .......CC......#################################

YOUR OPTIONS (W2: hover fuel 100):
  wand 1: cryo + spark_bolt (spark_bolt), cooldown 0, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: triple_cast + flask[Water] (flask), cooldown 1, READY; dmg 3, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: knockback_surge + lightning_arc (lightning_arc), cooldown 1, READY; instant: ray up to 140 px along aim
  wand 4: spark_bolt + airburst + flask[Water] + on_impact + lightning_arc (spark_bolt), cooldown 3, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  swift (once a turn, does not end it): blink_step, cooldown 2, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W1 is at bearing 182°):
    artificers-cli match preview playtests/r4-m2-tactical-vs-neon-gallows --wand 1 --aim 162 --power 0.7
    artificers-cli match act playtests/r4-m2-tactical-vs-neon-gallows --plan '{"steps":[{"cast":{"wand":1,"aim_deg":162,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. swift ok: blink_step at 160.0° power 100% (ends at [508, 127])
  2. move_to ok (ends at [372, 117])
preview wand 4 at 168.0° power 100% from [369, 117]:
  path: [316, 106] [263, 97] [240, 95]
  impact after 15 ticks at [240, 95] on Wood
  closest to W1 (at [70, 138]): 175 px, at [240, 95]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. swift ok: blink_step at 160.0° power 100% (ends at [508, 127])
  2. move_to ok (ends at [372, 117])
preview wand 4 at 172.0° power 100% from [369, 117]:
  path: [316, 110] [262, 105] [240, 103]
  impact after 15 ticks at [240, 103] on Wood
  closest to W1 (at [70, 138]): 173 px, at [240, 103]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. swift ok: blink_step at 160.0° power 100% (ends at [508, 127])
  2. move_to ok (ends at [372, 117])
preview wand 1 at 172.0° power 100% from [369, 117]:
  path: [316, 110] [262, 105] [240, 103]
  impact after 15 ticks at [240, 103] on Wood
  closest to W1 (at [70, 138]): 173 px, at [240, 103]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. swift ok: blink_step at 160.0° power 100% (ends at [508, 127])
  2. move_to ok (ends at [372, 117])
preview wand 1 at 165.0° power 100% from [369, 117]:
  path: [317, 104] [266, 93] [318, 82] [370, 73] [422, 65] [475, 58] [509, 54]
  impact after 41 ticks at [509, 54] on nothing: it leaves the map
  closest to W1 (at [70, 138]): 201 px, at [266, 93]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 150.0° power 100% (ends at [372, 117])
preview wand 4 at 162.0° power 100% from [308, 80]:
  path: [257, 64] [205, 49] [154, 36] [103, 24] [51, 13] [0, 3]
  impact after 37 ticks at [0, 3] on nothing: it leaves the map
  closest to W1 (at [70, 138]): 118 px, at [103, 24]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [287, 115])
preview wand 4 at 155.0° power 100% from [285, 114]:
  path: [240, 94]
  impact after 6 ticks at [240, 94] on Wood
  closest to W1 (at [70, 138]): 175 px, at [240, 94]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 65 px from target; hover fuel 100 -> 0 (ends at [302, 122])
preview wand 4 at 185.0° power 100% from [300, 121]:
  path: [284, 122]
  impact after 2 ticks at [284, 122] on Wood
  closest to W1 (at [70, 138]): 214 px, at [284, 122]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 65 px from target; hover fuel 100 -> 0 (ends at [302, 122])
preview wand 4 at 180.0° power 100% from [300, 121]:
  path: [282, 121]
  impact after 3 ticks at [282, 121] on Wood
  closest to W1 (at [70, 138]): 212 px, at [282, 121]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 190.0° power 100% from [315, 69]:
  path: [274, 76]
  impact after 5 ticks at [274, 76] on Wood
  closest to W1 (at [70, 138]): 213 px, at [274, 76]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 186.0° power 100% from [315, 69]:
  path: [261, 75] [257, 75]
  impact after 7 ticks at [257, 75] on Wood
  closest to W1 (at [70, 138]): 197 px, at [257, 75]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 183.0° power 100% from [315, 69]:
  path: [261, 73] [207, 77] [153, 83] [99, 91] [142, 98] [196, 108] [237, 116]
  impact after 41 ticks at [237, 116] on Wood
  closest to W1 (at [70, 138]): 54 px, at [97, 91]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 180.0° power 100% from [315, 69]:
  path: [261, 70] [207, 72] [153, 75] [99, 80] [93, 80]
  impact after 25 ticks at [93, 80] on Wood
  closest to W1 (at [70, 138]): 62 px, at [93, 80]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 180.0° power 55% from [315, 69]:
  path: [285, 70] [256, 72] [226, 75] [196, 80] [167, 85] [137, 92] [107, 101] [77, 110] [48, 121] [18, 133] [12, 135]
  impact after 62 ticks at [12, 135] on Stone
  closest to W1 (at [70, 138]): 23 px, at [63, 116]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 175.0° power 45% from [315, 69]:
  path: [291, 68] [279, 67]
  no impact within 120 ticks (2.0 s); the shot flies on from the last point (--ticks up to 180 looks further)
  closest to W1 (at [70, 138]): 220 px, at [279, 67]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 170.0° power 40% from [315, 69]:
  path: [294, 66] [273, 64] [255, 64]
  no impact within 120 ticks (2.0 s); the shot flies on from the last point (--ticks up to 180 looks further)
  closest to W1 (at [70, 138]): 199 px, at [255, 64]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 184.0° power 95% from [315, 69]:
  path: [264, 73] [239, 75]
  impact after 9 ticks at [239, 75] on Wood
  closest to W1 (at [70, 138]): 180 px, at [239, 75]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 180.0° power 44% from [315, 69]:
  path: [291, 70] [268, 72] [244, 75] [241, 75]
  impact after 19 ticks at [241, 75] on Wood
  closest to W1 (at [70, 138]): 182 px, at [241, 75]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 180.0° power 47% from [315, 69]:
  path: [290, 70] [264, 72] [239, 75] [214, 80] [188, 85] [163, 92] [137, 101] [112, 110] [87, 121] [67, 130]
  impact after 59 ticks at [67, 130] on wizard W1
  closest to W1 (at [70, 138]): 8 px, at [67, 130]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 181.0° power 48% from [315, 69]:
  path: [289, 70] [263, 73] [243, 75]
  impact after 17 ticks at [243, 75] on Wood
  closest to W1 (at [70, 138]): 184 px, at [243, 75]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [372, 117])
  2. swift ok: blink_step at 140.0° power 100% (ends at [372, 117])
preview wand 4 at 172.0° power 75% from [315, 69]:
  path: [275, 64] [235, 60] [195, 58] [155, 57] [141, 57]
  no impact within 120 ticks (2.0 s); the shot flies on from the last point (--ticks up to 180 looks further)
  closest to W1 (at [70, 138]): 107 px, at [141, 57]
```

> **Playtester reasoning (Turn 2, Seat 2 Volta):** Before I even acted, Seat 1 (`bot:tactical` Ignis) landed a Turn-1 Brimstone Mortar + 5 chain explosions + fall + turn-start Burn for **70 HP** (120 → 50 HP) and blasted W2 to the far-right map edge `[508, 127]` with no LOS. Playing Volta's new M1 wand order (`[1] Frost Prism 0 CD, [2] Rainmaker 1 CD, [3] Chain Bolt 1 CD, [4] Thunderhead 3 CD`), I `move_to [370, 120]`, use swift `blink_step` (`140° power 100%`) to teleport mid-air to `[315, 69]` above the central gallows (noting `blink_step` misreports its pre-teleport `[372, 117]` end position and `preview` misreports rising `airburst` shots as `no impact within 120 ticks`), and fire a flat `180° power 47%` Wand 4 (`Thunderhead`) across the roof directly into W1 at `[67, 130]` for 54 HP (`18 Impact + 36 Shock` + Wet), retreating right onto the inner spire.

## act seat 2 turn 2

plan: `{"steps":[{"move_to":{"max_ticks":240,"x":370,"y":120}},{"swift":{"aim_deg":140.0,"power":1.0}},{"cast":{"aim_deg":180.0,"allow_self_blast":false,"only_if_arrived":true,"power":0.47,"retreat":"right","wand":4}}]}`

```
== seat 2 turn 2: plan accepted (3 steps) ==
your steps:
  1. move_to ok (ended at [372, 117], moved [-136, -10])
  2. swift ok: blink_step at 140.0° power 100% (ended at [372, 117], moved [+0, +0])
  3. cast ok (ended at [315, 69], moved [+0, +0])
after your turn: W1 at [69, 138] hp 66; W2 at [386, 117] hp 50
what happened since:
  T2 W2 used swift blink_step (teleports up to 75 px along its aim)
  T2 W2 moved [508, 127] -> [315, 69] in its action
  T2 W2 cast wand 4 at 180.0° power 47%
  T2 impact [66, 131] on W1
  T2 W1 took 18 Impact (direct hit, by seat 2)
  T2 impact [67, 131] on W1
  T2 shot stopped at [67, 0]
  T2 W1 took 36 Shock (touching Electricity)
  T2 W1 is now Wet
  T2 W2 retreated [315, 69] -> [386, 117]
  T2 chaos resolves
  T2 settled: W1 at [69, 138] hp 66; W2 at [386, 117] hp 50
  T3 round 2 begins
  T3 wind now -0.21
  T3 W1 to act
  T3 W1 stayed at [69, 138] in its action
  T3 W1 cast wand 2 at 60.0° power 100%
  T3 impact [387, 110] on W2
  T3 W2 took 6 Impact (direct hit, by seat 1)
  T3 W2 is now Oiled
  T3 W1 retreated [69, 138] -> [16, 137]
  T3 chaos resolves
  T3 settled: W1 at [16, 137] hp 66; W2 at [387, 117] hp 44
  T4 W2 took 20 Burn (Burning status)
  T4 W2 to act
hp: W1 120 -> 66 now at [16, 137]; W2 50 -> 24 now at [387, 117]
NEXT: seat 2 (W2, llm) to act. Run: artificers-cli match observe playtests/r4-m2-tactical-vs-neon-gallows
```

## observe seat 2 (turn 4)

```
== seat 2 observation, turn 4 round 2: YOUR TURN ==
{"v":2,"turn":4,"round":2,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":-0.21,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[16,137],"hp":66,"hover":100,"grounded":true,"stains":{"Wet":100},"status":["Wet"],"standing_on":"Dirt","rel":{"dx":-371,"up":-20,"dist":371,"bearing_deg":183},"los":{"clear":false,"blocked_by":"Wood","at":[283,122]}},{"id":"W2","team":"B","you":true,"pos":[387,117],"hp":24,"hover":100,"grounded":true,"stains":{"Oiled":100},"status":["Oiled"],"standing_on":"Ash","walk_room":{"left":49,"right":64},"near":["Oil 11 px down-left","Wood 14 px below"],"danger":"low hp"}],"wands":[{"slot":1,"modules":["cryo","spark_bolt"],"delivery":"spark_bolt","cooldown":0,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["triple_cast","flask[Water]"],"delivery":"flask","cooldown":1,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":3},{"slot":3,"modules":["knockback_surge","lightning_arc"],"delivery":"lightning_arc","cooldown":1,"cd":0,"ready":true,"instant":"ray up to 140 px along aim","damage":14},{"slot":4,"modules":["spark_bolt","airburst","flask[Water]","on_impact","lightning_arc"],"delivery":"spark_bolt","cooldown":3,"cd":3,"ready":false,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12}],"swift":{"name":"blink_step","cooldown":2,"cd":2,"ready":false},"hazards":[{"mat":"Acid","bbox":[88,84,95,95],"cells":44,"near":"W1, 83 px"},{"mat":"Acid","bbox":[256,84,267,95],"cells":44,"near":"W2, 122 px"},{"mat":"Acid","bbox":[416,84,423,95],"cells":44,"near":"W2, 36 px"},{"mat":"Gunpowder","bbox":[164,120,171,127],"cells":16,"near":"W1, 148 px"},{"mat":"Gunpowder","bbox":[252,112,259,119],"cells":16,"near":"W2, 128 px"}],"events":["T3 wind now -0.21","T3 W1 to act","T3 W1 stayed at [69, 138] in its action","T3 W1 cast wand 2 at 60.0° power 100%","T3 impact [387, 110] on W2","T3 W2 took 6 Impact (direct hit, by seat 1)","T3 W2 is now Oiled","T3 W1 retreated [69, 138] -> [16, 137]","T3 chaos resolves","T3 settled: W1 at [16, 137] hp 66; W2 at [387, 117] hp 44","T4 W2 took 20 Burn (Burning status)","T4 W2 to act"]}

YOUR OPTIONS (W2: hover fuel 100):
  wand 1: cryo + spark_bolt, cd 0, READY
  wand 2: triple_cast + flask[Water], cd 1, READY
  wand 3: knockback_surge + lightning_arc, cd 1, READY
  wand 4: spark_bolt + airburst + flask[Water] + on_impact + lightning_arc, cd 3, on cooldown 3 more turn(s)
  swift: blink_step, cd 2, cd 2 left
  example (illustrative, not advice: W1 is at bearing 183°):
    artificers-cli match preview playtests/r4-m2-tactical-vs-neon-gallows --wand 1 --aim 163 --power 0.7
    artificers-cli match act playtests/r4-m2-tactical-vs-neon-gallows --plan '{"steps":[{"cast":{"wand":1,"aim_deg":163,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 40 px from target; hover fuel 100 -> 21 (ends at [257, 102])
preview wand 1 at 185.0° power 100% from [257, 102]:
  path: [240, 103]
  impact after 2 ticks at [240, 103] on Wood
  closest to W1 (at [16, 137]): 226 px, at [240, 103]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [252, 69])
preview wand 1 at 190.0° power 100% from [250, 69]:
  path: [197, 79] [144, 90] [90, 103] [37, 117] [2, 127]
  impact after 29 ticks at [2, 127] on nothing: it leaves the map
  closest to W1 (at [16, 137]): 13 px, at [11, 124]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [252, 69])
preview wand 1 at 194.0° power 100% from [250, 69]:
  path: [198, 83] [145, 98] [93, 114] [40, 132] [20, 139]
  impact after 27 ticks at [20, 139] on wizard W1
  closest to W1 (at [16, 137]): 4 px, at [20, 139]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: max_ticks (240) used up 78 px from target; hover fuel 100 -> 21 (ends at [257, 102])
preview wand 1 at 188.0° power 100% from [257, 102]:
  path: [240, 104]
  impact after 2 ticks at [240, 104] on Wood
  closest to W1 (at [16, 137]): 226 px, at [240, 104]
```

> **Playtester reasoning (Turn 4, Seat 2 Volta):** W1 countered with a cross-map Oil Pitcher while W2 was Burning, dropping W2 to `24 HP` (`Oiled: 100`, Burning expired). Wand 4 (`cd 3`) and `blink_step` (`cd 2`, printed awkwardly as `cd 2, cd 2 left` in brief options) are on cooldown. I climb onto the central gallows roof `[250, 72]`, fire 0-CD Wand 1 (`Frost Prism`) at `194.0° power 100%` for a direct hit (`12 Impact` + `Chilled`) on W1 at `[20, 139]`, and retreat behind the gallows wall to `[295, 118]` to break LOS — though W1 still banks a low-power Ember Dart into the right gunpowder corbel on T5 to ignite our Oiled coat for lethal.

## act seat 2 turn 4

plan: `{"steps":[{"move_to":{"max_ticks":240,"x":250,"y":72}},{"cast":{"aim_deg":194.0,"allow_self_blast":false,"only_if_arrived":true,"power":1.0,"retreat":{"to":[295,118]},"wand":1}}]}`

```
== seat 2 turn 4: plan accepted (2 steps) ==
your steps:
  1. move_to ok (ended at [252, 69], moved [-135, -48])
  2. cast ok (ended at [250, 69], moved [+0, +0])
after your turn: W1 at [16, 136] hp 54; W2 at [293, 119] hp 24
what happened since:
  T4 W2 moved [387, 117] -> [250, 69] in its action
  T4 W2 cast wand 1 at 194.0° power 100%
  T4 impact [19, 139] on W1
  T4 W1 took 12 Impact (direct hit, by seat 2)
  T4 W1 is now Chilled
  T4 W2 retreated [250, 69] -> [293, 119]
  T4 chaos resolves
  T4 settled: W1 at [16, 136] hp 54; W2 at [293, 119] hp 24
  T5 round 3 begins
  T5 wind now -0.46
  T5 W1 to act
  T5 W1 moved [16, 136] -> [66, 137] in its action
  T5 W1 cast wand 1 at 52.0° power 35%
  T5 impact [332, 131] on Wood
  T5 W1 retreated [66, 137] -> [16, 136]
  T5 chaos resolves
  T5 6 chain explosions r6 between [341, 124] and [345, 126] (explosive material set off by fire, sparks or a blast)
  T5 W2 took 24 Burn (Inferno: fire on an Oiled coat)
  T5 W2 is now Burning
  T5 W2 took 2 Burn (touching Fire)
  T5 W2 knocked out at [293, 119]
  T5 match over: team A wins
  T5 settled: W1 at [16, 136] hp 54; W2 down
hp: W1 66 -> 54 now at [16, 136]; W2 24 -> 0 (down) now at [293, 119]
MATCH OVER: team A wins (seat 1 bot:tactical). Report your findings (see docs/playtest/llm-playtest.md).
```

