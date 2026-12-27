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

Instrument Sans, one family for the launcher and the game, with a tighter cut of it for large sizes. Nothing else, and no monospaced letters:
figures are tabular (`tnum`). The game takes letters which it lacks, as Cyrillic ones, from Sofia Sans; the launcher from the system.

| Role | Family | Size / line | Weight |
|---|---|---|---|
| Board: the name of a duty | Display | 50 / 54 | 700 |
| Title of a place or a large section | Display | 32 / 38 | 700 |
| Heading of a group | Sans | 20 / 26 | 600 |
| Lead: one sentence below a board | Sans | 17 / 24 | 500 |
| Text | Sans | 15 / 22 | 400 |
| Control, row | Sans | 15 / 20 | 500, chosen 600 |
| Data: times, numbers, stations in a table | Sans, tabular | 15 / 20 | 500, 600 for the time |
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

## Pages of the launcher

There are two kinds, both in `launcher/src/ui/page.rs`. Start is the only page which is neither. **Drive (`screens/drive*`) is the example
to follow** for the first kind and for the density, the words and the movement of all.

**A page which tells of something** (Drive, Together, Learn, Log) has a board of 404 on the left with rows of 52, and beside it the picture with the
name of the chosen one on it (`page::told`, `page::name_on_picture`), and below it the rest, which is scrolled. The picture stays while
one goes from one of these pages to another, and only what is on it changes. With little room the board and the rest take turns.

**A page to work on** (Train, Add-ons, Settings, Help) has the plain ground. The title stands at the top left with what can be done with all of it at
the right (`page::work`). Its parts stand below each other on the left (`page::parts`, 220 wide), the work beside them, at most 760 wide for things to set
and as wide as the window for things to look at.

| Page | What it is |
|---|---|
| Train | The player's train on the rail, as large as the window allows, taken apart and put together with the mouse. Below it the vehicles to choose from, as they look, by series. What the train weighs, how long it is and what is wrong with it is one line under the rail. |
| Together | On the board the drives which are open: when they began, where, how many are in it. Beside it the chosen one: its picture, who is there and what they drive, and Join. The first row of the board is one's own drive, which one opens. A code is typed into the field over the board. |
| Learn | The lessons in their order, each with its number and whether it was done (a lamp). Beside it the lesson: prose at most 640 wide, keys as they are on a keyboard, and the drive with which it is tried. |
| Log | The drives one has done, newest first, by months. Beside it the chosen one: its picture, where from and to, the stops with their delays, and speed against distance with the limit as steps. Sums of all drives stand over the board in one line. |
| Add-ons | What is installed, in the order it is loaded, which can be changed by dragging. The chosen one beside it: what it brings, who made it, what it collides with. A file dropped on the window shows its plan before anything is written. |
| Settings | Parts at the left with a search over them; things to set in rows without lines. Only what differs from the usual has the sign to put it back. |
| Help | What goes wrong most and what to do, each as one row which opens in its place; the way to a report. |

- A row says its name and has its control at the right. Rows stand apart by room. There are no lines but between the rows of a table of data.
- A choice among up to four short words is `segments`; more is `select`; yes or no is `switch`; how much is `Amount`.
- Something which is being done shows where it was begun, not in the middle of the page.
- What is dangerous asks once, in a dialog whose button says what will happen.

## In the game

The game is the picture. While driving there are no panels: letters lie on the picture over a soft dark ground which ends in nothing. At the edges, never in
the middle. What isn't needed now isn't there.

**While driving**

- *Bottom left, the speed*: the largest figure (Extra Condensed, 84), `km/h` small beside it. When it is above the limit the figure has the colour
  `stop`, when the brakes will have to be used soon `caution`.
- *Bottom, from the speed to the middle, the line ahead*: distance to the right, 0 to 4 km on a scale which is finer near the train. The limit of the line is a
  step line, the signals stand on it as lamps in the colours they show, stations are written over it, a vehicle ahead is a block. The current speed is
  a thin line across, so that one sees where it meets a step. This is the one thing a player looks at, and it replaces rows of words.
- *Bottom right, the handles*: reverser, controller, train brake, locomotive brake, each as a short column of notches with the current one filled and its
  sign beside it; next to them the pressures of the brake pipe and the cylinders as thin columns with their figure. Current, force and voltage come
  only when they are switched on in the settings.
- *Top right*: the clock, and the next stop: its name, when one should be there, how late one is.
- *Top left, what to do now*: one sentence as a heading, one line which explains it, the key as a key. When it is done it gets its tick and goes away
  upwards; the next one comes from below. The task of the scenery comes at the beginning and with F3, and not by itself afterwards.
- *What is said* (radio, dispatcher, the game) comes at the top in the middle for as long as it takes to read, one below the other, at most three.
- Rows of keys along the edge don't exist. A key is shown with what it does, where it is needed.

**Menus** lie on the left over the picture, which gets darker towards them and stays visible on the right. The pause is the name of the duty as a board, one line of
facts, and below them the ways to go, as words in the size of a heading, with the mark going from one to the other. A page opened from there takes the
place of the words and has the way back at its top.

**Windows** (map, trains, vehicle, timetable) lie on the plain ground with a little of the picture around them; the world goes on. The map takes the whole
window; the train, the stations and the signals are on it as on the schemes railwaymen use.

**Loading** continues the launcher: the same picture, the same name, the train on the rail with the rail running under it. How far it is stands as a line
under the rail with one short sentence about what is being read. When the world is there the picture opens into it.

- The same letters, sizes, colours and times as in the launcher. Sizes are at 1280x800; they grow with the window and with the setting of the player.
- Each part of what is seen while driving can be switched off, as before.
- Everything works with the keyboard and a pad, and nothing takes keys of the vehicle.

## Before anything is shown to the player

1. Look at a picture of it at 1280×800, 1920×1080 and the least size, dark and light, Polish and English.
2. Look at three frames of every movement.
3. Everything works with the keyboard, the focus is always seen: a ring of ink, 2 px, 2 px away.
4. Text has a contrast of 4.5, and so has what marks a control: its words, its knob, its edge. Tests count it.
5. Count: boxes, icons beside words, sizes of letters, colours. Take away until something is missing.
