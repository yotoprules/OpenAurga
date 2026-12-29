//! Colours, sizes and the few drawings the interface needs.

use egui::epaint::text::{FallbackRequest, FontInsert};
use egui::layers::ShapeIdx;
use egui::text::LayoutJob;
use egui::{
    vec2, Align, Align2, Color32, Context, CornerRadius, FontData, FontFamily, FontId, Galley, Id, LayerId, Layout, Pos2, Rect, Shape, Stroke,
    Style, TextStyle, Theme, Visuals,
};
use openaurga_text as text;
use std::sync::Arc;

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

/// Where the operating system keeps its fonts.
#[derive(Clone, Copy)]
pub struct SystemFonts {
    /// The usual font, regular and semibold.
    pub usual: fn() -> Option<(FontData, FontData)>,
    /// A font that has this character, and its name. The flag asks for a semibold one.
    pub find: fn(char, bool) -> Option<(String, FontData)>,
}

/// Sets the colours and fonts.
pub fn install(ctx: &Context, system: Option<SystemFonts>) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("system fonts"), system));
    use_fonts(ctx);
    for (theme, dark) in [(Theme::Light, false), (Theme::Dark, true)] {
        ctx.set_style_of(theme, style(dark));
    }
}

/// Changes the fonts if the language has changed since they were set.
pub fn follow_language(ctx: &Context) {
    let before = ctx.data(|d| d.get_temp::<&'static str>(Id::unique("language of the fonts")));
    if before != Some(text::current().code) {
        use_fonts(ctx);
    }
}

/// The usual font, and others for what it doesn't have. Which ones can depend on the language, because Chinese and
/// Japanese write some characters differently that are the same to a computer.
fn use_fonts(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("language of the fonts"), text::current().code));
    let system = ctx.data(|d| d.get_temp::<Option<SystemFonts>>(Id::unique("system fonts"))).flatten();
    let mut f = egui::FontDefinitions::default();
    let fallback = f.families[&FontFamily::Proportional].clone();
    f.families.insert(bold(), fallback);
    // `turn_lines` needs the Arabic letters to come from another font than the spaces between the words.
    let fits = |f: &FontData| !text::right_to_left() || !has(f, 'ا');
    if let Some((regular, semibold)) = system.and_then(|s| (s.usual)()).filter(|f| fits(&f.0) && fits(&f.1)) {
        for (name, data, family) in
            [("system", regular, FontFamily::Proportional), ("system bold", semibold, bold())]
        {
            f.font_data.insert(name.into(), Arc::new(data));
            f.families.entry(family).or_default().insert(0, name.into());
        }
    }
    ctx.set_fonts(f);
    if let Some(s) = system {
        let find = move |r: &FallbackRequest<'_>| {
            let (name, data) = (s.find)(r.cluster.chars().next()?, *r.family == bold())?;
            Some(FontInsert::new(&name, data, Vec::new()))
        };
        ctx.set_font_providers(vec![Arc::new(find)]);
    }
}

fn has(font: &FontData, c: char) -> bool {
    let read = skrifa::FontRef::from_index((*font.font).as_ref(), font.index);
    read.is_ok_and(|f| skrifa::MetadataProvider::charmap(&f).map(c).is_some())
}

// Right to left

/// From the top down, beginning at the side where lines begin.
pub fn down() -> Layout {
    Layout::top_down(if text::right_to_left() { Align::Max } else { Align::Min })
}

/// From the end of the line towards its beginning.
pub fn from_end(across: Align) -> Layout {
    if text::right_to_left() { Layout::left_to_right(across) } else { Layout::right_to_left(across) }
}

/// Where something is that is this far from the beginning of the line, in `r`, at half its height.
pub fn along(r: Rect, x: f32) -> Pos2 {
    if text::right_to_left() { r.right_center() - vec2(x, 0.0) } else { r.left_center() + vec2(x, 0.0) }
}

/// Puts text at the beginning of the line, or at its end.
pub fn side(end: bool) -> Align2 {
    if text::right_to_left() == end { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER }
}

/// Puts the words of right-to-left lines in the order in which they are seen, which egui doesn't do by itself.
/// Call it once everything is drawn. Until then, the texts have the right size and line breaks.
pub fn turn_lines(ctx: &Context) {
    if !text::right_to_left() {
        return;
    }
    let mut layers: Vec<LayerId> = ctx.memory(|m| m.layer_ids().collect());
    layers.push(LayerId::background());
    layers.sort_unstable_by_key(|l| (l.order, l.id.value()));
    layers.dedup();
    for layer in layers {
        let found: Vec<(usize, Arc<Galley>)> = ctx.graphics(|g| {
            let shapes = g.get(layer).into_iter().flat_map(|l| l.all_entries());
            shapes.enumerate().filter_map(|(i, s)| match &s.shape {
                Shape::Text(t) if t.galley.job.text.chars().any(is_arabic) => Some((i, t.galley.clone())),
                _ => None,
            }).collect()
        });
        for (i, galley) in found {
            let Some(format) = galley.job.sections.first().map(|s| s.format.clone()) else { continue };
            let mut job = LayoutJob::single_section(turned(&galley), format);
            job.halign = galley.job.halign;
            let new = ctx.fonts_mut(|f| f.layout_job(job));
            ctx.graphics_mut(|g| {
                g.entry(layer).mutate_shape(ShapeIdx(i), |s| {
                    if let Shape::Text(t) = &mut s.shape {
                        t.galley = new;
                    }
                });
            });
        }
    }
}

fn is_arabic(c: char) -> bool {
    // Without the digits, which run from left to right.
    matches!(c, '\u{600}'..='\u{65f}' | '\u{66a}'..='\u{6ef}' | '\u{6fa}'..='\u{77f}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

fn turned(galley: &Galley) -> String {
    let mut text = galley.job.text.as_str();
    let mut lines = Vec::new();
    for (i, row) in galley.rows.iter().enumerate() {
        let cut = galley.elided && i + 1 == galley.rows.len();
        let letters: Vec<char> = row.glyphs.iter().map(|g| g.chr).collect();
        let (line, rest) = text.split_at(end_of_row(text, &letters[..letters.len() - usize::from(cut && !letters.is_empty())]));
        let mut line = seen(line.trim());
        if cut {
            line.insert(0, '…');
        }
        text = if row.ends_with_newline { rest.strip_prefix('\n').unwrap_or(rest) } else { rest };
        lines.push(line);
    }
    lines.join("\n")
}

/// Where the row with these letters ends in the text. Only the letters that aren't Arabic count, because an Arabic word
/// can have more or fewer glyphs than letters, and rows end between words.
fn end_of_row(text: &str, row: &[char]) -> usize {
    let mut others = row.iter().filter(|c| !is_arabic(**c)).count();
    let ends_in_word = row.last().is_some_and(|c| is_arabic(*c));
    for (at, c) in text.char_indices() {
        if is_arabic(c) {
            if others == 0 && !ends_in_word {
                return at;
            }
        } else if others == 0 {
            return at;
        } else {
            others -= 1;
        }
    }
    text.len()
}

/// A line in the order in which it is seen from left to right. Only the letters of an Arabic word stay as they were,
/// because they are put in order together with their joined forms.
fn seen(line: &str) -> String {
    let info = unicode_bidi::BidiInfo::new(line, Some(unicode_bidi::Level::rtl()));
    let Some(whole) = info.paragraphs.first() else { return String::new() };
    let (levels, runs) = info.visual_runs(whole, whole.range.clone());
    let mut out = String::new();
    for run in runs {
        // The marks that only tell the order have done their work.
        let part = line[run.clone()].replace(['\u{200e}', '\u{200f}'], "");
        if levels[run.start].is_ltr() {
            out.push_str(&part);
            continue;
        }
        let mut words: Vec<String> = Vec::new();
        let mut in_word = false;
        for c in part.chars() {
            let letter = is_arabic(c);
            match words.last_mut().filter(|_| letter && in_word) {
                Some(w) => w.push(c),
                None => words.push(mirrored(c).into()),
            }
            in_word = letter;
        }
        out.extend(words.into_iter().rev());
    }
    out
}

fn mirrored(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '«' => '»',
        '»' => '«',
        c => c,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_to_left_lines_are_put_in_order() {
        // Words change places, their letters don't, and what is in Latin letters or digits stays as it is.
        assert_eq!(seen("إعدادات الشبكة"), "الشبكة إعدادات");
        assert_eq!(seen("الإصدار 0.6.1 متاح."), ".متاح 0.6.1 الإصدار");
        assert_eq!(seen("افتح Set up now (الآن)، ثم"), "ثم ،(الآن) Set up now افتح");
        assert_eq!(seen("نعم، لا"), "لا نعم،");
        // Marks keep an address together that ends in a star.
        assert_eq!(seen("مثل \u{200e}192.168.2.*\u{200e} هنا"), "هنا 192.168.2.* مثل");
    }

    #[test]
    fn rows_end_where_their_words_do() {
        let text = "لا أعرف x هذا";
        let row = |glyphs: &str| &text[..end_of_row(text, &glyphs.chars().collect::<Vec<_>>())];
        // Two letters can become one glyph, and one letter two.
        assert_eq!(row("ل ففففعأ "), "لا أعرف ");
        assert_eq!(row("لل ا"), "لا أعرف");
        assert_eq!(row("ل ف x "), "لا أعرف x ");
        assert_eq!(row("ل ف x هههه"), text);
    }
}
