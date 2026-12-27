# Watching a turn match

The controls below feed bad observations to the same predicates that check genuine outputs.
They leave the room, party and transport rules in place. **Partial** identifies where the
control exercises only part of the real test. Live Trial admission belongs to step 5.

Run the room controls with `cargo nextest run -p proto --test watching`. The socket tests
use `cargo nextest run -p relay --test watching`. Party and HUD controls live in their named
unit tests. For the browser walk run `node scripts/ui-walk.mjs --watching --shots pictures`
on a web build. Add `--mobile --size 844x390` to include a phone, also resized to 667×375.

| A watcher never… | Test | What the negative control must reject |
| --- | --- | --- |
| Enters with a bad proof | `a_wrong_proof_is_refused_with_one_answer` | A real successful admission or a room-full answer substituted for the uniform refusal |
| Enters with a room code | `a_spectator_hello_is_refused_outside_local_rooms` | An admission without a socket close |
| Acts, votes, chats, uploads or edits | `every_message_of_a_watcher_leaves_the_match_untouched` | Partial. A chat delivery in the control frames. The real test also exhausts all tags and compares a twin room |
| Gets a seat or token | `a_watcher_is_welcomed_without_seat_or_token` | A valid Welcome independently modified to add a seat and a token |
| Becomes admin | `the_last_player_leaving_makes_no_watcher_admin` | Watcher as the only owner, on the admin seat |
| Completes quorum | `watchers_never_complete_a_quorum` | An early Over phase with one player vote |
| Supplies live state | `a_watcher_is_never_a_donor` | Deferred to step 5 |
| Stays unseen | `players_hear_of_every_watcher_that_comes_and_goes` and `a_player_who_gives_up_the_seat_does_not_stay` | Roster missing for just one player or missing close for the last seat |
| Crowds out a returning player | `a_player_returns_with_eight_watchers_and_four_asked` | RoomFull in place of the player's seat. Real sockets also exercise the limit |
| Stays after a kick | `a_kicked_member_is_out_within_two_minutes` and `watch_expiry_boundaries` | Partial. Pong instead of refusal and no close. Separate tests exercise the clock and the kick |
| Watches twice | `a_second_connection_of_a_member_replaces_the_first` | Successful admission without closing the old socket |
| Keeps the room or server awake | `a_room_with_only_watchers_closes` | A surviving room or zero elapsed idle time |
| Gets the key | `the_key_is_nowhere_but_with_the_creator_and_the_party` | Partial. A key frame in place of public bytes. Debug, state and join logs have separate checks |
| Gets an unrelated signature | `the_party_signs_only_for_its_own_running_match` | A proof for a different game despite the refused request |
| Sees rival controls | `a_watcher_has_no_spell_row_no_aim_and_no_cooldowns` | A dock, Swift button, aim power or a cooldown on the turn banner in a copied snapshot |
| Sees Live Trial without delay | `a_live_watcher_is_five_seconds_behind` | Deferred to step 5 |

## Review boundaries

The creator holds the room key. A modified creator can sign for someone outside the party.
The roster still reports an admission. A modified viewer can inspect all inputs and books.
The two-relay test uses two relay instances on separate local listeners and advances just the
room clock. Physical phones, production drain timing and review by an independent security
reviewer are outside these automated checks.
