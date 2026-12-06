//! osu!.db's ban flag. When a server answers a login with -3 ("You are banned"), osu! saves "no logins" at byte 8
//! (0 = locked, 1 = fine) and stays locked on every server for a day. Older files have no such flag: byte 8 is
//! something else there. Clearing it only changes this computer: a ban on a server stays.

use std::fs;
use std::io::{IsTerminal, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::logs::log;
use crate::out::{ask, fail, say, R};
use crate::sys::osu_running;

pub use crate::stable::find_ban_flags;

const OSU_DB_FLAG_FROM: u32 = 20121023;
const OSU_DB_FLAG_OFFSET: u64 = 8;

pub fn osu_db_flagged(path: &Path) -> bool {
    let mut head = [0u8; OSU_DB_FLAG_OFFSET as usize + 1];
    let Ok(mut f) = fs::File::open(path) else { return false };
    if f.read_exact(&mut head).is_err() {
        return false;
    }
    u32::from_le_bytes([head[0], head[1], head[2], head[3]]) >= OSU_DB_FLAG_FROM && head[OSU_DB_FLAG_OFFSET as usize] == 0
}

/// Clears the flag, keeping the file as it was in osu!.db.bak.
pub fn clear_ban_flag(path: &Path) -> R<()> {
    if !osu_db_flagged(path) {
        return Ok(());
    }
    let mut bak = path.as_os_str().to_owned();
    bak.push(".bak");
    fs::copy(path, PathBuf::from(bak))?;
    let mut f = fs::OpenOptions::new().write(true).open(path)?;
    f.seek(SeekFrom::Start(OSU_DB_FLAG_OFFSET))?;
    f.write_all(&[1])?;
    log(&format!("Ban flag cleared in {}", path.display()));
    Ok(())
}

/// `somtum ban-flag [--remove]`; in a terminal without --remove it asks before removing.
pub fn ban_flag(args: &[String]) -> R<Option<String>> {
    if let Some(unknown) = args.iter().find(|a| *a != "--remove") {
        return fail(format!("Unknown option \"{unknown}\". Use: somtum ban-flag [--remove]"));
    }
    let paths = find_ban_flags();
    if paths.is_empty() {
        say("No ban flag found.");
        return Ok(None);
    }
    for p in &paths {
        say(&format!("Ban flag found in {}", p.display()));
    }
    let mut remove_it = !args.is_empty();
    if !remove_it && std::io::stdin().is_terminal() {
        remove_it = matches!(ask("Remove it? [y/N] ").to_lowercase().as_str(), "y" | "yes");
    } else if !remove_it {
        say("To remove it: somtum ban-flag --remove");
    }
    if !remove_it {
        return Ok(None);
    }
    if osu_running() {
        return fail("Close osu! first: it writes osu!.db again when it exits.");
    }
    for p in &paths {
        clear_ban_flag(p)?;
    }
    say("Done. A backup is next to each, as osu!.db.bak.");
    Ok(None)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ban_flag_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("osu!.db");
        let mut data = 20140609u32.to_le_bytes().to_vec();
        data.extend([0, 0, 0, 0, 0, 9, 9]);
        fs::write(&p, &data).unwrap();
        assert!(osu_db_flagged(&p));
        clear_ban_flag(&p).unwrap();
        assert!(!osu_db_flagged(&p));
        assert_eq!(fs::read(&p).unwrap()[8], 1);
        assert_eq!(fs::read(dir.path().join("osu!.db.bak")).unwrap(), data);
        // Before the flag existed, byte 8 means something else.
        let mut old = 20120101u32.to_le_bytes().to_vec();
        old.extend([0; 6]);
        fs::write(&p, &old).unwrap();
        assert!(!osu_db_flagged(&p));
    }
}
