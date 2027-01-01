// SPDX-License-Identifier: MPL-2.0
//! A small line with one locomotive, made up here, and the whole game on it without a window and a device.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_app::content::files::mount;
use rsz_app::content::vehicle::VehicleKind;
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::game::{Begin, Event, Game, Progress, Setup};
use rsz_app::play::Play;
use rsz_app::world::running::RunningMaker;
use rsz_app::world::scene::Scene;
use rsz_app::world::{Act, Made, Me, News, World, WorldMaker, WorldSound};
use rsz_input::{Command, InputConfig, InputEvent, Key, Phase};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_launcher_core::text::Message;
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};

pub const STEP: f64 = 1.0 / 60.0;
/// Where the locomotive begins on the line, metres from the point 0, 0: far enough for another weather.
pub const ALONG: f64 = 6000.0;

const ENGINE: &str = "\
Param. Category=train M=80000 Mred=14000 Vmax=125 PWR=2000 SandCap=400 HeatingP=400 LightP=1
Dimensions: L=16 H=4.25 W=2.90 Cx=0.45 CoGH=1.75 Floor=1.45
Wheels: D=1.250 Tw=1.435 AIM=1800 Axle=Bo'Bo' BearingType=Roll Ad=2.9 Bd=8.6 Rmin=90
Brake: BrakeValve=LSt Size=16 NBpA=4 MBF=80 MaxBP=3.9 MaxLBP=3.8 MaxASBP=1.2 BCN=8 BCR=0.11 BCD=0.06 BCM=5.4 BCS=1.1 BSA=0.5 BRE=0.9 BM=P10-Bg Vv=0.80 MinCP=7.2 MaxCP=8.8 CompressorSpeed=0.055 HiPP=5.0 LoPP=3.4
BuffCoupl. CType=Screw kB=9000 DmaxB=0.11 FmaxB=700 kC=5000 DmaxC=0.12 FmaxC=850 beta=0.55 AllowedFlag=103 ControlType=made
Cntrl. BrakeSystem=Pneumatic BCPN=6 BDelay1=20 BDelay2=8 BDelay3=42 BDelay4=20 BrakeDelays=GPR BrakeHandle=FV4a LocBrakeHandle=FD1 LocalBrake=PneumaticBrake ManualBrake=Yes ASB=Manual MCPN=25 SCPN=3 AutoRelay=No IniCDelay=0.4 SCDelay=0.25 SCDDelay=0.06 MaxTachoSpeed=150
-1 0.55 -1 13 Pneumatic
0 0.5 -1 8 Pneumatic
1 0.45 -1 8 Pneumatic
2 0.42 -1 8 Pneumatic
3 0.39 -1 8 Pneumatic
4 0.36 -1 8 Pneumatic
5 0.33 -1 9 Pneumatic
6 0 -1 17 Pneumatic
Light: Light=Generator LGeneratorEngine=Main LMaxVoltage=110 LMaxCurrent=120 AlterLight=Accumulator AlterLCap=160 AlterLRS=Generator AlterLMaxVoltage=110
Power: EnginePower=CurrentCollector MaxVoltage=3600 MaxCurrent=1300 MinH=0.45 MaxH=2.25 CSW=1.35 MinV=1800 MinPress=3.5 MaxPress=5.0 PhysicalLayout=3
Engine: EngineType=ElectricSeriesMotor Volt=1500 Trans=19:73 WindingRes=0.2 nmax=2150
MotorParamTable:
0 22.47 250 148.6 250
1 18.9 285 125 285
END-MPT
Circuit: CircuitRes=0.1 IminLo=300 IminHi=400 ImaxLo=480 ImaxHi=640
RList: Size=1 RVent=Automatic RVentnmax=1800 RVentCutOff=0.5
0 0 0 0 0
1 11.6 1 4 1
END-RL
";

const LOOK: &str = "\
models: body.t3d
endmodels
cab1definition:
  -1.35 1.45 4.0 1.35 1.45 7.0
  driver1pos: 0 2.8 5.0
  driver1sitpos: 0 2.6 5.2
  cab1model: cab.t3d
  battery_sw: button rot 0.1 0 0
  luascreen: { panel.lua target: screen }
cab2definition:
  -1.35 1.45 -7.0 1.35 1.45 -4.0
  driver2pos: 0 2.8 -5.0
  driver2sitpos: 0 2.6 -5.2
  cab2model: cab.t3d
";

const SCREEN: &str = "\
local screen = {}
function screen.render(state)
    return eu07.image(64, 32, { 20, 200, 60 })
end
return screen
";

/// A submodel of one triangle or more, as the files of models have it.
fn part(name: &str, map: &str, corners: &[&str]) -> String {
    format!(
        "parent: none\ntype: mesh\nname: {name}\nanim: false\nambient: 255 255 255\ndiffuse: 255 255 255\nspecular: 0 0 0\n\
         selfillum: false\nwire: false\nwiresize: 1\nopacity: 100\nmap: {map}\nmaxdistance: -1\nmindistance: 0\n\
         transform:\n1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\nnumverts: {}\n0\n{}\n",
        corners.len(),
        corners.join("\n")
    )
}

fn write(root: &Path, more: &str, files: &[(&str, &str)]) {
    let cab = part(
        "screen",
        "glass",
        &["0 6 2 0 0", "-0.4 6 2.4 1 1", "-0.4 6 2 1 0"],
    ) + &part(
        "button",
        "none",
        &["0.5 5.9 2 0 0", "0.6 5.9 2 1 0", "0.5 5.9 2.1 0 1"],
    );
    let body = part("body", "none", &["-1 0 1 0 0", "1 0 1 1 0", "0 0 2 0 1"]);
    let line = format!(
        "//$g PUWG1992 571000 244000\n{more}\nFirstInit\n\
         node -1 0 line track normal 12000 1.435 0.15 25 20 0 flat unvis\n0 0.2 0 0\n0 0 0\n0 0 0\n0 0.2 12000 0\n0\nendtrack\n\
         trainset none line {ALONG} 0\nnode -1 0 FIRST dynamic made none engine 0 headdriver 0 0 enddynamic\nendtrainset\n\
         time 12:00 4:30 20:00 endtime\n"
    );
    let own = [
        ("scenery/line.scn", line.as_str()),
        ("dynamic/made/engine.fiz", ENGINE),
        ("dynamic/made/engine.mmd", LOOK),
        ("dynamic/made/body.t3d", &body),
        ("dynamic/made/cab.t3d", &cab),
        ("dynamic/made/panel.lua", SCREEN),
    ];
    for (file, text) in own.iter().chain(files) {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    }
}

pub type Change = fn(&mut Scene);

/// The running world with something changed in what is seen of it.
struct Changed(Box<dyn World>, Change);

impl World for Changed {
    fn step(&mut self, dt: f64, me: &Me) {
        self.0.step(dt, me);
    }

    fn act(&mut self, act: Act) {
        self.0.act(act);
    }

    fn know_form(&mut self, kind: &Arc<VehicleKind>, form: &Arc<rsz_walk::VehicleWalk>) {
        self.0.know_form(kind, form);
    }

    fn show(&mut self, scene: &mut Scene) {
        self.0.show(scene);
        self.1(scene);
    }

    fn take_news(&mut self) -> Vec<News> {
        self.0.take_news()
    }
}

struct Maker(Change, Option<Box<dyn WorldSound>>);

impl WorldMaker for Maker {
    fn make(self: Box<Self>, content: &Arc<Content>, watch: &Watch) -> Result<Made, Message> {
        let maker = RunningMaker {
            vehicle: Some("FIRST".to_owned()),
            ..RunningMaker::default()
        };
        let made = Box::new(maker).make(content, watch)?;
        Ok(Made {
            world: Box::new(Changed(made.world, self.0)),
            sound: self.1.or(made.sound),
            ..made
        })
    }
}

/// What a game begins with.
pub struct Begun {
    /// Lines of the scenery before its track.
    pub more: &'static str,
    /// Other files.
    pub files: &'static [(&'static str, &'static str)],
    pub wish: Wish,
    pub settings: fn(&mut Settings),
    pub threaded: bool,
    pub change: Change,
    /// Instead of the sounds of the running world.
    pub sound: Option<Box<dyn WorldSound>>,
    pub service: Option<rsz_app::live::Service>,
}

impl Default for Begun {
    fn default() -> Self {
        Self {
            more: "",
            files: &[],
            wish: Wish::default(),
            settings: |_| {},
            threaded: false,
            change: |_| {},
            sound: None,
            service: None,
        }
    }
}

/// A game which is played.
pub struct Drive {
    pub game: Game,
    target: Offscreen,
    _gpu: Gpu,
    _folders: [tempfile::TempDir; 2],
}

impl Begun {
    /// Loads it until one can play. None without a card.
    pub fn play(self) -> Option<Drive> {
        let gpu = match Gpu::headless(&GpuOptions::default()) {
            Ok(gpu) => gpu,
            Err(error) => {
                eprintln!("nobody plays: {error}");
                return None;
            }
        };
        let world = tempfile::tempdir().expect("a folder");
        write(world.path(), self.more, self.files);
        let home = tempfile::tempdir().expect("a folder");
        let folders = Folders::at(home.path()).expect("the folders of a player");
        let mut settings = Settings::default();
        settings.graphics.quality = Quality::Low;
        (self.settings)(&mut settings);
        let setup = Setup {
            settings,
            settings_dir: Some(folders.settings.clone()),
            lent: Vec::new(),
            keys: InputConfig::default(),
            safe_mode: SafeMode::Off,
            cache: Some(folders.cache.clone()),
            pictures: None,
            system_language: Some("en_GB".into()),
            sound: true,
            threaded: self.threaded,
        };
        let root = world.path().to_owned();
        let begin = Begin {
            files: Box::new(move || mount(&root, None, None, false)),
            wish: Wish {
                scenery: "line.scn".into(),
                seed: 1,
                ..self.wish
            },
            maker: Box::new(Maker(self.change, self.sound)),
            live_weather: false,
        };
        let mut game = Game::new(&gpu, setup, begin).expect("a game");
        // nobody is asked on the internet, whatever a test does
        let nobody: rsz_app::live::Service = Arc::new(|_: &str| Err("nobody".to_owned()));
        game.set_weather_service(self.service.unwrap_or(nobody));
        let mut drive = Drive {
            game,
            target: Offscreen::new(&gpu, 480, 270),
            _gpu: gpu,
            _folders: [world, home],
        };
        let begun = Instant::now();
        while drive.game.progress() == Some(Progress::Loading) {
            drive.frames(1);
            std::thread::sleep(Duration::from_millis(2));
            assert!(begun.elapsed().as_secs() < 120, "the loading never ends");
        }
        let fault = drive.game.fault().cloned();
        assert_eq!(drive.game.progress(), Some(Progress::Playing), "{fault:?}");
        Some(drive)
    }
}

impl Drive {
    pub fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.game.frame(&self.target.target(), STEP, &[]);
        }
    }

    pub fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let begun = Instant::now();
        while !done(self) {
            assert!(begun.elapsed().as_secs() < 30, "{what}");
            self.frames(1);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    pub fn play(&mut self) -> &mut Play {
        self.game.play().expect("somebody plays")
    }

    pub fn scene(&mut self) -> Arc<Scene> {
        Arc::clone(self.play().scene())
    }

    /// A key of the keyboard with the ones held with it.
    pub fn keys(&mut self, keys: &[Key]) {
        for key in keys {
            self.game.event(Event::Key(*key, true));
        }
        self.frames(2);
        for key in keys.iter().rev() {
            self.game.event(Event::Key(*key, false));
        }
        self.frames(4);
    }

    /// A command, as a key gives it to the world.
    pub fn command(&mut self, command: Command) {
        for phase in [Phase::Press, Phase::Release] {
            self.play().act(Act::Input(InputEvent::new(command, phase)));
            self.frames(4);
        }
    }

    pub fn cuts(&mut self) -> u32 {
        self.scene().weather.cuts
    }
}
