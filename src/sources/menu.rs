//! App-menu and desktop entries (.desktop files) for games: the ones people and programs
//! (gamefix, Steam, Wine) make.

use super::Home;
use crate::library::{Entry, Key, Source};
use std::fs;
use std::path::{Path, PathBuf};

fn find(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            if depth < 4 {
                find(&path, depth + 1, out);
            }
        } else if path.extension().is_some_and(|e| e == "desktop") {
            out.push(path);
        }
    }
}

/// The folders app menus read entries and icons from, the home's first: Flatpak's (the
/// user's and the system's) and the system's own, as `XDG_DATA_DIRS` names them, else where
/// they usually are.
fn data_dirs(home: &Home) -> Vec<PathBuf> {
    let listed = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let usual = [home.join(".local/share/flatpak/exports/share"), PathBuf::from("/var/lib/flatpak/exports/share"), PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")];
    let mut dirs = vec![home.join(".local/share")];
    for d in listed.split(':').filter(|d| d.starts_with('/')).map(PathBuf::from).chain(usual) {
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    dirs
}

pub fn entries(home: &Home) -> Vec<Entry> {
    entries_in(home, &data_dirs(home))
}

fn entries_in(home: &Home, dirs: &[PathBuf]) -> Vec<Entry> {
    let mut entries = Vec::new();
    // An entry's id is its path under applications/: the first folder's wins, as in app menus
    // (the home's copy of a Flatpak's entry, NoDisplay or Hidden, hides it).
    let mut seen = std::collections::HashSet::new();
    let mut launchers = Vec::new();
    for dir in dirs {
        let apps = dir.join("applications");
        let mut files = Vec::new();
        find(&apps, 0, &mut files);
        for file in files {
            let id = file.strip_prefix(&apps).map(|r| r.to_string_lossy().replace('/', "-")).unwrap_or_default();
            if !seen.insert(id) {
                continue;
            }
            entries.extend(read(&file, dirs));
            launchers.extend(launcher_program(&file));
        }
    }
    let mut desktop = Vec::new();
    find(&home.join("Desktop"), 0, &mut desktop);
    entries.extend(desktop.iter().filter_map(|f| read(f, dirs)));
    // A launcher's own shortcut to one of its games (Mira's "mira launch lapidary") isn't a
    // game beside the one found on its own: it was a second LAPIDARY card, with no cover.
    entries.retain(|e| !e.program.as_deref().is_some_and(|p| launchers.iter().any(|l| beside(p, l))));
    entries
}

/// The program a launcher's own entry runs (NOT_GAME_APPS).
fn launcher_program(file: &Path) -> Option<PathBuf> {
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    NOT_GAME_APPS.contains(&stem.as_str()).then_some(())?;
    program(&fs::read_to_string(file).ok()?)
}

/// Whether a program is a launcher's, or in the launcher's own folder (Mira's mira-gui and
/// mira); not a folder of everyone's programs (/usr/bin).
fn beside(program: &Path, launcher: &Path) -> bool {
    let (p, l) = (fs::canonicalize(program).unwrap_or(program.to_path_buf()), fs::canonicalize(launcher).unwrap_or(launcher.to_path_buf()));
    p == l || (p.parent() == l.parent() && l.parent().and_then(Path::file_name).is_some_and(|n| !["bin", "sbin", "games"].contains(&n.to_string_lossy().as_ref())))
}

/// The last file the command names: the game's program, or what a runner opens. Not
/// flatpak itself: a Flatpak app's entry names no file of its own, and every one would be
/// the same game (and /usr/bin its folder).
fn program(text: &str) -> Option<PathBuf> {
    crate::launch::desktop_exec(text).map(|(w, _)| w).unwrap_or_default().into_iter().rev().map(|w| PathBuf::from(w.rsplit_once('=').map_or(w.as_str(), |(_, v)| v))).find(|p| p.is_absolute() && p.is_file() && p.file_name().is_none_or(|n| n != "flatpak"))
}

/// Programs that call themselves games but start other games or set them up: launchers and
/// Proton managers (ProtonPlus says only "Game"), and app-menu categories for emulators, tools
/// and Steam (FileTransfer). Their own entries aren't games.
const NOT_GAME_APPS: &[&str] = &[
    "io.github.Faugus.faugus-launcher", "faugus-launcher", "io.itch.itch", "itch", "io.github.sharkwouter.Minigalaxy", "minigalaxy", "page.kramo.Cartridges", "cartridges",
    "io.github.dummerle.rare", "rare", "com.github.tkashkin.gamehub", "gamehub", "com.vysp3r.ProtonPlus", "protonplus", "net.davidotek.pupgui2", "com.github.Matoking.protontricks",
    "mira", crate::flashpoint::ENTRY,
];
const NOT_GAMES: &[&str] = &["Emulator", "PackageManager", "Utility", "FileTransfer"];

fn read(file: &Path, dirs: &[PathBuf]) -> Option<Entry> {
    let text = fs::read_to_string(file).ok()?;
    let mut fields = Vec::new();
    let mut main = false;
    for line in text.lines() {
        if line.starts_with('[') {
            main = line.trim() == "[Desktop Entry]";
        } else if main {
            if let Some((k, v)) = line.split_once('=') {
                fields.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
    }
    let get = |k: &str| fields.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
    let name = get("Name")?;
    let exec = get("Exec").unwrap_or_default();
    let wine = file.components().any(|c| c.as_os_str() == "wine");
    let categories: Vec<&str> = get("Categories").unwrap_or_default().split(';').collect();
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let game = (categories.contains(&"Game") && !categories.iter().any(|c| NOT_GAMES.contains(c)) && !NOT_GAME_APPS.contains(&stem.as_str()))
        || file.file_name().is_some_and(|n| n.to_string_lossy().starts_with("gamefix-"))
        || exec.contains("steam://rungameid/")
        || wine;
    // lobby's own entries are in Games too: its window, its Windows shortcuts picker and the
    // shortcuts picked there (the prefix source finds those programs already).
    let lobby = file.file_stem().is_some_and(|s| s.to_string_lossy().starts_with("io.github.Petru101.Lobby")) || crate::start_menu::is_entry(file);
    if !game || lobby || get("Type").is_some_and(|t| t != "Application") || (get("NoDisplay") == Some("true") && !text.lines().any(|l| l.trim() == crate::start_menu::HIDDEN_BY_LOBBY)) || get("Hidden") == Some("true") {
        return None;
    }
    // An app a game is played through (Sober) is that game (Roblox), and its offer's card once
    // installed.
    let through = get("X-Flatpak").and_then(super::apps::known);
    let mut e = Entry::new(Source::AppMenu, through.map_or(name, |a| a.game));
    // Lobby's copy hiding a Flatpak's entry (`start_menu::OVERRIDE_OF`) stands for Flatpak's:
    // the game's entry stays the same whether it's in the menu or not.
    let copied = get(crate::start_menu::OVERRIDE_OF).map(PathBuf::from).filter(|p| p.is_file());
    e.keys.push(Key::Desktop(copied.unwrap_or_else(|| file.to_path_buf())));
    if let Some(app) = through {
        e.keys.push(Key::Flatpak(app.flatpak.to_string()));
    }
    e.icon = get("Icon").and_then(|i| icon_file(i, dirs));
    if let Some(id) = exec.split("steam://rungameid/").nth(1).and_then(|s| s.split(|c: char| !c.is_ascii_digit()).next()).and_then(|s| s.parse::<u64>().ok()) {
        // A non-Steam game's run id is its shortcut id shifted up (with 0x02000000 below).
        e.keys.push(if id > u32::MAX as u64 { Key::SteamShortcut((id >> 32) as u32) } else { Key::SteamApp(id as u32) });
    }
    e.program = program(&text);
    // Its working folder is the game's when the program is in it, or when no program could be
    // found (a runner's command naming a folder that was since deleted).
    e.folder = get("Path").filter(|p| !p.is_empty()).map(PathBuf::from).filter(|p| e.program.as_ref().is_none_or(|prog| prog.starts_with(p)));
    // gamefix's entry names the game's own folder; its Path is where the program runs, often
    // deep inside (Binaries/Win64), which made the game's top folder look like a folder of
    // games and its Engine and _Redist folders games of their own. Not for a game gamefix
    // installed: there it names the installer's folder (Mycopunk's repack in Downloads).
    let path = get("Path").map(PathBuf::from);
    if let Some(root) = get("X-Gamefix-Game").map(PathBuf::from).filter(|r| r.is_absolute() && path.as_ref().is_some_and(|p| p.starts_with(r))) {
        e.folder = Some(game_root(&root, path.as_deref().unwrap_or(&root)));
    }
    // Wine's entries: `env WINEPREFIX="/path" wine C:\\...\\game.exe`, or with the whole
    // `"WINEPREFIX=/a path"` quoted (gamefix's): the command's own words, as the desktop-entry
    // spec splits them.
    let words = crate::launch::desktop_exec(&text).map(|(w, _)| w).unwrap_or_default();
    e.prefix = words.iter().find_map(|w| w.strip_prefix("WINEPREFIX=")).filter(|p| p.starts_with('/')).map(PathBuf::from);
    Some(e)
}

/// An entry's icon as a file: its Icon= when that's a path, else the icon of that name in the
/// app menus' icon folders, biggest first.
pub(crate) fn icon_file(icon: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let path = PathBuf::from(icon);
    if path.is_absolute() {
        return Some(path);
    }
    if icon.is_empty() || icon.contains('/') {
        return None;
    }
    let sizes = ["512x512", "256x256", "scalable", "192x192", "128x128", "96x96", "64x64", "48x48"];
    dirs.iter()
        .flat_map(|d| sizes.iter().flat_map(move |s| ["png", "svg"].map(|x| d.join(format!("icons/hicolor/{s}/apps/{icon}.{x}")))).chain(["png", "svg"].map(|x| d.join(format!("pixmaps/{icon}.{x}")))))
        .find(|p| p.is_file())
}

/// The Flatpak app an app-menu entry starts, when that's all it starts (X-Flatpak=, which
/// Flatpak writes in the entries it exports).
pub fn flatpak_app(e: &Entry) -> Option<String> {
    let file = e.keys.iter().find_map(|k| if let Key::Desktop(p) = k { Some(p) } else { None })?;
    let text = fs::read_to_string(file).ok()?;
    e.program.is_none().then_some(())?;
    text.lines().take_while(|l| !l.starts_with('[') || l.trim() == "[Desktop Entry]").find_map(|l| l.strip_prefix("X-Flatpak=")).map(|id| id.trim().to_string())
}

/// The game's own folder from what gamefix's entry names: a folder named like a folder of games
/// or downloads ("Downloaded Games/Games", set up when it was taken for a game called "Games")
/// isn't one game's, so the folder below it on the way to the program is.
fn game_root(root: &Path, path: &Path) -> PathBuf {
    let named = root.file_name().is_some_and(|n| crate::places::games_or_downloads(&n.to_string_lossy()));
    match path.strip_prefix(root).ok().and_then(|rest| rest.components().next()) {
        Some(first) if named => root.join(first),
        _ => root.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lobbys_copy_hiding_a_flatpak_entry_stands_for_it() {
        let dir = std::env::temp_dir().join(format!("lobby-menu-copy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (local, flatpak) = (dir.join("home/.local/share/applications"), dir.join("flatpak/exports/share/applications"));
        fs::create_dir_all(&local).unwrap();
        fs::create_dir_all(&flatpak).unwrap();
        let export = flatpak.join("org.supertuxproject.SuperTux.desktop");
        fs::write(&export, "[Desktop Entry]\nType=Application\nName=SuperTux 2\nExec=/usr/bin/flatpak run org.supertuxproject.SuperTux\nCategories=Game;\n").unwrap();
        let copy = local.join("org.supertuxproject.SuperTux.desktop");
        fs::write(&copy, format!("[Desktop Entry]\nNoDisplay=true\n{}\n{}={}\nType=Application\nName=SuperTux 2\nExec=/usr/bin/flatpak run org.supertuxproject.SuperTux\nCategories=Game;\n", crate::start_menu::HIDDEN_BY_LOBBY, crate::start_menu::OVERRIDE_OF, export.display())).unwrap();
        let e = read(&copy, &[]).unwrap();
        assert_eq!(e.keys, vec![Key::Desktop(export.clone())]);
        // Flatpak's entry gone (the app uninstalled): the copy is only itself.
        fs::remove_file(&export).unwrap();
        assert_eq!(read(&copy, &[]).unwrap().keys, vec![Key::Desktop(copy.clone())]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_games_folder_isnt_the_games_own() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(game_root(&p("/d/Downloaded Games/Games"), &p("/d/Downloaded Games/Games/Minecraft Dungeons II/Dungeons/Binaries/WinGDK")), p("/d/Downloaded Games/Games/Minecraft Dungeons II"));
        assert_eq!(game_root(&p("/g/Woodo"), &p("/g/Woodo/Binaries/Win64")), p("/g/Woodo"));
        assert_eq!(game_root(&p("/d/Games"), &p("/d/Games")), p("/d/Games"));
    }

    #[test]
    fn flatpak_and_system_games_not_launchers() {
        let dir = std::env::temp_dir().join(format!("lobby-menu-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let home = Home { home: dir.join("home"), user: "u".into() };
        let (local, flatpak, system) = (dir.join("home/.local/share"), dir.join("flatpak"), dir.join("usr"));
        let write = |d: &Path, id: &str, body: &str| {
            fs::create_dir_all(d.join("applications")).unwrap();
            fs::write(d.join("applications").join(format!("{id}.desktop")), format!("[Desktop Entry]\nType=Application\n{body}\n")).unwrap();
        };
        write(&flatpak, "org.supertuxproject.SuperTux", "Name=SuperTux 2\nExec=/usr/bin/flatpak run --command=supertux2 org.supertuxproject.SuperTux\nIcon=org.supertuxproject.SuperTux\nCategories=Game;ArcadeGame;\nX-Flatpak=org.supertuxproject.SuperTux");
        write(&flatpak, "io.github.Faugus.faugus-launcher", "Name=Faugus\nExec=/usr/bin/flatpak run io.github.Faugus.faugus-launcher\nCategories=Game;");
        write(&flatpak, "com.vysp3r.ProtonPlus", "Name=ProtonPlus\nExec=/usr/bin/flatpak run com.vysp3r.ProtonPlus\nCategories=Game;");
        write(&flatpak, "io.github.dosbox-staging", "Name=DOSBox Staging\nExec=/usr/bin/flatpak run io.github.dosbox-staging\nCategories=Game;Emulator;");
        write(&flatpak, "com.usebottles.bottles", "Name=Bottles\nExec=/usr/bin/flatpak run com.usebottles.bottles\nCategories=Utility;Game;");
        write(&flatpak, "net.unvanquished.Unvanquished", "Name=Unvanquished\nExec=/usr/bin/flatpak run net.unvanquished.Unvanquished\nCategories=Game;");
        write(&local, "net.unvanquished.Unvanquished", "Name=Unvanquished\nExec=/usr/bin/flatpak run net.unvanquished.Unvanquished\nCategories=Game;\nHidden=true");
        write(&system, "steam", "Name=Steam\nExec=steam %U\nCategories=Network;FileTransfer;Game;");
        write(&system, "net.lutris.Lutris", "Name=Lutris\nExec=lutris %U\nCategories=Game;PackageManager;");
        write(&system, "tux-racer", "Name=Tux Racer\nExec=/bin/sh\nIcon=tux-racer\nCategories=Game;");
        fs::create_dir_all(flatpak.join("icons/hicolor/scalable/apps")).unwrap();
        fs::write(flatpak.join("icons/hicolor/scalable/apps/org.supertuxproject.SuperTux.svg"), "<svg/>").unwrap();
        fs::create_dir_all(system.join("pixmaps")).unwrap();
        fs::write(system.join("pixmaps/tux-racer.png"), "").unwrap();
        // Mira, and its own shortcut to a game it knows.
        let opt = dir.join("home/.local/opt/mira");
        fs::create_dir_all(&opt).unwrap();
        for f in ["mira", "mira-gui"] {
            fs::write(opt.join(f), "").unwrap();
        }
        write(&local, "mira", &format!("Name=Mira\nExec={}\nCategories=Game;", opt.join("mira-gui").display()));
        write(&local, "mira-lapidary", &format!("Name=LAPIDARY\nExec={} launch lapidary\nIcon=applications-games\nCategories=Game;", opt.join("mira").display()));

        let found = entries_in(&home, &[local, flatpak.clone(), system.clone()]);
        let names: Vec<&str> = found.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["SuperTux 2", "Tux Racer"]);
        let (tux, racer) = (&found[0], &found[1]);
        assert_eq!(tux.program, None);
        assert_eq!(tux.icon, Some(flatpak.join("icons/hicolor/scalable/apps/org.supertuxproject.SuperTux.svg")));
        assert_eq!(flatpak_app(tux).as_deref(), Some("org.supertuxproject.SuperTux"));
        assert_eq!(racer.program, Some(PathBuf::from("/bin/sh")));
        assert_eq!(racer.icon, Some(system.join("pixmaps/tux-racer.png")));
        assert_eq!(flatpak_app(racer), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
