//! The ribbon (Studio 0.999.342): the commands of Studio in tabs with named groups, over the
//! work area. The row of tabs also has the File menu, and at its right end what is always
//! needed: Build, upload, Simulate, Start, Stop and the connection. The ribbon folds to that
//! row; a click on a tab then shows its commands until one is used.
//!
//! While a Ladder or FBD program is the active document the ribbon has a tab more, with that
//! editor's tools (0.999.344, `diagram_tools.rs`).
//!
//! [`Command`] is one list for the ribbon and the command search (Ctrl+Shift+P): what a command
//! is called, whether it can run now and what it does stand in one place.
use crate::diagram_tools::{self, Offer, Tool};
use crate::i18n::tr;
use crate::{device_tools, icons, objects, scope_icons, theme, visu_designer, Studio, Tab};
use eframe::egui::{self, Align2, Color32, FontId, Id, Rect, Sense, Ui, Vec2};
use plc_studio::visu_design::Kind;

/// The row with the tabs.
const TABS: f32 = 32.0;
/// A row of small commands; a group has three.
const ROW: f32 = 22.0;
const ROWS: usize = 3;
/// The group's name under its commands.
const CAPTION: f32 = 15.0;
const BODY: f32 = ROW * ROWS as f32 + CAPTION + 4.0;
const GROUP_GAP: f32 = 13.0;
const LABEL: f32 = 12.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RibbonTab {
    #[default]
    Home,
    Insert,
    Online,
    Debug,
    Analysis,
    Project,
    View,
    /// The tools of the open FBD program.
    Fbd,
    /// The tools of the open Ladder program.
    Ladder,
    /// The tools of the open SFC program or block.
    Sfc,
    /// The tools of the visualization open in Visu Designer.
    Visu,
}

impl RibbonTab {
    /// The tabs that are always there.
    pub const ALL: [Self; 7] = [
        Self::Home,
        Self::Insert,
        Self::Online,
        Self::Debug,
        Self::Analysis,
        Self::Project,
        Self::View,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => tr("Home"),
            Self::Insert => tr("Sett inn"),
            Self::Online => tr("Online"),
            Self::Debug => tr("Feilsøking"),
            Self::Analysis => tr("Analysis"),
            Self::Project => tr("Prosjekt"),
            Self::View => tr("Vis"),
            Self::Fbd => "FBD",
            Self::Ladder => "Ladder",
            Self::Sfc => "SFC",
            Self::Visu => "Visu",
        }
    }

    /// A tab that comes and goes with the document it belongs to.
    fn of_document(self) -> bool {
        matches!(self, Self::Fbd | Self::Ladder | Self::Sfc | Self::Visu)
    }

    /// The tabs while a document with the tab `context` is active.
    fn shown(context: Option<Self>) -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().chain(context)
    }

    pub fn groups(self) -> &'static [Group] {
        use Command as C;
        use Tool as T;
        match self {
            Self::Home => {
                const {
                    &[
                        Group::new(
                            Title::Project,
                            &[C::Open, C::Save],
                            &[C::New, C::Recent, C::Versions],
                        ),
                        Group::new(
                            Title::Build,
                            &[C::Build, C::BuildUpload],
                            &[C::CheckSt, C::LiveSt, C::StaticAnalysis],
                        ),
                        Group::new(Title::Run, &[C::Simulate], &[C::Start, C::Stop, C::Connect]),
                        Group::new(
                            Title::Find,
                            &[],
                            &[C::SearchProject, C::CrossReference, C::GoToSymbol],
                        ),
                        Group::new(Title::Program, &[], &[C::Main, C::Tasks, C::Libraries]),
                        Group::new(
                            Title::Hardware,
                            &[],
                            &[C::DeviceView, C::RuntimeConnection, C::Watch],
                        ),
                    ]
                }
            }
            Self::Insert => {
                const {
                    &[
                        Group::new(
                            Title::Hardware,
                            &[C::AddDevice],
                            &[C::DeviceDescriptions, C::ImportElectrical],
                        ),
                        Group::new(
                            Title::Program,
                            &[C::AddPou],
                            &[
                                C::AddGvl,
                                C::AddDut,
                                C::AddPersistent,
                                C::AddInterface,
                                C::AddClass,
                            ],
                        ),
                        Group::new(Title::Hmi, &[C::AddVisualization], &[]),
                        Group::new(
                            Title::PlcData,
                            &[],
                            &[
                                C::Alarms,
                                C::Recipes,
                                C::DataSources,
                                C::SymbolConfiguration,
                                C::Trace,
                                C::PlcExtension,
                                C::ProjectTools,
                            ],
                        ),
                        Group::new(Title::Templates, &[C::ImportTemplate], &[]),
                    ]
                }
            }
            Self::Online => {
                const {
                    &[
                        Group::new(
                            Title::Connection,
                            &[C::Connect, C::RuntimeConnection],
                            &[C::Extensions],
                        ),
                        Group::new(
                            Title::Program,
                            &[C::BuildUpload],
                            &[C::Start, C::Stop, C::ComparePlc],
                        ),
                        Group::new(Title::Values, &[C::Watch], &[C::Scope]),
                        Group::new(Title::Hardware, &[C::DeviceView], &[C::IoConfiguration]),
                    ]
                }
            }
            Self::Debug => {
                const {
                    &[
                        Group::new(Title::Program, &[C::Debugger, C::TestManager], &[]),
                        Group::new(Title::Recording, &[C::Scope, C::BlackBox], &[]),
                        Group::new(Title::Timing, &[C::Profiler], &[]),
                        Group::new(Title::Run, &[C::Simulate], &[C::Start, C::Stop]),
                    ]
                }
            }
            Self::Analysis => {
                const {
                    &[
                        Group::new(
                            Title::Program,
                            &[C::StaticAnalysis, C::CheckSt],
                            &[C::LiveSt, C::AnalyseSymbols, C::GoToSymbol],
                        ),
                        Group::new(
                            Title::Find,
                            &[C::CrossReference, C::SearchProject],
                            &[C::NextMatch, C::PreviousMatch],
                        ),
                        Group::new(Title::Tests, &[C::TestManager], &[C::Profiler]),
                        Group::new(Title::Reports, &[C::Reports], &[C::ComparePlc]),
                    ]
                }
            }
            Self::Project => {
                const {
                    &[
                        Group::new(
                            Title::Project,
                            &[C::ProjectInfo, C::Versions],
                            &[C::SaveAs, C::SaveAsTemplate, C::Reports],
                        ),
                        Group::new(Title::Program, &[C::Main, C::Tasks, C::Libraries], &[]),
                        Group::new(
                            Title::Hardware,
                            &[C::DeviceView],
                            &[C::IoConfiguration, C::DeviceDescriptions, C::DeviceTools],
                        ),
                        Group::new(
                            Title::Exchange,
                            &[],
                            &[
                                C::ImportTemplate,
                                C::ImportPlcopen,
                                C::ImportCodesys,
                                C::ImportElectrical,
                                C::DiagramPages,
                                C::ExportPackage,
                                C::OpenPackage,
                            ],
                        ),
                    ]
                }
            }
            Self::Fbd => {
                const {
                    &[
                        Group::new(
                            Title::Edit,
                            &[C::Diagram(T::Paste)],
                            &[
                                C::Diagram(T::Undo),
                                C::Diagram(T::Redo),
                                C::Diagram(T::Cut),
                                C::Diagram(T::Copy),
                                C::Diagram(T::Duplicate),
                                C::Diagram(T::Delete),
                            ],
                        ),
                        Group::new(
                            Title::Insert,
                            &[C::Diagram(T::AddNetwork)],
                            &[
                                C::Diagram(T::Input),
                                C::Diagram(T::Output),
                                C::Diagram(T::Ton),
                                C::Diagram(T::And),
                                C::Diagram(T::Or),
                                C::Diagram(T::Not),
                            ],
                        ),
                        Group::new(
                            Title::Networks,
                            &[],
                            &[
                                C::Diagram(T::DuplicateNetwork),
                                C::Diagram(T::CollapseAll),
                                C::Diagram(T::ExpandAll),
                            ],
                        ),
                        Group::new(
                            Title::Find,
                            &[C::Diagram(T::Find)],
                            &[
                                C::Diagram(T::References),
                                C::Diagram(T::MissingInputs),
                                C::Diagram(T::Reveal),
                            ],
                        ),
                        Group::new(
                            Title::Shown,
                            &[C::Diagram(T::Fit)],
                            &[C::Diagram(T::Snap), C::Diagram(T::SnapSelected)],
                        ),
                        Group::new(
                            Title::Logic,
                            &[],
                            &[C::Diagram(T::Preview), C::Diagram(T::Feedback)],
                        ),
                        Group::new(
                            Title::Diagram,
                            &[],
                            &[
                                C::Diagram(T::SaveDiagram),
                                C::Diagram(T::OpenDiagram),
                                C::Diagram(T::Shortcuts),
                            ],
                        ),
                    ]
                }
            }
            Self::Ladder => {
                const {
                    &[
                        Group::new(
                            Title::Contact,
                            &[C::Diagram(T::Paste)],
                            &[
                                C::Diagram(T::Undo),
                                C::Diagram(T::Redo),
                                C::Diagram(T::Cut),
                                C::Diagram(T::Copy),
                                C::Diagram(T::Duplicate),
                                C::Diagram(T::Delete),
                                C::Diagram(T::PasteBefore),
                            ],
                        ),
                        Group::new(
                            Title::Insert,
                            &[C::Diagram(T::ContactNo), C::Diagram(T::ContactNc)],
                            &[
                                C::Diagram(T::ParallelBranch),
                                C::Diagram(T::Comparison),
                                C::Diagram(T::LadderBlock),
                                C::Diagram(T::LadderTimer),
                                C::Diagram(T::LadderCounter),
                                C::Diagram(T::InsertBefore),
                            ],
                        ),
                        Group::new(
                            Title::Networks,
                            &[C::Diagram(T::AddNetwork)],
                            &[
                                C::Diagram(T::NetworkBefore),
                                C::Diagram(T::NetworkAfter),
                                C::Diagram(T::DuplicateNetwork),
                                C::Diagram(T::CopyNetwork),
                                C::Diagram(T::PasteNetwork),
                            ],
                        ),
                        Group::new(
                            Title::Program,
                            &[C::Diagram(T::Declarations)],
                            &[C::Diagram(T::GeneratedSt), C::Diagram(T::LadderFile)],
                        ),
                        Group::new(
                            Title::Shown,
                            &[C::Diagram(T::Find)],
                            &[
                                C::Diagram(T::CollapseAll),
                                C::Diagram(T::ExpandAll),
                                C::Diagram(T::Toolbox),
                            ],
                        ),
                        Group::new(
                            Title::Branch,
                            &[],
                            &[
                                C::Diagram(T::DuplicateBranch),
                                C::Diagram(T::CopyBranch),
                                C::Diagram(T::PasteBranch),
                                C::Diagram(T::BranchUp),
                                C::Diagram(T::BranchDown),
                                C::Diagram(T::RemoveBranch),
                            ],
                        ),
                    ]
                }
            }
            Self::Sfc => {
                const {
                    &[
                        Group::new(
                            Title::Edit,
                            &[],
                            &[
                                C::Diagram(T::Undo),
                                C::Diagram(T::Redo),
                                C::Diagram(T::Delete),
                            ],
                        ),
                        Group::new(
                            Title::Insert,
                            &[C::Diagram(T::AddStep), C::Diagram(T::AddTransition)],
                            &[C::Diagram(T::AddAction)],
                        ),
                        Group::new(
                            Title::Arrange,
                            &[],
                            &[
                                C::Diagram(T::MoveUp),
                                C::Diagram(T::MoveDown),
                                C::Diagram(T::AutoLayout),
                            ],
                        ),
                        Group::new(
                            Title::Macro,
                            &[],
                            &[C::Diagram(T::OpenMacro), C::Diagram(T::LeaveMacro)],
                        ),
                        Group::new(
                            Title::Shown,
                            &[],
                            &[C::Diagram(T::DiagramView), C::Diagram(T::ColumnView)],
                        ),
                    ]
                }
            }
            Self::Visu => {
                const {
                    &[
                        Group::new(
                            Title::Test,
                            &[C::Diagram(T::PreviewHmi)],
                            &[C::Diagram(T::LiveData)],
                        ),
                        Group::new(
                            Title::Edit,
                            &[],
                            &[
                                C::Diagram(T::Undo),
                                C::Diagram(T::Redo),
                                C::Diagram(T::Delete),
                                C::Diagram(T::Duplicate),
                            ],
                        ),
                        Group::new(
                            Title::Insert,
                            &[
                                C::Diagram(T::Component(Kind::Text)),
                                C::Diagram(T::Component(Kind::Button)),
                            ],
                            &[
                                C::Diagram(T::Component(Kind::Numeric)),
                                C::Diagram(T::Component(Kind::Status)),
                                C::Diagram(T::Component(Kind::Gauge)),
                                C::Diagram(T::Component(Kind::Trend)),
                                C::Diagram(T::Component(Kind::AlarmList)),
                                C::Diagram(T::Component(Kind::Image)),
                                C::Diagram(T::Component(Kind::Panel)),
                            ],
                        ),
                        Group::new(
                            Title::Arrange,
                            &[],
                            &[
                                C::Diagram(T::ToFront),
                                C::Diagram(T::ToBack),
                                C::Diagram(T::SavePreset),
                            ],
                        ),
                        Group::new(
                            Title::Screen,
                            &[],
                            &[
                                C::Diagram(T::ScreenSize),
                                C::Diagram(T::StartPage),
                                C::Diagram(T::DecimalSign),
                                C::Diagram(T::VisuTarget),
                                C::Diagram(T::OperatorLogin),
                            ],
                        ),
                        Group::new(
                            Title::Shown,
                            &[],
                            &[
                                C::Diagram(T::Snap),
                                C::Diagram(T::MarginGuides),
                                C::Diagram(T::Layers),
                            ],
                        ),
                        Group::new(
                            Title::Rail,
                            &[],
                            &[
                                C::Diagram(T::AddButton),
                                C::Diagram(T::ButtonEarlier),
                                C::Diagram(T::ButtonLater),
                                C::Diagram(T::DetachButton),
                                C::Diagram(T::SelectRail),
                            ],
                        ),
                        Group::new(
                            Title::Exchange,
                            &[],
                            &[
                                C::Diagram(T::ImportDesign),
                                C::Diagram(T::ExportDesign),
                                C::Diagram(T::ExportWeb),
                                C::Diagram(T::ImportPalette),
                                C::Diagram(T::ExportPalette),
                            ],
                        ),
                    ]
                }
            }
            Self::View => {
                const {
                    &[
                        Group::new(
                            Title::Panes,
                            &[],
                            &[
                                C::PaneTree,
                                C::PaneMessages,
                                C::PaneWatch,
                                C::PaneProperties,
                                C::PaneEditorHelp,
                                C::PaneAssistant,
                            ],
                        ),
                        Group::new(Title::Layout, &[C::Layout], &[C::Preferences]),
                        Group::new(Title::Documents, &[C::Beside, C::Below], &[C::Windows]),
                        Group::new(
                            Title::Help,
                            &[C::HelpContents],
                            &[C::GettingStarted, C::Assistant, C::SearchCommands],
                        ),
                    ]
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Title {
    Project,
    Build,
    Run,
    Find,
    Program,
    Hardware,
    Hmi,
    PlcData,
    Templates,
    Connection,
    Values,
    Recording,
    Timing,
    Tests,
    Reports,
    Exchange,
    Panes,
    Layout,
    Documents,
    Help,
    Edit,
    Insert,
    Networks,
    Shown,
    Logic,
    Diagram,
    Contact,
    Branch,
    Arrange,
    Macro,
    Test,
    Screen,
    Rail,
}

impl Title {
    pub fn text(self) -> &'static str {
        match self {
            Self::Project => tr("Prosjekt"),
            Self::Build => tr("Bygg"),
            Self::Run => tr("Run"),
            Self::Find => tr("Søk"),
            Self::Program => tr("Program"),
            Self::Hardware => tr("Hardware"),
            Self::Hmi => "HMI",
            Self::PlcData => tr("On the PLC"),
            Self::Templates => tr("Templates"),
            Self::Connection => tr("Tilkobling"),
            Self::Values => tr("Verdier"),
            Self::Recording => tr("Recording"),
            Self::Timing => tr("Timing"),
            Self::Tests => tr("Tests"),
            Self::Reports => tr("Reports"),
            Self::Exchange => tr("Import and export"),
            Self::Panes => tr("Panes"),
            Self::Layout => tr("Oppsett"),
            Self::Documents => tr("Dokumenter"),
            Self::Help => tr("Hjelp"),
            Self::Edit => tr("Edit"),
            Self::Insert => tr("Sett inn"),
            Self::Networks => tr("Network"),
            Self::Shown => tr("Vis"),
            Self::Logic => tr("Logic"),
            Self::Diagram => tr("Diagram"),
            Self::Contact => tr("Contact"),
            Self::Branch => tr("Branch"),
            Self::Arrange => tr("Arrange"),
            Self::Macro => tr("Macro step"),
            Self::Test => tr("Test"),
            Self::Screen => tr("Screen"),
            Self::Rail => tr("Button Rail"),
        }
    }
}

pub struct Group {
    title: Title,
    large: &'static [Command],
    small: &'static [Command],
}

impl Group {
    const fn new(title: Title, large: &'static [Command], small: &'static [Command]) -> Self {
        Self {
            title,
            large,
            small,
        }
    }

    fn commands(&self) -> impl Iterator<Item = Command> + '_ {
        self.large.iter().chain(self.small).copied()
    }
}

#[derive(Clone, Copy)]
enum Art {
    Tree(icons::Icon),
    Glyph(&'static str),
    Scope(scope_icons::Glyph),
    /// An icon of the HMI's set.
    Visu(&'static str),
}

impl Art {
    fn paint(self, painter: &egui::Painter, rect: Rect, color: Color32) {
        match self {
            Self::Tree(icon) => icons::paint_on(painter, rect, icon),
            Self::Glyph(kind) => icons::paint_glyph(painter, rect, kind, color),
            Self::Scope(glyph) => scope_icons::paint(painter, rect, glyph, color),
            Self::Visu(icon) => plc_studio::visu_lucide::paint(painter, rect, icon, color),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    New,
    Open,
    Recent,
    Save,
    SaveAs,
    SaveAsTemplate,
    Versions,
    ProjectInfo,
    Reports,
    ImportTemplate,
    ImportPlcopen,
    ImportCodesys,
    ImportElectrical,
    DiagramPages,
    ExportPackage,
    OpenPackage,
    Build,
    BuildUpload,
    CheckSt,
    LiveSt,
    StaticAnalysis,
    AnalyseSymbols,
    Simulate,
    Start,
    Stop,
    Connect,
    RuntimeConnection,
    Extensions,
    ComparePlc,
    SearchProject,
    NextMatch,
    PreviousMatch,
    CrossReference,
    GoToSymbol,
    SearchCommands,
    Preferences,
    Main,
    Tasks,
    Libraries,
    DeviceView,
    IoConfiguration,
    DeviceDescriptions,
    DeviceTools,
    AddDevice,
    AddPou,
    AddGvl,
    AddDut,
    AddPersistent,
    AddInterface,
    AddClass,
    AddVisualization,
    Alarms,
    Recipes,
    DataSources,
    SymbolConfiguration,
    Trace,
    PlcExtension,
    ProjectTools,
    Watch,
    Scope,
    BlackBox,
    Debugger,
    TestManager,
    Profiler,
    PaneTree,
    PaneMessages,
    PaneWatch,
    PaneProperties,
    PaneEditorHelp,
    PaneAssistant,
    Layout,
    Beside,
    Below,
    Windows,
    HelpContents,
    GettingStarted,
    Assistant,
    /// A tool of the active diagram.
    Diagram(Tool),
}

/// What a command looks like now.
struct State {
    enabled: bool,
    /// An on/off command that is on.
    on: bool,
    /// Why it cannot run, when that can be said.
    why: String,
}

impl Command {
    /// Every command once, in the order of the tabs; with the open diagram's own.
    fn all(context: Option<RibbonTab>) -> Vec<Self> {
        let mut all: Vec<Self> = Vec::new();
        for command in RibbonTab::shown(context)
            .flat_map(RibbonTab::groups)
            .flat_map(Group::commands)
        {
            if !all.contains(&command) {
                all.push(command);
            }
        }
        all
    }

    /// A command that opens a menu under its button instead of doing something at once.
    pub fn is_menu(self) -> bool {
        matches!(
            self,
            Self::Recent
                | Self::Reports
                | Self::Layout
                | Self::Windows
                | Self::DeviceTools
                | Self::ProjectTools
        ) || matches!(self, Self::Diagram(tool) if tool.is_menu())
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::New => tr("New project"),
            Self::Open => tr("Open project"),
            Self::Recent => tr("Recent projects"),
            Self::Save => tr("Lagre prosjekt"),
            Self::SaveAs => tr("Lagre som …"),
            Self::SaveAsTemplate => tr("Lagre som mal …"),
            Self::Versions => tr("Versions…"),
            Self::ProjectInfo => tr("Project information"),
            Self::Reports => tr("Export report"),
            Self::ImportTemplate => tr("Import from template…"),
            Self::ImportPlcopen => tr("Import PLCopen XML…"),
            Self::ImportCodesys => tr("Import CODESYS project…"),
            Self::ImportElectrical => tr("Import electrical design…"),
            Self::DiagramPages => tr("Diagrams for the electrical design…"),
            Self::ExportPackage => tr("Eksporter prosjektpakke …"),
            Self::OpenPackage => tr("Åpne prosjektpakke …"),
            Self::Build => tr("Bygg"),
            Self::BuildUpload => tr("Build and upload"),
            Self::CheckSt => tr("Kontroller ST"),
            Self::LiveSt => tr("Live ST"),
            Self::StaticAnalysis => tr("Statisk analyse …"),
            Self::AnalyseSymbols => tr("Analyse symbols"),
            Self::Simulate => tr("Simulate"),
            Self::Start => tr("Start"),
            Self::Stop => tr("Stopp"),
            Self::Connect => tr("Koble til"),
            Self::RuntimeConnection => tr("Runtime-tilkobling"),
            Self::Extensions => tr("Utvidelser"),
            Self::ComparePlc => tr("Sammenlign med PLS-en"),
            Self::SearchProject => tr("Search in Project…"),
            Self::NextMatch => tr("Next Project Match"),
            Self::PreviousMatch => tr("Previous Project Match"),
            Self::CrossReference => tr("Kryssreferanse …"),
            Self::GoToSymbol => tr("Gå til symbol"),
            Self::SearchCommands => tr("Find a command"),
            Self::Preferences => tr("Preferences…"),
            Self::Main => "Main (PRG)",
            Self::Tasks => tr("Task-konfigurasjon"),
            Self::Libraries => tr("Biblioteker"),
            Self::DeviceView => tr("Enhetsvisning"),
            Self::IoConfiguration => tr("I/O-konfigurasjon"),
            Self::DeviceDescriptions => tr("Enhetsbeskrivelser"),
            Self::DeviceTools => tr("Device tools"),
            Self::AddDevice => tr("Legg til enhet …"),
            Self::AddPou => tr("Program or block…"),
            Self::AddGvl => tr("Global variables…"),
            Self::AddDut => tr("Data type (DUT)…"),
            Self::AddPersistent => tr("Persistent variables…"),
            Self::AddInterface => tr("Interface…"),
            Self::AddClass => tr("Class…"),
            Self::AddVisualization => tr("Ny visualisering …"),
            Self::Alarms => tr("Alarm Configuration"),
            Self::Recipes => tr("Recipes"),
            Self::DataSources => tr("Data Sources"),
            Self::SymbolConfiguration => tr("Symbol Configuration"),
            Self::Trace => tr("New trace…"),
            Self::PlcExtension => tr("Extension on the PLC…"),
            Self::ProjectTools => tr("Project tools"),
            Self::Watch => tr("Watch"),
            Self::Scope => tr("Skop"),
            Self::BlackBox => tr("Black box"),
            Self::Debugger => tr("Feilsøker …"),
            Self::TestManager => tr("Testbehandler …"),
            Self::Profiler => tr("Profilering …"),
            Self::PaneTree => tr("Project tree"),
            Self::PaneMessages => tr("Meldingspanel"),
            Self::PaneWatch => tr("Watch"),
            Self::PaneProperties => tr("Egenskaper"),
            Self::PaneEditorHelp => tr("Editorhjelp"),
            Self::PaneAssistant => tr("Assistent"),
            Self::Layout => tr("Workspaces"),
            Self::Beside => tr("Open beside"),
            Self::Below => tr("Open below"),
            Self::Windows => tr("Open documents"),
            Self::HelpContents => tr("Hjelp"),
            Self::GettingStarted => tr("Kom i gang"),
            Self::Assistant => tr("Spør assistenten …"),
            Self::Diagram(tool) => tool.label(),
        }
    }

    /// The label while the command does the opposite: Connect while connected.
    fn other_label(self) -> Option<&'static str> {
        match self {
            Self::Simulate => Some(tr("Stop simulation")),
            Self::Connect => Some(tr("Koble fra")),
            _ => None,
        }
    }

    /// Every label the command can have. Its place fits them all, so nothing runs out of it
    /// and the ribbon stands still when Studio connects.
    fn labels(self) -> impl Iterator<Item = &'static str> {
        std::iter::once(self.label()).chain(self.other_label())
    }

    fn hint(self) -> &'static str {
        match self {
            Self::BuildUpload => tr("Bygger programmet og laster det opp til den tilkoblede PLS-en, som kjører det."),
            Self::CheckSt => tr("Frakoblet analyse av enhetens programmer og avhengigheter. Åpner symboler og diagnostikk."),
            Self::LiveSt => tr("Analyze all programs and ST dependencies on the selected device after 750 ms without edits. No build or upload. Incomplete graphical programs fall back to the active entry program."),
            Self::StaticAnalysis => tr("Regler over hele prosjektet: tasks, utganger, deling, løkker, CASE, ubrukte variabler og POU-er."),
            Self::Simulate => tr("Runs the program on this PC with simulated I/O: starts the Procerion runtime here, connects, builds and uploads. A connection to the PLC ends first; its settings stay."),
            Self::ComparePlc => tr("Viser forskjellene mellom prosjektet programmet på PLS-en ble bygget fra og prosjektet i Studio nå."),
            Self::Versions => tr("Saved versions of the project, compare, synchronize with a server"),
            Self::SaveAsTemplate => tr("Make the project a template on the start page, to start new projects from or send to others"),
            Self::ImportTemplate => tr("Bring programs, libraries, data sources, alarms, recipes, traces and HMI pages of a template into this project, onto the selected controller"),
            Self::ImportPlcopen => tr("Preview supported ST, BOOL FBD/LD, SFC, datatypes and named global variable lists."),
            Self::ImportCodesys => tr("Opens a CODESYS V3.5 project (.project) with the CODESYS installed on this PC and previews its ST objects, tasks, libraries and Modbus channels."),
            Self::ImportElectrical => tr("I/O cards, channels, tag names and function texts from an electrical design tool such as OpenECraft, onto the selected controller. Shows the changes before anything is changed."),
            Self::DiagramPages => tr("The program's diagrams as pages with permanent IDs, for OpenECraft or another electrical design tool to show."),
            Self::ExportPackage => tr("Én fil med prosjektet og hele Git-historikken, til å sende til en annen tekniker."),
            Self::AddPersistent => tr("Global variables that keep their values over restart, download and update"),
            Self::AddVisualization => tr("A screen for the HMI, shown in the Visu Designer"),
            Self::Trace => tr("A scope setup kept with the PLC: channels, task, trigger and view (Procerion runtime)"),
            Self::SymbolConfiguration => tr("What the HMI gateway on the PLC may read and write (Procerion runtime)"),
            Self::Recipes => tr("Sets of values for the PLC's variables, written or read at once"),
            Self::Alarms => tr("Alarms evaluated in the PLC program, with acknowledgement"),
            Self::DataSources => tr("Values the PLC fetches from web services (JSON over HTTP) into its variables (Procerion runtime)"),
            Self::Preferences => tr("Language, theme, editor, assistant, extensions and folders on this computer"),
            Self::Extensions => tr("Find, install and update extensions: views for the scope, services on the PLC, tools and devices"),
            Self::PlcExtension => tr("A program of an extension that runs on the PLC beside the runtime, such as Home Assistant, set up in the extension's own window (Procerion runtime)"),
            Self::ProjectTools => tr("Tools from the installed extensions that keep their setup in this project, such as CNC. One you have set up is in the project tree."),
            Self::DeviceView => tr("Rack og adresseoversikt for PLS-en og koblerne"),
            Self::Scope => tr("Every cycle recorded by the runtime on its own clock, with cursors and zoom."),
            Self::Debugger => tr("Stoppunkter, steg og kallstakk i programmet på PLS-en."),
            Self::TestManager => tr("Tester av egne funksjonsblokker og funksjoner med en tidstabell, kjørt med nøyaktig syklustid."),
            Self::Profiler => tr("Hvor lang tid hver POU bruker per kjøring, målt i programmet på PLS-en."),
            Self::Beside => tr("The active document in a pane of its own to the right, so two documents can be seen at once."),
            Self::Diagram(tool) => tool.hint(),
            _ => "",
        }
    }

    fn shortcut(self) -> &'static str {
        match self {
            Self::New => "Ctrl+N",
            Self::Open => "Ctrl+O",
            Self::Save => "Ctrl+S",
            Self::SaveAs => "Ctrl+Shift+S",
            Self::Build => "F7",
            Self::BuildUpload => "Ctrl+F7",
            Self::SearchProject => "Ctrl+Shift+F",
            Self::NextMatch => "Alt+F3",
            Self::PreviousMatch => "Alt+Shift+F3",
            Self::GoToSymbol => "Ctrl+T",
            Self::SearchCommands => "Ctrl+Shift+P",
            Self::Preferences => "Ctrl+,",
            Self::HelpContents => "F1",
            Self::Diagram(tool) => tool.shortcut(),
            _ => "",
        }
    }

    fn art(self) -> Art {
        use icons::Icon as I;
        use scope_icons::Glyph as S;
        use Art::{Glyph, Scope, Tree};
        match self {
            Self::New => Glyph("new"),
            Self::Open | Self::OpenPackage => Glyph("open"),
            Self::Recent => Tree(I::Task),
            Self::Save | Self::SaveAs | Self::SaveAsTemplate | Self::AddPersistent => Glyph("save"),
            Self::Versions => Glyph("refresh"),
            Self::ProjectInfo => Tree(I::Project),
            Self::Reports | Self::ExportPackage | Self::DiagramPages => Glyph("export"),
            Self::ImportTemplate | Self::ImportPlcopen | Self::ImportCodesys | Self::ImportElectrical => Glyph("read-once"),
            Self::Build => Glyph("build"),
            Self::BuildUpload => Glyph("upload"),
            Self::CheckSt | Self::TestManager => Glyph("check"),
            Self::LiveSt => Glyph("edit"),
            Self::StaticAnalysis => Glyph("diagnostics"),
            Self::AnalyseSymbols | Self::GoToSymbol => Glyph("symbols"),
            Self::Simulate => Glyph("screen"),
            Self::Start => Glyph("play"),
            Self::Stop => Scope(S::Stop),
            Self::Connect | Self::RuntimeConnection => Tree(I::Link),
            Self::Extensions | Self::PlcExtension | Self::ProjectTools => Glyph("pop-out"),
            Self::ComparePlc => Glyph("copy"),
            Self::SearchProject | Self::SearchCommands => Glyph("find"),
            Self::NextMatch => Glyph("move-down"),
            Self::PreviousMatch => Glyph("move-up"),
            Self::CrossReference => Glyph("references"),
            Self::Main | Self::AddPou => Tree(I::St),
            Self::Tasks | Self::Profiler => Tree(I::Task),
            Self::Libraries => Tree(I::Library),
            Self::DeviceView | Self::IoConfiguration => Tree(I::Io),
            Self::DeviceDescriptions => Tree(I::Catalog),
            Self::DeviceTools => Glyph("build"),
            Self::AddDevice => Tree(I::Device),
            Self::Preferences => Scope(S::Settings),
            Self::AddGvl => Tree(I::Gvl),
            Self::AddDut => Tree(I::Dut),
            Self::AddInterface => Tree(I::Interface),
            Self::AddClass => Tree(I::Class),
            Self::AddVisualization => Glyph("screen"),
            Self::Alarms => Tree(I::Alarm),
            Self::Recipes => Tree(I::Recipe),
            Self::DataSources => Tree(I::DataSource),
            Self::SymbolConfiguration => Tree(I::Symbols),
            Self::Trace => Tree(I::Trace),
            Self::Watch | Self::PaneWatch => Glyph("preview"),
            Self::Scope => Scope(S::Trend),
            Self::BlackBox => Tree(I::BlackBox),
            Self::Debugger => Scope(S::Record),
            Self::PaneTree => Glyph("pane-left"),
            Self::PaneMessages => Glyph("pane-bottom"),
            Self::PaneProperties => Glyph("pane-right"),
            Self::PaneEditorHelp | Self::HelpContents | Self::GettingStarted => Glyph("help"),
            Self::PaneAssistant | Self::Assistant => Glyph("chat"),
            Self::Layout => Glyph("grid"),
            Self::Beside => Glyph("split-right"),
            Self::Below => Glyph("split-down"),
            Self::Windows => Glyph("copy"),
            Self::Diagram(tool) => tool.lucide().map_or(Glyph(tool.glyph()), Art::Visu),
        }
    }

    /// The glyph's colour while the command can run; the tree's icons have their own.
    fn color(self) -> Color32 {
        match self {
            Self::Build | Self::BuildUpload => theme::accent(),
            Self::Start | Self::Simulate | Self::Diagram(Tool::PreviewHmi) => theme::success(),
            Self::Stop => theme::error(),
            _ => theme::text(),
        }
    }
}

#[derive(Default)]
pub struct Ribbon {
    pub tab: RibbonTab,
    /// Folded, and a tab's commands are shown over the work area until one is used.
    peek: bool,
    /// The tab of the active document, and the tools its editor offers now.
    context: Option<RibbonTab>,
    offers: Vec<Offer>,
    search: Option<Search>,
}

#[derive(Default)]
struct Search {
    text: String,
    selected: usize,
}

fn fold_key() -> Id {
    Id::unique("ribbon-folded")
}

/// Folded to the row of tabs: the user's choice, kept between sessions.
pub fn folded(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(fold_key()))
        .unwrap_or(false)
}

pub fn set_folded(ctx: &egui::Context, folded: bool) {
    ctx.data_mut(|d| d.insert_temp(fold_key(), folded));
    // One that cannot be written is only forgotten at the next start.
    let _ = crate::preferences::change(|p| p.ribbon_folded = folded);
}

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE)
        .size()
        .x
}

/// The label under a large command, on two lines where it has a space to break at: the break
/// that gives the narrowest button.
fn two_lines(ui: &Ui, label: &str) -> (String, f32) {
    let label = label.trim_end_matches(['…', ' ']);
    label
        .match_indices(' ')
        .map(|(at, _)| (&label[..at], &label[at + 1..]))
        .map(|(a, b)| {
            (
                format!("{a}\n{b}"),
                text_width(ui, a, LABEL).max(text_width(ui, b, LABEL)),
            )
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or_else(|| (label.to_owned(), text_width(ui, label, LABEL)))
}

/// How much room a group gets: with large commands, all small, or only the glyphs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    Full,
    Small,
    Glyphs,
}

/// Where a command stands in its group, from the group's left edge.
struct Slot {
    command: Command,
    rect: Rect,
    level: Level,
}

fn small_width(ui: &Ui, command: Command, level: Level) -> f32 {
    let arrow = if command.is_menu() { 12.0 } else { 0.0 };
    match level {
        Level::Glyphs => 26.0 + arrow,
        _ => {
            let label = command
                .labels()
                .map(|label| text_width(ui, label, LABEL))
                .fold(0.0, f32::max);
            30.0 + label + arrow
        }
    }
}

fn place(ui: &Ui, group: &Group, level: Level) -> (Vec<Slot>, f32) {
    let mut slots = Vec::new();
    let mut x = 0.0;
    let mut small: Vec<Command> = Vec::new();
    for &command in group.large {
        if level == Level::Full {
            let label = command
                .labels()
                .map(|label| two_lines(ui, label).1)
                .fold(0.0, f32::max);
            let width = (label + 12.0).max(50.0);
            slots.push(Slot {
                command,
                rect: Rect::from_min_size(egui::pos2(x, 0.0), Vec2::new(width, ROW * ROWS as f32)),
                level,
            });
            x += width + 2.0;
        } else {
            small.push(command);
        }
    }
    small.extend(group.small);
    for column in small.chunks(ROWS) {
        let width = column
            .iter()
            .map(|c| small_width(ui, *c, level))
            .fold(0.0, f32::max);
        for (row, &command) in column.iter().enumerate() {
            slots.push(Slot {
                command,
                rect: Rect::from_min_size(egui::pos2(x, row as f32 * ROW), Vec2::new(width, ROW)),
                level: if level == Level::Full {
                    Level::Small
                } else {
                    level
                },
            });
        }
        x += width + 2.0;
    }
    (
        slots,
        (x - 2.0).max(text_width(ui, group.title.text(), 11.0)),
    )
}

/// The groups' levels for `room`: groups give up their large commands, and then their
/// labels, from the right.
fn levels(ui: &Ui, groups: &[Group], room: f32) -> Vec<Level> {
    let mut levels = vec![Level::Full; groups.len()];
    let width = |levels: &[Level]| -> f32 {
        groups
            .iter()
            .zip(levels)
            .map(|(g, l)| place(ui, g, *l).1 + GROUP_GAP)
            .sum()
    };
    for next in [Level::Small, Level::Glyphs] {
        for index in (0..groups.len()).rev() {
            if width(&levels) <= room {
                return levels;
            }
            // All small can be wider than large commands side by side; then it stays.
            let mut narrower = levels.clone();
            narrower[index] = next;
            if width(&narrower) < width(&levels) {
                levels = narrower;
            }
        }
    }
    levels
}

impl Studio {
    fn command_state(&self, command: Command) -> State {
        let on = |on: bool| State {
            enabled: true,
            on,
            why: String::new(),
        };
        let when = |enabled: bool| State {
            enabled,
            on: false,
            why: String::new(),
        };
        let unless = |refusal: Option<String>| State {
            enabled: refusal.is_none(),
            on: false,
            why: refusal.unwrap_or_default(),
        };
        let runtime = self.current_runtime();
        let buildable = || runtime.can_build() && self.task_or_active_program();
        let object = |kind: objects::Kind| {
            let caps = self.editor_capabilities(self.active_device);
            let supported = caps.object(kind.capability()) && caps.language("st");
            unless((!supported).then(|| tr("Ikke erklært støttet av målprofilen").to_owned()))
        };
        match command {
            Command::Build => when(buildable()),
            Command::BuildUpload => {
                if buildable() {
                    unless(runtime.deploy_refusal())
                } else {
                    when(false)
                }
            }
            Command::CheckSt => when(!self.semantic.busy && !self.device_semantic.busy),
            Command::LiveSt => on(self.auto_check.enabled),
            Command::AnalyseSymbols => {
                if self.device_semantic.busy {
                    unless(Some(tr("Analyse pågår …").to_owned()))
                } else {
                    unless(self.device_analysis_source().err())
                }
            }
            Command::Simulate if runtime.simulation.is_some() => on(true),
            Command::Simulate => unless(self.simulate_refusal().map(str::to_owned)),
            Command::Start => when(runtime.start_stop().0),
            Command::Stop => when(runtime.start_stop().1),
            Command::Connect => State {
                enabled: !runtime.busy(),
                on: runtime.connected(),
                why: String::new(),
            },
            Command::ComparePlc => unless(self.plc_compare_refusal().map(str::to_owned)),
            Command::NextMatch | Command::PreviousMatch => when(self.can_navigate_project_search()),
            Command::AddPou => object(objects::Kind::Program),
            Command::AddGvl | Command::AddPersistent => object(objects::Kind::Gvl),
            Command::AddDut => object(objects::Kind::Dut),
            Command::AddInterface => object(objects::Kind::Interface),
            Command::AddClass => object(objects::Kind::Class),
            Command::BlackBox => {
                when(self.active_device.is_some() && runtime.has_simulation_support())
            }
            Command::DeviceView => when(self.active_device.is_some()),
            Command::DeviceTools => when(self.instances.iter().any(|d| {
                Some(d.id) == self.active_device
                    && d.entry
                        .package
                        .tools_for(&d.entry.model.id)
                        .next()
                        .is_some()
            })),
            Command::ExportPackage | Command::OpenPackage => when(!self.project_package.busy()),
            Command::PaneTree => on(self.show_tree),
            Command::PaneMessages => on(self.show_messages),
            Command::Watch | Command::PaneWatch => on(self.show_watch),
            Command::PaneProperties => on(self.show_properties),
            Command::PaneEditorHelp => on(self.show_help),
            Command::PaneAssistant => on(self.assistant.open),
            Command::Beside | Command::Below => when(
                self.tabs.contains(&self.active)
                    && !self.beside.iter().any(|(t, _)| *t == self.active)
                    && self.tabs.len() > 1,
            ),
            Command::Diagram(tool) => self
                .ribbon
                .offers
                .iter()
                .find(|offer| offer.tool == tool)
                .map_or(when(false), |offer| State {
                    enabled: offer.enabled,
                    on: offer.on,
                    why: String::new(),
                }),
            _ => when(true),
        }
    }

    /// The ribbon tab and the editor of the active document, when it is a diagram or a screen.
    fn active_diagram(&self) -> Option<(RibbonTab, Id)> {
        let object = match self.active {
            Tab::Object(index) => self.objects.get(index)?,
            Tab::Visu(index) => {
                let visualization = self.visualization_list().get(index)?;
                return Some((RibbonTab::Visu, visu_designer::tools_id(&visualization.id)));
            }
            _ => return None,
        };
        let editor = object.ladder_editor_id();
        match object.language {
            objects::Language::Fbd => Some((RibbonTab::Fbd, editor)),
            objects::Language::Ld => Some((RibbonTab::Ladder, editor)),
            objects::Language::Sfc => Some((RibbonTab::Sfc, editor.with("sfc"))),
            _ => None,
        }
    }

    /// The diagram's tab comes with it and goes with it. It is chosen when the user stands
    /// where programs are written; one who is online or debugging keeps that tab.
    fn follow_diagram(&mut self, ctx: &egui::Context) {
        let active = self.active_diagram();
        self.ribbon.offers = active
            .map(|(_, editor)| diagram_tools::offered(ctx, editor))
            .unwrap_or_default();
        let context = active.map(|(tab, _)| tab);
        if context == self.ribbon.context {
            return;
        }
        self.ribbon.context = context;
        let tab = self.ribbon.tab;
        match context {
            Some(context)
                if tab.of_document() || matches!(tab, RibbonTab::Home | RibbonTab::Insert) =>
            {
                self.ribbon.tab = context;
            }
            None if tab.of_document() => {
                self.ribbon.tab = RibbonTab::Home;
                self.ribbon.peek = false;
            }
            _ => {}
        }
    }

    pub(super) fn run_command(&mut self, command: Command, ctx: &egui::Context) {
        use objects::{Kind, MenuChoice};
        if !self.command_state(command).enabled {
            return;
        }
        self.ribbon.peek = false;
        let device = self.active_device;
        match command {
            Command::New => self.pending_new = true,
            Command::Open => self.choose_project(),
            Command::Save => {
                self.save_project(false);
            }
            Command::SaveAs => {
                self.save_project(true);
            }
            Command::SaveAsTemplate => self.begin_save_as_template(),
            Command::Versions => self.project_git.open(self.project_path.as_deref()),
            Command::ProjectInfo => self.open(Tab::ProjectInfo),
            Command::ImportTemplate => self.begin_template_import(),
            Command::ImportPlcopen => self.choose_plcopen_import(),
            Command::ImportCodesys => self.choose_codesys_import(),
            Command::ImportElectrical => self.choose_electrical_import(),
            Command::DiagramPages => self.open_diagram_pages(),
            Command::ExportPackage => self.export_project_package(),
            Command::OpenPackage => self.open_project_package(),
            Command::Build => {
                self.build_active_program();
                self.message_tab = 1;
                self.show_messages = true;
            }
            Command::BuildUpload => self.build_and_deploy_active_program(),
            Command::CheckSt => {
                if self.device_analysis_source().is_ok() {
                    self.request_device_analysis(ctx);
                } else {
                    self.choose_analysis_entry();
                    let source = self.analysis_source();
                    self.semantic.request(source, ctx);
                }
                self.message_tab = 3;
                self.show_messages = true;
            }
            Command::LiveSt => self.auto_check.enabled = !self.auto_check.enabled,
            Command::StaticAnalysis => self.begin_static_analysis(),
            Command::AnalyseSymbols => self.request_device_analysis(ctx),
            Command::Simulate => {
                if self.current_runtime().simulation.is_some() {
                    self.current_runtime_mut().stop_simulation();
                } else {
                    self.simulate();
                }
            }
            Command::Start => self.current_runtime_mut().start(),
            Command::Stop => self.current_runtime_mut().stop(),
            Command::Connect => self.current_runtime_mut().quick_connect(),
            Command::RuntimeConnection => self.open(Tab::Connection),
            Command::Extensions => self.open(Tab::Runtimes),
            Command::ComparePlc => self.compare_with_plc(),
            Command::SearchProject => self.begin_project_search(),
            Command::NextMatch => self.navigate_project_search(false),
            Command::PreviousMatch => self.navigate_project_search(true),
            Command::CrossReference => self.cross_reference.open = true,
            Command::GoToSymbol => self.symbol_search.begin(),
            Command::SearchCommands => self.ribbon.search = Some(Search::default()),
            Command::Preferences => self.preferences.open(crate::preferences::Page::General),
            Command::Main => self.open(Tab::Main),
            Command::Tasks => self.open(Tab::Tasks),
            Command::Libraries => self.open(Tab::Libraries),
            Command::DeviceView => {
                if let Some(id) = device {
                    self.device_view.network.insert(id, true);
                    self.open(Tab::DeviceView);
                }
            }
            Command::IoConfiguration => self.open(Tab::Io),
            Command::DeviceDescriptions => self.open(Tab::Devices),
            Command::AddDevice => self.begin_add_device(),
            Command::AddPou => self.add_from_menu(device, MenuChoice::Object(Kind::Program)),
            Command::AddGvl => self.add_from_menu(device, MenuChoice::Object(Kind::Gvl)),
            Command::AddDut => self.add_from_menu(device, MenuChoice::Object(Kind::Dut)),
            Command::AddInterface => {
                self.add_from_menu(device, MenuChoice::Object(Kind::Interface))
            }
            Command::AddClass => self.add_from_menu(device, MenuChoice::Object(Kind::Class)),
            Command::AddPersistent => self.add_from_menu(device, MenuChoice::PersistentVariables),
            Command::AddVisualization => self.add_from_menu(device, MenuChoice::Visualization),
            Command::Alarms => self.add_from_menu(device, MenuChoice::AlarmConfiguration),
            Command::Recipes => self.add_from_menu(device, MenuChoice::RecipeManager),
            Command::DataSources => self.add_from_menu(device, MenuChoice::DataSources),
            Command::SymbolConfiguration => {
                self.add_from_menu(device, MenuChoice::SymbolConfiguration)
            }
            Command::Trace => self.add_from_menu(device, MenuChoice::Trace),
            Command::PlcExtension => self.add_from_menu(device, MenuChoice::PlcExtension),
            Command::Watch | Command::PaneWatch => self.show_watch = !self.show_watch,
            Command::Scope => self.open(Tab::Scope),
            Command::BlackBox => {
                if let Some(id) = device {
                    self.open_black_box(id);
                }
            }
            Command::Debugger => self.current_runtime_mut().debug.open = true,
            Command::TestManager => self.test_manager.open = true,
            Command::Profiler => self.profiler.open = true,
            Command::PaneTree => self.show_tree = !self.show_tree,
            Command::PaneMessages => self.show_messages = !self.show_messages,
            Command::PaneProperties => self.show_properties = !self.show_properties,
            Command::PaneEditorHelp => self.show_help = !self.show_help,
            Command::PaneAssistant => self.assistant.open = !self.assistant.open,
            Command::Beside => self.beside_request = Some((self.active, false)),
            Command::Below => self.beside_request = Some((self.active, true)),
            Command::HelpContents => self.help.show_contents(),
            Command::GettingStarted => self.help.open_page("GETTING_STARTED"),
            Command::Assistant => self.assistant.open = true,
            Command::Diagram(tool) => {
                if let Some((_, editor)) = self.active_diagram() {
                    diagram_tools::ask(ctx, editor, tool);
                }
            }
            // Their menu is what they do.
            Command::Recent
            | Command::Reports
            | Command::Layout
            | Command::Windows
            | Command::DeviceTools
            | Command::ProjectTools => {}
        }
    }

    fn command_menu(&mut self, command: Command, ui: &mut Ui) {
        match command {
            Command::Recent => self.recent_menu(ui),
            Command::ProjectTools => self.project_tool_menu(ui),
            Command::Reports => self.project_report_items(ui),
            Command::Layout => self.layout_menu(ui),
            Command::Windows => {
                for tab in self.tabs.clone() {
                    if ui
                        .selectable_label(self.active == tab, tab.label())
                        .clicked()
                    {
                        self.active = tab;
                        procerion_ui::menu::close(ui);
                    }
                }
            }
            Command::DeviceTools => {
                if let Some(device) = self
                    .instances
                    .iter()
                    .find(|d| Some(d.id) == self.active_device)
                {
                    if let Some(outcome) =
                        device_tools::buttons(ui, device, self.project_path.as_deref())
                    {
                        self.tool_message = Some(outcome);
                        procerion_ui::menu::close(ui);
                    }
                }
            }
            Command::Diagram(
                tool @ (Tool::ScreenSize | Tool::StartPage | Tool::VisuTarget | Tool::DecimalSign),
            ) => {
                let Tab::Visu(index) = self.active else {
                    return;
                };
                self.visu_settings_menu(ui, index, tool);
            }
            Command::Diagram(Tool::Shortcuts) => crate::fbd_ui::shortcuts(ui),
            Command::Diagram(Tool::LadderFile) => {
                let Tab::Object(index) = self.active else {
                    return;
                };
                if let Some(object) = self.objects.get(index) {
                    let caps = self.editor_capabilities(object.owner);
                    object.ladder_file_menu(ui, &caps);
                }
            }
            _ => {}
        }
    }

    /// The label as it is now: Simulate and Connect say what a click does.
    fn command_label(&self, command: Command) -> &'static str {
        let other = match command {
            Command::Simulate => self.current_runtime().simulation.is_some(),
            Command::Connect => self.current_runtime().connected(),
            _ => false,
        };
        command
            .other_label()
            .filter(|_| other)
            .unwrap_or_else(|| command.label())
    }

    fn command_tip(&self, command: Command, state: &State) -> String {
        let mut tip = self.command_label(command).to_owned();
        if !command.shortcut().is_empty() {
            tip = format!("{tip} · {}", command.shortcut());
        }
        for line in [command.hint(), state.why.as_str()] {
            if !line.is_empty() {
                tip = format!("{tip}\n{line}");
            }
        }
        if command == Command::LiveSt {
            if let Some((_, text)) = self.live_analysis_state() {
                tip = format!("{tip}\n{text}");
            }
        }
        tip
    }

    /// The tabs' row, and under it the chosen tab's commands.
    pub(super) fn ribbon_ui(&mut self, ui: &mut Ui) {
        self.follow_diagram(ui);
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F1)) {
            set_folded(ui, !folded(ui));
            self.ribbon.peek = false;
        }
        let row = egui::Panel::top("ribbon-tabs")
            .exact_size(TABS)
            .frame(
                egui::Frame::new()
                    .fill(theme::header())
                    .inner_margin(egui::Margin::symmetric(8, 2)),
            )
            .show(ui, |ui| self.ribbon_tabs(ui))
            .response
            .rect;
        let frame = egui::Frame::new()
            .fill(theme::toolbar())
            .inner_margin(egui::Margin::symmetric(8, 3));
        if !folded(ui) {
            egui::Panel::top("ribbon-body")
                .exact_size(BODY + 6.0)
                .frame(frame)
                .show(ui, |ui| self.ribbon_body(ui));
        } else if self.ribbon.peek {
            let area = egui::Area::new(Id::unique("ribbon-peek"))
                .order(egui::Order::Foreground)
                .fixed_pos(row.left_bottom())
                .show(ui, |ui| {
                    frame
                        .shadow(ui.style().visuals.popup_shadow)
                        .show(ui, |ui| {
                            ui.set_min_width(row.width() - 16.0);
                            ui.set_max_width(row.width() - 16.0);
                            self.ribbon_body(ui);
                        });
                });
            // A click in the work area puts it away; its menus lie over it in the same order.
            let outside = ui
                .input(|i| {
                    i.pointer
                        .primary_pressed()
                        .then(|| i.pointer.interact_pos())
                        .flatten()
                })
                .is_some_and(|at| {
                    !area.response.rect.contains(at)
                        && !row.contains(at)
                        && ui
                            .layer_id_at(at)
                            .is_none_or(|layer| layer.order < egui::Order::Foreground)
                });
            if outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.ribbon.peek = false;
            }
        }
    }

    fn ribbon_tabs(&mut self, ui: &mut Ui) {
        let folded = folded(ui.ctx());
        let mut run = None;
        egui::containers::menu::MenuBar::new().ui(ui, |ui| {
            let wide = ui.available_width() >= 1180.0;
            if wide {
                crate::branding::head(ui, 22.);
                ui.label(egui::RichText::new("Logic Studio").color(theme::muted()));
                ui.separator();
            }
            let file = egui::Button::new(egui::RichText::new(tr("Fil")).size(13.5))
                .frame(false)
                .min_size(Vec2::new(0.0, TABS - 4.0));
            procerion_ui::menu::from_button(ui, file, |ui| self.file_menu(ui));
            for tab in RibbonTab::shown(self.ribbon.context) {
                let shown = self.ribbon.tab == tab && (!folded || self.ribbon.peek);
                let response = ribbon_tab(ui, shown, tab.of_document(), tab.label());
                if response.double_clicked() {
                    set_folded(ui.ctx(), !folded);
                    self.ribbon.peek = false;
                } else if response.clicked() {
                    self.ribbon.peek = folded && !shown;
                }
                if response.clicked() {
                    self.ribbon.tab = tab;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (glyph, tip) = if folded {
                    ("disclosure-down", tr("Show the ribbon · Ctrl+F1"))
                } else {
                    ("collapse", tr("Fold the ribbon to its tabs · Ctrl+F1"))
                };
                if icons::tool(ui, true, glyph, tip).clicked() {
                    set_folded(ui.ctx(), !folded);
                    self.ribbon.peek = false;
                }
                if ui
                    .button(tr("Innstillinger"))
                    .on_hover_text(tr("Language, theme, editor, assistant, extensions and folders · Ctrl+,"))
                    .clicked()
                {
                    run = Some(Command::Preferences);
                }
                // Always at hand, whatever tab is shown. Right to left: Build comes first.
                for command in [
                    Command::SearchCommands,
                    Command::Connect,
                    Command::Stop,
                    Command::Start,
                    Command::Simulate,
                    Command::BuildUpload,
                    Command::Build,
                ] {
                    if self.quick_command(ui, command) {
                        run = Some(command);
                    }
                }
                // The status bar shows the connection too, so it stands here only with room.
                let extra = self.current_runtime().simulation.is_some();
                if ui.available_width() >= if extra { 520.0 } else { 290.0 } {
                    ui.separator();
                    self.current_runtime().status_badge(ui);
                }
            });
        });
        if let Some(command) = run {
            self.run_command(command, ui.ctx());
        }
    }

    /// A command as a glyph in the tabs' row.
    fn quick_command(&self, ui: &mut Ui, command: Command) -> bool {
        let state = self.command_state(command);
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
        self.paint_command(ui, rect, &response, command, &state, Level::Glyphs);
        response
            .on_hover_text(self.command_tip(command, &state))
            .clicked()
            && state.enabled
    }

    fn paint_command(
        &self,
        ui: &Ui,
        rect: Rect,
        response: &egui::Response,
        command: Command,
        state: &State,
        level: Level,
    ) {
        let label = self.command_label(command);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, state.enabled, label)
        });
        let mut painter = ui.painter().clone();
        if !state.enabled {
            painter.multiply_opacity(0.4);
        }
        if state.on {
            painter.rect_filled(rect, 3.0, theme::selection());
        }
        if state.enabled && (response.hovered() || response.has_focus()) {
            painter.rect_filled(
                rect,
                3.0,
                theme::accent().gamma_multiply(if response.is_pointer_button_down_on() {
                    0.3
                } else {
                    0.15
                }),
            );
        }
        let color = command.color();
        let text = theme::text();
        let font = FontId::proportional(LABEL);
        let arrow = |at: egui::Pos2| {
            let stroke = egui::Stroke::new(1.3_f32, theme::muted());
            painter.line_segment(
                [at + Vec2::new(-3.0, -1.5), at + Vec2::new(0.0, 1.5)],
                stroke,
            );
            painter.line_segment(
                [at + Vec2::new(0.0, 1.5), at + Vec2::new(3.0, -1.5)],
                stroke,
            );
        };
        let glyph = if level == Level::Full {
            let glyph = Rect::from_center_size(
                egui::pos2(rect.center().x, rect.top() + 17.0),
                Vec2::splat(20.0),
            );
            let lines = two_lines(ui, label).0;
            for (row, line) in lines.lines().enumerate() {
                let top = rect.top() + 33.0 + row as f32 * 14.0;
                painter.text(
                    egui::pos2(rect.center().x, top),
                    Align2::CENTER_TOP,
                    line,
                    font.clone(),
                    text,
                );
            }
            if command.is_menu() {
                arrow(egui::pos2(rect.right() - 7.0, rect.top() + 17.0));
            }
            glyph
        } else {
            let glyph = Rect::from_center_size(
                egui::pos2(rect.left() + 13.0, rect.center().y),
                Vec2::splat(14.0),
            );
            if level == Level::Small {
                painter.text(
                    egui::pos2(rect.left() + 25.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    font,
                    text,
                );
            }
            if command.is_menu() {
                arrow(egui::pos2(rect.right() - 7.0, rect.center().y));
            }
            glyph
        };
        command.art().paint(&painter, glyph, color);
        if command == Command::LiveSt {
            if let Some((color, _)) = self.live_analysis_state() {
                painter.circle_filled(glyph.right_bottom(), 3.0, color);
            }
        }
    }

    fn ribbon_body(&mut self, ui: &mut Ui) {
        let tab = self.ribbon.tab;
        let groups = tab.groups();
        let room = ui.available_width();
        let levels = levels(ui, groups, room);
        let placed: Vec<_> = groups
            .iter()
            .zip(levels)
            .map(|(g, l)| place(ui, g, l))
            .collect();
        let total: f32 = placed.iter().map(|(_, width)| width + GROUP_GAP).sum();
        let mut run = None;
        // A window too narrow even for the glyphs scrolls sideways with the wheel.
        egui::ScrollArea::horizontal()
            .id_salt(("ribbon", tab as usize))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                let (area, _) =
                    ui.allocate_exact_size(Vec2::new(total.max(room), BODY), Sense::hover());
                let mut x = area.left();
                for (index, (group, (slots, width))) in groups.iter().zip(&placed).enumerate() {
                    for slot in slots {
                        let rect = slot.rect.translate(Vec2::new(x, area.top()));
                        let state = self.command_state(slot.command);
                        let id = ui.scope_id().with((index, slot.command));
                        if slot.command.is_menu() && state.enabled {
                            let mut child =
                                ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
                            let button = egui::Button::new("").frame(false).min_size(rect.size());
                            let response =
                                procerion_ui::menu::from_button(&mut child, button, |ui| {
                                    self.command_menu(slot.command, ui)
                                })
                                .response;
                            self.paint_command(
                                ui,
                                rect,
                                &response,
                                slot.command,
                                &state,
                                slot.level,
                            );
                            response.on_hover_text(self.command_tip(slot.command, &state));
                        } else {
                            let response = ui.interact(rect, id, Sense::click());
                            self.paint_command(
                                ui,
                                rect,
                                &response,
                                slot.command,
                                &state,
                                slot.level,
                            );
                            if response
                                .on_hover_text(self.command_tip(slot.command, &state))
                                .clicked()
                                && state.enabled
                            {
                                run = Some(slot.command);
                            }
                        }
                    }
                    ui.painter().text(
                        egui::pos2(x + width / 2.0, area.bottom() - 1.0),
                        Align2::CENTER_BOTTOM,
                        group.title.text(),
                        FontId::proportional(11.0),
                        theme::muted(),
                    );
                    x += width + GROUP_GAP;
                    if index + 1 < groups.len() {
                        ui.painter().vline(
                            x - GROUP_GAP / 2.0,
                            (area.top() + 3.0)..=(area.bottom() - 3.0),
                            egui::Stroke::new(1.0_f32, theme::border()),
                        );
                    }
                }
            });
        if let Some(command) = run {
            self.run_command(command, ui.ctx());
        }
    }

    /// Ctrl+Shift+P: a list of every command, filtered by words. Runs after the documents, so
    /// the ST editor's own command list keeps the keys while it has the focus.
    pub(super) fn command_search_window(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| {
            i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::P,
            )
        }) {
            self.ribbon.search = Some(Search::default());
        }
        let Some(mut search) = self.ribbon.search.take() else {
            return;
        };
        let (up, down, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
            )
        });
        let mut run = None;
        let modal = egui::Modal::new(Id::unique("command-search")).show(ctx, |ui| {
            ui.set_width(520.0);
            let field = ui.add(
                crate::theme::field(&mut search.text)
                    .hint_text(crate::theme::hint(tr("Find a command")))
                    .desired_width(f32::INFINITY),
            );
            field.request_focus();
            if field.changed() {
                search.selected = 0;
            }
            let found = matching(&search.text, self.ribbon.context);
            search.selected = search.selected.min(found.len().saturating_sub(1));
            if down && search.selected + 1 < found.len() {
                search.selected += 1;
            }
            if up {
                search.selected = search.selected.saturating_sub(1);
            }
            ui.separator();
            if found.is_empty() {
                ui.weak(tr("No command matches."));
            }
            egui::ScrollArea::vertical()
                .max_height(380.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (index, (command, place)) in found.iter().enumerate() {
                        let state = self.command_state(*command);
                        let (rect, response) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 26.0),
                            Sense::click(),
                        );
                        let shown = State {
                            on: index == search.selected,
                            ..state
                        };
                        self.paint_command(ui, rect, &response, *command, &shown, Level::Small);
                        let right = if command.shortcut().is_empty() {
                            place.clone()
                        } else {
                            format!("{place}   {}", command.shortcut())
                        };
                        ui.painter().text(
                            egui::pos2(rect.right() - 16.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            right,
                            FontId::proportional(11.0),
                            theme::muted(),
                        );
                        if index == search.selected && (up || down) {
                            response.scroll_to_me(None);
                        }
                        let response = response.on_hover_text(self.command_tip(*command, &shown));
                        if shown.enabled
                            && (response.clicked() || (enter && index == search.selected))
                        {
                            run = Some(*command);
                        }
                    }
                });
        });
        match run {
            // A command with a menu shows its tab, where the menu is.
            Some(command) if command.is_menu() => {
                if let Some(tab) = home_of(command, self.ribbon.context) {
                    self.ribbon.tab = tab;
                    self.ribbon.peek = folded(ctx);
                }
            }
            Some(command) => self.run_command(command, ctx),
            None if modal.should_close() => {}
            None => self.ribbon.search = Some(search),
        }
    }
}

/// The first tab that has the command.
fn home_of(command: Command, context: Option<RibbonTab>) -> Option<RibbonTab> {
    RibbonTab::shown(context).find(|tab| {
        tab.groups()
            .iter()
            .any(|g| g.commands().any(|c| c == command))
    })
}

/// The commands whose name, tab or description has every word of `text`, those with the words
/// in the name first; with the tab and group they stand in.
fn matching(text: &str, context: Option<RibbonTab>) -> Vec<(Command, String)> {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    let mut found: Vec<(bool, Command, String)> = Vec::new();
    for command in Command::all(context) {
        let Some(tab) = home_of(command, context) else {
            continue;
        };
        let name = command.label().to_lowercase();
        let all = format!(
            "{name} {} {}",
            tab.label().to_lowercase(),
            command.hint().to_lowercase()
        );
        if words.iter().all(|w| all.contains(w.as_str())) {
            found.push((
                !words.iter().all(|w| name.contains(w.as_str())),
                command,
                tab.label().to_owned(),
            ));
        }
    }
    found.sort_by_key(|(elsewhere, _, _)| *elsewhere);
    found
        .into_iter()
        .map(|(_, command, place)| (command, place))
        .collect()
}

/// `accent`: the tab of the active document stands out from those that are always there.
fn ribbon_tab(ui: &mut Ui, selected: bool, accent: bool, label: &str) -> egui::Response {
    let width = text_width(ui, label, 13.5) + 18.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, TABS - 4.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, label)
    });
    if selected {
        ui.painter().rect_filled(rect, 3.0, theme::toolbar());
        ui.painter().hline(
            rect.shrink2(Vec2::new(8.0, 0.0)).x_range(),
            rect.bottom() - 1.0,
            egui::Stroke::new(2.0_f32, theme::accent()),
        );
    } else if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(rect, 3.0, theme::accent().gamma_multiply(0.15));
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.5),
        if accent {
            theme::accent()
        } else if selected {
            theme::text()
        } else {
            theme::muted()
        },
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Vec2 = Vec2::new(1280.0, 800.0);

    fn studio() -> Studio {
        let mut studio = crate::template_brewing::studio();
        let device = studio.instances.first().map(|d| d.id);
        studio.select_device(device);
        studio
    }

    fn frame(
        ctx: &egui::Context,
        studio: &mut Studio,
        size: Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            events: procerion_ui::preview::held(modifiers, events),
            ..Default::default()
        };
        procerion_ui::preview::run(ctx, input, |ctx| {
            studio.ribbon_ui(ctx);
            egui::CentralPanel::default().show(ctx, |_| {});
            studio.command_search_window(ctx);
        })
    }

    fn texts(output: &egui::FullOutput) -> Vec<(String, Rect)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                // An empty text has no place.
                egui::Shape::Text(t) if t.galley.text().is_empty() => {}
                egui::Shape::Text(t) => {
                    out.push((t.galley.text().to_owned(), t.visual_bounding_rect()))
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        output.shapes.iter().for_each(|s| walk(&s.shape, &mut out));
        out
    }

    fn at(output: &egui::FullOutput, text: &str) -> egui::Pos2 {
        let all = texts(output);
        all.iter()
            .find(|(t, _)| t == text)
            .unwrap_or_else(|| {
                panic!(
                    "no «{text}» in {:?}",
                    all.iter().map(|(t, _)| t).collect::<Vec<_>>()
                )
            })
            .1
            .center()
    }

    fn click(ctx: &egui::Context, studio: &mut Studio, pos: egui::Pos2) -> egui::FullOutput {
        frame(ctx, studio, WINDOW, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                ctx,
                studio,
                WINDOW,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
            );
        }
        frame(ctx, studio, WINDOW, vec![])
    }

    fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn a_tab_shows_its_groups_and_a_command_runs() {
        let ctx = egui::Context::default();
        let mut studio = studio();
        let output = frame(&ctx, &mut studio, WINDOW, vec![]);
        at(&output, "upload");
        let output = click(&ctx, &mut studio, at(&output, "Debug"));
        assert_eq!(studio.ribbon.tab, RibbonTab::Debug);
        at(&output, "Recording");
        click(&ctx, &mut studio, at(&output, "Scope"));
        assert_eq!(studio.active, Tab::Scope);
        // A command that cannot run now does nothing.
        assert!(!studio.command_state(Command::Stop).enabled);
        studio.run_command(Command::Stop, &ctx);
    }

    #[test]
    fn folded_the_ribbon_shows_a_tab_until_a_command_is_used_or_the_work_area_clicked() {
        let ctx = egui::Context::default();
        let mut studio = studio();
        frame(
            &ctx,
            &mut studio,
            WINDOW,
            vec![key(egui::Key::F1, egui::Modifiers::COMMAND)],
        );
        assert!(folded(&ctx));
        let output = frame(&ctx, &mut studio, WINDOW, vec![]);
        assert!(!texts(&output).iter().any(|(t, _)| t == "Hardware"));
        let insert = at(&output, "Insert");
        let output = click(&ctx, &mut studio, insert);
        at(&output, "Hardware");
        let output = click(&ctx, &mut studio, egui::pos2(600.0, 600.0));
        assert!(!texts(&output).iter().any(|(t, _)| t == "Hardware"));
        let output = click(&ctx, &mut studio, insert);
        click(&ctx, &mut studio, at(&output, "Device descriptions"));
        assert_eq!(studio.active, Tab::Devices);
        assert!(!studio.ribbon.peek);
    }

    #[test]
    fn every_command_is_found_by_its_name_and_enter_runs_the_first() {
        for context in [
            None,
            Some(RibbonTab::Fbd),
            Some(RibbonTab::Ladder),
            Some(RibbonTab::Sfc),
            Some(RibbonTab::Visu),
        ] {
            for command in Command::all(context) {
                assert!(
                    matching(command.label(), context)
                        .iter()
                        .any(|(c, _)| *c == command),
                    "{command:?}"
                );
            }
        }
        let ctx = egui::Context::default();
        let mut studio = studio();
        let keys = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        frame(&ctx, &mut studio, WINDOW, vec![key(egui::Key::P, keys)]);
        frame(
            &ctx,
            &mut studio,
            WINDOW,
            vec![egui::Event::Text("test man".into())],
        );
        frame(
            &ctx,
            &mut studio,
            WINDOW,
            vec![key(egui::Key::Enter, Default::default())],
        );
        assert!(studio.test_manager.open);
        assert!(studio.ribbon.search.is_none());
    }

    /// The window with the documents, for the tools of an open diagram.
    fn whole(
        ctx: &egui::Context,
        studio: &mut Studio,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, WINDOW)),
            events,
            ..Default::default()
        };
        procerion_ui::preview::run(ctx, input, |ctx| {
            studio.ribbon_ui(ctx);
            studio.dock(ctx, None);
        })
    }

    fn click_whole(ctx: &egui::Context, studio: &mut Studio, pos: egui::Pos2) {
        whole(ctx, studio, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let button = egui::PointerButton::Primary;
            let modifiers = Default::default();
            whole(
                ctx,
                studio,
                vec![egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }],
            );
        }
        whole(ctx, studio, vec![]);
        whole(ctx, studio, vec![]);
    }

    /// The brewery with a program in each graphical language, and their tabs in the ribbon.
    fn with_diagrams() -> (Studio, Vec<(RibbonTab, Tab)>) {
        let mut studio = studio();
        let owner = studio.active_device;
        let mut add = |name: &str, language| {
            studio.objects.push(objects::Object::new(
                owner,
                name.into(),
                objects::Kind::Program,
                language,
                "",
            ));
            studio.objects.len() - 1
        };
        let documents = vec![
            (
                RibbonTab::Fbd,
                Tab::Object(add("Blocks", objects::Language::Fbd)),
            ),
            (
                RibbonTab::Ladder,
                Tab::Object(add("Rungs", objects::Language::Ld)),
            ),
            (
                RibbonTab::Sfc,
                Tab::Object(add("Chart", objects::Language::Sfc)),
            ),
            (RibbonTab::Visu, Tab::Visu(0)),
        ];
        (studio, documents)
    }

    #[test]
    fn an_open_diagram_has_its_tools_in_a_tab_that_goes_with_it() {
        let ctx = egui::Context::default();
        let (mut studio, documents) = with_diagrams();
        let (Tab::Object(fbd), Tab::Object(ladder)) = (documents[0].1, documents[1].1) else {
            panic!("objects");
        };
        whole(&ctx, &mut studio, vec![]);
        assert_eq!(studio.ribbon.tab, RibbonTab::Home);
        studio.open(Tab::Object(fbd));
        for _ in 0..4 {
            whole(&ctx, &mut studio, vec![]);
        }
        assert_eq!(studio.ribbon.tab, RibbonTab::Fbd);
        let networks = studio.objects[fbd].fbd.document.networks.len();
        let output = whole(&ctx, &mut studio, vec![]);
        click_whole(&ctx, &mut studio, at(&output, "network"));
        assert_eq!(
            studio.objects[fbd].fbd.document.networks.len(),
            networks + 1
        );
        // Undo is offered now, and takes it back.
        assert!(studio.command_state(Command::Diagram(Tool::Undo)).enabled);
        studio.run_command(Command::Diagram(Tool::Undo), &ctx);
        whole(&ctx, &mut studio, vec![]);
        assert_eq!(studio.objects[fbd].fbd.document.networks.len(), networks);

        studio.open(Tab::Object(ladder));
        for _ in 0..4 {
            whole(&ctx, &mut studio, vec![]);
        }
        assert_eq!(studio.ribbon.tab, RibbonTab::Ladder);
        let contacts = studio.objects[ladder].ladder.rungs[0].branches[0].len();
        studio.run_command(Command::Diagram(Tool::ContactNc), &ctx);
        whole(&ctx, &mut studio, vec![]);
        whole(&ctx, &mut studio, vec![]);
        let branch = &studio.objects[ladder].ladder.rungs[0].branches[0];
        assert_eq!(branch.len(), contacts + 1);
        assert!(branch[contacts].normally_closed);

        // Back in the main program the tab is gone; online, a diagram does not take the tab.
        studio.open(Tab::Main);
        whole(&ctx, &mut studio, vec![]);
        whole(&ctx, &mut studio, vec![]);
        assert_eq!(
            (studio.ribbon.tab, studio.ribbon.context),
            (RibbonTab::Home, None)
        );
        assert!(!studio.command_state(Command::Diagram(Tool::Undo)).enabled);
        studio.ribbon.tab = RibbonTab::Online;
        studio.open(Tab::Object(fbd));
        whole(&ctx, &mut studio, vec![]);
        whole(&ctx, &mut studio, vec![]);
        assert_eq!(studio.ribbon.tab, RibbonTab::Online);
        assert_eq!(studio.ribbon.context, Some(RibbonTab::Fbd));
    }

    #[test]
    fn a_chart_and_a_screen_are_edited_from_the_ribbon() {
        let ctx = egui::Context::default();
        let (mut studio, documents) = with_diagrams();
        let ask = |studio: &mut Studio, tool| {
            assert!(
                studio.command_state(Command::Diagram(tool)).enabled,
                "{tool:?}"
            );
            studio.run_command(Command::Diagram(tool), &ctx);
            for _ in 0..3 {
                whole(&ctx, studio, vec![]);
            }
        };
        let Tab::Object(chart) = documents[2].1 else {
            panic!("object");
        };
        studio.open(documents[2].1);
        for _ in 0..4 {
            whole(&ctx, &mut studio, vec![]);
        }
        assert_eq!(studio.ribbon.tab, RibbonTab::Sfc);
        let steps = studio.objects[chart].sfc.steps.len();
        ask(&mut studio, Tool::AddStep);
        ask(&mut studio, Tool::AddAction);
        let added = studio.objects[chart].sfc.steps.last().unwrap();
        assert_eq!(studio.objects[chart].sfc.steps.len(), steps + 1);
        assert_eq!(added.actions.len(), 1);
        ask(&mut studio, Tool::Delete);
        assert_eq!(studio.objects[chart].sfc.steps.len(), steps);

        studio.open(documents[3].1);
        for _ in 0..4 {
            whole(&ctx, &mut studio, vec![]);
        }
        assert_eq!(studio.ribbon.tab, RibbonTab::Visu);
        let widgets = |studio: &Studio| studio.visualization_list()[0].design.widgets.len();
        let before = widgets(&studio);
        ask(&mut studio, Tool::Component(Kind::Gauge));
        assert_eq!(widgets(&studio), before + 1);
        ask(&mut studio, Tool::Undo);
        assert_eq!(widgets(&studio), before);
        // In the preview the design is not edited.
        ask(&mut studio, Tool::PreviewHmi);
        assert!(studio.command_state(Command::Diagram(Tool::PreviewHmi)).on);
        assert!(
            !studio
                .command_state(Command::Diagram(Tool::Component(Kind::Gauge)))
                .enabled
        );
        assert!(!studio.command_state(Command::Diagram(Tool::Delete)).enabled);
    }

    /// Every tool in the tabs is one the editor offers, so none is dead.
    #[test]
    fn every_tool_in_the_ribbon_is_offered_by_its_editor() {
        let ctx = egui::Context::default();
        let (mut studio, documents) = with_diagrams();
        for (tab, document) in documents {
            studio.open(document);
            for _ in 0..4 {
                whole(&ctx, &mut studio, vec![]);
            }
            let shown: Vec<Tool> = tab
                .groups()
                .iter()
                .flat_map(Group::commands)
                .filter_map(|c| match c {
                    Command::Diagram(tool) => Some(tool),
                    _ => None,
                })
                .collect();
            let offered: Vec<Tool> = studio.ribbon.offers.iter().map(|o| o.tool).collect();
            for tool in &shown {
                assert!(offered.contains(tool), "{tab:?}: {tool:?} is not offered");
            }
            for tool in &offered {
                assert!(shown.contains(tool), "{tab:?}: {tool:?} has no command");
            }
        }
    }

    /// In every tab the groups fit a 960 pixel window, and nothing overlaps in the tabs' row.
    fn check_fit(language: &str) {
        let ctx = egui::Context::default();
        let (mut studio, documents) = with_diagrams();
        for size in [
            Vec2::new(960.0, 640.0),
            Vec2::new(1280.0, 800.0),
            Vec2::new(1920.0, 1000.0),
        ] {
            for tab in RibbonTab::ALL
                .into_iter()
                .chain(documents.iter().map(|(tab, _)| *tab))
            {
                studio.active = document_of(tab, &documents);
                studio.ribbon.context = studio.active_diagram().map(|(tab, _)| tab);
                studio.ribbon.tab = tab;
                frame(&ctx, &mut studio, size, vec![]);
                let output = frame(&ctx, &mut studio, size, vec![]);
                let texts = texts(&output);
                for (text, rect) in texts.iter().filter(|(t, _)| !t.trim().is_empty()) {
                    assert!(
                        rect.right() <= size.x,
                        "{language} {tab:?} {}: {text}",
                        size.x
                    );
                }
                let row: Vec<_> = texts
                    .iter()
                    .filter(|(t, r)| !t.trim().is_empty() && r.center().y < TABS)
                    .collect();
                for (i, (a, first)) in row.iter().enumerate() {
                    for (b, second) in &row[i + 1..] {
                        assert!(
                            !first.shrink(1.0).intersects(second.shrink(1.0)),
                            "{language} {}: {a} over {b}",
                            size.x
                        );
                    }
                }
            }
        }
    }

    /// «Disconnect» ran over the group's edge: its place was measured for «Connect».
    #[test]
    fn a_command_keeps_its_place_while_connected() {
        let ctx = egui::Context::default();
        let mut studio = studio();
        for tab in RibbonTab::ALL {
            studio.ribbon.tab = tab;
            let before = texts(&frame(&ctx, &mut studio, WINDOW, vec![]));
            studio.current_runtime_mut().show_cards_for_test(
                plc_runtime_client::Snapshot::new(
                    "procerion-runtime 0.95.0",
                    plc_runtime_client::RunState::Running,
                    Default::default(),
                ),
                serde_json::json!({}),
                serde_json::json!({}),
            );
            assert!(studio.current_runtime().connected());
            let output = frame(&ctx, &mut studio, WINDOW, vec![]);
            let after = texts(&output);
            for (text, rect) in after.iter().filter(|(_, r)| r.center().y > TABS) {
                for (other, second) in &after {
                    assert!(
                        rect == second || !rect.shrink(1.0).intersects(second.shrink(1.0)),
                        "{tab:?}: {text} over {other}"
                    );
                }
                // A word may stand under two commands; one that is there once must not move.
                let was: Vec<_> = before
                    .iter()
                    .filter(|(t, r)| t == text && r.center().y > TABS)
                    .collect();
                if let [(_, was)] = was[..] {
                    assert!(
                        (was.left() - rect.left()).abs() < 1.0,
                        "{tab:?}: {text} moved"
                    );
                }
            }
            studio = self::studio();
        }
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for group in RibbonTab::ALL.iter().flat_map(|tab| tab.groups()) {
                    for level in [Level::Full, Level::Small] {
                        for slot in place(ui, group, level).0 {
                            for label in slot.command.labels() {
                                let width = match slot.level {
                                    Level::Full => two_lines(ui, label).1,
                                    _ => 25.0 + text_width(ui, label, LABEL),
                                };
                                assert!(width < slot.rect.width(), "{label}");
                            }
                        }
                    }
                }
            });
        });
    }

    fn document_of(tab: RibbonTab, documents: &[(RibbonTab, Tab)]) -> Tab {
        documents
            .iter()
            .find(|(shown, _)| *shown == tab)
            .map_or(Tab::Main, |(_, document)| *document)
    }

    #[test]
    fn the_ribbon_fits_a_narrow_window() {
        check_fit("en");
    }

    /// `PROCERION_UI_PREVIEW=folder`: the ribbon's tabs over the work area.
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_previews_of_the_ribbon() {
        let folder = crate::ui_preview::folder().expect("PROCERION_UI_PREVIEW");
        for language in crate::ui_preview::languages() {
            assert!(procerion_i18n::set_code(&language));
            check_fit(&language);
            for (theme, theme_name) in [(theme::Theme::Dark, "dark"), (theme::Theme::Red, "light")]
            {
                for size in [Vec2::new(1400.0, 800.0), Vec2::new(960.0, 640.0)] {
                    for tab in RibbonTab::ALL.into_iter().chain([
                        RibbonTab::Fbd,
                        RibbonTab::Ladder,
                        RibbonTab::Sfc,
                        RibbonTab::Visu,
                    ]) {
                        let ctx = egui::Context::default();
                        theme::set_for_test(&ctx, theme);
                        let (mut studio, documents) = with_diagrams();
                        studio.open(document_of(tab, &documents));
                        studio.ribbon.tab = tab;
                        studio.layouts.set_width(size.x);
                        let svg = crate::ui_preview::render(&ctx, size, |ctx| {
                            studio.ribbon_ui(ctx);
                            studio.status_bar(ctx);
                            studio.dock(ctx, None);
                        });
                        std::fs::write(
                            folder.join(format!(
                                "ribbon-{tab:?}-{language}-{theme_name}-{}.svg",
                                size.x
                            )),
                            svg,
                        )
                        .unwrap();
                    }
                }
            }
        }
        procerion_i18n::set_code("en");
    }
}
