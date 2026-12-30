//! The `model-railway` library against a simulated command station: a UDP socket on 127.0.0.1 that
//! answers as the Z21 LAN protocol 1.13 says. It shares no code with the library, so an error in
//! the reading of the specification must be made twice to stay hidden. A real Z21 or YD7001 has
//! not been tried.
//!
//! Needs the tools like `tests/strucpp.rs`, so it is skipped unless `PROCERION_COMPILER` and
//! `PROCERION_ZIG`, `PROCERION_VCVARS` or `PROCERION_CXX` are set.
use procerion_runtime::native::NativeProgram;
use procerion_runtime::program::Program;
use procerion_runtime::toolchain::{Cxx, TaskSettings, Toolchain};
use std::collections::BTreeMap;
use std::net::{SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn toolchain() -> Option<Toolchain> {
    let Some(strucpp) = std::env::var_os("PROCERION_COMPILER") else {
        eprintln!(
            "skipped: set PROCERION_COMPILER and PROCERION_ZIG, PROCERION_VCVARS or PROCERION_CXX"
        );
        return None;
    };
    Some(Toolchain {
        node: "node".into(),
        strucpp: PathBuf::from(strucpp),
        scripts: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts"),
        cxx: Cxx::from_environment()?,
    })
}

const LIBRARY: [&str; 9] = [
    "serial/0.1.1/FB_SERIAL_PORT.st",
    "model-railway/0.1.0/FB_Z21.st",
    "model-railway/0.1.0/FB_LOCO.st",
    "model-railway/0.1.0/FB_TURNOUT.st",
    "model-railway/0.1.0/FB_DCC_SIGNAL.st",
    "model-railway/0.1.0/FB_FEEDBACK.st",
    "model-railway/0.1.0/FB_BLOCKS.st",
    "model-railway/0.1.0/FB_TRAIN.st",
    "model-railway/0.1.0/FB_CROSSING.st",
];

#[derive(Clone, Default)]
struct Loco {
    steps: u8,
    speed: u8,
    functions: u32,
}

/// The command station: what the protocol says about it, and every message it got.
struct Station {
    socket: UdpSocket,
    client: Option<SocketAddr>,
    flags: u32,
    /// CentralState: 1 emergency stop, 2 no track voltage, 4 short circuit.
    state: u8,
    locos: BTreeMap<u16, Loco>,
    subscribed: Vec<u16>,
    turnouts: BTreeMap<u16, u8>,
    feedback: [u8; 20],
    got: Vec<Vec<u8>>,
    silent: bool,
    /// The next messages with this header are lost on the way.
    lose: Option<(u8, usize)>,
}

fn x_bus(data: &[u8]) -> Vec<u8> {
    let mut out = vec![data.len() as u8 + 5, 0, 0x40, 0];
    out.extend(data);
    out.push(data.iter().fold(0, |sum, b| sum ^ b));
    out
}

impl Station {
    fn new() -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        Station {
            socket,
            client: None,
            flags: 0,
            state: 2,
            locos: BTreeMap::new(),
            subscribed: Vec::new(),
            turnouts: BTreeMap::new(),
            feedback: [0; 20],
            got: Vec::new(),
            silent: false,
            lose: None,
        }
    }

    fn send(&self, message: &[u8]) {
        if let (Some(client), false) = (self.client, self.silent) {
            self.socket.send_to(message, client).unwrap();
        }
    }

    fn loco_info(&self, address: u16) -> Vec<u8> {
        let loco = self.locos.get(&address).cloned().unwrap_or(Loco {
            steps: 4,
            speed: 0x80,
            functions: 0,
        });
        let f = loco.functions;
        let high = (address >> 8) as u8 | if address >= 128 { 0xC0 } else { 0 };
        x_bus(&[
            0xEF,
            high,
            address as u8,
            loco.steps,
            loco.speed,
            ((f & 1) << 4 | (f >> 1) & 15) as u8,
            (f >> 5) as u8,
            (f >> 13) as u8,
            (f >> 21) as u8,
        ])
    }

    fn feedback_info(&self, group: u8) -> Vec<u8> {
        let mut out = vec![15, 0, 0x80, 0, group];
        out.extend(&self.feedback[group as usize * 10..][..10]);
        out
    }

    fn set_feedback(&mut self, module: usize, input: usize, on: bool) {
        let bit = 1 << (input - 1);
        if on {
            self.feedback[module - 1] |= bit;
        } else {
            self.feedback[module - 1] &= !bit;
        }
        if self.flags & 2 != 0 {
            self.send(&self.feedback_info(((module - 1) / 10) as u8));
        }
    }

    fn power(&mut self, on: bool) {
        self.state = if on { 0 } else { 2 };
        self.send(&x_bus(&[0x61, on as u8]));
    }

    fn poll(&mut self) {
        let mut buffer = [0u8; 1472];
        while let Ok((n, from)) = self.socket.recv_from(&mut buffer) {
            self.client = Some(from);
            let mut rest = &buffer[..n];
            while !rest.is_empty() {
                let length = u16::from_le_bytes([rest[0], rest[1]]) as usize;
                assert!(
                    length >= 4 && length <= rest.len(),
                    "a broken message: {rest:?}"
                );
                let message = rest[..length].to_vec();
                rest = &rest[length..];
                self.take(message);
            }
        }
    }

    fn take(&mut self, m: Vec<u8>) {
        assert_eq!(m[3], 0);
        self.got.push(m.clone());
        if let Some((x, left)) = &mut self.lose {
            if m[2] == 0x40 && m[4] == *x && *left > 0 {
                *left -= 1;
                return;
            }
        }
        match m[2] {
            0x50 => self.flags = u32::from_le_bytes(m[4..8].try_into().unwrap()),
            0x85 => {
                let mut out = vec![20, 0, 0x84, 0];
                for value in [312i16, 0, 300, 41] {
                    out.extend(value.to_le_bytes());
                }
                for value in [18_000u16, 16_200] {
                    out.extend(value.to_le_bytes());
                }
                out.extend([self.state, 0, 0, 0x79]);
                self.send(&out);
            }
            0x81 => self.send(&self.feedback_info(m[4])),
            0x18 => self.send(&[5, 0, 0x18, 0, 0]),
            0xA4 => assert_eq!(m.len(), 7),
            0x40 => {
                let data = &m[4..];
                assert_eq!(data.iter().fold(0, |s, b| s ^ b), 0, "checksum of {m:?}");
                self.command(&data[..data.len() - 1]);
            }
            other => panic!("header {other:#x} is not expected"),
        }
    }

    fn command(&mut self, d: &[u8]) {
        let address = |high: u8, low: u8| u16::from_be_bytes([high & 0x3F, low]);
        match d {
            [0x21, 0x80] => self.power(false),
            [0x21, 0x81] => self.power(true),
            [0x80] => {
                self.state |= 1;
                self.send(&x_bus(&[0x81, 0]));
            }
            [0xE3, 0xF0, high, low] => {
                let a = address(*high, *low);
                self.subscribed.retain(|s| *s != a);
                self.subscribed.push(a);
                self.send(&self.loco_info(a));
            }
            [0xE4, s @ (0x10 | 0x12 | 0x13), high, low, speed] => {
                let a = address(*high, *low);
                let loco = self.locos.entry(a).or_default();
                loco.steps = [0, 0, 2, 4][(s & 15) as usize];
                loco.speed = *speed;
                self.tell(a);
            }
            [0xE4, 0xF8, high, low, f] => {
                let a = address(*high, *low);
                let loco = self.locos.entry(a).or_default();
                let bit = 1u32 << (f & 0x3F);
                match f >> 6 {
                    0 => loco.functions &= !bit,
                    1 => loco.functions |= bit,
                    _ => panic!("toggling loses its way when a datagram is lost"),
                }
                self.tell(a);
            }
            [0x43, high, low] => {
                let a = u16::from_be_bytes([*high, *low]);
                self.turnout_info(a);
            }
            [0x53, high, low, how] => {
                let a = u16::from_be_bytes([*high, *low]);
                assert_eq!(how & 0xF6, 0xA0, "10Q0A00P with the queue: {how:#x}");
                if how & 8 != 0 {
                    self.turnouts.insert(a, (how & 1) + 1);
                    self.turnout_info(a);
                }
            }
            [0x54, _, _, _, 0] => {}
            other => panic!("the command {other:x?} is not expected"),
        }
    }

    fn turnout_info(&self, a: u16) {
        let [high, low] = a.to_be_bytes();
        let state = self.turnouts.get(&a).copied().unwrap_or(0);
        self.send(&x_bus(&[0x43, high, low, state]));
    }

    fn tell(&self, a: u16) {
        if self.flags & 1 != 0 && self.subscribed.contains(&a) {
            self.send(&self.loco_info(a));
        }
    }

    /// The X-Bus commands that begin with these bytes.
    fn commands(&self, start: &[u8]) -> Vec<Vec<u8>> {
        self.got
            .iter()
            .filter(|m| m[2] == 0x40 && m[4..].starts_with(start))
            .cloned()
            .collect()
    }
}

struct Rig {
    program: NativeProgram,
    station: Station,
    /// TIME() of the program, which goes faster than the real one.
    time: Duration,
    _dir: tempfile::TempDir,
}

impl Rig {
    fn new(tools: &Toolchain, program: &str) -> Self {
        let station = Station::new();
        let address = station.socket.local_addr().unwrap();
        let mut source = String::new();
        for file in LIBRARY {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../libraries")
                .join(file);
            source += &std::fs::read_to_string(path).unwrap();
            source += "\n";
        }
        source += &program.replace("192.168.0.111:21105", &address.to_string());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Main.st");
        std::fs::write(&path, source).unwrap();
        let built = tools
            .build(&path, dir.path(), &TaskSettings::default())
            .unwrap_or_else(|error| panic!("{error}"));
        Rig {
            program: NativeProgram::load(&built.library, &built.debug_map).unwrap(),
            station,
            time: Duration::ZERO,
            _dir: dir,
        }
    }

    fn write(&mut self, name: &str, bytes: &[u8]) {
        let path = format!("MAININSTANCE.{name}");
        let variable = self
            .program
            .variable(&path)
            .unwrap_or_else(|| panic!("no {path}"));
        self.program.write(&variable.clone(), bytes).unwrap();
    }

    fn read(&self, name: &str) -> Vec<u8> {
        let path = format!("MAININSTANCE.{name}");
        self.program.read(
            self.program
                .variable(&path)
                .unwrap_or_else(|| panic!("no {path}")),
        )
    }

    fn flag(&self, name: &str) -> bool {
        self.read(name)[0] != 0
    }

    fn real(&self, name: &str) -> f32 {
        f32::from_le_bytes(self.read(name)[..4].try_into().unwrap())
    }

    fn int(&self, name: &str) -> i16 {
        i16::from_le_bytes(self.read(name)[..2].try_into().unwrap())
    }

    fn scan(&mut self) {
        self.station.poll();
        self.time += Duration::from_millis(10);
        self.program.run_task_at(0, self.time.as_nanos() as i64);
        // Time for the datagrams to arrive.
        std::thread::sleep(Duration::from_millis(1));
    }

    fn run(&mut self, seconds: f64) {
        let end = self.time + Duration::from_secs_f64(seconds);
        while self.time < end {
            self.scan();
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Rig) -> bool) {
        let end = self.time + Duration::from_secs(20);
        while !done(self) {
            assert!(self.time < end, "never: {what}");
            self.scan();
        }
    }
}

fn example() -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../libraries/model-railway/0.1.0/Main.st"),
    )
    .unwrap()
}

#[test]
fn trains_and_turnouts_follow_the_program_through_a_command_station() {
    let Some(tools) = toolchain() else { return };
    let mut rig = Rig::new(&tools, &example());
    rig.until("online", |r| r.flag("STATION.ONLINE"));
    rig.until("asked for the loco", |r| r.flag("LOCO.KNOWN"));
    rig.until("the measured values", |r| r.int("STATION.CURRENT") == 312);
    assert_eq!(rig.station.flags, 0x0800_0003);
    assert_eq!(rig.int("STATION.TEMPERATURE"), 41);
    assert!((rig.real("STATION.TRACKVOLTAGE") - 16.2).abs() < 0.01);
    assert!(!rig.flag("STATION.TRACKPOWER") && !rig.flag("STATION.ERROR"));
    // The bytes the specification gives for its questions.
    assert_eq!(
        rig.station.commands(&[0xE3])[0],
        [9, 0, 0x40, 0, 0xE3, 0xF0, 0, 3, 0x10]
    );

    // The station is listed once, not again under every block that uses it.
    assert!(rig.program.variable("MAININSTANCE.LOCO.STATION.ONLINE").is_none());
    assert!(rig.program.variable("MAININSTANCE.LOCO.KNOWN").is_some());
    assert!(rig.program.variables().len() < 4000);

    // No power, no movement, and no turnout.
    rig.write("SPEED", &50f32.to_le_bytes());
    rig.write("DRIVE", &[1]);
    rig.run(0.4);
    assert!(rig.station.commands(&[0x53]).is_empty());
    assert!(rig
        .station
        .commands(&[0xE4])
        .iter()
        .all(|m| m[8] & 0x7F == 0));

    rig.write("POWERON", &[1]);
    rig.until("power", |r| r.flag("STATION.TRACKPOWER"));
    assert_eq!(
        rig.station.commands(&[0x21])[0],
        [7, 0, 0x40, 0, 0x21, 0x81, 0xA0]
    );
    // Half speed forward is step 63 of 126, which is sent as 64; the ramp takes 2.5 s.
    let began = rig.time;
    rig.until("half speed", |r| {
        r.station
            .locos
            .get(&3)
            .is_some_and(|l| l.speed == 0x80 | 64)
    });
    assert!(rig.time - began > Duration::from_millis(2000));
    rig.until("told back", |r| {
        (r.real("LOCO.ACTUALSPEED") - 50.).abs() < 0.5
    });
    assert!(rig.flag("LOCO.MOVING") && rig.flag("LOCO.ACTUALFORWARD"));
    let speeds: Vec<u8> = rig
        .station
        .commands(&[0xE4, 0x13])
        .iter()
        .map(|m| m[8] & 0x7F)
        .collect();
    assert!(speeds.windows(2).all(|w| w[1] >= w[0]), "{speeds:?}");
    assert!(speeds.len() < 40, "{} commands", speeds.len());

    // The turnout: on, off after the pulse, once.
    rig.until("the turnout", |r| r.flag("POINTS.INPLACE"));
    let switched = rig.station.commands(&[0x53]);
    assert_eq!(switched[0][4..8], [0x53, 0, 0, 0xA9]);
    assert_eq!(switched[1][4..8], [0x53, 0, 0, 0xA1]);
    assert_eq!(switched.len(), 2);
    rig.write("BRANCH", &[1]);
    rig.until("the branch", |r| {
        r.flag("POINTS.INPLACE") && r.int("POINTS.POSITION") == 1
    });
    assert_eq!(rig.station.turnouts[&0], 1);

    // The light, and it is sent again when the first is lost.
    rig.station.lose = Some((0xE4, 1));
    rig.write("LIGHT", &[1]);
    rig.until("the light", |r| r.station.locos[&3].functions == 1);
    rig.until("the light told back", |r| {
        r.read("LOCO.ACTUALFUNCTIONS")[0] == 1
    });

    // It slows down before it turns round.
    rig.write("BACKWARDS", &[1]);
    rig.until("backwards", |r| r.station.locos[&3].speed == 64);
    let all: Vec<u8> = rig
        .station
        .commands(&[0xE4, 0x13])
        .iter()
        .map(|m| m[8])
        .collect();
    let turned = all.iter().rposition(|s| *s >= 128).unwrap();
    assert_eq!(all[turned], 0x80, "{all:?}");

    // Feedback: at once when a train comes, and a second after it has gone.
    rig.station.set_feedback(1, 1, true);
    rig.until("occupied", |r| r.flag("TRACK.OCCUPIED"));
    rig.station.set_feedback(1, 1, false);
    rig.run(0.5);
    assert!(rig.flag("TRACK.OCCUPIED") && !rig.flag("TRACK.RAW"));
    rig.until("free", |r| !r.flag("TRACK.OCCUPIED"));

    // Someone takes the power away with a handset: the train starts from zero afterwards.
    rig.station.power(false);
    rig.until("no power", |r| !r.flag("STATION.TRACKPOWER"));
    rig.until("the speed is zero", |r| {
        r.station.locos[&3].speed & 0x7F == 0
    });

    // A handset drives while the program does not.
    rig.write("DRIVE", &[0]);
    rig.run(0.2);
    let count = rig.station.commands(&[0xE4]).len();
    rig.station.locos.get_mut(&3).unwrap().speed = 0x80 | 27;
    rig.station.tell(3);
    rig.until("the handset's speed", |r| {
        (r.real("LOCO.ACTUALSPEED") - 20.6).abs() < 0.2
    });
    rig.run(1.3);
    assert_eq!(rig.station.commands(&[0xE4]).len(), count);

    // The station goes silent, and comes back.
    rig.station.silent = true;
    rig.until("offline", |r| !r.flag("STATION.ONLINE"));
    rig.run(0.1);
    assert_eq!(rig.int("STATION.ERRORID"), 1);
    rig.station.silent = false;
    rig.station.flags = 0;
    rig.until("online again", |r| {
        r.flag("STATION.ONLINE") && r.station.flags == 0x0800_0003
    });
}

#[test]
fn long_addresses_other_speed_steps_signals_and_detectors() {
    let Some(tools) = toolchain() else { return };
    let mut rig = Rig::new(
        &tools,
        "PROGRAM Main
VAR
    Line : FB_SERIAL_PORT;
    Station : FB_Z21;
    Old : FB_LOCO;
    Oldest : FB_LOCO;
    Far : FB_TURNOUT;
    Bent : FB_TURNOUT;
    Home : FB_DCC_SIGNAL;
    Zone : FB_FEEDBACK;
    Speed : REAL;
    PowerOn : BOOL;
    StopAll : BOOL;
    Blade : BOOL;
    Functions : DWORD;
END_VAR
Line(Enable := TRUE, Port := 'udp://192.168.0.111:21105', Send := Station.Send, TxData := Station.TxData, TxCount := Station.TxCount);
Station(Ready := Line.Ready, RxData := Line.RxData, RxCount := Line.RxCount, PowerOn := PowerOn, StopAll := StopAll, TurnoutShift := 4);
Old(Station := Station, Enable := TRUE, Address := 1234, Speed := Speed, Steps := 28, Ramp := 0.0, Functions := Functions);
Oldest(Station := Station, Enable := TRUE, Address := 127, Speed := Speed, Steps := 14, Ramp := 0.0);
Far(Station := Station, Address := 301, Invert := TRUE);
Bent(Station := Station, Address := 2, UseContact := TRUE, Contact := Blade);
Home(Station := Station, Address := 1, Aspect := 16);
Zone(Station := Station, Module := 0, Address := 1017, OffDelay := T#100ms);
END_PROGRAM
",
    );
    rig.write("POWERON", &[1]);
    rig.until("both known", |r| {
        r.flag("OLD.KNOWN") && r.flag("OLDEST.KNOWN")
    });
    if !rig.flag("STATION.TRACKPOWER") {
        rig.write("POWERON", &[0]);
        rig.run(0.1);
        rig.write("POWERON", &[1]);
    }
    rig.until("power", |r| r.flag("STATION.TRACKPOWER"));
    // Every step of 28, coded as the table in 4.2 of the specification.
    for (step, code) in [
        (1, 0x02),
        (2, 0x12),
        (3, 0x03),
        (12, 0x17),
        (27, 0x0F),
        (28, 0x1F),
    ] {
        rig.write("SPEED", &(step as f32 / 0.28).to_le_bytes());
        rig.until(&format!("step {step}"), |r| {
            r.station
                .locos
                .get(&1234)
                .is_some_and(|l| l.speed == 0x80 | code && l.steps == 2)
        });
        rig.until("shown", |r| {
            (r.real("OLD.ACTUALSPEED") - step as f32 / 0.28).abs() < 0.1
        });
    }
    rig.until("14 steps", |r| {
        r.station
            .locos
            .get(&127)
            .is_some_and(|l| l.speed == 0x80 | 15 && l.steps == 0)
    });
    let long = rig.station.commands(&[0xE4, 0x12]);
    assert_eq!(long[0][6..8], [0xC0 | 4, 0xD2]);
    // F0, F4, F5, F13 and F28 end up where the station keeps them.
    let functions = 1u32 | 1 << 4 | 1 << 5 | 1 << 13 | 1 << 28;
    rig.write("FUNCTIONS", &functions.to_le_bytes());
    rig.until("functions", |r| {
        r.station.locos[&1234].functions == functions
            && r.read("OLD.ACTUALFUNCTIONS") == functions.to_le_bytes()
    });

    // Number 301 with a shift of four is 304 from zero, and turned round it is the first output.
    rig.until("the far one", |r| r.flag("FAR.INPLACE"));
    assert_eq!(rig.station.turnouts[&304], 1);
    // The blades of the other do not move, says its contact: three tries, and a fault.
    rig.until("a fault", |r| r.flag("BENT.FAILED"));
    assert!(!rig.flag("BENT.INPLACE"));
    rig.write("BLADE", &[1]);
    rig.until("in place", |r| {
        r.flag("BENT.INPLACE") && !r.flag("BENT.FAILED")
    });
    // Between two that switch there is time, so they do not take current at once.
    rig.until("the signal", |r| r.flag("HOME.SENT"));
    let signal = rig.station.commands(&[0x54]);
    assert_eq!(signal[0][4..9], [0x54, 0, 4, 16, 0]);

    let detector = |on: u8| vec![8, 0, 0xA4, 0, 1, 0xF9, 0x03, on];
    rig.station.send(&detector(1));
    rig.until("a detector on the LocoNet", |r| r.flag("ZONE.OCCUPIED"));
    rig.station.send(&detector(0));
    rig.until("free", |r| !r.flag("ZONE.OCCUPIED"));

    rig.write("STOPALL", &[1]);
    rig.until("stopped", |r| r.flag("STATION.STOPPED"));
    assert_eq!(
        rig.station.commands(&[0x80])[0],
        [6, 0, 0x40, 0, 0x80, 0x80]
    );
    rig.until("both at zero", |r| {
        [1234, 127]
            .iter()
            .all(|a| r.station.locos[a].speed & 0x0F == 0)
    });
    assert!(rig.flag("STATION.TRACKPOWER"));
}

#[test]
fn nobody_at_the_address_is_not_an_error_of_the_port() {
    let Some(tools) = toolchain() else { return };
    let mut rig = Rig::new(&tools, &example());
    let address = rig.station.socket.local_addr().unwrap();
    // The station is off: Windows then tells of a reset, Linux of a refused connection.
    rig.station.socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    rig.station.socket.set_nonblocking(true).unwrap();
    rig.run(9.);
    assert!(rig.flag("LINE.READY") && !rig.flag("LINE.ERROR"));
    assert!(!rig.flag("STATION.ONLINE"));
    assert_eq!(rig.int("STATION.ERRORID"), 1);
    // It is switched on.
    rig.station.socket = UdpSocket::bind(address).unwrap();
    rig.station.socket.set_nonblocking(true).unwrap();
    rig.until("online", |r| r.flag("STATION.ONLINE"));
    rig.until("no fault", |r| !r.flag("STATION.ERROR"));
}

/// Two trains one after the other round a loop of five blocks, with the blocks moved by the test.
#[test]
fn two_trains_never_get_the_same_block() {
    let Some(tools) = toolchain() else { return };
    let mut rig = Rig::new(
        &tools,
        "PROGRAM Main
VAR
    Blocks : FB_BLOCKS;
    First : FB_TRAIN;
    Second : FB_TRAIN;
    Gate : FB_CROSSING;
    Taken : ARRAY[1..32] OF BOOL;
    Ends : ARRAY[1..32] OF BOOL;
    HasEnds : ARRAY[1..32] OF BOOL;
    Place : BOOL;
    Run : BOOL;
    Halt : BOOL;
    Lap : ARRAY[1..16] OF INT := [1, 3, 4, 5, 2];
    Other : ARRAY[1..16] OF INT := [4, 5, 2, 1, 3];
    Rest : ARRAY[1..16] OF TIME;
END_VAR
HasEnds[1] := TRUE;
Rest[1] := T#300ms;
Blocks.Held[3] := NOT Gate.Safe;
Blocks(Occupied := Taken);
First(Blocks := Blocks, Number := 1, Place := Place, Run := Run, Halt := Halt, Route := Lap, StopFor := Rest, HasEnd := HasEnds, AtEnd := Ends, Patience := T#1s);
Second(Blocks := Blocks, Number := 2, Place := Place, Run := Run, Route := Other, HasEnd := HasEnds, AtEnd := Ends);
Gate(Approach := Blocks.Owner[3] <> 0, Warn := T#100ms, Travel := T#100ms);
END_PROGRAM
",
    );
    let taken = |n: i16| format!("TAKEN[{n}]");
    rig.write(&taken(1), &[1]);
    rig.write(&taken(4), &[1]);
    rig.write("PLACE", &[1]);
    rig.run(0.05);
    assert_eq!(rig.int("BLOCKS.OWNER[1]"), 1);
    assert_eq!(rig.int("BLOCKS.OWNER[4]"), 2);
    assert!(rig.flag("FIRST.HOME") && rig.real("FIRST.SPEED") == 0.);
    rig.write("RUN", &[1]);
    rig.run(0.05);
    // The crossing is still open: the first train has the block, and waits.
    assert!(rig.flag("FIRST.WAITING") && rig.int("BLOCKS.OWNER[3]") == 1);
    assert_eq!(rig.real("SECOND.SPEED"), 50.);
    rig.until("the barriers are down", |r| r.real("FIRST.SPEED") == 50.);
    assert!(rig.flag("GATE.DOWN"));

    // Each train moves on when it may; its tail stays a moment in the block behind.
    let mut place = [1i16, 4];
    let mut moves = [0, 0];
    let mut waited = false;
    let end = rig.time + Duration::from_secs(60);
    while moves.iter().any(|m| *m < 12) {
        assert!(rig.time < end, "the trains stand: {place:?} {moves:?}");
        for (i, name) in ["FIRST", "SECOND"].into_iter().enumerate() {
            let next = rig.int(&format!("{name}.NEXTBLOCK"));
            waited |= rig.flag(&format!("{name}.WAITING"));
            let speed = rig.real(&format!("{name}.SPEED"));
            if speed == 0. {
                continue;
            }
            if speed < 50. {
                // Slowly to the end of the block, and stop there.
                rig.write(&format!("ENDS[{}]", place[i]), &[1]);
                rig.run(0.02);
                assert_eq!(rig.real(&format!("{name}.SPEED")), 0., "{name} {place:?}");
                continue;
            }
            assert_eq!(rig.int(&format!("BLOCKS.OWNER[{next}]")), i as i16 + 1);
            assert_ne!(next, place[1 - i], "both in block {next}");
            rig.write(&taken(next), &[1]);
            rig.run(0.02);
            rig.write(&taken(place[i]), &[0]);
            rig.write(&format!("ENDS[{}]", place[i]), &[0]);
            place[i] = next;
            moves[i] += 1;
        }
        rig.run(0.01);
    }
    assert!(waited);
    assert!(rig.read("FIRST.ROUNDS")[0] >= 2);

    // Without power the train stands, and is not late.
    rig.write("HALT", &[1]);
    rig.run(3.);
    assert!(rig.real("FIRST.SPEED") == 0. && !rig.flag("FIRST.LATE"));
    rig.write("HALT", &[0]);
    // Nothing moves any more: the one that drives is late.
    rig.until("late", |r| r.flag("FIRST.LATE") || r.flag("FIRST.WAITING"));
    assert!(!rig.flag("BLOCKS.ANYSTRAY"));
    rig.write("TAKEN[9]", &[1]);
    rig.run(0.02);
    assert!(rig.flag("BLOCKS.ANYSTRAY"));
}

/// A carriage that comes loose stays in a block its own train has: neither is it an arrival there,
/// nor does the train run into it a round later.
#[test]
fn a_train_does_not_run_into_the_carriage_it_lost() {
    let Some(tools) = toolchain() else { return };
    let mut rig = Rig::new(
        &tools,
        "PROGRAM Main
VAR
    Blocks : FB_BLOCKS;
    Train : FB_TRAIN;
    Taken : ARRAY[1..32] OF BOOL;
    Lap : ARRAY[1..16] OF INT := [1, 2, 3, 4];
END_VAR
Blocks(Occupied := Taken);
Train(Blocks := Blocks, Number := 1, Place := TRUE, Run := TRUE, Route := Lap);
END_PROGRAM
",
    );
    rig.write("TAKEN[1]", &[1]);
    rig.run(0.05);
    for (from, to) in [(1, 2), (2, 3), (3, 4), (4, 1), (1, 2)] {
        rig.until("it drives", |r| r.real("TRAIN.SPEED") == 50.);
        assert_eq!(rig.int("TRAIN.BLOCK"), from);
        rig.write(&format!("TAKEN[{to}]"), &[1]);
        rig.run(0.05);
        // The carriage is lost in block 3.
        if from != 3 {
            rig.write(&format!("TAKEN[{from}]"), &[0]);
        }
    }
    rig.run(5.);
    assert!(rig.flag("TRAIN.OBSTACLE") && rig.flag("TRAIN.WAITING"));
    assert_eq!(rig.int("TRAIN.BLOCK"), 2);
    assert_eq!(rig.real("TRAIN.SPEED"), 0.);
    rig.write("TAKEN[3]", &[0]);
    rig.run(0.1);
    assert!(!rig.flag("TRAIN.OBSTACLE") && rig.real("TRAIN.SPEED") == 50.);
}
