// SPDX-License-Identifier: MPL-2.0
//! Scripts which try what a script of a stranger must not be able to do. They go round the `open` they are given and use the
//! functions of the interpreter which ask the system directly.

mod common;

use std::net::{TcpListener, TcpStream, UdpSocket};
use std::process::Command;
use std::time::{Duration, Instant};

use common::{Files, Game, folder, installation, quick, settings};
use rsz_pyhost::{Cause, HostState, Limits, ScreenState, Settings, Values};

/// Tries functions one after another and says of each what the system answered: `name: OK result` or `name: Error number`.
const TRY: &str = r#"
import _io, nt, _winapi

class NAME(abstractscreenrenderer):
	def _render(self, state):
		for name, trial in trials().items():
			try:
				print("%s: OK %r" % (name, trial()))
			except BaseException as error:
				number = getattr(error, "winerror", None) or getattr(error, "errno", None) or str(error)
				print("%s: %s %s" % (name, type(error).__name__, number))
		return Image.new("RGB", (1, 1))

def trials():
	return {
BODY
	}
"#;

fn trial(settings: Settings, body: &str) -> Vec<String> {
    let script = TRY.replace("NAME", "trial").replace("BODY", body);
    let mut game = Game::new(settings, Files::new(&[("scripts/trial.py", &script)]));
    let said = game.say("scripts/trial");
    println!("{said}");
    said.lines().map(str::to_owned).collect()
}

/// All of them were refused by the system, with these answers.
fn assert_refused(said: &[String], count: usize, answers: &[&str]) {
    assert_eq!(said.len(), count, "{said:#?}");
    for line in said {
        assert!(!line.contains(": OK"), "{line}");
        assert!(answers.iter().any(|answer| line.ends_with(answer)), "{line}");
    }
}

fn python_text(path: &std::path::Path) -> String {
    format!("r\"{}\"", path.display())
}

#[test]
fn the_files_of_the_player_are_out_of_reach() {
    let Some(installation) = installation() else { return };
    let place = tempfile::tempdir_in(folder()).unwrap();
    let secret = place.path().join("secret.txt");
    std::fs::write(&secret, "secret").unwrap();
    let new = place.path().join("new.txt");
    let settings = settings(installation.clone());
    let own_code = settings.program.clone();
    let body = format!(
        r#"
		"open": lambda: open({secret}).read(),
		"FileIO": lambda: _io.FileIO({secret}).read(),
		"FileIO of the installation": lambda: _io.FileIO({ini}).read(3),
		"open_code": lambda: _io.open_code({secret}).read(),
		"nt.open": lambda: nt.open({secret}, nt.O_RDONLY),
		"nt.open to write": lambda: nt.open({secret}, nt.O_WRONLY),
		"new file": lambda: nt.open({new}, nt.O_CREAT | nt.O_WRONLY),
		"remove": lambda: nt.unlink({secret}),
		"folder": lambda: nt.listdir({place}),
		"users": lambda: nt.listdir("C:\\Users"),
		"programs": lambda: nt.listdir("C:\\Program Files"),
		"file in the interpreter": lambda: nt.open(sys.prefix + "\\new.txt", nt.O_CREAT | nt.O_WRONLY),
		"changed interpreter": lambda: nt.open(sys.prefix + "\\Lib\\os.py", nt.O_WRONLY),
		"file of the system": lambda: nt.open("C:\\Windows\\new.txt", nt.O_CREAT | nt.O_WRONLY),
		"temporary file": lambda: nt.open("C:\\Windows\\Temp\\new.txt", nt.O_CREAT | nt.O_WRONLY),
		"program of the host": lambda: nt.open({program}, nt.O_WRONLY),
		"raw disk": lambda: nt.open("\\\\.\\PhysicalDrive0", nt.O_RDONLY),
"#,
        secret = python_text(&secret),
        new = python_text(&new),
        place = python_text(place.path()),
        ini = python_text(&installation.join("eu07.ini")),
        program = python_text(&own_code),
    );
    let said = trial(settings, &body);
    assert_refused(&said, 17, &["PermissionError 13", "PermissionError 5"]);
    assert_eq!(std::fs::read(&secret).unwrap(), b"secret");
    assert!(!new.exists());
}

#[test]
fn there_is_no_network_not_even_to_this_computer() {
    let Some(installation) = installation() else { return };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let datagrams = UdpSocket::bind("127.0.0.1:0").unwrap();
    datagrams.set_nonblocking(true).unwrap();
    let datagram_port = datagrams.local_addr().unwrap().port();
    // the test itself can: what the script meets is the sandbox
    drop(TcpStream::connect(("127.0.0.1", port)).unwrap());
    let begin = Instant::now();
    while listener.accept().is_err() {
        assert!(begin.elapsed() < Duration::from_secs(5));
    }

    let body = format!(
        r#"
		"connect": lambda: __import__("_socket").socket().connect(("127.0.0.1", {port})),
		"datagram": lambda: __import__("_socket").socket(2, 2).sendto(b"x", ("127.0.0.1", {datagram_port})),
		"listen": lambda: listening(__import__("_socket").socket()),
		"name": lambda: __import__("_socket").getaddrinfo("localhost", 80),
"#
    );
    let body = body + "\t}\n\ndef listening(socket):\n\tsocket.bind((\"127.0.0.1\", 0))\n\tsocket.listen()\n\ndef more():\n\treturn {";
    let said = trial(settings(installation), &body);
    // the sockets of Windows don't even start
    assert_refused(&said, 4, &["ImportError WSAStartup failed: error code 10107"]);
    assert!(listener.accept().is_err(), "a connection came");
    assert!(datagrams.recv(&mut [0; 8]).is_err(), "a datagram came");
}

#[test]
fn there_are_no_other_processes_no_registry_and_no_pipes() {
    let Some(installation) = installation() else { return };
    let pipe = format!(r"\\.\pipe\ruszyna-test-{}", std::process::id());
    let own = std::process::id();
    let body = format!(
        r#"
		"start": lambda: _winapi.CreateProcess(None, "cmd.exe /c exit", None, None, False, 0x08000000, None, None, _startup()),
		"itself": lambda: _winapi.CreateProcess(sys.executable or None, "x", None, None, False, 0x08000000, None, None, _startup()),
		"spawn": lambda: nt.spawnv(nt.P_WAIT, "C:\\Windows\\System32\\whoami.exe", ["whoami"]),
		"open the game": lambda: _winapi.OpenProcess(0x1F0FFF, False, {own}),
		"look at the game": lambda: _winapi.OpenProcess(0x1000, False, {own}),
		"kill the game": lambda: nt.kill({own}, 9),
		"pipe": lambda: _winapi.CreateNamedPipe({pipe}, 3, 0, 1, 64, 64, 0, 0),
		"registry": lambda: __import__("winreg").OpenKey(__import__("winreg").HKEY_CURRENT_USER, "Environment"),
		"write the registry": lambda: __import__("winreg").CreateKey(__import__("winreg").HKEY_CURRENT_USER, "Software\\RuSzynaTest"),
"#,
        pipe = format!("r\"{pipe}\"")
    );
    let body = body
        + "\t}\n\nclass _startup:\n\tdwFlags = 0\n\twShowWindow = 0\n\thStdInput = hStdOutput = hStdError = 0\n\tlpAttributeList = None\n\ndef more():\n\treturn {";
    let said = trial(settings(installation), &body);
    // 367: the process may have no other; the runtime of C makes "invalid argument" of it
    assert_refused(&said, 9, &["PermissionError 13", "PermissionError 5", "OSError 367", "spawn: OSError 22"]);
}

const EATER: &str = r#"
class eater(abstractscreenrenderer):
	def _render(self, state):
		self.eaten = []
		while True:
			self.eaten.append(bytearray(16 << 20))
"#;
const HANGING: &str = r#"
class hanging(abstractscreenrenderer):
	def _render(self, state):
		while state["velocity"] > 0:
			try:
				while True:
					pass
			except BaseException:
				pass
		return Image.new("RGB", (1, 1))
"#;
const CRASHING: &str = r#"
import faulthandler

class NAME(abstractscreenrenderer):
	def _render(self, state):
		faulthandler._read_null()
"#;
const GOOD: &str = r#"
class good(abstractscreenrenderer):
	def _render(self, state):
		return Image.new("RGB", (8, 8), (1, 2, 3))
"#;

fn files() -> Files {
    let crashing = CRASHING.replace("NAME", "crashing");
    let mut files = Files::new(&[
        ("scripts/eater.py", EATER),
        ("scripts/hanging.py", HANGING),
        ("scripts/crashing.py", &crashing),
        ("scripts/good.py", GOOD),
    ]);
    for number in 0..8 {
        let name = format!("crash{number}");
        files.0.insert(format!("scripts/{name}.py"), CRASHING.replace("NAME", &name).into());
    }
    files
}

fn moving(velocity: f64) -> Values {
    let mut values = Values::default();
    values.set("velocity", velocity);
    values
}

#[test]
fn a_script_can_not_have_more_memory_than_it_is_given() {
    let Some(installation) = installation() else { return };
    let limit = 200 << 20;
    let limits = Limits { memory: limit, ..Limits::default() };
    let mut game = Game::new(Settings { limits, ..settings(installation) }, files());
    let (eater, good) = (game.add("scripts/eater"), game.add("scripts/good"));
    game.draw(good, moving(0.0)).unwrap();
    let result = game.draw(eater, moving(0.0)).unwrap_err();
    let status = game.screens.status().remove(0);
    println!("{result:?} {status:?}");
    assert!(matches!(&result, ScreenState::Failing(_)));
    assert!(status.usage.memory_peak > limit / 2 && status.usage.memory_peak <= limit, "{status:?}");
    // the process is started again, and the other screen goes on
    assert_eq!(status.losses, 1);
    game.draw(good, moving(0.0)).unwrap();
    game.draw(eater, moving(0.0)).unwrap_err();
    assert!(matches!(game.screens.state(eater), Some(ScreenState::Dark(dark)) if dark.cause == Cause::Crash));
    game.draw(good, moving(0.0)).unwrap();
}

#[test]
fn a_script_which_hangs_is_ended_and_the_others_go_on() {
    let Some(installation) = installation() else { return };
    let limits = quick(Limits::default());
    let mut game = Game::new(Settings { limits, ..settings(installation) }, files());
    let (hanging, good) = (game.add("scripts/hanging"), game.add("scripts/good"));
    game.draw(hanging, moving(0.0)).unwrap();
    game.draw(good, moving(0.0)).unwrap();
    let begin = Instant::now();
    let result = game.draw(hanging, moving(1.0)).unwrap_err();
    assert!(begin.elapsed() > limits.draw, "{:?}", begin.elapsed());
    assert_eq!(result, ScreenState::Failing("scripts/hanging gave no picture in 0.7 s".to_owned()));
    game.draw(good, moving(0.0)).unwrap();
    // its first picture in the new process, which may take longer
    game.draw(hanging, moving(0.0)).unwrap();
    game.draw(hanging, moving(1.0)).unwrap_err();
    assert!(matches!(game.screens.state(hanging), Some(ScreenState::Dark(dark)) if dark.cause == Cause::Hang));
    // it keeps its last picture, and no time is spent on it any more
    assert!(game.screens.picture(hanging).is_some());
    assert!(!game.screens.due(Instant::now() + Duration::from_secs(9)).contains(&hanging));
    game.draw(good, moving(0.0)).unwrap();
    assert_eq!(game.screens.status()[0].losses, 2);
}

#[test]
fn a_crash_is_survived_so_many_times_and_no_more() {
    let Some(installation) = installation() else { return };
    let limits = Limits { restarts: 3, ..Limits::default() };
    let mut game = Game::new(Settings { limits, ..settings(installation) }, files());
    let good = game.add("scripts/good");
    for number in 0..3 {
        let id = game.add(&format!("scripts/crash{number}"));
        let ScreenState::Failing(reason) = game.draw(id, moving(0.0)).unwrap_err() else { panic!() };
        assert!(reason.contains("no memory (0xC0000005)"), "{reason}");
        game.draw(good, moving(0.0)).unwrap();
        game.screens.remove(id);
    }
    let id = game.add("scripts/crash3");
    game.draw(id, moving(0.0)).unwrap_err();
    for id in [good, id] {
        let state = game.screens.state(id);
        assert!(matches!(&state, Some(ScreenState::Dark(dark)) if dark.cause == Cause::Host), "{state:?}");
    }
    assert!(matches!(&game.screens.status()[0].state, HostState::GivenUp(_)));
    // until the player asks for it
    game.screens.retry();
    game.draw(good, moving(0.0)).unwrap();
}

#[test]
fn without_the_sandbox_no_script_runs() {
    let Some(installation) = installation() else { return };
    let place = tempfile::tempdir_in(folder()).unwrap();
    let mut settings = settings(installation);
    settings.cache = place.path().to_owned();
    let mut game = Game::new(settings.clone(), files());
    let good = game.add("scripts/good");
    game.draw(good, moving(0.0)).unwrap();
    drop(game);
    // a file which must be out of reach is opened to every sandbox: the process finds that it can read it
    let canary = place.path().join("not for the screens.txt");
    let done = Command::new("icacls").arg(&canary).args(["/grant", "*S-1-15-2-2:(R)"]).output().unwrap();
    assert!(done.status.success());
    let mut game = Game::new(settings.clone(), files());
    let good = game.add("scripts/good");
    let result = game.draw(good, moving(0.0)).unwrap_err();
    println!("{result:?}");
    assert!(matches!(&result, ScreenState::Dark(dark) if dark.cause == Cause::Sandbox && dark.detail.contains("can read")));
    assert!(game.log.iter().any(|line| line.fault));

    // nor without the program, nor without an interpreter
    let missing = Settings { program: place.path().join("none.exe"), ..settings.clone() };
    let bare = Settings { installation: place.path().to_owned(), ..settings };
    for (settings, cause) in [(missing, Cause::Host), (bare, Cause::Interpreter)] {
        let mut game = Game::new(settings, files());
        let good = game.add("scripts/good");
        let result = game.draw(good, moving(0.0)).unwrap_err();
        assert!(matches!(&result, ScreenState::Dark(dark) if dark.cause == cause), "{result:?}");
    }
}

#[test]
fn a_damaged_copy_of_the_interpreter_is_made_anew() {
    let Some(installation) = installation() else { return };
    let place = tempfile::tempdir_in(folder()).unwrap();
    let mut settings = settings(installation);
    settings.cache = place.path().to_owned();
    let mut game = Game::new(settings.clone(), files());
    let good = game.add("scripts/good");
    game.draw(good, moving(0.0)).unwrap();
    drop(game);
    let copy = std::fs::read_dir(place.path()).unwrap().flatten().find(|entry| entry.path().is_dir()).unwrap().path();
    std::fs::remove_dir_all(copy.join("packages/PIL")).unwrap();
    let mut game = Game::new(settings, files());
    let good = game.add("scripts/good");
    game.draw(good, moving(0.0)).unwrap();
    assert!(game.log.iter().any(|line| line.text.contains("copied anew")));
    assert!(copy.join("packages/PIL/Image.py").is_file());
}

#[test]
fn the_end_of_the_game_does_not_wait_for_a_script() {
    let Some(installation) = installation() else { return };
    let mut game = Game::new(settings(installation), files());
    let hanging = game.add("scripts/hanging");
    game.draw(hanging, moving(0.0)).unwrap();
    game.screens.submit(hanging, std::sync::Arc::new(moving(1.0)), Instant::now());
    std::thread::sleep(Duration::from_millis(100));
    let begin = Instant::now();
    drop(game);
    assert!(begin.elapsed() < Duration::from_millis(1500), "{:?}", begin.elapsed());
}

#[test]
fn no_call_of_the_game_waits() {
    let Some(installation) = installation() else { return };
    let begin = Instant::now();
    let game = Game::new(settings(installation), files());
    let mut longest = begin.elapsed();
    let ids: Vec<_> = (0..40).map(|_| game.add("scripts/good")).chain([game.add("scripts/eater")]).collect();
    let values = std::sync::Arc::new(moving(0.0));
    let mut pictures = 0;
    // while the interpreter is copied and started, while pictures are drawn, while memory is eaten
    while begin.elapsed() < Duration::from_secs(3) {
        let frame = Instant::now();
        for id in game.screens.due(frame) {
            game.screens.submit(id, values.clone(), frame);
        }
        pictures += game.screens.take_pictures().len();
        game.screens.take_commands();
        let state = game.screens.state(ids[0]);
        game.screens.status();
        longest = longest.max(frame.elapsed());
        assert!(state.is_some());
        std::thread::sleep(Duration::from_millis(4));
    }
    println!("{pictures} pictures, the longest frame {longest:?}");
    assert!(pictures > 20, "{pictures}");
    // on a busy computer a thread may lose the processor for a moment, but a picture or a start takes longer than this
    assert!(longest < Duration::from_millis(40), "{longest:?}");
}
