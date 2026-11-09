//! Bible look: the theme used for scripture slides, and the two text boxes
//! of a scripture slide — the verse (the theme slide's main text box) and the
//! cite, "Book 1:1" (a text element named "Cite" on the same theme slide).
//! Both boxes are edited with the normal editor.

use super::*;

/// Name of the theme-slide text element that holds the cite.
pub(super) const CITE_NAME: &str = "Cite";
/// Placeholder shown in the editor; replaced by the real reference when shown.
const CITE_SAMPLE: &str = "Book 1:1";

/// The cite box used when the theme slide has none.
pub(super) fn default_cite() -> Element {
    Element {
        name: CITE_NAME.into(),
        kind: ElementKind::Text,
        text: CITE_SAMPLE.into(),
        style: TextStyle {
            size: 40.0,
            box_rect: [0.05, 0.86, 0.90, 0.09],
            color: Rgba::rgb(225, 225, 225),
            valign: VAlign::Center,
            align: TextAlign::Center,
            ..TextStyle::default()
        },
        ..Default::default()
    }
}

/// A cite box placed so it does not collide with the verse box:
/// under it when there is room, otherwise just above it.
pub(super) fn cite_for(verse: &TextStyle) -> Element {
    let mut e = default_cite();
    let [x, y, w, h] = verse.box_rect;
    let ch = 0.08;
    let cy = if y + h + ch <= 0.97 { (y + h + 0.01).max(0.86) } else if y - ch - 0.01 >= 0.02 { y - ch - 0.01 } else { 0.88 };
    e.style.box_rect = [x.max(0.02), cy.min(0.97 - ch), w.min(0.96), ch];
    e
}

/// Which element of a theme slide is the cite: the one named "Cite", else the first text box.
pub(super) fn cite_index(slide: &Slide) -> Option<usize> {
    slide
        .elements
        .iter()
        .position(|e| e.name.eq_ignore_ascii_case(CITE_NAME) && matches!(e.kind, ElementKind::Text))
        .or_else(|| slide.elements.iter().position(|e| matches!(e.kind, ElementKind::Text)))
}

/// What a scripture slide looks like right now.
pub(super) struct BibleLook {
    pub verse: TextStyle,
    /// Theme elements (front first); `cite` points at the cite among them.
    pub elements: Vec<Element>,
    pub cite: usize,
    pub background: Option<Background>,
}

impl PresenterApp {
    pub(super) fn bible_look(&self) -> BibleLook {
        let fallback = || BibleLook { verse: TextStyle { size: 72.0, ..TextStyle::default() }, elements: vec![default_cite()], cite: 0, background: None };
        let Some((t, s)) = self.lib.settings.bible_theme.and_then(|r| self.lib.theme_slide(r)) else { return fallback() };
        let mut elements = s.elements.clone();
        let cite = match cite_index(s) {
            Some(i) => i,
            None => {
                // No cite box on the theme slide: add one next to the verse box.
                elements.insert(0, cite_for(s.style.as_ref().unwrap_or(&t.style)));
                0
            }
        };
        BibleLook {
            verse: s.style.clone().unwrap_or_else(|| t.style.clone()),
            elements,
            cite,
            background: s.background.clone().or_else(|| t.background.clone()),
        }
    }

    fn bible_theme_label(&self) -> String {
        match self.lib.settings.bible_theme.and_then(|r| self.lib.theme_slide(r)) {
            Some((t, s)) => format!("{} · {}", t.name, s.group),
            None => "None".into(),
        }
    }

    /// Theme dropdown, "Edit text boxes…" and the cite option. Returns true when slides must be rebuilt.
    pub(super) fn bible_theme_row(&mut self, ui: &mut egui::Ui) -> bool {
        let mut rebuild = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("Theme");
            let current = self.lib.settings.bible_theme;
            let mut picked = None;
            ui.menu_button(format!("{}  ⏷", self.bible_theme_label()), |ui| {
                picked = self.theme_picker_menu(ui, current);
            })
            .response
            .on_hover_text("Theme for scripture slides: background, verse text box and cite box");
            if let Some(r) = picked {
                self.mutate("", |l| l.settings.bible_theme = r);
                rebuild = true;
            }
            if ui.button("Edit text boxes…").on_hover_text("Move, resize and format the verse and the cite (Book 1:1) in the editor").clicked() {
                self.edit_bible_layout();
            }
            let mut v = self.lib.settings.bible_cite_version;
            if ui.checkbox(&mut v, "Version").on_hover_text("Add the translation (e.g. KJV) after the reference").changed() {
                self.mutate("", |l| l.settings.bible_cite_version = v);
                rebuild = true;
            }
        });
        rebuild
    }

    /// Open the scripture theme slide in the editor, with a cite box to adjust.
    pub(super) fn edit_bible_layout(&mut self) {
        let mut target = self.lib.settings.bible_theme.filter(|r| self.lib.theme_slide(*r).is_some());
        self.mutate("", |l| {
            if target.is_none() {
                // Start from the "Scripture" theme, or make one.
                let existing = l.themes.iter().find(|t| t.name.eq_ignore_ascii_case("Scripture")).and_then(|t| t.slides.first().map(|s| ThemeRef { theme: t.id, slide: s.id }));
                target = Some(match existing {
                    Some(r) => r,
                    None => {
                        let tid = l.new_id();
                        let mut s = l.new_slide("Verse text goes here", "Verse");
                        s.style = Some(TextStyle { size: 66.0, ..TextStyle::default() });
                        let r = ThemeRef { theme: tid, slide: s.id };
                        l.themes.push(Presentation {
                            id: tid,
                            name: "Scripture".into(),
                            kind: PresentationKind::Theme,
                            background: Some(Background::Solid(Rgba::rgb(0, 0, 0))),
                            slides: vec![s],
                            ..Default::default()
                        });
                        r
                    }
                });
            }
            let r = target.expect("set above");
            l.settings.bible_theme = Some(r);
            let cite_id = l.new_id();
            if let Some(t) = l.themes.iter_mut().find(|t| t.id == r.theme) {
                let base = t.style.clone();
                if let Some(s) = t.slides.iter_mut().find(|s| s.id == r.slide) {
                    if cite_index(s).is_none() {
                        let cite = cite_for(s.style.as_ref().unwrap_or(&base));
                        s.elements.insert(0, Element { id: cite_id, ..cite });
                    }
                }
            }
        });
        let Some(r) = target else { return };
        self.apply_theme_action(super::themes_ui::ThemeAction::Edit(r.theme));
        if let Some(i) = self.lib.themes.iter().find(|t| t.id == r.theme).and_then(|t| t.slides.iter().position(|s| s.id == r.slide)) {
            self.sel_slide = i;
        }
        self.notify("Scripture look: the main text box is the verse, the \"Cite\" box shows Book 1:1");
    }
}
