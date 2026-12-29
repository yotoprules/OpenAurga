//! What is drawn over the picture on systems without fitting menus and message boxes of their own.

use crate::menu::{items, Choice, Item, Now};
use crate::{close_button, look, of, title};
use openaurga_text::right_to_left;
use egui::containers::menu::SubMenu;
use egui::{vec2, Align2, Color32, Context, FontId, Id, LayerId, Popup, PopupAnchor, PopupKind, Pos2, Response, Sense, Shape, Stroke, Ui};

/// A short message near the top.
pub fn note(ctx: &Context, text: &str) {
    egui::Area::new(Id::unique("note")).anchor(Align2::CENTER_TOP, vec2(0.0, 24.0)).interactable(false).show(ctx, |ui| {
        let frame = egui::Frame::new().fill(Color32::from_black_alpha(215)).corner_radius(10.0);
        frame.inner_margin(egui::Margin::symmetric(22, 12)).show(ui, |ui| {
            ui.add(egui::Label::new(egui::RichText::new(text).color(Color32::WHITE)).extend());
        });
    });
    look::turn_lines(ctx);
}

/// The menu at `at`. Returns what the user chose. Clears `open` once it closes.
pub fn menu(ctx: &Context, at: Pos2, now: &Now, open: &mut bool) -> Option<Choice> {
    let mut choice = None;
    Popup::new(Id::unique("menu over the picture"), ctx.clone(), PopupAnchor::Position(at), LayerId::background())
        .kind(PopupKind::Menu)
        .gap(0.0)
        .open_bool(open)
        .show(|ui| entries(ui, items(now), &mut choice));
    look::turn_lines(ctx);
    choice
}

const ROW: f32 = 28.0;
/// Room for the mark on the left, between a name and its shortcut, and for the arrow on the right.
const MARK: f32 = 28.0;
const GAP: f32 = 28.0;
const ARROW: f32 = 22.0;

fn entries(ui: &mut Ui, items: Vec<Item>, choice: &mut Option<Choice>) {
    let font = FontId::proportional(14.0);
    let measure = |ui: &Ui, text: &str| ui.painter().layout_no_wrap(text.into(), font.clone(), Color32::WHITE).size().x;
    let split = |name: &str| match name.split_once('\t') {
        Some((name, keys)) => (name.to_string(), keys.to_string()),
        None => (name.to_string(), String::new()),
    };
    let width = items.iter().map(|i| match i {
        Item::Pick(name, ..) => {
            let (name, keys) = split(name);
            measure(ui, &name) + if keys.is_empty() { 0.0 } else { GAP + measure(ui, &keys) }
        }
        Item::Menu(name, _) => measure(ui, name),
        Item::Line => 0.0,
    });
    let width = MARK + width.fold(0.0, f32::max) + ARROW;
    ui.spacing_mut().item_spacing.y = 1.0;
    ui.set_width(width);
    for i in items {
        match i {
            Item::Line => {
                let (r, _) = ui.allocate_exact_size(vec2(width, 9.0), Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, of(ui).edge));
            }
            Item::Pick(name, on, c) => {
                let (name, keys) = split(&name);
                let r = entry(ui, width, &name, false);
                if on {
                    let p = look::along(r.rect, if right_to_left() { 19.0 } else { 9.0 });
                    let line = vec![p + vec2(0.0, 0.5), p + vec2(3.5, 4.0), p + vec2(10.0, -4.0)];
                    ui.painter().add(Shape::line(line, Stroke::new(2.0, of(ui).accent_text)));
                }
                let end = look::along(r.rect, width - 10.0);
                ui.painter().text(end, look::side(true), keys, font.clone(), of(ui).quiet);
                if r.clicked() {
                    *choice = Some(c);
                    ui.close();
                }
            }
            Item::Menu(name, inside) => {
                let r = entry(ui, width, name, true);
                SubMenu::new().show(ui, &r, |ui| entries(ui, inside, choice));
            }
        }
    }
}

fn entry(ui: &mut Ui, width: f32, name: &str, arrow: bool) -> Response {
    let p = of(ui);
    let (r, response) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let open = arrow && Popup::is_id_open(ui.ctx(), SubMenu::id_from_widget_id(response.id));
    if response.hovered() || response.has_focus() || open {
        ui.painter().rect_filled(r, 6.0, p.tint);
    }
    ui.painter().text(look::along(r, MARK), look::side(false), name, FontId::proportional(14.0), p.text);
    if arrow {
        let at = look::along(r, width - 14.0);
        let tip = if right_to_left() { -2.0 } else { 2.0 };
        let line = vec![at + vec2(-tip, -4.0), at + vec2(tip, 0.0), at + vec2(-tip, 4.0)];
        ui.painter().add(Shape::line(line, Stroke::new(1.5, p.quiet)));
    }
    response
}

/// A question or message in the middle. With `yes`, the user can also choose Cancel.
/// Returns true for `yes`, false for Cancel and Close, and `None` while it stays open.
pub fn ask(ctx: &Context, heading: &str, text: &str, yes: Option<&str>) -> Option<bool> {
    let modal = egui::Modal::new(Id::unique("question over the picture"));
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(24.0).corner_radius(14.0);
    let shown = modal.frame(frame).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.with_layout(look::down(), |ui| {
            title(ui, heading);
            ui.add(egui::Label::new(text).wrap());
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            match yes {
            Some(yes) => match crate::buttons(ui, yes, true, enter) {
                crate::Choice::Yes => Some(true),
                crate::Choice::No => Some(false),
                crate::Choice::None => None,
            },
            None => close_button(ui, enter).then_some(false),
            }
        })
        .inner
    });
    look::turn_lines(ctx);
    shown.inner.or_else(|| shown.should_close().then_some(false))
}

/// Makes the menu and the messages match the rest.
pub fn use_theme(ctx: &Context, theme: crate::settings::Theme) {
    ctx.set_theme(look::preference(theme));
}
