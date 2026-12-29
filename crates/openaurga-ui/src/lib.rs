//! The screens shown while no session is running: devices, settings, help and their dialogs.
//!
//! The program around it feeds in what happened and carries out the returned [`Action`]s.

mod device;
pub mod look;
pub mod menu;
pub mod over;
pub mod settings;
pub mod shape;
pub mod update;

use openaurga_text::{self as text, mark, t, tf};
use openaurga_client::discover::{parse_place, Device};
use openaurga_client::parse_mac;
pub use device::Host;
use openaurga_client::firmware::{Failure, Step};
use openaurga_client::manage::{FixedAddress, Join, Op, Problem};
use egui::{vec2, Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use look::{of, Icon};
use settings::{SavedDevice, Settings, Theme};
use update::{Going, Release};
use std::time::{Duration, Instant};

/// Names of the picture shapes, in the order `Settings::shape` counts them.
pub const SHAPES: [&str; 5] = [mark("As sent"), "16:10", "16:9", "4:3", "21:9"];
pub const QUALITIES: [&str; 4] = [mark("Internet (lowest)"), mark("Streaming"), "HD", mark("Game (highest)")];
pub const MAX_PASSCODE: usize = 16;
const SAME_AS_SYSTEM: &str = if cfg!(windows) { mark("Same as the system") } else { mark("Same as the system") };
const FIRMWARE_RISK: &str = mark("If the power, the network or this app fails while it installs, the AURGA may never start again, and this app can't repair it. Installing firmware is experimental here: it copies what the official app does, and AURGA doesn't support it.");
const FIRMWARE_ADVICE: &str = mark("The official app is the safer way. If you go on, plug the AURGA into a steady power supply, not into a computer that may turn off or sleep.");
const NOTICE_TIME: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Look for devices on the network and at `Settings::places`.
    Search,
    Connect { device: usize, passcode: String },
    CancelConnect,
    /// Save the settings and apply them.
    Changed,
    Wake { device: usize, mac: Option<[u8; 6]> },
    /// Fetch the number of the newest firmware, then call [`Screens::firmware_checked`].
    CheckFirmware,
    /// Install the newest firmware, and report to [`Screens::firmware_step`] and [`Screens::firmware_done`].
    InstallFirmware { device: usize, passcode: String },
    OpenLog,
    /// Ask GitHub for the newest version of this program, then call [`Screens::update_checked`].
    CheckUpdate,
    /// Open the page of this version, which says what is new.
    OpenUpdate(String),
    /// Download this version, put it in place of the running one and start it. Report to
    /// [`Screens::update_step`] and [`Screens::update_failed`].
    InstallUpdate { version: String, going: Going },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Devices,
    /// The settings of one device.
    Device,
    /// Devices found over Bluetooth.
    Nearby,
    Settings,
    Help,
}

enum Dialog {
    Passcode { device: usize, text: String, remember: bool, show: bool, error: Option<String> },
    Connecting { device: usize },
    Add { text: String, error: Option<&'static str> },
    Rename { device: usize, text: String },
    Wake { device: usize, text: String, own: bool },
    Firmware {
        device: usize,
        latest: Option<Result<u64, String>>,
        ask_passcode: bool,
        passcode: String,
        /// The user has confirmed the risk.
        understood: bool,
        install: Option<Install>,
    },
    /// Before something is changed on the device.
    Confirm { title: String, points: Vec<String>, yes: &'static str, busy: String, op: Op },
    Join {
        join: Join,
        hidden: bool,
        secured: bool,
        /// Whether it gets a fixed address, if the device can have one.
        fixed: Option<bool>,
        address: FixedAddress,
        show: bool,
        /// The device is being changed over the network that it leaves.
        network: bool,
        error: Option<&'static str>,
    },
    Remove { device: usize },
    Update { version: String, progress: Progress },
    Reset,
    Message { title: String, text: String },
}

enum Progress {
    /// The user hasn't decided yet.
    Asking,
    Going(Going, update::Step),
    Failed(String),
}

enum Install {
    Going(Step),
    Over(Result<u64, Failure>),
}

pub struct Screens {
    pub settings: Settings,
    /// The languages that the user has chosen in the system, best first.
    pub locales: Vec<String>,
    /// Whether the display can show a picture partway through another. If not, nothing offers it.
    pub can_tear: bool,
    /// Whether the program can replace itself. If not, updating opens the page with the downloads.
    pub can_update: bool,
    version: &'static str,
    page: Page,
    dialog: Option<Dialog>,
    /// Devices that answered the latest search.
    online: Vec<Device>,
    searching: bool,
    searched: bool,
    place: String,
    place_error: bool,
    notice: Option<(String, Instant)>,
    /// Kept until the device accepts it. The flag says whether to remember it.
    attempt: Option<(String, bool)>,
    actions: Vec<Action>,
    /// Puts the cursor in a dialog's field when it opens.
    focus: bool,
    checking_update: bool,
    /// The last answer about newer versions.
    update: Option<Result<Release, String>>,
    /// The user asked for the check, so the answer is shown even for a version they skipped.
    asked: bool,
    /// Ask about the update as soon as nothing else is in the way.
    offer: bool,
    host: Host,
    nearby: Option<device::Nearby>,
    opened: Option<device::Opened>,
}

impl Screens {
    pub fn new(settings: Settings, version: &'static str) -> Self {
        Self {
            settings,
            locales: Vec::new(),
            can_tear: true,
            can_update: true,
            version,
            page: Page::Devices,
            dialog: None,
            online: Vec::new(),
            searching: false,
            searched: false,
            place: String::new(),
            place_error: false,
            notice: None,
            attempt: None,
            actions: Vec::new(),
            focus: false,
            checking_update: false,
            update: None,
            asked: false,
            offer: false,
            host: Host::default(),
            nearby: None,
            opened: None,
        }
    }

    /// Has the texts from here on in the user's language. For the start, and for when the language has changed.
    pub fn use_language(&self) {
        text::set(&self.settings.language, &self.locales);
    }

    // What the program reports

    pub fn search_started(&mut self) {
        self.searching = true;
    }

    /// Takes in the devices that answered. Returns whether the saved list changed.
    pub fn search_done(&mut self, found: Vec<Device>) -> bool {
        self.searching = false;
        self.searched = true;
        let before = self.settings.devices.clone();
        for d in &found {
            let id = d.reply.get("id").unwrap_or_default();
            let ip = d.ip.to_string();
            let list = &mut self.settings.devices;
            let known = list
                .iter()
                .position(|s| !id.is_empty() && s.id == id)
                .or_else(|| list.iter().position(|s| (s.id.is_empty() || id.is_empty()) && s.ip == ip));
            let i = known.unwrap_or_else(|| {
                list.push(SavedDevice::default());
                list.len() - 1
            });
            list[i].id = id.into();
            list[i].ip = ip;
            list[i].name = d.name().into();
        }
        self.online = found;
        self.settings.devices != before
    }

    pub fn any_online(&self) -> bool {
        !self.online.is_empty()
    }

    pub fn connected(&mut self) {
        let device = match self.dialog.take() {
            Some(Dialog::Connecting { device }) => device,
            _ => return,
        };
        if let (Some((passcode, remember)), Some(d)) = (self.attempt.take(), self.settings.devices.get_mut(device)) {
            d.passcode = (remember && !passcode.is_empty()).then_some(passcode);
            self.actions.push(Action::Changed);
        }
    }

    pub fn passcode_needed(&mut self, wrong: bool) {
        let device = match &self.dialog {
            Some(Dialog::Connecting { device }) => *device,
            _ => return,
        };
        let remember = self.attempt.take().is_none_or(|a| a.1);
        let error = wrong.then(|| t("That passcode wasn't accepted.").to_string());
        self.open(Dialog::Passcode { device, text: String::new(), remember, show: false, error });
    }

    /// A session ended or didn't start.
    pub fn failed(&mut self, why: &str) {
        self.attempt = None;
        self.open(Dialog::Message { title: t("Couldn't connect").into(), text: why.into() });
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }

    pub fn firmware_checked(&mut self, result: Result<u64, String>) {
        if let Some(Dialog::Firmware { latest, .. }) = &mut self.dialog {
            *latest = Some(result);
        }
    }

    pub fn update_check_started(&mut self) {
        self.checking_update = true;
    }

    pub fn update_checked(&mut self, result: Result<Release, String>) {
        self.checking_update = false;
        let asked = std::mem::take(&mut self.asked);
        self.offer = matches!(&result, Ok(Release::Newer(v)) if asked || *v != self.settings.skip_update);
        self.update = Some(result);
    }

    pub fn update_step(&mut self, which: &Going, s: update::Step) {
        if let Some(Dialog::Update { progress: Progress::Going(going, step), .. }) = &mut self.dialog {
            if going == which {
                *step = s;
            }
        }
    }

    pub fn update_failed(&mut self, which: &Going, why: String) {
        if let Some(Dialog::Update { progress, .. }) = &mut self.dialog {
            if matches!(progress, Progress::Going(going, _) if going == which) {
                *progress = Progress::Failed(why);
            }
        }
    }

    fn offer_update(&mut self) {
        // Not on top of another question, nor while a device is being set up.
        if !self.offer || self.dialog.is_some() || matches!(self.page, Page::Device | Page::Nearby) {
            return;
        }
        self.offer = false;
        if let Some(Ok(Release::Newer(version))) = &self.update {
            let version = version.clone();
            self.open(Dialog::Update { version, progress: Progress::Asking });
        }
    }

    pub fn device_info(&self, device: usize) -> Option<&Device> {
        let s = self.settings.devices.get(device)?;
        self.online.iter().find(|d| match d.reply.get("id") {
            Some(id) if !s.id.is_empty() => id == s.id,
            _ => d.ip.to_string() == s.ip,
        })
    }

    fn open(&mut self, d: Dialog) {
        self.dialog = Some(d);
        self.focus = true;
    }

    fn start_connecting(&mut self, device: usize) {
        // The AURGA says that it has a passcode even when it doesn't, so only its answer to a login counts.
        let passcode = self.settings.devices[device].passcode.clone();
        self.connect(device, passcode.unwrap_or_default(), true);
    }

    fn connect(&mut self, device: usize, passcode: String, remember: bool) {
        self.attempt = Some((passcode.clone(), remember));
        self.dialog = Some(Dialog::Connecting { device });
        self.actions.push(Action::Connect { device, passcode });
    }

    // Drawing

    pub fn show(&mut self, ui: &mut Ui) -> Vec<Action> {
        ui.ctx().set_theme(look::preference(self.settings.theme));
        look::follow_language(ui.ctx());
        self.device_reports();
        let p = of(ui);
        let side = egui::Frame::new().fill(p.side).inner_margin(egui::Margin::symmetric(12, 18));
        let panel = if text::right_to_left() { egui::Panel::right("side") } else { egui::Panel::left("side") };
        panel.exact_size(196.0).resizable(false).show_separator_line(false).frame(side).show(ui, |ui| {
            ui.with_layout(look::down(), |ui| self.side(ui));
        });
        if self.page == Page::Device {
            self.save_bar(ui);
        }
        let page = egui::Frame::new().fill(p.page).inner_margin(egui::Margin::symmetric(28, 22));
        egui::CentralPanel::default().frame(page).show(ui, |ui| {
            // Its own names for the fields, so that one keeps the cursor when the bar for saving comes or goes.
            let own = egui::UiBuilder::new().scope_id(egui::Id::unique(("page", self.page as u8))).layout(look::down());
            ui.scope_builder(own, |ui| egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(760.0));
                match self.page {
                    Page::Devices => self.devices(ui),
                    Page::Device => self.device_page(ui),
                    Page::Nearby => self.nearby(ui),
                    Page::Settings => self.settings(ui),
                    Page::Help => self.help(ui),
                }
            }));
        });
        self.offer_update();
        self.show_dialog(ui);
        self.show_notice(ui);
        look::turn_lines(ui.ctx());
        std::mem::take(&mut self.actions)
    }

    fn side(&mut self, ui: &mut Ui) {
        let p = of(ui);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
            look::logo(ui.painter(), r);
            ui.with_layout(look::down(), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("OpenAurga").family(look::bold()).size(15.0));
                ui.label(RichText::new(t("Unofficial")).color(p.quiet).small());
            });
        });
        ui.add_space(16.0);
        for (page, icon, name) in [
            (Page::Devices, Icon::Screen, t("Devices")),
            (Page::Settings, Icon::Sliders, t("Settings")),
            (Page::Help, Icon::Question, t("Help")),
        ] {
            let on = self.page == page || page == Page::Devices && matches!(self.page, Page::Device | Page::Nearby);
            let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, name));
            let color = if on { p.accent_text } else { p.text };
            if on || response.hovered() {
                ui.painter().rect_filled(r, 8.0, if on { p.tint } else { p.edge.gamma_multiply(0.5) });
            }
            focus_ring(ui, &response, r, 8.0);
            let mark = Rect::from_center_size(look::along(r, 20.0), Vec2::splat(17.0));
            look::icon(ui.painter(), mark, icon, color);
            let font = egui::FontId::proportional(14.5);
            ui.painter().text(look::along(r, 40.0), look::side(false), name, font, color);
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.page = page;
                self.nearby = None;
                self.opened = None;
            }
        }
        ui.with_layout(Layout::bottom_up(look::down().horizontal_align()), |ui| {
            ui.label(RichText::new(tf!("Version {version}", version = self.version)).color(p.quiet).small());
        });
    }

    fn devices(&mut self, ui: &mut Ui) {
        let p = of(ui);
        ui.horizontal(|ui| {
            ui.heading(t("Devices"));
            if self.searching {
                ui.add_space(4.0);
                ui.add(egui::Spinner::new().size(16.0).color(p.quiet));
                ui.label(RichText::new(t("Searching")).color(p.quiet));
            }
            ui.with_layout(look::from_end(Align::Center), |ui| {
                if ui.button(t("Set up by Bluetooth")).clicked() {
                    self.open_nearby();
                }
                if ui.button(t("Add by address")).clicked() {
                    self.open(Dialog::Add { text: String::new(), error: None });
                }
                if ui.add_enabled(!self.searching, egui::Button::new(t("Search again"))).clicked() {
                    self.actions.push(Action::Search);
                }
            });
        });
        ui.add_space(12.0);
        if self.settings.devices.is_empty() {
            return self.no_devices(ui);
        }
        for i in 0..self.settings.devices.len() {
            self.device_card(ui, i);
            ui.add_space(4.0);
        }
    }

    fn no_devices(&mut self, ui: &mut Ui) {
        let p = of(ui);
        card(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(26.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                look::icon(ui.painter(), r, Icon::Screen, p.quiet);
                ui.add_space(8.0);
                let looking = self.searching && !self.searched;
                ui.label(RichText::new(if looking { t("Looking for your AURGA") } else { t("No AURGA found") }).family(look::bold()).size(17.0));
                ui.label(
                    RichText::new(
                        t("Check that it has power and is on your network. If it's new, or not on your Wi-Fi yet, set it up by Bluetooth."),
                    )
                    .color(p.quiet),
                );
                ui.add_space(10.0);
                if primary(ui, t("Set up by Bluetooth")).clicked() {
                    self.open_nearby();
                }
                ui.add_space(20.0);
            });
        });
    }

    fn device_card(&mut self, ui: &mut Ui, i: usize) {
        let p = of(ui);
        let info = self.device_info(i).cloned();
        let d = self.settings.devices[i].clone();
        let field = |k| info.as_ref().and_then(|d| d.reply.get(k)).unwrap_or_default().to_string();
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
                ui.painter().rect_filled(r, 10.0, p.tint);
                look::icon(ui.painter(), r.shrink(12.0), Icon::Screen, p.accent_text);
                ui.add_space(4.0);
                ui.with_layout(look::down(), |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.set_width((ui.available_width() - 176.0).max(120.0));
                    ui.add(egui::Label::new(RichText::new(d.title()).family(look::bold()).size(16.0)).truncate());
                    let build = field("build");
                    let firmware = if build.is_empty() { String::new() } else { format!("   {}", tf!("Firmware {build}", build)) };
                    ui.add(egui::Label::new(RichText::new(format!("{}{firmware}", d.ip)).color(p.quiet)).truncate());
                    let (word, color) = match (&info, self.searched) {
                        (Some(_), _) => (t("Online"), p.good),
                        (None, false) => (t("Looking for it"), p.quiet),
                        (None, true) => (t("Not answering"), p.quiet),
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.spacing_mut().interact_size.y = 0.0;
                        let (r, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.0, color);
                        ui.label(RichText::new(word).color(color).small());
                    });
                });
                ui.with_layout(look::from_end(Align::Center), |ui| {
                    let (dots, response) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("More")));
                    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
                    if response.hovered() || open {
                        ui.painter().rect_filled(dots, 7.0, p.edge.gamma_multiply(0.6));
                    }
                    focus_ring(ui, &response, dots, 7.0);
                    look::icon(ui.painter(), dots.shrink(8.0), Icon::Dots, p.text);
                    egui::Popup::menu(&response).layout(look::down().with_cross_justify(true)).show(|ui| self.device_menu(ui, i, !field("id").is_empty()));
                    if primary(ui, t("Connect")).clicked() {
                        self.start_connecting(i);
                    }
                });
            });
        });
    }

    fn device_menu(&mut self, ui: &mut Ui, i: usize, online: bool) {
        ui.set_min_width(210.0);
        let d = &self.settings.devices[i];
        let (title, mac, has_passcode) = (d.title().to_string(), d.mac.clone(), d.passcode.is_some());
        if ui.add_enabled(online, egui::Button::new(t("AURGA settings"))).clicked() {
            self.open_saved(i);
        }
        if ui.button(t("Rename")).clicked() {
            self.open(Dialog::Rename { device: i, text: title });
        }
        if ui.add_enabled(online, egui::Button::new(t("Wake a computer"))).clicked() {
            self.open(Dialog::Wake { device: i, own: mac.is_empty(), text: mac });
        }
        if ui.add_enabled(online, egui::Button::new(t("Check for new firmware"))).clicked() {
            self.open_firmware(i, None);
        }
        if has_passcode && ui.button(t("Forget passcode")).clicked() {
            self.settings.devices[i].passcode = None;
            self.actions.push(Action::Changed);
            self.notify(t("Passcode forgotten."));
        }
        ui.separator();
        if ui.button(t("Remove from the list")).clicked() {
            self.open(Dialog::Remove { device: i });
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        let before = self.settings.clone();
        let p = of(ui);
        ui.heading(t("Settings"));
        ui.add_space(8.0);
        let s = &mut self.settings;
        section(ui, t("Appearance"), |ui| {
            row(ui, t("Theme"), "", |ui| {
                for (theme, name) in [(Theme::Dark, t("Dark")), (Theme::Light, t("Light")), (Theme::System, t(SAME_AS_SYSTEM))] {
                    ui.selectable_value(&mut s.theme, theme, name);
                }
            });
        });
        section(ui, t("Language"), |ui| {
            row(ui, t("Language"), "", |ui| {
                let name = |code: &str| text::LANGUAGES.iter().find(|l| l.code == code).map_or(t(SAME_AS_SYSTEM), |l| l.name);
                egui::ComboBox::from_id_salt("language").width(180.0).height(400.0).selected_text(name(&s.language)).show_ui(ui, |ui| {
                    for code in [""].into_iter().chain(text::LANGUAGES.iter().map(|l| l.code)) {
                        ui.selectable_value(&mut s.language, code.into(), name(code));
                    }
                });
            });
        });
        section(ui, t("When connecting"), |ui| {
            switch_row(ui, &mut s.sound, t("Play sound"), t("Turning it off also saves bandwidth."));
            switch_row(ui, &mut s.input, t("Send keyboard and mouse"), t("Turn it off to only watch."));
            switch_row(ui, &mut s.start_full, t("Start in full screen"), "");
        });
        section(ui, t("Mouse"), |ui| {
            row(ui, t("Mode"), t("Games that turn the view with the mouse need relative."), |ui| {
                ui.selectable_value(&mut s.relative_mouse, true, t("Relative"));
                ui.selectable_value(&mut s.relative_mouse, false, t("Absolute"));
            });
            switch_row(ui, &mut s.show_pointer, t("Show this PC's pointer"), t("Next to the connected computer's own pointer."));
        });
        section(ui, t("Picture"), |ui| {
            row(ui, t("Shape"), "", |ui| {
                egui::ComboBox::from_id_salt("shape").selected_text(t(SHAPES[s.shape as usize % SHAPES.len()])).show_ui(ui, |ui| {
                    for (i, name) in SHAPES.iter().enumerate() {
                        ui.selectable_value(&mut s.shape, i as u32, t(name));
                    }
                });
            });
            switch_row(
                ui,
                &mut s.cut_bars,
                t("Cut off black bars"),
                t("Keeps the pointer in line when the computer adds bars around its desktop. Turn it off while watching a full-screen film."),
            );
            if self.can_tear {
                switch_row(ui, &mut s.tear, t("Lowest delay in full screen"), t("Shows each picture at once. Fast movement may show a tear."));
            }
            row(ui, t("Decode video on"), t("Use the processor if the picture is broken."), |ui| {
                ui.selectable_value(&mut s.decode_on_processor, true, t("Processor"));
                ui.selectable_value(&mut s.decode_on_processor, false, t("Graphics card"));
            });
        });
        let mut remove = None;
        section(ui, t("Where to search"), |ui| {
            ui.label(RichText::new(t("Your own networks are always searched. Add others here, such as 192.168.2.* or 10.0.0.7.")).color(p.quiet));
            for (i, place) in s.places.iter().enumerate() {
                row(ui, place, "", |ui| {
                    if ui.button(t("Remove")).clicked() {
                        remove = Some(i);
                    }
                });
            }
            ui.horizontal(|ui| {
                let field = ui.add(field(&mut self.place).hint_text(t("Address or network")).desired_width(240.0));
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(t("Add")).clicked() || enter {
                    let typed = self.place.trim().to_string();
                    self.place_error = parse_place(&typed).is_none();
                    if !self.place_error {
                        if !s.places.contains(&typed) {
                            s.places.push(typed);
                        }
                        self.place.clear();
                    }
                }
            });
            if self.place_error {
                ui.label(RichText::new(t("Type four numbers, or three and a star.")).color(p.bad));
            }
        });
        if let Some(i) = remove {
            s.places.remove(i);
        }
        section(ui, t("Updates"), |ui| {
            switch_row(ui, &mut s.check_updates, t("Check when starting"), t("Asks GitHub for the newest version of OpenAurga."));
            let about = match &self.update {
                _ if self.checking_update => t("Checking").into(),
                None => String::new(),
                Some(Ok(Release::Newer(v))) => tf!("Version {version} is available.", version = v),
                Some(Ok(Release::UpToDate)) => t("This is the newest version.").into(),
                Some(Ok(Release::None)) => t("No version has been published yet.").into(),
                Some(Err(e)) => tf!("Couldn't check: {reason}", reason = e),
            };
            row(ui, &format!("OpenAurga {}", self.version), &about, |ui| {
                if ui.add_enabled(!self.checking_update, egui::Button::new(t("Check now"))).clicked() {
                    self.asked = true;
                    self.actions.push(Action::CheckUpdate);
                }
                if matches!(self.update, Some(Ok(Release::Newer(_)))) && ui.button(t("Update")).clicked() {
                    self.offer = true;
                }
            });
        });
        section(ui, t("Troubleshooting"), |ui| {
            switch_row(ui, &mut s.log, t("Keep a log"), t("Never holds passcodes, typed text or pictures."));
            row(ui, t("Log file"), "", |ui| {
                if ui.button(t("Show in folder")).clicked() {
                    self.actions.push(Action::OpenLog);
                }
            });
        });
        let mut reset = false;
        section(ui, t("Reset"), |ui| {
            row(ui, t("Reset all settings"), t("Your devices and their passcodes stay."), |ui| {
                reset = ui.button(t("Reset")).clicked();
            });
        });
        if reset {
            self.open(Dialog::Reset);
        }
        if self.settings.places != before.places {
            self.actions.push(Action::Search);
        }
        if self.settings.language != before.language {
            self.use_language();
        }
        if self.settings != before {
            self.actions.push(Action::Changed);
        }
    }

    fn help(&mut self, ui: &mut Ui) {
        let p = of(ui);
        ui.heading(t("Help"));
        ui.add_space(8.0);
        section(ui, t("While connected"), |ui| {
            for (keys, what) in [
                (t("Ctrl + right-click"), t("Open the menu. In relative mouse mode this also frees your pointer.")),
                (t("Ctrl + Alt + Enter"), t("Full screen on or off")),
                (t("Ctrl + Alt + End"), t("Send Ctrl+Alt+Del")),
            ] {
                ui.horizontal(|ui| {
                    let keys = egui::Label::new(RichText::new(keys).family(look::bold()));
                    ui.allocate_ui_with_layout(vec2(170.0, 20.0), if text::right_to_left() { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }, |ui| {
                        ui.set_min_width(170.0);
                        ui.add(keys);
                    });
                    ui.add(egui::Label::new(what).wrap());
                });
            }
            ui.label(RichText::new(t("In full screen, the Windows key and Alt+Tab go to the connected computer.")).color(p.quiet));
        });
        section(ui, t("If something isn't right"), |ui| {
            for (problem, answer) in [
                (t("The AURGA isn't found"), t("Check that it has power and is on your network, then add it by its address. If it's new, or not on your Wi-Fi yet, choose \"Set up by Bluetooth\".")),
                (t("Getting into the BIOS"), t("Restart the computer, then choose its key under \"Keep pressing\" in the menu.")),
                (t("The pointer stops short of the edges"), t("Turn on \"Cut off black bars\". If a film is playing, turn it off instead.")),
                (t("The picture is slow or breaks up"), t("Choose Automatic or a lower network bandwidth in the menu, or move the AURGA closer to the router.")),
                (t("Typed text is missing letters"), t("The AURGA types text on the connected computer and only knows plain English characters.")),
            ] {
                ui.label(RichText::new(problem).family(look::bold()));
                ui.add(egui::Label::new(RichText::new(answer).color(p.quiet)).wrap());
                ui.add_space(4.0);
            }
        });
        section(ui, t("About"), |ui| {
            ui.add(
                egui::Label::new(tf!(
                    "OpenAurga {version}. An independent client for AURGA Viewer, not made or supported by AURGA. It works on your local network and doesn't use an AURGA account.",
                    version = self.version
                ))
                .wrap(),
            );
            ui.add(
                egui::Label::new([
                    t("Copyright © 2026 the OpenAurga contributors. This is free software under the GNU General Public License version 3, and comes with no warranty. You may share and change it under that licence if you credit OpenAurga."),
                    t("The files that come with the program have the details."),
                ].join(" "))
                .wrap(),
            );
            ui.add(egui::Label::new(tf!("Source code: {address}", address = "github.com/yotoprules/OpenAurga")).wrap());
        });
    }

    fn show_dialog(&mut self, ui: &mut Ui) {
        let Some(mut dialog) = self.dialog.take() else { return };
        let p = of(ui);
        let focus = std::mem::take(&mut self.focus);
        let enter = !focus && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let title_of = |s: &Settings, i: usize| s.devices.get(i).map_or("AURGA", |d| d.title()).to_string();
        // `keep` is whether the dialog stays open after this frame.
        let mut keep = true;
        let frame = egui::Frame::popup(ui.style()).inner_margin(24.0).corner_radius(14.0);
        let modal = egui::Modal::new(egui::Id::unique("dialog")).frame(frame).show(ui.ctx(), |ui| {
            ui.set_width(380.0);
            ui.with_layout(look::down(), |ui| match &mut dialog {
                Dialog::Passcode { device, text, remember, show, error } => {
                    title(ui, &tf!("Passcode for {name}", name = title_of(&self.settings, *device)));
                    let r = ui.add(field(text).password(!*show).char_limit(MAX_PASSCODE).desired_width(f32::INFINITY));
                    if focus {
                        r.request_focus();
                    }
                    if let Some(e) = error {
                        ui.label(RichText::new(e.as_str()).color(p.bad));
                    }
                    ui.checkbox(show, t("Show the passcode"));
                    ui.checkbox(remember, t("Remember it on this device"));
                    let ready = !text.is_empty();
                    match buttons(ui, t("Connect"), ready, enter) {
                        Choice::Yes => {
                            keep = false;
                            self.connect(*device, std::mem::take(text), *remember);
                        }
                        Choice::No => keep = false,
                        Choice::None => {}
                    }
                }
                Dialog::Connecting { device } => {
                    title(ui, &tf!("Connecting to {name}", name = title_of(&self.settings, *device)));
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(20.0).color(p.accent_text));
                        ui.label(RichText::new(t("This usually takes a second.")).color(p.quiet));
                    });
                    ui.add_space(10.0);
                    ui.with_layout(look::from_end(Align::Min), |ui| {
                        if ui.button(t("Cancel")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Add { text, error } => {
                    title(ui, t("Add by address"));
                    ui.add(egui::Label::new(RichText::new(t("Your router's list of devices shows the AURGA's address.")).color(p.quiet)).wrap());
                    let r = ui.add(field(text).hint_text("192.168.1.20").desired_width(f32::INFINITY));
                    if focus {
                        r.request_focus();
                    }
                    if let Some(e) = error {
                        ui.label(RichText::new(*e).color(p.bad));
                    }
                    match buttons(ui, t("Add"), !text.trim().is_empty(), enter) {
                        Choice::Yes => match text.trim().parse::<std::net::Ipv4Addr>() {
                            Err(_) => *error = Some(t("Type the address as four numbers, such as 192.168.1.20.")),
                            Ok(ip) if self.settings.devices.iter().any(|d| d.ip == ip.to_string()) => {
                                *error = Some(t("That address is already in the list."));
                            }
                            Ok(ip) => {
                                keep = false;
                                self.settings.devices.push(SavedDevice { ip: ip.to_string(), ..Default::default() });
                                self.actions.extend([Action::Changed, Action::Search]);
                            }
                        },
                        Choice::No => keep = false,
                        Choice::None => {}
                    }
                }
                Dialog::Rename { device, text } => {
                    title(ui, t("Rename"));
                    ui.label(RichText::new(t("The name is only used in this app.")).color(p.quiet));
                    let r = ui.add(field(text).char_limit(40).desired_width(f32::INFINITY));
                    if focus {
                        r.request_focus();
                    }
                    match buttons(ui, t("Rename"), true, enter) {
                        Choice::Yes => {
                            keep = false;
                            let d = &mut self.settings.devices[*device];
                            let typed = text.trim();
                            d.nickname = if typed == d.name { String::new() } else { typed.into() };
                            self.actions.push(Action::Changed);
                        }
                        Choice::No => keep = false,
                        Choice::None => {}
                    }
                }
                Dialog::Wake { device, text, own } => {
                    title(ui, t("Wake a computer"));
                    let about = t("The AURGA sends a Wake on LAN signal to a computer on its network. That computer must have Wake on LAN turned on.");
                    ui.add(egui::Label::new(RichText::new(about).color(p.quiet)).wrap());
                    ui.radio_value(own, true, t("The computer set up in the AURGA's settings"));
                    ui.radio_value(own, false, t("Another computer, by its MAC address"));
                    let mac = parse_mac(text);
                    ui.add_enabled(!*own, field(text).hint_text("00:11:22:33:44:55").desired_width(f32::INFINITY));
                    if !*own && !text.is_empty() && mac.is_none() {
                        ui.label(RichText::new(t("A MAC address has twelve digits, 0 to 9 and A to F.")).color(p.quiet));
                    }
                    match buttons(ui, t("Wake"), *own || mac.is_some(), enter) {
                        Choice::Yes => {
                            keep = false;
                            if !*own {
                                self.settings.devices[*device].mac = text.trim().into();
                                self.actions.push(Action::Changed);
                            }
                            self.actions.push(Action::Wake { device: *device, mac: mac.filter(|_| !*own) });
                        }
                        Choice::No => keep = false,
                        Choice::None => {}
                    }
                }
                Dialog::Firmware { device, latest, ask_passcode, passcode, understood, install } => {
                    let build = |d: &Device| d.reply.get("build")?.parse::<u64>().ok();
                    let build = self.device_info(*device).and_then(build).unwrap_or(0);
                    let wrap = |t: &str, color| egui::Label::new(RichText::new(t).color(color)).wrap();
                    match install {
                        Some(Install::Going(step)) => {
                            title(ui, t("Installing firmware"));
                            let (what, percent) = match step {
                                Step::Downloading(n) => (t("Downloading it from aurga.com"), *n),
                                Step::Sending(n) => (t("Sending it to your AURGA"), *n),
                                Step::Installing(100) => (t("Waiting for your AURGA to come back"), 100),
                                Step::Installing(n) => (t("Your AURGA is installing it"), *n),
                            };
                            ui.label(what);
                            ui.add(egui::ProgressBar::new(f32::from(percent) / 100.0).fill(p.accent).desired_height(8.0));
                            ui.add(wrap(t("Keep the AURGA plugged in, and keep this app open."), p.bad));
                        }
                        Some(Install::Over(result)) => {
                            title(ui, if result.is_ok() { t("Firmware installed") } else { t("The firmware wasn't installed") });
                            match result {
                                Ok(n) => ui.add(wrap(&tf!("Your AURGA is back and runs build {n}.", n), p.good)),
                                Err(Failure::Before(why)) => {
                                    let why = match why {
                                        Problem::Passcode => t("the passcode wasn't accepted"),
                                        Problem::Other(e) => e.trim_end_matches(['.', '。', '।']),
                                    };
                                    ui.add(wrap(&tf!("It stopped before anything was sent: {reason}. Nothing was changed on your AURGA.", reason = why), p.text))
                                }
                                Err(Failure::Unclear(e)) => {
                                    title(ui, t("It isn't certain what happened"));
                                    ui.add(wrap(e, p.bad))
                                }
                            };
                            keep = !close_button(ui, enter);
                        }
                        None => {
                            title(ui, t("Firmware"));
                            ui.label(if build > 0 { tf!("Installed: build {build}", build) } else { t("The installed build isn't known.").into() });
                            let newer = match latest {
                                None => {
                                    ui.horizontal(|ui| {
                                        ui.add(egui::Spinner::new().size(16.0).color(p.quiet));
                                        ui.label(RichText::new(t("Asking aurga.com for the newest version")).color(p.quiet));
                                    });
                                    false
                                }
                                Some(Ok(n)) if *n > build && build > 0 => {
                                    ui.label(RichText::new(tf!("Newer firmware is available: build {n}", n)).family(look::bold()));
                                    true
                                }
                                Some(Ok(n)) if build == 0 => {
                                    ui.label(tf!("The newest is build {n}.", n));
                                    false
                                }
                                Some(Ok(_)) => {
                                    ui.label(RichText::new(t("Your AURGA is up to date.")).color(p.good));
                                    false
                                }
                                Some(Err(e)) => {
                                    ui.add(wrap(&tf!("Couldn't check: {reason}", reason = e), p.bad));
                                    false
                                }
                            };
                            if newer {
                                ui.add_space(4.0);
                                ui.label(RichText::new(t("This can break your AURGA")).family(look::bold()).color(p.bad));
                                ui.add(wrap(t(FIRMWARE_RISK), p.text));
                                ui.add(wrap(t(FIRMWARE_ADVICE), p.quiet));
                                if *ask_passcode {
                                    ui.add(field(passcode).password(true).hint_text(t("Passcode, if it has one")).char_limit(MAX_PASSCODE).desired_width(f32::INFINITY));
                                }
                                ui.checkbox(understood, t("I understand that my AURGA could stop working for good"));
                                let ready = *understood;
                                // Enter doesn't start this.
                                match buttons(ui, t("Install"), ready, false) {
                                    Choice::Yes => {
                                        // The page of this device would be out of date afterwards.
                                        self.close_settings();
                                        *install = Some(Install::Going(Step::Downloading(0)));
                                        self.actions.push(Action::InstallFirmware { device: *device, passcode: passcode.clone() });
                                    }
                                    Choice::No => keep = false,
                                    Choice::None => {}
                                }
                            } else {
                                keep = !close_button(ui, enter);
                            }
                        }
                    }
                }
                Dialog::Confirm { title: t, points, yes, busy, op } => {
                    title(ui, t);
                    for point in points.iter() {
                        ui.add(egui::Label::new(point.as_str()).wrap());
                    }
                    match buttons(ui, yes, true, enter && *op != Op::FactoryReset) {
                        Choice::Yes => {
                            keep = false;
                            self.go_ahead(op.clone(), std::mem::take(busy));
                        }
                        Choice::No => keep = false,
                        Choice::None => {}
                    }
                }
                Dialog::Join { join, hidden, secured, fixed, address, show, network, error } => {
                    match device::join_dialog(ui, join, *hidden, *secured, fixed, address, show, *network, error, focus, enter) {
                        Some(Some(j)) => {
                            keep = false;
                            let busy = tf!("Joining {name}, which can take half a minute", name = j.name);
                            self.go_ahead(Op::Join(j), busy);
                        }
                        Some(None) => keep = false,
                        None => {}
                    }
                }
                Dialog::Remove { device } => {
                    title(ui, &tf!("Remove {name}?", name = title_of(&self.settings, *device)));
                    ui.add(egui::Label::new(t("Its name and passcode are forgotten. It appears again when a search finds it.")).wrap());
                    match buttons(ui, t("Remove"), true, enter) {
                        Choice::Yes => {
                            keep = false;
                            self.settings.devices.remove(*device);
                            self.actions.push(Action::Changed);
                        }
                        Choice::No => keep = false,
                        Choice::None => {}
                    }
                }
                Dialog::Update { version, progress } => keep = self.update_dialog(ui, version, progress),
                Dialog::Reset => {
                    title(ui, t("Reset all settings?"));
                    ui.add(egui::Label::new(t("All settings of this app go back to how they started, including the places to search.")).wrap());
                    match buttons(ui, t("Reset"), true, enter) {
                        Choice::Yes => {
                            keep = false;
                            let devices = std::mem::take(&mut self.settings.devices);
                            self.settings = Settings { devices, ..Default::default() };
                            self.use_language();
                            self.actions.push(Action::Changed);
                            self.notify(t("Settings reset."));
                        }
                        Choice::No => keep = false,
                        Choice::None => {}
                    }
                }
                Dialog::Message { title: t, text } => {
                    title(ui, t);
                    ui.add(egui::Label::new(text.as_str()).wrap());
                    keep = !close_button(ui, enter);
                }
            });
        });
        let connecting = matches!(dialog, Dialog::Connecting { .. });
        // A click beside the dialog must not throw away a login that is under way.
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let installing = matches!(
            dialog,
            Dialog::Firmware { install: Some(Install::Going(_)), .. } | Dialog::Update { progress: Progress::Going(..), .. }
        );
        if !installing && if connecting { escape } else { modal.should_close() } {
            keep = false;
        }
        if self.dialog.is_some() {
            return; // A choice opened the next dialog.
        }
        if keep {
            self.dialog = Some(dialog);
        } else if connecting {
            self.attempt = None;
            self.actions.push(Action::CancelConnect);
        }
    }

    /// Returns whether the dialog stays open.
    fn update_dialog(&mut self, ui: &mut Ui, version: &str, progress: &mut Progress) -> bool {
        let p = of(ui);
        let mut keep = true;
        match progress {
            Progress::Asking => {
                title(ui, &tf!("OpenAurga {version} is available", version));
                let how = if self.can_update {
                    t("It is downloaded from GitHub and installed, and then OpenAurga starts again. Your devices and settings stay.")
                } else {
                    t("This copy can't update itself, so the page with the downloads opens in your browser.")
                };
                ui.label(RichText::new(tf!("You have {version}.", version = self.version)).color(p.quiet));
                ui.add(egui::Label::new(how).wrap());
                if ui.link(t("What's new")).clicked() {
                    self.actions.push(Action::OpenUpdate(version.into()));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(t("Skip this version")).clicked() {
                        keep = false;
                        self.settings.skip_update = version.into();
                        self.actions.push(Action::Changed);
                    }
                    // Enter doesn't start this, because the question comes up by itself.
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if primary(ui, if self.can_update { t("Update") } else { t("Download") }).clicked() {
                            self.start_update(version, progress, &mut keep);
                        }
                        if ui.button(t("Later")).clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Progress::Going(going, step) => {
                title(ui, &tf!("Updating to {version}", version));
                let (what, percent) = match step {
                    update::Step::Downloading(n) => (t("Downloading it from GitHub"), *n),
                    update::Step::Installing => (t("Installing it. OpenAurga then starts again."), 100),
                };
                ui.label(what);
                ui.add(egui::ProgressBar::new(f32::from(percent) / 100.0).fill(p.accent).desired_height(8.0));
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    let can = *step != update::Step::Installing;
                    if ui.add_enabled(can, egui::Button::new(t("Cancel"))).clicked() {
                        keep = !going.cancel();
                    }
                });
            }
            Progress::Failed(why) => {
                title(ui, t("The update wasn't installed"));
                ui.add(egui::Label::new(RichText::new(tf!("It stopped: {reason}", reason = why)).color(p.bad)).wrap());
                ui.add(egui::Label::new(tf!("You still have version {version}. You can also download the new one yourself.", version = self.version)).wrap());
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if primary(ui, t("Try again")).clicked() {
                        self.start_update(version, progress, &mut keep);
                    }
                    if ui.button(t("Open the download page")).clicked() {
                        keep = false;
                        self.actions.push(Action::OpenUpdate(version.into()));
                    }
                    if ui.button(t("Close")).clicked() {
                        keep = false;
                    }
                });
            }
        }
        keep
    }

    fn start_update(&mut self, version: &str, progress: &mut Progress, keep: &mut bool) {
        if !self.can_update {
            *keep = false;
            return self.actions.push(Action::OpenUpdate(version.into()));
        }
        let going = Going::default();
        self.actions.push(Action::InstallUpdate { version: version.into(), going: going.clone() });
        *progress = Progress::Going(going, update::Step::Downloading(0));
    }

    fn show_notice(&mut self, ui: &mut Ui) {
        let Some((text, since)) = &self.notice else { return };
        let Some(left) = NOTICE_TIME.checked_sub(since.elapsed()) else {
            self.notice = None;
            return;
        };
        ui.ctx().request_repaint_after(left);
        egui::Area::new(egui::Id::unique("notice"))
            .anchor(egui::Align2::CENTER_BOTTOM, vec2(if text::right_to_left() { -98.0 } else { 98.0 }, -22.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                let dark = Color32::from_rgb(0x2c, 0x2c, 0x3a);
                egui::Frame::new().fill(dark).corner_radius(10.0).inner_margin(egui::Margin::symmetric(18, 11)).show(ui, |ui| {
                    ui.label(RichText::new(text).color(Color32::WHITE));
                });
            });
    }
}

enum Choice {
    Yes,
    No,
    None,
}

fn title(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).family(look::bold()).size(18.0)).wrap());
    ui.add_space(4.0);
}

fn field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(egui::Margin::symmetric(10, 8))
}

fn buttons(ui: &mut Ui, yes: &str, ready: bool, enter: bool) -> Choice {
    ui.add_space(10.0);
    ui.with_layout(look::from_end(Align::Min), |ui| {
        let clicked = ui.add_enabled_ui(ready, |ui| primary(ui, yes)).inner.clicked();
        if ui.button(t("Cancel")).clicked() {
            Choice::No
        } else if clicked || (enter && ready) {
            Choice::Yes
        } else {
            Choice::None
        }
    })
    .inner
}

fn close_button(ui: &mut Ui, enter: bool) -> bool {
    ui.add_space(10.0);
    ui.with_layout(look::from_end(Align::Min), |ui| primary(ui, t("Close")).clicked()).inner || enter
}

fn primary(ui: &mut Ui, text: &str) -> egui::Response {
    let p = of(ui);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (v, fill) in [(&mut w.inactive, p.accent), (&mut w.hovered, p.accent_hover), (&mut w.active, p.accent_hover)] {
            v.weak_bg_fill = fill;
            v.bg_stroke = Stroke::NONE;
            v.fg_stroke.color = Color32::WHITE;
        }
        ui.add(egui::Button::new(RichText::new(text).family(look::bold()).color(Color32::WHITE)).min_size(vec2(96.0, 34.0)))
    })
    .inner
}

fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = of(ui);
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.edge))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn section(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    ui.label(RichText::new(name).family(look::bold()).color(of(ui).quiet));
    card(ui, add);
    ui.add_space(8.0);
}

/// A name with an explanation on the left and its control on the right.
fn row(ui: &mut Ui, name: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    let p = of(ui);
    ui.horizontal(|ui| {
        let width = ui.available_width();
        ui.with_layout(look::down(), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.set_width((width * 0.58).max(160.0));
            if about.is_empty() {
                ui.add_space(6.0);
            }
            ui.label(name);
            if !about.is_empty() {
                ui.add(egui::Label::new(RichText::new(about).color(p.quiet).small()).wrap());
            }
        });
        ui.with_layout(look::from_end(Align::Center), control);
    });
}

fn switch_row(ui: &mut Ui, on: &mut bool, name: &str, about: &str) {
    row(ui, name, about, |ui| {
        let p = of(ui);
        let (r, mut response) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
        if response.clicked() {
            *on = !*on;
            response.mark_changed();
        }
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, name));
        let t = ui.ctx().animate_bool_responsive(response.id, *on);
        let fill = if *on { p.accent } else { p.card };
        let edge = if *on { p.accent } else { p.quiet };
        ui.painter().rect(r, 12.0, fill, Stroke::new(1.5, edge), StrokeKind::Inside);
        let x = egui::lerp(r.left() + 12.0..=r.right() - 12.0, t);
        ui.painter().circle_filled(egui::pos2(x, r.center().y), 7.0, if *on { Color32::WHITE } else { p.quiet });
        focus_ring(ui, &response, r, 12.0);
    });
}

fn focus_ring(ui: &Ui, response: &egui::Response, r: Rect, round: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(r.expand(2.0), round + 2.0, Stroke::new(2.0, of(ui).accent_text), StrokeKind::Outside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openaurga_client::discover::Reply;

    pub(crate) fn device(id: &str, ip: &str) -> Device {
        let reply = format!("mds=\"Box\" id=\"{id}\" secured=\"1\" version=\"5.0.0.0\" build=\"4\"");
        Device { ip: ip.parse().unwrap(), reply: Reply::parse(reply.as_bytes()).unwrap() }
    }

    pub(crate) fn screens(devices: Vec<SavedDevice>) -> Screens {
        Screens::new(Settings { devices, ..Default::default() }, "test")
    }

    #[test]
    fn a_search_updates_known_devices_and_adds_new_ones() {
        let mut s = screens(vec![
            SavedDevice { id: "aa".into(), ip: "10.0.0.1".into(), nickname: "Mine".into(), ..Default::default() },
            SavedDevice { ip: "10.0.0.2".into(), ..Default::default() },
        ]);
        let found = || vec![device("aa", "10.0.0.9"), device("bb", "10.0.0.2"), device("cc", "10.0.0.3")];
        assert!(s.search_done(found()));
        let list: Vec<_> = s.settings.devices.iter().map(|d| (&*d.id, &*d.ip, d.title())).collect();
        assert_eq!(list, [("aa", "10.0.0.9", "Mine"), ("bb", "10.0.0.2", "Box"), ("cc", "10.0.0.3", "Box")]);
        assert!(!s.search_done(found()));
        assert!(s.device_info(1).is_some());
        s.search_done(Vec::new());
        assert!(s.device_info(1).is_none() && s.settings.devices.len() == 3);
    }

    #[test]
    fn a_passcode_is_only_kept_once_accepted() {
        let mut s = screens(Vec::new());
        s.search_done(vec![device("aa", "10.0.0.1")]);
        s.start_connecting(0);
        // First without one, because the AURGA may have none.
        assert_eq!(s.actions, [Action::Connect { device: 0, passcode: String::new() }]);
        s.passcode_needed(false);
        assert!(matches!(&s.dialog, Some(Dialog::Passcode { error: None, remember: true, .. })));
        s.connect(0, "bad".into(), true);
        s.passcode_needed(true);
        assert!(matches!(&s.dialog, Some(Dialog::Passcode { error: Some(_), .. })));
        assert_eq!(s.settings.devices[0].passcode, None);
        s.connect(0, "good".into(), true);
        s.connected();
        assert_eq!(s.settings.devices[0].passcode.as_deref(), Some("good"));
        s.start_connecting(0);
        assert_eq!(s.actions.last(), Some(&Action::Connect { device: 0, passcode: "good".into() }));
        s.connect(0, "good".into(), false);
        s.connected();
        assert_eq!(s.settings.devices[0].passcode, None);
    }

    pub(crate) fn draw(s: &mut Screens) {
        thread_local!(static CONTEXT: egui::Context = {
            let ctx = egui::Context::default();
            look::install(&ctx, None);
            ctx
        });
        let screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 600.0)));
        let input = egui::RawInput { screen_rect, ..Default::default() };
        let mut out = CONTEXT.with(|c| c.run_ui(input, |ui| drop(s.show(ui))));
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());
    }

    #[test]
    fn a_new_version_is_offered_once_and_not_in_the_way() {
        let newer = || Ok(Release::Newer("9.0.0".into()));
        let offered = |s: &Screens| matches!(&s.dialog, Some(Dialog::Update { .. }));
        let mut s = screens(Vec::new());
        s.open(Dialog::Reset);
        s.update_checked(newer());
        draw(&mut s);
        assert!(matches!(s.dialog, Some(Dialog::Reset)));
        s.dialog = None;
        s.page = Page::Nearby;
        s.offer_update();
        assert!(!offered(&s));
        s.page = Page::Devices;
        draw(&mut s);
        assert!(offered(&s));
        s.dialog = None;
        draw(&mut s);
        assert!(!offered(&s));
        // A skipped version only comes up when the user asks.
        s.settings.skip_update = "9.0.0".into();
        s.update_checked(newer());
        draw(&mut s);
        assert!(!offered(&s));
        s.asked = true;
        s.update_checked(newer());
        draw(&mut s);
        assert!(offered(&s));
    }

    #[test]
    fn reports_of_a_cancelled_update_are_ignored() {
        let mut s = screens(Vec::new());
        let (old, new) = (Going::default(), Going::default());
        let step = update::Step::Downloading(1);
        s.open(Dialog::Update { version: "9.0.0".into(), progress: Progress::Going(new.clone(), step) });
        s.update_failed(&old, "x".into());
        s.update_step(&old, update::Step::Installing);
        assert!(matches!(&s.dialog, Some(Dialog::Update { progress: Progress::Going(_, now), .. }) if *now == step));
        assert!(!s.installing());
        s.update_step(&new, update::Step::Installing);
        assert!(s.installing());
        s.update_failed(&new, "x".into());
        assert!(!s.installing());
    }

    #[test]
    fn every_page_and_dialog_draws() {
        let mut s = screens(Vec::new());
        draw(&mut s);
        s.search_done(vec![device("aa", "10.0.0.1")]);
        s.update_checked(Ok(Release::Newer("9.0.0".into())));
        for page in [Page::Devices, Page::Settings, Page::Help] {
            s.page = page;
            draw(&mut s);
        }
        let text = String::new;
        let firmware = |install| Dialog::Firmware {
            device: 0,
            latest: Some(Ok(5)),
            ask_passcode: true,
            passcode: String::new(),
            understood: false,
            install,
        };
        for d in [
            Dialog::Passcode { device: 0, text: text(), remember: true, show: false, error: Some("x".into()) },
            Dialog::Connecting { device: 0 },
            Dialog::Add { text: text(), error: Some("x") },
            Dialog::Rename { device: 0, text: text() },
            Dialog::Wake { device: 0, text: "1".into(), own: false },
            firmware(None),
            firmware(Some(Install::Going(Step::Sending(5)))),
            firmware(Some(Install::Over(Err(Failure::Before(Problem::Passcode))))),
            firmware(Some(Install::Over(Err(Failure::Unclear("x".into()))))),
            Dialog::Confirm { title: text(), points: vec!["x".into()], yes: "Save", busy: text(), op: Op::Restart },
            Dialog::Join {
                join: Join::default(),
                hidden: true,
                secured: true,
                fixed: Some(true),
                address: FixedAddress::default(),
                show: false,
                network: true,
                error: Some("x"),
            },
            Dialog::Remove { device: 0 },
            Dialog::Update { version: "9.0.0".into(), progress: Progress::Asking },
            Dialog::Update { version: "9.0.0".into(), progress: Progress::Going(Going::default(), update::Step::Downloading(5)) },
            Dialog::Update { version: "9.0.0".into(), progress: Progress::Failed("x".into()) },
            Dialog::Reset,
            Dialog::Message { title: text(), text: text() },
        ] {
            s.open(d);
            draw(&mut s);
            draw(&mut s);
            assert!(s.dialog.is_some());
        }
    }
}
