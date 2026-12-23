// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_eu07m.cpp, tests/unit/test_clip.cpp, tests/unit/test_skinning.cpp
//! Clips, channels and skins of the files, moving.

use super::*;

/// Where the tube is with the animator at a time: a vertex of its far end, moved as the graphics card does.
fn end_of_tube(rigged: &Rigged, animator: &Animator, now: f64) -> Vec3 {
    let Rigged { model, rig, .. } = rigged;
    let mut pose = Pose::new(model);
    animator.apply(rig, now, &mut pose);
    let transforms = model.pose(&Default::default(), |id| pose.motion(id));
    let (mesh, skin) = &rig.skins[0];
    let palette = rig.skeletons[skin.skeleton].palette(*mesh, &transforms);
    let vertices = model[*mesh].geometry().unwrap().vertices();
    let moved = skin_vertices(vertices, &skin.weights, &palette);
    let ring = &moved[moved.len() - 16..];
    transforms[mesh.index()].transform_point3(ring.iter().map(|vertex| vertex.position).sum::<Vec3>() / 16.0)
}

#[test]
fn tube_is_bent_by_its_clip() {
    let mut maker = tube();
    maker.swing("bend", clip_flag::LOOP | clip_flag::AUTOPLAY, TUBE_TIP);
    let rigged = rigged(&maker.0);
    let mut animator = Animator::default();
    animator.begin(&rigged.rig, 5.0);
    let end = |now| end_of_tube(&rigged, &animator, now);
    assert!(end(5.0).abs_diff_eq(Vec3::new(0.0, 0.0, 4.0), 1e-3));
    // the 2 m after the tip are turned by 60 degrees about x
    let turned = Vec3::new(0.0, 0.0, 2.0) + Quat::from_rotation_x(PI / 3.0) * Vec3::new(0.0, 0.0, 2.0);
    assert!(end(6.0).abs_diff_eq(turned, 1e-3), "{}", end(6.0));
    assert!(end(8.0).abs_diff_eq(turned, 1e-3), "it starts over");
}

#[test]
fn tube_is_moved_by_its_channels() {
    let rigged = rigged(&tube_with_channels().0);
    let mut animator = Animator::default();
    animator.begin(&rigged.rig, 0.0);
    let straight = end_of_tube(&rigged, &animator, 1.0);
    assert!(
        straight.abs_diff_eq(Vec3::new(0.0, 0.0, 4.0), 1e-3),
        "the clip doesn't play on its own"
    );
    assert!(animator.set_channel(&rigged.rig, "BEND", 1.0));
    let bent = Vec3::new(0.0, 0.0, 2.0) + Quat::from_rotation_x(1.2) * Vec3::new(0.0, 0.0, 2.0);
    assert!(end_of_tube(&rigged, &animator, 1.0).abs_diff_eq(bent, 1e-3));
    // half of the clip turns the base, and the tip with it
    assert!(animator.set_channel(&rigged.rig, "phase", 0.5));
    let whole = Quat::from_rotation_x(PI / 3.0) * bent;
    assert!(end_of_tube(&rigged, &animator, 1.0).abs_diff_eq(whole, 1e-3));
}

#[test]
fn channels_name_their_targets_rightly_or_are_refused() {
    let maker = tube_with_channels();
    assert_eq!(maker.0.faults(9), [""; 0]);
    // the joint is the first component, the channels the others; the target of the binding is 24 bytes into a channel
    for (channel, wrong) in [(1, 1_u32), (1, 9), (2, 5)] {
        let mut contents = maker.0.clone();
        let at = contents.components[channel].data_offset as usize + 24;
        contents.component_data[at..at + 4].copy_from_slice(&wrong.to_le_bytes());
        assert!(contents.faults(9)[0].contains("don't hold together"));
    }
}

#[test]
fn markers_of_a_clip_come_from_the_properties_of_the_model() {
    let mut maker = tube();
    maker.swing("Walk.fast", clip_flag::LOOP, TUBE_TIP);
    let keys = [
        "clip.walk.fast.left",
        "clip.walk.fast.right",
        "clip.run.left",
        "weight",
    ];
    let mut data = payload().put(keys.len() as u32);
    for (at, key) in keys.iter().enumerate() {
        let key = maker.string(key);
        data = data
            .put(key)
            .put([2_u8, 0, 0, 0])
            .put([at as f32 + 0.25, 0.0, 0.0, 0.0]);
    }
    maker.component(component::PROPERTIES, target::MODEL, 0, &data);
    let rig = rigged(&maker.0).rig;
    let markers: Vec<_> = rig.clips[0]
        .markers
        .iter()
        .map(|m| (m.name.as_str(), m.time))
        .collect();
    assert_eq!(markers, [("left", 0.25), ("right", 1.25)]);
}

#[test]
fn hinge_of_a_file_starts_where_the_model_has_it() {
    let rigged = rigged(&tube_with_channels().0);
    let Driven::Joint(joint) = &rigged.rig.channels[0].bindings[0].driven else {
        panic!()
    };
    assert_eq!(joint.at(0.0).w_axis.z, 2.0);
    assert!(
        joint.at(FRAC_PI_2).abs_diff_eq(joint.at(1.2), 1e-6),
        "it goes no further than its limit"
    );
}
