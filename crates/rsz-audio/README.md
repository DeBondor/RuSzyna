# rsz-audio

The sound of the game: the sources carried by the vehicles and standing in the scenery, a mixer of its own, and the
output. A port of the behaviour of `audio/` of MaSzyna without OpenAL.

- **Sources.** Definitions of the vehicle and scenery files, in both forms (`{ soundbegin: ... }` and the old one line):
  opening, main and closing samples, tables of samples chosen and crossed over by a parameter such as the engine speed,
  sets drawn by lot, formulas for the volume and the pitch, an inside variant for a listener shut in the vehicle.
- **Space.** Distance law, range, Doppler shift and velocity limits as the game set up OpenAL, since the content was
  tuned with them; panning, cones, and the soundproofing between the cabs, the engine compartment and the outside, which
  also takes the high tones.
- **Mixer.** 32-bit float, cubic resampling, buses with volumes, the loudest voices mixed and the rest counted along,
  everything smoothed so that nothing clicks, an echo for tunnels and halls, a limiter. The thread which plays allocates
  nothing and waits for nobody.
- **Samples.** ogg, flac, wav and mp3 decoded by symphonia on threads of their own and kept up to a memory limit; those
  longer than 30 s are decoded as they play. Captions from the `-pl.txt` files next to the samples.
- **Radio and voices.** The radiotelephone of a cab with its channels, the filter of its loudspeaker, and a stream input
  for the voices of the other players.
- **Singing of the rails** before a train, with the tracks supplied through the `Rails` trait.
- **Output** through cpal behind the `OutputBackend` trait: it follows the default device, comes back after a loss, and
  keeps to a chosen device with the default one standing in while that is missing.

## Use

```rust
let mut audio = Audio::new(FolderFiles::new(installation), AudioOptions::default());
let output = Output::open(audio.mixer(), None); // the only thing which opens a device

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

## Tests

`cargo test -p rsz-audio` renders into buffers and opens no device. With `RSZ_MASZYNA_DIR` set,
`cargo test --release -p rsz-audio --test installation -- --ignored --nocapture` decodes every sound of an installation
and looks for every sample its vehicles name. `cargo bench -p rsz-audio` measures how many voices are mixed in real time
on one core.

## Differences from the C++

- The soundproofing muffles by default; in the C++ it is an option turned off (`AudioOptions::muffling`).
- Sounds are never dropped for want of sources: the quiet ones go on unheard. All clicks of a cut are faded over 10 ms.
- A sound which ended by itself in the very frame it was stopped no longer has its next start cut off.
- A sound played once whose sample isn't decoded within 3 s is left out.
- Closing bookends, tables and variants behave as in the C++, also where it is surprising: see `source.rs`.

## Missing

- Opus: symphonia has no decoder for it. No sound of the installation is in it.
- The start offset of the samples decoded as they play (longer than 30 s): these start at their beginning.
- The broadcast receiver (`audio/fmradio.cpp`, `audio/radiostream.cpp`): the stations and their streams from the
  network. Its loudspeakers are here (`Speaker::Cheap`, `Speaker::Wooden`), to be fed through `Audio::add_live`.
- Surround and headphone (HRTF) output: the mixer is stereo, and a device with more channels gets the first two.
- Capturing the microphone and the codec of the voices.
- Writing a definition back as text (`export_as_text`).
- What the vehicles do with their sounds (`vehicle/dynamic/sounds.cpp`, `vehicle/cab/sounds.cpp`) belongs to the
  simulation.
- `Output::open` and `SystemBackend` have never been run on a real device: the tests may not open one. Everything above
  the backend is tested with a made up one.
