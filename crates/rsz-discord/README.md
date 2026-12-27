# rsz-discord

What the friends of a player see in Discord, and the way from there into a session. The game and the launcher tell Discord on the same
computer what the player does, over its named pipe (a socket on Linux). No account, no password and no secret of our application is
asked for, nothing of Discord is linked in, and a computer without Discord is no fault.

## What is used of it

| | |
| --- | --- |
| Two lines, with links | the train and its way; the speed, the next stop and how late |
| Two pictures, with words and links | a photograph of the vehicle, which leads to an article on it, and our sign, the rail, beside it |
| The time | since when the player drives; for passengers a bar from the first station to the last |
| The kind | *Playing*, and *Watching* for who rides along |
| The line in the list of friends | the train instead of the name of the game |
| The party | how many share the session, and how many can |
| *Join* and *Ask to join* | into a session through its code; in the game the one who leads it answers on the page of the session |
| The picture of an invitation | `cover` |
| Two buttons | links in `content/discord.toml`. Discord shows them to others only, and has no room for them while friends can join |
| Opening RuSzyna | Discord starts the launcher through `discord-<application>://` when nothing of ours runs; the launcher registers it |

The player has two switches for it in the settings, in General: whether anything is shown, and whether friends can join from there.
The code of a session is told to Discord only while the second one is on.

## Files

`lib.rs` says which module does what. `content/discord.toml` has the number of our application, the names of the pictures, the buttons, and which
vehicle has which picture by what its name begins with: the longest beginning wins, and `EN57` is none of `EN571`.

The pictures themselves are not in this repository, since they show vehicles of MaSzyna. They are kept at Discord: Developer Portal, the
application, Rich Presence, Art Assets, each under the name in `discord.toml` and 1024×1024 large. Beside the vehicles there are `ruszyna` (the
rail), `cover` (1920×1080), and what is done where no vehicle is: `drive`, `walk`, `ride`, `stop`, `station`, `pause`, `load`, `shunter`,
`conductor`, `dispatcher`. A name Discord doesn't know leaves its place empty and harms nothing.

## Rules of Discord kept here

- Not more than five changes in 20 seconds. The newest one waits and is sent when there is room (`pace`).
- Texts of 2 to 128 letters and labels of up to 32: longer ones are cut, and a single letter is left out, as is a link longer than 512.
- An older Discord refuses what it doesn't know. The same is then told once more in the plain form (`Activity::json`).
- Lost lines are made again: after 10 seconds, later every minute.

## Trying it

```sh
cargo test -p rsz-discord                                         # a made-up Discord at the other end of a real line
cargo run -p rsz-discord --example hello -- 123456789012345678    # greets the Discord of this computer; with a text it shows it for a minute
```

## Missing

- Joining a friend has not been tried with two real accounts.
- On Linux, Discord in a sandbox (Flatpak, Snap) is looked for where these put its socket, which nobody has tried.
- The messages, voices and lists of friends of the Discord Social SDK. They need its closed library and an account signed in.
