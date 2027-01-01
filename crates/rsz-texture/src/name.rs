// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Texture.cpp (texture_bank::create, find_on_disk)

/// The extensions a texture is looked for with, the first found wins. The names in the files of the game say nothing of
/// what is on the disk: `skin.bmp` is mostly `skin.dds`. `.ktx` isn't among them any more (#1143).
pub const EXTENSIONS: [&str; 8] = ["dds", "ktx2", "tga", "png", "bmp", "jpg", "jpeg", "tex"];

/// What the letters after the colon of a texture's name ask for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traits {
    /// `s`: the texture isn't repeated along `u`.
    pub clamp_u: bool,
    /// `t`: the texture isn't repeated along `v`.
    pub clamp_v: bool,
    /// `r`: the texels are numbers, never to be scaled down (see [`crate::Options::with_traits`]).
    pub raw: bool,
    /// `#`: to be sharpened; also of a file whose name begins with this sign.
    pub sharpen: bool,
}

/// A name of a texture as a model or a material gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureName {
    /// The path in small letters, with forward slashes and without an extension.
    pub path: String,
    pub traits: Traits,
}

impl TextureName {
    /// Takes a name apart: `(path/)(#)name(.extension)(:traits)(|another texture)`.
    ///
    /// Names of pictures made by a program (`make:`, `internal_src:`) and names without a path give nothing.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.split('|').next()?;
        if name.starts_with("make:") || name.starts_with("internal_src:") {
            return None;
        }
        let (path, letters) = name.rsplit_once(':').unwrap_or((name, ""));
        let path = path.replace('\\', "/").to_lowercase();
        let path = without_extension(&path).trim_start_matches('/');
        if path.is_empty() {
            return None;
        }
        Some(Self {
            traits: Traits {
                clamp_u: letters.contains('s'),
                clamp_v: letters.contains('t'),
                raw: letters.contains('r'),
                sharpen: letters.contains('#') || path.starts_with('#') || path.contains("/#"),
            },
            path: path.to_owned(),
        })
    }
}

/// A dot in the name of a folder, or one the name of the file begins with, isn't that of an extension.
fn without_extension(path: &str) -> &str {
    let start = path.rfind('/').map_or(0, |slash| slash + 1);
    match path.rfind('.') {
        Some(dot) if dot > start && !path[..=dot].ends_with("..") => &path[..dot],
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(name: &str) -> String {
        TextureName::parse(name).unwrap().path
    }

    #[test]
    fn paths() {
        assert_eq!(
            path("Dynamic\\PKP\\EP07_v1\\Skin.BMP"),
            "dynamic/pkp/ep07_v1/skin"
        );
        assert_eq!(path("/ep07.v2/skin"), "ep07.v2/skin");
        assert_eq!(path("a.dds|b.dds"), "a");
        assert_eq!(path("../x"), "../x");
        assert_eq!(path("Żuraw.tga"), "żuraw");
        for none in ["", "/", ":s", "|a", "make:scripts/sign?a=1", "internal_src:x"] {
            assert_eq!(TextureName::parse(none), None, "{none}");
        }
    }

    #[test]
    fn traits() {
        let traits = |name: &str| TextureName::parse(name).unwrap().traits;
        assert_eq!(traits("a.tga"), Traits::default());
        assert_eq!(
            traits("a.tga:st"),
            Traits {
                clamp_u: true,
                clamp_v: true,
                ..Traits::default()
            }
        );
        assert_eq!(
            traits("a:r"),
            Traits {
                raw: true,
                ..Traits::default()
            }
        );
        assert!(traits("signs/#w1").sharpen && traits("#w1").sharpen && traits("w1:#").sharpen);
        assert!(!traits("w#1").sharpen);
        assert_eq!(path("a.tga:st"), "a");
    }
}
