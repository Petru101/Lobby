//! Where a game keeps its saves on this computer, for "Saves" on its page and `lobby how`:
//! Ludusavi's manifest paths (`windows_saves::index`) resolved where the game runs here (its
//! Wine prefix for a Windows game, the home folder for a Linux one, or its own home when it's
//! Isolated, and its install folder), plus the folders the stores' clouds sync: Steam Cloud's
//! copy in userdata/<user>/<app>/remote, and GOG's and Epic's for games Lobby installed. Only
//! what's there: a game not played yet has none.
//!
//! No list knows every game, so what a game itself wrote counts too: in its Windows setup's user
//! folders (`in_setup`), and, when no save was found anywhere, in its own folder (`written`).
//! Logs, caches and the like don't count (`is_save`).

use crate::library::{Game, Key, Kind, Source};
use crate::stores::Store;
use crate::windows_saves::{expand, index, paths_for, prefix_user};
use std::path::{Path, PathBuf};

pub struct SaveFolder {
    pub path: PathBuf,
    /// Who says the saves are there: "Saves" (Ludusavi's manifest), or the store whose cloud
    /// syncs that folder.
    pub what: &'static str,
    /// Only these files of it, relative to it: the folder holds other things as well.
    pub only: Option<Vec<PathBuf>>,
    /// Not files: this key of the Windows setup's registry, `path` being the registry's file.
    pub registry: Option<String>,
}

impl SaveFolder {
    fn new(path: PathBuf, what: &'static str) -> Self {
        SaveFolder { path, what, only: None, registry: None }
    }

    /// Whether it holds a save, not just a log.
    fn real(&self) -> bool {
        if self.registry.is_some() || self.only.is_some() {
            return true;
        }
        let mut files = Vec::new();
        crate::windows_saves::files_under(&self.path, &mut files);
        files.iter().any(|f| is_save(f.strip_prefix(&self.path).unwrap_or(f)) && std::fs::metadata(f).is_ok_and(|m| m.len() > 0))
    }
}

pub fn find(game: &Game) -> Vec<SaveFolder> {
    let mut out: Vec<SaveFolder> = Vec::new();
    let mut add = |path: PathBuf, what: &'static str| {
        // "My Games//FalloutNV" (a GOG location) as one path.
        let path: PathBuf = path.components().collect();
        if path.exists() && !out.iter().any(|f| f.path == path) {
            out.push(SaveFolder::new(path, what));
        }
    };
    let folder = game.folder().map(Path::to_path_buf);
    let prefix = crate::windows_saves::prefix(game).filter(|p| p.join("drive_c").is_dir());
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share"));
    // A Linux game kept Isolated has a home of its own.
    let homes: Vec<PathBuf> = [Some(home.clone()), Some(data.join("lobby/sandboxes").join(&game.id)).filter(|h| h.is_dir())].into_iter().flatten().collect();

    if let Some(paths) = paths_for(game, &index()) {
        for (path, os) in &paths.all {
            let windows = os.as_deref().is_none_or(|o| o == "windows");
            let linux = os.as_deref() == Some("linux") || os.is_none() && prefix.is_none();
            let mut found = Vec::new();
            if windows {
                if let Some(pfx) = &prefix {
                    found.extend(in_windows(path, pfx, folder.as_deref()));
                }
            }
            if linux {
                for h in &homes {
                    found.extend(in_linux(path, h, folder.as_deref()));
                }
            } else if windows && prefix.is_none() {
                // The list often knows only the Windows place: a Linux version keeps the same
                // folders in the home (Lumencraft's 2Dynamic/Lumencraft/Saves).
                for h in &homes {
                    for (start, at) in [("<winAppData>", "<xdgData>"), ("<winAppData>", "<xdgConfig>"), ("<winLocalAppData>", "<xdgData>"), ("<winLocalAppData>", "<xdgConfig>"), ("<winLocalAppDataLow>", "<xdgConfig>/unity3d")] {
                        if let Some(rest) = path.strip_prefix(start) {
                            found.extend(in_linux(&format!("{at}{rest}"), h, None));
                        }
                    }
                }
            }
            for f in found {
                add(if f.is_dir() { f } else { f.parent().map(Path::to_path_buf).unwrap_or(f) }, "Saves");
            }
        }
    }

    // Where the game's engine keeps saves, for games the manifest doesn't know (most itch.io
    // games): Unity's persistentDataPath (its *_Data/app.info names the company and product),
    // an Unreal project's Saved/SaveGames, RPG Maker MV/MZ's save folder.
    // Every program it's listed with: an Unreal game's own is deep in its folder, and the one
    // beside it only starts that.
    // Steam's are listed with no program: their folder, and those in it, are looked in.
    let (mut registry, mut browsers) = (Vec::new(), Vec::new());
    for e in game.entries.iter().filter(|e| e.kind == Kind::Game) {
        let places: Vec<(PathBuf, Option<&Path>)> = match (&e.program, &e.folder) {
            (Some(p), _) => p.parent().map(|d| (d.to_path_buf(), Some(p.as_path()))).into_iter().collect(),
            (None, Some(f)) => std::iter::once(f.clone()).chain(std::fs::read_dir(f).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path())).map(|d| (d, None)).collect(),
            _ => Vec::new(),
        };
        for (dir, program) in places {
            for (path, what) in engine_folders(&dir, program, prefix.as_deref(), &homes, &game.name) {
                add(path, what);
            }
            registry.extend(unity(&dir));
            browsers.extend(browser_folders(&dir, &homes));
        }
    }

    // Steam Cloud's copy (some games keep their saves only there).
    if let Some(app) = game.entries.iter().filter(|e| e.source == Source::Steam).flat_map(|e| e.keys.iter()).find_map(|k| if let Key::SteamApp(id) = k { Some(*id) } else { None }) {
        for root in crate::sources::Home::find().map(|h| crate::sources::steam::roots(&h)).unwrap_or_default() {
            for user in std::fs::read_dir(root.join("userdata")).into_iter().flatten().flatten() {
                add(user.path().join(app.to_string()).join("remote"), "Steam Cloud");
            }
        }
    }
    // The folders Lobby syncs with GOG's and Epic's clouds.
    match (crate::stores::installed_in(game), &prefix, &folder) {
        (Some((Store::Gog, id)), Some(pfx), Some(dir)) => {
            for f in crate::stores::saves::gog_folders(&id, pfx, dir) {
                add(f, "GOG cloud");
            }
        }
        (Some((Store::Epic, app)), ..) => {
            let installed = crate::stores::config_home().join("lobby/legendary/installed.json");
            let save = std::fs::read_to_string(installed).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v.get(&app)?.get("save_path")?.as_str().map(PathBuf::from));
            if let Some(save) = save {
                add(save, "Epic cloud");
            }
        }
        _ => {}
    }

    for path in browsers {
        if !out.iter().any(|f| f.path == path) {
            out.extend(only_saves(path));
        }
    }
    // The launcher's: the list calls the game Minecraft: Java Edition.
    if game.program().and_then(Path::file_name).is_some_and(|n| n == "minecraft-launcher") {
        out.extend(homes.iter().map(|h| h.join(".minecraft/saves")).filter(|p| p.is_dir()).map(|p| SaveFolder::new(p, "Saves")));
    }

    if let Some(pfx) = prefix.as_deref() {
        let shared = shared(game, pfx);
        // A Unity game's own settings in the registry, where many keep everything (Woodo,
        // Circle Empires: their folders hold only a log).
        registry.sort();
        registry.dedup();
        for (company, product) in registry {
            let key = format!("Software\\{company}\\{product}");
            if crate::registry::read(pfx, &key).is_some_and(|t| crate::registry::has_own_values(&t)) {
                out.push(SaveFolder { path: pfx.join("user.reg"), what: "Saves", only: None, registry: Some(key) });
            }
        }
        // Only what isn't in a folder found above. In a setup other games use too, only a
        // folder with this game's name.
        let known: Vec<PathBuf> = out.iter().filter(|o| o.registry.is_none()).map(|o| crate::library::norm(&o.path)).collect();
        let name = crate::library::plain(&game.name);
        let wrote = in_setup(pfx);
        // One copied from a shared setup (`lobby own-wine-setup`) holds the other games' too.
        let shared = shared || wrote.len() > 6;
        for mut f in wrote {
            if shared && f.path.file_name().is_none_or(|n| crate::library::plain(&n.to_string_lossy()) != name) {
                continue;
            }
            let at = crate::library::norm(&f.path);
            let Some(only) = f.only.as_mut() else { continue };
            only.retain(|x| !known.iter().any(|k| at.join(x).starts_with(k)));
            if !only.is_empty() {
                out.push(f);
            }
        }
    }

    // No save yet: a save folder by its name in the game's own folder, else what the game wrote
    // there.
    if !out.iter().any(SaveFolder::real) {
        let steam = game.entries.iter().any(|e| e.source == Source::Steam && e.folder.as_deref() == folder.as_deref());
        let own = folder.as_deref().filter(|f| steam || crate::uninstall::found_folder(game, f).is_ok());
        let mut found: Vec<SaveFolder> = own.map(named_saves).unwrap_or_default().into_iter().map(|path| SaveFolder::new(path, "Saves")).collect();
        if found.is_empty() {
            found.extend(own.and_then(|f| written(f, steam)));
        }
        if !found.is_empty() {
            out = found;
        }
    }

    // With a save found, folders holding only a log say nothing.
    if out.iter().any(SaveFolder::real) {
        out.retain(SaveFolder::real);
    }

    // Not a folder holding many things: the game's folder itself is fine (some keep saves
    // beside the program), a user folder isn't.
    let user = prefix.as_deref().map(prefix_user);
    out.retain(|f| f.only.is_some() || f.path != home && Some(&f.path) != user.as_ref() && !homes.contains(&f.path));
    // A folder inside another one listed goes.
    let all: Vec<PathBuf> = out.iter().filter(|f| f.only.is_none() && f.registry.is_none()).map(|f| f.path.clone()).collect();
    out.retain(|f| f.registry.is_some() || !all.iter().any(|a| a != &f.path && f.path.starts_with(a)));
    out
}

/// A folder that holds a program's caches and logs too, as only the files that could be saves.
fn only_saves(path: PathBuf) -> Option<SaveFolder> {
    let mut files = Vec::new();
    crate::windows_saves::files_under(&path, &mut files);
    let mut only: Vec<PathBuf> = files.iter().filter(|f| std::fs::metadata(f).is_ok_and(|m| m.len() > 0)).filter_map(|f| f.strip_prefix(&path).ok()).filter(|f| is_save(f)).map(Path::to_path_buf).collect();
    only.sort();
    (!only.is_empty()).then_some(SaveFolder { path, what: "Saves", only: Some(only), registry: None })
}

/// A Linux game made as a web page (Electron, NW.js) keeps its data in .config/<its name>, the
/// name of the program in `dir` written some other way (toy-nostalgia: "Toy Nostalgia").
fn browser_folders(dir: &Path, homes: &[PathBuf]) -> Vec<PathBuf> {
    if !["resources/app.asar", "resources/app", "package.json"].iter().any(|f| dir.join(f).exists()) {
        return Vec::new();
    }
    let programs: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_none() && e.file_type().is_ok_and(|t| t.is_file())).map(|e| crate::library::plain(&e.file_name().to_string_lossy())).filter(|n| !["license", "chrome", "chromesandbox", "chromecrashpadhandler"].contains(&n.as_str())).collect();
    homes.iter().flat_map(|h| std::fs::read_dir(h.join(".config")).into_iter().flatten().flatten()).filter(|e| programs.contains(&crate::library::plain(&e.file_name().to_string_lossy()))).map(|e| e.path()).collect()
}

/// Whether a file could be a save: not a log, a cache, a crash report, or part of the game.
pub(crate) fn is_save(path: &Path) -> bool {
    let parts: Vec<String> = path.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    let Some((name, dirs)) = parts.split_last() else { return false };
    // An Electron game's "Local Storage" is a database, whose newest data is in a .log.
    if dirs.iter().any(|d| d == "leveldb") && dirs.iter().any(|d| d == "local storage" || d == "indexeddb") {
        return true;
    }
    if parts.iter().any(|p| p.contains("cache")) || dirs.iter().any(|d| ["logs", "log", "analytics", "unity", "hardwaresurvey", "telemetry"].contains(&d.as_str()) || d.contains("crash")) {
        return false;
    }
    // An Unreal game's options.
    if dirs.windows(2).any(|d| d[0] == "saved" && d[1] == "config") {
        return false;
    }
    const NOT: &[&str] = &["log", "dll", "exe", "so", "sh", "bat", "lnk", "url", "desktop", "pak", "pck", "pdb", "dmp", "md5", "tmp", "assets", "ress", "resource", "bundle", "vpk"];
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    // What a cracked copy's stand-in for Steam notes down is no progress of the game's.
    if ["achievements.ini", "leaderboards.ini", "stats.ini", "user_stats.ini"].contains(&name.as_str()) {
        return false;
    }
    !NOT.contains(&ext)
        && !name.contains(".log.")
        && !(ext == "txt" && stem.ends_with("log"))
        && !["unins00", "goglog", "readme", "license", "third-party", "steam_autocloud", "manifest_", "dd_vcredist", "dxdiag", "output_log"].iter().any(|n| name.starts_with(n))
}

/// What the game wrote in its Windows setup's user folders, where nearly every Windows game
/// keeps its saves: each folder there that isn't Windows' or a driver's.
fn in_setup(prefix: &Path) -> Vec<SaveFolder> {
    const NOT: &[&str] = &["microsoft", "temp", "dxvk", "unrealengine", "programs", "crashdumps", "nvidia", "nvidia corporation", "amd", "downloads", "music", "pictures", "videos", "templates", "openvr", "crashreportclient", "adobe", "gog.com", "ubisoft game launcher", "epicgameslauncher", "umu", "wine"];
    const MOST: u64 = 200 << 20;
    let (user, c) = (prefix_user(prefix), prefix.join("drive_c"));
    let mut out = Vec::new();
    for base in ["Documents", "Saved Games", "AppData/Local", "AppData/LocalLow", "AppData/Roaming"].iter().map(|b| user.join(b)).chain([c.join("users/Public/Documents"), c.join("ProgramData")]) {
        // Wine links its Documents to the user's own: not the game's.
        if std::fs::symlink_metadata(&base).is_ok_and(|m| m.is_dir()) {
            let (mut loose, mut dirs) = (Vec::new(), Vec::new());
            for e in std::fs::read_dir(&base).into_iter().flatten().flatten() {
                let name = PathBuf::from(e.file_name());
                match e.file_type() {
                    Ok(t) if t.is_file() => loose.push(name),
                    Ok(t) if t.is_dir() && is_save(&name) && !NOT.contains(&name.to_string_lossy().to_lowercase().as_str()) => dirs.push(name),
                    _ => {}
                }
            }
            let mut take = |path: PathBuf, files: Vec<PathBuf>| {
                let mut only: Vec<PathBuf> = files.into_iter().filter(|f| is_save(f)).collect();
                let size = |f: &PathBuf| std::fs::metadata(path.join(f)).map_or(0, |m| m.len());
                only.retain(|f| size(f) > 0);
                only.sort();
                if !only.is_empty() && only.iter().map(size).sum::<u64>() <= MOST {
                    out.push(SaveFolder { path, what: "Saves", only: Some(only), registry: None });
                }
            };
            for d in dirs {
                let path = base.join(&d);
                let mut files = Vec::new();
                crate::windows_saves::files_under(&path, &mut files);
                take(path.clone(), files.iter().filter_map(|f| f.strip_prefix(&path).ok().map(Path::to_path_buf)).collect());
            }
            take(base.clone(), loose.into_iter().filter(|f| f.extension().is_some() && !f.ends_with("desktop.ini")).collect());
        }
    }
    out
}

/// Whether other games of the library use (or used) the Windows setup too, it's a store app's,
/// or the one Heroic's or Lutris's games share: what's in it may not be this game's.
fn shared(game: &Game, prefix: &Path) -> bool {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::SystemTime;
    static USED: Mutex<Option<(SystemTime, HashMap<PathBuf, usize>)>> = Mutex::new(None);
    let named = if prefix.ends_with("pfx") { prefix.parent().unwrap_or(prefix) } else { prefix };
    if named.file_name().is_some_and(|n| ["shared", "default", "wine", ".wine"].contains(&n.to_string_lossy().to_lowercase().as_str())) {
        return true;
    }
    if prefix == crate::battlenet::prefix() || crate::clients::needed(game).is_some() {
        return true;
    }
    let changed = std::fs::metadata(crate::store::dir().join("library.json")).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut used = USED.lock().unwrap_or_else(|e| e.into_inner());
    if used.as_ref().is_none_or(|(t, _)| *t != changed) {
        let mut games: HashMap<PathBuf, usize> = HashMap::new();
        for g in crate::store::Library::load().map(|l| l.games).unwrap_or_default().iter().filter(|g| g.kind == Kind::Game) {
            let mut own: Vec<PathBuf> = g.entries.iter().filter(|e| e.kind == Kind::Game).filter_map(|e| e.prefix.as_deref()).map(crate::library::norm).collect();
            own.sort();
            own.dedup();
            for p in own {
                *games.entry(p).or_default() += 1;
            }
        }
        *used = Some((changed, games));
    }
    used.as_ref().and_then(|(_, g)| g.get(&crate::library::norm(prefix))).is_some_and(|n| *n > 1)
}

/// The files the game wrote in its own folder: newer than the folder by more than an install
/// takes. Steam gives files the time it wrote them, and a game moved between libraries is in a
/// new folder: there, newer than the hour most files are from, and not among many files of one
/// hour (an update). For games that keep progress beside their program or in their own files
/// (Picross for a Cause: in its puzzles' lists).
fn written(folder: &Path, steam: bool) -> Option<SaveFolder> {
    use std::os::unix::fs::MetadataExt;
    const MOST: usize = 2000;
    const BYTES: u64 = 500 << 20;
    const HOUR: i64 = 3600;
    let mut files = Vec::new();
    let mut todo = vec![folder.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() && e.file_name() != "drive_c" => todo.push(e.path()),
                Ok(t) if t.is_file() => files.extend(e.metadata().ok().map(|m| (e.path(), m.mtime(), m.len()))),
                _ => {}
            }
        }
        if files.len() > 100_000 {
            return None;
        }
    }
    if steam {
        let mut hours = std::collections::HashMap::new();
        for (_, at, _) in &files {
            *hours.entry(at / HOUR).or_insert(0) += 1;
        }
        let installed = hours.iter().max_by_key(|(_, n)| **n).map(|(h, _)| *h)?;
        files.retain(|(_, at, _)| at / HOUR > installed && hours[&(at / HOUR)] <= 12);
    } else {
        let born = std::fs::metadata(folder).and_then(|m| m.created()).ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
        files.retain(|(_, at, _)| *at > born + HOUR / 3);
    }
    // Not what a game downloads for itself, either.
    let fetched = |f: &Path| {
        f.extension().is_some_and(|x| ["tar", "zip", "7z", "rar", "obb", "apk"].contains(&x.to_string_lossy().to_lowercase().as_str())) || f.components().any(|c| c.as_os_str().to_string_lossy().to_lowercase().starts_with("cdn"))
    };
    files.retain(|(f, _, size)| *size > 0 && f.strip_prefix(folder).is_ok_and(|f| is_save(f) && !fetched(f)));
    if files.is_empty() || files.len() > MOST || files.iter().map(|f| f.2).sum::<u64>() > BYTES {
        return None;
    }
    // The deepest folder holding them all.
    let mut top = files[0].0.parent()?.to_path_buf();
    while !files.iter().all(|(f, ..)| f.starts_with(&top)) {
        top.pop();
    }
    let mut only: Vec<PathBuf> = files.iter().filter_map(|(f, ..)| f.strip_prefix(&top).ok().map(Path::to_path_buf)).collect();
    only.sort();
    Some(SaveFolder { path: top, what: "Saves", only: Some(only), registry: None })
}

/// A Unity game's company and product: <Game>_Data/app.info beside its program.
fn unity(dir: &Path) -> Option<(String, String)> {
    let info = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path().join("app.info")).find(|p| p.parent().is_some_and(|d| d.to_string_lossy().ends_with("_Data")) && p.is_file())?;
    let text = std::fs::read_to_string(info).ok()?;
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    Some((lines.next()?.to_string(), lines.next()?.to_string()))
}

fn engine_folders(dir: &Path, program: Option<&Path>, prefix: Option<&Path>, homes: &[PathBuf], name: &str) -> Vec<(PathBuf, &'static str)> {
    let mut out = Vec::new();
    let user = prefix.map(prefix_user);
    if let Some((company, product)) = unity(dir) {
        if let Some(u) = &user {
            out.push((u.join("AppData/LocalLow").join(&company).join(&product), "Saves"));
        }
        for h in homes {
            out.push((h.join(".config/unity3d").join(&company).join(&product), "Saves"));
        }
    }
    // Godot: app_userdata/<the project's name>, which is the game's or its .pck's.
    let mut names = vec![crate::library::plain(name)];
    names.extend(std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| Path::new(&e.file_name()).file_stem().filter(|_| e.path().extension().is_some_and(|x| x == "pck")).map(|s| crate::library::plain(&s.to_string_lossy()))));
    for data in user.iter().map(|u| u.join("AppData/Roaming/Godot/app_userdata")).chain(homes.iter().map(|h| h.join(".local/share/godot/app_userdata"))) {
        out.extend(std::fs::read_dir(data).into_iter().flatten().flatten().filter(|e| names.contains(&crate::library::plain(&e.file_name().to_string_lossy()))).map(|e| (e.path(), "Saves")));
    }
    // Unreal: <Project>/Binaries/<Platform>/<program>, or a program beside <Project> that starts it.
    let parts: Vec<String> = program.unwrap_or(dir).components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let projects: Vec<String> = match parts.iter().rposition(|p| p == "Binaries").filter(|&i| i > 0) {
        Some(i) => vec![parts[i - 1].clone()],
        None => std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().join("Binaries").is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect(),
    };
    for project in projects.iter().filter(|p| *p != "Engine") {
        if let Some(u) = &user {
            out.push((u.join("AppData/Local").join(project).join("Saved/SaveGames"), "Saves"));
        }
        for h in homes {
            out.push((h.join(".config/Epic").join(project).join("Saved/SaveGames"), "Saves"));
        }
    }
    // RPG Maker MV (www/save) and MZ (save) beside the NW.js program.
    if dir.join("package.json").is_file() {
        out.push((dir.join("www/save"), "Saves"));
        out.push((dir.join("save"), "Saves"));
    }
    // A Switch game packed with its emulator (yuzu's family: Eden, Lichii ...), which keeps its
    // data in "user" beside the program: the console's save storage.
    out.push((dir.join("user/nand/user/save"), "Saves"));
    out
}

/// Folders named for saves in a game's own folder ("Saves", an Electron game's
/// resources/app/save) that the game has written in: a file in them is newer than the game's
/// folder by more than an install takes. A folder of pictures can be called "save" too.
fn named_saves(folder: &Path) -> Vec<PathBuf> {
    const NAMES: &[&str] = &["save", "saves", "savegame", "savegames", "saved games", "savedgames", "savedata", "save data", "gamesaves"];
    const INSTALLING: std::time::Duration = std::time::Duration::from_secs(20 * 60);
    let Some(after) = std::fs::metadata(folder).and_then(|m| m.created()).ok().and_then(|t| t.checked_add(INSTALLING)) else { return Vec::new() };
    let (mut out, mut look, mut left) = (Vec::new(), vec![(folder.to_path_buf(), 0)], 500);
    while let Some((dir, depth)) = look.pop().filter(|_| left > 0) {
        left -= 1;
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let (path, name) = (e.path(), e.file_name().to_string_lossy().to_lowercase());
            if name == "drive_c" {
                continue;
            }
            if NAMES.contains(&name.as_str()) {
                let mut files = Vec::new();
                crate::windows_saves::files_under(&path, &mut files);
                if files.iter().any(|f| std::fs::metadata(f).and_then(|m| m.modified()).is_ok_and(|t| t > after)) {
                    out.push(path);
                }
            } else if depth < 2 {
                look.push((path, depth + 1));
            }
        }
    }
    out.sort();
    out
}

/// A manifest path in the game's Wine prefix (or its install folder).
fn in_windows(path: &str, prefix: &Path, folder: Option<&Path>) -> Vec<PathBuf> {
    let user = prefix_user(prefix);
    let c = prefix.join("drive_c");
    let (start, rest) = path.split_once('/').unwrap_or((path, ""));
    let base = match start {
        "<home>" => user.clone(),
        "<winDocuments>" => user.join("Documents"),
        "<winAppData>" => user.join("AppData/Roaming"),
        "<winLocalAppData>" => user.join("AppData/Local"),
        "<winLocalAppDataLow>" => user.join("AppData/LocalLow"),
        "<winPublic>" => c.join("users/Public"),
        "<winProgramData>" => c.join("ProgramData"),
        "<winDir>" => c.join("windows"),
        "<base>" => match folder {
            Some(f) => f.to_path_buf(),
            None => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    let name = user.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    resolve(&base, rest, &name)
}

/// A manifest path in a Linux home (or the install folder).
fn in_linux(path: &str, home: &Path, folder: Option<&Path>) -> Vec<PathBuf> {
    let (start, rest) = path.split_once('/').unwrap_or((path, ""));
    let base = match start {
        "<home>" => home.to_path_buf(),
        "<xdgData>" => home.join(".local/share"),
        "<xdgConfig>" => home.join(".config"),
        "<base>" => match folder {
            Some(f) => f.to_path_buf(),
            None => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    resolve(&base, rest, &std::env::var("USER").unwrap_or_default())
}

fn resolve(base: &Path, rest: &str, user: &str) -> Vec<PathBuf> {
    let rest = rest.replace("<storeUserId>", "*").replace("<storeGameId>", "*").replace("<osUserName>", user);
    if rest.contains('<') {
        return Vec::new();
    }
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
    let mut found = Vec::new();
    expand(base, &parts, &mut found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_in_the_games_own_folder() {
        use std::time::{Duration, SystemTime};
        let dir = std::env::temp_dir().join(format!("lobby-named-saves-{}", std::process::id()));
        for d in ["Saves", "resources/app/save", "art/save"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
            let f = std::fs::File::create(dir.join(d).join("1")).unwrap();
            // Written an hour after the install, but the last one came with the game.
            f.set_modified(if d.starts_with("art") { SystemTime::now() } else { SystemTime::now() + Duration::from_secs(3600) }).unwrap();
        }
        assert_eq!(named_saves(&dir), vec![dir.join("Saves"), dir.join("resources/app/save")]);
        // Unreal's, from the program beside the project.
        for d in ["TUE_Game/Binaries/Win64", "Engine/Binaries", "pfx/drive_c/users/steamuser"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let found: Vec<PathBuf> = engine_folders(&dir, Some(&dir.join("Start.exe")), Some(&dir.join("pfx")), &[], "Game").into_iter().map(|(p, _)| p).collect();
        assert!(found.contains(&dir.join("pfx/drive_c/users/steamuser/AppData/Local/TUE_Game/Saved/SaveGames")));
        assert!(!found.iter().any(|p| p.ends_with("Engine/Saved/SaveGames")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn paths_in_a_prefix() {
        let dir = std::env::temp_dir().join(format!("lobby-saves-{}", std::process::id()));
        let user = dir.join("pfx/drive_c/users/steamuser");
        std::fs::create_dir_all(user.join("Documents/My Games/Game/Saves")).unwrap();
        std::fs::write(user.join("Documents/My Games/Game/Saves/slot1.sav"), "").unwrap();
        std::fs::create_dir_all(dir.join("game/save")).unwrap();
        assert_eq!(in_windows("<winDocuments>/my games/game/saves/*.sav", &dir.join("pfx"), None), vec![user.join("Documents/My Games/Game/Saves/slot1.sav")]);
        assert_eq!(in_windows("<base>/save", &dir.join("pfx"), Some(&dir.join("game"))), vec![dir.join("game/save")]);
        assert!(in_windows("<regHkcu>/Software/X", &dir.join("pfx"), None).is_empty());
        // What the game wrote: in the setup's user folders, with logs, caches and Windows' left out.
        for f in ["AppData/LocalLow/Us/GamesavedData", "AppData/LocalLow/Us/Game/Player.log", "AppData/Local/Microsoft/x.dat", "AppData/Local/Temp/y.dat", "AppData/Roaming/Other/GPUCache/data_1", "AppData/Roaming/Other/Local Storage/leveldb/000003.log"] {
            std::fs::create_dir_all(user.join(f).parent().unwrap()).unwrap();
            std::fs::write(user.join(f), "1").unwrap();
        }
        let wrote: Vec<(PathBuf, Vec<PathBuf>)> = in_setup(&dir.join("pfx")).into_iter().map(|f| (f.path, f.only.unwrap())).collect();
        assert_eq!(wrote, vec![(user.join("AppData/LocalLow/Us"), vec!["GamesavedData".into()]), (user.join("AppData/Roaming/Other"), vec!["Local Storage/leveldb/000003.log".into()])]);
        // In its own folder: what's newer than an install takes, for Steam's than most of its files.
        let own = dir.join("own");
        std::fs::create_dir_all(own.join("Puzzles")).unwrap();
        let now = std::time::SystemTime::now();
        for (f, hours) in [("game.exe", 0), ("a.pcf", 0), ("Puzzles/b.pcf", 0), ("Puzzles/Info.xml", 30), ("Puzzles/log.txt", 31)] {
            std::fs::write(own.join(f), "1").unwrap();
            std::fs::File::options().write(true).open(own.join(f)).unwrap().set_modified(now + std::time::Duration::from_secs(hours * 3600)).unwrap();
        }
        for steam in [true, false] {
            let f = written(&own, steam).unwrap();
            assert_eq!((f.path, f.only.unwrap()), (own.join("Puzzles"), vec![PathBuf::from("Info.xml")]));
        }
        assert_eq!(in_linux("<xdgData>/Game", &dir, None), Vec::<PathBuf>::new());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
