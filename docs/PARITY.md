# RuSzyna: what MaSzyna has, and what we do about it

As of 1 January 2027, on the branch `port`. RuSzyna is to have everything the development version of MaSzyna has, as far as it makes sense. This
file lists its features, says for each whether and how we take it, and puts the work in order. The goals are in
[PLAN.md](PLAN.md). C++ paths are relative to the MaSzyna sources (`$RSZ_CPP_DIR`).

## 1. Summary

**230 features. We take 152 and build 26 in our own way, 41 were put off for later, and 11 are skipped.** Of those not
skipped, 213 work in the window of the game or the launcher, 3 are done but never met there, 3 are done in part and none is open.
Two features came into MaSzyna after 22 December 2026 and were added. The work was split into 52 packages, and 15 more for later.

| Area | Features | Take | Own | Later | Works in the window | Done, not joined | Part done | Open |
|---|---|---|---|---|---|---|---|---|
| Drawing: the core | 21 | 16 | 4 | 1 | 20 | 1 | 0 | 0 |
| Drawing: clean picture and upscaling | 10 | 7 | 0 | 3 | 9 | 0 | 1 | 0 |
| Drawing: light, sky, weather and nature | 26 | 19 | 0 | 7 | 26 | 0 | 0 | 0 |
| Tracks, roads and overhead line | 17 | 7 | 1 | 9 | 17 | 0 | 0 | 0 |
| Vehicle physics | 22 | 20 | 0 | 2 | 22 | 0 | 0 | 0 |
| Vehicles in the world, coupling and accidents | 13 | 11 | 1 | 1 | 13 | 0 | 0 | 0 |
| Cab | 11 | 9 | 0 | 2 | 11 | 0 | 0 | 0 |
| Computer driver and crew | 13 | 12 | 1 | 0 | 13 | 0 | 0 | 0 |
| Scenery and its logic | 21 | 16 | 1 | 4 | 20 | 1 | 0 | 0 |
| Simulation, performance and records | 10 | 5 | 5 | 0 | 10 | 0 | 0 | 0 |
| Sound | 7 | 6 | 0 | 1 | 7 | 0 | 0 | 0 |
| Interface and cameras | 26 | 12 | 7 | 7 | 25 | 0 | 1 | 0 |
| Keys, mouse and desks | 11 | 7 | 3 | 1 | 10 | 1 | 0 | 0 |
| Launcher, start and support | 11 | 5 | 3 | 3 | 10 | 0 | 1 | 0 |
| Skipped (own table) | 11 |  |  |  |  |  |  |  |
| **Together** | **230** | **152** | **26** | **41** | **213** | **3** | **3** | **0** |

- **What is skipped** is the scenery editor and its tools, the OpenGL renderer, developer tools tied to the C++, and a few
  things for old hardware or training rooms.
- **What was put off for later** either had no content that uses it, is off or unfinished in the C++, or only adds looks. All of it is
  written now; what is off in the C++ at first is off here too.
- **What is left** needs things nobody had here: a headset, a card of NVIDIA with the SDK for DLSS, a PoKeys55 card, `.ktx2` files and world
  packages. Playing together was tried by two people only, and nobody has listened to all the sounds.

## 2. How to read the tables

| Word | Meaning |
|---|---|
| **Take** | Ported or rebuilt so that it behaves as there |
| **Own** | The player gets it, but built in another way |
| **Later** | Wanted, after the packages of section 6.1 |
| **Skip** | Not made; the reasons are in section 5 |

The number after the decision is the package in section 6. (G1) to (G6) are the graphics steps of section 7.1 of the plan.
"There" means in the C++.

**Status** follows the reports on each part and the joined game, as of 1 January 2027. "Works in the window" means that a
player finds it in the game or the launcher today; most was seen in pictures of the whole game without a window, and in tests. "Done, not yet in the game"
means that it is written and tested, but the game does not use it, or no content was there to try it. The charts in the main `README.md` count
this column: run `python tools/readme/charts.py` after changing it.

## 3. How this was checked

Four inventories were merged and compared with the C++: the folders, `docs/`, all settings in `utilities/Globals.cpp`, the
commands in `input/command.cpp`, and a list of every source file no inventory had named. Nothing was built or run. "Works" in
an inventory therefore only means that the code is wired in.

### 3.1 Found in addition to the inventories

- Lamps and displays of scenery models
- Textures drawn by a script
- Detail that follows the frame rate
- Reading textures
- Horns, whistle and calls to passengers
- Announcements in the train
- Cells with weather, time and date
- Control of the session
- Sounds of scenery and weather
- Window, full screen and frame limit
- Task and texts of a scenario
- Difficulty and realism

### 3.2 Where the inventories were wrong or disagreed

- **Event `message`:** it does nothing in the C++. `message_event::run_` is a TODO.
- **Extra monitors:** the Vulkan renderer does draw them (`AddViewport`). One inventory had left this open.
- **VR:** off by default, but the Windows release build has an option for it. It works only with OpenGL.
- **Track points:** SHP was to come first through them. No installed scenery has one; SHP works through the command
  `CabSignal`.
- **DLSS and FSR:** confirmed that no build workflow turns them on. The tree generator, said to be off by default, is built by
  the workflows.
- **Steam and signalling by meaning:** confirmed that nothing else in the C++ uses them.
- **Storms:** there is no lightning and no thunder in the C++.
- **Different decisions for one feature** (generated trees, blended rails, the FM receiver, weather, head tracking, physics of
  distant trains) were settled by whether installed content uses it and how much it costs.

### 3.3 What installed content uses

Counted in one installation with a build of 20 December 2026. Scenery files over 8 MB were not searched, so a zero for sceneries
is strong evidence and not a proof. The scenery Tomaszewo, which was not in it, has a catenary built from real parts.

| Used | Not found |
|---|---|
| `lights` in 1504 scenery files, `CabSignal` in 117 | nodes `road`, `junction`, `spawn`, `trackpoint`, `powerline`, `powerpole` |
| `make:` textures in 23, cells `__simulation.*` in 46 | section `weather`, `uneven`, `bufferstop1`, `cwr`, `blend` |
| heightmap terrain in 2 lines, 27 `.sbt` files | Lua scripts, `.wasm`, `.ng3d`, `.ktx2`, world packages |
| Python screens in 236 `.mmd` files, signs in 212 | Lua screens, `fmradio:`, `AtpSystems`, `Genset*` |
| shader `vat` in 20 materials, windscreen rain in 11 | PBR materials |
| 103 `.fiz` files with induction motors, 95 with series motors, 93 diesel | steam engines; the new `.fiz` files of SM31, ST43, SP32, SM41, ST44 |
| models of deer | models of wild boars, flying sparrows and ravens |

## 4. Features

### 4.1 Drawing: the core

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Main picture | The whole game drawn on a modern graphics interface: windows, scene, interface. | `rendering/vulkan14/vulkan14{renderer,frame,scene,passes}.cpp`, `rendering/common/scenewalk.cpp`, `shaders/vk14/common.glsl` | **Own**, P03. wgpu instead of Vulkan and OpenGL; the shared logic in `rendering/common` is the part worth porting. | `rsz-render` | done, works in the window |
| Drawing many objects quickly | More frames per second in dense stations and forests: hidden and tiny objects are skipped by the graphics card. | `rendering/common/{instancecull,scenewalkindirect}.cpp`, `rendering/vulkan14/vulkan14{cull,indirect}.cpp`, `shaders/vk14/instance_cull*.comp`, `docs/renderer-load-review.md` | **Own**, P03. Off by default there (`gfx.gpucull 0`), but its own review calls the processor cost of many objects the main limit. Our drawing is designed around it from the start. | `rsz-render` | done, works in the window |
| Smooth loading of models and textures | Fewer stutters: models and textures load ahead in the background and leave memory when far away. | `rendering/geometrystreamer.cpp`, `rendering/common/modelprefetch.cpp`, `rendering/vulkan14/vulkan14texture.cpp`, `model/TextModelsAhead.cpp` | **Own**, P03. There model streaming covers only `.ng3d` models, of which the installation has none. Ours covers all models. | `rsz-render` | done, works in the window |
| Classic materials | All existing models look right: normal maps, gloss, parallax, detail maps, reflections, glass, sunless cab parts, and the seasonal, weather and random textures of `.mat` files. | `model/{material,materialdata}.cpp`, `shaders/vk14/mat_*.frag`, `shaders/vk14/light_common.glsl` | **Take**, P05. (G1) About 1150 installed `.mat` files name one of these shaders. | `rsz-render` | done, works in the window |
| PBR materials | Authors can use textures from modern tools: base colour, normal, occlusion, roughness, metal, glow, varnish. | `shaders/vk14/mat_pbr*.glsl`, `shaders/vk14/mat_pbr*.frag` | **Take**, P05. (G1) Small and standard. No installed material uses it yet. | `rsz-render` | done, works in the window |
| Sun shadows | Shadows of the sun and moon in three ranges, up to about 250 m. | `rendering/common/{shadowfit,castersides}.cpp`, `rendering/vulkan14/vulkan14shadows.cpp`, `shaders/vk14/shadowmap.*` | **Take**, P06. (G1) Fitting the maps to what is seen (`gfx.shadow.sdsm`) is off by default there and can wait. | `rsz-render` | done, works in the window |
| Many lights at once | All lit headlights within 1 km and the lamps of stations, signals, coaches and cabs light their surroundings, up to 1023 lights. | `rendering/common/locallights.cpp`, `rendering/lightarray.cpp`, `rendering/vulkan14/vulkan14lamps.cpp`, `shaders/vk14/cluster_*.comp`, `docs/clustered-lighting.md` | **Take**, P21. (G1) On by default there. | `rsz-render` | done, works in the window |
| Light point options of models | An author sets radius, soft edges, casting of shadows, and a lamp that lights without a glare. | `model/Model3d.cpp` | **Take**, P21. The keys `Radius`, `ShadeSelf`, `CastShadows`, `SoftFalloff`, `LightOnly`. rsz-model has to be checked against them. | `rsz-model` | done, works in the window |
| Settings for the lamps of a scenery | Old lamp models that only glow light the ground, painted pools of light are hidden, lit stations are seen from afar. | `rendering/common/locallights.cpp`, `utilities/Globals.cpp` | **Take**, P21. Off by default there, because the values depend on the content (`gfx.lights.stars`, `.hideglow`, `.lamps.*`). RuSzyna ships a tested list instead of asking the player. | `rsz-render` | done, works in the window |
| Glare of signals and lamps | Signals and headlights glow from far away, fade when hidden, and do not blink behind a snowflake. | `rendering/common/glarefade.h`, `shaders/vk14/freespot.*`, `rendering/vulkan14/vulkan14scene.cpp` | **Take**, P21. (G1) A driver has to see signals from a distance. | `rsz-render` | done, works in the window |
| Cab screens shown as displays | Lit screens keep their colours and stay readable in any light. | `shaders/vk14/screen_display.glsl`, `rendering/common/exposure.cpp` | **Take**, P26. (G1) | `rsz-render` | done, works in the window |
| Lamps and displays of scenery models | Up to 8 lamps of a model are off, on, blinking, lit when it gets dark, off late at night, or lit in winter; boards show text. | `model/AnimModel.cpp` | **Take**, P04. 1504 scenery files use `lights`. The states are the enum `TLightState`. | `rsz-render`, `rsz-events` | done, works in the window |
| Textures drawn by a script | Station boards and signs whose texture is made by a program (`make:<script>?<parameters>`). | `model/{Texture,material}.cpp`, `vehicle/dynamic/destinations.cpp` | **Take**, P26. Named in 23 scenery files. Runs in the same separate process as the cab screens. | `rsz-render`, `rsz-script` | done, works in the window |
| Render scale | The 3D scene is drawn smaller than the window while the interface stays sharp. | `rendering/vulkan14/vulkan14frame.cpp`, `utilities/Globals.cpp` | **Take**, P03. (G1) Fixed at the start there (`gfx.buffer.percent`); ours changes while playing, which G2 needs. | `rsz-render` | done, works in the window |
| Detail that follows the frame rate | The draw range shrinks when the game is slower than the frame rate the player asked for, and grows back. | `rendering/vulkan14/vulkan14renderer.cpp` | **Take**, P03. `targetfps`, 0 (off) by default there. It leads to the dynamic resolution of G2. | `rsz-render` | done, works in the window |
| Player's torch | A light that shines where the player looks and casts shadows. | `rendering/common/{locallights,localshadows}.cpp`, `vehicle/Camera.cpp` | **Own**, P21. The light is ported, but it is held by the character (key `F`) and other players see it. | `rsz-walk`, `rsz-render` | done, works in the window (other players see it too) |
| Reading `.e3d`, `.t3d` and `.mat` | All existing models with their moving parts, clocks, digits, distance levels and skins. | `model/{Model3d,AnimModel,MdlMngr,material}.cpp` | **Take**, P03. Files in the installation are never rewritten, as `convertmodels` does. | `rsz-model` | done, works in the window |
| Reading textures | `.dds`, `.tga`, `.png`, `.jpg`, `.bmp` and `.tex` files ready for the graphics card. | `model/Texture.cpp` | **Take**, P03. | `rsz-texture` | done, works in the window |
| Model format EU07M (`.ng3d`) | A smaller and faster model format with bones and named parts. | `model/eu07m/*.cpp`, `docs/eu07m-format.md` | **Take**, P50. Reading only. Read there only with `modelformat ng3d`; the default is the old formats. | `rsz-model` | done, works in the window (only our own scenery has one) |
| Bones and animation clips | Models that bend and move smoothly, started by events. | `model/{skinning,clip}.cpp`, `rendering/common/skincache.cpp`, `shaders/vk14/skin.comp` | **Take**, P50. Our characters need the same thing, so one system serves both. | `rsz-render` | done, works in the window (only our own scenery has clips) |
| KTX2 textures | Another compressed texture format. | `model/ktx2.cpp` | **Later**, L12. The installation has no such file. | `rsz-texture` | done, not yet in the game (the game reads them, no file of the kind is installed) |

### 4.2 Drawing: clean picture and upscaling

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Anti-aliasing | Smooth edges, either by multisampling or by a method that uses past frames and keeps distant rails and wires from flickering. | `rendering/common/temporalaa.cpp`, `shaders/vk14/taa_resolve.glsl` | **Take**, P33. (G2) `msaax4` is the default there. Port the handling of thin far lines as well. | `rsz-render` | done, works in the window |
| Ambient occlusion | Corners, creases and the ground under objects are gently darker. | `rendering/vulkan14/vulkan14ao.cpp`, `shaders/vk14/gtao_{main,denoise}.comp` | **Take**, P33. (G2) | `rsz-render` | done, works in the window |
| Reflections on the screen | Shiny trains, water and glass reflect the scenery and the sky. | `rendering/common/screenreflections.cpp`, `shaders/vk14/ssr.glsl`, `shaders/vk14/envmap_prefilter.comp` | **Take**, P33. (G2) | `rsz-render` | done, works in the window |
| Exposure, bloom and white balance | The picture adapts to light and dark like an eye, and bright things glow. | `rendering/common/exposure.cpp`, `shaders/vk14/{tonemapping.glsl,exposure_histogram.comp,exposure_average.comp,postfx_bloom_down.frag}` | **Take**, P33. (G2) | `rsz-render` | done, works in the window |
| Motion blur and colour fringing | A slight blur of movement and the coloured edges of a lens. | `shaders/vk14/{postfx_motionblur,postfx_chromaticaberration}.frag`, `rendering/common/freecameramotion.cpp` | **Take**, P33. On by default there, off by default in RuSzyna. | `rsz-render` | done, works in the window |
| DLSS and DLAA | On NVIDIA RTX cards a smaller picture is enlarged cleanly, or only the edges are improved. | `rendering/vulkan14/vulkan14dlss.{h,cpp}`, `shaders/vk14/postfx_dlss_{exposure,motion}.frag` | **Take**, P34. (G3) Through `dlss_wgpu`. In C++ a build option which none of the build workflows turns on. | `rsz-render` | part done: written (feature `dlss`); never built with the SDK of NVIDIA and never run |
| FSR | The same gain on any graphics card. | `rendering/vulkan14/vulkan14fsr.{h,cpp}` | **Take**, P34. (G3) In C++ FSR 3.1, on Windows only, also a build option no workflow turns on. | `rsz-render` | done, works in the window |
| Contact shadows | Small shadows where things touch, such as knobs on the desk. | `shaders/vk14/light_common.glsl`, `rendering/vulkan14/vulkan14frame.cpp` | **Later**, L08. Off by default there. | `rsz-render` | done, works in the window |
| Ray-traced reflections | Shiny surfaces reflect things that are off the screen. | `rendering/vulkan14/vulkan14raytracing.cpp`, `shaders/vk14/rt_reflections.glsl` | **Later**, L08. (G5) Off by default, reflections only. The C++ has no ray-traced shadows or ambient light and no ray reconstruction, so G5 goes further. | `rsz-render`, `rsz-app` | done, works in the window (off by default; Vulkan and a card with ray queries only) |
| Frame generation and Reflex | Extra frames between the drawn ones on RTX 40 and 50 cards, and a shorter delay of the controls. | `rendering/vulkan14/vulkan14{dlss,swapchain}.cpp`, `shaders/vk14/postfx_fg_flip.frag` | **Later**, L14. (G6) `wgpu` gives no ready way to pace the shown frames. | `rsz-render`, `rsz-app` | done, works in the window (off by default; AMD's method, one frame between two; how even it looks was measured in a simulation only. A wait before the controls are read stands in for Reflex; NVIDIA's own frames are missing) |

### 4.3 Drawing: light, sky, weather and nature

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Sky, sun, moon and stars | Sky, sunset, twilight and night from a model of the atmosphere, moon phases, and real stars for the date and place. | `environment/{sun,moon,starcatalog,stars}.cpp`, `rendering/common/skylight.cpp`, `rendering/vulkan14/vulkan14sky.cpp`, `shaders/vk14/atmosphere_*` | **Take**, P06. (G1) The finer `gfx.atmosphere.spectral` is off by default and can wait. | `rsz-render` | done, works in the window |
| Volumetric clouds | Layers of clouds that move with the wind and cast shadows on the land. | `rendering/common/weatherstate.cpp`, `rendering/vulkan14/vulkan14weather.cpp`, `shaders/vk14/clouds_*` | **Take**, P35. (G1) With levels down to none for weak cards. | `rsz-render` | done, works in the window |
| Volumetric fog and shafts of light | Haze and ground fog, sun shafts, and visible beams of headlights. | `shaders/vk14/fog_{inject,integrate,horizon}.comp`, `shaders/vk14/fog_volume.glsl`, `rendering/vulkan14/vulkan14weather.cpp` | **Take**, P35. (G1) A simple fog comes first, with P06. | `rsz-render` | done, works in the window |
| Dark tunnels, bridges and roofs | A train is dark inside a tunnel and light outside it at the same moment, and no rain falls under a roof. | `rendering/common/skyocclusion.cpp`, `rendering/vulkan14/vulkan14skyocclusion.cpp`, `shaders/vk14/sky_occlusion.glsl` | **Take**, P43. The darkening by the flags of tracks is the stop-gap until then. | `rsz-render` | done, works in the window |
| Light bouncing in the cab | Lamps and sun light the cab indirectly, and the lit cab reflects in the windows at night. | `rendering/common/cabprobe.cpp`, `rendering/vulkan14/vulkan14cabprobe.cpp`, `shaders/vk14/cabprobe*` | **Take**, P43. On by default there. | `rsz-render` | done, works in the window |
| Shadows of lamps | Levers and seats throw shadows under the cab lamp; people and poles in headlights and under street lamps. | `rendering/common/localshadows.cpp`, `rendering/vulkan14/vulkan14shadows.cpp`, `shaders/vk14/shadowcube.vert` | **Take**, P43. On by default there, with levels. | `rsz-render` | done, works in the window |
| Rain and falling snow | Drops and flakes that slant with speed, show in headlights and stay out of tunnels. | `rendering/common/gpuparticles.cpp`, `rendering/precipitation.cpp`, `shaders/vk14/particles_precipitation.*` | **Take**, P36. (G4) | `rsz-render` | done, works in the window |
| Smoke and other particles | Smoke of engines and chimneys, lit by sun and lamps and blown by the wind; dust, sparks. | `rendering/particles.cpp`, `rendering/common/gpuparticles.cpp`, `rendering/vulkan14/vulkan14particles.cpp`, `vehicle/smoke.cpp`, `shaders/vk14/particles_smoke*` | **Take**, P36. (G4) Existing templates (`data/smokesource_*.txt`) work. | `rsz-render` | done, works in the window |
| Fireworks | On New Year's Eve rockets go up around midnight. | `world/fireworks.cpp` | **Take**. New there since 22 December 2026. | `rsz-app`, `rsz-render` | done, works in the window (can be switched off) |
| Arcs and sparks at the pantograph | A bluish flash that lights the surroundings, and falling sparks, when contact is lost. | `world/catenary_arcing.cpp`, `rendering/common/arcflicker.h`, `physics/weatherphysics.cpp` | **Take**, P36. Off by default there (`catenary.arcing`; the arcs of icy wires come with `physics.weather`). | `rsz-render` | done, works in the window |
| Water and snow on the windscreen | Drops land, run, are pushed by wind and wipers; snow piles up, melts and is wiped off. | `rendering/common/windscreenwater.cpp`, `rendering/vulkan14/vulkan14water.cpp`, `shaders/vk14/water_*.comp`, `shaders/vk14/mat_{rain,snow}_windscreen.frag` | **Take**, P37. (G4) The original needs glass with a wiper mask: 11 installed materials for rain, 5 for snow. Ours wets the windows of every cab with wipers. | `rsz-render` | done, works in the window |
| Heightmap terrain with painted layers | Ground from height tiles with up to 8 blended materials and holes. | `scene/{heightmapterrain,sceneterrain}.cpp`, `rendering/common/terrainmaterials.cpp`, `rendering/vulkan14/vulkan14terrain.cpp`, `shaders/vk14/mat_terrain.*` | **Take**, P44. Two installed lines use it (`l27`, `l204`). A walking player needs its height too. | `rsz-scenery`, `rsz-render`, `rsz-walk` | done, works in the window |
| Grass and crops | Blades of grass and wheat around the camera that sway in the wind and change with the season. | `rendering/common/{grassfield,fargrass}.cpp`, `rendering/vulkan14/vulkan14grass.cpp`, `shaders/vk14/grass_plant.glsl` | **Take**, P44. (G4) | `rsz-render` | done, works in the window |
| Lying snow and drifts | Snow lies, drifts, melts, buries sleepers and leaves the rails clean. | `environment/snowcover.cpp`, `rendering/common/snowdrifts.cpp`, `rendering/vulkan14/vulkan14snow.cpp`, `shaders/vk14/snow.glsl`, `shaders/vk14/snow_{drift,settle}.comp` | **Take**, P45. (G4) Off by default there (`gfx.snow`). The amount of snow is simulation and comes with P19. | `rsz-render`, `rsz-sim` | done, works in the window |
| Wet and icy surfaces | Roads and platforms are dark and shiny when wet, glassy when iced, dry under roofs. | `environment/railsurface.cpp`, `shaders/vk14/light_common.glsl` | **Take**, P45. (G4) Off by default there. No puddles were found; the plan wants them, so they are our own addition. | `rsz-render` | done, works in the window |
| Water of lakes and rivers | Moving ripples, reflections, visible depth and soft shores. | `shaders/vk14/water_surface.glsl`, `shaders/vk14/mat_water*.frag` | **Take**, P45. Off by default there. Works with the water materials there are. | `rsz-render` | done, works in the window |
| People and animals animated by textures | Moving people and animals at little cost, each at its own moment of the movement. | `shaders/vk14/mat_vat.{vert,frag}` | **Take**, P46. 20 installed materials use the shader `vat`. Our own characters use bones. | `rsz-render` | done, works in the window (no installed scenery has one) |
| Deer and wild boars | Now and then an animal stands on the line ahead and runs from the horn or the train. | `world/{deer,animals}.cpp` | **Take**, P46. The deer models are installed; those of the boars (`dzik_ryje` and others) are not. The host decides where they stand. | `rsz-sim` | done, works in the window |
| Sparrows and ravens | The horn flushes sparrows off the wires, and ravens cross the sky. | `world/{sparrows,ravens}.cpp` | **Take**, P46. Only a picture, each computer does its own. Their models (`wrobel_lot`, `kruk_lot`) are not in the installation looked at. | `rsz-render` | done, works in the window |
| Far terrain to the horizon | Hills beyond the normal draw range. | `scene/{farterrain,heightlayer}.cpp` | **Later**, L01. Off by default there, and it needs our own terrain cache (P41). | `rsz-render`, `rsz-scenery`, `rsz-app` | done, works in the window (off by default, as there) |
| Grass on old sceneries | Grass on sceneries of plain triangles, and old crossed pictures of grass turned into blades. | `scene/{grassground,grassgroundscene,grassclumps}.cpp` | **Later**, L01. Off by default there. Helps most sceneries, right after P44. | `rsz-render` | done, works in the window (the old crossed pictures become blades of the season) |
| Generated trees (TreeGenX) | 3D trees by species, height and season that move in the wind, also in place of old flat trees. | `world/trees/*.cpp`, `model/TreeGenXModels.cpp`, `shaders/vk14/{tree_sway.glsl,mat_leaves.frag}`, `docs/treegenx-performance.md` | **Later**, L01. No installed scenery names such trees, and replacing old ones is off by default. It adds 28 to 107 % to the frame time (measured there). Models go to our own cache. | `rsz-render`, `rsz-trees` | done, works in the window (grown bit for bit as there; models of trees too; in place of flat trees only when switched on) |
| Common wind gusts | One gust runs through grass and trees together. | `world/windgust.h`, `shaders/vk14/wind_gust.glsl` | **Later**, L01. Off by default there. | `rsz-render` | done, works in the window |
| Butterflies, flies and moths | Insects over the grass on warm days and around lamps on warm nights. | `rendering/common/{fieldinsects,moths}.cpp`, `shaders/vk14/insects.vert` | **Later**, L10. | `rsz-render` | done, works in the window |
| Insects on the windscreen | Insects splat on the glass and the wipers smear them. | `rendering/common/glassinsects.h`, `shaders/vk14/mat_bugs_windscreen.frag` | **Later**, L10. After P37, whose wiper memory it shares. 14 installed materials ask for it. | `rsz-render` | done, works in the window (by the pictures of the installation) |
| Snow cloud behind trains | A fast train lifts loose snow that shows in the headlights. | `vehicle/snowwake.cpp`, `rendering/common/snowwakefield.cpp`, `rendering/vulkan14/vulkan14snowwake.cpp` | **Later**, L10. Shows only with `gfx.snow` and `physics.snow`, both off by default there. | `rsz-render` | done, works in the window (puffs, and a haze in the fog) |

### 4.4 Tracks, roads and overhead line

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Tracks, curves and cant | Trains follow curves, gradients, cant, speed limits, tunnels and bridges; old roads use the same paths. | `world/{Track,Segment,TrkFoll}.cpp` | **Take**, P07. | `rsz-track` | done, works in the window |
| Switches, double slips and derailers | Switches move, show their position, and have a speed for each way and joints that are heard. | `world/{Track,switchfork,switchside}.cpp`, `world/{switchjoints,switchspeed}.h` | **Take**, P07. | `rsz-track` | done, works in the window |
| Turntables and traversers | A locomotive turns or moves with the table and reaches the tracks around it. | `world/Track.cpp` | **Take**, P07. Rare: 3 tracks of the type `turn` were found in the installed sceneries. | `rsz-track` | done, works in the window (only our own scenery has one) |
| Isolated circuits and areas | Track sections report whether they are occupied, for signals, crossings and scripts. | `world/Track.cpp`, `simulation/simulationstateserializer.cpp` | **Take**, P07. The host decides about them. | `rsz-track` | done, works in the window |
| Uneven track, joints and cab shake | Worn track rocks the cab, joints knock at their real place, the same for every player. | `world/TrackUneven.cpp`, `physics/jointjolt.cpp`, `vehicle/dynamic/visual.cpp`, `docs/track_uneven_doc.md` | **Take**, P30. | `rsz-track`, `rsz-vehicle` | done, works in the window (joints knock by the width of their gap, those of switches where they are drawn; not compared with a running original) |
| Overhead wires, supply and loss of voltage | Pantographs take power fed by substations, voltage drops with load, and a dead section stops the train. | `world/{Traction,TractionPower}.cpp` | **Take**, P15. The installed sceneries all use these wires. | `rsz-track` | done, works in the window |
| Buffer stops with real behaviour | A slow touch is held, a fast one bends, slides or destroys the stop. | `world/bufferstops.cpp`, `physics/{bufferstop,components/bufferstops}.cpp`, `vehicle/dynamic/bufferstop.cpp` | **Take**, P38. No installed track is marked `bufferstop1`, so the mode that knows stops by their models (`auto`) is the useful one. | `rsz-dynamics`, `rsz-vehicle` | done, works in the window |
| Track buckling in the heat | Welded track jumps sideways on hot days or when an event says so. | `world/TrackBuckle.cpp`, `world/Event.cpp` | **Later**, L11. Nothing happens until a scenery or the player asks for it. | `rsz-track` | done, works in the window |
| Check of the track geometry | An author learns of curves with too high a limit and of broken joints. | `world/TrackCheck.cpp` | **Own**, P39. In the add-on checker, before the drive, instead of a log after loading. | `rsz-check` | done, works in the window |
| Track-side points of protection | SHP magnets and ETCS balises at an exact place on the track, read by the cab as it passes. | `world/{TrackPoint,TrackPointDefinition,EtcsBalise}.cpp` | **Later**, L07. Tomaszewo has 554 `trackpoint` ETCS balises (`12_etcs.scm`). SHP also works through the command `CabSignal`. | `rsz-track`, `rsz-sim`, `rsz-app` | done, works in the window |
| Rails, sleepers and fastenings in 3D | Real rail profiles, crossings with frogs, single sleepers with fastenings near the camera. | `world/{RailLayer,RailCarve,RailCrossings,SleeperLayout,SleeperFastenings,TrackSleepers,Sweep}.cpp` | **Later**, L02. A walking player sees track from close up, so it is the first of the later looks. Part of the code only serves the editor. | `rsz-render`, `rsz-track` | done, works in the window (the joints open and close with the heat) |
| Blended rails and ballast | Two kinds of rails or ballast fade into each other. | `world/{TrackBlend,TrackBlendWeigh}.cpp`, `shaders/vk14/trackblend.glsl` | **Later**, L02. No installed scenery asks for it. rsz-scenery accepts the keywords at once. | `rsz-render` | done, works in the window |
| New catenary built from real parts | Sagging wires, droppers, cantilevers, poles, weights and disconnectors after the Polish catalogues. | `world/catenary_{scene,cantilever,tensioner,suspension,span,catalog,network,solver}.cpp` | **Later**, L05. Tomaszewo uses it: 11,697 suspensions, 1,041 portals, 915 anchors. The placing and conversion tools stay out. | `rsz-track`, `rsz-render` | done, works in the window (brackets, poles, portals and tensioning devices of the parts of the installation, moved by the temperature; without them, by a setting, all is drawn as plain shapes; earthings, arresters, disconnectors, middle anchors and insulators in the wires have shapes of our own; limiters of low voltage and earthing jumpers are missing, and no installed scenery has one) |
| Direct-current circuit of the new catenary | Feeders with breakers that trip and reclose, short circuits, energy given back by braking trains. | `world/catenary_{power,power_scene}.cpp` | **Later**, L05. Acts only on the new catenary. | `rsz-track` | done, works in the window (in Tomaszewo and a scenery of our own) |
| Look of wires and poles | Wires sway and grow thick with ice, poles gather dust and snow. | `world/catenary_dust.cpp`, `rendering/common/wireice.cpp`, `shaders/vk14/{traction.frag,wire_sway.glsl,dust.glsl}` | **Later**, L05. Most of it is off by default there. | `rsz-render`, `rsz-track` | done, works in the window (sway, ice, dust and snow, on the parts of the line too; dust and snow are off by default, `graphics.line_dust`) |
| Roads, junctions and roundabouts | Roads with lanes, kerbs, markings and right of way, drawn and driven from a short description. | `world/{Road,RoadBarrier,RoadRough}.cpp` | **Later**, L06. No installed scenery has a `road` or `junction` node; their roads are tracks of the type `road` and work with P07. | `rsz-track`, `rsz-render` | done, works in the window (with bays for buses; only our own scenery has them) |
| Power lines beside the railway | Poles and sagging wires as decoration. | `world/powerline_{catalog,model,pole,fit,line,span,node}.cpp`, `data/powerline_catalog.txt` | **Later**, L06. No installed scenery has them. They have no electric function. | `rsz-scenery`, `rsz-render` | done, works in the window (with lamps on the poles; only our own scenery has them) |

### 4.5 Vehicle physics

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Vehicle driven by its `.fiz` | Every vehicle drives with its own motors, relays, fuses, pumps, fans, low voltage and heat; wrong handling trips or damages equipment. | `physics/vehicle.h`, `physics/components/{traction,controllers,electrics,body,drive,setup,commands}.cpp`, `physics/components/lowvoltage.h` | **Take**, P09. The heart of the simulator. Compared step by step with the C++ (`tools/cpp-reference`). | `rsz-physics` | done, works in the window |
| Air brakes | Real train brakes: distributors, driver's valves, pipes that charge and leak, the G/P/R/Mg settings. | `physics/{brakes,oerlikonest,friction}.cpp`, `physics/components/pneumatics.cpp`, `physics/components/hosetrains.h` | **Take**, P08. | `rsz-brakes`, `rsz-physics` | done, works in the window |
| Spring, hand and holding brakes, releaser, alarm chain, sanding, slip brake | The driver holds a train, bleeds the brake, sands and stops slip, and passengers can stop the train. | `physics/components/pneumatics.cpp`, `vehicle/cab/brakecommands.cpp` | **Take**, P08. | `rsz-physics` | done, works in the window |
| Locomotives with resistor control and their protections | What drivers of the EU07, EP05, ET21, ET22, EP09, ET42 and SM42 know: pressure switch, hold coil lever, motor cut-out, relays. | `physics/components/{maincircuit,motordisconnector}.h`, `physics/components/controllers.cpp`, `vehicle/{enginestart,linebreaker}.cpp`, `vehicle/holdcoillever.h` | **Take**, P09. | `rsz-physics`, `rsz-cab` | done, works in the window |
| Induction drives, blended braking, speed control | Modern units hold a set speed or force, blend electric and air braking, and inverters can be cut out. | `physics/{consistbraking,components/traction,components/controllers}.cpp`, `physics/components/inductionmotor.h` | **Take**, P20. Needed for the Impuls, one of the first two vehicles. | `rsz-physics`, `rsz-cab` | done, works in the window |
| Diesel engines and transmissions | Mechanical, hydraulic and electric drives of diesel vehicles, start, cooling, fuel, turbo and heating. | `physics/components/diesel.cpp`, `physics/components/{dieselengine,devices,airsupply}.h` | **Take**, P29. | `rsz-physics` | done, works in the window |
| Dynamic brake of diesel-electrics | Diesel locomotives brake with their motors. | `physics/components/traction.cpp`, `physics/components/braking.h` | **Take**, P29. No installed `.fiz` has the key `EDBrake`; small once blended braking is there. | `rsz-physics` | done, works in the window |
| SM31 by its book | True load of the generator, governor, load regulator and running on three motors. | `physics/components/{dieselgovernor,dieselgenerator,dieselelectriccircuits}.cpp`, `docs/sm31-physics.md`, `docs/sm31_v1/411d.fiz` | **Take**, P47. Needs the `.fiz` of `docs/sm31_v1`, which is not in the installation. | `rsz-physics` | done, works in the window |
| ST44 by its book | Start by the generator, load taken off on overheating or slip, shutters and fan by hand. | `physics/components/st44/*`, `physics/components/selective.cpp`, `docs/st44-physics.md`, `docs/st44_v2/st44.fiz.inc` | **Take**, P47. Needs `docs/st44_v2` and new cab switches. | `rsz-physics` | done, works in the window |
| ST43 by its book | Real generator, field regulator, three motor groups and relays; notching up too fast trips them. | `physics/components/{st43,groupedmotors}/*`, `docs/st43-physics.md`, `docs/st43_v1/st43.fiz` | **Take**, P48. Needs `docs/st43_v1`. | `rsz-physics` | done, works in the window |
| SP32 by its manual | Alternator with rectifier, field shunting by voltage, train heating that loads the engine. | `physics/components/sp32/*`, `docs/sp32-physics.md`, `docs/sp32_v1/sp32.fiz` | **Take**, P48. Needs `docs/sp32_v1`. | `rsz-physics` | done, works in the window |
| SM41 by its books | Exciter with carbon-pile regulator, centrifugal governor, true field shunting. | `physics/components/sm41/*`, `docs/sm41-physics.md`, `docs/sm41_v1/sm41.fiz` | **Take**, P48. Needs `docs/sm41_v1`. | `rsz-physics` | done, works in the window |
| Adhesion of each wheelset | Axles slip one by one, so starts and sand feel right. | `physics/components/wheelsetadhesion.cpp` | **Take**, P48. Used where a `.fiz` says `AdhesionModel=Polach`; no installed one does. | `rsz-dynamics`, `rsz-physics` | done, works in the window |
| Weather acting on driving | Rain, frost, leaves and snow make rails slippery and brakes weak, wind pushes, icy wires break the current. | `physics/weatherphysics.{h,cpp}`, `environment/railsurface.cpp`, `vehicle/dynamic/weather.cpp`, `docs/weather-physics.md` | **Take**, P40. Off by default there and always off in network sessions. In RuSzyna the state of the rails comes from the host, so it works together. | `rsz-dynamics`, `rsz-sim` | done, works in the window |
| Doors, steps, folding doors and mirrors | Doors open by passengers, driver or conductor with permits, locks and signals. | `physics/components/doors.cpp`, `vehicle/doorwings.h`, `vehicle/mirrors.h`, `vehicle/cab/doorcommands.cpp` | **Take**, P17. | `rsz-physics`, `rsz-vehicle`, `rsz-cab` | done, works in the window |
| Pantographs and compressor | Pantographs rise with air, are chosen from the cab, lose contact at the end of the wire and can break. | `physics/components/pantographs.h`, `vehicle/cab/pantographcommands.cpp`, `vehicle/{pantographarms,pantographclip}.cpp` | **Take**, P15. | `rsz-physics`, `rsz-vehicle` | done, works in the window |
| Wipers one by one, electric or by air | Each wiper has its switch, and those driven by air stop without it. | `physics/components/wipers.cpp`, `vehicle/dynamic/animations.cpp` | **Take**, P17. 32 installed files have `WiperList`. The other vehicles have wipers in their models which stand still in the original: they are found by their shape and work here, with a key. Of 414 kinds of cabs 35 have wipers in their files, 354 are moved so, 11 have none in the model and get none, 14 have no window ahead. | `rsz-physics`, `rsz-cab`, `rsz-vehicle` | done, works in the window |
| Damage and repair | Flat wheels, broken pantographs, failed equipment and torn couplings have consequences and can be repaired. | `physics/components/body.cpp`, `vehicle/cab/equipmentcommands.cpp` | **Take**, P38. On a server the repair needs a right. | `rsz-physics` | done, works in the window |
| Hauling a dead locomotive | A locomotive is prepared to be hauled in a train, also by the scenery. | `vehicle/pulleemode.h`, `physics/components/cab.cpp` | **Take**, P10. | `rsz-physics` | done, works in the window |
| Ladder logic in vehicles | An author writes the relay logic of a vehicle as a ladder program. | `scripting/ladderlogic.cpp` | **Take**, P49. No installed vehicle has one. | `rsz-script`, `rsz-physics` | done, works in the window (no installed vehicle has one) |
| Dual-mode vehicles with a generator set | A vehicle switches between the wire and its own diesel generator. | `physics/components/devices.h`, `physics/components/electrics.cpp`, `vehicle/genset.cpp` | **Later**, L11. No installed vehicle has the keys `Genset*`. | `rsz-physics`, `rsz-cab` | done, works in the window |
| Detailed steam locomotive | Fire, boiler, superheater, valve gear, injectors and tender, after the Pt31. | `physics/steam/*`, `docs/steam_detailed.md` | **Later**, L09. Nothing in the C++ outside of `physics/steam` calls it, there are no cab controls, and no installed vehicle has a steam engine. RuSzyna can be the first to drive one. | `rsz-steam`, `rsz-physics`, `rsz-app` | done, works in the window (no installed vehicle has the figures for one) |

### 4.6 Vehicles in the world, coupling and accidents

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Vehicles on the track | A vehicle stands on its axles, knows its neighbours, and shows its body, interior, load and moving parts. | `vehicle/DynObj.h`, `vehicle/dynamic/{vehicletable,lifecycle,neighbours,consist,update,movement,visual}.cpp` | **Take**, P11. | `rsz-vehicle` | done, works in the window |
| Animations of vehicles | Wheels, rods, bogies, pantographs, doors and wipers move. | `vehicle/dynamic/{animations,mmd}.cpp` | **Take**, P11. | `rsz-vehicle` | done, works in the window (no installed vehicle has clips) |
| Couplers, hoses and cables | Vehicles are coupled step by step: hook, brake hose, main hose, control, high voltage, gangway, heating; the hoses are seen. | `physics/components/couplers.cpp`, `vehicle/dynamic/couplers.cpp`, `vehicle/cab/couplingcommands.cpp`, `vehicle/AirCoupler.cpp` | **Take**, P10. Also the coupling done on foot. | `rsz-physics`, `rsz-vehicle` | done, works in the window |
| Couplers with slack that can break | Long trains run in and out with jerks, and a coupling tears when driven badly. | `physics/couplerphysics.cpp`, `physics/components/couplers.cpp` | **Take**, P10. Off by default there (`couplerphysics`). A realism setting until it is tried well. | `rsz-dynamics`, `rsz-physics` | done, works in the window |
| Collisions that crush vehicle ends | A hard hit crushes ends, vehicles climb onto each other or leave the rails. | `physics/{collision,components/collisions}.cpp` | **Take**, P38. On by default there. Switchable on a server. | `rsz-dynamics`, `rsz-physics` | done, works in the window |
| Side collisions at switches | A train hits a vehicle that stands foul of a switch. | `world/Fouling.cpp`, `vehicle/flankcontact.cpp`, `vehicle/dynamic/flankzones.cpp` | **Take**, P38. Off for other players' trains on public servers. | `rsz-vehicle` | done, works in the window |
| Derailment and motion off the rails | Too much speed overturns the train, a switch thrown under it or a derailer derails it, and it slides on the ground until it stops. | `physics/derailment.cpp`, `vehicle/derailmotion.cpp`, `vehicle/dynamic/offtrack.cpp` | **Take**, P38. `physics.derailment.trustlimits` protects trains that keep the limit on badly drawn curves. | `rsz-dynamics`, `rsz-vehicle` | done, works in the window |
| Running through a switch | Trailing a switch set against the train is recorded, and above 60 km/h it derails. | `world/switchfork.cpp`, `vehicle/dynamic/offtrack.cpp` | **Take**, P38. Lasting damage is off by default there; keep it so. | `rsz-track`, `rsz-vehicle` | done, works in the window |
| Loads and passenger exchange | Trains take on and put off goods and passengers, which takes time and changes the mass. | `vehicle/dynamic/load.cpp`, `world/station.cpp` | **Take**, P25. The numbers are random there and do not know the station or the hour. First the same times, so that timetables fit; people who are seen boarding are our own work. | `rsz-vehicle`, `rsz-sim` | done, works in the window |
| Odometer kept between drives | The mileage of each vehicle goes on from session to session. | `vehicle/odometer.cpp` | **Take**, P39. Kept in the player's folder. | `rsz-vehicle` | done, works in the window |
| Driver figure facing the way of travel | The driver of a one-desk vehicle turns round with the direction. | `vehicle/driverfigure.h`, `vehicle/dynamic/mmd.cpp` | **Own**, P11. Real characters sit at the desk; the rule stays for models that carry their own figure. | `rsz-vehicle`, `rsz-walk` | done, works in the window |
| Road vehicles hit by trains | A car on a level crossing is thrown aside and wrecked, and the train loses some speed. | `vehicle/roadcontact.cpp`, `vehicle/dynamic/{roadcontacts,roadzones}.cpp`, `world/WayCrossing.cpp` | **Later**, L11. After road traffic (P42). Between cars at junctions it is off by default there. No victims are shown. | `rsz-vehicle` | done, works in the window (not compared with a running original) |
| Snow on the track | Deep snow slows the train. | `vehicle/dynamic/weather.cpp`, `world/Track.cpp` | **Take**, P40. `physics.snow`, off by default there. | `rsz-dynamics` | done, works in the window |

### 4.7 Cab

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Cab controls, gauges and lamps from the `.mmd` | Every lever, button, gauge and lamp works by mouse, key or desk and moves, clicks and lights as in the vehicle. | `vehicle/cab/{setup,update,train,commandtable,cabcommands,controllercommands,powercommands,auxiliarycommands}.cpp`, `vehicle/{Gauge,Button,cabdefinitions}.cpp`, `vehicle/Train.h` | **Take**, P13. About 460 commands. Port the rules and the data, not the one large class. | `rsz-cab` | done, works in the window |
| Finer cab controls | Windows stop half way, rotary switches turn past the end, scales are uneven, one control has several copies. | `vehicle/{universaldrag,gaugescale,gaugeduplicates,gaugepositions,mainctrlact}.h`, `vehicle/gaugewrap.cpp` | **Take**, P13. | `rsz-cab` | done, works in the window |
| Lights of vehicle, cab and compartments | Headlights, dimmed and high beams, end signals, presets, cab, desk and compartment lights. | `vehicle/cab/lightcommands.cpp`, `vehicle/dynamic/lights.cpp`, `vehicle/{lightsprogrammer,compartmentlightsswitch}.h` | **Take**, P17. | `rsz-cab`, `rsz-vehicle` | done, works in the window |
| Horns, whistle and calls to passengers | The driver sounds the low and the high horn or the whistle and gives the departure signal. | `vehicle/horn.cpp`, `vehicle/cab/signalcommands.cpp`, `vehicle/dynamic/sounds.cpp` | **Take**, P17. 176 installed `.mmd` files name a horn or a departure signal of their own. Animals react to the horn. | `rsz-cab`, `rsz-audio` | done, works in the window |
| Cab radio | The driver picks a channel, sets the volume, calls, tests or sends a radio-stop; the radio has a fuse. | `vehicle/cab/{signalcommands,equipmentcommands}.cpp`, `audio/sound.cpp` | **Take**, P17. Voices of players use the same channels. | `rsz-cab` | done, works in the window (channels, messages, radio-stop, lamp, voices of players) |
| Vigilance device, SHP and radio-stop | The driver acknowledges the alerter and the SHP magnet or the train brakes. | `physics/components/{securitysystem,atp}.cpp` | **Take**, P13. | `rsz-protection`, `rsz-physics` | done, works in the window |
| ETCS on board | Start of a mission, movement authority, braking curves, and a stop when its end is passed. | `physics/etcs/*`, `vehicle/cab/etcsstate.cpp` | **Take**, P17. Active on vehicles with `AtpSystems`, with DMI screen values, touch commands and cab sounds (including multiplayer). | `rsz-protection`, `rsz-cab`, `rsz-app` | done, works in the window |
| ETCS along the track | Balise groups and messages of the radio block centre. | `vehicle/{etcstrackside,etcsroute}.cpp`, `world/EtcsBalise.cpp`, `vehicle/dynamic/movement.cpp` | **Later**, L07. Balise models are drawn and hidden by memory cells, read by the antenna, and RBC updates run every 2 s. | `rsz-track`, `rsz-vehicle`, `rsz-sim`, `rsz-app` | done, works in the window |
| Python screens and destination signs | Displays, speed recorders and destination boards of modern vehicles show live data and answer to touch. | `scripting/PyInt.cpp`, `vehicle/cab/{screens,train}.cpp`, `vehicle/dynamic/destinations.cpp`, `utilities/dictionary.cpp`, `docs/python_var_doc.md` | **Take**, P26. 236 installed `.mmd` files name a screen and 212 a sign. A separate process without rights, as `crates/rsz-script/README.md` describes. | `rsz-script`, `rsz-cab` | done, works in the window |
| Lua and WebAssembly screens | Fast and safe screens and signs without Python, which may also send commands of the cab. | `scripting/{luaprogram,wasmprogram,scriptscreens,scriptscreenrules,scriptscreendrawing,scriptscreenkernels}.cpp`, `docs/script_screens_doc.md` | **Take**, P49. No installed vehicle has one. The same functions as there, so that an author writes a screen once. | `rsz-script`, `rsz-cab` | done, works in the window (WebAssembly only in tests) |
| FM receiver in the cab | A receiver plays internet stations, with noise between them and the sound of a cheap or a wooden set. | `audio/{fmradio,radiostream}.cpp` | **Later**, L12. No installed cab has `fmradio:`, and there is no `fmradio.txt`. The rights to the streams have to be considered. | `rsz-audio`, `rsz-cab` | done, works in the window (tried without a station that answers) |

### 4.8 Computer driver and crew

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| What lies ahead | The driver reads signals, speed limits, stops, the wire and obstacles along the route and brakes in time. | `vehicle/ai/{routescan,speedtable,speedpos,speed,obstacles}.cpp`, `vehicle/{brakingcurve,signalpassing}.cpp`, `vehicle/trackend.h` | **Take**, P22. | `rsz-ai` | done, works in the window |
| Driving every kind of vehicle | Starts, notches, brakes and stops with electric, diesel and multiple-unit trains, also uphill and without tripping relays. | `vehicle/ai/{controls,force,engine,situation}.cpp`, `vehicle/{uphillstart,brakecharge,brakereleaser,aiwire,aipower}.cpp`, `vehicle/{ainotching,lightenginebrake}.h` | **Take**, P23. The development version, not the older rules. | `rsz-ai` | done, works in the window |
| Orders and commands of a scenery | A scenery and a timetable give orders: speeds, shunting, coupling, changing ends, lights, radio channel, `SignalAreaEnd`. | `vehicle/ai/orders.cpp`, `vehicle/driverorders.h`, `world/Event.cpp` | **Take**, P25. | `rsz-ai` | done, works in the window |
| Shunting and work with wagons | Drivers couple, uncouple, push off wagons and bank a train. | `vehicle/ai/{orders,consist}.cpp`, `vehicle/handover.cpp` | **Take**, P25. The base of the shunter role. | `rsz-ai` | done, works in the window |
| Assistant and brake inspector | With a human driver, too, hoses are connected and the brakes of the wagons are set to G/P/R by the rules. | `vehicle/brakesetting.cpp`, `vehicle/ai/consist.cpp` | **Take**, P25. A player on foot can do it instead. | `rsz-ai` | done, works in the window |
| Crew put in or taken off | A scenario sends a driver to a standing locomotive or leaves a train secured (`Crew:`). | `vehicle/{crew,crewchange}.cpp` | **Take**, P25. | `rsz-ai`, `rsz-events` | done, works in the window |
| Service flags of a timetable | An author says that a train has no conductor, or keeps its steps in, and the driver serves it so. | `world/timetableflags.cpp`, `vehicle/timetableservice.cpp`, `vehicle/ai/doors.cpp` | **Take**, P25. | `rsz-ai`, `rsz-scenery` | done, works in the window |
| Announcements in the train | The speakers at the doors announce the next stop, the approaching one and the destination, by the timetable. | `vehicle/dynamic/destinations.cpp`, `vehicle/ai/{doors,situation,speedtable}.cpp`, `world/mtable.cpp` | **Take**, P25. About 150 installed `.mmd` files have announcements. Passengers on foot hear them. | `rsz-ai`, `rsz-audio` | done, works in the window |
| Autopilot | The player hands the train to the computer and takes it back without surprises. | `vehicle/ai/driver.cpp`, `vehicle/handover.cpp` | **Take**, P24. Also for a player who leaves the cab or drops out of a session. | `rsz-ai` | done, works in the window |
| Hints of the next step | A list of what to do now, ticked off as it is done: raise the pantograph, close the breaker, release the brake. | `application/driverhints.{h,cpp}`, `application/driverhints_def.h`, `vehicle/drivingaid.cpp` | **Own**, P24. The 109 hints and their checks are ported; they point at the control in the cab, and the lessons are built on them. | `rsz-ai`, `rsz-app` | done, works in the window |
| Lessons of a scenery | A drive is taught step by step, with what to do, what to look at and what went wrong. | `application/drivinglesson{,overlay}.cpp` | **Take**. New there since 22 December 2026 (#1456). | `rsz-ai`, `rsz-app` | done, works in the window (from `.lesson.json`; no installed scenery has one) |
| Drivers of road vehicles | Cars keep their distance, queue, and wait at a crossing when a train comes. | `vehicle/{carfollowing,crossingyield}.cpp`, `vehicle/ai/obstacles.cpp`, `physics/roadmotion.cpp`, `physics/components/roadsimple.cpp` | **Take**, P42. The light model of `physics.roadsimple` becomes the normal one; it does not depend on a camera. | `rsz-ai`, `rsz-dynamics` | done, works in the window |
| Traffic points and crossings | Cars appear and vanish at set points and stop at closed crossings. | `world/{RoadPoint,WayCrossing}.cpp`, `world/RoadOrder.h` | **Take**, P42. No installed scenery has a `spawn` node, so the closed crossings come first. | `rsz-sim`, `rsz-track` | done, works in the window |

### 4.9 Scenery and its logic

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Classic scenery files | Every scenery loads as today: tracks, models, trains, events, sounds, included templates with parameters. | `simulation/simulationstateserializer.cpp`, `scene/scenenode.cpp`, `utilities/parser.cpp` | **Take**, P04. The keywords of the development version (`weather`, `trackpoint`, `powerline`, `bufferstop`, `cwr`, `blend`, `barrier` and others) are to be accepted at once. | `rsz-text`, `rsz-scenery` | done, works in the window |
| Terrain files `.sbt`, `.txtf` and `.btf` | Sceneries whose ground is in a file of its own have their ground. | `scene/scene.cpp`, `simulation/includedsbt.cpp` | **Take**, P04. 27 `.sbt` and 20 others are installed. Read only. | `rsz-scenery` | done, works in the window |
| Events, memory cells and launchers | Signals, routes, sounds, animations, lights, voltage, textures, delays and conditions, started by a train, a key, a time or a distance. | `world/{Event,MemCell,EvLaunch,eventconditions}.cpp`, `world/{eventnames,whoismode}.h` | **Take**, P18. The order of the queue and the odd cases stay, since sceneries rely on them. | `rsz-events` | done, works in the window |
| New event types and animations | A disconnector, a buckled track, a named clip or channel of a model. | `world/Event.cpp` | **Take**, P18. The events themselves; what they move comes with P50, L05 and L11. | `rsz-events` | done, works in the window |
| Cells with weather, time and date | A scenery reads the weather, the hour and the date, and changes lamps or announcements by them. | `simulation/simulation.cpp`, `simulation/simulationenvironment.cpp` | **Take**, P18. `__simulation.weather`, `.time` and `.date` stand in 46 scenery files. | `rsz-events`, `rsz-sim` | done, works in the window |
| Reactions to accidents | A scenario answers a derailment, a run-through switch or a hit buffer stop. | `vehicle/dynamic/vehicletable.cpp`, `vehicle/dynamic/bufferstop.cpp`, `docs/behaviour-changes.md` | **Take**, P38. `__simulation.derailment`, `.runthrough`, `.bufferstop`. | `rsz-events` | done, works in the window |
| Signals as the sceneries make them | Signals show their aspects and drivers obey them, through memory cells. | `world/{MemCell,Event}.cpp`, `vehicle/ai/routescan.cpp` | **Take**, P22. It stays as the layer for old content when L03 comes. | `rsz-ai`, `rsz-events` | done, works in the window |
| Text timetables | Times, speeds, stops and the radio channel drive the computer, the panel and the screens. | `world/{mtable,timetablereader,timetablestart}.cpp` | **Take**, P16. | `rsz-scenery` | done, works in the window |
| Timetables of the SKSRJ generator | A `.json` timetable works without conversion and is shown as the printed card. | `world/{timetablejson,timetablecard}.cpp`, `application/timetablecardview.cpp`, `docs/sksrj-timetable.md` | **Take**, P16. The same file, a card in our own interface. | `rsz-scenery`, `rsz-app` | done, works in the window |
| Lua scripts in sceneries | Events, memory cells, occupancy, new trains and orders from Lua, in a sandbox. | `scripting/{lua,luasandbox}.cpp`, `docs/scenery-lua.md` | **Take**, P49. The switch that opens all libraries is not offered. No installed scenery has a script. | `rsz-script` | done, works in the window |
| Weather described in the scenery | Clouds, fog, wind, temperature, rain and snow, also from an airport report; events change them smoothly. | `environment/{weather,sky}.cpp`, `environment/psychrometry.h`, `docs/weather.md` | **Take**, P19. The old `atmo` and overcast keep working. The host decides about the weather. | `rsz-sim` | done, works in the window |
| Weather by climate, or a preset | A kind of day that fits the place and the month: fair, storm, blizzard, thaw. | `environment/{climate,climatestations}.cpp`, `tools/weather/imgw_normals.py` | **Take**, P19. The table names IMGW-PIB as its source; its terms have to be read first. | `rsz-sim` | done, works in the window |
| Live weather | The real weather at the place of the train, renewed every few minutes. | `environment/{liveweather,liveweatherreport,georeference}.cpp` | **Take**, P40. From Open-Meteo, which has to be named. The player is asked before the first connection. | `rsz-sim`, `rsz-app` | done, works in the window (at the place of the train, with its clock and date if wanted) |
| Date, time and seasons | The day and the hour give the textures, the height of the sun and the night sky; the clock can be set or run faster. | `simulation/{simulationtime,simulationenvironment}.cpp` | **Take**, P12. One clock, the host's. | `rsz-sim` | done, works in the window |
| World packages (`.eu07`) | Sceneries of future MaSzyna releases come as packages without text files. | `world/worldsource{,binary,prefab,patch}.cpp`, `docs/world-format-eu07.md` | **Take**, P50. Reading only. The 135 `.eu07` files of the installation are caches of the C++, not packages. | `rsz-scenery` | done, not yet in the game (the game reads them, none is installed) |
| Index of a scenario | A launcher lists the trains of a scenario whose files are packed. | `world/scenarioindex.cpp`, `launcher/scenery_scanner.cpp` | **Take**, P50. | `rsz-launcher-core` | done, works in the window |
| Settings a scenery may not change | A downloaded scenery cannot start programs or open ports through its config block. | `utilities/inionlysettings.{h,cpp}` | **Own**, P27. A short list of allowed keys instead of one of forbidden ones. | `rsz-scenery` | done, works in the window |
| Signalling by meaning (Ie-1) | A signal works out its aspect from the route and the next signal. | `signalling/{signalcell,signalnetwork,shunting,signallingsystem}.cpp`, `signalling/indication.h`, `signalling/systems/plie1.cpp`, `docs/signalling.md` | **Later**, L03. Nothing in the C++ outside `signalling/` and the tests uses it. For the dispatcher and shunter roles. | `rsz-sim` | done, works in the window (drivers heed them, routes are set on the map; no installed scenery describes its signals so) |
| Full Lua interface | All event types, launchers, model states and sounds from Lua. | `docs/scenery-lua.md` | **Later**, L03. Only a design there. Its rules (handles, simulation time, seeded random numbers) guide our interface now. | `rsz-script` | done, works in the window (see SCENERY-LUA.md; no installed scenery uses it) |
| Loading the logic by regions | Very long lines keep only the parts near trains in memory. | `simulation/{regionrelease,logicregions}.cpp` | **Later**, L15. Off by default there. Measure on line 107 first. | `rsz-sim`, `rsz-track`, `rsz-app` | done, works in the window (off by default, as there; a server can do it too) |
| Round planet | A scenery lies on a globe with the sun of its place. | `world/{worldgeometry,worldimport,worldtiles}.cpp` | **Later**, L15. Off by default there. The sun of the place needs no globe and comes with P06. | `rsz-scenery`, `rsz-app` | done, works in the window (off by default, as there; the simulation stays on the plane) |

### 4.10 Simulation, performance and records

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Fixed step with smooth drawing | A train drives the same at 30 and at 144 frames a second, and moves smoothly. | `simulation/{fixedstep,renderposes}.cpp`, `docs/vehicle-architecture.md` | **Take**, P12. Always on. | `rsz-sim` | done, works in the window |
| Cheaper physics for distant traffic | Sceneries with many trains run faster. | `vehicle/dynamic/vehicletable.cpp`, `vehicle/dynamic/parallelchecks.h`, `utilities/workerpool.cpp`, `docs/physics-country-scale.md` | **Own**, P41. All off by default there, and two of the levels depend on the camera, which its own document calls wrong. Ours depend on where any player is; trains run on several threads. | `rsz-sim`, `rsz-physics` | done, works in the window |
| Fast loading from a cache | The second start of a scenery is much shorter. | `world/{worldlogiccache,worldcache}.cpp`, `scene/{cachestamp,regionfile}.cpp` | **Own**, P41. The C++ cache belongs to one build of the program. Ours lies in our own folder, never in that of MaSzyna. Its check of the sources is worth copying. | `rsz-scenery` | done, works in the window |
| Streaming of the scenery | Large sceneries need less memory, and the ground ahead on the route is loaded in time. | `scene/{shapeblocks,shapespill,scenerychunks}.cpp`, `scene/routeprefetch.h`, `docs/world-streaming.md` | **Own**, P41. Off by default there. Ours loads around every player on a server. | `rsz-render`, `rsz-scenery` | done, works in the window |
| Saving and continuing a drive | The whole running simulation is saved and goes on later. | `simulation/simulationsnapshot*.cpp`, `physics/components/snapshot.cpp` | **Own**, P31. There it is saved by a key and loaded only from the command line. Our own format, the same that a joining player gets; the C++ is the list of what to save. | `rsz-sim`, `rsz-launcher-core` | done, works in the window (also after a small change of the scenery; guests can't save) |
| Session of several computers | Several people take part in the same scenario. | `network/{network,message,manager}.cpp`, `application/application.cpp` | **Own**, P32. There every computer simulates everything, without a list of players, roles or codes. | `rsz-net`, `rsz-sim`, `rsz-server` | done, works in the window (tried by two players, and with four games on one computer). A person can be the conductor of a train, which the original has not |
| Control of the session | Trains are put on the track, moved and taken away, objects placed, lamps set, and a radio-stop sent to all. | `simulation/simulation.cpp`, `input/command.cpp` | **Take**, P32. Commands such as `spawntrainset`, `consistteleport`, `insertmodel`, `globalradiostop`. Each needs a right. | `rsz-sim`, `rsz-net` | done, works in the window |
| Black box | The whole session is recorded: map, trains, controls, signals passed, derailments, what the computer would have done. | `simulation/blackboxrecorder.cpp`, `vehicle/{blackbox,blackboxfile}.cpp`, `docs/blackbox_doc.md` | **Take**, P39. The format stays readable by today's tools. The source of the driving score. | `rsz-sim` | done, works in the window |
| Physics log | A table of speed, forces, currents and pressures of each vehicle. | `utilities/physicslog.cpp`, `vehicle/ai/physicslog.cpp` | **Take**, P12. The same columns, for the comparison with the C++. | `rsz-sim` | done, works in the window |
| Test mode for scenarios | A scenario runs without a window, and says whether the train arrived, passed a signal at stop or derailed. | `simulation/{simulationtest,simulationtestrules}.cpp`, `tests/scenarios/README.md` | **Take**, P39. The same `test` section and case files. | `rsz-check`, `rsz-sim` | done, works in the window |

### 4.11 Sound

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Sounds of vehicles | Wheels, motors, brakes, relays and doors are heard from the right place. | `vehicle/dynamic/sounds.cpp`, `vehicle/cab/sounds.cpp`, `vehicle/dynamic/mmd.cpp` | **Take**, P14. | `rsz-vehicle`, `rsz-audio` | done, works in the window (nobody has listened yet) |
| Sounds of scenery and weather | Sounds stand in the scenery and are played by events; rain is heard in the cab; the player's file replaces default sounds. | `simulation/simulationsounds.cpp`, `vehicle/cab/sounds.cpp`, `audio/sound.cpp`, `application/application.cpp` | **Take**, P14. 361 installed `.mmd` files have a rain sound. The file is `data/sound_overrides.txt`. There is no lightning and no thunder in the C++: a storm is only cloud, rain and wind. | `rsz-audio`, `rsz-sim` | done, works in the window (nobody has listened yet) |
| Different sound inside and outside | A sound has a recording of its own for the closed cab. | `audio/soundvariants.cpp` | **Take**, P14. | `rsz-audio` | done, works in the window |
| Singing of the rails | The rails hiss before a train arrives. | `audio/{railsinging,railsingingmodel}.cpp`, `docs/rail-singing.md` | **Take**, P14. | `rsz-audio`, `rsz-track` | done, works in the window |
| Sound follows the headphones | Plugging in headphones does not silence the game. | `audio/outputfollow.h`, `audio/audiorenderer.cpp` | **Take**, P14. | `rsz-audio` | done, works in the window |
| Transcripts of radio and announcements | Subtitles of what is said. | `application/uitranscripts.cpp` | **Take**, P16. | `rsz-app` | done, works in the window |
| Headphone 3D sound and surround | HRTF for headphones and surround up to 7.1. | `audio/audiorenderer.cpp` | **Later**, L12. HRTF first. In the C++ it comes from OpenAL Soft. | `rsz-audio` | done, works in the window |

### 4.12 Interface and cameras

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Window, full screen and frame limit | The player picks the monitor, full screen or a window, vertical sync and a steady frame limit. | `application/application.cpp`, `utilities/framepacer.h` | **Take**, P02. | `rsz-app` | done, works in the window |
| Cab camera, free camera and zoom | Looking around and leaning in the cab and out of its window, free flight, ten saved places, zoom. | `vehicle/Camera.cpp`, `application/drivermode.cpp`, `input/movementaxis.h` | **Take**, P02. The free camera stays for photos; a server can switch it off. | `rsz-app` | done, works in the window |
| Views of the train | Orbit, front, rear and bogie, from above for shunting, beside a coupling, and from the trackside. | `vehicle/cameraviews.cpp`, `application/consistviews.cpp` | **Take**, P11. | `rsz-app` | done, works in the window |
| Screenshots | A picture with or without the interface, saved in the background. | `rendering/screenshot.cpp`, `application/application.cpp` | **Take**, P02. Into the player's folder. | `rsz-app` | done, works in the window |
| Pause, quitting and speed of time | A pause menu, a question before quitting, a pause when the window loses focus, faster time. | `application/{driveruilayer,uilayer,drivermode}.cpp` | **Take**, P02. In a session the pause belongs to the host. | `rsz-app` | done, works in the window |
| Loading screen | Name, progress, and a word on why this load takes longer. | `application/{scenarioloaderuilayer,scenarioloadermode}.cpp` | **Own**, P02. Our own pictures and texts. | `rsz-app` | done, works in the window |
| Driving aid | Speed, limits, grade, brakes, pressures, distance to the vehicle ahead and alarms in a small window. | `application/{driveruipanels,driveruilayer}.cpp`, `vehicle/drivingaid.cpp` | **Own**, P16. The same numbers in our own interface. | `rsz-app` | done, works in the window |
| Timetable window | The timetable with the current station, times, speeds, mass and length of the train. | `application/driveruipanels.cpp`, `world/mtable.cpp` | **Take**, P16. | `rsz-app` | done, works in the window |
| Task and texts of a scenario | The assignment of a scenario is shown to the player. | `application/driveruipanels.cpp`, `world/Event.cpp`, `simulation/simulationstateserializer.cpp` | **Take**, P16. In the C++ the event `message` is read and does nothing (`message_event::run_` is a TODO), so showing it is our own addition. | `rsz-app`, `rsz-events` | done, works in the window |
| Map with switches, signals and trains | The route ahead, the position of switches, occupied tracks and vehicles; switches and signals are worked from it. | `widgets/{map,map_objects}.cpp` | **Take**, P28. The base of the dispatcher role. The clicks go through the roles. | `rsz-app`, `rsz-net` | done, works in the window |
| List of stations | A station is found by name, with its platforms. | `simulation/scenerystations.cpp`, `world/stationnames.cpp` | **Take**, P28. Also for the place where a walker starts. | `rsz-sim`, `rsz-app` | done, works in the window |
| Time and weather panel | Time, date and weather are set during the drive. | `widgets/{time,weatherpanel}.cpp` | **Take**, P19. In a session the host decides. | `rsz-app` | done, works in the window |
| Switching to another train and event keys | The player takes over a vehicle nearby and starts events of the scenario with a key. | `application/drivermode.cpp`, `world/EvLaunch.cpp` | **Take**, P24. Taking over needs consent in a session. | `rsz-app`, `rsz-net` | done, works in the window |
| Settings during the game | Graphics and sound change without a restart. | `application/driveruipanels.cpp`, `utilities/Globals.cpp` | **Own**, P27. A real settings screen with presets and a search instead of a debug window. | `rsz-app`, `rsz-launcher-core` | done, works in the window |
| Difficulty and realism | The player chooses whether engines need the wire, how slippery rails are, and whether couplings and vehicles break. | `utilities/Globals.cpp` | **Take**, P27. `livetraction`, `enabletraction`, `friction`, `couplerphysics`, `crashdamage`. A named preset in place of single keys; the host chooses. | `rsz-sim`, `rsz-app` | done, works in the window |
| Size of the interface and sharp text | The interface is scaled and its texts stay sharp. | `application/{uilayer,uifonts}.cpp` | **Own**, P27. Panels on a second screen come with L04. | `rsz-app` | done, works in the window |
| Languages | The interface in the player's language, names of cab controls included. | `utilities/translation.cpp`, `application/uifonts.cpp` | **Own**, P27. Our own keys, Polish and English complete. | `rsz-app`, `rsz-input` | done, works in the window |
| Map tools of an instructor | Obstacles on the track, end signals and commands to a train. | `widgets/{map,popup}.cpp` | **Later**, L03. `obstaclebank.txt` is in neither the repository nor the installation. | `rsz-app`, `rsz-net` | done, works in the window |
| Vehicle list and vehicle panel | State of any train, with buttons for a stop, repair, refilling and a broken brake pipe. | `widgets/{vehiclelist,vehicleparams}.cpp` | **Later**, L03. For the instructor and the owner of a server. | `rsz-app` | done, works in the window |
| Training report | A report of a session for a school. | `widgets/trainingcard.cpp` | **Own**, P39. There a form with fixed Polish texts that asks for a date of birth and needs `report_template.html`, which is in neither place. Ours is an export of the driving log without personal data. | `rsz-launcher-core` | done, works in the window |
| Weather physics panel | How weather acts on the train, for tuning. | `widgets/weatherphysics.cpp` | **Later**, L13. | `rsz-panels`, `rsz-app` | done, works in the window (a page of the debug window) |
| Debug panels | Detailed state of vehicle, driver, brakes, couplers, power, events. | `application/driveruipanels.cpp` | **Later**, L13. Authors of vehicles and sceneries live by it. Without the pages of OpenGL. | `rsz-panels`, `rsz-app` | done, works in the window (Ctrl+Shift+F12) |
| Frame times and performance | How long each part of a frame takes. | `widgets/perfgraphs.cpp`, `rendering/vulkan14/vulkan14debug.cpp` | **Own**, P03. A small display of our own renderer's times. | `rsz-app` | done, works in the window (numbers on the screen, graphs in the debug window) |
| Extra monitors and screens in windows | Side windows on other monitors, cab screens and panels in windows of their own. | `rendering/vulkan14/vulkan14renderer.cpp`, `scripting/pythonscreenviewer.cpp`, `utilities/Globals.cpp` | **Later**, L04. For builders of real cabs. The Vulkan renderer draws extra viewports (`AddViewport`). P03 allows several views from the start. | `rsz-render`, `rsz-app`, `rsz-launcher-core` | done, works in the window (views on other monitors, cab screens and six panels in windows of their own; off by default, never tried with a second monitor) |
| VR headsets | The cab in a headset, with controllers that press its controls. | `vr/openvr_imp.cpp`, `openvrconfig/*`, `rendering/opengl46/opengl46renderer.cpp` | **Later**, L04. OpenXR instead of OpenVR. There only with OpenGL and `WITH_OPENVR`, off by default and an option of the Windows release build. Its table of controller buttons is worth reading. | `rsz-render`, `rsz-input`, `rsz-xr`, `rsz-app` | part done: OpenXR, both eyes, controllers that press the cab, the interface in the room (`rsz-xr`, off by default); tried with a stand-in only, never with a headset |
| Status in Discord | Friends see the scenery, the vehicle and the speed. | `application/application.cpp` | **Later**, L12. Our own application, with pictures of the vehicles, the time, and friends who come from there. Two switches in the settings. | `rsz-discord`, `rsz-app` | done, works in the window |

### 4.13 Keys, mouse and desks

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Keyboard | All commands on keys the player can change, with the detent at lap of the Knorr brake. | `input/{keyboardinput,driverkeyboardinput,command}.cpp`, `input/knorrbrakedetent.h` | **Take**, P13. | `rsz-input` | done, works in the window |
| Mouse on the cab controls | Controls are clicked, held, dragged and scrolled, with a tooltip. | `input/drivermouseinput.cpp`, `input/scrollstep.h` | **Take**, P13. | `rsz-input`, `rsz-app` | done, works in the window |
| Gamepad and joystick | Trains driven with a pad, with one's own bindings. | `input/gamepadinput.cpp` | **Take**, P52. | `rsz-input` | done, works in the window (no real one tried) |
| Home-built desks on a serial port | A desk drives the train and shows pressures, currents, speed and lamps. | `utilities/uart.cpp` | **Take**, P52. Not yet tried with a real desk. | `rsz-input` | done, works in the window (no real one tried) |
| Key mapper | Keys are changed by pressing the new one. | `launcher/keymapper.cpp`, `input/commanddescriptions.cpp` | **Own**, P27. | `rsz-launcher-core` | done, works in the window |
| Layout for keyboards without a number pad | Throttle and brakes on a laptop. | `data/eu07_input-keyboard-macbook.ini` | **Own**, P52. Offered as a named layout at the first start, for any laptop, made by us. | `rsz-input` | done, works in the window |
| Shortcuts do not switch the Windows language | `Ctrl+Shift` in a shortcut leaves the keyboard language alone. | `input/languageguard.cpp`, `application/application.cpp` | **Take**, P52. | `rsz-app` | done, works in the window (not tried in a real window) |
| Motion platforms | Speed, accelerations and tilt go to a moving seat by UDP or TCP. | `utilities/motiontelemetry.cpp` | **Take**, P52. The same packet. | `rsz-app` | done, works in the window (no real one tried) |
| Head tracking | Moving the head moves the view. | `utilities/headtrack.cpp` | **Take**, P52. Also the UDP output of OpenTrack, without a virtual joystick. | `rsz-input` | done, works in the window (no real one tried) |
| Interface for other programs | A dispatcher program or a tool reads the state and sends commands. | `input/{messaging,zmq_input}.cpp` | **Own**, P52. One documented local interface in place of Windows messages (`multiplayer`) and ZeroMQ (`WITH_ZMQ`, off by default). | `rsz-server`, `rsz-input` | done, works in the window |
| PoKeys55 desks | Gauges, lamps and brake handles on a PoKeys55 card. | `Console/{PoKeys55,Console}.cpp` | **Later**, L12. Needs somebody with the device. | `rsz-input` | done, not yet in the game (never tried with a card) |

### 4.14 Launcher, start and support

| Feature | What it gives | C++ files | Decision | Crate | Status |
|---|---|---|---|---|---|
| Choosing a scenario and putting a train together | Scenarios with descriptions and pictures; vehicles, liveries, loads and couplings. | `launcher/{scenery_list,scenery_scanner,vehicle_picker,textures_scanner,launcheruilayer}.cpp` | **Own**, P01. The launcher of section 3 of the plan. | `rsz-launcher-core` | done, works in the window |
| Import of `eu07.ini` | A player from MaSzyna keeps volumes, view, mouse and other choices. | `utilities/Globals.cpp` | **Take**, P27. The keys that have a counterpart. | `rsz-launcher-core`, `rsz-input` | done, works in the window |
| Start from the command line | A shortcut or a starter opens a given scenery and vehicle. | `application/application.cpp`, `EU07.cpp` | **Take**, P02. `-s`, `-v`, `-seed`, `-ini`. | `rsz-app` | done, works in the window |
| Log | One log or one for each run, filtered, also seen in the game. | `utilities/{Logs,logfiles,logqueue}.cpp` | **Take**, P02. | `rsz-app` | done, works in the window |
| Report on the hardware | The log names processor, memory and graphics card and warns of the weak card of a laptop. | `utilities/{hardwareinfo,hardwareprobe}.cpp` | **Take**, P51. | `rsz-launcher-core` | done, works in the window |
| Crash reports and safe mode | After a crash a report without personal data, sent only with consent; after a failed start a safe mode. | `utilities/{crashdump,crashreporter,sessionstate}.cpp`, `utilities/dumpscrub.h`, `docs/crash-triage.md` | **Own**, P51. A ready Rust library for the dumps; the marker of a failed start, the scrubbing and the rule of consent are taken over. | `rsz-launcher-core` | done, works in the window |
| Check before the start | A program says in words why the game cannot start. | `starter/eu07_starter.cpp`, `utilities/cpu_preflight.cpp` | **Own**, P51. The launcher checks the graphics driver. | `rsz-launcher-core` | done, works in the window |
| Protection from driver crashes | An effect during whose preparation the driver crashed is left out next time. | `rendering/common/drivercrashguard.cpp` | **Take**, P51. | `rsz-render`, `rsz-launcher-core` | done, works in the window (never tried with a real crash) |
| List of bad graphics drivers | Known bad cards and drivers get a warning instead of a crash. | `utilities/gpupolicy.cpp`, `tools/crash/gpupolicy.py` | **Later**, L13. There is only an example of the list, and without a list nothing happens. | `rsz-launcher-core` | done, works in the window |
| Diagnostic channel | A tool takes pictures, clicks and reads the log of a running game. | `application/{diagnosticserver,diagnosticchannel,scriptedinput}.cpp`, `tools/mcp/maszyna_mcp.py`, `docs/diagnostics.md` | **Later**, L13. Only in our test builds, as there. | `rsz-app` | done, works in the window (builds with the feature `diagnostics` only, as there) |
| macOS | The game on Apple computers. | `application/macoswindow.mm`, `tools/macos/install_gog.py`, `rendering/vulkan14/vulkan14metalfx.mm`, `docs/macos.md` | **Later**, L12. `wgpu` runs on Metal, so what remains is packaging, signing and testing. The scaler and the frame interpolation of MetalFX are there, off unless chosen. | `rsz-app`, `rsz-render` | part done: runs on a Mac mini with an M4: the picture, the window, the output for sound, the package, finding the game of GOG and CrossOver; what is open is in [MACOS.md](MACOS.md) |

## 5. Skipped

| Feature | What it is | C++ files | Reason |
|---|---|---|---|
| OpenGL renderer | A second renderer with nearly the same picture. | `rendering/opengl46/*`, `gl/*`, `shaders/ogl46/*` | `wgpu` covers older cards in its own way. What only it has (VR, previews, panels in windows) is made on our renderer. |
| Scenery editor | Tracks, catenary, terrain, roads and vehicles edited in the game, layers, saving, georeference, its tutorial and translation. | `editor/*`, `application/editormode*.cpp`, `scene/scenelayers.cpp`, `scene/scenelayerssave.cpp`, `scene/placedblocks.cpp`, `world/worldsourceeditor.cpp`, `lang/editor_pl.po` | Section 2 of the plan: sceneries are still made in MaSzyna. RuSzyna reads what the editor writes and passes over its marks in comments. |
| Wizard for new sceneries and list of editor keys | A guided start of a new scenery on a map of Poland. | `launcher/{scenery_wizard,editor_shortcuts_panel}.cpp` | Only prepares work in the editor. |
| Tools that change models | Editing lights and parts of models, writing text models. | `model/{t3dedit,t3dwriter,e3dtext,t3dusers,partposes}.cpp` | They serve the editor. Generated trees are kept in our own cache format. |
| Viewer and editor of world packages | Opening, checking and editing `.eu07` packages. | `tools/package/*.cpp` | Part of making sceneries. RuSzyna reads and checks them (P50). |
| Program that writes generated trees | Trees as model files for authors. | `tools/treegen/treegen.cpp` | A tool for authors, which the build workflows of MaSzyna already produce. Its files work in RuSzyna as any model. |
| Cache compiler, converters and memory report | Caches for a release, conversion of models and terrain, figures about memory. | `simulation/memoryreport.cpp`, `utilities/memorystats.cpp`, `application/export_{btf,e3d}_standalone.cpp` | Tied to the caches and the memory of the C++. Ready profilers exist for Rust. |
| Lamps on the printer port and the keyboard | Lamps of a desk by the LPT port or the LEDs of the keyboard. | `Console/{LPT,Console}.cpp` | Needs direct access to the hardware on Windows and a port new computers lack. Serial desks cover the need. |
| Picture of an outside camera | A window with a real camera, for training rooms. | `widgets/cameraview_extcam.cpp`, `extras/piped_proc.cpp` | It starts any program named in the settings, and OBS does the same. |
| Program after quitting, text before a scenery | `execonexit` and `prepend_scn`. | `application/application.cpp`, `simulation/simulationstateserializer.cpp` | The first starts any program. The launcher knows when the game ends and passes its choices properly. |
| Scripts of the developers | Building, release gates, test folders, renaming, self-tests of the editor. | `tools/agent/*`, `tools/testgame/*`, `tools/rename/*`, `tools/editor/*`, `tools/signalling/*` | Tied to the C++ build and the editor. `xtask` is ours. |

## 6. Order of work

A package is meant for one developer. **It can start as soon as the packages it depends on are done**; among those ready, take
the one with the lowest number, since they are sorted by value for the cost. P01, P02, P07 and P08 depend on nothing and can
start at once, side by side. P09, P11 and P13 look like the largest and may need to be handed over in pieces.

How this fits the versions of the plan:

- **0.1 Launcher:** P01, together with `rsz-addon`.
- **0.2 Walk:** P02, P03, P04, P05, P06 and P07, together with `rsz-walk` and `rsz-net`.
- **0.3 First drive:** P08 to P13, P14, P15, P16, P17 and P20. **The hints of P24 come from what the computer driver would do**, so
  a full assistant in 0.3 also needs P18, P22 and P23. Otherwise 0.3 has to do with fixed lessons for its two vehicles.
- **0.4 Together:** P31 and P32.
- **0.5 Traffic:** P18, P22 to P26, P28 and P39.

A package is finished when:

1. the cases of the C++ tests that belong to it (`tests/unit/test_*.cpp`) are ported and pass, and physics agree with
   `tools/cpp-reference`;
2. for graphics, screenshots of the same places and the frame times of both games have been compared;
3. everything that players must agree on is decided by the host. The C++ turns its weather model off in a network session because
   each computer would work out its own; ours must not need that;
4. the `README.md` of the crate and the status in this file are up to date.

### 6.1 Take and Own

| No. | Package | Contents | Crates | Depends on | C++ to read |
|---|---|---|---|---|---|
| P01 | **Launcher: scenarios and trains** | Choosing a scenario and putting a train together | `rsz-launcher-core` | nothing | `launcher/{scenery_list,scenery_scanner,vehicle_picker,textures_scanner}.cpp` |
| P02 | **Window, loop and cameras** | Window, full screen and frame limit; Cab camera, free camera and zoom; Screenshots; Pause, quitting and speed of time; Loading screen; Start from the command line; Log | `rsz-app` | nothing | `application/application.cpp`, `application/drivermode.cpp`, `vehicle/Camera.cpp`, `utilities/framepacer.h` |
| P03 | **Frame, models and textures (G1)** | Main picture; Drawing many objects quickly; Smooth loading of models and textures; Render scale; Detail that follows the frame rate; Reading `.e3d`, `.t3d` and `.mat`; Reading textures; Frame times and performance | `rsz-render` | P02 | `rendering/common/scenewalk.cpp`, `rendering/common/instancecull.cpp`, `rendering/vulkan14/vulkan14frame.cpp`, `docs/renderer-load-review.md` |
| P04 | **Loading a scenery** | Lamps and displays of scenery models; Classic scenery files; Terrain files `.sbt`, `.txtf` and `.btf` | `rsz-scenery`, `rsz-render` | P03 | `simulation/simulationstateserializer.cpp`, `scene/scene.cpp`, `model/AnimModel.cpp` |
| P05 | **Materials (G1)** | Classic materials; PBR materials | `rsz-render` | P03 | `model/material.cpp`, `shaders/vk14/light_common.glsl`, `shaders/vk14/mat_*.frag` |
| P06 | **Sun, sky and sun shadows (G1)** | Sun shadows; Sky, sun, moon and stars | `rsz-render` | P03 | `environment/sun.cpp`, `rendering/common/skylight.cpp`, `rendering/common/shadowfit.cpp`, `shaders/vk14/atmosphere_*` |
| P07 | **Tracks and switches** | Tracks, curves and cant; Switches, double slips and derailers; Turntables and traversers; Isolated circuits and areas | `rsz-track` | nothing | `world/Track.cpp`, `world/Segment.cpp`, `world/TrkFoll.cpp`, `world/switchfork.cpp`, `tests/unit/test_switches.cpp` |
| P08 | **Air and brakes of a vehicle** | Air brakes; Spring, hand and holding brakes, releaser, alarm chain, sanding, slip brake | `rsz-physics`, `rsz-brakes` | nothing | `physics/components/pneumatics.cpp`, `physics/components/hosetrains.h`, `tests/unit/test_brake_pipe.cpp`, `tests/unit/test_brake_cycle.cpp` |
| P09 | **Electric locomotive with resistors** | Vehicle driven by its `.fiz`; Locomotives with resistor control and their protections | `rsz-physics` | P08 | `docs/vehicle-architecture.md`, `physics/vehicle.h`, `physics/components/{traction,controllers,electrics,body,commands}.cpp`, `tests/unit/test_controllers_characterisation.cpp` |
| P10 | **Couplers and trains** | Hauling a dead locomotive; Couplers, hoses and cables; Couplers with slack that can break | `rsz-physics`, `rsz-dynamics` | P08 | `physics/components/couplers.cpp`, `physics/couplerphysics.cpp`, `vehicle/dynamic/couplers.cpp`, `tests/unit/test_couplers.cpp` |
| P11 | **Vehicles in the world** | Vehicles on the track; Animations of vehicles; Driver figure facing the way of travel; Views of the train | `rsz-vehicle`, `rsz-app` | P05, P07, P09, P10 | `vehicle/DynObj.h`, `vehicle/dynamic/{vehicletable,update,movement,neighbours,animations,mmd}.cpp`, `vehicle/cameraviews.cpp` |
| P12 | **Simulation: step, clock, physics log** | Date, time and seasons; Fixed step with smooth drawing; Physics log | `rsz-sim` | P11 | `simulation/{fixedstep,renderposes,simulationtime}.cpp`, `application/drivermode.cpp`, `utilities/physicslog.cpp`, `tests/unit/test_fixed_step.cpp` |
| P13 | **Cab: controls and gauges** | Cab controls, gauges and lamps from the `.mmd`; Finer cab controls; Vigilance device, SHP and radio-stop; Keyboard; Mouse on the cab controls | `rsz-cab`, `rsz-app` | P11, P12 | `vehicle/cab/{setup,update,commandtable}.cpp`, `vehicle/Gauge.cpp`, `vehicle/Button.cpp`, `tests/unit/test_cab.cpp` |
| P14 | **Sounds of vehicles and scenery** | Sounds of vehicles; Sounds of scenery and weather; Different sound inside and outside; Singing of the rails; Sound follows the headphones | `rsz-vehicle`, `rsz-sim`, `rsz-audio` | P11 | `vehicle/dynamic/sounds.cpp`, `vehicle/cab/sounds.cpp`, `vehicle/dynamic/mmd.cpp` |
| P15 | **Overhead wire, pantographs and compressor** | Overhead wires, supply and loss of voltage; Pantographs and compressor | `rsz-track`, `rsz-physics`, `rsz-vehicle` | P11 | `world/Traction.cpp`, `world/TractionPower.cpp`, `physics/components/pantographs.h`, `tests/unit/test_traction.cpp` |
| P16 | **Driving aid and timetable** | Text timetables; Timetables of the SKSRJ generator; Transcripts of radio and announcements; Driving aid; Timetable window; Task and texts of a scenario | `rsz-app`, `rsz-scenery` | P13 | `application/driveruipanels.cpp`, `world/mtable.cpp`, `world/timetablejson.cpp`, `docs/sksrj-timetable.md` |
| P17 | **Cab: lights, doors, horns, wipers, radio** | Doors, steps, folding doors and mirrors; Wipers one by one, electric or by air; Lights of vehicle, cab and compartments; Horns, whistle and calls to passengers; Cab radio; ETCS on board | `rsz-cab`, `rsz-physics` | P13 | `vehicle/cab/{lightcommands,doorcommands,signalcommands,equipmentcommands}.cpp`, `physics/components/doors.cpp`, `physics/components/wipers.cpp` |
| P18 | **Events and memory cells** | Events, memory cells and launchers; New event types and animations; Cells with weather, time and date | `rsz-events` | P04, P07, P12 | `world/Event.cpp`, `world/MemCell.cpp`, `world/EvLaunch.cpp`, `tests/unit/test_event_conditions.cpp`, `tests/unit/test_isolated_events.cpp` |
| P19 | **Weather model and its panel** | Weather described in the scenery; Weather by climate, or a preset; Time and weather panel | `rsz-sim`, `rsz-app` | P12 | `docs/weather.md`, `environment/weather.cpp`, `environment/climate.cpp`, `widgets/weatherpanel.cpp` |
| P20 | **Induction drives and blended braking** | Induction drives, blended braking, speed control | `rsz-physics` | P09, P10 | `physics/components/controllers.cpp`, `physics/components/inductionmotor.h`, `physics/consistbraking.cpp`, `tests/unit/test_elf_controller.cpp` |
| P21 | **Lamps and signals at night (G1)** | Many lights at once; Light point options of models; Settings for the lamps of a scenery; Glare of signals and lamps; Player's torch | `rsz-render`, `rsz-model` | P05, P06 | `docs/clustered-lighting.md`, `rendering/common/locallights.cpp`, `shaders/vk14/cluster_cull.comp` |
| P22 | **Computer driver: what lies ahead** | What lies ahead; Signals as the sceneries make them | `rsz-ai` | P11, P18 | `vehicle/ai/{routescan,speedtable,speedpos}.cpp`, `vehicle/brakingcurve.cpp`, `tests/unit/test_braking_curve.cpp` |
| P23 | **Computer driver: driving** | Driving every kind of vehicle | `rsz-ai` | P22 | `vehicle/ai/{controls,force,situation}.cpp`, `vehicle/ainotching.h`, `tests/unit/test_ai_notching.cpp` |
| P24 | **Hints and autopilot** | Autopilot; Hints of the next step; Switching to another train and event keys | `rsz-ai`, `rsz-app` | P16, P23 | `application/driverhints.cpp`, `application/driverhints_def.h`, `vehicle/handover.cpp` |
| P25 | **Computer driver: orders, shunting, crew** | Loads and passenger exchange; Orders and commands of a scenery; Shunting and work with wagons; Assistant and brake inspector; Crew put in or taken off; Service flags of a timetable; Announcements in the train | `rsz-ai`, `rsz-vehicle` | P17, P23 | `vehicle/ai/{orders,consist,doors}.cpp`, `vehicle/brakesetting.cpp`, `vehicle/crew.cpp` |
| P26 | **Python screens and signs** | Cab screens shown as displays; Textures drawn by a script; Python screens and destination signs | `rsz-script`, `rsz-cab`, `rsz-render` | P13 | `crates/rsz-script/README.md` (ours), `scripting/PyInt.cpp`, `vehicle/cab/{screens,train}.cpp`, `docs/python_var_doc.md` |
| P27 | **Settings, realism, languages and import** | Settings a scenery may not change; Settings during the game; Difficulty and realism; Size of the interface and sharp text; Languages; Key mapper; Import of `eu07.ini` | `rsz-launcher-core`, `rsz-app` | P13 | `utilities/Globals.cpp`, `utilities/inionlysettings.cpp`, `launcher/keymapper.cpp` |
| P28 | **Map and stations** | Map with switches, signals and trains; List of stations | `rsz-app`, `rsz-sim` | P11, P18 | `widgets/map.cpp`, `widgets/map_objects.cpp`, `simulation/scenerystations.cpp` |
| P29 | **Diesel vehicles** | Diesel engines and transmissions; Dynamic brake of diesel-electrics | `rsz-physics` | P09 | `physics/components/diesel.cpp`, `physics/components/dieselengine.h`, `tests/unit/test_diesel_electric_characterisation.cpp` |
| P30 | **Ride: uneven track, joints, cab shake** | Uneven track, joints and cab shake | `rsz-track`, `rsz-vehicle` | P11, P13 | `docs/track_uneven_doc.md`, `world/TrackUneven.cpp`, `vehicle/dynamic/visual.cpp` |
| P31 | **Saving and continuing a drive** | Saving and continuing a drive | `rsz-sim` | P18, P23 | `simulation/simulationsnapshot*.cpp`, `physics/components/snapshot.cpp`, `tests/unit/test_snapshot.cpp` |
| P32 | **The simulation in a session** | Session of several computers; Control of the session | `rsz-sim`, `rsz-net`, `rsz-server` | P31 | `crates/rsz-net/README.md` (ours), `simulation/simulation.cpp`, `input/command.cpp` |
| P33 | **Clean picture (G2)** | Anti-aliasing; Ambient occlusion; Reflections on the screen; Exposure, bloom and white balance; Motion blur and colour fringing | `rsz-render` | P05, P06 | `rendering/common/temporalaa.cpp`, `rendering/common/exposure.cpp`, `shaders/vk14/{gtao_main.comp,ssr.glsl}` |
| P34 | **Upscaling: DLSS and FSR (G3)** | DLSS and DLAA; FSR | `rsz-render` | P33 | `rendering/vulkan14/vulkan14dlss.h`, `rendering/vulkan14/vulkan14fsr.h` |
| P35 | **Clouds and volumetric fog (G1)** | Volumetric clouds; Volumetric fog and shafts of light | `rsz-render` | P06, P19, P21 | `rendering/vulkan14/vulkan14weather.cpp`, `shaders/vk14/{clouds_march.comp,fog_inject.comp}` |
| P36 | **Rain, snowfall, smoke and sparks (G4)** | Rain and falling snow; Smoke and other particles; Arcs and sparks at the pantograph | `rsz-render` | P15, P19, P21 | `rendering/common/gpuparticles.cpp`, `rendering/particles.cpp`, `world/catenary_arcing.cpp` |
| P37 | **Water on the windscreen (G4)** | Water and snow on the windscreen | `rsz-render` | P17, P19 | `rendering/common/windscreenwater.cpp`, `shaders/vk14/water_sim.glsl`, `shaders/vk14/mat_rain_windscreen.frag` |
| P38 | **Accidents: collisions, derailment, repair** | Buffer stops with real behaviour; Damage and repair; Collisions that crush vehicle ends; Side collisions at switches; Derailment and motion off the rails; Running through a switch; Reactions to accidents | `rsz-physics`, `rsz-vehicle`, `rsz-dynamics` | P10, P11, P18 | `physics/components/collisions.cpp`, `vehicle/derailmotion.cpp`, `vehicle/dynamic/offtrack.cpp`, `vehicle/flankcontact.cpp`, `docs/behaviour-changes.md` |
| P39 | **Black box, driving log and test mode** | Check of the track geometry; Odometer kept between drives; Black box; Test mode for scenarios; Training report | `rsz-sim`, `rsz-check`, `rsz-launcher-core` | P25, P38 | `docs/blackbox_doc.md`, `simulation/blackboxrecorder.cpp`, `simulation/simulationtest.cpp`, `tests/scenarios/README.md` |
| P40 | **Weather in driving and live weather** | Weather acting on driving; Snow on the track; Live weather | `rsz-sim`, `rsz-dynamics` | P09, P19 | `docs/weather-physics.md`, `environment/railsurface.cpp`, `vehicle/dynamic/weather.cpp`, `environment/liveweather.cpp` |
| P41 | **Many trains and large sceneries** | Cheaper physics for distant traffic; Fast loading from a cache; Streaming of the scenery | `rsz-sim`, `rsz-scenery`, `rsz-render` | P04, P23 | `docs/physics-country-scale.md`, `docs/world-streaming.md`, `scene/cachestamp.cpp`, `scene/routeprefetch.h` |
| P42 | **Road traffic** | Drivers of road vehicles; Traffic points and crossings | `rsz-ai`, `rsz-sim` | P18, P22 | `vehicle/carfollowing.cpp`, `vehicle/crossingyield.cpp`, `physics/roadmotion.cpp`, `world/RoadPoint.cpp` |
| P43 | **Tunnels, light in the cab, shadows of lamps** | Dark tunnels, bridges and roofs; Light bouncing in the cab; Shadows of lamps | `rsz-render` | P13, P21 | `rendering/common/{skyocclusion,cabprobe,localshadows}.cpp` |
| P44 | **Heightmap terrain and grass (G4)** | Heightmap terrain with painted layers; Grass and crops | `rsz-render`, `rsz-scenery`, `rsz-walk` | P05, P04 | `scene/heightmapterrain.cpp`, `rendering/common/terrainmaterials.cpp`, `rendering/common/grassfield.cpp` |
| P45 | **Lying snow, wet surfaces, lakes (G4)** | Lying snow and drifts; Wet and icy surfaces; Water of lakes and rivers | `rsz-render`, `rsz-sim` | P19, P33, P43 | `environment/snowcover.cpp`, `shaders/vk14/{snow.glsl,water_surface.glsl}`, `docs/weather.md` |
| P46 | **Animals and moving figures** | People and animals animated by textures; Deer and wild boars; Sparrows and ravens | `rsz-render`, `rsz-sim` | P05, P07, P17 | `shaders/vk14/mat_vat.vert`, `world/deer.cpp`, `world/sparrows.cpp` |
| P47 | **SM31 and ST44 by their books** | SM31 by its book; ST44 by its book | `rsz-physics` | P29 | `docs/sm31-physics.md`, `docs/st44-physics.md`, `tests/unit/test_sm31.cpp`, `tests/unit/test_st44.cpp` |
| P48 | **ST43, SP32 and SM41 by their books** | ST43 by its book; SP32 by its manual; SM41 by its books; Adhesion of each wheelset | `rsz-physics` | P47 | `docs/st43-physics.md`, `docs/sp32-physics.md`, `docs/sm41-physics.md`, `physics/components/groupedmotors/*`, `tests/unit/test_st43.cpp` |
| P49 | **Lua in the game: sceneries, screens, ladder logic** | Ladder logic in vehicles; Lua and WebAssembly screens; Lua scripts in sceneries | `rsz-script`, `rsz-cab` | P18, P26 | `scripting/lua.cpp`, `scripting/scriptscreens.cpp`, `docs/script_screens_doc.md` |
| P50 | **New formats: world packages and EU07M models** | Model format EU07M (`.ng3d`); Bones and animation clips; World packages (`.eu07`); Index of a scenario | `rsz-scenery`, `rsz-model`, `rsz-render` | P05, P04 | `docs/world-format-eu07.md`, `docs/eu07m-format.md`, `world/worldsource.cpp`, `model/skinning.cpp` |
| P51 | **Hardware report, crash reports, safe mode** | Report on the hardware; Crash reports and safe mode; Check before the start; Protection from driver crashes | `rsz-launcher-core`, `rsz-app` | P03, P01 | `docs/crash-triage.md`, `utilities/sessionstate.cpp`, `utilities/dumpscrub.h`, `rendering/common/drivercrashguard.cpp` |
| P52 | **Desks, telemetry, head tracking, outside programs** | Gamepad and joystick; Home-built desks on a serial port; Layout for keyboards without a number pad; Shortcuts do not switch the Windows language; Motion platforms; Head tracking; Interface for other programs | `rsz-input`, `rsz-server`, `rsz-app` | P13 | `utilities/uart.cpp`, `utilities/motiontelemetry.cpp`, `utilities/headtrack.cpp`, `input/messaging.cpp` |

### 6.2 Later

| No. | Package | Contents | Crates | Depends on | C++ to read |
|---|---|---|---|---|---|
| L01 | **Trees, grass on old sceneries, far terrain** | Far terrain to the horizon; Grass on old sceneries; Generated trees (TreeGenX); Common wind gusts | `rsz-render` | P44, P41 | `world/trees/*.cpp`, `docs/treegenx-performance.md`, `scene/grassground.cpp`, `scene/farterrain.cpp` |
| L02 | **Track in 3D** | Rails, sleepers and fastenings in 3D; Blended rails and ballast | `rsz-render` | P05, P07 | `world/RailLayer.cpp`, `world/RailCrossings.cpp`, `world/SleeperLayout.cpp`, `world/SleeperFastenings.cpp` |
| L03 | **Signalling by meaning, dispatcher and instructor** | Signalling by meaning (Ie-1); Full Lua interface; Map tools of an instructor; Vehicle list and vehicle panel | `rsz-sim`, `rsz-app` | P28, P32 | `docs/signalling.md`, `signalling/signalnetwork.cpp`, `widgets/vehicleparams.cpp` |
| L04 | **Extra monitors and VR** | Extra monitors and screens in windows; VR headsets | `rsz-render`, `rsz-app` | P13, P33 | `rendering/vulkan14/vulkan14renderer.cpp`, `vr/openvr_imp.cpp` |
| L05 | **New catenary and its current** | New catenary built from real parts; Direct-current circuit of the new catenary; Look of wires and poles | `rsz-track`, `rsz-render` | P15, P40 | `world/catenary_scene.cpp`, `world/catenary_span.cpp`, `world/catenary_power.cpp` |
| L06 | **New roads and power lines** | Roads, junctions and roundabouts; Power lines beside the railway | `rsz-track`, `rsz-render` | P42 | `world/Road.cpp`, `world/RoadBarrier.cpp`, `world/powerline_catalog.cpp` |
| L07 | **ETCS along the track** | Track-side points of protection; ETCS along the track | `rsz-track`, `rsz-vehicle` | P17, P18 | `world/TrackPoint.cpp`, `vehicle/etcstrackside.cpp`, `tests/unit/test_etcs.cpp` |
| L08 | **Ray tracing and contact shadows (G5)** | Contact shadows; Ray-traced reflections | `rsz-render` | P33, P34 | `rendering/vulkan14/vulkan14raytracing.cpp`, `shaders/vk14/rt_reflections.glsl` |
| L09 | **Steam locomotive** | Detailed steam locomotive | `rsz-steam`, `rsz-physics`, `rsz-cab`, `rsz-ai` | P11, P13, P23 | `docs/steam_detailed.md`, `physics/steam/locomotive.cpp` |
| L10 | **Insects and the snow cloud behind trains** | Butterflies, flies and moths; Insects on the windscreen; Snow cloud behind trains | `rsz-render` | P35, P37, P45, P40 | `rendering/common/fieldinsects.cpp`, `rendering/common/glassinsects.h`, `rendering/common/snowwakefield.cpp` |
| L11 | **Rare vehicle and track features** | Track buckling in the heat; Dual-mode vehicles with a generator set; Road vehicles hit by trains | `rsz-physics`, `rsz-vehicle`, `rsz-track` | P38, P42 | `vehicle/roadcontact.cpp`, `world/TrackBuckle.cpp`, `vehicle/genset.cpp` |
| L12 | **Small separate additions** | KTX2 textures; FM receiver in the cab; Headphone 3D sound and surround; PoKeys55 desks; macOS | `rsz-audio`, `rsz-input`, `rsz-texture`, `rsz-app` | P13, P14 | `audio/fmradio.cpp`, `Console/PoKeys55.cpp`, `model/ktx2.cpp`, `docs/macos.md` |
| L13 | **Tools for authors and testers** | Weather physics panel; Debug panels; List of bad graphics drivers; Diagnostic channel | `rsz-app` | P25 | `application/driveruipanels.cpp`, `docs/diagnostics.md`, `utilities/gpupolicy.cpp` |
| L14 | **Frame generation (G6)** | Frame generation and Reflex | `rsz-render` | P34 | `rendering/vulkan14/vulkan14swapchain.cpp` |
| L15 | **Very long lines and the planet** | Loading the logic by regions; Round planet | `rsz-sim`, `rsz-scenery` | P31, P41 | `simulation/regionrelease.cpp`, `world/worldgeometry.cpp` |

## 7. Not certain

- **Behaviour was read, not seen.** Defaults, wiring and content were checked; the bodies of the large files were not read line
  by line, and no game was run.
- **Costs are judgements.** The order rests on the values and costs the inventories gave, on what content uses, and on what
  depends on what. No package has been estimated in days.
- **The `.fiz` and `.mmd` files for P47 and P48** lie in `docs/` of the C++ repository. How they reach a player's installation, and
  whether RuSzyna may carry them, has to be asked.
- **Models of wild boars, sparrows and ravens** are missing in the installation looked at. Whether a newer one has them is not known.
- **Terms of others:** the climate table (IMGW-PIB), live weather (Open-Meteo) and radio streams have to be checked before a
  release.
- **Weather and sky have no crate of their own.** They are given to `rsz-sim`, and their drawing to `rsz-render`.
- **`wgpu`:** ray tracing and the pacing of generated frames are unproven, so L08 and L14 may change.
- **The decisions Take, Own, Later and Skip are proposals** for the owner to correct, above all the late place of generated
  trees and of the new catenary.
