// SPDX-License-Identifier: MPL-2.0
//! The runs of `driver.cpp`, call by call: the same random generator gives the same track, driver and train.

use rsz_core::End;
use rsz_protection::etcs::*;
use rsz_protection::{AtpDemand, AtpInputs, SecurityConfig, SecurityInputs, SecuritySystem};

pub struct Random(u64);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    fn below(&mut self, n: i32) -> i32 {
        (self.next() % n as u32) as i32
    }
    fn chance(&mut self, n: i32) -> bool {
        self.below(n) == 0
    }
    fn real(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * f64::from(self.next()) / 2147483648.0
    }
    fn pick<T: Copy, const N: usize>(&mut self, of: [T; N]) -> T {
        of[self.below(N as i32) as usize]
    }
}

/// What a line of the reference holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Text(String),
    Number(f64),
}

#[derive(Default)]
pub struct Line {
    pub on: bool,
    pub tokens: Vec<Token>,
}

impl Line {
    fn text(&mut self, text: &str) {
        if self.on {
            self.tokens.push(Token::Text(text.into()));
        }
    }
    fn whole(&mut self, value: impl Into<i64>) {
        if self.on {
            self.tokens.push(Token::Number(value.into() as f64));
        }
    }
    fn number(&mut self, value: f64) {
        if self.on {
            self.tokens.push(Token::Number(value + 0.0));
        }
    }
    fn optional(&mut self, value: Option<f64>) {
        self.number(value.filter(|&value| value >= 0.0).unwrap_or(-1.0));
    }
}

const LEVELS: [EtcsLevel; 4] = [
    EtcsLevel::Level0,
    EtcsLevel::Ntc,
    EtcsLevel::Level1,
    EtcsLevel::Level2,
];
const CONDITIONS: [TrackConditionKind; 14] = {
    use TrackConditionKind::*;
    [
        NonStoppingArea,
        TunnelStoppingArea,
        SoundHorn,
        LowerPantograph,
        MainSwitchOff,
        RadioHole,
        AirTightness,
        RegenerativeBrakeOff,
        EddyCurrentBrakeOff,
        MagneticShoeBrakeOff,
        BigMetalMasses,
        TractionSystem,
        CurrentLimit,
        StationPlatform,
    ]
};

fn message(r: &mut Random) -> EtcsMessage {
    let mut m = EtcsMessage::default();
    if r.below(10) < 7 {
        let end_of_authority = if r.chance(8) {
            r.real(-10.0, 30.0)
        } else {
            r.real(50.0, 4000.0)
        };
        m.authority = Some(MovementAuthority {
            end_of_authority,
            target_speed: if r.chance(5) { 40.0 } else { 0.0 },
            release_speed: r.pick([0.0, 15.0, 20.0]),
            danger_point: r.pick([0.0, 50.0, 200.0, 350.0]),
        });
    }
    let mut at = 0.0;
    for _ in 0..r.below(5) {
        let speed = 20.0 * f64::from(1 + r.below(9));
        m.speed_profile.push(SpeedStep { start: at, speed });
        at += r.real(50.0, 1500.0);
    }
    at = r.real(-200.0, 100.0);
    for _ in 0..r.below(4) {
        let gradient = f64::from(r.below(41) - 20);
        m.gradients.push(GradientStep { start: at, gradient });
        at += r.real(100.0, 1500.0);
    }
    if r.chance(5) {
        m.mode_areas.push(ModeArea {
            mode: r.pick([
                AreaMode::OnSight,
                AreaMode::Shunting,
                AreaMode::LimitedSupervision,
            ]),
            start: r.real(0.0, 1500.0),
            length: r.real(0.0, 1000.0),
            speed: r.pick([25.0, 40.0, 30.0, 100.0]),
        });
    }
    if r.chance(3) {
        for _ in 0..r.below(4) {
            m.conditions.push(TrackCondition {
                kind: r.pick(CONDITIONS),
                start: r.real(0.0, 2000.0),
                length: r.real(0.0, 500.0),
                value: r.below(6),
            });
        }
    }
    if r.chance(4) {
        m.restrictions.push(SpeedRestriction {
            start: r.real(0.0, 2000.0),
            length: r.real(0.0, 500.0),
            speed: 10.0 * f64::from(1 + r.below(10)),
            id: r.below(4),
        });
    }
    if r.chance(6) {
        m.revoked_restrictions.push(r.below(4));
    }
    if r.chance(5) {
        m.level_crossings.push(LevelCrossing {
            id: r.below(3),
            start: r.real(50.0, 2000.0),
            length: r.real(5.0, 30.0),
            protected: r.chance(3),
            speed: 10.0 * f64::from(1 + r.below(4)),
            stop_area: r.chance(2).then(|| r.real(0.0, 100.0)),
        });
    }
    if r.chance(6) {
        let level = r.pick(LEVELS);
        let at = r.real(0.0, 500.0);
        let rbc = r.chance(2).then(|| 1 + r.below(9));
        let acknowledge_window = r.chance(2).then(|| r.real(0.0, 200.0));
        let alternatives = (0..r.below(3)).map(|_| r.pick(LEVELS)).collect();
        m.level_transition = Some(LevelTransition {
            level,
            at,
            rbc,
            acknowledge_window,
            alternatives,
        });
    }
    m.stop_if_in_staff_responsible = r.chance(12);
    m.stop_if_in_shunting = r.chance(6);
    if r.chance(4) {
        m.text = TrackText {
            text: format!("t{}", r.below(3)),
            important: r.chance(2),
            confirm: r.pick([
                TextConfirm::No,
                TextConfirm::Acknowledge,
                TextConfirm::ServiceBrake,
                TextConfirm::EmergencyBrake,
            ]),
            length: r.chance(2).then(|| r.real(0.0, 500.0)),
        };
    }
    m.emergency_stop = r.chance(15);
    m
}

fn command(unit: &mut EtcsOnboard, request: i32, value: i32) {
    unit.request(DriverRequest::from_command(request, value).expect("a request of the screens"));
}

fn request(r: &mut Random, unit: &mut EtcsOnboard) {
    if r.chance(3) {
        unit.request(DriverRequest::Acknowledge);
        return;
    }
    let mut kind = 1 + r.below(20);
    let value = match kind {
        1 => r.below(10000),
        2 => r.below(5),
        3 => r.below(100_000),
        4 => 30 + r.below(200),
        5 => r.below(900),
        6 => 20 + r.below(200),
        7 | 13 | 14 => r.below(2),
        9 => r.below(20),
        16 => {
            if !r.chance(10) {
                kind = 10;
            }
            0
        }
        17 => r.below(6),
        19 => r.below(200),
        20 => r.below(300),
        _ => 0,
    };
    command(unit, kind, value);
}

fn supervision(line: &mut Line, s: &Supervision) {
    line.whole(s.status as i32);
    line.whole(s.monitoring as i32);
    for flag in [s.target_monitoring, s.service_brake, s.emergency_brake, s.warning] {
        line.whole(flag);
    }
    for value in [
        s.permitted,
        s.warning_speed,
        s.sbi,
        s.ebi,
        s.target_speed,
        s.target_location,
    ] {
        line.number(value);
    }
    line.optional(s.target_distance);
    line.number(s.release_speed);
    line.optional(s.indication_distance);
    line.optional(s.time_to_indication);
}

fn show(line: &mut Line, unit: &EtcsOnboard, d: AtpDemand) {
    let s = unit.display();
    line.whole(s.powered);
    line.text(s.mode.name());
    for level in [s.level, s.stored_level, s.acknowledged_level, s.announced_level] {
        // a name which is a number is read as one
        match level {
            None => line.text("?"),
            Some(EtcsLevel::Ntc) => line.text("ntc"),
            Some(level) => line.number(level.name().parse().expect("a number")),
        }
    }
    line.whole(s.start as i32);
    line.whole(s.acknowledgement.map_or(0, |kind| kind as i32));
    supervision(line, &s.supervision);
    for value in [
        i32::from(s.planning),
        s.brake as i32,
        i32::from(s.override_active),
        s.radio as i32,
        s.radio_block_centre,
        s.driver_id,
        s.train_running_number,
        s.train_data.category as i32,
        i32::from(s.train_data_valid),
        s.brake_regime as i32,
        s.brake_test as i32,
        s.information_sound,
        i32::from(s.conditions_automatic),
        i32::from(s.level_crossing_not_protected),
    ] {
        line.whole(value);
    }
    line.number(s.train_data.length);
    line.number(s.train_data.brake_percentage);
    line.number(s.train_data.max_speed);
    line.optional(s.announced_distance);
    line.number(s.staff_responsible_speed);
    line.optional(s.staff_responsible_distance);
    line.text("speeds");
    for step in &s.speeds {
        line.number(step.start);
        line.number(step.speed);
    }
    line.text("gradients");
    for step in &s.gradients {
        line.number(step.start);
        line.number(step.gradient);
    }
    line.text("messages");
    for message in &s.messages {
        line.whole(message.id);
        line.text(&message.code);
        line.whole(message.important);
        line.whole(message.acknowledge);
    }
    line.text("conditions");
    for state in &s.conditions {
        line.whole(state.condition.kind as i32);
        line.number(state.condition.start);
        line.number(state.condition.length);
        line.whole(state.condition.value);
        line.whole(state.phase as i32);
    }
    line.text("demand");
    for flag in [
        d.emergency_brake,
        d.service_brake,
        d.traction_cut_off,
        d.lower_pantographs,
        unit.national_system_active(),
        unit.radio_session(),
    ] {
        line.whole(flag);
    }
    line.number(unit.odometer());
}

fn cab(number: i32) -> Option<End> {
    match number {
        1 => Some(End::Front),
        -1 => Some(End::Rear),
        _ => None,
    }
}

fn starts(kind: &str, seed: i32, step: Option<i32>, on: bool) -> Line {
    let mut line = Line {
        on,
        tokens: Vec::new(),
    };
    line.text(kind);
    line.whole(seed);
    if let Some(step) = step {
        line.whole(step);
    }
    line
}

pub fn onboard(seed: i32, steps: i32, every: i32, mut take: impl FnMut(Line)) {
    let mut r = Random(seed as u64 * 7919 + 1);
    let mut unit = EtcsOnboard::new(EtcsConfig {
        level1: true,
        level2: !r.chance(4),
        national_system: !r.chance(4),
        traction_cut_off: r.real(0.5, 3.0),
        max_speed: r.pick([120.0, 160.0, 200.0]),
        train_interface: r.chance(2),
        antenna: r.real(0.0, 12.0),
    });
    let train = TrainData {
        category: r.pick(TrainCategory::ALL),
        length: r.real(20.0, 700.0),
        brake_percentage: r.real(40.0, 210.0),
        max_speed: r.pick([80.0, 100.0, 160.0, 200.0]),
        ..TrainData::default()
    };
    let missions = r.chance(3);
    if !missions {
        unit.start_directly(r.pick(LEVELS), train.clone());
    }
    let (mut dt, mut speed, mut target, mut pipe) = (0.1, 0.0_f64, 40.0, 5.0_f64);
    let (mut obey, mut stuck) = (true, false);
    let mut person = !r.chance(4);
    let (mut cab_number, mut back, mut dark) = (1, 0, 0);
    let mut last = AtpDemand::default();
    for step in 0..steps {
        if missions && step % 400 == 150 {
            // the start of a mission as a driver goes through it
            let level = 1 + r.below(2);
            for (request, value) in [
                (1, 77),
                (2, level),
                (9, 3),
                (7, 1),
                (4, 90),
                (5, 250),
                (6, 140),
                (8, 0),
                (3, 4711),
                (15, 0),
            ] {
                command(&mut unit, request, value);
            }
            target = 0.0;
            speed = 0.0;
        }
        if missions && step % 400 == 260 {
            unit.request(DriverRequest::Start);
            unit.request(DriverRequest::Acknowledge);
            target = 30.0;
        }
        if !missions && matches!(unit.mode(), EtcsMode::StandBy | EtcsMode::NonLeading) && r.chance(50) {
            unit.start_directly(r.pick(LEVELS), train.clone());
        }
        if r.chance(60) {
            unit.read(&message(&mut r));
        }
        if r.chance(60) {
            unit.radio(&message(&mut r));
        }
        if r.chance(30) {
            request(&mut r, &mut unit);
        }
        if r.chance(120) {
            dt = r.pick([0.1, 0.1, 0.02, 0.5]);
        }
        if r.chance(80) {
            target = r.pick([
                0.0, 0.0, 5.0, 10.0, 20.0, 30.0, 40.0, 60.0, 80.0, 100.0, 120.0, 160.0,
            ]);
            obey = r.chance(2);
        }
        if r.chance(300) {
            person = !person;
        }
        // the brake pipe not vented, for the test of the brake
        if r.chance(400) {
            stuck = r.chance(3);
        }
        if r.chance(3000) {
            dark = r.below(30);
        }
        if speed == 0.0 && r.chance(if cab_number == 0 { 5 } else { 150 }) {
            cab_number = r.below(3) - 1;
        }
        if speed == 0.0 && unit.odometer() > 60.0 && r.chance(60) {
            back = r.below(40);
        }
        let mut goal = target;
        let mut brake = 0.9;
        let permitted = unit.supervision().permitted;
        if obey && permitted > 0.0 && permitted < goal {
            goal = permitted;
        }
        if last.emergency_brake {
            goal = 0.0;
            brake = 1.2;
        } else if last.service_brake {
            goal = 0.0;
        }
        speed = if speed < goal {
            goal.min(speed + 0.6 * 3.6 * dt)
        } else {
            goal.max(speed - brake * 3.6 * dt)
        };
        let mut run = speed;
        if back > 0 {
            back -= 1;
            speed = 0.0;
            run = -4.0;
        }
        pipe = if last.emergency_brake && !stuck {
            (pipe - 3.0 * dt).max(0.0)
        } else {
            (pipe + 1.0 * dt).min(5.0)
        };
        let mut velocity = run.abs();
        if run > 1.0 {
            velocity += r.real(-0.2, 0.2);
        }
        let powered = dark == 0;
        if dark > 0 {
            dark -= 1;
        }
        let inputs = AtpInputs {
            velocity,
            powered,
            cab: cab(cab_number),
            moved: run / 3.6 * dt,
            brake_pipe: pipe,
            person_driving: person,
        };
        last = unit.update(&inputs, dt);
        let mut line = starts("onboard", seed, Some(step), step % every == every - 1);
        if line.on {
            show(&mut line, &unit, last);
            take(line);
        }
    }
}

pub fn curves(seed: i32, mut take: impl FnMut(Line)) {
    let mut r = Random(seed as u64 * 104_729 + 5);
    let model = BrakeModel {
        train: TrainData {
            category: r.pick(TrainCategory::ALL),
            length: r.real(20.0, 700.0),
            brake_percentage: r.real(30.0, 250.0),
            max_speed: 160.0,
            ..TrainData::default()
        },
        traction_cut_off: r.real(0.0, 5.0),
    };
    let mut gradients = Vec::new();
    let mut at = r.real(-500.0, 500.0);
    for _ in 0..r.below(5) {
        gradients.push(GradientStep {
            start: at,
            gradient: r.real(-30.0, 30.0),
        });
        at += r.real(10.0, 1500.0);
    }
    let mut targets = Vec::new();
    for _ in 0..1 + r.below(4) {
        let kind = r.pick([
            TargetKind::SpeedDecrease,
            TargetKind::EndOfAuthority,
            TargetKind::SupervisedLocation,
        ]);
        targets.push(Target {
            kind,
            location: r.real(500.0, 4000.0),
            speed: if kind == TargetKind::SpeedDecrease {
                r.real(5.0, 120.0)
            } else {
                0.0
            },
            release: r.chance(2),
        });
    }
    let mut supervisor = Supervisor::default();
    supervisor.prepare(model.clone(), &targets, &gradients);
    let mut line = starts("curves", seed, None, true);
    line.number(supervisor.release_speed());
    let to_stop = r.chance(2);
    line.number(model.emergency_build_up(to_stop));
    line.number(model.service_build_up(to_stop));
    for _ in 0..4 {
        let speed = r.real(0.0, 260.0);
        let gradient = r.real(-30.0, 30.0);
        line.number(model.safe_deceleration(speed, gradient));
        line.number(model.expected_deceleration(speed, gradient));
        line.number(ebi_margin(speed));
        line.number(sbi_margin(speed));
        line.number(warning_margin(speed));
    }
    let mut previous = SupervisionStatus::Normal;
    for _ in 0..6 {
        let front = r.real(0.0, 4000.0);
        let speed = r.real(0.0, 170.0);
        let acceleration = r.real(-1.0, 1.0);
        let mut profile = Vec::new();
        let mut place = r.real(-300.0, 0.0);
        for _ in 0..1 + r.below(3) {
            profile.push(SpeedStep {
                start: place,
                speed: r.real(20.0, 160.0),
            });
            place += r.real(100.0, 2000.0);
        }
        let input = SupervisionInput {
            front,
            speed,
            acceleration,
            profile: &profile,
            release_speed: if r.chance(2) { r.real(5.0, 40.0) } else { 0.0 },
        };
        let now = supervisor.supervise(&input);
        supervision(&mut line, &now);
        line.whole(next_status(previous, &now, speed, r.chance(2)) as i32);
        previous = now.status;
    }
    take(line);
}

pub fn security(seed: i32, steps: i32, every: i32, mut take: impl FnMut(Line)) {
    let mut r = Random(seed as u64 * 15_485_863 + 9);
    let mut system = SecuritySystem::new(SecurityConfig {
        vigilance: !r.chance(4),
        cab_signal: !r.chance(3),
        radio_stop: r.chance(2),
        sifa: r.chance(3),
        separate_acknowledge: r.chance(3),
        aware_delay: r.pick([5.0, 10.0, 60.0]),
        aware_min_speed: r.pick([0.0, 5.0, 10.0]),
        sound_signal_delay: r.pick([1.0, 2.5, 5.0]),
        emergency_brake_delay: r.pick([1.0, 2.5]),
        max_hold_time: r.pick([1.0, 1.5, 3.0]),
        cab_dependent: r.chance(2),
        off_in_shunt_mode: r.chance(2),
        stand_aware_delay: r.pick([0.0, 4.0, 15.0]),
        stand_max_speed: r.pick([0.0, 30.0]),
        magnet_location: 0.0,
        passive: false,
    });
    let mut inputs = SecurityInputs {
        powered: true,
        cab: Some(End::Front),
        ..SecurityInputs::default()
    };
    system.set_enabled(true);
    for step in 0..steps {
        if r.chance(40) {
            system.set_enabled(!r.chance(8));
        }
        if r.chance(60) {
            system.acknowledge_press();
        }
        if r.chance(15) {
            system.acknowledge_release();
        }
        if r.chance(80) {
            system.reset_cab_signal();
        }
        if r.chance(60) {
            system.set_cab_signal();
        }
        if r.chance(50) {
            system.set_cab_signal_lock(r.chance(4));
        }
        if r.chance(60) {
            inputs.shunt_mode = r.chance(3);
        }
        if r.chance(60) {
            inputs.neutral = r.chance(2);
        }
        if r.chance(30) {
            inputs.speed = r.pick([0.0, 5.0, 10.0, 25.0, 60.0]);
        }
        if r.chance(50) {
            inputs.powered = !r.chance(6);
        }
        if r.chance(60) {
            inputs.cab = cab(r.below(3) - 1);
        }
        if r.chance(200) {
            let state = system.snapshot();
            system = SecuritySystem::new(*system.config());
            assert!(system.restore(&state));
        }
        system.update(&inputs, 0.1);
        let mut line = starts("security", seed, Some(step), step % every == every - 1);
        for flag in [
            system.is_blinking(),
            system.is_vigilance_blinking(),
            system.is_cab_signal_lit(),
            system.is_beeping(),
            system.is_cab_signal_beeping(),
            system.is_braking(),
            system.is_engine_blocked(),
        ] {
            line.whole(flag);
        }
        for value in system.snapshot() {
            line.number(value);
        }
        if line.on {
            take(line);
        }
    }
}

/// The tokens of a line the driver printed.
pub fn parsed(line: &str) -> Vec<Token> {
    line.split(' ')
        .map(|word| {
            word.parse()
                .map_or_else(|_| Token::Text(word.into()), Token::Number)
        })
        .collect()
}
