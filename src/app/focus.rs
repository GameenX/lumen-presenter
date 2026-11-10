//! Focusable panes. Clicking anywhere inside a pane (on a row, a button or
//! empty space) makes it the active pane: its border lights up faintly and
//! the Delete key acts on whatever is selected inside it.

use super::*;

/// The pane that was clicked last.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Pane {
    None,
    /// Libraries and playlists (left column).
    Library,
    /// The media drawer (bottom bin): its content (media thumbnails, or the
    /// other bin tabs).
    Media,
    /// The media drawer's playlist list subpanel (Media tab only).
    MediaList,
    /// The live / preview column on the right.
    Live,
    /// Show view: the slides of the selected presentation.
    ShowSlides,
    /// Edit: slide list, objects list, canvas and inspector.
    EditSlides,
    EditObjects,
    EditCanvas,
    EditInspector,
    /// Bible: translations, books, chapter numbers, verses, output.
    BibleTranslations,
    BibleBooks,
    BibleChapters,
    BibleVerses,
    BibleOutput,
    /// Reflow: the editable lyrics and the slide preview.
    ReflowText,
    ReflowPreview,
}

impl Pane {
    /// Whether this pane is on screen in `mode`.
    fn shown_in(self, mode: Mode, bin_open: bool) -> bool {
        use Pane::*;
        match self {
            None => false,
            Library | Live => mode != Mode::Edit,
            Media | MediaList => bin_open && matches!(mode, Mode::Show | Mode::Reflow),
            ShowSlides => mode == Mode::Show,
            EditSlides | EditObjects | EditCanvas | EditInspector => mode == Mode::Edit,
            BibleTranslations | BibleBooks | BibleChapters | BibleVerses | BibleOutput => mode == Mode::Bible,
            ReflowText | ReflowPreview => mode == Mode::Reflow,
        }
    }
}

impl PresenterApp {
    /// Register `rect` as `pane`: a mouse press inside it (not on a window or
    /// popup above it) activates the pane, and the active pane gets a faint
    /// accent border. Call it after the pane's content is drawn.
    pub(super) fn focus_pane(&mut self, ui: &egui::Ui, rect: Rect, pane: Pane) {
        let ctx = ui.ctx();
        let press = ctx.input(|i| {
            if i.pointer.primary_pressed() || i.pointer.secondary_pressed() {
                i.pointer.interact_pos()
            } else {
                None
            }
        });
        if let Some(pos) = press {
            // Ignore presses on a window or popup above the pane (a tooltip doesn't count).
            let on_pane = ctx.layer_id_at(pos).is_none_or(|l| l == ui.layer_id() || l.order == egui::Order::Tooltip);
            if rect.contains(pos) && on_pane {
                self.set_pane(pane);
            }
        }
        if self.pane == pane {
            let t = theme();
            let p = ctx.layer_painter(ui.layer_id()).with_clip_rect(rect);
            p.rect_stroke(rect, 0.0, Stroke::new(1.0, with_alpha(t.accent, if t.dark { 0.55 } else { 0.45 })), StrokeKind::Inside);
        }
    }

    fn set_pane(&mut self, pane: Pane) {
        if self.pane == pane {
            return;
        }
        self.pane = pane;
        // Keep the older per-view flags in step with the active pane.
        match pane {
            Pane::EditSlides => self.edit_focus_slides = true,
            Pane::EditObjects | Pane::EditCanvas => self.edit_focus_slides = false,
            Pane::ShowSlides => self.show_focus = ShowFocus::Slides,
            Pane::Media | Pane::MediaList => self.show_focus = ShowFocus::Media,
            _ => {}
        }
    }

    /// The active pane, if it is on screen in the current view.
    pub(super) fn active_pane(&self) -> Pane {
        let list_gone = self.pane == Pane::MediaList && (self.bin != BinTab::Media || self.lib.settings.media_list_hidden);
        if self.pane.shown_in(self.mode, self.bin_open) && !list_gone { self.pane } else { Pane::None }
    }

    /// Delete key: remove what is selected in the active pane.
    pub(super) fn delete_in_pane(&mut self) {
        match self.active_pane() {
            Pane::Library => {
                if matches!(self.show_focus, ShowFocus::Items | ShowFocus::Playlists) {
                    self.delete_focused();
                }
            }
            Pane::Media => self.delete_in_bin(),
            Pane::MediaList => {
                // The selected folder, else the open media playlist.
                let id = self.media_folder_sel.or(match self.media_cat {
                    MediaCat::Playlist(id) => Some(id),
                    _ => None,
                });
                if let Some(id) = id {
                    self.delete_media_playlist(id);
                }
            }
            Pane::ShowSlides | Pane::EditSlides => self.delete_slide(),
            Pane::EditObjects | Pane::EditCanvas => self.delete_selected_element(),
            Pane::BibleTranslations => {
                let id = self.bible.tr_sel.or_else(|| self.lib.settings.bible_selection.first().copied());
                if let Some(t) = id.and_then(|id| self.translations.iter().find(|t| t.id == id)) {
                    self.confirm_delete = Some(PendingDelete::Translation(t.id, t.name.clone()));
                }
            }
            Pane::BibleVerses => {
                if self.bible.sel.take().is_some() {
                    self.rebuild_scripture();
                }
            }
            Pane::ReflowPreview => self.delete_reflow_slide(),
            // Nothing selectable to delete (text fields handle Delete themselves).
            Pane::EditInspector
            | Pane::BibleBooks
            | Pane::BibleChapters
            | Pane::BibleOutput
            | Pane::ReflowText
            | Pane::Live => {}
            Pane::None => {
                // No pane clicked yet: the editor keeps its old behaviour.
                if self.mode == Mode::Edit {
                    if self.edit_focus_slides { self.delete_slide() } else { self.delete_selected_element() }
                } else if self.mode == Mode::Show {
                    self.delete_focused();
                }
            }
        }
    }

    /// Delete in the media drawer: the selected media (from the open media
    /// playlist, or from the bin), or the selected prop on the Props tab.
    fn delete_in_bin(&mut self) {
        match self.bin {
            BinTab::Media => {
                let Some(id) = self.sel_media else { return };
                if let MediaCat::Playlist(pl) = self.media_cat {
                    self.mutate("", |l| {
                        if let Some(p) = l.media_playlists.iter_mut().find(|p| p.id == pl) {
                            p.items.retain(|i| *i != id);
                        }
                    });
                    self.notify("Removed from the media playlist — Ctrl+Z to undo");
                } else {
                    self.mutate("", |l| {
                        l.media.retain(|m| m.id != id);
                        for p in &mut l.media_playlists {
                            p.items.retain(|i| *i != id);
                        }
                    });
                    self.notify("Deleted from the media bin — Ctrl+Z to undo");
                }
                self.sel_media = None;
            }
            BinTab::Props => {
                let Some(id) = self.sel_prop else { return };
                self.mutate("", |l| l.props.retain(|x| x.id != id));
                self.live.props.retain(|(x, _)| x.id != id);
                self.sel_prop = None;
                self.notify("Prop deleted — Ctrl+Z to undo");
            }
            _ => {}
        }
    }
}
