//! Colours, sizes and the few drawings the interface needs.

use egui::{vec2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Shape, Stroke, Style, TextStyle, Theme, Visuals};

#[derive(Clone, Copy)]
pub struct Palette {
    pub page: Color32,
    pub side: Color32,
    pub card: Color32,
    pub edge: Color32,
    pub text: Color32,
    pub quiet: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    /// Accent for text and lines on the page.
    pub accent_text: Color32,
    pub tint: Color32,
    pub good: Color32,
    pub bad: Color32,
}

const LIGHT: Palette = Palette {
    page: Color32::from_rgb(0xf7, 0xf7, 0xfa),
    side: Color32::from_rgb(0xee, 0xee, 0xf4),
    card: Color32::WHITE,
    edge: Color32::from_rgb(0xdc, 0xdc, 0xe6),
    text: Color32::from_rgb(0x1c, 0x1c, 0x28),
    quiet: Color32::from_rgb(0x5e, 0x5e, 0x70),
    accent: Color32::from_rgb(0x4a, 0x52, 0xc8),
    accent_hover: Color32::from_rgb(0x3c, 0x43, 0xad),
    accent_text: Color32::from_rgb(0x42, 0x49, 0xb8),
    tint: Color32::from_rgb(0xe3, 0xe5, 0xf8),
    good: Color32::from_rgb(0x1b, 0x7a, 0x43),
    bad: Color32::from_rgb(0xb3, 0x26, 0x2e),
};

const DARK: Palette = Palette {
    page: Color32::from_rgb(0x18, 0x18, 0x1f),
    side: Color32::from_rgb(0x12, 0x12, 0x18),
    card: Color32::from_rgb(0x22, 0x22, 0x2c),
    edge: Color32::from_rgb(0x36, 0x36, 0x44),
    text: Color32::from_rgb(0xec, 0xec, 0xf3),
    quiet: Color32::from_rgb(0xa3, 0xa3, 0xb5),
    accent: Color32::from_rgb(0x5a, 0x63, 0xd8),
    accent_hover: Color32::from_rgb(0x6a, 0x73, 0xe6),
    accent_text: Color32::from_rgb(0xa9, 0xb0, 0xff),
    tint: Color32::from_rgb(0x2d, 0x2f, 0x50),
    good: Color32::from_rgb(0x5f, 0xd0, 0x8c),
    bad: Color32::from_rgb(0xff, 0x8c, 0x90),
};

pub fn palette(dark: bool) -> Palette {
    if dark { DARK } else { LIGHT }
}

pub fn of(ui: &egui::Ui) -> Palette {
    palette(ui.visuals().dark_mode)
}

/// What egui calls this setting.
pub fn preference(theme: crate::settings::Theme) -> egui::ThemePreference {
    match theme {
        crate::settings::Theme::System => egui::ThemePreference::System,
        crate::settings::Theme::Light => egui::ThemePreference::Light,
        crate::settings::Theme::Dark => egui::ThemePreference::Dark,
    }
}

/// The font family for titles and names.
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Sets the colours and fonts. `fonts` holds a regular and a semibold font from the operating system.
pub fn install(ctx: &egui::Context, fonts: Option<(Vec<u8>, Vec<u8>)>) {
    let mut f = egui::FontDefinitions::default();
    let fallback = f.families[&FontFamily::Proportional].clone();
    f.families.insert(bold(), fallback);
    if let Some((regular, semibold)) = fonts {
        for (name, data, family) in
            [("system", regular, FontFamily::Proportional), ("system bold", semibold, bold())]
        {
            f.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_owned(data)));
            f.families.entry(family).or_default().insert(0, name.into());
        }
    }
    ctx.set_fonts(f);
    for (theme, dark) in [(Theme::Light, false), (Theme::Dark, true)] {
        ctx.set_style_of(theme, style(dark));
    }
}

fn style(dark: bool) -> Style {
    let p = palette(dark);
    let mut s = Style { visuals: if dark { Visuals::dark() } else { Visuals::light() }, ..Default::default() };
    s.text_styles = [
        (TextStyle::Heading, 22.0),
        (TextStyle::Body, 14.0),
        (TextStyle::Button, 14.0),
        (TextStyle::Small, 12.5),
    ]
    .into_iter()
    .map(|(t, size)| (t, FontId::new(size, FontFamily::Proportional)))
    .chain([(TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace))])
    .collect();
    s.spacing.item_spacing = vec2(8.0, 8.0);
    s.spacing.button_padding = vec2(14.0, 7.0);
    s.spacing.interact_size.y = 32.0;
    s.spacing.icon_width = 18.0;
    s.spacing.icon_spacing = 8.0;
    s.spacing.menu_margin = egui::Margin::same(6);
    s.interaction.selectable_labels = false;

    let v = &mut s.visuals;
    v.override_text_color = None;
    v.panel_fill = p.page;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.edge);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = if dark { p.side } else { Color32::WHITE };
    v.weak_text_color = Some(p.quiet);
    v.hyperlink_color = p.accent_text;
    v.selection.bg_fill = if dark { Color32::from_rgb(0x35, 0x3a, 0x7c) } else { Color32::from_rgb(0xc4, 0xc8, 0xf6) };
    v.selection.stroke = Stroke::new(2.0, p.accent_text);
    let hover = if dark { Color32::from_rgb(0x32, 0x32, 0x40) } else { Color32::from_rgb(0xec, 0xec, 0xf5) };
    for (w, fill, edge) in [
        (&mut v.widgets.noninteractive, p.card, p.edge),
        (&mut v.widgets.inactive, p.card, p.edge),
        (&mut v.widgets.hovered, hover, p.quiet),
        (&mut v.widgets.active, p.tint, p.accent),
        (&mut v.widgets.open, hover, p.quiet),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, edge);
        w.fg_stroke = Stroke::new(1.0, p.text);
        w.corner_radius = CornerRadius::same(7);
        w.expansion = 0.0;
    }
    s
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Screen,
    Sliders,
    Question,
    Dots,
}

/// Draws an icon to fit `r`.
pub fn icon(painter: &egui::Painter, r: Rect, which: Icon, color: Color32) {
    let at = |x: f32, y: f32| Pos2::new(r.left() + r.width() * x, r.top() + r.height() * y);
    let line = Stroke::new((r.width() / 11.0).max(1.4), color);
    let outline = |a: Pos2, b: Pos2, round: f32| {
        painter.rect_stroke(Rect::from_two_pos(a, b), round, line, egui::StrokeKind::Middle);
    };
    match which {
        Icon::Screen => {
            outline(at(0.06, 0.14), at(0.94, 0.72), r.width() * 0.09);
            painter.line_segment([at(0.5, 0.72), at(0.5, 0.9)], line);
            painter.line_segment([at(0.28, 0.9), at(0.72, 0.9)], line);
        }
        Icon::Sliders => {
            for (y, knob) in [(0.22, 0.68), (0.5, 0.32), (0.78, 0.6)] {
                painter.line_segment([at(0.06, y), at(0.94, y)], line);
                painter.circle_filled(at(knob, y), r.width() * 0.13, color);
            }
        }
        Icon::Question => {
            painter.circle_stroke(r.center(), r.width() * 0.44, line);
            let font = FontId::proportional(r.height() * 0.72);
            painter.text(r.center(), egui::Align2::CENTER_CENTER, "?", font, color);
        }
        Icon::Dots => {
            for x in [0.2, 0.5, 0.8] {
                painter.circle_filled(at(x, 0.5), r.width() * 0.085, color);
            }
        }
    }
}

/// The program's icon: a screen with a large pointer.
pub fn logo(painter: &egui::Painter, r: Rect) {
    let at = |x: f32, y: f32| Pos2::new(r.left() + r.width() * x, r.top() + r.height() * y);
    let tile = Color32::from_rgb(0x4a, 0x50, 0xc4);
    painter.rect_filled(r, r.width() * 0.22, tile);
    let line = Stroke::new(r.width() * 0.065, Color32::WHITE);
    painter.rect_stroke(Rect::from_two_pos(at(0.17, 0.23), at(0.83, 0.67)), r.width() * 0.07, line, egui::StrokeKind::Middle);
    painter.line_segment([at(0.34, 0.8), at(0.5, 0.8)], line);
    // The shape is not convex, so it is drawn as an arrowhead and a tail.
    let gold = Color32::from_rgb(0xff, 0xc2, 0x4b);
    let part = |points: &[(f32, f32)], grow: f32, c: Color32| {
        let points = points.iter().map(|(x, y)| at(*x, *y)).collect();
        painter.add(Shape::convex_polygon(points, c, Stroke::new(grow * r.width(), c)));
    };
    let head = [(0.48, 0.38), (0.86, 0.66), (0.67, 0.69), (0.56, 0.85)];
    let tail = [(0.62, 0.68), (0.71, 0.65), (0.8, 0.82), (0.71, 0.87)];
    for (grow, color) in [(0.09, tile), (0.0, gold)] {
        part(&head, grow, color);
        part(&tail, grow, color);
    }
}
