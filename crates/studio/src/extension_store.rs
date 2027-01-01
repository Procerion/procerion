//! The page for extensions (Studio 0.999.364): what is installed, what can be downloaded and
//! what has a newer version, as cards with a page for each. The catalog and the packages come
//! through `extension_catalog`; a package can also be installed from a file. Nothing in a
//! package runs while it is installed.
use crate::extension_catalog::{self as catalog, Failure};
use crate::i18n::{code, format, tr};
use crate::scope_icons::{self, Glyph};
use crate::theme;
use eframe::egui::{self, pos2, vec2, Color32, FontId, Painter, Rect, RichText, Sense, Stroke, UiBuilder};
use plc_catalog::local_package::{uninstall, Candidate};
use plc_catalog::store::{description, newer, Index, Info, Offer};
use plc_catalog::{PackageStatus, RuntimeCatalog, RuntimePackage, ToolScope};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};

/// The categories a package can name, and their names on the page.
const CATEGORIES: [(&str, &str); 6] = [
    ("scope", "Scope and analysis"),
    ("plc", "Services on the PLC"),
    ("engineering", "Engineering and devices"),
    ("motion", "Motion and CNC"),
    ("runtime", "Runtimes"),
    ("other", "Other"),
];
const CARD: egui::Vec2 = vec2(300., 142.);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Installed,
    Updates,
    Category(&'static str),
}

/// What can be done with an extension.
#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Installed,
    Update,
    Available,
    /// Not for this operating system.
    Elsewhere,
    /// The oldest Studio it works with.
    NeedsStudio(String),
}

/// An extension on the page: installed, in the catalog, or both.
#[derive(Clone, Debug)]
struct Item {
    id: String,
    name: String,
    publisher: String,
    license: String,
    homepage: String,
    summary: String,
    description: String,
    category: &'static str,
    icon: String,
    installed: Option<String>,
    /// In the user's folder; else it comes with Studio.
    mine: bool,
    offer: Option<Offer>,
    state: State,
}

impl Item {
    fn matches(&self, search: &str) -> bool {
        let text = format!("{} {} {} {} {}", self.name, self.id, self.publisher, self.summary, self.description).to_lowercase();
        search.to_lowercase().split_whitespace().all(|word| text.contains(word))
    }

    fn shown_in(&self, filter: Filter) -> bool {
        match filter {
            Filter::All => true,
            Filter::Installed => self.installed.is_some(),
            Filter::Updates => self.state == State::Update,
            Filter::Category(category) => self.category == category,
        }
    }

    fn version(&self) -> &str {
        match (&self.installed, &self.offer) {
            (Some(version), _) => version,
            (None, Some(offer)) => &offer.version,
            (None, None) => "",
        }
    }
}

fn category(name: &str) -> &'static str {
    CATEGORIES.iter().find(|(id, _)| *id == name).map_or("other", |(id, _)| id)
}

fn this_system() -> &'static str {
    std::env::consts::OS
}

/// The installed packages and the catalog's, each once, by name.
fn items(installed: &[RuntimePackage], index: Option<&Index>, studio: &str, system: &str) -> Vec<Item> {
    let language = code();
    let offers = index.map(|i| i.packages.as_slice()).unwrap_or_default();
    let can = |offer: &Offer| {
        if !offer.studio.is_empty() && newer(&offer.studio, studio) {
            Some(State::NeedsStudio(offer.studio.clone()))
        } else if !offer.platforms.is_empty() && !offer.platforms.iter().any(|p| p == system) {
            Some(State::Elsewhere)
        } else {
            None
        }
    };
    let mut items: Vec<Item> = installed
        .iter()
        .map(|package| {
            let info = Info::of(package);
            let offer = offers.iter().find(|o| o.id == package.id).cloned();
            let update = offer.as_ref().is_some_and(|o| {
                newer(&o.version, &package.version) && can(o).is_none() && !crate::packages::OWN.contains(&package.id.as_str())
            });
            let text = description(package, language);
            let summary = match info.summary_in(language) {
                "" => text.clone(),
                summary => summary.to_owned(),
            };
            Item {
                id: package.id.clone(),
                name: package.name_in(language).to_owned(),
                publisher: info.publisher.clone(),
                license: info.license.clone(),
                homepage: if info.homepage.starts_with("https://") { info.homepage.clone() } else { String::new() },
                summary,
                description: text,
                category: category(&info.category),
                icon: info.icon.clone(),
                installed: Some(package.version.clone()),
                mine: crate::packages::installed_by_user(package),
                offer,
                state: if update { State::Update } else { State::Installed },
            }
        })
        .collect();
    items.extend(offers.iter().filter(|o| !installed.iter().any(|p| p.id == o.id)).map(|offer| Item {
        id: offer.id.clone(),
        name: offer.name_in(language).to_owned(),
        publisher: offer.publisher.clone(),
        license: offer.license.clone(),
        homepage: offer.homepage.clone(),
        summary: offer.summary_in(language).to_owned(),
        description: offer.description_in(language).to_owned(),
        category: category(&offer.category),
        icon: offer.icon.clone(),
        installed: None,
        mine: false,
        offer: Some(offer.clone()),
        state: can(offer).unwrap_or(State::Available),
    }));
    items.sort_by_key(|i| i.name.to_lowercase());
    items
}

/// Whether the package has programs that run on the PC or the PLC.
fn has_programs(package: &RuntimePackage) -> bool {
    !package.executables.is_empty() || package.service.is_some() || package.tools.iter().any(|t| !t.executables.is_empty())
}

/// Where in Studio the user meets the extension.
fn how_to_use(package: &RuntimePackage) -> Vec<&'static str> {
    let scope = |wanted| package.tools.iter().any(|t| t.scope == wanted);
    let mut ways = Vec::new();
    if package.service.is_some() {
        ways.push(tr("Insert → Extension on the PLC… sets it up. Studio installs it on the PLC when a program that uses it is uploaded."));
    }
    if scope(ToolScope::Analysis) {
        ways.push(tr("In the scope: «+ View», under its field of work."));
    }
    if scope(ToolScope::Instrument) {
        ways.push(tr("In the scope: «+ Instrument», beside the plot."));
    }
    if scope(ToolScope::Design) {
        ways.push(tr("Project → Import electrical design… reads its drawings."));
    }
    if scope(ToolScope::Engineering) {
        ways.push(tr("Project tree → Device settings, and its proposals come up by themselves."));
    }
    if scope(ToolScope::Project) {
        ways.push(tr("Project tree → Tools."));
    }
    if scope(ToolScope::Device) && !package.tools.is_empty() && package.service.is_none() {
        ways.push(tr("Device tools in the ribbon, with its device selected."));
    }
    if !package.devices.is_empty() {
        ways.push(tr("Its devices are in Add device…"));
    }
    ways
}

/// The picture of an extension, by the name in its `store.toml`.
fn picture(painter: &Painter, rect: Rect, icon: &str, color: Color32) {
    let stroke = Stroke::new((rect.width() / 15.).max(1.3), color);
    let at = |x: f32, y: f32| pos2(rect.left() + rect.width() * x, rect.top() + rect.height() * y);
    let path = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), stroke));
    };
    match icon {
        "house" => {
            path(&[(0.16, 0.42), (0.16, 0.92), (0.84, 0.92), (0.84, 0.42)]);
            path(&[(0.04, 0.52), (0.5, 0.1), (0.96, 0.52)]);
            path(&[(0.41, 0.92), (0.41, 0.62), (0.59, 0.62), (0.59, 0.92)]);
        }
        "phone" => {
            path(&[(0.26, 0.03), (0.74, 0.03), (0.74, 0.97), (0.26, 0.97), (0.26, 0.03), (0.74, 0.03)]);
            path(&[(0.43, 0.86), (0.57, 0.86)]);
            path(&[(0.26, 0.74), (0.74, 0.74)]);
        }
        "car" => {
            path(&[(0.04, 0.72), (0.04, 0.5), (0.2, 0.46), (0.32, 0.24), (0.68, 0.24), (0.82, 0.46), (0.96, 0.5), (0.96, 0.72), (0.04, 0.72)]);
            path(&[(0.2, 0.46), (0.82, 0.46)]);
            for x in [0.27, 0.73] {
                painter.circle(at(x, 0.74), rect.width() * 0.1, theme::panel(), stroke);
            }
        }
        "mill" => {
            path(&[(0.3, 0.04), (0.3, 0.36), (0.7, 0.36), (0.7, 0.04), (0.3, 0.04)]);
            path(&[(0.42, 0.36), (0.42, 0.56), (0.5, 0.68), (0.58, 0.56), (0.58, 0.36)]);
            path(&[(0.04, 0.68), (0.04, 0.94), (0.96, 0.94), (0.96, 0.68)]);
        }
        "drawing" => {
            // A relay coil with its contact on a sheet.
            path(&[(0.04, 0.08), (0.96, 0.08), (0.96, 0.92), (0.04, 0.92), (0.04, 0.08)]);
            path(&[(0.3, 0.08), (0.3, 0.34)]);
            path(&[(0.18, 0.34), (0.42, 0.34), (0.42, 0.62), (0.18, 0.62), (0.18, 0.34)]);
            path(&[(0.3, 0.62), (0.3, 0.92)]);
            path(&[(0.72, 0.08), (0.72, 0.36)]);
            path(&[(0.58, 0.38), (0.72, 0.62), (0.72, 0.92)]);
        }
        "plc" => {
            path(&[(0.03, 0.14), (0.97, 0.14), (0.97, 0.86), (0.03, 0.86), (0.03, 0.14)]);
            for x in [0.36, 0.56, 0.76] {
                path(&[(x, 0.14), (x, 0.86)]);
            }
            for y in [0.32, 0.5] {
                painter.circle_filled(at(0.19, y), rect.width() * 0.055, color);
            }
        }
        _ => {
            let glyph = match icon {
                "power" => Glyph::Phasors,
                "air" => Glyph::Airflow,
                "" => Glyph::Panels,
                other => Glyph::named(other),
            };
            scope_icons::paint(painter, rect, glyph, color);
        }
    }
}

/// The picture on its coloured tile.
fn tile(painter: &Painter, rect: Rect, item: &Item) {
    let color = match item.category {
        "scope" => theme::info(),
        "plc" => theme::success(),
        "motion" => theme::warning(),
        "engineering" => theme::type_color(),
        _ => theme::accent(),
    };
    painter.rect_filled(rect, rect.width() * 0.2, color.gamma_multiply(0.14));
    picture(painter, rect.shrink(rect.width() * 0.22), &item.icon, color);
}

/// Text on at most `rows` rows, cut with «…».
fn cut(ui: &egui::Ui, text: &str, size: f32, color: Color32, width: f32, rows: usize) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), FontId::proportional(size), color, width);
    job.wrap.max_rows = rows;
    ui.fonts_mut(|f| f.layout_job(job))
}

enum Done {
    Read(Arc<Candidate>),
    Installed(String, String),
    Removed(String),
}

struct Work {
    /// The extension it is about, empty for a file that is read.
    id: String,
    progress: Arc<AtomicU64>,
    size: u64,
    receiver: mpsc::Receiver<Result<Done, String>>,
}

/// What the page wants from Studio.
pub enum Wanted {
    Connect(Box<RuntimePackage>),
    Preferences,
}

#[derive(Default)]
pub struct Store {
    filter: Filter,
    search: String,
    /// The extension whose page is shown.
    shown: Option<String>,
    index: Option<Index>,
    /// The index is the one kept from an earlier time.
    from_cache: bool,
    asked: bool,
    fetching: Option<mpsc::Receiver<Result<Index, Failure>>>,
    problem: Option<Failure>,
    work: Option<Work>,
    /// A package from a file, before it is installed.
    preview: Option<Arc<Candidate>>,
    trusted: bool,
    remove: Option<String>,
    message: Option<(bool, String)>,
    items: Vec<Item>,
    items_key: String,
}

impl Store {
    /// Fetches the catalog in the background.
    fn refresh(&mut self, ctx: &egui::Context) {
        if self.fetching.is_some() {
            return;
        }
        self.asked = true;
        self.problem = None;
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(catalog::fetch(&catalog::address(), Some(&catalog::cache_folder())));
            ctx.request_repaint();
        });
        self.fetching = Some(receiver);
    }

    fn start(&mut self, ctx: &egui::Context, id: &str, size: u64, work: impl FnOnce(&Arc<AtomicU64>) -> Result<Done, String> + Send + 'static) {
        if self.work.is_some() {
            return;
        }
        self.message = None;
        let progress = Arc::new(AtomicU64::new(0));
        let (sender, receiver) = mpsc::channel();
        let (ctx, counted) = (ctx.clone(), progress.clone());
        std::thread::spawn(move || {
            let _ = sender.send(work(&counted));
            ctx.request_repaint();
        });
        self.work = Some(Work { id: id.to_owned(), progress, size, receiver });
    }

    fn install(&mut self, ctx: &egui::Context, offer: Offer) {
        let (id, size) = (offer.id.clone(), offer.size);
        self.start(ctx, &id, size, move |progress| install_candidate(&catalog::download(&offer, progress)?));
    }

    /// Reads a package from a zip or from the folder of a `package.toml`, to show before it is
    /// installed.
    pub fn preview_file(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.preview = None;
        self.trusted = false;
        self.start(ctx, "", 0, move |_| {
            let zip = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
            let read = if zip { Candidate::inspect_zip(&path) } else { Candidate::inspect(&path) };
            read.map(|c| Done::Read(Arc::new(c)))
        });
    }

    fn poll(&mut self, ctx: &egui::Context, installed: &mut RuntimeCatalog) {
        if let Some(receiver) = &self.fetching {
            match receiver.try_recv() {
                Ok(Ok(index)) => {
                    self.index = Some(index);
                    self.from_cache = false;
                    self.fetching = None;
                    self.items_key.clear();
                }
                Ok(Err(problem)) => {
                    self.problem = Some(problem);
                    self.fetching = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.fetching = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let Some(work) = &self.work else { return };
        let result = match work.receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err(tr("Pakkejobben ble avsluttet uten resultat").into()),
        };
        self.work = None;
        match result {
            Ok(Done::Read(candidate)) => self.preview = Some(candidate),
            Ok(Done::Installed(id, name)) => {
                *installed = crate::packages::discover();
                self.items_key.clear();
                self.shown = Some(id);
                self.preview = None;
                self.message = Some((true, format("{} is installed and ready to use.", &[&name])));
            }
            Ok(Done::Removed(name)) => {
                *installed = crate::packages::discover();
                self.items_key.clear();
                self.message = Some((true, format("{} is removed.", &[&name])));
            }
            Err(error) => self.message = Some((false, error)),
        }
    }

    fn update_items(&mut self, installed: &RuntimeCatalog) {
        let packages: String = installed.packages.iter().map(|p| format!("{}@{}@{};", p.id, p.version, p.directory.display())).collect();
        let key = format!("{} {} {packages}", code(), self.index.is_some());
        if key != self.items_key {
            self.items = items(&installed.packages, self.index.as_ref(), env!("CARGO_PKG_VERSION"), this_system());
            self.items_key = key;
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, installed: &mut RuntimeCatalog) -> Option<Wanted> {
        let ctx = ui.ctx().clone();
        let automatic = crate::preferences::get().fetch_extensions;
        if !self.asked && !cfg!(test) {
            self.index = catalog::cached(&catalog::cache_folder());
            self.from_cache = self.index.is_some();
            self.asked = true;
            if automatic && !std::env::args().any(|a| a == "--preview-capture") {
                self.refresh(&ctx);
            }
        }
        self.poll(&ctx, installed);
        self.update_items(installed);
        let mut wanted = None;
        self.top(ui, installed, &mut wanted);
        self.messages(ui, installed);
        ui.add_space(6.);
        if ui.available_width() >= 760. {
            let scope = ui.scope_id();
            egui::Panel::left(scope.with("extension-navigation"))
                .exact_size(214.)
                .resizable(false)
                .frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 10, top: 2, bottom: 0 }))
                .show(ui, |ui| self.navigation(ui));
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 0, top: 2, bottom: 0 }))
                .show(ui, |ui| self.content(ui, installed, &mut wanted));
        } else {
            self.filter_choice(ui);
            self.content(ui, installed, &mut wanted);
        }
        self.preview_window(&ctx, installed);
        self.remove_window(&ctx, installed);
        wanted
    }

    fn top(&mut self, ui: &mut egui::Ui, installed: &mut RuntimeCatalog, wanted: &mut Option<Wanted>) {
        crate::page::header(
            ui,
            crate::icons::Icon::Catalog,
            tr("Utvidelser"),
            "",
            tr("Extensions add views to the scope, services on the PLC, tools and devices. Those in the catalog are signed by Procerion; others can be installed from a file. Nothing runs while an extension is installed."),
            |ui| {
                let search = ui.add(
                    theme::field(&mut self.search)
                        .hint_text(theme::hint(tr("Search extensions…")))
                        .desired_width(232.),
                );
                if search.changed() {
                    self.shown = None;
                }
                if self.fetching.is_some() {
                    ui.spinner().on_hover_text(tr("Fetching the catalog…"));
                } else if crate::icons::tool(ui, true, "refresh", tr("Fetch the catalog again")).clicked() {
                    *installed = crate::packages::discover();
                    self.refresh(ui.ctx());
                }
                procerion_ui::menu::button(ui, tr("From a file"), |ui| {
                    if ui.button(tr("Install a package (.zip)…")).clicked() {
                        procerion_ui::menu::close(ui);
                        if let Some(path) = rfd::FileDialog::new().add_filter(tr("Extension package"), &["zip"]).pick_file() {
                            self.preview_file(path, ui.ctx());
                        }
                    }
                    if ui.button(tr("Install from a folder (package.toml)…")).clicked() {
                        procerion_ui::menu::close(ui);
                        if let Some(path) = rfd::FileDialog::new().add_filter("package.toml", &["toml"]).pick_file() {
                            self.preview_file(path, ui.ctx());
                        }
                    }
                    if let Some(folder) = crate::packages::user_folder() {
                        ui.separator();
                        if ui
                            .button(tr("My package folder"))
                            .on_hover_text(format("Packages you install go here: {}", &[&folder.display().to_string()]))
                            .clicked()
                        {
                            procerion_ui::menu::close(ui);
                            if let Err(error) = crate::user_templates::reveal(&folder) {
                                self.message = Some((false, error));
                            }
                        }
                    }
                });
                if ui.add(scope_icons::IconButton::new(Glyph::Settings, "")).on_hover_text(tr("Settings for extensions")).clicked() {
                    *wanted = Some(Wanted::Preferences);
                }
            },
        );
    }

    fn messages(&mut self, ui: &mut egui::Ui, installed: &RuntimeCatalog) {
        let mut close = false;
        if let Some((good, text)) = &self.message {
            let color = if *good { theme::success() } else { theme::error() };
            close = procerion_ui::message(ui, color, tr(text), Some(tr("Close")));
        }
        if close {
            self.message = None;
        }
        match &self.problem {
            Some(Failure::Missing) if self.index.is_none() => {
                procerion_ui::message(ui, theme::info(), tr("The catalog is not published yet. The extensions that come with Studio are below, and others can be installed from a file."), None);
            }
            Some(Failure::Other(text)) => {
                let text = if self.from_cache {
                    format!("{text} {}", tr("The catalog from last time is shown."))
                } else {
                    text.clone()
                };
                procerion_ui::message(ui, theme::warning(), &text, None);
            }
            _ => {}
        }
        for warning in &installed.warnings {
            procerion_ui::message(ui, theme::warning(), tr(warning), None);
        }
    }

    fn filters(&self) -> Vec<(Filter, &'static str, usize)> {
        let count = |filter| self.items.iter().filter(|i| i.shown_in(filter)).count();
        let mut filters = vec![
            (Filter::All, tr("All extensions"), count(Filter::All)),
            (Filter::Installed, tr("Installed"), count(Filter::Installed)),
            (Filter::Updates, tr("Updates"), count(Filter::Updates)),
        ];
        for (id, name) in CATEGORIES {
            let filter = Filter::Category(id);
            if count(filter) > 0 {
                filters.push((filter, tr(name), count(filter)));
            }
        }
        filters
    }

    fn navigation(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 2.;
        for (filter, name, count) in self.filters() {
            if matches!(filter, Filter::Category("scope")) || (matches!(filter, Filter::Category(_)) && self.first_category() == Some(filter)) {
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    ui.add_space(10.);
                    theme::note(ui, tr("Categories"));
                });
            }
            let selected = self.filter == filter && self.shown.is_none();
            if crate::page::navigation(ui, name, Some(count), selected).clicked() {
                self.filter = filter;
                self.shown = None;
            }
        }
    }

    fn first_category(&self) -> Option<Filter> {
        self.filters().into_iter().map(|(f, ..)| f).find(|f| matches!(f, Filter::Category(_)))
    }

    /// The navigation where there is no room for it beside the cards.
    fn filter_choice(&mut self, ui: &mut egui::Ui) {
        let filters = self.filters();
        let name = filters.iter().find(|(f, ..)| *f == self.filter).map_or("", |(_, name, _)| name);
        egui::ComboBox::from_id_salt("extension-filter").selected_text(name).width(220.).show_ui(ui, |ui| {
            for (filter, name, count) in filters {
                if ui.selectable_label(self.filter == filter, format!("{name} ({count})")).clicked() {
                    self.filter = filter;
                    self.shown = None;
                }
            }
        });
        ui.add_space(6.);
    }

    fn content(&mut self, ui: &mut egui::Ui, installed: &RuntimeCatalog, wanted: &mut Option<Wanted>) {
        let shown = self.shown.as_ref().and_then(|id| self.items.iter().find(|i| i.id == *id)).cloned();
        egui::ScrollArea::vertical()
            .id_salt(("extension-content", self.shown.clone()))
            .auto_shrink([false, false])
            .show(ui, |ui| match shown {
                Some(item) => self.details(ui, &item, installed, wanted),
                None => self.cards(ui),
            });
    }

    fn cards(&mut self, ui: &mut egui::Ui) {
        let items: Vec<Item> = self.items.iter().filter(|i| i.shown_in(self.filter) && i.matches(&self.search)).cloned().collect();
        if items.is_empty() {
            let (title, text) = if !self.search.trim().is_empty() {
                (tr("No extension matches the search"), "")
            } else if self.filter == Filter::Updates {
                (tr("Everything is up to date"), tr("Extensions with a newer version in the catalog are shown here."))
            } else {
                (tr("No extensions here"), "")
            };
            crate::page::empty(ui, crate::icons::Icon::Catalog, title, text, None);
            return;
        }
        let gap = 10.;
        let room = ui.available_width() - 4.;
        let columns = ((room + gap) / (CARD.x + gap)).floor().max(1.);
        let size = vec2(((room + gap) / columns - gap).floor(), CARD.y);
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for row in items.chunks(columns as usize) {
            ui.horizontal(|ui| {
                for item in row {
                    self.card(ui, item, size);
                }
            });
        }
    }

    fn card(&mut self, ui: &mut egui::Ui, item: &Item, size: egui::Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.name));
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let active = response.hovered() || response.has_focus();
        let edge = if active { theme::accent() } else { theme::border() };
        ui.painter().rect(rect, 8., theme::panel(), Stroke::new(1_f32, edge), egui::StrokeKind::Inside);
        let inner = rect.shrink(12.);
        tile(ui.painter(), Rect::from_min_size(inner.min, vec2(46., 46.)), item);
        let left = inner.left() + 58.;
        let name = cut(ui, &item.name, 15., theme::text(), inner.right() - left, 1);
        ui.painter().galley(pos2(left, inner.top() + 3.), name, theme::text());
        let by = [item.publisher.as_str(), item.version()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        let by = cut(ui, &by, 12., theme::muted(), inner.right() - left, 1);
        ui.painter().galley(pos2(left, inner.top() + 25.), by, theme::muted());
        let summary = cut(ui, &item.summary, 13., theme::text(), inner.width(), 2);
        ui.painter().galley(pos2(inner.left(), inner.top() + 54.), summary, theme::text());
        let bottom = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 26.), inner.max);
        // The button on the card answers before the card does.
        // A child of its own: the row has already given the card its place.
        let builder = UiBuilder::new().id_salt(("extension-card", &item.id)).max_rect(bottom).layout(egui::Layout::right_to_left(egui::Align::Center));
        self.action(&mut ui.new_child(builder), item, false);
        if response.clicked() {
            self.shown = Some(item.id.clone());
        }
    }

    /// The button or the word for what the extension's state is. `large` on its own page.
    fn action(&mut self, ui: &mut egui::Ui, item: &Item, large: bool) {
        if let Some(work) = self.work.as_ref().filter(|w| w.id == item.id) {
            let done = work.progress.load(Ordering::Relaxed);
            if work.size > 0 && done < work.size {
                let share = done as f32 / work.size as f32;
                ui.add(egui::ProgressBar::new(share).desired_width(110.).text(format!("{:.0} %", share * 100.)));
            } else {
                ui.spinner();
            }
            return;
        }
        let free = self.work.is_none();
        match (&item.state, &item.offer) {
            (State::Update, Some(offer)) => {
                let label = format("Update to {}", &[&offer.version]);
                if crate::page::primary(ui, free, &label).clicked() {
                    self.install(ui.ctx(), offer.clone());
                }
            }
            (State::Available, Some(offer)) => {
                let clicked = if large {
                    crate::page::primary(ui, free, tr("Install")).clicked()
                } else {
                    ui.add_enabled(free, egui::Button::new(tr("Install"))).clicked()
                };
                if clicked {
                    self.install(ui.ctx(), offer.clone());
                }
            }
            (State::Elsewhere, _) => {
                theme::pill(ui, tr("Not for this operating system"), theme::muted());
            }
            (State::NeedsStudio(version), _) => {
                theme::pill(ui, &format("Needs Studio {}", &[version]), theme::warning());
            }
            _ if item.mine => {
                theme::pill(ui, tr("Installed"), theme::success());
            }
            _ => {
                theme::pill(ui, tr("Comes with Studio"), theme::success());
            }
        }
    }

    fn details(&mut self, ui: &mut egui::Ui, item: &Item, installed: &RuntimeCatalog, wanted: &mut Option<Wanted>) {
        ui.spacing_mut().item_spacing.y = 6.;
        if ui.button(tr("‹ All extensions")).clicked() {
            self.shown = None;
        }
        ui.add_space(6.);
        let package = installed.packages.iter().find(|p| p.id == item.id);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(72., 72.), Sense::hover());
            tile(ui.painter(), rect, item);
            ui.add_space(8.);
            ui.vertical(|ui| {
                ui.label(RichText::new(&item.name).size(21.).strong());
                let by = [item.publisher.as_str(), item.version(), item.license.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
                ui.label(RichText::new(by).color(theme::muted()));
                ui.horizontal_wrapped(|ui| {
                    self.action(ui, item, true);
                    if let Some(package) = package {
                        let ready = package.status == PackageStatus::AdapterReady && package.kind != "integration" && package.executable().is_ok();
                        if ready && ui.button(tr("Åpne tilkobling")).on_hover_text(tr("Åpner tilkoblingsinnstillinger. Adapteren startes først ved tilkobling.")).clicked() {
                            *wanted = Some(Wanted::Connect(Box::new(package.clone())));
                        }
                    }
                    if item.mine && ui.add_enabled(self.work.is_none(), egui::Button::new(tr("Fjern …"))).clicked() {
                        self.remove = Some(item.id.clone());
                    }
                });
            });
        });
        ui.add_space(6.);
        ui.set_max_width(ui.available_width().min(900.));
        if !item.summary.is_empty() {
            ui.label(RichText::new(&item.summary).size(15.));
        }
        if item.description != item.summary {
            ui.label(&item.description);
        }
        ui.add_space(6.);
        if let Some(package) = package {
            let ways = how_to_use(package);
            if !ways.is_empty() {
                procerion_ui::card(ui, tr("Where to find it"), |ui| {
                    for way in ways {
                        ui.label(way);
                    }
                });
                ui.add_space(4.);
            }
        }
        procerion_ui::card(ui, tr("About the extension"), |ui| self.facts(ui, item, package));
        if let Some(package) = package {
            ui.add_space(4.);
            contents(ui, package);
        }
    }

    fn facts(&self, ui: &mut egui::Ui, item: &Item, package: Option<&RuntimePackage>) {
        egui::Grid::new("extension-facts").num_columns(2).spacing(vec2(24., 6.)).show(ui, |ui| {
            let row = |ui: &mut egui::Ui, name: &str, text: &str| {
                if !text.is_empty() {
                    ui.label(RichText::new(name).color(theme::muted()));
                    ui.add(egui::Label::new(text).wrap());
                    ui.end_row();
                }
            };
            row(ui, tr("Installed version"), item.installed.as_deref().unwrap_or_default());
            if let Some(offer) = &item.offer {
                row(ui, tr("Version in the catalog"), &offer.version);
                row(ui, tr("Download"), &format!("{:.1} MB", offer.size as f64 / 1_048_576.));
                row(ui, tr("Runs on"), &systems(&offer.platforms));
                row(ui, tr("Oldest Studio"), &offer.studio);
                row(ui, tr("Signed by"), "Procerion");
            }
            row(ui, tr("Publisher"), &item.publisher);
            row(ui, tr("Licence"), &item.license);
            if !item.homepage.is_empty() {
                ui.label(RichText::new(tr("Homepage")).color(theme::muted()));
                ui.hyperlink(&item.homepage);
                ui.end_row();
            }
            row(ui, "ID", &item.id);
            if let Some(package) = package {
                row(ui, tr("Folder"), &package.directory.display().to_string());
            }
        });
    }

    /// The package from a file, before it is installed.
    fn preview_window(&mut self, ctx: &egui::Context, installed: &RuntimeCatalog) {
        let Some(candidate) = self.preview.clone() else { return };
        let package = &candidate.package;
        let info = &candidate.info;
        let there = installed.packages.iter().find(|p| p.id == package.id);
        let own = crate::packages::OWN.contains(&package.id.as_str());
        // Studio uses the newest of two, so an older one beside its own would do nothing.
        let older = there.is_some_and(|p| !crate::packages::installed_by_user(p) && !newer(&package.version, &p.version));
        let mut decided = None;
        let closed = procerion_ui::dialog(ctx, tr("Install an extension"), 500., |ui| {
            ui.label(RichText::new(package.name_in(code())).size(19.).strong().color(theme::accent()));
            theme::note(ui, [package.id.as_str(), package.version.as_str(), info.publisher.as_str(), info.license.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · "));
            let text = match info.summary_in(code()) {
                "" => description(package, code()),
                summary => summary.to_owned(),
            };
            ui.label(text);
            theme::note(ui, format("{} files, {}", &[&candidate.file_count().to_string(), &format!("{:.1} MB", candidate.total_bytes as f64 / 1_048_576.)]));
            egui::CollapsingHeader::new(tr("Filer som installeres")).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                    for path in candidate.paths() {
                        ui.monospace(path.display().to_string());
                    }
                });
            });
            ui.add_space(4.);
            let mut can = true;
            if own || older {
                can = false;
                ui.colored_label(theme::warning(), if own {
                    tr("This Studio uses the version it comes with, so the package cannot be installed.")
                } else {
                    tr("Studio comes with this version or a newer one, so there is nothing to install.")
                });
            } else if let Some(there) = there {
                ui.colored_label(theme::warning(), format("Version {} is installed and will be replaced.", &[&there.version]));
            }
            if can && has_programs(package) {
                ui.label(tr("The package has programs of its own, and Studio cannot tell who made a package from a file. They run with your rights when you use the extension."));
                ui.checkbox(&mut self.trusted, tr("Jeg stoler på kilden til denne pakken"));
            }
            crate::page::dialog_buttons(ui, |ui| {
                let ready = can && self.work.is_none() && (self.trusted || !has_programs(package));
                if crate::page::primary(ui, ready, tr("Install")).clicked() {
                    decided = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() {
                    decided = Some(false);
                }
            });
        });
        if closed && decided.is_none() {
            decided = Some(false);
        }
        if let Some(yes) = decided {
            self.preview = None;
            self.trusted = false;
            if yes {
                let id = package.id.clone();
                let candidate = candidate.clone();
                self.start(ctx, &id, 0, move |_| install_candidate(&candidate));
            }
        }
    }

    fn remove_window(&mut self, ctx: &egui::Context, installed: &RuntimeCatalog) {
        let package = self.remove.as_ref().and_then(|id| installed.packages.iter().find(|p| p.id == *id));
        let Some(package) = package.cloned() else {
            self.remove = None;
            return;
        };
        let mut decided = None;
        let closed = procerion_ui::dialog(ctx, tr("Remove an extension"), 460., |ui| {
            ui.label(format("Remove {} from this computer? What projects have set up for it stays in them.", &[package.name_in(code())]));
            if package.service.is_some() {
                ui.label(tr("One that is installed on a PLC keeps running there."));
            }
            if Path::new("packages").join(&package.id).join("package.toml").is_file() {
                ui.label(tr("The version that comes with Studio is used again."));
            }
            theme::note(ui, package.directory.display().to_string());
            crate::page::dialog_buttons(ui, |ui| {
                if crate::page::danger(ui, self.work.is_none(), tr("Fjern")).clicked() {
                    decided = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() {
                    decided = Some(false);
                }
            });
        });
        if closed && decided.is_none() {
            decided = Some(false);
        }
        if let Some(yes) = decided {
            self.remove = None;
            if yes {
                let id = package.id.clone();
                self.start(ctx, &id, 0, move |_| {
                    let folder = crate::packages::user_folder().ok_or_else(|| tr("Studio does not know where your package folder is.").to_owned())?;
                    uninstall(&package, &folder)?;
                    Ok(Done::Removed(package.name_in(code()).to_owned()))
                });
            }
        }
    }
}

fn install_candidate(candidate: &Candidate) -> Result<Done, String> {
    candidate.install_over(&crate::packages::install_root())?;
    Ok(Done::Installed(candidate.package.id.clone(), candidate.package.name_in(code()).to_owned()))
}

fn systems(platforms: &[String]) -> String {
    platforms
        .iter()
        .map(|p| match p.as_str() {
            "windows" => "Windows",
            "linux" => "Linux",
            "macos" => "macOS",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The tools, the service and the devices in an installed package.
fn contents(ui: &mut egui::Ui, package: &RuntimePackage) {
    if package.tools.is_empty() && package.devices.is_empty() && package.libraries.is_empty() {
        return;
    }
    let language = code();
    procerion_ui::card(ui, tr("What it holds"), |ui| {
        for tool in &package.tools {
            ui.strong(tool.name_in(language));
            theme::note(ui, tool.description_in(language));
        }
        for device in &package.devices {
            egui::CollapsingHeader::new(format!("{} · {}", device.vendor, device.name_in(language))).id_salt((&device.id, &device.version)).show(ui, |ui| {
                ui.label(device.description_in(language));
                theme::note(ui, format!("{} · {} · {}", device.id, device.category_in(language), device.version));
                if device.editor.development_only {
                    ui.colored_label(theme::warning(), tr("Utviklingsprofil / offline-editor"));
                }
                egui::Grid::new((&device.id, &device.version, "capabilities")).num_columns(2).show(ui, |ui| {
                    for (label, values) in [
                        (tr("Språk"), &device.editor.languages),
                        (tr("Objekter"), &device.editor.objects),
                        (tr("FBD-blokker"), &device.editor.fbd_blocks),
                        (tr("LD-blokker"), device.editor.ld_blocks.as_ref().unwrap_or(&device.editor.fbd_blocks)),
                    ] {
                        if !values.is_empty() {
                            ui.label(RichText::new(label).color(theme::muted()));
                            ui.add(egui::Label::new(values.join(", ")).wrap());
                            ui.end_row();
                        }
                    }
                });
            });
        }
        if !package.libraries.is_empty() {
            ui.label(format("Biblioteker: {}", &[&package.libraries.join(", ")]));
        }
    });
}

#[cfg(test)]
impl Store {
    /// A catalog without a network, for the tests and the previews.
    pub fn with_offers(offers: Vec<Offer>) -> Self {
        Self { index: Some(Index { format: 1, packages: offers }), asked: true, ..Default::default() }
    }

    pub fn show_for_test(&mut self, id: &str) {
        self.shown = Some(id.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extension_catalog::tests::offer;

    fn package(id: &str, version: &str) -> RuntimePackage {
        RuntimePackage::parse(&format!(
            "schema_version = 1\nid = \"{id}\"\nname = \"{id}\"\nversion = \"{version}\"\nkind = \"runtime\"\nstatus = \"planned\"\n"
        ))
        .unwrap()
    }

    #[test]
    fn each_extension_is_there_once_with_what_can_be_done() {
        let own = crate::packages::OWN[0];
        let mut later = offer("org.example.later", "1.0.0");
        later.studio = "2.0.0".into();
        let mut linux = offer("org.example.linux", "1.0.0");
        linux.platforms = vec!["linux".into()];
        let mut here = offer("org.example.here", "1.0.0");
        here.platforms = vec!["linux".into(), "windows".into()];
        here.category = "strange".into();
        let index = Index {
            format: 1,
            packages: vec![offer("org.example.old", "1.10.0"), offer("org.example.same", "1.0.0"), offer(own, "9.0.0"), later, linux, here],
        };
        let installed = [package("org.example.old", "1.9.0"), package("org.example.same", "1.0.0"), package(own, "1.0.0")];
        let items = items(&installed, Some(&index), "1.0.0", "windows");
        assert_eq!(items.len(), 6);
        let state = |id: &str| items.iter().find(|i| i.id == id).unwrap().state.clone();
        assert_eq!(state("org.example.old"), State::Update);
        assert_eq!(state("org.example.same"), State::Installed);
        // The runtime comes with Studio and is not updated apart from it.
        assert_eq!(state(own), State::Installed);
        assert_eq!(state("org.example.later"), State::NeedsStudio("2.0.0".into()));
        assert_eq!(state("org.example.linux"), State::Elsewhere);
        assert_eq!(state("org.example.here"), State::Available);
        assert_eq!(items.iter().find(|i| i.id == "org.example.here").unwrap().category, "other");
        assert_eq!(items.iter().filter(|i| i.shown_in(Filter::Updates)).count(), 1);
        assert!(items[0].matches("org PUMP") || items[0].matches("org.example"));
        assert!(!items[0].matches("org.example nothing-like-it"));
    }

    fn frame(store: &mut Store, ctx: &egui::Context, installed: &mut RuntimeCatalog, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1100., 760.))), events, ..Default::default() };
        let output = procerion_ui::preview::run(ctx, input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| store.show(ui, installed));
        });
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos + t.galley.size() / 2.)),
                _ => None,
            })
            .collect()
    }

    fn click(at: egui::Pos2) -> Vec<egui::Event> {
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        vec![egui::Event::PointerMoved(at), button(true), button(false)]
    }

    #[test]
    fn a_card_opens_its_page_and_the_way_back_returns() {
        let ctx = egui::Context::default();
        let mut store = Store::with_offers(vec![offer("org.example.pump", "1.2.0")]);
        let mut installed = RuntimeCatalog::default();
        let find = |texts: &[(String, egui::Pos2)], wanted: &str| texts.iter().find(|(t, _)| t == wanted).map(|(_, at)| *at);
        frame(&mut store, &ctx, &mut installed, Vec::new());
        let texts = frame(&mut store, &ctx, &mut installed, Vec::new());
        let name = find(&texts, "Pump").expect("the card");
        assert!(find(&texts, tr("Install")).is_some());
        frame(&mut store, &ctx, &mut installed, click(name));
        assert_eq!(store.shown.as_deref(), Some("org.example.pump"));
        frame(&mut store, &ctx, &mut installed, Vec::new());
        let texts = frame(&mut store, &ctx, &mut installed, Vec::new());
        assert!(find(&texts, tr("About the extension")).is_some());
        let back = find(&texts, tr("‹ All extensions")).unwrap();
        frame(&mut store, &ctx, &mut installed, click(back));
        assert_eq!(store.shown, None);
    }
}
