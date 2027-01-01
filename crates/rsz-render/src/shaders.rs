// SPDX-License-Identifier: MPL-2.0
//! The programs of the graphics card, put together from the files in `shaders/`.
//!
//! An effect lists its own programs in its own module ([`Program`]) and adds the list to `ALL` below, so that the tests check them.

/// The text of a file in `src/shaders`, by its name without the ending.
macro_rules! wgsl {
    ($file:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/shaders/",
            $file,
            ".wgsl"
        ))
    };
}
pub(crate) use wgsl;

/// What a program is built on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Base {
    /// Nothing: a program of its own.
    None,
    /// The frame and the air: `Frame`, `through_air`, `movement`, the group of the effects.
    Air,
    /// The same with `Surface`, `shade` and what lies on surfaces: for whatever is lit like the rest of the scene.
    Lit,
}

/// A program: its base and the files of its own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Program {
    pub name: &'static str,
    pub base: Base,
    pub own: &'static [&'static str],
    /// Files which use the group of the effects, and what stands in for them on cards which take too few textures.
    pub effects: &'static [&'static str],
    pub without: &'static [&'static str],
}

impl Program {
    pub const fn new(name: &'static str, base: Base, own: &'static [&'static str]) -> Self {
        Self {
            name,
            base,
            own,
            effects: &[],
            without: &[],
        }
    }

    /// Its text for a device with ray queries, which takes the textures of the effects, too.
    pub fn text_with_rays(&self) -> String {
        // these lines have to be the first ones of a program
        const ABLE: &str = "enable wgpu_ray_query;\nenable wgpu_binding_array;\n";
        if self.base == Base::Lit {
            ABLE.to_owned() + &self.joined(true, true)
        } else {
            self.text(true)
        }
    }

    /// Its text. `effects`: the card takes the textures of the effects ([`Gpu::takes_effects`](crate::Gpu::takes_effects)).
    pub fn text(&self, effects: bool) -> String {
        self.joined(effects, false)
    }

    fn joined(&self, effects: bool, rays: bool) -> String {
        let mut files: Vec<&str> = Vec::new();
        if self.base != Base::None {
            files.extend(AIR);
            files.extend(if effects { AIR_EFFECTS } else { AIR_WITHOUT });
        }
        if self.base == Base::Lit {
            files.extend(LIT);
            files.extend(if effects { LIT_EFFECTS } else { LIT_WITHOUT });
            if effects {
                files.push(if rays { LIT_RAYS } else { LIT_NO_RAYS });
            }
        }
        files.extend(if effects { self.effects } else { self.without });
        files.extend(self.own);
        files.join("\n")
    }
}

const AIR: &[&str] = &[
    wgsl!("switches"),
    wgsl!("common"),
    wgsl!("agx"),
    wgsl!("sky_volume/clouds"),
];
const AIR_EFFECTS: &[&str] = &[wgsl!("effects"), wgsl!("sky_volume/volume")];
const AIR_WITHOUT: &[&str] = &[wgsl!("nothing/air")];
const LIT: &[&str] = &[wgsl!("light"), wgsl!("drawn"), wgsl!("ground/plain")];
const LIT_EFFECTS: &[&str] = &[
    wgsl!("picture/surface"),
    wgsl!("ground/surface"),
    wgsl!("lamps/dark_at"),
    wgsl!("lamps/surface"),
    wgsl!("contact/surface"),
];
const LIT_WITHOUT: &[&str] = &[wgsl!("nothing/lit")];
/// For devices with ray queries, and what stands in for it on all others.
const LIT_RAYS: &str = wgsl!("rays/surface");
const LIT_NO_RAYS: &str = wgsl!("nothing/rays");

/// Models, people and their shadows.
pub(crate) const SURFACE: Program = Program {
    name: "surface",
    base: Base::Lit,
    own: &[
        wgsl!("surface"),
        wgsl!("moving"),
        wgsl!("ground/water"),
        wgsl!("windscreen/plain"),
    ],
    effects: &[
        wgsl!("nature/gust"),
        wgsl!("nature/surface"),
        wgsl!("ground/lake"),
        wgsl!("windscreen/surface"),
        wgsl!("dust/amount"),
        wgsl!("dust/surface"),
    ],
    without: &[wgsl!("nothing/surface")],
};
/// The sky and the stars.
pub(crate) const SKY: Program = Program::new("sky", Base::Air, &[wgsl!("sky")]);
/// Wires.
pub(crate) const LINES: Program = Program::new("lines", Base::Air, &[wgsl!("lines")]);
/// Many samples to one.
pub(crate) const RESOLVE: Program = Program::new("resolve", Base::None, &[wgsl!("resolve")]);
/// Copies, blurs, the glow.
pub(crate) const FILTER: Program = Program::new("filter", Base::None, &[wgsl!("filter")]);
/// Exposure.
pub(crate) const EXPOSURE: Program = Program::new("exposure", Base::None, &[wgsl!("exposure")]);
/// Tone mapping.
pub(crate) const TONE: Program = Program::new("tone", Base::None, &[wgsl!("agx"), wgsl!("tone")]);
/// Temporal anti-aliasing.
pub(crate) const TEMPORAL: Program = Program::new("temporal", Base::None, &[wgsl!("temporal")]);
/// Letters and rectangles.
pub(crate) const OVERLAY: Program = Program::new("overlay", Base::None, &[wgsl!("overlay")]);
/// The eyes of a headset.
pub(crate) const EYES: Program = Program::new("eyes", Base::None, &[wgsl!("eyes")]);
/// The pyramid of the depth.
pub(crate) const PYRAMID: Program = Program::new("pyramid", Base::None, &[wgsl!("pyramid")]);

/// All of them: those of the scene, then those of each effect.
pub(crate) const ALL: &[&[Program]] = &[
    &[
        SURFACE, SKY, LINES, RESOLVE, FILTER, EXPOSURE, TONE, TEMPORAL, OVERLAY, EYES, PYRAMID,
    ],
    crate::picture::PROGRAMS,
    crate::upscaling::PROGRAMS,
    crate::sky_volume::PROGRAMS,
    crate::particles::PROGRAMS,
    crate::nature::PROGRAMS,
    crate::ground::PROGRAMS,
    crate::lamps::PROGRAMS,
    crate::windscreen::PROGRAMS,
    crate::rays::PROGRAMS,
    crate::between::PROGRAMS,
    crate::fireworks::PROGRAMS,
];

/// The program as naga reads it.
#[cfg(test)]
pub(crate) fn parsed(program: &Program, effects: bool) -> naga::Module {
    let source = program.text(effects);
    naga::front::wgsl::parse_str(&source)
        .unwrap_or_else(|error| panic!("{}: {}", program.name, error.emit_to_string(&source)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Looks at all programs, some at a time: with every switch there are many, and each takes a while.
    fn each_program(look: impl Fn(&Program) + Sync) {
        let programs: Vec<&Program> = ALL.iter().copied().flatten().collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    while let Some(program) =
                        programs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    {
                        look(program);
                    }
                });
            }
        });
    }

    #[test]
    fn all_shaders_are_valid() {
        each_program(|program| {
            for effects in [true, false] {
                let module = parsed(program, effects);
                let mut validator = naga::valid::Validator::new(
                    naga::valid::ValidationFlags::all(),
                    naga::valid::Capabilities::empty(),
                );
                let info = validator.validate(&module);
                assert!(
                    info.is_ok(),
                    "{}: {}",
                    program.name,
                    info.err()
                        .map(|error| error.emit_to_string(&program.text(effects)))
                        .unwrap_or_default()
                );
            }
        });
    }

    /// Few who change a program have an Apple computer to try it on, so each is at least written in the language of Metal, in the way `wgpu`
    /// does it: with all switches off and on, and every resource in a slot of its own.
    #[test]
    fn all_shaders_can_be_written_for_metal() {
        use naga::back::msl;
        each_program(|program| {
            for (effects, on) in [(true, false), (true, true), (false, false)] {
                let module = parsed(program, effects);
                let info = naga::valid::Validator::new(
                    naga::valid::ValidationFlags::all(),
                    naga::valid::Capabilities::empty(),
                )
                .validate(&module)
                .expect("checked by the test above");
                let constants = module
                    .overrides
                    .iter()
                    .filter_map(|(_, it)| Some((it.name.clone()?, f64::from(u8::from(on)))))
                    .collect();
                for (index, entry) in module.entry_points.iter().enumerate() {
                    let what = format!("{} {} effects {effects} switches {on}", program.name, entry.name);
                    // buffers, textures, samplers
                    let mut slots = [0_u8; 3];
                    let mut resources = msl::EntryPointResources::default();
                    let used = info.get_entry_point(index);
                    for (handle, global) in module.global_variables.iter() {
                        let Some(binding) = global.binding.filter(|_| !used[handle].is_empty()) else {
                            continue;
                        };
                        let mut target = msl::BindTarget::default();
                        let mut next = |kind: usize| {
                            slots[kind] += 1;
                            slots[kind] - 1
                        };
                        match module.types[global.ty].inner {
                            naga::TypeInner::Image { .. } => target.texture = Some(next(1)),
                            naga::TypeInner::Sampler { .. } => {
                                target.sampler = Some(msl::BindSamplerTarget::Resource(next(2)));
                            }
                            _ => target.buffer = Some(next(0)),
                        }
                        target.mutable = match global.space {
                            naga::AddressSpace::Storage { access } => {
                                access.contains(naga::StorageAccess::STORE)
                            }
                            _ => target.texture.is_some(),
                        };
                        resources.resources.insert(binding, target);
                    }
                    resources.sizes_buffer = Some(slots[0]);
                    let (written, checked) = naga::back::pipeline_constants::process_overrides(
                        &module,
                        &info,
                        Some((entry.stage, &entry.name)),
                        &constants,
                    )
                    .unwrap_or_else(|error| panic!("{what}: {error}"));
                    let options = msl::Options {
                        lang_version: (2, 1),
                        fake_missing_bindings: false,
                        per_entry_point_map: [(entry.name.clone(), resources)].into(),
                        ..msl::Options::default()
                    };
                    let only = msl::PipelineOptions {
                        entry_point: Some((entry.stage, entry.name.clone())),
                        ..msl::PipelineOptions::default()
                    };
                    let (text, names) = msl::write_string(&written, &checked, &options, &only)
                        .unwrap_or_else(|error| panic!("{what}: {error}"));
                    for name in names.entry_point_names {
                        let name = name.unwrap_or_else(|error| panic!("{what}: {error}"));
                        assert!(text.contains(&name), "{what}");
                    }
                }
            }
        });
    }

    /// They are compiled without the counters `wgpu` puts into loops against those without an end (`module` in pipelines.rs), so each has to
    /// count its own steps up to a limit.
    #[test]
    fn all_loops_come_to_an_end() {
        let mut count = 0;
        for program in ALL.iter().copied().flatten() {
            for line in (program.text(true) + &program.text_with_rays()).lines() {
                let code = line.split("//").next().unwrap_or_default().trim();
                let words = || code.split(|letter: char| !letter.is_alphanumeric() && letter != '_');
                assert!(!words().any(|word| word == "loop"), "{}: {code}", program.name);
                if words().any(|word| word == "while") {
                    // the clouds sort their four layers with it, and each step takes one off
                    assert_eq!(code, "while (at > 0u) {", "{}", program.name);
                }
                let Some(head) = code.strip_prefix("for (var ") else {
                    assert!(!words().any(|word| word == "for"), "{}: {code}", program.name);
                    continue;
                };
                count += 1;
                let counter = words().nth(3).unwrap_or_default();
                let parts: Vec<&str> = head.split(';').map(str::trim).collect();
                assert_eq!(parts.len(), 3, "{}: {code}", program.name);
                let up_to = [" < ", " <= "].map(|than| format!("{counter}{than}"));
                assert!(up_to.iter().any(|limit| parts[1].starts_with(limit)), "{code}");
                let steps = ["++", " += 1.0", " *= 2u"].map(|step| format!("{counter}{step})"));
                assert!(steps.iter().any(|step| parts[2].starts_with(step)), "{code}");
            }
        }
        assert!(count > 100, "{count}");
    }

    /// The heads of all functions: names, kinds of the arguments and of the result.
    fn heads(module: &naga::Module) -> BTreeMap<String, Vec<String>> {
        let kind = |ty| {
            let ty = &module.types[ty];
            ty.name.clone().unwrap_or_else(|| format!("{:?}", ty.inner))
        };
        module
            .functions
            .iter()
            .map(|(_, function)| {
                let mut kinds: Vec<String> = function.arguments.iter().map(|it| kind(it.ty)).collect();
                kinds.push(function.result.as_ref().map_or(String::new(), |it| kind(it.ty)));
                (function.name.clone().unwrap_or_default(), kinds)
            })
            .collect()
    }

    #[test]
    fn what_stands_in_for_the_effects_has_the_same_functions() {
        for program in ALL.iter().copied().flatten() {
            let (with, without) = (parsed(program, true), parsed(program, false));
            let (with, without) = (heads(&with), heads(&without));
            for (name, kinds) in &without {
                assert_eq!(with.get(name), Some(kinds), "{name} of {}", program.name);
            }
        }
    }
}
