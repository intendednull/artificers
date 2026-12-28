# The second evening: four friends and a spell of their own

27 December 2026. What gets in the way when players who know the basics want a spell that is theirs.

Played twice from start to end, on `f25f8565` and before that on `1e52b865`. The story is a script that presses the buttons of four real pages (`scripts/qa-seat.mjs`).
Four people in one party: Mara and Theo on desktops, Nina (800x360) and Ada (844x390) on phones. Each built a first version, tried it three times in Practice,
played a match of four by turns, came back, built a second version, tried and compared it, and played a second match.
A script pressed the buttons and followed decisions I had written down before. What somebody would feel or understand is my reading of the screens.

| Who, idea | First version | Steps | Does it do what they wanted? | Second version | Steps |
| :--- | :--- | ---: | :--- | :--- | ---: |
| Mara, "acid and an explosion" | Ball, Acid, Explode | 12 | Yes, at once | Ball, On Impact, Acid Liquid, Explode | 24, 6 of them for the budget |
| Theo, "push them off the ledge" | Ball, Force +40%, Explode | 18 | Yes when it hits: the dummy flew 115 px | Force +100% | 11 |
| Nina, "a trap at my feet" | Ball, When Near, Explode, Gas | 15 | It goes off, on Nina | with Acid and Duration | 13 |
| Ada, "rain from above" | Ball, At Peak, Split, Liquid | 15 | It rains water: no harm | Acid instead of Water, Size | 13; the acid alone took 3 |

A step is a tap, a click or a swipe through the list.

## The five that cost the most fun
1. **Four points too many, and nobody says where to get them.** Mara's better version put her book over the budget: "Over budget by 4 pts. Remove runes from any spell." Save and
   Save + Duel are grey, so she can't take it to Practice or to her friends. No tab shows what its spell costs. She opened spell 7, then spell 6, and took Power and Size out of Crater Fan.
   Smallest help: while the book is over budget, show each spell's points on its tab.
2. **"Is my new one better?" can't be asked.** All four went to Try combos, "My spell". It only puts the same runes in another order: "1 on cast" beside "1 on cast", for three of the four with the same hit, price and wait,
   and up to 119 such pairs. The old version is gone unless one kept it in another place. Smallest help: the first pair under "My spell" is the saved version against the one being edited.
3. **What did my spell do?** Mara did the most damage of all, and the summary says "dealt 26, env 53". Those 53 are mostly the acid and fire she caused, which she can't know. The cast log puts "26 dmg" beside her cast. Theo's log line says
   "10 dmg" for a cast that hit only himself; his summary says "dealt 0, self 60". In the Workshop the desktop preview says "Dummy 152/200 HP · Last -2": the last tick, and the whole shot only for whoever subtracts. The phone's preview shows no number.
   Smallest help: one sum in the summary ("79 damage, 53 of it from pools and fire") and "This shot: 48" under the preview, on phones too.
4. **Every improvement makes it rarer, and sometimes says nothing else.** Theo raised Force from +40% to +100%: from every 4th turn to every 7th, 9 points to 15. Hit, blast and wave radius stay the same, and
   nothing says how far it pushes. In the second match all four had their spell twice in eight turns. The wait is shown well; what one gets for it is not. Smallest help: a number for the push on the card.
5. **A trap can only be tested by stepping into it.** The preview shows nothing at all, the dummy in Practice never walks, and Nina stood on her own trap three times of three. That is funny once, but she doesn't
   learn whether it catches anybody. Smallest help: a dummy that walks, as a switch in Practice.

## Other moments to hesitate
6. Liquid is Water until one notices the choice below. Element opens its choice when it is added, Liquid doesn't. The card says "Peak hit 14", which is the Ball that carries the rain.
7. The explanations of At Peak and Force have an empty box where the apostrophe should be (`keywords.rs:418` and `:500`; `mono_ascii` in `tooltip.rs` doesn't replace it). A bug, one line.

## Where somebody is proud, or laughs
- Mara's third shot in Practice: "Alchemical Masterpiece!", and the dummy drops from 120 to 32.
- Her acid ball knocks Theo out in the first round of the first match: "Heaviest Hand: Mara · 79 damage".
- **Practice is shared in a party.** Nina's trap finally has guests: friends and dummy corrode at once, "KO!". The best moment of the evening, and nobody tells them that it exists.
- "Self-Own!" over Nina's own trap, and Theo loses 60 health to his own first shot of the match.

## What works without a thought
- A trigger alone says what is missing: "Place this trigger between two emitters." It is right, and enough to go on.
- The Add button: nobody has to know about the double tap.
- Element offers its materials with what each one does. The card of the acid rain adds "Corrode 10 per second" at once.
- From Practice straight to the Workshop and back: one button each way.

## The questions, answered
- **How many steps until the first version works?** 12 to 18, about two minutes at the script's pace. For Ada 3 more, once she sees that it is water.
- **Do they find out why it doesn't work?** While building, yes: idle runes give their reason. Afterwards hardly: neither preview, summary nor log says "this spell did nothing".
- **Can they compare two versions?** No.
- **Damage per second, wait, points?** Points and wait are clear and stand together. "Corrode 10 per second" is clear too, but nothing says how long somebody stays in it, so it can't be weighed against "Blast 18".
- **Do they come back to change it?** I can't know that; mine came back because the story says so. What pulls them back is there (Practice with friends). What stops them is 1 to 3.

## What I can't say from this
- How strong the spells are, or whether the second versions are better: my players aim by a rule and miss a lot. In the second match Ada's acid rain hurt mostly Ada.
- How long a person would think. Times and steps come from a script that knows every rune's name and place.
- Live Trials, sound and real phones. The matches were stopped after eight minutes (ten in the earlier run) and everybody but Mara was made to give up, so who won means nothing.
