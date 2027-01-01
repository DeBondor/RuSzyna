// SPDX-License-Identifier: MPL-2.0
//! The people of the installation the players look like: who is which of them, and those which are on the card.
//!
//! What somebody wears follows from what they do in the session: who couples wagons has a vest, who sends trains off a suit, and all others
//! what people wear who wait on a platform.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_model::Surface;
use rsz_net::roles::Role;
use rsz_render::ModelId;
use rsz_render::avatar::{Avatar, Figure};
use rsz_render::frame::{Instance, Surrounding};
use rsz_text::Diagnostics;
use rsz_vfs::Vfs;

use crate::content::materials::Materials;
use crate::content::models::{LoadedModel, Purpose, load};

/// The folders of the people and of their textures.
const MODELS: &str = "models/posers/";
const TEXTURES: &str = "textures/posers/";
/// Whose bones those get who wear clothes in which none are found.
const LENDER: &str = "casual22";

/// A person of the installation: the name of the model, and of a texture for it if it isn't its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    model: &'static str,
    texture: Option<&'static str>,
}

const fn look(model: &'static str) -> Look {
    Look { model, texture: None }
}

const fn vest(model: &'static str, texture: &'static str) -> Look {
    Look {
        model,
        texture: Some(texture),
    }
}

/// Those in high-visibility vests.
const VESTS: [Look; 4] = [
    vest("casual32", "mikol_2"),
    vest("sport9", "mikol_4"),
    vest("sport11", "mikol_1"),
    vest("sport4", "mikol_3"),
];
/// Those in suits.
const SUITS: [Look; 6] = [
    look("business03"),
    look("business06"),
    look("business01"),
    look("business02"),
    look("business07"),
    look("business04"),
];
/// Everybody else. Who come after each other are not alike.
const PLAIN: [Look; 24] = [
    look("casual08"),
    look("casual15"),
    look("female8"),
    look("casual22"),
    look("casual30"),
    look("casual09"),
    look("casual26"),
    look("female3"),
    look("casual05"),
    look("casual13"),
    look("casual25"),
    look("casual14"),
    look("casual28"),
    look("casual11"),
    look("casual24"),
    look("casual06"),
    look("casual33"),
    look("casual18"),
    look("casual17"),
    look("casual27"),
    look("casual03"),
    look("casual29"),
    look("casual23"),
    look("sport7"),
];

impl Look {
    /// What somebody looks like who has this number among the players.
    pub fn of(role: Role, number: u32) -> Self {
        let all: &[Self] = match role {
            Role::Shunter => &VESTS,
            Role::Conductor | Role::Dispatcher => &SUITS,
            Role::Passenger | Role::Driver | Role::Moderator => &PLAIN,
        };
        all[number as usize % all.len()]
    }

    /// The name of the model for the renderer.
    pub fn name(&self) -> String {
        format!("person/{}/{}", self.model, self.texture.unwrap_or_default())
    }

    /// Reads the two models of the person and finds the bones in them. The triangles are in the second one alone.
    pub fn read(
        &self,
        files: &Vfs,
        materials: &Materials,
        diagnostics: &Diagnostics,
    ) -> Result<(Figure, LoadedModel), String> {
        let read = |name: &str, end: &str| {
            let path = format!("{MODELS}{name}_{end}");
            let purpose = Purpose::Vehicle(&|_| false);
            load(files, materials, &path, TEXTURES, purpose, diagnostics).map_err(|error| error.to_string())
        };
        let (mut standing, sitting) = (read(self.model, "st")?, read(self.model, "se")?);
        if let Some(texture) = self.texture {
            let found = materials.find(TEXTURES, texture);
            if found.is_none() {
                return Err(format!("{TEXTURES}{texture} is not there"));
            }
            let model = standing.model.to_change();
            let all: Vec<_> = model.iter().map(|(id, _)| id).collect();
            for id in all {
                if matches!(model[id].surface, Surface::Material(_)) {
                    model[id].surface = Surface::Material(texture.to_owned());
                }
            }
            standing.materials = vec![(texture.to_owned(), found)];
        }
        let mut figure = match Figure::new(&standing.model, &sitting.model) {
            Ok(figure) => figure,
            Err(_) => {
                let like = [read(LENDER, "st")?, read(LENDER, "se")?];
                Figure::like(&standing.model, &sitting.model, [&like[0].model, &like[1].model])
                    .map_err(|error| format!("{}: {error}", self.model))?
            }
        };
        let rigged = std::mem::take(&mut figure.rigged);
        Ok((figure, standing.with_model(rigged)))
    }
}

/// Somebody on their way to the card, or there.
enum Kept {
    Asked,
    There(ModelId, Arc<Figure>),
    /// Nothing can be made of them.
    Lost,
}

/// The people who are on the card, or on their way.
#[derive(Default)]
pub struct Figures {
    kept: HashMap<Look, Kept>,
    /// What everybody was drawn as last: they go on so until another one is there for them.
    last: HashMap<u64, Look>,
    /// So many at the end of the instances of the stage are people.
    pub(super) drawn: usize,
}

impl Figures {
    /// Asks for somebody who will be needed: true if they weren't yet.
    pub(super) fn want(&mut self, look: Look) -> bool {
        let is_new = !self.kept.contains_key(&look);
        if is_new {
            self.kept.insert(look, Kept::Asked);
        }
        is_new
    }

    /// Takes somebody who was read, or that they can't be.
    pub(super) fn put(&mut self, look: Look, made: Option<(ModelId, Figure)>) {
        let kept = made.map_or(Kept::Lost, |(model, figure)| Kept::There(model, Arc::new(figure)));
        self.kept.insert(look, kept);
    }

    /// Who is to be drawn as what: an instance, or nothing while they are on their way. Whom the installation has no people for stay in
    /// `simple`.
    pub(super) fn draw(
        &mut self,
        people: &[(Avatar, Look)],
        into: &mut Vec<Instance>,
        simple: &mut Vec<Avatar>,
    ) {
        self.last
            .retain(|id, _| people.iter().any(|(avatar, _)| avatar.id == *id));
        for (avatar, look) in people {
            let look = match (self.kept.get(look), self.last.get(&avatar.id)) {
                (Some(Kept::Asked) | None, Some(last)) => last,
                _ => look,
            };
            match self.kept.get(look) {
                Some(Kept::There(model, figure)) => {
                    into.push(Instance {
                        pose: Some(figure.pose(&avatar.motion, avatar.time).into()),
                        place: if avatar.inside {
                            Surrounding::Inside
                        } else {
                            Surrounding::Open
                        },
                        ..Instance::new(avatar.id, *model, avatar.transform)
                    });
                    self.last.insert(avatar.id, *look);
                }
                Some(Kept::Lost) => simple.push(*avatar),
                Some(Kept::Asked) | None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn whoever_works_on_the_line_is_dressed_for_it_and_neighbours_are_not_alike() {
        let roles = [
            Role::Passenger,
            Role::Driver,
            Role::Shunter,
            Role::Conductor,
            Role::Dispatcher,
            Role::Moderator,
        ];
        for role in roles {
            let looks: Vec<Look> = (1..=4).map(|number| Look::of(role, number)).collect();
            assert_eq!(looks.iter().collect::<HashSet<_>>().len(), 4, "{role:?}");
            assert_eq!(looks[0], Look::of(role, 1));
        }
        assert!((0..9).all(|number| Look::of(Role::Shunter, number).texture.is_some()));
        assert!((0..9).all(|number| Look::of(Role::Conductor, number).model.starts_with("business")));
        let all: HashSet<String> = [&VESTS[..], &SUITS, &PLAIN]
            .concat()
            .iter()
            .map(Look::name)
            .collect();
        assert_eq!(all.len(), VESTS.len() + SUITS.len() + PLAIN.len());
    }

    #[test]
    fn nobody_is_drawn_until_they_are_there_and_whom_there_is_no_model_for_is_a_simple_person() {
        let mut figures = Figures::default();
        let [one, other] = [Look::of(Role::Driver, 1), Look::of(Role::Shunter, 1)];
        assert!(figures.want(one) && !figures.want(one));
        let people = [(Avatar::new(7, rsz_core::glam::DMat4::IDENTITY), one)];
        let (mut instances, mut simple) = (Vec::new(), Vec::new());
        figures.draw(&people, &mut instances, &mut simple);
        assert!(instances.is_empty() && simple.is_empty());
        figures.put(one, None);
        figures.draw(&people, &mut instances, &mut simple);
        assert_eq!((instances.len(), simple.len()), (0, 1));
        // they are a simple person until the other look is there, too
        figures.want(other);
        simple.clear();
        figures.draw(&[(people[0].0, other)], &mut instances, &mut simple);
        assert!(instances.is_empty() && simple.is_empty());
    }

    #[test]
    fn what_somebody_wears_is_drawn_from_a_set_by_the_seed_of_the_game() {
        use rsz_vfs::{Layer, LayerSource, Vfs};

        let worn = VESTS[0].texture.expect("a vest has a texture of its own");
        let folder = tempfile::tempdir().expect("a folder");
        let textures = folder.path().join(TEXTURES);
        std::fs::create_dir_all(&textures).expect("a folder in it");
        for name in ["a", "b", "c"] {
            std::fs::write(textures.join(format!("{name}.dds")), "").expect("a texture");
        }
        let set = format!("texture1: [ {TEXTURES}a {TEXTURES}b {TEXTURES}c ]");
        std::fs::write(textures.join(format!("{worn}.mat")), set).expect("a material");
        let layer = Layer::scan(LayerSource::installation(folder.path())).expect("a layer");
        let files = Vfs::new(vec![layer.into()]).expect("one layer");
        let drawn = |seed| {
            let materials = Materials::new(files.clone(), Default::default(), Arc::default()).with_seed(seed);
            let spec = materials.find(TEXTURES, worn).expect("it is there");
            spec.colour_texture().expect("one of them").to_owned()
        };
        assert_eq!((0..40).map(drawn).collect::<HashSet<_>>().len(), 3);
        assert_eq!(drawn(7), drawn(7));
    }

    #[test]
    #[ignore = "needs a MaSzyna installation"]
    fn everybody_of_the_wardrobe_is_in_the_installation() {
        let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(std::path::PathBuf::from) else {
            return;
        };
        let files = crate::content::files::mount(&game, None, None, false).expect("the installation");
        let diagnostics = Arc::<Diagnostics>::default();
        let materials =
            Materials::new(files.clone(), Default::default(), Arc::clone(&diagnostics)).with_seed(1);
        for look in [&VESTS[..], &SUITS, &PLAIN].concat() {
            let (figure, loaded) = look
                .read(&files, &materials, &diagnostics)
                .unwrap_or_else(|error| panic!("{look:?}: {error}"));
            assert!(
                (1.6..1.95).contains(&figure.height),
                "{look:?}: {} m",
                figure.height
            );
            assert!(
                loaded.materials.iter().all(|(_, spec)| spec.is_some()),
                "{look:?}"
            );
            assert!(figure.rigged.model.is_empty() && !loaded.model.is_empty());
        }
    }
}
