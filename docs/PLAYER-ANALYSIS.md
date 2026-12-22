# What will attract players to RuSzyna

As of 22 December 2026. Scores from 1 to 5 are my judgement, not a measurement. The plan of work is in [PLAN.md](PLAN.md).

## 1. Main conclusions

1. **New players are lost in the first 15 minutes.** This is the most common reason for negative reviews of MaSzyna: people do not know how to get moving, and some descriptions of the controls are only in Polish.
2. **Walking and multiplayer together are a real gap in the market.** I found no railway game that officially combines walking through a train, multiplayer, being free, and mods.
3. **Walking alone is not enough.** It has to give people something to do: coupling, a brake test, dispatching a train, points, checking tickets.
4. **Walking does not replace a tutorial.** The first attracts, the second keeps people. Both are needed.

## 2. How we know

| Source | What it shows | Limitation |
|---|---|---|
| 29 reviews of MaSzyna on Steam, 10 of them negative | at least 6 of the 10 negative ones: no idea how to play; at least 4 of 10: descriptions only in Polish; 2 of 10: crashes; 1 of 10: graphics | a small sample |
| About 60 topics from the Steam forum | scenarios do not start, crashes, the starter needs major improvements, download size, "I can't walk around the train", where to get sceneries from the forum | titles only |
| Players online on Steam on the evening of 22 December 2026 | OMSI 2: 1010, SimRail: 635, Derail Valley: 355, MaSzyna: 140 | one measurement, without other stores |
| The code of MaSzyna `staging` and StarterNG | what is missing today | working branches may have more |
| Requests of players in openOMSI | walking around the map, an online passenger mode, choice of character, voice chat, livelier AI | bus players, not railway players |

What the numbers mean: MaSzyna is free and very well rated, yet about 4.5 times fewer people play it at the same time than the paid SimRail. So the problem is neither price nor realism, but the barrier to entry and the lack of playing together.

## 3. Competitors

| | Walking | Multiplayer | Mods | Price | What players miss |
|---|---|---|---|---|---|
| **MaSzyna today** | no, only movement in the cab and a free camera | early, experimental | yes, by hand | free | a way in for newcomers, playing together |
| **SimRail** | partial, I did not confirm the extent | yes, with a dispatcher | I found no information | paid | according to reviews: shunting in multiplayer, better communication, learning to dispatch without pressure |
| **Train Sim World 6** | yes | stores list a single-player mode | limited | paid, a lot of DLC | playing together |
| **Derail Valley** | yes | mods only; the developers wrote that they have no plans for it | yes, over 1200 on Nexus | paid | official multiplayer |
| **RuSzyna, the goal** | **yes, in a moving train** | **yes, as a crew** | **yes, from a zip** | **free** | |

**The sentence that is to sell the game:** "Free Polish railways where you and your friends work the whole train, instead of just sitting in the cab."

## 4. For whom

| Player | What they want | What keeps them | What puts them off |
|---|---|---|---|
| **New, curious about railways** | to get moving in 3 minutes | an assistant, short tasks | 200 keys without a description |
| **A group of friends** | to laugh and do something together | roles, a session code, the radio | installing a VPN, different versions of add-ons |
| **Today's MaSzyna player** | realism and their add-ons | compatibility, no forced simplifications | broken physics |
| **An add-on author** | people using their work | easy installation, readable errors, licence and author up front | repackaging without consent |
| **A player from abroad** | Polish railways in English | a full translation | texts only in Polish |

## 5. Features MaSzyna does not have today

"Does not have" means that I did not find it in `staging` or StarterNG. Ordered by impact relative to cost.

| # | Feature | For whom | Impact | Cost | When |
|---|---|---|---:|---:|---|
| 1 | **Installing add-ons from a zip** with undo | everyone | 5 | 2 | 0.1 |
| 2 | **Hints on cab controls** in the player's language | new players | 5 | 2 | 0.3 |
| 3 | **A start-up assistant**: highlights the next action and says what it is for | new players | 5 | 3 | 0.3 |
| 4 | **"First drive in 3 minutes"** with one button | new players | 5 | 3 | 0.3 |
| 5 | **Fixing problems in the launcher**: what is missing and what to click | everyone | 4 | 2 | 0.1 |
| 6 | **Walking around the map** | everyone | 5 | 3 | 0.2 |
| 7 | **Walking in a moving train** | friends | 5 | 4 | 0.4 |
| 8 | **Joining with a code or a link** | friends | 5 | 4 | 0.2 on foot, 0.4 for trains |
| 9 | **Coupling and brake tests by hand** | friends, realists | 4 | 3 | 0.3 |
| 10 | **Crew roles**: driver, train manager, shunter, dispatcher | friends | 5 | 4 | 0.6 |
| 11 | **A radio with range and noise** | friends | 4 | 2 | 0.4 |
| 12 | **Riding as a passenger** in a train driven by a player or AI | friends, new players | 4 | 2 | 0.4 |
| 13 | **A service log**: kilometres, punctuality, driving score, qualifications for each series | everyone | 4 | 3 | 0.6 |
| 14 | **Emergencies**: a fault, damaged points, rescue towing | realists, friends | 4 | 3 | 0.7 |
| 15 | **A photo mode and short replays** | everyone, promotion | 3 | 2 | 0.5 |
| 16 | **Living stations**: people on the platform get on and off | everyone | 4 | 4 | 0.6 |
| 17 | **Android as an extra control desk** or timetable | realists | 3 | 3 | after 1.0 |
| 18 | **VR through OpenXR**; MaSzyna has only optional OpenVR | a niche | 2 | 4 | after 1.0 |

## 6. Ideas that will set RuSzyna apart

1. **The crew of one train.** One person drives, another checks the train, closes the doors and gives the departure signal. This is the strongest idea for videos and streams.
2. **Shunting for two.** The shunter stands on the step, calls out the distance by radio, couples and connects the hoses. Even a small station gives an hour of fun, so no huge map is needed.
3. **A brake test on foot.** Somebody walks along the train and looks whether the blocks press on. MaSzyna's brake physics are ideal for this, and today nobody sees them up close.
4. **The "Station" server.** The map runs all the time with AI trains, and a player comes in, takes a free duty and hands it over to the next one.
5. **Join as a passenger.** A friend clicks a link and, once it has loaded, sits in the train. No knowledge needed to begin with, and after a while they want to drive themselves.
6. **The weekly duty.** One shared scenario for everybody each week, and a comparison of how smoothly people drove.

## 7. What not to do at the start

- **Compete on graphics.** On the forum players write more often about starting the game, crashes and controls.
- **Hundreds of players on a server.** 8 people without stutter are worth more than 100 with lag.
- **An editor of our own.** MaSzyna's editor is extensive and already has a tutorial.
- **Money, loot boxes and in-game currency.** The asset licence requires the authors' consent for charging, and the community would not forgive it.
- **Simplified physics for everybody.** Simplifications belong in the assistant, not in the simulation.

## 8. How we will know that it works

Statistics only with the player's consent and without personal data.

| Measure | Goal for version 1.0 |
|---|---|
| Time from starting the launcher to a moving train, new player | under 5 minutes for 8 of 10 testers |
| Successful installations of add-ons from a zip without help | at least 95% of the test set |
| Joining a friend | under 60 seconds from pasting the code, not counting loading the map |
| Multiplayer sessions that ended without a dropped connection | at least 98% |
| Players who came back after a week | measure from 0.1 on and improve |

## Sources

- Reviews and forum: https://steamcommunity.com/app/1033030/reviews/ and https://steamcommunity.com/app/1033030/discussions/
- SimRail: https://store.steampowered.com/app/1422130 and https://gamepressure.com/games/simrail-2021/z25d3f
- Derail Valley: https://steamcommunity.com/app/588030/discussions/ and https://www.nexusmods.com/derailvalley/mods/
- Train Sim World 6: https://store.steampowered.com/app/3656800/
- openOMSI: https://github.com/openOMSI-org/openOMSI/issues
- StarterNG: https://github.com/MaSzyna-EU07/StarterNG
