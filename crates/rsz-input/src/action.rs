// SPDX-License-Identifier: MPL-2.0
//! Everything a player can do: the commands of the simulator and what RuSzyna adds for a player with a body.

use crate::command::{Command, Group, Response, Target};
use crate::text::{Language, Text, Texts, texts as t};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

/// What the player is doing, which decides what a key means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    /// Sitting at the controls. The letters work the vehicle. A free camera belongs here too.
    Driving,
    /// On foot. W, A, S and D walk.
    Walking,
}

impl Context {
    /// Both contexts.
    pub const ALL: [Context; 2] = [Context::Driving, Context::Walking];

    /// The name in the files.
    pub fn name(self) -> &'static str {
        match self {
            Context::Driving => "driving",
            Context::Walking => "walking",
        }
    }

    /// What is shown to the player.
    pub fn text(self, language: Language) -> &'static str {
        match (self, language) {
            (Context::Driving, Language::English) => "At the controls",
            (Context::Driving, Language::Polish) => "Za pulpitem",
            (Context::Walking, Language::English) => "On foot",
            (Context::Walking, Language::Polish) => "Pieszo",
        }
    }
}

const DRIVING: &[Context] = &[Context::Driving];
const WALKING: &[Context] = &[Context::Walking];
const BOTH: &[Context] = &[Context::Driving, Context::Walking];

macro_rules! player_actions {
    ($($variant:ident $name:literal $response:ident $group:ident $contexts:ident
        $english:literal $polish:literal $english_long:literal $polish_long:literal;)*) => {
        /// What RuSzyna adds to the commands of MaSzyna: walking, talking and the windows of the game.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum PlayerAction {
            $(#[doc = $english_long] $variant,)*
        }

        impl PlayerAction {
            /// Every action.
            pub const ALL: &[PlayerAction] = &[$(PlayerAction::$variant,)*];

            /// The stable name, as binding files write it.
            pub fn name(self) -> &'static str {
                match self { $(PlayerAction::$variant => $name,)* }
            }

            fn response(self) -> Response {
                match self { $(PlayerAction::$variant => Response::$response,)* }
            }

            fn group(self) -> Group {
                match self { $(PlayerAction::$variant => Group::$group,)* }
            }

            fn contexts(self) -> &'static [Context] {
                match self { $(PlayerAction::$variant => $contexts,)* }
            }

            fn texts(self) -> Texts {
                match self { $(PlayerAction::$variant => t($english, $polish, $english_long, $polish_long),)* }
            }
        }
    };
}

player_actions! {
    Walk "walk" Value Walking WALKING "Walk" "Chodzenie"
        "Walks sideways and forward, each from -1 to 1." "Idzie w bok i do przodu, każde od -1 do 1.";
    Look "look" Value Walking WALKING "Look around" "Rozglądanie się"
        "Turns the head by the given distance." "Obraca głowę o podaną odległość.";
    WalkForward "walk_forward" Hold Walking WALKING "Walk forward" "Idź do przodu"
        "Walks forward while held." "Idzie do przodu, dopóki trzymasz klawisz.";
    WalkBack "walk_back" Hold Walking WALKING "Walk back" "Idź do tyłu"
        "Walks backward while held." "Idzie do tyłu, dopóki trzymasz klawisz.";
    WalkLeft "walk_left" Hold Walking WALKING "Step left" "Idź w lewo"
        "Steps to the left while held." "Idzie w lewo, dopóki trzymasz klawisz.";
    WalkRight "walk_right" Hold Walking WALKING "Step right" "Idź w prawo"
        "Steps to the right while held." "Idzie w prawo, dopóki trzymasz klawisz.";
    Run "run" Hold Walking WALKING "Run" "Biegnij"
        "Runs instead of walking while held." "Biegnie zamiast iść, dopóki trzymasz klawisz.";
    Jump "jump" Hold Walking WALKING "Jump" "Skocz"
        "Jumps." "Podskakuje.";
    Crouch "crouch" Hold Walking WALKING "Crouch" "Kucnij"
        "Crouches while held." "Kuca, dopóki trzymasz klawisz.";
    Use "use" Hold Walking WALKING "Use" "Użyj"
        "Uses what you look at: a door, a coupler, a seat, a switch." "Używa tego, na co patrzysz: drzwi, sprzęgu, fotela, zwrotnicy.";
    Sit "sit" Press Walking BOTH "Sit down or stand up" "Usiądź lub wstań"
        "Sits down on the nearest seat, or gets up from it." "Siada na najbliższym fotelu albo z niego wstaje.";
    ChangeView "change_view" Press View BOTH "Change the view" "Zmień widok"
        "Goes to the next view: from the eyes, from outside, from the track." "Przechodzi do następnego widoku: z oczu, z zewnątrz, znad toru.";
    ZoomIn "zoom_in" Repeat View BOTH "Zoom in" "Przybliż"
        "Narrows the view, to see further." "Zawęża widok, żeby widzieć dalej.";
    ZoomOut "zoom_out" Repeat View BOTH "Zoom out" "Oddal"
        "Widens the view." "Poszerza widok.";
    ToggleCursor "toggle_cursor" Press View BOTH "Show the mouse cursor" "Pokaż kursor myszy"
        "Changes between looking around and clicking on the controls." "Przełącza między rozglądaniem się a klikaniem w przyrządy.";
    PushToTalk "push_to_talk" Hold Radio BOTH "Talk" "Mów"
        "Sends your voice on the radio or to those near you while held." "Nadaje Twój głos przez radio lub do osób obok, dopóki trzymasz klawisz.";
    Chat "chat" Press Game BOTH "Chat" "Czat"
        "Opens the line for writing to other players." "Otwiera wiersz do pisania do innych graczy.";
    Map "map" Press Game BOTH "Map" "Mapa"
        "Shows or hides the map." "Pokazuje lub ukrywa mapę.";
    SceneryEvent0 "scenery_event_0" Press Game BOTH "Scenery action 0" "Akcja scenerii 0"
        "Runs what the author of the scenery put under key 0." "Uruchamia to, co autor scenerii przypisał do klawisza 0.";
    SceneryEvent1 "scenery_event_1" Press Game BOTH "Scenery action 1" "Akcja scenerii 1"
        "Runs what the author of the scenery put under key 1." "Uruchamia to, co autor scenerii przypisał do klawisza 1.";
    SceneryEvent2 "scenery_event_2" Press Game BOTH "Scenery action 2" "Akcja scenerii 2"
        "Runs what the author of the scenery put under key 2." "Uruchamia to, co autor scenerii przypisał do klawisza 2.";
    SceneryEvent3 "scenery_event_3" Press Game BOTH "Scenery action 3" "Akcja scenerii 3"
        "Runs what the author of the scenery put under key 3." "Uruchamia to, co autor scenerii przypisał do klawisza 3.";
    SceneryEvent4 "scenery_event_4" Press Game BOTH "Scenery action 4" "Akcja scenerii 4"
        "Runs what the author of the scenery put under key 4." "Uruchamia to, co autor scenerii przypisał do klawisza 4.";
    SceneryEvent5 "scenery_event_5" Press Game BOTH "Scenery action 5" "Akcja scenerii 5"
        "Runs what the author of the scenery put under key 5." "Uruchamia to, co autor scenerii przypisał do klawisza 5.";
    SceneryEvent6 "scenery_event_6" Press Game BOTH "Scenery action 6" "Akcja scenerii 6"
        "Runs what the author of the scenery put under key 6." "Uruchamia to, co autor scenerii przypisał do klawisza 6.";
    SceneryEvent7 "scenery_event_7" Press Game BOTH "Scenery action 7" "Akcja scenerii 7"
        "Runs what the author of the scenery put under key 7." "Uruchamia to, co autor scenerii przypisał do klawisza 7.";
    SceneryEvent8 "scenery_event_8" Press Game BOTH "Scenery action 8" "Akcja scenerii 8"
        "Runs what the author of the scenery put under key 8." "Uruchamia to, co autor scenerii przypisał do klawisza 8.";
    SceneryEvent9 "scenery_event_9" Press Game BOTH "Scenery action 9" "Akcja scenerii 9"
        "Runs what the author of the scenery put under key 9." "Uruchamia to, co autor scenerii przypisał do klawisza 9.";
    RecenterHead "recenter_head" Press View BOTH "Set the middle for the head" "Ustaw środek dla głowy"
        "With head tracking: takes the way your head is now for the middle." "Przy śledzeniu głowy: uznaje jej obecne położenie za środek.";
    Conductor "conductor" Press Walking WALKING "Conductor" "Konduktor"
        "Shows the doors of the train, its next stops and the signal to go." "Pokazuje drzwi pociągu, najbliższe postoje i sygnał odjazdu.";
}

impl PlayerAction {
    /// The number of the event of the scenery (`keyctrl0N` in the C++) the action runs.
    pub fn scenery_event(self) -> Option<u8> {
        let index = (self as usize).checked_sub(PlayerAction::SceneryEvent0 as usize)?;
        u8::try_from(index).ok().filter(|i| *i < 10)
    }
}

/// Anything a key, a button, an axis or a desk can give.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Action {
    /// A command of the simulator.
    Command(Command),
    /// An action of the player's body or of the game's windows.
    Player(PlayerAction),
}

impl From<Command> for Action {
    fn from(command: Command) -> Self {
        Action::Command(command)
    }
}

impl From<PlayerAction> for Action {
    fn from(action: PlayerAction) -> Self {
        Action::Player(action)
    }
}

impl Action {
    /// Every action, the commands first.
    pub fn all() -> impl Iterator<Item = Action> {
        let commands = Command::ALL.iter().map(|c| Action::Command(*c));
        commands.chain(PlayerAction::ALL.iter().map(|a| Action::Player(*a)))
    }

    /// The stable name.
    pub fn name(self) -> &'static str {
        match self {
            Action::Command(command) => command.name(),
            Action::Player(action) => action.name(),
        }
    }

    /// The action of a name.
    pub fn from_name(name: &str) -> Option<Self> {
        if let Some(command) = Command::from_name(name) {
            return Some(command.into());
        }
        let action = PlayerAction::ALL.iter().find(|a| a.name() == name)?;
        Some((*action).into())
    }

    /// The key under which translations find the name (`….name`) and the description (`….description`).
    pub fn text_key(self) -> String {
        format!("input.action.{}", self.name())
    }

    /// Name and description for the player.
    pub fn text(self, language: Language) -> Text {
        match self {
            Action::Command(command) => command.text(language),
            Action::Player(action) => action.texts().in_language(language),
        }
    }

    /// What the receiver does with a press, a repeat and a release.
    pub fn response(self) -> Response {
        match self {
            Action::Command(command) => command.info().response,
            Action::Player(action) => action.response(),
        }
    }

    /// What the action has to do with.
    pub fn group(self) -> Group {
        match self {
            Action::Command(command) => command.info().group,
            Action::Player(action) => action.group(),
        }
    }

    /// The contexts the action can be given in. The commands of a vehicle need a seat; coupling, the hand brake and the
    /// game itself work on foot too.
    pub fn contexts(self) -> &'static [Context] {
        use Command as C;
        match self {
            Action::Player(action) => action.contexts(),
            Action::Command(
                C::NearestCarCouplingIncrease
                | C::NearestCarCouplingDisconnect
                | C::NearestCarCouplerAdapterAttach
                | C::NearestCarCouplerAdapterRemove
                | C::ManualBrakeIncrease
                | C::ManualBrakeDecrease
                | C::FlashlightToggle,
            ) => BOTH,
            Action::Command(command) if command.info().target == Target::Simulation => BOTH,
            Action::Command(_) => DRIVING,
        }
    }

    /// Whether the action can be given in the context.
    pub fn works_in(self, context: Context) -> bool {
        self.contexts().contains(&context)
    }

    /// Whether a key or a button can give the action. The others need a number (an axis) or contents (a menu).
    pub fn takes_keys(self) -> bool {
        !matches!(self.response(), Response::Value | Response::Order)
    }

    /// Whether the action belongs to the debug mode of the original, and does nothing without it. RuSzyna has no such mode, so these aren't
    /// offered to the player; the clock is moved in the window of the weather.
    pub fn is_for_debugging(self) -> bool {
        use Command as C;
        matches!(
            self,
            Action::Command(
                C::TimeJumpLarge
                    | C::TimeJumpSmall
                    | C::DebugToggle
                    | C::VehicleMoveForwards
                    | C::VehicleMoveBackwards
                    | C::VehicleBoost
            )
        )
    }

    /// Whether an axis can give the action its position.
    pub fn takes_axes(self) -> bool {
        self.response() == Response::Value
    }

    /// Whether the action is a direction to move in, or another thing done while moving. Its key works whatever modifiers
    /// are held with it, as the movement keys of the C++ do.
    pub fn ignores_modifiers(self) -> bool {
        use Command as C;
        use PlayerAction as P;
        matches!(
            self,
            Action::Command(
                C::MoveLeft | C::MoveRight | C::MoveForward | C::MoveBack | C::MoveUp | C::MoveDown
            ) | Action::Player(
                P::WalkForward
                    | P::WalkBack
                    | P::WalkLeft
                    | P::WalkRight
                    | P::Run
                    | P::Jump
                    | P::Crouch
                    | P::ToggleCursor
            )
        )
    }
}

impl Serialize for Action {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for Action {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_name(&name).ok_or_else(|| D::Error::custom(format!("unknown action \"{name}\"")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_are_unique_and_lead_back() {
        let names: HashSet<_> = Action::all().map(Action::name).collect();
        assert_eq!(names.len(), Action::all().count());
        for action in Action::all() {
            assert_eq!(Action::from_name(action.name()), Some(action));
        }
    }

    #[test]
    fn every_action_has_a_name_and_a_description_in_both_languages() {
        for language in [Language::Polish, Language::English] {
            let mut names = HashSet::new();
            for action in Action::all() {
                let text = action.text(language);
                assert!(
                    names.insert(text.name),
                    "{} is the name of two actions",
                    text.name
                );
                assert!(text.name.chars().count() <= 60, "{}", text.name);
                assert!(text.description.ends_with('.'), "{}", text.description);
                for part in [text.name, text.description] {
                    assert!(!part.contains('{') && !part.contains("  "), "{part}");
                    assert!(part.chars().next().is_some_and(|c| !c.is_lowercase()), "{part}");
                }
            }
        }
        let same: Vec<_> = Action::all()
            .filter(|a| a.text(Language::Polish).description == a.text(Language::English).description)
            .collect();
        assert_eq!(same, []);
    }

    #[test]
    fn contexts_keep_driving_and_walking_apart() {
        assert!(!Action::from(Command::ReverserIncrease).works_in(Context::Walking));
        assert!(!Action::from(PlayerAction::WalkForward).works_in(Context::Driving));
        assert!(Action::from(Command::PauseToggle).works_in(Context::Walking));
        assert!(Action::from(PlayerAction::Chat).works_in(Context::Driving));
        assert!(Action::all().all(|a| !a.contexts().is_empty()));
    }

    #[test]
    fn scenery_events_are_numbered() {
        assert_eq!(PlayerAction::SceneryEvent0.scenery_event(), Some(0));
        assert_eq!(PlayerAction::SceneryEvent9.scenery_event(), Some(9));
        assert_eq!(PlayerAction::Map.scenery_event(), None);
    }
}
