use crate::{app::App, window};
use serde_json::Value;
use std::sync::OnceLock;
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Wry,
};

/// Language code and JSON text of every file in `app/tray`.
static LANGUAGES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/tray_languages.rs"));

#[derive(Default)]
pub struct Tray(OnceLock<Items>);

struct Items {
    open: MenuItem<Wry>,
    stop: MenuItem<Wry>,
    voice: CheckMenuItem<Wry>,
    hotkeys: CheckMenuItem<Wry>,
    quit: MenuItem<Wry>,
}

/// The menu's words in one language, with English for whatever is missing.
struct Words {
    language: Value,
    english: Value,
}

impl Words {
    fn new(language: Option<&str>) -> Self {
        let language = language
            .map(str::to_owned)
            .or_else(sys_locale::get_locale)
            .unwrap_or_default();
        Self {
            language: find(&language).unwrap_or_default(),
            english: find("en").unwrap_or_default(),
        }
    }

    fn get(&self, name: &str) -> &str {
        self.language[name]
            .as_str()
            .or(self.english[name].as_str())
            .unwrap_or_default()
    }
}

/// `pt-BR` finds `pt-BR.json`, or else `pt.json`.
fn find(language: &str) -> Option<Value> {
    let language = language.replace('_', "-");
    let general = language.split('-').next().unwrap_or_default();
    let exact = |wanted: &str| {
        LANGUAGES
            .iter()
            .find(|(code, _)| code.eq_ignore_ascii_case(wanted))
    };
    let (_, text) = exact(&language).or_else(|| exact(general))?;
    serde_json::from_str(text).ok()
}

/// A text for before there is a window, in the system's language.
pub fn system_word(name: &str) -> String {
    Words::new(None).get(name).to_owned()
}

impl App {
    pub fn create_tray(&self) -> tauri::Result<()> {
        let handle = &self.handle;
        let words = Words::new(self.settings().language.as_deref());
        let item = |id: &str| MenuItem::with_id(handle, id, words.get(id), true, None::<&str>);
        let check =
            |id: &str| CheckMenuItem::with_id(handle, id, words.get(id), true, false, None::<&str>);
        let items = Items {
            open: item("open")?,
            stop: item("stop")?,
            voice: check("voice")?,
            hotkeys: check("hotkeys")?,
            quit: item("quit")?,
        };
        let line = || PredefinedMenuItem::separator(handle);
        let menu = Menu::with_items(
            handle,
            &[
                &items.open,
                &line()?,
                &items.stop,
                &items.voice,
                &items.hotkeys,
                &line()?,
                &items.quit,
            ],
        )?;
        let mut icon = TrayIconBuilder::with_id("main")
            .tooltip("Yapdeck")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|handle, event| {
                crate::app::with(handle, |app| app.use_tray(event.id().as_ref()))
            })
            .on_tray_icon_event(|icon, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    window::show(icon.app_handle());
                }
            });
        if let Some(image) = handle.default_window_icon() {
            icon = icon.icon(image.clone());
        }
        icon.build(handle)?;
        let _ = self.tray.0.set(items);
        self.refresh_tray();
        Ok(())
    }

    fn use_tray(&self, item: &str) {
        match item {
            "open" => self.show_window(),
            "stop" => self.stop_all(),
            "voice" => {
                let result = self.switch_voice(None);
                self.report(result);
                // The system has already flipped the check mark, even if that failed.
                self.refresh_tray();
            }
            "hotkeys" => {
                self.change_settings(|settings| {
                    settings.hotkeys_enabled = !settings.hotkeys_enabled
                });
            }
            "quit" => self.handle.exit(0),
            _ => {}
        }
    }

    /// Menus belong to the main thread, so this happens a moment later.
    pub fn refresh_tray(&self) {
        let update = |handle: &AppHandle| {
            crate::app::with(handle, |app| {
                let Some(items) = app.tray.0.get() else {
                    return;
                };
                let settings = app.settings();
                let words = Words::new(settings.language.as_deref());
                // Fails only if the menu is gone, and then nobody sees it.
                let _ = items.open.set_text(words.get("open"));
                let _ = items.stop.set_text(words.get("stop"));
                let _ = items.voice.set_text(words.get("voice"));
                let _ = items.hotkeys.set_text(words.get("hotkeys"));
                let _ = items.quit.set_text(words.get("quit"));
                let _ = items.voice.set_checked(app.voice_state().on);
                let _ = items.hotkeys.set_checked(settings.hotkeys_enabled);
            })
        };
        let handle = self.handle.clone();
        let _ = self.handle.run_on_main_thread(move || update(&handle));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_is_valid_and_uses_known_words() {
        let english = find("en").unwrap();
        let known = english.as_object().unwrap();
        for (code, text) in LANGUAGES {
            let words: Value = serde_json::from_str(text).unwrap();
            let words = words.as_object().unwrap();
            assert!(words.keys().all(|key| known.contains_key(key)), "{code}");
        }
    }

    #[test]
    fn unknown_languages_fall_back_to_english() {
        assert_eq!(Words::new(Some("xx-YY")).get("quit"), "Quit");
        assert_eq!(Words::new(Some("en_GB")).get("stop"), "Stop all sounds");
        assert_eq!(Words::new(Some("en")).get("nothing"), "");
    }
}
