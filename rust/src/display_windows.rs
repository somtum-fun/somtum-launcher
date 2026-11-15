//! Windows: the window always opens (it draws with GDI, which every Windows has).

use std::process::Command;

pub const IN_STEAM_RUN: &str = "SOMTUM_IN_STEAM_RUN";

pub fn prepare(_args: &[String]) -> Result<(), String> {
    Ok(())
}

pub fn retry_in_steam_run(_args: &[String], _why: &str) {}

pub fn clean_child_env(_cmd: &mut Command) {}

pub fn help() -> String {
    "The launcher's window couldn't open.".to_string()
}
