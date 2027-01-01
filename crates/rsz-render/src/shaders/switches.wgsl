// SPDX-License-Identifier: MPL-2.0
// Which effects the pipelines are made with (`Switches` in effects/switches.rs). They are constants of the pipeline, so what is
// off is not in the program the card gets and costs nothing.

// A: the light of all sides that corners and gaps keep out
override WITH_OCCLUSION: bool = false;
// A: the scene mirrored in its surfaces
override WITH_REFLECTIONS: bool = false;
// C: fog, haze and shafts of light from a volume in front of the camera
override WITH_AIR: bool = false;
// C: the shade of the volumetric clouds
override WITH_CLOUD_SHADE: bool = false;
// C: volumetric clouds in the sky
override WITH_CLOUDS: bool = false;
// E: trees sway
override WITH_SWAY: bool = false;
// E: the track passes into the ground
override WITH_TRACK: bool = false;
// F: snow, water and ice by a map of the ground
override WITH_GROUND: bool = false;
// F: lakes and rivers in which the bottom and the banks are seen
override WITH_LAKE: bool = false;
// G: lamps of all kinds cast shadows
override WITH_LAMP_SHADOWS: bool = false;
// G: tunnels and halls are dark
override WITH_DARKNESS: bool = false;
// G: light goes from wall to wall in a cab
override WITH_CAB_LIGHT: bool = false;
// G: drops run down the windscreen, wipers wipe, snow and dirt stay
override WITH_GLASS: bool = false;
// small shadows where things touch
override WITH_CONTACT: bool = false;
// E: plants of models are not all of one green
override WITH_PLANTS: bool = false;
// dust and snow on the parts of the overhead lines
override WITH_LINE_DUST: bool = false;
// what the picture doesn't show of the scene is mirrored too, by rays
override WITH_RAYS: bool = false;

// What a pipeline knows of everything it draws (kinds.rs). It changes no pixel: what would do nothing is left out of the program.

// the features of the material, the place and the bones are those of KNOWN
override IS_KNOWN: bool = false;
// `Features`, and the bits KNOWN_ in surface.wgsl
override KNOWN: u32 = 0u;
// neither water nor snow lies on anything in this frame
override BARE: bool = false;
// there is neither snow nor ice but on lakes
override MILD: bool = false;
// no lamp is lit in this frame
override UNLIT: bool = false;
// the scenery lies on a globe
override WITH_GLOBE: bool = false;
