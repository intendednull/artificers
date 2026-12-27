# Does it run well on an average phone? · 26 December 2026

**Probably yes: the graphics are light. The open risks are sound on iPhones, memory on iPhones, and Safari's
speed with many small drawing calls. One phone in someone's hand for five minutes settles most of it.**

Read in documentation and bug trackers, and counted on our page: every WebGL call of a six-player Live Trial on
Sunken Orchard, 844x390 at three device pixels per point (web build of `c0d66f8d`). No phone was used. What is
calculated or assumed says so.

## Surely fine

| | What we do | Limit or advice |
|---|---|---|
| Limits of WebGL2 | largest texture 1,688 px, uniform block 4,032 bytes, 6 texture units | every reported phone allows 4,096 px and 16,384 bytes [1]; the standard guarantees 16 units |
| Extensions | none is needed: no float targets, no compressed textures | |
| Pixels | 5 passes a frame, together 3.8 million pixels (calculated from their sizes; overlap not counted). The world is drawn at one pixel per cell, however sharp the screen | sharpness is capped at 2; MDN advises exactly such a smaller buffer [2] |
| Passes on tile-based chips | every pass starts with a clear, and none reads the picture back | what makers of such chips and headsets advise; without it the last picture is copied in first [3] |
| Waiting for the graphics chip | in play nothing makes the page wait; one fence a frame | MDN warns of `getError`, `readPixels` and the like [2] |
| Graphics memory | 64 MB of textures (calculated from their sizes) | no published limit; see risk 3 |
| Screen stays on | asked for in lobby and match, again on return | Safari since 16.4, on the home screen since 18.4 [4] |
| Sound after a tap | started inside the first touch, and again after an interruption | |
| Lost graphics | a message with Reload; in online matches the seat is kept | |

## Risks, the largest first

1. **No sound with the ring switch on silent (iPhone).** Safari mutes a page's Web Audio then. `navigator.audioSession.type = "playback"`
   prevents it, since 16.4 [4, 5]. We don't set it. Many people always have the switch on silent, but some want exactly that: a decision for the
   operator, one line of code.
2. **Music and recorded sounds need iOS 18.4.** They are all Opus in Ogg files, which Safari reads only since then [6]. Older ones aren't silent: the page plays its
   older, computer-made score and effects instead (checked by letting our browser refuse Ogg files; no errors). In June 2026, 79% of iPhones ran iOS 26 [7]; how many are below 18.4 isn't published, and it can be at most the other 21%. The same packets in another wrapper could help iOS 17.5 to 18.3 (WebM); untested.
3. **Memory on iPhones.** There is no fixed limit: iOS ends a page when the whole phone is short of memory, without a warning to the page [8]. One measured
   300 to 500 MB on phones with 4 GB [9]. Ours takes 84 MB for the game, 64 MB of textures, the music, and what Safari makes of a game file of 25 MB
   and 63,729 functions. That last part is the unknown: a file of 46 MB needed over 1.4 GB on iOS in 2023 [10]. In iOS 18.4 an error made it grow with the square of the number of functions, about 500 MB in
   our case (calculated); fixed in WebKit in April 2025 [11].
4. **Many small calls in Safari.** We make about 45 draw calls a frame, but around 1,400 WebGL calls in all. A game
   lost a third of its frames on an iPhone 13 when Safari changed its graphics layer in iOS 15.4 [12]; parts were fixed since. I found no numbers for Bevy on iPhones.
5. **Start-up.** Checking each shader makes the page wait: 48 times at the start. Android browsers rarely offer the way round it (0.4% have
   `KHR_parallel_shader_compile`, iPhones 98% [1]). Our emulated phone shows 0.4 s for that part; a real one can be better or much worse.
6. **Less height than we test.** Fullscreen and locking the orientation don't exist on iPhones [4], so Safari's bars stay.

## Five minutes with one real phone

Open `artificers.fly.dev/?perf=1` in the phone's normal browser. An iPhone tells us most; an Android of about 200 euros is second.

- [ ] Write down the phone and its system version.
- [ ] Count the seconds until the name question. Did the page reload by itself? *(risks 3, 5)*
- [ ] Type a name. Can you see what you type above the keyboard?
- [ ] Is there music in the Lab? Flip the ring switch: does it stop? *(risks 1, 2)*
- [ ] Quick Duel, Sunken Orchard, Live Trial, five bots: play one minute and cast everything. Smooth? Read the number of frames in the corner. *(risk 4)*
- [ ] Is any button hidden or cut off at the edges? *(risk 6)*
- [ ] Switch to another app for 20 seconds and come back. Are picture and sound there again?
- [ ] Leave the phone alone for a minute in the match. Does the screen stay on? Is the phone hot?
- [ ] Tap **Copy report** and send it. It holds browser, system version, graphics chip, frame times and hitches, no names or codes.

If the duel runs at 50 frames or more, sound is there and nothing reloaded, risks 2 to 5 are settled for that kind of phone.

## Sources

1. [Web3D Survey, WebGL2](https://web3dsurvey.com/webgl2) · 2. [MDN, WebGL best practices](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/WebGL_best_practices) ·
3. [Meta on tiled GPUs](https://developers.meta.com/vr/documentation/unity/po-advanced-gpu-pipelines/) (Qualcomm chips; Arm's advice, seen in excerpts only, says the same) ·
4. [MDN browser data](https://github.com/mdn/browser-compat-data) · 5. [WebKit bug 237322](https://bugs.webkit.org/show_bug.cgi?id=237322) ·
6. [Safari 18.4](https://webkit.org/blog/16574/webkit-features-in-safari-18-4/) · 7. [Apple, App Store support](https://developer.apple.com/support/app-store/) ·
8. [WebKit bug 221530](https://bugs.webkit.org/show_bug.cgi?id=221530) · 9. [WebKit bug 269777](https://bugs.webkit.org/show_bug.cgi?id=269777) · 10. [WebKit bug 256703](https://bugs.webkit.org/show_bug.cgi?id=256703) ·
11. [WebKit bug 291677](https://bugs.webkit.org/show_bug.cgi?id=291677) and [291699](https://bugs.webkit.org/show_bug.cgi?id=291699) · 12. [WebKit bug 255987](https://bugs.webkit.org/show_bug.cgi?id=255987)
