//! The places games are found: launchers' own lists, app-menu entries, folders of games and
//! Wine prefixes. Each source reads what's there and never changes anything.

pub mod apps;
pub(crate) mod downloads;
pub mod faugus;
pub mod flash;
pub mod folders;
mod gamefix;
pub mod heroic;
mod itch;
pub mod lutris;
pub(crate) mod menu;
mod prefixes;
pub mod steam;
pub mod steam_owned;
mod stores;

use crate::library::{self, Entry};

pub use faugus::plain_settings as faugus_plain_settings;
pub use menu::flatpak_app;
pub use prefixes::usual as usual_prefixes;
use std::path::{Path, PathBuf};

pub struct Home {
    pub home: PathBuf,
    pub user: String,
}

impl Home {
    pub fn find() -> Option<Home> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let user = std::env::var("USER").ok().or_else(|| home.file_name().map(|n| n.to_string_lossy().into_owned()))?;
        Some(Home { home, user })
    }

    pub fn join(&self, rel: &str) -> PathBuf {
        self.home.join(rel)
    }

    /// A flatpak's data or config folder, or the same for the program installed normally:
    /// `flatpak("com.heroicgameslauncher.hgl", "config/heroic", ".config/heroic")`.
    pub fn app_dirs(&self, flatpak: &str, in_flatpak: &str, native: &str) -> Vec<PathBuf> {
        [self.home.join(".var/app").join(flatpak).join(in_flatpak), self.home.join(native)].into_iter().filter(|p| p.exists()).collect()
    }
}

pub struct Found {
    pub entries: Vec<Entry>,
    /// Folders that hold many games (a games drive, ~/Games): never one game's folder.
    pub roots: Vec<PathBuf>,
}

pub fn scan(home: &Home) -> Found {
    let mut entries = Vec::new();
    entries.extend(crate::log::timed("scan: Steam games", || steam::apps(home)));
    entries.extend(crate::log::timed("scan: Steam libraries Steam doesn't list", || steam::stray_apps(home)));
    entries.extend(crate::log::timed("scan: Steam shortcuts", || steam::shortcuts(home)));
    entries.extend(crate::log::timed("scan: Steam account's games", || steam_owned::games(home)));
    entries.extend(crate::log::timed("scan: lobby's store games", || stores::games()));
    entries.extend(crate::log::timed("scan: Heroic", || heroic::games(home)));
    entries.extend(crate::log::timed("scan: Lutris", || lutris::games(home)));
    entries.extend(crate::log::timed("scan: Faugus", || faugus::games(home)));
    entries.extend(crate::log::timed("scan: gamefix records", || gamefix::records(home)));
    entries.extend(crate::log::timed("scan: app menu", || menu::entries(home)));
    entries.extend(apps::offers());
    entries.extend(crate::log::timed("scan: games Lobby took over", crate::taken::entries));
    // A game imported from Heroic, Lutris or Faugus is Lobby's from then on: nothing of the
    // launcher's (its prefix, cover, play time) is used again, only Lobby's record of it.
    let imported: Vec<crate::library::Key> = crate::taken::load().into_iter().flat_map(|t| std::iter::once(t.key).chain(t.keys)).chain(entries.iter().filter(|e| matches!(e.source, crate::library::Source::Epic | crate::library::Source::Gog) && e.kind != crate::library::Kind::Owned).flat_map(|e| e.keys.clone())).collect();
    entries.retain(|e| !matches!(e.source, crate::library::Source::Heroic | crate::library::Source::Lutris | crate::library::Source::Faugus) || !e.keys.iter().any(|k| imported.contains(k)));

    let roots = folders::roots(home);
    let places = crate::places::Places::load();
    let strict = folders::strict_roots(home);
    let (mut found, folder_prefixes, collections) = crate::log::timed("scan: folders", || folders::scan(&roots, &strict, &places.games, &entries));
    // Games added by their program: the program picked starts the game, so the folder scan's
    // own look at its folder goes.
    let added: Vec<library::Entry> = places.programs.iter().filter_map(|p| folders::added(p, &roots)).collect();
    found.retain(|e| !added.iter().any(|a| a.folder.is_some() && a.folder.as_deref().map(library::norm) == e.folder.as_deref().map(library::norm)));
    entries.extend(found);
    entries.extend(added);
    // Names and covers for what came from itch.io.
    let itch = crate::log::timed("scan: itch.io", || itch::entries(home, &entries));
    entries.extend(itch);

    flash::add(&mut entries);

    // Every prefix any source mentions, the usual places prefixes are kept, and the ones the
    // folder scan came across.
    let mut pfxs: Vec<PathBuf> = entries.iter().filter_map(|e| e.prefix.clone()).collect();
    pfxs.extend(entries.iter().filter_map(|e| e.folder.as_deref().and_then(library::prefix_in)));
    pfxs.extend(folder_prefixes);
    pfxs.extend(prefixes::usual(home));
    entries.extend(crate::log::timed("scan: Wine prefixes", || prefixes::scan(pfxs)));

    // When each came here, where the launcher doesn't say: its folder's (a download's file's)
    // creation time.
    crate::log::timed("scan: creation times", || {
        for e in entries.iter_mut().filter(|e| e.since.is_none()) {
            let path = if e.kind == library::Kind::Download { e.program.as_deref().or(e.folder.as_deref()) } else { e.folder.as_deref().or(e.program.as_deref()) };
            e.since = path.and_then(created);
        }
    });

    let mut wide = roots.clone();
    wide.extend(collections);
    wide.push(home.home.clone());
    for d in ["Downloads", "Desktop", "Documents", "Games"] {
        wide.push(home.join(d));
    }
    Found { entries, roots: wide.iter().map(|p| library::norm(p)).collect() }
}

/// When a file or folder was made (Unix time): the kernel's birth time, else, on a Windows
/// drive through ntfs-3g (which doesn't give one), NTFS's own creation time.
pub fn created(path: &Path) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    if let Some(t) = meta.created().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) {
        return Some(t.as_secs()).filter(|&t| t > 0);
    }
    // ntfs-3g: 100 ns ticks since 1601, big-endian.
    let name = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str())).ok()?;
    let mut buf = [0u8; 8];
    let n = unsafe { libc::getxattr(name.as_ptr(), c"system.ntfs_crtime_be".as_ptr(), buf.as_mut_ptr().cast(), buf.len()) };
    if n != 8 {
        return None;
    }
    (u64::from_be_bytes(buf) / 10_000_000).checked_sub(11_644_473_600).filter(|&t| t > 0)
}

/// Reads a JSON file, or nothing.
fn json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn str_of<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str().filter(|s| !s.is_empty())
}
