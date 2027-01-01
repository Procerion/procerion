//! Studio as someone who starts it for the first time meets it: the whole window, without a
//! window, used by clicking on the words that are on the screen (Studio 0.999.388).
//!
//! The walk from the start window to values from a running program is
//! [`tests::a_new_user_gets_a_program_running`]; with `PROCERION_UI_PREVIEW` each step is a
//! picture too.
use super::*;
use eframe::App as _;

pub(super) struct Walk {
    pub ctx: egui::Context,
    pub studio: Studio,
    pub size: egui::Vec2,
    shapes: Vec<egui::epaint::ClippedShape>,
    frame: eframe::Frame,
    time: f64,
    pictures: usize,
    /// Begins the names of its pictures.
    pub name: &'static str,
}

fn words(shape: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Vec(all) => all.iter().for_each(|s| words(s, clip, out)),
        egui::Shape::Text(t) => {
            let place = t.galley.rect.translate(t.pos.to_vec2());
            if clip.intersects(place) {
                out.push((t.galley.text().to_owned(), place.intersect(clip)));
            }
        }
        _ => {}
    }
}

impl Walk {
    /// Studio as it is just after an installation: no project, nothing remembered.
    pub fn new(size: egui::Vec2) -> Self {
        let ctx = egui::Context::default();
        theme::set_for_test(&ctx, theme::Theme::Dark);
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let mut studio = Studio::new();
        studio.source.clear();
        studio.local_main.clear();
        studio.start.visible = true;
        studio.layouts.set_width(size.x);
        Self {
            ctx,
            studio,
            size,
            shapes: vec![],
            frame: eframe::Frame::_new_kittest(),
            time: 0.,
            pictures: 0,
            name: "walk",
        }
    }

    pub fn frame(&mut self, events: Vec<egui::Event>) {
        self.time += 1. / 60.;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            focused: true,
            ..Default::default()
        };
        let (studio, frame) = (&mut self.studio, &mut self.frame);
        self.shapes =
            procerion_ui::preview::run_with_pictures(&self.ctx, input, |ui| studio.ui(ui, frame))
                .shapes;
    }

    pub fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame(vec![]);
        }
    }

    /// Frames until `done`, for what works in the background.
    pub fn until(&mut self, what: &str, seconds: u64, done: impl Fn(&Walk) -> bool) {
        let since = std::time::Instant::now();
        while !done(self) {
            self.frame(vec![]);
            if since.elapsed().as_secs() > seconds {
                self.picture("stuck");
                panic!(
                    "{what} did not happen in {seconds} s. On the screen:\n{}",
                    self.text()
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        self.frames(3);
    }

    fn shown(&self) -> Vec<(String, egui::Rect)> {
        let mut out = vec![];
        for clipped in &self.shapes {
            words(&clipped.shape, clipped.clip_rect, &mut out);
        }
        out
    }

    /// Every text on the screen, in the order it is drawn.
    pub fn text(&self) -> String {
        self.shown()
            .into_iter()
            .map(|(text, _)| text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Where `text` stands; the one drawn last is on top.
    pub fn place(&self, text: &str) -> Option<egui::Rect> {
        let shown = self.shown();
        let found = shown
            .iter()
            .rev()
            .find(|(t, _)| t == text)
            .or_else(|| shown.iter().rev().find(|(t, _)| t.contains(text)));
        found.map(|(_, place)| *place)
    }

    pub fn click(&mut self, text: &str) {
        let Some(place) = self.place(text) else {
            self.picture("missing");
            panic!("«{text}» is not on the screen:\n{}", self.text());
        };
        self.click_at(place.center());
    }

    pub fn click_at(&mut self, pos: egui::Pos2) {
        self.press_at(pos, egui::PointerButton::Primary);
    }

    pub fn press_at(&mut self, pos: egui::Pos2, which: egui::PointerButton) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: which,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frames(3);
        self.time += 1.;
    }

    pub fn write(&mut self, text: &str) {
        self.frame(vec![egui::Event::Paste(text.to_owned())]);
        self.frames(2);
    }

    /// A picture of the window, numbered in the order of the walk.
    pub fn picture(&mut self, name: &str) {
        self.pictures += 1;
        if let Some(folder) = crate::ui_preview::folder() {
            let svg = procerion_ui::preview::svg(&self.shapes, self.size, theme::panel());
            std::fs::write(
                folder.join(format!("{}-{:02}-{name}.svg", self.name, self.pictures)),
                svg,
            )
            .unwrap();
        }
    }
}

mod tests {
    use super::*;

    /// Needs the built packages, so it runs where they are: the repository's root.
    fn at_the_root() {
        std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
    }

    const PROGRAM: &str = "PROGRAM Main\nVAR\n    Count : DINT;\n    Lamp : BOOL;\nEND_VAR\nCount := Count + 1;\nLamp := (Count MOD 20) < 10;\nEND_PROGRAM\n";

    fn t(text: &str) -> String {
        crate::i18n::tr(text).to_owned()
    }

    fn start(name: &'static str) -> Walk {
        at_the_root();
        let language = crate::ui_preview::languages().remove(0);
        let mut walk = Walk::new(egui::vec2(1400., 860.));
        walk.name = name;
        assert!(procerion_i18n::set_code(&language));
        walk.until("the templates", 30, |w| {
            w.place("Reading templates").is_none() && w.place("Procerion Runtime").is_some()
        });
        walk
    }

    fn add_plc(walk: &mut Walk) {
        walk.click(&t("Legg til enhet …"));
        walk.picture("add-device");
        walk.click("Procerion Runtime");
        walk.click(&t("Legg til enhet"));
        walk.picture("device-added");
    }

    fn write_program(walk: &mut Walk, text: &str) {
        walk.click("Main (PRG)");
        let editor = walk.place(&t("Rediger ST")).unwrap().center() + egui::vec2(200., 200.);
        walk.click_at(editor);
        walk.write(text);
        walk.frames(10);
        walk.picture("program-written");
    }

    fn simulate(walk: &mut Walk) {
        use crate::simulation::Phase;
        walk.click(&t("Simulate"));
        walk.picture("simulate-pressed");
        walk.until("the simulation", 120, |w| {
            !w.studio.simulate_when_ready
                && w.studio
                    .current_runtime()
                    .simulation
                    .as_ref()
                    .is_none_or(|s| matches!(s.phase, Phase::Running | Phase::Failed(_)))
        });
        for _ in 0..90 {
            walk.frame(vec![]);
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        walk.picture("simulated");
    }

    /// The program runs, and its values stand beside the variables without anything more.
    fn runs_with_values(mut walk: Walk) {
        use crate::simulation::Phase;
        let runtime = walk.studio.current_runtime();
        assert!(
            runtime
                .simulation
                .as_ref()
                .is_some_and(|s| s.phase == Phase::Running),
            "{}",
            walk.text()
        );
        assert!(
            walk.text()
                .lines()
                .any(|line| line.contains("TRUE") || line.contains("FALSE")),
            "{}",
            walk.text()
        );
        walk.studio.current_runtime_mut().stop_simulation();
    }

    #[test]
    #[ignore = "needs the built runtime package, STruC++ and Zig, and runs a program on this PC"]
    fn a_new_user_gets_a_program_running() {
        let mut walk = start("empty");
        walk.click("×");
        walk.picture("empty-project");
        add_plc(&mut walk);
        write_program(&mut walk, PROGRAM);
        simulate(&mut walk);
        runs_with_values(walk);
    }

    #[test]
    #[ignore = "as above"]
    fn a_new_user_begins_with_the_example() {
        let mut walk = start("example");
        walk.click(&t("New empty project"));
        walk.picture("new-project");
        walk.click(&t("Example: a blinking lamp"));
        walk.picture("example");
        simulate(&mut walk);
        runs_with_values(walk);
    }

    #[test]
    #[ignore = "as above"]
    fn a_new_user_starts_from_the_runtime_template() {
        let mut walk = start("template");
        walk.click(&t("Start with this template ›"));
        walk.picture("setup");
        walk.click(&t("Create project"));
        walk.picture("after-start");
        simulate(&mut walk);
        runs_with_values(walk);
    }

    #[test]
    #[ignore = "as above"]
    fn a_new_user_makes_a_mistake() {
        let mut walk = start("mistake");
        walk.click("×");
        add_plc(&mut walk);
        write_program(&mut walk, &PROGRAM.replace("Lamp := ", "Lmap := "));
        simulate(&mut walk);
        let text = walk.text();
        // The error is listed with its line, and Simulate is there to press again.
        assert!(text.contains("Undeclared variable 'LMAP'"), "{text}");
        assert!(walk.studio.current_runtime().simulation.is_none());
        assert!(
            walk.studio.editor.semantic_marks.is_some(),
            "line 7 is marked"
        );
    }

    #[test]
    #[ignore = "as above"]
    fn a_new_user_simulates_without_a_plc() {
        let mut walk = start("noplc");
        walk.click("×");
        write_program(&mut walk, PROGRAM);
        simulate(&mut walk);
        runs_with_values(walk);
    }

    /// A walk written in a file (`PROCERION_WALK`), one step per line, to look at a part of Studio
    /// without building again: `click TEXT`, `right TEXT` (the other mouse button), `at X Y`, `write TEXT` (\\n is a new
    /// line), `all TEXT` (replaces a field), `simulate`, `wait FRAMES`, `picture NAME`, `text`.
    /// A text is a catalogue text or what stands on the screen. A step that fails is told, and
    /// the walk goes on.
    #[test]
    #[ignore = "as above; follows the steps of a file"]
    fn a_walk_from_a_file() {
        let file = std::env::var("PROCERION_WALK").expect("PROCERION_WALK");
        let steps = std::fs::read_to_string(file).unwrap();
        let mut walk = start("file");
        for step in steps
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let (what, rest) = step.split_once(' ').unwrap_or((step, ""));
            match what {
                "click" | "right" => match walk.place(&t(rest)).or_else(|| walk.place(rest)) {
                    Some(place) if what == "click" => walk.click_at(place.center()),
                    Some(place) => walk.press_at(place.center(), egui::PointerButton::Secondary),
                    None => println!("STEP «{step}»: not on the screen"),
                },
                "at" => {
                    let (x, y) = rest.split_once(' ').unwrap();
                    walk.click_at(egui::pos2(x.parse().unwrap(), y.parse().unwrap()));
                }
                "write" => walk.write(&rest.replace("\\n", "\n")),
                "all" => replace_all(&mut walk, &rest.replace("\\n", "\n")),
                "simulate" => simulate(&mut walk),
                "wait" => rest_for(&mut walk, rest.parse().unwrap()),
                "picture" => walk.picture(rest),
                "text" => println!("{}", walk.text()),
                _ => panic!("no step {what}"),
            }
        }
        walk.studio.current_runtime_mut().stop_simulation();
    }

    /// Selects everything in the focused field or editor and writes `text` in its place.
    fn replace_all(walk: &mut Walk, text: &str) {
        let hold = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let key = |pressed| egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: hold,
        };
        walk.frame(procerion_ui::preview::held(hold, vec![key(true)]));
        walk.frame(procerion_ui::preview::held(
            egui::Modifiers::NONE,
            vec![key(false)],
        ));
        walk.write(text);
    }

    fn rest_for(walk: &mut Walk, frames: usize) {
        for _ in 0..frames {
            walk.frame(vec![]);
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
    }

    #[test]
    #[ignore = "as above"]
    fn a_new_user_adds_a_function_block() {
        let mut walk = start("block");
        walk.click(&t("New empty project"));
        walk.click(&t("Example: a blinking lamp"));
        walk.click(&t("Legg til objekt"));
        walk.picture("menu");
        walk.click(&t("Function block…"));
        walk.picture("dialog");
        // The suggested name is marked, so what is written replaces it.
        walk.write("FB_Pump");
        walk.click(&t("Legg til objekt"));
        walk.picture("added");
        let object = walk.studio.objects.last().expect("the block");
        assert_eq!(
            (object.name.as_str(), object.kind),
            ("FB_Pump", crate::objects::Kind::FunctionBlock)
        );
        assert!(walk.text().contains("FUNCTION_BLOCK"), "{}", walk.text());
    }

    #[test]
    #[ignore = "as above"]
    fn a_new_user_makes_a_screen() {
        let mut walk = start("screen");
        walk.click(&t("New empty project"));
        walk.click(&t("Example: a blinking lamp"));
        simulate(&mut walk);
        walk.click(&t("Ny visualisering …"));
        walk.picture("dialog");
        walk.click(&t("Opprett"));
        walk.picture("designer");
        walk.click(&t("Indicator"));
        walk.picture("lamp");
        walk.click("…");
        rest_for(&mut walk, 20);
        walk.picture("variables");
        walk.click("Lamp");
        walk.picture("bound");
        walk.click(&t("Preview"));
        rest_for(&mut walk, 90);
        walk.picture("preview");
        assert!(!walk.text().contains(&t("Sample data")), "{}", walk.text());
        walk.studio.current_runtime_mut().stop_simulation();
    }

    /// The Procerion runtime on this PC as a PLC would have it: TLS with its own certificate and
    /// a login, on a port of 127.0.0.1.
    struct Plc {
        child: std::process::Child,
        folder: std::path::PathBuf,
        port: u16,
    }

    impl Drop for Plc {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn plc(password: &str) -> Plc {
        let runtime = crate::simulation::find_runtime(None).expect("a built procerion-runtime");
        let folder =
            std::env::temp_dir().join(format!("procerion-first-plc-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let made = std::process::Command::new(&runtime)
            .current_dir(&folder)
            .args(["certificate", "tls", "--host", "127.0.0.1"])
            .output()
            .unwrap();
        assert!(
            made.status.success(),
            "{}",
            String::from_utf8_lossy(&made.stderr)
        );
        let config = serde_json::json!({
            "programs_dir": "programs",
            "io": { "kind": "simulated" },
            "control": { "listen": format!("127.0.0.1:{port}"), "tls": { "certificate": "tls/server.pem", "key": "tls/server.key" } },
            "run_switch": "none",
        });
        std::fs::write(folder.join("runtime.json"), config.to_string()).unwrap();
        let child = std::process::Command::new(&runtime)
            .current_dir(&folder)
            .args(["--config", "runtime.json"])
            .env("PROCERION_RUNTIME_USER", "operator")
            .env("PROCERION_RUNTIME_PASSWORD", password)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        Plc {
            child,
            folder,
            port,
        }
    }

    /// Writes in the field to the right of `label`.
    fn fill(walk: &mut Walk, label: &str, text: &str) {
        let place = walk
            .place(label)
            .unwrap_or_else(|| panic!("no field {label}:\n{}", walk.text()));
        walk.click_at(egui::pos2(place.left() + 200., place.center().y));
        replace_all(walk, text);
    }

    #[test]
    #[ignore = "as above"]
    fn a_new_user_connects_to_a_plc() {
        let plc = plc("made-up-for-the-test");
        let mut walk = start("plc");
        walk.click(&t("New empty project"));
        walk.click(&t("Example: a blinking lamp"));
        // With nothing filled in, the page opens with the cursor in the address.
        walk.click(&t("Koble til"));
        rest_for(&mut walk, 5);
        walk.picture("connect-without-login");
        assert!(
            walk.text().contains(&t(
                "Write the address of the PLC, for example 192.168.1.10."
            )),
            "{}",
            walk.text()
        );
        // The address alone is enough, with the port because this one is not the usual.
        replace_all(&mut walk, &format!("127.0.0.1:{}", plc.port));
        walk.click(&t("Koble til"));
        rest_for(&mut walk, 5);
        assert!(
            walk.text().contains(&t("Write the user name for the PLC.")),
            "{}",
            walk.text()
        );
        walk.write("operator");
        fill(&mut walk, &t("Passord"), "wrong-password");
        walk.click(&t("Koble til"));
        walk.until("the certificate", 30, |w| {
            w.text().contains(&t("Trust the CA and connect"))
        });
        walk.picture("certificate");
        walk.click(&t("Trust the CA and connect"));
        walk.until("the refused login", 30, |w| {
            !w.studio.current_runtime().busy()
        });
        rest_for(&mut walk, 20);
        walk.picture("wrong-password");
        // The cursor already stands in the password field.
        walk.write("made-up-for-the-test");
        walk.click(&t("Koble til"));
        walk.until("the connection", 30, |w| {
            w.studio.current_runtime().connected()
        });
        rest_for(&mut walk, 20);
        walk.picture("connected");
        // A large button of the ribbon has its label on two lines.
        let label = t("Bygg og last opp");
        let lines = walk.shown();
        let (_, place) = lines
            .iter()
            .filter(|(line, _)| label.starts_with(line.as_str()) && line.contains(' '))
            .max_by_key(|(line, _)| line.len())
            .expect("the button");
        walk.click_at(place.center());
        walk.until("the program on the PLC", 60, |w| {
            w.text().contains(&t("Tilkoblet · kjører"))
                || w.studio.current_runtime().run_state_for_test()
                    == Some(plc_runtime_client::RunState::Running)
        });
        rest_for(&mut walk, 20);
        walk.picture("running");
    }
}
