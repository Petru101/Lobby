//! The Protons in Steam's compatibilitytools.d (GE-Proton, UMU-Proton ...): which games use each,
//! a newer GE-Proton from GitHub, and removing one nothing uses. Steam updates its own Protons
//! (Experimental, 9.0 ...) itself, so those aren't here.
//!
//! A new GE-Proton is for games set up from then on. A game keeps the one its Windows setup was
//! made with (`launch::umu_command`, gamefix's `Steam::ge_for`): another changes the setup.

use crate::launch;
use crate::library::{Game, Kind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone)]
pub struct Installed {
    /// As Steam shows it, without "-x86_64".
    pub name: String,
    pub dir: PathBuf,
    /// The games that use it, and whatever else names it ("Lutris's settings").
    pub users: Vec<String>,
    /// The newest GE-Proton here: what games set up from now on get.
    pub for_new: bool,
}

impl Installed {
    /// Why it can't be removed, if it can't.
    pub fn kept(&self) -> Option<String> {
        if self.for_new {
            return Some("New games use it.".into());
        }
        (!self.users.is_empty()).then(|| format!("Used by {}.", named(&self.users)))
    }
}

/// "A", "A and B", "A, B and 3 more".
fn named(users: &[String]) -> String {
    match users {
        [] => "nothing".into(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

/// Whether the text names this Proton: GE-Proton11-1 isn't in "GE-Proton11-11".
fn names(text: &str, proton: &str) -> bool {
    text.match_indices(proton).any(|(at, _)| !text[at + proton.len()..].starts_with(|c: char| c.is_ascii_digit()))
}

/// The files that name a Proton for a game or a launcher, with what to call each: a game there
/// that Lobby's library doesn't show still needs its Proton.
fn records(home: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut folder = |what: &str, dir: PathBuf, ext: &[&str]| {
        for path in fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.extension().is_some_and(|e| ext.iter().any(|x| e == *x)) {
                out.push((what.to_string(), path));
            }
        }
    };
    for d in [".local/share/applications", "Desktop"] {
        folder("a shortcut", home.join(d), &["desktop"]);
    }
    for d in [".local/share/lutris", ".config/lutris", ".var/app/net.lutris.Lutris/data/lutris", ".var/app/net.lutris.Lutris/config/lutris"] {
        folder("Lutris", home.join(d).join("games"), &["yml"]);
        folder("Lutris", home.join(d).join("runners"), &["yml"]);
    }
    for d in [".config/heroic", ".var/app/com.heroicgameslauncher.hgl/config/heroic"] {
        folder("Heroic", home.join(d).join("GamesConfig"), &["json"]);
        folder("Heroic", home.join(d), &["json"]);
    }
    for d in [".config/faugus-launcher", ".var/app/io.github.Faugus.faugus-launcher/config/faugus-launcher"] {
        folder("Faugus", home.join(d), &["json", "ini"]);
    }
    for d in [".local/share/bottles/bottles", ".var/app/com.usebottles.bottles/data/bottles/bottles"] {
        for bottle in fs::read_dir(home.join(d)).into_iter().flatten().flatten() {
            folder("Bottles", bottle.path(), &["yml"]);
        }
    }
    out
}

/// Steam's settings naming a Proton: each game's pick (Compatibility), and launch options.
/// `name_of` is a game's name by Steam's number, None for a shortcut that's gone.
fn steam_users(root: &Path, internal: &str, spellings: &[String], name_of: &dyn Fn(u32) -> Option<String>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let text = fs::read_to_string(root.join("config/config.vdf")).unwrap_or_default();
    if let Ok(doc) = gamefix::vdf::parse(&text) {
        if let Some(gamefix::vdf::Node::Map(games)) = gamefix::vdf::get(&doc, &["InstallConfigStore", "Software", "Valve", "Steam", "CompatToolMapping"]) {
            for (id, pick) in games {
                let gamefix::vdf::Node::Map(pick) = pick else { continue };
                if !pick.iter().any(|(k, v)| k == "name" && matches!(v, gamefix::vdf::Node::Str(n) if n == internal)) {
                    continue;
                }
                match id.parse::<u32>() {
                    Ok(0) => drop(out.insert("Steam, for every game".to_string())),
                    Ok(id) => out.extend(name_of(id)),
                    Err(_) => {}
                }
            }
        }
    }
    for user in fs::read_dir(root.join("userdata")).into_iter().flatten().flatten() {
        for file in ["localconfig.vdf", "shortcuts.vdf"] {
            let bytes = fs::read(user.path().join("config").join(file)).unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes);
            if spellings.iter().any(|s| names(&text, &format!("compatibilitytools.d/{s}")) || names(&text, &format!("PROTONPATH={s}"))) {
                out.insert("a launch option in Steam".to_string());
            }
        }
    }
    out
}

/// The Proton a Wine setup was last run with, by the name it writes there ("GE-Proton11-11").
fn made_with(prefix: &Path) -> Vec<String> {
    let mut dirs = vec![prefix.to_path_buf()];
    if prefix.ends_with("pfx") {
        dirs.extend(prefix.parent().map(Path::to_path_buf));
    }
    dirs.iter().flat_map(|d| [d.join("version"), d.join("config_info")]).filter_map(|f| fs::read_to_string(f).ok()).collect()
}

/// The custom Protons installed, newest first, each with what uses it.
pub fn installed(games: &[Game]) -> Vec<Installed> {
    let Some(home) = crate::sources::Home::find() else { return Vec::new() };
    let mut dirs: Vec<PathBuf> = Vec::new();
    for dir in launch::compat_tool_dirs().iter().flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()) {
        // A link is someone's own arrangement (ProtonUp's "latest").
        if dir.is_symlink() || !dir.join("proton").is_file() {
            continue;
        }
        let real = fs::canonicalize(&dir).unwrap_or(dir);
        if !dirs.contains(&real) {
            dirs.push(real);
        }
    }
    if dirs.is_empty() {
        return Vec::new();
    }
    // What each game runs with: its command, its pick, and what its Windows setup was made with.
    let mut facts: Vec<(String, String)> = Vec::new();
    for g in games.iter().filter(|g| g.kind == Kind::Game && !g.gone) {
        let mut text = String::new();
        if let Some(p) = &g.proton {
            text += &format!("{}\n", p.display());
        }
        match launch::plan(g) {
            launch::Plan::Run { command, .. } => text += &command.join("\n"),
            _ => {}
        }
        if let Some(w) = launch::wine_command(g) {
            text += &format!("\n{}", w.env.join("\n"));
        }
        let prefixes: BTreeSet<PathBuf> = g.entries.iter().filter_map(|e| e.prefix.clone()).chain(launch::play_prefix(g)).collect();
        for p in prefixes {
            text += &format!("\n{}", made_with(&p).join("\n"));
        }
        facts.push((g.name.clone(), text));
    }
    // The setups Lobby and gamefix keep, whether or not a game in the library runs in them.
    let data = crate::store::data_home();
    for dir in [data.join("lobby/prefixes"), data.join("lobby/clients"), data.join("gamefix/prefixes")] {
        for p in fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            let known = facts.iter().any(|(name, _)| gamefix::setup::slug(name) == gamefix::setup::slug(&p.file_name().unwrap_or_default().to_string_lossy()));
            if !known {
                facts.push((format!("the Windows setup “{}”", p.file_name().unwrap_or_default().to_string_lossy()), made_with(&p).join("\n")));
            }
        }
    }
    facts.push(("Battle.net".into(), made_with(&data.join("lobby/battlenet")).join("\n")));
    let records: Vec<(String, String)> = records(&home.home).into_iter().filter_map(|(what, f)| Some((what, f.clone(), fs::read_to_string(&f).ok()?))).map(|(what, f, text)| {
        let shown = text.lines().find_map(|l| l.strip_prefix("Name=")).filter(|_| what == "a shortcut").map(|n| format!("the shortcut “{n}”"));
        (shown.unwrap_or_else(|| format!("{what}'s settings ({})", f.file_name().unwrap_or_default().to_string_lossy())), text)
    }).collect();
    let steam_names: BTreeMap<u32, String> = games
        .iter()
        .flat_map(|g| g.entries.iter().flat_map(|e| e.keys.iter()).filter_map(|k| match k {
            crate::library::Key::SteamApp(id) | crate::library::Key::SteamShortcut(id) => Some((*id, g.name.clone())),
            _ => None,
        }))
        .collect();
    // A shortcut's number has its top bit set; one Steam no longer lists is only a leftover line.
    let name_of = |id: u32| steam_names.get(&id).cloned().or_else(|| if id < 1 << 31 { Some(format!("Steam's game number {id}")) } else { crate::sources::steam::shortcut(id).map(|_| "a Steam shortcut".to_string()) });
    let roots = crate::sources::steam::roots(&home);

    let mut out: Vec<Installed> = dirs
        .into_iter()
        .map(|dir| {
            let name = launch::proton_name(&dir);
            let folder = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let internal = gamefix::steam::custom_tool(&dir).unwrap_or_else(|| folder.clone());
            let spellings = [name.clone(), folder, internal.clone()];
            let uses = |text: &str| spellings.iter().any(|s| names(text, s));
            let mut users: BTreeSet<String> = facts.iter().filter(|(_, t)| uses(t)).map(|(n, _)| n.clone()).collect();
            for root in &roots {
                users.extend(steam_users(root, &internal, &spellings, &name_of));
            }
            // A game's own shortcut says nothing more than the game does.
            let shown: Vec<String> = users.iter().map(|u| format!("the shortcut “{u}”")).collect();
            users.extend(records.iter().filter(|(n, t)| uses(t) && !shown.contains(n)).map(|(n, _)| n.clone()));
            Installed { name, dir, users: users.into_iter().collect(), for_new: false }
        })
        .collect();
    out.sort_by(|a, b| b.name.starts_with("GE-Proton").cmp(&a.name.starts_with("GE-Proton")).then(gamefix::steam::tool_version(&b.name).cmp(&gamefix::steam::tool_version(&a.name))));
    if let Some(first) = out.first_mut().filter(|p| p.name.starts_with("GE-Proton")) {
        first.for_new = true;
    }
    out
}

/// What a Proton takes on disk.
pub fn size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.path(), fs::symlink_metadata(e.path()).ok()?)))
        .map(|(p, m)| if m.is_dir() { size(&p) } else { std::os::unix::fs::MetadataExt::blocks(&m) * 512 })
        .sum()
}

/// Whether something runs from it now.
fn running_from(dir: &Path) -> bool {
    let dir = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let at = format!("/compatibilitytools.d/{dir}/");
    fs::read_dir("/proc").into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit())).any(|e| {
        let exe = fs::read_link(e.path().join("exe")).map(|p| p.display().to_string()).unwrap_or_default();
        let args = fs::read(e.path().join("cmdline")).unwrap_or_default();
        exe.contains(&at) || String::from_utf8_lossy(&args).contains(&at)
    })
}

/// Deletes a Proton nothing uses, looking again first: a game may have been set up since the
/// list was shown. Renamed before it's deleted, so a half-deleted one is never taken for a whole.
pub fn remove(dir: &Path, games: &[Game]) -> Result<(), String> {
    let found = installed(games).into_iter().find(|p| p.dir == dir).ok_or("It isn't there any more.")?;
    if let Some(why) = found.kept() {
        return Err(why);
    }
    if running_from(dir) {
        return Err("Something is running with it now.".into());
    }
    let going = dir.with_file_name(format!(".lobby-removing-{}", dir.file_name().unwrap_or_default().to_string_lossy()));
    fs::rename(dir, &going).and_then(|()| fs::remove_dir_all(&going)).map_err(|e| format!("It couldn't be deleted: {e}"))?;
    crate::log::line(&format!("protons: removed {}", found.name));
    Ok(())
}

/// The newer GE-Proton on GitHub, if there is one ("GE-Proton11-19").
pub fn newer() -> Result<Option<String>, String> {
    let Some(steam) = gamefix::steam::Steam::find() else { return Ok(None) };
    Ok(gamefix::proton::newer_ge(&steam)?.map(|n| short(&n)))
}

fn short(name: &str) -> String {
    name.strip_suffix("-x86_64").unwrap_or(name).to_string()
}

static GETTING: AtomicBool = AtomicBool::new(false);

/// Whether one is being downloaded, by this Lobby.
pub fn getting() -> bool {
    GETTING.load(Ordering::Relaxed)
}

/// GE-Proton's downloads in gamefix's cache: the one coming in, or left there.
fn downloads() -> Vec<(PathBuf, fs::Metadata)> {
    let cache = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gamefix");
    fs::read_dir(cache).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("GE-Proton")).filter_map(|e| Some((e.path(), e.metadata().ok()?))).filter(|(_, m)| m.is_file()).collect()
}

/// How much of it is here so far.
pub fn got() -> u64 {
    downloads().iter().map(|(_, m)| m.len()).max().unwrap_or(0)
}

/// Deletes a download nothing finished (Lobby closed in the middle): no byte came for an hour.
pub fn clean_up() {
    for (file, meta) in downloads() {
        if meta.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > 3600) {
            let _ = fs::remove_file(file);
        }
    }
}

/// Downloads the newest GE-Proton and returns its name.
pub fn get() -> Result<String, String> {
    if GETTING.swap(true, Ordering::Relaxed) {
        return Err("It's being downloaded already.".into());
    }
    let got = gamefix::steam::Steam::find().ok_or("Steam isn't installed, or nobody has signed in to it yet.".to_string()).and_then(|s| gamefix::proton::fetch_ge(&s)).map(|n| short(&n));
    GETTING.store(false, Ordering::Relaxed);
    match &got {
        Ok(name) => crate::log::line(&format!("protons: {name} downloaded")),
        Err(e) => crate::log::line(&format!("protons: {e}")),
    }
    got
}

/// ~/.config/lobby/protons.json: whether Lobby looks for a newer one by itself, and when it was
/// last answered about one.
#[derive(Default, Serialize, Deserialize)]
struct Looking {
    /// Not set: as with Lobby's own updates, so whoever turned those off isn't asked GitHub for this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by_itself: Option<bool>,
    #[serde(default)]
    answered: u64,
}

impl Looking {
    fn file() -> PathBuf {
        crate::stores::config_home().join("lobby/protons.json")
    }

    fn load() -> Looking {
        fs::read_to_string(Looking::file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(&self) -> Result<(), String> {
        let file = Looking::file();
        fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::write(&file, serde_json::to_string(self).unwrap_or_default()).map_err(|e| format!("{}: {e}", file.display()))
    }
}

pub fn by_itself() -> bool {
    Looking::load().by_itself.unwrap_or_else(|| crate::appimage::Updates::load() != crate::appimage::Updates::Off)
}

pub fn set_by_itself(on: bool) -> Result<(), String> {
    Looking { by_itself: Some(on), ..Looking::load() }.save()
}

/// The user answered an offer, whichever way: none for a month (GE-Proton comes out about every
/// week, and each is 560 MB to download and 1.6 GB on disk).
pub fn answered() {
    let _ = Looking { answered: now(), ..Looking::load() }.save();
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether to offer a newer one now.
pub fn due() -> bool {
    due_at(now(), Looking::load().answered) && by_itself()
}

fn due_at(now: u64, answered: u64) -> bool {
    now.saturating_sub(answered) >= 30 * 24 * 3600
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_isnt_found_in_a_longer_one() {
        assert!(names("PROTONPATH=GE-Proton11-11-x86_64 x", "GE-Proton11-11"));
        assert!(names("a GE-Proton11-11 b GE-Proton11-1\n", "GE-Proton11-1"));
        assert!(!names("PROTONPATH=GE-Proton11-11-x86_64 x", "GE-Proton11-1"));
    }

    #[test]
    fn offered_once_a_month() {
        let day = 24 * 3600;
        assert!(due_at(400 * day, 0));
        assert!(!due_at(400 * day, 399 * day));
        assert!(due_at(400 * day, 370 * day));
    }

    #[test]
    fn only_an_unused_old_one_can_go() {
        let p = |users: &[&str], for_new| Installed { name: "GE-Proton11-7".into(), dir: "/x".into(), users: users.iter().map(|u| u.to_string()).collect(), for_new };
        assert_eq!(p(&[], false).kept(), None);
        assert_eq!(p(&[], true).kept().as_deref(), Some("New games use it."));
        assert_eq!(p(&["A", "B", "C", "D"], false).kept().as_deref(), Some("Used by A, B and 2 more."));
    }

    #[test]
    fn steams_own_settings_name_their_games() {
        let root = std::env::temp_dir().join(format!("lobby-protons-{}", std::process::id()));
        fs::create_dir_all(root.join("config")).unwrap();
        fs::write(root.join("config/config.vdf"), "\"InstallConfigStore\"\n{\n\"Software\"\n{\n\"Valve\"\n{\n\"Steam\"\n{\n\"CompatToolMapping\"\n{\n\"280\"\n{\n\"name\"\t\"UMU-Proton-10.0-4-proton\"\n}\n\"3091716437\"\n{\n\"name\"\t\"UMU-Proton-10.0-4-proton\"\n}\n\"30\"\n{\n\"name\"\t\"proton_9\"\n}\n}\n}\n}\n}\n}\n").unwrap();
        let name_of = |id: u32| (id == 280).then(|| "Creeper".to_string());
        let found = steam_users(&root, "UMU-Proton-10.0-4-proton", &["UMU-Proton-10.0-4".into()], &name_of);
        let _ = fs::remove_dir_all(&root);
        assert_eq!(found.into_iter().collect::<Vec<_>>(), ["Creeper"]);
    }
}
