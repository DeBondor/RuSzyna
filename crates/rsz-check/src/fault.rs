// SPDX-License-Identifier: MPL-2.0
//! What can be wrong, and where it was found.

use std::sync::Arc;

use rsz_scenery::Includes;
use rsz_text::{Location, Phrase, Severity};

macro_rules! kinds {
    ($( $(#[$meta:meta])* $name:ident = $key:literal, $severity:ident; )*) => {
        /// The kind of a fault. Each has a title, an explanation and advice in every language: see [`crate::texts`].
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Kind { $( $(#[$meta])* $name, )* }

        impl Kind {
            /// All of them.
            pub const ALL: &[Self] = &[ $( Self::$name, )* ];

            /// Its name in JSON and in the keys of the texts. It never changes.
            pub fn key(self) -> &'static str {
                match self { $( Self::$name => $key, )* }
            }

            /// How bad it is, unless the finder knows better.
            pub fn severity(self) -> Severity {
                match self { $( Self::$name => Severity::$severity, )* }
            }
        }
    };
}

kinds! {
    /// A model which is asked for isn't there.
    MissingModel = "missing_model", Error;
    /// There is neither a material nor a texture of the name.
    MissingTexture = "missing_texture", Error;
    /// A sound which is asked for isn't there.
    MissingSound = "missing_sound", Error;
    /// A script which is asked for isn't there.
    MissingScript = "missing_script", Error;
    /// An included file isn't there.
    MissingInclude = "missing_include", Error;
    /// There is no `.fiz` of the vehicle.
    MissingVehicle = "missing_vehicle", Error;
    /// There is no `.mmd` of the vehicle.
    MissingAppearance = "missing_appearance", Error;
    /// There is nothing for the skin of a vehicle.
    MissingSkin = "missing_skin", Error;
    /// A timetable isn't there.
    MissingTimetable = "missing_timetable", Error;
    /// The profile of the rails isn't there: the usual one is drawn.
    MissingProfile = "missing_profile", Warning;
    /// A file of terrain isn't there.
    MissingTerrain = "missing_terrain", Error;
    /// A file of an animation isn't there.
    MissingAnimation = "missing_animation", Error;
    /// A picture for the launcher isn't there.
    MissingPicture = "missing_picture", Info;
    /// A document of a scenery isn't there.
    MissingDocument = "missing_document", Info;
    /// There is no such shader.
    MissingShader = "missing_shader", Error;
    /// A model has no submodel of the name.
    MissingSubmodel = "missing_submodel", Warning;
    /// There is no track of the name.
    MissingTrack = "missing_track", Error;
    /// There is no event of the name.
    MissingEvent = "missing_event", Error;
    /// There is no memory cell of the name.
    MissingCell = "missing_cell", Error;
    /// There is no model of the name in the scenery.
    MissingModelNode = "missing_model_node", Error;
    /// There is no sound of the name in the scenery.
    MissingSoundNode = "missing_sound_node", Error;
    /// There is no power source of the name.
    MissingPowerSource = "missing_power_source", Error;
    /// There is no span of the overhead line of the name.
    MissingWire = "missing_wire", Warning;
    /// There is nothing of the name to show or to hide.
    MissingNode = "missing_node", Error;
    /// A model can't be read.
    BrokenModel = "broken_model", Error;
    /// A texture can't be read.
    BrokenTexture = "broken_texture", Error;
    /// Something is odd about a texture.
    OddTexture = "odd_texture", Warning;
    /// A texture of a kind which the original reads and RuSzyna doesn't.
    UnsupportedTexture = "unsupported_texture", Error;
    /// A material has nothing in it.
    EmptyMaterial = "empty_material", Error;
    /// A timetable can't be read to its end.
    BrokenTimetable = "broken_timetable", Error;
    /// A file can't be opened or read.
    Unreadable = "unreadable", Error;
    /// The system or the rules of paths keep a file out of the game.
    HiddenFile = "hidden_file", Warning;
    /// Something in the archive of an add-on which isn't installed, or not as it was packed.
    Package = "package", Warning;
    /// A fault in the text of a file, told by its parser.
    Text = "text", Warning;
    /// Several events have one name.
    RepeatedEvent = "repeated_event", Warning;
    /// Several things of one kind in a scenery have one name: only the last is found by it.
    RepeatedName = "repeated_name", Warning;
    /// The comparison of an event is off.
    ComparisonOff = "comparison_off", Warning;
    /// The test of tracks always passes.
    IdleTrackTest = "idle_track_test", Warning;
    /// Sections inside of each other in a circle.
    SectionLoop = "section_loop", Error;
    /// Something is out of the reach of the world.
    OutsideWorld = "outside_world", Error;
    /// The speed limit of a curve is more than a vehicle survives there.
    TrackTooFast = "track_too_fast", Warning;
    /// A straight track leans to one side along all of it.
    CantOnStraight = "cant_on_straight", Warning;
    /// A track leans more than any rules allow.
    CantTooHigh = "cant_too_high", Warning;
    /// A very tight curve with the speed limit of a line.
    TightCurve = "tight_curve", Warning;
    /// The unevenness of a track is more than any track has.
    TrackUneven = "track_uneven", Warning;
    /// Two tracks nearly meet, but not so nearly that they are joined.
    BrokenJoint = "broken_joint", Error;
    /// Two joined tracks meet at an angle instead of smoothly.
    TrackKink = "track_kink", Warning;
    /// The vertical gradient jumps abruptly where two tracks meet.
    GradeJump = "grade_jump", Warning;
    /// The cant jumps at a joint without a ramp, or ramps too steeply.
    CantJump = "cant_jump", Warning;
    /// A vehicle placed at the start stands foul of a switch, short of its fouling point.
    VehicleFoul = "vehicle_foul", Warning;
    /// A curve without a speed limit, which takes vehicles slower than they go elsewhere. No defect by itself.
    CurveWithoutLimit = "curve_without_limit", Info;
    /// The vehicle doesn't take the load the scenery gives it.
    LoadNotTaken = "load_not_taken", Warning;
    /// A `.fiz` or an `.mmd` which nothing uses and which is no vehicle.
    HalfVehicle = "half_vehicle", Info;
}

impl Kind {
    /// The target is the name of something which isn't there, so its faults are put together by it.
    pub fn is_missing(self) -> bool {
        self.key().starts_with("missing_")
    }
}

/// What may have been meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hint {
    /// A name much like it exists in the place.
    Similar(String),
    /// A file of the name exists in another folder.
    Elsewhere(String),
}

/// Who needs what is looked for, and how a parser came to the line which names it.
#[derive(Clone, Copy)]
pub(crate) struct By<'b> {
    /// The vehicle or the scenery.
    pub name: &'b str,
    /// The includes which led to the file, if they are known.
    pub from: Option<&'b Includes>,
}

impl<'b> From<&'b str> for By<'b> {
    fn from(name: &'b str) -> Self {
        Self { name, from: None }
    }
}

/// A fault, once for every place and thing it is about.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    /// What is wrong.
    pub kind: Kind,
    /// How bad it is.
    pub severity: Severity,
    /// The file, as it is written on the disk, and the line; 0 for the file as a whole.
    pub at: Location,
    /// The files which include it, the nearest first, if the parser tells.
    pub included_from: Vec<Location>,
    /// What isn't there or isn't right. Of [`Kind::Text`] and the broken files: what the parser says, in English.
    pub target: String,
    /// What the parser says without the words, to say it in another language: see [`crate::texts::title_of`].
    pub phrase: Option<Phrase>,
    /// More about it: the folder it was looked for from, the model without the submodel. May be empty.
    pub detail: String,
    /// What may have been meant.
    pub hint: Option<Hint>,
    /// What needs it: vehicles, sceneries. A few of them, in order.
    pub users: Vec<String>,
    /// How many times it was come across.
    pub count: u32,
    /// The id of the layer the file is in; empty for a file no layer has.
    pub layer: Arc<str>,
}

impl Fault {
    /// A fault of the usual severity of its kind, without the rest.
    pub fn new(kind: Kind, at: Location, target: impl Into<String>) -> Self {
        Self {
            kind,
            severity: kind.severity(),
            at,
            included_from: Vec::new(),
            target: target.into(),
            phrase: None,
            detail: String::new(),
            hint: None,
            users: Vec::new(),
            count: 1,
            layer: "".into(),
        }
    }

    /// With more about it.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    /// With what needs it.
    pub fn user(mut self, user: impl Into<String>) -> Self {
        let user = user.into();
        if !user.is_empty() {
            self.users = vec![user];
        }
        self
    }

    /// With what needs it and the includes which led there.
    pub(crate) fn by<'b>(mut self, by: impl Into<By<'b>>) -> Self {
        let By { name, from } = by.into();
        if let Some(from) = from {
            self.included_from = from.iter().cloned().collect();
        }
        self.user(name)
    }

    /// With another severity.
    pub fn severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }
}
