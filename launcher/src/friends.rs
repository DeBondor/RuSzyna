// SPDX-License-Identifier: MPL-2.0
//! What friends see in Discord while the player is in the launcher, and the way from there to them. While the game runs it tells
//! them itself, and the launcher keeps silent.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::{App, Entity, Window};
use rsz_discord::{Activity, Config, Event, Line, Picture, Presence};
use rsz_launcher_core::launcher::Request;
use rsz_launcher_core::text::Language;

use crate::ask::ask;
use crate::desk::{Desk, Game, Screen};
use crate::text::raw;
use crate::theme::look;

/// So often is looked at what the player does.
const LOOK: Duration = Duration::from_secs(1);

/// What there is to tell of the player.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    /// Friends may see something, and nothing else tells them.
    pub shows: bool,
    /// Friends may come, and the player may go to them.
    pub joins: bool,
    /// The language of the player.
    pub language: Language,
    /// Where they are.
    pub screen: Screen,
    /// The drive which is chosen, in a line.
    pub drive: String,
    /// The vehicle of it: `EU07`.
    pub vehicle: String,
}

impl Moment {
    /// How things are. Nothing before the settings of the player are known, and before they answered the first questions.
    pub fn of(desk: &Desk, cx: &App) -> Option<Self> {
        let is_on = |id: &str| desk.setting(id).and_then(serde_json::Value::as_bool);
        let (shows, joins) = (is_on("general.discord")?, is_on("general.discord_joins")?);
        if desk.state.ready().is_none_or(|state| state.first_start) {
            return None;
        }
        let language = look(cx).language;
        let joined = |parts: [&str; 2]| {
            let parts: Vec<&str> = parts.into_iter().filter(|part| !part.trim().is_empty()).collect();
            parts.join(" · ")
        };
        let duty = desk.duty();
        let drive = match duty {
            Some(entry) => joined([entry.number.as_deref().unwrap_or_default(), &entry.title]),
            None => {
                let (scenery, train) = desk.choice.titles(language);
                joined([&scenery, &train])
            }
        };
        Some(Self {
            shows: shows && !matches!(desk.game, Game::Running { .. }),
            joins: shows && joins,
            language,
            screen: desk.screen,
            drive,
            vehicle: duty.map(|entry| entry.duty.series.clone()).unwrap_or_default(),
        })
    }
}

/// What is shown at this moment. `began` is since when the launcher is open, in seconds since 1970.
pub fn activity(moment: &Moment, config: &Config, began: u64) -> Activity {
    let (key, tells_drive) = match moment.screen {
        Screen::Home => ("discord.home", true),
        Screen::Drive => ("discord.drive", true),
        Screen::Train => ("discord.train", true),
        Screen::Together => ("discord.together", false),
        Screen::Learn => ("discord.learn", false),
        Screen::Log => ("discord.log", false),
        Screen::Addons => ("discord.addons", false),
        Screen::Settings => ("discord.settings", false),
        Screen::Help => ("discord.help", false),
    };
    let drive = tells_drive.then_some(moment.drive.trim());
    let drive = drive.filter(|drive| !drive.is_empty());
    let logo = Picture {
        name: config.logo.clone(),
        text: "RuSzyna".to_owned(),
        link: None,
    };
    // the vehicle, with our own sign in its corner
    let art = drive.and_then(|_| config.art(&moment.vehicle));
    let (large, small) = match art {
        Some(art) => {
            let vehicle = Picture {
                name: art.picture.clone(),
                text: moment.vehicle.clone(),
                link: art.page.clone(),
            };
            (vehicle, Some(logo))
        }
        None => (logo, None),
    };
    Activity {
        details: Some(Line::plain(raw(moment.language, key))),
        state: drive.map(Line::plain),
        began: Some(began),
        large: Some(large),
        small,
        cover: Some(config.cover.clone()),
        buttons: config.buttons(moment.language == Language::Polish),
        ..Activity::default()
    }
}

/// Tells friends what the player does as long as the window is there.
pub fn follow(desk: &Entity<Desk>, window: &Window, cx: &App) {
    let Some(mut presence) = Presence::of_program() else {
        return;
    };
    let began = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let desk = desk.downgrade();
    window
        .spawn(cx, async move |cx| {
            let mut told = None;
            // whether Discord may open the launcher, as the system was told last
            let mut opens = None;
            loop {
                cx.background_executor().timer(LOOK).await;
                let Ok(moment) = desk.read_with(cx, Moment::of) else {
                    return;
                };
                let Some(moment) = moment else { continue };
                if opens != Some(moment.joins) {
                    opens = Some(moment.joins);
                    let application = presence.config().application.clone();
                    let request = Request::DiscordLink {
                        application,
                        opens: moment.joins,
                    };
                    let asked = desk.update(cx, |desk, cx| {
                        // when it can't be told, the player opens the launcher as ever
                        ask(&desk.backend(), request, cx, |_, _, _| ());
                    });
                    if asked.is_err() {
                        return;
                    }
                }
                if presence.allow(moment.shows, moment.joins) {
                    told = None;
                }
                if presence.is_on() && told.as_ref() != Some(&moment) {
                    presence.show(activity(&moment, presence.config(), began));
                    told = Some(moment);
                }
                for event in presence.events() {
                    let Event::Join(way) = event else { continue };
                    let shown = desk.update_in(cx, |desk, window, cx| {
                        // the player clicked in another program, and has to see what became of it
                        window.activate_window();
                        desk.invited(&way, cx);
                    });
                    if shown.is_err() {
                        return;
                    }
                }
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config::read(
            r#"
            application = "123456789012345678"
            logo = "ruszyna"
            cover = "cover"
            [vehicles]
            EU07 = { picture = "eu07", page = "https://example.org/eu07" }
            "#,
        )
        .unwrap()
    }

    #[test]
    fn a_place_is_told_with_the_drive_which_is_chosen_there() {
        let moment = Moment {
            screen: Screen::Drive,
            drive: "Os 101 · Testowo – Próbowice".into(),
            vehicle: "EU07".into(),
            language: Language::Polish,
            ..Moment::default()
        };
        let shown = activity(&moment, &config(), 5);
        assert_eq!(shown.details, Some(Line::plain("Planuje jazdę")));
        assert_eq!(shown.state, Some(Line::plain("Os 101 · Testowo – Próbowice")));
        assert_eq!(shown.began, Some(5));
        let name = |picture: &Option<Picture>| picture.as_ref().map(|picture| picture.name.clone());
        assert_eq!(
            (name(&shown.large), name(&shown.small)),
            (Some("eu07".into()), Some("ruszyna".into()))
        );

        // the settings have nothing to do with a train
        let moment = Moment {
            screen: Screen::Settings,
            language: Language::English,
            ..moment
        };
        let shown = activity(&moment, &config(), 5);
        assert_eq!(shown.details, Some(Line::plain("In the settings")));
        assert_eq!(shown.state, None);
        assert_eq!(
            (name(&shown.large), name(&shown.small)),
            (Some("ruszyna".into()), None)
        );
    }

    #[test]
    fn every_place_has_its_words() {
        for screen in Screen::ALL {
            for language in [Language::Polish, Language::English] {
                let moment = Moment {
                    screen,
                    language,
                    ..Moment::default()
                };
                let shown = activity(&moment, &config(), 0);
                assert!(shown.details.is_some_and(|line| !line.text.is_empty()));
                assert_eq!(shown.state, None);
            }
        }
    }
}
