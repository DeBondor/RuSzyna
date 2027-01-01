// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/material.cpp, model/materialdata.cpp,
// utilities/utilities.cpp
//! The names of materials, and where their files are.

/// The extensions of textures, in the order they are looked for. `.ktx` isn't among them any more (#1143).
pub const TEXTURE_EXTENSIONS: [&str; 7] = ["dds", "ktx2", "tga", "png", "bmp", "jpg", "tex"];

/// What a name stands for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MaterialName {
    /// A file, `.mat` or a texture: the name without an extension, in lower case, with `/` between the folders. See
    /// [`search_paths`] and [`MaterialFile::find`](crate::MaterialFile::find).
    File(String),
    /// A texture made by a script, `make:script?parameters`, or by the program itself, `internal_src:name`. The name is as it was
    /// given.
    Generated(String),
}

/// What a name in a model, or one given for a skin, stands for.
pub fn material_name(name: &str) -> MaterialName {
    if name.starts_with("make:") || name.starts_with("internal_src:") {
        return MaterialName::Generated(name.to_owned());
    }
    // the names after the first are those of further skins
    let name = name.split('|').next().unwrap_or_default().replace('\\', "/");
    let name = without_extension(&name).trim_start_matches('/');
    MaterialName::File(name.to_lowercase())
}

/// A dot in the name of a folder, at the beginning of the name and those of the folder above don't begin an extension.
fn without_extension(name: &str) -> &str {
    let start = name.rfind('/').map_or(0, |slash| slash + 1);
    match name.rfind('.') {
        Some(dot) if dot > start && !name[..=dot].ends_with("..") => &name[..dot],
        _ => name,
    }
}

/// Where the file of a material is looked for, without the extension: in the folder of the model or the vehicle (with a slash at
/// the end, or empty), by the name alone, and in the folder of the textures.
pub fn search_paths(folder: &str, name: &str) -> [String; 3] {
    [
        format!("{folder}{name}"),
        name.to_owned(),
        format!("textures/{name}"),
    ]
}

/// The materials a vehicle or a thing of the scenery puts in place of the replaceable skins, by the one name it is given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skins {
    /// The names for the skins from the first on, up to four, to be given to [`material_name`]. There is always one.
    pub names: Vec<String>,
}

impl Skins {
    /// Works the materials out of a name.
    ///
    /// - `a|b|c` are the skins one by one.
    /// - Otherwise it is a set of files, `name,1` to `name,4`, as far as they exist in the [`search_paths`]. `exists` is asked
    ///   with the extension.
    /// - Without such files the name is that of the first skin.
    pub fn find(folder: &str, name: &str, exists: impl Fn(&str) -> bool) -> Self {
        // a texture made by a script keeps its scheme though a template puts a folder before it
        let name = match name.find("/make:") {
            Some(slash) if !name.contains('|') => &name[slash + 1..],
            _ => name,
        };
        let names: Vec<String> = if name.contains('|') {
            let names = name.split('|').filter(|name| !name.is_empty());
            names.take(4).map(str::to_owned).collect()
        } else {
            let found = |number: u32| {
                let paths = search_paths(folder, &format!("{name},{number}").to_lowercase());
                paths.into_iter().find(|path| {
                    let mut extensions = std::iter::once("mat").chain(TEXTURE_EXTENSIONS);
                    extensions.any(|extension| exists(&format!("{path}.{extension}")))
                })
            };
            (1..=4).map_while(found).collect()
        };
        if names.is_empty() {
            return Self {
                names: vec![name.to_owned()],
            };
        }
        Self { names }
    }
}
