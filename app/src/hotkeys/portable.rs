//! macOS and Linux: every combination is registered with the system, which swallows the key.
//! Wayland has no such registration; there, desktop shortcuts run `yapdeck --play`.

use super::{key::Mods, Combo};
use crate::{app::App, util::lock};
use std::{collections::HashMap, sync::Mutex};
use tauri::{plugin::TauriPlugin, Manager, Wry};
use tauri_plugin_global_shortcut::{Builder, GlobalShortcutExt, Shortcut, ShortcutState};

#[derive(Default)]
pub struct Listener {
    /// By shortcut id.
    registered: Mutex<HashMap<u32, Combo>>,
}

pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new()
        .with_handler(|handle, shortcut, event| {
            let Some(app) = handle.try_state::<App>() else {
                return;
            };
            let combo = lock(&app.hotkeys.listener.registered)
                .get(&shortcut.id())
                .copied();
            match (combo, event.state()) {
                (Some(combo), ShortcutState::Pressed) => app.key_down(combo.key, combo.mods),
                (Some(combo), ShortcutState::Released) => app.key_up(combo.key),
                (None, _) => {}
            }
        })
        .build()
}

impl Listener {
    pub fn listen(&self, app: &App, combos: Vec<Combo>) {
        let shortcuts = app.handle.global_shortcut();
        let mut registered = lock(&self.registered);
        registered.retain(|_, combo| {
            let keep = combos.contains(combo);
            if !keep {
                if let Some(shortcut) = shortcut(*combo) {
                    let _ = shortcuts.unregister(shortcut);
                }
            }
            keep
        });
        let mut refused = Vec::new();
        for combo in combos {
            if registered.values().any(|known| *known == combo) {
                continue;
            }
            match shortcut(combo).map(|s| (s.id(), shortcuts.register(s))) {
                Some((id, Ok(()))) => {
                    registered.insert(id, combo);
                }
                _ => refused.push(combo),
            }
        }
        drop(registered);
        for combo in refused {
            app.problem("hotkey", combo.to_string());
        }
    }
}

/// Mouse buttons cannot be registered.
fn shortcut(combo: Combo) -> Option<Shortcut> {
    let mut text = String::new();
    for (mods, name) in [
        (Mods::CTRL, "control+"),
        (Mods::ALT, "alt+"),
        (Mods::SHIFT, "shift+"),
        (Mods::META, "super+"),
    ] {
        if combo.mods.contains(mods) {
            text += name;
        }
    }
    text += combo.key.name();
    (!combo.key.is_mouse()).then(|| text.parse().ok()).flatten()
}
