//! Windows: the launcher's updates and its install (Start menu, desktop, installed apps); see windows.rs.

use serde_json::Value;

use crate::net::Item;
use crate::out::R;
use crate::windows;

pub fn latest_launcher(data: Option<&Value>) -> Option<(String, Item)> {
    windows::latest_launcher(data)
}

pub fn update() -> R<Option<String>> {
    windows::update()
}

pub fn install() -> R<Option<String>> {
    windows::install()
}

pub fn refresh_install() {
    windows::after_update();
}

pub fn is_installed() -> bool {
    windows::is_installed_copy()
}
