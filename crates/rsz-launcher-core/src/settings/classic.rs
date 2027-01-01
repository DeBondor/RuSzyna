// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp in the names of the keys
//! The settings of the original which are not taken over, each with why, so that the player is told and not left to find out.

use super::import::Entries;
use crate::text::{Level, Message, Notice, say};

/// So many names stand in one word to the player; the rest is a number.
const NAMED: usize = 10;

/// Why a setting stays where it was: the key of the text, and the settings.
const LEFT: &[(&str, &str)] = &[
    // another way of drawing: what these steer isn't there, or has no value of its own but follows from a level
    (
        "settings.left.renderer",
        "catenary.arcing.scale catenary.solidrange compresstex ddsupperorigin dynamiclights fpsaverage fpsdeviation \
         gfx.ambient.groundalbedo gfx.ambient.sh gfx.ambient.sh.strength gfx.angleplatform gfx.atmosphere gfx.atmosphere.ambient \
         gfx.atmosphere.haze gfx.atmosphere.sky gfx.atmosphere.spectral gfx.atmosphere.sun gfx.bufferstreaming gfx.cabprobe.bounce \
         gfx.cabprobe.reflections gfx.cabprobe.sun gfx.catenary.profiled_wire gfx.catenary.snow gfx.depthprepass \
         gfx.depthprepass.replay gfx.depthprepass.scene gfx.dlss.autoexposure gfx.dlss.developer gfx.dlss.lodbias gfx.dlss.preset \
         gfx.drawrange.factor.max gfx.envmap.ggx gfx.fog.temporal gfx.format.color gfx.format.depth gfx.framebuffer.height \
         gfx.framebuffer.width gfx.geometry.compact gfx.geometry.compact.cache gfx.geometry.shared gfx.gldebug gfx.gpucull \
         gfx.gpucull.bucketrange gfx.gpucull.models gfx.gpucull.multidraw gfx.gpucull.occlusion gfx.gpucull.occlusion.instances \
         gfx.gpucull.reflections gfx.gpucull.shadows gfx.gpucull.shadows.headlights gfx.gpucull.shadows.lamps gfx.gpucull.sleepers \
         gfx.gpucull.walkcache gfx.grass.classic gfx.grass.ground gfx.grass.light gfx.grass.shade gfx.instancedlights \
         gfx.interior.bounce gfx.lights.cab gfx.lights.cab.bounce gfx.lights.cab.intensity gfx.lights.clustered \
         gfx.lights.clusterheatmap gfx.lights.compartment.intensity gfx.lights.freespot.far gfx.lights.freespot.intensity \
         gfx.lights.freespot.mincone gfx.lights.headlights gfx.lights.hideglow gfx.lights.lamps.gain gfx.lights.lamps.range \
         gfx.lights.points.near gfx.lights.scenery gfx.lights.shadows.cab gfx.lights.shadows.headlights.range \
         gfx.lights.shadows.vehicles.range gfx.lights.stars gfx.lights.vehicles gfx.models.simplify gfx.moon.disc gfx.moonlight \
         gfx.postfx.ao.bounce gfx.postfx.ao.lighting gfx.postfx.autoexposure.compensation gfx.postfx.autoexposure.key \
         gfx.postfx.autoexposure.max gfx.postfx.autoexposure.max.cab gfx.postfx.autoexposure.min \
         gfx.postfx.autoexposure.speed.bright gfx.postfx.autoexposure.speed.dark gfx.postfx.bloom.intensity \
         gfx.postfx.bloom.threshold gfx.postfx.motionblur.format gfx.precipitation.flakes gfx.precipitation.gpu \
         gfx.precipitation.particles gfx.reflections.fidelity gfx.reflections.framerate gfx.reflections.range_instances \
         gfx.reflections.range_vehicles gfx.reflex gfx.resource.move gfx.resource.sweep gfx.retina gfx.shadergamma \
         gfx.shaders.binaries gfx.shading gfx.shadow.angle.min gfx.shadow.blend gfx.shadow.cascade.interval gfx.shadow.sdsm \
         gfx.shadow.sdsm.split gfx.shadows.cab.range gfx.skinning.gpu gfx.skippipeline gfx.skiprendering gfx.skyvisibility.sun \
         gfx.skyvisibility.tunnels gfx.smoke.gpu gfx.smoke.lighting gfx.stars.brightness gfx.sun.disc gfx.textures.releasedistance \
         gfx.textures.streaming gfx.threads gfx.tunnelflags gfx.upscaler.reactivemask gfx.usegles gfx.vulkan.asynccompute \
         gfx.vulkan.asyncresources gfx.vulkan.checkpoints gfx.vulkan.device gfx.vulkan.framesinflight gfx.vulkan.parallelmodels \
         gfx.vulkan.parallelpasses gfx.vulkan.releasetextures gfx.vulkan.renderthread gfx.vulkan.validation gfx.water.fog \
         gfx.weather.occlusion gfx.wetsurfaces gfx.wind.gusts gfxrenderer gpu.policy scalespeculars skyenabled usevbo",
    ),
    // no question for a player here
    (
        "settings.left.program",
        "async.trainthreads catenary.procedural consistviews convertindexrange convertmodels crashdump.full crashdump.wer \
         createswitchtrackbeds debug.memorystats debug.perflog debuglog deer.chance deer.distance deer.fleedistance deer.hornrange \
         deer.interval deer.reactiondistance deer.reactiontime defaultext deltaoverride endconfig file.binary.terrain \
         file.binary.terrain.checksum file.loadcache file.openahead frogs fullphysics heightbase hiddenevents \
         hideconsole joinduplicatedevents loadinglog logs.filecase logs.filter luascreens.enabled map.highlightdistance \
         maxcabtexturesize modelformat models.asyncload modelstreaming modelstreaming.budget modelstreaming.evictafter \
         modelstreaming.minsize moths.temperature mousecontrol multiplelogs newaircouplers none performance.multithreading \
         physics.fixedstep physics.lod physics.parallelchecks physics.parallelupdate physics.pipewake physics.roadlod \
         physics.roadsimple physics.sleepheld physics.trackcheck prepend_scn priorityloadtext3d python.fpslimit python.mipmaps \
         python.sharectx python.threadedupload python.updatetime python.uploadmain python.vsync rollfix screens.gpupost \
         screenshotsdir seasons.editorsummer showsystemconsole sky.cameraplace sleeperdistance sleepers3d sleepers3dbed \
         sleepers3dplain smoothtraction snapshotsdir sound.asyncload sound.hrtf.profile sound.railsinging.decay sound.railsinging.full \
         sound.railsinging.nearboost sound.railsinging.range sound.railsinging.volume test.fail_if_stop_overran \
         test.fail_on_derailment test.no_movement_before_pass test.noassets test.pass_on_standstill test.roadtraffic \
         test.standstill test.step test.timeout test.vehicle test.wall_timeout treegenx.classicmodels treegenx.generate uartdebug \
         wasm.enabled world.binary world.binary.standalone world.chunks world.load.records world.load.tiles \
         world.planet.ecef world.planet.radius world.prefab.records world.regions world.regions.release world.source \
         world.source.read world.streaming world.terrain world.terrain.heights world.terrain.prefabs",
    ),
    (
        "settings.left.departure",
        "freefly humanctrlvehicle latitude movelight multiplayer network.client network.server pause scenario.date \
         scenario.time.current scenario.time.offset scenario.time.override scenario.weather.temperature sceneryfile weather.manual \
         weather.mode weather.preset weather.scenerymodel",
    ),
    (
        "settings.left.game",
        "debugmode gui.defaultwindows gui.trainingdefault map.manualswitchcontrol slowmotion timespeed ui.fontsize \
         ui.timetable.dark uitextcolor",
    ),
    (
        "settings.left.gone",
        "calibrateoutdebuginfo captureonstart execonexit extcam.cmd extcam.rec extcam.res feedbackport lua.fulllibraries uart2 \
         uart2debug uart2debugframes uart2framesize uart2heartbeat uart2pollinterval uart2ratelimit uart2reconnect uart2timeout \
         vr.backend vr.enabled zmq.address",
    ),
    (
        "settings.left.missing",
        "extraviewport fireworks gfx.framegeneration gfx.raytracing gfx.raytracing.range isolatedtrainnumber \
         python.displaywindows python.viewport rendercab screens.display ui.viewports wireframe",
    ),
    ("settings.left.monitor", "fullscreenmonitor"),
];

/// Those `rsz_input` reads from the same file by itself.
const OF_THE_DESKS: &str = "calibrate5din calibrate5dout calibratein calibrateout calibrateoutmaxvalues feedbackmode headtrack \
     motiontelemetry mousescale pwm uart uartfeature uartmainpercentage uarttachoscale uarttune";

/// Why a setting isn't taken over, as the key of the text.
fn reason(key: &str) -> Option<&'static str> {
    let holds = |keys: &str| keys.split_whitespace().any(|own| own == key);
    LEFT.iter()
        .find(|(_, keys)| holds(keys))
        .map(|(reason, _)| *reason)
}

/// A word on what stands in the file and wasn't taken over: one for each reason, with the names.
pub(super) fn left(entries: &Entries) -> Vec<Notice> {
    let (asked, wrong) = entries.told();
    let mut reasons: Vec<(&'static str, Vec<&str>)> =
        LEFT.iter().map(|(reason, _)| (*reason, Vec::new())).collect();
    reasons.push(("settings.left.wrong", Vec::new()));
    reasons.push(("settings.left.unknown", Vec::new()));
    for key in entries.keys() {
        let why = if wrong.contains(key) {
            "settings.left.wrong"
        } else if asked.contains(key) || OF_THE_DESKS.split_whitespace().any(|own| own == key) {
            continue;
        } else {
            reason(key).unwrap_or("settings.left.unknown")
        };
        if let Some((_, keys)) = reasons.iter_mut().find(|(reason, _)| *reason == why) {
            keys.push(key);
        }
    }
    reasons.retain(|(_, keys)| !keys.is_empty());
    let said = reasons.into_iter().map(|(reason, keys)| {
        // a line of garbage may be as long as the file
        let short = |key: &&str| key.chars().take(60).collect::<String>();
        let mut names = keys.iter().take(NAMED).map(short).collect::<Vec<_>>().join(", ");
        if keys.len() > NAMED {
            names.push_str(&format!(" (+{})", keys.len() - NAMED));
        }
        Notice {
            level: Level::Note,
            message: say!(reason, keys = Message::plain(names)),
        }
    });
    said.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_has_one_reason_and_each_reason_a_text() {
        let mut keys: Vec<&str> = LEFT
            .iter()
            .flat_map(|(_, keys)| keys.split_whitespace())
            .collect();
        keys.extend(OF_THE_DESKS.split_whitespace());
        let count = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), count);
        assert!(
            keys.iter().all(|key| *key == key.to_lowercase()),
            "they are looked up in small letters"
        );
        for (known, _) in crate::settings::fine::PICTURE
            .iter()
            .chain(crate::settings::fine::RULES)
        {
            assert!(!keys.contains(known), "{known} is taken over");
        }
    }
}
