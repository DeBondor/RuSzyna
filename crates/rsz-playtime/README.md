# rsz-playtime

Steam counts the time in RuSzyna as time in MaSzyna, shows friends there that it is played, and turns *Play* into *Stop*, when the MaSzyna
which is played was installed through Steam and the player lets it (`general.steam_hours`, on at first).

Steam takes a program for a game when it speaks to Steam under the number of the game, for as long as it runs. The game starts itself once
more for this, without a window, as `ruszyna-game --playtime` with the number in the environment. That process loads the library with which
Steam on the same computer talks to its games (`steamclient64.dll`, `steamclient.so`) and does nothing but stay. Nothing of Valve is
delivered with RuSzyna, and nothing is sent or read: no achievements, no names, no friends.

| when | what happens |
| --- | --- |
| Steam doesn't run | it is waited for, a look every 20 seconds |
| nobody is signed in, or MaSzyna isn't theirs | ten tries, then no more |
| Steam is closed, or opened again | the helper leaves, and a new one greets the new Steam |
| *Stop* is pressed in Steam | the game does what it does for the cross of its window: it asks before an unsaved drive is lost |
| the library crashes | the game goes on, uncounted |
| the game ends or crashes | the standard input of the helper ends, and it leaves |
| Steam started the game itself, as MaSzyna | Steam counts by itself, and there is no helper |

This crate has `unsafe`: a library of C can't be called without it. It is all in `helper.rs`, which never runs in the process of the game.

## Trying it

`cargo test -p rsz-playtime` needs no Steam. With one, `HKCU\Software\Valve\Steam\Apps\1033030\Running` is 1 while the game runs.

## Missing

- *Stop* was tried by ending the helper from outside, not by the button of Steam.
- Linux is written and was never tried. On macOS nothing is counted.
