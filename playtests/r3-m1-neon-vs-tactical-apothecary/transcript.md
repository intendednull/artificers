# Match transcript

map `drowned_apothecary`, seed 11, seats ["llm", "bot:tactical"], books [None, None], hp 120, sim_version 10

## new

```
created match in playtests/r3-m1-neon-vs-tactical-apothecary
match drowned_apothecary seed 11 | turn 2 round 1 | wind -0.19 | tick 450
  W1 seat 1 (llm) team A: hp 88/120 at [116, 119]
  W2 seat 2 (bot:tactical) team B: hp 120/120 at [399, 121]
  plans accepted [0, 0], rejected [0, 0] (per seat); invariant violations 0; errors 0
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe playtests/r3-m1-neon-vs-tactical-apothecary
New to the game? Run: artificers-cli match rules
```

## observe seat 1 (turn 2)

```
== seat 1 observation, turn 2 round 1: YOUR TURN ==
{"v":2,"turn":2,"round":1,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.19,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[116,119],"hp":88,"mana":100,"hover":100,"grounded":true,"standing_on":"Brimstone","walk_room":{"left":3,"right":44},"below":"Oil, 109 px down","near":["Wood 10 px below","Acid 10 px left"],"danger":"Acid 5 px"},{"id":"W2","team":"B","pos":[399,121],"hp":120,"mana":35,"hover":62,"grounded":true,"standing_on":"Wood","below":"Oil, 107 px down","rel":{"dx":283,"up":-2,"dist":283,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Crystal","at":[175,119]},"danger":"Acid 2 px"}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":0,"ready":true,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"instant":"Oil stream ~55 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,56,87,67],"cells":44,"near":"W1, 59 px"},{"mat":"Acid","bbox":[100,116,107,127],"cells":44,"near":"W1, 9 px"},{"mat":"Acid","bbox":[404,116,411,127],"cells":44,"near":"W2, 5 px"},{"mat":"Acid","bbox":[424,56,431,67],"cells":44,"near":"W2, 59 px"}],"events":["T1 W2 to act","T1 W2 stayed at [386, 121] in its action","T1 W2 cast wand 3 at 148.0° power 100%","T1 impact [129, 115] on W1","T1 W1 took 24 Impact (direct hit, by seat 2)","T1 explosion r12 at [130, 115]","T1 W1 took 8 Blast (blast, by seat 2)","T1 impact [130, 7] on Stone","T1 W2 retreated [386, 121] -> [399, 121]","T1 chaos resolves","T1 settled: W1 at [116, 119] hp 88; W2 at [399, 121] hp 120","T2 W1 to act"]}

YOUR OPTIONS (W1: mana 100, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, READY
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  example (illustrative, not advice: W2 is at bearing 0°):
    artificers-cli match preview playtests/r3-m1-neon-vs-tactical-apothecary --wand 1 --aim 20 --power 0.7
    artificers-cli match act playtests/r3-m1-neon-vs-tactical-apothecary --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 3 at 42.0° power 100% from [116, 119]:
  path: [150, 93] [184, 76] [217, 68] [250, 67] [284, 76] [317, 92] [350, 117] [360, 127]
  impact after 44 ticks at [360, 127] on Wood
  closest to W2 (at [399, 121]): 39 px, at [360, 127]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [136, 115])
preview wand 3 at 38.0° power 100% from [138, 115]:
  path: [174, 92] [210, 77] [245, 71] [281, 73] [316, 84] [351, 103] [383, 127]
  impact after 42 ticks at [383, 127] on Wood
  closest to W2 (at [399, 121]): 17 px, at [383, 127]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [136, 115])
preview wand 3 at 44.0° power 100% from [138, 115]:
  path: [171, 88] [203, 70] [236, 60] [268, 59] [300, 66] [332, 81] [364, 105] [386, 127]
  impact after 47 ticks at [386, 127] on Wood
  closest to W2 (at [399, 121]): 13 px, at [386, 126]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [148, 121])
preview wand 3 at 41.0° power 100% from [150, 121]:
  path: [184, 96] [219, 80] [253, 71] [287, 72] [320, 81] [354, 98] [387, 123] [391, 127]
  impact after 43 ticks at [391, 127] on Wood
  closest to W2 (at [399, 121]): 10 px, at [391, 127]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [148, 121])
preview wand 3 at 43.0° power 100% from [150, 121]:
  path: [183, 95] [216, 77] [249, 68] [282, 67] [315, 75] [348, 91] [380, 115] [393, 127]
  impact after 45 ticks at [393, 127] on Wood
  closest to W2 (at [399, 121]): 8 px, at [391, 125]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [156, 121])
preview wand 3 at 42.5° power 100% from [158, 121]:
  path: [192, 95] [225, 78] [258, 69] [291, 68] [324, 76] [357, 92] [390, 117] [394, 121]
  impact after 43 ticks at [394, 121] on wizard W2
  closest to W2 (at [399, 121]): 5 px, at [394, 121]
```

## act seat 1 turn 2

plan: `{"steps":[{"walk":{"dir":"right","px":40}},{"cast":{"aim_deg":42.5,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":1.0,"retreat":"left","wand":3}}]}`

```
== seat 1 turn 2: plan accepted (2 steps) ==
your steps:
  1. walk ok (ended at [156, 121], moved [+40, +2])
  2. cast ok (ended at [158, 121], moved [+0, +0])
after your turn: W1 at [113, 121] hp 88; W2 at [400, 122] hp 69
what happened since:
  T2 W1 moved [116, 119] -> [158, 121] in its action
  T2 W1 cast wand 3 at 42.5° power 100%
  T2 impact [395, 122] on W2
  T2 W2 took 24 Impact (direct hit, by seat 1)
  T2 explosion r12 at [394, 121]
  T2 W2 took 9 Blast (blast, by seat 1)
  T2 W2 is now Burning
  T2 W2 is now Corroding
  T2 impact [394, 9] on Stone
  T2 W1 retreated [158, 121] -> [113, 121]
  T2 chaos resolves
  T2 settled: W1 at [113, 121] hp 88; W2 at [400, 122] hp 69
  T2 wind now -0.12
  T2 W2 took 10 Burn (Burning status)
  T2 W2 took 8 Corrode (Corroding status)
  T3 round 2 begins
  T3 W2 to act
  T3 W2 stayed at [400, 122] in its action
  T3 W2 cast wand 1 at 136.0° power 35%
  T3 impact [116, 127] on W1
  T3 W1 took 12 Impact (direct hit, by seat 2)
  T3 W1 is now Burning
  T3 W1 took 1 Burn (touching Fire)
  T3 W2 retreated [400, 122] -> [402, 120]
  T3 chaos resolves
  T3 settled: W1 at [113, 121] hp 65; W2 at [402, 120] hp 69
  T3 W1 took 10 Burn (Burning status)
  T4 W1 to act
hp: W1 88 -> 65 now at [113, 121]; W2 120 -> 69 now at [402, 120]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe playtests/r3-m1-neon-vs-tactical-apothecary
```

## observe seat 1 (turn 4)

```
== seat 1 observation, turn 4 round 2: YOUR TURN ==
{"v":2,"turn":4,"round":2,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.12,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[113,121],"hp":65,"mana":60,"hover":100,"grounded":true,"stains":{"Burning":50},"status":["Burning"],"standing_on":"Wood","walk_room":{"left":0,"right":47},"below":"Oil, 107 px down","near":["Acid 6 px left","Wood 8 px below"],"danger":"Acid 2 px"},{"id":"W2","team":"B","pos":[402,120],"hp":69,"mana":38,"hover":62,"grounded":true,"stains":{"Burning":25},"standing_on":"Crystal","below":"Oil, 107 px down","rel":{"dx":289,"up":1,"dist":289,"bearing_deg":0},"los":{"clear":false,"blocked_by":"Brimstone","at":[128,121]},"danger":"Acid 2 px"}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":2,"ready":false,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"instant":"Oil stream ~55 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,56,87,67],"cells":44,"near":"W1, 59 px"},{"mat":"Acid","bbox":[100,116,107,127],"cells":44,"near":"W1, 6 px"},{"mat":"Acid","bbox":[424,56,431,67],"cells":44,"near":"W2, 57 px"},{"mat":"Acid","bbox":[404,268,427,271],"cells":14,"near":"W2, 148 px"},{"mat":"Acid","bbox":[432,268,463,271],"cells":14,"near":"W2, 151 px"}],"events":["T3 W2 to act","T3 W2 stayed at [400, 122] in its action","T3 W2 cast wand 1 at 136.0° power 35%","T3 impact [116, 127] on W1","T3 W1 took 12 Impact (direct hit, by seat 2)","T3 W1 is now Burning","T3 W1 took 1 Burn (touching Fire)","T3 W2 retreated [400, 122] -> [402, 120]","T3 chaos resolves","T3 settled: W1 at [113, 121] hp 65; W2 at [402, 120] hp 69","T3 W1 took 10 Burn (Burning status)","T4 W1 to act"]}

YOUR OPTIONS (W1: mana 60, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 2 more turn(s)
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  example (illustrative, not advice: W2 is at bearing 0°):
    artificers-cli match preview playtests/r3-m1-neon-vs-tactical-apothecary --wand 1 --aim 20 --power 0.7
    artificers-cli match act playtests/r3-m1-neon-vs-tactical-apothecary --plan '{"steps":[{"cast":{"wand":1,"aim_deg":20,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [143, 121])
preview wand 1 at 20.0° power 60% from [145, 121]:
  path: [175, 111] [206, 102] [236, 94] [267, 87] [297, 82] [328, 78] [358, 75] [389, 74] [415, 74]
  impact after 54 ticks at [415, 74] on Wood
  closest to W2 (at [402, 120]): 46 px, at [394, 74]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [143, 121])
preview wand 1 at 16.0° power 65% from [145, 121]:
  path: [179, 112] [212, 104] [246, 98] [280, 93] [314, 89] [347, 86] [381, 85] [415, 85] [415, 85]
  impact after 49 ticks at [415, 85] on Wood
  closest to W2 (at [402, 120]): 35 px, at [398, 85]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [143, 121])
preview wand 2 at 42.0° power 100% from [145, 121]:
  path: [177, 96] [210, 78] [242, 66] [274, 61] [307, 63] [339, 72] [371, 87] [404, 109] [413, 127] [412, 110] [407, 97] [401, 91] [396, 91] [391, 98] [385, 112] [381, 127]
  impact after 95 ticks at [381, 127] on Wood
  closest to W2 (at [402, 120]): 9 px, at [409, 113]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [143, 121])
preview wand 1 at 18.0° power 42% from [145, 121]:
  path: [167, 115] [188, 110] [210, 106] [231, 104] [253, 103] [274, 103] [296, 104] [318, 107] [339, 111] [361, 116] [382, 122] [402, 129]
  impact after 72 ticks at [402, 129] on Brimstone
  closest to W2 (at [402, 120]): 8 px, at [397, 127]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [143, 121])
preview wand 1 at 22.0° power 38% from [145, 121]:
  path: [164, 114] [183, 108] [202, 104] [221, 101] [240, 99] [259, 98] [278, 99] [297, 101] [316, 104] [335, 109] [354, 114] [373, 121] [392, 130] [411, 139] [430, 150] [449, 162] [460, 169]
  impact after 100 ticks at [460, 169] on Dirt
  closest to W2 (at [402, 120]): 13 px, at [395, 131]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. walk ok (ends at [143, 121])
preview wand 1 at 12.0° power 50% from [145, 121]:
  path: [171, 116] [198, 113] [224, 110] [251, 109] [277, 109] [303, 111] [330, 114] [356, 118] [383, 123] [397, 126]
  impact after 58 ticks at [397, 126] on wizard W2
  closest to W2 (at [402, 120]): 7 px, at [397, 126]
```

## act seat 1 turn 4

plan: `{"steps":[{"walk":{"dir":"right","px":30}},{"cast":{"aim_deg":12.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":0.5,"retreat":{"to":[140,121]},"wand":1}}]}`

```
== seat 1 turn 4: plan accepted (2 steps) ==
your steps:
  1. walk ok (ended at [143, 121], moved [+30, +0])
  2. cast ok: retreat target [140, 121] is mid-air; retreating to the footing under it at [140, 195] (ended at [145, 121], moved [+0, +0])
after your turn: W1 at [138, 116] hp 65; W2 at [402, 120] hp 57
what happened since:
  T4 W1 moved [113, 121] -> [145, 121] in its action
  T4 W1 cast wand 1 at 12.0° power 50%
  T4 impact [398, 126] on W2
  T4 W2 took 12 Impact (direct hit, by seat 1)
  T4 W1 retreated [145, 121] -> [138, 116]
  T4 chaos resolves
  T4 settled: W1 at [138, 116] hp 65; W2 at [402, 120] hp 57
  T4 wind now -0.03
  T5 round 3 begins
  T5 W2 to act
  T5 W2 stayed at [402, 120] in its action
  T5 W2 cast wand 2 at 56.0° power 90%
  T5 impact [141, 116] on W1
  T5 W1 took 6 Impact (direct hit, by seat 2)
  T5 W1 is now Oiled
  T5 chaos resolves
  T5 settled: W1 at [137, 115] hp 39; W2 at [402, 120] hp 57
  T5 W1 took 20 Burn (Burning status)
  T6 W1 to act
hp: W1 65 -> 39 now at [137, 115]; W2 69 -> 57 now at [402, 120]
NEXT: seat 1 (W1, llm) to act. Run: artificers-cli match observe playtests/r3-m1-neon-vs-tactical-apothecary
```

## observe seat 1 (turn 6)

```
== seat 1 observation, turn 6 round 3: YOUR TURN ==
{"v":2,"turn":6,"round":3,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.03,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[137,115],"hp":39,"mana":63,"hover":100,"grounded":true,"stains":{"Oiled":66},"status":["Oiled"],"standing_on":"Brimstone","walk_room":{"left":24,"right":23},"below":"Oil, 3 px down","near":["Oil 10 px below","Wood 14 px below"]},{"id":"W2","team":"B","pos":[402,120],"hp":57,"mana":43,"hover":100,"grounded":true,"standing_on":"Crystal","below":"Oil, 107 px down","rel":{"dx":265,"up":-5,"dist":265,"bearing_deg":359},"los":{"clear":false,"blocked_by":"Crystal","at":[334,118]},"danger":"Acid 2 px"}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":1,"ready":false,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"instant":"Oil stream ~55 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,56,87,67],"cells":44,"near":"W1, 69 px"},{"mat":"Acid","bbox":[100,116,107,127],"cells":44,"near":"W1, 30 px"},{"mat":"Acid","bbox":[424,56,431,67],"cells":44,"near":"W2, 57 px"},{"mat":"Acid","bbox":[420,268,447,271],"cells":11,"near":"W2, 149 px"},{"mat":"Acid","bbox":[404,268,415,271],"cells":10,"near":"W2, 148 px"}],"events":["T4 wind now -0.03","T5 round 3 begins","T5 W2 to act","T5 W2 stayed at [402, 120] in its action","T5 W2 cast wand 2 at 56.0° power 90%","T5 impact [141, 116] on W1","T5 W1 took 6 Impact (direct hit, by seat 2)","T5 W1 is now Oiled","T5 chaos resolves","T5 settled: W1 at [137, 115] hp 39; W2 at [402, 120] hp 57","T5 W1 took 20 Burn (Burning status)","T6 W1 to act"]}

YOUR OPTIONS (W1: mana 63, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 1 more turn(s)
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  example (illustrative, not advice: W2 is at bearing 359°):
    artificers-cli match preview playtests/r3-m1-neon-vs-tactical-apothecary --wand 1 --aim 19 --power 0.7
    artificers-cli match act playtests/r3-m1-neon-vs-tactical-apothecary --plan '{"steps":[{"cast":{"wand":1,"aim_deg":19,"power":0.7,"retreat":"flee"}}]}'
```

## observe seat 1 (turn 6)

```
== seat 1 observation, turn 6 round 3: YOUR TURN ==
{"v":2,"turn":6,"round":3,"phase":"Action","you":"W1","your_turn":true,"ticks_left":1200,"wind":-0.03,"gravity":1.0,"g_px_per_tick2":0.1875,"sudden_death":{"mode":"LavaTide","starts_round":8,"active":false},"wizards":[{"id":"W1","team":"A","you":true,"pos":[137,115],"hp":39,"mana":63,"hover":100,"grounded":true,"stains":{"Oiled":66},"status":["Oiled"],"standing_on":"Brimstone","walk_room":{"left":24,"right":23},"below":"Oil, 3 px down","near":["Oil 10 px below","Wood 14 px below"]},{"id":"W2","team":"B","pos":[402,120],"hp":57,"mana":43,"hover":100,"grounded":true,"standing_on":"Crystal","below":"Oil, 107 px down","rel":{"dx":265,"up":-5,"dist":265,"bearing_deg":359},"los":{"clear":false,"blocked_by":"Crystal","at":[334,118]},"near":["Wood 8 px below","Acid 8 px down-right"],"danger":"Acid 2 px"}],"wands":[{"slot":1,"modules":["material_trail[Fire]","spark_bolt"],"delivery":"spark_bolt","mana":22,"cd":0,"ready":true,"speed":9.0,"gravity_pct":20,"wind_pct":0,"damage":12},{"slot":2,"modules":["bouncy","flask[Oil]"],"delivery":"flask","mana":20,"cd":0,"ready":true,"speed":7.25,"gravity_pct":100,"wind_pct":100,"damage":6},{"slot":3,"modules":["heavy_mortar","lobbed_bomb","on_impact","flask[Brimstone]"],"delivery":"lobbed_bomb","mana":65,"cd":1,"ready":false,"speed":7.6015625,"gravity_pct":125,"wind_pct":100,"damage":24,"blast_radius":9},{"slot":4,"modules":["material_brush[Oil]","timed_fuse","spark_bolt"],"delivery":"material_brush","mana":33,"cd":0,"ready":true,"instant":"Oil stream ~55 px along aim, 0.7 s; 1.5 s later spark_bolt from its end","damage":4}],"swift":{"name":"gust_wave","mana":10,"cd":0,"ready":true},"hazards":[{"mat":"Acid","bbox":[80,56,87,67],"cells":44,"near":"W1, 69 px"},{"mat":"Acid","bbox":[100,116,107,127],"cells":44,"near":"W1, 30 px"},{"mat":"Acid","bbox":[424,56,431,67],"cells":44,"near":"W2, 57 px"},{"mat":"Acid","bbox":[420,268,447,271],"cells":11,"near":"W2, 149 px"},{"mat":"Acid","bbox":[404,268,415,271],"cells":10,"near":"W2, 148 px"},{"mat":"Acid","bbox":[452,268,463,271],"cells":6,"near":"W2, 156 px"},{"mat":"Acid","bbox":[404,124,411,127],"cells":4,"near":"W2, 4 px"}],"skyline":[158,170,170,170,170,66,66,55,58,66,55,58,66,117,126,122,120,125,128,128,120,117,117,272,272,272,272,175,169,175,175,175,175,175,175,169,175,272,272,272,272,117,117,120,128,128,128,128,128,201,117,66,58,55,66,58,55,66,66,170,170,170,170,158],"events":["T4 W1 moved [113, 121] -> [145, 121] in its action","T4 W1 cast wand 1 at 12.0° power 50%","T4 impact [398, 126] on W2","T4 W2 took 12 Impact (direct hit, by seat 1)","T4 W1 retreated [145, 121] -> [138, 116]","T4 chaos resolves","T4 settled: W1 at [138, 116] hp 65; W2 at [402, 120] hp 57","T4 wind now -0.03","T5 round 3 begins","T5 W2 to act","T5 W2 stayed at [402, 120] in its action","T5 W2 cast wand 2 at 56.0° power 90%","T5 impact [141, 116] on W1","T5 W1 took 6 Impact (direct hit, by seat 2)","T5 W1 is now Oiled","T5 chaos resolves","T5 settled: W1 at [137, 115] hp 39; W2 at [402, 120] hp 57","T5 W1 took 20 Burn (Burning status)","T6 W1 to act"]}
map: 1 char = 8x8 px, top-left at [0,0], row 0 is the top. Legend: #=Stone .=Air 1=W1 2=W2 B=Bedrock C=Crystal a=Acid d=Dirt m=Metal o=Oil w=Wood y=Brimstone ~=Water
  ################################################################
  ######w####w########################################w####w######
  ......w....w........................................w....w......
  ......w....w........................................w....w......
  ......w....w........................................w....w......
  ......w....w........................................w....w......
  ......wC..Cw........................................wC..Cw......
  ......woo.aC........................................Ca.oow......
  .....wwoowaCw......................................wCawooww.....
  ...........w........................................w...........
  ...........w........................................w...........
  ...........w........................................w...........
  ...........w........................................w...........
  ...........w........................................w...........
  ...........wCa...1...Co..................oC.......CCw...........
  ...........waayyyyooooo..................oo#......2aw...........
  ...........wwwwwwwwwwww..................wwwwwwww.yww...........
  ................................................................
  ................................................................
  #..............................................................#
  #..............................................................#
  ddddddd....................mwmmmmmmwm....................ddddddd
  #######....................mmmmmmmmmm....................#######
  #######......................m####m......................#######
  #######......................m####m.............y........#######
  #######.......#####..........m####m..........##yyy.......#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  #######.......#####..........m####m..........#####.......#######
  ######ooooooooo###ooooooooooom####mooooooooooo###ooooooooo######
  ######ooooooooo###ooooooooooom####mooooooooooo###ooooo~ooo######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###~~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###y~~~~~~~~######
  ######~~~~~~~~~###~~~~~~~~~~~~####~~~~~~~~~~~~###yyaaaaaaa######
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
  BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB
local: 1 char = 2x2 px, top-left at [89,83], row 0 is the top. Legend: #=Stone .=Air 1=W1 C=Crystal a=Acid o=Oil w=Wood y=Brimstone
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww............................................
  ..ww....................1.......................
  ..ww...CC..................................CC...
  ..ww.CCaCC..........y................####CCoCC..
  ..ww.Caaaa.........yyyy..............####Coooo..
  ..ww.Caaaa........yyyyyyo..o.oooo..o.o###Coooo..
  ..ww.Caaaa.....yyyyyyyyyyooooooooooooo###Coooo..
  .wwwwCCCCCwwwwyyyyyyyyyyyooooooooooooowwwCCCCCw.
  .wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww.
  .wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww.
  .####......................................####.
  .####......................................####.
  ................................................
  ................................................
  ................................................
  ................................................
  ................................................

YOUR OPTIONS (W1: mana 63, hover fuel 100):
  wand 1: material_trail[Fire] + spark_bolt (spark_bolt), 22 mana, READY; dmg 12, speed 9 px/tick, gravity 20%, wind 0%
  wand 2: bouncy + flask[Oil] (flask), 20 mana, READY; dmg 6, speed 7.25 px/tick, gravity 100%, wind 100%
  wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone] (lobbed_bomb), 65 mana, on cooldown 1 more turn(s); dmg 24, blast r9, speed 7.6015625 px/tick, gravity 125%, wind 100%
  wand 4: material_brush[Oil] + timed_fuse + spark_bolt (material_brush), 33 mana, READY; instant: Oil stream ~55 px along aim, 0.7 s; 1.5 s later spark_bolt from its end
  swift (once a turn, does not end it): gust_wave, 10 mana, READY
  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn
  angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. 60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{"to":[x,y]}
  example (illustrative, not advice: W2 is at bearing 359°):
    artificers-cli match preview playtests/r3-m1-neon-vs-tactical-apothecary --wand 1 --aim 19 --power 0.7
    artificers-cli match act playtests/r3-m1-neon-vs-tactical-apothecary --plan '{"steps":[{"cast":{"wand":1,"aim_deg":19,"power":0.7,"retreat":"flee"}}]}'
```

## preview

```
preview wand 1 at 12.0° power 50% from [137, 115]:
  path: [163, 110] [190, 107] [216, 104] [243, 103] [269, 103] [295, 105] [322, 108] [348, 112] [375, 117] [397, 122]
  impact after 60 ticks at [397, 122] on wizard W2
  closest to W2 (at [402, 120]): 5 px, at [397, 122]
```

## preview

```
preview wand 2 at 38.0° power 100% from [137, 115]:
  path: [171, 92] [206, 76] [240, 67] [274, 64] [308, 68] [343, 79] [377, 97] [399, 112]
  impact after 46 ticks at [399, 112] on wizard W2
  closest to W2 (at [402, 120]): 8 px, at [399, 112]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [240, 154])
preview wand 2 at 30.0° power 85% from [240, 154]:
  path: [272, 139] [304, 132] [325, 130] [301, 136] [277, 149] [253, 168] [231, 164] [207, 154] [183, 151] [159, 155] [135, 165] [111, 182] [87, 206] [63, 237] [63, 271] [63, 271]
  impact after 91 ticks at [63, 271] on Bedrock
  closest to W2 (at [402, 120]): 73 px, at [329, 130]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [240, 154])
preview wand 1 at 20.0° power 60% from [240, 154]:
  path: [270, 144] [301, 135] [329, 128]
  impact after 18 ticks at [329, 128] on Wood
  closest to W2 (at [402, 120]): 73 px, at [329, 128]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [240, 154])
preview wand 2 at 48.0° power 80% from [240, 154]:
  path: [263, 132] [287, 117] [310, 109] [333, 107] [356, 112] [380, 124] [403, 143] [426, 168] [449, 200] [448, 233] [434, 271] [417, 239] [399, 213] [403, 195] [416, 183] [429, 178] [442, 179] [455, 187] [457, 189]
  impact after 110 ticks at [457, 189] on Stone
  closest to W2 (at [402, 120]): 16 px, at [391, 132]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [240, 154])
preview wand 2 at 55.0° power 78% from [240, 154]:
  path: [259, 130] [279, 113] [298, 103] [318, 99] [337, 102] [357, 112] [374, 127] [393, 116] [397, 115]
  impact after 50 ticks at [397, 115] on wizard W2
  closest to W2 (at [402, 120]): 7 px, at [397, 115]
```

## preview

```
your moves (rehearsed on a copy; the match is unchanged):
  1. move_to ok (ends at [240, 154])
preview wand 1 at 25.0° power 50% from [240, 154]:
  path: [264, 143] [289, 134] [313, 126] [326, 120] [301, 114] [277, 110] [253, 107] [228, 105] [204, 105] [179, 105] [155, 107] [130, 111] [106, 115] [96, 117]
  impact after 81 ticks at [96, 117] on Wood
  closest to W2 (at [402, 120]): 72 px, at [330, 121]
```

## act seat 1 turn 6

plan: `{"steps":[{"move_to":{"max_ticks":240,"x":240,"y":160}},{"cast":{"aim_deg":55.0,"allow_self_blast":false,"only_if_arrived":true,"overcast":false,"power":0.78,"retreat":"right","wand":2}}]}`

```
== seat 1 turn 6: plan accepted (2 steps) ==
your steps:
  1. move_to ok (ended at [240, 154], moved [+103, +39])
  2. cast ok (ended at [240, 154], moved [+0, +0])
after your turn: W1 at [287, 162] hp 19; W2 at [402, 120] hp 51
  W1 took 20 Impact (fall)
what happened since:
  T6 W1 moved [137, 115] -> [240, 162] in its action
  T6 W1 cast wand 2 at 55.0° power 78%
  T6 W1 took 20 Impact (fall)
  T6 impact [398, 115] on W2
  T6 W2 took 6 Impact (direct hit, by seat 1)
  T6 W2 is now Oiled
  T6 W1 retreated [240, 162] -> [287, 162]
  T6 chaos resolves
  T6 settled: W1 at [287, 162] hp 19; W2 at [402, 120] hp 51
  T6 wind now +0.12
  T7 round 4 begins
  T7 W2 to act
  T7 W2 stayed at [402, 120] in its action
  T7 W2 cast wand 3 at 112.0° power 65%
  T7 impact [290, 155] on W1
  T7 W1 took 24 Impact (direct hit, by seat 2)
  T7 explosion r12 at [291, 154]
  T7 W1 took 8 Blast (blast, by seat 2)
  T7 impact [291, 7] on Stone
  T7 chaos resolves
  T7 W1 knocked out at [281, 160]
  T7 match over: team B wins
  T7 settled: W1 down; W2 at [402, 120] hp 51
hp: W1 39 -> 0 (down) now at [281, 160]; W2 57 -> 51 now at [402, 120]
MATCH OVER: team B wins (seat 2 bot:tactical). Report your findings (see docs/playtest/llm-playtest.md).
```

## observe seat 1 (turn 7)

```
MATCH OVER: team B wins (seat 2 bot:tactical). Report your findings (see docs/playtest/llm-playtest.md).
```

