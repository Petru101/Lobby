//! Downloads whose game is installed: the archive, installer, disc image or repack folder a
//! game came from, still on the drive. Lobby offers to delete them (a game's page, the clean-up
//! list on the Downloads page, after Install; `lobby leftovers`). A download not installed yet can
//! be deleted from its own page (`of`). Where to get one again: an
//! itch.io game's page, or MyAbandonware by its files' naming (`Black-White_Win_EN_ISO.zip`);
//! anything else Lobby can't say, and those start unticked.
//!
//! Deleted to the Trash where the drive has one (GIO's access::can-trash: not on a drive
//! mounted at boot, like an NTFS Downloads drive in fstab), else for good: the window says
//! which before asking.

use crate::library::{self, Entry, Game, Key, Kind, Source};
use gtk::gio;
use gtk::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Again {
    /// The game's itch.io page.
    Itch(String),
    /// A search for it on MyAbandonware.
    MyAbandonware(String),
    Unknown,
}

impl Again {
    pub fn describe(&self) -> &'static str {
        match self {
            Again::Itch(_) => "on itch.io",
            Again::MyAbandonware(_) => "on MyAbandonware",
            Again::Unknown => "where it's from: unknown",
        }
    }

    pub fn url(&self) -> Option<&str> {
        match self {
            Again::Itch(u) | Again::MyAbandonware(u) => Some(u),
            Again::Unknown => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Leftover {
    pub id: String,
    pub name: String,
    /// The file, or the download's own folder.
    pub path: PathBuf,
    /// The rest of a download in several files (`volumes`), deleted with it.
    pub parts: Vec<PathBuf>,
    /// Its game is installed and stays.
    pub installed: bool,
    pub bytes: u64,
    pub again: Again,
    /// Its drive has a Trash: else deleting is for good.
    pub trash: bool,
}

/// A MyAbandonware download (by its naming, `downloads::myabandonware`): the search for its
/// title there.
pub fn myabandonware(name: &str) -> Option<String> {
    let (title, _) = crate::sources::downloads::myabandonware(name)?;
    Some(format!("https://www.myabandonware.com/search/q/{}", title.split_whitespace().collect::<Vec<_>>().join("+")))
}

/// The folders Lobby looks in, and the home folder.
fn places() -> (Vec<PathBuf>, Option<PathBuf>) {
    let home = crate::sources::Home::find();
    let roots = home.as_ref().map(|h| crate::sources::folders::roots(h).iter().map(|r| library::norm(r)).collect()).unwrap_or_default();
    (roots, home.map(|h| library::norm(&h.home)))
}

/// Everything installed (any game's), which a download must neither be in nor hold. Only files
/// still on the drive: a game whose files are gone (Carnival Zero here) has its download as the
/// only copy. `not`: the kinds of entries that aren't.
fn installed(games: &[Game], not: &[Kind]) -> Vec<(String, PathBuf)> {
    games
        .iter()
        .filter(|g| !g.gone && !g.missing)
        .flat_map(|g| g.entries.iter().filter(|e| !not.contains(&e.kind)).flat_map(move |e| [e.program.as_deref(), e.folder.as_deref()].into_iter().flatten().filter(|p| p.exists()).map(move |p| (g.id.clone(), library::norm(p)))))
        .collect()
}

/// The downloads of a game that isn't installed (or is for another system), as its page offers
/// to delete them. Left out: one in or holding an installed game, a folder of many things, a
/// folder holding another game's download too.
pub fn of(game: &Game, games: &[Game]) -> Vec<Leftover> {
    if !matches!(game.kind, Kind::Download | Kind::WrongSystem) || game.gone {
        return Vec::new();
    }
    let (roots, home) = places();
    // Not the entries that only say something about the download (its cover's names its folder).
    let real: Vec<Game> = games.iter().cloned().map(|mut g| { g.entries.retain(|e| !e.annotation && e.source != Source::Artwork); g }).collect();
    let installed = installed(&real, &[Kind::Download, Kind::WrongSystem, Kind::Owned]);
    let others: Vec<PathBuf> = games.iter().filter(|g| g.id != game.id && !g.gone).flat_map(|g| g.entries.iter().flat_map(|e| [e.program.as_deref(), e.folder.as_deref()])).flatten().map(library::norm).collect();
    let mut out: Vec<Leftover> = Vec::new();
    for e in game.entries.iter().filter(|e| matches!(e.kind, Kind::Download | Kind::WrongSystem)) {
        let Some(mut l) = leftover(game, e, &installed, &roots, home.as_deref()) else { continue };
        if out.iter().any(|o| o.path == l.path || o.parts.contains(&l.path)) || (l.path.is_dir() && others.iter().any(|p| p.starts_with(&l.path))) {
            continue;
        }
        l.installed = false;
        if l.path.is_file() {
            l.parts = volumes(&l.path);
            l.bytes += l.parts.iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum::<u64>();
        }
        out.push(l);
    }
    out
}

/// The other files of a download that came in several, beside its first: `X.part2.rar` of
/// `X.part1.rar`, `X.r00` of `X.rar`, `X.z01` of `X.zip`, `X.7z.002` of `X.7z.001`, and an
/// installer's `setup_x-1.bin` of `setup_x.exe`.
fn volumes(first: &Path) -> Vec<PathBuf> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let of = name(first);
    let Some((stem, ext)) = of.rsplit_once('.') else { return Vec::new() };
    // `X.part` of X.part1.rar.
    let rar_set = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let rar_set = (ext == "rar" && rar_set.ends_with(".part") && rar_set != stem).then_some(rar_set);
    let mine = |n: &str| match ext {
        "rar" if rar_set.is_some() => rar_set.and_then(|s| n.strip_prefix(s)).and_then(|r| r.strip_suffix(".rar")).is_some_and(digits),
        "rar" => n.strip_prefix(stem).and_then(|r| r.strip_prefix(".r")).is_some_and(digits),
        "zip" => n.strip_prefix(stem).and_then(|r| r.strip_prefix(".z")).is_some_and(digits),
        "exe" => n.strip_prefix(stem).and_then(|r| r.strip_prefix('-')).and_then(|r| r.strip_suffix(".bin")).is_some_and(|r| digits(r.trim_end_matches(|c: char| c.is_ascii_lowercase()))),
        e if e.len() == 3 && digits(e) => n.strip_prefix(stem).and_then(|r| r.strip_prefix('.')).is_some_and(|r| r.len() == 3 && digits(r)),
        _ => false,
    };
    let mut out: Vec<PathBuf> = first.parent().and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p != first && p.is_file() && mine(&name(p))).collect();
    out.sort();
    out
}

/// Every download in the library whose game is installed, safe to delete: not the installed
/// game's files, not holding them or another game's, not a folder of many things.
pub fn find(games: &[Game]) -> Vec<Leftover> {
    let (roots, home) = places();
    let installed = installed(games, &[Kind::Download, Kind::Owned]);
    let mut out: Vec<Leftover> = Vec::new();
    for g in games.iter().filter(|g| g.kind == Kind::Game && !g.gone) {
        if !installed.iter().any(|(id, _)| *id == g.id) {
            continue;
        }
        for e in g.entries.iter().filter(|e| e.kind == Kind::Download) {
            if let Some(l) = leftover(g, e, &installed, &roots, home.as_deref()).filter(|l| out.iter().all(|o| o.path != l.path)) {
                out.push(l);
            }
        }
    }
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    out
}

/// One download as something to delete: its file, or its folder. None when it's gone, or can't
/// go without taking something else.
fn leftover(g: &Game, e: &Entry, installed: &[(String, PathBuf)], roots: &[PathBuf], home: Option<&Path>) -> Option<Leftover> {
    let program = e.program.as_deref().map(library::norm)?;
    let path = match e.folder.as_deref().map(library::norm) {
        // A folder download: that folder, and the folders above holding only it (an
        // archive's folder around the installer's).
        Some(folder) if program.starts_with(&folder) => {
            let mut at = folder;
            while let Some(up) = at.parent().map(Path::to_path_buf) {
                let alone = fs::read_dir(&up).map(|d| d.flatten().count() == 1).unwrap_or(false);
                if !alone || wide(&up, roots, home) {
                    break;
                }
                at = up;
            }
            at
        }
        _ => program,
    };
    if !path.exists() || (path.is_dir() && wide(&path, roots, home)) {
        return None;
    }
    // Never anything installed: in it (Lisparuga's source tarball is in the game's own
    // folder), or holding it.
    if installed.iter().any(|(_, p)| p.starts_with(&path) || path.starts_with(p)) {
        return None;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let page = g.entries.iter().flat_map(|e| &e.keys).find_map(|k| if let Key::Itch(p) = k { Some(p.clone()) } else { None });
    let again = match (page, myabandonware(&name)) {
        (Some(p), _) => Again::Itch(p),
        (None, Some(search)) => Again::MyAbandonware(search),
        (None, None) => Again::Unknown,
    };
    let bytes = if path.is_dir() { crate::sizes::walk(&path) } else { fs::metadata(&path).map(|m| m.len()).unwrap_or(0) };
    Some(Leftover { id: g.id.clone(), name: g.name.clone(), trash: can_trash(&path), path, parts: Vec::new(), installed: true, bytes, again })
}

/// A folder of many things, never one download's: the home folder or above, a drive's top, a
/// folder Lobby looks in, one named like downloads or games.
fn wide(dir: &Path, roots: &[PathBuf], home: Option<&Path>) -> bool {
    let named = dir.file_name().is_some_and(|n| crate::places::games_or_downloads(&n.to_string_lossy()));
    let dev = |p: &Path| fs::metadata(p).map(|m| std::os::unix::fs::MetadataExt::dev(&m)).ok();
    let drive_top = dir.parent().is_none_or(|up| dev(up) != dev(dir));
    named || drive_top || roots.iter().any(|r| r == dir) || home.is_some_and(|h| h.starts_with(dir))
}

fn can_trash(path: &Path) -> bool {
    gio::File::for_path(path).query_info("access::can-trash", gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, gio::Cancellable::NONE).is_ok_and(|i| i.boolean("access::can-trash"))
}

/// Deletes one, only if it's still one of the library's leftovers (checked again now): to the
/// Trash when its drive has one, else for good. Returns whether it went to the Trash.
pub fn delete(path: &Path, games: &[Game]) -> Result<bool, String> {
    let Some(l) = find(games).into_iter().find(|l| l.path == path) else {
        return Err(format!("{} isn't a download of an installed game any more.", path.display()));
    };
    remove(&l, l.trash)
}

/// Deletes one `find` or `of` just found, its first file last: while a part is left, Lobby still
/// shows it. Returns whether it went to the Trash.
pub fn remove(l: &Leftover, to_trash: bool) -> Result<bool, String> {
    for path in l.parts.iter().chain([&l.path]) {
        if to_trash {
            gio::File::for_path(path).trash(gio::Cancellable::NONE).map_err(|e| format!("{}: {e}", path.display()))?;
            crate::log::line(&format!("leftovers: to the Trash: {}", path.display()));
            continue;
        }
        let gone = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
        gone.map_err(|e| format!("{}: {e}", path.display()))?;
        crate::log::line(&format!("leftovers: deleted {}", path.display()));
    }
    Ok(to_trash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn myabandonware_names() {
        assert_eq!(myabandonware("Black-White_Win_EN_ISO-Version.zip").as_deref(), Some("https://www.myabandonware.com/search/q/Black+White"));
        assert_eq!(myabandonware("Pac-Man_PC-88_EN.zip").as_deref(), Some("https://www.myabandonware.com/search/q/Pac+Man"));
        assert!(myabandonware("Harry-Potter-and-the-Sorcerer-s-Stone_Win_EN-ES_installer").is_some());
        assert_eq!(myabandonware("NecroLore_Apeirophobia.zip"), None);
        assert_eq!(myabandonware("Project_P.I.T.T_DEMO_v0.2.8.1_linux.zip"), None);
        assert_eq!(myabandonware("mobility-windows.zip"), None);
    }

    fn game(id: &str, entries: Vec<Entry>) -> Game {
        Game { id: id.into(), name: id.into(), kind: Kind::Game, entries, missing: false, gone: false, added: 0, played: None, chosen_cover: None, launch_options: None, protection: Default::default(), hidden: false, favourite: false, frame_rate: false, proton: None, kept_cover: None, kept_icon: None, controller: None }
    }

    #[test]
    fn what_can_go() {
        let dir = std::env::temp_dir().join(format!("lobby-leftovers-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // A loose zip, a repack folder holding only its setup, the installed games, and a
        // tarball inside a game's own folder.
        let drop = dir.join("drop");
        fs::create_dir_all(drop.join("Repack [X]")).unwrap();
        fs::write(drop.join("Black-White_Win_EN_ISO.zip"), b"zip").unwrap();
        fs::write(drop.join("Repack [X]/setup.exe"), b"setup").unwrap();
        fs::create_dir_all(dir.join("installed/bw")).unwrap();
        fs::write(dir.join("installed/bw/bw.exe"), b"x").unwrap();
        fs::create_dir_all(dir.join("installed/repack")).unwrap();
        fs::write(dir.join("installed/repack/game.exe"), b"x").unwrap();
        fs::create_dir_all(dir.join("installed/own/source")).unwrap();
        fs::write(dir.join("installed/own/play.sh"), b"x").unwrap();
        fs::write(dir.join("installed/own/source/own.tar.gz"), b"x").unwrap();
        let entry = |kind: Kind, folder: Option<PathBuf>, program: PathBuf| {
            let mut e = Entry::new(Source::Folder, "x");
            e.kind = kind;
            e.folder = folder;
            e.program = Some(program);
            e
        };
        let games = vec![
            game("bw", vec![entry(Kind::Game, Some(dir.join("installed/bw")), dir.join("installed/bw/bw.exe")), entry(Kind::Download, None, drop.join("Black-White_Win_EN_ISO.zip"))]),
            game("repack", vec![entry(Kind::Game, Some(dir.join("installed/repack")), dir.join("installed/repack/game.exe")), entry(Kind::Download, Some(drop.join("Repack [X]")), drop.join("Repack [X]/setup.exe"))]),
            game("own", vec![entry(Kind::Game, Some(dir.join("installed/own")), dir.join("installed/own/play.sh")), entry(Kind::Download, Some(dir.join("installed/own")), dir.join("installed/own/source/own.tar.gz"))]),
            // Not installed: its download stays.
            game("later", vec![entry(Kind::Download, None, drop.join("Black-White_Win_EN_ISO.zip"))]),
        ];
        let found = find(&games);
        let paths: Vec<&Path> = found.iter().map(|l| l.path.as_path()).collect();
        assert_eq!(found.len(), 2, "{paths:?}");
        let bw = found.iter().find(|l| l.id == "bw").unwrap();
        assert_eq!(bw.path, library::norm(&drop.join("Black-White_Win_EN_ISO.zip")));
        assert!(matches!(bw.again, Again::MyAbandonware(_)));
        let repack = found.iter().find(|l| l.id == "repack").unwrap();
        assert_eq!(repack.path, library::norm(&drop.join("Repack [X]")));
        assert_eq!(repack.again, Again::Unknown);
        // Deleting: the folder goes (for good here: a test mustn't fill the user's Trash);
        // something that isn't a leftover is refused.
        remove(repack, false).unwrap();
        assert!(!drop.join("Repack [X]").exists());
        assert!(delete(&dir.join("installed/own/source/own.tar.gz"), &games).is_err());
        assert!(dir.join("installed/own/source/own.tar.gz").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn downloads_not_installed() {
        let dir = std::env::temp_dir().join(format!("lobby-not-installed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let drop = dir.join("drop");
        for f in ["B.part1.rar", "B.part2.rar", "B2.part1.rar", "setup_x.exe", "setup_x-1.bin", "setup_x-2a.bin", "setup_xy-1.bin", "One.zip", "One.txt", "Repack/setup.exe", "Repack/fg-01.bin", "Two/setup.exe", "Two/other.zip", "Has/setup.exe", "Has/game/game.exe"] {
            fs::create_dir_all(drop.join(f).parent().unwrap()).unwrap();
            fs::write(drop.join(f), b"12345").unwrap();
        }
        let entry = |kind, folder: Option<&str>, program: &str| Entry { kind, folder: folder.map(|f| drop.join(f)), program: Some(drop.join(program)), ..Entry::new(Source::Folder, "x") };
        let not = |id: &str, kind, entries| Game { kind, ..game(id, entries) };
        let games = [
            // Seen twice (itch.io's entry and the folder's), in two files.
            not("rar", Kind::Download, vec![entry(Kind::Download, None, "B.part1.rar"), entry(Kind::Download, None, "B.part1.rar")]),
            not("gog", Kind::Download, vec![entry(Kind::Download, None, "setup_x.exe")]),
            not("mac", Kind::WrongSystem, vec![entry(Kind::WrongSystem, None, "One.zip")]),
            // With its cover's entry, which isn't an installed game.
            not("repack", Kind::Download, vec![entry(Kind::Download, Some("Repack"), "Repack/setup.exe"), Entry { source: Source::Artwork, ..entry(Kind::Game, Some("Repack"), "Repack/setup.exe") }]),
            // Another game's download, or an installed game, in the same folder.
            not("two", Kind::Download, vec![entry(Kind::Download, Some("Two"), "Two/setup.exe")]),
            not("other", Kind::Download, vec![entry(Kind::Download, None, "Two/other.zip")]),
            not("has", Kind::Download, vec![entry(Kind::Download, Some("Has"), "Has/setup.exe")]),
            game("in", vec![entry(Kind::Game, Some("Has/game"), "Has/game/game.exe")]),
        ];
        let files = |id: &str| {
            let found = of(games.iter().find(|g| g.id == id).unwrap(), &games);
            assert!(found.iter().all(|l| !l.installed));
            found.iter().flat_map(|l| std::iter::once(&l.path).chain(&l.parts)).map(|p| p.strip_prefix(library::norm(&drop)).unwrap().display().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(files("rar"), ["B.part1.rar", "B.part2.rar"]);
        assert_eq!(files("gog"), ["setup_x.exe", "setup_x-1.bin", "setup_x-2a.bin"]);
        assert_eq!(files("mac"), ["One.zip"]);
        assert_eq!(files("repack"), ["Repack"]);
        assert_eq!(files("other"), ["Two/other.zip"]);
        for id in ["two", "has", "in"] {
            assert!(files(id).is_empty(), "{id}");
        }
        let gog = &of(&games[1], &games)[0];
        assert_eq!(gog.bytes, 15);
        remove(gog, false).unwrap();
        assert!(["setup_x.exe", "setup_x-1.bin", "setup_x-2a.bin"].iter().all(|f| !drop.join(f).exists()) && drop.join("setup_xy-1.bin").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
