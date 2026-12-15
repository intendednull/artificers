# Match transcript (joined)

room A7PD2Y at wss://artificers.fly.dev/ws?room=A7PD2Y, seat 2 of ["remote", "llm"], books [Some(""), Some("")], hp 120, seed 10989926233163379172, sim_version 11

## observe seat 2 (turn 2)

```
== seat 2 observation, turn 2 round 1: YOUR TURN ==
{"v":2,"turn":2,"round":1,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":0.25,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[70,138],"hp":120,"hover":100,"grounded":true,"standing_on":"Wood","rel":{"dx":-300,"up":-19,"dist":300,"bearing_deg":184},"los":{"clear":false,"blocked_by":"Wood","at":[286,124]}},{"id":"W2","team":"B","you":true,"pos":[370,119],"hp":120,"hover":100,"grounded":true,"standing_on":"Dirt","walk_room":{"left":25,"right":64},"near":["Wood 22 px right"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","cooldown":0,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","cooldown":0,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","cooldown":3,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":14},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","cooldown":0,"cd":0,"ready":true,"instant":"Oil stream ~65 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","cooldown":1,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[88,84,95,95],"cells":44,"near":"W1, 46 px"},{"mat":"Acid","bbox":[256,84,267,95],"cells":44,"near":"W2, 105 px"},{"mat":"Acid","bbox":[416,84,423,95],"cells":44,"near":"W2, 51 px"},{"mat":"Ember","bbox":[328,144,339,183],"cells":31,"near":"W2, 39 px"},{"mat":"Gunpowder","bbox":[164,120,171,127],"cells":16,"near":"W1, 94 px"}],"events":["T1 round 1 begins","T1 wind now +0.25","T1 W1 to act","T1 W1 stayed at [142, 119] in its action","T1 W1 cast wand 1 at 71.5° power 38%","T1 W1 retreated [142, 119] -> [70, 138]","T1 chaos resolves","T1 impact [342, 122] on Wood","T1 7 chain explosions r6 between [342, 123] and [345, 126] (explosive material set off by fire, sparks or a blast)","T1 settled: W1 at [70, 138] hp 120; W2 at [370, 119] hp 120","T2 W2 to act"]}

YOUR OPTIONS (W2: hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt, cd 0, READY
  wand 2: bouncy + flask[Oil], cd 0, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone], cd 3, READY
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt, cd 0, READY
  swift: gust_wave, cd 1, READY
  example (illustrative, not advice: W1 is at bearing 184°):
    artificers-cli match preview playtests/r4-m3-neon-online-vs-easy --wand 1 --aim 164 --power 0.7
    artificers-cli match act playtests/r4-m3-neon-online-vs-easy --plan '{"steps":[{"cast":{"wand":1,"aim_deg":164,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [287, 115])
preview wand 3 at 135.0° power 100% from [284, 114]:
  path: [257, 96] [240, 102]
  impact after 10 ticks at [240, 102] on Wood
  closest to W1 (at [70, 138]): 173 px, at [240, 102]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [287, 115])
preview wand 3 at 140.0° power 100% from [284, 114]:
  path: [255, 93] [254, 79]
  impact after 12 ticks at [254, 79] on Wood
  closest to W1 (at [70, 138]): 190 px, at [255, 93]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [252, 69])
preview wand 3 at 135.0° power 90% from [249, 69]:
  path: [220, 45] [192, 29] [163, 22] [135, 23] [108, 33] [80, 51] [53, 78] [26, 113] [12, 136]
  impact after 52 ticks at [12, 136] on Stone
  closest to W1 (at [70, 138]): 50 px, at [31, 106]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [252, 69])
preview wand 3 at 145.0° power 95% from [249, 69]:
  path: [214, 49] [179, 38] [144, 34] [110, 40] [75, 54] [42, 76] [8, 107] [2, 113]
  impact after 44 ticks at [2, 113] on nothing: it leaves the map
  closest to W1 (at [70, 138]): 65 px, at [25, 90]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [252, 69])
preview wand 3 at 145.0° power 75% from [249, 69]:
  path: [221, 54] [194, 48] [166, 50] [139, 61] [113, 80] [86, 107] [69, 130]
  impact after 41 ticks at [69, 130] on wizard W1
  closest to W1 (at [70, 138]): 8 px, at [69, 130]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [252, 69])
preview wand 3 at 145.0° power 70% from [249, 69]:
  path: [223, 56] [197, 51] [172, 54] [147, 66] [122, 86] [98, 115] [78, 145]
  impact after 41 ticks at [78, 145] on Wood
  closest to W1 (at [70, 138]): 10 px, at [78, 145]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [252, 69])
preview wand 3 at 150.0° power 75% from [249, 69]:
  path: [220, 57] [190, 53] [162, 58] [133, 71] [105, 92] [77, 122] [71, 130]
  impact after 38 ticks at [71, 130] on wizard W1
  closest to W1 (at [70, 138]): 8 px, at [71, 130]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [252, 69])
preview wand 3 at 155.0° power 75% from [249, 69]:
  path: [218, 59] [188, 58] [157, 66] [128, 81] [98, 106] [74, 131]
  impact after 35 ticks at [74, 131] on wizard W1
  closest to W1 (at [70, 138]): 8 px, at [74, 131]
```

> **Playtester reasoning (Turn 2, live Fly relay):** EasyHost opened by setting off the right inner gunpowder crate (`7 chain explosions r6`) and retreated to `[70, 138]` on the left outer Wood bridge under the hanging Acid Vat. Against `+0.25` rightward wind, I climb onto the central gallows roof (`move_to [250, 72]`), lob Wand 3 (`Brimstone Mortar`, 3 CD) at `145.0° power 75%` for a direct hit on W1 at `[69, 130]` (`48 HP` + Burning + floor collapse), and retreat behind the gallows to `[288, 115]`.

## act seat 2 turn 2

plan: `{"steps":[{"move_to":{"max_ticks":240,"x":250,"y":72}},{"cast":{"aim_deg":145.0,"allow_self_blast":false,"only_if_arrived":true,"power":0.75,"retreat":{"to":[288,115]},"wand":3}}]}`

```
== seat 2 turn 2: plan accepted (2 steps) ==
your steps:
  1. move_to ok (ended at [252, 69], moved [-118, -50])
  2. cast ok (ended at [249, 69], moved [+0, +0])
after your turn: W1 at [71, 172] hp 72; W2 at [278, 111] hp 113
  W2 took 7 Burn (touching Fire)
what happened since:
  T2 W2 moved [370, 119] -> [249, 69] in its action
  T2 W2 cast wand 3 at 145.0° power 75%
  T2 impact [69, 131] on W1
  T2 W1 took 24 Impact (direct hit, by seat 2)
  T2 explosion r14 at [69, 130]
  T2 W1 took 8 Blast (blast, by seat 2)
  T2 W1 is now Burning
  T2 W1 took 15 Burn (touching Fire)
  T2 W2 is now Burning
  T2 W2 took 7 Burn (touching Fire)
  T2 W1 took 1 Burn (touching Ember)
  T2 impact [132, 126] on Dirt
  T2 W2 retreated [249, 69] -> [291, 79], airborne
  T2 chaos resolves
  T2 settled: W1 at [71, 172] hp 72; W2 at [278, 111] hp 113
  T3 round 2 begins
  T3 wind now +0.45
  T3 W1 took 10 Burn (Burning status)
  T3 W1 to act
  T3 W1 stayed at [71, 172] in its action
  T3 W1 cast wand 3 at 76.0° power 100%
hp: W1 120 -> 62 now at [71, 172]; W2 120 -> 113 now at [278, 111]
NEXT: waiting for seat 1 (remote) to play (live room). Run: artificers-cli match status playtests/r4-m3-neon-online-vs-easy --wait 300
```

## observe seat 2 (turn 4)

```
== seat 2 observation, turn 4 round 2: YOUR TURN ==
{"v":2,"turn":4,"round":2,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":0.45,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[66,145],"hp":62,"hover":85,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Ash","rel":{"dx":-212,"up":-34,"dist":214,"bearing_deg":189},"los":{"clear":false,"blocked_by":"Wood","at":[258,114]}},{"id":"W2","team":"B","you":true,"pos":[278,111],"hp":103,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Dirt","walk_room":{"left":15,"right":0},"near":["Wood 20 px left","Gunpowder 22 px left","Acid 22 px up-left"]}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","cooldown":0,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","cooldown":0,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","cooldown":3,"cd":3,"ready":false,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":14},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","cooldown":0,"cd":0,"ready":true,"instant":"Oil stream ~65 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","cooldown":1,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[88,84,95,95],"cells":44,"near":"W1, 54 px"},{"mat":"Acid","bbox":[256,84,267,95],"cells":44,"near":"W2, 19 px"},{"mat":"Acid","bbox":[416,84,423,95],"cells":44,"near":"W2, 138 px"},{"mat":"Fire","bbox":[232,88,243,119],"cells":26,"near":"W2, 35 px"},{"mat":"Ember","bbox":[216,156,231,203],"cells":24,"near":"W2, 65 px"}],"events":["T3 W1 to act","T3 W1 stayed at [71, 172] in its action","T3 W1 cast wand 3 at 76.0° power 100%","T3 impact [192, 132] on Wood","T3 explosion r14 at [191, 131]","T3 impact [191, 117] on Ember","T3 15 chain explosions r6-7 between [166, 121] and [198, 155] (explosive material set off by fire, sparks or a blast)","T3 W1 retreated [71, 172] -> [66, 145]","T3 chaos resolves","T3 settled: W1 at [66, 145] hp 62; W2 at [278, 111] hp 113","T4 W2 took 10 Burn (Burning status)","T4 W2 to act"]}

YOUR OPTIONS (W2: hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt, cd 0, READY
  wand 2: bouncy + flask[Oil], cd 0, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone], cd 3, on cooldown 3 more turn(s)
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt, cd 0, READY
  swift: gust_wave, cd 1, READY
  example (illustrative, not advice: W1 is at bearing 189°):
    artificers-cli match preview playtests/r4-m3-neon-online-vs-easy --wand 1 --aim 169 --power 0.7
    artificers-cli match act playtests/r4-m3-neon-online-vs-easy --plan '{"steps":[{"cast":{"wand":1,"aim_deg":169,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: stuck for 40 ticks 33 px from target (hover fuel used up); hover fuel 100 -> 0 (ends at [253, 105])
preview wand 2 at 150.0° power 100% from [253, 105]:
  path: [244, 94] [238, 97] [244, 95] [248, 97]
  impact after 22 ticks at [248, 97] on wizard W2
  closest to W1 (at [66, 145]): 178 px, at [238, 97]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: stuck for 40 ticks 33 px from target (hover fuel used up); hover fuel 100 -> 0 (ends at [253, 105])
preview wand 2 at 155.0° power 100% from [253, 105]:
  path: [241, 100] [248, 105]
  impact after 9 ticks at [248, 105] on wizard W2
  closest to W1 (at [66, 145]): 178 px, at [238, 98]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: stuck for 40 ticks 33 px from target (hover fuel used up); hover fuel 100 -> 0 (ends at [253, 105])
preview wand 2 at 160.0° power 100% from [253, 105]:
  path: [212, 94] [172, 90] [132, 92] [93, 102] [54, 118] [16, 141] [31, 131] [61, 119] [90, 113] [120, 114] [151, 122] [160, 130]
  impact after 71 ticks at [160, 130] on Dirt
  closest to W1 (at [66, 145]): 26 px, at [56, 120]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to PARTIAL: partial: stuck for 40 ticks 33 px from target (hover fuel used up); hover fuel 100 -> 0 (ends at [253, 105])
preview wand 2 at 165.0° power 100% from [253, 105]:
  path: [211, 98] [170, 97] [129, 103] [89, 116] [48, 136] [12, 134] [42, 124] [72, 121] [103, 124] [111, 132] [88, 149] [81, 156]
  impact after 69 ticks at [81, 156] on Metal
  closest to W1 (at [66, 145]): 16 px, at [62, 129]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [268, 111])
preview wand 2 at 168.0° power 100% from [266, 111]:
  path: [251, 107] [261, 107]
  impact after 9 ticks at [261, 107] on wizard W2
  closest to W1 (at [66, 145]): 177 px, at [240, 108]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [268, 111])
preview wand 2 at 162.0° power 95% from [266, 111]:
  path: [245, 103] [274, 101] [304, 106] [335, 117] [343, 121] [321, 113] [298, 112] [277, 118] [289, 129] [305, 148] [323, 174] [340, 206] [340, 206]
  impact after 73 ticks at [340, 206] on Stone
  closest to W1 (at [66, 145]): 178 px, at [240, 104]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [268, 111])
preview wand 2 at 160.0° power 90% from [266, 111]:
  path: [245, 103] [272, 100] [300, 104] [329, 115] [348, 129] [351, 134]
  impact after 32 ticks at [351, 134] on Stone
  closest to W1 (at [66, 145]): 178 px, at [240, 104]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [303, 76])
  2. move_to PARTIAL: partial: stopped 42 px from target: a drop of more than 60 px, the abyss or a hazard is ahead, and no footing across it within hover reach (0 px with 0 fuel), so it did not try to hover across; hover fuel 79 -> 0 (ends at [268, 110])
preview wand 2 at 168.0° power 95% from [268, 110]:
  path: [228, 105] [188, 107] [149, 116] [157, 115] [186, 113] [217, 118] [226, 121] [204, 118] [182, 122] [163, 124] [141, 122] [139, 122]
  impact after 67 ticks at [139, 122] on Brimstone
  closest to W1 (at [66, 145]): 75 px, at [137, 120]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [300, 81])
  2. hover PARTIAL: partial: sideways movement blocked (moved +6 px across, +40 px up); hover fuel 81 -> 63 (ends at [306, 41])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss) (20 HP fall damage on landing); your retreat will try to reach footing first
preview wand 2 at 155.0° power 100% from [306, 41]:
  path: [267, 27] [228, 19] [190, 18] [152, 24] [114, 36] [77, 55] [41, 82] [5, 114]
  impact after 49 ticks at [5, 114] on nothing: it leaves the map
  closest to W1 (at [66, 145]): 64 px, at [29, 92]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [300, 81])
  2. hover PARTIAL: partial: sideways movement blocked (moved +6 px across, +40 px up); hover fuel 81 -> 63 (ends at [306, 41])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss) (20 HP fall damage on landing); your retreat will try to reach footing first
preview wand 2 at 165.0° power 100% from [306, 41]:
  path: [264, 34] [223, 33] [182, 39] [142, 52] [101, 72] [123, 96] [149, 125] [180, 102] [211, 86] [233, 77] [209, 74] [186, 78] [164, 89] [141, 106] [130, 117]
  impact after 88 ticks at [130, 117] on Brimstone
  closest to W1 (at [66, 145]): 69 px, at [130, 117]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [300, 81])
  2. hover PARTIAL: partial: sideways movement blocked (moved +6 px across, +40 px up); hover fuel 81 -> 63 (ends at [306, 41])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss) (20 HP fall damage on landing); your retreat will try to reach footing first
preview wand 2 at 170.0° power 100% from [306, 41]:
  path: [263, 37] [221, 41] [180, 50] [138, 67] [97, 90] [107, 116] [108, 120] [99, 100] [92, 97] [83, 109] [76, 127] [70, 146]
  impact after 71 ticks at [70, 146] on wizard W1
  closest to W1 (at [66, 145]): 4 px, at [70, 146]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [300, 81])
  2. hover PARTIAL: partial: sideways movement blocked (moved +6 px across, +40 px up); hover fuel 81 -> 63 (ends at [306, 41])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss) (20 HP fall damage on landing); your retreat will try to reach footing first
preview wand 1 at 198.0° power 100% from [306, 41]:
  path: [255, 58] [203, 77] [152, 97] [101, 118] [49, 140] [42, 143]
  impact after 31 ticks at [42, 143] on Dirt
  closest to W1 (at [66, 145]): 11 px, at [58, 137]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [300, 81])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss) (11 HP fall damage on landing); your retreat will try to reach footing first
preview wand 2 at 158.0° power 100% from [300, 81]:
  path: [260, 69] [220, 63] [181, 64] [142, 72] [104, 87] [105, 105] [115, 130] [106, 111] [98, 98] [91, 94] [83, 101] [76, 114] [69, 133] [68, 137]
  impact after 80 ticks at [68, 137] on wizard W1
  closest to W1 (at [66, 145]): 8 px, at [68, 137]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [300, 81])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss) (11 HP fall damage on landing); your retreat will try to reach footing first
preview wand 2 at 152.0° power 100% from [300, 81]:
  path: [262, 65] [224, 55] [187, 52] [150, 56] [113, 66] [112, 81] [139, 105] [150, 117] [129, 99] [109, 89] [99, 85] [105, 88] [112, 98] [119, 115] [119, 117] [114, 107] [109, 104] [105, 108] [101, 119] [98, 136]
  no impact within 120 ticks (2.0 s); the shot flies on from the last point (--ticks up to 180 looks further)
  closest to W1 (at [66, 145]): 33 px, at [98, 136]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [300, 81])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss) (11 HP fall damage on landing); your retreat will try to reach footing first
preview wand 1 at 190.0° power 100% from [300, 81]:
  path: [284, 90] [337, 102] [390, 114] [443, 128] [496, 143] [498, 143]
  impact after 31 ticks at [498, 143] on Dirt
  closest to W1 (at [66, 145]): 208 px, at [266, 87]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. hover ok (ends at [300, 81])
  WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss) (11 HP fall damage on landing); your retreat will try to reach footing first
preview wand 1 at 192.0° power 100% from [300, 81]:
  path: [284, 92] [336, 105] [389, 120] [442, 135] [468, 143]
  impact after 27 ticks at [468, 143] on Dirt
  closest to W1 (at [66, 145]): 207 px, at [266, 88]
```

> **Playtester reasoning (Turn 4, live Fly relay):** W1 is at `62 HP` (`[66, 145]`, Burning) while Wand 3 is on cooldown (`cd 3`). Attempting `move_to [250, 72]` got stuck under the gallows roof, and hovering past it triggered the clear R1 airborne fall warning (`11–20 HP fall damage on landing`). Instead, I hover up-right (`22 ticks` to `[300, 81]`) and bank 0-CD Wand 2 (`bouncy + flask[Oil]`) at `158.0° power 100%` off the left spire directly onto Burning W1 at `[68, 137]` to set up doubled Burning (`20 Burn` on T5) + an Oil/Fire Inferno finish, retreating `hover_right` (which safely snaps onto the gallows roof footing `[271, 69]`).

## act seat 2 turn 4

plan: `{"steps":[{"hover":{"dir":"right","ticks":22}},{"cast":{"aim_deg":158.0,"allow_self_blast":false,"only_if_arrived":true,"power":1.0,"retreat":"hover_right","wand":2}}]}`

```
== seat 2 turn 4: plan accepted (2 steps) ==
your steps:
  1. hover ok (ended at [300, 81], moved [+22, -30])
  2. cast ok (ended at [300, 81], moved [+0, +0])
after your turn: W1 at [66, 145] hp 56; W2 still falling at [271, 87] hp 86 (a 'landed' line follows)
  W2 took 17 Burn (touching Fire)
what happened since:
  T4 W2 moved [278, 111] -> [300, 81] in its action
  T4 W2 cast wand 2 at 158.0° power 100%
  T4 impact [68, 138] on W1
  T4 W1 took 6 Impact (direct hit, by seat 2)
  T4 W1 is now Oiled
  T4 W2 took 17 Burn (touching Fire)
  T4 W2 retreated [300, 81] -> [271, 69]
  T4 chaos resolves
  T4 4 chain explosions r6 between [255, 113] and [257, 115] (explosive material set off by fire, sparks or a blast)
  T4 settled: W1 at [66, 145] hp 56; W2 still falling at [271, 87] hp 86 (a 'landed' line follows)
  T5 round 3 begins
  T5 wind now +0.65
  T5 W1 took 20 Burn (Burning status)
  T5 W1 to act
  T5 W2 landed at [271, 90]
  T5 W2 took 2 Burn (touching Ember)
  T5 W1 stayed at [66, 145] in its action
  T5 W1 cast wand 1 at 85.4° power 54%
hp: W1 62 -> 36 now at [66, 145]; W2 103 -> 84 now at [271, 106]
NEXT: waiting for seat 1 (remote) to play (live room). Run: artificers-cli match status playtests/r4-m3-neon-online-vs-easy --wait 300
```

## observe seat 2 (turn 6)

```
== seat 2 observation, turn 6 round 3: YOUR TURN ==
{"v":2,"turn":6,"round":3,"phase":"Action","you":"W2","your_turn":true,"ticks_left":1200,"wind":0.65,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","pos":[17,137],"hp":36,"hover":90,"grounded":true,"stains":{"Oiled":66},"status":["Oiled"],"standing_on":"Dirt","rel":{"dx":-254,"up":-31,"dist":255,"bearing_deg":187},"los":{"clear":false,"blocked_by":"Brimstone","at":[138,122]}},{"id":"W2","team":"B","you":true,"pos":[271,106],"hp":74,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Ash","walk_room":{"left":32,"right":3},"near":["Acid 16 px up-left","Oil 22 px up-left"],"danger":"Acid 6 px"}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","cooldown":0,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","cooldown":0,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","cooldown":3,"cd":2,"ready":false,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":14},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","cooldown":0,"cd":0,"ready":true,"instant":"Oil stream ~65 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","cooldown":1,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[88,84,95,95],"cells":44,"near":"W1, 82 px"},{"mat":"Acid","bbox":[256,84,267,95],"cells":44,"near":"W2, 11 px"},{"mat":"Acid","bbox":[416,84,423,95],"cells":44,"near":"W2, 145 px"},{"mat":"ToxicGas","bbox":[224,0,235,3],"cells":3,"near":"W2, 109 px"}],"events":["T5 W1 took 20 Burn (Burning status)","T5 W1 to act","T5 W2 landed at [271, 90]","T5 W2 took 2 Burn (touching Ember)","T5 W1 stayed at [66, 145] in its action","T5 W1 cast wand 1 at 85.4° power 54%","T5 W1 retreated [66, 145] -> [17, 137]","T5 chaos resolves","T5 W1's shot left the map at [187, 287] (no impact)","T5 settled: W1 at [17, 137] hp 36; W2 at [271, 106] hp 84","T6 W2 took 10 Burn (Burning status)","T6 W2 to act"]}

YOUR OPTIONS (W2: hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt, cd 0, READY
  wand 2: bouncy + flask[Oil], cd 0, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone], cd 3, on cooldown 2 more turn(s)
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt, cd 0, READY
  swift: gust_wave, cd 1, READY
  example (illustrative, not advice: W1 is at bearing 187°):
    artificers-cli match preview playtests/r4-m3-neon-online-vs-easy --wand 1 --aim 167 --power 0.7
    artificers-cli match act playtests/r4-m3-neon-online-vs-easy --plan '{"steps":[{"cast":{"wand":1,"aim_deg":167,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 1 at 185.0° power 100% from [271, 106]:
  path: [217, 111] [163, 118] [138, 121]
  impact after 15 ticks at [138, 121] on Brimstone
  closest to W1 (at [17, 137]): 122 px, at [138, 121]
```

## preview

```
preview wand 1 at 183.0° power 100% from [271, 106]:
  path: [217, 110] [163, 114] [133, 117]
  impact after 16 ticks at [133, 117] on Brimstone
  closest to W1 (at [17, 137]): 117 px, at [133, 117]
```

## preview

```
preview wand 1 at 181.0° power 100% from [271, 106]:
  path: [217, 108] [163, 111] [109, 115] [55, 120] [1, 127]
  impact after 31 ticks at [1, 127] on nothing: it leaves the map
  closest to W1 (at [17, 137]): 13 px, at [19, 124]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [246, 104])
preview wand 1 at 184.0° power 100% from [243, 104]:
  path: [189, 108] [135, 114] [81, 121] [28, 129] [21, 130]
  impact after 25 ticks at [21, 130] on wizard W1
  closest to W1 (at [17, 137]): 8 px, at [21, 130]
```

> **Playtester reasoning (Turn 6, live Fly relay):** W1 dropped to `36 HP` (`[17, 137]`, `Oiled: 66`) from the doubled Turn-5 Burning tick, and Wand 3 still has `cd 2` left. Because 0-CD Wand 1 (`Ember Dart`) ignores the `+0.65` wind (`wind_pct: 0`), stepping left 25 px to `[243, 104]` opens a clean `184.0° power 100%` shot straight into Oiled W1 for `12 Impact + 24 Inferno = 36 HP` exact lethal KO!

## act seat 2 turn 6

plan: `{"steps":[{"walk":{"dir":"left","px":25}},{"cast":{"aim_deg":184.0,"allow_self_blast":false,"only_if_arrived":true,"power":1.0,"retreat":"stay","wand":1}}]}`

```
== seat 2 turn 6: plan accepted (2 steps) ==
your steps:
  1. walk ok (ended at [246, 104], moved [-25, -2])
  2. cast ok (ended at [243, 104], moved [+0, +0])
after your turn: W1 down; W2 at [243, 104] hp 74
what happened since:
  T6 W2 moved [271, 106] -> [243, 104] in its action
  T6 W2 cast wand 1 at 184.0° power 100%
  T6 impact [20, 130] on W1
  T6 W1 took 12 Impact (direct hit, by seat 2)
  T6 W1 took 24 Burn (Inferno: fire on an Oiled coat)
  T6 W1 is now Burning
  T6 chaos resolves
  T6 W1 knocked out at [16, 137]
  T6 match over: team B wins
  T6 settled: W1 down; W2 at [243, 104] hp 74
hp: W1 36 -> 0 (down) now at [16, 137]; W2 74 -> 74 now at [243, 104]
MATCH OVER: team B wins (seat 2 llm). Report your findings (see docs/playtest/llm-playtest.md).
```

