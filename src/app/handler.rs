//! External-event routing: hotkey ids and menu events become actions.

use muda::MenuEvent;

use super::{Action, App};
use crate::domain::{DisplayBackend, monitor_at};
use crate::platform::hotkey::{self, HotkeyAction};

impl<B: DisplayBackend> App<B> {
    pub(super) fn on_hotkey(&mut self, id: i32) {
        match hotkey::action_for_hotkey(id) {
            Some(HotkeyAction::MonitorIndex(index)) => {
                let result = monitor_at(&self.monitors, index)
                    .and_then(|key| self.backend.switch_to_single(key));
                self.finish(result, hotkey::describe_hotkey(id));
            }
            Some(HotkeyAction::Extend) => self.handle(Action::Extend),
            None => {
                debug_assert!(false, "unknown hotkey id: {id}");
                tracing::warn!(hotkey_id = id, "unknown hotkey id ignored");
            }
        }
    }
    pub(super) fn poll_menu(&mut self) {
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            let id_str = event.id.0.as_str();
            match Action::from_menu_event(id_str) {
                Some(action) => self.handle(action),
                None => {
                    debug_assert!(false, "unknown menu id: {id_str}");
                    tracing::warn!(menu_id = id_str, "unknown menu id ignored");
                }
            }
        }
    }
}
