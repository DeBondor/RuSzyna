// SPDX-License-Identifier: MPL-2.0
//! The windows beside that of the game, with a desktop which has none.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use super::*;
use crate::apart::Panel;

type Log = Rc<RefCell<Vec<String>>>;

/// A desktop which writes down what is asked of it.
#[derive(Default)]
struct Paper {
    log: Log,
    /// Windows of these titles can't be opened.
    refuses: Vec<String>,
}

struct Sheet {
    title: String,
    log: Log,
    /// What comes of asking it for a picture, one after another; then nothing.
    gives: VecDeque<Taken<u32>>,
}

impl Desktop for Paper {
    type Own = Sheet;

    fn open(&mut self, wanted: &Wanted) -> Result<Sheet, Message> {
        let title = wanted.title.clone();
        if self.refuses.contains(&title) {
            self.log.borrow_mut().push(format!("refuses {title}"));
            return Err(plain("no"));
        }
        self.log.borrow_mut().push(format!("opens {title}"));
        Ok(Sheet {
            title,
            log: Rc::clone(&self.log),
            gives: VecDeque::new(),
        })
    }
}

impl OwnWindow for Sheet {
    type Picture = u32;

    fn take(&mut self) -> Taken<u32> {
        self.gives.pop_front().unwrap_or(Taken::Later)
    }

    fn set_on_top(&mut self, on_top: bool) {
        self.log
            .borrow_mut()
            .push(format!("{} on top: {on_top}", self.title));
    }

    fn resized(&mut self, _: (u32, u32)) {}
}

impl Drop for Sheet {
    fn drop(&mut self) {
        self.log.borrow_mut().push(format!("closes {}", self.title));
    }
}

fn world(number: u8, x: i32) -> Wanted {
    Wanted {
        what: What::World(number),
        title: format!("world {number}"),
        place: Place::Fills(Area {
            position: (x, 0),
            size: (1920, 1080),
        }),
        on_top: false,
    }
}

fn panel(panel: Panel, size: (u32, u32)) -> Wanted {
    Wanted {
        what: What::Panel(panel),
        title: panel.word().into(),
        place: Place::Free { position: None, size },
        on_top: false,
    }
}

fn said(log: &Log) -> Vec<String> {
    std::mem::take(&mut *log.borrow_mut())
}

#[test]
fn windows_come_and_go_as_the_game_wants_them() {
    let mut paper = Paper::default();
    let log = Rc::clone(&paper.log);
    let mut others = Others::default();
    assert!(others.follow(&mut paper, &[]).is_empty() && others.is_empty());
    let (left, map) = (world(0, -1920), panel(Panel::Map, (900, 700)));
    assert!(others.follow(&mut paper, &[left.clone(), map.clone()]).is_empty());
    assert_eq!(said(&log), ["opens world 0", "opens map"]);
    // it stays as it is while nothing changes, and where the player moved it
    let moved = panel(Panel::Map, (500, 400));
    others.follow(&mut paper, &[left.clone(), moved]);
    assert!(said(&log).is_empty());
    let on_top = Wanted {
        on_top: true,
        ..map.clone()
    };
    others.follow(&mut paper, &[left.clone(), on_top.clone()]);
    assert_eq!(said(&log), ["map on top: true"]);
    // the monitor is another one now
    others.follow(&mut paper, &[world(0, 1920), on_top.clone()]);
    assert_eq!(said(&log), ["closes world 0", "opens world 0"]);
    // it was pulled out, so the game doesn't want it, and the rest stays
    others.follow(&mut paper, &[on_top]);
    assert_eq!(said(&log), ["closes world 0"]);
    others.follow(&mut paper, &[]);
    assert_eq!(said(&log), ["closes map"]);
    assert!(others.is_empty());
}

#[test]
fn a_window_which_cannot_be_opened_is_told_once_and_tried_again_when_it_is_wanted_anew() {
    let mut paper = Paper {
        refuses: vec!["world 0".into()],
        ..Paper::default()
    };
    let log = Rc::clone(&paper.log);
    let mut others = Others::default();
    let wanted = [world(0, 0), panel(Panel::Map, (9, 9))];
    let told = others.follow(&mut paper, &wanted);
    assert_eq!(told, [(What::World(0), Happened::Broken(plain("no")))]);
    for _ in 0..5 {
        assert!(others.follow(&mut paper, &wanted).is_empty());
    }
    assert_eq!(said(&log), ["refuses world 0", "opens map"]);
    others.follow(&mut paper, &wanted[1..]);
    paper.refuses.clear();
    others.follow(&mut paper, &wanted);
    assert_eq!(said(&log), ["opens world 0"]);
}

#[test]
fn only_windows_with_a_picture_are_drawn_and_a_lost_one_leaves_the_others_their_own() {
    let mut paper = Paper::default();
    let log = Rc::clone(&paper.log);
    let mut others = Others::default();
    let wanted = [world(0, 0), world(1, 1), world(2, 2), world(3, 3)];
    others.follow(&mut paper, &wanted);
    for (number, gives) in [
        // covered: it has none, for as long as it likes
        (0, Taken::Later),
        (1, Taken::Picture(11)),
        (2, Taken::Lost("gone".into())),
        (3, Taken::Picture(13)),
    ] {
        others.windows[number].1.gives.push_back(gives);
    }
    said(&log);
    let (pictures, told) = others.take();
    assert_eq!(told, [(What::World(2), Happened::Broken(plain("gone")))]);
    let of: Vec<_> = pictures
        .into_iter()
        .map(|(number, picture)| (others.get(number).expect("it is there").0.clone(), picture))
        .collect();
    assert_eq!(of, [(What::World(1), 11), (What::World(3), 13)]);
    assert_eq!(said(&log), ["closes world 2"]);
    // it isn't opened in every frame again
    assert!(others.follow(&mut paper, &wanted).is_empty());
    assert!(said(&log).is_empty());
    assert!(others.take().0.is_empty());
    assert_eq!(others.clear().len(), 3);
    assert!(others.is_empty());
}

#[test]
fn a_window_beside_that_of_the_game_never_waits_for_its_monitor_if_it_can_be_helped() {
    use wgpu::PresentMode as M;
    assert_eq!(present_mode(&[M::Fifo, M::Immediate, M::Mailbox]), M::Mailbox);
    assert_eq!(
        present_mode(&[M::Fifo, M::FifoRelaxed, M::Immediate]),
        M::Immediate
    );
    assert_eq!(present_mode(&[M::Fifo]), M::AutoNoVsync);
}
