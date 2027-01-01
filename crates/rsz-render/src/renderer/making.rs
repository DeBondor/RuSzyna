// SPDX-License-Identifier: MPL-2.0
//! Makes the pipelines for the settings, and goes on without what the driver crashed on.

use std::collections::HashSet;

use crate::effects::{Effects, Needs, Setup};
use crate::gpu::Gpu;
use crate::guard;
use crate::layouts::Layouts;
use crate::pipelines::Pipelines;
use crate::settings::Settings;

use super::shape_of;

/// What came of it.
pub(super) struct Made {
    /// Those which are in force: without the effects which are left out.
    pub settings: Settings,
    pub needs: Needs,
    pub pipelines: Pipelines,
    pub left_out: Vec<&'static str>,
    /// The pipelines of the scene are others than before.
    pub anew: bool,
}

/// Every effect: the last resort when the driver can't make the programs of the scene with their functions.
const EFFECTS: [&str; 10] = [
    "picture",
    "ground",
    "nature",
    "lamps",
    "sky volume",
    "particles",
    "windscreen",
    "contact shadows",
    "line dust",
    "ray tracing",
];

/// Sets the effects and makes the pipelines of the scene. `old`: the pipelines there are. `made`: what was made in this session, which
/// needs no guard any more.
pub(super) fn make(
    gpu: &Gpu,
    layouts: &Layouts,
    effects: &mut Effects,
    old: Option<Pipelines>,
    mut settings: Settings,
    made: &mut HashSet<String>,
) -> Made {
    let mut left_out: Vec<&'static str> = Vec::new();
    let mut force = false;
    loop {
        let needs = effects.needs(gpu, &settings);
        let shape = shape_of(gpu, &settings, &needs);
        let anew = force || old.as_ref().is_none_or(|old| old.shape != shape);
        let mut crashed = None;
        for effect in effects.each_mut() {
            let name = effect.name();
            if left_out.contains(&name) && name != "upscaling" {
                continue;
            }
            let setup = Setup {
                gpu,
                settings: &settings,
                shape,
                layouts,
                anew,
            };
            let known = format!("{name} {shape:?} {}", settings.of_effect(name));
            if left_out.contains(&name) || (!anew && made.contains(&known)) {
                effect.set(&setup);
                continue;
            }
            if gpu.guard.is_none() {
                tracing::info!(effect = name, "preparing graphics effect");
                effect.set(&setup);
                made.insert(known);
                continue;
            }
            let key = || guard::key(name, &format!("{shape:?}"));
            if gpu.guarded(key, || effect.set(&setup)).is_none() {
                crashed = Some(name);
                break;
            }
            made.insert(known);
        }
        if let Some(name) = crashed {
            left_out.push(name);
            settings = settings.without(name);
            effects.drop_effect(name);
            // the others were made for another shape
            force = true;
            continue;
        }
        let pipelines = match &old {
            Some(old) if old.shape == shape => old.clone(),
            _ => {
                let key = || guard::key("scene", &format!("{shape:?}"));
                match gpu.guarded(key, || Pipelines::new(gpu, layouts, shape)) {
                    Some(pipelines) => pipelines,
                    None if left_out.len() < EFFECTS.len() => {
                        for name in EFFECTS {
                            if !left_out.contains(&name) {
                                left_out.push(name);
                                effects.drop_effect(name);
                            }
                            settings = settings.without(name);
                        }
                        force = true;
                        continue;
                    }
                    // there is no picture without them, so it is tried once more
                    None => Pipelines::new(gpu, layouts, shape),
                }
            }
        };
        return Made {
            settings,
            needs,
            pipelines,
            left_out,
            anew,
        };
    }
}
