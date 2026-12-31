// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailLayout.h, world/SleeperRules.h
//! The measures rails, crossings and timbers are laid by, metres and radians.

/// The way of the flanges beside a rail at a crossing.
pub(super) const FLANGEWAY: f64 = 0.045;
/// The polish of the wheels fades out over that much.
pub(super) const BLEND: f64 = 0.015;
/// The same at the edges of what the wheels of a crossing track polish.
pub(super) const TREAD_FADE: f64 = 0.02;
/// How far out from the gauge line wheels roll.
pub(super) const ROLLED_BAND: f64 = 0.14 - (1.435 - 1.36) / 2.0;
/// How far the wheels wander.
pub(super) const WHEEL_PLAY: f64 = 0.005;
pub(super) const NOSE_TIP: f64 = 0.012;
/// Rails crossing at a wider angle than that get guard rails around the square between the tracks.
pub(super) const MIDDLE_ANGLE: f64 = 0.35;
/// At a wider one they are mitred at the corners.
pub(super) const WIDE_ANGLE: f64 = 0.785;
pub(super) const GUARD_REACH: f64 = 1.0;
pub(super) const GUARD_FLARE: f64 = 0.6;
pub(super) const CASTING_REACH: f64 = 0.3;
pub(super) const SQUARE_SLOPE: f64 = 3.0;
pub(super) const SPACER_LENGTH: f64 = 0.12;
pub(super) const SPACER_PITCH: f64 = 0.5;
pub(super) const CHECK_FLANGEWAY: f64 = 0.041;
/// How far the ends of guard rails are planed off towards the running rail.
pub(super) const GUARD_PLANING: f64 = 0.015;
/// How far along the ends of guard rails are cut back across them: 30 degrees to the rail.
pub(super) const GUARD_BEVEL: f64 = 1.732_050_807_568_877_2;
pub(super) const BLADE_THROW: f64 = 0.160;
pub(super) const BLADE_CLEARANCE: f64 = 0.058;
pub(super) const BLADE_POINT: f64 = 0.003;
pub(super) const BLADE_NOSE: f64 = 0.005;
pub(super) const BLADE_PLANED: f64 = 0.125;
pub(super) const BLADE_TANGENT: f64 = 0.001_75;
pub(super) const BLADE_GAP: f64 = 0.0005;
pub(super) const BLADE_LOWERED: f64 = 0.050;
pub(super) const BLADE_SPACING: f64 = 0.5;
/// How far short of the end of the plain track a blade running on into it ends.
pub(super) const BLADE_RUNON_MARGIN: f64 = 0.2;
/// How far before the throat the wing rails lie raised as the blades do.
pub(super) const WING_LOW: f64 = 1.5;
/// How long the end of a wing rail or of a blade forged down to the plain rail is.
pub(super) const WING_FORGED: f64 = 0.5;
/// How far the foot of a blade lies over those of the other rails, on the slide plates.
pub(super) const SLIDE: f64 = 0.018;

/// How far apart the beams are along the track.
pub(super) const PITCH: f64 = 0.6;
pub(super) const PITCH_MIN: f64 = 0.83 * PITCH;
pub(super) const PITCH_MAX: f64 = 1.08 * PITCH;
/// How far out from the gauge line the foot of a rail reaches.
pub(super) const RAIL_REACH: f64 = 0.1115;
/// How far out from the gauge line the middle of a rail is, and how wide its head is.
pub(super) const RAIL_WEB: f64 = 0.0365;
pub(super) const RAIL_HEAD: f64 = 0.0735;
/// How far a beam reaches past the foot of the rail, 2.6 m sleepers under the standard gauge, and how far at least.
pub(super) const BEAM_OVERHANG: f64 = 0.471;
pub(super) const BEAM_OVERHANG_MIN: f64 = 0.25;
/// How far the feet of the rails a timber carries may stand off one plane.
pub(super) const COPLANAR: f64 = 0.01;
pub(super) const END_GAP: f64 = 0.05;
/// Half the width of a beam.
pub(super) const HALF_WIDTH: f64 = 0.13;
/// The longest timber.
pub(super) const LENGTH_CAP: f64 = 8.5;
/// The rails of a path crossing the line of a beam at less than 15 degrees aren't laid on it.
pub(super) const CROSSING_SINE_MIN: f64 = 0.2588;
/// Two paths crossing at 74 degrees or more keep the beams square to each.
pub(super) const GRID_ANGLE: f64 = 1.2915;
/// The timbers turn towards the bisector of a frog over as many beams before it.
pub(super) const FROG_RAMP: f64 = 6.0 * PITCH;
/// The most a sleeper turns back past the timbers of a switch.
pub(super) const TURN_MAX: f64 = 0.2415;
/// How far apart the samples of a path are.
pub(super) const SAMPLE_STEP: f64 = 0.5;
/// Two paths over each other, on a bridge, aren't merged.
pub(super) const LEVEL_TOLERANCE: f64 = 1.0;
/// How far the lines of the timbers and the plain sleepers turn from one to the next at most.
pub(super) const TIMBER_TURN: f64 = 0.0175;
pub(super) const SLEEPER_TURN: f64 = 0.06;
/// How far apart the points of the rails are as the places they lie on the timbers are found.
pub(super) const FASTENING_STEP: f64 = 0.25;
/// Rails closer than this where they cross a timber are one there.
pub(super) const FASTENING_MERGE: f64 = 0.03;
/// How far apart a rail and its check rail lie.
pub(super) const CHECK_SEATS: f64 = 0.113;
/// How far past the foot of a rail its plate reaches.
pub(super) const FASTENING_CLIP: f64 = 0.09;
pub(super) const FASTENING_GAP: f64 = 0.01;
/// How thick the plate under a rail is.
pub(super) const PLATE: f64 = 0.012;
/// How far before the tip of the blade the slide chairs of its stock rail begin.
pub(super) const CHAIR_LEAD: f64 = 0.3;
/// How near the timbers whose model one without its own takes have to be.
pub(super) const PANEL_REACH: f64 = 1.5;
/// How far the beams stick out of the ballast.
pub(super) const BEAMS_OUT: f64 = 0.055;
