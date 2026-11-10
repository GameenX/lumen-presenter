//! Windows-style in-place rename, shared by every list whose rows can be renamed:
//! click the already-selected row (after the double-click time) or press F2 and the
//! name turns into a text box with the whole name selected; Enter or a click elsewhere
//! keeps it, Escape cancels.

use super::*;

pub(super) const LIBRARY: u8 = 1;
pub(super) const PLAYLIST: u8 = 2;
pub(super) const MEDIA_PLAYLIST: u8 = 3;
pub(super) const OBJECT: u8 = 4;
pub(super) const SCREEN: u8 = 5;
pub(super) const HEADER: u8 = 6;

struct Editing {
    scope: u8,
    id: u64,
    text: String,
    orig: String,
    /// Focus the box with everything selected on its first frame.
    fresh: bool,
}

#[derive(Default)]
pub(super) struct Rename {
    edit: Option<Editing>,
    /// A click on the already-selected row: (scope, id, name, time). It opens once the
    /// double-click window passed without a double-click, as in Windows Explorer.
    arm: Option<(u8, u64, String, f64)>,
}

impl Rename {
    pub fn editing(&self, scope: u8, id: u64) -> bool {
        self.edit.as_ref().is_some_and(|e| e.scope == scope && e.id == id)
    }

    pub fn start(&mut self, scope: u8, id: u64, current: &str) {
        self.arm = None;
        self.edit = Some(Editing { scope, id, text: current.to_owned(), orig: current.to_owned(), fresh: true });
    }

    /// Call when a row was clicked; `was_selected` is whether it was selected before this click.
    pub fn row_clicked(&mut self, ui: &egui::Ui, scope: u8, id: u64, current: &str, was_selected: bool) {
        self.arm = was_selected.then(|| (scope, id, current.to_owned(), ui.input(|i| i.time)));
    }

    /// A double-click is not a rename.
    pub fn row_double_clicked(&mut self) {
        self.arm = None;
    }

    /// Opens the armed rename once the double-click time has passed. Call once per frame.
    pub fn tick(&mut self, ctx: &egui::Context) {
        if let Some((scope, id, name, at)) = self.arm.clone() {
            if ctx.input(|i| i.time) - at >= 0.5 {
                self.start(scope, id, &name);
            } else {
                ctx.request_repaint();
            }
        }
    }

    /// F2 on the selected row. Call only for the selected row, and only while the pointer
    /// is over the list it belongs to (so lists shown side by side don't both react).
    pub fn f2(&mut self, ui: &egui::Ui, scope: u8, id: u64, current: &str) {
        if self.edit.is_none() && !ui.memory(|m| m.focused().is_some()) && ui.input(|i| i.key_pressed(egui::Key::F2)) {
            self.start(scope, id, current);
        }
    }

    /// Draws the name box at `rect` while this row is being renamed. Returns the new name
    /// once it is confirmed (and different, non-empty); `None` otherwise.
    pub fn edit_box(&mut self, ui: &mut egui::Ui, rect: Rect, scope: u8, id: u64, font: egui::FontId) -> Option<String> {
        let ed = self.edit.as_mut().filter(|e| e.scope == scope && e.id == id)?;
        let te = ui.put(
            rect,
            egui::TextEdit::singleline(&mut ed.text).id_salt(("inline_rename", scope, id)).font(font).margin(vec2(4.0, 2.0)),
        );
        if ed.fresh {
            ed.fresh = false;
            te.request_focus();
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), te.id) {
                let n = ed.text.chars().count();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                st.store(ui.ctx(), te.id);
            }
            return None;
        }
        if te.lost_focus() || (!te.has_focus() && ui.input(|i| i.focused)) {
            let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let name = ed.text.trim().to_owned();
            let changed = !cancel && !name.is_empty() && name != ed.orig;
            self.edit = None;
            return changed.then_some(name);
        }
        None
    }
}
