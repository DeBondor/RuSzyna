// SPDX-License-Identifier: MPL-2.0

use super::widgets::Look;
use super::*;

const SIZE: Vec2 = Vec2::new(800.0, 600.0);

fn at(x: f32, y: f32) -> UiInput {
    UiInput {
        pointer: Some(Vec2::new(x, y)),
        ..UiInput::default()
    }
}

fn keys(keys: &[NavKey]) -> UiInput {
    UiInput {
        keys: keys.to_vec(),
        ..UiInput::default()
    }
}

fn picture<T>(ui: &mut Ui, input: UiInput, draw: impl FnOnce(&mut Ui) -> T) -> T {
    ui.begin(SIZE, input, 0.016);
    let result = draw(ui);
    ui.end();
    result
}

/// Two buttons beside each other and one below. Tells which was pressed.
fn three(ui: &mut Ui) -> Option<u32> {
    let places = [(10.0, 10.0), (210.0, 10.0), (10.0, 110.0)];
    let mut pressed = None;
    for (number, (x, y)) in places.into_iter().enumerate() {
        let rect = Rect::new(x, y, 150.0, 40.0);
        if ui.button(Id::of(("button", number)), rect, "x", Look::Plain) {
            pressed = Some(number as u32);
        }
    }
    pressed
}

#[test]
fn a_button_is_pressed_when_the_mouse_is_let_go_over_it() {
    let mut ui = Ui::default();
    let press = |x: f32, y: f32| UiInput {
        pressed: true,
        held: true,
        ..at(x, y)
    };
    let release = |x: f32, y: f32| UiInput {
        released: true,
        ..at(x, y)
    };
    assert_eq!(picture(&mut ui, press(20.0, 20.0), three), None);
    assert_eq!(picture(&mut ui, release(20.0, 20.0), three), Some(0));
    // let go elsewhere it isn't meant
    assert_eq!(picture(&mut ui, press(20.0, 20.0), three), None);
    assert_eq!(picture(&mut ui, release(220.0, 20.0), three), None);
    assert!(ui.take_sounds().contains(&UiSound::Press));
}

#[test]
fn the_keyboard_goes_from_thing_to_thing() {
    let mut ui = Ui::default();
    picture(&mut ui, UiInput::default(), three);
    let mut go = |all: &[NavKey]| {
        picture(&mut ui, keys(all), three);
        picture(&mut ui, keys(&[NavKey::Enter]), three)
    };
    assert_eq!(go(&[NavKey::Next]), Some(0));
    assert_eq!(go(&[NavKey::Right]), Some(1));
    assert_eq!(go(&[NavKey::Left]), Some(0));
    assert_eq!(go(&[NavKey::Down]), Some(2));
    assert_eq!(go(&[NavKey::Down]), Some(2), "there is nothing below");
    assert_eq!(go(&[NavKey::Next]), Some(0), "round to the first");
    assert_eq!(go(&[NavKey::Before]), Some(2));
}

#[test]
fn a_slider_goes_with_the_mouse_and_the_keys() {
    let mut ui = Ui::default();
    let mut value = 5.0;
    let rect = Rect::new(0.0, 0.0, 600.0, 40.0);
    let mut slide = |ui: &mut Ui| ui.slider(Id::of("s"), rect, "volume", &mut value, (0.0, 10.0, 1.0), "5");
    picture(&mut ui, UiInput::default(), &mut slide);
    assert!(!picture(&mut ui, keys(&[NavKey::Next]), &mut slide));
    assert!(picture(
        &mut ui,
        keys(&[NavKey::Right, NavKey::Right]),
        &mut slide
    ));
    let far = UiInput {
        pressed: true,
        held: true,
        ..at(515.0, 20.0)
    };
    assert!(picture(&mut ui, far, &mut slide));
    drop(slide);
    assert_eq!(value, 10.0);
}

#[test]
fn a_choice_goes_round() {
    let mut ui = Ui::default();
    let mut chosen = 0;
    let rect = Rect::new(0.0, 0.0, 600.0, 40.0);
    let mut choose = |ui: &mut Ui| ui.choice(Id::of("c"), rect, "quality", &mut chosen, &["a", "b", "c"]);
    picture(&mut ui, UiInput::default(), &mut choose);
    picture(&mut ui, keys(&[NavKey::Next]), &mut choose);
    assert!(picture(&mut ui, keys(&[NavKey::Left]), &mut choose));
    drop(choose);
    assert_eq!(chosen, 2);
}

#[test]
fn many_choices_open_as_a_list_which_has_the_keys_and_the_pointer() {
    let mut ui = Ui::default();
    let mut chosen = 1;
    let all = ["none", "one", "two", "three", "four", "five"];
    let rect = Rect::new(0.0, 0.0, 600.0, 36.0);
    let below = Rect::new(0.0, 36.0, 600.0, 200.0);
    let mut others = 0;
    let mut choose = |ui: &mut Ui| {
        others += u32::from(ui.button(Id::of("b"), below, "x", Look::Plain));
        ui.choice(Id::of("c"), rect, "quality", &mut chosen, &all)
    };
    picture(&mut ui, UiInput::default(), &mut choose);
    picture(&mut ui, keys(&[NavKey::Next, NavKey::Next]), &mut choose);
    picture(&mut ui, keys(&[NavKey::Enter]), &mut choose);
    assert!(ui.has_list());
    assert!(picture(
        &mut ui,
        keys(&[NavKey::Down, NavKey::Down, NavKey::Enter]),
        &mut choose
    ));
    assert!(!ui.has_list());
    // the third row of the open list, which lies over the button
    let press = |x: f32, y: f32| UiInput {
        pressed: true,
        held: true,
        ..at(x, y)
    };
    let release = |x: f32, y: f32| UiInput {
        released: true,
        ..at(x, y)
    };
    picture(&mut ui, press(560.0, 18.0), &mut choose);
    picture(&mut ui, release(560.0, 18.0), &mut choose);
    assert!(ui.has_list());
    picture(&mut ui, press(560.0, 130.0), &mut choose);
    assert!(picture(&mut ui, release(560.0, 130.0), &mut choose));
    // away from it nothing is picked, and Escape only closes the list
    picture(&mut ui, press(560.0, 18.0), &mut choose);
    picture(&mut ui, release(560.0, 18.0), &mut choose);
    picture(&mut ui, keys(&[NavKey::Escape]), &mut choose);
    assert!(!ui.has_list() && !ui.take_key(NavKey::Escape));
    drop(choose);
    assert_eq!((chosen, others), (2, 0));
}

#[test]
fn a_line_is_written_with_polish_letters_and_mended() {
    let mut ui = Ui::default();
    let mut text = String::new();
    let rect = Rect::new(0.0, 0.0, 200.0, 40.0);
    let mut write = |ui: &mut Ui, input: UiInput| {
        picture(ui, input, |ui| {
            ui.text_field(Id::of("t"), rect, "name", &mut text, 6)
        })
    };
    write(&mut ui, UiInput::default());
    write(&mut ui, keys(&[NavKey::Next]));
    let typed = |typed: &str| UiInput {
        typed: typed.into(),
        ..UiInput::default()
    };
    assert!(write(&mut ui, typed("żółwie i coś")));
    write(
        &mut ui,
        keys(&[NavKey::Backspace, NavKey::Home, NavKey::Right, NavKey::Delete]),
    );
    write(&mut ui, typed("a\u{8}"));
    assert_eq!(text, "żałwi");
}

#[test]
fn a_switch_and_a_scrolled_room() {
    let mut ui = Ui::default();
    let (mut on, mut tops) = (false, Vec::new());
    let window = Rect::new(0.0, 0.0, 300.0, 100.0);
    for step in 0..30 {
        let input = UiInput {
            wheel: if step == 1 { -1.0 } else { 0.0 },
            ..at(50.0, 50.0)
        };
        picture(&mut ui, input, |ui| {
            ui.scroll(Id::of("room"), window, |ui, room| {
                tops.push(room.min.y);
                for number in 0..10 {
                    let row = room.cut_top(40.0);
                    ui.switch(Id::of(number), row, "x", &mut on);
                }
            });
        });
    }
    // it goes there and doesn't jump
    assert_eq!((tops[0], tops[29]), (0.0, -60.0));
    assert!(tops[2] < 0.0 && tops[2] > -60.0, "{tops:?}");
    assert!(!on);
}

#[test]
fn the_keyboard_brings_a_row_into_sight() {
    let mut ui = Ui::default();
    let window = Rect::new(0.0, 0.0, 300.0, 100.0);
    let mut top = 0.0;
    let mut draw = |ui: &mut Ui, input: UiInput| {
        picture(ui, input, |ui| {
            ui.scroll(Id::of("room"), window, |ui, room| {
                top = room.min.y;
                for number in 0..10 {
                    let row = room.cut_top(40.0);
                    ui.button(Id::of(number), row, "x", Look::Plain);
                }
            });
        });
        top
    };
    draw(&mut ui, UiInput::default());
    for _ in 0..5 {
        draw(&mut ui, keys(&[NavKey::Next]));
    }
    let shown = (0..30).fold(0.0, |_, _| draw(&mut ui, UiInput::default()));
    assert!((-160.0..=-100.0).contains(&shown), "row 4 ends at 200: {shown}");
}

#[test]
fn a_key_nobody_wants_is_left() {
    let mut ui = Ui::default();
    ui.begin(SIZE, keys(&[NavKey::Escape]), 0.0);
    assert!(ui.take_key(NavKey::Escape));
    assert!(!ui.take_key(NavKey::Escape));
    ui.end();
}
