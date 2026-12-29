//! The pages that find an AURGA over Bluetooth and change its own settings.

use super::*;
use openaurga_bluetooth::{Found, Search};
use openaurga_client::manage::{
    self, join_problem, region, regions, tidy_mac, Channel, FixedAddress, Info, Join, Manager, Op, Outcome, Problem, Report,
};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

/// What the pages need from the program around them.
#[derive(Clone)]
pub struct Host {
    /// Has the interface drawn again. Called from other threads.
    pub wake: Arc<dyn Fn() + Send + Sync>,
    pub log: fn(&str),
}

impl Default for Host {
    fn default() -> Self {
        Self { wake: Arc::new(|| {}), log: |_| {} }
    }
}

type Heard = Arc<Mutex<Option<Result<Vec<Found>, String>>>>;

/// A search for devices over Bluetooth, while its page is open.
pub(super) struct Nearby {
    search: Option<Search>,
    heard: Heard,
    list: Vec<Found>,
    problem: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Way {
    Network(IpAddr),
    Bluetooth(String),
}

enum Stage {
    Opening,
    Passcode { wrong: bool },
    Failed(String),
    Ready,
}

/// The device whose settings are open.
pub(super) struct Opened {
    title: String,
    id: String,
    way: Way,
    manager: Manager,
    stage: Stage,
    /// The one that the device takes.
    passcode: String,
    typed: String,
    remember: bool,
    info: Info,
    /// The settings as the user has changed them.
    edit: manage::Settings,
    port: String,
    show_passcode: bool,
    show_password: bool,
    networks: Option<Vec<manage::Network>>,
    wireguard: String,
    /// What is going on, in words for the user.
    busy: Option<String>,
    error: Option<String>,
}

impl Opened {
    fn order(&mut self, op: Op, busy: impl Into<String>) {
        self.busy = Some(busy.into());
        self.error = None;
        self.manager.order(op, None);
    }

    fn take(&mut self, info: Info) {
        self.edit = info.settings.clone();
        self.port = if self.edit.wake_port == 0 { String::new() } else { self.edit.wake_port.to_string() };
        self.info = info;
    }

    /// The settings as they would be sent.
    fn wanted(&self) -> manage::Settings {
        let mut s = self.edit.clone();
        s.name = s.name.trim().into();
        // One with a mistake stays as it is, so that the check finds it.
        if parse_mac(&s.wake_mac).is_some() && s.wake_mac != self.info.settings.wake_mac {
            s.wake_mac = tidy_mac(&s.wake_mac);
        }
        s.wake_port = self.port.trim().parse().unwrap_or(0);
        s
    }

    fn problem(&self) -> Option<&'static str> {
        let port = self.port.trim();
        if !port.is_empty() && port.parse::<u16>().is_err() {
            return Some(t("The port needs to be a number up to 65535."));
        }
        manage::problem(&self.wanted())
    }
}

pub(super) fn risks(before: &manage::Settings, after: &manage::Settings) -> Vec<String> {
    let mut all = Vec::new();
    if before.passcode != after.passcode {
        all.push(if after.passcode.is_empty() {
            t("The passcode is removed. Everyone on the same network can then see and control the connected computer.").into()
        } else {
            t("The new passcode counts from now on, for every app and device that connects. Make a note of it, because this app can't recover a forgotten one.").to_string()
        });
    }
    if before.hotspot_password != after.hotspot_password {
        all.push(if after.hotspot_password.is_empty() {
            t("The hotspot is open, so anyone nearby can join it.").into()
        } else {
            t("Everything that uses the AURGA's hotspot needs its new password.").to_string()
        });
    }
    if before.name != after.name {
        all.push(tf!("The AURGA's hotspot is then called \"{name}\".", name = after.name));
    }
    if !before.hotspot_auto_off && after.hotspot_auto_off {
        all.push(t("The hotspot turns off while the AURGA is on your Wi-Fi, so only Wi-Fi and Bluetooth are left to reach it.").into());
    }
    if (&before.name, &before.hotspot_password, &before.country) != (&after.name, &after.hotspot_password, &after.country) {
        all.push(t("The AURGA restarts, which takes about a minute.").into());
    }
    all
}

impl Screens {
    pub fn set_host(&mut self, host: Host) {
        self.host = host;
    }

    // Bluetooth search

    pub(super) fn open_nearby(&mut self) {
        let heard = Heard::default();
        let (to, wake) = (heard.clone(), self.host.wake.clone());
        let search = Search::start(move |r| {
            *to.lock().unwrap() = Some(r);
            wake();
        });
        self.nearby = Some(Nearby { search: Some(search), heard, list: Vec::new(), problem: None });
        self.page = Page::Nearby;
    }

    pub(super) fn nearby(&mut self, ui: &mut Ui) {
        let p = of(ui);
        let mut back = false;
        let mut again = false;
        let mut chosen = None;
        let Some(n) = &mut self.nearby else { return self.page = Page::Devices };
        match n.heard.lock().unwrap().take() {
            Some(Ok(list)) => n.list = list,
            Some(Err(e)) => {
                (self.host.log)(&format!("bluetooth: {e}"));
                n.problem = Some(e);
                n.search = None;
            }
            None => {}
        }
        ui.horizontal(|ui| {
            back = ui.button(t("Back")).clicked();
            ui.heading(t("Set up by Bluetooth"));
            if n.search.is_some() {
                ui.add(egui::Spinner::new().size(16.0).color(p.quiet));
            }
        });
        ui.add_space(8.0);
        let about = t("Use this for a new AURGA, or for one that isn't on your Wi-Fi. It needs power and has to be in the same room.");
        ui.add(egui::Label::new(RichText::new(about).color(p.quiet)).wrap());
        ui.add_space(12.0);
        for f in &n.list {
            card(ui, |ui| {
                let name = if f.name.is_empty() { "AURGA" } else { &f.name };
                let strength = match f.signal {
                    -60.. => t("Strong signal"),
                    -80..-60 => t("Good signal"),
                    _ => t("Weak signal, move closer"),
                };
                let known = self.settings.devices.iter().find(|d| d.id.eq_ignore_ascii_case(&f.advert.id));
                let about = known.map_or(strength.to_string(), |d| format!("{strength}\n{}", tf!("In your list as {name}", name = d.title())));
                row(ui, name, &about, |ui| {
                    if primary(ui, t("Settings")).clicked() {
                        chosen = Some(f.clone());
                    }
                });
            });
            ui.add_space(4.0);
        }
        if let Some(e) = &n.problem {
            card(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(e).color(p.bad)).wrap());
                again = ui.button(t("Try again")).clicked();
            });
        } else if n.list.is_empty() {
            card(ui, |ui| {
                ui.label(t("Looking for an AURGA nearby"));
                let about = t("If none appears, unplug the AURGA, plug it in again and wait a minute. Close the official app, because only one app can be connected at a time.");
                ui.add(egui::Label::new(RichText::new(about).color(p.quiet)).wrap());
            });
        }
        if let Some(f) = chosen {
            self.nearby = None;
            let known = self.settings.devices.iter().find(|d| d.id.eq_ignore_ascii_case(&f.advert.id));
            let passcode = known.and_then(|d| d.passcode.clone()).unwrap_or_default();
            let title = if f.name.is_empty() { "AURGA".into() } else { f.name };
            self.open_settings(title, f.advert.id, Way::Bluetooth(f.address), passcode);
        } else if again {
            self.open_nearby();
        } else if back {
            self.nearby = None;
            self.page = Page::Devices;
        }
    }

    // The device's settings

    pub(super) fn open_saved(&mut self, i: usize) {
        let d = self.settings.devices[i].clone();
        match d.ip.parse() {
            Ok(ip) => self.open_settings(d.title().into(), d.id.clone(), Way::Network(ip), d.passcode.unwrap_or_default()),
            Err(_) => self.failed(t("This AURGA's address isn't valid.")),
        }
    }

    fn open_settings(&mut self, title: String, id: String, way: Way, passcode: String) {
        let to = way.clone();
        let open = move || match to {
            Way::Network(ip) => Ok(Box::new(manage::Direct(ip)) as Box<dyn Channel>),
            Way::Bluetooth(address) => openaurga_bluetooth::open(&address),
        };
        let manager = Manager::start(open, passcode.clone(), self.host.wake.clone());
        manager.order(Op::Load, None);
        self.opened = Some(Opened {
            title,
            id,
            way,
            manager,
            stage: Stage::Opening,
            passcode,
            typed: String::new(),
            remember: true,
            info: Info::default(),
            edit: manage::Settings::default(),
            port: String::new(),
            show_passcode: false,
            show_password: false,
            networks: None,
            wireguard: String::new(),
            busy: None,
            error: None,
        });
        self.page = Page::Device;
    }

    pub(super) fn close_settings(&mut self) {
        self.opened = None;
        self.page = Page::Devices;
    }

    /// The entry in the list for the device whose settings are open.
    fn opened_entry(&mut self) -> Option<&mut SavedDevice> {
        let o = self.opened.as_ref()?;
        let ip = match &o.way {
            Way::Network(ip) => ip.to_string(),
            Way::Bluetooth(_) => String::new(),
        };
        self.settings.devices.iter_mut().find(|d| match (o.id.is_empty(), d.id.is_empty()) {
            (false, false) => d.id.eq_ignore_ascii_case(&o.id),
            _ => !ip.is_empty() && d.ip == ip,
        })
    }

    /// Takes in what the device answered.
    pub(super) fn device_reports(&mut self) {
        while let Some(r) = self.opened.as_ref().and_then(|o| o.manager.report()) {
            let over_bluetooth = matches!(self.opened.as_ref().unwrap().way, Way::Bluetooth(_));
            let way = if over_bluetooth { "Bluetooth" } else { "the network" };
            match r {
                Report::Opened => (self.host.log)(&format!("device settings: connected over {way}")),
                Report::Closed(e) => {
                    (self.host.log)(&format!("device settings: no connection over {way}: {e}"));
                    self.opened.as_mut().unwrap().stage = Stage::Failed(e);
                }
                Report::Done { op, result, passcode } => {
                    let word = match &result {
                        Ok(_) => "done".into(),
                        Err(Problem::Passcode) => "wrong passcode".into(),
                        Err(Problem::Other(e)) => e.clone(),
                    };
                    (self.host.log)(&format!("device settings: {} over {way}: {word}", op.name()));
                    self.device_done(op, result, passcode);
                }
            }
        }
    }

    fn device_done(&mut self, op: Op, result: Result<Outcome, Problem>, passcode: String) {
        let Some(o) = &mut self.opened else { return };
        o.busy = None;
        let changed = std::mem::replace(&mut o.passcode, passcode.clone()) != passcode;
        let first = !matches!(o.stage, Stage::Ready);
        let over_bluetooth = matches!(o.way, Way::Bluetooth(_));
        let outcome = match result {
            Ok(x) => x,
            Err(Problem::Passcode) => {
                o.stage = Stage::Passcode { wrong: !o.passcode.is_empty() };
                self.focus = true;
                return;
            }
            Err(Problem::Other(e)) if first => return o.stage = Stage::Failed(e),
            Err(Problem::Other(e)) => return o.error = Some(e),
        };
        let remember = first && o.remember && !o.typed.is_empty();
        o.typed.clear();
        let title = o.title.clone();
        if changed || remember {
            if let Some(d) = self.opened_entry() {
                // One that the user chose not to keep isn't kept now either.
                if remember || d.passcode.is_some() {
                    d.passcode = Some(passcode).filter(|p| !p.is_empty());
                    self.actions.push(Action::Changed);
                }
            }
        }
        let o = self.opened.as_mut().unwrap();
        match (outcome, op) {
            (Outcome::Info(i), op) => {
                o.stage = Stage::Ready;
                if o.id.is_empty() {
                    o.id = i.id.clone();
                }
                o.take(i);
                match op {
                    Op::Save { .. } => self.notify(t("Saved on your AURGA.")),
                    Op::WireGuard(c) => {
                        o.wireguard.clear();
                        self.notify(if c.is_empty() { t("WireGuard is off.") } else { t("WireGuard is set up.") });
                    }
                    _ => {}
                }
            }
            (Outcome::Networks(n), _) => o.networks = Some(n),
            (Outcome::Joined(Some(ip)), Op::Join(j)) => {
                let text = tf!("{title} is on \"{name}\" now, with the address {ip}. If you are on the same network, you can connect.", title, ip, name = j.name);
                let new = SavedDevice { id: o.id.clone(), ip: ip.clone(), name: o.info.settings.name.clone(), ..Default::default() };
                match self.opened_entry() {
                    Some(d) => d.ip = ip,
                    None => self.settings.devices.push(new),
                }
                self.leave_settings(t("Connected to your Wi-Fi"), text);
            }
            (Outcome::Joined(_), Op::Join(j)) if over_bluetooth => {
                o.error = Some(tf!("the AURGA hasn't got onto \"{name}\". The password may be wrong, or the signal too weak", name = j.name));
            }
            (Outcome::Joined(_), Op::Join(j)) => {
                let there = tf!("{title} is switching to \"{name}\" and gets a new address there. It appears in the list again if you are on the same network.", title, name = j.name);
                let back = t("If it doesn't come back in two minutes, the password may be wrong: use \"Set up by Bluetooth\" or join the AURGA's own hotspot to try again.");
                let text = format!("{there}\n\n{back}");
                self.leave_settings(t("Switching networks"), text);
            }
            (_, Op::Forget { .. }) if over_bluetooth => o.order(Op::Load, t("Reading the settings")),
            (_, Op::Forget { name, .. }) => {
                let text = tf!("{title} leaves \"{name}\". You can still reach it by Bluetooth, or through its own hotspot.", title, name);
                self.leave_settings(t("Network forgotten"), text);
            }
            (_, Op::FactoryReset) => {
                if let Some(d) = self.opened_entry() {
                    d.passcode = None;
                }
                let text = tf!("{title} restarts with its factory settings. In about two minutes, use \"Set up by Bluetooth\" to connect it to your Wi-Fi again.", title);
                self.leave_settings(t("Resetting your AURGA"), text);
            }
            _ => {
                let text = tf!("{title} is restarting. It appears in the list again in about a minute.", title);
                self.leave_settings(t("Restarting your AURGA"), text);
            }
        }
    }

    fn leave_settings(&mut self, title: &str, text: String) {
        self.close_settings();
        self.actions.extend([Action::Changed, Action::Search]);
        self.open(Dialog::Message { title: title.into(), text });
    }

    fn confirm(&mut self, title: &str, points: Vec<String>, yes: &'static str, busy: &str, op: Op) {
        self.open(Dialog::Confirm { title: title.into(), points, yes, busy: busy.into(), op });
    }

    /// The user said yes.
    pub(super) fn go_ahead(&mut self, op: Op, busy: String) {
        if let Some(o) = &mut self.opened {
            o.order(op, busy);
        }
    }

    pub(super) fn device_page(&mut self, ui: &mut Ui) {
        let p = of(ui);
        let focus = self.dialog.is_none() && std::mem::take(&mut self.focus);
        let Some(o) = &mut self.opened else { return self.page = Page::Devices };
        let mut close = false;
        ui.horizontal(|ui| {
            close = ui.button(t("Back")).clicked();
            ui.add(egui::Label::new(RichText::new(&o.title).heading()).truncate());
        });
        let way = if matches!(o.way, Way::Network(_)) { t("Connected over the network") } else { t("Connected by Bluetooth") };
        match &mut o.stage {
            Stage::Opening => {
                ui.add_space(8.0);
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(18.0).color(p.accent_text));
                        ui.label(RichText::new(t("Connecting")).color(p.quiet));
                    });
                });
            }
            Stage::Failed(e) => {
                let e = e.clone();
                let mut again = false;
                ui.add_space(8.0);
                card(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(tf!("Couldn't open the settings: {reason}.", reason = e.trim_end_matches(['.', '。', '।']))).color(p.bad)).wrap());
                    again = ui.button(t("Try again")).clicked();
                });
                if again {
                    let (title, id, way, passcode) = (o.title.clone(), o.id.clone(), o.way.clone(), o.passcode.clone());
                    self.open_settings(title, id, way, passcode);
                }
            }
            Stage::Passcode { wrong } => {
                ui.add_space(8.0);
                let wrong = *wrong;
                card(ui, |ui| {
                    ui.label(if wrong { t("That passcode wasn't accepted.") } else { t("This AURGA asks for its passcode.") });
                    let r = ui.add(field(&mut o.typed).password(!o.show_passcode).char_limit(MAX_PASSCODE).desired_width(240.0));
                    if focus {
                        r.request_focus();
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.checkbox(&mut o.show_passcode, t("Show the passcode"));
                    ui.checkbox(&mut o.remember, t("Remember it on this device"));
                    let clicked = ui.add_enabled_ui(!o.typed.is_empty(), |ui| primary(ui, t("Continue"))).inner.clicked();
                    if (clicked || enter) && !o.typed.is_empty() {
                        o.stage = Stage::Opening;
                        o.manager.order(Op::Load, Some(o.typed.clone()));
                    }
                });
            }
            Stage::Ready => {
                let firmware = if o.info.build > 0 { format!(". {}", tf!("Firmware {build}", build = o.info.build)) } else { String::new() };
                ui.label(RichText::new(format!("{way}{firmware}")).color(p.quiet));
                ui.add_space(4.0);
                self.ready(ui);
            }
        }
        if close {
            self.close_settings();
        }
    }

    /// Stays in view at the bottom for as long as there is something to save.
    pub(super) fn save_bar(&mut self, ui: &mut Ui) {
        let p = of(ui);
        let Some(o) = self.opened.as_mut().filter(|o| matches!(o.stage, Stage::Ready) && o.busy.is_none()) else { return };
        let problem = o.problem();
        let (before, after) = (o.info.settings.clone(), o.wanted());
        if before == after && problem.is_none() {
            return;
        }
        let frame = egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.edge)).inner_margin(egui::Margin::symmetric(28, 12));
        let (mut save, mut undo) = (false, false);
        egui::Panel::bottom("save").show_separator_line(false).frame(frame).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(760.0));
            row(ui, t("Unsaved changes"), problem.unwrap_or(t("Nothing changes until you save.")), |ui| {
                save = ui.add_enabled_ui(problem.is_none(), |ui| primary(ui, t("Save"))).inner.clicked();
                undo = ui.button(t("Undo")).clicked();
            });
        });
        if undo {
            o.take(o.info.clone());
        } else if save {
            let risks = risks(&before, &after);
            let op = Op::Save { before, after };
            if risks.is_empty() {
                o.order(op, t("Saving"));
            } else {
                self.confirm(t("Save these changes?"), risks, t("Save"), t("Saving"), op);
            }
        }
    }

    fn ready(&mut self, ui: &mut Ui) {
        let p = of(ui);
        let o = self.opened.as_mut().unwrap();
        // What the user asked for in this frame. Carried out below, because the dialogs belong to `self`.
        let mut ask: Option<(&str, Vec<String>, &'static str, &str, Op)> = None;
        let mut join: Option<(Join, bool, bool)> = None;
        let mut firmware = false;
        if let Some(e) = &o.error {
            card(ui, |ui| ui.add(egui::Label::new(RichText::new(tf!("That didn't work: {reason}.", reason = e.trim_end_matches(['.', '。', '।']))).color(p.bad)).wrap()));
        }
        if let Some(b) = &o.busy {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(18.0).color(p.accent_text));
                    ui.label(b);
                });
            });
        }
        let info = o.info.clone();
        ui.add_enabled_ui(o.busy.is_none(), |ui| {
            section(ui, t("Wi-Fi network"), |ui| {
                let (name, about) = match (info.network.is_empty(), info.on_network()) {
                    (false, true) => (info.network.as_str(), tf!("Connected, with the address {ip}", ip = info.ip)),
                    (false, false) => (info.network.as_str(), t("Not connected at the moment").into()),
                    _ => (t("Not on a Wi-Fi network"), t("Choose yours to use the AURGA from every room.").into()),
                };
                row(ui, name, &about, |ui| {
                    if !info.network.is_empty() && ui.button(t("Forget")).clicked() {
                        let op = Op::Forget { name: info.network.clone(), station: info.station.clone() };
                        let text = t("The AURGA leaves this network. After that, you can only reach it by Bluetooth or through its own hotspot.");
                        ask = Some((t("Forget this network?"), vec![text.into()], t("Forget"), t("Forgetting the network"), op));
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(if o.networks.is_some() { t("Look again") } else { t("Choose a network") }).clicked() {
                        o.order(Op::Networks, t("Looking for Wi-Fi networks, which takes a few seconds"));
                    }
                    if ui.button(t("Hidden network")).clicked() {
                        join = Some((Join::default(), true, true));
                    }
                });
                if o.networks.as_ref().is_some_and(|n| n.is_empty()) {
                    ui.label(RichText::new(t("The AURGA sees no networks. Try again, or move it closer to the router.")).color(p.quiet));
                }
                for n in o.networks.iter().flatten() {
                    let band = if n.channel > 14 { "5 GHz" } else { "2.4 GHz" };
                                        let about = if n.secured {
                        tf!("Signal {percent}%, {band}", percent = n.signal, band)
                    } else {
                        tf!("Signal {percent}%, {band}, no password", percent = n.signal, band)
                    };
                    row(ui, &n.name, &about, |ui| {
                        if ui.button(t("Join")).clicked() {
                            let j = Join { name: n.name.clone(), station: n.station.clone(), ..Default::default() };
                            join = Some((j, false, n.secured));
                        }
                    });
                }
            });
            section(ui, t("Name and passcode"), |ui| {
                row(ui, t("Name"), t("Also the name of its hotspot."), |ui| {
                    ui.add(field(&mut o.edit.name).char_limit(manage::MAX_NAME).desired_width(220.0));
                });
                row(ui, t("Passcode"), t("4 to 16 characters. Leave it empty for no passcode."), |ui| {
                    ui.checkbox(&mut o.show_passcode, t("Show"));
                    ui.add(field(&mut o.edit.passcode).password(!o.show_passcode).char_limit(MAX_PASSCODE).desired_width(150.0));
                });
            });
            section(ui, t("The AURGA's own hotspot"), |ui| {
                row(ui, t("Password"), t("8 to 32 characters. Leave it empty for an open hotspot."), |ui| {
                    ui.checkbox(&mut o.show_password, t("Show"));
                    let edit = field(&mut o.edit.hotspot_password).password(!o.show_password);
                    ui.add(edit.char_limit(manage::MAX_HOTSPOT_PASSWORD).desired_width(150.0));
                });
                let here = region(&o.edit.country);
                row(ui, t("Country"), t("Decides which channels it may use."), |ui| {
                    let name = here.map_or(o.edit.country.as_str(), |r| t(r.name)).to_string();
                    egui::ComboBox::from_id_salt("country").width(220.0).selected_text(name).show_ui(ui, |ui| {
                        for (name, r) in regions() {
                            if ui.selectable_value(&mut o.edit.country, r.code.into(), name).clicked() && !r.channels.contains(&o.edit.channel) {
                                o.edit.channel = r.channels[0];
                            }
                        }
                    });
                });
                row(ui, t("Channel"), t("Another one can help if the picture stutters."), |ui| {
                    egui::ComboBox::from_id_salt("channel").selected_text(o.edit.channel.to_string()).show_ui(ui, |ui| {
                        for c in here.map_or(&[][..], |r| r.channels) {
                            ui.selectable_value(&mut o.edit.channel, *c, c.to_string());
                        }
                    });
                });
                if info.has_hotspot_auto_off() {
                    switch_row(ui, &mut o.edit.hotspot_auto_off, t("Turn off while on Wi-Fi"), t("Turns the hotspot off while the AURGA is on your network."));
                }
            });
            if info.has_wake() {
                section(ui, t("Wake on LAN"), |ui| {
                    row(ui, t("MAC address"), t("The computer that \"Wake a computer\" starts."), |ui| {
                        ui.add(field(&mut o.edit.wake_mac).hint_text("00:11:22:33:44:55").desired_width(180.0));
                    });
                    row(ui, t("Port"), t("Leave it empty for the usual one."), |ui| {
                        ui.add(field(&mut o.port).char_limit(5).desired_width(80.0));
                    });
                });
            }
            if info.has_usb_speed() {
                section(ui, t("Keyboard and mouse connection"), |ui| {
                    let about = t("USB 2.0 is smoother. USB 1.1 helps if the computer or its BIOS doesn't react to the keyboard.");
                    row(ui, t("USB mode"), about, |ui| {
                        for (speed, name) in [(1, "USB 2.0"), (0, "USB 1.1")] {
                            if ui.selectable_label(info.usb_speed == Some(speed), name).clicked() && info.usb_speed != Some(speed) {
                                let text = t("The AURGA restarts, which takes about a minute.");
                                ask = Some((t("Change the USB mode?"), vec![text.into()], t("Change"), t("Changing the USB mode"), Op::UsbSpeed(speed)));
                            }
                        }
                    });
                });
            }
            if info.has_maintenance() {
                section(ui, t("WireGuard"), |ui| {
                    let about = if info.wireguard { t("It is on.") } else { t("It is off. Paste a configuration to have the AURGA join a WireGuard network of your own.") };
                    ui.add(egui::Label::new(RichText::new(about).color(p.quiet)).wrap());
                    ui.add(egui::TextEdit::multiline(&mut o.wireguard).hint_text("[Interface]").desired_rows(4).desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        let fits = o.wireguard.contains("[Interface]") && o.wireguard.contains("[Peer]");
                        if ui.add_enabled(fits, egui::Button::new(t("Turn on with this"))).clicked() {
                            let op = Op::WireGuard(o.wireguard.trim().into());
                            o.order(op, t("Setting up WireGuard"));
                        }
                        if info.wireguard && ui.button(t("Turn off")).clicked() {
                            o.order(Op::WireGuard(String::new()), t("Turning WireGuard off"));
                        }
                    });
                });
            }
            section(ui, t("Maintenance"), |ui| {
                if matches!(o.way, Way::Network(_)) {
                    row(ui, t("Firmware"), &tf!("Build {build}", build = info.build), |ui| {
                        firmware = ui.button(t("Check for updates")).clicked();
                    });
                }
                if info.has_maintenance() {
                    row(ui, t("Restart the AURGA"), t("Takes about a minute."), |ui| {
                        if ui.button(t("Restart")).clicked() {
                            let text = t("Nobody can use it for about a minute. Its settings stay.");
                            ask = Some((t("Restart your AURGA?"), vec![text.into()], t("Restart"), t("Restarting"), Op::Restart));
                        }
                    });
                    row(ui, t("Factory settings"), t("Erases the AURGA's name, passcode and Wi-Fi network."), |ui| {
                        if ui.button(t("Reset")).clicked() {
                            let points = vec![
                                t("The AURGA forgets its name, its passcode, your Wi-Fi and everything else on this page. This can't be undone.").into(),
                                t("You then have to set it up again, by Bluetooth or through its hotspot.").into(),
                            ];
                            ask = Some((t("Erase all of the AURGA's settings?"), points, t("Erase"), t("Resetting"), Op::FactoryReset));
                        }
                    });
                }
            });
        });
        if let Some((title, points, yes, busy, op)) = ask {
            self.confirm(title, points, yes, busy, op);
        } else if let Some((join, hidden, secured)) = join {
            let network = matches!(o.way, Way::Network(_));
            let fixed = info.has_fixed_address().then_some(false);
            self.open(Dialog::Join { join, hidden, secured, fixed, address: FixedAddress::default(), show: false, network, error: None });
        } else if firmware {
            let passcode = o.passcode.clone();
            if let Some(ip) = self.opened_entry().map(|d| d.ip.clone()) {
                if let Some(i) = self.settings.devices.iter().position(|d| d.ip == ip) {
                    self.open_firmware(i, Some(passcode));
                }
            }
        }
    }

    // Firmware

    pub(super) fn open_firmware(&mut self, device: usize, passcode: Option<String>) {
        let secured = self.device_info(device).is_some_and(|d| d.reply.get("secured") == Some("1"));
        let known = passcode.or_else(|| self.settings.devices[device].passcode.clone());
        self.open(Dialog::Firmware {
            device,
            latest: None,
            ask_passcode: known.is_none() && secured,
            passcode: known.unwrap_or_default(),
            understood: false,
            install: None,
        });
        self.actions.push(Action::CheckFirmware);
    }

    pub fn firmware_step(&mut self, s: Step) {
        if let Some(Dialog::Firmware { install, .. }) = &mut self.dialog {
            *install = Some(Install::Going(s));
        }
    }

    pub fn firmware_done(&mut self, result: Result<u64, Failure>) {
        if let Some(Dialog::Firmware { install, .. }) = &mut self.dialog {
            *install = Some(Install::Over(result));
        }
    }

    /// Whether firmware or a new version of this program is being installed, so the program shouldn't close.
    pub fn installing(&self) -> bool {
        matches!(
            &self.dialog,
            Some(Dialog::Firmware { install: Some(Install::Going(_)), .. } | Dialog::Update { progress: Progress::Going(_, update::Step::Installing), .. })
        )
    }
}

/// The fields of the dialog that joins a Wi-Fi network. Returns what to send once the user confirms.
#[allow(clippy::too_many_arguments)]
pub(super) fn join_dialog(
    ui: &mut Ui,
    join: &mut Join,
    hidden: bool,
    secured: bool,
    fixed: &mut Option<bool>,
    a: &mut FixedAddress,
    show: &mut bool,
    network: bool,
    error: &mut Option<&'static str>,
    focus: bool,
    enter: bool,
) -> Option<Option<Join>> {
    let p = of(ui);
    title(ui, &if hidden { t("Join a hidden network").into() } else { tf!("Join {name}", name = join.name) });
    if hidden {
        let r = ui.add(field(&mut join.name).hint_text(t("Name of the network")).char_limit(manage::MAX_NAME).desired_width(f32::INFINITY));
        if focus {
            r.request_focus();
        }
    }
    if secured {
        let hint = if hidden { t("Password, empty if it has none") } else { t("Password") };
        let r = ui.add(field(&mut join.password).password(!*show).hint_text(hint).char_limit(manage::MAX_WIFI_PASSWORD).desired_width(f32::INFINITY));
        if focus && !hidden {
            r.request_focus();
        }
        ui.checkbox(show, t("Show the password"));
    }
    if let Some(on) = fixed {
        ui.checkbox(on, t("Give it a fixed address"));
        if *on {
            let about = t("Only for networks that need it. With wrong numbers, the AURGA can't be reached over this network.");
            ui.add(egui::Label::new(RichText::new(about).color(p.quiet)).wrap());
            for (text, hint) in [
                (&mut a.ip, t("Address, such as 192.168.1.20")),
                (&mut a.mask, t("Mask, usually 255.255.255.0")),
                (&mut a.gateway, t("Gateway, such as 192.168.1.1")),
                (&mut a.dns, t("DNS server, may be empty")),
            ] {
                ui.add(field(text).hint_text(hint).desired_width(f32::INFINITY));
            }
        }
    }
    let about = if network {
        t("The AURGA leaves the network it is on now, and gets a new address. If the password is wrong, you can only reach it by Bluetooth or through its own hotspot.")
    } else {
        t("This can take half a minute.")
    };
    ui.add(egui::Label::new(RichText::new(about).color(p.quiet)).wrap());
    if let Some(e) = error {
        ui.add(egui::Label::new(RichText::new(*e).color(p.bad)).wrap());
    }
    let ready = !join.name.is_empty() && (hidden || !secured || !join.password.is_empty());
    match buttons(ui, t("Join"), ready, enter) {
        Choice::Yes => {
            let trim = |t: &str| t.trim().to_string();
            let address = FixedAddress { ip: trim(&a.ip), mask: trim(&a.mask), gateway: trim(&a.gateway), dns: trim(&a.dns) };
            let j = Join { address: (*fixed == Some(true)).then_some(address), ..join.clone() };
            *error = join_problem(&j);
            error.is_none().then_some(Some(j))
        }
        Choice::No => Some(None),
        Choice::None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{device, screens};
    use super::*;

    fn opened(s: &mut Screens, way: Way) {
        s.open_settings("Box".into(), "aa".into(), way, "old1".into());
    }

    fn info() -> Info {
        let settings = manage::Settings { name: "Box".into(), passcode: "old1".into(), country: "GB".into(), channel: 36, ..Default::default() };
        let (version, build) = ("5.0.0.0".into(), 261_116_115_828);
        Info { id: "aa".into(), version, build, network: "Home".into(), ip: "10.0.0.1".into(), usb_speed: Some(1), settings, ..Default::default() }
    }

    fn nowhere() -> Way {
        Way::Network([127, 0, 0, 1].into())
    }

    #[test]
    fn the_device_page_draws_in_every_state() {
        let mut s = screens(Vec::new());
        s.search_done(vec![device("aa", "127.0.0.1")]);
        let draw = super::super::tests::draw;
        opened(&mut s, nowhere());
        draw(&mut s);
        let network = manage::Network { name: "Home".into(), station: "00:11:22:33:44:55".into(), secured: true, signal: 80, channel: 40 };
        s.device_done(Op::Load, Ok(Outcome::Info(info())), "old1".into());
        s.device_done(Op::Networks, Ok(Outcome::Networks(vec![network])), "old1".into());
        s.opened.as_mut().unwrap().edit.passcode = "x".into();
        draw(&mut s);
        for stage in [Stage::Passcode { wrong: true }, Stage::Failed("x".into())] {
            s.opened.as_mut().unwrap().stage = stage;
            draw(&mut s);
        }
        s.close_settings();
        s.nearby = Some(Nearby { search: None, heard: Heard::default(), list: Vec::new(), problem: Some("x".into()) });
        s.page = Page::Nearby;
        draw(&mut s);
    }

    #[test]
    fn a_changed_passcode_is_kept_only_where_one_was_kept() {
        for (kept, after) in [(Some("old1".to_string()), Some("new1".to_string())), (None, None)] {
            let mut s = screens(vec![SavedDevice { id: "AA".into(), ip: "10.0.0.1".into(), passcode: kept, ..Default::default() }]);
            opened(&mut s, nowhere());
            s.device_done(Op::Load, Ok(Outcome::Info(info())), "old1".into());
            let op = || Op::Save { before: Default::default(), after: Default::default() };
            s.device_done(op(), Err(Problem::Other("no".into())), "old1".into());
            assert_ne!(s.settings.devices[0].passcode.as_deref(), Some("new1"));
            s.device_done(op(), Ok(Outcome::Info(info())), "new1".into());
            assert_eq!(s.settings.devices[0].passcode, after);
        }
    }

    #[test]
    fn a_device_set_up_by_bluetooth_joins_the_list() {
        let mut s = screens(Vec::new());
        opened(&mut s, Way::Bluetooth(String::new()));
        s.device_done(Op::Load, Ok(Outcome::Info(info())), String::new());
        s.device_done(Op::Join(Join::default()), Ok(Outcome::Joined(Some("10.0.0.7".into()))), String::new());
        assert_eq!((s.settings.devices[0].ip.as_str(), s.settings.devices[0].id.as_str()), ("10.0.0.7", "aa"));
        assert!(s.opened.is_none() && s.actions.contains(&Action::Search));
    }

    #[test]
    fn saving_names_what_could_lock_the_user_out() {
        let before = info().settings;
        assert!(risks(&before, &before).is_empty());
        let open = manage::Settings { passcode: String::new(), ..before.clone() };
        assert!(risks(&before, &open)[0].contains("removed"));
        let renamed = manage::Settings { name: "X".into(), ..before.clone() };
        assert!(risks(&before, &renamed).last().unwrap().contains("restarts"));
    }
}
