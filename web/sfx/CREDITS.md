# Element Sound Credits

These clips are the sounds of the elements and their reactions. `content/element-sounds.ron` selects them.

- **Author and source model:** OpenAI ChatGPT made these sounds for Artificers on 2026-12-22. The model wrote a program
  that calculates each sound with NumPy.
- **Source material:** none. The program uses no samples, no recordings, no trained audio generator and no external sound page.
- **License:** `MIT OR Apache-2.0`, the license of this project.
- **Changes:** `scripts/prepare_element_clips.py` made these files from the source files (WAV, 48 kHz, 24-bit, mono). It adds a
  short fade to the start and the end of each clip that is not a loop.

| Clip | Browser file (`web/sfx/`) | Native file (`crates/client/assets/sfx/`) | Source file | SHA-256 of the source PCM data |
| :--- | :--- | :--- | :--- | :--- |
| `fire_loop` | `fire_loop-f3014e337e.opus` | `fire_loop.ogg` | `element-foley/01-core/fire/fire_loop.wav` | `f627ec26e49a975a76a017d801003139a8c75a0f06d119f4edebf2cbd85b38fa` |
| `fire_burst_1` | `fire_burst_1-2438d810e6.opus` | `fire_burst_1.ogg` | `element-foley/01-core/fire/fire_burst_01.wav` | `c96b57ff271e47b5a9a5b279212b98653f5a63135b6b2ae1a1cca4769f1bc52e` |
| `fire_burst_2` | `fire_burst_2-5f289d7558.opus` | `fire_burst_2.ogg` | `element-foley/01-core/fire/fire_burst_02.wav` | `90d37a52a0cb88d46eb04de1115230089f75c9888a0d995cd79389be3583e4f0` |
| `splash_1` | `splash_1-3a225dbaad.opus` | `splash_1.ogg` | `element-foley/01-core/water/water_splash_01.wav` | `4cb5e8b8b655190d6f9f6573ceb17c753d3d09690a9e90d5d6c44f7518082d65` |
| `splash_2` | `splash_2-9e21dafd9c.opus` | `splash_2.ogg` | `element-foley/01-core/water/water_splash_02.wav` | `62bc5f7a783f1cb0ee025f5b81fda466411abb1ad8688d211449891e986e3bb6` |
| `wave_crash_1` | `wave_crash_1-c9121fffd2.opus` | `wave_crash_1.ogg` | `liquid-foley/water/big_wave_crash_01.wav` | `aa6e1d8772525649fa89ebf3f2845684525c00fe22a75db239c35b12864c1530` |
| `wave_crash_2` | `wave_crash_2-7dd8fefc47.opus` | `wave_crash_2.ogg` | `liquid-foley/water/big_wave_crash_02.wav` | `d95b62d5580705e24e63cef248babb68122cc071ff126124bf72b34cd13f6f45` |
| `water_flow` | `water_flow-ec9ca22b84.opus` | `water_flow.ogg` | `liquid-foley/water/water_flow_small_loop.wav` | `686351994f78be1eae82e18c8568bb680f26dc9c8e64c301f2dd4f07cdc7be33` |
| `water_rush` | `water_rush-7f38ba8b25.opus` | `water_rush.ogg` | `liquid-foley/water/water_flow_big_loop.wav` | `34830dd9e293d5c87294e75b46c1c507feb40b4192a7722f9c8f89dbfa259869` |
| `water_drop_1` | `water_drop_1-fa5e1fe33a.opus` | `water_drop_1.ogg` | `element-foley/04-extras/water_drip_01.wav` | `2a1b20e4d52a7e88152a358b893fc159698a1641d5ca66af75dd978b1897c087` |
| `water_drop_2` | `water_drop_2-6972fce787.opus` | `water_drop_2.ogg` | `element-foley/04-extras/water_drip_02.wav` | `ea49bb167ebee8d00f70056a1e70b1f92dcc77b22f9f37c268fd48fd56f39257` |
| `oil_splash_1` | `oil_splash_1-751b3e6a7b.opus` | `oil_splash_1.ogg` | `liquid-foley/oil/oil_splash_01.wav` | `2ab85a4866560e135fe6f20b09a86825f6a2412dd9883f219ced8db4f58c372c` |
| `oil_splash_2` | `oil_splash_2-053f9b6ed5.opus` | `oil_splash_2.ogg` | `liquid-foley/oil/oil_splash_02.wav` | `f72a3e430811b21c19b2ebf1dee89f8519576319f8153fb30b19d4845fa699f0` |
| `oil_flow` | `oil_flow-334beffe99.opus` | `oil_flow.ogg` | `liquid-foley/oil/oil_flow_loop.wav` | `4a8dce1ca5a5f9877129252788b2fbe618fc4890d3e2346b85446313d8e5ae6e` |
| `thick_splash_1` | `thick_splash_1-362b6a9348.opus` | `thick_splash_1.ogg` | `liquid-foley/thick/thick_plop_01.wav` | `38843ccd83989b6e1df915a72d476d81832d7e3a8272c39ecbe665706b529885` |
| `thick_splash_2` | `thick_splash_2-7fbd931697.opus` | `thick_splash_2.ogg` | `liquid-foley/thick/thick_plop_02.wav` | `b3ecea620d090e78643008fde7a840c323599be2a31f69b5fc8fb19f0e313fe4` |
| `thick_flow` | `thick_flow-49b02a1c84.opus` | `thick_flow.ogg` | `liquid-foley/thick/thick_flow_loop.wav` | `d3c0ba3eba679d6bac3b48335516701f779fd312d322b69ba1df490539176af9` |
| `ice_crackle_1` | `ice_crackle_1-c9e5f42e30.opus` | `ice_crackle_1.ogg` | `element-foley/02-materials/ice/ice_crackle_01.wav` | `d92e441e0f565e78ed1c2fd140aaf22e9858768b420473c7c921acfec6b841f6` |
| `ice_crackle_2` | `ice_crackle_2-b088dc595f.opus` | `ice_crackle_2.ogg` | `element-foley/02-materials/ice/ice_crackle_02.wav` | `77606c7894d8fc5bb3d6fc18e4b353f3a84ea17d613ecd6a391e593786678bb7` |
| `lava_loop` | `lava_loop-0500e47285.opus` | `lava_loop.ogg` | `element-foley/01-core/lava/lava_loop.wav` | `aa1638b32f38901cfc99a98028421b0afd956bdb85d988b027066cc94b3ee368` |
| `steam_loop` | `steam_loop-f006cc4dce.opus` | `steam_loop.ogg` | `element-foley/03-clouds/steam_billow_loop.wav` | `58e4bf1fd1001c317013ad8d235df5468ea23e208760b2e1414c9fdc31f3d026` |
| `steam_quench_1` | `steam_quench_1-5d747de672.opus` | `steam_quench_1.ogg` | `element-foley/01-core/steam/steam_quench_01.wav` | `a62d29f59f426cb10e22383560739a3e9b3c202b2726d7646d9cddf0d3ad8ca1` |
| `steam_quench_2` | `steam_quench_2-8b034a482a.opus` | `steam_quench_2.ogg` | `element-foley/01-core/steam/steam_quench_02.wav` | `b3af9ceaf33a7e5b42000d937cbc85fa397df7284ca0b15b19ceb074ff31123d` |
| `steam_quench_3` | `steam_quench_3-4715cbf392.opus` | `steam_quench_3.ogg` | `element-foley/01-core/steam/steam_quench_03.wav` | `a268e5645de42b7d32083bf6a02247a5f507482312116cfdd2f638c6aee1d66e` |
| `impact_1` | `impact_1-1eef2469b7.opus` | `impact_1.ogg` | `element-foley/01-core/stone/heavy_impact.wav` | `13e2d3f9485e11d4982a049eac33adbd463309dc8511cbe39b90712450742fc1` |
