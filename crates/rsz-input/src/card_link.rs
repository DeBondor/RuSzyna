// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): Console/Console.cpp (Update, AnalogCalibrateGet), Console/PoKeys55.cpp (Connect)
//! A PoKeys55 card at work. The talk with it is on a thread of its own, since a USB device may keep one waiting.

use crate::cab::CabState;
use crate::command::Command;
use crate::desk::{DeskNotice, DeskState};
use crate::event::InputEvent;
use crate::pokeys::{CARD_NEEDLES, Card, CardOutput, CardPorts, CardSettings};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// What the notices call the card.
const NAME: &str = "PoKeys55";
/// Between two turns.
const TURN: Duration = Duration::from_millis(5);
/// Between two tries to open a card.
const RETRY: Duration = Duration::from_secs(1);

/// What the thread and the game leave for each other.
#[derive(Debug, Default)]
struct Board {
    output: CardOutput,
    measured: Option<[f32; CARD_NEEDLES]>,
    notice: Option<DeskNotice>,
    connected: bool,
}

/// The connection to a card.
pub(crate) struct CardDesk {
    settings: CardSettings,
    board: Arc<Mutex<Board>>,
    stops: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    power: Option<f64>,
}

impl std::fmt::Debug for CardDesk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CardDesk")
            .field("settings", &self.settings)
            .finish()
    }
}

fn lock(board: &Mutex<Board>) -> MutexGuard<'_, Board> {
    board.lock().unwrap_or_else(PoisonError::into_inner)
}

impl CardDesk {
    /// Looks for a card from now on.
    pub(crate) fn start(settings: CardSettings, ports: Box<dyn CardPorts>) -> std::io::Result<Self> {
        let board = Arc::new(Mutex::new(Board::default()));
        let stops = Arc::new(AtomicBool::new(false));
        let (shared, told) = (Arc::clone(&board), Arc::clone(&stops));
        let work = move || serve(ports, &shared, &told);
        let thread = std::thread::Builder::new().name("card".into()).spawn(work)?;
        Ok(Self {
            settings,
            board,
            stops,
            thread: Some(thread),
            power: None,
        })
    }

    pub(crate) fn is_connected(&self) -> bool {
        lock(&self.board).connected
    }

    /// The power the lever of the controller asks for, 0 to 1.
    pub(crate) fn power(&self) -> Option<f64> {
        self.power
    }

    /// Shows the state and reads the levers. They act only while `listening`, and go with every call, as in the C++.
    pub(crate) fn poll(
        &mut self,
        listening: bool,
        state: Option<&DeskState>,
        cab: &CabState,
        out: &mut Vec<InputEvent>,
    ) -> Option<DeskNotice> {
        let output = state.map_or_else(CardOutput::default, |state| CardOutput::of(state, &self.settings));
        let (measured, notice) = {
            let mut board = lock(&self.board);
            board.output = output;
            (board.measured, board.notice.take())
        };
        self.power = None;
        if let Some(measured) = measured.filter(|_| listening && state.is_some()) {
            let lever = |number: usize| {
                let measured = measured.get(number).copied()?;
                self.settings.lever(number, measured.into())
            };
            let mut set = |command, value: f64| out.push(InputEvent::value(command, [value, 0.0]));
            if let Some(brake) = lever(0) {
                set(Command::TrainBrakeSet, brake);
            }
            // The original moves only one kind of independent brake this way; the command works them all, as from a serial desk.
            if let Some(brake) = lever(1) {
                set(Command::IndependentBrakeSet, brake);
            }
            if let Some(power) = lever(2) {
                set(
                    Command::MasterControllerSet,
                    power * f64::from(cab.master_positions),
                );
                self.power = Some(power);
            }
        }
        notice
    }
}

fn serve(mut ports: Box<dyn CardPorts>, board: &Mutex<Board>, stops: &AtomicBool) {
    let mut failure_told = false;
    while !stops.load(Ordering::Acquire) {
        let result = ports.open().and_then(|mut port| {
            let mut card = Card::default();
            loop {
                if stops.load(Ordering::Acquire) {
                    // the desk goes dark: all lamps, then the needles
                    for _ in 0..8 {
                        card.update(&mut *port, &CardOutput::default())?;
                        std::thread::sleep(TURN);
                    }
                    return Ok(());
                }
                let output = lock(board).output;
                card.update(&mut *port, &output)?;
                if let Some(measured) = card.measured() {
                    let mut board = lock(board);
                    board.measured = Some(measured);
                    if !std::mem::replace(&mut board.connected, true) {
                        failure_told = false;
                        board.notice = Some(DeskNotice::Connected { port: NAME.into() });
                    }
                }
                std::thread::sleep(TURN);
            }
        });
        let Err(error) = result else { return };
        {
            let mut board = lock(board);
            (board.measured, board.connected) = (None, false);
            if !std::mem::replace(&mut failure_told, true) {
                board.notice = Some(DeskNotice::Failed {
                    port: NAME.into(),
                    reason: error.to_string(),
                });
            }
        }
        let since = Instant::now();
        while since.elapsed() < RETRY && !stops.load(Ordering::Acquire) {
            std::thread::sleep(TURN);
        }
    }
}

impl Drop for CardDesk {
    /// Darkens the desk. A thread which hangs in the driver is left behind rather than the game.
    fn drop(&mut self) {
        self.stops.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else { return };
        for _ in 0..50 {
            if thread.is_finished() {
                // a panic there would have been reported already
                let _result = thread.join();
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokeys::{CardPacket, CardPort};
    use std::io;

    /// A card with its levers in the middle, which can be pulled out.
    #[derive(Clone, Default)]
    struct Stand {
        gone: Arc<AtomicBool>,
        sent: Arc<Mutex<Vec<CardPacket>>>,
        last: Option<CardPacket>,
    }

    impl CardPort for Stand {
        fn write(&mut self, packet: &CardPacket) -> io::Result<()> {
            if self.gone.load(Ordering::Acquire) {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            self.sent.lock().unwrap().push(*packet);
            let mut answer = *packet;
            for (at, byte) in answer.iter_mut().enumerate().take(23).skip(9) {
                *byte = if at % 2 == 1 { 0x08 } else { 0 };
            }
            self.last = Some(answer);
            Ok(())
        }

        fn read(&mut self) -> io::Result<Option<CardPacket>> {
            Ok(self.last.take())
        }
    }

    impl CardPorts for Stand {
        fn open(&mut self) -> io::Result<Box<dyn CardPort>> {
            if self.gone.load(Ordering::Acquire) {
                return Err(io::ErrorKind::NotFound.into());
            }
            Ok(Box::new(self.clone()))
        }
    }

    fn wait<T>(mut done: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if let Some(result) = done() {
                return result;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("it never came");
    }

    #[test]
    fn levers_come_in_and_a_lost_card_is_told_of_once() {
        let stand = Stand::default();
        let mut settings = CardSettings {
            enabled: true,
            ..CardSettings::default()
        };
        settings.levers[0] = [-2.0, 8.0, 0.0, 0.0, 0.0, 0.0];
        settings.levers[2] = [0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        let mut desk = CardDesk::start(settings, Box::new(stand.clone())).unwrap();
        let (state, cab) = (
            DeskState::default(),
            CabState {
                master_positions: 40,
                ..CabState::default()
            },
        );
        let mut events = Vec::new();
        let notice = wait(|| desk.poll(true, Some(&state), &cab, &mut events));
        assert_eq!(notice, DeskNotice::Connected { port: NAME.into() });
        assert!(desk.is_connected());
        events.clear();
        desk.poll(true, Some(&state), &cab, &mut events);
        let commands: Vec<_> = events.iter().filter_map(InputEvent::command).collect();
        assert_eq!(commands, [Command::TrainBrakeSet, Command::MasterControllerSet]);
        assert!((events[0].value[0] - 0.5).abs() < 1e-3 && (events[1].value[0] - 20.0).abs() < 0.02);
        assert!(desk.power().is_some());
        // nobody drives: the levers do nothing
        events.clear();
        desk.poll(false, Some(&state), &cab, &mut events);
        assert!(events.is_empty() && desk.power().is_none());

        stand.gone.store(true, Ordering::Release);
        let notice = wait(|| desk.poll(true, Some(&state), &cab, &mut events));
        assert!(matches!(notice, DeskNotice::Failed { .. }));
        stand.gone.store(false, Ordering::Release);
        let notice = wait(|| desk.poll(true, Some(&state), &cab, &mut events));
        assert_eq!(notice, DeskNotice::Connected { port: NAME.into() });
        drop(desk);
        let sent = stand.sent.lock().unwrap();
        assert!(sent.len() > 20);
    }
}
