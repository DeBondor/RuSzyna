// SPDX-License-Identifier: MPL-2.0
//! What is told of the chosen duty: its name on the picture, its train on the rail, and below them what is to be done and when.

use gpui_kit::base::Button;
use gpui_kit::px;
use rsz_launcher_core::launcher::is_web_address;
use rsz_launcher_core::library::Document;
use rsz_launcher_core::text::Level;

use super::graph::graph;
use super::*;
use crate::logic::board::Entry;
use crate::logic::drive::documents;
use crate::logic::prose::paragraphs;
use crate::ui::motion::{MOVE, appeared};
use crate::ui::states::notice;
use crate::ui::{faint, heading, icon_button, ring, room, text};

/// So many of the other trains are listed before the player asks for all.
const FEW: usize = 6;
/// With so much room beside the board the timetable and the words stand side by side.
const BESIDE: f32 = 960.0;

/// The name of a document as it is written, or its file.
pub fn document_name(document: &Document) -> String {
    let name = document.label.trim();
    if name.is_empty() {
        let file = document.path.rsplit(['/', '\\']).next();
        file.unwrap_or(&document.path).to_owned()
    } else {
        name.to_owned()
    }
}

impl Drive {
    fn open_document(&mut self, document: &Document, cx: &mut Context<Self>) {
        if is_web_address(&document.path) {
            // somebody else wrote the scenery, so the player is asked first
            self.desk
                .update(cx, |desk, cx| desk.open_page(&document.path, cx));
            return;
        }
        let request = Request::Document {
            path: document.path.clone(),
            addon: None,
        };
        let title: SharedString = document_name(document).into();
        show_document(&self.desk, title, request, cx);
    }

    /// Takes the train to the page where trains are put together, to build another from it.
    fn change_train(&mut self, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, cx| {
            let Some((name, cars)) = desk
                .duty()
                .map(|entry| (entry.title.clone(), entry.duty.cars.clone()))
            else {
                return;
            };
            // what was built already is worked on further
            desk.workshop = desk.choice.cars.clone().or(Some((name, cars)));
            desk.go(Screen::Train, cx);
        });
    }

    fn own_away(&mut self, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, cx| {
            desk.choice.cars = None;
            desk.show_choice(cx);
            cx.notify();
        });
    }

    /// The part beside the board.
    pub(super) fn details(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let entry = self.desk.read(cx).duty().cloned();
        let size = (room(window, cx), crate::ui::height(window, cx));
        let shares = page::shares(size, true, departure::FOOT);
        let scale = look(cx).scale;
        let convoy = self.desk.read(cx).stage.convoy.clone();
        let stand = (shares.train > 0.0 && entry.is_some()).then(|| {
            let inset = px(56.0 * scale);
            any(convoy
                .read(cx)
                .place(shares.metre * scale, inset, px(page::RAIL * scale)))
        });
        let hero = self.hero(entry.as_ref(), window, cx);
        let below = self.below(entry.as_ref(), page::beside(window, cx), window, cx);
        page::told("duty", shares, hero, stand, below, &self.scroll)
    }

    /// The words on the picture.
    fn hero(&self, entry: Option<&Entry>, window: &Window, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let desk = self.desk.read(cx);
        let own = desk.choice.cars.as_ref().map(|(_, cars)| cars.len());
        let title: SharedString = match (entry, &desk.choice.scenery) {
            (Some(entry), _) => entry.title.clone().into(),
            (None, Some((file, title))) => scenery_title(file, title, language).into(),
            (None, None) => SharedString::default(),
        };
        let facts: Option<SharedString> = entry.map(|entry| {
            let facts = duty::facts(entry, cx);
            match entry.time() {
                Some(time) => format!("{time} · {facts}").into(),
                None => facts.into(),
            }
        });
        let back = (!page::is_two(window, cx)).then(|| {
            button("back", Kind::Plain, Some(Icon::Left), tr(cx, "drive.back"), cx).on_click(cx.listener(
                |drive, _, _, cx| {
                    drive.looking = false;
                    cx.notify();
                },
            ))
        });
        let own = own.map(|cars| {
            let words = trf(cx, "ticket.own", &[("cars", &trn(cx, "count.cars", cars))]);
            div()
                .flex()
                .items_center()
                .gap(u(4.0))
                .lead()
                .child(text(words))
                .child(
                    icon_button("own-away", Icon::Close, tr(cx, "ticket.own.away"), cx)
                        .on_click(cx.listener(|drive, _, _, cx| drive.own_away(cx))),
                )
        });
        div()
            .flex()
            .flex_col()
            .items_start()
            .children(back.map(|back| div().pb(u(12.0)).child(back)))
            .child(page::name_on_picture(title, facts, window, cx))
            .children(own)
    }

    /// What is below the train: what to do, when to be where, and which other trains there are.
    fn below(
        &mut self,
        entry: Option<&Entry>,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let key = entry.map_or_else(
            || {
                self.desk
                    .read(cx)
                    .choice
                    .scenery
                    .as_ref()
                    .map(|(file, _)| file.clone())
                    .unwrap_or_default()
            },
            |entry| format!("{}{:?}", entry.duty.train.file, entry.duty.train.lines),
        );
        let here = appeared(SharedString::from(format!("told-{key}")), MOVE, window, cx);
        let words = self.told(entry, cx);
        let line = self.line(entry, cx);
        let deeds = self.deeds(entry, cx);
        let others = self.others(cx);
        let table = self
            .timetable
            .as_ref()
            .and_then(|(name, table)| Some((name.clone(), table.ready()?.clone())));
        let table = table.and_then(|(name, table)| graph(&name, &table, window, cx));
        let page = div().id("told").opacity(here).pb(u(24.0));
        let column = || div().flex().flex_col().gap(u(24.0)).min_w_0();
        if width >= BESIDE && table.is_some() {
            return page
                .flex()
                .items_start()
                .gap(u(48.0))
                .child(column().flex_1().children(table))
                .child(
                    column()
                        .flex_none()
                        .w(u(400.0))
                        .children(words)
                        .children(deeds)
                        .children(line)
                        .children(others),
                );
        }
        page.child(
            column()
                .children(words)
                .children(deeds)
                .children(table)
                .children(line)
                .children(others),
        )
    }

    /// What the author of the scenery wrote about it, and who made it.
    fn line(&self, entry: Option<&Entry>, cx: &Context<Self>) -> Option<Div> {
        let language = look(cx).language;
        let view = self.view.as_ref().and_then(|(_, view)| view.ready())?;
        let title = entry.map(|entry| entry.title.clone()).unwrap_or_default();
        let known = entry
            .map(|entry| paragraphs(entry.duty.about.text(language), &title))
            .unwrap_or_default();
        let told = paragraphs(view.description.text(language), &title).into_iter();
        let told: Vec<String> = told.filter(|paragraph| !known.contains(paragraph)).collect();
        (!told.is_empty()).then(|| {
            let told = told.into_iter().enumerate().map(|(place, words)| {
                div()
                    .id(("of-the-line", place))
                    .prose()
                    .text_color(ink(palette(cx).soft))
                    .child(text(words))
            });
            div()
                .flex()
                .flex_col()
                .gap(u(8.0))
                .max_w(u(640.0))
                .child(heading(tr(cx, "drive.line")))
                .children(told)
        })
    }

    /// What the author wrote about the train, and what stands in its way.
    fn told(&self, entry: Option<&Entry>, cx: &Context<Self>) -> Option<Div> {
        let language = look(cx).language;

        let desk = self.desk.read(cx);
        let title = entry.map(|entry| entry.title.clone()).unwrap_or_default();
        let told = entry
            .map(|entry| paragraphs(entry.duty.about.text(language), &title))
            .unwrap_or_default();

        let lost = desk.choice.cars.is_some() && !desk.choice.has_train_place();
        let on_foot = entry.is_none() && desk.choice.scenery.is_some();
        let failed = match &self.view {
            Some((_, Load::Failed(message))) => Some(message.text(language).to_owned()),
            _ => None,
        };
        let some = lost || on_foot || failed.is_some() || !told.is_empty();
        some.then(|| {
            let paragraphs = told
                .into_iter()
                .enumerate()
                .map(|(place, words)| div().id(("paragraph", place)).prose().child(text(words)));
            div()
                .flex()
                .flex_col()
                .gap(u(8.0))
                .max_w(u(640.0))
                .children(failed.map(|words| notice(Level::Fault, words, cx)))
                .when(lost, |this| {
                    this.child(notice(Level::Warning, tr(cx, "ticket.own.no_place"), cx))
                })
                .when(on_foot && !lost, |this| {
                    this.child(notice(Level::Note, tr(cx, "drive.no_train"), cx))
                })
                .children(paragraphs)
        })
    }

    /// What can be done with the duty besides driving it: another train, and its papers.
    fn deeds(&self, entry: Option<&Entry>, cx: &mut Context<Self>) -> Option<Div> {
        let papers: Vec<Document> = self
            .view
            .as_ref()
            .and_then(|(_, view)| view.ready())
            .map(|view| {
                documents(&view.documents, look(cx).language)
                    .into_iter()
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if entry.is_none() && papers.is_empty() {
            return None;
        }
        let change = entry.is_some().then(|| {
            button(
                "change-train",
                Kind::Plain,
                None,
                tr(cx, "drive.change_train"),
                cx,
            )
            .on_click(cx.listener(|drive, _, _, cx| drive.change_train(cx)))
        });
        let papers = papers.into_iter().enumerate().map(|(place, document)| {
            let name = document_name(&document);
            button(("document", place), Kind::Plain, Some(Icon::Document), name, cx)
                .on_click(cx.listener(move |drive, _, _, cx| drive.open_document(&document, cx)))
        });
        let papers: Vec<_> = papers.collect();
        Some(crate::ui::wrap(8.0).children(change).children(papers))
    }

    /// The trains the game drives in the same place, any of which can be taken over.
    fn others(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = palette(cx);
        let board = self.board(cx)?;
        let (file, _) = self.desk.read(cx).choice.scenery.clone()?;
        let chosen = self
            .desk
            .read(cx)
            .choice
            .train
            .as_ref()
            .and_then(|train| train.place.as_ref())
            .and_then(|place| board.find(place));
        let others = board.others(&file);
        if others.is_empty() {
            return None;
        }
        let count = others.len();
        let most = if self.all_others { count } else { FEW };
        let rows = others.into_iter().take(most).filter_map(|place| {
            let entry = board.entries.get(place)?;
            let on = chosen == Some(place);
            Some(
                Button::new(("other", place))
                    .accessibility_label(format!("{} {}", entry.time().unwrap_or_default(), entry.title))
                    .w_full()
                    .justify_start()
                    .rounded(u(6.0))
                    .cursor_pointer()
                    .when(on, |this| this.bg(ink(p.chosen)))
                    .when(!on, |this| this.hover(move |style| style.bg(ink(p.hover))))
                    .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                    .on_click(cx.listener(move |drive, _, _, cx| drive.take(place, cx)))
                    .child(duty::departure(entry, on, cx).flex_1().min_w_0()),
            )
        });
        let rows: Vec<_> = rows.collect();
        let all = (count > FEW).then(|| {
            let key = if self.all_others {
                "drive.others.fewer"
            } else {
                "drive.others.all"
            };
            button(
                "all-others",
                Kind::Quiet,
                None,
                trf(cx, key, &[("count", &count.to_string())]),
                cx,
            )
            .on_click(cx.listener(|drive, _, _, cx| {
                drive.all_others = !drive.all_others;
                cx.notify();
            }))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .items_start()
                .child(heading(tr(cx, "drive.others")))
                .child(faint(tr(cx, "drive.others.about"), cx).pb(u(8.0)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .max_w(u(640.0))
                        .ml(u(-12.0))
                        .children(rows),
                )
                .children(all.map(|all| all.ml(u(-10.0)).mt(u(4.0)))),
        )
    }
}
