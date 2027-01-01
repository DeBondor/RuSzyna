# rsz-audio

The sound of the game: the sources carried by the vehicles and standing in the scenery, a mixer of its own, and the
output. A port of the behaviour of `audio/` of MaSzyna without OpenAL.

- **Sources.** Definitions of the vehicle and scenery files, in both forms (`{ soundbegin: ... }` and the old one line):
  opening, main and closing samples, tables of samples chosen and crossed over by a parameter such as the engine speed,
  sets drawn by lot, formulas for the volume and the pitch, an inside variant for a listener shut in the vehicle.
- **Space.** Distance law, range, Doppler shift and velocity limits as the game set up OpenAL, since the content was
  tuned with them; panning, cones, and the soundproofing between the cabs, the engine compartment and the outside, which
  also takes the high tones.
- **Headphones and speakers around** beside the stereo, chosen by `AudioOptions::output`: see below.
- **Mixer.** 32-bit float, resampling by one of four curves (`Resampler`), a rate of its own if one is asked for, buses with volumes, the loudest voices mixed and the rest counted along,
  everything smoothed so that nothing clicks, an echo for tunnels and halls, a limiter which can be switched off. The thread which plays allocates
  nothing and waits for nobody.
- **Samples.** ogg, flac, wav and mp3 decoded by symphonia, opus by ropus, on threads of their own and kept up to a memory
  limit; those longer than 30 s are decoded as they play. Captions from the `-pl.txt` or `-en.txt` files next to the samples, by
  `SoundBank::set_language`.
- **Radio and voices.** The radiotelephone of a cab with its channels, the filter of its loudspeaker, and a stream input
  for the voices of the other players.
- **Speech.** `Microphone` hears for as long as it is kept, `SpeechEncoder` makes Opus frames of 20 ms of it (24 kbit/s, some
  60 bytes each), `SpeechDecoder` turns those of another player into samples for an `Audio::add_live` of 48 kHz.
- **Broadcast receiver.** `FmRadio` stands in a cab: noise and crackle between the stations, their streams over plain http,
  the loudspeaker of a cheap or a wooden set. No list of stations comes with the game; without one the network is never
  used. `AudioOptions::receiver` switches the sets off, or their loudspeakers. The rights to a stream are the matter of whoever writes it into the list.
- **Singing of the rails** before a train, with the tracks supplied through the `Rails` trait. `listen` and `RailSinging::follow`
  are its two halves, for a simulation on another thread than the sound.
- **Definitions written back:** `SoundDef` displays itself as the block it is read from.
- **Output** through cpal behind the `OutputBackend` trait: it follows the default device, comes back after a loss, and
  keeps to a chosen device with the default one standing in while that is missing.

## Use

```rust
let mut audio = Audio::new(FolderFiles::new(installation), AudioOptions::default());
let output = Output::open(audio.mixer(), None); // opens a device; only `Microphone::open` does so too

let def = SoundDef::read(&mut tokens, Reading::default(), &mut warnings);
let engine = audio.add(&def, SourceSetup::on(vehicle, "dynamic/pkp/x", Placement::Engine, 200.0));

// every frame
audio.set_listener(Listener { position, forward, up, vehicle: Some(vehicle), place });
audio.set_carrier(vehicle, pose, soundproofing);
audio.set_pitch(engine, revolutions / 1500.0);
audio.play(engine, Play::LOOPING);
audio.update(dt); // 0 while the simulation is paused
```

A looped sound is played again every frame: that starts and ends the samples of a table, moves over to the inside
variant, and brings a sound back once the listener is near. `Audio::render` fills a buffer instead of a device.
`tokens` is anything that implements `TokenSource`; `TextTokens` does for a text of its own.

## Headphones and speakers around

`OutputMode` has the names of the original (`auto`, `mono`, `stereo`, `headphones`, `uhj`, `quad`, `5.1`, `6.1`, `7.1`; its `stereo-basic` is the `stereo` here) and is changed
while the sound plays, with a fade of some 50 ms. `Auto` is stereo on two channels and the speakers around on a device with
more. Headphones are never guessed: `OutputStatus::headphones` says when the system knows the device to be some, so that the
settings can offer them. `Meters::mode` tells what is in use.

**Speakers:** equal power between the two nearest ones. The channel for low tones stays silent; a receiver fills it by itself.
Sounds without a place come from all sides, the interface from the front, the echo from all sides with a different one on each.

**UHJ** folds all the sides into two channels by the matrix of Gerzon (`uhj.rs`), for a receiver which unfolds them. It isn't in
`OutputMode::ALL`, the list for the settings.

**Headphones** hear a computed head, not a measured one (`head.rs`): the delay between the ears by Woodworth's formula, the
shadow of a ball by the filter of Brown and Duda, their five echoes of the outer ear for the height at 0.6 of their strength,
and a loss of high tones behind which is our own guess. It is nobody's ear in particular. `AudioOptions::head_radius` fits
the delay to a smaller or larger head. The 24 loudest voices have the head computed for each of them, the others share 15
fixed directions, so that the head costs the same for 25 voices as for hundreds; a further voice adds only its own mixing and
sharing out, and `AudioOptions::max_voices` bounds that. Measured on rendered buffers (`tests/space.rs`), radius 87.5 mm:

| Angle | Delay between the ears, us (Woodworth) | Level between the ears, 100-300 Hz | 4-8 kHz |
|---|---|---|---|
| 0° | 0 (0) | 0.0 dB | 0.0 dB |
| 15° | 133 (133) | 0.1 dB | 6.1 dB |
| 30° | 269 (261) | 0.2 dB | 11.6 dB |
| 45° | 392 (380) | 0.3 dB | 15.5 dB |
| 60° | 503 (488) | 0.4 dB | 17.2 dB |
| 75° | 589 (580) | 0.4 dB | 17.0 dB |
| 90° | 661 (655) | 0.4 dB | 14.8 dB |

Behind it is 3.3 dB darker than ahead (5-12 kHz), and the notch in the spectrum goes from 5.7 kHz at -45° of height over 6.2
to 7.4 kHz at 45°. A pure tone taken around, over and through the head, or thrown from side to side, never bends more than
1.16 times as sharply as it does by itself (1.43 times with two speakers), which means no clicks.

What 10 ms of sound cost on one core of an i7-13700F busy with other work, the quickest tenth of the blocks
(`cargo bench -p rsz-audio`, all voices muffled, in a tunnel). With the usual 96 voices heard, headphones take about a tenth
of a core and some 0.5 to 0.7 ms more than stereo:

| Voices heard, of those playing | Stereo | Headphones | 7.1 |
|---|---|---|---|
| 24 of 24 | - | 411 us | 194 us |
| 96 of 96 | 312 us | 960 us | 714 us |
| 96 of 2000 | 638 us | 1124 us | 900 us |
| 512 of 512 | 2227 us | 5269 us | 4380 us |

## Tests

`cargo test -p rsz-audio` renders into buffers and opens no device. With `RSZ_MASZYNA_DIR` set,
`cargo test --release -p rsz-audio --test installation -- --ignored --nocapture` decodes every sound of an installation
and looks for every sample its vehicles name. `cargo bench -p rsz-audio` measures what 10 ms of sound cost on one core. The
stations of the receiver are tested with a server within the test itself, on 127.0.0.1.

## Differences from the C++

- The soundproofing muffles by default; in the C++ it is an option turned off (`AudioOptions::muffling`).
- Sounds are never dropped for want of sources: the quiet ones go on unheard. All clicks of a cut are faded over 10 ms.
- A sound which ended by itself in the very frame it was stopped no longer has its next start cut off.
- A sound played once whose sample isn't decoded within 3 s is left out.
- A caption without a text in the language of the player is told in Polish; the C++ shows none.
- The names of the resamplers are those of `Resampler`; the long ones of OpenAL Soft are taken for the nearest of them.
- Closing bookends, tables and variants behave as in the C++, also where it is surprising: see `source.rs`.
- As the newer MaSzyna has it: a closing bookend begins at its beginning (#1370), and a sound played once draws a recording of its set
  each time it is played, of those which are there (#1403).

## Missing

- Measured ears: the original has them from the data sets of OpenAL Soft, which are no part of it. So its choice of a profile
  (`sound.hrtf`) has nothing to choose from.
- Nobody has listened to the headphones or the speakers: everything is measured on buffers. How well a height or front and
  back can be told apart by ear is not known.
- Streams are read by the cubic curve also where the sinc is asked for.
- Stations over https, which the original doesn't have either. The knobs of the receiver
  are in `rsz-cab`, and `rsz-app` joins them with `FmRadio`.
- Repairing a lost frame of a voice from the next one (the in-band correction of Opus), and cleaning the microphone of
  noise and echo. The original has neither.
- What the vehicles do with their sounds (`vehicle/dynamic/sounds.cpp`, `vehicle/cab/sounds.cpp`) is in `rsz-app`.
- `Output::open`, `Microphone::open` and `SystemBackend` have never been run on a real device: the tests may not open one. Everything above
  the backend is tested with a made up one.
