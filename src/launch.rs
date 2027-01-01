//! Starting a game: through whichever launcher knows it best, else set up once by gamefix (an
//! app-menu entry with its fixes, which then starts it from anywhere, lobby or not).

use crate::library::{Entry, Game, Key, Kind, Source};
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq)]
pub enum Plan {
    /// A command that starts it, and what it goes through. `protect`: the command is the game's
    /// own (not another launcher's), so Lobby can run it in a sandbox (`sandbox`).
    Run { how: String, command: Vec<String>, cwd: Option<PathBuf>, protect: bool },
    /// No launcher knows it: gamefix sets it up first.
    SetUp(PathBuf),
    /// A Blizzard game: started through lobby's Battle.net (installed the first time), with
    /// what Battle.net's --exec calls it.
    BattleNet { folder: PathBuf, launch: String },
    /// A game only its store's app lets start (`clients`: the EA app, Ubisoft Connect, the
    /// Rockstar Games Launcher), which Lobby installs into a prefix of its own first.
    NeedsClient { client: &'static str, program: PathBuf, cwd: Option<PathBuf> },
    /// A Flash game of Lobby's list that isn't here yet: Play gets it into Flashpoint first
    /// (`flash::get`), and Flashpoint itself the first time.
    GetFlash(&'static crate::sources::flash::Pick),
    Cannot(String),
}

fn is_gamefix_entry(e: &Entry) -> bool {
    e.made_by_gamefix()
}

/// Whether Play starts the game from an app-menu entry gamefix made (nothing comes before it in
/// `plan_as_set_up`), so a new setup of gamefix's is what it runs.
pub fn starts_from_gamefix(game: &Game) -> bool {
    game.entries.iter().any(is_gamefix_entry) && store_plan(game).is_none() && crate::battlenet::game_folder(game).is_none() && crate::clients::needed(game).is_none()
}

/// How a game starts, from the entries it was found by, best first.
/// How Play starts it: as it was set up, with a Proton that has moved since (a Steam library moved
/// to another drive takes its Protons along) found again.
pub fn plan(game: &Game) -> Plan {
    match plan_as_set_up(game) {
        Plan::Run { how, command, cwd, protect } => Plan::Run { how, command: proton_found(command), cwd, protect },
        other => other,
    }
}

/// A Proton folder: its `proton` script is there.
fn is_proton(dir: &Path) -> bool {
    dir.join("proton").is_file()
}

/// Where a Proton named in a setup is now, when it's no longer where it was: the folder of the
/// same name (so the same Proton: a prefix mustn't meet another) in Steam's libraries or its
/// compatibilitytools.d folders.
fn moved_proton(old: &Path) -> Option<PathBuf> {
    if is_proton(old) {
        return None;
    }
    let name = old.file_name()?;
    let home = crate::sources::Home::find()?;
    let libraries = crate::sources::steam::known_libraries(&home).into_iter().map(|l| l.join("steamapps/common"));
    libraries.chain(compat_tool_dirs()).map(|d| d.join(name)).find(|d| is_proton(d))
}

/// The command with each Proton that has moved (PROTONPATH=, or a path inside it) at its new
/// place.
pub fn proton_found(command: Vec<String>) -> Vec<String> {
    let moved: Vec<(String, String)> = command
        .iter()
        .filter_map(|w| w.strip_prefix("PROTONPATH="))
        .filter_map(|old| Some((old.trim_end_matches('/').to_string(), moved_proton(Path::new(old))?.display().to_string())))
        .collect();
    if moved.is_empty() {
        return command;
    }
    command.into_iter().map(|w| moved.iter().fold(w, |w, (old, new)| w.replace(old.as_str(), new))).collect()
}

fn plan_as_set_up(game: &Game) -> Plan {
    if let Some(note) = game.entries.iter().find_map(|e| e.note.as_ref()).filter(|_| game.kind == Kind::WrongSystem) {
        return Plan::Cannot(format!("{note}. The game's page may have a version for Windows or Linux."));
    }
    if crate::install::still_downloading(game) {
        return Plan::Cannot("It's still downloading. Install works once it's finished.".into());
    }
    if game.kind == Kind::Download {
        return Plan::Cannot("It's downloaded, not installed yet. Install unpacks it into your games folder (or runs its installer) and sets it up.".into());
    }
    if let Some(app) = crate::sources::apps::wanted(game) {
        return Plan::Cannot(format!("It plays in {}, which isn't installed yet. Install gets it from Flathub.", app.app));
    }
    if let Some(p) = crate::sources::flash::in_flashpoint(game) {
        let here = game.kind == Kind::Game && crate::flashpoint::installed();
        return if here { own("Flashpoint", crate::flashpoint::command(p.id), None) } else { Plan::GetFlash(p) };
    }
    if let Some(id) = crate::sources::flash::flashpoint_id(game) {
        return own("Flashpoint", crate::flashpoint::command(id), None);
    }
    if game.kind == Kind::Owned {
        if crate::install::steam_owned(game).is_some() {
            return Plan::Cannot("You own it on Steam; it isn't installed. Install opens Steam's install window for it.".into());
        }
        let store = game.entries.iter().find(|e| e.kind == Kind::Owned).map_or("a store", |e| e.source.label());
        return Plan::Cannot(format!("You own it on {store}; it isn't installed. Install downloads it into your games folder and sets it up."));
    }
    let keys = || game.entries.iter().flat_map(|e| e.keys.iter());
    // Steam's own install (a copy in a library Steam doesn't list isn't one Steam can start).
    let steam_app = game.entries.iter().filter(|e| e.source != Source::SteamElsewhere && e.kind != Kind::Owned).flat_map(|e| e.keys.iter()).find_map(|k| if let Key::SteamApp(id) = k { Some(*id) } else { None });
    if let Some(id) = steam_app {
        return run("Steam", vec!["steam".into(), format!("steam://rungameid/{id}")], None);
    }
    if let Some(e) = game.entries.iter().find(|e| e.source == Source::SteamElsewhere) {
        let at = e.folder.as_deref().map(|f| f.display().to_string()).unwrap_or_default();
        return Plan::Cannot(format!("It's in a Steam library Steam doesn't use ({at}). Play in Lobby's window (or \"Move into Steam\" on its page) moves it into one of Steam's libraries; Steam starts it from there."));
    }
    if let Some(p) = store_plan(game) {
        return p;
    }
    // Blizzard's games only start through Battle.net: Lobby's own, whichever launcher's
    // Battle.net installed them.
    if let Some((folder, product)) = crate::battlenet::game_folder(game) {
        return Plan::BattleNet { folder, launch: product.launch };
    }
    // A game only its store's app lets start (EA, Ubisoft, Rockstar): in Lobby's own prefix of
    // that app, where the game's check finds it; another launcher's setup of it isn't used.
    if let Some((client, program)) = crate::clients::needed(game) {
        let cwd = program.parent().map(Path::to_path_buf);
        return if client.installed() { own(&format!("the {}, Lobby's own copy", client.name), client.command(&program), cwd) } else { Plan::NeedsClient { client: client.id, program, cwd } };
    }
    if let Some(p) = game.entries.iter().filter(|e| is_gamefix_entry(e)).find_map(desktop_plan) {
        return p;
    }
    // A game Lobby took over from Lutris, Faugus or a Steam shortcut: as Lobby recorded it.
    if let Some(t) = crate::taken::find(game) {
        return own("Lobby", t.command, t.cwd);
    }
    // Lutris's, Faugus's, Heroic's (games it added by hand or from Amazon) and Steam's
    // shortcuts' games are started by Lobby itself, as they set them up (so they can be
    // protected, and those launchers can go). Never handed to them: Lobby needs only Steam.
    if let Some((_, from, command, cwd)) = launcher_command(game) {
        return own(&format!("Lobby, as {from} set it up"), command, cwd);
    }
    if let Some(id) = keys().find_map(|k| if let Key::SteamShortcut(id) = k { Some(*id) } else { None }) {
        // Steam's run id for a non-Steam game: the shortcut's id in the top half.
        let run_id = ((id as u64) << 32) | 0x0200_0000;
        return run("Steam (non-Steam game)", vec!["steam".into(), format!("steam://rungameid/{run_id}")], None);
    }
    if let Some(p) = game.entries.iter().filter(|e| e.source == Source::AppMenu).find_map(desktop_plan) {
        return p;
    }
    // Installed into a Wine prefix by its own installer: run there, where its registry is.
    if let Some(e) = game.entries.iter().find(|e| e.prefix.is_some() && e.program.as_ref().is_some_and(|p| windows_program(p))) {
        let program = e.program.as_ref().unwrap();
        let (program, args) = gamefix::binary::unreal_bootstrap(program).unwrap_or((program.clone(), String::new()));
        return umu_plan(&program, e.prefix.as_ref().unwrap(), &args, "umu-run, in the Windows setup it was installed into");
    }
    // Another launcher's game Lobby can't start from its settings (a runner like DOSBox or an
    // emulator, a Faugus game it hands to Steam, settings Lobby can't read): gamefix sets it up
    // as Lobby's own, and Lobby installs what it needs to run first (`setup_need`).
    if let Some(target) = game.entries.iter().filter(|e| matches!(e.source, Source::Lutris | Source::Faugus | Source::Heroic)).find_map(|e| e.folder.clone().filter(|f| f.is_dir()).or_else(|| e.program.clone().filter(|p| p.exists()))) {
        return Plan::SetUp(target);
    }
    // A game added by its program: gamefix sets up that program, not its own pick in the folder.
    if let Some(program) = game.entries.iter().flat_map(|e| &e.keys).find_map(|k| if let Key::Added(p) = k { Some(p) } else { None }).filter(|p| p.is_file()) {
        return Plan::SetUp(program.clone());
    }
    // A folder, or a game in one program (a loose .exe in Downloads).
    // The installed one when the game's download was found too.
    let folders = || game.entries.iter().filter(|e| e.source == Source::Folder);
    if let Some(folder) = folders().find(|e| e.kind != Kind::Download).or_else(|| folders().next()).and_then(|e| e.folder.clone().or_else(|| e.program.clone())) {
        return Plan::SetUp(folder);
    }
    Plan::Cannot("Nothing that knows how to start it was found (no launcher lists it, and its files aren't in a game folder).".into())
}

impl Plan {
    /// In a sentence, for people.
    pub fn describe(&self) -> String {
        match self {
            Plan::Run { how, .. } => format!("Starts with {how}."),
            Plan::SetUp(_) => "No launcher knows it: the first time you play, gamefix sets it up (an app-menu entry with any fixes it needs).".into(),
            Plan::BattleNet { .. } if !crate::battlenet::installed() => "A Blizzard game: it starts through Blizzard's Battle.net app, which signs you in. The first time you play, Lobby installs Battle.net for it.".into(),
            Plan::BattleNet { .. } => "Starts with Battle.net, which signs you in.".into(),
            Plan::NeedsClient { client, .. } => {
                let name = crate::clients::by_id(client).map_or("its store's app", |c| c.name);
                format!("It only starts with the {name}. The first time you play, Lobby installs the {name} into a Windows setup of its own, and you sign in.")
            }
            Plan::GetFlash(_) if !crate::flashpoint::installed() => format!("It plays in Flashpoint, a free archive of Flash games. The first time you play one, Lobby installs Flashpoint ({}).", crate::flashpoint::SIZE),
            Plan::GetFlash(_) => "It plays in Flashpoint, which downloads it the first time you play.".into(),
            Plan::Cannot(why) => why.clone(),
        }
    }
}

/// Gaming mode: the link that picks a Steam game's first launch option. On a game with several
/// (Play or Editor), the plain link's question opens under the running "game", Lobby's window,
/// and doesn't answer the controller even once Lobby is gone, which left nothing to do but
/// reboot; the game's other options are in Steam's own library. A non-Steam game has no such
/// link, and launch options go by another (`with_options`).
fn without_launch_menu(command: Vec<String>) -> Vec<String> {
    match command.as_slice() {
        [steam, link] if steam == "steam" => match link.strip_prefix("steam://rungameid/").and_then(|id| id.parse::<u32>().ok()) {
            Some(id) => vec![steam.clone(), format!("steam://launch/{id}/option0")],
            None => command,
        },
        _ => command,
    }
}

/// Why a command can't be protected: it hands the game to something else (another launcher,
/// a container), which starts it outside whatever Lobby wraps it in.
pub fn hands_over(command: &[String]) -> Option<String> {
    let name = |w: &String| Path::new(w).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some(c) = command.iter().map(name).find(|n| ["distrobox", "distrobox-enter", "toolbox", "podman", "docker"].contains(&n.as_str())) {
        let which = command.iter().skip_while(|w| name(w) != c).nth(2).filter(|_| c.starts_with("distrobox") || c == "toolbox").map(|b| format!(" {b}")).unwrap_or_default();
        return Some(format!("It runs in a container ({c}{which}), which Lobby can't put in a sandbox: a container of your own shares your home with it."));
    }
    if command.iter().any(|w| ["steam://", "heroic://", "lutris:", "itch://"].iter().any(|s| w.starts_with(s))) || command.first().map(name).is_some_and(|n| ["steam", "xdg-open", "gtk-launch", "kioclient", "kioclient5", "kde-open", "lutris", "heroic", "mira"].contains(&n.as_str())) {
        return Some("It hands the game to another program, which starts it outside Lobby's protection.".into());
    }
    // Commands that have systemd or the host start the program (an entry's own `systemd-run
    // --user`, a Flatpak's flatpak-spawn --host): the game runs outside whatever started them, and
    // they need the session bus, which the sandbox hides: "Failed to connect to user scope bus"
    // was all the Skyrim play-test entry did once wrapped.
    if command.first().map(name).is_some_and(|n| ["systemd-run", "flatpak-spawn", "host-spawn"].contains(&n.as_str())) {
        return Some("It has systemd or the host start the game, outside Lobby's protection.".into());
    }
    None
}

fn run(how: &str, command: Vec<String>, cwd: Option<PathBuf>) -> Plan {
    Plan::Run { how: how.into(), command, cwd, protect: false }
}

/// The game's own command, which Lobby can protect (Flatpak's runners have Flatpak's sandbox).
fn own(how: &str, command: Vec<String>, cwd: Option<PathBuf>) -> Plan {
    let protect = !command.is_empty() && hands_over(&command).is_none();
    Plan::Run { how: how.into(), command, cwd, protect }
}

/// What Play runs for a plan's command: the sandbox around it when the command is the game's
/// own, whose `lobby sandbox` adds the launch options and frame rate as it starts (as it does
/// for the app-menu and desktop shortcuts it wraps); else those added here.
pub fn final_command(game: &Game, command: Vec<String>, protect: bool) -> Result<Vec<String>, String> {
    let with_extras = add_extras(game, command.clone())?;
    if protect {
        let wrapped = crate::sandbox::wrap(game, command.clone());
        if wrapped != command {
            return Ok(wrapped);
        }
    }
    Ok(if crate::gaming_mode() { without_launch_menu(with_extras) } else { with_extras })
}

/// The game's launch options and, when it's on, MangoHud: what Play and its shortcuts add to
/// its command. An Err says why they can't be (another launcher starts it).
pub fn add_extras(game: &Game, command: Vec<String>) -> Result<Vec<String>, String> {
    let command = with_proton(command, game.proton.as_deref())?;
    let command = with_runtimes(command, &crate::anticheat::runtimes());
    let command = with_options(command, game.launch_options.as_deref())?;
    let command = without_pad(command, |exe| crate::pad_keys::crashes_with_pad(exe).is_some());
    if game.frame_rate { with_frame_rate(command) } else { Ok(command) }
}

/// The Windows program a command runs through umu-run.
fn umu_program(command: &[String]) -> Option<PathBuf> {
    let at = command.iter().position(|w| crate::runtime::is_umu(w))?;
    command.get(at + 1).map(PathBuf::from)
}

/// The Windows program the game runs: umu-run's in Play's command, or `lobby run`'s.
pub fn proton_program(game: &Game, plan: &Plan) -> Option<PathBuf> {
    match plan {
        Plan::Run { command, .. } => umu_program(command).or_else(|| wine_command(game).filter(|w| w.umu.is_some()).and_then(|w| w.program.first().map(PathBuf::from))),
        _ => None,
    }
}

/// A Windows game whose controller code crashes under Wine as soon as a controller is connected
/// (`crashes`, `pad_keys::crashes_with_pad`) with Wine's controller service off
/// (`gamefix::proton::NO_GAMEPAD`, added to its WINEDLLOVERRIDES): it starts, seeing no
/// controller. gamefix's own entries have it already; this covers every other start.
pub fn without_pad(command: Vec<String>, crashes: impl Fn(&Path) -> bool) -> Vec<String> {
    let Some(exe) = umu_program(&command) else { return command };
    if command.iter().any(|w| w.contains("windows.gaming.input")) || !crashes(&exe) {
        return command;
    }
    let umu = command.iter().position(|w| crate::runtime::is_umu(w)).unwrap_or(0);
    let mut c = command;
    // The last one before umu-run is the one the game gets (the user's launch options come last).
    if let Some(w) = c[..umu].iter_mut().rev().find(|w| w.starts_with("WINEDLLOVERRIDES=")) {
        w.push_str(&format!(";{}", gamefix::proton::NO_GAMEPAD));
        return c;
    }
    if c.first().is_none_or(|w| w != "env") {
        c.insert(0, "env".into());
    }
    let at = 1 + c[1..].iter().take_while(|w| w.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))).count();
    c.insert(at, format!("WINEDLLOVERRIDES={}", gamefix::proton::NO_GAMEPAD));
    c
}

/// The Protons Steam has, Valve's and the ones in its compatibilitytools.d (GE-Proton ...): the
/// choices for a game's Proton, by name.
pub fn protons() -> Vec<(String, PathBuf)> {
    let Some(steam) = gamefix::steam::Steam::find() else { return Vec::new() };
    steam.tools().into_iter().filter_map(|t| steam.tool_dir(&t)).filter(|d| d.join("proton").is_file()).map(|d| (proton_name(&d), d)).collect()
}

/// A Proton's name as Steam shows it: its folder's, without GE's "-x86_64".
pub fn proton_name(dir: &Path) -> String {
    let name = dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into_owned());
    name.strip_suffix("-x86_64").map_or(name.clone(), String::from)
}

/// The Wine prefix Play starts the game in, whether or not it exists yet: the one its command
/// names (a Steam shortcut's own compatdata included), else where its saves are looked for.
/// The folder holding drive_c once it exists (umu's WINEPREFIX may hold it in pfx, or have a
/// pfx link to itself).
pub fn play_prefix(game: &Game) -> Option<PathBuf> {
    let named = match plan(game) {
        Plan::Run { command, .. } => var_in(&command, "WINEPREFIX").map(PathBuf::from).or_else(|| var_in(&command, "STEAM_COMPAT_DATA_PATH").map(|c| Path::new(&c).join("pfx"))),
        _ => None,
    };
    let p = named.or_else(|| crate::windows_saves::prefix(game))?;
    let p = crate::library::prefix_in(&p).unwrap_or(p);
    let to_itself = p.ends_with("pfx") && fs::read_link(&p).is_ok_and(|l| l == Path::new("."));
    Some(if to_itself { p.parent().map_or(p.clone(), Path::to_path_buf) } else { p })
}

/// A `NAME=value` word's value in a command or an environment.
fn var_in(words: &[String], name: &str) -> Option<String> {
    words.iter().find_map(|w| w.strip_prefix(name)?.strip_prefix('=').map(String::from))
}

/// The game's command with the Proton picked on its page instead of its own (its
/// PROTONPATH); commands that don't run through Proton are left as they are. An Err when the
/// picked Proton was removed since.
pub fn with_proton(mut command: Vec<String>, chosen: Option<&Path>) -> Result<Vec<String>, String> {
    let Some(chosen) = chosen else { return Ok(command) };
    if let Some(w) = command.iter_mut().find(|w| w.starts_with("PROTONPATH=")) {
        if !chosen.join("proton").is_file() {
            return Err(format!("The Proton picked for it, {}, isn't installed any more: pick another on its page.", proton_name(chosen)));
        }
        *w = format!("PROTONPATH={}", chosen.display());
    }
    Ok(command)
}

/// The Proton and Wine prefix the game runs with as it's set up (before any picked on its
/// page): from Play's command, or for a store game Lobby installed, `lobby run`'s.
pub fn proton_and_prefix(game: &Game, plan: &Plan) -> (Option<PathBuf>, Option<PathBuf>) {
    let words = match plan {
        Plan::Run { command, .. } if var_in(command, "PROTONPATH").is_some() => command.clone(),
        _ => wine_command(game).map(|w| w.env).unwrap_or_default(),
    };
    let prefix = var_in(&words, "WINEPREFIX").or_else(|| var_in(&words, "STEAM_COMPAT_DATA_PATH")).map(PathBuf::from);
    (var_in(&words, "PROTONPATH").map(PathBuf::from).filter(|p| p.is_absolute()), prefix)
}

/// Why the game's Proton can't be picked on its page, if it can't.
pub fn proton_unsupported(game: &Game, plan: &Plan) -> Option<String> {
    match plan {
        Plan::Run { command, .. } if command.first().is_some_and(|w| w == "steam") => Some("Steam starts it: pick its Proton in Steam (the game's Properties, Compatibility).".into()),
        Plan::BattleNet { .. } => Some("It runs in Battle.net's Windows setup, which every Blizzard game shares, with Battle.net's Proton.".into()),
        Plan::NeedsClient { .. } => Some("It runs in its store app's Windows setup, which that store's games share, with the app's Proton.".into()),
        Plan::GetFlash(_) => Some("It doesn't run through Proton: Flashpoint has its own player.".into()),
        Plan::Run { command, .. } if crate::flashpoint::is_command(command) => Some("It doesn't run through Proton: Flashpoint has its own player.".into()),
        Plan::Cannot(why) => Some(why.clone()),
        Plan::SetUp(_) => None,
        Plan::Run { .. } if crate::clients::needed(game).is_some() => Some("It runs in its store app's Windows setup, which that store's games share, with the app's Proton.".into()),
        Plan::Run { command, .. } if proton_and_prefix(game, plan).0.is_none() && !command.iter().any(|w| crate::runtime::is_umu(w)) => Some("It doesn't run through Proton (a Linux game, or a program that runs it its own way).".into()),
        Plan::Run { .. } => None,
    }
}

/// Why the game's Proton can't be picked, other games sharing its Wine prefix included (a
/// Proton changes the prefix for all of them).
pub fn proton_locked(game: &Game, plan: &Plan, all: &[Game]) -> Option<String> {
    if let Some(why) = proton_unsupported(game, plan) {
        return Some(why);
    }
    let prefix = proton_and_prefix(game, plan).1?;
    let real = fs::canonicalize(&prefix).unwrap_or(prefix);
    let shared = crate::uninstall::prefix_shared_with(&real, game, all);
    let names = match shared.as_slice() {
        [] => return None,
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    };
    Some(format!("Its Windows setup is shared with {names}: a Proton changes it for all of them, so it keeps the one it has."))
}

/// What starting the game with another Proton may do to its Wine prefix, when it's more than
/// a newer build of the same Proton: Proton changes a prefix to its own version when it starts,
/// and going back, or across to another kind, can break the game's settings or saves.
pub fn proton_change_risk(prefix: Option<&Path>, to: &Path) -> Option<String> {
    let made = proton_of(prefix?)?;
    let family = |n: &str| if n.starts_with("GE-Proton") { "GE".to_string() } else if n.starts_with("Proton") { "Valve".to_string() } else { n.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-' || c == '.' || c == ' ').to_string() };
    // Experimental and Hotfix are Valve's newest.
    let version = |n: &str| -> Vec<u32> {
        if n.contains("Experimental") || n.contains("Hotfix") {
            return vec![u32::MAX];
        }
        n.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect()
    };
    let (from, to_name) = (proton_name(&made), proton_name(to));
    if made == to || family(&from) == family(&to_name) && version(&to_name) >= version(&from) {
        return None;
    }
    let what = if family(&from) == family(&to_name) { "an older version" } else { "another kind of Proton" };
    Some(format!("Its Windows setup was made with {from}, and {to_name} is {what}. Proton changes a Windows setup to its own version when it starts, so the game may lose its settings or not start; going back to {from} afterwards may not fix it."))
}

/// Why Lobby can't protect the game the way it starts, if it can't.
pub fn protection_unsupported(plan: &Plan) -> Option<String> {
    match plan {
        Plan::Run { protect: true, .. } | Plan::SetUp(_) | Plan::BattleNet { .. } | Plan::NeedsClient { .. } | Plan::GetFlash(_) => None,
        Plan::Run { command, .. } if command.first().is_some_and(|w| w == "steam") => Some("Steam starts it: Steam's games need the Steam client, which runs them itself, so Lobby can't protect them.".into()),
        Plan::Run { command, .. } if hands_over(command).is_some() => hands_over(command),
        Plan::Run { how, .. } => Some(format!("It starts with {how}, whose settings Lobby couldn't read, so Lobby can't protect it.")),
        Plan::Cannot(why) => Some(why.clone()),
    }
}

fn windows_program(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

/// Steam's compatibilitytools.d folders (GE-Proton ...): where Steam last ran (~/.steam/root),
/// its own folder, Flatpak Steam's.
pub fn compat_tool_dirs() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    [".steam/root", ".local/share/Steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"].iter().map(|d| home.join(d).join("compatibilitytools.d")).collect()
}

pub fn program_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// umu-run with the prefix the game is in and Steam's default Proton (else umu's GE-Proton).
fn umu_plan(program: &Path, prefix: &Path, args: &str, how: &str) -> Plan {
    let args: Vec<String> = args.split_whitespace().map(String::from).collect();
    own(how, umu_command(program, prefix, &[], &args, None), program.parent().map(Path::to_path_buf))
}

/// A program in a prefix, as `umu_command` runs it with nothing else known.
pub fn in_prefix(program: &Path, prefix: &Path) -> Vec<String> {
    umu_command(program, prefix, &[], &[], None)
}

/// `env WINEPREFIX=.. PROTONPATH=.. GAMEID=.. <env> umu-run <program> <args>`: the Proton the
/// launcher picked for the game (`chosen`: Faugus's runner, Lutris's wine version, the tool
/// forced on a Steam shortcut; the launcher always uses it, so it's the prefix's own), else the
/// one that made the prefix, else Steam's default, else GE-Proton. UMU_ID among the variables
/// (Steam shortcuts' protonfixes) is umu's GAMEID.
fn umu_command(program: &Path, prefix: &Path, env: &[(String, String)], args: &[String], chosen: Option<PathBuf>) -> Vec<String> {
    // A Proton-style prefix (`<folder>/pfx` holding drive_c) is given to umu as its folder.
    let wineprefix = match prefix.file_name() {
        Some(n) if n == "pfx" && !prefix.is_symlink() && fs::symlink_metadata(prefix).is_ok_and(|m| m.is_dir()) => prefix.parent().unwrap_or(prefix),
        _ => prefix,
    };
    // The Proton that made the prefix: another would upgrade it, which can break the game for
    // the launcher that set it up.
    let steam = gamefix::steam::Steam::find();
    let proton = chosen
        .filter(|p| p.join("proton").is_file())
        .or_else(|| proton_of(prefix))
        .or_else(|| steam.as_ref().and_then(|s| s.tool_dir(&s.proton()?)))
        .map_or("GE-Proton".to_string(), |d| d.display().to_string());
    let gameid = env.iter().find(|(k, _)| k == "UMU_ID" || k == "GAMEID").map_or("umu-0".to_string(), |(_, v)| v.clone());
    let mut command = vec!["env".into(), format!("WINEPREFIX={}", wineprefix.display()), format!("PROTONPATH={proton}"), format!("GAMEID={gameid}")];
    command.extend(env.iter().filter(|(k, _)| !matches!(k.as_str(), "WINEPREFIX" | "PROTONPATH" | "GAMEID" | "STEAM_COMPAT_DATA_PATH")).map(|(k, v)| format!("{k}={v}")));
    command.extend(["umu-run".to_string(), program.display().to_string()]);
    command.extend(args.iter().cloned());
    command
}

/// How Lobby starts a game Lutris, Faugus or a Steam shortcut set up, read from their settings:
/// the launcher's key for it, the launcher's name, the command and the folder it runs in.
pub fn launcher_command(game: &Game) -> Option<(Key, &'static str, Vec<String>, Option<PathBuf>)> {
    let keys = || game.entries.iter().flat_map(|e| e.keys.iter());
    if let Some(id) = keys().find_map(|k| if let Key::Lutris(id) = k { Some(*id) } else { None }) {
        return lutris_plan(id).map(|(c, cwd)| (Key::Lutris(id), "Lutris", c, cwd));
    }
    // Unreal's launcher (Starship Troopers') only checks for Microsoft's VC++ runtime, which a
    // Proton update can put back to Wine's older one, then starts the game's program: started
    // directly, as the launcher would, it runs on Wine's. Only when Faugus adds nothing of its own.
    let faugus_unreal = game.entries.iter().filter(|e| e.source == Source::Faugus).find_map(|e| {
        let id = e.keys.iter().find_map(|k| if let Key::Faugus(id) = k { Some(id.clone()) } else { None }).filter(|id| crate::sources::faugus_plain_settings(id))?;
        let (target, args) = gamefix::binary::unreal_bootstrap(e.program.as_ref()?)?;
        let args: Vec<String> = args.split_whitespace().map(String::from).collect();
        Some((Key::Faugus(id), "Faugus", umu_command(&target, e.prefix.as_ref()?, &[], &args, None), target.parent().map(Path::to_path_buf)))
    });
    if faugus_unreal.is_some() {
        return faugus_unreal;
    }
    if let Some(id) = keys().find_map(|k| if let Key::Faugus(id) = k { Some(id.clone()) } else { None }) {
        return faugus_plan(&id).map(|(c, cwd)| (Key::Faugus(id), "Faugus", c, cwd));
    }
    // Heroic's Epic and GOG installs are taken over as store installs (`stores::takeover`).
    if let Some((runner, app)) = keys().find_map(|k| if let Key::Heroic(r, a) = k { Some((r.clone(), a.clone())) } else { None }).filter(|(r, _)| r == "sideload" || r == "nile") {
        return heroic_plan(&runner, &app).map(|(c, cwd)| (Key::Heroic(runner, app), "Heroic", c, cwd));
    }
    let id = keys().find_map(|k| if let Key::SteamShortcut(id) = k { Some(*id) } else { None })?;
    shortcut_plan(id).map(|(c, cwd)| (Key::SteamShortcut(id), "Steam", c, cwd))
}

/// A Lutris game as Lutris starts it: a Windows game with umu-run in its prefix (or Lutris's
/// own wine build when it picked one that isn't a Proton and no Proton made the prefix), a
/// Linux one as it is; Lutris's variables and arguments added. Other runners (DOSBox,
/// ScummVM ...) stay Lutris's.
fn lutris_plan(id: i64) -> Option<(Vec<String>, Option<PathBuf>)> {
    let l = crate::sources::lutris::launch(id)?;
    let program = l.program.clone().filter(|p| p.is_file())?;
    let args = shell_words(&l.args);
    match l.runner.as_str() {
        "wine" => {
            // No prefix named: the one the program is in.
            let prefix = l.prefix.clone().or_else(|| program.ancestors().find(|a| a.join("drive_c").is_dir()).map(Path::to_path_buf))?;
            let plain_wine = l.wine.as_ref().filter(|w| w.join("bin/wine").is_file() && !w.join("proton").is_file() && proton_of(&prefix).is_none());
            let command = match plain_wine {
                Some(wine) => [vec!["env".to_string(), format!("WINEPREFIX={}", prefix.display())], l.env.iter().map(|(k, v)| format!("{k}={v}")).collect(), vec![wine.join("bin/wine").display().to_string(), program.display().to_string()], args].concat(),
                None => umu_command(&program, &prefix, &l.env, &args, l.wine.clone()),
            };
            Some((command, l.cwd))
        }
        "linux" => Some(([vec!["env".to_string()], l.env.iter().map(|(k, v)| format!("{k}={v}")).collect(), vec![program.display().to_string()], args].concat(), l.cwd)),
        _ => None,
    }
}

/// A Faugus game as Faugus starts it: umu-run in its prefix, its game arguments after the
/// program, its protonfix as umu's GAMEID, MangoHud when ticked. Faugus's runner takes every
/// `NAME=value` word of the whole command as a variable (faugus/runner.py
/// `extract_env_from_message`), wherever it was typed: Minecraft Dungeons 2's
/// `WINEDLLOVERRIDES="winmm=n,b"` is in its game arguments, and RUNE's winmm.dll needs it.
fn faugus_plan(id: &str) -> Option<(Vec<String>, Option<PathBuf>)> {
    let f = crate::sources::faugus::launch(id)?;
    let words: Vec<(bool, String)> = shell_words(&f.before).into_iter().map(|w| (false, w)).chain(shell_words(&f.after).into_iter().map(|w| (true, w))).collect();
    let variable = |w: &str| w.split_once('=').filter(|(k, _)| !k.is_empty() && !k.starts_with(|c: char| c.is_ascii_digit()) && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(|(k, v)| (k.to_string(), v.to_string()));
    let mut env = f.env.clone();
    env.extend(words.iter().filter_map(|(_, w)| variable(w)));
    let args: Vec<String> = words.iter().filter(|(after, w)| *after && variable(w).is_none()).map(|(_, w)| w.clone()).collect();
    if let Some(fix) = f.protonfix {
        env.push(("GAMEID".into(), fix));
    }
    if f.mangohud {
        env.push(("MANGOHUD".into(), "1".into()));
    }
    match f.runner.as_str() {
        // Faugus hands those to Steam.
        "Steam" => None,
        "Linux-Native" => Some(([vec!["env".to_string()], env.iter().map(|(k, v)| format!("{k}={v}")).collect(), vec![f.program.display().to_string()], args].concat(), f.program.parent().map(Path::to_path_buf))),
        runner => {
            let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
            let chosen = Some(PathBuf::from(runner)).filter(|p| p.is_absolute()).or_else(|| {
                let faugus = home.join(".var/app/io.github.Faugus.faugus-launcher/data/Steam/compatibilitytools.d");
                compat_tool_dirs().into_iter().chain([faugus]).map(|d| d.join(runner)).find(|p| p.join("proton").is_file())
            });
            Some((umu_command(&f.program, &f.prefix, &env, &args, chosen), f.program.parent().map(Path::to_path_buf)))
        }
    }
}

/// A game Heroic added by hand or installed from Amazon, as Heroic starts it: a Windows program
/// with umu-run in its prefix and the Proton Heroic picked, a Linux one as it is; Heroic's
/// variables and arguments added.
fn heroic_plan(runner: &str, app: &str) -> Option<(Vec<String>, Option<PathBuf>)> {
    let h = crate::sources::heroic::launch(runner, app)?;
    if windows_program(&h.program) {
        return Some((umu_command(&h.program, h.prefix.as_ref()?, &h.env, &h.args, h.proton), h.cwd));
    }
    Some(([vec!["env".to_string()], h.env.iter().map(|(k, v)| format!("{k}={v}")).collect(), vec![h.program.display().to_string()], h.args].concat(), h.cwd))
}

/// A non-Steam game's Steam shortcut, started as Steam would: a Windows program with umu-run in
/// the prefix Steam gave it (STEAM_COMPAT_DATA_PATH in its options, else compatdata/<id>) and
/// the Proton forced for it, a Linux one (or a runner like flatpak) as it is; its launch
/// options' variables and arguments added.
fn shortcut_plan(id: u32) -> Option<(Vec<String>, Option<PathBuf>)> {
    let s = crate::sources::steam::shortcut(id)?;
    let exe = PathBuf::from(&s.exe);
    if !exe.is_absolute() || exe.file_name().is_some_and(|n| n == "lutris") {
        return None;
    }
    let (env, args) = steam_options(&s.options);
    if windows_program(&exe) {
        let steam = gamefix::steam::Steam::find()?;
        let prefix = env.iter().find(|(k, _)| k == "STEAM_COMPAT_DATA_PATH").map(|(_, v)| PathBuf::from(v)).unwrap_or_else(|| steam.prefix(exe.parent().unwrap_or(&exe), id));
        let prefix = if prefix.join("pfx").is_dir() { prefix.join("pfx") } else { prefix };
        let forced = gamefix::steam::compat_tool(&steam.config(), id).ok().flatten().and_then(|t| steam.tool_dir(&t));
        return Some((umu_command(&exe, &prefix, &env, &args, forced), s.start_dir));
    }
    let command = [vec!["env".to_string()], env.iter().map(|(k, v)| format!("{k}={v}")).collect(), vec![exe.display().to_string()], args].concat();
    Some((command, s.start_dir))
}

/// Steam-style launch options: variables before %command% and words after it (no %command%:
/// all words go after the program). Programs before %command% (gamemoderun ...) are left out.
fn steam_options(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let words = shell_words(text);
    match words.iter().position(|w| w == "%command%") {
        Some(i) => (words[..i].iter().filter_map(|w| w.split_once('=').filter(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(|(k, v)| (k.to_string(), v.to_string()))).collect(), words[i + 1..].to_vec()),
        None => (Vec::new(), words),
    }
}

/// Words as a shell splits them: 'single' and "double" quotes, backslashes, and $VAR or
/// ${VAR} (outside single quotes) from lobby's own environment.
pub fn shell_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut cur, mut started) = (String::new(), false);
    let mut chars = text.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some('\''), '\'') => quote = None,
            (Some('\''), c) => cur.push(c),
            (Some('"'), '"') => quote = None,
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (_, '\\') => {
                cur.extend(chars.next());
                started = true;
            }
            (_, '$') if chars.peek().is_some_and(|n| n.is_ascii_alphabetic() || *n == '_' || *n == '{') => {
                let braced = chars.peek() == Some(&'{');
                if braced {
                    chars.next();
                }
                let mut name = String::new();
                while let Some(&n) = chars.peek() {
                    if n.is_ascii_alphanumeric() || n == '_' {
                        name.push(n);
                        chars.next();
                    } else {
                        break;
                    }
                }
                if braced && chars.peek() == Some(&'}') {
                    chars.next();
                }
                cur.push_str(&std::env::var(&name).unwrap_or_default());
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            (_, c) => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(cur);
    }
    out
}

/// The Proton a prefix was made or last upgraded with: Proton's `config_info` (beside drive_c,
/// or beside `pfx`) names its version, then its own font folder.
pub fn proton_of(prefix: &Path) -> Option<PathBuf> {
    [Some(prefix), prefix.parent()].into_iter().flatten().find_map(|dir| {
        let text = fs::read_to_string(dir.join("config_info")).ok()?;
        let fonts = text.lines().nth(1)?.trim_end_matches('/');
        let tool = ["/files/share/fonts", "/dist/share/fonts"].iter().find_map(|s| fonts.strip_suffix(s))?;
        let tool = PathBuf::from(tool);
        tool.join("proton").is_file().then_some(tool)
    })
}

/// A game lobby installed from a store starts through `lobby run`, which syncs its cloud saves
/// around playing and (Epic) passes Epic's sign-in; the game itself runs as its gamefix entry
/// runs it (prefix, Proton, fixes).
fn store_plan(game: &Game) -> Option<Plan> {
    let (store, id) = crate::stores::installed_in(game)?;
    let folder = game.entries.iter().find(|e| e.source == store.source()).and_then(|e| e.folder.clone())?;
    if wine_command(game).is_none() {
        return Some(Plan::SetUp(folder));
    }
    let lobby = crate::me().display().to_string();
    let setup = match crate::stores::wine_setup(store, &id) {
        Some(s) => format!("in the Windows setup it had in Heroic, {}", s.prefix.display()),
        None => "as its gamefix setup runs it".to_string(),
    };
    let how = match store {
        crate::stores::Store::Epic => format!("Lobby (Epic's sign-in and cloud saves), {setup}"),
        crate::stores::Store::Gog => format!("Lobby (GOG cloud saves, when the game has them), {setup}"),
    };
    Some(own(&how, vec![lobby, "run".into(), game.id.clone()], Some(folder)))
}

/// How a store game lobby installed runs, split: the environment (NAME=value words), umu-run
/// (none for a Linux version), then the program and its arguments; and the folder it runs in.
/// A game taken over from Heroic runs in the prefix and Proton it had there; any other, as
/// its gamefix entry runs it.
pub fn wine_command(game: &Game) -> Option<WineCommand> {
    if let Some((store, id)) = crate::stores::installed_in(game) {
        let ours = store.installed().into_iter().find(|g| g.id == id)?;
        if ours.platform.as_deref() == Some("linux") {
            return Some(WineCommand { env: Vec::new(), umu: None, program: vec![ours.program?.display().to_string()], cwd: Some(ours.folder) });
        }
        if let Some(setup) = crate::stores::wine_setup(store, &id) {
            let gog = gamefix::gog::read(&ours.folder);
            let program = gog.as_ref().map(|g| g.program.clone()).or(ours.program)?;
            let mut words = vec![program.display().to_string()];
            words.extend(gog.as_ref().map(|g| g.args.clone()).unwrap_or_default());
            let cwd = gog.and_then(|g| g.workdir).or_else(|| program.parent().map(Path::to_path_buf));
            let proton = setup.proton.map_or("GE-Proton".to_string(), |p| p.display().to_string());
            let env = vec![format!("WINEPREFIX={}", setup.prefix.display()), format!("PROTONPATH={proton}"), "GAMEID=umu-0".into()];
            let umu = program_on_path("umu-run").map_or("umu-run".to_string(), |p| p.display().to_string());
            return Some(WineCommand { env, umu: Some(umu), program: words, cwd });
        }
    }
    let (words, cwd) = game.entries.iter().filter(|e| is_gamefix_entry(e)).find_map(|e| {
        let file = e.keys.iter().find_map(|k| if let Key::Desktop(p) = k { Some(p) } else { None })?;
        desktop_exec(&fs::read_to_string(file).ok()?)
    })?;
    let umu = words.iter().position(|w| crate::runtime::is_umu(w))?;
    let env = if words[0] == "env" { words[1..umu].to_vec() } else { Vec::new() };
    Some(WineCommand { env, umu: Some(words[umu].clone()), program: words[umu + 1..].to_vec(), cwd })
}

pub struct WineCommand {
    pub env: Vec<String>,
    pub umu: Option<String>,
    pub program: Vec<String>,
    pub cwd: Option<PathBuf>,
}

fn desktop_plan(e: &Entry) -> Option<Plan> {
    let file = e.keys.iter().find_map(|k| if let Key::Desktop(p) = k { Some(p) } else { None })?;
    let (exec, path) = desktop_exec(&fs::read_to_string(file).ok()?)?;
    if is_gamefix_entry(e) {
        return Some(own("its gamefix app-menu entry", exec, path));
    }
    if hands_over(&exec).is_some() {
        return Some(run("its app-menu entry", exec, path));
    }
    Some(own("its app-menu entry", exec, path))
}

/// A .desktop file's command (field codes dropped) and working folder.
pub fn desktop_exec(text: &str) -> Option<(Vec<String>, Option<PathBuf>)> {
    let mut main = false;
    let (mut exec, mut path) = (None, None);
    for line in text.lines() {
        if line.starts_with('[') {
            main = line.trim() == "[Desktop Entry]";
        } else if main {
            if let Some(v) = line.strip_prefix("Exec=") {
                exec = Some(unescape_value(v.trim()));
            } else if let Some(v) = line.strip_prefix("Path=") {
                path = Some(PathBuf::from(unescape_value(v.trim()))).filter(|p| !p.as_os_str().is_empty());
            }
        }
    }
    let words: Vec<String> = exec_words(&exec?).into_iter().filter(|w| !(w.len() == 2 && w.starts_with('%') && w != "%%")).map(|w| w.replace("%%", "%")).collect();
    // Run in Lobby's sandbox (gamefix writes it first when asked): the game's own command after.
    let words = crate::sandbox::unwrapped(&words).map_or(words.clone(), <[String]>::to_vec);
    (!words.is_empty()).then_some((words, path))
}

/// The desktop entry spec's string escapes (`\\`, `\s`, `\n`, `\t`, `\r`).
fn unescape_value(v: &str) -> String {
    let mut out = String::new();
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// An Exec value's words: spaces separate them, "double quotes" hold one, inside which a
/// backslash keeps the next character as it is.
pub fn exec_words(exec: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut started = false;
    let mut quoted = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => cur.extend(chars.next()),
            c if c.is_whitespace() && !quoted => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            c => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(cur);
    }
    out
}

/// The name of the group `name` runs in. KDE's system monitor shows the part between the last
/// two dashes, undoing each \\xNN as one Latin-1 letter, so other letters can't be kept. "steam"
/// is Steam's own app-menu entry: its name and icon.
fn scope_name(name: &str, suffix: &str) -> String {
    let mut id = String::new();
    for c in name.trim().chars().take(80) {
        match c {
            c if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':') => id.push(c),
            '\\' => {}
            c if c.is_control() || c as u32 > 0xff => {}
            c => id.push_str(&format!("\\x{:02x}", c as u32)),
        }
    }
    if id.is_empty() {
        id.push_str("game");
    }
    format!("app-lobby-{id}-{suffix}.scope")
}

/// The command as an app of its own for the desktop, so a system monitor lists Steam and each
/// game by name. A program belongs to whoever started it, whatever happens to that later: Steam
/// started from Lobby's window, and every game Steam starts, was counted as Lobby, even with
/// Lobby closed. Without systemd, or a program that isn't there (so that spawning says so), the
/// command stays as it is. LOBBY_SAME_GROUP=1 keeps it in the caller's group, for a test run
/// that stops its game by stopping its own group.
fn own_app(name: &str, command: &[String]) -> Vec<String> {
    let Some(program) = command.first() else { return Vec::new() };
    let systemd = std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|d| Path::new(&d).join("systemd/private").exists()) && program_on_path("systemd-run").is_some();
    let there = if program.contains('/') { Path::new(program).is_file() } else { program_on_path(program).is_some() };
    if !systemd || !there || std::env::var_os("LOBBY_SAME_GROUP").is_some() || std::env::var_os("LOBBY_SNAPSHOT").is_some() {
        return command.to_vec();
    }
    let steam = Path::new(program).file_name().is_some_and(|f| f == "steam");
    let suffix = format!("{:x}{:x}", std::process::id(), crate::store::now());
    let unit = scope_name(if steam { "steam" } else { name }, &suffix);
    let description = format!("--description={}", if steam { "Steam" } else { name });
    ["systemd-run", "--user", "--scope", "--quiet", "--collect", "--slice=app.slice", &format!("--unit={unit}"), &description, "--"].iter().map(|s| s.to_string()).chain(command.iter().cloned()).collect()
}

/// Starts the command on its own (it outlives lobby), its output going to the game's log.
/// `name`: what it's called in a system monitor.
pub fn start(name: &str, command: &[String], cwd: Option<&Path>, log: &Path) -> Result<(), String> {
    let command = own_app(name, command);
    let (program, args) = command.split_first().ok_or("empty command")?;
    fs::create_dir_all(log.parent().unwrap()).map_err(|e| e.to_string())?;
    let out = fs::File::create(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(out).stderr(err).process_group(0);
    if let Some(dir) = cwd.filter(|d| d.is_dir()) {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{program}: {e}"))?;
    // Collected when it ends, or each game played would stay a zombie while the window is open.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// A game's launch options, as typed in Steam's style: words added after the game's program, or
/// with `%command%`, variables before it and words after (`PROTON_LOG=1 %command% -dx11`).
pub struct LaunchOptions {
    pub vars: Vec<(String, String)>,
    pub args: Vec<String>,
}

pub fn parse_options(text: &str) -> Result<LaunchOptions, String> {
    let words = exec_words(text);
    match words.iter().position(|w| w == "%command%") {
        Some(i) => {
            let vars = words[..i]
                .iter()
                .map(|w| w.split_once('=').filter(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(|(k, v)| (k.to_string(), v.to_string())).ok_or_else(|| format!("Before %command% go only variables (NAME=value): \"{w}\" isn't one.")))
                .collect::<Result<_, _>>()?;
            Ok(LaunchOptions { vars, args: words[i + 1..].to_vec() })
        }
        None => Ok(LaunchOptions { vars: Vec::new(), args: words }),
    }
}

/// The command a plan runs, with the game's launch options added. An Err says why they can't be
/// (another launcher starts the game: they're set there). `lobby run` adds them itself.
pub fn with_options(command: Vec<String>, options: Option<&str>) -> Result<Vec<String>, String> {
    let Some(text) = options.filter(|o| !o.trim().is_empty()) else { return Ok(command) };
    let o = parse_options(text)?;
    let first = command.first().map(String::as_str).unwrap_or_default();
    if command.get(1).is_some_and(|w| w == "run") && crate::sandbox::is_lobby(first) {
        return Ok(command);
    }
    if crate::flashpoint::is_command(&command) {
        return Err("Flash games don't take launch options.".into());
    }
    if first == "steam" {
        let id = command.get(1).and_then(|u| u.strip_prefix("steam://rungameid/")).and_then(|i| i.parse::<u64>().ok());
        return match id {
            Some(id) if id <= u32::MAX as u64 && o.vars.is_empty() => Ok([vec!["steam".into(), "-applaunch".into(), id.to_string()], o.args].concat()),
            Some(id) if id <= u32::MAX as u64 => Err("Steam doesn't take variables from Lobby: put them in the game's launch options in Steam (right-click it → Properties).".into()),
            _ => Err("Steam starts this non-Steam game: set its launch options in Steam (right-click it → Properties).".into()),
        };
    }
    let launcher = match first {
        "xdg-open" => Some("Heroic"),
        "lutris" => Some("Lutris"),
        f if f.ends_with("faugus-launcher") => Some("Faugus"),
        _ => None,
    };
    if let Some(l) = launcher {
        return Err(format!("{l} starts it: set its launch options in {l}."));
    }
    if first == "flatpak" {
        return Ok([flatpak_env(command, &o.vars), o.args].concat());
    }
    let mut c = command;
    if c.first().is_none_or(|w| w != "env") {
        c.insert(0, "env".into());
    }
    // After the command's own variables: the user's win (PROTONPATH=... picks another Proton).
    let at = 1 + c[1..].iter().take_while(|w| w.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))).count();
    for (i, (k, v)) in o.vars.iter().enumerate() {
        c.insert(at + i, format!("{k}={v}"));
    }
    c.extend(o.args);
    Ok(c)
}

/// A `flatpak run` command with variables for the app: `--env=NAME=value` before the app's id
/// (variables before `flatpak` would only reach flatpak itself).
fn flatpak_env(mut command: Vec<String>, vars: &[(String, String)]) -> Vec<String> {
    let at = command.iter().position(|w| w == "run").map_or(command.len(), |i| i + 1);
    for (i, (k, v)) in vars.iter().enumerate() {
        command.insert(at + i, format!("--env={k}={v}"));
    }
    command
}

/// A Proton command (umu-run) with Proton's anti-cheat runtimes, as Steam passes them, unless
/// it names them itself; the user's launch options come after and can change them.
pub fn with_runtimes(command: Vec<String>, runtimes: &[(&str, PathBuf)]) -> Vec<String> {
    let umu = command.iter().any(|w| crate::runtime::is_umu(w));
    let missing: Vec<String> = runtimes.iter().filter(|(var, _)| !command.iter().any(|w| w.starts_with(&format!("{var}=")))).map(|(var, dir)| format!("{var}={}", dir.display())).collect();
    if !umu || missing.is_empty() {
        return command;
    }
    let mut c = command;
    if c.first().is_none_or(|w| w != "env") {
        c.insert(0, "env".into());
    }
    let at = 1 + c[1..].iter().take_while(|w| w.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))).count();
    for (i, v) in missing.into_iter().enumerate() {
        c.insert(at + i, v);
    }
    c
}

/// The command with MangoHud's overlay on (frame rate, frame times, CPU and GPU load), or why
/// it can't be. Windows games (umu-run: Proton draws with Vulkan through DXVK/VKD3D) and Flatpak
/// apps get `MANGOHUD=1`, which turns on MangoHud's Vulkan layer (in a Flatpak app, Flathub's
/// MangoHud extension's); anything else runs through `mangohud`, which also catches OpenGL.
/// `lobby run` adds it itself.
pub fn with_frame_rate(command: Vec<String>) -> Result<Vec<String>, String> {
    let first = command.first().map(String::as_str).unwrap_or_default();
    if command.get(1).is_some_and(|w| w == "run") && crate::sandbox::is_lobby(first) {
        return Ok(command);
    }
    if crate::flashpoint::is_command(&command) {
        return Err("The frame rate isn't shown for Flash games played in Flashpoint.".into());
    }
    if first == "steam" {
        return Err("Steam starts it: turn on Steam's own counter (Steam → Settings → In game → In-game FPS counter), or put mangohud %command% in the game's launch options in Steam.".into());
    }
    let launcher = match first {
        "xdg-open" => Some("Heroic"),
        "lutris" => Some("Lutris"),
        f if f.ends_with("faugus-launcher") => Some("Faugus"),
        _ => None,
    };
    if let Some(l) = launcher {
        return Err(format!("{l} starts it: turn on MangoHud in the game's settings in {l}."));
    }
    let on = [("MANGOHUD".to_string(), "1".to_string())];
    if first == "flatpak" {
        return Ok(flatpak_env(command, &on));
    }
    let umu = command.iter().any(|w| crate::runtime::is_umu(w));
    if !umu && program_on_path("mangohud").is_none() {
        return Err("It needs MangoHud, which isn't installed: install your system's mangohud package.".into());
    }
    let mut c = command;
    if c.first().is_none_or(|w| w != "env") {
        c.insert(0, "env".into());
    }
    let at = 1 + c[1..].iter().take_while(|w| w.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))).count();
    c.insert(at, if umu { "MANGOHUD=1".into() } else { "mangohud".into() });
    Ok(c)
}

/// Why the frame rate can't be shown the way the plan starts the game, if it can't.
pub fn frame_rate_unsupported(plan: &Plan) -> Option<String> {
    match plan {
        Plan::Run { command, .. } => with_frame_rate(command.clone()).err(),
        Plan::BattleNet { .. } => Some("Battle.net starts it, and MangoHud would show over Battle.net's own window too.".into()),
        Plan::SetUp(_) | Plan::NeedsClient { .. } => None,
        Plan::GetFlash(p) => with_frame_rate(crate::flashpoint::command(p.id)).err(),
        Plan::Cannot(why) => Some(why.clone()),
    }
}

/// Why the controller can't be turned into keys for how the plan starts the game, if it can't:
/// that's done while `lobby sandbox` or `lobby run` waits for the game.
pub fn controller_unsupported(plan: &Plan) -> Option<String> {
    match plan {
        Plan::Run { protect: true, .. } | Plan::SetUp(_) | Plan::NeedsClient { .. } | Plan::GetFlash(_) => None,
        Plan::Run { command, .. } if command.first().is_some_and(|w| w == "steam") => Some("Steam starts it: Steam Input does this for Steam's games (the controller button on its page in Steam's library).".into()),
        Plan::BattleNet { .. } => Some("Battle.net starts it, so Lobby isn't there while it runs.".into()),
        Plan::Run { command, .. } if hands_over(command).is_some() => hands_over(command),
        Plan::Run { how, .. } => Some(format!("It starts with {how}, which Lobby couldn't read, so Lobby isn't there while it runs.")),
        Plan::Cannot(why) => Some(why.clone()),
    }
}

/// Why launch options can't apply to how the plan starts the game, if they can't.
pub fn options_unsupported(plan: &Plan) -> Option<String> {
    match plan {
        Plan::Run { command, .. } => with_options(command.clone(), Some("-x")).err(),
        Plan::BattleNet { .. } => Some("Battle.net starts it: set its launch options in Battle.net (the game's settings, Additional command line arguments).".into()),
        Plan::SetUp(_) | Plan::NeedsClient { .. } => None,
        Plan::GetFlash(p) => with_options(crate::flashpoint::command(p.id), Some("-x")).err(),
        Plan::Cannot(why) => Some(why.clone()),
    }
}

/// Something gamefix needs installed before it can set a game up.
pub enum Need {
    /// A Java runtime of this version: gamefix downloads Eclipse Temurin's.
    Java(u32),
    /// A program from Flathub that runs the game (a .love file's LÖVE ...).
    Flatpak { name: &'static str, app: &'static str },
    /// GE-Proton, which gamefix runs Windows games with (none installed): into Steam's
    /// compatibilitytools.d, where Steam lists it too.
    GeProton,
}

impl Need {
    /// For the question: what it is, and how big a download (when known).
    pub fn describe(&self) -> (String, Option<String>) {
        match self {
            Need::Java(major) => (format!("Java {major}"), gamefix::java::latest(*major).ok().map(|r| r.size_text())),
            Need::Flatpak { name, app } => (name.to_string(), gamefix::setup::flathub_size(app)),
            Need::GeProton => ("GE-Proton".to_string(), Some("about 560 MB".to_string())),
        }
    }

    pub fn install(&self) -> Result<(), String> {
        match self {
            Need::Java(major) => gamefix::java::install(*major).map(|_| ()),
            Need::Flatpak { app, .. } => gamefix::setup::install_flatpak(app),
            Need::GeProton => gamefix::proton::fetch_ge(&gamefix::steam::Steam::find().ok_or("Steam isn't installed, or nobody has signed in to it yet.")?).map(|_| ()),
        }
    }
}

/// What gamefix needs installed first to set the game in the folder up, if anything.
pub fn setup_need(folder: &Path) -> Option<Need> {
    let game = gamefix::scan::scan(folder)?;
    let report = gamefix::check::check(&game, &gamefix::system::System::load());
    if let Some(major) = gamefix::setup::missing_java(&game, &report) {
        return Some(Need::Java(major));
    }
    if gamefix::setup::missing_ge(&game, &report) {
        return Some(Need::GeProton);
    }
    gamefix::setup::missing_runner(&game, &report).map(|r| Need::Flatpak { name: r.name, app: r.app })
}

/// gamefix's setup for a game no launcher knows: an app-menu entry with its fixes, named
/// `name` when lobby knows the game's real name (a store's, else gamefix names it from its
/// files: "MinutesTillDawn"). Returns what it did and the entry made, which starts it from
/// then on.
pub fn set_up(folder: &Path, name: Option<&str>) -> Result<(Vec<String>, Option<PathBuf>), String> {
    set_up_after(folder, name, None)
}

/// `set_up` for a game whose last start failed: gamefix reads that start's output (`log`) for
/// what was missing (a library, a Windows part) and gets it too.
pub fn set_up_after(folder: &Path, name: Option<&str>, log: Option<&str>) -> Result<(Vec<String>, Option<PathBuf>), String> {
    let mut game = gamefix::scan::scan(folder).ok_or_else(|| format!("{}: nothing there gamefix can read", folder.display()))?;
    if let Some(name) = name {
        game.name = name.to_string();
    }
    let system = gamefix::system::System::load();
    let mut report = gamefix::check::check(&game, &system);
    if let Some(log) = log {
        report.with_start_log(&game, &system, log);
    }
    if let Some(runner) = gamefix::setup::missing_runner(&game, &report) {
        return Err(format!("It needs {} (from Flathub) to run. gamefix setup \"{}\" installs it and sets the game up.", runner.name, folder.display()));
    }
    let outcome = gamefix::setup::setup(&game, &report, &gamefix::setup::Targets { menu: true, steam: false })?;
    let mut lines: Vec<String> = outcome.done.iter().map(|l| format!("✓ {l}")).collect();
    lines.extend(outcome.not_fixed.iter().map(|l| format!("✗ {l}")));
    let record = fs::read_to_string(gamefix::setup::record_path(&game)).unwrap_or_default();
    let entry = record.lines().find_map(|l| l.strip_prefix("created\t")).map(PathBuf::from).filter(|p| p.extension().is_some_and(|e| e == "desktop"));
    Ok((lines, entry))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Entry;

    #[test]
    fn crashing_controller_code_gets_no_pad() {
        let cmd = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let yes = |_: &Path| true;
        assert_eq!(without_pad(cmd(&["env", "WINEPREFIX=/p", "umu-run", "/g/tinywar.exe"]), yes), cmd(&["env", "WINEPREFIX=/p", "WINEDLLOVERRIDES=windows.gaming.input=d", "umu-run", "/g/tinywar.exe"]));
        assert_eq!(without_pad(cmd(&["/usr/bin/umu-run", "/g/t.exe"]), yes), cmd(&["env", "WINEDLLOVERRIDES=windows.gaming.input=d", "/usr/bin/umu-run", "/g/t.exe"]));
        // Added to the last one (the launch options'), not as another.
        assert_eq!(without_pad(cmd(&["env", "WINEDLLOVERRIDES=a=n", "WINEDLLOVERRIDES=b=n", "umu-run", "/g/t.exe"]), yes), cmd(&["env", "WINEDLLOVERRIDES=a=n", "WINEDLLOVERRIDES=b=n;windows.gaming.input=d", "umu-run", "/g/t.exe"]));
        // Already there (gamefix's entry), another game, or no Proton: as it was.
        let had = cmd(&["env", "WINEDLLOVERRIDES=windows.gaming.input=d", "umu-run", "/g/t.exe"]);
        assert_eq!(without_pad(had.clone(), yes), had);
        assert_eq!(without_pad(cmd(&["umu-run", "/g/t.exe"]), |_| false), cmd(&["umu-run", "/g/t.exe"]));
        assert_eq!(without_pad(cmd(&["/g/game.x86_64"]), yes), cmd(&["/g/game.x86_64"]));
    }

    fn game(entries: Vec<Entry>) -> Game {
        Game { id: "g".into(), name: "G".into(), kind: Kind::Game, entries, missing: false, gone: false, added: 0, played: None, chosen_cover: None, launch_options: None, protection: Default::default(), hidden: false, favourite: false, frame_rate: false, proton: None, kept_cover: None, kept_icon: None, controller: None }
    }

    fn with_key(source: Source, key: Key) -> Entry {
        let mut e = Entry::new(source, "G");
        e.keys.push(key);
        e
    }

    #[test]
    fn a_groups_name_survives_kdes_reading() {
        assert_eq!(scope_name("steam", "1a"), "app-lobby-steam-1a.scope");
        assert_eq!(scope_name("Particle Fleet: Emergence", "1a"), "app-lobby-Particle\\x20Fleet:\\x20Emergence-1a.scope");
        // A dash would end the name early; an @ is a systemd template.
        assert_eq!(scope_name("Half-Life @ 2", "1a"), "app-lobby-Half\\x2dLife\\x20\\x40\\x202-1a.scope");
        assert_eq!(scope_name("Pok\u{e9}mon", "1a"), "app-lobby-Pok\\xe9mon-1a.scope");
        assert_eq!(scope_name("\u{15e2}", "1a"), "app-lobby-game-1a.scope");
        assert_eq!(scope_name("a\\b\n", "1a"), "app-lobby-ab-1a.scope");
    }

    #[test]
    fn gaming_mode_skips_steams_launch_menu() {
        let cmd = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(without_launch_menu(cmd(&["steam", "steam://rungameid/785890"])), cmd(&["steam", "steam://launch/785890/option0"]));
        // A non-Steam game's id is too long; launch options are another form.
        assert_eq!(without_launch_menu(cmd(&["steam", "steam://rungameid/11407130652252831744"])), cmd(&["steam", "steam://rungameid/11407130652252831744"]));
        assert_eq!(without_launch_menu(cmd(&["steam", "-applaunch", "785890", "-novid"])), cmd(&["steam", "-applaunch", "785890", "-novid"]));
    }

    #[test]
    fn steam_games_start_from_steam() {
        let g = game(vec![with_key(Source::AppMenu, Key::Desktop("/nowhere.desktop".into())), with_key(Source::Steam, Key::SteamApp(49520))]);
        assert_eq!(plan(&g), run("Steam", vec!["steam".into(), "steam://rungameid/49520".into()], None));
    }

    #[test]
    fn launchers_by_their_ids() {
        // Never handed to Heroic, Lutris or Faugus, installed or not.
        let heroic = game(vec![with_key(Source::Gog, Key::Heroic("gog".into(), "1207658750".into()))]);
        assert!(matches!(plan(&heroic), Plan::Cannot(_)));
        let lutris = game(vec![with_key(Source::SteamShortcut, Key::SteamShortcut(3847822183)), with_key(Source::Lutris, Key::Lutris(2))]);
        assert_eq!(plan(&lutris), run("Steam (non-Steam game)", vec!["steam".into(), "steam://rungameid/16526270436841881600".into()], None));
        // One whose settings Lobby can't use: gamefix sets its folder up.
        let mut dosbox = with_key(Source::Lutris, Key::Lutris(-7));
        dosbox.folder = Some(std::env::temp_dir());
        assert_eq!(plan(&game(vec![dosbox])), Plan::SetUp(std::env::temp_dir()));
        let shortcut = game(vec![with_key(Source::SteamShortcut, Key::SteamShortcut(3847822183))]);
        assert_eq!(plan(&shortcut), run("Steam (non-Steam game)", vec!["steam".into(), "steam://rungameid/16526270436841881600".into()], None));
    }

    #[test]
    fn a_picked_proton_replaces_the_commands() {
        let dir = std::env::temp_dir().join(format!("lobby-proton-{}", std::process::id()));
        let (ge7, ge11) = (dir.join("GE-Proton11-7"), dir.join("GE-Proton11-11"));
        for d in [&ge7, &ge11] {
            fs::create_dir_all(d).unwrap();
            fs::write(d.join("proton"), "").unwrap();
        }
        let command: Vec<String> = ["env", "WINEPREFIX=/p", &format!("PROTONPATH={}", ge7.display()), "umu-run", "g.exe"].map(String::from).to_vec();
        assert_eq!(with_proton(command.clone(), Some(&ge11)).unwrap()[2], format!("PROTONPATH={}", ge11.display()));
        assert_eq!(with_proton(command.clone(), None).unwrap(), command);
        assert!(with_proton(command, Some(&dir.join("gone"))).is_err());
        let linux: Vec<String> = vec!["/g/game.x86_64".into()];
        assert_eq!(with_proton(linux.clone(), Some(&dir.join("gone"))).unwrap(), linux);
        // A newer GE over GE is fine; back to an older one, or to Valve's, is warned about.
        let prefix = dir.join("pfx");
        fs::create_dir_all(prefix.join("drive_c")).unwrap();
        fs::write(prefix.join("config_info"), format!("GE-Proton11-7\n{}/files/share/fonts/\n", ge7.display())).unwrap();
        assert_eq!(proton_change_risk(Some(&prefix), &ge11), None);
        assert!(proton_change_risk(Some(&prefix), Path::new("/s/Proton 8.0")).is_some_and(|r| r.contains("another kind")));
        fs::write(prefix.join("config_info"), format!("GE-Proton11-11\n{}/files/share/fonts/\n", ge11.display())).unwrap();
        assert!(proton_change_risk(Some(&prefix), &ge7).is_some_and(|r| r.contains("older")));
        assert_eq!(proton_change_risk(None, &ge7), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unknown_folders_are_set_up_and_downloads_wait() {
        let mut e = Entry::new(Source::Folder, "G");
        e.folder = Some("/g/LAPIDARY".into());
        assert_eq!(plan(&game(vec![e.clone()])), Plan::SetUp("/g/LAPIDARY".into()));
        e.kind = Kind::Download;
        let mut g = game(vec![e.clone()]);
        g.kind = Kind::Download;
        assert!(matches!(plan(&g), Plan::Cannot(_)));
        // Installed, with its download found too: the installed folder is set up.
        let mut installed = Entry::new(Source::Folder, "G");
        installed.folder = Some("/games/G".into());
        e.folder = Some("/downloads/G".into());
        assert_eq!(plan(&game(vec![e, installed])), Plan::SetUp("/games/G".into()));
    }

    #[test]
    fn anticheat_runtimes() {
        let cmd = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let rt = [("PROTON_EAC_RUNTIME", PathBuf::from("/rt/eac"))];
        assert_eq!(with_runtimes(cmd(&["env", "WINEPREFIX=/p", "umu-run", "/g/a.exe"]), &rt), cmd(&["env", "WINEPREFIX=/p", "PROTON_EAC_RUNTIME=/rt/eac", "umu-run", "/g/a.exe"]));
        assert_eq!(with_runtimes(cmd(&["env", "PROTON_EAC_RUNTIME=/mine", "umu-run", "/g/a.exe"]), &rt), cmd(&["env", "PROTON_EAC_RUNTIME=/mine", "umu-run", "/g/a.exe"]));
        assert_eq!(with_runtimes(cmd(&["/g/game.x86_64"]), &rt), cmd(&["/g/game.x86_64"]));
    }

    #[test]
    fn extras_are_added_once() {
        let cmd = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut g = game(Vec::new());
        g.launch_options = Some("-dx11".into());
        let umu = cmd(&["env", "WINEPREFIX=/p", "umu-run", "/g/game.exe"]);
        // Protected: the sandbox step adds them when it starts (shortcuts go through it too).
        let play = final_command(&g, umu.clone(), true).unwrap();
        assert_eq!(play[1..4], cmd(&["sandbox", "g", "--"])[..]);
        assert_eq!(play[4..], umu[..]);
        assert_eq!(add_extras(&g, umu.clone()).unwrap(), cmd(&["env", "WINEPREFIX=/p", "umu-run", "/g/game.exe", "-dx11"]));
        // Not protected: added here.
        assert_eq!(final_command(&g, umu.clone(), false).unwrap().last().map(String::as_str), Some("-dx11"));
    }

    #[test]
    fn frame_rate() {
        let cmd = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(with_frame_rate(cmd(&["env", "WINEPREFIX=/p", "umu-run", "/g/game.exe"])).unwrap(), cmd(&["env", "WINEPREFIX=/p", "MANGOHUD=1", "umu-run", "/g/game.exe"]));
        assert_eq!(with_frame_rate(cmd(&["flatpak", "run", "rs.ruffle.Ruffle", "/g/a.swf"])).unwrap(), cmd(&["flatpak", "run", "--env=MANGOHUD=1", "rs.ruffle.Ruffle", "/g/a.swf"]));
        assert_eq!(with_frame_rate(cmd(&["/usr/bin/lobby", "run", "g"])).unwrap(), cmd(&["/usr/bin/lobby", "run", "g"]));
        assert!(with_frame_rate(cmd(&["steam", "steam://rungameid/49520"])).is_err());
        assert!(with_frame_rate(cmd(&["lutris", "lutris:rungameid/2"])).is_err());
        if program_on_path("mangohud").is_some() {
            assert_eq!(with_frame_rate(cmd(&["env", "A=1", "/g/game.x86_64", "-w"])).unwrap(), cmd(&["env", "A=1", "mangohud", "/g/game.x86_64", "-w"]));
        }
    }

    #[test]
    fn launch_options() {
        let cmd = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let umu = cmd(&["env", "WINEPREFIX=/p", "umu-run", "/g/game.exe"]);
        assert_eq!(with_options(umu.clone(), Some("-dx11 -windowed")).unwrap(), cmd(&["env", "WINEPREFIX=/p", "umu-run", "/g/game.exe", "-dx11", "-windowed"]));
        assert_eq!(with_options(umu.clone(), Some("PROTON_LOG=1 %command% -dx11")).unwrap(), cmd(&["env", "WINEPREFIX=/p", "PROTON_LOG=1", "umu-run", "/g/game.exe", "-dx11"]));
        // The user's variable comes last, so it wins over the command's own.
        let with_proton = cmd(&["env", "WINEPREFIX=/p", "PROTONPATH=/a", "umu-run", "/g/game.exe"]);
        assert_eq!(with_options(with_proton, Some("PROTONPATH=/b %command%")).unwrap(), cmd(&["env", "WINEPREFIX=/p", "PROTONPATH=/a", "PROTONPATH=/b", "umu-run", "/g/game.exe"]));
        assert_eq!(with_options(cmd(&["flatpak", "run", "rs.ruffle.Ruffle", "/g/a.swf"]), Some("--fullscreen")).unwrap(), cmd(&["flatpak", "run", "rs.ruffle.Ruffle", "/g/a.swf", "--fullscreen"]));
        assert_eq!(with_options(cmd(&["flatpak", "run", "rs.ruffle.Ruffle", "/g/a.swf"]), Some("MANGOHUD=1 %command% --fullscreen")).unwrap(), cmd(&["flatpak", "run", "--env=MANGOHUD=1", "rs.ruffle.Ruffle", "/g/a.swf", "--fullscreen"]));
        assert_eq!(with_options(cmd(&["/g/game.x86_64"]), Some("-w \"two words\"")).unwrap(), cmd(&["env", "/g/game.x86_64", "-w", "two words"]));
        assert_eq!(with_options(umu.clone(), Some("  ")).unwrap(), umu);
        assert!(with_options(umu, Some("-dx11 %command%")).is_err());
        assert_eq!(with_options(cmd(&["steam", "steam://rungameid/49520"]), Some("-novid")).unwrap(), cmd(&["steam", "-applaunch", "49520", "-novid"]));
        assert!(with_options(cmd(&["lutris", "lutris:rungameid/2"]), Some("-x")).is_err());
        assert_eq!(with_options(cmd(&["/usr/bin/lobby", "run", "g"]), Some("-x")).unwrap(), cmd(&["/usr/bin/lobby", "run", "g"]));
    }

    #[test]
    fn steam_style_options() {
        let (env, args) = steam_options("GLIBC_TUNABLES='glibc.rtld.execstack=2' LD_PRELOAD=\"$LOBBY_TEST_UNSET:/g/a.so\" %command% -w");
        assert_eq!(env, [("GLIBC_TUNABLES".to_string(), "glibc.rtld.execstack=2".to_string()), ("LD_PRELOAD".into(), ":/g/a.so".into())]);
        assert_eq!(args, ["-w"]);
        let (env, args) = steam_options("STEAM_COMPAT_DATA_PATH='/g/Harry Potter' %command%");
        assert_eq!(env[0].1, "/g/Harry Potter");
        assert!(args.is_empty());
        assert_eq!(steam_options("run --filesystem=/g io.x -exit /g/A.EXE").1.len(), 5);
        assert_eq!(shell_words(r#"a\ b "c d" 'e $f'"#), ["a b", "c d", "e $f"]);
        assert!(hands_over(&["distrobox".into(), "enter".into(), "box".into(), "--".into(), "/g/play.sh".into()]).unwrap().contains("distrobox box"));
        assert!(hands_over(&["/g/ToiletSim.x86_64".into()]).is_none());
        assert!(hands_over(&["systemd-run".into(), "--user".into(), "--unit=tmo-playtest".into(), "--collect".into(), "/p/run-playtest.sh".into()]).is_some());
        assert!(hands_over(&["/usr/bin/flatpak-spawn".into(), "--host".into(), "/g/game".into()]).is_some());
    }

    #[test]
    fn desktop_commands() {
        let text = "[Desktop Entry]\nName=X\nExec=env WINEPREFIX=/p \"PROTONPATH=/s/Proton - Experimental\" /usr/bin/umu-run \"/g/A \\\\\\\\$B.exe\" %U\nPath=/g\n[Desktop Action x]\nExec=other\n";
        let (exec, path) = desktop_exec(text).unwrap();
        assert_eq!(exec, ["env", "WINEPREFIX=/p", "PROTONPATH=/s/Proton - Experimental", "/usr/bin/umu-run", "/g/A \\$B.exe"]);
        assert_eq!(path, Some(PathBuf::from("/g")));
        // Carrying lobby's sandbox (gamefix puts it first): the game's own command.
        let wrapped = "[Desktop Entry]\nExec=/home/p/.local/bin/lobby sandbox g -- env WINEPREFIX=/p /usr/bin/umu-run /g/x.exe\n";
        assert_eq!(desktop_exec(wrapped).unwrap().0, ["env", "WINEPREFIX=/p", "/usr/bin/umu-run", "/g/x.exe"]);
        // Both ways of quoting a prefix with a space (gamefix's, and Wine's own entries').
        for exec in ["env \"WINEPREFIX=/g/My Game 2\" umu-run x.exe", "env WINEPREFIX=\"/g/My Game 2\" wine x.exe"] {
            let (words, _) = desktop_exec(&format!("[Desktop Entry]\nExec={exec}\n")).unwrap();
            assert_eq!(words.iter().find_map(|w| w.strip_prefix("WINEPREFIX=")), Some("/g/My Game 2"), "{exec}");
        }
    }
}
