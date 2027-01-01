// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): openvrconfig/openvr_actions.json, openvrconfig/bindings_knuckles.json
//! The actions of the controllers, and which buttons of which controllers they lie on.

use openxr as xr;
use rsz_input::xr::Hand;

use crate::types::UnavailableReason;

/// OpenXR actions and hand spaces, replacing `openvrconfig/openvr_actions.json` and
/// `bindings_knuckles.json` with standard OpenXR interaction profiles.
pub(super) struct ActionRig {
    pub(super) set: xr::ActionSet,
    pub(super) hand_paths: [xr::Path; 2],
    pub(super) aim_pose: xr::Action<xr::Posef>,
    pub(super) aim_spaces: [xr::Space; 2],
    pub(super) primary: xr::Action<bool>,
    pub(super) secondary: xr::Action<bool>,
    pub(super) recenter: xr::Action<bool>,
    pub(super) squeeze: xr::Action<f32>,
    pub(super) thumbstick: xr::Action<xr::Vector2f>,
    pub(super) haptic: xr::Action<xr::Haptic>,
}

impl ActionRig {
    pub(super) fn new<G>(
        instance: &xr::Instance,
        session: &xr::Session<G>,
    ) -> Result<Self, UnavailableReason> {
        let map = |err: xr::sys::Result| UnavailableReason::RuntimeNotFound(err.to_string());
        let set = instance.create_action_set("main", "Main", 0).map_err(map)?;
        let left = instance.string_to_path(Hand::Left.openxr_path()).map_err(map)?;
        let right = instance.string_to_path(Hand::Right.openxr_path()).map_err(map)?;
        let hand_paths = [left, right];

        let aim_pose = set
            .create_action::<xr::Posef>("aim_pose", "Controller Aim", &hand_paths)
            .map_err(map)?;
        let primary = set
            .create_action::<bool>("primary_action", "Primary Action", &hand_paths)
            .map_err(map)?;
        let secondary = set
            .create_action::<bool>("secondary_action", "Secondary Action", &hand_paths)
            .map_err(map)?;
        let recenter = set
            .create_action::<bool>("recenter", "Recenter Seat", &hand_paths)
            .map_err(map)?;
        let squeeze = set
            .create_action::<f32>("squeeze", "Squeeze", &hand_paths)
            .map_err(map)?;
        let thumbstick = set
            .create_action::<xr::Vector2f>("thumbstick", "Thumbstick", &hand_paths)
            .map_err(map)?;
        let haptic = set
            .create_action::<xr::Haptic>("haptic", "Haptic Feedback", &hand_paths)
            .map_err(map)?;

        suggest_profiles(
            instance,
            &aim_pose,
            &primary,
            &secondary,
            &recenter,
            &squeeze,
            &thumbstick,
            &haptic,
        );

        session.attach_action_sets(&[&set]).map_err(map)?;
        let aim_spaces = [
            aim_pose
                .create_space(session, left, xr::Posef::IDENTITY)
                .map_err(map)?,
            aim_pose
                .create_space(session, right, xr::Posef::IDENTITY)
                .map_err(map)?,
        ];

        Ok(Self {
            set,
            hand_paths,
            aim_pose,
            aim_spaces,
            primary,
            secondary,
            recenter,
            squeeze,
            thumbstick,
            haptic,
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn suggest_profiles(
    instance: &xr::Instance,
    aim_pose: &xr::Action<xr::Posef>,
    primary: &xr::Action<bool>,
    secondary: &xr::Action<bool>,
    recenter: &xr::Action<bool>,
    squeeze: &xr::Action<f32>,
    thumbstick: &xr::Action<xr::Vector2f>,
    haptic: &xr::Action<xr::Haptic>,
) {
    let suggest = |profile: &str, entries: &[(&str, BindingKind<'_>)]| {
        let Ok(profile_path) = instance.string_to_path(profile) else {
            return;
        };
        let mut bindings = Vec::with_capacity(entries.len());
        for &(path_str, kind) in entries {
            let Ok(path) = instance.string_to_path(path_str) else {
                continue;
            };
            let binding = match kind {
                BindingKind::Pose(a) => xr::Binding::new(a, path),
                BindingKind::Bool(a) => xr::Binding::new(a, path),
                BindingKind::Float(a) => xr::Binding::new(a, path),
                BindingKind::Vec2(a) => xr::Binding::new(a, path),
                BindingKind::Haptic(a) => xr::Binding::new(a, path),
            };
            bindings.push(binding);
        }
        if let Err(err) = instance.suggest_interaction_profile_bindings(profile_path, &bindings) {
            tracing::debug!(profile, %err, "OpenXR interaction profile suggestion ignored");
        }
    };

    use BindingKind::{Bool, Float, Haptic, Pose as PoseB, Vec2};

    // Khronos Simple Controller fallback.
    suggest(
        "/interaction_profiles/khr/simple_controller",
        &[
            ("/user/hand/left/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/right/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/left/input/select/click", Bool(primary)),
            ("/user/hand/right/input/select/click", Bool(primary)),
            ("/user/hand/left/input/menu/click", Bool(secondary)),
            ("/user/hand/right/input/menu/click", Bool(secondary)),
            ("/user/hand/left/output/haptic", Haptic(haptic)),
            ("/user/hand/right/output/haptic", Haptic(haptic)),
        ],
    );

    // Valve Index / Knuckles (matches openvrconfig/bindings_knuckles.json A/B + trigger).
    suggest(
        "/interaction_profiles/valve/index_controller",
        &[
            ("/user/hand/left/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/right/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/left/input/trigger/click", Bool(primary)),
            ("/user/hand/right/input/trigger/click", Bool(primary)),
            ("/user/hand/left/input/a/click", Bool(primary)),
            ("/user/hand/right/input/a/click", Bool(primary)),
            ("/user/hand/left/input/b/click", Bool(secondary)),
            ("/user/hand/right/input/b/click", Bool(secondary)),
            ("/user/hand/left/input/thumbstick/click", Bool(recenter)),
            ("/user/hand/right/input/thumbstick/click", Bool(recenter)),
            ("/user/hand/left/input/squeeze/value", Float(squeeze)),
            ("/user/hand/right/input/squeeze/value", Float(squeeze)),
            ("/user/hand/left/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/right/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/left/output/haptic", Haptic(haptic)),
            ("/user/hand/right/output/haptic", Haptic(haptic)),
        ],
    );

    // Oculus / Meta Touch.
    suggest(
        "/interaction_profiles/oculus/touch_controller",
        &[
            ("/user/hand/left/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/right/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/left/input/x/click", Bool(primary)),
            ("/user/hand/right/input/a/click", Bool(primary)),
            ("/user/hand/left/input/y/click", Bool(secondary)),
            ("/user/hand/right/input/b/click", Bool(secondary)),
            ("/user/hand/left/input/menu/click", Bool(recenter)),
            ("/user/hand/right/input/thumbstick/click", Bool(recenter)),
            ("/user/hand/left/input/squeeze/value", Float(squeeze)),
            ("/user/hand/right/input/squeeze/value", Float(squeeze)),
            ("/user/hand/left/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/right/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/left/output/haptic", Haptic(haptic)),
            ("/user/hand/right/output/haptic", Haptic(haptic)),
        ],
    );

    // HTC Vive.
    suggest(
        "/interaction_profiles/htc/vive_controller",
        &[
            ("/user/hand/left/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/right/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/left/input/trigger/click", Bool(primary)),
            ("/user/hand/right/input/trigger/click", Bool(primary)),
            ("/user/hand/left/input/squeeze/click", Bool(secondary)),
            ("/user/hand/right/input/squeeze/click", Bool(secondary)),
            ("/user/hand/left/input/menu/click", Bool(recenter)),
            ("/user/hand/right/input/menu/click", Bool(recenter)),
            ("/user/hand/left/input/trackpad", Vec2(thumbstick)),
            ("/user/hand/right/input/trackpad", Vec2(thumbstick)),
            ("/user/hand/left/output/haptic", Haptic(haptic)),
            ("/user/hand/right/output/haptic", Haptic(haptic)),
        ],
    );

    // Windows Mixed Reality.
    suggest(
        "/interaction_profiles/microsoft/motion_controller",
        &[
            ("/user/hand/left/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/right/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/left/input/trigger/value", Float(squeeze)),
            ("/user/hand/right/input/trigger/value", Float(squeeze)),
            ("/user/hand/left/input/squeeze/click", Bool(secondary)),
            ("/user/hand/right/input/squeeze/click", Bool(secondary)),
            ("/user/hand/left/input/menu/click", Bool(recenter)),
            ("/user/hand/right/input/menu/click", Bool(recenter)),
            ("/user/hand/left/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/right/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/left/output/haptic", Haptic(haptic)),
            ("/user/hand/right/output/haptic", Haptic(haptic)),
        ],
    );
}

#[derive(Clone, Copy)]
enum BindingKind<'a> {
    Pose(&'a xr::Action<xr::Posef>),
    Bool(&'a xr::Action<bool>),
    Float(&'a xr::Action<f32>),
    Vec2(&'a xr::Action<xr::Vector2f>),
    Haptic(&'a xr::Action<xr::Haptic>),
}
