//! The design system's components, translated to egui: ToolbarButton,
//! IconButton, SidebarItem, SectionHeader, StatusChip, SegmentedControl,
//! DropZone, plus the small painting helpers they share.
//!
//! Rules kept here so callers cannot get them wrong:
//! * `on-accent` (never white) on `accent`; `accent-text` when the accent is ink.
//! * Keyboard focus is a solid 2px `accent-text` ring, 2px away from the control.
//! * Icon-only controls carry their label for screen readers and as a tooltip.

use super::fonts::{self, Weight};
use super::icons::{self, Icon};
use super::theme::*;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

fn radius(r: f32) -> CornerRadius {
    CornerRadius::same(r as u8)
}

/// Focus ring: 2px solid `accent-text`, 2px outside the control.
pub fn focus_ring(ui: &Ui, resp: &Response, rect: Rect, r: f32) {
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            radius(r + 2.0),
            Stroke::new(2.0, theme().accent_text),
            StrokeKind::Outside,
        );
    }
}

fn button_info(resp: &Response, label: &str, selected: Option<bool>) {
    let enabled = resp.enabled();
    let label = label.to_owned();
    resp.widget_info(move || match selected {
        Some(s) => egui::WidgetInfo::selected(egui::Role::Button, enabled, s, &label),
        None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label),
    });
}

// ---------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------

/// Galley with letter spacing (section labels, 0.09em).
pub fn tracked(p: &egui::Painter, text: &str, font: FontId, color: Color32, tracking: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat { font_id: font, color, extra_letter_spacing: tracking, ..Default::default() },
    );
    job.wrap.max_width = f32::INFINITY;
    p.layout_job(job)
}

/// Single line, cut with "…" at `max_width`.
pub fn elided(p: &egui::Painter, text: &str, font: FontId, color: Color32, max_width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap.max_width = max_width.max(0.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    p.layout_job(job)
}

/// Width `tabular_text` will use for `text`.
pub fn tabular_width(p: &egui::Painter, text: &str, font: &FontId) -> f32 {
    let digit = p.layout_no_wrap("0".to_owned(), font.clone(), Color32::WHITE).size().x;
    text.chars()
        .map(|c| if c.is_ascii_digit() { digit } else { p.layout_no_wrap(c.to_string(), font.clone(), Color32::WHITE).size().x })
        .sum()
}

/// Times and counters: every digit gets the same cell, so the text does not
/// jitter while it counts (egui has no `tabular-nums`; Inter's default digits
/// are proportional).
pub fn tabular_text(p: &egui::Painter, pos: Pos2, align: Align2, text: &str, font: FontId, color: Color32) -> Rect {
    let digit = p.layout_no_wrap("0".to_owned(), font.clone(), color);
    let cell = digit.size().x;
    let h = digit.size().y;
    let total = tabular_width(p, text, &font);
    let rect = align.anchor_size(pos, vec2(total, h));
    let mut x = rect.min.x;
    for c in text.chars() {
        let g = p.layout_no_wrap(c.to_string(), font.clone(), color);
        let w = if c.is_ascii_digit() { cell } else { g.size().x };
        p.galley(pos2(x + (w - g.size().x) * 0.5, rect.min.y), g, color);
        x += w;
    }
    rect
}

/// A tabular-figure label as a normal widget.
pub fn tabular_label(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    let w = tabular_width(ui.painter(), text, &font);
    let h = ui.painter().layout_no_wrap("0".to_owned(), font.clone(), color).size().y;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    tabular_text(ui.painter(), rect.left_center(), Align2::LEFT_CENTER, text, font, color);
    resp
}

// ---------------------------------------------------------------------------
// Gradients (brand tiles only)
// ---------------------------------------------------------------------------

/// Rounded rectangle filled with a 135° gradient (top-left → bottom-right).
pub fn gradient_tile(p: &egui::Painter, rect: Rect, r: f32, start: Color32, end: Color32) {
    let mut mesh = egui::Mesh::default();
    let color_at = |q: Pos2| {
        let t = ((q.x - rect.min.x) + (q.y - rect.min.y)) / (rect.width() + rect.height()).max(1.0);
        mix(start, end, t.clamp(0.0, 1.0))
    };
    mesh.colored_vertex(rect.center(), color_at(rect.center()));
    let corners = [
        (pos2(rect.max.x - r, rect.min.y + r), -90.0f32),
        (pos2(rect.max.x - r, rect.max.y - r), 0.0),
        (pos2(rect.min.x + r, rect.max.y - r), 90.0),
        (pos2(rect.min.x + r, rect.min.y + r), 180.0),
    ];
    let mut n = 0u32;
    for (c, a0) in corners {
        for k in 0..=6 {
            let a = (a0 + 90.0 * k as f32 / 6.0).to_radians();
            let q = c + vec2(a.cos(), a.sin()) * r;
            mesh.colored_vertex(q, color_at(q));
            n += 1;
        }
    }
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(mesh);
    // The fan has hard edges; a hairline in the mid colour smooths them.
    p.rect_stroke(rect, radius(r), Stroke::new(1.0, mix(start, end, 0.5)), StrokeKind::Inside);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tile {
    /// `brand-start` → `brand-end`, icon in `on-accent` (libraries).
    Brand,
    /// `blue-start` → `blue-end`, icon in `on-blue` (playlists, audio).
    Blue,
}

/// 22px icon tile with the brand or blue gradient.
pub fn tile(p: &egui::Painter, center: Pos2, kind: Tile, icon: Icon) {
    let t = theme();
    let rect = Rect::from_center_size(center, vec2(22.0, 22.0));
    let (a, b, ink) = match kind {
        Tile::Brand => (t.brand_start, t.brand_end, t.on_accent),
        Tile::Blue => (t.blue_start, t.blue_end, t.on_blue),
    };
    gradient_tile(p, rect, RADIUS_XS, a, b);
    icons::paint_weight(p, rect, icon, 13.0, 2.4, ink);
}

// ---------------------------------------------------------------------------
// ToolbarButton
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    Default,
    /// The one accent-filled action of the toolbar.
    Primary,
    /// A toggle that is on (panel open): `accent-tint` + `accent-text`.
    Pressed,
}

/// 66x56 button: 21px icon over an 11px label.
pub fn tool_button(ui: &mut Ui, icon: Icon, label: &str, state: ToolState) -> Response {
    let t = theme();
    let (rect, resp) = ui.allocate_exact_size(vec2(66.0, 56.0), Sense::click());
    button_info(&resp, label, Some(state != ToolState::Default));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let (fill, ink) = match state {
            ToolState::Primary => (Some(t.accent), t.on_accent),
            ToolState::Pressed => (Some(t.accent_tint), t.accent_text),
            ToolState::Default if resp.hovered() => (Some(t.surface_hover), t.text_primary),
            ToolState::Default => (None, t.text_secondary),
        };
        if let Some(f) = fill {
            p.rect_filled(rect, radius(RADIUS_XL), f);
        }
        let icon_rect = Rect::from_center_size(pos2(rect.center().x, rect.min.y + 21.0), vec2(21.0, 21.0));
        icons::paint(p, icon_rect, icon, 21.0, ink);
        p.text(pos2(rect.center().x, rect.max.y - 14.0), Align2::CENTER_CENTER, label, fonts::toolbar_label(), ink);
        focus_ring(ui, &resp, rect, RADIUS_XL);
    }
    resp
}

/// Thin vertical divider between toolbar groups.
pub fn toolbar_divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(SPACE_3 + 1.0, 32.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(rect.center().x, rect.min.y), pos2(rect.center().x, rect.max.y)],
        Stroke::new(1.0, theme().border_subtle),
    );
}

// ---------------------------------------------------------------------------
// IconButton
// ---------------------------------------------------------------------------

/// Paint an icon button into `rect` (for callers that lay out by hand).
pub fn icon_button_at(ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, icon: Icon, icon_size: f32, label: &str, pressed: bool) -> Response {
    let t = theme();
    let resp = ui.interact(rect, ui.id().with(id), Sense::click()).on_hover_text(label);
    button_info(&resp, label, pressed.then_some(true));
    let p = ui.painter();
    let ink = if pressed {
        p.rect_filled(rect, radius(RADIUS_MD), t.accent_tint);
        t.accent_text
    } else if resp.hovered() {
        p.rect_filled(rect, radius(RADIUS_MD), t.surface_hover);
        t.text_primary
    } else {
        t.text_muted
    };
    icons::paint(p, rect, icon, icon_size, ink);
    focus_ring(ui, &resp, rect, RADIUS_MD);
    resp
}

/// Square icon button (34px by default in the system; pass the size).
pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str, pressed: bool, size: f32) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let icon_size = if size >= 30.0 { 18.0 } else { 16.0 };
    icon_button_at(ui, rect, (label, rect.min.x as i32, rect.min.y as i32), icon, icon_size, label, pressed)
}

// ---------------------------------------------------------------------------
// SectionHeader
// ---------------------------------------------------------------------------

/// "LIBRARY  +": uppercase 11px label with an optional add button.
/// Returns the add button's response (never clicked when `plus` is false).
pub fn section_header(ui: &mut Ui, title: &str, plus: bool) -> Response {
    let t = theme();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let p = ui.painter();
    let g = tracked(p, &title.to_uppercase(), fonts::section_label(), t.text_muted, fonts::SECTION_TRACKING);
    p.galley(pos2(rect.min.x + 18.0, rect.max.y - SPACE_1_5 - 12.0 - g.size().y * 0.5), g, t.text_muted);
    let plus_rect = Rect::from_center_size(pos2(rect.max.x - SPACE_4 - 12.0, rect.max.y - SPACE_1_5 - 12.0), vec2(24.0, 24.0));
    if plus {
        icon_button_at(ui, plus_rect, ("section_plus", title), Icon::Plus, 16.0, "Add", false)
    } else {
        ui.interact(plus_rect, ui.id().with(("section_plus", title)), Sense::hover())
    }
}

/// Group rubric inside a list ("● WORSHIP"): 6px dot + label, both `color`.
pub fn group_header(ui: &mut Ui, title: &str, color: Color32) -> Response {
    GroupHeader { title, color, selected: false, editing: false, draggable: false }.show(ui)
}

/// A playlist rubric the operator can select, drag and rename.
pub struct GroupHeader<'a> {
    pub title: &'a str,
    pub color: Color32,
    pub selected: bool,
    /// Leave the label empty for a rename box (see `label_rect`).
    pub editing: bool,
    pub draggable: bool,
}

impl GroupHeader<'_> {
    const H: f32 = 26.0;

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = theme();
        let sense = if self.draggable { Sense::click_and_drag() } else { Sense::click() };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), Self::H), sense);
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let p = ui.painter();
        let bg = Rect::from_min_max(pos2(rect.min.x + SPACE_2_5, rect.min.y + 1.0), pos2(rect.max.x - SPACE_2_5, rect.max.y - 1.0));
        if self.selected {
            p.rect_filled(bg, radius(RADIUS_MD), t.surface_hover);
        } else if self.draggable && resp.hovered() {
            p.rect_filled(bg, radius(RADIUS_MD), with_alpha(t.surface_hover, 0.5));
        }
        let y = Self::dot_y(rect);
        p.circle_filled(pos2(rect.min.x + 21.0, y), 3.0, self.color);
        if !self.editing {
            let g = tracked(p, &self.title.to_uppercase(), fonts::section_label(), self.color, 0.06 * 11.0);
            p.galley(pos2(rect.min.x + 18.0 + 6.0 + SPACE_2, y - g.size().y * 0.5), g, self.color);
        }
        if self.draggable {
            focus_ring(ui, &resp, bg, RADIUS_MD);
        }
        resp
    }

    fn dot_y(rect: Rect) -> f32 {
        rect.center().y + 3.0
    }

    /// Where the name sits inside a header's `rect` (for an in-place rename box).
    pub fn label_rect(rect: Rect) -> Rect {
        let x = rect.min.x + 18.0 + 6.0 + SPACE_2 - 4.0;
        Rect::from_min_max(pos2(x, Self::dot_y(rect) - 11.0), pos2(rect.max.x - SPACE_2_5 - 2.0, Self::dot_y(rect) + 9.0))
    }
}

// ---------------------------------------------------------------------------
// SidebarItem
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub enum Lead {
    None,
    Tile(Tile, Icon),
    Icon(Icon),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    Default,
    /// The chosen container (playlist, library): `accent-tint`.
    Selected,
    /// The open item inside it: `surface-hover`.
    Active,
}

pub struct Row<'a> {
    pub lead: Lead,
    pub label: &'a str,
    pub trailing: Option<&'a str>,
    pub state: RowState,
    /// On screen right now: a `status-live` dot and the word "Live".
    pub live: bool,
    /// The label is being renamed: leave its place empty for a text box (see `label_rect`).
    pub editing: bool,
    /// Overrides the `accent-tint` fill of a `Selected` row.
    pub tint: Option<Color32>,
    /// The row can also be dragged (click and drag sense).
    pub draggable: bool,
    /// Something is being dragged over the row and can be dropped here: accent outline.
    pub drop_target: bool,
}

impl<'a> Row<'a> {
    pub fn new(lead: Lead, label: &'a str) -> Self {
        Self { lead, label, trailing: None, state: RowState::Default, live: false, editing: false, tint: None, draggable: false, drop_target: false }
    }
    pub fn editing(mut self, on: bool) -> Self {
        self.editing = on;
        self
    }
    /// Where the label sits inside the row `outer` (as returned in `Response::rect`),
    /// sized for a text box that lines the typed text up with the label.
    pub fn label_rect(lead: Lead, outer: Rect) -> Rect {
        let lead_w = match lead {
            Lead::None => 0.0,
            Lead::Tile(..) => 22.0 + SPACE_2_5,
            Lead::Icon(_) => 16.0 + SPACE_2_5,
        };
        Rect::from_min_max(
            pos2(outer.min.x + SPACE_2_5 + SPACE_2_5 + lead_w - 4.0, outer.min.y + 5.0),
            pos2(outer.max.x - SPACE_2_5 - SPACE_1_5, outer.max.y - 5.0),
        )
    }
    pub fn draggable(mut self, on: bool) -> Self {
        self.draggable = on;
        self
    }
    pub fn drop_target(mut self, on: bool) -> Self {
        self.drop_target = on;
        self
    }
    pub fn tint(mut self, tint: Color32) -> Self {
        self.tint = Some(tint);
        self
    }
    pub fn state(mut self, state: RowState) -> Self {
        self.state = state;
        self
    }
    pub fn selected(self, on: bool) -> Self {
        self.state(if on { RowState::Selected } else { RowState::Default })
    }
    pub fn active(self, on: bool) -> Self {
        self.state(if on { RowState::Active } else { RowState::Default })
    }
    pub fn live(mut self, live: bool) -> Self {
        self.live = live;
        self
    }
    pub fn trailing(mut self, text: &'a str) -> Self {
        self.trailing = Some(text);
        self
    }

    /// 32px row, 10px side margin, `radius-md`.
    pub fn show(self, ui: &mut Ui) -> Response {
        let t = theme();
        let sense = if self.draggable { Sense::click_and_drag() } else { Sense::click() };
        let (outer, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), sense);
        button_info(&resp, self.label, Some(self.state != RowState::Default));
        if !ui.is_rect_visible(outer) {
            return resp;
        }
        let rect = Rect::from_min_max(pos2(outer.min.x + SPACE_2_5, outer.min.y + 1.0), pos2(outer.max.x - SPACE_2_5, outer.max.y - 1.0));
        let p = ui.painter().with_clip_rect(outer.intersect(ui.clip_rect()));
        let fill = match self.state {
            RowState::Selected => Some(self.tint.unwrap_or(t.accent_tint)),
            RowState::Active => Some(t.surface_hover),
            RowState::Default if resp.hovered() => Some(t.surface_hover),
            RowState::Default => None,
        };
        if let Some(f) = fill {
            p.rect_filled(rect, radius(RADIUS_MD), f);
        }
        if self.drop_target {
            p.rect_filled(rect, radius(RADIUS_MD), t.accent_tint);
            p.rect_stroke(rect, radius(RADIUS_MD), egui::Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
        }
        let ink = if self.state != RowState::Default || resp.hovered() { t.text_primary } else { t.text_secondary };
        let mut x = rect.min.x + SPACE_2_5;
        match self.lead {
            Lead::None => {}
            Lead::Tile(kind, icon) => {
                tile(&p, pos2(x + 11.0, rect.center().y), kind, icon);
                x += 22.0 + SPACE_2_5;
            }
            Lead::Icon(icon) => {
                let r = Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(16.0, 16.0));
                icons::paint(&p, r, icon, 16.0, if self.live { t.accent_text } else { t.text_muted });
                x += 16.0 + SPACE_2_5;
            }
        }
        if self.editing {
            return resp;
        }
        let mut right = rect.max.x - SPACE_2_5;
        if self.live {
            // State is never colour alone: dot + word.
            let g = p.layout_no_wrap("Live".to_owned(), fonts::font(11.0, Weight::SemiBold), t.text_secondary);
            right -= g.size().x;
            p.galley(pos2(right, rect.center().y - g.size().y * 0.5), g, t.text_secondary);
            right -= 9.0;
            p.circle_filled(pos2(right + 2.0, rect.center().y), 3.5, t.status_live);
            right -= SPACE_2;
        } else if let Some(tr) = self.trailing {
            let g = p.layout_no_wrap(tr.to_owned(), fonts::font(11.0, Weight::Medium), t.text_muted);
            right -= g.size().x;
            p.galley(pos2(right, rect.center().y - g.size().y * 0.5), g, t.text_muted);
            right -= SPACE_2;
        }
        let g = elided(&p, self.label, fonts::body(), ink, right - x);
        p.galley(pos2(x, rect.center().y - g.size().y * 0.5), g, ink);
        focus_ring(ui, &resp, rect, RADIUS_MD);
        resp
    }
}

// ---------------------------------------------------------------------------
// StatusChip
// ---------------------------------------------------------------------------

/// 26px pill: status dot + word. `on` false draws a hollow dot and muted text
/// (and the caller should say so in the label or tooltip).
pub fn status_chip(ui: &mut Ui, label: &str, dot: Color32, on: bool) -> Response {
    let t = theme();
    let font = fonts::font(11.5, Weight::SemiBold);
    let w = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), t.text_secondary).size().x;
    let (rect, resp) = ui.allocate_exact_size(vec2(11.0 + 8.0 + 7.0 + w + 11.0, 26.0), Sense::click());
    button_info(&resp, label, Some(on));
    let p = ui.painter();
    p.rect_filled(rect, radius(RADIUS_2XL), if resp.hovered() { over(over(t.surface_chrome, t.surface_hover), t.surface_hover) } else { over(t.surface_chrome, t.surface_hover) });
    let c = pos2(rect.min.x + 11.0 + 4.0, rect.center().y);
    if on {
        p.circle_filled(c, 4.0, dot);
    } else {
        p.circle_stroke(c, 3.25, Stroke::new(1.5, t.text_disabled));
    }
    p.text(pos2(c.x + 4.0 + 7.0, rect.center().y), Align2::LEFT_CENTER, label, font, if on { t.text_secondary } else { t.text_muted });
    focus_ring(ui, &resp, rect, RADIUS_2XL);
    resp
}

// ---------------------------------------------------------------------------
// SegmentedControl
// ---------------------------------------------------------------------------

/// Icon segments in a `surface-hover` tray; the chosen one is `accent-tint`.
/// Returns the index clicked this frame.
pub fn segmented(ui: &mut Ui, id: &str, items: &[(Icon, &str)], value: usize) -> Option<usize> {
    let t = theme();
    segmented_tinted(ui, id, items, value, t.accent_tint, t.accent_text)
}

/// [`segmented`] with explicit `(background, icon)` colours for the chosen segment.
pub fn segmented_tinted(ui: &mut Ui, id: &str, items: &[(Icon, &str)], value: usize, tint: Color32, tint_ink: Color32) -> Option<usize> {
    let t = theme();
    let n = items.len() as f32;
    let size = vec2(3.0 * 2.0 + 30.0 * n + SPACE_0_5 * (n - 1.0), 34.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, radius(RADIUS_LG), t.surface_hover);
    let mut clicked = None;
    for (i, (icon, label)) in items.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(3.0 + i as f32 * (30.0 + SPACE_0_5), 3.0), vec2(30.0, 28.0));
        let resp = ui.interact(r, ui.id().with((id, i)), Sense::click()).on_hover_text(*label);
        button_info(&resp, label, Some(value == i));
        let p = ui.painter();
        let ink = if value == i {
            p.rect_filled(r, radius(RADIUS_SM), tint);
            tint_ink
        } else if resp.hovered() {
            t.text_primary
        } else {
            t.text_muted
        };
        icons::paint(p, r, *icon, 16.0, ink);
        focus_ring(ui, &resp, r, RADIUS_SM);
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Text tabs in a `surface-tabs` tray; the chosen one is `accent` with
/// `on-accent` text. Fills the available width. Returns the index clicked.
pub fn tabs(ui: &mut Ui, id: &str, labels: &[&str], value: usize) -> Option<usize> {
    let t = theme();
    let h = 32.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    ui.painter().rect_filled(rect, radius(RADIUS_XL), t.surface_tabs);
    let n = labels.len().max(1) as f32;
    let w = (rect.width() - 6.0 - SPACE_0_5 * (n - 1.0)) / n;
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(3.0 + i as f32 * (w + SPACE_0_5), 3.0), vec2(w, h - 6.0));
        let resp = ui.interact(r, ui.id().with((id, i)), Sense::click());
        button_info(&resp, label, Some(value == i));
        let p = ui.painter().with_clip_rect(r);
        let ink = if value == i {
            p.rect_filled(r, radius(RADIUS_MD), t.accent);
            t.on_accent
        } else if resp.hovered() {
            p.rect_filled(r, radius(RADIUS_MD), t.surface_hover);
            t.text_primary
        } else {
            t.text_muted
        };
        p.text(r.center(), Align2::CENTER_CENTER, *label, fonts::font(12.0, Weight::SemiBold), ink);
        focus_ring(ui, &resp, r, RADIUS_MD);
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

// ---------------------------------------------------------------------------
// Buttons with text
// ---------------------------------------------------------------------------

/// The accent-filled action of a dialog or pane (`accent` + `on-accent`).
pub fn primary_button<'a>(label: &str) -> egui::Button<'a> {
    let t = theme();
    egui::Button::new(egui::RichText::new(label).font(fonts::body_strong()).color(t.on_accent))
        .fill(t.accent)
        .corner_radius(radius(RADIUS_SM))
}

/// Destructive confirmation: `status-live` fill, dark ink for contrast.
pub fn danger_button<'a>(label: &str) -> egui::Button<'a> {
    let t = theme();
    egui::Button::new(egui::RichText::new(label).font(fonts::body_strong()).color(t.on_accent))
        .fill(t.status_live)
        .corner_radius(radius(RADIUS_SM))
}

// ---------------------------------------------------------------------------
// Fields, dividers, empty states
// ---------------------------------------------------------------------------

/// Filter field: `surface-inset`, filter icon, muted hint.
pub fn filter_field(ui: &mut Ui, text: &mut String, hint: &str, icon: Icon) -> Response {
    let t = theme();
    let h = 34.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    ui.painter().rect_filled(rect, radius(RADIUS_MD), t.surface_inset);
    let ir = Rect::from_center_size(pos2(rect.min.x + SPACE_3 + 8.0, rect.center().y), vec2(16.0, 16.0));
    icons::paint(ui.painter(), ir, icon, 16.0, t.text_muted);
    let inner = Rect::from_min_max(pos2(ir.max.x + SPACE_2, rect.min.y + 2.0), pos2(rect.max.x - SPACE_2, rect.max.y - 2.0));
    let resp = ui.put(
        inner,
        egui::TextEdit::singleline(text)
            .hint_text(egui::RichText::new(hint).color(t.text_muted))
            .text_color(t.text_primary)
            .frame(egui::Frame::NONE)
            .vertical_align(egui::Align::Center)
            .desired_width(inner.width()),
    );
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, radius(RADIUS_MD), Stroke::new(2.0, t.accent_text), StrokeKind::Outside);
    }
    resp
}

/// 1px `border-subtle` line across the available width.
pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme().border_subtle);
}

/// 1px `border-subtle` lines on the edges of a panel.
pub fn left_edge(p: &egui::Painter, rect: Rect) {
    p.line_segment([pos2(rect.min.x + 0.5, rect.min.y), pos2(rect.min.x + 0.5, rect.max.y)], Stroke::new(1.0, theme().border_subtle));
}

pub fn right_edge(p: &egui::Painter, rect: Rect) {
    p.line_segment([pos2(rect.max.x - 0.5, rect.min.y), pos2(rect.max.x - 0.5, rect.max.y)], Stroke::new(1.0, theme().border_subtle));
}

pub fn bottom_edge(p: &egui::Painter, rect: Rect) {
    p.line_segment([pos2(rect.min.x, rect.max.y - 0.5), pos2(rect.max.x, rect.max.y - 0.5)], Stroke::new(1.0, theme().border_subtle));
}

pub fn top_edge(p: &egui::Painter, rect: Rect) {
    p.line_segment([pos2(rect.min.x, rect.min.y + 0.5), pos2(rect.max.x, rect.min.y + 0.5)], Stroke::new(1.0, theme().border_subtle));
}

/// Dashed rounded outline in `border-strong` (the import zone).
pub fn dashed_rect(p: &egui::Painter, rect: Rect, r: f32, color: Color32) {
    let mut pts = Vec::new();
    let corners = [
        (pos2(rect.max.x - r, rect.min.y + r), -90.0f32),
        (pos2(rect.max.x - r, rect.max.y - r), 0.0),
        (pos2(rect.min.x + r, rect.max.y - r), 90.0),
        (pos2(rect.min.x + r, rect.min.y + r), 180.0),
    ];
    for (c, a0) in corners {
        for k in 0..=6 {
            let a = (a0 + 90.0 * k as f32 / 6.0).to_radians();
            pts.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
    pts.push(pts[0]);
    p.extend(egui::Shape::dashed_line(&pts, Stroke::new(1.5, color), 5.0, 4.0));
}

/// Empty state: dashed zone, a 60px import button, a title and a hint.
/// Returns the button's response.
pub fn drop_zone(ui: &mut Ui, rect: Rect, id: &str, title: &str, hint: &str, hot: bool) -> Response {
    let t = theme();
    let p = ui.painter().with_clip_rect(rect);
    if hot {
        p.rect_filled(rect, radius(RADIUS_3XL), t.accent_tint);
    }
    dashed_rect(&p, rect, RADIUS_3XL, if hot { t.accent_text } else { t.border_strong });
    let compact = rect.height() < 150.0;
    let btn = if compact { 40.0 } else { 60.0 };
    let block = btn + SPACE_3 + 20.0 + 3.0 + 16.0;
    let top = rect.center().y - block * 0.5;
    let br = Rect::from_min_size(pos2(rect.center().x - btn * 0.5, top), vec2(btn, btn));
    let resp = ui.interact(br, ui.id().with(id), Sense::click());
    button_info(&resp, title, None);
    p.rect_filled(br, radius(if compact { RADIUS_XL } else { 16.0 }), if resp.hovered() { over(t.surface_hover, t.surface_hover) } else { t.surface_hover });
    icons::paint(&p, br, Icon::Download, if compact { 20.0 } else { 26.0 }, if resp.hovered() { t.text_primary } else { t.text_secondary });
    p.text(pos2(rect.center().x, br.max.y + SPACE_3), Align2::CENTER_TOP, title, fonts::font(14.0, Weight::SemiBold), t.text_primary);
    p.text(pos2(rect.center().x, br.max.y + SPACE_3 + 23.0), Align2::CENTER_TOP, hint, fonts::font(12.0, Weight::Regular), t.text_muted);
    focus_ring(ui, &resp, br, 16.0);
    resp
}

/// Muted helper line.
pub fn hint(ui: &mut Ui, text: &str) -> Response {
    ui.label(egui::RichText::new(text).font(fonts::font(12.0, Weight::Regular)).color(theme().text_muted))
}

/// Round the corners of something already painted square (a thumbnail, the
/// preview) by covering them with the surface colour behind it.
pub fn corner_mask(p: &egui::Painter, rect: Rect, r: f32, behind: Color32, top: bool, bottom: bool) {
    let corner = |corner: Pos2, centre: Pos2, a0: f32| {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(corner, behind);
        for k in 0..=6 {
            let a = (a0 + 90.0 * k as f32 / 6.0).to_radians();
            mesh.colored_vertex(centre + vec2(a.cos(), a.sin()) * r, behind);
        }
        for k in 0..6 {
            mesh.add_triangle(0, 1 + k, 2 + k);
        }
        p.add(mesh);
    };
    // Half a pixel wider than the rect so no sliver of the picture shows.
    let o = rect.expand(0.5);
    if top {
        corner(o.left_top(), pos2(rect.min.x + r, rect.min.y + r), 180.0);
        corner(o.right_top(), pos2(rect.max.x - r, rect.min.y + r), 270.0);
    }
    if bottom {
        corner(o.right_bottom(), pos2(rect.max.x - r, rect.max.y - r), 0.0);
        corner(o.left_bottom(), pos2(rect.min.x + r, rect.max.y - r), 90.0);
    }
}

/// Small status dot on the corner of an icon button (content on screen).
pub fn badge_dot(p: &egui::Painter, rect: Rect, color: Color32, behind: Color32) {
    let c = pos2(rect.max.x - 6.0, rect.min.y + 6.0);
    p.circle_filled(c, 4.5, behind);
    p.circle_filled(c, 3.0, color);
}

/// Soft shadow for floating panels (menus, pickers).
pub fn popup_shadow() -> egui::epaint::Shadow {
    let t = theme();
    let (_, _, _, color) = t.shadow_preview.drop.unwrap_or((0.0, 0.0, 0.0, Color32::from_black_alpha(120)));
    egui::epaint::Shadow { offset: [0, 10], blur: 24, spread: 0, color: with_alpha(color, if t.dark { 0.5 } else { 0.28 }) }
}

/// Frame for floating panels: `surface-raised`, hairline, `radius-lg`.
pub fn popup_frame() -> egui::Frame {
    let t = theme();
    egui::Frame::new()
        .fill(t.surface_raised)
        .stroke(Stroke::new(1.0, over(t.surface_raised, t.border_strong)))
        .corner_radius(radius(RADIUS_LG))
        .shadow(popup_shadow())
}
