//! What the sources found (entries) and how they become one list of games: entries naming the
//! same game (a Lutris game that's also a Steam shortcut, a GOG folder Heroic knows) merge.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Where an entry was found. The order is the order names are trusted in: a store's name
/// beats a folder's.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Source {
    Steam,
    /// A game in a Steam library Steam doesn't list (an old Windows install's).
    SteamElsewhere,
    Epic,
    Gog,
    Amazon,
    Heroic,
    /// A game Lobby took over from Lutris, Faugus or a Steam shortcut (`taken`): its own now.
    Lobby,
    Lutris,
    Faugus,
    /// The itch.io page a game was downloaded from (not a launcher: names and covers).
    Itch,
    /// A cover (and maybe the name) found for a game that had none: a game the user owns in a
    /// store, itch.io's or Steam's search.
    Artwork,
    Gamefix,
    SteamShortcut,
    AppMenu,
    Prefix,
    Folder,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Steam => "Steam",
            Source::SteamElsewhere => "a Steam library Steam doesn't use",
            Source::Epic => "Epic Games",
            Source::Gog => "GOG",
            Source::Amazon => "Amazon",
            Source::Heroic => "Heroic",
            Source::Lobby => "Lobby",
            Source::Lutris => "Lutris",
            Source::Faugus => "Faugus",
            Source::Itch => "itch.io",
            Source::Artwork => "cover found online",
            Source::Gamefix => "gamefix",
            Source::SteamShortcut => "Steam shortcut",
            Source::AppMenu => "app menu",
            Source::Prefix => "Windows setup",
            Source::Folder => "folder",
        }
    }
}

/// Ids launchers use to point at each other's games.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Key {
    SteamApp(u32),
    SteamShortcut(u32),
    Lutris(i64),
    Desktop(PathBuf),
    /// Heroic's runner (legendary, gog, nile, sideload) and app name.
    Heroic(String, String),
    /// A store (epic, gog, amazon) and the game's id there: on what the account owns, on
    /// lobby's installs, and on other launchers' installs of the same game. Also "flash" and a
    /// hand-picked Flash game (`sources::flash`): a new kind of key would make an older Lobby
    /// take the saved library for unreadable and start an empty one.
    Store(String, String),
    /// Faugus's game id.
    Faugus(String),
    /// An itch.io game page.
    Itch(String),
    /// A download file: on the download itself, and on the folder lobby unpacked it into.
    Download(PathBuf),
    /// A download and an installed game of the same name.
    Name(String),
    /// A game the user added by its program (Add a game): that program starts it.
    Added(PathBuf),
    /// The Flatpak app a game is played through (Roblox's Sober: `sources::apps`), on its offer
    /// and on the app's entry once installed.
    Flatpak(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Game,
    /// A store's own program installed in Wine (EA app, Epic Games Launcher).
    StoreApp,
    /// An installer, disc image or archive: downloaded, not installed yet.
    Download,
    /// A download for another system (a Mac or Android version).
    WrongSystem,
    /// Owned in a store the user signed in to, not installed.
    Owned,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub source: Source,
    pub name: String,
    pub kind: Kind,
    /// The game's own folder.
    pub folder: Option<PathBuf>,
    /// The program that starts it.
    pub program: Option<PathBuf>,
    /// The Wine prefix it runs in (the folder holding drive_c).
    pub prefix: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<Key>,
    /// The store's newer version, when one is waiting to be installed (lobby's store installs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<String>,
    /// Portrait cover art: a file, or a web address to fetch it from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// A small icon, for games without a cover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<PathBuf>,
    /// Something to say about it ("Mac version: won't run here").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Only says something about a game another entry found (gamefix's record of a shortcut it
    /// made): dropped when nothing else matches it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub annotation: bool,
    /// What the launcher records about playing it: when last (Unix) and seconds in all. Taken
    /// into Lobby's own record after each scan (`playtime::take_in`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playtime: Option<u64>,
    /// Its size on disk in bytes, when the launcher records it (else `sizes` measures it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// When it came to this computer or the account (Unix): installed, downloaded or bought, as
    /// the launcher or the folder's creation time says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// A demo or prologue, as its store says (else its name does: `Game::demo`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub demo: bool,
    /// Played only with other people, as its store says (Steam: multiplayer and not
    /// single-player, or an MMO).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub online_only: bool,
}

impl Entry {
    /// An app-menu entry gamefix made (gamefix-<slug>.desktop).
    pub fn made_by_gamefix(&self) -> bool {
        self.keys.iter().any(|k| matches!(k, Key::Desktop(p) if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("gamefix-"))))
    }

    pub fn new(source: Source, name: impl Into<String>) -> Entry {
        Entry { source, name: name.into(), kind: Kind::Game, folder: None, program: None, prefix: None, keys: Vec::new(), update: None, cover: None, icon: None, note: None, annotation: false, last_played: None, playtime: None, size: None, since: None, demo: false, online_only: false }
    }
}

/// Words that make a name or a store's slug a demo's.
pub const DEMO_WORDS: [&str; 4] = ["demo", "prologue", "playtest", "demos"];

/// A platform folder a packaged game's files sit in (Unreal's Windows/WindowsNoEditor, Win64,
/// Linux): what the folder is for, not the game's name.
pub fn platform_folder(name: &str) -> bool {
    ["windows", "windowsnoeditor", "windowsclient", "win64", "win32", "linux", "linuxnoeditor", "linux64", "linuxarm64"].contains(&name.to_lowercase().as_str())
}

/// The name of the folder above a platform folder, without its own platform ending
/// ("Game49-Win64/Windows" → "Game49").
pub fn above_platform(folder: &Path) -> Option<String> {
    let name = folder.parent()?.file_name()?.to_string_lossy().into_owned();
    let mut words: Vec<&str> = name.split(['-', '_', ' ']).collect();
    while words.len() > 1 && words.last().is_some_and(|w| platform_folder(w) || ["x64", "x86", "shipping"].contains(&w.to_lowercase().as_str())) {
        words.pop();
    }
    let t = words.join(" ").trim().to_string();
    (!t.is_empty() && !platform_folder(&t)).then_some(t)
}

/// A demo's or prologue's name: "Hell Pie Demo", "Farlanders Prologue", "Vertical Third Tech
/// Demo" (not "Book of Demons" or "Trials of the Olympian Gods").
pub fn named_like_demo(name: &str) -> bool {
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| DEMO_WORDS[..3].contains(&w))
}

/// An ISO 8601 time as Unix time; one without a zone is local time.
pub fn unix_time(text: &str) -> Option<u64> {
    let t = gtk::glib::DateTime::from_iso8601(text, Some(&gtk::glib::TimeZone::local())).ok()?;
    u64::try_from(t.to_unix()).ok().filter(|&t| t > 0)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Game {
    /// lobby's own id for it, kept from scan to scan (set by the saved library).
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub entries: Vec<Entry>,
    /// Nothing it names is on disk (uninstalled behind a launcher's back, or on a drive that
    /// isn't plugged in).
    pub missing: bool,
    /// No source found it in the last scan (uninstalled, or its drive isn't plugged in): kept so
    /// it isn't lost.
    #[serde(default)]
    pub gone: bool,
    /// Unix times.
    #[serde(default)]
    pub added: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub played: Option<u64>,
    /// The cover the user picked (a file or an address), over any found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_cover: Option<String>,
    /// What the user added to the game's command (Steam's style: words after the program, or
    /// `VAR=value %command% words`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_options: Option<String>,
    /// How it's protected when Lobby starts it (`sandbox`).
    #[serde(default, skip_serializing_if = "crate::sandbox::Protection::is_default")]
    pub protection: crate::sandbox::Protection,
    /// The user put it out of sight (Show → Hidden games brings it back).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favourite: bool,
    /// MangoHud's overlay when Lobby starts it (`launch::with_frame_rate`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub frame_rate: bool,
    /// The Proton the user picked for it (its folder), instead of the one it was set up with
    /// (`launch::with_proton`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proton: Option<PathBuf>,
    /// Its cover and icon as last found, copied into Lobby's folder (`covers::keep`): shown
    /// when what they came from is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_cover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_icon: Option<PathBuf>,
    /// The controller as keyboard and mouse while it runs: its layout (`pad_keys`), for a game
    /// without controller support.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controller: Option<String>,
}

impl Game {
    /// When it came to this computer: the earliest its launchers or its folder's creation say,
    /// else when Lobby first saw it (Unix time). Not installed: when it came to the account.
    pub fn since(&self) -> u64 {
        let here = self.entries.iter().any(|e| e.kind != Kind::Owned);
        self.entries.iter().filter(|e| !here || e.kind != Kind::Owned).filter_map(|e| e.since).chain(Some(self.added).filter(|&a| a > 0)).min().unwrap_or(0)
    }

    /// A demo or prologue: its store says so, or its name.
    pub fn demo(&self) -> bool {
        named_like_demo(&self.name) || self.entries.iter().any(|e| e.demo || named_like_demo(&e.name))
    }

    pub fn sources(&self) -> Vec<Source> {
        let mut s: Vec<_> = self.entries.iter().map(|e| e.source).collect();
        s.sort();
        s.dedup();
        s
    }

    /// Where it was found, for people: "gamefix, app menu, folder (cover found online)". The
    /// online cover isn't a place the game is, so it comes last, in brackets.
    pub fn found_in(&self) -> String {
        let places: Vec<&str> = self.sources().into_iter().filter(|s| *s != Source::Artwork).map(|s| s.label()).collect();
        let cover = self.entries.iter().any(|e| e.source == Source::Artwork);
        match (places.is_empty(), cover) {
            (true, true) => Source::Artwork.label().to_string(),
            (false, true) => format!("{} ({})", places.join(", "), Source::Artwork.label()),
            _ => places.join(", "),
        }
    }

    /// Only found by looking through folders: no launcher knows it.
    /// No launcher but lobby (and gamefix, built into it) knows the game: found in a folder or
    /// a Windows setup, and maybe set up by gamefix since.
    /// A game Lobby took over counts too: the launcher it came from may still list it, but
    /// doesn't start it.
    pub fn unknown_to_launchers(&self) -> bool {
        // Owning it on a store isn't a launcher knowing it: a GOG install found on a drive is
        // still only Lobby's to start and uninstall.
        self.entries.iter().any(|e| e.source == Source::Lobby) || self.entries.iter().all(|e| matches!(e.source, Source::Folder | Source::Prefix | Source::Itch | Source::Artwork | Source::Gamefix) || e.kind == Kind::Owned || (e.source == Source::AppMenu && e.made_by_gamefix()))
    }

    /// Entries for the game itself first, then downloads of it.
    fn installed_first(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.kind != Kind::Download).chain(self.entries.iter().filter(|e| e.kind == Kind::Download))
    }

    pub fn folder(&self) -> Option<&Path> {
        self.installed_first().find_map(|e| e.folder.as_deref())
    }

    pub fn program(&self) -> Option<&Path> {
        self.installed_first().find_map(|e| e.program.as_deref())
    }

    /// The game's copies on disk: its installed entries' folders that exist, none inside
    /// another (one copy's Binaries/Win32 is that copy).
    pub fn copies(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = self.entries.iter().filter(|e| e.kind == Kind::Game).filter_map(|e| e.folder.as_deref()).filter(|f| f.is_dir()).map(norm).collect();
        folders.sort();
        folders.dedup();
        let all = folders.clone();
        folders.retain(|f| !all.iter().any(|o| o != f && f.starts_with(o)));
        folders
    }

    /// The program as a person knows it, to show: the one they picked (Add a game), else
    /// `program`, an Unreal game's starter beside its folder over the Shipping build three
    /// folders down (`Proj/Binaries/Win64/Proj-Win64-Shipping.exe` → `Proj.exe`).
    pub fn shown_program(&self) -> Option<PathBuf> {
        let added = self.entries.iter().flat_map(|e| &e.keys).find_map(|k| if let Key::Added(p) = k { Some(p.clone()) } else { None });
        let program = added.or_else(|| self.program().map(Path::to_path_buf))?;
        let stem = program.file_stem()?.to_string_lossy().into_owned();
        let starter = stem.find("-Win64-").or_else(|| stem.find("-Win32-")).filter(|_| stem.ends_with("-Shipping")).and_then(|i| {
            let root = program.ancestors().nth(4)?;
            Some(root.join(format!("{}.exe", &stem[..i])))
        });
        Some(starter.filter(|s| s.is_file()).unwrap_or(program))
    }

    /// Its cover: a file on disk first, else a web address.
    /// The new version a store has for it, when there's one ("" when the store doesn't name it).
    pub fn update(&self) -> Option<&str> {
        self.entries.iter().find_map(|e| e.update.as_deref())
    }

    pub fn cover(&self) -> Option<&str> {
        if let Some(c) = &self.chosen_cover {
            return Some(c);
        }
        self.found_cover().or_else(|| self.kept_cover.as_deref().filter(|c| Path::new(c).is_file()))
    }

    /// The cover its sources give it now.
    pub fn found_cover(&self) -> Option<&str> {
        let covers = || self.entries.iter().filter_map(|e| e.cover.as_deref());
        covers().find(|c| c.starts_with('/') && Path::new(c).is_file()).or_else(|| covers().find(|c| c.starts_with("https://")))
    }

    pub fn icon(&self) -> Option<&Path> {
        self.entries.iter().filter_map(|e| e.icon.as_deref()).find(|p| p.is_file()).or_else(|| self.kept_icon.as_deref().filter(|p| p.is_file()))
    }
}

/// The same path written the same way: /home is a link to /var/home on Fedora's atomic
/// desktops, and launchers write either.
pub fn norm(path: &Path) -> PathBuf {
    let p = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    match p.strip_prefix("/var/home") {
        Ok(rest) => Path::new("/home").join(rest),
        Err(_) => p,
    }
}

/// A Wine prefix: the folder holding drive_c, or Proton's `<folder>/pfx`.
pub fn prefix_in(dir: &Path) -> Option<PathBuf> {
    [dir.to_path_buf(), dir.join("pfx")].into_iter().find(|p| p.join("drive_c").is_dir())
}

/// Folders inside a game that are about its build, not the game (Unreal's Binaries/Win64).
const BUILD_DIRS: &[&str] = &["bin", "bin32", "bin64", "binaries", "win32", "win64", "wingdk", "x86", "x64", "x86_64", "system", "retail", "release", "shipping", "exe", "game"];

/// The game's folder around its program: the program's own, or the one above folders named
/// for the build.
pub fn game_dir(program: &Path) -> Option<PathBuf> {
    program.ancestors().skip(1).find(|d| d.file_name().is_some_and(|n| !BUILD_DIRS.contains(&n.to_string_lossy().to_lowercase().as_str()))).map(Path::to_path_buf)
}

/// Programs of stores and launchers, installed in Wine to get at their games.
const STORE_APPS: &[&str] = &["eadesktop", "ealauncher", "eabackgroundservice", "origin.exe", "epicgameslauncher", "upc.exe", "ubisoftconnect", "uplay", "battle.net", "galaxyclient", "steam.exe", "rockstarlauncher", "amazon games", "itch.exe"];

pub fn store_app(program: &Path) -> bool {
    let name = program.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    STORE_APPS.iter().any(|s| name.contains(s))
}

/// A program in a store app's own folder (Epic's launcher brings an Online Services installer):
/// part of the app, not a game.
pub fn in_store_app(program: &Path) -> bool {
    let p = program.to_string_lossy().to_lowercase();
    ["/epic games/launcher/", "/ea desktop/", "/electronic arts/ea desktop/", "/ubisoft game launcher/", "/battle.net/", "/gog galaxy/", "/rockstar games/launcher/", "/amazon games/app/"].iter().any(|s| p.contains(s))
}

/// Programs that come with games or are kept beside them, but aren't games.
const NOT_GAMES: &[&str] = &["no-cd", "nocd", "cheat engine", "cheatengine", "uninstall", "readme", "manual", "website", "error report", "crash report", "kernel module", "settings", "configurat", "support", "register"];

pub fn not_a_game(name: &str) -> bool {
    let name = name.to_lowercase();
    NOT_GAMES.iter().any(|n| name.contains(n))
}

/// A shortcut an installer made to something other than the game.
fn tool_shortcut(e: &Entry) -> bool {
    e.source == Source::Prefix && e.program.as_ref().is_some_and(|p| not_a_game(&p.file_name().unwrap_or_default().to_string_lossy()))
}

/// A name with only its letters and digits, for telling copies of one game apart from others.
pub fn plain(name: &str) -> String {
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).map(numeral).collect()
}

/// A sequel's number written as a Roman numeral is its digit, wherever names are compared:
/// "Minecraft Dungeons II" is Faugus's "Minecraft Dungeons 2", Epic's "Contractor: The Clean Up
/// Part II" GamerPower's "...Part 2" (each was fixed in one place before and came back in
/// another). II to IX only: a lone V or X is as often a version ("v 1.2") or a name ("Mega
/// Man X"). Takes one lowercase word.
pub fn numeral(word: &str) -> String {
    const ROMAN: &[&str] = &["ii", "iii", "iv", "v", "vi", "vii", "viii", "ix"];
    match ROMAN.iter().position(|r| *r == word) {
        Some(n) if word != "v" => (n + 2).to_string(),
        _ => word.to_string(),
    }
}

/// A download's name and a folder's name are the same game's: equal, or one starts with the
/// other and what's left is a version or a platform ("Shoot'n'Slaughter 0.0.0.4",
/// "BrickMan32-Bit", "Potato Dungeon 64 bit").
pub fn same_name(download: &str, folder: &str) -> bool {
    let (d, f) = (plain(download), plain(folder));
    // Names that say what a file is, not which game.
    let generic = |n: &str| ["game", "games", "setup", "install", "installer", "windows", "linux", "build", "release", "demo", "download"].contains(&n);
    if d.is_empty() || generic(&d) || generic(&f) {
        return false;
    }
    // The same name, however short ("ᗢ").
    if d == f {
        return true;
    }
    if d.chars().count() < 4 || f.chars().count() < 4 {
        return false;
    }
    let (long, short) = if d.len() > f.len() { (&d, &f) } else { (&f, &d) };
    let Some(rest) = long.strip_prefix(short.as_str()) else { return false };
    if short.chars().count() < 5 {
        return false;
    }
    // What a download's name adds: a version, a platform, a build ("Potato Dungeon 64 bit",
    // MyAbandonware's "(DOS)").
    const TAGS: &[&str] = &["version", "windows", "release", "build", "demo", "win32", "win64", "linux", "32bit", "64bit", "beta", "alpha", "final", "ver", "win", "x64", "x86", "bit", "dos", "pc", "v"];
    if TAGS.iter().chain(&[""]).any(|w| rest.strip_prefix(w).is_some_and(|r| r.chars().all(|c| c.is_ascii_digit() || "bit".contains(c)))) {
        return true;
    }
    // Or a version and then anything ("Zombielicious - Beta v.1.0 (x64) (by its maker)").
    let mut r: &str = rest;
    let mut tagged = false;
    while let Some(next) = TAGS.iter().find_map(|w| r.strip_prefix(w)) {
        r = next;
        tagged = true;
    }
    tagged && r.starts_with(|c: char| c.is_ascii_digit())
}


/// Tidies entries (paths written one way, prefixes told apart from game folders) and merges
/// those naming the same game.
pub fn merge(mut entries: Vec<Entry>, too_wide: &[PathBuf]) -> Vec<Game> {
    entries.retain(|e| !not_a_game(&e.name) && !tool_shortcut(e));
    for e in &mut entries {
        // A download's path the same way whoever names it (gamefix writes /var/home).
        for k in &mut e.keys {
            if let Key::Download(p) = k {
                *p = norm(p);
            }
        }
        e.folder = e.folder.as_deref().map(norm);
        e.program = e.program.as_deref().map(norm);
        e.prefix = e.prefix.as_deref().map(norm);
        // A shortcut starting a runner (/usr/bin/flatpak, umu-run) names no game's program.
        if e.program.as_ref().is_some_and(|p| ["/usr", "/bin", "/opt", "/app", "/etc"].iter().any(|s| p.starts_with(s))) {
            e.program = None;
        }
        // A launcher's "game folder" that is the prefix the game was installed into.
        if let Some(pfx) = e.folder.as_deref().and_then(prefix_in) {
            e.prefix = Some(norm(&pfx));
            e.folder = None;
        }
        if e.folder.is_none() {
            e.folder = e.program.as_deref().and_then(game_dir);
        }
        // A home folder, a drive or a folder of games isn't any one game's.
        if e.folder.as_ref().is_some_and(|f| too_wide.contains(f) || f.parent().is_none()) {
            e.folder = None;
        }
        if e.program.as_deref().is_some_and(store_app) {
            e.kind = Kind::StoreApp;
        }
    }

    // A download of a game that is installed belongs with it (the-mammoth's zip beside its
    // unpacked folder, "Shoot'n'Slaughter 0.0.0.4.rar" beside shootnslaughter): its name is the
    // game's or its folder's, give or take a version.
    // A folder's name counts for games named after their folder: a launcher's games have names,
    // and their folder may hold several (Black & White and Creature Isle share one).
    let names = |e: &Entry| -> Vec<String> {
        let folder = e.folder.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).filter(|_| matches!(e.source, Source::Folder | Source::Itch));
        std::iter::once(e.name.clone()).chain(folder).collect()
    };
    // Only copies still there: a shortcut left behind when the game was moved (gamefix's entry
    // for a folder since moved into Downloaded Games) would pull its dead start into the card.
    // After the tidying above, which drops runners (/usr/bin/flatpak) from programs.
    let there = |e: &Entry| [e.folder.as_deref(), e.program.as_deref()].into_iter().flatten().any(Path::exists);
    let installed: Vec<(usize, Vec<String>)> = entries.iter().enumerate().filter(|(_, e)| e.kind == Kind::Game && there(e)).map(|(i, e)| (i, names(e))).collect();
    let mut ties: Vec<(usize, usize)> = Vec::new();
    for (d, e) in entries.iter().enumerate().filter(|(_, e)| e.kind == Kind::Download) {
        // Its own file's name too: itch.io's page may name it otherwise ("Retro Bike Shooter
        // (Demo)" for UDKInstall-RetroBikePrk.exe).
        let own = e.program.as_deref().and_then(Path::file_stem).map(|s| crate::sources::downloads::title(Path::new(gamefix::scan::udk_title(&s.to_string_lossy()))));
        let download_names: Vec<&str> = std::iter::once(e.name.as_str()).chain(own.as_deref()).collect();
        for (g, game_names) in &installed {
            if game_names.iter().any(|n| download_names.iter().any(|d| same_name(d, n))) {
                ties.push((d, *g));
            }
        }
    }
    for (d, g) in ties {
        let key = Key::Name(format!("{d}"));
        entries[d].keys.push(key.clone());
        entries[g].keys.push(key);
    }

    // A folder found on a drive that holds the programs of games a launcher lists apart (two
    // programs of one source: Age of War's and Binding of Isaac's Ruffle entries, both in
    // Games/Flash, which the folder scan took for one game) is a folder of games: as an entry
    // it would tie them into one.
    let programs: Vec<(Source, PathBuf)> = entries.iter().filter(|e| !matches!(e.source, Source::Folder | Source::Itch | Source::Artwork)).filter_map(|e| Some((e.source, e.program.clone()?))).filter(|(_, p)| !store_app(p)).collect();
    let holds_several = |folder: &Path| programs.iter().any(|(s, p)| p.starts_with(folder) && programs.iter().any(|(s2, p2)| s2 == s && p2 != p && p2.starts_with(folder)));
    entries.retain(|e| !(e.source == Source::Folder && e.folder.as_deref().is_some_and(holds_several)));

    let n = entries.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for a in 0..n {
        for b in a + 1..n {
            if same_game(&entries[a], &entries[b]) {
                let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
                parent[ra] = rb;
            }
        }
    }
    let mut groups: Vec<Vec<Entry>> = Vec::new();
    let mut slot = vec![usize::MAX; n];
    for (i, e) in entries.into_iter().enumerate() {
        let r = root(&mut parent, i);
        if slot[r] == usize::MAX {
            slot[r] = groups.len();
            groups.push(Vec::new());
        }
        groups[slot[r]].push(e);
    }

    let mut games: Vec<Game> = groups
        .into_iter()
        .filter(|g| !g.iter().all(|e| e.annotation))
        .map(|mut entries| {
            entries.sort_by_key(|e| e.source);
            // A platform folder's name ("Windows": gamefix names a game after its program's
            // folder) gives way to any other.
            let named = entries.iter().find(|e| !e.annotation && e.kind != Kind::Download && !platform_folder(&e.name)).or_else(|| entries.iter().find(|e| !e.annotation && e.kind != Kind::Download)).or_else(|| entries.iter().find(|e| !e.annotation)).unwrap_or(&entries[0]);
            // A name taken from a folder or a prefix gives way to the itch.io page's title (the
            // page is about the download; the installed copy's folder is someone's choice).
            let named = match entries.iter().find(|e| e.source == Source::Itch) {
                Some(itch) if matches!(named.source, Source::Folder | Source::Prefix) => itch,
                _ => named,
            };
            // A folder's name that isn't a title ("simant-the-electronic-ant-colony", which
            // gamefix's entries carry too) gives way to its download's ("SimAnt The Electronic
            // Ant Colony (DOS)").
            let titled = |n: &str| n.contains(' ') || (n.chars().any(char::is_uppercase) && n.chars().any(char::is_lowercase));
            let named = match entries.iter().find(|e| e.kind == Kind::Download && e.source == Source::Folder && titled(&e.name)) {
                Some(d) if matches!(named.source, Source::Folder | Source::Prefix | Source::AppMenu | Source::SteamShortcut | Source::Gamefix | Source::Lobby) && !titled(&named.name) => d,
                _ => named,
            };
            let name = named.name.clone();
            let kind = if entries.iter().any(|e| e.kind == Kind::StoreApp) {
                Kind::StoreApp
            } else if entries.iter().all(|e| e.kind == Kind::WrongSystem) {
                Kind::WrongSystem
            } else if entries.iter().all(|e| matches!(e.kind, Kind::Download | Kind::WrongSystem)) {
                Kind::Download
            } else if entries.iter().all(|e| matches!(e.kind, Kind::Download | Kind::WrongSystem | Kind::Owned)) {
                // Owned, and maybe downloaded too (a GOG installer in Downloads): installing
                // the download needs no account.
                if entries.iter().any(|e| e.kind == Kind::Download) { Kind::Download } else { Kind::Owned }
            } else {
                Kind::Game
            };
            let paths: Vec<&PathBuf> = entries.iter().flat_map(|e| [e.folder.as_ref(), e.program.as_ref()]).flatten().collect();
            let missing = !paths.is_empty() && !paths.iter().any(|p| p.exists());
            Game { id: String::new(), name, kind, entries, missing, gone: false, added: 0, played: None, chosen_cover: None, launch_options: None, protection: Default::default(), hidden: false, favourite: false, frame_rate: false, proton: None, kept_cover: None, kept_icon: None, controller: None }
        })
        .collect();
    games.sort_by_key(|g| g.name.to_lowercase());
    games
}

fn same_game(a: &Entry, b: &Entry) -> bool {
    if a.keys.iter().any(|k| b.keys.contains(k)) {
        return true;
    }
    if a.program.is_some() && a.program == b.program {
        return true;
    }
    // One launcher listing two programs lists two games (Black & White and Creature Isle,
    // two scripts in one folder); two Steam apps are two games. A store's programs (the EA
    // app and its launcher) are one store.
    let stores = a.kind == Kind::StoreApp && b.kind == Kind::StoreApp;
    if a.source == b.source && a.program.is_some() && b.program.is_some() && !stores {
        return false;
    }
    let steam_app = |e: &Entry| e.keys.iter().find_map(|k| if let Key::SteamApp(id) = k { Some(*id) } else { None });
    if let (Some(x), Some(y)) = (steam_app(a), steam_app(b)) {
        if x != y {
            return false;
        }
    }
    // A store app's prefix holds the games installed through it: being in it says nothing,
    // except about the store's other programs.
    if (a.kind == Kind::StoreApp) != (b.kind == Kind::StoreApp) {
        return false;
    }
    let holds = |x: &Entry, y: &Entry| match (&x.folder, &y.folder, &y.program) {
        (Some(f), Some(g), _) if f == g => true,
        (Some(f), _, Some(p)) => p.starts_with(f),
        _ => false,
    };
    holds(a, b) || holds(b, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequel_numbers_count_either_way() {
        assert_eq!(plain("Minecraft Dungeons II"), plain("Minecraft Dungeons 2"));
        assert_eq!(plain("Contractor: The Clean Up Part II"), plain("Contractor: The Clean Up Part 2"));
        assert_ne!(plain("Contractor: The Clean Up Part II"), plain("Contractor: The Clean Up Part 3"));
        assert_eq!(plain("Mega Man X"), "megamanx");
        assert_eq!(plain("Game v 1.2"), "gamev12");
        assert_eq!(plain("I Am Bread"), "iambread");
        assert!(same_name("Minecraft Dungeons 2 v1.0.zip", "Minecraft Dungeons II"));
    }

    #[test]
    fn demos_by_name() {
        for n in ["Hell Pie Demo", "Farlanders Prologue", "Vertical Third Tech Demo", "Retro Bike Shooter (Demo)", "Some Game Playtest"] {
            assert!(named_like_demo(n), "{n}");
        }
        for n in ["Book of Demons", "Populous 2: Trials of the Olympian Gods", "SpellForce 2: Demons Of The Past", "Demolition Company"] {
            assert!(!named_like_demo(n), "{n}");
        }
    }

    #[test]
    fn an_unreal_build_by_its_folder_and_starter() {
        let dir = std::env::temp_dir().join(format!("lobby-ue-build-{}", std::process::id()));
        let w = dir.join("Game49-Win64/Windows");
        std::fs::create_dir_all(w.join("NewGame/Binaries/Win64")).unwrap();
        std::fs::write(w.join("NewGame.exe"), "").unwrap();
        std::fs::write(w.join("NewGame/Binaries/Win64/NewGame-Win64-Shipping.exe"), "").unwrap();
        let w = w.to_string_lossy().into_owned();
        let shipping = format!("{w}/NewGame/Binaries/Win64/NewGame-Win64-Shipping.exe");
        let lib = merge(vec![entry(Source::AppMenu, "Windows", Some(&w), Some(&shipping)), entry(Source::Folder, "Game49", Some(&w), Some(&format!("{w}/NewGame.exe")))], &[]);
        assert_eq!(lib.len(), 1);
        assert_eq!(lib[0].name, "Game49");
        assert_eq!(lib[0].program(), Some(Path::new(&shipping)));
        assert_eq!(lib[0].shown_program(), Some(PathBuf::from(format!("{w}/NewGame.exe"))));
        assert_eq!(above_platform(Path::new(&w)).as_deref(), Some("Game49"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn entry(source: Source, name: &str, folder: Option<&str>, program: Option<&str>) -> Entry {
        let mut e = Entry::new(source, name);
        e.folder = folder.map(PathBuf::from);
        e.program = program.map(PathBuf::from);
        e
    }

    fn names(games: &[Game]) -> Vec<(String, Vec<Source>)> {
        games.iter().map(|g| (g.name.clone(), g.sources())).collect()
    }

    #[test]
    fn a_launchers_game_and_its_folder_are_one_game() {
        let games = merge(
            vec![
                entry(Source::Gog, "Dishonored - Definitive Edition", Some("/g/Dishonored"), None),
                entry(Source::Folder, "Dishonored", Some("/g/Dishonored"), Some("/g/Dishonored/Binaries/Win32/Dishonored.exe")),
            ],
            &[],
        );
        assert_eq!(names(&games), [("Dishonored - Definitive Edition".into(), vec![Source::Gog, Source::Folder])]);
    }

    #[test]
    fn games_a_runner_opens_from_one_folder_stay_apart() {
        let dir = std::env::temp_dir().join(format!("lobby-flash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("age_of_war.swf"), dir.join("the_binding_of_isaac_demo.swf"));
        std::fs::write(&a, b"FWS").unwrap();
        std::fs::write(&b, b"FWS").unwrap();
        let mut e1 = entry(Source::AppMenu, "Age of War", None, Some(a.to_str().unwrap()));
        e1.keys.push(Key::Desktop("/a/age-of-war-ruffle.desktop".into()));
        let mut e2 = entry(Source::AppMenu, "The Binding of Isaac (Demo)", None, Some(b.to_str().unwrap()));
        e2.keys.push(Key::Desktop("/a/binding-of-isaac-ruffle.desktop".into()));
        // The folder scan's entry for the folder they're both in.
        let folder = entry(Source::Folder, "Flash", Some(dir.to_str().unwrap()), Some(a.to_str().unwrap()));
        let games = merge(vec![e1, e2, folder], &[]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(names(&games), [("Age of War".into(), vec![Source::AppMenu]), ("The Binding of Isaac (Demo)".into(), vec![Source::AppMenu])]);
    }

    #[test]
    fn two_programs_from_one_launcher_are_two_games() {
        let games = merge(
            vec![
                entry(Source::AppMenu, "Black & White", Some("/g/bw"), Some("/g/bw/play.sh")),
                entry(Source::AppMenu, "Black & White: Creature Isle", Some("/g/bw"), Some("/g/bw/play-creature-isle.sh")),
            ],
            &[],
        );
        assert_eq!(games.len(), 2);
    }

    #[test]
    fn keys_tie_launchers_together() {
        let mut lutris = entry(Source::Lutris, "Infested Planet", None, Some("/p/drive_c/Games/IP/InfestedPlanet.exe"));
        lutris.keys.push(Key::Lutris(2));
        let mut steam = entry(Source::SteamShortcut, "Infested Planet", None, None);
        steam.keys.push(Key::Lutris(2));
        let mut gamefix = entry(Source::Gamefix, "infested-planet", None, None);
        gamefix.annotation = true;
        let games = merge(vec![lutris, steam, gamefix], &[]);
        // gamefix's record matches nothing here: dropped, not listed as a game.
        assert_eq!(names(&games), [("Infested Planet".into(), vec![Source::Lutris, Source::SteamShortcut])]);
    }

    #[test]
    fn a_store_apps_prefix_says_nothing_about_its_games() {
        let games = merge(
            vec![
                entry(Source::Prefix, "EA app", None, Some("/p/drive_c/Program Files/EA/EADesktop.exe")),
                entry(Source::Prefix, "EA launcher", None, Some("/p/drive_c/Program Files/EA/EALauncher.exe")),
                entry(Source::Folder, "A game", Some("/p/drive_c/Program Files"), Some("/p/drive_c/Program Files/Game/game.exe")),
            ],
            &[],
        );
        assert_eq!(games.len(), 2);
        assert!(games.iter().any(|g| g.kind == Kind::StoreApp && g.entries.len() == 2));
    }

    #[test]
    fn a_download_belongs_with_its_installed_game() {
        let dir = std::env::temp_dir().join(format!("lobby-tie-{}", std::process::id()));
        let g = dir.join("the-mammoth");
        std::fs::create_dir_all(&g).unwrap();
        std::fs::write(g.join("TheMammoth.exe"), "").unwrap();
        let (g, exe) = (g.to_string_lossy().into_owned(), g.join("TheMammoth.exe").to_string_lossy().into_owned());
        let mut zip = entry(Source::Folder, "the-mammoth", Some("/w/dl/the-mammoth"), Some("/w/dl/the-mammoth/mammoth.zip"));
        zip.kind = Kind::Download;
        // A shortcut left where the game was before it moved: not tied, so not in its card.
        let mut moved = entry(Source::AppMenu, "the-mammoth", Some("/gone/the-mammoth"), Some("/usr/bin/flatpak"));
        moved.keys.push(Key::Desktop("/a/gamefix-the-mammoth.desktop".into()));
        let games = merge(vec![zip, entry(Source::Folder, "The Mammoth", Some(&g), Some(&exe)), moved], &[]);
        assert_eq!(games.len(), 2);
        let game = games.iter().find(|x| x.kind == Kind::Game && x.entries.len() == 2).unwrap();
        assert_eq!(game.program().map(norm), Some(norm(Path::new(&exe))));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_of_games_is_no_ones_folder() {
        let games = merge(
            vec![
                entry(Source::Steam, "A", Some("/home/u"), None),
                entry(Source::SteamShortcut, "B", None, Some("/home/u/b.exe")),
            ],
            &[PathBuf::from("/home/u")],
        );
        assert_eq!(games.len(), 2);
    }

    #[test]
    fn same_names() {
        assert!(same_name("Shoot'n'Slaughter 0.0.0.4", "shootnslaughter"));
        assert!(same_name("BoxingPunGame", "boxingpungame"));
        assert!(same_name("Potato Dungeon 64 bit", "potatodungeon"));
        assert!(same_name("PB_ver.1.03", "pb_ver.1.03"));
        assert!(!same_name("Dungeon", "Dungeon Colony"));
        assert!(!same_name("game", "game"));
        assert!(same_name("ᗢ", "ᗢ"));
        assert!(same_name("SimAnt The Electronic Ant Colony (DOS)", "simant-the-electronic-ant-colony"));
        assert!(!same_name("SimAnt The Electronic Ant Colony (Amiga)", "simant-the-electronic-ant-colony"));
        assert!(same_name("Zombielicious Beta v.1.0 (x64) (by Johnatan Dellazzari)", "zombielicious"));
        assert!(!same_name("Portal", "Portal 2 Something"));
        assert!(!same_name("Dungeon", "Dungeon Colony"));
    }

    #[test]
    fn build_folders_are_skipped_for_the_games_folder() {
        assert_eq!(game_dir(Path::new("/g/MD2/Dungeons/Binaries/WinGDK/x.exe")), Some(PathBuf::from("/g/MD2/Dungeons")));
    }
}
