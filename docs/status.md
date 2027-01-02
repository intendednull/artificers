# Status

> Historical record. Preview hostnames use reserved example domains.

PM-maintained. Newest state at the top of each section.

## Now · 2026-12-21 (Opus 5.6 team)

The project runs on Claude Opus 5.6 from today. [AGENTS.md](../AGENTS.md) names the lead and the
Concierge. The [lead handoff](handoff/lead-transition.md) records the state the previous team left.

**The browser update on top of v0.48.0** (2027-01-02, same `sim_id` and protocol, so no tag; desktop gets it with the next version):

- **A button does what it said when you pressed it.** If its meaning changes under the finger, as "Keep watching" to "New Room" when a match ends, the press does nothing and the button rests for 0.6 s. Windows that open by themselves start with the same rest. In lists, a button belongs to its player, also when the rows move up.
- **The match summary and the cast log show the same knockouts in turns.** The summary decides; the log puts the knockout on the cast of that turn, or on the one that last hit the player. If a Swift spell without a line did it, the log says so. In 285 bot matches, one knockout has no line for that reason; before, more than a quarter differed.
- **In the finale, harm without an owner counts only in a turn with a cast.** Who never cast is no longer their own worst enemy because of the weather.
- **A lost picture is called "The Picture Went Dark",** and the dialog says what will really happen: back into the match, too late after the third minute of a Live Trial, or no way back.
- **Long lines in a spell's card wrap.** The desktop summary keeps its buttons at the same height when the match ends, and notices stay clear of them.
- For the team: `suites.yml` runs single browser suites on a branch, `tests.yml` takes `lint=true`, and the Live walks no longer depend on who wins.
- **Checks:** the full release checks passed on `c297ace0` (run 53284068709), all eleven browser suites included; an earlier state (`39b5c5e1`) was green as well. Played on `39b5c5e1` in turns with the Storm and with lava, in Live Trials, with parties, frozen pages and lost pictures; the rest for windows that open by themselves was replayed on `499cf53d` and `a8df030c` (the same game as `c297ace0`). Built by Claude Opus 5.6 and Gemini 4 Neon, each reviewed by the other or by the lead.
  Not tested: real phones and other browsers than Chromium; the sentence about Swift spells in play.

**The lobby says who is away** (the next browser update, goes with the server update below):

- **"Mara is away"** stands in the lobby and in the player's row. A guest can read beside it that only the host can start, and that somebody else becomes host after two minutes.
- **Start Match says whom it waits for,** and can't be pressed until it would work. Before, it looked ready while a ready player was away, and then asked to check that everyone is Ready.
- **Whoever becomes host in between reads why,** and again when the maker is back.
- **A page that returns is told its seat,** and no longer guesses it from the row. That also holds after a move to another server.

**The next server update** (2027-01-02, same `sim_id` and protocol, so no tag; pages already open get it too):

- **Whoever makes a room stays its host while they are away.** Until now any lost connection passed the role on for good: a page hidden for ten seconds to send the link, or a reload. Now the lobby waits two minutes. Then somebody else becomes host and can start, and the maker gets the role and the bots back when they return before the match. What the other one changed stays.
- **An absent guest who isn't ready holds nobody up for more than 30 s;** one who is ready keeps the seat for two minutes, as before. Both get a seat back when they return in time.
- **A link leads to the lobby for ten minutes,** even if nobody is there. It used to be two and a half. Three such lobbies for each address, and only while 50 places for rooms are free.
- **Too late for a Live Trial** now says so, as in turns, when somebody was away from the lobby and it began without them.
- **Whoever returns sits in their old row.** A page that is already open knows its seat by the row, and took another player's for its own when the seat came back at the end.
- Not in it: the lobby doesn't say yet who is away. Old pages say "A player disconnected". If a room moves to another server while its host has been away for over two minutes, a host who returns with an old page has to reload it to see the host's buttons, and the seat that was freed blocks the start for another 30 s. If the host who followed a maker gone for good is away during such a move, the role stays with whoever holds it then. If rows move within 1.5 s of a host choosing a book, and a bot of theirs is in the next row, nobody can tell whom it is for: it is not taken, the lobby goes on showing the old one, and the host has to choose again. Books that the page gives to new bots by itself are sent again, except that one of two new bots can be left with the default book.
- **Checks:** two real pages on two local servers (Chromium), the live page, v0.48.0 and v0.47.0, with the host's page hidden for 9 s to 10 min, reloaded and closed, and with a friend who follows the link after up to 9 min. In the end the match starts on both pages. Not on real phones.

**The server update on top of v0.48.0** (2027-01-01, same `sim_id` and protocol, so no tag; tabs open on v0.47.0 and v0.48.0 go on playing):

- **A turn no longer stalls when another page is late.** The server keeps everything a player has done ahead, for up to 6.7 s, and plays it in order. When a player comes back on a new connection, or somebody else takes over a bot, that turn starts afresh.
- **A bot whose page goes away in the middle of its turn** still plays it on the next page, and no longer passes.
- **Matches in turns have a limit on what their record may take on the server:** more than two hours of moves without a pause. A match that reaches it ends as No Contest. Records take about a fourteenth of the space they did.
- **Rooms move to a new server 16 MiB at a time,** not 32. In a test on one computer, a full server with 291 rooms was empty in under a second.

**v0.48.0 · SIM 47 · room protocol 12** (2027-01-01; the simulation and the protocol are those of v0.47.0):

- **Hosts can choose a second finale, the Alchemical Storm,** under Match Rules → Sudden Death, in turns and in both Live modes. Rising Lava Tide stays the default in every new room and one-tap fight; a rematch keeps what its host chose. `ALCHEMICAL_STORM_OFFERED` in `crates/proto/src/lib.rs` takes it out again. See [the weather rules](creative-design.md#alchemical-storm).
  A browser tab still open on v0.47.0 can join and plays the host's storm tick for tick, because every page builds its match from the start that the room sends. Only its lobby says Rising Lava Tide. If that player runs the lobby and changes a rule there, the room goes back to the tide, for everybody.
- **Crown Hunt is now called Usurp.** The rules are the same. Older entries below keep the old name.
- **The lobby's map box ends with its column on phones.** With cutouts at 640x360 it stood up to 20 px past it, beside either Live mode.
- **A new room no longer inherits an old match.** When New Room failed and the player gave it up, the next Quick Duel with a party took that match's finale, rules and map. Retry still keeps them.
- **Create Room no longer offers "Host Serverless P2P",** nor the advice to use it or its warning on phones. Joining such a room with a link or a code still works. `P2P_HOST_OFFERED` in `crates/ui/src/model/mod.rs` brings it back; `?p2p_host=1` shows it for the walk `--p2p`.
- **Try swap at the Runic Anvil.** See your spell and the same spell with one rune exchanged side by side, and fire either at the dummy. Keep it or put it back; only Save stores it. The book's points stand there before you decide.
- **A page that loses its picture comes back by itself,** once, where nothing can be lost by it: in the Lab, and in your own seat of an online room. Everywhere else the Reload button stays. Phones start with the drawing surfaces of their real size, 46 instead of 93 MiB in the emulated iPhone.
- **Played in Firefox and in Safari on a Mac for the first time:** Quick Duel and Live Trial to a result, the preview, saving a book, sound and a room with two pages. `other-browsers.yml` repeats it by hand. Open: pictures from Safari, and an iPhone simulator that loses its picture after about 20 s to a minute for a reason we don't know. Only a real iPhone can tell whether players see that.
- **The card of a spell stands still on a desktop** while its countdown runs: it is placed by its real size, not by a guess.
- **Tabs of one browser no longer take or forget each other's seat.** Players who are out, wait to drop in again or look on after giving up come back to their own after a reload.
- **A long evening on one server leaves nothing behind:** after 3,600 rooms and 1,440 parties its memory had grown by about half a megabyte ([numbers](playtest/coverage-map.md)).
- **Checks:** the full release checks passed on `fe674909` (run 53230462007), all eleven browser suites included. Two jobs needed a second attempt on the same commit: a click in the shared Lab walk met a summary button that had just moved, and the new test of a long evening lost a connection on a loaded runner. Both are being looked into. Played in eight stories on `fca1c980` (before the changes to seats and to the Anvil's row of controls): the Storm in turns, Live Trial and Usurp to its last phase with two or three players and a watcher, two tabs still open on v0.47.0, a failed room, Try swap, the card, the lost picture. Built by Claude Opus 5.6, GPT-6.3 Astra and Gemini 4 Neon, each reviewed by another model.
- **Known:** burns and falls that the Storm caused can count as self-damage in the summary. The dialog after a lost picture promises the way back also in a Live Trial older than three minutes, where the relay refuses it. On a desktop a line in Crater Fan's card runs past its edge (older). All three come next.
  Not tested: real phones; the Storm in turns past round 8.

**The first browser update on top of v0.47.0** (2027-01-01, same `sim_id` and protocol, so no tag; desktop gets it with the next version):

- **Less work per picture in a match.** Cooldowns, the selected spell and status badges change in place; the page no longer rebuilds the whole display for them. With six players on an emulated slow phone, a typical frame (the median) took 8.9% less time and the slow ones (99th percentile) 11.2% less.
- **On phones the explanation of a spell follows the match** while you hold the button. It keeps its place and its short form while the spell cools down.
- **At the Runic Anvil on a desktop, notices stay off the rune cards, prices and the test cavern.** That closes the note under the sixth update below.
- For the team: the release checks run every test and no longer stop at the first failure.
- **Checks:** the full release checks passed on `fa13c104` (run 53199607395), all eleven browser suites included. Built by Gemini 4 Neon, reviewed by Gemini 4 Neon and Claude Opus 5.6. Played by Claude Opus 5.6 on a desktop and at 667×375 in turns, Live Trial and Crown Hunt, with rematch, reloads, watchers, rotation and two books on one screen. About 2,700 places in pictures from before and after a full redraw were compared, and nothing stayed old.
- **Known, as in v0.47.0:** on a desktop, the card of a spell under the resting pointer jumps for one frame each time its countdown changes. The fix comes with the next version.
  Not tested: real phones and other browsers than Chromium.

**v0.47.0 · SIM 47 · room protocol 12** (2027-01-01)

- **Powder kegs can throw you into the next blast.** A few sparks no longer stop you in midair. Another keg can change your direction, but a wall still stops you. See [the keg tests](playtest/keg-launches.md).
- **A second finale is built but not offered.** `ALCHEMICAL_STORM_OFFERED` in `crates/proto/src/lib.rs` is off: the menu leaves the Alchemical Storm out, rooms refuse it, and an old choice falls back to Rising Lava Tide. Switching it on needs no new simulation or protocol. See [the weather rules](creative-design.md#alchemical-storm).
- The arenas are unchanged. The new simulation needs a matching game version in every seat.
- **Checks:** the full release checks passed on `e8c042d4` (run 52493179034), all eleven browser suites included. The play-through (on `e688c15f`, the same code with the second finale switched on) covered kegs, turns, Live Trials, Crown Hunt, watchers, replays and reloads and found nothing left to stop the release. A second walk on this exact build (run 52499835729) checked the menu and matches that end in lava. Built by GPT-6.3 Astra and Gemini 4 Neon, reviewed by Gemini 4 Neon and Claude Opus 5.6.
  Not tested: real phones and other browsers than Chromium. Browser tabs on v0.46.0 have to reload to play online (the desktop app has no online rooms).

**The seventh browser update on top of v0.46.0** (2026-12-29, same `sim_id` and protocol, so no tag; desktop gets it with the next version):

- **Watchers keep the result.** After a match the summary and Watch Replay stay on screen until you leave. Before, a player who reloaded near the end could send a watcher back to the Lab without either.
- **Checks:** the full release checks passed on `3451c02b` (run 52478059175), all eleven browser suites included. New tests cover each room error with the result on screen. A watched match with a reload in the last rounds kept its result three times out of three (run 52458592848). Built by GPT-6.3 Astra, reviewed by Gemini 4 Neon.
  Not tested: real phones and other browsers than Chromium.

**The sixth browser update on top of v0.46.0** (2026-12-28, same `sim_id` and protocol, so no tag; desktop gets it with the next version):

- **A missed shot shows where it stopped.** An × marks the spot, with a short line such as “Stopped by Metal”. The advice no longer says to aim straight at a rival who is behind stone or below the platform. A spell that fades out or leaves the map gets no mark.
- **Solo fights start from the portal with one tap:** Quick Duel (“Take turns”) and Live Trial (“In real time”), both against Easy Bot. Match Setup still opens the lobby.
- **On touch screens, an outline suggests a landing spot** when you come back in a Live match. A tap on any other valid spot still wins.
- **Notices stay clear of the controls:** on phones in the item painter, Runic Anvil and Wardrobe, on a desktop above the spells. On phones, a health number in the score panel moves clear of a player standing behind it.
- **Checks:** the full release checks passed on `028b6bd5` (run 52456842936), all eleven browser suites included. Built by GPT-6.3 Astra, reviewed by Gemini 4 Neon. The play-through (run 52458990529) found nothing to stop it. One small thing remains: on a desktop, a profile notice can cover rune cards at the Runic Anvil.
  Not tested: real phones and other browsers than Chromium.

**The fifth browser update on top of v0.46.0** (2026-12-28, same `sim_id` and protocol, so no tag; desktop gets it with the next version):

- **Spell items can be painted on small phones.** All tools, 24 colors, seven custom inks and three previews stay on screen. The grid holds still while you draw, and one Undo takes back a whole stroke. An invalid color code gets an explanation.
- **Easier first steps:** a swipe in the Lab no longer opens a station such as the Wardrobe. The Runic Simulator menu mentions Easy Bot and says where to find Live Trial. The gold highlight moves from Mark Ready to Start Match. Live Trial no longer promises a first turn. The preview at the Runic Anvil says that you can tap or click to fire.
- **Checks:** the full release checks passed on `20b991e6` (run 52446216146), all eleven browser suites included. Built by GPT-6.3 Astra, reviewed by Gemini 4 Neon. The play-through on phone and desktop sizes found nothing to stop it. One small thing remains: closing the share window right after copying leaves a notice over the bottom tools for about two seconds. Taps still get through.
  Not tested: real phones and other browsers than Chromium.

**The fourth browser update on top of v0.46.0** (2026-12-28, same `sim_id` and protocol, so no tag; desktop gets it with the next version):

- **Scores say how much damage was indirect,** such as “291 damage (97 indirect)”. The cast log shows the total for all scores and says that pools and burning can count without a known cast. In a replay, damage, blasts and knockouts appear only when they happen, also after jumping back.
- **Everybody can be found in fire and gas.** A thin dark edge outside the coloured one keeps orange visible in fire and pink in Hex. Gunpowder has amber grains and Brimstone dark crossed seams. Measured cost: 1.6% more time per picture in Chromium slowed down to a sixth.
- **The score panel's highlight fades when a player stands behind it.**
- **The Runic Anvil on small phones:** Swift's row closes when a rune is moved to another place, the focus follows the rune, Paint stays in reach, a tab shows its new name while you type, and both prices in Try combos fit.
- **Checks:** the full release checks passed on `1a7ff829` (run 52436525227), all eleven browser suites included. Built by GPT-6.3 Astra, reviewed by Gemini 4 Neon. The play-through found nothing to stop it.
  Not tested: real phones and other browsers than Chromium.

**The third browser update on top of v0.46.0** (2026-12-28, same `sim_id` and protocol, so no tag; desktop gets it with the next version):

- **Crown Hunt explains the finish.** Under the winner, the summary says who fell last and when. When the game knows which spell earned the knockout, it names the spell and its caster. A winner who hit nobody gets “The Art of Waiting”. The cast log says who lost a life to each steal. Players with the same name get their seat numbers. All four buttons stay inside the summary even with six players and a long cast log.
- **A finished Crown Hunt replay names the winner.** On a desktop the replay bar also explains the finish. On narrow phones the text sits above the buttons, with room for the cast log below. The timeline shows all of “100%” beside Restart.
- **On phones, notices leave the spells and Gust Wave clear.** They appear below the turn banner and move down past the casting hint, Sudden Death or other controls. The banner stays on one line. On the smallest screens the round drops out first, then the wind, and a long name shortens to keep the clock in sight.
- **In the Lab, a tap between the Arcane Mirror and the Runic Anvil opens the nearer station** where a phone cutout used to push their tap areas together.
- **Party errors stay above the buttons.** If the server is unreachable, phones show “Host Serverless P2P” beside Retry when available. An outdated page says “Reload to share the Lab” even when the party is already connected.
- **Long messages fit the screen.** Notices wrap, and the game shortens long explanations from a browser or replay file. If a list of watchers, conflicting keys or unsafe starting points is too long, it shows the first few and a count of the rest.
- **Checks:** the full release checks passed on `e7c433ad` (run 52423612508), all eleven browser suites included. Built by Claude Opus 5.6 and GPT-6.3 Astra, reviewed by Gemini 4 Neon. The play-through sent a first version back with two faults: the summary's buttons stood below its frame with six players, and Restart covered the end of the replay's percentage.
  Not tested: real phones and other browsers than Chromium.

**The second browser update on top of v0.46.0** (2026-12-28, same `sim_id` and protocol, so no tag; desktop gets it with the next version):

- **An outdated page keeps saying so in the Lab, with a Reload button.** The line had gone after five seconds. It stands at the top left, where the party's countdown would be. Watch, that countdown and the party's room are not offered until the reload, and Create Room and Join say why they can't help.
  Practice alone, a Quick Duel against a bot and direct connections stay. The desktop game has no page to reload, so it may try again. The line goes if a server lets the page in after all.
- **The host of a direct connection reads that a guest has another version,** and that both should reload. It had said "Could not connect".
- **Errors in Create Room and Join Room can be read on small phones.** At 640x360 only a thin strip of them showed above the buttons.
  On a desktop, long errors in the windows for a direct connection and for codes wrap instead of running out of the frame.
- **After giving up, a reloaded page says so at once,** in turns and in a Live Trial. It had played the whole match past the player first, with the spell bar, and never said so if the match ended meanwhile. Until it has caught up it says "You gave up", then that the match goes on, with the numbers, or the real result. The cast log, Replay and Export come with the result; before, the log said that nobody had cast, and the buttons could belong to the match before.
- **The line round an aimed piece follows the cells that are left,** instead of the shape it had at the start.
- **For developers:** a map of one's own is now played from one room into the next, and to whoever takes the lobby over with its bot after the host has left (`crates/client/src/relay_e2e.rs`). Both already worked.
- **Checks:** the full release checks passed on `652b50de` (run 52379059407), all eleven browser suites included. Reviewed by Gemini 4 Neon. The play-through sent a first version back with three faults; each is fixed and has a test that fails without its fix.
  Not tested: real phones, other browsers than Chromium, and in a browser a Live Trial that ends while a reloaded page is still catching up.

**On top of v0.46.0 in the browser and on the server** (same `sim_id` and protocol, so no tag; desktop gets it with the next version):

- **Ropes that can be cut look like rope.** What holds 32 of the 48 hanging pieces is drawn as pale twisted hemp with loose fibres. In the Foundry it had been a few dark brown pixels between gold links. Beams, posts, metal, loose wood and what players build keep their look, and a rope still burns, breaks and falls as before.
- **A hanging piece answers to the aim.** When a player's own aim touches a rope or something else soft that holds a piece up, light runs along it once and a thin pale line shows what hangs there. It appears only after the player has moved the aim, pulled or charged in that turn, and nobody else sees it.
  It doesn't say that the spell is strong enough. The two lower oil vials on Gallows Bridges don't answer: they hang from metal.
- **Whoever gives up online hears how the match ends, in a Live Trial too.** The summary says "You gave up · the match goes on" and offers Keep watching, and the real result follows. Before, a Live Trial left the room at once, and that line stayed for good.
  Reloading the page brings them back as themselves, only to watch. Before, they came back without a seat, or in a bot's with the controls of a player. The summary counts their time up to the moment they left. A match outside the relay is still left at once: "You gave up before the end".
- **An outdated page says "This page is out of date. Reload it to play online."** whatever the player was doing: making a room, joining by code, coming back to a seat, in a party, in a lobby or in a match. Making a room had blamed the connection, and coming back had said nothing. It keeps the place in the lobby or match until the reload, also in a party.
  On a direct connection, whoever joins reads that the versions differ and that both should reload; the host does not yet (backlog).
- **Errors of a direct connection can be seen on phones.** They began 79 px below the visible part of the window at 640x360, "Could not connect" too. Now they stand above the buttons and never scroll away.
- **Gust Wave leaves the seventh spell free** on the smallest phones with cutouts: every spell keeps 44 px at 640x360.
- **"Stole a life" stays clear of the display** while the camera zooms and while a card is rebuilt.
- **A room sends its state only when something in it has changed.**
- **For developers:** a release with a new simulation or new content must raise the protocol number; a test asks for it (`crates/harness/tests/versions.rs`).
- **Cost of the ropes and the glint:** 0.3 to 0.9 ms more per picture, of about 31 ms, at 640x360 in Chromium slowed down to a sixth, old and new page in turns on one runner. The world stood still, without a fight.
- **Checks:** every part was reviewed by Gemini 4 Neon, the relay's part of giving up also by a second Opus reader. The tests for giving up, for outdated pages and for a lost seat fail without their fixes. The first version of this update was not released, because the play-through found that an outdated page in a party forgot its seat.
  The full release checks passed on `409a7fc9` (run 52320495021), all eleven browser suites included, and a play-through of all parts found nothing to stop it. Not tested: real phones and other browsers than Chromium, a host who leaves the lobby while somebody takes over, and New Room with a map of one's own.

**On top of v0.46.0 on the server** (same `sim_id` and protocol, so no tag):

- **The host role stays put when everybody has given up.** A host who gave up but is still connected keeps the role and goes on driving the bots; once they leave, it moves to somebody who is still there. A player still in play comes first, as before (`crates/proto/tests/host_role.rs`).
- **Checks:** every step of the release checks passed on `32a969ee`, all eleven browser suites included. Reviewed by Gemini 4 Neon.

**v0.46.0 (SIM 46, protocol 11)** was released on 2026-12-28: a second way to play a Live Trial, and softer links for what hangs. The rules are in [the design](creative-design.md), sections 1 and 2.5.

- **A second way to play a Live Trial, chosen by the host** (working name "Crown Hunt"; the name stands in one place, `WORDS` in `crates/ui/src/model/live_mode.rs`). Everybody has three lives. With three or more players, whoever is ahead wears a crown, and a rival with fewer lives
  who knocks them out takes one of theirs. Standing still wins less often: 11% among four bots, where 25% is even and the standard rules give 46% ([measurements](playtest/live-leader.md)). The standard rules stay the default and play as before.
- **A crush counts for somebody.** In turns the summary and the cast log give a falling piece to the last cast, in a Live Trial to the last rival who hurt the victim within five seconds. In the new mode such a crush can take a life. The simulation still names nobody.
- **Softer links in the metal chains** of the Forge, the Reliquary, the Spire and the Foundry's four lamps: visible rope between the metal. Rope can be cut, plain metal holds. The bell's wooden neck stands free.
- **48 pieces instead of 46:** the Apothecary's two upper shelves can fall. The two lower ones, where players can start, hang from a metal chain and stay. Replays on the five changed maps find the old versions among the former levels.
- **Every piece comes down with real spells** (`crates/harness/tests/pieces_come_down.rs`): with at least two of the five ready-made books, in at most four casts, by a player who stands on the ground, in the map's own gravity and without wind. One cast is enough for 30 of the 48 with either book found;
  the slowest three need three casts with one of the two: the Orchard's inner fruits and the Foundry's western oil lamp. On the maps of v0.45.0 the test fails for the Foundry's lamps and the Forge's cooling tanks.
- **Saved replays of the new mode tell the same story** (`crates/client/src/play/tests/leader_replay.rs`): a trial in which a crush takes a life, and one between three bots, come back from their files with the same events at the same ticks, the same end, summary, lives and cast log.
- **A relay test failed now and then** (`handoff_wait.rs`): it forbade the short moment in which a moving room is registered on both servers. The test was wrong, not the relay.
- **"Stole a life" stands on its own plate,** clear of the display and of damage numbers. On phones it had been unreadable for 5 of 15 stolen lives; afterwards all 5 filmed ones could be read, by the player and the watcher.
- **Checks:** the full release checks passed on `bcc07026` (run 52294428079): all eleven browser suites, the client and headless tests, native against web, replays, lints, licences and the web build. Trials by the standard rules are the same with and without the new mode, 240 of 240.
  Reviewed by GPT-6.3 Astra, Gemini 4 Neon and a second Opus reader; played in Chromium at desktop and two phone sizes. Not tested: real phones, other browsers, a life stolen by a human. This commit adds docs only.

**On top of v0.45.0 in the browser** (same `sim_id`, so no tag; desktop gets it with the next version):

- **Saved Live Trial replays play from the first tick to the last.** Before, they ran no ticks, and the file lost the start of a longer trial. Files and codes open again in the game. A replay is offered only for a finished trial with a result,
  and saved or shared only if the game's own import would accept it; a match too long for that can still be watched on the spot.
- **On a phone the cast log says "Hold for details".** The explanation stays under the finger, and then long enough to read.
- **The top bar of a Live Trial stays on one line on phones,** also while somebody chooses a respawn place, catches up or watches. It measures its texts with the font's own widths and leaves out lives, wind and clock, in that order, when they don't fit.
- **Checks:** the full release checks passed on `672a392d` (run 52248091612): all eleven browser suites, the client and headless tests, lints, licences and the web build. Gemini 4 Neon reviewed the bar and found two faults, both fixed.
  In the play-through, replays of duels and Live Trials matched the match as played, also from files and codes. The bar was measured on two phone sizes with cutouts. Chromium only, no real phone.

**v0.45.0 (SIM 45, protocol 10)** was released on 2026-12-27: what hangs can fall, dummies that walk, and the result after a dropped connection. The rules are in [the design](creative-design.md), section 2.5.

- **46 hanging pieces on twelve maps fall when their last support goes** ([rules, limits, checks and cost](playtest/falling-pieces.md)). Each is declared beside its map in `content/levels/<id>.pieces.json` and checked against it when the content is compiled. One connected part falls,
  once, with its own contents; everything else without a hold crumbles. Moving cells stay in the ordinary grid, so shots, hazards, bots and hashes see them. A hit has the new cause `Crush`, no cap, and gives nobody credit. The outer fruits of the Orchard hang 12 px higher;
  replays on the old map find it among the former levels.
- **Metal chains hold against digging and explosions.** Of the pieces on metal, those in the Spire, the Reliquary, the Forge and the two lower vials on Gallows can be broken loose below the chain; the Foundry's four lamps need acid or Transmute. Softer links are planned for SIM 46.
- **Practice dummies walk** when somebody switches it on, in a shared Lab for everyone. It turns at a wall and before an abyss, and walks down a drop it survives.
- **Whoever reloads while a Live Trial ends learns the result:** hash votes carry the outcome, and the relay hands it on once enough players agree.
- **One ending for everybody in a Live Trial.** A page that comes back too late frees its seat at once, and the others see that player as out. Somebody who returns after a split reads "This match couldn't be confirmed and ended without a result."; after a normal ending they get the result.
  Tests cover a refusal among the last votes too (`crates/proto/tests/live_endings.rs`). A page that is still loading when the trial splits comes back by itself and reads the notice too; without a relay it still gets a room error.
- **The Workshop on low phones:** preview and caption stay whole while a book is over budget, and picking a rune closes Swift's row.
- **A relay test failed now and then** because it took the first of two players for the admin; it asks now.
- **Easy's blunder check runs on the maps without pieces,** where its limits were set: 35 to itself in 100 turns, exactly the floor. With the pieces the same 72 duels give 32, with the same bot.
- **Cost:** with everything on a map cut at once and six seats, the slowest tick at a quarter of the CPU speed takes 7 ms in the Foundry and 5.3 ms with five acid baths, typically. The simulation only, no real phone.
- **Two reviews** (GPT-6.3 Astra and Gemini 4 Neon) raised nine points on earlier versions, all fixed, every fault with a test; both passed `655877bd`.
- **Known:** a page that draws without a graphics card stands still for about a second at its first mist on the Belltower Foundry and Cinder Rail. The browser version before this one does the same. On a real card (RX 9070 XT, Vulkan and OpenGL) the next picture came after 10 to 18 ms in 8 of 8 rounds. See the backlog.
- **Checks:** the full release checks passed on `f9207760` (run 52228435223): all eleven browser suites, the client and headless tests, native against web, replays, lints, licences and the web build. This commit adds docs only.

**On top of v0.44.0 in the browser** (same `sim_id`, so no tag; desktop gets it with the next version):

- **A respawn choice survives a dropped connection.** If the connection cuts right after you pick where to come back, the page now repeats that choice until it's answered, instead of losing it and dropping you in at a random spot after eight seconds.
- **The match summary and cast log say exactly what they count:** "self-hit: 10" reads the same to everybody, zeros are left out, and the cast log splits damage into "direct" and "indirect," the same way the summary already does.
- **A friend's status is one word with a small sign,** everywhere it appears: Lab, Anvil, Mirror, Match and the rest. A friend in Practice gets a "join in" button, so people actually find out Practice can be shared.
- **"Catching up" shows how far along it is,** a percentage, for a returning player and for someone watching alike.
- **The comparison button in Try combos stays inside its frame** on the narrowest phones, even behind an open dialog; the book's name shortens before anything else does.
- **Reloading the page returns a player to a Live Trial,** as long as the room still has the trial's start, about its first three minutes: the page replays it (0.6 s for 170 s with six seats, without a picture).
  Before, only the first 30 s worked. Later than that needs a snapshot restore for Live Trials, as the Lab has (backlog).
- **The relay's memory has a ceiling for everything it keeps:** 183 MiB resident with every pool full, 211 MiB while rooms move as well (256 MiB machine). The sum stands beside the limits in `crates/relay/src/shares.rs`. Live history is kept in compact pages, 12 MiB for the server and 4 MiB for an address, and the
  oldest pages go first, a Lab's before a trial's. The records of matches in turns are kept in the same pages, 24 MiB for the server and 8 MiB for an address; 256 KiB belong to each match from its start. With less than 4 MiB left, new rooms go to another server. Rooms move to a new server in turn, within 16 MiB on each side, and play on while they wait.
- **"What did my spell do?" has an answer too.** The Workshop counts "Since this shot: 48", pools and burning included, on phones as well. The match summary says "79 damage, 53 indirect" (pools, fire, falls and the tide that
  count for you), and the cast log splits every cast the same way: "2 direct + 4 indirect · self-hit: 10 direct". The log counts damage for a player's latest cast, so an older pool can count for a newer one.
- **A trap goes off in the Workshop's preview:** the dummy walks into it after a moment (`ui_view/testbox/trap.rs`). In Practice it still stands still; walking there needs SIM 45.
- **Whoever comes back too late reads why:** "It's too late to rejoin this match." While a page catches up, old casts, sounds and messages stay quiet; a hit missed in a drop of up to 3 s is still shown.
- **While a book is over budget, every spell tab shows its points,** and the message points at them. They go once the book fits. On phones the points stand in place of "Spell 3", so no tab grows
  (`points_on_the_spell_tabs_fit_every_workshop`). It comes from [the second evening](playtest/second-evening.md): what gets in the way of a spell of one's own.
- **Liquid opens its choice of material when it is added,** as Element does. It starts as Water, whose jet hits for 5 and whose pool does nothing.
- **The Workshop's buttons hold their words on the narrowest phones.** At 667 px "Emitters", "Triggers" and "Enhance" ran 1 to 8 px over their frames, and "+ Add" and "All 6" began below the edge. The sign of a filter now
  stands above its word there, "Save + Duel" has two lines, and four books fit beside the target. Below 575 px of usable width one still swipes for the last books. Rune cards stand two in a row where three have no room for "Emitter 3+5 pts".
- **No more boxes in explanations.** The top of "a Ball□s arc" has its apostrophe, and a test reads every explanation and names any sign that the font there can't draw.
- **"Is my new one better?" has an answer.** In Try combos, My spell starts with the saved version beside the one being edited. Orders that are the same cast are gone.
- **The card says who hits and how hard a hit throws:** "Ball hits 14 · Water hits 5" for rain, where "Peak hit 14" was the Ball's, and "Throws up to 450 px/s", measured against real shots (`crates/content/tests/throws.rs`).
- **Every waiting spell shows the same hourglass and a number,** "26s" in a Live Trial and "5" in turns, Swift too. In Live a waiting spell looked almost like a ready one. The tooltip and the screen reader's text name the unit.
- **Three friends' names in the Lab stay readable on a phone;** the third one stood under the Runic Simulator's sign.
- **The phone's dock names spells so that one knows them.** A name that fits stays whole, a long one takes two lines, and two different names never get the same label. "Eye of the Storm" was "the".
- **The Workshop says when two of a book's spells belong together:** "In Live: lights your charged mist" on the lightning, "Lightning lights it" on the mist, and only where the rules really do that.
- **Numbers in a phone's headings can be read,** such as "Live Trial · 5 s behind": figures of 16 real pixels and more keep the heading font's own shape.
- **A Live Trial can be watched too,** five seconds behind ([measurements](perf/2026-12-27-live-watch.md)). A viewer replays it from the start out of the room's own log, so no player's page does anything for them, and
  input reaches the players as fast with eight viewers as with none. Watch is offered in the first 100 s of a trial on desktop and 90 s on a phone. Parties speak protocol 3, so every open page reloads once.
- **The ready-made books are closer together** ([report](playtest/five-books.md)). Zephyr has Storm Dart, a bolt that lights its own Shock Fog. Vial and Volta wait longer for their quick attacks. Between Tactical Bots each
  book wins 44 to 58% in Live Trials (36 to 74% before) and 41 to 67% in turns (35 to 75%). Copies that players saved stay as they are.
- **Small figures can be told apart.** 2, 5 and 8 looked almost the same, so 120 health read as 180. Figures in small text are our own drawings now, on the letters' texture page; health and the turn timer are
  bold. No box moved on 105 card screens and three lobbies, and a frame of a six-seat Live Trial makes 95 draw calls instead of 91.
- **The Workshop's top row fits every phone.** Save, Back and all seven spell tabs stay whole and at least 44 px; where it gets tight, Combos, Export and Import stand behind "More".
- **The explanation of a rune has an Add button** (`btn.craft.add_rune`), by tap, click and Enter, and opens the choice of material or variant as a second tap does. A first tap only explained the card, and what adds it stood in small print. Escape closes the explanation before it leaves the Workshop. The offer goes when the keyboard's focus moves to something else.
- **A long wait says what it means in a match** and what shortens it: "Every 7th turn", then "About once a match · Cooldown −1: 4 pts". Measured in bot matches, a player has three to six turns whether two or six play
  (`cargo run --release -p harness --example own_turns -- 0 32`), so one sentence holds for all: "Once or twice a match" for every 4th or 5th turn, "About once a match" above, nothing below.
- **The lobby's measured tip stands in the match too,** in the first round, for a player who has never hit anybody on this device. It belongs to one seat and one shortcut with exactly that spell. Any first cast uses it up, and it goes when the player
  leaves the starting place; a "Step in" holds for the measured step towards the rival.
- **Whoever gave up reads "You gave up · the match goes on"** while the others play, instead of "No Contest". A match in turns offers to watch the rest; a Live Trial does not.
- **A first Live Trial opens with "Everyone plays at once"** for three seconds, until this device has finished one. Its clock says "Lava in 1:27" and then "Lava rising". The camera's name is gone from the screen.
- **A friend who reads the summary is "In Match" in the Lab,** not "Away", for up to two minutes or until they stand in the Lab again. That goes for whoever watched to the end, too. The party list still says "In Hub" for them.
- **The words under friends' names in the Lab are current again.** Whatever changed while a match or a lobby covered the Lab was lost, and the label kept its old word or none. Bevy lays a `Text2d` out only if its camera saw one
  in the frame before, and forgets an earlier change; a label that comes back asks again (`what_changed_while_the_lab_was_out_of_sight_is_drawn`).
- **Watch and Join room never stand side by side** in the party window when messages cross; the room to join wins.
- **A status and the red "!" stand on the health's line on a phone,** so the list of two players keeps its height. On the narrowest phones the lives of a Live Trial stand under the health bar.

**v0.44.0 (SIM 44, protocol 9)** is live since 2026-12-27: clouds that keep their kind, drop-ins that land on solid ground, and what came to the browser since v0.43.0. The rules are in [the design](creative-design.md), section 2.4.

- **A mist keeps its element** when steam or flame mixes in. A gas cell remembered only its main cloud, so the mist in it hurt as a nameless one: Choke on top, and Wet even from acid. Now each cell also holds the
  element that most of its mist came from. Equal parts are settled without regard to order or side. It takes one byte per gas cell, only once there is such a mist, in the hash and in snapshots. In a test of 55 pairs of hazards nothing hurts any more that
  the card doesn't name; before, 13 pairs did. `GasSnapshot::mist` gives it to the client.
- **Acid and electric clouds lost that extra Choke.** A bot that stayed in its own electric fog lost 17 health and now loses 8. Measured, their numbers stay.
- **A reaction blast takes 20 health (gunpowder took 30) and shoves a player once in a damage tick.** Before, every grain of a chain shoved, and the falls cost more health. It goes for Gunpowder, gas flashes and Slime with Flux or Electricity. The strongest
  shove in the first 1/60 s that reaches a player counts, and Gunpowder throws players 2.5 times as hard, because one shove now does the work of a keg. Nothing new is stored. In 90 duels between the books of league round 4, nearly all with Gunpowder, knockouts on
  the first turn fell from 18 to 7. At tables of four to six, eliminations on turn one fell from 10 to 1 in 180 matches. Powder still makes 82.5% of the knockouts between these books (86.4% before), and the one book without it wins 20 of 72 tables (16 before).
  With the ready-made books nothing moved: the opener wins 203 of 352 decided duels (206 before), and none of 360 had a knockout on the first turn.
- **A drop-in lands on ground that holds.** The room took any single cell for ground, and dropped a player through the shell of a broken jar into acid. Ground is now as wide as the body, three cells thick and without
  anything harmful within 16 px. On all 15 maps with random damage, 0 of 360 landings hurt within three seconds after the shield (33 before), and 1 of 225 with much heavier damage (21 before). There are fewer places to choose from: 9.9 on average instead of 15.9 in ruined worlds.
- **A bolt runs through the whole cloud again,** drawn from a render-only record of the sim (`Sim::recent_discharges`). Each player has one damage strip that updates, and a sign under the feet shows a hazard that waits
  while its player aims. Cards and the A/B page add up kinds that can hit together, Wet and Oiled included; two mists show their rates without a sum.
- **Books, watching, fairer duel starts, bots that vary their shots and the drop-in after five seconds** come to the desktop with this version. They are described below, as they reached the browser.
- **The lobby's aiming tips are measured.** All 45 are fired from both starts on four seeds, up to 2° beside and with 4 points of power more or less, in the regular checks (`opening_tips`). Where no safe shot exists the card gives general advice.
- **Checks:** the full release checks passed on `0a35d4bd` (run 52109000121): all eleven browser suites, the client and headless tests, lints and the web build. Replays and element map recorded again with the final rules.

**On top of v0.43.0 in the browser** from 2026-12-27 (same `sim_id`, so no tag; desktop gets it with v0.44.0):

- **One list of books, with room for 128** (2026-12-26). The Workshop opens with the five ready-made books, and every book can be changed, renamed, copied, moved and removed. An untouched
  ready-made book follows changes to its recipes; an edited one is the player's own, and Reset or Add again brings the original back. The limit of 128 counts saved books, not untouched ready-made ones, and
  comes from the profile format: an older client refuses a profile with more. An import is always a new book, and so is a shared spell or example that a ready-made book has no points left for. The equipped book is saved now, and the
  Lab, the lobby and the Workshop agree on it. Order and equipped book are in profile field 6 ([format](handoff/profiles-spec.md)). Tested with profiles that the client before this one
  wrote, and with that client opening and saving a list of 62 books: nothing was lost or reordered. Pictures and a reload with 3, 12 and 60 books: `ui-walk.mjs --books [--mobile]`.
- **Who does nothing after a knockout drops in after five seconds,** at the safest place, and is told so before. Any key, pointer or touch keeps the full time to choose. A player who
  never presses a key wins 36% of trials against two Easy Bots now (57% before; an even share is 33%).
- **A name typed in the party form is kept** after a reload, and Create Room and Join Room show it.
- **A turn-based room bounds its wait for the result of a forfeited turn.** After 45 seconds or more it goes on, and whoever hasn't answered can come back as after a lost connection.
  A page that just came back gets the full time.
- **Live bots vary their shots.** With seven equally priced Balls, Easy used 2.34 different spells a match before and 7 now, Tactical 5.78 and 7. With the ready-made books they already used nearly every spell they could aim. [The comparison](playtest/live-variety.md) includes strength, timing, mixing and lightning through mist.
- **Three more duel starts move on their ledge.** On fresh seeds with 3° and 3 power points of aim error, opening wins per 100 games fell from 67 to 51
  on Skyforge Aqueducts, 55 to 49 on Alchemist’s Cistern and 58 to 56 on Frozen Reliquary. Perfect aim still favours the opener on Skyforge and Cistern
  (71–73%). Acid Catacombs, Belltower Foundry and Sunken Orchard keep their places. Both sides can still reach each other on turn one.
  [Mirrored duels, 3v3, Live and replay checks](playtest/duel-starts.md).

**v0.43.0 (SIM 43, protocol 9)** is live since 2026-12-27: a new rule for damage, livelier bots in Live Trials, and watching a match. The rules are in [the design](creative-design.md), section 2.4.

- **Kinds of damage add up, and there is no limit on the total.** Twice a second (`sim::DAMAGE_TICK`), in every mode, the world can hit a player once with each
  kind: Blast, Burn, Corrode, Shock, Choke. Of one kind the strongest hit counts, whatever the order. What a shot hits, its own blast, bolts and falls stay direct.
  This replaces the limit of 100 on lingering damage and the cap of 20 for Fire and Ember.
- **What a tick takes:** lava 6, acid 5, flame cloud 5, steam, acid mist and slime fog 4, fire 3, ember 2. Five seconds in lava and acid together take 110 of 120 health. The first try, lava 8 and acid 7,
  took 150: with books full of such pools and exact aim, 136 of 360 duels had a knockout in the first turn. Now it is 24, and 6 with an aim error of 3 degrees and 3 points of power.
- **An explosion is one hit.** A chain of gunpowder takes 30 a tick, flat. In 270 openings between Tactical Bots, most of whose books held Gunpowder, games with a knockout on the
  first turn fell from 173 to 7.
- **Mixing pays** ([report](playtest/damage-tuning.md)). At the same price and with the same delivery, acid and lava together beat the better of the two alone in all 96 shots on fresh seeds, by a quarter or
  more in 84. Over whole matches a book of mixed pools wins 58.7% of the decided duels in turns with exact aim, 58.8% with an aim error, and 58.3% in Live Trials. Combinations that hit at once win
  69.1%, 59.7% and 81.0%. With those, 85 of 360 duels have a knockout in the first turn with exact aim and 25 with the error.
- **Going first did not clearly gain.** With ready-made books and the aim error the starting player wins 180 of 360 duels (188 on the old rules), without a knockout in the first turn. With exact aim it
  was 243 (234), measured with flame clouds and steam one point higher.
- **One cloud, one kind,** the one its colour tells. Until now almost all lightning damage in Live Trials (93%, 480 matches between bots) came from lightning that ran through
  a cloud, 26 health a time and double when wet. Charged mist and its own pulse now take 2 a tick, a bolt cast through it 5, double when wet.
- **The world has its own time in turns.** It runs for 300 ticks from each cast or pass, however long somebody thought. While they aim, powders and liquids settle; reactions, fire,
  gas, lasting black holes and damage wait, and so does a fuse at rest. Mines keep watch, and a Gust Wave blows clouds away at once. A turn used to last 390 ticks of the world at least and up to 1,980. Whoever walks through a hazard while aiming is still hurt.
  The full Lava Tide keeps its own clock, because it ends matches without a turn timer.
- **Statuses hurt through their victim's own turn,** 1 health a tick, and fade at its end. Before, Burning took 10 at once as that turn began. Because it stays with the victim's own turn,
  it doesn't grow with the number of players. Chilled, Wet and Oiled now last through that turn too, so Chilled slows its victim's walk.
- **The Live Trial's budget counts woken cells.** On Sunken Orchard sand and fire ran at about a seventh of their speed. The woken cells are state now, hashed and in snapshots.
- **On screen** each kind has its own colour and sign, and cards name what goes on hurting. `SimEvent::Damage::ticked` and `TickStats::damage_tick` tell the client what belongs together;
  neither is stored or sent.
- **Bots in Live Trials** move on foot, stay out of pits and find their way back to a fight ([how](handoff/live-trial.md)). They hold their fire for four seconds, and whoever hasn't cast for eight draws one of them,
  five seconds later a second. Trials between bots in which nobody casts for eight seconds: 5 to 8%, a quarter of them before. A stand-in for a beginner wins 56% against two Easy Bots. Somebody who
  never presses a key still wins too often; that needs a change to the rules (backlog).
- **Watch your party play.** Friends who arrive late or sit out a turn-based match can watch from the Lab. Players see who’s watching. Drag to look around or follow each turn, then join the next room. If you forfeit while others play on, you can keep watching. When you reload, you and your bots wait until the whole match history has played before taking a turn.
- **Checks:** the full release checks (run 52079442330). Replays and element map recorded again.

**On top of v0.42.0 in the browser** (same `sim_id`, so no tag; desktop gets it with v0.43.0):

- **You see your party in the Lab.** Every friend has their name overhead in their colour and a short status while they are busy, such as "Anvil". Friends in Practice or a
  match, with a hidden tab or offline are named ghosts by the portal; before, a hidden tab made a friend vanish after 30 seconds. The release checks walk three friends through
  it on desktop and phone.
- **Reloading in a long turn-based match works.** The room sent its whole history at once, and in a match of more than about 250 inputs the relay then closed the connection as too slow, on
  every try. It now sends portions, as Live already does (`crates/relay/tests/turn_late_join.rs`).
- **The relay sends everything large in portions,** files and the state of a running world included, and what a room, a socket and an address may hold has a limit. A late joiner on
  a slow line gets a busy world complete, and nobody waits for a slow reader (`crates/relay/tests/room_addresses.rs`, `crates/proto/tests/room_capacity.rs`).
- **A press just under half a second no longer opens the explanation instead** on a phone that draws about ten frames a second. 1 of 320 presses did in the walk with three friends.

**v0.42.0 (SIM 42, protocol 8)** is live since 2026-12-26. It holds these and everything the browser got since v0.41.0, listed below.

- **What a caster throws flies through embers in the air** ([rule](emitter-spellcraft.md)). The first ray of an exploding Fan used to throw up embers that set off
  the other rays. Payloads still go off in the embers of their carrier, and embers that rest on something stop every shot. It is the only change to the rules.
- **The game says how to cast** (from a play-through with a friend's link). Until a device has cast once, a line stands over the player's own Artificer: "Pull back anywhere, let go to
  cast" by touch, "Aim, hold and let go" with a mouse, "Aim and click to cast" in a Live Trial. A tap that casts nothing makes it jump. It keeps clear of rivals,
  the controls and the player's own aim. The desktop app keeps no device settings, so it shows there again after each start.
- **One button to play with the party.** "Play together" opens a room that everyone in the Lab follows into; "Join room" brings back whoever sat out.
- **New Room keeps the play style, the rules and the map.** Teams still start fresh, and a custom map that only the old host had is replaced by the first map.
- **Left out for a larger version of the rules:** a limit on what blasts of powder cells take, electric clouds counting towards the limit of 100, and
  the Live Trial's budget counting woken cells only.

**On top of v0.41.0 in the browser** from 2026-12-26 (same `sim_id`, so no tag; desktop gets it with v0.42.0):

- **A running match can be joined at any moment** (2026-12-26). In 136 of 300 six-player Live Trials between bots there was a moment, up to 6 seconds long, when the
  match could not be restored from its own snapshot, so nobody could join late or come back after a desync; in duels it was 13 of 300. A shot's
  direction made from a slow movement comes out up to 1.42 times too long, and the check on snapshots refused it. Now 0 of 1,050 matches, random legal spells
  included. CI plays three of those matches, and the harness example `restore_census` searches for more. No match plays differently.
- **A friend's link explains itself** (2026-12-26, from a play-through with one). A phone held upright says what waits, for example "A friend invited you to their party. Turn
  your phone sideways to join", and mentions the rotation lock. Create Room offers a party of three or more Arcane Party first. In a lobby, a press on a row that
  moved up in the last 1.5 s no longer hits somebody else: kicks and team changes are ignored then, and a book or outfit goes to one's own seat.
  The Workshop says "3 on cast" instead of "3 now".
- **Friends stay together for the next match** (2026-12-26, from a play-through with a friend's link). New Room after a party's match brings the party along; the finished
  room no longer pulls people in with "already started". Leaving a lobby frees the seat at once, a lost connection after 120 s, and a returning player takes a seat back.
  If the host leaves, the next player is told they are the host now. Rooms from outside the party are still never announced.
- **Four maps start duels at fairer places.** Whoever went first won 72% of 480 duels between Tactical Bots (63% with a typical aim error of 3 degrees), because every duel
  on a map starts at the same two places, and there the first shot dealt twice as much as the answer. 3v3 was even. Crystal Conduit, Drowned
  Apothecary and Volcanic Forge now start at an outer pair of places, Belltower Foundry on its inner ledges. On fresh duels the first player wins 62%
  there with perfect aim (86% before). With the aim error it is 55% there (72%), and 58% over all 15 maps (63%). A first shot still arrives. Acid Catacombs stays: no safe place with a first shot is fairer.
- **Replays carry their map,** so one recorded today still plays after a map has changed. Replays from before find the version they were recorded on
  (`content::builtin::former_levels`). In a match, the host's map goes to everybody as bytes, so two builds with different maps cannot drift apart.
- **A new player sees the game sooner** (2026-12-26, `scripts/perf-wait.mjs`). The Lab's music no longer shares the line with the game file; it comes
  right after it, with the Lab's picture, and still plays 0.2 s after the first press. On an emulated slow phone at 8.1 Mbit/s the name question comes after
  10.9 s instead of 12.8, by a party, room or spell link too; on a desktop at 50 Mbit/s after 3.1 instead of 3.3. At 1.6 Mbit/s it comes almost 10 s sooner,
  and the music follows about 4 s after the first press.
- **Building a first spell is easier** (2026-12-26, from a play-through that built two books by hand). Untouched books say "New book"; a rune lands behind the one the
  player tapped; a further emitter shows its price as "2+5"; waits read "every 2nd turn" and show before the choice; cards name what goes on hurting ("Lava 15/s",
  "Lightning 26+"), which some left out almost entirely (`card_gaps` compares every card with what the spell takes); "Try combos" stands beside a spell with one piece.
- **My side in a team match is easy to see.** Teammates wear a shield over the head and beside their name, whatever their colour. The list of players starts
  with me and my team, turns see-through while somebody is behind it, and no longer jumps on phones ([marks](ui-and-audio-spec.md)).
- **The Tactical Bot finds its way, sets traps and plays along in teams.** With only Tactical Bots in 3v3, 26% of turns pass without a cast (42% before). Mostly no shot
  had reached anybody, and it only ever walked straight at the nearest rival. Now it goes around walls, climbs in stages, or digs when there is no
  other way, and it leaves Caldera where a rival stands or will pass. It stops 60 px short of a rival, and never on the rim of a lava
  vat: on Volcanic Forge 23 of 128 duels had ended on turn 2 because one Firebomb threw it in, now none does. It is about as strong as before (313 of 600 duels against the old one), a player
  waits no longer for it, and the Easy Bot plays exactly as before. Measure with `ui-walk.mjs --bot-think TURNS --bot-team [--mobile --slow 4]`
  and the harness example `bot_passes`.
- **Falling sand, water and gas take less time.** Cells that nothing woke are left out: 23% less time for the automaton in three six-player Live Trials (9 to 42% by map),
  with identical results ([figures](perf/2026-12-26-unwoken-cells.md)).
- **Three Workshop fixes for touch and slow pages.** On a phone, a rune can be dragged after a long press, and the explanation of a tap no longer covers the
  list of elements that the tap opened. A double-click that falls into one frame also removes a rune that wasn't selected.
- **The spell bar names a hand-made spell by what it is.** A Water Liquid with Size was called "Size", and an Electricity Gas and an Electricity Ball
  read the same on a phone.

**v0.41.0 (SIM 41, protocol 8) is live** from 2026-12-26; the desktop builds follow from the tag. Desktop players also get everything below that the
browser has had since v0.40.0.

- **A flying Ball acts on the liquid it crosses**, as its Element does on touch, and a plain Trail as Fire (#6b0d8879). Fire hisses in water and lights oil,
  Lava boils water, Ice and Snow freeze a thin track, and Electricity charges the pool. The Ball itself flies on unchanged. The steam comes out above
  the surface and is too thin to scald ([rule](emitter-spellcraft.md)). Of 80 duels between the ready-made books, 74 were identical without it.
- **Ignis: a volcano that waits.** Caldera erupts when someone comes near instead of on impact. In 240 duels it had caused all 25 knockouts on the first
  turn. Burning Veil is a cloud of fire that hangs for a turn, and Fire Drill is shorter and waits 4 turns.
- **High Tide is a real wave** (2026-12-26). It throws a body of water that lands on the rival and runs on, for 10 points and a wait of 3
  turns. Its 6 extra points come from Eye of the Storm, which has one Duration and two Sizes less and waits 7 turns instead of 8. Saved copies keep the old
  recipes. In 240 duels under the v0.41.0 rules the median stays at 7 turns, none ends on turn 1, Zephyr wins 38% (51% before) and the other books 38 to 59%.
  Zephyr has nothing to cast on 34% of its turns (33%). The Easy Bot wins 60.0% of 240 duels against the beginner stand-in (57.5%).
- **A slow press on a phone counts.** A button explains itself after 500 ms instead of 350.
- **Not in it:** a limit on what powder blasts take, electric clouds counting towards the limit of 100, and thrown Balls that fly through
  airborne embers (in v0.42.0).

**On top of v0.40.0 in the browser** from 2026-12-24 (same `sim_id`, so no tag; desktop gets it with the next version):

- **Five big ready-made spells reach the rival** (2026-12-25): Sandfall, Fault Seeds, Fuse Garden, Updraft and High Tide. On the same
  turns of the same matches they could hurt the rival on 3 to 7% of turns; the new recipes on 26 to 56%. They trade damage for a heap of sand, a
  minefield, a bed of acid, a ride and a soaking. In 240 duels between Tactical Bots the median stays at 7 turns, 17 end on turn 1 (25 before) and
  every book wins 46 to 59% (36 to 65%). The Easy Bot wins 58.2% of 600 duels against the beginner stand-in (65.0%). Those numbers include a new Burning
  Veil, which waits for SIM 41: Ignis is the default book, and that is part of the `sim_id`. Saved copies keep the old recipes.
- **The Tactical Bot goes where it can hit** (2026-12-25). It walks closer, digs its way out and wastes fewer turns, and won 101 of 160
  duels against the bot before it. With both seats played by it, the median duel lasts 7 turns instead of 17.
- **Spells that split again and again are lighter to run and to draw.** A liquid jet looks up its cells instead of searching a list: that search
  was 77% of the simulation in a spell with hundreds of jets. A release works out its colours once, a large Ball is drawn from three stamps,
  and only layers that changed are uploaded. Results and pixels are the same. The most expensive known spells are a permanent test
  (`crates/harness/tests/split_cascade.rs`).
- **How much lag is left** (2026-12-24, quiet desktop, software drawing, script time around one cast in practice, medians of 7 or 8 runs).
  The kind of spell that lagged ("chain fire") had a worst frame of 90 ms under the v0.39.0 rules; since v0.40.0 it is 35 ms, and the page grows
  by about 20 MiB instead of 41. The most expensive spell we know ("oil lake") still has a worst frame of 73 ms, after 105 ms in v0.40.0, though
  the runs overlap. A plain Ball: 15 to 20 ms, unchanged. The update above made no measurable difference to chain fire.
- **Start-up code runs once** (2026-12-24). The linker put 17 KB of it in front of every function the page can call: 13,317 runs by the middle of a
  match, about 5% of all script time. `main` now runs it once (`crates/client/build.rs`), and `check-wasm-size.sh` refuses a build that has it back.
- **A quick double-click in the Workshop counts on a slow page too** (2026-12-24). Two clicks had to be seen within 450 ms, and a page sees them only
  when it draws. It was also why the Trial Lab walk timed out on slow machines.
- **Volta's Chain Fork forks.** One electric Line with a Split replaces two Lines that left 3 degrees apart. Saved copies keep the old recipe.
- **A gentler Easy Bot.** The full books had raised it to 70.2% of 600 duels against the beginner stand-in; it now wins 65.0%. With 25 health
  more than every rival it wastes half of its turns, and it swaps a spell that can't reach on 30% of turns instead of 50.
- **Crowds of Balls are lighter to draw** (2026-12-25). Marks that later Balls hide are left out, all projectiles share a few layers
  instead of one sprite each, and converted colours are remembered. In the spell with the most Balls, medians of six runs in practice, together with
  the start-up fix: script time over 9 s from 1,674 to 1,303 ms, and the page grows by 5 MiB instead of 14. The pictures are the same.
- **What everyday play costs** (2026-12-25; whole matches with the ready-made books, `scripts/perf-match.mjs`). The largest shares of
  script time are the simulation (22 to 23% in a six-player Live Trial), sending the drawing to the graphics card (15 to 16% in a four-player turn
  match) and sending the map (8 to 10% in Live Trials). The page grows in its first match by up to 48 MiB, then levels off.
  On an emulated slow phone, three fixes together: checking the bots' books again for every shot they try, 33 to 37 ms a second, is gone; the next
  pieces of music stop the page for at most 17 ms instead of 71; and the map takes 3.6 ms a frame instead of 4.9 to 5.9.
- **The falling sand leaves out cells that nothing woke** (2026-12-26, `docs/perf/2026-12-26-unwoken-cells.md`). They were 48% of all visits in
  six-player Live Trials. In V8 the automaton takes 9 to 42% less time, by map. Same results, same `SIM_VERSION`.

**v0.40.0 (SIM 40, protocol 8) is live** from 2026-12-23. The desktop builds are published.

- **Split shares the spell** (operator, 2026-12-23). Each of N rays has 1/N of the damage, reach, size, force, duration and material, through
  every stage of a chain and at every rebound. The remainder is dealt out, so all rays of a stage carry exactly one spell
  ([rule](emitter-spellcraft.md#split-shares-the-spell)). The strongest known cascade fell from 2,791 damage to 59; without its Splits it does
  71. The price stays 1 point per ray. Hot material still hurts by touch.
- **What that costs Split:** over 120 duels per cell, books with 2, 3 and 5 rays a spell win 5, 2 and 3 against the same points in Power with the
  league scripts, and 11, 4 and 0 with the Tactical Bot (44, 23, 5 and 53, 39, 18 before). Sharing the reach by the square root, or not at all,
  still leaves it far behind (`split_shares`, league runner).
- **The five ready-made books spend all 100 points.** Copies that players saved keep their recipes.
- **Nobody stays buried at the top edge of the map.** After a third of a second a hole of their own size opens round them. Rock that nothing
  breaks moves them to the nearest free place.
- **Not in it:** shots that fly through airborne embers, and the limit on cloud lightning. They wait for the operator.
- **The Easy Bot plays the stronger books too.** It won 83 of 120 duels against the beginner stand-in, where 600 duels with the old books gave
  63.2%.
- **Split cascades cost far less:** 26.1 to 1.2 billion instructions a cast for a chain of burning, exploding balls. Long On Bounce chains with
  oil still cost up to 42.

**v0.39.0 (SIM 39, protocol 8)** was deployed and tagged at `f70d12ae` on 2026-12-23. The desktop builds are published. They also bring
everything listed under "in the browser on top of v0.38.0" below.

- **Split is limited only by the 100 points** (#68ba9c50), with a technical ceiling of 100 rays. Each cast has its own launch limit, so no
  spell fizzles in a crowd, and at most 100 streams pour a tick, in turns. On a simulated slow phone two players with 20 to 40 rays each
  leave it at most 0.3 s behind. Six players with 98 jets each leave it 4.7 s behind, and it catches up within 5 s.
- **Warp works in open air** (#bbad1d24). It still prefers clear ground beside the end point; otherwise the caster appears in the air and falls.
  Burning, charged and harmful cells no longer block it.
- **Burning oil on moving water burns out.** Water spreading sideways used to take the oil's burning turn away.
- **A painted line keeps up with the pointer** in practice (#6b3f45cf): one act carries the pointer's whole path since the last tick.
- **A faster gas step** with the same results: 46% fewer instructions when a bot plans. On a simulated slow phone the Tactical Bot acts
  about 30% sooner than before it.
- Old books whose extra Split levels never did anything lose those levels only if counting them would pass 100 points.

**In the browser since 2026-12-23, on top of v0.39.0** (same `sim_id`, so no tag):

- The Lab's picture is a lossless WebP that the page decodes itself, 422 KB smaller, and the game file loses its picture reader. It's asked for
  as soon as the game file is in. Browsers that can't read WebP get the PNG.
- The relay stops itself after five minutes without rooms, parties or sockets (`RELAY_IDLE_EXIT_SECS`), and Fly's own auto stop, which cut
  running matches, is off. Creating a room or party is tried once more if the server doesn't answer.
- A turn survives a network stall. After about eight seconds without a network during your own turn, everything reached the room at once, it
  refused part of it, and the turn sat still: 33 s on a real page, now 6.7 s, with the cast shown once and no reconnect. The page holds back
  once 6.7 s of play is unconfirmed, and sends again what the room refuses, in P2P too (`crates/net/tests/lost_messages.rs`).
- Music is unpacked four seconds at a time while it plays, sample for sample the same (`scripts/music-walk.mjs`). At match start the page needs
  339 MB, down from 485, and on a simulated slow phone the worst frame of the first three seconds fell from 160 to 218 ms to 120 to 167 ms.
  Chromium now loops a battle layer at the end its manifest gives; it used to jump back 6.5 ms early.
- The Easy Bot looks less clueless and is as easy to beat: over 600 duels it wins 63.2% against the beginner stand-in, 64.2% before. When
  another ready spell would reach, it takes that one on half of those turns, and when nothing reaches it sometimes walks closer first. Runs of
  three or more pointless casts halved, from 31 to 16% of its casts.

**v0.38.0 (SIM 38, protocol 8)** was deployed and tagged at `26ed5e98` on 2026-12-22. The desktop builds are published.

- **A jump that always works** (#33ef8500). A new press on the ground jumps 35 px without fuel; a press in the air, or a held first press near
  the top, hovers. Under water each press is a stroke. In Instant Movement the start of a jump is eased over the measured delay, within the
  same 6 px limit. Hover no longer cuts a fast rise short.
- **Every landing counts.** 40% of landings went unnoticed, among them one deep fall in five. Damage amounts are unchanged. In four-bot
  Live Trials falls are 8.5% of damage, up from 7.1%. Only the Tactical Bot brakes.
- **Balls take on the caster's speed** along each ray, forwards only (#988c09aa), so nobody runs into the back of their own shot.

**In the browser since 2026-12-22, on top of v0.38.0** (same `sim_id`, so no tag; the v0.39.0 desktop builds have it):

- [Recorded element sounds](superpowers/specs/2026-12-22-element-sound-composition-design.md) by CLyonsDev (PR #40). Each tick reports
  which materials touched and which liquids fell or landed (`TickStats::contacts`, `TickStats::liquids`; not part of the state hash).
- A loading screen with a download bar and a ring that keeps turning, on top until the game's picture is finished (#7d93de4b).
- Bots that look after themselves better. The Easy Bot leaves lava, fire and gas, jumps when it has to, misses close, and sometimes just
  wanders; over 600 duels its share of the damage it does to itself is 37%, down from 61%, and it beats a beginner stand-in in 61.5%, up
  from 54%. In Live Trials the Tactical Bot steps back from its own electric and burning clouds. Every bot match picks a starter book at
  random. Hurting yourself stays part of the game.
- Long spells are easier to build (#5fc21df6). The rail shows eight runes at once on a computer and six on a phone, up from five. It scrolls
  while a rune is dragged near its end, a gold line marks the drop, and the arrow keys or the Move buttons shift the selected rune.
- Bots think without freezing the page (part of #1538854a). A turn is planned a few milliseconds per frame. With the Tactical Bot on a desktop
  page the longest frame around its turn fell from 453 to 41 ms and it still acts after 0.6 s, with no loss of strength. On a simulated
  slow phone the longest frame fell from 2.2 s to 0.2 s; there it acts after about 4 s and deals 8% less damage.
- Painting fast in practice leaves no gaps (#6b3f45cf), and a cast goes ahead of queued paint. In the map editor the Feedback button stays
  on the page when a party is connected: the wider Party button used to push it off at 1280x720. The full desktop suites found that, and
  from now on they and the phone suites run for every client release.
- A smaller download: the game file is 390 KB smaller, 5,355,321 bytes compressed, with 394,679 left under the limit. The browser build leaves
  out engine parts no game code used, and a small printer (`console.rs`) replaces the log plugin; engine errors and warnings still reach the
  console. Desktop keeps its feature list. The next small step is the Lab's picture and the PNG reader (about 370 and 44 KB).
- One command for all desktop and phone suites, once more with a party connected (`scripts/full-suites.mjs`, see `tests/ui/README.md`).

**v0.37.0 (SIM 37, protocol 8)** was deployed and tagged at `901662a6` on 2026-12-22. The desktop builds are published.

- **Slower lingering damage** (#01dd2369). Per second: Lava 30 to 15, flame cloud 90 to 12, Electricity 60 to 12, steam 30 to 10, brine 26
  to 8. Only the worst source counts. In turn-based matches lingering damage, with Burning, Corroding and Choking at turn start, stops at 100
  until your own turn ends. The tide keeps 30, and blasts, direct hits and falls are unchanged. In lava-heavy duels at 3° the loser
  never cast in 10%, down from 69%; with four players the third and fourth never cast in 5 and 9%, down from 65 and 69%.
- **A lagging page still shows what happened** (`catch_up.rs`). It used to skip the effects, sound and damage numbers of every tick it
  replayed: in turns from about 130 ms behind, in Live Trials after a freeze of about 200 ms. Now it shows the last half second in full,
  and casts, knockouts and one damage total per player from up to 3 seconds back.

**v0.36.3 (SIM 36, protocol 8)** was deployed and tagged at `3c3eccc2` on 2026-12-22. "Not safe there" shows beside a
refused respawn pick, the phone connection readout is clear of the Live Trial clock, and the "may hit you" warning is gone.
It includes two changes by CLyonsDev that were already live in the browser: [layered battle music](music-guide.md) (PR #38) and the
gas shader compiling during the load (PR #39), so the first gas no longer freezes play for 1 to 1.5 seconds.
The desktop builds are published.

**In the browser since 2026-12-22, on top of v0.36.3**, and in the v0.37.0 desktop builds: a hover gauge above your
own Artificer (#65030dcb), leaving Practice puts you by the door you came in through (#f3f2ed49), the doorway shows the practice area
(#ec767e08), and the feedback form says when your match is paused.

**v0.36.2 (SIM 36, protocol 8)** was deployed and tagged at `fbbb4437` on 2026-12-22. The desktop builds are published. Harmful gases stay visible where
clouds pile up: mixed gases show as drifting patches, each in its own look, and a gas dense enough to hurt keeps a quarter
of the cloud. At phone size, drawing work rises 1.5% with five overlapping clouds
(1.4% with lighting off, as on slow devices) and 0.3% with one. A new test compiles every
shader we ship (`shader_check.rs`).

**v0.36.1 (SIM 36, protocol 8)** was deployed and tagged at `fe0c08d1` on 2026-12-21. It adds Instant Movement: the
player's own body is drawn at once in a Live Trial, at most 6 px ahead of the room, and the aim guide starts from the
full prediction. Hits do not change, and replays end on the same hashes as v0.36.0. With bots at a 100 ms round trip, no
hit of 201 landed more than 8 px clear of the drawn body, against 30 without the limit. With uneven frames it was one of
146, by 9 px. The operator played it and said on 2026-12-22 that the networking feels a lot better. Tick-stamped inputs
(PROTO 9) follow only if the measured corrections call for them.

**v0.36.0 (SIM 36, protocol 8)** was deployed and tagged at `0b6dae1c` on 2026-12-21. The desktop
builds are published.

- **Spells:** the five bugs from the [spell library QA pass](playtest/spell-library-qa.md), a 30 s minimum wait on lava,
  a "may hit you" warning that follows payloads, On Impact payloads that carry into the player hit, Volcanoes that drop
  to the ground, At Peak throws that open clear of the caster, and a new recipe for Caldera.
- **Looks:** each Element reads as itself on every emitter. Each gas in a shared cell keeps its own look, so Slime,
  Hex Ooze and Electricity no longer turn Acid green in smoke or steam.
- **Final tide alert:** a page 12 or more ticks behind skipped it. It is now never skipped (`tick_callout`). The rendered
  final tide walk found this.
- **Walks:** the respawn walk clicks again after a refused pick, as a player would, and fails if a safe pick is ignored.

**In progress:**

1. **Matches no longer cut off by Fly** (`feat/relay-sleeps-setting`). With two machines awake, Fly's proxy sets one aside about every six
   minutes, even with a match on it, and everyone there reconnects at once. The code is live; the setting waits for the operator.
2. **v0.40.0 (SIM 40)** (`feat/sim-40`): arcs from electric clouds count towards the limit of 100, thrown Balls fly through airborne embers, and a
   player entombed at the top edge gets out. In its last checks; the two rule changes wait for the operator.

League round 3 is played (SIM 39, 2026-12-23): [results](../playtests/league/README.md) and
[what it says about the library](../playtests/league/organizer/sonnet-s1-after-round-3.md). The operator decided on 2026-12-22 that the
first-turn rules stay as they are; `proto/first-cast` stays an unmerged experiment.

**After that:** relay metrics after a privacy review.

**With the operator:** three Workshop design studies. The lead recommends the third, `design/workshop-look`.

## Spellcraft, SIM 34 and protocol 8 (2026-12-21)

The [current Workshop design](emitter-spellcraft.md) takes precedence over older spell and slot
descriptions below. One 100-point book funds seven equal shortcuts. Five emitters, 18 modifiers,
seven triggers and six enhancements make 36 cards. The Workshop has 27 paired lessons. It names
each spell as the recipe changes. Players can keep a custom title on shares and replays.

[Element reactions](element-reactions.md) use the same contact rules in the simulator and
[interactive map](element-map.html). There are 42 forms and 110 directed contacts. Additional
phase transitions remain proposals. [Measurements](playtest/enhancement-flood.md) separate
the full-grid stress case from real-time matches. [Unscored league preparation](../playtests/league/README.md)
now includes the checked reaction map, scripted aim and the same per-ray numbers as the Workshop.
Starter books still come from the authored roster.

The [QA ledger](playtest/coverage-map.md) lists the regression checks. Use a browser for persistent
storage, sharing and public rooms. The desktop preview keeps work only until the app closes.

## Artificers release candidate (2026-12-15 UTC)

The public repository and browser app use **Artificers**. The game opens in the shared
Lab with a first-visit name choice. Players can practice together, build spells in the
workshop or go straight to a duel. The [Lab plan](handoff/lab-rollout.md) and
[coverage map](playtest/coverage-map.md) describe the browser checks.

Browser storage is scoped to the new origin. This release starts a new profile, link
and replay namespace. Older files and invitations are outside the supported set.
Simulation version 19, protocol 6 and observations 6 remain unchanged.

## Earlier work (2026-12-10)

- **Operator on phone (2026-12-12): "I like how snappy the game UI feels, good work."** Keep UI snappiness a quality
  bar as Wave 2 adds UI (input-to-response latency, no heavy work on the UI frame).
- **Merge train (2026-12-12 ~19:00; detail in `docs/handoff/pm.md` resume point):** live = P0 fix + Music-1 (`a5fcce7`);
  main = SB-0 + Nat-2 + QA5. Next: int-content (Codec-1 + Prof-1-pure) → int-music → SB-1+SB-2 → SB-4 → Docs-Align →
  Items-1-codec → Replay-1-core → SB-3 → SB-5 (with a SIM bump) → deploy.
- **Now (2026-12-12 evening):** P0 fixed and live (`sprite_fix.rs`; no upstream Bevy issue, operator ruling).
  **SB-0 landed 31456af** (SIM 13 / PROTO 4; not deployed alone: placeholder books until SB-1). **PM drives:** Music-1 `dc67dead`, Nat-2 `6e4c6d55`, every merge
  and deploy. **Lead drives the Neon fan-out** and hands finished branches to the PM: SB-1 `64e87ad6`, SB-2
  `544bf0a3`, SB-3 `25138866`, Codec-1 `ff2a82f1` (done, `ff10d2b`), Prof-1-pure `51dfd5ff`, QA5 `eaf0012c`
  (docs only). **Merge order:** Music-1 and QA5 any time; after SB-0 lands: Nat-2, SB-1, SB-2, Codec-1 (its
  `ui::docs` switch rides PROTO 4 if merged before v4 ships, else 4 → 5), SB-3, Prof-1-pure.
- **Locked execution sequence (operator + lead, 2026-12-12; supersedes the order below where they differ):**
  1. **Now:** ~~Q4F~~ + ~~Mob-1~~ **merged 9f16044 (SIM_VERSION 12)**, gated on a remote fdx host (CI, walk A–F
     337/337, relay, e2e with reload, real-clipboard P2P all green); **Mob-3 merged 173f878** (gated on the merged
     tree: incl. 60 s away + context-loss rejoin e2e); **Mob-2 merged 1a77c67** (integrated with Mob-1/Mob-3 by
     Mob-2b `8a9a021a` after the 04:05 reboot; local gate: CI, A–F 337/337, `--mobile` 844×390 + 800×360 with real
     portrait gate / keyboard bar / hold / slingshot / pinch, relay, e2e, P2P all green). **Mobile Landscape is on
     main.** → **the second preview app was live and verified** (a753451/1f9a83e; retirement of the original app went to the Concierge)
     → **Running (lead GO, 2026-12-12 05:17, all Gemini Neon, local):** SB-0 `c4feea84` (`../artificers-sb0`),
     QA-Driver `958366e2-3864-4e40-9779-5a5ca93cf5ef` (`../artificers-qadriver`), Nat-0 `6ca5ed16-2595-4ff6-9f66-3728391f1db4`
     (`../artificers-nat0`; the PM pushes and triggers its workflow), Nat-2 `6e4c6d55-c56a-4c82-b314-f2710714a287`
     (`../artificers-nat2`; speaker safety first, deps as a contract commit). SB-1..3 + Codec-1 after SB-0 merges. (retire the prototype app, no redirector) → QA-Driver.
  2. **SB-0 hold released (lead, 2026-12-12).** Crafted items (5 paintable jewelry/armor items with socketed runes,
     anvil + hammer animation, rune-driven item VFX) land as an additive **Items-1** unit (`ItemLooks`, Ultimates
     swap into a Legendary slot): no change to SB-0 or Prof-1. Spec → `docs/handoff/items-spec.md` (Fable).
     **Brief rules carried forward:** SB-1's spellbook decoder accepts earlier formats it can up-convert losslessly
     (`arb2.` survives a format 3 with painted items); Codec-1 factors the `w×h` indexed-pixel codec + validator
     (24+7 palette) as a reusable piece for Items-1's 16×16 items; Pass B (SB-3) uses **"Rune"** in player copy
     and `UiQaId`s (`card.craft.rune.*`) while Rust and `content/modules.ron` keep `Module`.
     **Wave 2:** SB-0..4 (Artificer, 5+2, earlier rename and theme, Codec-1, and **Keys-0**: binding registry +
     defaults, no hardcoded keys, inside SB-3) → **Prof-1 + Share-1** + **Keys-1** (Settings → Controls,
     device-local `artificers.keys.v1`; after SB-3 + Mob-2, independent of Prof-1), in parallel with **Lives-1..3**
     (per-match `cast: u32` numbers ride Lives-1, SIM 14). Prof-1 starts after `enum Provenance { Gallery { id,
     author }, Player { name } }` is in profiles-spec §2.2.
     **Rune expansions (Neon + Fable, from the Noita mechanics map; → artificer-spec):** **SB-4** content-only, six
     zero-new-primitive runes appended at indices 26..=31 (`short_fuse`, `rail_lens`, `twin_fork`, `float_rune`,
     `abyssal_drill`, `starburst_ring`). **SB-5** standalone sim unit (~2.5–3 weeks, one SIM_VERSION bump, before
     Replay-1): `Transmute`, `OnBounce` (≤ 3 per body), `Vortex` (Artificers and bodies), `PhaseStep`, `Boomerang`,
     `ShedEcho` (≤ 3 echoes), low-gravity sky-exit cull, 2-prong `twin_fork` preview.
  3. **Wave 3 (sim and modes, before shipping replays):** **Seats-1** (uncapped players: 32-seat configurable relay
     ceiling; non-blocking warnings: maps S 2–4 / M 4–8 / L 7–14, P2P > 6, Turn-Based ≥ 7, mobile ≥ 10) + Map-0..2 +
     **Live-1..4** (benchmarks as we go) + **WeGo-1..4** (reuses Live-1's multi-seat tick and Lives respawn; sealed at
     the sequencer in v1, P2P host-trust caveat) → **Replay-1..2** (IndexedDB `replays` store: 5 recent + 100 starred,
     64 MiB; `.artreplay` / `ARRP`; `#r=<id>&t=<tick>`) + in-match Inspect / Cast Log UI.
     **Native Desktop Client (APPROVED by the operator, 2026-12-12; spec → `docs/handoff/native-spec.md`, Fable):**
     unsigned early-access GitHub Releases on the project repository (every release carries macOS
     Privacy & Security and Windows SmartScreen "More info → Run anyway" notes; no paid signing yet); relay-only v1
     (P2P buttons hidden on native, a paste hint on P2P codes); a static `version.json` check on Create/Join
     (compiled-in Releases URL); release-on-deploy for every deploy that changes sim/content/proto (first public
     release after SB + Lives). **Nat-0 and Nat-2 are independent and start right after the second preview
     deploy.** Units: Nat-0 GitHub Actions 3-OS build + S/M/L bench (independent); Nat-1 `wss` online cross-play
     (relay-only v1), clipboard/paste/CLI, desktop window/quit UX (after Mob-2 and SB-3); Nat-2 native Rust synth
     behind `AudioCommand` (`bevy_audio`/`rodio`/`cpal`) with mandatory `--no-audio` for dev shells (parallel);
     Nat-3 OS file-backed `Storage` + `rfd` dialogs (after Prof-1); Nat-4 packaging + `modal.version_mismatch` +
     release-on-deploy (first public release after SB + Lives). About 5–6 track-weeks. **Prof-1 brief rule:** every
     persistent item (profile, device id, sync key, seat token, keys, quality, replays) goes through **one
     request-and-poll `Storage` adapter**, so Nat-3 is one file-backed implementation.
  4. **Wave 4 (Tigris + critical security review):** Prof-2 + Share-3 + Replay-3 (Concierge provisions the bucket on
     `artificers`) → Share-2 (Party Auto-Share) → Community Gallery (critical security review).
  Rollout is light (AGENTS rule 7): deploy freely, no zero-live-rooms gate.
- **Roadmap (operator, 2026-12-12), in order:**
  1. **Now:** QA4 playtest (`83e454d9`) and **Mobile Landscape Play-First** (Mob-1 touch & shell, Mob-2 compact
     layout & touch HUD, Mob-3 lifecycle & perf; spec `docs/handoff/mobile-spec.md` + Fable §7 ruling f5c25d1).
     **Contract merged 13af5c6. Spawned 07:36 on Gemini Neon high:** Mob-1 `d2b14f55-8e8e-47aa-84d6-c3b9ac6eb73f`
     (`../artificers-mob1`), Mob-2 `b8bb3abc-e6cf-4616-b47e-351f67c23562` (`../artificers-mob2`), Mob-3
     `a09c53e3-2a99-4505-8d92-0995b42924f5` (`../artificers-mob3`); targets `~/.cache/artificers-target/mob{1,2,3}`.
     Merge order: Mob-3 and Mob-1 as they land, Mob-2 last (its Playwright steps needing Mob-1's DOM run after
     Mob-1 merges). Profiles spec committed (2e29cd5, §6 c00be08); Prof-1's pure codec (new files under
     `crates/ui/src/profile/**`, plus the frozen-ids content rule as its standalone contract commit) starts when
     machine load allows.
     **QA-Driver** (small Gemini Neon unit, right after Mobile lands, before QA5): `scripts/qa-seat.mjs`, an
     eyes-and-hands browser seat (real `screen.png` + raw `ui.md` snapshot; real hit-tested mouse/touch/keyboard
     input via an append-only `commands.jsonl` with monotonic acks, never semantic bridge clicks) with a
     multi-seat smoke test. **QA5+** then puts Gemini Neon agents in browser seats with rotating archetypes
     (Visual Auditor, Mechanic/Chaos Auditor, a firewalled Naive First-Timer given no specs or known-issues) on
     desktop 1280×720 and mobile 844×390 / 800×360 touch, with widened turn timers for LLM seats, adjudicating
     findings against the specs and rule 12 before fixing. Living docs: `docs/playtest/coverage-map.md`,
     `docs/playtest/known-issues.md` (AGENTS rule 13).
     **Earlier rename (operator, 2026-12-12).** The project moved from the original prototype
     to a second preview title, repository and Fly app (17c0614). The PM planned the switch
     after Mobile + Q4F, with a smoke test, cross-machine join and scale-to-zero evidence.
     The Concierge was responsible for retiring the first app and revoking its scoped token.
     The operator accepted broken links and chose no redirect. The SB-0/SB-3 work included
     the profile format, storage keys, share codes, DOM IDs and browser bridges.
  2. **Artificer 5+2 spellbook refactor (operator, 2026-12-12), lands right before Prof-1:** drop "wand" everywhere;
     the class is the **Artificer**, players **craft** spells in a **spellbook** of **5 standard + 2 Ultimate** spell
     slots (was 4 wands). **Fable's contract spec accepted** (→ `docs/handoff/artificer-spec.md`; Neon reconciling the
     numbers): `Spellbook { spells: [SpellRef; 5], ultimates: [SpellRef; 2], swift }`, flat `slot` 0..=6,
     `ultimate_only` modules, `spell_cooldown(pts, ultimate)`, versioned `bsb2.` spellbook bytes (old `bsb1.` codes
     refused, no converter: lead ruling), SIM 13 / PROTO 4 / OBS 3. **Units:** SB-0 contract on main by the PM
     after Mob-1/2/3 and Q4F merge, with no worktree open (Pass A identifier rename gated on identical hash
     trails, then the types and version bumps); then SB-1 sim + content + codec, SB-2 agent + harness + bot
     budget, SB-3 ui + client 7-slot dock and editor in parallel; SB-4 Ultimates (Neon specs) can trail into
     Prof-1. Then `frozen_ids.ron`, then **Prof-1 (on hold until then)**. Mob-2: docks data-driven by spell count.
     **World direction (operator, 2026-12-12; Neon `docs/handoff/world-direction.md`, 3df95d2):** post-civilization
     planet, Artificers decode ancient runes and test spells in a Runic Simulator. Doc alignment of
     `creative-design.md` + `ui-and-audio-spec.md` (Neon) and the in-game pass (`content/theme.ron` /
     `render.ron` hexes, Simulator frame, copy map, rune glyphs, music prompts) land **with or right after SB-3**
     and **after Mob-2 merges** (Mob-2 is editing the UA spec). Neon suggested an interim title
     (alts `Runework`, `Artifex`, keep the prototype name): **operator decision via Concierge; no rename until then.**
  3. **Profiles & optional accounts** (spec `docs/handoff/profiles-spec.md`, Fable + Neon): **Prof-1** real
     browser persistence (fixes the MemStorage backlog item), portable `.artificers` profile file
     (export/import, Merge/Replace/Cancel, untrusted-input validation + fuzz), honor-system Grimoire Feats and
     lifetime stats (everything unlocked from the start). Then **Prof-2** optional Tigris-only cloud sync with an
     anonymous sync key, plaintext, zero PII, abuse controls, privacy notice; no OAuth/passkeys. **Gates before
     Prof-2 ships:** a critical security review of sync-key auth and `/api/profile`; the Tigris bucket and
     credentials are provisioned by the Concierge/lead (never `fly storage create` here; paths and Fly secrets
     only). The pure profile-codec work may start before Mobile lands if it doesn't touch Mobile's files.
     **Sharing (Fable addendum → profiles-spec §10):** one share bundle (`.artificers` with `flags` bit 0 =
     `BUNDLE`, items only, zero PII) carries inline `#share=` links, short `#s=` links, files and party fetches.
     Units: **Share-1** (with/after Prof-1) bundle + import + inline links + file fallback + `modal.share_import` +
     library browser (Default + Mine); **Share-2** (after Prof-1, PROTO 5) lobby "shelf" catalogs + on-demand
     fetch in `RoomCore`, Party source, device-local auto-share toggles; **Share-3** (with Prof-2 + its security
     review) `/api/share` on Tigris, short links (unlisted 128-bit `#s=` ids, no listing endpoint, 90-day expiry, `RELAY_SHARE_ENABLED=0` kill
     switch, `share rm <id>` deny list: **lead accepted**), takedown. **Order (lead):** SB-0..SB-4 → Prof-1 +
     Share-1 → Prof-2 + Share-3 (critical security review) → Share-2 (PROTO 5) → Map Sizes → Workshop UX →
     Community Gallery (critical security review).
     **Codec-1** (small unit, after SB-0..SB-3, alongside Prof-1's pure half, before its storage half): skin and map
     item bytes become versioned `content` codecs (today `ui::docs::{SkinDoc, LevelDoc}::to_bytes()` are interim,
     unversioned); the UI switches to them. **Skin model (Neon final): the Wardrobe's curated 24-colour palette + 7
     custom RGB slots**, `[SKIN_FORMAT = 2] ++ postcard{layers, custom, epitaph}` in `content::skin`; palette indices
     join `frozen_ids.ron`. Maps stored/shared as `LevelData::to_blob()`. Share codes `bss2`/`bsl2` (old refused).
     **Codec-1 bumps PROTO_VERSION** because the skin blob travels in rooms. Specs: `docs/handoff/artificer-spec.md` and profiles-spec §10 (ed34fbf).
     Budgets: standard spells ≤ 35 total, each Ultimate ≤ 20, no whole-book cap. PM
     decisions: `BUNDLE` flag reserved in format 1; format code lives in `content::profile` (relay will depend on
     `content` from Share-3).
     **4 Lives + pick-anywhere respawn (operator rule change; Neon UX spec + Fable contract, PM accepted as its own
     track):** per-Artificer `lives` (default 4), `TurnPhase::Respawn` at the start of the down Artificer's own turn,
     `Act::Respawn { x, y }` with one validator + deterministic fallback, INV-13; SIM 14 / PROTO 5 / OBS 4 (Share-2
     then PROTO 6). Units **Lives-1** sim + proto, **Lives-2** agent + harness + bots, **Lives-3** ui + client, after
     SB-0..3 and in parallel with Prof-1's pure half and Codec-1; Live Trial later reuses it. Spec →
     `docs/handoff/lives-spec.md` once Neon answers Fable's decisions 1–6. Also under study (no action yet): no hard
     player cap (map-size player-count suggestions) and Live Mode.
  4. **Map Sizes** (S 512×288, M 768×432, L 1024×576; Neon + Fable study): **Map-0** plumbing and S/M/L benchmarks
     (`content`/`agent`/`harness`/tests only, closed presets, observation scaling with an `OBS_VERSION` bump, M/L
     INV and hash-trail suites, native + wasm flood and gunpowder benchmarks at S/M/L to measure L before promising
     it on mobile): runs in any clean headless Gemini Neon slot, after Q4F (both touch `harness`/`agent`).
     **Custom sizes too (operator, 2026-12-12):** S/M/L stay as quick picks, plus custom `W×H` within engine limits:
     multiples of 32 px (chunk-aligned), a minimum (around 256×160 or 320×192), max 1024×576, aspect between about
     1:2 and 4:1 (**exact bounds from Fable at the Map-0 brief**). Map-0 adds validator bounds + alignment/aspect
     checks, PNG/share-code checks, observation scaling for arbitrary non-16:9 ratios, and benchmarks at the
     extremes (max area, widest, tallest). Lobby (Map-2/UI) shows the real `W×H` and a Small/Medium/Large
     cell-count tier and warns when a map is too heavy for phones, using Map-0's measured thresholds.
     **Map-1** camera, blast-front action director, edge arrows, per-level fuel/tide pacing, bot time-slicing:
     after Mobile lands (`camera.rs`, `input.rs`, sim pacing). **Map-2** World Canvas S/M/L, zoom/pan/brushes/prefab
     stamps, flagship map "The Belltower Foundry": paired with Prof-1 and the Workshop UX track.
  5. **Ongoing Workshop UX (Pixel Wardrobe + World Canvas)** as a standing track: Neon owns
     the UX direction; AGENTS rules 11–12 (features first, then simple presentation; deep, intuitive and
     optional; mobile in mind over time); pairs with Profiles & Sharing and Map Sizes. Waves sequenced alongside
     Prof-1 once Mobile lands.
  6. **Community Gallery (approved 2026-12-12, after Workshop UX):** Tigris-only (no DB), content-addressed blobs,
     per-type index objects + 60 s relay RAM cache, strict server-side validation + canonical re-encoding +
     server-rendered thumbnails, client re-validation of everything downloaded. Names + fixed tags only (no
     creator blurb); popularity from deduplicated downloads with decay (no likes in v1); anonymous publisher key
     minted on first publish (reused if cloud sync is enabled later). Publish terms: "Published creations are
     public and free for other players to play and remix in Artificers." V1 removal tools ship with it: client
     Hide/Mute, 3-report auto-quarantine, a private-6PN-only `sp gallery` takedown CLI (via `fly proxy`, separate
     Fly admin secret held by path only). AI moderation stays in Backlog. **Critical security review before it
     ships** (as for Prof-2). Prep done: `Item.provenance` reserved in the profile format.
- **QA4 merged e1e16fe** (Gemini Neon `83e454d9`, `docs/playtest/qa-report-4.md`): **gate PASS** (3/3 complete incl.
  an online match on the live deploy, 0 errors/violations/softlocks, replay ok, online host = joiner byte-identical).
  Pure cooldowns "dramatically cleaner and more fun than mana"; chains "electric, dramatic and fair". Findings:
  Q4-1 seat-1 turn-1 heavy-mortar alpha strike (70 HP before seat 2 acts) and Q4-5 Ignis Napalm Brush self-Inferno
  dud → **Neon ruled (2026-12-12), folded into Q4F's single SIM 12 bump:** Q4-1 heavy (base cooldown ≥ 3) wands
  start each non-Sandbox match on `cd: 1` (no nerf; round 1 becomes a skirmish, nukes unlock on each wizard's 2nd
  turn). Q4-5 brush nozzle fix for all brush wands (`BRUSH_START` 7 → 18 px; `step_brush` locks origin and
  direction at launch instead of following the caster) and Ignis wand 4 becomes a 3-way Napalm fan
  (`triple_cast` + Oil `material_brush` + `timed_fuse` + `spark_bolt`, 7 pts / 2 CD; Ignis 22/28 pts, ladder
  0/0/3/2). **Amended after Q4F testing** (oil flowed back onto a caster retreating on flat ground, ~55 HP): the
  brush material is **Gunpowder** (powder arcs forward, no backflow) and `BRUSH_START` is **22** px; the name stays
  "Napalm Brush" until SB-1 renames it "Powder Brush". Q4-2 `blink_step` reports
  pre-teleport coordinates; Q4-3 preview misreports rising airburst; Q4-4 brief `cd` wording collides; Q4-6 a
  non-active wizard KO'd in Intro/early Action doesn't end the turn/match (sim); Q4-7 crater gunpowder
  secondaries not grouped/attributed; Q4-8 unexplained 15 px shift + burn after `settled` → **fix unit Q4F**.
- **First human playtest (operator + a friend on preview-one.example, 2026-12-12):** "the bones are there", "pretty
  kewl". Feedback:
  1. The friend couldn't tell which wizard was theirs for 3 rounds (player identity).
  2. They want even more chain reactions.
  3. The UI needs to be a lot simpler.
  4. They're unsure about mana; the friend couldn't cast anything on the last turn.
  **Playtest Iteration 1 plan (Neon spec, lead-approved; AGENTS rule 11 sets the order):**
  - **Wave PI1-A, features, in parallel on Gemini Neon after deploy #3 and Fable's M1/C4 ruling:**
    - **M1, pure-cooldown casting with no mana:** `wand_cooldown(pts)` maps 1–4→0, 5–6→1, 7–8→2, 9–10→3; new
      `NoZeroCdWand` book rule; swap Volta slots 1↔3; Sandbox "No Cooldowns"; mana removed from sim, HUD,
      agent and bots.
    - **C4, chain-reaction overdrive:** fix 3 `Sim::explode` suppressors (gunpowder secondaries, keep and ignite
      crater liquids, ignite the Wood rim plus Embers); `CONDUCT_RADIUS` 90→120; RON tuning; overhead
      lantern/vat/keg rigs on both maps; 100-match soak and worst-case tick bench.
    - M1 and C4 share **one** SIM_VERSION bump, 10→11, with one corpus re-record.
    - **U1, player identity:** lobby colour and name carried into the match, "(You)", a `▼ YOU` marker with a
      ring pulse, a glow under the caster, an unmistakable YOUR TURN versus a muted enemy turn.
  - **PI1-A MERGED 2026-12-12** (spec plus rulings plus decisions in `docs/handoff/playtest-iter-1.md`; handoffs
    `docs/handoff/{u1,m1,c4}.md`): U1 47dd7c7, C4 1539ff6, M1 0725baf, corpus fe144e7, **SIM_VERSION 11,
    PROTO_VERSION 3**. Combined tree: full CI green, walk A–F 332/332, real-relay Suite B, 0 console errors.
    C4: 64×64 gunpowder max tick 0.15 ms; 100-match soak 0 violations, 0 full-HP one-turn KOs, max 73 Blast/turn.
    **For Neon:** soak wins seat 0 = 70, seat 1 = 29, draws 1 (first-move edge?); M1 Volta order follows the
    spec's numbered list `[1] Frost Prism, [2] Rainmaker, [3] Chain Bolt, [4] Thunderhead`, not a literal 1↔3 swap;
    U1 nit: brighten the `!` danger pip on amber cards; some `ui-and-audio-spec.md` prose still says mana (U2).
  - **Wave PI1-B (spawned 05:27, Gemini Neon high):**
    - **U2** UI simplification `039e31d9-ffc7-4522-ada1-e86426ecbaf2`: **MERGED 72624d0** (CI green; walk A–F
      333/333 at 1280×720 and 1920×1080, 0 layout findings, 0 console errors; real-relay Suite B; Neon STRONG
      VISUAL GO, "zero tweaks").
    - **CLIP** real clipboard + Paste buttons + localStorage seat rejoin `fb75cb38-81b3-4b9e-88bb-64406259168c`:
      **MERGED a54e7a8** (+ c68d9bb crawler UI-5 ignores re-selecting the active choice; 24271cb p2p-e2e opens
      the collapsed Match Rules). Combined U2 + CLIP tree: CI green (328 tests, P2P proof, INV-2), walk A–F 337/337
      ids, 0 layout findings, 0 console errors; relay Suite B; relay e2e with WS drop + **page reload** rejoin;
      P2P e2e with **real Copy / Ctrl+V / Paste** (no bridge typing) and honest denied-clipboard feedback.
      Neon VISUAL GO. Backlog HIGH "no real clipboard" and "reload loses the seat" are **fixed**.
    - Then: gitleaks + push, deploy #4 at zero live rooms, refresh :8090, QA4 playtest.

- **DEPLOYED 2026-12-12 ~01:44 UTC: https://preview-one.example** (app `<original-app>`, org `<org>`, sjc, 2 Machines,
  image 14 MB, main 5509e66). Gate: Integration 2 merged; full CI + walker A–F + real-relay Suite B on identical
  code; Neon GO on relay and P2P screens; `stage-deploy --smoke` green. Deploy fixes:
  - `--local-only` image build (9522154): the app-pinned token gets 401 from Depot;
  - flyctl failed to allocate IPs on first deploy, so a free shared IPv4 (66.241.124.17) and an IPv6 were
    allocated with `flyctl ips`. No dedicated IPv4 (that one is paid).
  Post-deploy checks:
  - /healthz 200; wasm br 4.7 MB with immutable caching;
  - WS upgrades forced to either Machine → 101;
  - the two-browser relay e2e against Fly (`RELAY_ORIGIN=https://preview-one.example node scripts/ui-walk.mjs
    --e2e`) passed **3/4**; the first run after deploy timed out at the guest join (20 s), the next 3 passed
    with a mid-match reconnect (~200 ms RTT);
  - native `artificers-cli join wss://preview-one.example` was welcomed (21 ms RTT);
  - auto_stop stopped an idle Machine within ~8 min.
  This host's local resolver cache held NXDOMAIN for ~1 h after deploy; public DNS resolved at once.
  **Spike complete → `docs/deploy/fly-spike-results.md`:** scale to zero confirmed (0 of 1 left running); cold start
  0.81 s; 6/6 cross-Machine joins with both Machines up; drain holds a mid-match Machine until the match ends.
  **Open:** (a) the first guest join after deploy timed out once (20 s), not reproduced; (b) a reconnect during a
  drain can't reach the stopping Machine, so the player loses the match (room resurrection, tech §4.5, is the fix);
  (c) `relay-e2e.mjs` needs an overall timeout; (d) `artificers-cli host` over https so a fully native match works on Fly;
  (e) the relay could log which Machine served a join (for spike evidence).
- **DEPLOY #2 2026-12-12 03:15 UTC: F1 + V1 batch live** (main a980de9). Gate:
  - full CI, walker A–F 332/332, real-relay Suite B and `stage-deploy --smoke` all green;
  - 0 live rooms (both Machines stopped; last drain logged 0 rooms).
  Live checks:
  - wasm `client-4bc02a43bbacd88c` is served, and `/healthz` is 200 in 0.1 s;
  - a **native `artificers-cli host https://` + `artificers-cli join wss://` match** finished with byte-identical logs (final
    90e7ba96628145b6);
  - the relay logs `join machine=… outcome=welcomed via=direct`, and the logs hold no tokens (only image
    digests are 32+ hex);
  - :8090 was refreshed to the same build.
- **After deploy (lead 2026-12-12):** no further Fly deploys until a clean, locally verified batch is ready.
  **Music integration is on hold** until the operator picks a model from the demos; worker `9caf3fec` is
  generating them under `~/.cache/artificers-music/`. Running on Gemini Neon high:
  - **F1 merged** (handoff + room-resurrection design note `docs/handoff/f1.md`):
    - `net::http_post` (contract, no new deps) and `artificers-cli host https://`: a full native match against
      https://preview-one.example ran with byte-identical logs on both sides;
    - the relay logs `join machine=… room=… outcome=welcomed|replayed|not_found` (no tokens or names);
    - **the first-join timeout root cause is fixed**: a cold sibling lookup gave an immediate RoomNotFound, so
      `Owners::find_for_join` now retries with backoff, and `Session` retries the initial join instead of
      aborting;
    - e2e scripts have overall timeouts and fail fast on a lost seat;
    - `ci.sh` and `relay-local.sh` honour `CARGO_TARGET_DIR`.
    Headless CI 302 passed, client 35/35. **These fixes are not live until the next deploy** (to be batched with
    V1).
  - **Fable ruling (§4.5, 8edcefe):** a drain uses a **relay-to-relay room handoff**: `RoomCore::export/import`,
    private `/internal/adopt`, and the owner cache confirmed by a probe. There is no protocol change, and
    client-quorum resurrection stays deferred. **Operational: `kill_timeout` 300 s is Fly's max, so until the
    handoff lands any deploy ends live matches with more than 5 min left → deploy only when no rooms are live.**
    The handoff needs a running sibling, so deploy.sh should start every Machine first; that is a new Fly
    command; **the Concierge approved it 2026-12-12** (the original preview app only, app-pinned token by path, deploy window only, min_machines_running stays 0). The PM adds it to deploy.sh when H1 merges. Objection fixed in H1: `find_for_join` warming retries only
    in the first ~15 s after start.
  - **H1 merged** (handoff `docs/handoff/h1.md`):
    - room handoff on drain (`RoomCore::export/import` contract with `HANDOFF_VERSION` 1; private
      `/internal/adopt`; a playing room hands off at the next turn quorum or after 20 s; owner-cache probe;
      falls back to running locally if refused);
    - the `find_for_join` 15 s warming window.
    Two-relay SIGTERM e2e: both clients finish on B. `deploy.sh` now starts every Machine before the rolling
    deploy (28f802e). Fixed the join_e2e flake (80→120 HP). **Lead GO requested** for deploy #3 plus a live
    handoff check (a second rolling deploy during a match).
  - **V1** `fc0824e6-6f11-460d-8f63-9ac48e3686b7` (`../artificers-p1`, `v1-visual-polish`): wizard sprite upgrade
    (spec from Neon), element colours on wand tips and projectiles, SwiftCast audio, and the P2P GUEST label.

- **Fly GO from the operator (2026-12-11, via Concierge → lead).** Org `<org>` (the operator's); the Concierge is provisioning
  **app `<original-app>` exists** (https://preview-one.example, own network, standalone: no shared services). Token path will be `$TOKEN_PATH (an operator-provided file)` (app-pinned rwcdC, else read),
  **minted 2026-12-11** (0600, expires 2027-03-12; the Concierge verified it reads the original preview app, is denied on
  other apps, and `apps list -o <org>` returns only the original preview app, so deploy.sh's preflight works). deploy.sh now runs flyctl from `deploy/` (4c1d2a7). **Deploy only when ALL hold:** (1) Integration 2 is fully merged
  (I2a, I2b phase 2, I2c); (2) full CI, UI walk A–F, real-relay Suite B and Neon's visual sign-off on the
  online/P2P screens all pass; (3) `scripts/stage-deploy.sh --smoke` is green on the merged build; (4) app and
  token path have arrived. Command: `deploy/deploy.sh --org <org> --app <app> --token-path <path>
  --i-have-the-gate`. The token moves as a path only. Never use the user-wide flyctl login. Never touch another
  app in the org, or another org. First validate the token
  read-only (`flyctl status --app <app> --json`). If the app-pinned token can't run `apps list --org`, switch
  deploy.sh's org check to `flyctl status` + `.Organization.Slug`. The post-deploy Fly spike is part of the
  deploy: fly-replay WS upgrade across 2 Machines, auto_stop vs open WS, 6PN sibling discovery, kill_timeout
  drain, `artificers-cli join wss://<app>.fly.dev`, idle footprint. Report the URL and results to the lead.

- **Lead decision (evening):** http://127.0.0.1:8090/ presented to the operator as a **verified playable
  local prototype** (P3a/P3b polish ongoing). Lead submitted `docs/deploy/gate-request.md` to the Concierge
  for async review. **Zero Fly commands until the operator OKs AND Integration 2 has merged.** Sequence:
  land P3a + P3b → refresh the :8090 build → Integration 2 (relay rooms via WsWeb, P2P fallback, `artificers-cli join`
  LLM seat, Suite B on the real relay). Leave `gate-request.md` alone unless Integration 2 changes a deploy
  detail.
- Design phase complete: `tech-architecture.md` v1.1 (Fable), `creative-design.md` +
  `ui-and-audio-spec.md` (Neon).
- Open between Fable and Neon (non-blocking): tech §8 N11 (relay is the primary transport, P2P
  the fallback; UI map wording and a P2P host/join modal), N12 (public rooms disabled with a
  reason; Quick Duel = local bot match).
- U0 merged (a04417d). Wave 1 running: A1, B1, C1, D1, F1, G1, each Opus medium in its own worktree.

## Roster (Wave 1)

| Unit | Agent id | Worktree / branch |
| :--- | :--- | :--- |
| A1 sim grid + CA | `55340b0a-0011-444b-bdf5-39ee8d3be1ef` | **merged 24e70f5** (handoff: `docs/handoff/a1-sim-ca.md`) |
| B1 content + RON | `752fcbb9-84b3-43f7-884e-85173903bb0b` | **merged 2a67994** (handoff: `docs/handoff/b1-content.md`) |
| C1 render spike | `48e2c6b2-9c13-4a23-a9e7-4c2979088300` | **merged 45adfbd** |
| C2 world pass + client shell | `48e2c6b2-9c13-4a23-a9e7-4c2979088300` | **merged 679184b** (handoff: `docs/handoff/c2-world-pass.md`) |
| D1 UI model + headless walker | `f16168fa-5015-4e61-86b2-06a5164d974d` | **merged e1ba6d9** (handoff: `docs/handoff/d1-ui-model.md`) |
| F1 RoomCore + Lockstep | `2d592e33-af78-4955-a2cb-56f090bfa0ee` | **merged cc551d4** (handoff: `docs/handoff/f1-netcode.md`) |
| A2 wizards + turn machine | `1d25b8d5-3913-45f1-97d6-f39b0868d365` | **merged** (handoff: `docs/handoff/a2-wizards-turns.md`) |
| F2 session + WebSocket + relay | `6d39ab06-4c2b-4a12-b5e1-a01eba6f4ff2` | **merged** (handoff: `docs/handoff/f2-transport-relay.md`) |
| B2 UGC codecs + resolve + starter maps | `64f907db-bd91-49c9-be12-8ddc747c9a02` | **merged** (handoff: `docs/handoff/b2-ugc-codecs.md`) |
| G1b audio.ron director data | `2c772648-9d17-443a-a4eb-91b2cfb4b760` | **merged cb219a4** |
| D2 bevy_ui view + theme + browser bridge/walker | `a7715d3e-000e-44e4-b806-21a5f5e50fd0` | **merged 1c2efd8** (handoff: `docs/handoff/d2-ui-view.md`) |
| A3 spell compiler + statuses + golden replays | `7c56c54c-2b8e-405b-aeb1-786f7a26ebe5` | **merged 272baf7** (handoff: `docs/handoff/a3-spells.md`) |
| E1 agent observations/actions/bots | `009eeb62-6992-4c5a-85e4-91913d731845` | **merged** (handoff: `docs/handoff/e1-agent.md`) |
| C3 light, atmosphere + juice | `819f68db-3654-4179-b5db-6d3a2c2352bc` | **merged 49fdcc7** (handoff: `docs/handoff/c3-light-juice.md`) |
| G2 WebAudio backend | `2c772648-9d17-443a-a4eb-91b2cfb4b760` | **merged 2be1431** (handoff: `docs/handoff/g2-webaudio.md`) |
| A4 sim fixes + duel spawn order | `9e5ed58f-d9f4-4710-91a4-7285606ce7a0` | **merged** (handoff: `docs/handoff/a4-sim-fixes.md`), SIM_VERSION 5 |
| **Integration 1** local playable (Claude Opus medium) | `f69124c6-cfd4-4701-a683-c75b19c50f5b` | **merged 41a70dc** (handoff: `docs/handoff/int1-local-playable.md`) |
| E2 LLM seats + turn-file playtest CLI | `766ed9df-36af-4c83-8796-395fbfb346e9` | **merged** (handoff: `docs/handoff/e2-llm-seats.md`; runbook `docs/playtest/llm-playtest.md`) |
| T1 toolchain (musl, wss) + deploy package verified locally (no Fly) | `10e3bead-32b7-44e0-949e-6ce865ee65ef` | **merged 72d516b** — gate request: `docs/deploy/gate-request.md` |
| P1 Ember Dart self-burn + Neon UI polish | `b0db1cef-5407-49e8-b727-2cd6e54fc8b4` | **merged 09760dd** (SIM_VERSION 6); worktree `../artificers-p1` kept warm |
| QA1 multi-model LLM playtest coordinator (Sonnet 5.5): Haiku, Sonnet, Gemini Neon seats | `abe99749-d824-4a83-afd6-a62eedf440fd` | **merged aba1ffd** — gate PASS (4/4 complete, 0 crashes/violations, replay ok); 18 findings in `docs/playtest/qa-report-1.md` |
| P2a agent/CLI feedback fixes (QA1 F2,F3,F7–F9,F11–F18, E2 move-then-cast guard) | `24387a51-1a27-4aba-b767-881477872e38` | **merged** |
| P2b sim QA fixes (F1 softlock, damage attribution, F6, F10) + Neon rulings: bottom-only ring-out, lob range, both maps redesigned | `bf21dfac-1ef0-4e8f-bb7b-7924642fab9f` | **merged 70231d9** (SIM_VERSION 8); served build at :8090 rebuilt |
| QA2 LLM playtest round 2 coordinator (Sonnet 5.5) | `47a6bd76-13cf-4b83-97a6-87f0f28dd6e4` | **merged 05f3416** — gate PASS again; N1–N12 in `docs/playtest/qa-report-2.md` |
| P3a controller/CLI + bot fixes (QA2 N1, N3, N5, N6-bot, N8–N12) | `11c96cf4-6efb-413e-ba9b-5252079e0013` | **merged c321717** (no sim change); served build at :8090 rebuilt from c321717 — browser walk A–F + real Suite F pass, 321/321 ids, 0 layout findings, 0 console errors |
| P3b sim N2 + fire cap + danger + map edits | `41f36986-8300-4537-9ff6-539f4b9e30fa` | **merged** (SIM_VERSION 9) |
| P3c contact-damage fixes (Fable review) + multi-wizard KO fall-through | `b8967c20-ecb9-44d6-bc53-3c209829ea1f` | **merged** (SIM_VERSION 10) |
| G1 audio director | `2c772648-9d17-443a-a4eb-91b2cfb4b760` | **merged** |

All Opus 5.5, medium effort. Contract changes: standalone commit → PM → Fable ruling → `main` → tracks merge `main`.

## Plan (tech §7)

| Step | Units | State |
| :--- | :--- | :--- |
| U0 | flake, toolchain, workspace, contract stubs | **merged a04417d** |
| Wave 1 | A1 sim grid/CA, B1 content, C1 render spike, D1 UI model + headless walker, F1 RoomCore/Lockstep, G1 audio director | running (worktrees ../artificers-{a1,b1,c1,d1,f1,g1}) |
| Wave 2 | A2→A3, B2, C2, D2, E1, F2, G2 | — |
| Integration 1 | local playable duel in browser (hot-seat + bot), Suite F | **merged 41a70dc** — playable; release build served at http://127.0.0.1:8090/ (Paseo terminal `artificers-play-server`, dir `../artificers-play`) |
| Integration 2 | relay rooms locally, Suite B, LLM seat; Fly gate | — |
| QA gate | UI walk A–F headless + browser; multi-model LLM playtest; Neon fun review | — |

## Provisional decisions in force

- Original prototype title; Quick Play default 1v1 duel 120 HP; HexOoze = 1-turn Cursed Toad;
  element painting via dedicated spell modules (Neon, CD §9).
- Deterministic lockstep (tech D1), the one-way door: **confirmed by the lead 2026-12-10**, with Neon's defaults above.
- Phase 1 editors (World Canvas, Pixel Wardrobe) ship minimal but functional so UI suites D and E
  pass on the prototype (Neon's recommendation, accepted by PM).

## Closed without building

- **Open books from before emitters as a draft over budget** (raised 2026-12-26, closed 2026-12-27). Practically nobody can still have one.
  Browser saves belong to a web address, and the game moved to today's on 15 December with a new, empty profile. Emitters arrived on 20 December. So only
  books saved in about five days before the first tagged release can exist, in a browser or a backup file. We don't count visitors, so this is an estimate: of the 41 feedback notes read by 19 December,
  36 came from agents and 5 did not, all from one day. Nothing is lost: such books stay stored, travel with a backup, and the list, the profile page and a backup's preview say that they
  can't be opened (`a_player_is_told_about_books_that_cannot_be_opened`). Look at this again if a player asks about that message. Converted spell by spell, where a book may cost 100 points:

  | Book | Spells that convert | Points together |
  | :--- | ---: | ---: |
  | Ignis | 7 of 7 | 126 |
  | Vial | 7 of 7 | 117 |
  | Volta | 7 of 7 | 130 |
  | Zephyr | 7 of 7 | 126 |
  | Geoclast | 5 of 7 (not the two with metal) | 63 |

## Backlog

- **With a mouse in a compact window, a click on a rune card at the Runic Anvil doesn't open its explanation** (2027-01-01, by reading). `input.rs` passes no touch, so `inspect_rune` isn't called and `tooltip.rs` clears the inspection on the next frame. Touch and the desktop layout are fine.
- **Online rooms in the desktop app** are planned, not built ([native spec](handoff/native-spec.md)): its endpoint only speaks `http://` for development.
- **A tooltip covers the start of Recent casts.** At 1280×720, seek to the end of a Usurp replay and open Cast Log. Until the pointer moves off the button, the tip covers the left side of the heading. The number stays visible.
- **What the line under the winner can't know** (second Live mode, `play/story.rs`, 2026-12-28): a page that is still reloading when the
  trial ends learns only who won, which would take a protocol change. An old replay that opens as a summary has no such line. A falling piece
  belongs to nobody, so the line then only says who fell last. No line if the last rival left the room.

- **The relay doesn't know the current `sim_id`** (2026-12-28, by reading). The first page fixes it for a room, so an old page could make one that nobody with the new page can join. A raised `PROTO_VERSION` prevents that, and a test asks for it (`crates/harness/tests/versions.rs`).
  Cleaner: the relay gets the number with its build and refuses old pages itself. It doesn't depend on the simulation today, so the number would have to come with the deployment.
- **Wood put in place of a cut rope looks like rope to somebody who joins later** (2026-12-28). The page draws what holds a hanging piece as hemp, and it knows about a cut only if it saw it. A page that joins, reloads or jumps ahead in a replay sees wood where the map has rope and draws hemp, though cutting it may bring nothing down. The simulation knows which support cells are left after a fall (`ropes` in `sim/rig.rs`), but shows them to nobody.
- **The knockouts and stolen lives in the anonymous counts come from one player's page and can be faked** (2026-12-28). They are fine for trends, not as proof.
- **The mist's warm-up fits only maps 512 wide** (2026-12-27, measured). It runs behind the Lab, 512x288. Software drawing compiles the mist's shader again for a texture whose width isn't a power of two, so a page stops once at its first mist on the two maps of 768x432:
  1.1 s on the Foundry and Cinder Rail, 0.05 s on Gallows Bridges. If somebody wants it: empty the three gas textures and warm up again while a match with another size loads (`gas_render.rs`). Drawing the empty mist with its switch on (`51f43a34`) doesn't help and wasn't merged. Not tested: phones, other cards, the desktop client.
- **What else may stop a page the first time it is drawn** (2026-12-27, from reading, not measured). The mist overlay's warm-up counts frames without asking whether its pipeline exists or the page is visible. Two parts of the world shader first run during play:
  the full lava tide (`FEAT_FULL_TIDE`, at the first Sudden Death) and the look of fire that waits while somebody aims (`FEAT_WAITING_FIRE`). The recording that found the mist's stop would show these too.
- **No test that a handoff is served by only one server at a time** (2026-12-28). `handoff_wait.rs` checks a moving room's *registration* — never on neither server (reading the sender before the receiver, so a straddling read can't fake a gap), counted on both only within one adopt round trip (measured well under one 2 ms sample on a loaded runner), and ending on the receiver — but it drives no players, so it can't directly observe that only one server *serves* the room during the window. That holds by code today: the sender awaits the handoff inside its room task's `tokio::select!` arm, accepting no joins during the window, and closes its sockets only after the ack that follows `rooms.remove`, while the receiver serves. A test that connects a client to each server during the window would make the exclusivity explicit.
- **In the Lab, the "Tap · Runic Anvil" prompt can cover part of a friend's name** standing right next to it (2026-12-27). Cosmetic.
- **Restore a Live Trial after its start has gone** (deferred). Keep replay first. A returning player missing history would need a verified snapshot.
  The match factory needs Live versions of `encode_snapshot` and `restore_snapshot`, the original setup and files, and a contiguous tail from the agreed tick.
  Add donor capability and decline to a future room protocol. Choose one visible, caught-up seated player with time and upload capacity to spare.
  Clone at a 120-tick checkpoint, compress off the frame path and pace behind inputs. Earlier medium Wasm measurements took 3.7 ms to serialize and 8.2 ms to compress before cloning.
  [Six busy seats at 1024×576](perf/2026-12-27-snapshot-size.md) peaked at 653,909 B in SIM 43, 62% of 1 MiB, or 5.2 s at 1 Mbit/s. Recheck late play on a slow phone.
  Reuse one shared buffer per room, 8 MiB per server and 2 MiB per address or wider IPv6 prefix. Give returning players priority.
  Bound inflation to 2.5 MiB. Validate the map, rules, seats, tick and majority hash. A duel with only one donor has no independent witness.
  Mark partial scores and cast history, and disable incomplete replay export. A failed transfer must never reset the match.
  Later, watchers could reuse a checkpoint after the relay holds its last byte for five seconds, with the same delay on metadata, tail and result.
  Require a security review and compare play with zero and eight watchers, including a room move and a return at match end.
- **Keep 180 seconds of history** ([six-seat measurements](https://github.com/intendednull/artificers/actions/runs/52188830797), SIM 44, Rust 1.97.1). With both inputs changing in each bundle, 180 / 240 / 300 s cost 432 / 576 / 720 KiB.
  That fits 28 / 21 / 17 trials per server and 9 / 7 / 5 per address. A 300 s handoff with a built-in map took 664–672 kB. Older servers refused longer histories.
  In Chromium at quarter CPU speed, six Tactical seats with extra health and Sudden Death off took 9–16 / 18–27 / 25–37 s to replay 60 / 120 / 170 s, before drawing or networking.
  Replaying 290 s took 43–58 s. Catching the moving match took 66–70 s on medium and large maps. The small match ended first. Keep Watch at 90 s on phones and 100 s on desktop.

- **Should the top levels of Force do more?** (2026-12-27, a rules question for SIM 45.) Nobody flies faster than 12 px per tick (720 px/s) sideways. An exploding Ball that touches a standing player gives 450 px/s, 540 with one level of
  Force, 630 with two and 720 with three. Levels four and up cost points and wait and add no speed for a hit from the side, only height and a better throw for slanted or distant hits. A plain Ball starts at 180 and needs 15 levels.
- **A chain explosion can bury the player it throws** (2026-12-27, SIM 44). In 5 of 36 traced contacts with kegs and powder trails the victim hardly moves: the embers of the same explosion appear inside their body and block the one shove.
  Leaving those embers out was tried (branch `feat/powder-embers`, commit `34418cd2`). All five then fly, but out of what burns: beside a rival, at 40 px, powder fell from 74 to 49 health and powder with lava or acid from 116 and 124 to 49. It needs a way that keeps
  the damage. The rounds stayed the same (7 of 90 duels over on turn one, 343 of 430 knockouts from powder). [All measurements](playtest/sim44-powder.md). In 15 of the 36 a stronger grain also comes one or two frames after the first and is ignored, 2.17 times as strong at worst; counting it would take a stored value.
- **League pilots take the first good shot** (2026-12-27). `guided-2` fires as soon as a shot costs it no more than it deals, without comparing other places to stand. A `guided-4` could compare them when a shot costs more than 4 health. It needs its own name, so
  that older rounds replay as recorded, and a measurement.
- **What else should fall when its support burns away?** The 48 pieces marked on the maps can fall, including the hanging pieces on Gallows Bridges. Ordinary terrain still stays in the air. Check new maps for floating decorations.
- **Turn-based hash wait limit scope** (2026-12-26): the post-forfeit wait limit for `TurnHash` reports applies to forfeited turns, so matches
  without a turn timer are not covered unless a turn is forfeited by disconnect or leave. After the wait limit closes unreported voters, one
  remaining player's result decides the turn.
- **Empty slots obscure the result of spell comparisons.** With just the test spell equipped, Live Tactical used it on 184/3,509 casts on the mixed side and 187/3,508 on the Lava side. Keep a seven-slot comparison and report fallback share separately in future league measurements. See [the paired books](playtest/damage-tuning.md).
- **A low ray can waste the whole Fan** (2026-12-23): `ball straight explosive split split`, fired level, does no damage at 100 and 220 px, because
  the lowest ray explodes beside the caster and the middle ray hits that debris, which the aim preview doesn't see. The Tactical Bot never wasted one
  (239 casts), since it plays its shots forward. Easy wasted all of them; it now looks at every ray and mostly takes another spell. Measured before
  SIM 42, where thrown Balls pass embers in the air: measure again with the harness example `fan_reach`.
- **Duel starts with perfect aim.** Acid Catacombs still gives the opener 64/80 wins with exact Tactical aim, despite 100/180 with human-like error.
  Skyforge and Cistern also lean toward the opener with perfect aim. Recheck new ledges or sightlines against [the SIM 43 samples](playtest/duel-starts.md).
- **Vial's Geyser can end a duel on turn 1 on Gallows Bridges** (2026-12-26): it knocks the rival off the bridge. 2 of 600 duels between Tactical Bots,
  both on the same start (seed 3241, Vial against Vial), one from the bot before 2026-12-26 and one from the one after.
- **League scripts in Live Trials** are still for later. The turn-based scripts can move, build walls and set traps at tables of four.
- **League traps** (2026-12-27, SIM 44). The checker now gives a reason when a job doesn't fire, and counts a rival's whole turn beside a trap: the world stands while they walk and does its
  harm afterwards. Without that a lava pool read 24 health instead of 84, and 0 instead of 60 for whoever stands still, and nobody bought a trap in round 4. The pilot's own test for a
  trap is not too strict: on open ground a dozen mines and pools passed it in most of their tries. It does aim as near to the rival as it can, which is not where a mine does most: the best of its twelve aims cost a rival
  50 to 67 health, the one it takes 14 to 43. Choosing the aim that bites most needs a new pilot name and a measurement. Round 4's books are the
  [standing dry run](github-checks.md#a-rules-change-against-books-made-for-the-rules) now.
- **League checker.** Distinguish risky shots from unreachable ones where possible. Keep measuring other files when one is over budget.
  Explain that `damage_if_every_ray_lands` omits slams, falls and Gunpowder. Say when a stage after a trigger has no emitter.
- **The opening frame of a match is still about 120 to 170 ms on a slow phone** (2026-12-23, emulated at a quarter of the speed; it was
  160 to 218 ms, with four to six frames over 120 ms, and is now one or two). No single thing fills it. The first steps of the world are the
  largest part, about 36 ms; moving one of them to the next frame would save about 20 ms, but it touches the match's timing.
  Tried again and left (lead, 2026-12-25): drawing targets made without uploading zeros (`perf/opening-frame`) take picture uploads in that frame from
  5.0 to 1.5 ms, but five recordings each gave 133 to 166 ms before (median 137) and 100 to 192 after (152). Left in it: the bot's planning (0 to
  27 ms) and starting the music (3 to 14, once 47). A session's first cast costs no more than its second.
- **Shaders made ready at build time: measured, and left as they are** (lead, 2026-12-23). On a slow phone (emulated at a quarter of the speed,
  software drawing) preparing the shaders takes over a second of a load of almost seven. Reading 43 shader files and flattening them into the
  19 variants the game uses is 0.57 s of that, and a build step could do it. The rest is parsing the result (about 0.19 s) and the
  browser's own compiling and linking (0.2 to 0.3 s), which no build step removes.

  | Way | Slow phone | Desktop | Engine crates changed | Risk on graphics chips we can't test |
  |---|---|---|---|---|
  | 1. Flattened text through a shader reader of our own | 0.24 s | 0.12 s | none | none expected |
  | 2. Flattened text for all 19 variants | 0.57 s | 0.22 s | `bevy_shader`, a few dozen lines | none expected |
  | 3. Already parsed | under 0.15 s more than 2 (estimate) | under 0.05 s more | `bevy_shader`, `bevy_render` | low |
  | 4. Already translated for WebGL2 | about 0.2 s more than 2 (estimate) | about 0.07 s more | the graphics layer too | real: the translation depends on the chip |

  With way 2 the Lab appeared after 6.26 s instead of 6.85 s (medians of 11 runs each, which overlap), for 16 KB more download. It isn't worth
  a copy of an engine crate, since old flattened text on a newer Bevy could blank the page. Way 1 falls short because four files are used in two
  variants each and a reader can return only one. Bevy flattens declarations in a different order on each load, so compare such texts sorted.
  **Look again if Bevy ever lets a game hand over ready-made shaders for each variant.**
- **A new player's name on the loading screen: tried and dropped** (lead, 2026-12-26). Letters hang for up to 1.3 s while the game starts up, and the game's own
  question has to come anyway, because it also asks party guests whether to join. In portrait the field is covered (`try/name-while-loading`).
- **Battle music memory on phones** (review of PR #38, 2026-12-22): measured with `scripts/perf-music.mjs --check memory` on an
  emulated phone, v0.36.2 against the layered music. Decoded music peaks at 192 MiB while a battle track loads (was 130) and settles
  at 104 MiB in the battle (was 96). About 34 MiB of the peak is the menu track. Dropping it before the three layers decode did not
  lower the measured peak: the game had let go of it, but the browser kept it until its next garbage collection, and a forced one
  freed it. A phone short of memory may collect sooner. So nothing was changed. If real phones ever have trouble, use mono layers
  or a lower sample rate on touch devices, which would about halve a battle track.
- **`cast_seq` in the test bridge counts what a page showed** (2026-12-22), not what happened. After a freeze of more than three
  seconds, or a rejoin, older casts are left out on purpose (`play/catch_up.rs`). To check that pages agree, compare the turn's hash.
- **Tactical Bot rarely stops in acid** (measured 2026-12-23, left as it is): it picks its retreat before the throw, so it cannot
  see where a spill will flow. With the starter books acid hurt it after 5 of 253 casts, and the best retreat every time would
  have saved 8 HP of acid in all; with three acid-heavy books, after 31 of 293 casts, 105 HP. **Do not switch it to
  `Retreat::Dodge`**, as this note used to suggest: over the same casts that costs 660 HP with the acid books against 272 now, and
  830 against 437 with the starters. Every other fixed retreat is worse too. Rehearsing the chosen cast with several retreats
  into the rival's turn would work, but took about 80 lines and more planning time. Measure with the league runner's
  `--bot=tactical --retreats`.
- **The Easy Bot and shots that cannot reach** (mostly fixed 2026-12-23): 7 in 10 of its casts had no aim ending near its rival.
  Half of all casts were out of range even with every wall gone, and a fifth were blocked by rock: it picked its spell blind. It now
  takes a spell that reaches on half of the turns where one is ready, and walks closer first on 3 in 10 of those where nothing is.
  On schedules 71 to 80 (600 duels each) it beats the beginner stand-in 63.2% of the time (64.2% before), and the spell it picks
  reaches in 44% of casts (29%). Switching on 75% made it too strong (68% against 58% on schedules 51 to 54). Measure with the
  league runner's `--bot=easy --versus --beginner --aim-error=8,8 --blame --reach`. In a quarter of its casts nothing ready reaches.
- **Big spells the Tactical Bot hardly casts** (2026-12-24): Burning Veil, Sandfall, Fault Seeds, Fuse Garden, High Tide and Updraft. In 214 studied
  turns with eight shots rehearsed for each ready spell, none of them hurt the rival on more than 2 turns, while Caldera did on 8 of 12, Windbreak on 12 of 28
  and Geyser on 7 of 10. So its judging is not the reason. They need the rival close, or a second spell to set them off, which the bot doesn't plan for.
  All but Burning Veil have new recipes since 2026-12-25. It still hardly casts Sandfall: 6 times in 240 duels.
  Since 2026-12-26 it also drops it as cover where that closes a rival's line, which is rare: 7 times in 456 turns.
- **How the new Live Trial bots measure up** (2026-12-27, SIM 43, `live_trials`, 240 trials for each line-up, uncertainty about 6 points). A beginner
  stand-in wins 56% against two Easy Bots; the aim was at least 55%. Trials between bots in which nobody casts for eight seconds: 5 to 8%, a
  quarter of them before the new bots. Nobody shoots in the first four seconds: somebody who stands still loses the first life after 10 to
  13 s (median), 6 to 9 s without that pause.
- **Measure standing still in Live Trials again.** In SIM 43 an idle player won 44–57% of three-seat trials and 62–67% of six-seat trials.
  A visible page now picks a place after five seconds. Compare that with a hidden page and a bot, and separate ordinary trials from Usurp.
- **Live bot Brush screen, tried and dropped.** Four of five starter books carry Brush. In 900 three-Tactical matches, only 78 wall opportunities arose in 71 matches (one per 35 seats), all Stone. A 72-tick shot leaves less than a second after shared recovery, so most books rarely qualify. From each opportunity, replaying both choices with all bots reacting gave +0.15 HP taken over three seconds with the wall (approximate 95% interval −4.59 to +4.89, clustered by match). No clear benefit. See experiment `f26b46a9` and paired probe `64caf8e7` (run 52078779642). A later attempt to wait behind cover was stopped before evaluation. No bridge was tried.
- **Tactical in Live Trials: position before casting electric fog, and mind being Wet** (2026-12-22). An electric cloud strikes
  everyone still in it 41 ticks after the cast, its caster too, for 26 HP, or 52 HP at a time in most of the strikes traced
  (probably because a Wet body takes double). The bot now steps back and up. That is enough on open ground (104 HP of
  self-harm to 0 in the test), but on the real maps Zephyr with four players still loses about 40 HP a life to its own arcs.
  In a trace of 120 trials, 123 of 314 fogs struck their caster, which had moved a median 7 px, and 60% of those were
  cast on a quarter of the fuel or less. Tried and dropped: no fog while Wet (26 HP a life, but half as many fogs), and no fog
  with a wall behind and little fuel (no gain). Also tried and dropped (2026-12-24): fog only where it can get 32 px back, or 16 px back and
  32 px up, and otherwise a few steps towards the rival first. Over 45 trials with two new and two old Zephyrs each it lost 33 HP a life to its
  own arcs instead of 45, but dealt 61 a life instead of 71 and won 18 trials against 26. Position explains little: casters who got 48 px or more
  away were still struck by 42% of their fogs (probably because the clouds of several Zephyrs run together).
- **Gas that is never the thickest anywhere keeps its plain channel color** (rare): it has no named cell to take its look from,
  so heavy gas shows Acid green and oily gas shows violet. Counted on `121ec934` in the practice cavern, over 196 pairs of
  clouds for 150 ticks each: 18,198 of 8.6 million visible gas cells (0.2%), on 1.2% of ticks, at most 211 cells at once.
  Mostly near Fire, Lava and Electricity. A fix is a label per gas in the sim, or remembering the last look in the client.
- **Live Trial follow-ups** (Live Trial builder, 2026-12-20; see [live-trial.md](handoff/live-trial.md)):
  - The room now uses protocol 11. Review privacy before adding relay counters.
  - P2P host input delay (spec §2.1): the host's own inputs reach its sequencer with no delay. Measure
    the guests' median round trip and hold the host's samples by that much.
  - Own-movement prediction draws the player's body ahead of the room, but two things beside it still use the
    confirmed body and trail it by up to 6 px: the Carry line from a spell to its caster
    (`BodyAdornments::carry_from`, `spell_fx.rs`) and sticky spells attached to the player. Shift both in the client only.
  - Consider a Lives control in the lobby. Ordinary Live Trials start with four lives and Usurp with three.
  - The Live Trial builder owns scripted Android Chrome and network conditions. The client lead
    owns hardware timing, file pickers, GPU captures and iOS Safari. Track reproductions and
    remaining gaps in the [measurement ledger](playtest/coverage-map.md#measurement-owners).
  - The reactive bot does not paint Brush strokes; it skips Paint deliveries.
  - Usurp numbers duplicate names. Keep repeated names such as Easy Bot distinct in other results and in the cast log too.
  - Bot matches run 1–2.5 minutes, shorter than the spec's 2.5–4.5. Judge under rule 12 in playtests
    before tuning.

- <a id="lab-parallax"></a>**Lab parallax clips during movement** (open, reported 2026-12-15 on
  the walkable Lab). Walk from the central Simulator toward the anvil, then back past the
  portal toward the globe. Watch the distant ruins through the arches and along the room edges.
  Compare a slow walk, a direction change and a stop. Check keyboard and touch. The distant
  scene should move continuously behind the fixed stonework without popping, gaps or spill.
  See the [visual check](playtest/known-issues.md#lab-parallax) for the reference sequence.
- **Map switches.** Cover a host changing custom maps in a
  native two-client test. The guest should see no picture for the new map until the file verifies.
- **Map `author` and `sudden_death` are reset by Edit then Save** (Fable, astra-blueprints review, 2026-12-14):
  no build writes or reads either field today. Carry both through the World Canvas edit path before either gets a
  UI. Condition: never fill `author` from the display name without a disclosure.
- **Older tabs and saved books.** A book needing attention can land in Extra copies. It stays intact and one tap restores it.
- **Replay follow-ups (Fable, replay release review, 2026-12-14):** (1) box `MatchStart` inside `LogEntry::Start` and
  `OpenStart` (PM contract work; Fable approved the semantics in advance) to roughly halve honest and hostile replay
  decode memory, then drop `MAX_REPLAY_DECODE_BYTES` from 64 to 32 MiB with the tick cap untouched; needs a wire
  byte-identity test. (2) L1 half closed: an archived replay whose embedded custom map uses materials that no
  longer exist is still refused (maps validate against current tables). (3) Phones: no measured memory ceiling yet
  (mobile-spec §7.6 item 4); revisit the decode budget with Mob-3 device numbers.
- **Tombstone prop is hostile input when implemented** (Fable, astra-atelier review, 2026-12-14): the canonical
  MSB-first tombstone mask now travels in `MatchStart` -> `SeatInit` from the saved skin, but no sim code reads it
  yet. When the tombstone prop lands, the mask becomes gameplay shape: the room does not check that a mask matches
  the skin blob, so the sim must treat it as hostile input and needs a rule for empty or near-empty masks. That
  work needs a `SIM_VERSION` bump anyway.
- **Skins.** Decide whether to let players hide others' artwork. Consider enforcing the 1,024-byte skin limit in the room before forwarding.
- **Pin the seed in `harness::join_e2e::scripted_llm_vs_bot_with_reconnect_by_token`** (Bot-Terrain-1 handoff,
  2026-12-14): it flaked once on an unseeded Turn-1 Easy-bot KO (3/3 on rerun). Pin `--seed` in `join_e2e.rs`.
- **Party-1-Hardening follow-ups (Fable, 2026-12-13, PASS on `3f91aad`):** L2 the concurrent-socket table fails closed
  at 4,096 addresses (a ~/48 IPv6 holder at ~500 sockets/s could fill it; the 300-party cap is the cheaper attack);
  L3 adopted parties carry no slot, so after a drain handoff the creator's count restarts and caps are per Machine.
  Still open: how Fly treats a client-sent `Fly-Client-IP` (the rightmost-header choice depends on it), the room half of
  R2, and the shared secret for `/internal/*`.
- **Open sessions.** Check whether a hidden spectator can keep the room alive indefinitely and whether unseated connections
  can fill it. Review the real match factory's snapshot encoding and restore. Check compression at zlib level 1 with a transfer every two seconds.
- **Opening a solo Sandbox.** Promotion already trims the practice dummies to ten. Check that no body belonging to a removed dummy survives.
- **Sim fuzzing: Fable's structure-aware restore fuzzer** (decode a snapshot, mutate fields within the ranges the
  validator accepts, play on with random inputs and seat churn) is not in the repo; it needs private sim types, so it
  would live in `crates/sim` as an `#[ignore]` test. Fable can describe it. Also: keep the every-module restore
  round-trip test green whenever a module or modifier is added (`validate_node` pins several fields to module stats).
- **Sim restore: a body's `Node` is trusted after range checks only** (Fable, Live-1 + Lab-1 review M3, 2026-12-13): a
  snapshot donor can inject bodies no spellbook could make (256 bodies of 4,096 cells, or 4,096 queued maximum stamps),
  costing a joiner ~52 ms ticks at worst. The Live-1 + Lab-1 fix pass caps node fields at real content maximums; the
  stronger check compares each body's node with the one compiled from `(book, slot, stage)`, after confirming no body's
  node changes at run time (e.g. shed echoes). There is no spellbook hot-swap: a swap is leave and re-enter (hub-spec
  §5.3); any future swap must remove the seat's live bodies or honest snapshots become unrestorable.
- **Relay hardening (Fable's Party-1 security review, 2026-12-13; lead ticket):** `/internal/owns` and `/internal/adopt`
  have no authentication (shared by rooms and parties; needs a Fly secret through the Concierge). Live-check that Fly's
  proxy overwrites a client-sent `Fly-Client-IP` and strips `fly-replay-src`. Recheck the room side of R2 and how its limits combine with those on parties.
  For R3, check the two-Machine tie-break in `crates/relay/src/parties.rs`. A revived code on a lower-id Machine must not win over an existing party.
- **Perf: all-awake ticks at 18 ms p99 on wasm vs the 6 ms INV-10 limit** (Fable); Terrain-Flux adds an INV-10 scenario
  (`tectonic_quake` + Sand `world_brush`, solid L map, spec §7) that makes large awake regions routine.
- **Flaky under load:** `client` `relay_e2e::two_clients_play_a_relay_match_with_a_reconnect` once ended at
  `Some("Syncing...")` during a loaded CI run (Nat-2, 2026-12-12); an immediate re-run passed. Widen its timeout or
  wait on a condition instead of a fixed budget.

- **Community music packs (operator, 2026-12-12; later):** players make, share and use music packs that replace or
  add tracks for `menu`, `match`, `sudden_death` and the stings (`victory`/`defeat`), shared like builds and maps and
  possibly in the Community Gallery later. Needs when picked up: a pack format, licensing and attribution fields,
  size caps, untrusted-audio validation, and lazy loading.

- **`ui_picking` removal crashes the release wasm (Mob-3, 2026-12-12):** dropping Bevy's `ui_picking` saved 289 KB
  brotli (−6%) and passed dev builds and every native/dev walk, but the release `web` profile wasm panicked at boot
  in `parley-0.11.1/src/shape/mod.rs:94` (index out of bounds on a length-1 slice), which points to a fat-LTO or
  `wasm-opt -Oz` miscompile. Kept `ui_picking`. Fable to investigate before retrying; CI now has a brotli wasm size
  budget of 5,000,000 B (4.79 MB today).

- **Community Gallery Moderation (deferred until Community Sharing ships; operator, 2026-12-12):** light, fully
  AI-managed moderation with no human queue: a vision model checks rendered pixel art and text checks run on
  publish, on report and in a periodic sweep; hide/remove with logs; the API key is a Fly secret (never in git).

- **Neon tuning note:** `Burn.ticks_max` is `u8` (≤ 4.25 s per cell); long smoulder must come from
  spread. Additive fix if too short: a per-tick decrement chance like `Decay.p`.
- **Audio follow-ups.** Try layering cast sounds by delivery, changing hover pitch with fuel and playing a sting for Alchemical Masterpiece.
  Compare a lower retreat pulse (73.4 or 110 Hz), a weightier landing and impact levels against the music. Decide whether a draw needs its own music.
- **E1 (from Fable):** wizards are digits `1`–`6` in LLM maps; Slime `l` and Ice `i` are easy to misread
  in transcripts. If it causes trouble, change Slime's glyph (one data line + fixtures).
- **C1 findings:** sub-rect upload via `RenderQueue::write_texture` works on WebGL2; extract packs dirty
  rects into one buffer (tech §2.8 "no staging copy" should read "one extract copy of the dirty rects");
  keep `Msaa::Off` (4× MSAA tripled SwiftShader frame time). Fable to update §2.8 wording.
- **Playtest watch (Neon):** Gallows Bridges inner-spire crates (x 124..132 / 380..388) sit exactly where
  the outer bridge meets the inner spire, so walking off the bridge meets a 10 px wall (hover, burn or blast
  it). Keep or shift at first playtest.
- **Simulation ideas.** Acid tide and other calamities, burning sparks, a physical tombstone and a delivery kind on cast events.
- **In-match details.** Check shared font loading, element colours on tips and projectiles, jagged Lightning Arc, the last second of the retreat countdown at the player's feet and the length of the dotted aim preview.
  Revisit sprite polish, callout styling and hover hints for local setup.
- **Player maps and playtests.** Decide whether to warn about spawns that do not come in mirrored pairs. Recheck fire on oil and escape through rock when trapped.
- **Editor polish.** Check material tooltips, wardrobe swatches and presets, the hitbox guide, animated preview, secondary-click erase,
  content labels, aligned summary columns and whether the wardrobe palette belongs in the theme.
- **Integration checks.** Re-select the current map and check that acknowledgements do not stick at Pending. Watch for long frames during Tactical planning on the web.
  Keep browser coverage of real games alongside the scripted UI suites.
- **QA tooling finding:** Paseo browser tabs are background tabs and never paint, so Bevy doesn't run there:
  LLM playtests can't use Paseo browser tools. Use headless Chromium (scripts/web-bench.mjs) or the `artificers-cli` CLI.
- **Agent and harness.** Consider a cast conditional on a successful move. Check directory locking, matches with more than two players,
  the fuel estimate for crossing gaps and long climbs. Check that the scripted local duel can actually hurt the bot.
- **Damage attribution.** Recheck turn summaries for hazards, especially a rising tide during another player's turn and damage from lingering effects.
- **Deployment follow-ups.** Verify WebSocket forwarding during a move, health checks and open sockets with automatic stop, cold starts,
  sibling discovery and drain time. Check the TLS dependencies in the architecture table and review Bevy features for web size.
- **Agent observations.** Consider exposing base gravity, aim on Swift casts and opponent move summaries in the client.
  Check how burning wood reads at close range. Recheck owner contact after movement and turns advancing in mid-fall. Verify the contact-cap example in the architecture guide.
- **Room follow-ups.** Check how the lobby explains a drain or lost host, keeping the claim button beside its token,
  display names when joining a direct game, external STUN and Firefox interoperability. Consider relay-assisted signalling for direct play.
- **Command-line matches.** Consider a book option on join and host. Test a mid-match socket drop and a secure WebSocket join through the deployed proxy.
- **F2 follow-ups:** a resolve failure at `Start` ends the session (`Failure::Resolve`) but sends no
  desync report (tech §4.4 says it "reports a desync and leaves"; needs a message or a poisoned
  `TurnHash`). Lobby-only rooms are dropped when a draining relay exits (clients saw `Draining`;
  UI should offer to re-create). No per-IP connection cap in the relay beyond the proxy's
  `hard_limit` and the 10 s first-message timeout. Created-but-unjoined rooms hold a cap slot for
  120 s.
- **Neon:** UA §3.1 example ids `hud.badge.stain`, `slot.forge.wand.0` are not in the tables; real
  ones are `hud.wizard.<id>.stain`, `slot.forge.module.<n>`.
- **Nits:** `proto::encode` returns an empty vec on serialisation error; `SimEvent::StainChanged.stain`
  is a bare `u8` where `StatusKind` exists.
