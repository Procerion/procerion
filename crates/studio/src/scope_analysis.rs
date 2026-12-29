//! The programs behind the panels in a view of the scope (Studio 0.999.357): a package's
//! analysis (`[[tools]]` with `scope = "analysis"`, `plc_runtime_client::analysis`) runs beside
//! Studio without a window, is asked with the newest samples each time it has answered, and
//! gives panels for Studio to draw.
use crate::i18n::{format, tr};
use eframe::egui;
use plc_runtime_client::analysis::{Analyse, Answer, Describe, Description, Report, Request, FORMAT, MAX_LINE_BYTES};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long an analysis may take over one answer.
const TIMEOUT: Duration = Duration::from_secs(15);
/// The shortest time between two requests.
const PAUSE: Duration = Duration::from_millis(150);

/// An installed analysis.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    /// `<package>/<tool>`.
    pub key: String,
    pub name: String,
    pub description: String,
    /// The program, or why this computer has none.
    pub program: Result<PathBuf, String>,
    pub arguments: Vec<String>,
}

/// The analyses of the installed packages, in the language chosen.
pub fn installed() -> Vec<Installed> {
    installed_of(plc_catalog::ToolScope::Analysis)
}

/// The instruments of the installed packages (Studio 0.999.371).
pub fn installed_instruments() -> Vec<Installed> {
    installed_of(plc_catalog::ToolScope::Instrument)
}

fn installed_of(scope: plc_catalog::ToolScope) -> Vec<Installed> {
    let language = crate::i18n::code();
    let context = plc_catalog::ToolContext { language: language.into(), ..Default::default() };
    crate::packages::discover()
        .packages
        .iter()
        .flat_map(|package| {
            package.tools.iter().filter(|tool| tool.scope == scope).map(|tool| Installed {
                key: crate::project_tools::key(package, tool),
                name: tool.name_in(language).to_owned(),
                description: tool.description_in(language).to_owned(),
                program: package.tool_executable(tool).map_err(|e| tr(&e).to_owned()),
                arguments: tool.command_arguments(&context),
            })
        })
        .collect()
}

/// What a request was made from; the same again need not be asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    /// The scope's count of changes to the samples, and the rows sent.
    pub revision: u64,
    pub rows: std::ops::Range<usize>,
    pub at_s: Option<f64>,
    pub channels: BTreeMap<String, usize>,
    pub settings: BTreeMap<String, String>,
    pub language: &'static str,
    /// The newest sample given once ([`Fed`]), when the analysis wants that.
    pub fed: Option<u64>,
    /// How many buttons have been pressed.
    pub pressed: u64,
}

/// What an analysis that counts has been given of which recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fed {
    pub stamp: String,
    pub last_ns: Option<u64>,
}

/// A running analysis.
pub struct Analyser {
    requests: mpsc::Sender<Request>,
    answers: mpsc::Receiver<Result<Answer, String>>,
    child: Option<Child>,
    pub description: Option<Description>,
    /// The language of the description.
    language: &'static str,
    waiting: Option<Instant>,
    last: Option<Instant>,
    asked: Option<Key>,
    next: u64,
    pub fed: Option<Fed>,
    /// A button pressed in a panel, for the next request.
    pub action: Option<String>,
    pub pressed: u64,
    pub report: Option<Report>,
    /// Why there is no result for the samples now.
    pub problem: String,
    /// It ended, or was stopped, and says why.
    pub ended: Option<String>,
}

impl Drop for Analyser {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Analyser {
    pub fn start(tool: &Installed, ctx: &egui::Context) -> Result<Self, String> {
        let program = tool.program.clone()?;
        let mut command = Command::new(&program);
        command.args(&tool.arguments).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format("Could not start {}: {}", &[&program.display().to_string(), &e.to_string()]))?;
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(tr("The analysis has no input or output.").into());
        };
        let (requests, inbox) = mpsc::channel::<Request>();
        let (outbox, answers) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut stdout = BufReader::new(stdout);
            for request in inbox {
                let answer = exchange(&mut stdin, &mut stdout, &request);
                let failed = answer.is_err();
                let gone = outbox.send(answer).is_err();
                ctx.request_repaint();
                if failed || gone {
                    return;
                }
            }
        });
        let mut analyser = Self {
            requests,
            answers,
            child: Some(child),
            description: None,
            language: crate::i18n::code(),
            waiting: None,
            last: None,
            asked: None,
            next: 1,
            fed: None,
            action: None,
            pressed: 0,
            report: None,
            problem: String::new(),
            ended: None,
        };
        analyser.describe();
        Ok(analyser)
    }

    fn describe(&mut self) {
        self.language = crate::i18n::code();
        self.asked = None;
        self.send(Request::Describe(Describe { format: FORMAT, language: self.language.into() }));
    }

    fn send(&mut self, request: Request) {
        if self.requests.send(request).is_err() {
            self.end(tr("The analysis stopped.").into());
            return;
        }
        self.waiting = Some(Instant::now());
        self.last = self.waiting;
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn end(&mut self, why: String) {
        self.stop();
        self.waiting = None;
        self.ended = Some(why);
    }

    /// Takes what has come. Called every frame a view needs the analysis.
    pub fn tick(&mut self, ctx: &egui::Context) {
        if self.ended.is_some() {
            return;
        }
        while let Ok(answer) = self.answers.try_recv() {
            self.waiting = None;
            match answer {
                Ok(answer) => self.take(answer),
                Err(why) => return self.end(why),
            }
        }
        match self.waiting {
            Some(since) if since.elapsed() > TIMEOUT => {
                self.end(format("The analysis did not answer within {} s.", &[&TIMEOUT.as_secs().to_string()]));
            }
            Some(_) => ctx.request_repaint_after(Duration::from_millis(250)),
            None if self.language != crate::i18n::code() => self.describe(),
            None => {}
        }
    }

    fn take(&mut self, answer: Answer) {
        match answer {
            Answer::Description(description) => match description.check() {
                Ok(()) => self.description = Some(description),
                Err(why) => self.end(why),
            },
            Answer::Report(report) => match report.check() {
                Ok(()) => {
                    self.report = Some(report);
                    self.problem.clear();
                }
                Err(why) => self.end(why),
            },
            Answer::Error { text, .. } if self.description.is_none() => self.end(text),
            Answer::Error { text, .. } => {
                // An old result beside new samples would mislead.
                self.report = None;
                self.problem = text;
            }
        }
    }

    /// Whether `key` should be asked now; when it is only too early, asks for a frame later.
    pub fn wants(&self, key: &Key, ctx: &egui::Context) -> bool {
        if self.ended.is_some() || self.waiting.is_some() || self.description.is_none() || self.asked.as_ref() == Some(key) {
            return false;
        }
        if let Some(wait) = self.last.and_then(|t| PAUSE.checked_sub(t.elapsed())) {
            ctx.request_repaint_after(wait);
            return false;
        }
        true
    }

    pub fn ask(&mut self, key: Key, mut request: Analyse) {
        request.id = self.next;
        self.next += 1;
        self.asked = Some(key);
        self.send(Request::Analyse(request));
    }

    /// One that has described itself, without a program behind it.
    #[cfg(test)]
    pub fn for_test(description: Description) -> Self {
        let (requests, _) = mpsc::channel();
        let (_, answers) = mpsc::channel();
        Self {
            requests,
            answers,
            child: None,
            description: Some(description),
            language: crate::i18n::code(),
            waiting: None,
            last: None,
            asked: None,
            next: 1,
            fed: None,
            action: None,
            pressed: 0,
            report: None,
            problem: String::new(),
            ended: None,
        }
    }

}

fn exchange(stdin: &mut impl Write, stdout: &mut impl BufRead, request: &Request) -> Result<Answer, String> {
    let stopped = |_| tr("The analysis stopped.").to_owned();
    let mut line = serde_json::to_vec(request).map_err(|e| e.to_string())?;
    line.push(b'\n');
    stdin.write_all(&line).and_then(|()| stdin.flush()).map_err(stopped)?;
    line.clear();
    stdout.by_ref().take(MAX_LINE_BYTES as u64).read_until(b'\n', &mut line).map_err(stopped)?;
    if line.last() != Some(&b'\n') {
        return Err(if line.len() < MAX_LINE_BYTES { tr("The analysis stopped.") } else { tr("The analysis answered with too much.") }.into());
    }
    serde_json::from_slice(&line).map_err(|e| format("The analysis gave an answer Studio cannot read: {}", &[&e.to_string()]))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_one_whole_line() {
        let request = Request::Describe(Describe { format: FORMAT, language: "en".into() });
        let ask = |answer: &str| {
            let mut sent = Vec::new();
            let result = exchange(&mut sent, &mut answer.as_bytes(), &request);
            assert!(sent.ends_with(b"\n"));
            result
        };
        assert!(matches!(ask("{\"error\":{\"id\":3,\"text\":\"No\"}}\n"), Ok(Answer::Error { id: 3, .. })));
        // The program ended, or wrote something else.
        assert!(ask("").is_err());
        assert!(ask("{\"error\":{\"id\":3").is_err());
        assert!(ask("hello\n").is_err());
    }
}
