// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/phonepanel.cpp
//! The "Phone / tablet" page: switches the local server on or off, picks timetable or a cab screen and the network adapter, draws the
//! QR code as crisp vector rectangles without any GPU texture, and shows connection status and firewall hints.

use qrcodegen::{QrCode, QrCodeEcc};
use rsz_core::glam::{Vec2, Vec4};

use super::crypto;
use super::server::{LanAddress, PhoneSecrets};
use crate::screens::Ask;
use crate::screens::page::{inset, page, scrolled};
use crate::text::say_with;
use crate::ui::canvas::{Align, Rect};
use crate::ui::widgets::Look;
use crate::ui::{Id, ROW, Role, Ui, palette};

/// Quiet zone around the QR code in modules (ISO/IEC 18004 standard minimum is 4).
const QUIET: usize = 4;

/// UI selection state remembered across frames.
#[derive(Default)]
pub struct State {
    /// False for timetable (`/rozklad`), true for cab screen (`/ekran`).
    pub show_screen: bool,
    /// Selected monitor index (0-based).
    pub chosen_screen: usize,
    /// Selected LAN adapter index.
    pub chosen_address: usize,
    /// Cached URL and its rendered QR matrix so we only re-encode when the URL changes.
    coded_url: String,
    code: Option<QrCode>,
}

impl State {
    /// The code has the secrets of a run in it, so it goes with them.
    pub fn forget_code(&mut self) {
        self.coded_url.clear();
        self.code = None;
    }
}

/// Snapshot of server status handed to [`show`].
pub struct Status<'a> {
    /// Whether the phone server is switched on.
    pub enabled: bool,
    /// Active listening port, if running.
    pub port: Option<u16>,
    /// Startup failure reason, if any.
    pub failure: &'a str,
    /// Current secrets for building the QR URL.
    pub secrets: &'a PhoneSecrets,
    /// Usable LAN addresses of this computer.
    pub addresses: &'a [LanAddress],
    /// Whether the system has told them yet.
    pub has_looked: bool,
    /// Available cab screen names.
    pub screens: &'a [String],
    /// Connected device count.
    pub devices: usize,
    /// Whether the 20-second troubleshooting hint should be shown.
    pub show_hint: bool,
}

/// Result of drawing the phone page.
pub struct Outcome {
    /// Menu action requested (Back, or toggling `general.phone_view`).
    pub ask: Option<Ask>,
    /// Player clicked "Try again" after a startup error.
    pub retry: bool,
}

/// Draws the "Phone / tablet" page.
pub fn show(ui: &mut Ui, state: &mut State, status: &Status<'_>) -> Outcome {
    let title = ui.tr("phone.title");
    let scroll_id = Id::of("phone");
    let high = scrolled(ui, scroll_id);
    let (mut room, back) = page(ui, 440.0, high, &title);
    let mut ask = back.then_some(Ask::Back);
    let mut retry = false;

    room.min.x -= ui.px(12.0);
    ui.scroll(scroll_id, room, |ui, room| {
        let mut enabled = status.enabled;
        let switch_row = room.cut_top(ui.px(ROW + 8.0));
        let label = ui.tr("phone.enabled");
        if ui.switch(Id::of("phone enabled"), switch_row, &label, &mut enabled) {
            ask = Some(Ask::Set("general.phone_view".to_owned(), enabled.into()));
        }

        if !status.enabled {
            room.cut_top(ui.px(8.0));
            let help = ui.tr("phone.off_note");
            inset(ui, room, |ui, room| {
                ui.words(room, Role::NOTE, palette::SOFT, &help)
            });
            return;
        }

        if status.port.is_none() {
            if !status.failure.is_empty() {
                room.cut_top(ui.px(8.0));
                let heading = ui.tr("phone.failed");
                let again = ui.tr("phone.try_again");
                inset(ui, room, |ui, room| {
                    ui.words(room, Role::CONTROL, palette::STOP, &heading);
                    room.cut_top(ui.px(4.0));
                    ui.words(room, Role::NOTE, palette::SOFT, status.failure);
                    room.cut_top(ui.px(10.0));
                    let buttons = [(Id::of("phone retry"), again.as_str(), Look::Main)];
                    if ui.buttons(room, &buttons).is_some() {
                        retry = true;
                    }
                });
            }
            return;
        }

        let port = status.port.unwrap_or_default();
        room.cut_top(ui.px(8.0));
        let tab_tt = ui.tr("phone.tab_timetable");
        let tab_scr = ui.tr("phone.tab_screen");
        inset(ui, room, |ui, room| {
            let tabs = [
                (Id::of("phone tab tt"), tab_tt.as_str()),
                (Id::of("phone tab scr"), tab_scr.as_str()),
            ];
            let chosen = usize::from(state.show_screen);
            if let Some(picked) = ui.tabs(room, Id::of("phone tabs"), &tabs, chosen) {
                state.show_screen = picked == 1;
            }
        });
        room.cut_top(ui.px(8.0));

        if state.show_screen {
            if status.screens.is_empty() {
                let none = ui.tr("phone.no_screens");
                inset(ui, room, |ui, room| {
                    ui.words(room, Role::NOTE, palette::SOFT, &none)
                });
            } else {
                state.chosen_screen = state.chosen_screen.min(status.screens.len() - 1);
                let labels: Vec<String> = status
                    .screens
                    .iter()
                    .enumerate()
                    .map(|(i, name)| format!("{}. {name}", i + 1))
                    .collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                let row = room.cut_top(ui.px(ROW + 8.0));
                let caption = ui.tr("phone.tab_screen");
                ui.choice(
                    Id::of("phone screen"),
                    row,
                    &caption,
                    &mut state.chosen_screen,
                    &refs,
                );
            }
            room.cut_top(ui.px(6.0));
        }

        if status.addresses.is_empty() && !status.has_looked {
            // in a moment
        } else if status.addresses.is_empty() {
            let no_lan = ui.tr("phone.no_lan");
            inset(ui, room, |ui, room| {
                ui.words(room, Role::NOTE, palette::CAUTION, &no_lan);
            });
        } else {
            state.chosen_address = state.chosen_address.min(status.addresses.len() - 1);
            if status.addresses.len() > 1 {
                let labels: Vec<String> = status
                    .addresses
                    .iter()
                    .map(|a| format!("{} ({})", a.ip, a.adapter))
                    .collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                let row = room.cut_top(ui.px(ROW + 8.0));
                let net_label = ui.tr("phone.network");
                ui.choice(
                    Id::of("phone network"),
                    row,
                    &net_label,
                    &mut state.chosen_address,
                    &refs,
                );
                room.cut_top(ui.px(6.0));
            }

            let addr = &status.addresses[state.chosen_address];
            let route = if state.show_screen { "ekran" } else { "rozklad" };
            let display_url = format!("http://{}:{port}/{route}", addr.ip);
            let mut full_url = display_url.clone();
            if state.show_screen {
                full_url.push_str(&format!(
                    "?n={}&t={}",
                    state.chosen_screen + 1,
                    status.secrets.token
                ));
            } else {
                full_url.push_str(&format!("?t={}", status.secrets.token));
            }
            full_url.push_str("#k=");
            full_url.push_str(&crypto::hex(&status.secrets.key));

            if state.code.is_none() || state.coded_url != full_url {
                state.code = QrCode::encode_text(&full_url, QrCodeEcc::Medium).ok();
                state.coded_url = full_url.clone();
            }

            if let Some(code) = &state.code {
                inset(ui, room, |ui, room| {
                    draw_qr(ui, room, code);
                    room.cut_top(ui.px(8.0));
                    let mut url_row = room.cut_top(ui.px(ROW));
                    ui.copy_button(Id::of("phone copy"), &mut url_row, &full_url);
                    let fitted = ui.canvas.fonts.fit(
                        &display_url,
                        ui.px(Role::DATA.size),
                        Role::DATA.face,
                        url_row.width(),
                    );
                    ui.write(url_row, Role::DATA, palette::INK, Align::Left, &fitted);
                    room.cut_top(ui.px(4.0));
                    let note = ui.tr("phone.scan_note");
                    ui.words(room, Role::NOTE, palette::SOFT, &note);
                });
            }
        }

        room.cut_top(ui.px(10.0));
        let running = say_with(
            "phone.status",
            &[
                ("devices", &status.devices.to_string()),
                ("port", &port.to_string()),
            ],
        );
        let running = ui.say(&running).to_owned();
        inset(ui, room, |ui, room| {
            let mut row = room.cut_top(ui.px(Role::CONTROL.line));
            let lamp_room = row.cut_left(ui.px(16.0));
            ui.lamp(
                Vec2::new(lamp_room.min.x + ui.px(5.0), lamp_room.centre().y),
                ui.px(4.5),
                palette::CLEAR,
                1.0,
            );
            ui.write(row, Role::CONTROL, palette::INK, Align::Left, &running);

            if status.show_hint && status.devices == 0 {
                room.cut_top(ui.px(8.0));
                let hint = ui.tr("phone.hint");
                ui.words(room, Role::NOTE, palette::SOFT, &hint);
                room.cut_top(ui.px(4.0));
                #[cfg(windows)]
                {
                    let fw = ui.tr("phone.firewall_windows");
                    ui.words(room, Role::NOTE, palette::SOFT, &fw);
                }
                #[cfg(not(windows))]
                {
                    let fw = ui.tr("phone.firewall_unix");
                    ui.words(room, Role::NOTE, palette::SOFT, &fw);
                    room.cut_top(ui.px(2.0));
                    ui.words(
                        room,
                        Role::DATA,
                        palette::SOFT,
                        &format!("sudo ufw allow {port}/tcp\nsudo firewall-cmd --add-port={port}/tcp"),
                    );
                }
            }
        });
    });

    Outcome { ask, retry }
}

/// Draws a QR code as crisp black rectangles on a white square with a 4-module quiet zone.
fn draw_qr(ui: &mut Ui, room: &mut Rect, code: &QrCode) {
    let modules = code.size() as usize;
    let total = modules + QUIET * 2;
    let max_side = room.width().min(ui.px(240.0));
    let cell = (max_side / total as f32).floor().max(1.0);
    let side = cell * total as f32;
    let area = room.cut_top(side);
    let origin = area.min;

    let white = Vec4::ONE;
    let black = Vec4::new(0.0, 0.0, 0.0, 1.0);
    ui.canvas
        .rect(Rect::new(origin.x, origin.y, side, side), ui.px(4.0), white);

    for y in 0..modules {
        let mut x = 0;
        while x < modules {
            if !code.get_module(x as i32, y as i32) {
                x += 1;
                continue;
            }
            let first = x;
            while x < modules && code.get_module(x as i32, y as i32) {
                x += 1;
            }
            let rect = Rect::new(
                origin.x + (QUIET + first) as f32 * cell,
                origin.y + (QUIET + y) as f32 * cell,
                (x - first) as f32 * cell,
                cell,
            );
            ui.canvas.rect(rect, 0.0, black);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::scale_for;
    use crate::ui::UiInput;
    use rsz_launcher_core::text::Language;

    #[test]
    fn panel_renders_cleanly_at_all_sizes_scales_and_languages() {
        let secrets = PhoneSecrets {
            token: "0123456789abcdef".to_owned(),
            key: vec![0x42; 32],
        };
        let addresses = vec![
            LanAddress {
                ip: "192.168.1.20".to_owned(),
                adapter: "Wi-Fi".to_owned(),
            },
            LanAddress {
                ip: "10.0.0.5".to_owned(),
                adapter: "Ethernet".to_owned(),
            },
        ];
        let screens = vec!["pyrenderer 1".to_owned(), "pyrenderer 2".to_owned()];

        for size in [[960.0, 540.0], [1280.0, 720.0], [1920.0, 1080.0]].map(Vec2::from) {
            for scale in [0.75, 1.0, 1.5, 2.0] {
                for language in [Language::Polish, Language::English] {
                    for enabled in [false, true] {
                        let mut ui = Ui::default();
                        ui.set_look(language, scale_for(size, scale), 0.65);
                        ui.begin(size, UiInput::default(), 0.0);
                        ui.motion.arrive();
                        let mut state = State {
                            show_screen: true,
                            ..State::default()
                        };
                        let status = Status {
                            enabled,
                            port: enabled.then_some(7424),
                            failure: "",
                            secrets: &secrets,
                            addresses: &addresses,
                            has_looked: true,
                            screens: &screens,
                            devices: 0,
                            show_hint: true,
                        };
                        let _ = show(&mut ui, &mut state, &status);
                        ui.end_page();
                        assert!(
                            ui.canvas.cut.is_empty(),
                            "clipped at {size} scale {scale} {language:?} enabled={enabled}: {:?}",
                            ui.canvas.cut
                        );
                        assert!(ui.canvas.quads.len() > 10);
                        for panel in ui.panels_drawn() {
                            assert!(
                                panel.min.cmpge(Vec2::ZERO).all() && panel.max.cmple(size).all(),
                                "panel out of bounds at {size} scale {scale} {language:?} enabled={enabled}: {panel:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
