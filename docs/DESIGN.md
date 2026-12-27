# How RuSzyna looks and moves

The launcher and the interface in the game follow this page. It is here so that the tenth screen looks like the first one, and so that
nobody fills a gap with whatever interfaces usually look like. Whoever changes a rule changes it here first.

## The idea: a photograph and a train

Players of MaSzyna take pictures, and the game comes with the best of them (`textures/ui/backgrounds`). They are what RuSzyna looks like:
a real picture of the kind of train you are about to drive runs from edge to edge, sharp, and the interface has no colour but the one it
takes from there. Below it your train stands on a rail, every vehicle in its real livery, drawn from the side by our own engine.

- **The picture** changes with the duty: the series of the locomotive decides, then the line. Pictures of the player's own drives come
  first where there are some. They are read from the installation of the player and are never a part of RuSzyna.
- **The train** is the thing one works with: it rolls in when a duty is chosen, is taken apart on Train, and leaves when you press Go. How far
  it has got is how far the game has loaded.
- Nothing is made up to fill a place: no drawn landscapes, no scenes of our own test line, no stock pictures, no patterns. Without a
  picture there is the plain ground.

Ask of every part: *would I have made this for any other program?* If so, it isn't finished.

## Words

A player drives a **duty** (`służba`): a train with a number, from somewhere to somewhere, at a time. Not a scenery file. Lists are boards
of departures: time first, then where to, then the number.

- Sentence case everywhere. No capitals for decoration, no spaced-out labels.
- A button says what happens: "Jedź", "Sprzęgnij", "Usuń zapis". Never "OK", "Zaczynajmy", "Dowiedz się więcej".
- No exclamation marks, no greetings, no praise, no slogans.
- An empty place says what will be there and gives the one way to fill it. A fault says what happened and what to do.
- No explanation under a title which only repeats the title.
- Names from the content are cleaned: `Paszki_Wielkie` is "Paszki Wielkie", rows of dashes and "scenery of good quality" don't belong
  into a description.

## Letters

Sofia Sans, made for the signs of a city, in three widths. Nothing else, and no monospaced letters: figures are tabular (`tnum`).

| Role | Family | Size / line | Weight |
|---|---|---|---|
| Board: the name of a duty | Extra Condensed | 64 / 60 | 700 |
| Title of a place or a large section | Extra Condensed | 40 / 42 | 700 |
| Heading of a group | Extra Condensed | 26 / 30 | 700 |
| Lead: one sentence below a board | Sans | 17 / 24 | 500 |
| Text | Sans | 15 / 22 | 400 |
| Control, row | Sans | 15 / 20 | 500, chosen 600 |
| Data: times, numbers, stations in a table | Semi Condensed | 15 / 20 | 500, 600 for the time |
| Note | Sans | 13 / 18 | 500 |

No other sizes. Nothing smaller than 13. Emphasis comes from size and place; bold only as the table says.

## Colour

One neutral ramp whose hue comes from the picture, computed in OKLCH with fixed lightness, so contrast never depends on the picture.
When another duty is chosen the hue follows with the picture. Letters lie on a picture only where it fades into the ground.

| Token | Dark L | Light L | Use |
|---|---|---|---|
| `ground` | 0.185 | 0.96 | the window |
| `raised` | 0.235 | 0.99 | the bar of the departure, fields, what floats |
| `hover` | 0.27 | 0.93 | under the pointer |
| `chosen` | 0.315 | 0.89 | the chosen row, an ordinary button |
| `line` | 0.33 | 0.86 | between rows of a table, never around a panel |
| `ink` | 0.955 | 0.215 | text, the main button |
| `soft` | 0.79 | 0.41 | second text |
| `quiet` | 0.70 | 0.485 | captions of values, edges of controls |

There is no accent. The main action is ink on ground turned round. Colour means something or isn't there:

- `clear`, `caution`, `stop` are the lamps of signals. They stand for a state, always beside a word or a shape, never as decoration.
- Everything else colourful is a vehicle, a picture, or a chart of data.

Forbidden: gradients on controls or text, glows (only a burning lamp has one), glass, coloured shadows, a coloured stripe down the side
of a panel, icons in tinted squares or circles.

## Room and shape

- A grid of 4. Rows are 52 (two lines) or 36 (one). Controls are 36 high, the main button 52.
- **No boxes.** A group is made by nearness, a heading and a change of ground. A border around a panel is a fault. A panel in a panel is
  two faults.
- Corners: 6 for rows, fields and buttons, 10 for what floats, round only for the main button, lamps and thumbs. Pictures 4.
- A shadow only under what floats: popovers, dialogs, a vehicle which is carried.
- Align to the left. Nothing is centred but the content of a button and a dialog over a dark window.
- Pictures run to the edges of the window, are never blurred, never enlarged over their own size by more than a third, and never shown in a
  frame with a caption. The title bar is ours and lies over them. The small pictures of sceneries (225 pixels) stay small.
- Full use of width: a wide window shows more of the line, not wider margins.

## Movement

Movement shows what changed, where something came from, or what it weighs. It never delays: the next click always works at once,
from wherever things are at that moment (springs start from the current place and speed).

| Token | How | For |
|---|---|---|
| `touch` | at once | pointer over and press: ground, never size |
| `move` | 200 ms, ease out | the mark of a chosen row or tab, a popover, a page |
| `glide` | spring, 0.42 s, no overshoot | what is dragged or changes places, numbers on a slide |
| `travel` | spring, 0.9 s, heavy | a train arrives, a new picture comes to rest (it fades in over 360 ms and settles from 103 %) |

- **A train has mass.** It arrives slowing down, and when the locomotive stops, the slack of the couplings runs back through the wagons:
  each comes to rest a little later. It leaves the other way round.
- The mark of the chosen tab and row is one thing which goes there. Its front edge is quicker than its rear.
- A signal lamp is a bulb: 60 ms to light, 140 ms to go out.
- Times on the board of departures turn over like leaves when the board changes, once.
- The line of the train graph is drawn from the first station when a duty is chosen, in 420 ms.
- The content of a page fades in over 120 ms while it moves 8 px from the side one came from. Only the page, never each of its parts.
- Nothing repeats by itself. The rail runs under the train only while the game loads.
- "Less movement" of the system or of our settings: everything is at its goal at once, fades stay.

Forbidden: things which grow under the pointer, bouncing, numbers which count up for show, shimmer, pulsing dots, everything on a page
sliding in one after another.

## Icons

Our own set, drawn on 20 with a line of 1.6 and square ends, like the pictograms at a station. An icon stands alone only where everybody
knows it (close, search, back) and has a name for the reader and a tip. No icon beside a word which already says it.

## In the game

The game is the picture. The interface has no panels while driving: letters lie on the picture with a soft dark ground behind them that ends in
nothing. At the edges, never in the middle. What isn't needed now isn't there: the speed is always there, the next stop comes when it matters,
hints come once.

- Speed is the largest figure, with the limit of the line beside it and the next one with its distance.
- Handles are drawn as handles: a short row of notches with the position marked, not "Hamulec pociągu 0.0".
- Menus in the pause lie over the blurred picture on the left, the world stays visible on the right.
- The same letters, sizes, colours and times as here.

## Before anything is shown to the player

1. Look at a picture of it at 1280×800, 1920×1080 and the least size, dark and light, Polish and English.
2. Look at three frames of every movement.
3. Everything works with the keyboard, the focus is always seen: a ring of ink, 2 px, 2 px away.
4. Text has a contrast of 4.5, and so has what marks a control: its words, its knob, its edge. Tests count it.
5. Count: boxes, icons beside words, sizes of letters, colours. Take away until something is missing.
