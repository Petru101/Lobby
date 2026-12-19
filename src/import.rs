//! Making imported games Lobby's own: what a game needs to start is Lobby's from then on, so it
//! keeps starting once its launcher is gone, and the launcher keeps working:
//! - each Wine prefix an imported game runs in (Heroic's, Lutris's, Faugus's) is moved into
//!   Lobby's folder on the same drive (~/.local/share/lobby/prefixes, else
//!   <drive>/Lobby/prefixes) with a link left where it was, so the launcher finds it there and
//!   there's one set of saves;
//! - a Wine or Proton build of the launcher's own (Lutris's runners/wine/...) is copied into
//!   ~/.local/share/lobby/tools;
//! - Lobby's records are pointed at the new places;
//! - what a game saved inside a launcher's Flatpak folder moves to the normal folder, where it
//!   looks when Lobby starts it, with a link left behind that the Flatpak is allowed to follow:
//!   one set of saves again, safe when the launcher and its folder are removed.
//!
//! Runs after each scan's take-over; a prefix something runs in is left for the next time.
//! `own_prefix` gives a game in a prefix other games share a copy of its own.

use crate::library::{self, Game, Kind};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The prefixes Lobby keeps for store games taken over from Heroic that aren't made yet (not
/// played since): made in Lobby's folder instead, linked from where Heroic would make them.
fn unmade() -> Vec<(PathBuf, PathBuf)> {
    let setups: std::collections::BTreeMap<String, crate::stores::WineSetup> = crate::stores::read_json(&crate::store::dir().join("wine-setups.json"));
    let lobby = lobby_dirs();
    setups
        .into_values()
        .map(|s| unit(&s.prefix))
        .filter(|p| fs::symlink_metadata(p).is_err() && !lobby.iter().any(|d| p.starts_with(d)))
        .filter_map(|p| Some((p.clone(), home_for(&p)?)))
        .collect()
}

/// The Wine prefixes imported games run in and where Lobby would keep them: (from, to).
fn prefix_moves(games: &[Game]) -> Vec<(PathBuf, PathBuf, Vec<String>)> {
    let mut recorded: Vec<PathBuf> = Vec::new();
    let setups: std::collections::BTreeMap<String, crate::stores::WineSetup> = crate::stores::read_json(&crate::store::dir().join("wine-setups.json"));
    recorded.extend(setups.into_values().map(|s| s.prefix));
    for t in crate::taken::load().into_iter().filter(|t| t.from != "Steam") {
        recorded.extend(t.prefix);
        recorded.extend(t.command.iter().find_map(|w| w.strip_prefix("WINEPREFIX=")).map(PathBuf::from));
    }
    // Only the ones a game runs in now (Andromeda's old Lutris prefix isn't: the EA app's is).
    let used: Vec<(PathBuf, String)> = games
        .iter()
        .filter(|g| g.kind == Kind::Game && !g.gone)
        .filter_map(|g| {
            let plan = crate::launch::plan(g);
            Some((library::norm(&unit(&crate::launch::proton_and_prefix(g, &plan).1?)), g.name.clone()))
        })
        .collect();
    let mut out: Vec<(PathBuf, PathBuf, Vec<String>)> = Vec::new();
    for from in recorded.iter().map(|p| unit(p)) {
        let real = library::norm(&from);
        if out.iter().any(|(f, ..)| library::norm(f) == real) || !movable(&from) {
            continue;
        }
        let names: Vec<String> = used.iter().filter(|(p, _)| *p == real).map(|(_, n)| n.clone()).collect();
        if names.is_empty() {
            continue;
        }
        let Some(to) = home_for(&from) else { continue };
        out.push((from, to, names));
    }
    out
}

/// The folder that is the prefix as a whole: Proton's `<folder>/pfx` is its folder.
pub(crate) fn unit(prefix: &Path) -> PathBuf {
    match prefix.file_name() {
        Some(n) if n == "pfx" && prefix.parent().is_some_and(|p| p.join("pfx").is_dir()) => prefix.parent().unwrap().to_path_buf(),
        _ => prefix.to_path_buf(),
    }
}

/// Lobby's folders for prefixes: in its data folder, or on another drive its own folder there.
fn lobby_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![crate::store::dir().join("prefixes")];
    dirs.extend(crate::drives::mounts().iter().map(|m| m.point.join("Lobby/prefixes")));
    dirs
}

/// A launcher's prefix Lobby can make its own: a real folder (not the link a move left) holding
/// a prefix, not Lobby's, gamefix's or Steam's, nor a folder of many things.
fn movable(dir: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(dir) else { return false };
    if !meta.is_dir() || library::prefix_in(dir).is_none() {
        return false;
    }
    let real = library::norm(dir);
    let text = real.display().to_string();
    if lobby_dirs().iter().any(|d| real.starts_with(library::norm(d))) || text.contains("/steamapps/compatdata/") || real.starts_with(library::norm(&crate::store::dir().parent().unwrap_or(Path::new("/")).join("gamefix"))) {
        return false;
    }
    let home = crate::sources::Home::find();
    let wide = home.as_ref().map(|h| crate::sources::folders::roots(h)).unwrap_or_default();
    real.components().count() > 3 && !wide.iter().any(|r| library::norm(r) == real) && home.is_none_or(|h| library::norm(&h.home) != real)
}

fn device(p: &Path) -> Option<u64> {
    fs::metadata(p).ok().map(|m| std::os::unix::fs::MetadataExt::dev(&m))
}

/// Where Lobby keeps a prefix moved from `from`: on the same drive, a free name.
fn home_for(from: &Path) -> Option<PathBuf> {
    let data = crate::store::dir();
    let existing = from.ancestors().find(|a| a.exists())?;
    let base = if device(existing) == device(data.parent()?) {
        data.join("prefixes")
    } else {
        let mounts = crate::drives::mounts();
        crate::drives::mount_of(existing, &mounts)?.point.join("Lobby/prefixes")
    };
    let name = from.file_name()?.to_string_lossy().into_owned();
    (1..).map(|n| if n == 1 { base.join(&name) } else { base.join(format!("{name} {n}")) }).find(|p| fs::symlink_metadata(p).is_err())
}

/// Something runs in the prefix now (a game, its wineserver, a launcher): its environment
/// names it, or its working folder is in it.
pub(crate) fn in_use(prefix: &Path) -> bool {
    let real = library::norm(prefix);
    fs::read_dir("/proc").into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().chars().all(|c| c.is_ascii_digit())).any(|p| {
        let env = fs::read(p.path().join("environ")).unwrap_or_default();
        let named = env.split(|b| *b == 0).filter_map(|v| std::str::from_utf8(v).ok()).filter_map(|v| v.strip_prefix("WINEPREFIX=").or_else(|| v.strip_prefix("STEAM_COMPAT_DATA_PATH="))).any(|v| library::norm(Path::new(v)).starts_with(&real));
        named || fs::read_link(p.path().join("cwd")).is_ok_and(|c| library::norm(&c).starts_with(&real))
    })
}

/// Lobby's own files that name places: pointed at a prefix's or tool's new place.
pub(crate) fn point_records(from: &Path, to: &Path) -> Result<(), String> {
    let lobby = crate::store::dir();
    let mut files: Vec<PathBuf> = ["library.json", "taken-over.json", "wine-setups.json", "gog-installed.json"].iter().map(|f| lobby.join(f)).collect();
    files.push(crate::stores::config_home().join("lobby/places.json"));
    // legendary's record of where each Epic game's cloud saves are.
    files.push(crate::stores::config_home().join("lobby/legendary/installed.json"));
    for game in fs::read_dir(lobby.join("save-backups")).into_iter().flatten().flatten() {
        files.extend(fs::read_dir(game.path()).into_iter().flatten().flatten().map(|b| b.path().join("backup.json")).filter(|f| f.is_file()));
    }
    for f in files {
        crate::moving::repoint_file(&f, from, to)?;
    }
    Ok(())
}

/// The Wine and Proton builds of another launcher's own that imported games run with (a folder
/// under Lutris's runners or Heroic's tools), and where Lobby keeps its copy.
fn tool_copies() -> Vec<(PathBuf, PathBuf)> {
    let mut words: Vec<String> = crate::taken::load().into_iter().flat_map(|t| t.command).collect();
    let setups: std::collections::BTreeMap<String, crate::stores::WineSetup> = crate::stores::read_json(&crate::store::dir().join("wine-setups.json"));
    words.extend(setups.into_values().filter_map(|s| s.proton).map(|p| p.display().to_string()));
    let tools = crate::store::dir().join("tools");
    let mut out: Vec<(PathBuf, PathBuf)> = Vec::new();
    for w in words {
        let path = w.split_once('=').map_or(w.as_str(), |(_, v)| v);
        let parts: Vec<&str> = path.split('/').collect();
        // .../lutris/runners/<kind>/<build>, .../heroic/tools/<kind>/<build>
        let Some(i) = parts.windows(2).position(|p| p == ["lutris", "runners"] || p == ["heroic", "tools"]) else { continue };
        if parts.len() < i + 4 {
            continue;
        }
        let dir = PathBuf::from(parts[..i + 4].join("/"));
        if dir.is_dir() && !out.iter().any(|(d, _)| *d == dir) {
            out.push((dir.clone(), tools.join(parts[i + 3])));
        }
    }
    out
}

/// The launchers whose records name a prefix (Heroic's wine setups, taken-over records' from).
fn launchers_of(prefix: &Path) -> Vec<String> {
    let same = |p: &Path| library::norm(&unit(p)) == library::norm(prefix);
    let setups: std::collections::BTreeMap<String, crate::stores::WineSetup> = crate::stores::read_json(&crate::store::dir().join("wine-setups.json"));
    let mut out: Vec<String> = Vec::new();
    if setups.values().any(|s| same(&s.prefix)) {
        out.push("Heroic".into());
    }
    for t in crate::taken::load() {
        if t.prefix.as_deref().is_some_and(same) || t.command.iter().filter_map(|w| w.strip_prefix("WINEPREFIX=")).any(|w| same(Path::new(w))) {
            out.push(t.from);
        }
    }
    out.sort();
    out.dedup();
    out
}

/// A launcher installed as a Flatpak sees only the folders it's allowed: the one Lobby moved its
/// prefixes into is added (`flatpak override --user`), so the link left behind leads somewhere.
fn let_launchers_see(prefix: &Path, folder: &Path) {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    for launcher in launchers_of(prefix) {
        let app = match launcher.as_str() {
            "Heroic" => "com.heroicgameslauncher.hgl",
            "Lutris" => "net.lutris.Lutris",
            "Faugus" => "io.github.Faugus.faugus-launcher",
            _ => continue,
        };
        if ![home.join(".local/share/flatpak/app").join(app), Path::new("/var/lib/flatpak/app").join(app)].iter().any(|d| d.is_dir()) {
            continue;
        }
        let ok = Command::new("flatpak").args(["override", "--user", &format!("--filesystem={}", folder.display()), app]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        crate::log::line(&format!("import: {launcher}'s Flatpak {} {}", if ok { "may use" } else { "couldn't be given" }, folder.display()));
    }
}

/// The launchers Lobby takes games from, as Flatpaks: a game they run saves in their folder.
const LAUNCHER_FLATPAKS: [&str; 3] = ["com.heroicgameslauncher.hgl", "net.lutris.Lutris", "io.github.Faugus.faugus-launcher"];

/// What's in those folders that no game saved: the launcher's own and Flatpak's.
const NOT_GAMES: [&str; 35] = [
    "applications", "comet", "dconf", "desktop-directories", "faugus-launcher", "flatpak", "fontconfig", "fonts", "gamemode", "glib-2.0", "gtk-2.0", "gtk-3.0", "gtk-4.0", "gvfs-metadata", "heroic", "heroic_gogdl", "icons", "keyrings", "kwalletd", "legendary", "lobby", "lutris", "MangoHud", "menus", "mime", "nile", "pki", "pulse", "ShaderCache", "Steam", "themes", "Trash", "umu", "vkBasalt", "xdg-desktop-portal",
];

/// Bigger than this, a folder there isn't saves.
const SAVES_LIMIT: u64 = 5 << 30;

/// Each folder a game saved in a launcher's Flatpak folder, and where it belongs: (the
/// launcher's app id, from, to). A link Lobby left there already isn't a folder.
fn saves_left(home: &Path, data: &Path, config: &Path) -> Vec<(&'static str, PathBuf, PathBuf)> {
    let mut out = Vec::new();
    for app in LAUNCHER_FLATPAKS {
        let base = home.join(".var/app").join(app);
        for (inside, real) in [("data", data), (".local/share", data), ("config", config), (".config", config)] {
            for e in fs::read_dir(base.join(inside)).into_iter().flatten().flatten() {
                let own = NOT_GAMES.iter().any(|n| e.file_name().to_string_lossy().eq_ignore_ascii_case(n));
                if !own && e.file_type().is_ok_and(|t| t.is_dir()) {
                    out.push((app, e.path(), real.join(e.file_name())));
                }
            }
        }
    }
    out
}

/// What of a folder to copy: only files missing or older where the game looks now.
fn saves_in(from: &Path, to: &Path) -> crate::windows_saves::Found {
    let mut found = crate::windows_saves::Found { windows: from.to_path_buf(), ..Default::default() };
    let mut files = Vec::new();
    crate::windows_saves::files_under(from, &mut files);
    for file in files {
        let target = to.join(file.strip_prefix(from).unwrap());
        found.consider(file, target);
    }
    found
}

/// Lets a launcher's Flatpak reach a folder of the home (also one not installed now: its folder
/// and the link stay, and it may come back).
fn let_flatpak_see(app: &str, folder: &Path) -> bool {
    let ok = Command::new("flatpak").args(["override", "--user", &format!("--filesystem={}", folder.display()), app]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    crate::log::line(&format!("import: {app} {} {}", if ok { "may use" } else { "couldn't be given" }, folder.display()));
    ok
}

/// Makes each game's saves in a launcher's Flatpak folder one set, in the normal folder: what's
/// missing or older there comes over, the launcher's folder is kept in `kept` and a link takes
/// its place, so the game finds the same saves from Lobby and from the launcher.
fn bring_saves(left: &[(&str, PathBuf, PathBuf)], kept: &Path, allow: &dyn Fn(&str, &Path) -> bool, dry: bool) -> Vec<String> {
    let mut done = Vec::new();
    for (app, from, to) in left {
        let found = saves_in(from, to);
        if found.files == 0 {
            continue;
        }
        if found.bytes > SAVES_LIMIT {
            done.push(format!("{} is too big to be a game's saves: left there.", from.display()));
            continue;
        }
        if dry {
            done.push(format!("{} moves to {} ({} files new there), with a link left behind.", from.display(), to.display(), found.copies.len()));
            continue;
        }
        if in_use(from) {
            done.push(format!("{} is in use; it moves next time.", from.display()));
            continue;
        }
        let name = from.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let aside = kept.join(&name).join(format!("{}-{app}", crate::store::now()));
        let moved = crate::windows_saves::bring_over(&name, &found).and_then(|_| {
            fs::create_dir_all(to).map_err(|e| e.to_string())?;
            // Before the link: without it, the link would leave the launcher's game with nothing.
            if !allow(app, to) {
                return Err(format!("{app} couldn't be allowed to use it"));
            }
            fs::create_dir_all(aside.parent().unwrap()).map_err(|e| e.to_string())?;
            fs::rename(from, &aside).map_err(|e| e.to_string())?;
            std::os::unix::fs::symlink(to, from).map_err(|e| {
                let _ = fs::rename(&aside, from);
                e.to_string()
            })
        });
        match moved {
            Ok(()) => {
                crate::log::line(&format!("import: saves {} → {} ({} files new there; the old folder kept in {})", from.display(), to.display(), found.copies.len(), aside.display()));
                done.push(format!("✓ {} moved to {} (a link stays there; the old folder is kept in {}).", from.display(), to.display(), aside.display()));
            }
            Err(e) => {
                crate::log::line(&format!("import: saves in {} not moved: {e}", from.display()));
                done.push(format!("{} couldn't be moved: {e}", from.display()));
            }
        }
    }
    done
}

/// Makes what imported games need Lobby's own. Returns what it did (or would do, `dry`), a
/// line each.
pub fn run(games: &[Game], dry: bool) -> Vec<String> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let config = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    let mut done = bring_saves(&saves_left(&home, &crate::store::data_home(), &config), &crate::store::dir().join("save-backups"), &let_flatpak_see, dry);
    for (from, to, names) in prefix_moves(games) {
        let who = match names.as_slice() {
            [one] => one.clone(),
            [a, rest @ ..] => format!("{a} and {} more", rest.len()),
            [] => String::new(),
        };
        if dry {
            done.push(format!("{who}: its Windows setup {} moves to {}, with a link left behind.", from.display(), to.display()));
            continue;
        }
        if in_use(&from) {
            done.push(format!("{who}: its Windows setup {} is in use; it moves next time.", from.display()));
            continue;
        }
        let moved = fs::create_dir_all(to.parent().unwrap()).and_then(|()| fs::rename(&from, &to)).and_then(|()| std::os::unix::fs::symlink(&to, &from));
        match moved.map_err(|e| e.to_string()).and_then(|()| point_records(&from, &to)) {
            Ok(()) => {
                let_launchers_see(&to, to.parent().unwrap_or(&to));
                crate::log::line(&format!("import: {} → {} ({who})", from.display(), to.display()));
                done.push(format!("✓ {who}: Windows setup moved to {} (a link stays at {}).", to.display(), from.display()));
            }
            Err(e) => {
                crate::log::line(&format!("import: {} not moved: {e}", from.display()));
                done.push(format!("{who}: its Windows setup {} couldn't be moved: {e}", from.display()));
            }
        }
    }
    for (from, to) in unmade() {
        if dry {
            done.push(format!("{} isn't made yet: it's made in {} instead, with a link.", from.display(), to.display()));
            continue;
        }
        let made = fs::create_dir_all(&to).and_then(|()| fs::create_dir_all(from.parent().unwrap_or(Path::new("/")))).and_then(|()| std::os::unix::fs::symlink(&to, &from));
        match made.map_err(|e| e.to_string()).and_then(|()| point_records(&from, &to)) {
            Ok(()) => {
                let_launchers_see(&to, to.parent().unwrap_or(&to));
                done.push(format!("✓ {} will be made in {} (a link stays at {}).", unit(&from).display(), to.display(), from.display()));
            }
            Err(e) => done.push(format!("{} couldn't be set up in Lobby's folder: {e}", from.display())),
        }
    }
    for (from, to) in tool_copies() {
        if dry {
            done.push(format!("{} is copied to {}.", from.display(), to.display()));
            continue;
        }
        let copied = to.is_dir() || Command::new("cp").args(["-a", "--reflink=auto"]).arg(&from).arg(&to).stdin(Stdio::null()).status().is_ok_and(|s| s.success());
        match copied.then(|| point_records(&from, &to)) {
            Some(Ok(())) => {
                crate::log::line(&format!("import: {} copied to {}", from.display(), to.display()));
                done.push(format!("✓ {} copied to {}.", from.display(), to.display()));
            }
            Some(Err(e)) => done.push(format!("{} copied, but records weren't changed: {e}", to.display())),
            None => {
                let _ = fs::remove_dir_all(&to);
                done.push(format!("{} couldn't be copied.", from.display()));
            }
        }
    }
    done
}

/// The other games in the library that run in the game's prefix (none: it has one of its own).
pub fn sharing(game: &Game, all: &[Game]) -> (Option<PathBuf>, Vec<String>) {
    let plan = crate::launch::plan(game);
    let Some(prefix) = crate::launch::proton_and_prefix(game, &plan).1 else { return (None, Vec::new()) };
    let real = fs::canonicalize(&prefix).unwrap_or(prefix.clone());
    (Some(prefix), crate::uninstall::prefix_shared_with(&real, game, all))
}

/// Gives a game that shares its Wine prefix with other games a copy of its own (a reflink copy
/// on btrfs: no room taken until they differ), on the same drive, in Lobby's folder. Only for
/// a store game Lobby keeps the Wine setup of (Heroic's shared prefix). Returns the copy.
pub fn own_prefix(game: &Game, all: &[Game]) -> Result<PathBuf, String> {
    let (store, id) = crate::stores::installed_in(game).ok_or("Only an Epic or GOG game Lobby took over from Heroic can be given its own Windows setup this way.")?;
    let setup = crate::stores::wine_setup(store, &id).ok_or("It has no Windows setup of Heroic's to copy.")?;
    let (_, others) = sharing(game, all);
    if others.is_empty() {
        return Err("Its Windows setup is its own already.".into());
    }
    let from = fs::canonicalize(unit(&setup.prefix)).map_err(|e| format!("{}: {e}", setup.prefix.display()))?;
    if in_use(&from) {
        return Err("Something runs in its Windows setup now: close it first.".into());
    }
    let name = game.folder().and_then(|f| f.file_name()).map_or_else(|| game.id.clone(), |n| n.to_string_lossy().into_owned());
    let base = home_for(&from).and_then(|p| p.parent().map(Path::to_path_buf)).ok_or("no folder for it")?;
    let to = (1..).map(|n| if n == 1 { base.join(&name) } else { base.join(format!("{name} {n}")) }).find(|p| fs::symlink_metadata(p).is_err()).unwrap();
    fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let ok = Command::new("cp").args(["-a", "--reflink=auto"]).arg(&from).arg(&to).stdin(Stdio::null()).status().is_ok_and(|s| s.success());
    if !ok {
        let _ = fs::remove_dir_all(&to);
        return Err(format!("Couldn't copy {}.", from.display()));
    }
    crate::stores::save_wine_setup(store, &id, crate::stores::WineSetup { prefix: to.clone(), proton: setup.proton })?;
    crate::log::line(&format!("import: {} got its own Windows setup {} (from {})", game.name, to.display(), from.display()));
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launchers_flatpak_folder_and_lobby_share_one_set_of_saves() {
        let dir = std::env::temp_dir().join(format!("lobby-launcher-saves-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let flatpak = dir.join(".var/app/com.heroicgameslauncher.hgl");
        let (data, config, kept) = (dir.join("share"), dir.join("config"), dir.join("kept"));
        for f in ["data/Terraria/Players", "data/Terraria/Worlds", "config/unity3d/Co/Game", "data/comet", "config/heroic", "data/Empty"] {
            fs::create_dir_all(flatpak.join(f)).unwrap();
        }
        fs::write(flatpak.join("data/Terraria/Players/Petru.plr"), b"character").unwrap();
        fs::write(flatpak.join("data/Terraria/Worlds/w.wld"), b"from the launcher").unwrap();
        fs::write(flatpak.join("config/unity3d/Co/Game/prefs"), b"prefs").unwrap();
        fs::write(flatpak.join("data/comet/tool"), b"launcher's").unwrap();
        fs::write(flatpak.join("config/heroic/config.json"), b"launcher's").unwrap();
        // Played through Lobby since, so newer here: left alone.
        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::create_dir_all(data.join("Terraria/Worlds")).unwrap();
        fs::write(data.join("Terraria/Worlds/w.wld"), b"played here").unwrap();

        let left = saves_left(&dir, &data, &config);
        assert_eq!(left.len(), 3, "{left:?}");
        let allowed = std::cell::RefCell::new(Vec::new());
        let allow = |app: &str, to: &Path| {
            allowed.borrow_mut().push((app.to_string(), to.to_path_buf()));
            true
        };
        assert_eq!(bring_saves(&left, &kept, &allow, true).len(), 2);
        assert!(!data.join("Terraria/Players").exists() && !flatpak.join("data/Terraria").is_symlink(), "a dry run changes nothing");

        assert_eq!(bring_saves(&left, &kept, &allow, false).iter().filter(|l| l.starts_with('✓')).count(), 2);
        assert_eq!(fs::read(data.join("Terraria/Players/Petru.plr")).unwrap(), b"character");
        assert_eq!(fs::read(data.join("Terraria/Worlds/w.wld")).unwrap(), b"played here");
        assert_eq!(fs::read(config.join("unity3d/Co/Game/prefs")).unwrap(), b"prefs");
        assert!(!data.join("comet").exists() && !config.join("heroic").exists() && flatpak.join("data/comet/tool").is_file());
        assert_eq!(allowed.borrow().len(), 2);
        assert!(allowed.borrow().iter().any(|(a, t)| a == "com.heroicgameslauncher.hgl" && *t == data.join("Terraria")));

        // One set: what's saved through the launcher's folder is what Lobby's game finds.
        assert!(flatpak.join("data/Terraria").is_symlink());
        fs::write(flatpak.join("data/Terraria/Players/Other.plr"), b"new").unwrap();
        assert_eq!(fs::read(data.join("Terraria/Players/Other.plr")).unwrap(), b"new");
        // The launcher's own folder is kept, older world included.
        let old = fs::read_dir(kept.join("Terraria")).unwrap().next().unwrap().unwrap().path();
        assert_eq!(fs::read(old.join("Worlds/w.wld")).unwrap(), b"from the launcher");
        // Nothing to do the next time; a save deleted since stays deleted.
        fs::remove_file(data.join("Terraria/Players/Other.plr")).unwrap();
        assert!(saves_left(&dir, &data, &config).iter().all(|(_, from, _)| from.ends_with("data/Empty")));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_launcher_that_cant_follow_the_link_keeps_its_folder() {
        let dir = std::env::temp_dir().join(format!("lobby-launcher-saves-refused-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let from = dir.join(".var/app/net.lutris.Lutris/data/Game");
        fs::create_dir_all(&from).unwrap();
        fs::write(from.join("save"), b"s").unwrap();
        let left = saves_left(&dir, &dir.join("share"), &dir.join("config"));
        let done = bring_saves(&left, &dir.join("kept"), &|_, _| false, false);
        assert!(done[0].contains("couldn't be moved"), "{done:?}");
        assert!(from.is_dir() && !from.is_symlink() && from.join("save").is_file());
        assert!(dir.join("share/Game/save").is_file(), "Lobby's game still gets a copy");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_prefix_is_its_folder() {
        let dir = std::env::temp_dir().join(format!("lobby-import-{}", std::process::id()));
        fs::create_dir_all(dir.join("g/pfx/drive_c")).unwrap();
        assert_eq!(unit(&dir.join("g/pfx")), dir.join("g"));
        assert_eq!(unit(&dir.join("g")), dir.join("g"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
