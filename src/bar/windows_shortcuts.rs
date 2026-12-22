//! Optional global shortcuts for the Windows control bar.
//! RegisterHotKey sends only the requested chords to the event loop.
use super::*;

const SHOW: i32 = 0x4610;
const STOP: i32 = 0x4611;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Chord {
    modifiers: u32,
    key: u8,
}

impl Chord {
    fn parse(label: &str) -> Option<Self> {
        // Win32 MOD_CONTROL (2) combined with MOD_ALT (1) or MOD_SHIFT (4).
        let (prefix, key) = label.rsplit_once('+')?;
        let modifiers = match prefix {
            "Ctrl+Alt" => 3,
            "Ctrl+Shift" => 6,
            _ => return None,
        };
        let [key] = *key.as_bytes() else { return None };
        (key.is_ascii_uppercase() || key.is_ascii_digit()).then_some(Self { modifiers, key })
    }

    fn matches(self, param: isize) -> bool {
        let key = (param as u32 >> 16) as u16;
        let modifiers = param as u32 & 0xffff;
        key == u16::from(self.key) && modifiers == self.modifiers
    }
}

#[derive(Default, Debug)]
pub(super) struct Bindings {
    requested: [Option<String>; 2],
    active: [Option<Chord>; 2],
}

impl Bindings {
    pub(super) fn refresh(
        &mut self,
        cfg: &ConfigFile,
        mut bind: impl FnMut(i32, Option<Chord>) -> bool,
    ) -> bool {
        let wanted = [&cfg.windows_show_hotkey, &cfg.windows_stop_hotkey];
        let ids = [SHOW, STOP];
        if self.requested.iter().eq(wanted) {
            return false;
        }
        for (index, id) in ids.into_iter().enumerate() {
            if self.active[index].take().is_some() {
                bind(id, None);
            }
        }
        // A duplicate in a hand-edited config must never displace Stop.
        for index in [1, 0] {
            self.requested[index].clone_from(wanted[index]);
            if let Some(chord) = wanted[index].as_deref().and_then(Chord::parse)
                && !self.active.contains(&Some(chord))
                && bind(ids[index], Some(chord))
            {
                self.active[index] = Some(chord);
            }
        }
        self.failed(0) || self.failed(1)
    }

    fn failed(&self, index: usize) -> bool {
        self.requested[index].is_some() && self.active[index].is_none()
    }

    pub(super) fn action(&self, id: i32, param: isize) -> Option<BarEvent> {
        // Reject messages queued before the shortcut changed.
        match id {
            SHOW if self.active[0]?.matches(param) => Some(BarEvent::Activate),
            STOP if self.active[1]?.matches(param) => Some(BarEvent::StopShortcut),
            _ => None,
        }
    }

    pub(super) fn editor(&self, ui: &mut egui::Ui, p: &Palette, s: &mut SettingsEditor) -> bool {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            row_label(ui, p, "Global shortcuts");
            for (index, label) in ["Show bar", "Stop"].into_iter().enumerate() {
                ui.label(label);
                let (slot, other) = if index == 0 {
                    (&mut s.windows_show_hotkey, &s.windows_stop_hotkey)
                } else {
                    (&mut s.windows_stop_hotkey, &s.windows_show_hotkey)
                };
                egui::ComboBox::from_id_salt(("windows_hotkey", index))
                    .selected_text(slot.as_deref().unwrap_or("Off"))
                    .width(136.0)
                    .truncate()
                    .show_ui(ui, |ui| {
                        changed |= ui.selectable_value(slot, None, "Off").clicked();
                        for prefix in ["Ctrl+Alt", "Ctrl+Shift"] {
                            for key in ('A'..='Z').chain('0'..='9') {
                                let name = format!("{prefix}+{key}");
                                if other.as_ref() != Some(&name) {
                                    changed |= ui
                                        .selectable_value(slot, Some(name.clone()), name)
                                        .clicked();
                                }
                            }
                        }
                    });
                if self.failed(index) {
                    ui.label(RichText::new("Unavailable").color(p.amber))
                        .on_hover_text(
                            "Invalid shortcut or already in use. Choose another combination.",
                        );
                }
            }
        });
        changed
    }
}

#[cfg(windows)]
impl Bindings {
    pub(super) fn sync(&mut self, cfg: &ConfigFile) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
        };
        // A null HWND ties registration and delivery to this winit thread.
        self.refresh(cfg, |id, chord| unsafe {
            match chord {
                Some(c) => {
                    RegisterHotKey(
                        std::ptr::null_mut(),
                        id,
                        c.modifiers | MOD_NOREPEAT,
                        u32::from(c.key),
                    ) != 0
                }
                None => UnregisterHotKey(std::ptr::null_mut(), id) != 0,
            }
        })
    }
}

#[cfg(windows)]
impl Drop for Bindings {
    fn drop(&mut self) {
        self.sync(&ConfigFile::default());
    }
}

#[cfg(windows)]
pub(super) fn on_message(
    sender: mpsc::UnboundedSender<BarEvent>,
    repaint: Arc<Mutex<Option<egui::Context>>>,
) -> eframe::EventLoopBuilderHook {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, WM_HOTKEY};
    use winit::platform::windows::EventLoopBuilderExtWindows;
    Box::new(move |builder| {
        builder.with_msg_hook(move |ptr| {
            // SAFETY: winit supplies a valid MSG for the duration of this callback.
            let msg = unsafe { &*ptr.cast::<MSG>() };
            let id = msg.wParam as i32;
            if !msg.hwnd.is_null() || msg.message != WM_HOTKEY || !matches!(id, SHOW | STOP) {
                return false;
            }
            emit(&sender, &repaint, BarEvent::Hotkey(id, msg.lParam));
            true
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn message(key: u8) -> isize {
        (isize::from(key) << 16) | 3
    }

    fn example() -> ConfigFile {
        ConfigFile {
            windows_show_hotkey: Some("Ctrl+Alt+F".into()),
            windows_stop_hotkey: Some("Ctrl+Alt+S".into()),
            ..Default::default()
        }
    }

    #[test]
    fn shortcuts_are_opt_in_and_ignore_stale_messages() -> Result<()> {
        let mut bindings = Bindings::default();
        let mut calls = vec![];
        let mut bind = |id, chord| {
            calls.push((id, chord));
            true
        };
        assert!(!bindings.refresh(&ConfigFile::default(), &mut bind));
        assert!(!bindings.refresh(&example(), &mut bind));
        assert!(!bindings.refresh(&example(), &mut bind));
        assert!(bindings.action(STOP, message(b'S')).is_some());
        assert!(bindings.action(STOP, message(b'F')).is_none());
        assert!(bindings.action(STOP, message(b'S') ^ 1).is_none());
        assert!(bindings.action(999, message(b'S')).is_none());
        assert!(!bindings.refresh(&ConfigFile::default(), &mut bind));
        assert_eq!(calls.len(), 4);
        assert_eq!(&calls[2..], [(SHOW, None), (STOP, None)]);
        assert!(bindings.action(STOP, message(b'S')).is_none());
        let opts = Options::parse_from(["freefall", "--bar"]);
        let mut settings = SettingsEditor::from_options(&opts);
        settings.load_from_config(&example(), None);
        let saved = settings.to_config_file()?;
        assert_eq!(saved.windows_show_hotkey, example().windows_show_hotkey);
        assert_eq!(saved.windows_stop_hotkey, example().windows_stop_hotkey);
        Ok(())
    }

    #[test]
    fn unavailable_combinations_cannot_dispatch() {
        let mut bindings = Bindings::default();
        assert!(bindings.refresh(&example(), |id, _| id != STOP));
        assert!(bindings.failed(1));
        assert!(bindings.action(STOP, message(b'S')).is_none());
        let mut duplicate = example();
        duplicate.windows_show_hotkey = duplicate.windows_stop_hotkey.clone();
        assert!(bindings.refresh(&duplicate, |_, _| true));
        assert!(bindings.failed(0));
        assert!(!bindings.failed(1));
        assert!(
            Chord::parse("Ctrl+Shift+0")
                .unwrap()
                .matches(message(b'0') ^ 5)
        );
        for invalid in ["", "S", "Ctrl+Alt+ß", "Ctrl+Alt+SS", "Ctrl+Alt+!"] {
            assert!(Chord::parse(invalid).is_none());
        }
        bindings.refresh(&ConfigFile::default(), |_, _| true);
    }

    #[test]
    fn show_never_connects_and_repeated_stop_never_reconnects() {
        let mut state = BarState::new(Options::parse_from(["freefall", "--bar"]));
        state.shortcuts.refresh(&example(), |_, _| true);
        state.bar_visible = false;
        let show = state
            .apply_bar_event(BarEvent::Hotkey(SHOW, message(b'F')))
            .unwrap();
        assert!(show.focus && state.bar_visible && show.action.is_none());
        for phase in [
            ConnectionState::Connecting,
            ConnectionState::Connected,
            ConnectionState::Demo,
            ConnectionState::Disconnected,
        ] {
            state.connection = phase;
            let effect = state
                .apply_bar_event(BarEvent::Hotkey(STOP, message(b'S')))
                .unwrap();
            assert_eq!(effect.action, Some(BarAction::EmergencyStop));
            assert_eq!(state.connection, ConnectionState::Disconnected);
        }
        state.shortcuts.refresh(&ConfigFile::default(), |_, _| true);
    }
}
