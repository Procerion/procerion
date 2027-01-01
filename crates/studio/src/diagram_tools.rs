//! The tools of the FBD, Ladder and SFC editors (Studio 0.999.344–345) and of Visu Designer in
//! the ribbon. An editor offers
//! its tools each time it is drawn: which can be used now, and which are on. The ribbon shows
//! what the active document offered last and asks for one; the editor takes it the next time
//! it is drawn, so the diagram, its undo history and its rules stay in one place.
use crate::i18n::tr;
use eframe::egui::{Context, Id};
use plc_studio::visu_design::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    // Both editors.
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    AddNetwork,
    DuplicateNetwork,
    CollapseAll,
    ExpandAll,
    Find,
    // FBD.
    Input,
    Output,
    And,
    Or,
    Not,
    Ton,
    References,
    MissingInputs,
    Fit,
    Reveal,
    Snap,
    SnapSelected,
    Feedback,
    Preview,
    SaveDiagram,
    OpenDiagram,
    /// A menu: the keyboard shortcuts of the FBD editor.
    Shortcuts,
    // Ladder.
    PasteBefore,
    InsertBefore,
    ContactNo,
    ContactNc,
    ParallelBranch,
    Comparison,
    LadderTimer,
    LadderCounter,
    LadderBlock,
    NetworkBefore,
    NetworkAfter,
    CopyNetwork,
    PasteNetwork,
    CopyBranch,
    PasteBranch,
    DuplicateBranch,
    BranchUp,
    BranchDown,
    RemoveBranch,
    GeneratedSt,
    Declarations,
    Toolbox,
    /// A menu: export, import and examples.
    LadderFile,
    // SFC.
    AddStep,
    AddTransition,
    AddAction,
    MoveUp,
    MoveDown,
    AutoLayout,
    OpenMacro,
    LeaveMacro,
    DiagramView,
    ColumnView,
    // Visu Designer.
    Component(Kind),
    ToBack,
    ToFront,
    SavePreset,
    AddButton,
    ButtonEarlier,
    ButtonLater,
    DetachButton,
    SelectRail,
    /// A menu, as the next three.
    ScreenSize,
    StartPage,
    VisuTarget,
    DecimalSign,
    OperatorLogin,
    MarginGuides,
    Layers,
    PreviewHmi,
    LiveData,
    ImportDesign,
    ExportDesign,
    ExportWeb,
    ImportPalette,
    ExportPalette,
}

impl Tool {
    pub fn is_menu(self) -> bool {
        matches!(
            self,
            Self::Shortcuts
                | Self::LadderFile
                | Self::ScreenSize
                | Self::StartPage
                | Self::VisuTarget
                | Self::DecimalSign
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Undo => tr("Undo"),
            Self::Redo => tr("Redo"),
            Self::Cut => tr("Cut"),
            Self::Copy => tr("Copy"),
            Self::Paste => tr("Paste"),
            Self::Duplicate => tr("Duplicate"),
            Self::Delete => tr("Slett"),
            Self::AddNetwork => tr("New network"),
            Self::DuplicateNetwork => tr("Duplicate network"),
            Self::CollapseAll => tr("Fold all"),
            Self::ExpandAll => tr("Unfold all"),
            Self::Find => tr("Find in diagram"),
            Self::Input => tr("Inngang"),
            Self::Output => tr("Utgang"),
            Self::And => "AND",
            Self::Or => "OR",
            Self::Not => "NOT",
            Self::Ton => "TON",
            Self::References => tr("Use of variables"),
            Self::MissingInputs => tr("Unconnected inputs"),
            Self::Fit => tr("Fit network"),
            Self::Reveal => tr("Vis valgt blokk"),
            Self::Snap => tr("Fest til rutenett"),
            Self::SnapSelected => tr("Fest valgt blokk"),
            Self::Feedback => tr("Feedback loop"),
            Self::Preview => tr("Preview BOOL logic"),
            Self::SaveDiagram => tr("Lagre diagram …"),
            Self::OpenDiagram => tr("Åpne diagram …"),
            Self::Shortcuts => tr("Keyboard shortcuts"),
            Self::PasteBefore => tr("Paste before"),
            Self::InsertBefore => tr("Insert before selected"),
            Self::ContactNo => tr("NO contact"),
            Self::ContactNc => tr("NC contact"),
            Self::ParallelBranch => tr("Parallel branch"),
            Self::Comparison => tr("Comparison"),
            Self::LadderTimer => tr("Tidtaker"),
            Self::LadderCounter => tr("Teller"),
            Self::LadderBlock => tr("Function block"),
            Self::NetworkBefore => tr("Network before"),
            Self::NetworkAfter => tr("Network after"),
            Self::CopyNetwork => tr("Copy network"),
            Self::PasteNetwork => tr("Paste network"),
            Self::CopyBranch => tr("Copy branch"),
            Self::PasteBranch => tr("Paste branch"),
            Self::DuplicateBranch => tr("Duplicate branch"),
            Self::BranchUp => tr("Move branch up"),
            Self::BranchDown => tr("Move branch down"),
            Self::RemoveBranch => tr("Remove branch"),
            Self::GeneratedSt => tr("Generated ST"),
            Self::Declarations => tr("Declarations"),
            Self::Toolbox => tr("Toolbox"),
            Self::LadderFile => tr("File / examples"),
            Self::AddStep => tr("New step"),
            Self::AddTransition => tr("New transition"),
            Self::AddAction => tr("New action"),
            Self::MoveUp => tr("Flytt opp"),
            Self::MoveDown => tr("Flytt ned"),
            Self::AutoLayout => tr("Auto layout"),
            Self::OpenMacro => tr("Open macro step"),
            Self::LeaveMacro => tr("Leave macro step"),
            Self::DiagramView => tr("Diagram"),
            Self::ColumnView => tr("Column"),
            // "Trend" is also the name of something else in the catalogue.
            Self::Component(Kind::Trend) => "Trend",
            Self::Component(kind) => tr(kind.label()),
            Self::ToBack => tr("Send to back"),
            Self::ToFront => tr("Bring to front"),
            Self::SavePreset => tr("Save to palette"),
            Self::AddButton => tr("Add button"),
            Self::ButtonEarlier => tr("Move button earlier"),
            Self::ButtonLater => tr("Move button later"),
            Self::DetachButton => tr("Move button to canvas"),
            Self::SelectRail => tr("Select Button Rail"),
            Self::ScreenSize => tr("Screen size"),
            Self::StartPage => tr("Start page"),
            Self::VisuTarget => tr("Web or native"),
            Self::DecimalSign => tr("Decimal sign"),
            Self::OperatorLogin => tr("Operator login"),
            Self::MarginGuides => tr("Margin guides"),
            Self::Layers => tr("Layers"),
            Self::PreviewHmi => tr("Preview"),
            Self::LiveData => tr("Live data"),
            Self::ImportDesign => tr("Import design…"),
            Self::ExportDesign => tr("Export design JSON…"),
            Self::ExportWeb => tr("Export Web preview…"),
            Self::ImportPalette => tr("Import palette…"),
            Self::ExportPalette => tr("Export palette…"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Cut | Self::Copy | Self::Duplicate | Self::Delete => {
                tr("Works on what is selected in the diagram.")
            }
            Self::Paste => tr("Ladder pastes after the selected contact, FBD into the active network."),
            Self::Input | Self::Output | Self::And | Self::Or | Self::Not | Self::Ton => {
                tr("Klikk i et network for å plassere blokken. Esc avbryter.")
            }
            Self::MissingInputs => tr("Marker ukoblede innganger"),
            Self::References => tr("Variabelbruk i FBD"),
            Self::Fit => tr("Fit and reveal all blocks in the active network within the 25–200% zoom range. Does not change block positions."),
            Self::Snap => tr("24 px. Hold Alt når du slipper blokken for fri plassering."),
            Self::Feedback => tr("Tilbakekobling (forrige skann)"),
            Self::Preview => tr("Blokker med minne: bruk Watch på runtime. SR/RS: inngang 1 = Set, inngang 2 = Reset."),
            Self::InsertBefore => tr("Select a contact to insert beside it. Without a selected contact, new contacts are appended to the selected branch."),
            Self::CopyNetwork => tr("Copy selected network to the Procerion clipboard (also works in read-only view)"),
            Self::PasteNetwork => tr("Bindings are kept; check declarations in the destination program."),
            Self::CopyBranch => tr("Copies contacts and bindings. The shared coil, blocks and declarations stay in their network."),
            Self::DuplicateNetwork => tr("Duplicate keeps the same variable bindings and output coil. Change them if needed."),
            Self::GeneratedSt => tr("View generated Structured Text in a dialog"),
            Self::Declarations => tr("Edit BOOL / INT / TIME declarations"),
            Self::Toolbox => tr("Show Ladder instructions in the right panel"),
            Self::AddStep => tr("Adds a step, and a transition to it from the selected step"),
            Self::AddTransition => tr("Adds a transition from the selected step, to the first step; change its target in the properties"),
            Self::MoveUp => tr("Move up (a transition: higher priority)"),
            Self::MoveDown => tr("Move down (a transition: lower priority)"),
            Self::AutoLayout => tr("Puts dragged steps back where the layout places them"),
            Self::OpenMacro => tr("Shows the steps inside it; double-clicking the step does too"),
            Self::ScreenSize => tr("HMI screen size"),
            Self::StartPage => tr("Start panel"),
            Self::DecimalSign => tr("How the HMI shows numbers. Operators may type either a point or a comma."),
            Self::OperatorLogin => tr("Operator login: who may write and acknowledge on the panels"),
            Self::MarginGuides => tr("Margin guides: show the margins of the selected free-positioned button."),
            Self::PreviewHmi => tr("Run the panels with sample data"),
            Self::LiveData => tr("Show values from the connected runtime. They are read beside the Watch list without changing it. Commands write only with Commands write to the PLC switched on."),
            _ => "",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Self::Undo => "Ctrl+Z",
            Self::Redo => "Ctrl+Y",
            Self::Cut => "Ctrl+X",
            Self::Copy => "Ctrl+C",
            Self::Paste => "Ctrl+V",
            Self::Duplicate => "Ctrl+D",
            Self::Delete => "Delete",
            Self::Find => "Ctrl+F",
            Self::Reveal => "Home",
            Self::MoveUp => "Alt+↑",
            Self::MoveDown => "Alt+↓",
            _ => "",
        }
    }

    /// The glyph of `icons::paint_glyph`.
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Cut => "cut",
            Self::Copy | Self::CopyNetwork | Self::CopyBranch => "copy",
            Self::Paste | Self::PasteBefore | Self::PasteNetwork | Self::PasteBranch => "paste",
            Self::Duplicate | Self::DuplicateNetwork | Self::DuplicateBranch => "duplicate",
            Self::Delete | Self::RemoveBranch => "delete",
            Self::AddNetwork => "network",
            Self::NetworkBefore | Self::BranchUp | Self::InsertBefore => "move-up",
            Self::NetworkAfter | Self::BranchDown => "move-down",
            Self::CollapseAll => "collapse",
            Self::ExpandAll => "expand",
            Self::Find => "find",
            Self::Input => "pin-in",
            Self::Output => "pin-out",
            Self::And => "gate-and",
            Self::Or => "gate-or",
            Self::Not => "gate-not",
            Self::Ton | Self::LadderTimer => "timer",
            Self::References => "references",
            Self::MissingInputs => "diagnostics",
            Self::Fit | Self::Reveal => "focus",
            Self::Snap | Self::SnapSelected => "snap",
            Self::Feedback => "feedback",
            Self::Preview => "preview",
            Self::SaveDiagram => "save",
            Self::OpenDiagram | Self::LadderFile => "open",
            Self::Shortcuts => "help",
            Self::ContactNo => "contact-no",
            Self::ContactNc => "contact-nc",
            Self::ParallelBranch => "branch",
            Self::Comparison => "compare",
            Self::LadderCounter => "counter",
            Self::LadderBlock => "block",
            Self::GeneratedSt => "edit",
            Self::Declarations => "symbols",
            Self::Toolbox => "pane-right",
            Self::AddStep => "step",
            Self::AddTransition => "transition",
            Self::AddAction => "edit",
            Self::MoveUp => "move-up",
            Self::MoveDown => "move-down",
            Self::AutoLayout => "grid",
            Self::OpenMacro => "macro-in",
            Self::LeaveMacro => "macro-out",
            Self::DiagramView => "step",
            Self::ColumnView => "pane-bottom",
            Self::MarginGuides => "focus",
            Self::PreviewHmi => "play",
            Self::LiveData => "preview",
            Self::ExportWeb => "export",
            // The rest have an icon of the HMI's own set.
            _ => "",
        }
    }

    /// The icon of Visu Designer's own set (`visu_lucide`), where the tool has one.
    pub fn lucide(self) -> Option<&'static str> {
        Some(match self {
            Self::Component(kind) => crate::visu_designer::component_icon(kind),
            Self::ToBack => "send-to-back",
            Self::ToFront => "bring-to-front",
            Self::SavePreset => "bookmark-plus",
            Self::AddButton => "plus",
            Self::ButtonEarlier => "arrow-left",
            Self::ButtonLater => "arrow-right",
            Self::DetachButton => "panel-right-open",
            Self::SelectRail => "corner-left-up",
            Self::ScreenSize => "monitor",
            Self::StartPage => "house",
            Self::VisuTarget => "globe",
            Self::DecimalSign => "hash",
            Self::OperatorLogin => "lock",
            Self::Layers => "layers",
            Self::ImportDesign => "file-down",
            Self::ExportDesign => "file-up",
            Self::ImportPalette => "palette",
            Self::ExportPalette => "upload",
            _ => return None,
        })
    }
}

/// A tool as the editor offered it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub tool: Tool,
    pub enabled: bool,
    /// An on/off tool that is on.
    pub on: bool,
}

/// One drawing of an editor: what it offers, and what the ribbon asked it for.
#[derive(Default)]
pub struct Tools {
    asked: Option<Tool>,
    offers: Vec<Offer>,
}

fn asked_key(editor: Id) -> Id {
    editor.with("diagram-tool-asked")
}

fn offered_key(editor: Id) -> Id {
    editor.with("diagram-tools-offered")
}

/// Drawings of the window after which a question or an offer no longer counts: the document
/// is not shown any more.
const FRESH: u64 = 4;

/// Asks `editor` for `tool`.
pub fn ask(ctx: &Context, editor: Id, tool: Tool) {
    let now = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(asked_key(editor), (now, Some(tool))));
    ctx.request_repaint();
}

/// What `editor` offered when it was last drawn; empty when it is not shown.
pub fn offered(ctx: &Context, editor: Id) -> Vec<Offer> {
    let now = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(u64, Vec<Offer>)>(offered_key(editor)))
        .filter(|(at, _)| now.saturating_sub(*at) <= FRESH)
        .map(|(_, offers)| offers)
        .unwrap_or_default()
}

impl Tools {
    pub fn begin(ctx: &Context, editor: Id) -> Self {
        let now = ctx.cumulative_pass_nr();
        Self {
            asked: ctx
                .data_mut(|d| d.remove_temp::<(u64, Option<Tool>)>(asked_key(editor)))
                .filter(|(at, _)| now.saturating_sub(*at) <= FRESH)
                .and_then(|(_, tool)| tool),
            offers: Vec::new(),
        }
    }

    /// Offers `tool`; true when it is to be done now.
    pub fn offer(&mut self, tool: Tool, enabled: bool) -> bool {
        self.offer_state(tool, enabled, false)
    }

    pub fn offer_state(&mut self, tool: Tool, enabled: bool, on: bool) -> bool {
        self.offers.push(Offer { tool, enabled, on });
        enabled && self.asked == Some(tool)
    }

    /// An on/off tool: turns `value` when asked.
    pub fn toggle(&mut self, tool: Tool, enabled: bool, value: &mut bool) {
        if self.offer_state(tool, enabled, *value) {
            *value = !*value;
        }
    }

    /// A tool that was asked for changes what is offered, so the ribbon is drawn once more.
    pub fn end(self, ctx: &Context, editor: Id) {
        if self.asked.is_some() {
            ctx.request_repaint();
        }
        let now = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(offered_key(editor), (now, self.offers)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_is_done_once_only_when_offered_and_not_by_a_document_shown_later() {
        let ctx = Context::default();
        let editor = Id::unique("editor");
        let draw = |enabled: bool| {
            let mut done = false;
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                let mut tools = Tools::begin(ctx, editor);
                done |= tools.offer(Tool::Cut, enabled);
                tools.end(ctx, editor);
            });
            done
        };
        assert!(!draw(true));
        assert_eq!(offered(&ctx, editor).len(), 1);
        ask(&ctx, editor, Tool::Cut);
        assert!(draw(true));
        assert!(!draw(true));
        ask(&ctx, editor, Tool::Cut);
        assert!(!draw(false));
        assert!(!draw(true));
        // The document was closed before it took the question.
        ask(&ctx, editor, Tool::Cut);
        for _ in 0..FRESH + 2 {
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |_| {});
        }
        assert!(offered(&ctx, editor).is_empty());
        assert!(!draw(true));
    }
}
