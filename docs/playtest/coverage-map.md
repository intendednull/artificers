# QA and playtest coverage map

Living document (AGENTS rule 13). Each QA cycle widens it: move rows from **uncovered** to
**covered**, and record which playtest findings became permanent automated regression tests.
The PM and QA contributors update this table as they add coverage. The Lab runs
with SIM_VERSION 34 and PROTO_VERSION 8, 36 workshop cards and 5 starter spellbooks (Geoclast, Ignis,
Vial, Volta, Zephyr).

## 1. Automated suites (run in `scripts/ci.sh` or the walker)

| Area | Covered by | Notes |
| :--- | :--- | :--- |
| Named spell from crafting through Live Trial | `node scripts/ui-walk.mjs --suites-only tests/ui/real/examples/named-live.json` | Name the seventh custom shortcut Verdigris, check the 14-point price and both waits, cast it on Helix Laboratory with five bots, reach the result and verify the title, element and every timestamp. |
| Live input delivery | `live_trial_six_seats_share_one_connection_without_starving_actions`, `live_trial_bots_move_cast_score_and_both_peers_agree`, `live_trial_pick_leaves_even_on_a_frame_without_a_tick` | Check movement changes, held control refresh, casts and respawns under the normal room limit. Verify one placement in both peers’ logs even if the click arrives between ticks. |
| Jump | `crates/content/tests/jump.rs`; `live_trial_a_jump_starts_at_once_and_lands_once`, `a_hover_tap_shorter_than_a_tick_or_a_frame_still_reaches_one_tick` | Empty and full tank, tap, hold and second press, ledge grace and early press, falls, ropes, liquid, the top edge, a restored match, and a ledge check on all 15 maps. Over an emulated link no jump is lost or doubled, and the picture is measured frame by frame. |
| Casting on the move | `crates/content/tests/momentum.rs`, `live_trial_aim_guide_starts_at_the_predicted_body` | A plain Ball at any power is never caught by its running, jumping or flying caster. Sideways and backwards speed adds nothing, a later release gains nothing, Carry and Warp never add up, and the guide is the real flight. |
| Landings, launches and self-harm in bot matches | `cargo run --release -p harness --example match_census [matches per map]` | Every shipped map, turn-based and Live Trial, same seeds: unnoticed landings, falls' share of damage and knockouts, knockouts by oneself, own direct hits and the highest rise. Compare before and after a movement or launch change. |
| No black frame on a camera change | `node scripts/ui-walk.mjs --live-pick [--mobile] [--query 'blit=sprite&fx=0']`, `scripts/blank-frames.mjs` | Samples the canvas after every rendered frame of the match: wheel zoom, the respawn pick opening and closing, rotation and window resize on desktop, pinch on a phone. `--query` covers the blit modes, the effects off and fractional scaling (`fx=1&intscale=0`: without an explicit `fx`, the saved Pixel Scale setting wins). On the old build all 9 desktop and all 8 phone changes went black; now none do in any of the three blit modes with effects on or off. |
| Held controls under packet loss | `live_trial_held_walk_survives_a_lost_refresh_and_a_lost_release`, `netem_tcp_stall_is_the_send_interval_plus_a_round_trip`; by hand `netem_held_matrix`, `netem_held_client_check`, `scripts/netem-sparse-tcp.sh` | On the whole client at 60 and 7 fps, 40 and 100 ms RTT, lose one refresh a second and every release: a held walk never stops, and a release lands within the refresh, a round trip and 67 ms. The link's stall matches kernel TCP. P2P channels and bot holds are not covered. |
| A page hidden for 30 s in a Live Trial | `ui-walk.mjs --e2e --own-body --hidden-page` on the real relay binary, `live_trial_a_hidden_tab_comes_back_predicted` on an emulated link | Another tab covers the guest's in mid-walk and the browser stops its frames. The relay closes the silent socket after about ten seconds. Back in view, the page rejoins, catches up, draws nothing from a stale prediction and agrees on a later live hash. |
| Refused respawn pick | `live_trial_only_a_refused_pick_with_time_left_says_not_safe`, `a_refused_pick_is_explained_beside_it_until_it_is_answered` | At a 100 ms round trip: an unsafe spot shows "Not safe there" where the player clicked, the prompt stays open and the next pick lands. A second pick after the drop and one that comes too late show nothing. |
| First respawn pick after a rejoin | `live_trial_first_pick_after_a_rejoin_is_placed` | The connection drops while the player is down, at the knockout or inside the pick window. One pick leaves 0 to 1,600 ms after the rejoin, at 40 and 190 ms round trips. It is logged once and placed, never left to the fallback. |
| Own movement drawn ahead of the room | `sim::predict::tests`, `predict_walk`, `play::predict::tests`, `live_trial_own_changes_all_land_in_order`, `live_trial_own_changes_land_again_after_a_reconnect`, `live_trial_own_changes_land_through_a_knockout`, `live_trial_own_body_answers_in_one_frame`, `live_trial_drawing_ahead_changes_no_hit`, `live_trial_aim_guide_starts_at_the_predicted_body`, `live_trial_long_frames_do_not_set_prediction_back`, `juice` guide easing; `live_trial_own_body_holds_through_uneven_frames`, `a_slow_first_round_trip_does_not_stay_in_the_guess`; in a browser `ui-walk.mjs --e2e --own-body` (passes; no rendered walk checks the guide easing yet, which rests on the `juice` tests and stills); by hand `netem_own_matrix` (also with `OWN_UNEVEN=1`), `ca_bench --predict` | Prediction equals the real step on every built-in map and cannot write to the sim. On the whole client, every change lands once and in order through jitter, lost messages, a 300 ms stall, a reconnect and a knockout, two peers keep the same live hashes with prediction on and off, and with it off every drawn body is the sim's. The body is never drawn over 6 px from the room's (walks, falls, a blink, a blast, a respawn), the hits are the same with prediction on and off, and the guide's eased dots never cross a wall. Shared Lab sessions are not predicted. |
| Map selection on a small phone | Mobile Suite L, `lobby_preview_accepts_late_uploads_and_forgets_rejections_on_room_change` | Select a six-spawn map at 800 × 360 with 44 px side insets. Measure the sync badge during the pending state and verify both labels and the tooltip. Check the selected preview and its caption with `--arenas` and `short_phones_leave_room_for_spawn_counts_and_map_advice`. |
| Unscored model drafts | `cargo test -p harness --example league` and `node --test scripts/test-league-pilots.mjs` after building the runner | Check the same display name rules, title and share round trip, hit, blast, size, waits and the reaction map version. Neither test plays a round. |
| Phone network readout | `a_phones_network_readout_never_covers_the_rest_of_a_live_trial_hud`, `checkLiveHud` in the Live Trial walks | The real layout without a browser: nine readouts, three trial states, 800 × 360 and 844 × 390, with and without a cutout. No box may touch another. |
| Live clocks and results | Desktop and phone Suite L, real F and G, `full_tide_stays_visible_through_shield_respawn_and_sync`, `--e2e --final-tide` | Check the clock, heat warning, reduced-flash phone view, elimination, cast log and peer agreement. Respawn and syncing take priority. |
| Drained arenas | `live_full_tide`, `final_tide_tests`, `maximum_fields_and_sticky_charges_cannot_outlast_the_final_tide`, `full_tide_cannot_pay_a_player_for_ambient_burn_or_ko` | Exercise the 450 s Gallows repro, restoration, disabled Sudden Death, simultaneous losses, a shielded pick, departures, dry arena heat and uncredited damage. |
| Spell names in saved books | `--runes names`, `--profile`, `--spell-links` and `--replay` | Follow a custom title through a numbered import, concurrent browser edits, backup restoration, the link and its Undo, then Save + Duel with a blank book name. Compare the live scorecard to the downloaded replay and its builds. The phone route retains the authored starter check. |
| Field chemistry | `elements::tests`, `--element-map`, `gas_render::tests`, `field_contact_thresholds_and_inert_rules_drive_the_solver`, `flooded_field_bounds_ignition_conduction_and_snow_work` | All 784 cell pairs, 14 forms through real reactions and rendering, Steam damage, per-verb thresholds, restore, reaction map and every link at 1280×720, 800×360 and 390×740. |
| Spell titles, import collisions and tab indicators | `--runes names`, `every_workshop_choice_has_player_facing_text`, `spell_status_distinguishes_idle_and_invalid_and_follows_the_recipe`, `imported_names_reserve_space_for_suffixes_and_preserve_all_spell_titles` | Check automatic names after a stage edit, override and clear, authored starters, Idle and invalid explanations. |
| Replay and room labels | `six_maximal_books_and_player_names_fit_all_roster_frames`, `an_older_title_never_costs_the_player_a_book_or_its_pixels`, `a_repaired_legacy_title_stays_editable_in_its_original_slot`, `unnamed_bundle_and_separate_join_keep_their_recipes_and_repair_old_titles`, `real_snapshot_guest_rejects_an_unapproved_same_size_map_and_rejoins_after_disconnect`, `reloaded_guest_rejoins_mid_match_from_stored_token_and_converges` | Try both old profile layouts with damaged titles, current room and share validation, a dynamic seat in an older replay, six full books, late join and a reload with a fresh client. |
| Aiming and comparison | `dock_cast_and_editor_quote_the_same_per_ray_numbers_and_both_clocks`, `rejected_hotkeys_and_dock_clicks_disarm_until_a_ready_choice`, `cooldown_shortcut_drops_touch_paint_before_release_then_swift_needs_a_new_pull`, `aim_warnings` (the league's check), `a_shot_straight_up_in_a_match_shows_its_guide_and_no_warning`, `a_shot_straight_up_shows_its_guide_and_no_warning` | Cover a weak lob, roof, adjacent wall, Split, actual blast damage on both sides of the shockwave boundary, Brush and a rejected choice while charging. |
| Rune gestures (#1273aeca) | `--runes gestures`, `pair_deadline_is_inclusive_consumed_once_and_never_shared_with_another_pointer`, `mobile_long_press_does_not_prime_a_pair_and_only_two_quick_taps_add_a_rune` | Mouse and touch inspect first, pair within 450 ms, drag once. Include a tap whose down and up events reach the same frame. Desktop also checks adding and removing with the keyboard. `five_runes_fit_beside_the_append_target_before_and_after_paging` checks that five occupied tiles and a drop target fit on either side of a longer edit. |
| Lab interaction (#30977b1c, #0eff4e29, #412f22c8) | `--hub` on both layouts, `title_shortcuts_yield_to_remapped_movement_keys` | Check the actual rendered facing on ascent and travel, the nearest prompt above its station and the alternate hint when E is used for movement. |
| Field reach (#d7c79f65) | `persistent_triggers`, `real_disc_union_keeps_holes_and_detached_spills_with_no_interior_seams`, `either_direction_has_marks_at_full_reach_even_in_reduced_flash`, `gas_boundaries_follow_whole_cells_and_the_damage_threshold_on_a_nonstandard_map` | Both well directions, arming, active watch points, stroke thickness, vapor, spill and contact damage. Recheck over dark and bright terrain. |
| Caster movement | `caster_movement`, `carry_names_its_motion_after_a_stage_change_and_activates_force`, `--runes movement` and `--runes lessons` | Each emitter’s Carry motion, 420 static Warp guides checked against arrival, 23 companion and triggered placements, 1,440 angled chains with live corrections, a jet whose target moves away, mid-ride restore, switching stages, hover cancellation, recoil, a jump, seat loss, a later life and one steering ray. |
| Enhancement reach and lifetime (#530de106) | `enhancement_extremes`, `compiled_growth_limits_accept_the_last_unit_and_reject_one_more`, `range_shows_max_only_at_world_span_and_a_free_excess_level_can_be_removed` | A full-budget Ball, contact, preview, clock, price, well cores, both modes, actions in a large field, Sudden Death and restored play. |
| Lab movement (#9f7d830c) | `scaling_the_lab_walk_does_not_accelerate_practice_or_the_world_clock`, `hub_net` | Home movement is twice as fast locally and online. Practice uses ordinary movement. Reject a shared snapshot if the expected movement rules differ. `scripts/test-walk-input.mjs` checks a jump that already reaches the Anvil and movement that crosses it during key release. |
| Browser frame cost | `scripts/perf-side-by-side.mjs --a OLD_DIST --b NEW_DIST --mobile` with `--scene one` and `--scene five`, `--light on` and `--light off` | Drawing instructions per frame for two builds showing identical gas, with the old build against itself as a control. Lighting is fixed and saved with the result, because the game turns it off by itself on slow loads. Software rendering only, so it says nothing about the frame rate of a real phone. |
| Fast Ball visibility | `a_one_tick_hit_is_visible_for_half_a_second_and_the_flash_is_optional`, `full_budget_ball_hits_a_single_cell_wall_before_the_first_frame_ends` | Flight sweeps leave a trace even if no body survived. The optional flash stays separate. Arrival and the last free pixel must agree. |
| [Enhancement load](enhancement-flood.md) (#530de106) | `cargo run -p harness --example enhancement_flood` on native and the same example built for `wasm32-wasip1` under Wasmtime | L Flood, fixed seed, 300 measured ticks per case. Time only the tick. Track median, p99, first cast, largest sampled snapshot and hash after eight restore checks. Asterisk rows exercise larger budgets with a private test tariff. Use `scripts/bench-enhancement-flood.sh` for phase counters and log replay, then `E2E_LIVE_AWAY_MS=5000` with `--e2e --live --arena "Sunken Orchard"` for a browser reconnect. |
| Private feedback | `--feedback`, `relay::feedback`, `scripts/test-feedback-inbox.py` | Real taps and F8, discard, private text, optional details, failed send and receipt. Open and cancel from Wardrobe, World Canvas and the map library while keeping each editor control reachable. Reader fixtures test HTML escaping, pagination and file permissions. |
| Gold threads | `gold_threads_keep_an_open_sky_and_connect_to_the_moving_portal`, 8-frame station tests and both Lab walks | The two fungal patches and their lit joints stay outside the central opening. The moving portal always covers the end of the bronze pipe. |
| Casting bar and Spellcraft | `narrow_names_keep_the_part_that_distinguishes_two_spells`, `focus_meter_tracks_actual_charge_and_bindings`, `walking_into_spellcraft_or_selecting_a_spell_requires_a_fresh_hover`, all 36 card metrics, C/F/G/H/K/Z | Distinct short spell names, charge and hover, untouched pointer after station entry, correct book glyphs and local icons, recipe order and safe-area targets |
| Workshop artwork | `atlas_indices_and_interior_slices_are_stable`, `bench_is_opaque_and_highlights_stay_in_the_two_open_corners` | Center seams remain flat on stretched controls. The two illustrated corners remain outside the recipe and library. |
| Minimum landscape window | G and the real library walk with 800×360 and 44/16/44 insets | Touch-scroll to a clipped seat without changing the roster. Verify 46 px short cards, four full rows, and the 52 px regular layout against the font metrics. |
| Sleeping Sluice | `hub::sluice`, `--hub` desktop and phone, `--shared-lab` | Check a dry backdrop, real water and sand, fixed sill, movement-only workshop, both doorway crossings, Simulator access, independent party presence and reset. |
| Station-only Lab | `an_idle_lab_exposes_only_stations_and_a_duel_requires_the_simulator`, Tab focus test, `assertLabHome`, A/G/H and `--hub` | Back, Escape, phone Options and Profile, Party from the Simulator and no permanent menu buttons. Quick Duel only opens inside the Simulator. |
| Party wake-up | `frozen_ui_keeps_the_last_roster_deadline_rotation_and_revocation` and follow countdown tests | Roster bursts never hide a kick. Deliver current membership before advancing any pending launch countdown. |
| Shared Lab and Practice | `--shared-lab`, `--long` and `--mobile`, coordinator tests and open-session simulations | Independent joins, late snapshots, shared changes during an edit, seat recovery and removal, presence, return from a match and a guarded party switch. The two `six_seats_` tests cover simultaneous and staggered seat requests. |
| First visit | `--welcome` desktop and touch, headless welcome tests, party walk | Name by pointer and Enter, guest fallback, withheld invitations, declined party, storage refusal, reload and the Profile editor. |
| Local Artificer Lab | A, G, `--hub` desktop and touch, client and UI hub tests | Each station by pointer and shortcut, A/D/W, E at the Anvil, the four in-world targets and absence of menu buttons, unobstructed station artwork, thumb movement, 56-pixel targets, suppressed casting and clean Reset Lab, uninterrupted local play with no service request, the world-disabled fallback and held mouse casts in real Practice and Quick Duel. The client test drops the player and 18 consecutive dummies through the floor and casts again after respawn. |
| Mobile Quick Duel | `node --test scripts/test-walk-input.mjs`, `node scripts/ui-walk.mjs --mobile-input gameplay` | Delay input acknowledgements and map readiness, avoid toggling Ready twice, and fail at the missed transition. Start two duels. Use a slingshot in the first and confirm Pass in the second. Check aim, turn handoff and the absence of a player cast. |
| Live Trial (real time) | sim `lives` tests, content `live1_immediate_death_and_win_check`, harness `real_sim_live_trial_reactive_bots_play_a_whole_match_over_the_sequencer`, `artificers-cli live`, suites L (desktop and CompactTouch), real `suite_f_live_trial.json`, `ui-walk --p2p --live`, `ui-walk --e2e --live` | Four lives, the down timer, fallback placement, the shield, snapshot restore while down, play-style choice, no hot seat, seconds on the dock, Sudden Death clock, bots playing 2–6 seats to a winner, and hash agreement across peers, the relay and P2P. The [measurement owners](#measurement-owners) track P2P delay and device runs. |
| Live Trial pick-anywhere respawn (SIM 32, PROTO 7) | sim `lives` tests (window, last-tick pick, simultaneous picks in seat order, restore mid-window, Turn-Based refusal), content `live_trial_shield` (a picked spot in both seat orders), harness `live_respawn_pick`, proto `a_peer_from_before_act_respawn_is_refused_at_hello`, client `live_trial_human_pick_drops_in_over_the_relay`, real `suite_h_live_respawn_pick.json` (desktop click) and `suite_i_live_respawn_pick_phone.json` (touch tap) | No pick during the 2 s knockout beat; 8 s window on the banner; one click or tap drops in at once with the shield and casts nothing; an invalid spot is refused and the window goes on; unpicked seats fall back at 10 s; bots pick every respawn. |
| Live Trial clock | Suite L on both layouts, real `suite_f_live_trial.json`, `suite_g_live_trial_phone.json` and `suite_l_live_clock_off.json` | Measure the timer between banner and lives inside the safe area. Check the transition from 1:30 to 1:28, the SD marker on Gallows Bridges and the infinity symbol with Sudden Death off. Live Trial leaves the phone’s Pass area clear for aiming. Practice keeps its untimed display. |
| Spell wait and price | `content/tests/cooldown_curve.rs`, `cooldown_limits_accept_the_new_ceiling_and_reject_the_next_tick_or_turn`, `node scripts/ui-walk.mjs --runes cooldown` | Cast all 35 starters once per mode and compare both waits with the published table. Check Split, the extra emitter, a dormant branch, a last fractional reduction, the zero-cost Idle tile, refunds, casts and painted strokes. Restore accepts 12 turns or 3,600 ticks and rejects the next value. |
| Live timing previews | `live_cooldown_preview_matches_the_first_cast_with_and_without_purchases`, `live1_cooldowns_global_recovery_and_openings`, `live_tooltips_compare_actual_delays_and_keep_the_turn_rail_intact`, real and scripted Live Trial walks | Compare eight real casts and both Swift delays with the preview. Check the active cooldown levels, first-tick decrement, shared recovery, field and sensor lifetimes, cloud extension and unchanged fuse timing. Inspect the seven spells and Swift in seconds. |
| Live snapshot rejection | `restore_rejects_extreme_signed_motion_and_stamp_bounds_without_arithmetic` | Rejects extreme signed velocity, aim and shape bounds through the full restore path without changing legitimate ticks. |
| Confirmed match results | `a_predicted_finish_waits_for_the_log_before_publishing_a_result`, `a_predicted_draw_cannot_open_post_match_or_escape_to_the_bridge`, `lost_echo_of_the_last_input_still_requires_a_reconnect` | Withhold the last input echo until the leader predicts a draw. Test acceptance and correction. A lost connection must still resume. Compare outcomes, final ticks, confirmed turns and world state after relay reconnect and reload. |
| Relay join timing | Native `relay_e2e` reconnect, reload and rematch tests | The host publishes the room before the guest joins. Each client must receive and acknowledge the expected arena before the game starts. |
| Guest map changes | Native two-peer `lobby_preview_accepts_late_uploads_and_forgets_rejections_on_room_change`, `lobby_preview_releases_terrain_and_title_when_leaving` | Same title, new layout, local document identifiers sent as pending map hashes, delayed bytes, two invalid maps over 120 polls, valid reselect, direct room switch, texture and title disposal. |
| Protected save badge | Profile warning tests and `--profile` | A newer container prompts a reload from the title. A denied read still shows the backup reminder. A late successful write cannot clear a more recent encoding failure. |
| Phone rune labels | Client `every_touch_rune_name_and_weight_fits_at_the_minimum_safe_width` | Shapes the current card names and price captions with Pixelify Sans through Bevy. Checks both axes at 800×360 with 44-pixel left and right insets. |
| Anvil on a phone | Suite Z, touch shelf, grid layout and `toolbar_clears_centered_feedback_pill_with_safe_touch_widths` tests | With both four and six starter books. 24 curated colours, seven book inks, five presets, template select, hex editing, mirrored strokes, edge cells, Undo and Redo, sharing, staging, saving and Cancel. Switch layouts without changing the draft. Toolbar leaves a centered 88 px gap for `btn.feedback.open`. |
| Anvil ink isolation | `every_pair_of_usage_masks_preserves_exact_colours_or_refuses_overflow`, `importing_an_icon_keeps_other_inks_including_black_after_reload`, future-art and full-palette tests | All 16,384 pairs of palette masks. Hidden artwork keeps its indices and RGB. Item codes include only the inks their pixels use. |
| Browser session warning | Profile model tests and `--profile` | A refused store advertises temporary mode before the first edit. Title and all three workshop entry points are checked. On a successful reload the badge clears and the last good copy is intact. |
| Arena-specific first shot | [Guide audit](opening-guides.md), `opening_study --lobby`, `opening_tips --verify` and `duel_angles_require_the_shipped_layout_and_its_physics` | `cargo test -p ui --example opening_tips` casts all 44 numeric hints from each side with current recipes. On the four new arenas, `a_starter_can_trigger_each_landmark_from_either_side` measures real drainage, acid spills, secondary explosions and burning wood. Altered gravity, non-duel and look-alike map cases keep general advice. |
| Belltower Foundry | [Arena report](belltower-foundry.md), `content/tests/belltower.rs`, Foundry replay test, D and Y | Six safe starting positions, molten spill from both sides, 11th tile on both layouts, built-in replay hash and old arena order. |
| World Canvas viewport | `viewport` model tests and suites D and Y, real gallery passes | Zoom to pointer, 1×–16× on all shapes including 768×432, drag Pan without paint or history changes, screen pixel sample and code before, after and after one Undo. Mirroring uses the whole map. |
| Guest map storage | `custom_canvas_sizes_survive_profile_save_and_reload` | Six different map shapes, including both aspect extremes, reloaded byte-for-byte after profile encoding. A temporary browser session must be tested separately. |
| Map dimensions and lobby scale | Content `map_sizes`, UI size tests, D and Y, `lobby_preview_uses_the_validated_map_and_never_a_matching_name` | Presets and custom bounds, clipping, floor, confirmation and Undo, late map arrival, wrong hash, suggested players and phone hints. Browser checks enforce 1:2 and 4:1 display ratios on both layouts. |
| Map code round trips | Canvas and LevelDoc tests plus D, Y, MM-2, `--map-slots` | Read earlier exports, write the current level format, maximum-size grid, misplaced and missing cells, unknown material, oversize paste, placeholder spawns, invalid grid alignment and no draft change on rejection. |
| World Canvas on a phone | Suite Y, G, real gallery, touch model tests | Opt-in editing, validation, tools, materials, stamps, environment, test and reset, slot selection and undo across opened maps. |
| Map gallery | Suites D and H, real gallery and `--map-slots`, `every_real_arena_has_a_valid_editable_copy_with_a_fresh_destination` | All 15 real arenas validate and keep their pixels and spawns across save and reload. Eight saved slots, rename, copy without overwrite, blank, cancelled selection, stale tile and Undo across documents. |
| Match Setup previews | `node scripts/ui-walk.mjs --arenas`, repeat with `--mobile --size 800x360 --safe-area 0,44,16,44` | Measure each map image and control, sample the rendered pixels, page without changing the room, select by keyboard and touch, enter four real maps, return to the Lab and switch to a saved copy. |
| Terrain and movement | `starter_maps::biomes::every_roster_starts_safe_and_each_site_has_a_walk_out`, `maps_are_stable_for_ten_seconds` | At every new spawn, start games with two through six players and check movement in both directions. The Lab flasks and Orchard water stay contained during 600 idle ticks. |
| Multiplayer arena selection | `node scripts/ui-walk.mjs --p2p --live --arena "Helix Laboratory"` and `--e2e --live --arena "Cinder Rail"` | Verify host control, the guest’s acknowledged preview and identical level hashes on arrival. The local relay serves the requested `--dist`. The Live Trial check requires the P2P badge to recover after a temporary Syncing state and compares the live checkpoints. Cinder Rail finished at tick 13,550 after a guest socket drop at tick 632. Both browsers reported 113 checkpoints and the same lives, winner and last live hash. |
| Gallery image scale | `thin_shelves_use_the_sampled_coordinate_and_custom_sky` and `every_starter_has_a_distinct_thumbnail_and_marked_spawns` | Check the 480×270 lobby view and the 240×135 cards separately. Preserve an isolated surface on an odd column, one marker per spawn and distinct scenery for every map. |
| Arena artwork | `same_size_arena_switch_rebinds_only_scenery`, `thin_shelves_use_the_sampled_coordinate_and_custom_sky`, `chooser_follows_option_order_caches_art_and_never_changes_the_lobby` | Change skies between two 512×288 arenas, preserve thin ledges at larger sizes, match custom maps by document and release preview resources. |
| World Canvas revision | [Native snapshot check](../perf/2026-12-14-canvas.md), canvas cache tests and D | Weak grid identity, metadata, spawn ordering, history and independent save validation. |
| Eighth and ninth map | Canvas model tests, D, `ui-walk.mjs --map-slots` | All eight choices, repeated taps, cancel, fresh destination on import, changed target and reload. Model compares documents. Chromium compares all eight preview images. |
| Projectile halos | [Controlled browser comparison](../perf/2026-12-14-projectiles.md), sprite + actor tests | 1–256 live bodies, first frame, glow bounds, no empty-frame churn, sparse IDs and rematch generation. |
| Starter openings | `content` example `opening_study` and [the results](starter-review-2026-12-14.md), juice elevation tests | 16,800 sampled casts, ten authored arenas, both directions and idle controls. All 200 held-out trials for each candidate count opponent and self damage separately. |
| Lobby book and arena | Suites B and G, lobby model tests, client lobby art | Edit the equipped book, cancel an alternate selection, preserve Ready rules. Check all four first-turn trios against authored names and readiness. Ten distinct maps, one texture allocation, custom aspect ratios and unknown hashes. |
| Single-spell links | UI links module, real client catalog test, C + G, `scripts/ui-walk.mjs --spell-links` on both layouts | All rune and material choices, malformed and oversized links, full-page and same-page arrivals, clipboard scope, existing drafts and busy sessions, destination selection, discard, save, reload. |
| Compare your own spell | Suites C and G, UI combo tests and client custom pair test | All 119 alternatives for five distinct runes, repeated materials, idle markers, wrapping at either end, a real three-shot versus four-shot first volley, identical state after re-aim and return, Undo and Back. |
| Touch Wardrobe | Mobile suites W and G, desktop E and H, and UI model tests | Explicit entry, colour and seven custom swatches, four layers, pose, history, rejection and repair, export, stored skin and discard. The client lead owns automated device input coverage. |
| Damaged profiles and newer art | Profile tests, A/E/G, Anvil tests and `ui-walk.mjs --profile` | Denied reads never enable recovery. Original bytes must round-trip. R1 covers newer headers, both differing stamp fields and same-build corruption. Recheck a late tab write between recovery taps and the per-slot notice for unsupported artwork. |
| Practice art | client testbox stage and live image tests | Saved costume changes the image without another cast or hash change. Positive and negative vertical aim point the Focus correctly. Six shape masks stay distinct when colour is removed. |
| Spellcraft with a Party | H, client layout tests, UI-8 | Keep Save & Back and Save + Duel accessible at 1280 × 720. Copy Invite remains accessible while a draft is open. |
| Anvil art and codes | K, UI forge tests and client Anvil texture tests | Painted code round trip, unused-ink stripping, invalid art, preset cloning and undo, handle reuse, exact equipped book and spell glyphs. Match sharing remains separate. |
| Save + Duel | C and G, client local duel tests, UI draft validation | Custom and preset launches, selected recipe in the real match and rematch, no carry into ordinary Quick Duel, invalid drafts, Trial Lab and existing rooms. |
| Powder Mill chain | client post-match highlight regression | Preserve the largest explosion count from the confirmed log on a damage-free round. Damage and self-harm still take priority. |
| Rune pairs and practice aim | UI forge combo tests, client testbox tests, C/G and `--runes` | Partial drafts and preset undo, matching ingredients, actual opening counts, differing pixels, material output and tap direction. All four forks directly reachable. |
| Local saves and backup files | Client profile_store tests, A/E/G and `ui-walk.mjs --profile` | Full reload, two tabs, backup preview, merge and confirmed replacement, device data isolation and unavailable storage. [Details](guest-saves-2026-12-14.md). The client lead owns scripted platform file picker checks. |
| Determinism, native vs wasm (INV-2) | `ci.sh` seeds 1/7/42 hash trails; golden corpus `tests/replays/*.json` (3 matches: 2× duel, 1× 3-player) | Corpus re-recorded once per SIM_VERSION bump |
| Sim invariants under bots | `harness` bot matches; C4 100-match soak (`cargo test -p harness --test c4_soak -- --ignored`) | The harness runs the soak on demand outside CI |
| Cellular automaton / chain reactions | `tests/ca/**` fixtures; `content` C4 tests incl. the 64×64 gunpowder block | |
| Ball, Line and Dig | sim `ball_dig_spins_before_cutting_then_drops_and_hops_once`, `ball_falling_back_through_its_bore_matches_preview`, `ball_bounce_fork_inherits_budget_and_preview_tracks_lead`, client `spell_fx` | Test spin-up, breakthrough, a return through the same bore, 32 children after five splits, reflective terrain and a moving cutting edge. Inspect visibility in a crowded mobile match. |
| Long spell links | `scripts/test-shell-kb.mjs`, `scripts/spell-link-e2e.mjs` | The browser queue accepts a 4,096-character fragment and rejects longer input. The browser walk checks a round trip with 30 Range purchases. |
| Spellcraft practice cavern | client ui_view::testbox tests | Real catalog and UI gestures, rendered pixels, 28 starter casts, invalid slot isolation, reduced flash, manual reset |
| Resized arenas | client match_sync, map_resize, restored_room, replay_custom_sizes, replay-e2e with generated files | 256×160, 512×288, 768×432, 1024×576, same-tick rollback and skipped frames, texture and light bindings |
| Replay viewer | client replay_core_advances, replay_seek_is_bounded, replay_and_scorecard_discard_a_cast, replay_archived_sim18, suites F/G, scripts/replay-e2e.mjs | Canonical rollback, bounded seek, five speeds, player recipes, historical summary, local download and import |
| Timed payloads | content ignis_fuse_keeps_counting_after_landing_and_restores_mid_wait, client wick_shrinks_without_flicker_or_leaving_the_arena | Mid-fuse snapshot, contact, release at tick 90, clipping and both timer lengths |
| Cast guide and aim paths | sim fan_counts and every_short_rail, content complete_volley_preview, UI cast_text_counts and dock_shows_the_emitted_recipe, client aim_marks and exit_chevrons | Trigger groups, all 3,905 short orders over five test runes, live flight of 1/3/5-ray fans, edge and contact markers |
| SIM 18 replay on newer builds | harness replay_compat | Historical ARRP bytes, old-version notice and summary, highlights and builds available without executing the log |
| Shipped Spellcraft library | ui-walk --runes and --runes --mobile | Activate each real card with the pointer, check slot and material, remove it and verify the recipe, weight and wait return unchanged |
| Terrain and gas reactions | content `fluid_exchange` | Water quenches lava into Stone and a steam cloud. Acid on Metal releases Miasma. Steam cast against Ice condenses into Water, including after a mid-cast restore. Stone serves as a control. |
| Offline model brief | `cargo test -p harness --example league` and `node --test scripts/test-league-pilots.mjs` | Check both units of wait, paid and idle levels, physics, mirrored seats and the 15-arena rotation. These checks prepare data without playing a round. |
| League results that mixed guided and blind scripts (2026-12-21) | `node --test scripts/test-league-logs.mjs`, and `a_log_says_whether_its_scripts_were_guided_or_blind` in the league example | Logs record how each side was played. Comparing or totalling a mix is refused, and so is a runner that doesn't say. Needs no build and plays no match. |
| League opponents | `agent::league::tests`, `league_opponents_require_a_deliberate_opt_in`, `dynamic_bot_ownership_sync_creates_and_clears_bots_on_migration` | Compare every map offset with the reference aim and check all three scripts. Default rooms keep ordinary bots with emitter presets. The Spellcraft lead owns a two-browser scripted guest check for opt-in play. |
| Neutral plume and element choice | `neutral_plume_has_no_hazard_and_never_becomes_fuel_during_the_fuse`, `gas_elements_are_vapors_and_acid_erodes_without_leaving_raw_liquid`, `the_cold_plume_freezes_the_pool_at_its_tip` | Check actor effects, flame, corrosion, cold, fuse venting and mid-channel restore in the real simulator. |
| Gas and Liquid contact, SIM 27 | `emitter_spellcraft` gas_size, the_liquid_front, digging_jets, liquid_and_gas_transmute | Compare live plume coverage on 160, 512 and 1,024 px maps. Compare predicted and realized reach, the liquid core between two walls, transformation priority, rubble and mid-stream restore. |
| Enchanted clouds and lasting effects | `sim::gas::tests`, `pips_follow_turns_and_reduced_flash_keeps_the_marker_still` | Check shallow erosion, deposition on contact, electrical discharge, ignition, multi-turn attraction, repeated eruptions and mid-effect restore. Recheck the duration markers during replay seeks. |
| Liquid and spell previews | `every_shipped_liquid_moves_and_follows_the_exposed_surface`, `a_full_price_spell_and_a_free_ball_both_preview` | Seven liquid palettes and the entire book budget in one recipe. Check thin falling streams and deep pools on mobile WebGL2. |
| SIM 25 gas streams and combustion | sim gas tests, content tf_sim_polish and starter_roles, harness large_map_gas_stream_and_fuse_restore_within_wire_budget, client testbox_renders_gas_clouds_and_fuse_eruption | Close cover, pillar wrap and ignition, self-shock, lift, decay, Zephyr 1–7, Large snapshot replay and software clipping. Manually check the Vulkan gas demo and Practice on WebGL2 mobile. |
| SIM 19–22 seven equal shortcuts & gas runes | content starter_roles, live1_lab1, UI C/F/G, agent OBS, client glyph tests | Active weight, all-heavy opener, idle Apex, Clear and Undo, seven keys, art for 58 runes, legal material bindings, gas clouds in observe, and 5th starter spellbook `Zephyr` (PR #20/#24/#27/#30) |
| Six-seat lobby and HUD | six_seat_phone_tags_keep_the_identity_when_names_collide, hot_seat_passes_control_between_local_humans | Skyforge Aqueducts on 844×390 and Acid Catacombs on 1280×720 with three shared human seats, two easy bots and a tactical bot |
| Seven custom colours | Suite E, custom_inks_preserve_earlier_layers, custom_ink_hole, painted_skin_roundtrip_only_shares_pigments_still_in_use | Cross-layer colour reuse, explicit replacement and undo, canonical and legacy codes, private discarded swatches |
| Wardrobe visibility and paint | Suite E, UI wardrobe_coverage, wardrobe_guides, wardrobe_custom_holes and skin_presets, client wardrobe_grid, wardrobe_repair and painted_skin_relay_peers | All 97 core counts, overlapping layers, alpha, custom mask bit order, preset silhouettes, undo and redo, repair dots on editable cells only, desktop profile to phone preview transition and Back without saving |
| Wardrobe in matches | client painted_skin tests, three-seat browser recording | Local, Trial Lab, relay peers, posed body and focus, invalid fallback and no epitaph on automatic upload |
| Mixed spells in clients | client elements, paint, library priority and starter slot four tests, agent bot_terrain | Inactive links, mixed colours, usable standard cards first, S4 breach guidance on exact recipes |
| First-turn starter roles | content starter_roles, starter-review-2026-12-14 | 28 casts and previews, point budgets, construction and terrain gaps |
| Local turn handoff, lobby and Canvas | HUD and lobby model tests, Suites B and D | Incoming local human name, neutral Ready, material labels and safe spawn suggestions |
| SIM 18 free order | sim every_short_rail, content mixed_fork and timed_payload, suites C/G | 3,905 short rails over five rune types, Duel and Live, mixed preview paths, timed group after restore, idle state on both layouts |
| Spellcraft tap order | Suites C and G, taps_fit_modifiers_and_connect_shots_but_drag_is_literal | v22 Bouncy regression, trigger insertion, payload scope, manual drag |
| UI model (headless) | `crates/ui` walk: suites A–F headless, UI-2 coverage, random crawler (UI-3/4/5) | |
| Browser UI, desktop | `scripts/ui-walk.mjs` suites A–F at 1280×720 (also run at 1920×1080 for U2); real-sim Suite F | UI-2 100%, UI-8 layout, UI-10 console errors |
| Relay rooms (browser) | `ui-walk.mjs --relay` (Suite B real relay); `--e2e` two pages: WS drop + reconnect, **page reload rejoin from localStorage** | Also run against the live Fly app after each deploy |
| Mobile landscape (browser) | `ui-walk.mjs --mobile` at 844×390 and 800×360 (touch emulation, portrait gate, `#artificers-kb-bar`, hold pads, slingshot + cancel, pinch-zoom) | CompactTouch layout landed in Mob-1/2/3 |
| Browser QA-Driver (eyes & hands) | `scripts/qa-seat.mjs` + `scripts/qa-seat-smoke.mjs` (`--smoke`): two relay seats play end-to-end via `commands.jsonl` only (real hit-tested mouse/key/touch input, `--turn-timer Unlimited` via real clicks, `screen.png` + raw `ui.md`), desktop 1280×720 + touch 844×390; `scripts/playtest/playtest-seat.mjs` captures full `.artreplay` downloads via CDP and real touch events for the feedback iframe; `replay-index.mjs` builds the artifact index | Ready for live LLM browser playtests (QA5+, runbook `docs/playtest/qa-seat.md`); replay capture verified on a local build |
| P2P (browser) | `scripts/p2p-proof.sh` (CI); `ui-walk.mjs --p2p`: **real Copy / Ctrl+V / Paste**, `#p2p=`, HostLeft, denied clipboard | Chromium only |
| Native online | `harness --features online` `join_e2e` (`artificers-cli host` / `artificers-cli join`) | |
| Relay deploy image | `scripts/stage-deploy.sh --smoke` (local Docker) | Before every deploy |

## 2. Live agent playtests

| Round | Method | Coverage |
| :--- | :--- | :--- |
| QA1–QA2 | `artificers-cli match` CLI, LLM seats (Haiku, Sonnet, Neon) vs bots | Both starter maps, 1v1 |
| QA3 | `artificers-cli match` CLI, Neon vs tactical bot; one online relay match | Both maps; relay host = joiner byte-identical |
| QA4 | `artificers-cli match` CLI, Neon vs tactical bot (incl. seat 2); one online match **on the live deploy** | Pure cooldowns, chain reactions, Volta order |
| QA5 | `scripts/qa-seat.mjs` live rendered Chromium (`--mute-audio`), real CDP mouse/key/touch + `screen.png` vision (`docs/playtest/qa-report-5.md`) | Desktop `1280×720` (**4-player** Relay FFA on `Gallows Bridges` with custom Spellforge book `ChaosPyre`, to Round 18 Rising Lava Tide); Mobile `844×390` touch Relay duel on `Drowned Apothecary`; Spellforge (desktop + mobile), World Canvas (desktop + mobile gate), Pixel Wardrobe (desktop + mobile gate); `Mesh2d` default world blit verified; 0 console errors |

## Measurement owners

[Rule 14](../../AGENTS.md) applies to every measurement. Record the revision, toolchain,
scenario and inputs, command, measured quantity and output location. For visuals, include
the viewport, renderer, input sequence and the frame or event to compare. An agent must
be able to repeat the check from a clean session. An observation can start an investigation.
Keep its coverage open until the check can be reproduced without a person.

| Owner | Repeatable today | Open automation and evidence needed to close it |
| --- | --- | --- |
| Live Trial builder | `--e2e --live` drops a socket while the guest is down. `E2E_LIVE_AWAY_MS=5000` blocks reconnects. `E2E_LIVE_ONLINE=1` also signals network return. | Script real Chrome in a headless Android emulator, exercise LTE and 3G profiles, and record latency distributions and final checkpoint agreement. Investigate rootless network emulation in isolated user and network namespaces. Check P2P host delay separately from relay delay. |
| Client lead | `--mobile`, `--live-pick --mobile` and `--runes movement --mobile` use desktop Chromium with emulated touch. The coverage here includes 844×390 and 800×360 with cutouts. | Automate iOS Safari and Android device runs for native input, browser controls, keyboard, file pickers and restore after backgrounding. Record frame and tick p50/p99, GPU probe pixels and power measurements on identified hardware. Keep emulated timing separate from hardware results. |
| Client lead | `--runes lessons`, `--arenas`, `--hub`, and the cavern framebuffer test exercise actual rendered scenes. | Add scripted frame comparisons for the Lab windows during motion, the Adreno 650 sprite probe, other GPU drivers and the reference laptop. Include camera, material and UI states with each case. |
| Simulation optimizer | `scripts/bench-enhancement-flood.sh`, `ca_bench`, golden replays and Wasmtime comparisons. | Time resync and snapshot assembly under load and publish paired distributions with matching trails. Distinguish a short log replay from a donor transfer. |
| Spellcraft lead | `workshop_matrix`, the scripted starter matches and offline draft checks use the game compiler. | Keep future balance signals tied to the submitted book and script, seed, arena, seats, simulation version and replay. For playtest or UX findings, add a reproducible agent task or a walker assertion before closing the issue. |

Use anonymous aggregate counters for any telemetry. This ledger enables no collection or
uploads. The public repository should contain only sanitized evidence. Agents can rerun the
tests below with disposable profiles, muted browsers and synthetic input.

## 3. Uncovered (widen next)

- **[Lab parallax during movement](known-issues.md#lab-parallax)** — The Lab walks check
  navigation. Add a frame-by-frame visual check while crossing the room in both directions,
  including reversals and the largest offsets, at 1280×720, 844×390 and 800×360 with insets.
  Verify that the moving layer covers the windows, stays inside the Lab and leaves stationary
  scene edges aligned. Compare with the idle frame and exclude animated station pixels.
- **Rendered visual playtests (remaining archetypes)**: QA5 completed the Visual, Mobile Touch, and Creative-UI audit (`1280×720` + `844×390`, `docs/playtest/qa-report-5.md`); a **firewalled Naive First-Timer** seat (no specs / no known-issues) and `800×360` live playtest remain for QA6+.
- **Mobile automation.** The Live Trial builder owns Android emulator and network profiles.
  The client lead owns hardware and iOS Safari runs. See [scope and closure criteria](#measurement-owners).
- **Player counts** above four over the network and 2v2 teams. Six-seat local matches with three human seats and three bots were recorded in the browser on desktop and phone.
- **Multiplayer maps.** The Live Trial builder covers Medium Cinder Rail and Large Sunken Orchard with two relay clients. Repeat across the latency and seat-count matrix.
- **Custom spellbooks across multiplayer transports.** Local Trial Lab covers the seven equal shortcuts. Recheck the same mixed delivery in relay and P2P play.
- **Firefox and Safari.** The client lead owns running the browser and P2P scripts on these engines. The current driver uses Chromium.
- **Long sessions**: rematches, many rooms per Machine, relay memory over hours.
- **Other Sudden Death modes** (Rising Lava Tide reached at Round 18 in QA5; Alchemical Storm / Ceiling Collapse / Arcane Meltdown not yet live-played).

## 3a. Customization and sharing flows (operator addendum to rule 13, 2026-12-12)

Playtests cover the creative UIs, not only matches. Browser eyes-and-hands seats get **real creative tasks**
and report UX friction and confusion as well as bugs; the automated walk suites grow alongside to cover each
flow end to end.

| Flow | Automated today | Agent-playtested | Example creative task for a seat |
| :--- | :--- | :--- | :--- |
| Spellcraft (seven equal shortcuts, shared budget) | Suite C (headless + browser) | **yes (QA5)** — desktop + mobile `844×390`; crafted `ChaosPyre` & played in 4p Relay (`Q5-3`, `Q5-8`) | "Craft a chain reaction and win a duel with it" |
| World Canvas (S/M/L + custom sizes after Map-0/2) | Suite D | **yes (QA5)** — desktop paint/stamp/spawn/save + mobile Play-First gate (`Q5-4`, `Q5-9`) | "Paint a map with a chain-reaction trap and play it" |
| Pixel Wardrobe / Artificer look | Suite E; assembled preview `canvas.wardrobe.preview` (Suite E desktop, Suite G mobile gate; `Q5-5` preview part → `ui::docs` preview tests) | **yes (QA5)** — desktop preset/paint/epitaph/save + mobile Play-First gate (`Q5-5`, `Q5-13`) | "Make an Artificer look and share it with a friend" |
| Profiles: export / import / merge / sync (Prof-1/2) | not built | no | "Import a friend's profile without losing your own" |
| Unified Library Browser, search and filters | not built | no | "Find a Medium map someone shared in your party" |
| 1-click Share, Party Auto-Share | not built (share codes: Suite C/D/E export) | no | "Share your spellbook link; the friend equips it" |
| Community Gallery (publish, browse, remix, report) | not built | no | "Remix a popular map and publish it" |

## 4. Findings that became regression tests

| Finding | Test |
| :--- | :--- |
| Carry and Warp were missing from the six-seat scripted load | `bench_scenarios_run_cleanly_and_deterministically` now includes a homing Blink ride and a returning Warp in the supplemental book. Its all-choice assertion still checks every active workshop variant. |
| A relay check accepted a click from a later knockout after a disconnect | `scripts/test-walk-input.mjs` checks seat, remaining lives, countdown, actual placement tick, a new click and the fallback flag. The room bridge tracks the last placement even while catching up. A slow camera or a control over a candidate must delay the click. |
| Time spent backing off after the network returns can consume the pick window | `node scripts/test-lifecycle.mjs` and `visibility_visible_retries_at_once_with_backoff_reset` check that a visible page wakes its relay session on network return. Repeat the five-second outage with `E2E_LIVE_ONLINE=1` and without it. |
| A phone tap on a player card or Feedback missed the respawn map | `--live-pick --mobile --size 800x360` taps through both targets and checks a far-side pick with a shield and no cast. |
| The desktop preview did not warn a player about losing a book on exit | `the_desktop_workshop_explains_that_edits_expire_before_the_first_save` checks the Lab badge and the first visit to the Anvil. `unavailable_storage_is_visible_before_editing_without_a_storage_write` checks the separate browser backup guidance. |
| A five-seat lobby could start on a four-spawn map | `node scripts/ui-walk.mjs --suites-only tests/ui/real/suite_map_capacity.json` checks a visible warning in both modes and a successful switch to Helix Laboratory. Repeat with `--mobile --size 800x360 --safe-area 0,44,16,44`. `two_squad_seats_need_four_spawns_even_if_the_map_has_three` checks a custom map. |
| A mixed archive applied Warp to a retired delivery and failed its next restore | `live1_lab1::lab1_all_modules_random_custom_spellbooks_roundtrip` pins both Carry and Warp on a split Meteor Orb. `apex_runes_and_meteor_blast_match_artificer_spec` keeps their appended addresses stable. |
| An imported updraft hit the training dummy and left the caster behind | `shared_warp_and_lift_lands_on_clear_ground_and_rises_on_first_play` asserts both the first landing and the following rise. `a_warp_draft_offers_a_landing_without_overriding_manual_aim` checks blocked shots against a real dummy. |
| The backstop obscured Force in the Power comparison | `emitter_lessons_fire_two_distinct_casts_from_the_same_aim` compares actual damage and final displacement from identical starts. |
| QA3 R1 (`move_to` airborne fall damage) | `crates/harness/tests/match_cli.rs` `r1_m1_t6_move_to_lands_safely_and_preview_warns_fall_momentum` (fresh-match form since SIM 11) |
| QA3 R2 (status-damage line order) | `match_cli.rs` `r2_causal_status_damage_and_pre_landing_moved_on_m1_log` |
| QA2 N1/N9/N12 (causal event lines, bounded retreat, off-map shots) | `match_cli.rs` `event_lines_are_causal_and_complete` |
| No real clipboard / reload lost the seat (Fable mobile audit) | `p2p-e2e.mjs` real Copy/Ctrl+V/Paste + denied-clipboard parts; `relay-e2e.mjs` mid-match reload; `relay_e2e.rs` `reloaded_guest_rejoins_mid_match_from_stored_token_and_converges` |
| Crawler UI-5 false positive on re-selecting the active tool | `crates/ui/src/walk.rs` UI-5 rule (c68d9bb) |
| QA4 Q4-1…Q4-8 | Q4F (9f16044): one discriminating test per finding in `crates/sim`, `crates/agent`, `crates/harness` (see `docs/handoff/q4f.md`) |
| Round 2 P0 overkill/post-KO damage inflating Heaviest Hand | `crates/client/src/play.rs` `overkill_and_post_ko_damage_credit_only_remaining_hp` |
| Round 2 self-KO / friendly-fire teammate KO credit | `crates/client/src/play.rs` `self_and_teammate_kos_are_not_credited`; `crates/client/src/replay.rs` `cast_log_knockouts_count_only_opponents` |
| Round 2 Cast Log truncated to last 12 casts | `crates/ui/src/model/replay.rs` `post_match_cast_log_shows_every_entry_including_early_highlights` |
| Round 2 "Acid Acid Geyser" material prefix duplication | `crates/client/src/replay.rs` `rune_chain_does_not_repeat_material_prefix_already_in_module_name`; `crates/ui/src/model/forge.rs` `cast_summary_does_not_repeat_a_material_already_in_the_rune_name` |
| Round 2 new lobbies reset custom Codex to a seat-index preset | `crates/ui/src/model/lobby.rs` `new_room_equips_the_players_codex_and_leaves_bots_and_peers_alone`; `crates/client/src/play.rs` `ordinary_duel_is_unaffected_when_a_preset_duel_closes` |
| Round 2 Runic Anvil snake_case labels, tab casing, Book copy, invalid Save & Back | `crates/ui/src/model/forge.rs` `rune_labels_and_filter_tabs_are_title_case`, `taps_fit_modifiers_and_connect_shots_but_drag_is_literal`, `save_and_duel_never_launches_over_an_invalid_draft_or_over_trial`; `crates/ui/src/model/forge/combos.rs` `combo_use_copy_names_the_codex`; suites C/G; `crates/client/src/ui_view/tooltip.rs` |
| Round 2 Party Practice hard-reset on party code rotation | Deferred design decision — see `docs/playtest/known-issues.md` §2 (server hangout rebinding + kicked-member eviction; existing security tests cover retirement) |
| Round 2 mobile feedback chars=0 (harness touch gesture) | `scripts/playtest/playtest-seat.mjs` real touch events in `iframeTap`; verified on local build with 844×390 touch seat |
| PR #25 playtest tooling polish (S-1/S-2/S-3/S-4/V-1/V-2) | `scripts/playtest/strategy-kit.mjs`, `strategy-ctl.mjs`, `replay-index.mjs`, `CONTROLS.md` |
| PR #29 solo sandbox hover recovery & F8 modifier/modal guards | `crates/sim`, `crates/ui`, `crates/client` regression tests |
| Wave 5 RQA-1 duplicate join WebSocket & RQA-2 transient rejoin token wipe | `crates/ui/src/model/lobby.rs` `join_confirm_ignores_duplicate_submit_while_pending`; `crates/client/src/play.rs` `join_ignores_duplicate_request_while_connecting_same_room`, `rejoin_keeps_seat_alive_on_transient_reconnect_and_only_clears_on_terminal_failure` |
| Wave 5 mobile Anvil `btn.anvil.clear` vs `btn.feedback.open` overlap (`844×390`) | `crates/client/src/ui_view/view/touch_anvil.rs` `toolbar_clears_centered_feedback_pill_with_safe_touch_widths` |
| Wave 5 F2 `pickHighGround()` targeting map ceilings / ignoring hover reach | `scripts/playtest/strategy-kit.mjs` `pickHighGround()` headroom, `minSurfaceY`, `obs.map`, and `hover`-bounded `maxRise` filters + Node unit test |
| The room's message limit dropped most bot inputs and some casts in Live Trials | `cargo nextest run -p proto --test live_input_rate` drives a host's seat and two bots at 60 Hz for a minute, and a host with five bots spamming casts, at the real defaults and checks that every cast plays. It also checks refusal over the per-seat limit, isolation of other seats and the general bucket, a host change, a relay handoff and an open-session epoch reset. |

### Emitter workshop, SIM 26

* `cargo test -p content --test emitter_spellcraft --test fluid_exchange` exercises the common budget, long spells, recovery, custom stencil codec and scaling, Brush range and width, Dig versus plain Line, triggered Liquid, vapor exchange and save/restore.
* `cargo test -p sim reaction_at_the_gas_boundary_cannot_become_miasma_after_restore` covers skipped edge cells in the shared gas buffer. The wider regression is `lab1_all_modules_random_custom_spellbooks_roundtrip`.
* `node scripts/ui-walk.mjs --runes focused` exercises pointer placement, shape editing, page navigation, tuning and a terminal split. Repeat with `--mobile --size 800x360` for touch emulation. The client lead owns scripted device input. The later SIM 33 matrix covers ordered rune pairs.
* `saved_codex_reopens_without_replacing_other_spells_with_a_preset`, `consecutive_levels_move_together_and_keep_their_price_and_link` and `bounce_hints_distinguish_terminal_splits_from_endpoint_releases` check stored drafts, tuning and contextual trigger hints.
* `six_large_stencils_fit_start_and_join_batches_reserve_space_for_strokes` checks the 4 KiB wire budget for seven-recipe books with many stencil rows.

#### Local verification for SIM 26

The emitter pass used the flake with `rustc 1.97.1 (8bab26f4f 2026-07-14)`. These are targeted checks on the feature branch. The reference replays were re-recorded with `cargo run -p harness --bin artificers-cli -- replay record-corpus tests/replays` and verified with the harness.

| Check inside the flake | Result |
| --- | --- |
| `cargo test -p proto -p sim -p content -p harness --no-fail-fast -- --skip lab1_restore_mutation_fuzzer_50000 --skip ten_thousand_random_legal_books_cast_in_flood_scene_hold_invariants` | 517 passed, 5 ignored, 2 filtered out |
| `cargo test -p client -p ui --no-fail-fast -- --test-threads=1` | 503 passed, 3 ignored |
| `cargo test -p agent` | 52 passed, 1 ignored |
| `cargo clippy -p sim -p content -p proto -p agent -p ui --lib -- -D warnings` | Passed |
| `node scripts/ui-walk.mjs --runes focused` at 1280×720 | Mouse workflow passed |
| `node scripts/ui-walk.mjs --runes focused --mobile --size 800x360` | Touch workflow passed after reserving space above the stencil grid |

The browser checks use muted headless Chromium. A full 50,000-case snapshot mutation run and a 70,000-cast flood remain outside this pass. A separate generator validates 10,000 complete books against the budget. The client lead owns automated device touch. The Live Trial builder owns the paired network runs.

### SIM 27 workshop sweep

With `rustc 1.97.1 (8bab26f4f 2026-07-14)` in the flake, `cargo test -p ui -p sim -p content -p harness -p client -p agent -p proto --no-fail-fast -- --skip lab1_restore_mutation_fuzzer_50000 --skip ten_thousand_random_legal_books_cast_in_flood_scene_hold_invariants` passed 1,118 tests, with 9 ignored and 2 filtered. Re-recording the replay corpus is required before comparing the SIM 27 snapshot trails.

* `cargo test -p harness --test workshop_matrix -- --nocapture` exercises 25 emitter and material bindings, 1,750 single modifiers, 122,500 ordered modifier pairs and 3,750 linked emissions. It checks 128,025 launches and 2,477 restore continuations. Most paired recipes are checked for the first four ticks. This tests that compositions run and preview safely. It cannot rate their usefulness or guarantee that every delayed effect is readable.
* `cargo test -p content --test emitter_spellcraft --test gas_condensation` covers actual material and vapor behavior, Power per ray, blast scaling, inactive refunds, pulse spacing, freehand reach, delayed proximity detonation and saved stencils.
* `cargo test -p ui` checks editor and palette prices, reasons for inactive runes, all gas options, the import boundary, and direct and blast numbers on later emitters.
* `node --test scripts/test-league-pilots.mjs` checks the catalog, draft identities, diagnostics, round isolation and frozen submissions. Use the runner built as described in the league README. No live or simulated contest starts.

### SIM 28 regression checks

* `workshop_matrix` compares the complete compiled cast with and without each purchase. It checks 2,072 paid and 453 free bindings, 3,750 links and every ordered pair of modifiers. It also checks that a late peer and a fresh match agree on the fallback for retired components.
* `one_surface_prefers_transmute_then_shatter_then_dig_in_any_order` checks 32 casts on the same wall. It compares every cell, every rune’s activation, the complete compiled spell and its cost against the winning effect alone.
* `quenched_lava_and_water_gas_share_channel_tint_and_scald` uses real pixel reactions and real casts. It checks the fluid channel, GPU material tag, practice tint and damage against a dry target.
* `prepared_aim_matches_the_first_live_preview_across_the_starter_library` compares the trajectory and impact of each starter recipe at four launch settings. The Tactical search compiles each ready recipe once per position.
* `workshop_spells_open_ready_on_every_key_and_recover_after_casting` checks that every key starts ready in turn and live modes. `lab1_stroke_timers_and_respawn_follow_weight_across_storage_arrays` distinguishes the archived opening rule from the workshop behavior on respawn.

### SIM 29 library

Tested in the flake with `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

* `cargo test -p harness --test workshop_matrix -- --nocapture` covers 118,925 launches and previews, including 112,225 ordered modifier pairs and 5,000 links. It checks 2,394 snapshot continuations. The purchase audit compares 2,021 paid bindings and 479 explained free choices.
* `cargo test -p content --test sb1_random_books` exercises 10,000 generated books with 70,000 casts in flooded arenas. The maximum observed body count on the two sizes was 76 of 256.
* `cargo run -p harness --example reaction_map -- --check` compares every directed cell rule with the generated version. All 215 checkpoints in three golden replays must agree. This is an offline comparison. It does not switch the live solver.
* `cargo test -p content --test sticky_fuses --test persistent_triggers` covers stacked charges, host movement and removal, long timers across turns, liquid movement, cloud decay, tripwires and field expiry. Snapshot checks compare subsequent world hashes. Five simultaneous jets exercise the global limit of 4,096 tracked pixels.
* `cargo test -p content --test emitter_spellcraft` checks Split purchase limits, fan and ring geometry, independent rebound splits, sensor reach and timer values. `workshop_matrix` checks all 100 material and rune bindings on each of 25 starting emitters and all 5,000 trigger links, including unsupported branches.
* `cargo test -p client -p ui` passed 328 client tests and 213 UI tests, with three ignored. The 18 practice tests include independent field and cloud timers after six seconds, stone removal by each Dig emitter and actual frame comparisons of 40 casts across the 20 lessons. The trap and fuse comparisons check when water first appears. Set `SPELL_PAIR_FRAMES` to a new empty directory for 160×120 RGBA captures at 60 Hz.
* `cargo test -p content --test live1_lab1 lab1_restore_mutation_fuzzer_50000 -- --nocapture` exercised 50,000 mutations. Restore refused 46,407. Each of the other 3,593 passed the immediate checks and 600 subsequent ticks.
* `cargo test -p sim -p proto -p relay --lib` passed 75 simulation, 41 protocol and 29 relay checks. The real-simulation tests in `live2_lab2_real_sim_e2e` passed both the two-player Live Trial and the open-session recovery scenarios.
* The native and `wasm32-wasip1` CLI checks in `scripts/ci.sh` matched all 60 samples from seeds 1, 7 and 42 and all 215 golden replay samples with Wasmtime 45.0.2. `cargo test -p harness --test map_sizes_determinism inv2_native_vs_wasm_sml_and_extremes -- --ignored` also passed across XS, Tall, Small, Wide, Medium and Large maps.
* `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `scripts/check-deps.sh`, `scripts/check-wasm-bindgen.sh` and `scripts/license-audit.sh --check` passed.
* `node --test scripts/test-league-pilots.mjs` passed all four offline checks. The packet includes exact records of all 300 archived duels. Tests check the distance cutoffs for a single eligible key, mixed model identities and frozen submissions. No new round ran.
* `cargo test -p harness --test bots --test tf2_geoclast_bot` passed all ten checks. The Geoclast fixtures verify Brush, Dig and authored stamps. These are controller and determinism tests, with no competition rankings.
* The workshop has 34 cards, 39 raw variants and 20 practice comparisons. Use `node scripts/ui-walk.mjs --runes focused` with a local web build, then repeat with `--mobile --size 800x360`. Check all 13 elemental plumes, shape costs, Split controls, delayed trigger hints, the comparison buttons and bounds.
* The same walk supports a targeted `--runes` section. Use `rail`, `cascade`, `elements`, `split`, `timing`, `lessons` or `library`. With no section it runs the complete workflow and places and removes every card.
* `node scripts/ui-walk.mjs --spell-links` exercised a local copy of the production web bundle at 1280×720 and 844×390. The phone reserved 20 px at both sides and 12 px at the bottom. Both walks verified opening, copying and pricing the three example links for Sticky, When Near and On Expire, along with import, Undo, explicit save and reload. Both reported zero layout findings and console errors.
* `node scripts/ui-walk.mjs --runes --mobile --size 800x360 --safe-area 0,44,16,44` placed and removed all 34 cards and checked both sides of every lesson, including the inline material and shape controls. `--runes rail --mobile --size 844x390 --safe-area 0,20,12,20` checked the taller layout. Zero layout findings and zero console errors on either walk. These checks used Chromium touch emulation. The client lead tracks automated device input [above](#measurement-owners).
* `cargo test --locked -p net` passed 56 checks across the transport, seat changes, duplicate tabs and session recovery.
* `node scripts/ui-walk.mjs --trial-casts` exercises a charged cast or a freehand stroke on all seven Trial Lab shortcuts. The check reads the actual paint metadata, verifies one cast per release, rebinds a shortcut and recasts edited Line and Gas recipes. It also checks both Swift casts and that an opponent’s staff does not follow the local cursor.
* `node scripts/ui-walk.mjs --replay` passed on a 960×540 desktop and an 800×360 touch viewport with 44 px side insets and a 16 px bottom inset. The toolbar check measures Feedback, Cast Log and Exit on a playable match and the corresponding controls in the archived summary. Both walks reimported a downloaded match, rejected a truncated file, verified the final state and compared the casts with the scorecard.

### SIM 29 hands-on checks

Open a spare custom book in [Spellcraft](https://artificers.fly.dev/) and paste the [test book code](spellbench.txt) into Import. The draft costs 78 of 100 points. Save only if you want to replace that custom book. To try one spell without editing the book, use the link in the table from the title screen.

| Key | Try this | Points | What to watch |
| --- | --- | ---: | --- |
| 1 | [Sticky acid](https://artificers.fly.dev/#spell=1.ball.sticky.duration_up.short_fuse.gas.element-Acid) | 17 | The timer starts at launch. After 5.5 seconds acid mist escapes where the charge ends up. |
| 2 | [Ice tripwire](https://artificers.fly.dev/#spell=1.brush-Ice.when_near.gas.element-Electricity) | 15 | Draw across a path. A player approaching any part of the stroke releases charged fog. The caster gets one second to get clear. |
| 3 | [Delayed Ring](https://artificers.fly.dev/#spell=1.line.black_hole.on_expire.ball.split_ring.split_ring.explosive) | 23 | When the Gravity Well ends, three explosive Balls spread around its center. |
| 4 | [Rebound Split](https://artificers.fly.dev/#spell=1.ball.bounce.bounce.on_bounce.split) | 7 | Aim into a corner. Each generation gets fewer rebounds. |
| 5 | [Steam](https://artificers.fly.dev/#spell=1.gas.element-Water) | 5 | Water produces hot, rising steam. |
| 6 | [Acid mist](https://artificers.fly.dev/#spell=1.gas.element-Acid) | 5 | Keep the same aim. The plume changes color, motion and surface effect. |
| 7 | [Line with Dig](https://artificers.fly.dev/#spell=1.line.dig) | 6 | Cut the slab. Buy Range, then Size, to compare reach with thickness. |

Run `node scripts/ui-walk.mjs tests/ui/real/examples/spellbench.json` against a local browser build. The 35-step desktop check imports into a spare Codex, checks all seven prices, casts every spell in practice and reopens the saved book. The full desktop rune walk at 1280×720 also placed and removed all 34 cards and tried both casts in all 20 lessons. Both runs reported zero layout findings and zero console errors.

### SIM 30 mobile Quick Duel

The original touch helper waited for a fresh view with the finger down. On the SIM 29 release at 844×390, Ready opened its long-press tooltip and stayed unselected. In a separate check with fourfold CPU slowdown, the old Start gesture opened its tooltip and stayed in the lobby. The revised gesture entered the match on the same build. The walker queues touch start and release in order before synchronizing. Drag, hold, pinch and the game's 350 ms inspection threshold are unchanged.

Run these from the full flake with a local browser build.

* `node --test scripts/test-walk-input.mjs` checks delayed input acknowledgements, map readiness, remeasurement, an already-ready player, a lost tap and a fast bot reply after Pass. The full CI script runs these tests.
* `node scripts/ui-walk.mjs --mobile-input gameplay --size 844x390` starts the real-time input checks directly. The first duel exercises movement, controls and casting. The second starts with a fresh room and verifies two-tap Pass. Trial Lab then exercises spell slots and Swift. Omit `gameplay` to include the portrait gate, keyboard, menus and editor gestures.
* The SIM 30 release passed the gameplay sequence at 800×360 with `--safe-area 0,44,16,44` and at 844×390 with Chromium CPU throttled fourfold during each lobby transition. The desktop `--trial-casts` check also passed at 1280×720. Each used a local copy of the deployed bundle with a temporary profile and reported zero layout or console errors. These are browser emulations. The client lead owns separate hardware timing runs.

### Live Trial and mobile controls

Run these against a browser build in the full flake. The first two commands exercise the scripted countdown, a four-player local game through Sudden Death and a duel with Sudden Death off. A timer reading in the model can pass even when nothing is drawn. The browser checks the measured rectangle between the banner and lives and saves a frame for each explicit timer check.

```sh
node scripts/ui-walk.mjs --suites-only tests/ui/suite_l_live_trial.json tests/ui/real/suite_f_live_trial.json tests/ui/real/suite_l_live_clock_off.json --shots tests/out/live-desktop
node scripts/ui-walk.mjs --suites-only --mobile tests/ui/mobile/suite_l_phone_live.json tests/ui/real/suite_g_live_trial_phone.json tests/ui/real/suite_l_live_clock_off.json --size 800x360 --safe-area 0,44,16,44 --shots tests/out/live-phone
node scripts/ui-walk.mjs --feedback --mobile --size 800x360 --safe-area 0,44,16,44
node scripts/ui-walk.mjs --mobile --size 800x360 --safe-area 0,44,16,44
```

The Feedback check uses a loopback fixture. It opens and discards a note in each editor and the map picker, checks the same control after dismissal and verifies the request count. The full mobile walk also uses the party follow action, Eraser, Test Physics, Reset and Resize. Layout findings fail the walk even when a button's center still works.

### SIM 31 spell pricing and arena coverage

These checks use rustc 1.97.1 (8bab26f4f 2026-07-14) inside the repository flake.

* `cargo test -p content --test cooldown_curve` uses the published [starter waits](../spell-cooldowns.md) and the actual casting paths. It fires every shortcut in both modes, including freehand strokes. An extra inactive level cannot spend points or reduce the timer. The UI test `range_explains_when_its_price_includes_an_idle_cooldown_level` checks the charge and refund when it reactivates.
* `cargo test -p ui --example opening_tips` checks each numeric guide from two spawn sides. The [guide audit](opening-guides.md) gives the longer trial and the Acid Trail caveat.
* `cargo test -p harness --example league` tests the rotation and the physics of the selected level before any gameplay. For the [offline pilot checks](../../playtests/league/README.md), build the example and run `node --test scripts/test-league-pilots.mjs`. The three unscored Helium books cost 89, 88 and 97 points. No round ran.
* `node scripts/ui-walk.mjs --runes cooldown` builds Ball → On Impact → Liquid with Acid, spends all useful Cooldown levels, opens the Range price explanation by hover or long press and refunds the last active level. Repeat with `--mobile --size 800x360 --safe-area 0,44,16,44`.
* `node scripts/ui-walk.mjs --spell-links --mobile --size 844x390` checks the two Geyser examples, including the waits and price after opening each link. Discarding the trial keeps the saved spell intact.

### SIM 31 match confirmation

With rustc 1.97.1 (8bab26f4f 2026-07-14), the relay reload test passed 12 consecutive runs after the fix. The two-browser Mossfall Vale game ended in a draw at tick 11,915. The host and guest each counted 34 confirmed turns and agreed on the final hash. Host and guest outcomes, ticks and hash counts also matched in Live Trial on Helix Laboratory and Cinder Rail. The Cinder Rail check closed the guest socket during play.

```sh
cargo test -p proto --test lockstep_rules
cargo test -p net --test session lost_echo_of_the_last_input
cargo nextest run -p client -E 'test(predicted_draw) | test(reloaded_guest_rejoins) | test(replay_and_scorecard_discard)'
env E2E_TIMEOUT_S=2000 E2E_PEER_GRACE_MS=40000 node scripts/ui-walk.mjs --p2p --arena "Mossfall Vale" --step-timeout 100 --size 896x504
env E2E_TIMEOUT_S=2000 E2E_PEER_GRACE_MS=40000 node scripts/ui-walk.mjs --p2p --live --arena "Helix Laboratory" --step-timeout 100 --size 896x504
env E2E_TIMEOUT_S=2000 E2E_PEER_GRACE_MS=40000 node scripts/ui-walk.mjs --e2e --live --arena "Cinder Rail" --step-timeout 100 --size 960x540
```

The longer timeouts give the software renderer time to draw. Game timers are unchanged. The map checks use rendered Chromium on desktop and emulated phone layouts. They cover the initial map, all four new matches, the editor shelf, a copy of Helix Laboratory and the return to the Lab. The client lead owns automated device frame pacing and power measurements.

### Rebuild the Spellcraft guide

Run `nix develop --command node scripts/spellcraft-guide.mjs` at the repository root. The
command uses the real workshop compiler and the client’s offscreen cavern renderer. It
starts a muted Chromium instance with a fresh profile to check playback, navigation,
recipe links and layout at 1320×830, 800×360, 390×844 and 360×740. It writes the guide and
screenshots under `tests/out/spellcraft/`. The HTML is self-contained. Only the links into
the game need a connection. Allow about 700 MB for temporary frames in addition to the
Cargo build. The script checks every decoded byte before replacing the previous HTML.

For just the data, run `cargo run --locked -p harness --example spellcraft_guide` inside
the flake. Each of 25 emitter and material bindings is combined with 77 other choices.
A trigger receives a Ball so it can fire. SIM 33 has 1,925 single-choice samples, of which
1,621 are active and 304 are Idle and free in this setup. A different sequence can activate
an Idle choice. The 27 practice pairs share 52 distinct recipe links and render 8,934
frames. When adding a lesson, update the guide’s categories and first visible tick in
`scripts/spellcraft-guide/view.js` and rerun the command.

### SIM 33 movement and enhancements

Checked with rustc 1.97.1 (8bab26f4f 2026-07-14) and Wasmtime 45.0.2. Use the same toolchain for a comparison. Ordinary QA runs independently of agent league rounds.

| Check | What to verify |
| --- | --- |
| `cargo test -p harness --test workshop_matrix -- --nocapture` | 25 emitter and material combinations, 69 modifier or enhancement choices and eight trigger choices. The sweep made 125,775 casts, including 119,025 ordered pairs and 5,000 connected triggers. All 2,477 sampled snapshots restored with equal hashes after another tick. |
| `cargo test -p content --test caster_movement -- --nocapture` | 420 opening guides and 1,440 angled trigger cases. In the latter, 1,280 reached a landing decision and 160 never released a Warp. Compare the last guide before contact, including any correction in flight. The late-fuse test restores inside an open respawn window and checks both deliberate and automatic placements. An earlier life must never move the new one. |
| `cargo test -p content --test caster_movement --target wasm32-wasip1 -- --test-threads=1` | Set `CARGO_TARGET_WASM32_WASIP1_RUNNER` to `wasmtime run`. The same wall, release, life, seat and restore checks must pass on both targets. |
| `cargo test -p content --test enhancement_extremes` | Verify a single-cell wall at maximum affordable speed, the full 1,344-cell test payload, late actions in sustained fields, respawn exclusion, Sudden Death and Lab walking speed. See the [flood measurements](enhancement-flood.md). |
| `cargo test -p client emitter_lessons_fire_two_distinct_casts_from_the_same_aim` | Compare both rows of every lesson from the same aim. Set `SPELL_PAIR_FRAMES` to an empty directory to capture actual 160 × 120 RGBA frames for each tick. Check the first-tick tracer and compare target health, push distance and bridge dimensions. |
| `node scripts/ui-walk.mjs --spell-links` | Open the shared Ball → Warp → On Impact → Gas → Carry link on desktop and touch. Check that it gives a 19-point spell with six turns or 31.5 seconds of recovery. The rail must show Warp on Ball and Lift on Gas. Re-exporting must keep the same link and discarding must keep the saved book. |
| `node scripts/ui-walk.mjs --runes focused` | Repeat with `--mobile --size 800x360 --safe-area 0,44,16,44`. Test the 450 ms boundary, stage order, shape editor, price previews, idle refunds, the lesson selector and both casts. The `library` section also places and refunds all 36 cards on both layouts. |
| `node scripts/ui-walk.mjs --hub` | Repeat with the same phone flags. Approach all four stations, turn on takeoff, enter and leave Practice, walk both directions and use the keyboard prompt. |
| `E2E_LIVE_AWAY_MS=5000 node scripts/ui-walk.mjs --e2e --live --arena "Sunken Orchard"` | A guest must actually fall behind, reconnect, clear the backlog, finish the match and agree with the host on the result and final hash. For a drop during a knockout, require a non-fallback placement in the same window. A later pick never counts. |

For the earlier Volcano reports (#af23140a and #ffa98494), run `cargo test -p harness --test monolith_bench -- --ignored --nocapture` followed by `cargo test -p client -- --ignored --nocapture --test-threads=1` with `MONOLITH_CSV_DIR` pointing to the same scratch directory. The current spell is Caldera. In the native SIM 33 check, Powder Mill produced 56 explosions with a peak of 16 in one tick. Its simulation p99 was 0.918 ms. Replaying those explosions through the client’s presentation update took 0.325 ms at p99 with hitstop on and 0.411 ms with it off. The client lead owns separate rendered frame and device timing checks under [measurement owners](#measurement-owners).
