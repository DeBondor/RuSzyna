// SPDX-License-Identifier: MPL-2.0
//! The large sets: how good the picture is, and how strict the rules are. Whoever wants to choose nothing else chooses these.

use std::rc::Rc;

use gpui_kit::base::Button;
use gpui_kit::{Role, Toggled, px};
use rsz_launcher_core::settings::{Realism, SettingKind};

use super::*;
use crate::logic::settings::is_changed;
use crate::text::trn;
use crate::theme::{ink, palette};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{Along, Mark, Shape};
use crate::ui::{ring, silent, text, wrap};

type Pick<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// One of a few which decides over all that is below it: words as large as headings, and the mark goes from one to the other.
#[derive(IntoElement)]
struct Sets<T: Copy + PartialEq + 'static> {
    id: &'static str,
    label: SharedString,
    options: Vec<(T, SharedString)>,
    chosen: Option<T>,
    pick: Pick<T>,
}

impl<T: Copy + PartialEq + 'static> RenderOnce for Sets<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        let mark = window.use_keyed_state((self.id, 1_usize), cx, |_, _| Mark::<usize>::default());
        let mark = mark.read(cx).clone();
        let at = self
            .options
            .iter()
            .position(|(value, _)| self.chosen == Some(*value));
        let shape = Shape {
            colour: ink(p.chosen),
            round: px(6.0),
            line: None,
        };
        let options = self
            .options
            .into_iter()
            .enumerate()
            .map(|(place, (value, name))| {
                let (pick, on) = (self.pick.clone(), at == Some(place));
                Button::new(("option", place))
                    .role(Role::RadioButton)
                    .accessibility_label(name.clone())
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .relative()
                    .h(u(52.0))
                    .px(u(16.0))
                    .rounded(u(6.0))
                    .cursor_pointer()
                    .heading()
                    .text_color(ink(if on { p.ink } else { p.soft }))
                    .when(!on, |this| this.hover(move |style| style.text_color(ink(p.ink))))
                    .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                    .on_click(move |_, window, cx| pick(value, window, cx))
                    .child(mark.place(place))
                    .child(silent(name))
            });
        let options: Vec<_> = options.collect();
        div()
            .id(self.id)
            .role(Role::RadioGroup)
            .aria_label(self.label)
            .relative()
            .flex()
            .flex_wrap()
            .ml(u(-16.0))
            .child(mark.show(at, Along::Row, shape))
            .children(options)
    }
}

/// One sentence under a set.
fn about(words: SharedString) -> Div {
    div().prose().max_w(u(600.0)).child(text(words))
}

impl SettingsScreen {
    /// The rules of the drive as a whole.
    pub(super) fn rules(&self, view: &SettingsView, cx: &mut Context<Self>) -> Div {
        let this = cx.entity();
        let sentence = match view.realism {
            Realism::Easy => "realism.easy.about",
            Realism::Usual => "realism.usual.about",
            Realism::Full => "realism.full.about",
            Realism::Own => "realism.own",
        };
        div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .child(Sets {
                id: "realism",
                label: tr(cx, "realism.title"),
                options: vec![
                    (Realism::Easy, tr(cx, "realism.easy")),
                    (Realism::Usual, tr(cx, "realism.usual")),
                    (Realism::Full, tr(cx, "realism.full")),
                ],
                chosen: Some(view.realism),
                pick: Rc::new(move |realism, _, cx| {
                    this.update(cx, |settings, cx| {
                        settings.send(Request::SetRealism { realism }, cx);
                    });
                }),
            })
            .child(about(tr(cx, sentence)))
    }

    /// How good the picture is as a whole, what suits this computer, and how many details go their own way.
    pub(super) fn quality(&self, view: &SettingsView, settings: &[Setting], cx: &mut Context<Self>) -> Div {
        const ID: &str = "graphics.quality";
        let language = look(cx).language;
        let setting = settings.iter().find(|setting| setting.id == ID);
        let word = |quality: Quality| serde_json::to_value(quality).unwrap_or_default();
        let levels = match setting.map(|setting| &setting.kind) {
            Some(SettingKind::Choice { choices }) => choices.clone(),
            _ => Vec::new(),
        };
        let now = setting.map_or(Json::Null, |setting| setting.value.clone());
        let sentence = match now.as_str() {
            Some("low") => "quality.low.about",
            Some("medium") => "quality.medium.about",
            Some("high") => "quality.high.about",
            _ => "quality.ultra.about",
        };
        let suggested = tr(cx, quality_name(view.suggested));
        let reason = view.reason.text(language).to_owned();
        let own: Vec<_> = settings
            .iter()
            .filter(|setting| setting.by_quality && is_changed(setting))
            .map(|setting| setting.id.clone())
            .collect();
        let fits = word(view.suggested) == now;
        let line = |words: SharedString, deed| {
            let words = div().prose().text_color(ink(palette(cx).soft)).child(text(words));
            wrap(16.0).child(words.max_w(u(520.0))).children(deed)
        };
        let suggest = (!fits).then(|| {
            button(
                "suggest",
                Kind::Plain,
                None,
                tr(cx, "settings.take_suggested"),
                cx,
            )
            .on_click(cx.listener(|settings, _, _, cx| settings.send(Request::SuggestSettings {}, cx)))
        });
        let suits = if fits {
            "settings.suits"
        } else {
            "settings.suggested"
        };
        let suits = line(
            trf(cx, suits, &[("quality", &suggested), ("reason", &reason)]),
            suggest,
        );
        let by_hand = (!own.is_empty()).then(|| {
            let words = trn(cx, "settings.by_hand", own.len());
            let deed = button("follow-quality", Kind::Plain, None, tr(cx, "settings.follow"), cx)
                .on_click(cx.listener(move |settings, _, _, cx| settings.put_back(own.clone(), cx)));
            line(words, Some(deed))
        });
        let this = cx.entity();
        div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .child(Sets {
                id: "quality",
                label: setting.map_or_else(SharedString::default, |setting| {
                    setting.name.text(language).to_owned().into()
                }),
                options: levels
                    .iter()
                    .map(|level| level.name.text(language).to_owned().into())
                    .enumerate()
                    .collect(),
                chosen: levels.iter().position(|level| now == level.value.as_str()),
                pick: Rc::new(move |place, _, cx| {
                    if let Some(level) = levels.get(place) {
                        let value = level.value.clone().into();
                        this.update(cx, |settings, cx| settings.change(ID, value, cx));
                    }
                }),
            })
            .child(about(tr(cx, sentence)))
            .child(suits)
            .children(by_hand)
    }
}
