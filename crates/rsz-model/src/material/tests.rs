// SPDX-License-Identifier: MPL-2.0
use rsz_text::{Diagnostics, MemoryFiles, NoFiles, Reader, Severity};

use super::*;

fn read(text: &str) -> (MaterialFile, Vec<(Severity, u32)>) {
    let diagnostics = Diagnostics::default();
    let file = MaterialFile::read(Reader::from_text(&NoFiles, "", "test.mat", text, &diagnostics));
    let faults = diagnostics
        .list()
        .iter()
        .map(|fault| (fault.severity, fault.at.line))
        .collect();
    (file, faults)
}

fn good(text: &str) -> MaterialFile {
    let (file, faults) = read(text);
    assert_eq!(faults, []);
    file
}

fn at(season: Season, weather: Weather) -> Conditions {
    Conditions {
        season,
        weather,
        snow_textures: true,
    }
}

fn diffuse(file: &MaterialFile, conditions: &Conditions) -> String {
    let material = file.resolve(conditions, None);
    material
        .texture(0, "diffuse")
        .map_or(String::new(), |texture| texture.names.join("+"))
}

#[test]
fn plain_material_is_read() {
    let file = good(
        "// a comment
         texture1: Folder\\Wall,1.dds
         texture_normalmap: wall_n
         param2: 0.5 1 -2e1\n param_glow: 1 2 3 4;
         shader: normalmap  opacity: 0.25 selfillum: 2 glossiness: 30 shadow_rank: 2 size: 4.5 3",
    );
    let material = file.resolve(&Conditions::default(), None);
    assert_eq!(material.texture(0, "").unwrap().names, ["folder/wall,1.dds"]);
    assert_eq!(
        material.texture(1, "normalmap").unwrap().slot,
        Slot::Named("normalmap".into())
    );
    assert_eq!(
        material.params,
        [
            (Slot::Number(1), Vec4::new(0.5, 1.0, -20.0, 0.0)),
            (Slot::Named("glow".into()), Vec4::new(1.0, 2.0, 3.0, 4.0))
        ]
    );
    assert_eq!(material.shader.as_deref(), Some("normalmap"));
    assert_eq!(
        (material.opacity, material.self_illumination),
        (Some(0.25), Some(2.0))
    );
    assert_eq!((material.glossiness, material.shadow_rank), (30.0, 2));
    assert_eq!(material.size, Some(Vec2::new(4.5, 3.0)));
    assert_eq!(material.opacity_or_guess(true), 0.25);
    assert!(!file.depends_on_season() && !file.depends_on_weather() && !file.is_empty());

    let empty = good(" // nothing");
    assert!(empty.is_empty());
    assert_eq!(empty.resolve(&Conditions::default(), None), Material::default());
    let guesses = [true, false].map(|alpha| Material::default().opacity_or_guess(alpha));
    assert_eq!(guesses, [0.0, 0.5]);
}

#[test]
fn seasons_and_weathers_override_by_their_priority() {
    // the general one comes last, so that it isn't the order which decides
    let file = good(
        "snow: { texture1: snow opacity: 0.1 winter: { texture1: both } }
         winter: { texture1: winter param1: 9 9 9 9\n shader: ice texture1: later rain: { texture1: slush } }
         texture1: any opacity: 0.5 param1: 1 1 1 1\n shader: plain opacity: 0.7",
    );
    use {Season::*, Weather::*};
    for (season, weather, texture) in [
        (Summer, Clear, "any"),
        (Summer, Snow, "snow"),
        (Winter, Clear, "winter"),
        (Winter, Snow, "both"),
        (Winter, Rain, "slush"),
        (Autumn, Rain, "any"),
    ] {
        assert_eq!(
            diffuse(&file, &at(season, weather)),
            texture,
            "{season:?} {weather:?}"
        );
    }
    let mut conditions = at(Winter, Snow);
    let snowing = file.resolve(&conditions, None);
    assert_eq!(
        (snowing.opacity, snowing.shader.as_deref()),
        (Some(0.1), Some("ice"))
    );
    assert_eq!(snowing.params, [(Slot::Number(0), Vec4::splat(9.0))]);
    conditions.snow_textures = false;
    let without = file.resolve(&conditions, None);
    assert_eq!(
        (without.opacity, diffuse(&file, &conditions)),
        (Some(0.5), "winter".into())
    );
    assert!(file.depends_on_season() && file.depends_on_weather());
    // the weather goes before the season, and of two for the same the first holds
    let both = good("winter: { opacity: 0.2 } rain: { opacity: 0.3 } param1: 1\n param1: 2\n opacity: 1");
    let resolved = both.resolve(&at(Winter, Rain), None);
    assert_eq!((resolved.opacity, resolved.params[0].1.x), (Some(0.3), 1.0));
    // a season in a weather counts as well
    let nested = good("rain: { autumn: { texture1: leaves } }");
    assert!(nested.depends_on_season());
}

#[test]
fn variants_are_kept_and_sets_are_picked_from() {
    struct Last;
    impl RandomSource for Last {
        fn below(&mut self, count: usize) -> usize {
            count - 1
        }
    }
    let file = good(
        "texture1_variants: [ a B c ] texture_normals_variants: [ x y ] texture3: [ k l ] opacity: [ 0 1 ]",
    );
    let material = file.resolve(&Conditions::default(), None);
    assert_eq!((material.variants(), material.default_shader()), (3, None));
    let shown = |variant: u32| {
        let names = material
            .textures
            .iter()
            .map(|texture| material.texture_name(texture, variant));
        names.collect::<Vec<_>>().join(" ")
    };
    // the variants begin anew for all textures at once
    assert_eq!([0, 1, 2, 3].map(shown), ["a x k", "b y k", "c x k", "a x k"]);
    let picked = file.resolve(&Conditions::default(), Some(&mut Last));
    assert_eq!(
        (&picked.textures[2].names[..], picked.opacity),
        (&["l".to_owned()][..], Some(1.0))
    );
    assert_eq!(picked.textures[0].names.len(), 3);
}

#[test]
fn shader_by_default_goes_by_the_textures() {
    let default = |text: &str| good(text).resolve(&Conditions::default(), None).default_shader();
    assert_eq!(default("opacity: 1"), Some(DefaultShader::Colour));
    assert_eq!(default("texture_diffuse: a"), Some(DefaultShader::Textured));
    assert_eq!(
        default("texture1: a texture_normals: b"),
        Some(DefaultShader::NormalMapped)
    );
    assert_eq!(default("texture1: a texture2: b texture3: c"), None);
    assert_eq!(
        Material::of_texture("wall").default_shader(),
        Some(DefaultShader::Textured)
    );
}

#[test]
fn faults_are_told_and_the_rest_is_read() {
    use Severity::{Error, Warning};
    let any = |text: &str| {
        let (file, faults) = read(text);
        (diffuse(&file, &Conditions::default()), faults)
    };
    // keys nobody knows go with their value
    assert_eq!(any("texutre2: x\ntexture1: a"), ("a".into(), vec![(Warning, 1)]));
    // blocks too, and what is in them
    assert_eq!(
        any("\nstorm: { texture1: x hail: { a b } c d }\ntexture1: a"),
        ("a".into(), vec![(Warning, 2)])
    );
    assert_eq!(any("cloudy: { texture1: x } texture1: a"), ("a".into(), vec![]));
    // a bracket which touches the next key doesn't close the block, as in the original
    let (file, faults) = read("winter: { texture1: w\n}texture1: a");
    assert_eq!(faults, [(Warning, 2), (Warning, 2)]);
    assert_eq!(diffuse(&file, &Conditions::default()), "");
    // one too many ends the file
    assert_eq!(any("texture1: a } opacity: 1"), ("a".into(), vec![(Warning, 1)]));
    assert_eq!(
        any("texture9: x\ntexture0: x\nparam4: 1\ntexture1: a").1,
        [(Error, 1), (Error, 2), (Error, 3)]
    );
    assert_eq!(
        any("texture99999999999999999999: x texture: y texture1: a").1,
        [(Error, 1), (Warning, 1)]
    );
    assert_eq!(
        any("opacity: thick\nwinter: 3\ntexture1: a"),
        ("a".into(), vec![(Error, 1), (Error, 2)])
    );
    assert_eq!(
        any("param1: 1 2 3 4 5\ntexture1: a"),
        ("a".into(), vec![(Warning, 1)])
    );
    assert_eq!(any("texture1: [ ]").1, [(Error, 1)]);
    let deep = "winter: { ".repeat(20) + "texture1: x " + &"} ".repeat(20) + "texture1: a";
    assert_eq!(any(&deep), ("a".into(), vec![(Error, 1)]));
}

#[test]
fn names_lose_what_the_original_takes_off() {
    for (name, file) in [
        ("Tex\\Wall.dds", "tex/wall"),
        ("//wall", "wall"),
        ("wall.v2/door", "wall.v2/door"),
        ("wall.v2/door.tga", "wall.v2/door"),
        ("dir/.hidden", "dir/.hidden"),
        ("..", ".."),
        ("a|b", "a"),
        ("ŁÓDŹ.mat", "łódź"),
        ("", ""),
    ] {
        assert_eq!(material_name(name), MaterialName::File(file.into()), "{name}");
    }
    let made = "make:scripts/sign.lua?a=B";
    assert_eq!(material_name(made), MaterialName::Generated(made.into()));
}

#[test]
fn file_is_found_where_the_original_looks() {
    let mut files = MemoryFiles::default();
    files.insert("models/a/wall.mat", "texture1: near");
    files.insert("textures/wall.mat", "texture1: far");
    let find = |folder: &str, name: &str| {
        let found = MaterialFile::find(&files, folder, name, &Diagnostics::default()).unwrap();
        found.map(|(path, file)| (path, diffuse(&file, &Conditions::default())))
    };
    assert_eq!(
        find("models/a/", "wall"),
        Some(("models/a/wall".into(), "near".into()))
    );
    assert_eq!(
        find("models/b/", "wall"),
        Some(("textures/wall".into(), "far".into()))
    );
    assert_eq!(find("", "door"), None);
}

#[test]
fn skins_come_from_one_name() {
    let files = ["dynamic/x/et22,1.mat", "textures/et22,2.dds", "et22,4.png"];
    let find = |name: &str| Skins::find("dynamic/x/", name, |path| files.contains(&path)).names;
    assert_eq!(find("ET22"), ["dynamic/x/et22,1", "textures/et22,2"]);
    assert_eq!(find("eu07"), ["eu07"]);
    assert_eq!(find("a||b|c|d|e"), ["a", "b", "c", "d"]);
    assert_eq!(find("tabl/make:sign?x"), ["make:sign?x"]);
}
