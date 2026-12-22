//! Local previews exist only while the disconnected Context pane is open.
use super::*;
use crate::task_memory::Listing;
use uuid::Uuid;

#[derive(Default, Debug)]
pub(super) struct Browser {
    pending: Option<Uuid>,
    listing: Option<Listing>,
    query: String,
    confirm: Option<usize>,
    failed: bool,
}

impl Browser {
    fn request(&mut self, delete: Option<([u8; 32], usize)>) -> BarAction {
        let id = Uuid::new_v4();
        self.pending = Some(id);
        self.listing = None;
        self.confirm = None;
        self.failed = false;
        BarAction::BrowseMemory(id, delete)
    }

    pub(super) fn finish(&mut self, id: Uuid, listing: Option<Listing>) {
        if self.pending == Some(id) {
            self.pending = None;
            self.failed = listing.is_none();
            self.listing = listing;
        }
    }
}

impl BarApp {
    pub(super) fn history_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let browser = &mut self.state.history;
        let open = browser.pending.is_some() || browser.listing.is_some() || browser.failed;
        let mut refresh = false;
        let mut remove = None;
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            if !open {
                refresh = ui
                    .button("Local history")
                    .on_hover_text("Show saved task previews. This may refresh your login.")
                    .clicked();
                return;
            }
            close = ui.button("Back to notes").clicked();
            ui.label(if self.state.base_opts.mode == Mode::Sandbox {
                "Sandbox"
            } else {
                "Desktop"
            });
            ui.label(self.state.base_opts.accounts.label());
            if browser.pending.is_some() {
                ui.spinner();
            } else {
                refresh = ui.button("Reload").clicked();
            }
        });
        if close {
            *browser = Browser::default();
            return true;
        }
        if browser.failed {
            ui.label("History unavailable or changed. Check your login and close other sessions before reloading.");
        }
        if let Some(list) = &browser.listing {
            if ui
                .add(
                    TextEdit::singleline(&mut browser.query)
                        .hint_text("Search previews")
                        .char_limit(128),
                )
                .changed()
            {
                browser.confirm = None;
            }
            if list.pending {
                ui.label("Read-only while a task is active or queued.");
            } else {
                ui.label("Deleting a local task also removes linked files and items. Unlinked items and server data remain.");
            }
            let query = browser.query.trim().to_lowercase();
            let matches: Vec<_> = list
                .rows
                .iter()
                .enumerate()
                .filter(|(_, (_, text))| query.is_empty() || text.to_lowercase().contains(&query))
                .collect();
            if matches.is_empty() {
                ui.label(if query.is_empty() {
                    "No local history"
                } else {
                    "No matching previews"
                });
            }
            ScrollArea::vertical()
                .id_salt("archive")
                .max_height(164.)
                .show_rows(ui, 26., matches.len(), |ui, range| {
                    for pos in range {
                        let (index, (kind, text)) = matches[pos];
                        ui.push_id(index, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(*kind);
                                ui.monospace((index + 1).to_string());
                                if !list.pending {
                                    if browser.confirm == Some(index) {
                                        if ui.button("Cancel").clicked() {
                                            browser.confirm = None;
                                        }
                                        if ui.button("Delete locally").clicked() {
                                            remove = Some((list.fingerprint, index));
                                        }
                                    } else if ui.button("Delete…").clicked() {
                                        browser.confirm = Some(index);
                                    }
                                }
                                ui.add(egui::Label::new(text.as_str()).truncate())
                                    .on_hover_text(text);
                            })
                        });
                    }
                });
        }
        if refresh || remove.is_some() {
            let action = browser.request(remove);
            self.dispatch(action);
        }
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_profiles_discards_previews_and_late_replies() {
        let mut browser = Browser::default();
        let BarAction::BrowseMemory(old, _) = browser.request(None) else {
            panic!()
        };
        browser = Browser::default();
        let BarAction::BrowseMemory(current, _) = browser.request(None) else {
            panic!()
        };
        browser.finish(
            old,
            Some(Listing {
                fingerprint: [1; 32],
                pending: false,
                rows: vec![("Task", "old".into())],
            }),
        );
        assert!(browser.listing.is_none());
        assert_eq!(browser.pending, Some(current));
        browser.finish(current, None);
        assert!(browser.failed);
    }
}
