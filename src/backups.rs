//! Save backups: copies of a game's save folders (`save_folders::find`) in
//! ~/.local/share/lobby/save-backups/<game>/<time>/, each with a backup.json saying where every
//! folder came from. Taken after each session Lobby times (`lobby sandbox`, `lobby run`), after
//! each scan for saves that changed outside Lobby (`catch_up`: Steam's own games), before
//! Uninstall deletes anything, before a restore, and when asked (Back up now on the game's page,
//! `lobby backups <game> now`). One with the same files as the newest isn't taken again; the
//! newest `KEEP` are kept. Restoring copies a backup's files to where the game looks for them now
//! (`place`: it may have been installed again somewhere else since); newer files the backup
//! lacks stay, as Ludusavi does.
//!
//! A game that went keeps its backups ("Saved games" in the main menu: `all`). The newest one
//! then is noted (`note_removed`), and offered once the game is back (`offer`).

use crate::library::{Game, Kind};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Backups kept per game.
const KEEP: usize = 20;
/// More than this isn't a save folder (or not one worth copying after every session).
const LIMIT: u64 = 1 << 30;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Backup {
    pub when: u64,
    /// The game's name then (empty in backups made before this was kept, until `note_removed`
    /// fills it in).
    #[serde(default)]
    pub name: String,
    /// Why it was taken ("after playing", "before uninstalling" ...).
    pub why: String,
    pub folders: Vec<Saved>,
    pub files: usize,
    pub bytes: u64,
    /// The files' names, sizes and times, to tell whether anything changed since.
    fingerprint: String,
    #[serde(skip)]
    pub dir: PathBuf,
}

/// A save folder in a backup: where it was, and the folder holding its copy ("0", "1" ...).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Saved {
    pub from: PathBuf,
    pub copy: String,
    /// The game's own folder then, when its saves were in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_folder: Option<PathBuf>,
    /// Not files but this key of the Windows setup's registry (`from` is the registry's file):
    /// the copy holds it as `REGISTRY`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
}

const REGISTRY: &str = "registry.txt";

/// What's backed up of one place, as it is now.
struct Part {
    from: PathBuf,
    files: Vec<(PathBuf, u64, u64)>,
    registry: Option<(String, String)>,
}

pub fn dir(game_id: &str) -> PathBuf {
    crate::store::dir().join("save-backups").join(game_id)
}

/// The game's backups, newest first (Windows saves' replaced copies, kept in the same folder
/// without a backup.json, aren't backups).
pub fn list(game_id: &str) -> Vec<Backup> {
    let mut out: Vec<Backup> = fs::read_dir(dir(game_id))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|d| {
            let mut b: Backup = serde_json::from_str(&fs::read_to_string(d.path().join("backup.json")).ok()?).ok()?;
            b.dir = d.path();
            Some(b)
        })
        .collect();
    out.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| b.dir.cmp(&a.dir)));
    out
}

/// The places worth backing up: the game's save folders, but not one holding its program (some
/// games save beside it: that would copy the whole game). None when they hold only logs.
fn parts(game: &Game) -> Vec<Part> {
    let program = game.program().map(Path::to_path_buf);
    let out: Vec<Part> = crate::save_folders::find(game)
        .into_iter()
        .filter_map(|f| {
            if let Some(key) = f.registry {
                let text = crate::registry::read(f.path.parent()?, &key)?;
                return Some(Part { files: vec![(REGISTRY.into(), text.len() as u64, modified(&fs::metadata(&f.path).ok()?))], from: f.path, registry: Some((key, text)) });
            }
            let list = match f.only {
                Some(only) => only.into_iter().filter_map(|p| fs::metadata(f.path.join(&p)).ok().map(|m| (p, m.len(), modified(&m)))).collect(),
                None if f.path.is_dir() && !program.as_ref().is_some_and(|x| x.starts_with(&f.path)) => files(&f.path),
                None => return None,
            };
            Some(Part { from: f.path, files: list, registry: None })
        })
        .collect();
    if out.iter().any(|p| p.registry.is_some() || p.files.iter().any(|(f, size, _)| *size > 0 && crate::save_folders::is_save(f))) { out } else { Vec::new() }
}

fn modified(m: &fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

/// Every file under a folder (links left out), relative to it, with its size and time.
fn files(root: &Path) -> Vec<(PathBuf, u64, u64)> {
    let mut out = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(meta) = fs::symlink_metadata(e.path()) else { continue };
            if meta.is_dir() {
                todo.push(e.path());
            } else if meta.is_file() {
                out.push((e.path().strip_prefix(root).unwrap_or(&e.path()).to_path_buf(), meta.len(), modified(&meta)));
            }
        }
    }
    out.sort();
    out
}

/// Copies a file with its time (a game may compare save times).
/// Copies a file with its time. A read-only one too (Fallout's Fallout.ini, locked so the
/// game's launcher leaves it alone): the copy is read-only as well, so it's unlocked to be
/// written over or given its time, and locked again.
pub(crate) fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(p) = to.parent() {
        fs::create_dir_all(p)?;
    }
    let unlock = |p: &Path| {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = fs::metadata(p) {
            let _ = fs::set_permissions(p, fs::Permissions::from_mode(m.permissions().mode() | 0o200));
        }
    };
    if fs::metadata(to).is_ok_and(|m| m.permissions().readonly()) {
        unlock(to);
    }
    fs::copy(from, to)?;
    let source = fs::metadata(from)?;
    if let Ok(t) = source.modified() {
        if source.permissions().readonly() {
            unlock(to);
        }
        fs::File::options().write(true).open(to)?.set_modified(t)?;
        fs::set_permissions(to, source.permissions())?;
    }
    Ok(())
}

/// Backs up the game's saves. None when it has none here, or nothing changed since the
/// newest backup.
pub fn take(game: &Game, why: &str) -> Result<Option<Backup>, String> {
    let parts = parts(game);
    let count: usize = parts.iter().map(|p| p.files.len()).sum();
    if count == 0 {
        return Ok(None);
    }
    let bytes: u64 = parts.iter().flat_map(|p| &p.files).map(|(_, size, _)| size).sum();
    if bytes > LIMIT {
        return Err(format!("its save folders hold {}, more than Lobby backs up", crate::windows_saves::size_text(bytes)));
    }
    let mut text = String::new();
    for p in &parts {
        text.push_str(&format!("{}\n", p.from.display()));
        // The registry's file changes every time anything runs in the setup: what it says counts.
        if let Some((key, said)) = &p.registry {
            text.push_str(&format!("{key}\n{said}\n"));
            continue;
        }
        for (path, size, time) in &p.files {
            text.push_str(&format!("{}\t{size}\t{time}\n", path.display()));
        }
    }
    let fingerprint = crate::sha256_hex(text.as_bytes());
    let old = list(&game.id);
    if old.first().is_some_and(|b| b.fingerprint == fingerprint) {
        return Ok(None);
    }

    let when = crate::store::now();
    let base = dir(&game.id);
    let name = (1..).map(|n| if n == 1 { when.to_string() } else { format!("{when}-{n}") }).find(|n| !base.join(n).exists()).unwrap();
    let taking = base.join(format!(".taking-{name}"));
    let _ = fs::remove_dir_all(&taking);
    let result = (|| -> Result<Vec<Saved>, String> {
        let mut saved = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            let copy_dir = taking.join(i.to_string());
            if let Some((_, text)) = &p.registry {
                fs::create_dir_all(&copy_dir).and_then(|()| fs::write(copy_dir.join(REGISTRY), crate::registry::to_bytes(text))).map_err(|e| e.to_string())?;
            } else {
                for (path, ..) in &p.files {
                    copy(&p.from.join(path), &copy_dir.join(path)).map_err(|e| format!("couldn't copy {}: {e}", p.from.join(path).display()))?;
                }
            }
            saved.push(Saved { from: p.from.clone(), copy: i.to_string(), game_folder: game_folder_of(game, &p.from), registry: p.registry.as_ref().map(|r| r.0.clone()) });
        }
        Ok(saved)
    })();
    let saved = match result {
        Ok(s) => s,
        Err(e) => {
            let _ = fs::remove_dir_all(&taking);
            return Err(e);
        }
    };
    let backup = Backup { when, name: game.name.clone(), why: why.to_string(), folders: saved, files: count, bytes, fingerprint, dir: base.join(&name) };
    fs::write(taking.join("backup.json"), serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(&taking, &backup.dir).map_err(|e| e.to_string())?;
    crate::log::line(&format!("saves backed up: {} ({why}, {count} files)", game.name));
    let offered = removed_with(&game.id);
    for b in list(&game.id).into_iter().skip(KEEP).filter(|b| b.dir.file_name() != offered.as_deref()) {
        let _ = fs::remove_dir_all(&b.dir);
    }
    Ok(Some(backup))
}

/// Puts a backup's files back where the game looks for them now, after backing up the saves
/// there. Returns how many files it put back.
pub fn restore(game: &Game, backup: &Backup) -> Result<usize, String> {
    // All of them found before anything is written.
    let places = backup.folders.iter().map(|f| place(game, f)).collect::<Result<Vec<_>, _>>()?;
    if backup.folders.iter().zip(&places).any(|(f, to)| f.registry.is_some() && to.parent().is_some_and(crate::import::in_use)) {
        return Err(format!("{} (or something else in its Windows setup) is still running. Close it and try again.", game.name));
    }
    take(game, "before restoring an older backup").map_err(|e| format!("The saves there now couldn't be backed up first ({e}), so nothing was restored."))?;
    let mut count = 0;
    for (f, to) in backup.folders.iter().zip(&places) {
        let from = backup.dir.join(&f.copy);
        if let Some(key) = &f.registry {
            let text = fs::read(from.join(REGISTRY)).map_err(|e| format!("{}: {e}", from.display()))?;
            crate::registry::write(to.parent().unwrap_or(to), key, &crate::registry::from_bytes(&text))?;
            count += 1;
            continue;
        }
        for (path, ..) in files(&from) {
            copy(&from.join(&path), &to.join(&path)).map_err(|e| format!("couldn't put back {}: {e}", to.join(&path).display()))?;
            count += 1;
        }
    }
    dont_offer(&game.id);
    crate::log::line(&format!("saves restored: {} ({count} files from {} to {})", game.name, backup.dir.display(), places.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")));
    Ok(count)
}

/// Whether the game is here to have saves put back.
pub fn installed(game: &Game) -> bool {
    game.kind == Kind::Game && !game.gone && !game.missing
}

/// The game's own folder, when this save folder is in it (and not in a Windows setup there).
fn game_folder_of(game: &Game, saves: &Path) -> Option<PathBuf> {
    game.entries.iter().filter(|e| e.kind == Kind::Game).filter_map(|e| e.folder.as_deref()).filter(|f| saves.strip_prefix(f).is_ok_and(|rest| !has_drive_c(rest))).max_by_key(|f| f.components().count()).map(Path::to_path_buf)
}

fn has_drive_c(p: &Path) -> bool {
    p.components().any(|c| c.as_os_str() == "drive_c")
}

/// Where a backed-up folder belongs now. The game may have been installed again, or moved:
/// its Windows setup, its own folder or its home can be elsewhere than when it was backed up.
fn place(game: &Game, saved: &Saved) -> Result<PathBuf, String> {
    if !installed(game) {
        return Err(format!("{} isn't installed, so there's nowhere to put its saves. They stay in Saved games.", game.name));
    }
    let folders: Vec<&Path> = game.entries.iter().filter(|e| e.kind == Kind::Game).filter_map(|e| e.folder.as_deref()).collect();
    let prefix = crate::windows_saves::prefix(game).filter(|p| p.join("drive_c").is_dir());
    let home = crate::sources::Home::find().map(|h| h.home).unwrap_or_default();
    let isolated = crate::store::data_home().join("lobby/sandboxes").join(&game.id);
    let homes = (home.as_path(), isolated.as_path(), crate::sandbox::level(game) == crate::sandbox::Level::Isolated);
    place_in(saved, &folders, game.folder(), prefix.as_deref(), homes).ok_or_else(|| {
        if prefix.is_none() && (has_drive_c(&saved.from) || saved.registry.is_some()) {
            format!("{} hasn't been started since it was installed, so it has no place for its saves yet. Start it once, close it, and put them back then.", game.name)
        } else {
            format!("Lobby doesn't know where {} is installed, so it can't tell where its saves go.", game.name)
        }
    })
}

/// `place`, with what it needs to know given: the game's folders now and the main one, its
/// Windows setup, and the user's home, the game's own, and whether it uses that one.
fn place_in(saved: &Saved, folders: &[&Path], folder: Option<&Path>, prefix: Option<&Path>, (home, own, isolated): (&Path, &Path, bool)) -> Option<PathBuf> {
    let from = &saved.from;
    if saved.registry.is_some() {
        return prefix.map(|p| p.join("user.reg"));
    }
    if let Some(rest) = saved.game_folder.as_ref().and_then(|f| from.strip_prefix(f).ok()) {
        if folders.iter().any(|f| from.starts_with(f)) {
            return Some(from.clone());
        }
        return folder.map(|f| f.join(rest));
    }
    if has_drive_c(from) {
        let prefix = prefix?;
        let parts: Vec<_> = from.components().skip_while(|c| c.as_os_str() != "drive_c").skip(1).collect();
        let user = |i: usize| parts.get(i).map(|c| c.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default();
        return Some(if user(0) == "users" && parts.len() > 1 && user(1) != "public" {
            crate::windows_saves::prefix_user(prefix).join(parts[2..].iter().collect::<PathBuf>())
        } else {
            prefix.join("drive_c").join(parts.iter().collect::<PathBuf>())
        });
    }
    // /home is a link to /var/home on Fedora's atomic desktops: either can be written.
    let plain = |p: &Path| p.strip_prefix("/var/home").map_or_else(|_| p.to_path_buf(), |r| Path::new("/home").join(r));
    let (from, home, own) = (&plain(from), &plain(home), &plain(own));
    // A Linux game's: in the user's home, or in the game's own when it's Isolated.
    if let Ok(rest) = from.strip_prefix(own) {
        return Some(if isolated { from.clone() } else { home.join(rest) });
    }
    if let Some(rest) = from.strip_prefix(home).ok().filter(|r| isolated && !r.components().any(|c| c.as_os_str() == "userdata")) {
        return Some(own.join(rest));
    }
    Some(from.clone())
}

/// What uninstalling means for the game's saves, for the question before it: whether to warn
/// (they'd be lost, or may be), and the words. None when there's nothing to say. (Reshine was
/// uninstalled after 4 hours of play with no saves found, and nobody was told.)
pub fn before_uninstalling(game: &Game) -> Option<(bool, String)> {
    let parts = parts(game);
    let bytes: u64 = parts.iter().flat_map(|p| &p.files).map(|f| f.1).sum();
    if bytes > LIMIT {
        return Some((true, format!("Its save folders hold {}, more than Lobby copies. Copy them yourself first if you want to keep them.", crate::windows_saves::size_text(bytes))));
    }
    if !parts.is_empty() {
        return Some((false, "Its saves are kept, in Saved Games in the main menu.".into()));
    }
    let played = crate::playtime::of(&crate::playtime::load(), game).seconds();
    if played >= 5 * 60 {
        return Some((true, format!("You've played it for {}, but Lobby found no saves of it to keep. If it has any on this computer, they're lost with it.", crate::playtime::text(played))));
    }
    None
}

/// Whether a backup holds a save, not only logs (older ones can).
fn holds_saves(b: &Backup) -> bool {
    b.folders.iter().any(|f| f.registry.is_some() || files(&b.dir.join(&f.copy)).iter().any(|(p, size, _)| *size > 0 && crate::save_folders::is_save(p)))
}

/// Every game with backups, by its id, newest backup first in each. Not one whose backups hold
/// only logs.
pub fn all() -> Vec<(String, Vec<Backup>)> {
    let mut out: Vec<(String, Vec<Backup>)> = ids().into_iter().map(|id| (id.clone(), list(&id))).filter(|(_, l)| l.iter().any(holds_saves)).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The games with anything in the backups' folder (quick: opens no backup).
pub fn ids() -> std::collections::HashSet<String> {
    fs::read_dir(crate::store::dir().join("save-backups")).into_iter().flatten().flatten().filter(|d| d.path().is_dir()).map(|d| d.file_name().to_string_lossy().into_owned()).collect()
}

/// The name to show for backups whose game Lobby no longer knows: the one kept with them, else
/// made from its id ("book-nook": "Book Nook").
pub fn name_of(id: &str, list: &[Backup]) -> String {
    if let Some(b) = list.iter().find(|b| !b.name.is_empty()) {
        return b.name.clone();
    }
    id.split('-').map(|w| w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect::<String>()).collect::<Vec<_>>().join(" ")
}

/// Puts a backup in the Trash.
pub fn delete(backup: &Backup) -> Result<(), String> {
    use gtk::prelude::*;
    gtk::gio::File::for_path(&backup.dir).trash(gtk::gio::Cancellable::NONE).map_err(|e| format!("{}: {e}", backup.dir.display()))?;
    if let Some(game) = backup.dir.parent() {
        if removed_with(&game.file_name().unwrap_or_default().to_string_lossy()).as_deref() == backup.dir.file_name() {
            let _ = fs::remove_file(game.join(REMOVED));
        }
        // Only when nothing else is in it.
        let _ = fs::remove_dir(game);
    }
    Ok(())
}

/// In a game's backups' folder while it isn't installed, and until its saves are put back or
/// the offer is turned down: the name of the newest backup when it went.
const REMOVED: &str = "removed";

fn removed_with(id: &str) -> Option<std::ffi::OsString> {
    fs::read_to_string(dir(id).join(REMOVED)).ok().map(|t| t.trim().into())
}

pub fn dont_offer(id: &str) {
    let _ = fs::remove_file(dir(id).join(REMOVED));
}

/// Run after each scan: notes the newest backup of every game that isn't installed, and fills in
/// what backups made earlier don't say (the game's name, and its folder when they were in it).
pub fn note_removed(games: &[Game]) {
    for (id, list) in all() {
        let game = games.iter().find(|g| g.id == id);
        if let Some(game) = game {
            for b in list.iter().filter(|b| b.name.is_empty()) {
                let mut b = b.clone();
                b.name = game.name.clone();
                for f in &mut b.folders {
                    f.game_folder = game_folder_of(game, &f.from);
                }
                let (new, file) = (b.dir.join("backup.json.new"), b.dir.join("backup.json"));
                if let Ok(text) = serde_json::to_string_pretty(&b) {
                    let _ = fs::write(&new, text).and_then(|()| fs::rename(&new, &file));
                }
            }
        }
        if !game.is_some_and(installed) {
            if let Some(newest) = list[0].dir.file_name().filter(|n| removed_with(&id).as_deref() != Some(n)) {
                let _ = fs::write(dir(&id).join(REMOVED), newest.to_string_lossy().as_bytes());
            }
        }
    }
}

/// The saves a game had before it went, now that it's installed again: the backup, and why it
/// can't be put back yet if it can't. None when its saves are there after all (its drive was
/// only unplugged, or the store's cloud brought them back).
pub fn offer(game: &Game) -> Option<(Backup, Option<String>)> {
    if !installed(game) {
        return None;
    }
    let name = removed_with(&game.id)?;
    let Some(backup) = list(&game.id).into_iter().find(|b| b.dir.file_name() == Some(&name)) else {
        dont_offer(&game.id);
        return None;
    };
    let places: Vec<_> = backup.folders.iter().map(|f| place(game, f)).collect();
    if let Some(Err(e)) = places.iter().find(|p| p.is_err()) {
        return Some((backup.clone(), Some(e.clone())));
    }
    let there = backup.folders.iter().zip(places.into_iter().flatten()).any(|(f, place)| {
        if let Some(key) = &f.registry {
            return place.parent().and_then(|p| crate::registry::read(p, key)).is_some_and(|now| fs::read(backup.dir.join(&f.copy).join(REGISTRY)).is_ok_and(|b| b == crate::registry::to_bytes(&now)));
        }
        files(&backup.dir.join(&f.copy)).into_iter().any(|(path, size, time)| {
            fs::metadata(place.join(path)).is_ok_and(|m| m.len() == size && m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).is_some_and(|d| d.as_secs() == time))
        })
    });
    if there {
        dont_offer(&game.id);
        return None;
    }
    Some((backup, None))
}

/// When a backup was taken, as a person reads it ("27 Oct 2026, 14:05").
pub fn time_text(t: u64) -> String {
    gtk::glib::DateTime::from_unix_local(t as i64).ok().and_then(|d| d.format("%-d %b %Y, %H:%M").ok()).map_or_else(|| t.to_string(), |s| s.to_string())
}

/// After a session: the game's saves backed up (by its id; failures only logged).
pub fn after_playing(game_id: &str) {
    let Some(game) = crate::store::Library::load().and_then(|lib| lib.games.into_iter().find(|g| g.id == game_id)) else { return };
    if let Err(e) = take(&game, "after playing") {
        crate::log::line(&format!("saves not backed up: {}: {e}", game.name));
    }
}

/// A save written this recently may still be being written: its game is likely running.
const SETTLED: u64 = 120;

/// Every installed game's saves backed up when they changed since its newest backup: games
/// Lobby doesn't time (Steam starts its own; anything started outside Lobby) never reach
/// `after_playing`, and Particle Fleet had 843 hours and no backup. Run after each scan. A game
/// saved in the last two minutes waits for the next one. Returns the names backed up.
pub fn catch_up(games: &[Game]) -> Vec<String> {
    note_removed(games);
    let now = crate::store::now();
    let mut taken = Vec::new();
    // Read once for all of them.
    let _index = crate::windows_saves::index();
    for game in games.iter().filter(|g| !g.gone && g.kind == Kind::Game) {
        let newest = parts(game).iter().flat_map(|p| p.files.iter().map(|f| f.2)).max();
        if newest.is_none_or(|t| t + SETTLED > now) {
            continue;
        }
        match take(game, "saves changed outside Lobby") {
            Ok(Some(_)) => taken.push(game.name.clone()),
            Ok(None) => {}
            Err(e) => crate::log::line(&format!("saves not backed up: {}: {e}", game.name)),
        }
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_saves_where_the_game_is_now() {
        let saved = |from: &str, folder: Option<&str>| Saved { from: from.into(), copy: "0".into(), game_folder: folder.map(Into::into), registry: None };
        let homes = |isolated| (Path::new("/home/me"), Path::new("/home/me/.local/share/lobby/sandboxes/game"), isolated);
        let new = Path::new("/b/New");
        let at = |s: &Saved, prefix: Option<&str>, isolated| place_in(s, &[new], Some(new), prefix.map(Path::new), homes(isolated)).map(|p| p.display().to_string());
        // In its Windows setup, which is elsewhere now, or not made yet.
        let s = saved("/a/.Old (Windows setup)/drive_c/users/steamuser/AppData/Local/game/save", None);
        assert_eq!(at(&s, Some("/b/pfx"), false).unwrap(), "/b/pfx/drive_c/users/steamuser/AppData/Local/game/save");
        assert_eq!(at(&s, None, false), None);
        let s = saved("/a/pfx/drive_c/users/Public/Documents/game", None);
        assert_eq!(at(&s, Some("/b/pfx"), false).unwrap(), "/b/pfx/drive_c/users/Public/Documents/game");
        // In its own folder, also one inside a Windows setup.
        assert_eq!(at(&saved("/a/Old/save", Some("/a/Old")), None, false).unwrap(), "/b/New/save");
        assert_eq!(at(&saved("/a/pfx/drive_c/Games/Old/save", Some("/a/pfx/drive_c/Games/Old")), Some("/b/pfx"), false).unwrap(), "/b/New/save");
        assert_eq!(at(&saved("/b/New/save", Some("/b/New")), None, false).unwrap(), "/b/New/save");
        // In the home, or the game's own.
        let s = saved("/home/me/.config/unity3d/Us/Game", None);
        assert_eq!(at(&s, None, false).unwrap(), "/home/me/.config/unity3d/Us/Game");
        assert_eq!(at(&s, None, true).unwrap(), "/home/me/.local/share/lobby/sandboxes/game/.config/unity3d/Us/Game");
        let s = saved("/home/me/.local/share/lobby/sandboxes/game/.config/Game", None);
        assert_eq!(at(&s, None, false).unwrap(), "/home/me/.config/Game");
        assert_eq!(at(&s, None, true).unwrap(), "/home/me/.local/share/lobby/sandboxes/game/.config/Game");
        // A name for a game Lobby forgot.
        assert_eq!(name_of("cozy-game-restoration", &[]), "Cozy Game Restoration");
    }

    #[test]
    fn lists_files_with_sizes() {
        let root = std::env::temp_dir().join(format!("lobby-backups-{}", std::process::id()));
        fs::create_dir_all(root.join("slot")).unwrap();
        fs::write(root.join("slot/1.sav"), "abc").unwrap();
        fs::write(root.join("options.ini"), "x").unwrap();
        let found: Vec<(PathBuf, u64)> = files(&root).into_iter().map(|(p, s, _)| (p, s)).collect();
        assert_eq!(found, [(PathBuf::from("options.ini"), 1), (PathBuf::from("slot/1.sav"), 3)]);
        let copied = root.join("copy/slot/1.sav");
        copy(&root.join("slot/1.sav"), &copied).unwrap();
        assert_eq!(fs::metadata(&copied).unwrap().modified().unwrap(), fs::metadata(root.join("slot/1.sav")).unwrap().modified().unwrap());
        // A read-only save: copied with its time and its lock, and written over again.
        let locked = root.join("locked.ini");
        fs::write(&locked, "1").unwrap();
        let mut mode = fs::metadata(&locked).unwrap().permissions();
        mode.set_readonly(true);
        fs::set_permissions(&locked, mode).unwrap();
        for _ in 0..2 {
            copy(&locked, &root.join("copy/locked.ini")).unwrap();
        }
        let made = fs::metadata(root.join("copy/locked.ini")).unwrap();
        assert!(made.permissions().readonly());
        assert_eq!(made.modified().unwrap(), fs::metadata(&locked).unwrap().modified().unwrap());
        fs::remove_dir_all(&root).unwrap();
    }
}
