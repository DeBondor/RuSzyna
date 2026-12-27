// SPDX-License-Identifier: MPL-2.0
//! The side of the game.

use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use crate::{helper, place};

/// The variables by which a program knows, and tells Steam, as which game it runs.
const NUMBER: [&str; 2] = ["SteamAppId", "SteamGameId"];
/// The helper has this long to leave by itself.
const GOODBYE: Duration = Duration::from_secs(3);
/// After so many refusals in a row Steam isn't asked again.
const REFUSALS: u32 = 10;

/// How the hours are counted.
pub struct Plan {
    /// Starts the helper, a program which calls [`helper::run`] and leaves with what it gives.
    pub helper: Box<dyn Fn() -> Command + Send>,
    /// The process of the Steam which runs.
    pub steam: Box<dyn Fn() -> Option<u32> + Send>,
    /// So often is looked how the helper is.
    pub look: Duration,
    /// So long is waited for a Steam which doesn't run, or didn't want us.
    pub pause: Duration,
}

impl Plan {
    /// For this number of a game at Steam. Nothing if Steam started this program as that game and counts by itself.
    pub fn new(game: u32, helper: impl Fn() -> Command + Send + 'static) -> Option<Self> {
        let game = game.to_string();
        if std::env::var(NUMBER[0]).is_ok_and(|number| number == game) {
            return None;
        }
        let helper = move || {
            let mut command = helper();
            command.envs(NUMBER.map(|name| (name, &game)));
            command
        };
        Some(Self {
            helper: Box::new(helper),
            steam: Box::new(|| place::running().map(|steam| steam.process)),
            look: Duration::from_millis(500),
            pause: Duration::from_secs(20),
        })
    }
}

/// Steam counts the time as long as this lives.
pub struct Hours {
    /// When it is dropped the thread lets the helper go.
    _goes_on: Sender<()>,
    is_stopped: Arc<AtomicBool>,
}

/// How a helper ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// The game doesn't want it any more.
    Wanted,
    /// Steam didn't take it.
    Refused,
    /// Steam was closed.
    Closed,
    /// It crashed, or couldn't be started.
    Broken,
    /// Somebody ended it while Steam runs: *Stop* was pressed there.
    Stopped,
}

impl Hours {
    /// Begins, as soon as Steam runs. No harm is done when it never does.
    pub fn count(plan: Plan) -> std::io::Result<Self> {
        let (goes_on, over) = channel();
        let is_stopped = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&is_stopped);
        std::thread::Builder::new().name("hours".into()).spawn(move || {
            if follow(&plan, &over) == End::Stopped {
                stopped.store(true, Ordering::Relaxed);
            }
        })?;
        Ok(Self {
            _goes_on: goes_on,
            is_stopped,
        })
    }

    /// Whether the player pressed *Stop* in Steam, told once. Nothing is counted any more then.
    pub fn is_stopped(&self) -> bool {
        self.is_stopped.swap(false, Ordering::Relaxed)
    }
}

/// Keeps a helper there while Steam runs. Gives the reason for the end.
fn follow(plan: &Plan, over: &Receiver<()>) -> End {
    let mut refusals = 0;
    loop {
        if let Some(steam) = (plan.steam)() {
            match hold(plan, over, steam) {
                End::Refused => {
                    refusals += 1;
                    if refusals == 1 {
                        tracing::info!(
                            "Steam doesn't count the time: nobody is signed in, or the game isn't theirs"
                        );
                    }
                    if refusals == REFUSALS {
                        return End::Refused;
                    }
                }
                End::Closed => refusals = 0,
                end => return end,
            }
        }
        if !waits(over, plan.pause) {
            return End::Wanted;
        }
    }
}

/// Lets time pass. Whether the game still wants the hours.
fn waits(over: &Receiver<()>, time: Duration) -> bool {
    matches!(over.recv_timeout(time), Err(RecvTimeoutError::Timeout))
}

/// Starts a helper and stays with it until one of all ends.
fn hold(plan: &Plan, over: &Receiver<()>, steam: u32) -> End {
    let mut command = (plan.helper)();
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!("Steam can't count the time: {error}");
            return End::Broken;
        }
    };
    let mut is_told = false;
    loop {
        if !waits(over, plan.look) {
            leave(child);
            return End::Wanted;
        }
        match child.try_wait() {
            Ok(None) => {}
            Ok(Some(status)) => return meaning(status, (plan.steam)() == Some(steam)),
            Err(error) => {
                tracing::warn!("nobody knows whether Steam counts the time: {error}");
                leave(child);
                return End::Broken;
            }
        }
        if (plan.steam)() != Some(steam) {
            leave(child);
            return End::Closed;
        }
        if !is_told {
            is_told = true;
            tracing::info!("Steam counts the time");
        }
    }
}

/// What the end of a helper means, which nobody here asked for. `is_there` is whether the same Steam still runs.
fn meaning(status: ExitStatus, is_there: bool) -> End {
    let is_code = |code: u8| status.code() == Some(i32::from(code));
    let end = if is_code(helper::REFUSED) {
        End::Refused
    } else if is_code(helper::CLOSED) || !is_there {
        End::Closed
    } else if has_crashed(status) {
        End::Broken
    } else {
        End::Stopped
    };
    if end == End::Broken {
        tracing::warn!("the helper for Steam crashed ({status}), the time isn't counted any more");
    }
    end
}

/// The faults of Windows are codes with the highest bit set. -1 has it too, but that is what programs like to end others with.
#[cfg(not(unix))]
fn has_crashed(status: ExitStatus) -> bool {
    status.code().is_some_and(|code| code < -1)
}

/// Whoever is ended from outside gets SIGHUP, SIGINT, SIGKILL or SIGTERM.
#[cfg(unix)]
fn has_crashed(status: ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    status
        .signal()
        .is_some_and(|signal| ![1, 2, 9, 15].contains(&signal))
}

/// Ends the helper: it leaves by itself once its standard input ends, and is made to when it doesn't.
fn leave(mut child: Child) {
    drop(child.stdin.take());
    let end = Instant::now() + GOODBYE;
    while Instant::now() < end {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _it_is_gone_already = child.kill();
    let _nobody_minds = child.wait();
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::sync::atomic::AtomicU32;

    use super::*;

    const ROLE: &str = "RSZ_PLAYTIME_ROLE";

    /// No test, but the program the others start as their helper: it does what [`ROLE`] says.
    #[test]
    #[ignore = "a helper of the other tests"]
    fn plays_the_helper() {
        let role = std::env::var(ROLE).unwrap_or_default();
        if let Ok(code) = role.parse::<i32>() {
            std::process::exit(code);
        }
        if role == "waits" {
            let mut all = Vec::new();
            std::io::stdin().read_to_end(&mut all).expect("it ends");
            std::process::exit(0);
        }
    }

    fn helper(role: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().expect("a test is a program"));
        command
            .args(["--exact", "hours::tests::plays_the_helper", "--ignored"])
            .env(ROLE, role);
        command
    }

    /// A Steam with a number which can be changed, 0 when it doesn't run, and helpers which do this. How many were started is counted.
    fn plan(role: &'static str, steam: &Arc<AtomicU32>) -> (Plan, Arc<AtomicU32>) {
        let started = Arc::new(AtomicU32::new(0));
        let (counted, steam) = (Arc::clone(&started), Arc::clone(steam));
        let plan = Plan {
            helper: Box::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
                helper(role)
            }),
            steam: Box::new(move || Some(steam.load(Ordering::SeqCst)).filter(|process| *process != 0)),
            look: Duration::from_millis(10),
            pause: Duration::from_millis(10),
        };
        (plan, started)
    }

    /// Until this is so, or a while has gone by.
    fn until(mut is_so: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if is_so() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn a_helper_is_there_while_steam_is() {
        let steam = Arc::new(AtomicU32::new(0));
        let (plan, started) = plan("waits", &steam);
        let (goes_on, over) = channel::<()>();
        let thread = std::thread::spawn(move || follow(&plan, &over));
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(started.load(Ordering::SeqCst), 0, "there is no Steam yet");
        steam.store(7, Ordering::SeqCst);
        assert!(until(|| started.load(Ordering::SeqCst) == 1));
        // it was closed and opened again: another one, to which nothing was said
        steam.store(8, Ordering::SeqCst);
        assert!(until(|| started.load(Ordering::SeqCst) == 2));
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(started.load(Ordering::SeqCst), 2, "one is enough");
        drop(goes_on);
        assert_eq!(thread.join().expect("no panic"), End::Wanted);
    }

    #[test]
    fn who_isnt_taken_asks_only_a_few_times() {
        let steam = Arc::new(AtomicU32::new(7));
        let (plan, started) = plan("3", &steam);
        let (_goes_on, over) = channel::<()>();
        assert_eq!(follow(&plan, &over), End::Refused);
        assert_eq!(started.load(Ordering::SeqCst), REFUSALS);
    }

    #[test]
    fn stop_in_steam_is_told_once() {
        // Steam ends a game as Windows ends any program: by a code of its own
        let steam = Arc::new(AtomicU32::new(7));
        let hours = Hours::count(plan("1", &steam).0).expect("a thread");
        assert!(until(|| hours.is_stopped()));
        assert!(!hours.is_stopped());
    }

    #[test]
    fn an_end_has_the_right_meaning() {
        let ends = |code: &str| {
            let mut command = helper(code);
            command.stdout(Stdio::null()).status().expect("it runs")
        };
        assert_eq!(meaning(ends("1"), true), End::Stopped);
        #[cfg(windows)]
        assert_eq!(meaning(ends("-1"), true), End::Stopped);
        // Steam takes its games with it, and then nobody pressed anything
        assert_eq!(meaning(ends("1"), false), End::Closed);
        assert_eq!(meaning(ends("4"), true), End::Closed);
        assert_eq!(meaning(ends("3"), true), End::Refused);
        #[cfg(windows)]
        assert_eq!(meaning(ends("-1073741819"), true), End::Broken);
    }

    #[test]
    fn a_program_which_isnt_there_is_no_reason_to_try_again() {
        let steam = Arc::new(AtomicU32::new(7));
        let (mut plan, _) = plan("waits", &steam);
        plan.helper = Box::new(|| Command::new("there-is-no-such-program"));
        let (_goes_on, over) = channel::<()>();
        assert_eq!(follow(&plan, &over), End::Broken);
    }

    #[test]
    fn the_helper_knows_the_number() {
        let plan = Plan::new(1_033_030, || Command::new("x")).expect("Steam didn't start this test");
        let command = (plan.helper)();
        let set: Vec<_> = command.get_envs().collect();
        for name in NUMBER {
            assert!(set.contains(&(name.as_ref(), Some("1033030".as_ref()))), "{name}");
        }
    }
}
