// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/scriptscreens.cpp
//! All the screens of the game, drawn on threads of their own.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

use rsz_pyhost::Values;

use super::files::ScreenFiles;
use super::{
    Command, Drawn, FrameSchedule, Picture, ScreenError, ScreenKind, ScreenLanguage, ScreenLimits,
    ScreenProgram,
};
use crate::files::is_safe_relative_path;
use crate::lua::{Level, LogLine};

/// The most points of a screen kept until its next picture.
const MOST_TOUCHES: usize = 64;
/// The most commands waiting for the game.
const MOST_COMMANDS: usize = 256;
/// The most lines waiting for the log of the game.
const MOST_LINES: usize = 500;

/// A screen in [`ScriptScreens`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScreenId(u32);

/// How the screens are drawn.
#[derive(Clone)]
pub struct Settings {
    /// Where the scripts and their files come from.
    pub files: Arc<dyn ScreenFiles>,
    /// Lua screens are on (`luascreens.enabled`).
    pub lua: bool,
    /// Those of WebAssembly are (`wasm.enabled`).
    pub wasm: bool,
    /// The frames between two pictures in a cab (`screens.cabframes`).
    pub cab_frames: i32,
    /// The same outside (`screens.externalframes`).
    pub external_frames: i32,
    /// The renderer does the last steps of the pictures itself ([`Picture::steps`], `screens.gpupost`). Otherwise the pictures
    /// come finished.
    pub leaves_post: bool,
    /// Threads which draw.
    pub workers: usize,
    /// What a screen may take.
    pub limits: ScreenLimits,
}

impl Settings {
    /// Those the original starts with.
    pub fn new(files: Arc<dyn ScreenFiles>) -> Self {
        Self {
            files,
            lua: true,
            wasm: true,
            cab_frames: 4,
            external_frames: 30,
            leaves_post: false,
            workers: 2,
            limits: ScreenLimits::default(),
        }
    }
}

/// A screen to be drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenRequest {
    /// Where it is.
    pub kind: ScreenKind,
    /// The path of the script from the folder of the game.
    pub script: String,
    /// What the script gets besides the state.
    pub parameters: Values,
    /// Those who ask with the same key get the same screen, as the signs of one train.
    pub key: String,
    /// The frames between two pictures it asks for; they count when they are more than those of the settings.
    pub frames: i32,
}

/// How a screen is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenState {
    /// It hasn't been drawn yet.
    Waiting,
    /// It works.
    Live,
    /// It is switched off for good, for this reason.
    Off(ScreenError),
}

/// A command a screen gives.
///
/// It comes from a script of a stranger. The one who carries it out decides which commands a screen may give, and in which
/// vehicle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenCommand {
    /// The screen.
    pub screen: ScreenId,
    /// The name, as `lightsset`.
    pub name: String,
    /// Its parameters.
    pub parameters: [i32; 2],
}

/// A line for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenLine {
    /// The script it is about.
    pub script: String,
    /// What it says.
    pub line: LogLine,
}

struct Screen {
    request: ScreenRequest,
    /// How many asked for it.
    users: u32,
    schedule: FrameSchedule,
    state: ScreenState,
    /// Not here while it is being drawn.
    program: Option<ScreenProgram>,
    is_busy: bool,
    called_off: Arc<AtomicBool>,
    picture: Option<Arc<Picture>>,
    is_new: bool,
}

struct Task {
    id: u32,
    /// Shared by the screens of a cab. A copy is made by the thread which draws.
    values: Arc<Values>,
    touches: Vec<[f32; 2]>,
}

#[derive(Default)]
struct Board {
    frame: u64,
    last_id: u32,
    screens: BTreeMap<u32, Screen>,
    keys: HashMap<String, u32>,
    tasks: VecDeque<Task>,
    commands: Vec<ScreenCommand>,
    lines: Vec<ScreenLine>,
    is_ending: bool,
}

struct Shared {
    settings: Settings,
    start: Instant,
    board: Mutex<Board>,
    /// There is a task, or the end has come.
    news: Condvar,
}

/// The screens in Lua and WebAssembly. Nothing here waits for a script. Dropping it stops them.
pub struct ScriptScreens {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl Shared {
    fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn runs(&self, language: ScreenLanguage) -> bool {
        match language {
            ScreenLanguage::Lua => self.settings.lua,
            ScreenLanguage::Wasm => self.settings.wasm,
        }
    }

    fn work(&self) {
        let mut board = self.board();
        loop {
            if board.is_ending {
                return;
            }
            // one screen is never drawn twice at once
            let is_free =
                |board: &Board, task: &Task| board.screens.get(&task.id).is_none_or(|screen| !screen.is_busy);
            let next = (0..board.tasks.len()).find(|&index| is_free(&board, &board.tasks[index]));
            let Some(task) = next.and_then(|index| board.tasks.remove(index)) else {
                board = self.news.wait(board).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            let Some(screen) = board.screens.get_mut(&task.id) else {
                continue;
            };
            if matches!(screen.state, ScreenState::Off(_)) {
                continue;
            }
            screen.is_busy = true;
            let program = screen.program.take();
            let request = screen.request.clone();
            let called_off = screen.called_off.clone();
            drop(board);

            let id = task.id;
            let mut lines = Vec::new();
            let result = self.draw(program, &request, task, called_off, &mut lines);

            board = self.board();
            let script = &request.script;
            let mut lines: Vec<_> = lines
                .into_iter()
                .map(|line| ScreenLine {
                    script: script.clone(),
                    line,
                })
                .collect();
            if let Err(error) = &result {
                lines.push(ScreenLine {
                    script: script.clone(),
                    line: LogLine {
                        level: Level::Error,
                        text: format!("{error}; the screen is switched off"),
                    },
                });
            }
            board.finish(id, result, lines);
            // somebody may wait for this very screen
            self.news.notify_all();
        }
    }

    fn draw(
        &self,
        program: Option<ScreenProgram>,
        request: &ScreenRequest,
        task: Task,
        called_off: Arc<AtomicBool>,
        lines: &mut Vec<LogLine>,
    ) -> Result<(ScreenProgram, Drawn), ScreenError> {
        let now = self.start.elapsed().as_secs_f64();
        let mut values = Values::clone(&task.values);
        values.extend(request.parameters.clone());
        if request.kind == ScreenKind::Cab {
            values.set("touches", task.touches);
        }
        // a fault of ours in one screen is no reason to lose the others
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            let mut program = match program {
                Some(program) => program,
                None => {
                    let (files, limits) = (self.settings.files.clone(), self.settings.limits);
                    let made = ScreenProgram::load(
                        files,
                        &request.script,
                        request.kind,
                        limits,
                        now,
                        called_off,
                        lines,
                    )?;
                    lines.push(LogLine {
                        level: Level::Info,
                        text: "ready".to_owned(),
                    });
                    made
                }
            };
            let mut drawn = program.render(&values, now, lines)?;
            if !self.settings.leaves_post
                && let Some(picture) = drawn.picture.take()
            {
                let finished = picture.finished();
                let failed = || ScreenError::Broken("the last steps of the picture failed".to_owned());
                drawn.picture = Some(finished.ok_or_else(failed)?);
            }
            Ok((program, drawn))
        }));
        drawn.unwrap_or_else(|_| {
            Err(ScreenError::Broken(
                "it broke the program which draws it".to_owned(),
            ))
        })
    }
}

impl Board {
    fn finish(
        &mut self,
        id: u32,
        result: Result<(ScreenProgram, Drawn), ScreenError>,
        lines: Vec<ScreenLine>,
    ) {
        let room = MOST_LINES.saturating_sub(self.lines.len());
        self.lines.extend(lines.into_iter().take(room));
        // it may be gone by now
        let Some(screen) = self.screens.get_mut(&id) else {
            return;
        };
        screen.is_busy = false;
        match result {
            Ok((program, drawn)) => {
                screen.program = Some(program);
                screen.state = ScreenState::Live;
                if let Some(picture) = drawn.picture {
                    screen.picture = Some(Arc::new(picture));
                    screen.is_new = true;
                }
                let room = MOST_COMMANDS.saturating_sub(self.commands.len());
                let given = drawn.commands.into_iter().take(room);
                self.commands
                    .extend(given.map(|Command { name, parameters }| ScreenCommand {
                        screen: ScreenId(id),
                        name,
                        parameters,
                    }));
            }
            Err(error) => screen.state = ScreenState::Off(error),
        }
    }
}

impl ScriptScreens {
    /// Starts the threads which draw. There are no screens yet.
    pub fn new(settings: Settings) -> Self {
        let count = settings.workers.clamp(1, 16);
        let shared = Arc::new(Shared {
            settings,
            start: Instant::now(),
            board: Mutex::default(),
            news: Condvar::new(),
        });
        let workers = (0..count)
            .filter_map(|number| {
                let shared = shared.clone();
                std::thread::Builder::new()
                    .name(format!("script screens {number}"))
                    // the parser of Lua and the matcher of its patterns go deep
                    .stack_size(8 * 1024 * 1024)
                    .spawn(move || shared.work())
                    .ok()
            })
            .collect();
        Self { shared, workers }
    }

    /// Whether screens in the language are drawn.
    pub fn runs(&self, language: ScreenLanguage) -> bool {
        self.shared.runs(language)
    }

    /// Adds a screen, or gives the one there is with the key. Its script is loaded when the first picture is asked for. Nothing for
    /// a script whose language is switched off or not known, or which is outside of the folder of the game.
    pub fn add(&self, request: ScreenRequest) -> Option<ScreenId> {
        let language = ScreenLanguage::of(&request.script)?;
        if !self.runs(language) || !is_safe_relative_path(&request.script) {
            return None;
        }
        let mut board = self.shared.board();
        if let Some(&id) = board.keys.get(&request.key)
            && let Some(screen) = board.screens.get_mut(&id)
        {
            screen.users += 1;
            return Some(ScreenId(id));
        }
        let usual = match request.kind {
            ScreenKind::Cab => self.shared.settings.cab_frames,
            ScreenKind::External => self.shared.settings.external_frames,
        };
        let interval = FrameSchedule::effective_interval(usual, request.frames);
        let phase = FrameSchedule::phase(&request.key, interval);
        let id = board.last_id.checked_add(1)?;
        board.last_id = id;
        board.keys.insert(request.key.clone(), id);
        let schedule = FrameSchedule::new(board.frame, interval, phase);
        board.screens.insert(
            id,
            Screen {
                request,
                users: 1,
                schedule,
                state: ScreenState::Waiting,
                program: None,
                is_busy: false,
                called_off: Arc::default(),
                picture: None,
                is_new: false,
            },
        );
        Some(ScreenId(id))
    }

    /// The other half of [`Self::add`]: once everybody who asked for the screen is done with it, it is gone.
    pub fn remove(&self, id: ScreenId) {
        let mut board = self.shared.board();
        let Some(screen) = board.screens.get_mut(&id.0) else {
            return;
        };
        screen.users -= 1;
        if screen.users > 0 {
            return;
        }
        if let Some(screen) = board.screens.remove(&id.0) {
            screen.called_off.store(true, Ordering::Relaxed);
            board.keys.remove(&screen.request.key);
            board.tasks.retain(|task| task.id != id.0);
        }
    }

    /// The game goes on by a frame.
    pub fn next_frame(&self) {
        self.shared.board().frame += 1;
    }

    /// Whether the screen wants a picture; then it doesn't again for its interval. To be asked only while the screen is seen.
    pub fn is_due(&self, id: ScreenId) -> bool {
        let mut board = self.shared.board();
        let frame = board.frame;
        board
            .screens
            .get_mut(&id.0)
            .is_some_and(|screen| !matches!(screen.state, ScreenState::Off(_)) && screen.schedule.poll(frame))
    }

    /// Orders a picture with these values, and the points touched since the last one (each part from 0 to 1). An order of the
    /// screen which still waits gets the new values.
    pub fn submit(&self, id: ScreenId, values: impl Into<Arc<Values>>, touches: Vec<[f32; 2]>) {
        let values = values.into();
        let mut board = self.shared.board();
        let is_there = |screen: &Screen| !matches!(screen.state, ScreenState::Off(_));
        if !board.screens.get(&id.0).is_some_and(is_there) {
            return;
        }
        match board.tasks.iter_mut().find(|task| task.id == id.0) {
            Some(task) => {
                task.values = values;
                task.touches.extend(touches);
                task.touches.truncate(MOST_TOUCHES);
            }
            None => {
                let mut touches = touches;
                touches.truncate(MOST_TOUCHES);
                board.tasks.push_back(Task {
                    id: id.0,
                    values,
                    touches,
                });
            }
        }
        drop(board);
        self.shared.news.notify_one();
    }

    /// The pictures drawn since the last time.
    pub fn take_pictures(&self) -> Vec<(ScreenId, Arc<Picture>)> {
        let mut board = self.shared.board();
        let screens = board.screens.iter_mut();
        screens
            .filter_map(|(id, screen)| {
                let is_new = std::mem::take(&mut screen.is_new);
                let picture = screen.picture.clone().filter(|_| is_new)?;
                Some((ScreenId(*id), picture))
            })
            .collect()
    }

    /// The last picture of a screen, for a texture which has to be filled anew.
    pub fn picture(&self, id: ScreenId) -> Option<Arc<Picture>> {
        self.shared.board().screens.get(&id.0)?.picture.clone()
    }

    /// The commands the screens gave since the last time.
    pub fn take_commands(&self) -> Vec<ScreenCommand> {
        std::mem::take(&mut self.shared.board().commands)
    }

    /// What the scripts wrote, and what went wrong.
    pub fn take_log(&self) -> Vec<ScreenLine> {
        std::mem::take(&mut self.shared.board().lines)
    }

    /// How a screen is. Nothing for one which is gone.
    pub fn state(&self, id: ScreenId) -> Option<ScreenState> {
        Some(self.shared.board().screens.get(&id.0)?.state.clone())
    }
}

impl Drop for ScriptScreens {
    fn drop(&mut self) {
        let mut board = self.shared.board();
        board.is_ending = true;
        for screen in board.screens.values() {
            screen.called_off.store(true, Ordering::Relaxed);
        }
        drop(board);
        self.shared.news.notify_all();
        for worker in self.workers.drain(..) {
            // its panics are caught, and there is nobody to tell
            let _ = worker.join();
        }
    }
}
