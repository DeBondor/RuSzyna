RuSzyna {version}
=================

A free railway simulator. You drive a train, leave the cab, and walk through the coaches and over the
platforms, also together with other players.

STARTING

1. Unpack the whole folder. Don't start the programs from inside the zip.
2. Open {launcher}. It asks for the language, finds your MaSzyna, and offers a first drive.

You need an installed MaSzyna to drive: this package has no scenery of its own. RuSzyna uses the
sceneries, vehicles and sounds of MaSzyna, but changes nothing in its folder unless you ask for it
under Add-ons.

INSTALLING, UPDATING, REMOVING

RuSzyna works from any folder. You can also install it: Settings > RuSzyna and MaSzyna > Install. You get
shortcuts and the ruszyna:// links with which friends invite you to a common drive. No rights of an
administrator are needed. In the same place you go back to the version before, and remove the program,
together with saved drives and settings if you wish.

The launcher asks GitHub for new versions by itself, downloads them in the background and puts them in
when you open it the next time. In the same settings you can have it only tell you, or switch it off,
and also update from a zip you have downloaded. On macOS it only opens the page with the new version.

Windows may warn that it doesn't know the publisher: the package isn't signed. To see whether the zip
is whole, compare its SHA-256 with the .sha256 file beside it:
    certutil -hashfile <zip file> SHA256

WHAT YOU NEED

A graphics card with Vulkan or DirectX 12 (on macOS: Metal) and a current driver. Large sceneries need
16 GB of memory. The launcher looks at the computer and chooses the settings.

WHEN SOMETHING DOESN'T WORK

Open Help in the launcher. It looks for known troubles and makes a report without personal data.
Nothing is sent by itself.

WHAT IS IN THE FOLDER

{launcher}   the launcher, begin here
{game}   the game
{server}   the server for common drives, without a window
{check}   checks sceneries, vehicles and add-ons
{cli}   the launcher on the command line: {cli} help
{pyhost}   draws the screens in cabs, without access to your files
content/   settings for Discord
LICENSE, THIRD-PARTY.txt   the licences of RuSzyna (MPL-2.0) and of the libraries
package.json   the list of files with their sums

Source code: https://github.com/DeBondor/RuSzyna
RuSzyna is an unofficial project and not affiliated with the MaSzyna team.
