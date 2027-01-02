//! lobby's window: every game as a card with its cover, a search box and a few filters; a
//! click shows where the game is and how it starts, Play starts it.

mod covers;
mod guide;
mod keyboard;
mod pad;
mod protons;
mod saves;
mod shortcuts;
mod words;

use crate::appimage::Updates;
use crate::battlenet;
use crate::launch::{self, Plan};
use crate::library::{Entry, Game, Key, Kind, Source};
use crate::store::{self, Library};
use adw::prelude::*;
use webkit6::prelude::*;
use gtk::{gdk, gio, glib};
use crate::stores::Store;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// The game page's button for a store's newer version.
const UPDATE: &str = "Update";
/// Said over a game while it's uninstalled.
const UNINSTALLING: &str = "Uninstalling…";

const APP_ID: &str = "io.github.Petru101.Lobby";

thread_local! {
    /// The window's state, for app actions (claim-free) that arrive from another `lobby`.
    static UI: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
    /// claim-free arrived before the window was built: it claims once it is.
    static CLAIM_PENDING: Cell<bool> = const { Cell::new(false) };
}

/// The window; with `claim`, straight at the checkout for the free games not claimed yet (the
/// notification's Claim button). Lobby already open gets the request.
pub fn run(claim: bool) -> glib::ExitCode {
    // X11's name for the window, which an AppImage's would make "AppRun.wrapped".
    glib::set_prgname(Some(APP_ID));
    covers::give_memory_back();
    crate::appimage::enter();
    crate::appimage::menu_entry();
    // A checking run (LOBBY_SNAPSHOT) is a copy of its own: otherwise it would hand over to the
    // user's open Lobby and quit.
    let flags = if std::env::var_os("LOBBY_SNAPSHOT").is_some() { gio::ApplicationFlags::NON_UNIQUE } else { gio::ApplicationFlags::empty() };
    let app = adw::Application::builder().application_id(APP_ID).flags(flags).build();
    app.connect_startup(|_| {
        crate::appimage::let_webkit_in();
        // GTK has read where its parts are (an AppImage's), once these are loaded: the system's
        // own settings then go to what Lobby starts.
        let _ = gtk::gdk_pixbuf::Pixbuf::formats();
        let _ = gio::SettingsSchemaSource::default();
        let _ = glib::system_data_dirs();
        crate::appimage::host_env();
        let css = gtk::CssProvider::new();
        css.load_from_string(include_str!("style.css"));
        let display = gdk::Display::default().expect("a display");
        gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        words::repaint_whole(&display);
        // Gaming mode's screens are all dark, and nothing there says which the user prefers.
        if crate::gaming_mode() {
            adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
        }
    });
    // Opened again while running: the window there is, brought forward.
    app.connect_activate(|app| match app.active_window() {
        Some(window) => window.present(),
        None => build(app),
    });
    let action = gio::SimpleAction::new("claim-free", None);
    action.connect_activate(|_, _| match UI.with(|u| u.borrow().clone()) {
        Some(ui) => ui.claim_unclaimed(),
        None => CLAIM_PENDING.with(|p| p.set(true)),
    });
    app.add_action(&action);
    if claim {
        let _ = app.register(gio::Cancellable::NONE);
        app.activate_action("claim-free", None);
    }
    app.set_accels_for_action("win.search", &["<Control>f"]);
    app.set_accels_for_action("win.rescan", &["<Control>r", "F5"]);
    app.set_accels_for_action("window.close", &["<Control>w", "<Control>q"]);
    app.run_with_args::<&str>(&[])
}

/// `lobby shortcuts`: games' and Windows programs' shortcuts, picked for the app menu.
pub fn shortcuts_window() -> glib::ExitCode {
    shortcuts::window()
}

/// Asked by `lobby run` when a game's saves changed both here and in the store's cloud since
/// the last sync: a small window of its own (lobby's may not be open). None: keep both as they
/// are this time.
pub fn ask_which_saves(game: &str, store: &str) -> Option<crate::stores::saves::Direction> {
    use crate::stores::saves::Direction;
    let choice: Rc<Cell<Option<Direction>>> = Rc::new(Cell::new(None));
    let app = adw::Application::builder().application_id("io.github.Petru101.Lobby.Saves").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    let (c, game, store) = (choice.clone(), game.to_string(), store.to_string());
    app.connect_activate(move |app| {
        let page = adw::StatusPage::builder()
            .icon_name("weather-overcast-symbolic")
            .title("Which saves should it use?")
            .description(format!("{game}'s saves changed on this computer and in {store}'s cloud since they were last synced. The ones you don't keep are replaced."))
            .build();
        let cloud = gtk::Button::builder().label(format!("Keep {store}'s cloud saves")).build();
        let local = gtk::Button::builder().label("Keep this computer's saves").build();
        let neither = gtk::Button::builder().label("Decide later (play with this computer's)").build();
        cloud.add_css_class("pill");
        local.add_css_class("pill");
        neither.add_css_class("pill");
        neither.add_css_class("flat");
        let buttons = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).halign(gtk::Align::Center).build();
        buttons.append(&cloud);
        buttons.append(&local);
        buttons.append(&neither);
        page.set_child(Some(&buttons));
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
        view.set_content(Some(&page));
        let window = adw::ApplicationWindow::builder().application(app).title(format!("Lobby: {game}")).default_width(520).default_height(600).content(&view).build();
        for (button, pick) in [(cloud, Some(Direction::KeepCloud)), (local, Some(Direction::KeepLocal)), (neither, None)] {
            let (c, w) = (c.clone(), window.clone());
            button.connect_clicked(move |_| {
                c.set(pick);
                w.close();
            });
        }
        window.present();
        if let Some(file) = std::env::var_os("LOBBY_SNAPSHOT").map(std::path::PathBuf::from) {
            let w = window.clone();
            glib::timeout_add_local_once(std::time::Duration::from_secs(2), move || {
                let paintable = gtk::WidgetPaintable::new(Some(&w));
                let snapshot = gtk::Snapshot::new();
                paintable.snapshot(&snapshot, w.width() as f64, w.height() as f64);
                let saved = snapshot.to_node().zip(w.renderer()).map(|(node, r)| r.render_texture(&node, None).save_to_png(&file));
                eprintln!("snapshot: {saved:?}");
                w.close();
            });
        }
    });
    app.run_with_args::<&str>(&[]);
    choice.get()
}

/// Which games the grid shows: one of four pages, by whether they're installed, and the online
/// games Lobby offers (its list, `sources::apps::APPS`: Roblox).
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Installed,
    Library,
    Downloads,
    Online,
}

impl Page {
    const ALL: [(Page, &'static str, &'static str, &'static str); 4] = [
        (Page::Installed, "installed", "Installed", "Games ready to play on this computer"),
        (Page::Library, "library", "Library", "Every game you have: installed, downloaded, and owned in your stores. Searching looks through all of them, and the Online page's too"),
        (Page::Downloads, "downloads", "Downloads", "Downloaded but not installed yet"),
        (Page::Online, "online", "Online", "Free games: hand-picked Flash games, which play in Flashpoint, and Roblox through an app of its own"),
    ];

    fn wants(self, g: &Game) -> bool {
        let online = crate::sources::apps::of_game(g).is_some() || crate::sources::flash::of_game(g).is_some();
        match self {
            Page::Installed => g.kind == Kind::Game,
            // An online game not installed is the Online page's, not something owned (searching
            // finds it here too: `Ui::on_page`).
            Page::Library => matches!(g.kind, Kind::Game | Kind::Download | Kind::WrongSystem) || (g.kind == Kind::Owned && !online),
            Page::Downloads => matches!(g.kind, Kind::Download | Kind::WrongSystem),
            Page::Online => online && matches!(g.kind, Kind::Game | Kind::Owned),
        }
    }
}

/// And where they're from, on any page. Each game is under one: a store's game under its store
/// whoever installed it, else itch.io's, else Flash, else Other.
#[derive(Clone, Copy, PartialEq)]
enum Origin {
    All,
    Steam,
    Epic,
    Gog,
    Amazon,
    Itch,
    Flash,
    Other,
}

impl Origin {
    const ALL: [(Origin, &'static str, &'static str, &'static str); 8] = [
        (Origin::All, "all", "All sources", "Games from everywhere"),
        (Origin::Steam, "steam", "Steam", "Steam's games"),
        (Origin::Epic, "epic", "Epic", "Epic Games Store games: installed by Lobby, Heroic or Lutris, found on your drives, or owned"),
        (Origin::Gog, "gog", "GOG", "GOG's games: installed by Lobby, Heroic or Lutris, found on your drives, or owned"),
        (Origin::Amazon, "amazon", "Amazon", "Amazon Games' games"),
        (Origin::Itch, "itch", "itch.io", "Games downloaded from itch.io"),
        (Origin::Flash, "flash", "Flash", "Flash games: a hand-picked list, and the ones on this computer"),
        (Origin::Other, "other", "Other", "Other launchers (Lutris, Faugus, Steam shortcuts, the app menu, gamefix) and games found on your drives"),
    ];

    fn of(g: &Game) -> Origin {
        let has = |s: &[Source]| g.entries.iter().any(|e| s.contains(&e.source));
        let store = |id: &str| g.entries.iter().any(|e| e.keys.iter().any(|k| matches!(k, Key::Store(s, _) if s == id)));
        if has(&[Source::Steam, Source::SteamElsewhere]) {
            Origin::Steam
        } else if has(&[Source::Epic]) || store("epic") {
            Origin::Epic
        } else if has(&[Source::Gog]) || store("gog") {
            Origin::Gog
        } else if has(&[Source::Amazon]) || store("amazon") {
            Origin::Amazon
        } else if has(&[Source::Itch]) {
            Origin::Itch
        } else if crate::sources::flash::is_flash(g) {
            Origin::Flash
        } else {
            Origin::Other
        }
    }
}

/// The grid's order, kept in ~/.config/lobby/sort.
#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Name,
    Played,
    Playtime,
    Size,
    Added,
}

impl Sort {
    const ALL: [(Sort, &'static str, &'static str); 5] = [(Sort::Name, "name", "Name"), (Sort::Played, "played", "Last played"), (Sort::Playtime, "playtime", "Play time"), (Sort::Size, "size", "Size"), (Sort::Added, "added", "Date added")];

    fn file() -> std::path::PathBuf {
        crate::stores::config_home().join("lobby/sort")
    }

    fn load() -> Sort {
        let saved = std::fs::read_to_string(Self::file()).unwrap_or_default();
        Self::ALL.iter().find(|(_, name, _)| *name == saved.trim()).map_or(Sort::Name, |(s, ..)| *s)
    }

    fn save(self) {
        if let Some((_, name, _)) = Self::ALL.iter().find(|(s, ..)| *s == self) {
            let _ = std::fs::create_dir_all(Self::file().parent().unwrap());
            let _ = std::fs::write(Self::file(), name);
        }
    }
}

/// What the Show menu lets through, kept in ~/.config/lobby/show.json.
#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct Show {
    /// Demos and prologues the account owns but hasn't installed (GOG adds every free one
    /// clicked on its store).
    #[serde(default)]
    demos: bool,
    #[serde(default)]
    favourites_only: bool,
    #[serde(default)]
    hidden: bool,
}

impl Show {
    fn file() -> std::path::PathBuf {
        crate::stores::config_home().join("lobby/show.json")
    }

    fn load() -> Show {
        std::fs::read_to_string(Self::file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(self) {
        let _ = std::fs::create_dir_all(Self::file().parent().unwrap());
        let _ = serde_json::to_string(&self).map(|t| std::fs::write(Self::file(), t));
    }

    fn lets_through(self, g: &Game) -> bool {
        (self.hidden || !g.hidden) && (!self.favourites_only || g.favourite) && (self.demos || g.kind != Kind::Owned || !g.demo())
    }
}

/// Everything a card shows (but what it's sorted by and whether the game runs: those change in
/// place). A card is made again only when this changes: making them all again after every scan
/// blanked the page for a moment and lost a press on Play held meanwhile.
#[derive(PartialEq)]
struct Face {
    name: String,
    kind: Kind,
    from: String,
    cover: Option<String>,
    /// When a cover on this computer was last written: it can be replaced under the same name.
    cover_written: Option<std::time::SystemTime>,
    icon: Option<std::path::PathBuf>,
    hidden: bool,
    favourite: bool,
    coming: bool,
    installing: bool,
    just_installed: bool,
    update: bool,
}

impl Face {
    fn of(ui: &Ui, g: &Game) -> Face {
        let cover = g.cover().map(String::from);
        let just_installed = ui.is_just_installed(&g.id);
        Face {
            name: g.name.clone(),
            kind: g.kind,
            from: origin(g),
            cover_written: cover.as_ref().filter(|c| c.starts_with('/')).and_then(|c| std::fs::metadata(c).ok()?.modified().ok()),
            cover,
            icon: g.icon().map(Path::to_path_buf),
            hidden: g.hidden,
            favourite: g.favourite,
            coming: ui.downloading.borrow().contains(&g.id),
            installing: ui.is_installing(&g.id),
            just_installed,
            update: g.update().is_some() && !just_installed,
        }
    }
}

/// The cards of one row or grid by game id, each with what it shows.
type Cards = RefCell<HashMap<String, (Face, gtk::FlowBoxChild)>>;

/// What a game is sorted by, worked out once per fill.
#[derive(Clone, Copy, Default, PartialEq)]
struct Facts {
    /// Unix times (0: never, not known).
    last: u64,
    since: u64,
    seconds: u64,
    size: Option<u64>,
}

impl Facts {
    fn of(games: &[Game]) -> HashMap<String, Facts> {
        let played = crate::playtime::load();
        let sizes = crate::sizes::known(games);
        games
            .iter()
            .map(|g| {
                let p = crate::playtime::of(&played, g);
                (g.id.clone(), Facts { last: p.last, since: g.since(), seconds: p.seconds(), size: sizes.get(&g.id).copied() })
            })
            .collect()
    }

    /// Lower first.
    fn rank(&self, sort: Sort) -> i64 {
        let newest = |t: u64| -(t as i64);
        match sort {
            Sort::Name => 0,
            Sort::Played => newest(self.last),
            Sort::Playtime => newest(self.seconds),
            Sort::Size => self.size.map_or(1, newest),
            Sort::Added => newest(self.since),
        }
    }

    /// What the card says about it, sorted this way.
    fn text(&self, sort: Sort) -> Option<String> {
        match sort {
            Sort::Name => None,
            Sort::Played => Some(if self.last > 0 { when(self.last) } else { "Not played".into() }),
            Sort::Playtime => Some(if self.seconds > 0 { crate::playtime::text(self.seconds) } else { "Not played".into() }),
            Sort::Size => self.size.map(crate::windows_saves::size_text),
            Sort::Added => (self.since > 0).then(|| match store::now().saturating_sub(self.since) / 86_400 {
                0 => "Added today".into(),
                1 => "Added yesterday".into(),
                _ => format!("Added {}", when(self.since)),
            }),
        }
    }
}

const SCANNING: &str = "Looking for new games…";
/// How many cards Continue playing shows.
const RECENT_SHOWN: usize = 8;

/// What a failed start offers, on its toast and its row.
const FIX_IT: &str = "Fix it";
const TRY_PROTON: &str = "Try another Proton";
const TRY_LESS: &str = "Try with less protection";

/// What a look for running games found.
struct Looked {
    found: HashSet<String>,
    /// Steam games seen showing a picture for the first time in this run.
    newly_shown: Vec<String>,
    steam_log: (u64, u64),
    /// Steam games whose ended run was judged (`starts::judge_steam`).
    judged: Vec<String>,
}

/// Which games are running, and how Steam's ended (reads /proc and Steam's logs: off the main
/// thread). Steam's logs are read for a while after they last grew: `judge_steam` waits for a run
/// to settle.
fn looked_for_running(games: &[Game], shown: HashSet<String>, since: u64, steam_log: (u64, u64)) -> Looked {
    let running = crate::running::find(games);
    let steam_app = |g: &Game| g.entries.iter().filter(|e| e.source == Source::Steam && e.kind != Kind::Owned).flat_map(|e| e.keys.iter()).find_map(|k| if let Key::SteamApp(id) = k { Some(*id) } else { None });
    let newly_shown: Vec<String> = games
        .iter()
        .filter(|g| steam_app(g).is_some() && !shown.contains(&g.id))
        .filter(|g| running.get(&g.id).is_some_and(|pids| pids.iter().any(|&pid| crate::running::shows_window(pid))))
        .map(|g| g.id.clone())
        .collect();
    let logs = crate::sources::Home::find().map(|h| crate::sources::steam::run_logs(&h)).unwrap_or_default();
    let size: u64 = logs.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
    let now = crate::store::now();
    let changed = if size != steam_log.0 { now } else { steam_log.1 };
    let judged = if now.saturating_sub(changed) <= 15 {
        let apps: HashMap<u32, String> = games.iter().filter_map(|g| Some((steam_app(g)?, g.id.clone()))).collect();
        let shown: HashSet<String> = shown.into_iter().chain(newly_shown.iter().cloned()).collect();
        crate::starts::judge_steam(&apps, &logs, since, &shown)
    } else {
        Vec::new()
    };
    Looked { found: running.into_keys().collect(), newly_shown, steam_log: (size, changed), judged }
}

struct Ui {
    window: adw::ApplicationWindow,
    /// How many games show, at the end of the source row.
    count: gtk::Label,
    toasts: adw::ToastOverlay,
    stack: gtk::Stack,
    flow: gtk::FlowBox,
    search: gtk::SearchEntry,
    rescan_button: gtk::Button,
    lib: RefCell<Library>,
    /// The on-screen keyboard for Search (`keyboard`), shown by a controller's A on it.
    keyboard: gtk::Box,
    /// The page a search was started from, to go back to once it's cleared: searching happens in
    /// Library, which has every game. None once a page is pressed.
    searched_from: Cell<Option<Page>>,
    /// Each card's lowercase name and whether its game isn't installed, for sorting (made by fill).
    sort_keys: RefCell<std::collections::HashMap<String, (String, bool)>>,
    /// How many times the cards were made: the other pages' cards, made after, stop when it moves on.
    fills: Cell<u32>,
    /// The games whose cards `fill` hasn't made yet.
    later: RefCell<Vec<Game>>,
    /// The cards made: the grid's and Continue playing's.
    cards: Cards,
    recent_cards: Cards,
    /// Continue playing's games in their order.
    recent_order: RefCell<Vec<String>>,
    page: Cell<Page>,
    origin: Cell<Origin>,
    /// Says what the Online page's games are (`about_online`); only there.
    online_info: gtk::Button,
    /// Downloads whose game is installed (`leftovers::find`, after each scan), and the
    /// Downloads page's banner offering to clean them up.
    leftovers: RefCell<Vec<crate::leftovers::Leftover>>,
    leftover_banner: adw::Banner,
    /// Drives holding games that aren't open (`drives::closed_with_games`), and its banner.
    closed: RefCell<Vec<(crate::drives::Closed, usize)>>,
    closed_banner: adw::Banner,
    /// Windows drives that came up read-only with games on them (`drives::read_only_with_games`).
    read_only_banner: adw::Banner,
    /// What may keep each game's online play from working here (`anticheat::warnings`, after
    /// each scan), for its page.
    online_warnings: RefCell<HashMap<String, Vec<String>>>,
    /// The newest failed start told (a toast for each newer one).
    failures_seen: Cell<u64>,
    /// When the window opened: Steam games started since are watched for a picture.
    opened: u64,
    /// Steam games seen showing a picture in the run going on or just ended.
    steam_shown: RefCell<HashSet<String>>,
    /// The size of Steam's logs of its games, and when it last changed.
    steam_log: Cell<(u64, u64)>,
    /// A game just installed from a download: its download is offered for deleting once the
    /// scan after the install knows it.
    offer_leftover: RefCell<Option<String>>,
    /// The page buttons (Installed, Library, Downloads), for a controller's shoulder buttons.
    pages: RefCell<Vec<gtk::ToggleButton>>,
    /// A controller's way back: the card a page was opened from, focused again when it closes.
    pad_return: RefCell<glib::WeakRef<gtk::Widget>>,
    /// A page is closing (it animates): a move made meanwhile waits for it to be gone.
    pad_closing: Cell<bool>,
    pad_pending: Cell<Option<pad::Action>>,
    /// The source buttons: only sources with games on the page show.
    origins: RefCell<Vec<(Origin, gtk::ToggleButton)>>,
    sort: Cell<Sort>,
    facts: RefCell<HashMap<String, Facts>>,
    /// Each card's line saying what it's sorted by, by game (a game can have two cards: in
    /// Continue playing and in the grid).
    values: RefCell<Vec<(String, gtk::Label)>>,
    /// Continue playing: the games played last, above the grid.
    recent: gtk::FlowBox,
    recent_box: gtk::Box,
    /// Its headings (Online's are "Played" and "Not played yet"), and what scrolls it sideways.
    recent_title: gtk::Label,
    all_title: gtk::Label,
    recent_view: gtk::Viewport,
    /// The recent games shown now (the first few of the page and source picked).
    recent_shown: RefCell<Vec<String>>,
    measuring: Cell<bool>,
    show: Cell<Show>,
    /// The games running now (`running::find`, every 2 s), and the widgets that say so: each
    /// card's badge and Play button, a page's Play button.
    running: RefCell<std::collections::HashSet<String>>,
    run_widgets: RefCell<Vec<(String, Option<gtk::Widget>, glib::WeakRef<gtk::Button>, bool)>>,
    looking_for_running: Cell<bool>,
    scanning: Cell<bool>,
    /// A rescan was asked for during a scan (after an uninstall, say): another runs after it,
    /// since that scan may have read the disk before the change.
    scan_again: Cell<bool>,
    /// Store lists and update checks are being brought up to date in the background.
    refreshing_stores: Cell<bool>,
    /// The bar under the header saying what runs in the background (`show_busy`). Its room is
    /// always kept: sliding it open moved every card down and back (the user asked for this).
    busy: gtk::Box,
    busy_label: gtk::Label,
    busy_spinner: gtk::Spinner,
    free_button: gtk::Button,
    /// Games being installed (one install each at a time), with how far each is: 0 to 100, or
    /// below 0 when the tool doesn't say (unpacking an archive).
    installing: RefCell<Vec<(String, Arc<Mutex<f64>>, &'static str)>>,
    /// The progress bars on the cards of games being installed.
    bars: RefCell<Vec<(String, gtk::ProgressBar)>>,
    /// The game installed last, with its card's "Installed" badge: it stays on the Downloads
    /// page, first, so it doesn't vanish from where it was installed, until it's opened or
    /// another page is picked.
    just_installed: RefCell<Option<(String, Vec<gtk::Widget>)>>,
    /// The refresh button was pressed: what runs is shown at once (`show_busy`).
    busy_asked: Cell<bool>,
    /// Counts `show_busy`'s turns: a wait to show the bar begun in an earlier one is dropped.
    busy_turn: Cell<u32>,
    /// The downloads still coming: no Install yet (`still_downloading`).
    downloading: RefCell<std::collections::HashSet<String>>,
    /// A look for finished downloads under way (it can take a few seconds).
    looking_for_downloads: Cell<bool>,
    /// Asked this time whether Lobby may allow itself sandboxes (Ubuntu's AppArmor: `apparmor`).
    asked_apparmor: Cell<bool>,
    /// Steam's library folders being watched (`watch_steam`), the games installed in them at
    /// the last look, and whether a look is due.
    steam_watch: RefCell<HashMap<std::path::PathBuf, gio::FileMonitor>>,
    steam_installed: RefCell<std::collections::BTreeSet<u32>>,
    steam_looking: Cell<bool>,
    /// The games in Flashpoint (`flashpoint::kept`), and its folders watched for new ones.
    flashpoint_watch: RefCell<Vec<gio::FileMonitor>>,
    flashpoint_games: RefCell<Vec<String>>,
    flashpoint_looking: Cell<bool>,
    /// How many scans have started.
    scans: Cell<u32>,
    /// Games uninstalled, each with `scans` then: a scan begun before may still list it, and
    /// brought its card back.
    uninstalled: RefCell<HashMap<String, u32>>,
    /// Downloads being deleted (None), or deleted, with `scans` then, for the same reason.
    deleting: RefCell<HashMap<std::path::PathBuf, Option<u32>>>,
    /// The game page open now, and what on it follows the work on its game
    /// (`show_page_state`): buttons, with their own words and whether they work when nothing
    /// runs, and its downloads' rows with their Delete button.
    /// Games whose saves were offered back while the window's open (`offer_saves`).
    saves_offered: RefCell<HashSet<String>>,
    open_page: RefCell<Option<(String, glib::WeakRef<adw::Dialog>)>>,
    page_buttons: RefCell<Vec<(String, glib::WeakRef<gtk::Button>, &'static str, bool)>>,
    download_rows: RefCell<Vec<(crate::leftovers::Leftover, glib::WeakRef<adw::ActionRow>, glib::WeakRef<gtk::Button>)>>,
}

fn build(app: &adw::Application) {
    let window = adw::ApplicationWindow::builder().application(app).title("Lobby").default_width(1280).default_height(860).build();
    // The pages, in the middle of the header, as one switch of joined buttons.
    let pages = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).build();
    pages.add_css_class("linked");
    pages.add_css_class("pages");
    let header = adw::HeaderBar::builder().title_widget(&pages).build();
    let add_button = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text("Add a game: pick the program that starts it").build();
    header.pack_start(&add_button);
    let rescan_button = gtk::Button::builder().icon_name("view-refresh-symbolic").tooltip_text("Look for games again (F5)").build();
    header.pack_start(&rescan_button);
    let free_button = gtk::Button::builder().label("Free games").tooltip_text("Games free to keep right now on Epic, GOG and Steam").build();
    free_button.add_css_class("flat");
    header.pack_start(&free_button);
    // The main menu: what's set up once rather than used every day.
    let menu_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    let main_menu = gtk::MenuButton::builder().icon_name("open-menu-symbolic").tooltip_text("Main menu").popover(&gtk::Popover::builder().child(&menu_box).build()).build();
    let menu_item = |label: &str| {
        let b = gtk::Button::builder().label(label).build();
        b.add_css_class("flat");
        b.child().and_downcast::<gtk::Label>().inspect(|l| l.set_xalign(0.0));
        menu_box.append(&b);
        b
    };
    let accounts_button = menu_item("Store Accounts");
    let saves_button = menu_item("Saved Games");
    let places_button = menu_item("Where Lobby Looks");
    let shortcuts_button = menu_item("App Menu Shortcuts");
    let setups_button = menu_item("Windows Setups");
    let protons_button = menu_item("Proton Versions");
    let guide_button = menu_item("How Lobby Works");
    let about_button = menu_item("About Lobby");
    // Gaming mode: the window fills the screen and no desktop answers its window buttons, which
    // a controller can't reach either. Closing it is in the menu instead.
    if crate::gaming_mode() {
        header.set_show_start_title_buttons(false);
        header.set_show_end_title_buttons(false);
        let w = window.clone();
        menu_item("Close Lobby").connect_clicked(move |_| w.close());
    }
    header.pack_end(&main_menu);
    let search = gtk::SearchEntry::builder().placeholder_text("Search games").width_chars(28).build();
    header.pack_end(&search);

    // Sources, as a row of toggle buttons from the left edge; the order, the Show menu and how
    // many games show at the other end.
    let sources = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).valign(gtk::Align::Center).build();
    let online_info = gtk::Button::builder().child(&adw::ButtonContent::builder().icon_name("dialog-information-symbolic").label("About these games").build()).tooltip_text("What these games are and how they play").visible(false).build();
    online_info.add_css_class("flat");
    let count = gtk::Label::builder().margin_end(6).build();
    count.add_css_class("dim-label");
    let sort_names: Vec<&str> = Sort::ALL.iter().map(|(_, _, label)| *label).collect();
    let sort = gtk::DropDown::from_strings(&sort_names);
    sort.set_tooltip_text(Some("Order of the games"));
    sort.set_valign(gtk::Align::Center);
    sort.add_css_class("flat");
    let show_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    let show_menu = gtk::MenuButton::builder().label("Show").tooltip_text("Demos, favourites and hidden games").popover(&gtk::Popover::builder().child(&show_box).build()).build();
    show_menu.add_css_class("flat");
    let end = gtk::Box::builder().spacing(6).valign(gtk::Align::Center).build();
    end.append(&count);
    end.append(&sort);
    end.append(&show_menu);
    let filters = gtk::CenterBox::builder().start_widget(&sources).end_widget(&end).margin_top(6).margin_bottom(6).build();
    filters.add_css_class("filters");
    // Under the header while a scan or the store check runs: the first scan after a restart
    // walks every drive's game folders (75 s here), and new games show only after it.
    let busy_label = gtk::Label::new(None);
    busy_label.add_css_class("dim-label");
    let busy_spinner = gtk::Spinner::new();
    let busy = gtk::Box::builder().spacing(10).halign(gtk::Align::Center).margin_top(6).margin_bottom(6).opacity(0.0).build();
    busy.append(&busy_spinner);
    busy.append(&busy_label);
    // Its height kept when empty, from a line of text.
    busy_label.set_label(" ");

    let flow = gtk::FlowBox::builder()
        .valign(gtk::Align::Start)
        .homogeneous(true)
        .min_children_per_line(2)
        .max_children_per_line(30)
        .column_spacing(18)
        .row_spacing(18)
        .selection_mode(gtk::SelectionMode::None)
        .activate_on_single_click(true)
        .margin_top(12)
        .margin_bottom(24)
        .margin_start(18)
        .margin_end(18)
        .halign(gtk::Align::Start)
        .build();
    // Continue playing: one row of cards, scrolling sideways when there are more.
    let recent = gtk::FlowBox::builder()
        .min_children_per_line(RECENT_SHOWN as u32)
        .max_children_per_line(RECENT_SHOWN as u32)
        .column_spacing(18)
        .selection_mode(gtk::SelectionMode::None)
        .activate_on_single_click(true)
        .halign(gtk::Align::Start)
        .build();
    let recent_view = gtk::Viewport::builder().child(&recent).build();
    let recent_scroll = gtk::ScrolledWindow::builder().child(&recent_view).vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::Automatic).propagate_natural_height(true).build();
    // The headings start where the covers do: the cards have 6 px of padding.
    let recent_title = gtk::Label::builder().label("Continue playing").xalign(0.0).margin_start(6).build();
    recent_title.add_css_class("title-4");
    let all_title = gtk::Label::builder().label("All games").xalign(0.0).margin_top(12).margin_start(6).build();
    all_title.add_css_class("title-4");
    let recent_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(18).margin_start(18).margin_end(18).visible(false).build();
    recent_box.append(&recent_title);
    recent_box.append(&recent_scroll);
    recent_box.append(&all_title);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    column.append(&recent_box);
    column.append(&flow);
    let scrolled = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&column).vexpand(true).build();
    // As many columns as fit, packed from the left like Continue playing above: a FlowBox
    // allowed more columns than fit spreads the space left over between them.
    let fit = flow.clone();
    scrolled.hadjustment().connect_page_size_notify(move |a| {
        // A card is 180 px plus 6 px padding each side, then the spacing; the margins are 18.
        let columns = ((a.page_size() as i32 - 36 + 18) / (192 + 18)).max(2) as u32;
        if fit.max_children_per_line() != columns {
            let fit = fit.clone();
            glib::idle_add_local_once(move || fit.set_max_children_per_line(columns));
        }
    });

    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    let loading = adw::StatusPage::builder().title("Looking for your games").description("Steam, Heroic, Lutris, Faugus, your app menu, and the games folders on every drive.").build();
    let spinner = gtk::Spinner::builder().spinning(true).width_request(48).height_request(48).halign(gtk::Align::Center).build();
    loading.set_child(Some(&spinner));
    let empty = adw::StatusPage::builder().icon_name("edit-find-symbolic").title("No games here").description("Try another filter, or a different search.").build();
    stack.add_named(&loading, Some("loading"));
    stack.add_named(&scrolled, Some("games"));
    stack.add_named(&empty, Some("empty"));

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.add_top_bar(&filters);
    toolbar.add_top_bar(&busy);
    let leftover_banner = adw::Banner::builder().button_label("Clean up…").revealed(false).build();
    toolbar.add_top_bar(&leftover_banner);
    let closed_banner = adw::Banner::builder().use_markup(false).button_label("Open").revealed(false).build();
    toolbar.add_top_bar(&closed_banner);
    let read_only_banner = adw::Banner::builder().use_markup(false).button_label("How to fix…").revealed(false).build();
    toolbar.add_top_bar(&read_only_banner);
    // What most games need that this computer lacks (`programs`): Steam, curl, 7-Zip ...
    let missing = crate::programs::missing().into_iter().filter(|p| p.essential).collect::<Vec<_>>();
    let steam = crate::programs::steam_missing();
    let mut names: Vec<&str> = steam.iter().map(|_| "Steam").chain(missing.iter().map(|p| p.name)).collect();
    let missing_banner = adw::Banner::builder().button_label("How to fix…").revealed(!names.is_empty()).build();
    if let Some(last) = names.pop() {
        let list = if names.is_empty() { last.to_string() } else { format!("{} and {last}", names.join(", ")) };
        missing_banner.set_title(&format!("Games may not start: {list} {} installed", if names.is_empty() { "isn't" } else { "aren't" }));
    }
    toolbar.add_top_bar(&missing_banner);
    toolbar.set_content(Some(&stack));
    let keyboard = gtk::Box::builder().visible(false).build();
    keyboard.add_css_class("keyboard");
    toolbar.add_bottom_bar(&keyboard);
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&toolbar));
    window.set_content(Some(&toasts));

    let ui = Rc::new(Ui { window: window.clone(), count, toasts, stack, flow: flow.clone(), search: search.clone(), rescan_button: rescan_button.clone(), lib: RefCell::new(Library::load().unwrap_or_default()), keyboard: keyboard.clone(), searched_from: Cell::new(None), sort_keys: RefCell::default(), fills: Cell::new(0), later: RefCell::default(), cards: RefCell::default(), recent_cards: RefCell::default(), recent_order: RefCell::default(), busy_asked: Cell::new(false), busy_turn: Cell::new(0), page: Cell::new(Page::Installed), origin: Cell::new(Origin::All), online_info: online_info.clone(), leftovers: RefCell::default(), leftover_banner: leftover_banner.clone(), closed: RefCell::default(), closed_banner: closed_banner.clone(), read_only_banner: read_only_banner.clone(), online_warnings: RefCell::default(), failures_seen: Cell::new(crate::store::now()), opened: crate::store::now(), steam_shown: RefCell::default(), steam_log: Cell::new((0, 0)), offer_leftover: RefCell::default(), pages: RefCell::default(), pad_return: RefCell::default(), pad_closing: Cell::new(false), pad_pending: Cell::new(None), origins: RefCell::default(), sort: Cell::new(Sort::load()), facts: RefCell::default(), values: RefCell::default(), recent: recent.clone(), recent_box: recent_box.clone(), recent_title: recent_title.clone(), all_title: all_title.clone(), recent_view: recent_view.clone(), recent_shown: RefCell::default(), measuring: Cell::new(false), show: Cell::new(Show::load()), running: RefCell::default(), run_widgets: RefCell::default(), looking_for_running: Cell::new(false), scanning: Cell::new(false), scan_again: Cell::new(false), refreshing_stores: Cell::new(false), free_button: free_button.clone(), installing: RefCell::default(), bars: RefCell::default(), just_installed: RefCell::default(), downloading: RefCell::default(), looking_for_downloads: Cell::new(false), asked_apparmor: Cell::new(false), steam_watch: RefCell::default(), steam_installed: RefCell::default(), steam_looking: Cell::new(false), flashpoint_watch: RefCell::default(), flashpoint_games: RefCell::default(), flashpoint_looking: Cell::new(false), scans: Cell::new(0), uninstalled: RefCell::default(), deleting: RefCell::default(), saves_offered: RefCell::default(), open_page: RefCell::default(), page_buttons: RefCell::default(), download_rows: RefCell::default(), busy, busy_label, busy_spinner });

    let mut group: Option<gtk::ToggleButton> = None;
    for (page, name, label, tip) in Page::ALL {
        let button = gtk::ToggleButton::builder().label(label).tooltip_text(tip).name(name).build();
        if let Some(first) = &group {
            button.set_group(Some(first));
        } else {
            button.set_active(true);
            group = Some(button.clone());
        }
        let u = ui.clone();
        button.connect_toggled(move |b| {
            if b.is_active() {
                u.page.set(page);
                u.searched_from.set(None);
                // There, what isn't installed is grey, downloads too.
                if page == Page::Library { u.flow.add_css_class("library") } else { u.flow.remove_css_class("library") }
                u.make_cards_for_page();
                if page != Page::Downloads {
                    u.forget_installed();
                }
                u.refilter();
            }
        });
        pages.append(&button);
        ui.pages.borrow_mut().push(button);
    }
    let mut group: Option<gtk::ToggleButton> = None;
    for (origin, name, label, tip) in Origin::ALL {
        let button = gtk::ToggleButton::builder().label(label).tooltip_text(tip).name(name).build();
        button.add_css_class("flat");
        button.add_css_class("source");
        if let Some(first) = &group {
            button.set_group(Some(first));
        } else {
            button.set_active(true);
            group = Some(button.clone());
        }
        let u = ui.clone();
        button.connect_toggled(move |b| {
            if b.is_active() {
                u.origin.set(origin);
                u.refilter();
            }
        });
        sources.append(&button);
        ui.origins.borrow_mut().push((origin, button));
    }
    sources.append(&online_info);
    let u = ui.clone();
    online_info.connect_clicked(move |_| u.about_online());

    let u = ui.clone();
    flow.set_filter_func(move |child| u.lib.borrow().games.iter().find(|g| g.id == child.widget_name()).is_some_and(|g| u.shows(g) && !u.above(g)));
    // Played games on Online wrap in as many columns as the grid.
    let u = ui.clone();
    flow.connect_max_children_per_line_notify(move |_| u.lay_out_recent());
    let u = ui.clone();
    flow.set_sort_func(move |a, b| {
        // Each card's name and whether it's only owned, worked out once per fill (`sort_keys`):
        // looking them up in the library on every comparison was a quarter of a second at start.
        let keys = u.sort_keys.borrow();
        let lib = u.lib.borrow();
        let key = |c: &gtk::FlowBoxChild| {
            let id = c.widget_name();
            keys.get(id.as_str()).cloned().unwrap_or_else(|| lib.games.iter().find(|g| g.id == id).map(|g| (g.name.to_lowercase(), g.kind != Kind::Game)).unwrap_or_default())
        };
        let first = |c: &gtk::FlowBoxChild| !u.is_just_installed(&c.widget_name());
        // By name, in Library: installed games before the rest.
        let sort = u.sort.get();
        let facts = u.facts.borrow();
        let rank = |c: &gtk::FlowBoxChild| facts.get(c.widget_name().as_str()).map_or(i64::MAX, |f| f.rank(sort));
        let ((name_a, owned_a), (name_b, owned_b)) = (key(a), key(b));
        (first(a), sort == Sort::Name && owned_a, rank(a), name_a).cmp(&(first(b), sort == Sort::Name && owned_b, rank(b), name_b)).into()
    });
    let u = ui.clone();
    flow.connect_child_activated(move |_, child| {
        u.details(&child.widget_name());
    });
    // The Show menu's switches.
    let shown = ui.show.get();
    for (label, on, set) in [
        ("Demos and prologues not installed", shown.demos, (|s: &mut Show, v| s.demos = v) as fn(&mut Show, bool)),
        ("Only favourites", shown.favourites_only, |s, v| s.favourites_only = v),
        ("Hidden games", shown.hidden, |s, v| s.hidden = v),
    ] {
        let check = gtk::CheckButton::builder().label(label).active(on).build();
        let u = ui.clone();
        check.connect_toggled(move |c| {
            let mut s = u.show.get();
            set(&mut s, c.is_active());
            s.save();
            u.show.set(s);
            u.refilter();
        });
        show_box.append(&check);
    }
    let u = ui.clone();
    recent.connect_child_activated(move |_, child| {
        u.details(&child.widget_name());
    });
    let u = ui.clone();
    recent.set_sort_func(move |a, b| {
        if u.page.get() == Page::Online {
            let facts = u.facts.borrow();
            let last = |c: &gtk::FlowBoxChild| std::cmp::Reverse(facts.get(c.widget_name().as_str()).map_or(0, |f| f.last));
            return last(a).cmp(&last(b)).into();
        }
        let order = u.recent_order.borrow();
        let at = |c: &gtk::FlowBoxChild| order.iter().position(|id| *id == c.widget_name());
        at(a).cmp(&at(b)).into()
    });
    let u = ui.clone();
    recent.set_filter_func(move |child| u.recent_shown.borrow().iter().any(|id| *id == child.widget_name()));
    sort.set_selected(Sort::ALL.iter().position(|(s, ..)| *s == ui.sort.get()).unwrap_or(0) as u32);
    let u = ui.clone();
    sort.connect_selected_notify(move |d| {
        let Some((s, ..)) = Sort::ALL.get(d.selected() as usize) else { return };
        u.sort.set(*s);
        s.save();
        u.resort();
    });
    // Starting a search looks through every game, in Library, and every source: a game under another source than the one
    // pressed was hidden from it (Borderlands 4, set up by gamefix so under Other, searched with
    // Steam pressed), and one on another page took a search on each. A source or a page pressed
    // while searching still narrows it.
    let u = ui.clone();
    let searching = Cell::new(false);
    search.connect_search_changed(move |s| {
        let now = !s.text().trim().is_empty();
        if now && !searching.get() && u.origin.get() != Origin::All {
            if let Some((_, b)) = u.origins.borrow().iter().find(|(o, _)| *o == Origin::All) {
                b.set_active(true);
            }
        }
        if now && !searching.get() {
            let from = u.page.get();
            u.press_page(Page::Library);
            u.searched_from.set(Some(from));
        } else if let (false, Some(page)) = (now, u.searched_from.get()) {
            u.press_page(page);
        }
        searching.set(now);
        u.refilter();
    });
    // Typing anywhere searches. Not while rendering a snapshot: keys typed elsewhere would land
    // here if the window takes focus.
    if std::env::var_os("LOBBY_SNAPSHOT").is_none() {
        search.set_key_capture_widget(Some(&window));
    }
    let u = Rc::downgrade(&ui);
    keyboard::fill(&ui.keyboard, move |key| {
        if let Some(u) = u.upgrade() {
            u.type_key(key);
        }
    });
    let u = ui.clone();
    rescan_button.connect_clicked(move |_| u.refresh());
    let u = ui.clone();
    ui.leftover_banner.connect_button_clicked(move |_| u.clean_up());
    let u = ui.clone();
    closed_banner.connect_button_clicked(move |_| u.open_drives());
    let owner = ui.window.clone();
    read_only_banner.connect_button_clicked(move |_| {
        let dialog = adw::AlertDialog::new(Some("A Windows drive can only be read"), Some(crate::drives::READ_ONLY_WHY));
        dialog.add_response("ok", "OK");
        dialog.present(Some(&owner));
    });
    ui.self_update();
    ui.offer_proton();
    let u = ui.clone();
    missing_banner.connect_button_clicked(move |_| u.explain_missing(&missing, steam.as_deref()));
    let u = Rc::downgrade(&ui);
    glib::timeout_add_seconds_local(10, move || {
        let Some(u) = u.upgrade() else { return glib::ControlFlow::Break };
        if !u.downloading.borrow().is_empty() && !u.looking_for_downloads.replace(true) {
            u.look_for_finished_downloads();
        }
        glib::ControlFlow::Continue
    });
    // Which games are running, while the window is open (reading /proc: a few ms).
    let u = Rc::downgrade(&ui);
    glib::timeout_add_seconds_local(2, move || {
        let Some(u) = u.upgrade() else { return glib::ControlFlow::Break };
        if u.window.is_visible() {
            u.look_for_running();
        }
        glib::ControlFlow::Continue
    });
    let (u, m) = (ui.clone(), main_menu.clone());
    accounts_button.connect_clicked(move |_| {
        m.popdown();
        u.accounts();
    });
    let (u, m) = (ui.clone(), main_menu.clone());
    saves_button.connect_clicked(move |_| {
        m.popdown();
        u.saved_games(None);
    });
    let (u, m) = (ui.clone(), main_menu.clone());
    protons_button.connect_clicked(move |_| {
        m.popdown();
        u.proton_versions(None);
    });
    let u = ui.clone();
    free_button.connect_clicked(move |_| u.free_games());
    let (u, m) = (ui.clone(), main_menu.clone());
    places_button.connect_clicked(move |_| {
        m.popdown();
        u.places();
    });
    let (u, m) = (ui.clone(), main_menu.clone());
    setups_button.connect_clicked(move |_| {
        m.popdown();
        u.windows_setups();
    });
    let (u, m) = (ui.clone(), main_menu.clone());
    shortcuts_button.connect_clicked(move |_| {
        m.popdown();
        u.windows_shortcuts();
    });
    let (u, m) = (ui.clone(), main_menu.clone());
    guide_button.connect_clicked(move |_| {
        m.popdown();
        u.guide(false);
    });
    let (u, m) = (ui.clone(), main_menu.clone());
    about_button.connect_clicked(move |_| {
        m.popdown();
        u.about();
    });
    let u = ui.clone();
    add_button.connect_clicked(move |_| u.pick_game());
    // A folder dropped on the window: looked in from now on; a file: added as a game.
    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let u = ui.clone();
    drop.connect_drop(move |_, value, _, _| {
        let Ok(files) = value.get::<gdk::FileList>() else { return false };
        let (folders, programs): (Vec<std::path::PathBuf>, Vec<std::path::PathBuf>) = files.files().iter().filter_map(|f| f.path()).partition(|p| p.is_dir());
        if !programs.is_empty() {
            u.add_games(&programs);
        }
        if !folders.is_empty() {
            u.add_places(&folders);
        }
        !(folders.is_empty() && programs.is_empty())
    });
    window.add_controller(drop);

    let action = gio::SimpleAction::new("search", None);
    let s = search.clone();
    action.connect_activate(move |_, _| {
        s.grab_focus();
    });
    window.add_action(&action);
    let action = gio::SimpleAction::new("rescan", None);
    let u = ui.clone();
    action.connect_activate(move |_, _| u.refresh());
    window.add_action(&action);

    // The saved library shows at once; a scan then brings it up to date.
    if ui.lib.borrow().games.is_empty() {
        ui.stack.set_visible_child_name("loading");
    } else {
        ui.fill();
    }
    ui.rescan();
    window.present();
    snapshot_for_checking(&ui);
    UI.with(|u| *u.borrow_mut() = Some(ui.clone()));
    // The mouse moving (a few pixels: GTK also reports motion when the window changes under a
    // still pointer) ends a controller's outline.
    let motion = gtk::EventControllerMotion::new();
    let (w, last) = (window.clone(), Cell::new(None::<(f64, f64)>));
    motion.connect_motion(move |_, x, y| {
        if let Some((lx, ly)) = last.replace(Some((x, y))) {
            if w.has_css_class("using-pad") && ((x - lx).abs() > 4.0 || (y - ly).abs() > 4.0) {
                w.remove_css_class("using-pad");
            }
        }
    });
    window.add_controller(motion);
    // Controllers, read by a thread of their own; acted on here. Scrolling sends a step every
    // few milliseconds: only one waits at a time, or a busy window falls behind and a button
    // pressed after scrolling comes seconds late.
    static SCROLL_WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    pad::watch(|action| {
        if matches!(action, pad::Action::Scroll(_)) && SCROLL_WAITING.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        glib::MainContext::default().invoke(move || {
            if matches!(action, pad::Action::Scroll(_)) {
                SCROLL_WAITING.store(false, std::sync::atomic::Ordering::SeqCst);
            }
            if let Some(ui) = UI.with(|u| u.borrow().clone()) {
                ui.pad(action);
            }
        });
    });
    if CLAIM_PENDING.with(|p| p.replace(false)) {
        ui.claim_unclaimed();
    }
    if std::env::var_os("LOBBY_SNAPSHOT").is_none() {
        // Proton's anti-cheat runtimes, once (27 KB and 9 MB).
        gio::spawn_blocking(|| {
            if let Err(e) = crate::anticheat::fetch_runtimes() {
                crate::log::line(&e);
            }
        });
        // The daily look for new free games, unless it was turned off.
        glib::spawn_future_local(async {
            if let Ok(Err(e)) = gio::spawn_blocking(crate::free::keep_daily_check).await {
                crate::log::line(&format!("daily check: {e}"));
            }
        });
    }
}

/// LOBBY_SNAPSHOT_SLOW=scan=<ms>,uninstall=<ms>,delete=<ms>: a checking run's slow drive. Off the
/// window's thread only.
fn slow_for_checking(what: &str) {
    if std::env::var_os("LOBBY_SNAPSHOT").is_none() {
        return;
    }
    let slow = std::env::var("LOBBY_SNAPSHOT_SLOW").unwrap_or_default();
    if let Some(ms) = slow.split(',').filter_map(|s| s.split_once('=')).find(|(w, _)| *w == what).and_then(|(_, ms)| ms.parse().ok()) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

/// For checking how the window looks without a screenshot of the desktop: with
/// LOBBY_SNAPSHOT=<file.png> the window renders itself into that file once the scan is done
/// and covers have had time to load (LOBBY_SNAPSHOT_DETAILS=<game id> opens that game's page
/// first, LOBBY_SNAPSHOT_PICKER=<game id> its cover picker, LOBBY_SNAPSHOT_SEARCH=<text>
/// searches, LOBBY_SNAPSHOT_FILTER=<n> picks a filter, LOBBY_SNAPSHOT_INSTALLED=<game id>
/// shows that game as just installed, LOBBY_SNAPSHOT_ACCOUNTS=1 the accounts,
/// LOBBY_SNAPSHOT_SIGNIN=epic|gog a store's sign-in page, LOBBY_SNAPSHOT_UNINSTALL=<game id>
/// the question before uninstalling it, LOBBY_SNAPSHOT_FREE=1 the free games,
/// LOBBY_SNAPSHOT_CLAIM=<title> a free game's claim page, LOBBY_SNAPSHOT_SCROLL=proton|controller|protection|saves
/// scrolls a game's page to its Proton, Protection or Saves),
/// then quits.
fn snapshot_for_checking(ui: &Rc<Ui>) {
    let Some(file) = std::env::var_os("LOBBY_SNAPSHOT").map(std::path::PathBuf::from) else { return };
    let u = ui.clone();
    glib::spawn_future_local(async move {
        while u.scanning.get() {
            glib::timeout_future(std::time::Duration::from_millis(200)).await;
        }
        // LOBBY_SNAPSHOT_PAGE=installed|library|downloads|online, LOBBY_SNAPSHOT_SOURCE=steam|epic|gog|
        // amazon|itch|flash|other: pressed as the user would.
        if let Ok(name) = std::env::var("LOBBY_SNAPSHOT_PAGE") {
            let pages = u.window.content().and_then(|c| find_named(&c, &name)).and_downcast::<gtk::ToggleButton>();
            pages.inspect(|b| b.set_active(true));
        }
        // LOBBY_SNAPSHOT_SHOW=demos,favourites,hidden: the Show menu's switches (not saved).
        if let Ok(on) = std::env::var("LOBBY_SNAPSHOT_SHOW") {
            u.show.set(Show { demos: on.contains("demos"), favourites_only: on.contains("favourites"), hidden: on.contains("hidden") });
            u.refilter();
        }
        // LOBBY_SNAPSHOT_SORT=name|played|playtime|size|added.
        if let Some(i) = std::env::var("LOBBY_SNAPSHOT_SORT").ok().and_then(|n| Sort::ALL.iter().position(|(_, name, _)| *name == n)) {
            if let Some(d) = u.window.content().and_then(|c| find_type::<gtk::DropDown>(&c)) {
                d.set_selected(i as u32);
            }
            while u.measuring.get() {
                glib::timeout_future(std::time::Duration::from_millis(200)).await;
            }
        }
        if let Ok(name) = std::env::var("LOBBY_SNAPSHOT_SOURCE") {
            if let Some((_, b)) = u.origins.borrow().iter().find(|(_, b)| b.widget_name() == name) {
                b.set_active(true);
            }
        }
        // Typed after the source is pressed, as the user would.
        if let Ok(text) = std::env::var("LOBBY_SNAPSHOT_SEARCH") {
            u.search.set_text(&text);
        }
        if let Ok(id) = std::env::var("LOBBY_SNAPSHOT_INSTALLED") {
            u.just_installed.replace(Some((id, Vec::new())));
            u.fill();
        }
        // LOBBY_SNAPSHOT_REFILL=<px>: the library scrolled down that far, then filled again as
        // after a scan; where it ends up goes to stderr.
        if let Some(px) = std::env::var("LOBBY_SNAPSHOT_REFILL").ok().and_then(|p| p.parse::<f64>().ok()) {
            if let Some(adj) = u.flow.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>().map(|s| s.vadjustment()) {
                adj.set_value(px);
                glib::timeout_future(std::time::Duration::from_millis(500)).await;
                eprintln!("refill: scrolled to {:.0} before", adj.value());
                u.fill();
                glib::timeout_future(std::time::Duration::from_millis(1500)).await;
                eprintln!("refill: scrolled to {:.0} after", adj.value());
            }
        }
        // LOBBY_SNAPSHOT_CHANGES=1: the library changed in memory (never saved) and filled again
        // as after a scan: says which cards were made again, and whether the rest stayed.
        if std::env::var_os("LOBBY_SNAPSHOT_CHANGES").is_some() {
            while u.scanning.get() || !u.later.borrow().is_empty() {
                glib::timeout_future(std::time::Duration::from_millis(200)).await;
            }
            u.check_changes();
        }
        // LOBBY_SNAPSHOT_SCROLLS=<px>,<px>...: the library scrolled to each in turn, 0.6 s apart.
        if let Ok(steps) = std::env::var("LOBBY_SNAPSHOT_SCROLLS") {
            if let Some(adj) = u.flow.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>().map(|s| s.vadjustment()) {
                for px in steps.split(',').filter_map(|p| p.parse::<f64>().ok()) {
                    adj.set_value(px);
                    glib::timeout_future(std::time::Duration::from_millis(600)).await;
                    eprintln!("scrolled to {:.0} of {:.0}", adj.value(), adj.upper());
                }
            }
        }
        if std::env::var_os("LOBBY_SNAPSHOT_ACCOUNTS").is_some() {
            u.accounts();
        }
        // LOBBY_SNAPSHOT_BUSY=1: the bar a long scan shows (the snapshot waits for the scan).
        if std::env::var_os("LOBBY_SNAPSHOT_BUSY").is_some() {
            u.busy_label.set_label(SCANNING);
            u.set_busy_shown(true);
            glib::timeout_future(std::time::Duration::from_secs(1)).await;
        }
        // LOBBY_SNAPSHOT_MOVE_STEAM=<id>: what Play asks for a game in a Steam library Steam
        // doesn't use (the question only: the snapshot is taken with it open).
        if let Ok(id) = std::env::var("LOBBY_SNAPSHOT_MOVE_STEAM") {
            if let Some((folder, appid)) = u.game(&id).as_ref().and_then(stray_steam_copy) {
                u.move_into_steam(&id, folder, appid, true);
                glib::timeout_future(std::time::Duration::from_secs(3)).await;
            }
        }
        // LOBBY_SNAPSHOT_MOVE=<id>: where Move… offers to put it.
        if let Ok(id) = std::env::var("LOBBY_SNAPSHOT_MOVE") {
            u.move_game(&id);
            glib::timeout_future(std::time::Duration::from_secs(3)).await;
        }
        // The page itself as WebKit draws it (<file>.page.png): some pages don't show in the
        // window's snapshot.
        if let Some(store) = std::env::var("LOBBY_SNAPSHOT_SIGNIN").ok().and_then(|s| Store::from_id(&s)) {
            // None: Lobby asked first (Ubuntu's permission); the window shows the question.
            let web = u.sign_in(store);
            let page = file.with_extension("page.png");
            glib::timeout_future(std::time::Duration::from_secs(8)).await;
            if let Some(web) = web {
                web.snapshot(webkit6::SnapshotRegion::Visible, webkit6::SnapshotOptions::NONE, gio::Cancellable::NONE, move |r| {
                    eprintln!("page snapshot: {:?}", r.map(|t| t.save_to_png(&page)));
                });
            }
        }
        // The downloads of installed games are found after the scan: a page's row and the
        // clean-up list need them (LOBBY_SNAPSHOT_CLEANUP=1 opens the list).
        if std::env::var_os("LOBBY_SNAPSHOT_DETAILS").is_some() || std::env::var_os("LOBBY_SNAPSHOT_CLEANUP").is_some() {
            for _ in 0..150 {
                if !u.leftovers.borrow().is_empty() && !u.online_warnings.borrow().is_empty() {
                    break;
                }
                glib::timeout_future(std::time::Duration::from_millis(200)).await;
            }
        }
        if std::env::var_os("LOBBY_SNAPSHOT_CLEANUP").is_some() {
            u.clean_up();
        }
        // LOBBY_SNAPSHOT_ABOUT=1: the About page.
        if std::env::var_os("LOBBY_SNAPSHOT_ABOUT").is_some() {
            u.about();
        }
        // LOBBY_SNAPSHOT_REPORT=<id>: its Report a problem.
        if let Ok(id) = std::env::var("LOBBY_SNAPSHOT_REPORT") {
            u.report_problem(&id);
        }
        // LOBBY_SNAPSHOT_PROTONS=<id>: its Try another Proton.
        if let Ok(id) = std::env::var("LOBBY_SNAPSHOT_PROTONS") {
            u.try_proton(&id, Rc::default());
        }
        // LOBBY_SNAPSHOT_FIX=<id>: presses Fix on that game (only ever with a test HOME).
        if let Ok(id) = std::env::var("LOBBY_SNAPSHOT_FIX") {
            u.fix_game(&id, Rc::default());
        }
        if let Ok(id) = std::env::var("LOBBY_SNAPSHOT_DETAILS") {
            u.details(&id);
        }
        if let Some((id, details)) = std::env::var("LOBBY_SNAPSHOT_UNINSTALL").ok().and_then(|id| Some((id.clone(), u.details(&id)?))) {
            u.ask_uninstall(&id, &details);
        }
        // LOBBY_SNAPSHOT_LESS=<anything>, with LOBBY_SNAPSHOT_FAILED=<id>: its "less protection".
        if let Some(id) = std::env::var_os("LOBBY_SNAPSHOT_LESS").and(std::env::var("LOBBY_SNAPSHOT_FAILED").ok()) {
            u.try_less_protection(&id, Rc::default());
        }
        // LOBBY_SNAPSHOT_NEED=1: the question before installing what a game needs.
        if std::env::var_os("LOBBY_SNAPSHOT_NEED").is_some() {
            let u2 = u.clone();
            glib::spawn_future_local(async move {
                u2.ask_install_need("Underground Exterminator", "Java 25", Some("62 MB")).await;
            });
        }
        if std::env::var_os("LOBBY_SNAPSHOT_PLACES").is_some() {
            u.places();
        }
        // LOBBY_SNAPSHOT_READ_ONLY=1: the read-only bar's "How to fix…".
        if std::env::var_os("LOBBY_SNAPSHOT_READ_ONLY").is_some() {
            u.read_only_banner.emit_by_name::<()>("button-clicked", &[]);
        }
        if std::env::var_os("LOBBY_SNAPSHOT_SHORTCUTS").is_some() {
            u.windows_shortcuts();
        }
        // LOBBY_SNAPSHOT_SAVES=<id or 1>: Saved games, with that game's backups open.
        if let Ok(id) = std::env::var("LOBBY_SNAPSHOT_SAVES") {
            u.saved_games(Some(id));
        }
        if std::env::var_os("LOBBY_SNAPSHOT_SETUPS").is_some() {
            u.windows_setups();
        }
        let searching = std::env::var_os("LOBBY_SNAPSHOT_DRIVES").is_some();
        if searching {
            u.search_drives();
        }
        if std::env::var_os("LOBBY_SNAPSHOT_FREE").is_some() {
            u.free_games();
        }
        // LOBBY_SNAPSHOT_PRESS=<label>@<game>,...: presses those buttons of the free games' cards
        // (give it an XDG_DATA_HOME of its own: what's dismissed is saved).
        if let Ok(presses) = std::env::var("LOBBY_SNAPSHOT_PRESS") {
            for press in presses.split(',') {
                glib::timeout_future(std::time::Duration::from_secs(4)).await;
                let (label, game) = press.split_once('@').unwrap_or_default();
                fn find(w: &gtk::Widget, label: &str, game: &str, inside: bool) -> Option<gtk::Button> {
                    let inside = inside || w.is::<gtk::FlowBoxChild>() && w.tooltip_text().is_some_and(|t| t == game);
                    if let Some(b) = w.downcast_ref::<gtk::Button>().filter(|b| inside && b.label().is_some_and(|l| l == label)) {
                        return Some(b.clone());
                    }
                    let mut child = w.first_child();
                    while let Some(c) = child {
                        if let Some(b) = find(&c, label, game, inside) {
                            return Some(b);
                        }
                        child = c.next_sibling();
                    }
                    None
                }
                let button = find(u.window.upcast_ref(), label, game, false);
                eprintln!("press: {label} on {game}: {}", if button.is_some() { "pressed" } else { "no such button" });
                if let Some(b) = button {
                    b.emit_clicked();
                }
            }
            glib::timeout_future(std::time::Duration::from_secs(1)).await;
            eprintln!("press: the header says {:?}", u.free_button.label().unwrap_or_default());
        }
        if let Ok(script) = std::env::var("LOBBY_SNAPSHOT_DO") {
            u.do_for_checking(&script).await;
        }
        if std::env::var_os("LOBBY_SNAPSHOT_REFRESH").is_some() {
            u.rescan_button.emit_clicked();
        }
        // LOBBY_SNAPSHOT_CLAIM=<title>: that free game's claim page (signed in; nothing is
        // pressed), also saved as WebKit draws it (<out>.page.png).
        let claiming = std::env::var("LOBBY_SNAPSHOT_CLAIM").ok();
        if let Some(title) = &claiming {
            let t = title.clone();
            let games = gio::spawn_blocking(move || crate::free::list().unwrap_or_default().into_iter().filter(|g| t.split(',').any(|w| w == g.title)).collect::<Vec<_>>()).await.unwrap_or_default();
            let (gog, games): (Vec<_>, Vec<_>) = games.into_iter().partition(|g| matches!(g.claim, crate::free::Claim::GogGiveaway(_)));
            if let Some(g) = gog.into_iter().next() {
                u.claim_gog(g);
                glib::timeout_future(std::time::Duration::from_secs(25)).await;
            }
            if let Some(web) = u.claim(games) {
                glib::timeout_future(std::time::Duration::from_secs(35)).await;
                // LOBBY_SNAPSHOT_PRESS_ORDER=1: also presses Epic's order button (it really
                // claims), for seeing what Epic answers when an order fails.
                if std::env::var_os("LOBBY_SNAPSHOT_PRESS_ORDER").is_some() {
                    let js = "(() => { const b = [...document.querySelectorAll('button')].find((b) => /add to library|place order/i.test(b.innerText)); if (b) { b.click(); return 'pressed: ' + b.innerText; } return 'no order button'; })()";
                    web.evaluate_javascript(js, None, None, gio::Cancellable::NONE, |r| crate::log::line(&format!("claim (test): {}", r.map(|v| v.to_str().to_string()).unwrap_or_else(|e| e.to_string()))));
                    glib::timeout_future(std::time::Duration::from_secs(5)).await;
                    // Epic's "Right of Withdrawal Information" (UK/EU) comes first: I accept.
                    let js = "(() => { const b = [...document.querySelectorAll('button')].find((b) => /^\\s*i accept\\s*$/i.test(b.innerText)); if (b) { b.click(); return 'pressed: ' + b.innerText; } return 'no I accept button'; })()";
                    web.evaluate_javascript(js, None, None, gio::Cancellable::NONE, |r| crate::log::line(&format!("claim (test): {}", r.map(|v| v.to_str().to_string()).unwrap_or_else(|e| e.to_string()))));
                    glib::timeout_future(std::time::Duration::from_secs(35)).await;
                }
                let page = file.with_extension("page.png");
                web.snapshot(webkit6::SnapshotRegion::Visible, webkit6::SnapshotOptions::NONE, gio::Cancellable::NONE, move |r| {
                    eprintln!("page snapshot: {:?}", r.map(|t| t.save_to_png(&page)));
                });
            }
        }
        // LOBBY_SNAPSHOT_PRESS_INSTALL=<id>: presses that game's Install (it really installs)
        // and renders once it and the rescan after it had time.
        if let Ok(id) = std::env::var("LOBBY_SNAPSHOT_PRESS_INSTALL") {
            u.install(&id);
            glib::timeout_future(std::time::Duration::from_secs(40)).await;
        }
        // The cover picker's searches take a while.
        let picker = std::env::var("LOBBY_SNAPSHOT_PICKER").ok();
        if let Some((id, details)) = picker.as_ref().and_then(|id| Some((id, u.details(id)?))) {
            u.choose_cover(id, &details);
        }
        let slow = picker.is_some() || std::env::var_os("LOBBY_SNAPSHOT_FREE").is_some();
        // LOBBY_SNAPSHOT_PAD=<seconds>: time for a test to drive the window with a controller.
        let pad_wait = std::env::var("LOBBY_SNAPSHOT_PAD").ok().and_then(|s| s.parse::<u64>().ok());
        if pad_wait.is_some() {
            eprintln!("pad: ready");
        }
        glib::timeout_future(std::time::Duration::from_secs(pad_wait.unwrap_or(if searching || std::env::var_os("LOBBY_SNAPSHOT_REFRESH").is_some() { 100 } else if std::env::var_os("LOBBY_SNAPSHOT_PRESS_ORDER").is_some() { 30 } else if slow { 20 } else { 5 }))).await;
        if pad_wait.is_some() {
            let f = gtk::prelude::GtkWindowExt::focus(&u.window);
            eprintln!("pad: at the snapshot, focus {:?}, focus visible {}", f.map(|f| (pad::describe(&f), f.state_flags())), u.window.gets_focus_visible());
        }
        let (w, h) = (u.window.width(), u.window.height());
        let paintable = gtk::WidgetPaintable::new(Some(&u.window));
        let snapshot = gtk::Snapshot::new();
        paintable.snapshot(&snapshot, w as f64, h as f64);
        let saved = snapshot.to_node().zip(u.window.renderer()).map(|(node, renderer)| renderer.render_texture(&node, None).save_to_png(&file));
        eprintln!("snapshot: {saved:?}");
        if let Some(app) = u.window.application() {
            app.quit();
        }
    });
}

impl Ui {
    fn is_played(&self, g: &Game) -> bool {
        self.facts.borrow().get(&g.id).is_some_and(|f| f.last > 0)
    }

    fn press_page(&self, page: Page) {
        if let Some(b) = Page::ALL.iter().position(|(p, ..)| *p == page).and_then(|i| self.pages.borrow().get(i).cloned()) {
            b.set_active(true);
        }
    }

    /// Whether the page has the game: Library, while searching, also the Online page's. Online also the Flash games played that aren't on
    /// Lobby's list (got in Flashpoint), so it shows every one tried.
    fn on_page(&self, g: &Game) -> bool {
        let page = self.page.get();
        page.wants(g) || (page == Page::Library && Page::Online.wants(g) && !self.search.text().trim().is_empty()) || (page == Page::Online && g.kind == Kind::Game && crate::sources::flash::is_flash(g) && self.is_played(g))
    }

    /// Whether the page shows the game above the grid and not in it: Online's played ones.
    fn above(&self, g: &Game) -> bool {
        self.page.get() == Page::Online && self.is_played(g)
    }

    /// The games above the grid: one row scrolling sideways, or on Online all those played, in
    /// rows like the grid's.
    fn lay_out_recent(&self) {
        let online = self.page.get() == Page::Online;
        let (least, most) = if online { (0, self.flow.max_children_per_line()) } else { (RECENT_SHOWN as u32, RECENT_SHOWN as u32) };
        if self.recent.max_children_per_line() != most || self.recent.min_children_per_line() != least {
            self.recent.set_min_children_per_line(least);
            self.recent.set_max_children_per_line(most);
        }
        // What scrolls sideways would give it the height of a single row.
        let wrapped = self.recent_view.child().is_none();
        if online != wrapped {
            if online {
                self.recent_view.set_child(None::<&gtk::Widget>);
                self.recent_box.insert_child_after(&self.recent, Some(&self.recent_title));
            } else {
                self.recent_box.remove(&self.recent);
                self.recent_view.set_child(Some(&self.recent));
            }
            self.recent_title.set_label(if online { "Played" } else { "Continue playing" });
            self.all_title.set_label(if online { "Not played yet" } else { "All games" });
            self.recent.invalidate_sort();
        }
    }

    fn shows(&self, g: &Game) -> bool {
        let page = self.page.get();
        let origin = self.origin.get();
        if g.gone || g.missing || !(self.on_page(g) || page == Page::Downloads && self.is_just_installed(&g.id)) || !(origin == Origin::All || Origin::of(g) == origin) || !self.show.get().lets_through(g) {
            return false;
        }
        let q = self.search.text().to_lowercase();
        q.split_whitespace().all(|w| g.name.to_lowercase().contains(w))
    }

    fn is_just_installed(&self, id: &str) -> bool {
        self.just_installed.borrow().as_ref().is_some_and(|(i, _)| i == id)
    }

    /// The game installed last goes back to being like any other.
    fn forget_installed(&self) {
        let Some((id, badges)) = self.just_installed.take() else { return };
        for badge in badges {
            badge.set_visible(false);
            if let Some(card) = badge.ancestor(gtk::FlowBoxChild::static_type()) {
                card.remove_css_class("just-installed");
            }
        }
        for cards in [&self.cards, &self.recent_cards] {
            if let Some((face, _)) = cards.borrow_mut().get_mut(&id) {
                face.just_installed = false;
            }
        }
        self.flow.invalidate_sort();
        covers::look_again();
    }

    fn type_key(self: &Rc<Self>, key: keyboard::Key) {
        if key == keyboard::Key::Done {
            return self.close_keyboard();
        }
        self.search.set_text(&keyboard::typed(&self.search.text(), key));
        self.search.set_position(-1);
    }

    fn open_keyboard(&self) {
        self.keyboard.set_visible(true);
        self.search.set_position(-1);
        let panel = self.keyboard.clone();
        glib::idle_add_local_once(move || {
            keyboard::start(&panel).inspect(|k| {
                k.grab_focus();
            });
        });
    }

    /// Then on to the first game found, or back to Search when there's none.
    fn close_keyboard(self: &Rc<Self>) {
        // What was typed last, now rather than in a moment.
        self.search.emit_by_name::<()>("search-changed", &[]);
        self.search.grab_focus();
        self.keyboard.set_visible(false);
        if self.stack.visible_child_name().is_some_and(|n| n == "games") {
            self.pad_to_first_card();
        }
    }

    /// What a controller does (`pad`): only while this is the active window.
    fn pad(self: &Rc<Self>, action: pad::Action) {
        use pad::Action;
        let debug = std::env::var_os("LOBBY_DEBUG_PAD").is_some();
        if !self.window.is_active() {
            if debug {
                eprintln!("pad: {action:?} ignored: the window isn't active");
            }
            return;
        }
        if debug && !matches!(action, Action::Scroll(_)) {
            eprintln!("pad: {:.2} got {action:?}", glib::monotonic_time() as f64 / 1e6);
        }
        if self.pad_closing.get() {
            if matches!(action, pad::Action::Move(_)) {
                self.pad_pending.set(Some(action));
            }
            return;
        }
        self.window.set_focus_visible(true);
        // GTK hides the focus a few seconds after a key: with a controller it stays outlined
        // until the mouse moves (style.css, .using-pad).
        self.window.add_css_class("using-pad");
        // What's on top: an open popover, else the open dialog, else the window.
        let base: gtk::Widget = self.window.visible_dialog().map(|d| d.upcast()).unwrap_or_else(|| self.window.clone().upcast());
        let popover = pad::open_popover(&base);
        let typing = self.keyboard.is_visible() && popover.is_none() && self.window.visible_dialog().is_none();
        let root: gtk::Widget = if typing { self.keyboard.clone().upcast() } else { popover.clone().map(|p| p.upcast()).unwrap_or_else(|| base.clone()) };
        let focus = gtk::prelude::GtkWindowExt::focus(&self.window).filter(|f| f.is_mapped() && (f == &root || f.is_ancestor(&root)));
        let card = focus.as_ref().and_then(|f| if f.is::<gtk::FlowBoxChild>() { Some(f.clone()) } else { f.ancestor(gtk::FlowBoxChild::static_type()) });
        match action {
            Action::Move(dir) => {
                // From something a controller can't use (an opened dialog keeps focus on its
                // own frame): where it starts there.
                let next = match focus.as_ref().filter(|f| pad::usable(f)) {
                    Some(f) => pad::spatial(&root, f, dir),
                    None if typing => keyboard::start(&self.keyboard),
                    None => pad::first(&root),
                };
                if let Some(n) = next {
                    n.grab_focus();
                }
            }
            // Not `activate`: it shows a button pressed for a moment, and drops presses meanwhile.
            Action::Accept if typing => {
                if let Some(b) = focus.and_downcast_ref::<gtk::Button>() {
                    b.emit_clicked();
                }
            }
            Action::Accept if focus.as_ref().is_some_and(|f| f.is_ancestor(&self.search)) => self.open_keyboard(),
            Action::Accept => match &focus {
                Some(f) => {
                    let before = self.window.visible_dialog();
                    f.activate();
                    // A page opened (a game's, a question): its main button, as a controller
                    // starts anywhere.
                    let after = self.window.visible_dialog();
                    if let Some(d) = after.filter(|a| before.as_ref() != Some(a)) {
                        self.pad_return.replace(card.as_ref().map(|c| c.downgrade()).unwrap_or_default());
                        glib::idle_add_local_once(move || {
                            pad::first(d.upcast_ref()).inspect(|w| {
                                w.grab_focus();
                            });
                        });
                    }
                }
                None => {
                    pad::first(&root).inspect(|w| {
                        w.grab_focus();
                    });
                }
            },
            Action::Back => {
                if let Some(p) = &popover {
                    p.popdown();
                } else if let Some(d) = self.window.visible_dialog() {
                    self.pad_closing.set(true);
                    let u = self.clone();
                    d.connect_closed(move |_| {
                        let u = u.clone();
                        glib::idle_add_local_once(move || {
                            u.pad_closing.set(false);
                            // Back where it was opened from (a card), if that's still there.
                            let back = u.pad_return.replace(Default::default()).upgrade().filter(|w| w.is_mapped());
                            if let Some(w) = back.filter(|_| u.window.visible_dialog().is_none()) {
                                w.grab_focus();
                            }
                            if let Some(a) = u.pad_pending.take() {
                                u.pad(a);
                            }
                        });
                    });
                    if !d.close() {
                        self.pad_closing.set(false);
                    }
                } else if typing {
                    self.close_keyboard();
                } else if !self.search.text().is_empty() {
                    self.search.set_text("");
                }
            }
            Action::Menu => {
                if let Some(menu) = card.as_ref().and_then(|c| {
                    let mut child = c.first_child();
                    while let Some(w) = child {
                        if let Ok(p) = w.clone().downcast::<gtk::Popover>() {
                            return Some(p);
                        }
                        child = w.next_sibling();
                    }
                    None
                }) {
                    menu.set_pointing_to(None);
                    menu.popup();
                    let m = menu.clone();
                    glib::idle_add_local_once(move || {
                        pad::first(m.upcast_ref()).inspect(|w| {
                            w.grab_focus();
                        });
                    });
                }
            }
            Action::Play if typing => self.close_keyboard(),
            Action::Play => {
                // The card's Play (or Install), else the page's main button.
                let within = card.clone().unwrap_or_else(|| base.clone());
                let mut buttons = Vec::new();
                // In the page's order (the first is Play at its top), shown ones only.
                let mut todo = vec![within];
                while let Some(w) = todo.pop() {
                    if let Ok(b) = w.clone().downcast::<gtk::Button>() {
                        if b.is_mapped() && b.is_sensitive() && (b.has_css_class("play-button") || (card.is_none() && b.has_css_class("suggested-action"))) {
                            buttons.push(b);
                        }
                    }
                    let mut child = w.last_child();
                    while let Some(c) = child {
                        if !c.is::<gtk::Popover>() {
                            todo.push(c.clone());
                        }
                        child = c.prev_sibling();
                    }
                }
                if let Some(b) = buttons.first() {
                    // LOBBY_PAD_DRY: tests say what Start would press, and start nothing.
                    if std::env::var_os("LOBBY_PAD_DRY").is_some() {
                        eprintln!("pad: Start would press {}", pad::describe(b.upcast_ref()));
                    } else {
                        b.emit_clicked();
                    }
                }
            }
            Action::Page(step) if !typing && popover.is_none() && self.window.visible_dialog().is_none() => {
                let pages = self.pages.borrow().clone();
                let at = pages.iter().position(|b| b.is_active()).unwrap_or(0) as i32;
                if let Some(b) = pages.get((at + step).clamp(0, pages.len() as i32 - 1) as usize) {
                    b.set_active(true);
                    self.pad_to_first_card();
                }
            }
            Action::Source(step) if !typing && popover.is_none() && self.window.visible_dialog().is_none() => {
                let shown: Vec<gtk::ToggleButton> = self.origins.borrow().iter().map(|(_, b)| b.clone()).filter(|b| b.is_visible()).collect();
                let at = shown.iter().position(|b| b.is_active()).unwrap_or(0) as i32;
                if let Some(b) = shown.get((at + step).clamp(0, shown.len() as i32 - 1) as usize) {
                    b.set_active(true);
                    self.pad_to_first_card();
                }
            }
            Action::Page(_) | Action::Source(_) => {}
            Action::Scroll(v) => {
                // The nearest scrolled area around the focus that scrolls up and down, else the
                // first one on top.
                let mut at = focus.clone();
                let mut area = None;
                while let Some(w) = at {
                    if let Some(s) = w.downcast_ref::<gtk::ScrolledWindow>().filter(|s| s.vadjustment().upper() > s.vadjustment().page_size()) {
                        area = Some(s.clone());
                        break;
                    }
                    at = w.parent();
                }
                let area = area.or_else(|| {
                    // (The games found, while typing.)
                    let mut todo = vec![if typing { base.clone() } else { root.clone() }];
                    while let Some(w) = todo.pop() {
                        if let Some(s) = w.downcast_ref::<gtk::ScrolledWindow>().filter(|s| s.is_mapped() && s.vadjustment().upper() > s.vadjustment().page_size()) {
                            return Some(s.clone());
                        }
                        let mut child = w.last_child();
                        while let Some(c) = child {
                            todo.push(c.clone());
                            child = c.prev_sibling();
                        }
                    }
                    None
                });
                if let Some(a) = area {
                    let adj = a.vadjustment();
                    adj.set_value(adj.value() + v * 24.0);
                    if debug {
                        eprintln!("pad: scrolled to {:.0} of {:.0}", adj.value(), adj.upper() - adj.page_size());
                    }
                }
            }
        }
        if debug && !matches!(action, Action::Scroll(_)) {
            let w = self.window.clone();
            // After what it started has settled (a dialog closing animates).
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                let f = gtk::prelude::GtkWindowExt::focus(&w).map(|f| pad::describe(&f)).unwrap_or_else(|| "nothing".into());
                eprintln!("pad: {:.2} {action:?} -> {f}", glib::monotonic_time() as f64 / 1e6);
            });
        }
    }

    /// After a page or source changes: the first card it shows, once the cards are in place
    /// (tried for up to a second).
    fn pad_to_first_card(self: &Rc<Self>) {
        let u = self.clone();
        let tries = Cell::new(0);
        glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
            let window: gtk::Widget = u.window.clone().upcast();
            let landed = pad::first(&window).is_some_and(|w| w.is::<gtk::FlowBoxChild>() && w.grab_focus());
            tries.set(tries.get() + 1);
            if landed || tries.get() >= 20 { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
        });
    }

    /// The Online page's games look like ones already here: says they're a list, and what playing
    /// one does.
    fn about_online(&self) {
        let (flashpoint, open) = if crate::flashpoint::installed() {
            ("Flashpoint is on this computer already, so pressing Play on one only downloads that game, the first time.".to_string(), "Open")
        } else {
            (format!("The first time you press Play on one, Lobby asks to install Flashpoint ({}). After that, each game is downloaded the first time you play it.", crate::flashpoint::SIZE), "Once it's installed, open")
        };
        let text = format!(
            "This page is a list of free games worth trying. They aren't installed: nothing is downloaded until you choose to play one. The ones you've played are at the top, with any other Flash games you've played. The ones you've downloaded are on the Installed page too.\n\n\
             The Flash games are old browser games, picked by hand. They play in Flashpoint, a free archive that keeps them working. {flashpoint}\n\n\
             Flashpoint has about 200,000 more games and animations. {open} Flashpoint Archive from your app menu to look through them. Nearly all the games you play there show up in Lobby too, on the Installed page.\n\n\
             Roblox isn't a Flash game: it plays through Sober, a free app Lobby can install."
        );
        let alert = adw::AlertDialog::new(Some("About these games"), None);
        alert.set_extra_child(Some(&gtk::Label::builder().label(&text).wrap(true).xalign(0.0).width_chars(56).max_width_chars(56).build()));
        alert.add_response("close", "Close");
        alert.set_default_response(Some("close"));
        alert.present(Some(&self.window));
    }

    fn refilter(&self) {
        self.show_leftover_banner();
        self.online_info.set_visible(self.page.get() == Page::Online);
        // Only the sources with games on this page; back to all when the one picked has none.
        let page = self.page.get();
        let show = self.show.get();
        let on_page: Vec<Origin> = self.lib.borrow().games.iter().filter(|g| !g.gone && !g.missing && self.on_page(g) && show.lets_through(g)).map(Origin::of).collect();
        let mut fallback = None;
        for (origin, button) in self.origins.borrow().iter() {
            let any = *origin == Origin::All || on_page.contains(origin);
            button.set_visible(any);
            if !any && button.is_active() {
                fallback = self.origins.borrow().first().map(|(_, b)| b.clone());
            }
        }
        if let Some(all) = fallback {
            // Its toggled handler refilters.
            all.set_active(true);
            return;
        }
        self.flow.invalidate_filter();
        covers::look_again();
        let lib = self.lib.borrow();
        // Continue playing: on Installed and Library, while not searching. Online: every one played.
        self.lay_out_recent();
        let recent: Vec<String> = if page == Page::Online {
            lib.games.iter().filter(|g| self.shows(g) && self.above(g)).map(|g| g.id.clone()).collect()
        } else if page == Page::Downloads || !self.search.text().is_empty() {
            Vec::new()
        } else {
            self.recent_order.borrow().iter().filter(|id| lib.games.iter().any(|g| g.id == **id && self.shows(g))).take(RECENT_SHOWN).cloned().collect()
        };
        self.recent_box.set_visible(!recent.is_empty());
        self.all_title.set_visible(lib.games.iter().any(|g| self.shows(g) && !self.above(g)));
        self.recent_shown.replace(recent);
        self.recent.invalidate_filter();
        let shown = lib.games.iter().filter(|g| self.shows(g)).count();
        let total = on_page.len();
        let noun = match (page == Page::Downloads, total == 1) {
            (true, true) => "download",
            (true, false) => "downloads",
            (false, true) => "game",
            (false, false) => "games",
        };
        if !self.measuring.get() {
            self.count.set_label(&if shown == total { format!("{total} {noun}") } else { format!("{shown} of {total} {noun}") });
        }
        if !self.scanning.get() || !lib.games.is_empty() {
            self.stack.set_visible_child_name(if shown == 0 { "empty" } else { "games" });
        }
    }

    /// One card per game, as the library is now. Cards that still say the right thing stay as
    /// they are (`Face`): a scan that finds nothing new changes nothing on screen.
    fn fill(self: &Rc<Self>) {
        // A card with focus (a controller's or the keyboard's) that's made again: focus goes to
        // its new self after.
        let focused = gtk::prelude::GtkWindowExt::focus(&self.window)
            .and_then(|f| if f.is::<gtk::FlowBoxChild>() { Some(f) } else { f.ancestor(gtk::FlowBoxChild::static_type()) })
            .map(|c| (c.widget_name().to_string(), c.parent().is_some_and(|p| &p == self.recent.upcast_ref::<gtk::Widget>()), c));
        let lib = self.lib.borrow();
        let facts = Facts::of(&lib.games);
        let keys = lib.games.iter().map(|g| (g.id.clone(), (g.name.to_lowercase(), g.kind != Kind::Game))).collect();
        let reordered = *self.facts.borrow() != facts || *self.sort_keys.borrow() != keys;
        self.facts.replace(facts);
        self.sort_keys.replace(keys);
        let first = self.fills.get() == 0;
        let games: Vec<&Game> = lib.games.iter().filter(|g| matches!(g.kind, Kind::Game | Kind::Download | Kind::WrongSystem | Kind::Owned)).collect();
        let mut out = self.take_out_changed(&self.flow, &self.cards, &games);
        if reordered {
            self.flow.invalidate_sort();
        }
        // The page on screen gets its cards now; the other pages' (most of them: owned games)
        // are made a few at a time once the window is up, so it opens sooner.
        let page = self.page.get();
        let (now, later): (Vec<&Game>, Vec<&Game>) = games.into_iter().filter(|g| !self.cards.borrow().contains_key(&g.id)).partition(|g| page.wants(g) || self.is_just_installed(&g.id));
        let made = now.len() + later.len();
        for g in now {
            self.add_card(g);
        }
        self.later.replace(later.into_iter().cloned().collect());
        drop(lib);
        let fill = self.fills.get() + 1;
        self.fills.set(fill);
        if !self.later.borrow().is_empty() {
            let u = self.clone();
            glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
                if u.fills.get() != fill {
                    return glib::ControlFlow::Break;
                }
                let some: Vec<Game> = { let mut later = u.later.borrow_mut(); let n = later.len().min(50); later.drain(..n).collect() };
                for g in &some {
                    u.add_card(g);
                }
                u.show_running();
                if u.later.borrow().is_empty() { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
            });
        }
        out.extend(self.fill_recent());
        covers::forget_came();
        self.show_values();
        self.refilter();
        if !first && (made > 0 || !out.is_empty()) {
            out.sort();
            out.dedup();
            crate::log::line(&format!("cards: {made} made, taken out or changed: {}", if out.is_empty() { "none".into() } else { out.iter().take(20).cloned().collect::<Vec<_>>().join(", ") }));
        }
        if let Some((id, recent, _)) = focused.filter(|(_, _, old)| old.parent().is_none()) {
            let flow = if recent { self.recent.clone() } else { self.flow.clone() };
            glib::idle_add_local_once(move || {
                let mut child = flow.first_child();
                while let Some(c) = child {
                    if c.widget_name() == id && c.is_mapped() {
                        c.grab_focus();
                        break;
                    }
                    child = c.next_sibling();
                }
            });
        }
        self.show_running();
        self.look_for_running();
        if self.sort.get() == Sort::Size {
            self.measure();
        }
    }

    /// LOBBY_SNAPSHOT_DO=<ms> <what> <game id>;...: does each at its time (uninstall, delete its
    /// download, favourite, page: opens its page, close: closes it), as if confirmed, and says
    /// whenever what those games' cards and the page show changes. With LOBBY_SNAPSHOT_SLOW
    /// (`slow_for_checking`), for what a slow drive or a long scan leaves on screen. Only in a
    /// home of its own (run/leaving-test.sh): it really deletes.
    async fn do_for_checking(self: &Rc<Self>, script: &str) {
        let steps: Vec<(u64, &str, &str)> = script.split(';').filter_map(|s| { let mut w = s.split_whitespace(); Some((w.next()?.parse().ok()?, w.next()?, w.next()?)) }).collect();
        let mut ids: Vec<&str> = steps.iter().filter(|(_, what, _)| !matches!(*what, "press" | "look" | "search" | "pad" | "protons" | "guide")).map(|(_, _, id)| *id).collect();
        ids.sort();
        ids.dedup();
        let end = steps.iter().map(|(t, ..)| *t).max().unwrap_or(0) + 8000;
        let (start, mut next, mut before, mut page) = (std::time::Instant::now(), 0, String::new(), None::<adw::Dialog>);
        loop {
            let at = start.elapsed().as_millis() as u64;
            while let Some((_, what, id)) = steps.get(next).filter(|(t, ..)| *t <= at) {
                eprintln!("do: {at:>5} ms: {what} {id}");
                match *what {
                    "uninstall" => self.uninstall(id, false),
                    "delete" => {
                        let mut chosen: Vec<_> = self.leftovers.borrow().iter().filter(|l| l.id == *id).cloned().collect();
                        if let Some(g) = self.game(id) {
                            chosen.extend(crate::leftovers::of(&g, &self.lib.borrow().games));
                        }
                        if chosen.is_empty() { eprintln!("do: no download offered") } else { self.delete_leftovers(chosen) }
                    }
                    "favourite" => self.mark(id, |g| g.favourite = !g.favourite),
                    "page" => page = self.details(id),
                    "close" => { if let Some(p) = page.take() { p.force_close(); } }
                    "saves" => self.saved_games(Some(id.to_string())),
                    "protons" => self.proton_versions(None),
                    "guide" => self.guide(*id == "open"),
                    "look" => self.rescan(),
                    // "pad right,right,a": a controller's presses, 80 ms apart.
                    "pad" => {
                        for press in id.split(',') {
                            use pad::{Action, Dir};
                            self.pad(match press {
                                "up" => Action::Move(Dir::Up),
                                "down" => Action::Move(Dir::Down),
                                "left" => Action::Move(Dir::Left),
                                "right" => Action::Move(Dir::Right),
                                "a" => Action::Accept,
                                "b" => Action::Back,
                                "start" => Action::Play,
                                "rb" => Action::Page(1),
                                _ => continue,
                            });
                            glib::timeout_future(std::time::Duration::from_millis(80)).await;
                        }
                        glib::timeout_future(std::time::Duration::from_millis(500)).await;
                        let f = gtk::prelude::GtkWindowExt::focus(&self.window).map(|f| pad::describe(&f)).unwrap_or_else(|| "nothing".into());
                        eprintln!("do: typed \"{}\", {}, keyboard {}, on {f}", self.search.text(), self.count.label(), self.keyboard.is_visible());
                    }
                    // "search x" types x, "search -" clears it; says the page and what it shows.
                    "search" => {
                        self.search.set_text(if *id == "-" { "" } else { id });
                        glib::timeout_future(std::time::Duration::from_millis(600)).await;
                        let page = Page::ALL.iter().find(|(p, ..)| *p == self.page.get()).map_or("", |p| p.1);
                        eprintln!("do: now on {page}: {}", self.count.label());
                    }
                    // The button with that label or tooltip ("_" for a space), wherever it is.
                    "press" => {
                        let words = id.replace('_', " ");
                        fn find(w: &gtk::Widget, words: &str) -> Option<gtk::Button> {
                            if let Some(b) = w.downcast_ref::<gtk::Button>().filter(|b| b.is_mapped() && b.is_sensitive()) {
                                if b.label().is_some_and(|l| l == words) || b.tooltip_text().is_some_and(|t| t == words) {
                                    return Some(b.clone());
                                }
                            }
                            let mut child = w.last_child();
                            while let Some(c) = child {
                                if let Some(b) = find(&c, words) {
                                    return Some(b);
                                }
                                child = c.prev_sibling();
                            }
                            None
                        }
                        match find(self.window.upcast_ref(), &words) {
                            Some(b) => b.emit_clicked(),
                            None => eprintln!("do: no button \"{words}\""),
                        }
                    }
                    _ => eprintln!("do: what's {what}?"),
                }
                next += 1;
            }
            let mut now = String::new();
            for id in &ids {
                let shown = self.cards.borrow().get(*id).is_some_and(|(_, c)| c.is_child_visible());
                let bar = self.bars.borrow().iter().find(|(i, _)| i == id).and_then(|(_, b)| b.text()).unwrap_or_default();
                now += &format!("{id}: {}{}  ", if shown { "shown" } else { "-" }, if shown && !bar.is_empty() { format!(" ({bar})") } else { String::new() });
            }
            if let Some(p) = page.as_ref().filter(|p| p.is_mapped()) {
                let mut buttons = Vec::new();
                fn look(w: &gtk::Widget, buttons: &mut Vec<String>) {
                    if let Some(b) = w.downcast_ref::<gtk::Button>().filter(|b| b.is_mapped()) {
                        if let Some(l) = b.label().filter(|l| ["Play", "Move", "Uninstall", "Delet", "Updat"].iter().any(|w| l.starts_with(w))) {
                            buttons.push(format!("[{l}]{}", if b.is_sensitive() { "" } else { " off" }));
                        }
                    }
                    let mut child = w.first_child();
                    while let Some(c) = child {
                        look(&c, buttons);
                        child = c.next_sibling();
                    }
                }
                look(p.upcast_ref(), &mut buttons);
                now += &format!("page: {}  ", buttons.join(" "));
            }
            let copies = crate::backups::all();
            if !copies.is_empty() {
                now += &format!("save copies: {}  ", copies.iter().map(|(id, l)| format!("{id} {}", l.len())).collect::<Vec<_>>().join(", "));
            }
            now += &format!("downloads to clean up: {}", self.leftovers.borrow().len());
            if now != before {
                eprintln!("do: {at:>5} ms: {now}");
                before = now;
            }
            if at > end && !self.scanning.get() && self.installing.borrow().is_empty() {
                break;
            }
            glib::timeout_future(std::time::Duration::from_millis(40)).await;
        }
    }

    /// LOBBY_SNAPSHOT_CHANGES: see `snapshot_for_checking`.
    fn check_changes(self: &Rc<Self>) {
        let cards = |c: &Cards| c.borrow().iter().map(|(id, (_, w))| (id.clone(), w.clone())).collect::<HashMap<_, _>>();
        let order = |flow: &gtk::FlowBox| {
            let (mut ids, mut at) = (Vec::new(), 0);
            while let Some(c) = flow.child_at_index(at) {
                ids.push(c.widget_name().to_string());
                at += 1;
            }
            ids
        };
        let changed = |old: &HashMap<String, gtk::FlowBoxChild>, new: &HashMap<String, gtk::FlowBoxChild>| {
            let mut ids: Vec<String> = old.iter().filter(|(id, w)| new.get(*id) != Some(w)).map(|(id, _)| id.clone()).chain(new.keys().filter(|id| !old.contains_key(*id)).cloned()).collect();
            ids.sort();
            ids
        };
        let (grid, recent) = (cards(&self.cards), cards(&self.recent_cards));
        self.fill();
        eprintln!("changes: none: grid {:?}, recent {:?}, of {} and {}", changed(&grid, &cards(&self.cards)), changed(&recent, &cards(&self.recent_cards)), grid.len(), recent.len());
        let ids: Vec<String> = self.lib.borrow().games.iter().filter(|g| g.kind == Kind::Game && !g.gone && !g.missing && !g.favourite && !g.hidden && g.played.is_none()).map(|g| g.id.clone()).take(5).collect();
        {
            let mut lib = self.lib.borrow_mut();
            let mut new = lib.games.iter().find(|g| g.id == ids[0]).unwrap().clone();
            (new.id, new.name) = ("aaa-new".into(), "AAA New".into());
            lib.games.push(new);
            lib.get_mut(&ids[0]).unwrap().favourite = true;
            lib.get_mut(&ids[1]).unwrap().name = "AAB Renamed".into();
            lib.get_mut(&ids[2]).unwrap().hidden = true;
            lib.games.retain(|g| g.id != ids[3]);
            lib.get_mut(&ids[4]).unwrap().played = Some(store::now());
        }
        eprintln!("changes: favourite {}, renamed {}, hidden {}, gone {}, new aaa-new, played {}", ids[0], ids[1], ids[2], ids[3], ids[4]);
        self.fill();
        // The other pages' new cards come when idle: made now, to be compared.
        for g in self.later.take() {
            self.add_card(&g);
        }
        let (grid2, recent2) = (cards(&self.cards), cards(&self.recent_cards));
        eprintln!("changes: grid {:?}, recent {:?}", changed(&grid, &grid2), changed(&recent, &recent2));
        // An install's bar comes and goes with its own card only.
        self.installing.borrow_mut().push((ids[1].clone(), Arc::new(Mutex::new(37.0)), "Installing…"));
        self.fill();
        self.show_progress();
        let said: Vec<String> = self.bars.borrow().iter().map(|(id, b)| format!("{id} {}", b.text().unwrap_or_default())).collect();
        let during = changed(&grid2, &cards(&self.cards));
        self.installing.borrow_mut().clear();
        self.fill();
        eprintln!("changes: installing: {during:?}, bars {said:?}, after {}", self.bars.borrow().len());
        // The same order as every card made again would give.
        let (kept, kept_recent) = (order(&self.flow), order(&self.recent));
        for (flow, cards) in [(&self.flow, &self.cards), (&self.recent, &self.recent_cards)] {
            flow.remove_all();
            cards.borrow_mut().clear();
        }
        self.values.borrow_mut().clear();
        self.fill();
        for g in self.later.take() {
            self.add_card(&g);
        }
        eprintln!("changes: same order as made from nothing: grid {}, recent {}; {} cards; recent starts {:?}", kept == order(&self.flow), kept_recent == order(&self.recent), kept.len(), &kept_recent[..4.min(kept_recent.len())]);
    }

    /// Takes out the cards whose game is no longer in `games` or no longer looks the same; which
    /// ones they were.
    fn take_out_changed(&self, flow: &gtk::FlowBox, cards: &Cards, games: &[&Game]) -> Vec<String> {
        let now: HashMap<&str, &Game> = games.iter().map(|g| (g.id.as_str(), *g)).collect();
        let same = |id: &str, face: &Face| now.get(id).is_some_and(|g| Face::of(self, g) == *face) && !face.cover.as_ref().is_some_and(|c| covers::came_since(c));
        let out: Vec<String> = cards.borrow().iter().filter(|(id, (face, _))| !same(id, face)).map(|(id, _)| id.clone()).collect();
        for id in &out {
            let Some((_, card)) = cards.borrow_mut().remove(id) else { continue };
            self.bars.borrow_mut().retain(|(_, w)| !w.is_ancestor(&card));
            self.values.borrow_mut().retain(|(_, w)| !w.is_ancestor(&card));
            flow.remove(&card);
        }
        out
    }

    fn add_card(self: &Rc<Self>, g: &Game) {
        let made = card(self, g);
        self.flow.append(&made);
        self.cards.borrow_mut().insert(g.id.clone(), (Face::of(self, g), made));
    }

    /// The page just opened gets its cards that weren't made yet (`fill` makes the other pages'
    /// after the window is up), all at once, so it never shows half its games.
    fn make_cards_for_page(self: &Rc<Self>) {
        let page = self.page.get();
        let now: Vec<Game> = { let mut later = self.later.borrow_mut(); let (now, rest) = std::mem::take(&mut *later).into_iter().partition(|g| page.wants(g)); *later = rest; now };
        for g in &now {
            self.add_card(g);
        }
        self.show_running();
    }

    fn look_for_running(self: &Rc<Self>) {
        if self.looking_for_running.replace(true) {
            return;
        }
        let games = self.lib.borrow().games.clone();
        let (shown, since, steam_log) = (self.steam_shown.borrow().clone(), self.opened, self.steam_log.get());
        let u = self.clone();
        glib::spawn_future_local(async move {
            let look = gio::spawn_blocking(move || looked_for_running(&games, shown, since, steam_log)).await;
            u.looking_for_running.set(false);
            let Ok(Looked { found, newly_shown, steam_log, judged }) = look else { return };
            u.steam_log.set(steam_log);
            u.steam_shown.borrow_mut().extend(newly_shown);
            for id in &judged {
                u.steam_shown.borrow_mut().remove(id);
            }
            if *u.running.borrow() != found {
                // Seen running: played. Steam's games are only asked for on Play, and may not
                // start.
                let newly: Vec<String> = found.iter().filter(|id| !u.running.borrow().contains(*id)).cloned().collect();
                for id in newly {
                    u.played(&id, None);
                }
                let stopped = u.running.replace(found).iter().any(|id| !u.running.borrow().contains(id));
                u.show_running();
                if stopped {
                    // Its play time: Lobby's own is counted as it ends; Steam's is written to
                    // its files as the game closes, read by a scan (a few seconds, cached).
                    let u2 = u.clone();
                    glib::timeout_add_seconds_local_once(10, move || u2.rescan());
                    u.fill();
                    u.offer_saves().await;
                }
            }
            // Starts that ended without showing anything since the last look (`lobby sandbox`
            // and `starts::judge_steam` write them down). One that's only a guess is on its page
            // and says nothing here.
            let since = u.failures_seen.get();
            let games = u.lib.borrow().games.clone();
            let new = gio::spawn_blocking(move || {
                let new: Vec<_> = crate::starts::all().into_iter().filter(|(_, f)| f.when > since).collect();
                // As saved: a failed try put its protection back.
                let games = if new.is_empty() { games } else { Library::load().map_or(games, |l| l.games) };
                let latest = new.iter().map(|(_, f)| f.when).max();
                let told: Vec<(String, crate::starts::Failed, &'static str)> = new
                    .into_iter()
                    .filter(|(_, f)| f.sure)
                    .map(|(id, f)| {
                        let game = games.iter().find(|g| g.id == id);
                        let look = game.and_then(|g| crate::fixing::look(g).ok().flatten());
                        let offer = match look {
                            Some(l) if l.offers_fix() => FIX_IT,
                            Some(l) if !l.protons.is_empty() => TRY_PROTON,
                            _ if game.is_some_and(|g| crate::sandbox::less_may_help(g, &f)) => TRY_LESS,
                            _ => "Why?",
                        };
                        (id, f, offer)
                    })
                    .collect();
                (told, latest)
            })
            .await
            .unwrap_or_default();
            let (new, latest) = new;
            if let Some(latest) = latest {
                u.failures_seen.set(latest);
                if let Some(saved) = Library::load() {
                    *u.lib.borrow_mut() = saved;
                }
            }
            for (id, f, offer) in new {
                let name = u.game(&id).map(|g| g.name).unwrap_or(id.clone());
                let toast = adw::Toast::builder().use_markup(false).title(if f.standard_too { format!("{name} didn't start with less protection either: it's back on Isolated") } else { format!("{name} closed {} without showing anything", crate::starts::after(f.seconds)) }).button_label(offer).timeout(10).build();
                let u2 = u.clone();
                toast.connect_button_clicked(move |_| match offer {
                    FIX_IT => u2.fix_game(&id, Rc::default()),
                    TRY_PROTON => u2.try_proton(&id, Rc::default()),
                    TRY_LESS => u2.try_less_protection(&id, Rc::default()),
                    _ => {
                        u2.details(&id);
                    }
                });
                u.toasts.add_toast(toast);
            }
        });
    }

    /// Report a problem, as gamefix's right-click menu has it: what the person writes, then
    /// everything that would be sent, which they send or don't.
    fn report_problem(self: &Rc<Self>, id: &str) {
        let (u, id) = (self.clone(), id.to_string());
        glib::spawn_future_local(async move {
            let Some(game) = u.game(&id) else { return };
            let g = game.clone();
            let report = gio::spawn_blocking(move || crate::fixing::problem_report(&g)).await.unwrap_or_else(|_| Err("gamefix stopped with an error.".into()));
            match report {
                Ok(report) => u.report_dialog(&game.name, report),
                Err(e) => u.alert("gamefix can't report on it", &e),
            }
        });
    }

    fn report_dialog(self: &Rc<Self>, name: &str, report: gamefix::feedback::Report) {
        let margins = |b: gtk::builders::BoxBuilder| b.orientation(gtk::Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(24).margin_start(24).margin_end(24).build();
        let text_box = |text: &gtk::TextView, height: i32| {
            text.set_wrap_mode(gtk::WrapMode::WordChar);
            text.set_top_margin(8);
            text.set_bottom_margin(8);
            text.set_left_margin(8);
            text.set_right_margin(8);
            let scrolled = gtk::ScrolledWindow::builder().child(text).min_content_height(height).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
            scrolled.add_css_class("card");
            scrolled
        };
        let dialog = adw::Dialog::builder().title(format!("Report a problem with {name}")).content_width(600).content_height(560).build();

        // What the person writes.
        let message = gtk::TextView::builder().accepts_tab(false).build();
        let contact = gtk::Entry::builder().placeholder_text("Optional: an email address, a Reddit or Discord name").build();
        let along = gtk::Label::builder().label("gamefix's report on the game and what it changed for it go along with it. You see everything before it's sent.").wrap(true).xalign(0.0).build();
        along.add_css_class("dim-label");
        let next = gtk::Button::builder().label("See what's sent").halign(gtk::Align::End).sensitive(false).build();
        next.add_css_class("suggested-action");
        let write = margins(gtk::Box::builder());
        write.append(&gtk::Label::builder().label("What went wrong, or what would you like to tell the developer?").wrap(true).xalign(0.0).build());
        write.append(&text_box(&message, 160));
        write.append(&along);
        write.append(&gtk::Label::builder().label("If you'd like an answer, how can the developer reach you?").wrap(true).xalign(0.0).build());
        write.append(&contact);
        write.append(&next);

        // Everything that goes.
        let preview = gtk::TextView::builder().editable(false).monospace(true).build();
        let back = gtk::Button::builder().label("Back").build();
        let send = gtk::Button::builder().label("Send").build();
        send.add_css_class("suggested-action");
        let spacer = gtk::Box::builder().hexpand(true).build();
        let buttons = gtk::Box::builder().spacing(6).build();
        buttons.append(&back);
        buttons.append(&spacer);
        buttons.append(&send);
        let see = margins(gtk::Box::builder());
        see.append(&gtk::Label::builder().label("This is everything that's sent, with your home folder, user name and Steam account number taken out:").wrap(true).xalign(0.0).build());
        see.append(&text_box(&preview, 300));
        see.append(&gtk::LinkButton::builder().label("What the server keeps").uri(gamefix::feedback::privacy_url()).halign(gtk::Align::Start).build());
        see.append(&buttons);

        let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::SlideLeftRight).build();
        stack.add_named(&write, Some("write"));
        stack.add_named(&see, Some("see"));
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&stack));
        dialog.set_child(Some(&view));

        let written = |m: &gtk::TextView| {
            let b = m.buffer();
            b.text(&b.start_iter(), &b.end_iter(), false).to_string()
        };
        let n = next.clone();
        message.buffer().connect_changed(move |b| n.set_sensitive(!b.text(&b.start_iter(), &b.end_iter(), false).trim().is_empty()));
        let report = Rc::new(RefCell::new(Some(report)));
        let (r, m, c, p, st) = (report.clone(), message.clone(), contact.clone(), preview.clone(), stack.clone());
        next.connect_clicked(move |_| {
            let mut report = r.borrow_mut();
            let Some(report) = report.as_mut() else { return };
            report.message = written(&m);
            report.contact = c.text().to_string();
            p.buffer().set_text(&report.preview());
            st.set_visible_child_name("see");
        });
        let st = stack.clone();
        back.connect_clicked(move |_| st.set_visible_child_name("write"));
        let (u, d, report_slot) = (self.clone(), dialog.clone(), report);
        send.connect_clicked(move |button| {
            let Some(report) = report_slot.borrow_mut().take() else { return };
            button.set_sensitive(false);
            button.set_label("Sending…");
            let (u, d, button, slot) = (u.clone(), d.clone(), button.clone(), report_slot.clone());
            glib::spawn_future_local(async move {
                let (report, sent) = gio::spawn_blocking(move || {
                    let sent = report.send();
                    (report, sent)
                })
                .await
                .expect("sending a report doesn't panic");
                match sent {
                    Ok(()) => {
                        d.close();
                        u.alert("Sent, thank you", &format!("Its id is {}: mention it if you write about it elsewhere.", report.id));
                    }
                    Err(e) => {
                        slot.replace(Some(report));
                        button.set_label("Send");
                        button.set_sensitive(true);
                        u.alert("It wasn't sent", &e);
                    }
                }
            });
        });
        // LOBBY_SNAPSHOT_REPORT_SEND=<message>: writes it and goes on to what's sent; pressed too
        // when GAMEFIX_SERVER names a test server, and never otherwise.
        if let Ok(text) = std::env::var("LOBBY_SNAPSHOT_REPORT_SEND") {
            message.buffer().set_text(&text);
            next.emit_clicked();
            if std::env::var_os("GAMEFIX_SERVER").is_some() {
                send.emit_clicked();
            }
        }
        dialog.present(Some(&self.window));
    }

    /// Asks to close Steam when it has to be, and closes it: false when it stays open.
    async fn steam_closed(self: &Rc<Self>, game: &Game) -> bool {
        let g = game.clone();
        if !gio::spawn_blocking(move || crate::fixing::steam_in_the_way(&g)).await.unwrap_or(false) {
            return true;
        }
        let alert = adw::AlertDialog::new(Some("Close Steam?"), Some(&format!("Steam has to be closed while gamefix changes {}'s settings, because Steam rewrites them when it quits. Anything Steam is downloading or running stops.", game.name)));
        alert.add_responses(&[("cancel", "Not now"), ("close", "Close Steam")]);
        alert.set_response_appearance("close", adw::ResponseAppearance::Suggested);
        alert.set_default_response(Some("close"));
        if alert.choose_future(Some(&self.window)).await != "close" {
            return false;
        }
        self.toast("Closing Steam…");
        if gio::spawn_blocking(crate::fixing::close_steam).await.unwrap_or(false) {
            return true;
        }
        self.alert("Steam didn't close", "It was still open after a minute, so nothing was changed. Close it yourself (Steam, then Exit) and try again.");
        false
    }

    /// gamefix's fix for the game: what it needs is asked for and Steam closed first. `page`, when
    /// the game's page is open, is opened again to say what's true now.
    fn fix_game(self: &Rc<Self>, id: &str, page: Rc<RefCell<Option<adw::Dialog>>>) {
        let (u, id) = (self.clone(), id.to_string());
        glib::spawn_future_local(async move {
            let Some(game) = u.game(&id) else { return };
            let g = game.clone();
            let need = gio::spawn_blocking(move || crate::fixing::need(&g).map(|n| {
                let described = n.describe();
                (n, described)
            }))
            .await
            .ok()
            .flatten();
            if let Some((need, (what, size))) = need {
                if !u.ask_install_need(&game.name, &what, size.as_deref()).await {
                    return;
                }
                u.toast(&format!("Installing {what}…"));
                if let Err(e) = gio::spawn_blocking(move || need.install()).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                    u.alert(&format!("{what} couldn't be installed"), &e);
                    return;
                }
            }
            if !u.steam_closed(&game).await {
                return;
            }
            u.toast(&format!("Fixing {} with gamefix…", game.name));
            let g = game.clone();
            let result = gio::spawn_blocking(move || crate::fixing::fix(&g)).await.unwrap_or_else(|_| Err("gamefix stopped with an error.".into()));
            u.after_gamefix(&id, &game.name, result, "gamefix made these changes", &page);
        });
    }

    /// After a failed start of a Steam game: the Protons it can try, with what to know about each
    /// before picking it. Only ever when pressed; Steam closes as for Fix.
    fn try_proton(self: &Rc<Self>, id: &str, page: Rc<RefCell<Option<adw::Dialog>>>) {
        let (u, id) = (self.clone(), id.to_string());
        glib::spawn_future_local(async move {
            let Some(game) = u.game(&id) else { return };
            let g = game.clone();
            let choices = gio::spawn_blocking(move || crate::fixing::protons(&g)).await.unwrap_or_else(|_| Err("gamefix stopped with an error.".into()));
            let choices = match choices {
                Ok(c) if c.is_empty() => return u.alert("No other Proton to try", "Steam has no other Proton installed that this game could use."),
                Ok(c) => c,
                Err(e) => return u.alert("It can't try another Proton", &e),
            };
            let group = adw::PreferencesGroup::builder().description("It's Steam's own setting for this game, and nothing of the game's changes. The first one is the best to try. Undo on its page puts back what it had.").build();
            let dialog = adw::Dialog::builder().title(format!("Try another Proton for {}", game.name)).content_width(560).build();
            for c in choices {
                let mut notes = Vec::new();
                if c.suggested {
                    notes.push("ProtonDB's reports say it runs with this one.".to_string());
                }
                notes.extend(c.warnings);
                let row = adw::ActionRow::builder().title(&c.label).subtitle(notes.join("\n")).use_markup(false).build();
                let button = gtk::Button::builder().label("Try this one").valign(gtk::Align::Center).build();
                let (u, game, id, page, d, tool) = (u.clone(), game.clone(), id.clone(), page.clone(), dialog.clone(), c.tool);
                button.connect_clicked(move |_| {
                    d.close();
                    let (u, game, id, page, tool) = (u.clone(), game.clone(), id.clone(), page.clone(), tool.clone());
                    glib::spawn_future_local(async move {
                        if !u.steam_closed(&game).await {
                            return;
                        }
                        let g = game.clone();
                        let result = gio::spawn_blocking(move || crate::fixing::switch_proton(&g, &tool)).await.unwrap_or_else(|_| Err("gamefix stopped with an error.".into()));
                        u.after_gamefix(&id, &game.name, result, "gamefix made this change", &page);
                    });
                });
                row.add_suffix(&button);
                group.add(&row);
            }
            let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_top(12).margin_bottom(24).margin_start(24).margin_end(24).build();
            content.append(&group);
            let view = adw::ToolbarView::new();
            view.add_top_bar(&adw::HeaderBar::new());
            let scrolled = gtk::ScrolledWindow::builder().child(&content).propagate_natural_height(true).hscrollbar_policy(gtk::PolicyType::Never).build();
            view.set_content(Some(&scrolled));
            dialog.set_child(Some(&view));
            dialog.present(Some(&u.window));
        });
    }

    /// Takes gamefix's changes to a Steam game's settings back.
    fn undo_fix(self: &Rc<Self>, id: &str, page: Rc<RefCell<Option<adw::Dialog>>>) {
        let (u, id) = (self.clone(), id.to_string());
        glib::spawn_future_local(async move {
            let Some(game) = u.game(&id) else { return };
            if !u.steam_closed(&game).await {
                return;
            }
            let g = game.clone();
            let result = gio::spawn_blocking(move || crate::fixing::undo(&g)).await.unwrap_or_else(|_| Err("gamefix stopped with an error.".into()));
            u.after_gamefix(&id, &game.name, result, "gamefix took its changes back", &page);
        });
    }

    /// Says how a fix or its undo went, with the page and library as they are now.
    /// After an isolated game didn't start: what Standard would let it do, and a start with it.
    /// `lobby sandbox` puts it back on Isolated if that fails too.
    fn try_less_protection(self: &Rc<Self>, id: &str, page: Rc<RefCell<Option<adw::Dialog>>>) {
        let (u, id) = (self.clone(), id.to_string());
        glib::spawn_future_local(async move {
            let Some(game) = u.game(&id) else { return };
            let internet = if crate::sandbox::internet(&game) { "" } else { " It still can't reach the internet." };
            // A Linux game isolated keeps its saves in a home of its own.
            let played = crate::playtime::of(&crate::playtime::load(), &game).own > crate::starts::WITHIN;
            let saves = if played && crate::windows_saves::prefix(&game).is_none() { "\n\nYou've played it before: on Standard it may not find what it saved so far, which stays where it is and is there again on Isolated." } else { "" };
            let text = format!("{} is isolated: it sees only its own folder, and that may hide something it needs to start.\n\nOn Standard it can see and change your other files, but not your passwords, keys, browser profiles or sign-ins.{internet}\n\nIf it starts, it stays on Standard. If it doesn't, Lobby puts it back on Isolated. You can change it under Protection on its page.{saves}", game.name);
            let alert = adw::AlertDialog::new(Some("Try it with less protection?"), Some(&text));
            alert.add_responses(&[("cancel", "Not now"), ("try", "Try it")]);
            alert.set_response_appearance("try", adw::ResponseAppearance::Suggested);
            // A checking run presses it (LOBBY_SNAPSHOT_LESS=press).
            if std::env::var("LOBBY_SNAPSHOT_LESS").is_ok_and(|w| w == "press") {
                let alert = alert.clone();
                glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || {
                    alert.emit_by_name::<()>("response", &[&"try"]);
                });
            }
            if alert.choose_future(Some(&u.window)).await != "try" {
                return;
            }
            let saved = u.change_lib(|lib| {
                if let Some(g) = lib.get_mut(&id) {
                    crate::sandbox::try_standard(g);
                }
            });
            if let Err(e) = saved {
                return u.alert("Its protection couldn't be changed", &e);
            }
            if let Some(page) = page.borrow().clone() {
                page.close();
            }
            u.play(&id);
        });
    }

    fn after_gamefix(self: &Rc<Self>, id: &str, name: &str, result: Result<Vec<String>, String>, did: &str, page: &Rc<RefCell<Option<adw::Dialog>>>) {
        let changed = result.as_ref().is_ok_and(|lines| crate::fixing::changed(lines));
        if changed {
            // What it said about the last start was before this.
            crate::starts::record(id, None);
            self.rescan();
            self.sync_shortcut(id);
        }
        let open = page.borrow().clone();
        if let Some(open) = open {
            open.close();
            self.details(id);
        }
        match result {
            Ok(lines) if changed => self.alert(&format!("{name}: {did}"), &lines.join("\n")),
            Ok(lines) => self.alert(&format!("{name}: nothing changed"), &lines.join("\n")),
            Err(e) => self.alert(&format!("{name}: gamefix couldn't do it"), &e),
        }
    }

    fn is_running(&self, id: &str) -> bool {
        self.running.borrow().contains(id)
    }

    /// Badges and buttons as the games are now: Stop in place of Play while one runs.
    fn show_running(&self) {
        self.run_widgets.borrow_mut().retain(|(_, _, b, _)| b.upgrade().is_some());
        for (id, badge, button, page) in self.run_widgets.borrow().iter() {
            let on = self.is_running(id);
            if let Some(b) = badge {
                b.set_visible(on);
            }
            let Some(button) = button.upgrade() else { continue };
            match (page, on) {
                (true, true) => button.set_label("Stop"),
                // "Uninstalling…" stays (`show_page_state`).
                (true, false) if self.is_installing(id) || self.uninstalled.borrow().contains_key(id) => {}
                (true, false) => button.set_label("Play"),
                (false, true) => button.set_icon_name("media-playback-stop-symbolic"),
                (false, false) => button.set_icon_name("media-playback-start-symbolic"),
            }
            // The page's Stop is red; a card's is dark, to show on any cover.
            let stop = if *page { "destructive-action" } else { "stop-button" };
            if on {
                button.add_css_class(stop);
                button.remove_css_class("suggested-action");
            } else {
                button.add_css_class("suggested-action");
                button.remove_css_class(stop);
            }
        }
    }

    /// Play, or Stop while it runs (asked first: whatever the game hasn't saved is lost).
    fn play_or_stop(self: &Rc<Self>, id: &str) {
        // LOBBY_PAD_DRY: tests say what would start, and start nothing.
        if std::env::var_os("LOBBY_PAD_DRY").is_some() {
            eprintln!("dry: Play pressed on {id}");
            return;
        }
        if !self.is_running(id) {
            self.play(id);
            return;
        }
        let Some(game) = self.game(id) else { return };
        let dialog = adw::AlertDialog::new(Some(&format!("Stop {}?", game.name)), Some("Anything the game hasn't saved is lost. Use this when it's stuck; a game that doesn't quit within 5 seconds is forced to."));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("stop", "Stop");
        dialog.set_response_appearance("stop", adw::ResponseAppearance::Destructive);
        let u = self.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "stop" {
                return;
            }
            let (u, game) = (u.clone(), game.clone());
            u.toast(&format!("Stopping {}…", game.name));
            glib::spawn_future_local(async move {
                let games = u.lib.borrow().games.clone();
                let g = game.clone();
                let result = gio::spawn_blocking(move || crate::running::stop(&g, &games, std::time::Duration::from_secs(5))).await.unwrap_or_else(|_| Err("it stopped with an error".into()));
                match result {
                    Ok(s) if s.gone => match s.held_by {
                        Some(holder) => u.toast(&format!("{} stopped. {holder} still holds one of its ended processes; it goes when {holder} lets go.", game.name)),
                        None => u.toast(&format!("{} stopped.", game.name)),
                    },
                    Ok(_) => u.alert(&format!("{} didn't stop", game.name), "Some of its processes are still running even after being forced to quit."),
                    Err(e) => u.toast(&e),
                }
                u.look_for_running();
            });
        });
        dialog.present(Some(&self.window));
    }

    /// Continue playing: installed games by when they were played, the newest first, favourites
    /// before the rest. And Online's played ones, in Lobby's list or not, installed or not. Says
    /// which cards were taken out or made again.
    fn fill_recent(self: &Rc<Self>) -> Vec<String> {
        let lib = self.lib.borrow();
        let facts = self.facts.borrow();
        let mut recent: Vec<&Game> = lib.games.iter().filter(|g| g.kind == Kind::Game && !g.gone && !g.missing && facts.get(&g.id).is_some_and(|f| f.last > 0)).collect();
        recent.sort_by_key(|g| (!g.favourite, std::cmp::Reverse(facts[&g.id].last)));
        recent.truncate(40);
        let order: Vec<String> = recent.iter().map(|g| g.id.clone()).collect();
        let online = lib.games.iter().filter(|g| !g.gone && !g.missing && facts.get(&g.id).is_some_and(|f| f.last > 0) && (Page::Online.wants(g) || (g.kind == Kind::Game && crate::sources::flash::is_flash(g))) && !order.contains(&g.id));
        recent.extend(online);
        drop(facts);
        let out = self.take_out_changed(&self.recent, &self.recent_cards, &recent);
        if self.recent_order.replace(order.clone()) != order || self.page.get() == Page::Online {
            self.recent.invalidate_sort();
        }
        for g in recent {
            if !self.recent_cards.borrow().contains_key(&g.id) {
                let made = card(self, g);
                self.recent.append(&made);
                self.recent_cards.borrow_mut().insert(g.id.clone(), (Face::of(self, g), made));
            }
        }
        out
    }

    /// Marks a game a favourite or not, hides it or brings it back.
    fn mark(self: &Rc<Self>, id: &str, change: impl FnOnce(&mut Game)) {
        if let Err(e) = self.change_lib(|lib| {
            if let Some(g) = lib.get_mut(id) {
                change(g);
            }
        }) {
            self.toast(&format!("Couldn't save the library: {e}"));
            return;
        }
        self.fill();
    }

    /// The grid in the order picked, each card saying what it's sorted by; sizes not known
    /// yet are measured first.
    fn resort(self: &Rc<Self>) {
        self.show_order();
        if self.sort.get() == Sort::Size {
            self.measure();
        }
    }

    fn show_order(&self) {
        self.show_values();
        self.flow.invalidate_sort();
        covers::look_again();
    }

    /// What each card is sorted by, as it is now ("Today", "6 h 57 min").
    fn show_values(&self) {
        let sort = self.sort.get();
        let facts = self.facts.borrow();
        for (id, label) in self.values.borrow().iter() {
            let text = facts.get(id).and_then(|f| f.text(sort));
            label.set_visible(text.is_some());
            label.set_label(text.as_deref().unwrap_or_default());
        }
    }

    /// Measures the sizes not known yet in the background (the first time can take a minute or
    /// two: every file of every game), then sorts again.
    fn measure(self: &Rc<Self>) {
        if self.measuring.replace(true) {
            return;
        }
        let games = self.lib.borrow().games.clone();
        let u = self.clone();
        // Sizes known already take no time: said only when it lasts.
        let m = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || {
            if m.measuring.get() {
                m.count.set_label("Measuring sizes…");
            }
        });
        glib::spawn_future_local(async move {
            let games2 = games.clone();
            let measured = gio::spawn_blocking(move || crate::sizes::measure(&games2)).await.unwrap_or(0);
            if measured > 0 {
                let sizes = gio::spawn_blocking(move || crate::sizes::known(&games)).await.unwrap_or_default();
                for (id, f) in u.facts.borrow_mut().iter_mut() {
                    f.size = sizes.get(id).copied();
                }
            }
            u.measuring.set(false);
            u.show_order();
            u.refilter();
        });
    }

    /// The downloads whose game is installed, looked for again (in the background: repack
    /// folders are measured); then the banner, and the offer after an install.
    fn find_leftovers(self: &Rc<Self>) {
        let games = self.lib.borrow().games.clone();
        let u = self.clone();
        glib::spawn_future_local(async move {
            let all = games.clone();
            let mut found = gio::spawn_blocking(move || crate::log::timed("leftovers", || crate::leftovers::find(&games))).await.unwrap_or_default();
            found.retain(|l| !matches!(u.deleting.borrow().get(&l.path), Some(Some(_))) && !u.uninstalled.borrow().contains_key(&l.id));
            u.leftovers.replace(found);
            let saved = all.clone();
            let closed = gio::spawn_blocking(move || crate::log::timed("closed drives", || crate::drives::closed_with_games(&saved))).await.unwrap_or_default();
            u.closed_banner.set_title(&crate::drives::closed_text(&closed));
            u.closed_banner.set_revealed(!closed.is_empty());
            u.closed.replace(closed);
            let saved = all.clone();
            let read_only = gio::spawn_blocking(move || crate::drives::read_only_with_games(&saved, &crate::drives::mounts())).await.unwrap_or_default();
            u.read_only_banner.set_title(&crate::drives::read_only_text(&read_only));
            u.read_only_banner.set_revealed(!read_only.is_empty());
            let warnings = gio::spawn_blocking(move || crate::log::timed("anti-cheat", || crate::anticheat::warnings(&all))).await.unwrap_or_default();
            u.online_warnings.replace(warnings);
            // Saves that changed outside Lobby (Steam's own games): backed up, off this thread.
            let saved = u.lib.borrow().games.clone();
            gio::spawn_blocking(move || crate::log::timed("save backups", || crate::backups::catch_up(&saved))).await.ok();
            u.offer_saves().await;
            u.show_leftover_banner();
            let Some(id) = u.offer_leftover.take() else { return };
            let mine: Vec<_> = u.leftovers.borrow().iter().filter(|l| l.id == id && !u.is_deleting(l)).cloned().collect();
            if let Some(first) = mine.first() {
                let file = first.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let toast = adw::Toast::builder().use_markup(false).title(format!("{} is installed. Its download, {file}, is still there.", first.name)).button_label("Delete…").timeout(12).build();
                let u2 = u.clone();
                toast.connect_button_clicked(move |_| u2.confirm_delete_leftovers(mine.clone()));
                u.toasts.add_toast(toast);
            }
        });
    }

    /// Opens the drives the banner names (the desktop may ask for the password), then looks
    /// again: their games come back.
    fn open_drives(self: &Rc<Self>) {
        let closed: Vec<_> = self.closed.borrow().iter().map(|(d, _)| d.clone()).collect();
        self.closed_banner.set_revealed(false);
        let u = self.clone();
        glib::spawn_future_local(async move {
            let failed: Vec<String> = gio::spawn_blocking(move || closed.iter().filter_map(|d| crate::drives::open(d).err()).collect()).await.unwrap_or_default();
            for f in failed {
                u.toasts.add_toast(adw::Toast::builder().use_markup(false).title(f).timeout(10).build());
            }
            u.rescan();
        });
    }

    /// What the missing programs are for, and the command installing them (to copy).
    fn explain_missing(&self, missing: &[&crate::programs::Program], steam: Option<&str>) {
        let mut lines: Vec<String> = Vec::new();
        if let Some(how) = steam {
            lines.push(format!("Steam: Lobby needs it for Steam's games and the Protons Windows games run with. Install {how}."));
        }
        lines.extend(missing.iter().map(|p| format!("{}: it {}.", p.name, p.what)));
        let command = (!missing.is_empty()).then(|| crate::programs::install_command(missing));
        if let Some(c) = &command {
            lines.push(format!("Install {} in a terminal:\n{c}", if missing.len() == 1 { "it" } else { "them" }));
        }
        let dialog = adw::AlertDialog::new(Some("Missing on this computer"), Some(&lines.join("\n\n")));
        dialog.add_response("ok", "OK");
        if command.is_some() {
            dialog.add_response("copy", "Copy command");
        }
        let window = self.window.clone();
        dialog.connect_response(None, move |_, response| {
            if let (Some(c), "copy") = (&command, response) {
                window.clipboard().set_text(c);
            }
        });
        dialog.present(Some(&self.window));
    }

    fn show_leftover_banner(&self) {
        let found: Vec<_> = self.leftovers.borrow().iter().filter(|l| !self.is_deleting(l)).cloned().collect();
        let bytes: u64 = found.iter().map(|l| l.bytes).sum();
        self.leftover_banner.set_title(&format!("{} {} of installed games take {}", found.len(), if found.len() == 1 { "download" } else { "downloads" }, crate::windows_saves::size_text(bytes)));
        self.leftover_banner.set_revealed(self.page.get() == Page::Downloads && !found.is_empty() && self.search.text().is_empty());
    }

    /// The downloads whose game is installed, each with a box: what's ticked is deleted. Ones
    /// Lobby can't say where to get again start unticked.
    fn clean_up(self: &Rc<Self>) {
        use crate::leftovers::Again;
        let found = self.leftovers.borrow().clone();
        let no_trash = found.iter().any(|l| !l.trash);
        let group = adw::PreferencesGroup::builder()
            .description(format!(
                "Archives, installers and repacks whose game is installed: the games stay as they are. Ones Lobby doesn't know where to get again start unticked.{}",
                if no_trash { " Ones marked \"no Trash\" are on a drive without a Trash: deleting them is for good." } else { "" }
            ))
            .build();
        let delete = gtk::Button::builder().label("Delete").build();
        delete.add_css_class("destructive-action");
        let ticks: Rc<RefCell<Vec<(gtk::CheckButton, crate::leftovers::Leftover)>>> = Rc::default();
        let update = {
            let (ticks, delete) = (ticks.clone(), delete.clone());
            move || {
                let chosen: Vec<u64> = ticks.borrow().iter().filter(|(c, _)| c.is_active()).map(|(_, l)| l.bytes).collect();
                delete.set_label(&if chosen.is_empty() { "Delete".to_string() } else { format!("Delete {} ({})", chosen.len(), crate::windows_saves::size_text(chosen.iter().sum())) });
                delete.set_sensitive(!chosen.is_empty());
            }
        };
        for l in found {
            let file = l.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if self.is_deleting(&l) {
                group.add(&adw::ActionRow::builder().title(&l.name).subtitle(format!("{file} · Deleting…")).subtitle_lines(0).use_markup(false).sensitive(false).build());
                continue;
            }
            let gone_for_good = if l.trash { "" } else { " · no Trash" };
            let row = adw::ActionRow::builder().title(&l.name).subtitle(format!("{file} · {} · {}{gone_for_good}", crate::windows_saves::size_text(l.bytes), l.again.describe())).subtitle_lines(0).use_markup(false).build();
            let check = gtk::CheckButton::builder().active(l.again != Again::Unknown).valign(gtk::Align::Center).build();
            row.add_prefix(&check);
            row.set_activatable_widget(Some(&check));
            if let Some(url) = l.again.url().map(str::to_string) {
                let open = gtk::Button::builder().icon_name("adw-external-link-symbolic").tooltip_text("Open where it can be downloaded again").valign(gtk::Align::Center).build();
                open.add_css_class("flat");
                let w = self.window.clone();
                open.connect_clicked(move |_| gtk::UriLauncher::new(&url).launch(Some(&w), gio::Cancellable::NONE, |_| {}));
                row.add_suffix(&open);
            }
            let up = update.clone();
            check.connect_toggled(move |_| up());
            ticks.borrow_mut().push((check, l));
            group.add(&row);
        }
        update();
        let page = adw::PreferencesPage::new();
        page.add(&group);
        let header = adw::HeaderBar::new();
        header.pack_end(&delete);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&page));
        let dialog = adw::Dialog::builder().title("Downloads of installed games").content_width(680).content_height(640).child(&view).build();
        let (u, d) = (self.clone(), dialog.clone());
        delete.connect_clicked(move |_| {
            let chosen: Vec<_> = ticks.borrow().iter().filter(|(c, _)| c.is_active()).map(|(_, l)| l.clone()).collect();
            d.close();
            u.confirm_delete_leftovers(chosen);
        });
        dialog.present(Some(&self.window));
    }

    /// Asks, saying what's deleted for good (drives without a Trash), then deletes and looks
    /// again.
    fn confirm_delete_leftovers(self: &Rc<Self>, mut chosen: Vec<crate::leftovers::Leftover>) {
        chosen.retain(|l| !self.is_deleting(l));
        if chosen.is_empty() {
            return;
        }
        let bytes: u64 = chosen.iter().map(|l| l.bytes).sum();
        let for_good = chosen.iter().filter(|l| !l.trash).count();
        let heading = match chosen.as_slice() {
            [one] => format!("Delete the download of {}?", one.name),
            more => format!("Delete {} downloads?", more.len()),
        };
        let trash = match (for_good, chosen.len()) {
            (0, 1) => "It goes to the Trash.".to_string(),
            (0, _) => "They go to the Trash.".to_string(),
            (1, 1) => "It's deleted for good: its drive has no Trash.".to_string(),
            (f, n) if f == n => "They're deleted for good: their drive has no Trash.".to_string(),
            (f, _) => format!("{f} of them are deleted for good (their drive has no Trash); the others go to the Trash."),
        };
        let games = match chosen.as_slice() {
            [one] if !one.installed => match one.again {
                crate::leftovers::Again::Unknown => "The game isn't installed: to play it, you'd have to download it again.".to_string(),
                _ => format!("The game isn't installed: to play it, you'd have to download it again ({}).", one.again.describe()),
            },
            [_] => "The game stays installed.".into(),
            _ => "The games stay installed.".into(),
        };
        let dialog = adw::AlertDialog::new(Some(&heading), Some(&format!("This frees {}. {games} {trash}", crate::windows_saves::size_text(bytes))));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("delete", "Delete");
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let u = self.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "delete" {
                return;
            }
            u.delete_leftovers(chosen.clone());
        });
        dialog.present(Some(&self.window));
    }

    fn is_deleting(&self, l: &crate::leftovers::Leftover) -> bool {
        self.deleting.borrow().contains_key(&l.path)
    }

    /// Deletes them one after another. Each is said to be going from now on, in place of its
    /// Delete button, and is off every list the moment it's gone, not after the next scan.
    fn delete_leftovers(self: &Rc<Self>, mut chosen: Vec<crate::leftovers::Leftover>) {
        chosen.retain(|l| !self.is_deleting(l));
        if chosen.is_empty() {
            return;
        }
        self.deleting.borrow_mut().extend(chosen.iter().map(|l| (l.path.clone(), None)));
        self.show_page_state();
        self.show_leftover_banner();
        let u = self.clone();
        glib::spawn_future_local(async move {
            // Still a download of an installed game, or still not installed: looked at again now.
            let (any_installed, ids) = (chosen.iter().any(|l| l.installed), chosen.iter().filter(|l| !l.installed).map(|l| l.id.clone()).collect::<HashSet<_>>());
            let still = gio::spawn_blocking(move || {
                let games = Library::load().map(|l| l.games).unwrap_or_default();
                let mut still = if any_installed { crate::leftovers::find(&games) } else { Vec::new() };
                still.extend(games.iter().filter(|g| ids.contains(&g.id)).flat_map(|g| crate::leftovers::of(g, &games)));
                still
            })
            .await
            .unwrap_or_default();
            let (mut freed, mut errors) = (0, Vec::new());
            for l in chosen {
                let (path, l_installed, now) = (l.path.clone(), l.installed, still.iter().find(|s| s.path == l.path).cloned());
                let deleted = gio::spawn_blocking(move || {
                    slow_for_checking("delete");
                    match now {
                        _ if !path.exists() => Ok(()),
                        Some(l) => crate::leftovers::remove(&l, l.trash).map(|_| ()),
                        None if l_installed => Err(format!("{} isn't a download of an installed game any more.", path.display())),
                        None => Err(format!("{} isn't only this game's download any more.", path.display())),
                    }
                })
                .await
                .unwrap_or_else(|_| Err(format!("{}: it stopped with an error.", l.path.display())));
                match deleted {
                    Ok(()) => {
                        freed += l.bytes;
                        u.deleting.borrow_mut().insert(l.path.clone(), Some(u.scans.get()));
                        u.leftovers.borrow_mut().retain(|o| o.path != l.path);
                        // Nothing left of it: its card goes too.
                        if !l.installed && !still.iter().any(|s| s.id == l.id && s.path.exists()) {
                            u.went(std::slice::from_ref(&l.id));
                        }
                    }
                    Err(e) => {
                        u.deleting.borrow_mut().remove(&l.path);
                        errors.push(e);
                    }
                }
                u.show_page_state();
                u.show_leftover_banner();
            }
            if errors.is_empty() {
                u.toast(&format!("{} freed.", crate::windows_saves::size_text(freed)));
            } else {
                u.alert("Some downloads couldn't be deleted", &errors.join("\n"));
            }
            u.rescan();
        });
    }

    /// Games that are uninstalled: out of the window now and for good, whatever the library is
    /// read again from or a scan begun before still lists. The next scan shows what's left of
    /// them (its download, a store's game as not installed).
    fn went(self: &Rc<Self>, ids: &[String]) {
        self.uninstalled.borrow_mut().extend(ids.iter().map(|id| (id.clone(), self.scans.get())));
        let saved = self.change_lib(|lib| {
            for id in ids {
                if let Some(g) = lib.get_mut(id) {
                    g.gone = true;
                }
            }
        });
        if let Err(e) = saved {
            crate::log::line(&format!("couldn't save the library: {e}"));
        }
        self.leftovers.borrow_mut().retain(|l| !ids.contains(&l.id));
        let page = self.open_page.borrow().as_ref().filter(|(id, _)| ids.contains(id)).and_then(|(_, p)| p.upgrade());
        if let Some(page) = page {
            page.force_close();
        }
        self.fill();
    }

    /// The open game page as the work on its game is now: "Uninstalling…" (or what runs) in
    /// place of what can't be pressed meanwhile, "Deleting…" in place of Delete, and a deleted
    /// download's row gone.
    fn show_page_state(&self) {
        self.page_buttons.borrow_mut().retain(|(_, b, ..)| b.upgrade().is_some());
        for (id, button, label, works) in self.page_buttons.borrow().iter() {
            let Some(button) = button.upgrade() else { continue };
            let busy = self.installing.borrow().iter().find(|(i, ..)| i == id).map(|(_, _, what)| *what);
            // What runs, on Play and on the button that started it; the others only go grey.
            let says = busy.filter(|what| ["Play", "Install"].contains(label) || what.trim_end_matches("ing…").starts_with(label.trim_end_matches(['…', 'e'])));
            button.set_label(says.unwrap_or(label));
            button.set_sensitive(busy.is_none() && *works);
            if *label == UPDATE && busy.is_none() {
                button.set_visible(self.game(id).is_some_and(|g| g.update().is_some()));
            }
        }
        self.download_rows.borrow_mut().retain(|(_, r, _)| r.upgrade().is_some());
        for (l, row, button) in self.download_rows.borrow().iter() {
            let (Some(row), Some(button)) = (row.upgrade(), button.upgrade()) else { continue };
            let state = self.deleting.borrow().get(&l.path).copied();
            row.set_visible(!matches!(state, Some(Some(_))) && l.path.exists());
            button.set_label(if state.is_some() { "Deleting…" } else { "Delete…" });
            // Not while its game goes: it would be the only copy. Nor while it's installed from,
            // or still coming.
            button.set_sensitive(state.is_none() && !self.is_installing(&l.id) && (l.installed || !self.downloading.borrow().contains(&l.id)));
        }
        self.show_running();
    }

    fn page_button(&self, id: &str, button: &gtk::Button, label: &'static str) {
        self.page_buttons.borrow_mut().push((id.to_string(), button.downgrade(), label, button.is_sensitive()));
    }

    /// Names go in as they are: libadwaita reads titles, subtitles and descriptions as markup
    /// unless told not to, and one with a & (Hela: of Mice & Magic) then shows nothing. So
    /// `use_markup(false)` on whatever holds a name, a path or an error, or
    /// `glib::markup_escape_text` where there's no such setting (a group's or a status page's
    /// description).
    fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::builder().use_markup(false).title(text).timeout(4).build());
    }

    fn alert(&self, heading: &str, body: &str) {
        let dialog = adw::AlertDialog::new(Some(heading), Some(body));
        dialog.add_response("ok", "OK");
        dialog.present(Some(&self.window));
    }

    fn rescan(self: &Rc<Self>) {
        if self.scanning.replace(true) {
            self.scan_again.set(true);
            return;
        }
        self.show_busy();
        let scan = self.scans.get() + 1;
        self.scans.set(scan);
        let u = self.clone();
        glib::spawn_future_local(async move {
            crate::log::line("scan starts");
            let found = gio::spawn_blocking(|| crate::log::timed("scan", crate::find_games).map(|games| (games, crate::drives::closed_names())).inspect(|_| slow_for_checking("scan"))).await;
            u.scanning.set(false);
            u.show_busy();
            match found {
                Ok(Ok((games, closed))) => {
                    // What went after this scan began, it may have seen still there.
                    u.uninstalled.borrow_mut().retain(|_, since| *since >= scan);
                    u.deleting.borrow_mut().retain(|_, since| since.is_none_or(|s| s >= scan));
                    if let Err(e) = u.change_lib(|lib| crate::log::timed("scan: matching the saved library", || {
                        lib.update(games);
                        let saved = crate::backups::ids();
                        lib.forget_missing(&closed, &saved);
                        for id in u.uninstalled.borrow().keys() {
                            if let Some(g) = lib.get_mut(id) {
                                g.gone = true;
                            }
                        }
                    })) {
                        u.toast(&format!("Couldn't save the library: {e}"));
                    }
                    let games = u.lib.borrow().games.clone();
                    let played = games.clone();
                    gio::spawn_blocking(move || crate::playtime::take_in(&played)).await.ok();
                    u.downloading.replace(gio::spawn_blocking(still_downloading(&games)).await.unwrap_or_default());
                    u.fill();
                    u.watch_steam();
                    u.watch_flashpoint();
                    u.find_leftovers();
                    // Lutris's, Faugus's and Steam shortcuts' games become Lobby's own (shown as
                    // such after a rescan), and app-menu entries start games as Play does.
                    let taking = games.clone();
                    let taken = gio::spawn_blocking(move || crate::taken::take_over(&taking)).await.unwrap_or_default();
                    let moved = games.clone();
                    if !taken.is_empty() || gio::spawn_blocking(move || crate::heal_once(&moved)).await.unwrap_or(false) {
                        u.scan_again.set(true);
                    } else {
                        // What imported games need becomes Lobby's (their Wine prefixes moved,
                        // launchers' Proton builds copied): looked at again after.
                        let importing = games.clone();
                        let imported = gio::spawn_blocking(move || crate::log::timed("importing", || crate::import::run(&importing, false))).await.unwrap_or_default();
                        let placing = games.clone();
                        let placed = gio::spawn_blocking(move || crate::log::timed("windows setups", || crate::setups::run(&placing, false))).await.unwrap_or_default();
                        if imported.iter().chain(&placed).any(|l| l.starts_with('✓')) {
                            u.scan_again.set(true);
                        }
                    }
                    gio::spawn_blocking(move || {
                        crate::repair_entries();
                        crate::log::timed("app-menu entries' protection", || crate::sandbox::sync_shortcuts(&games))
                    });
                }
                Ok(Err(e)) => u.alert("Couldn't look for games", &e),
                Err(_) => u.alert("Couldn't look for games", "The scan stopped with an error."),
            }
            if u.scan_again.take() {
                u.rescan();
            } else {
                u.refresh_stores();
                u.check_free();
            }
        });
    }

    /// Steam installing or removing a game, from this window or not: the library is looked at
    /// again once the list of installed games has changed (manifests change all through a
    /// download). Each scan adds libraries Steam has got since.
    fn watch_steam(self: &Rc<Self>) {
        let Some(home) = crate::sources::Home::find() else { return };
        self.steam_installed.replace(crate::sources::steam::installed_ids(&home));
        for lib in crate::sources::steam::known_libraries(&home) {
            let dir = lib.join("steamapps");
            if self.steam_watch.borrow().contains_key(&dir) {
                continue;
            }
            let Ok(monitor) = gio::File::for_path(&dir).monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) else { continue };
            let u = Rc::downgrade(self);
            monitor.connect_changed(move |_, file, _, _| {
                if file.basename().is_some_and(|n| n.to_string_lossy().starts_with("appmanifest_")) {
                    if let Some(u) = u.upgrade() {
                        u.steam_changed();
                    }
                }
            });
            self.steam_watch.borrow_mut().insert(dir, monitor);
        }
    }

    /// Looks for games again when one was played or deleted in Flashpoint itself. Its catalogue
    /// changes for other reasons too: only when its list of games did.
    fn watch_flashpoint(self: &Rc<Self>) {
        if !self.flashpoint_watch.borrow().is_empty() {
            return;
        }
        for dir in crate::flashpoint::watched() {
            let Ok(monitor) = gio::File::for_path(&dir).monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) else { continue };
            let u = Rc::downgrade(self);
            monitor.connect_changed(move |_, file, _, _| {
                // Not flashpoint.sqlite-shm: reading the catalogue changes it.
                let ours = file.basename().is_some_and(|n| n.to_string_lossy().ends_with(".zip") || n == Path::new("flashpoint.sqlite-wal") || n == Path::new("flashpoint.sqlite"));
                if let Some(u) = u.upgrade().filter(|_| ours) {
                    u.flashpoint_changed();
                }
            });
            self.flashpoint_watch.borrow_mut().push(monitor);
        }
        let u = self.clone();
        glib::spawn_future_local(async move {
            u.flashpoint_games.replace(gio::spawn_blocking(flashpoint_ids).await.unwrap_or_default());
        });
    }

    fn flashpoint_changed(self: &Rc<Self>) {
        if self.flashpoint_looking.replace(true) {
            return;
        }
        let u = self.clone();
        glib::spawn_future_local(async move {
            glib::timeout_future_seconds(3).await;
            u.flashpoint_looking.set(false);
            let Ok(now) = gio::spawn_blocking(flashpoint_ids).await else { return };
            crate::log::line(&format!("Flashpoint changed: {} games there", now.len()));
            if now != *u.flashpoint_games.borrow() {
                u.flashpoint_games.replace(now);
                u.rescan();
            }
        });
    }

    fn steam_changed(self: &Rc<Self>) {
        if self.steam_looking.replace(true) {
            return;
        }
        let u = self.clone();
        glib::spawn_future_local(async move {
            glib::timeout_future_seconds(3).await;
            u.steam_looking.set(false);
            let now = gio::spawn_blocking(|| crate::sources::Home::find().map(|h| crate::sources::steam::installed_ids(&h))).await.ok().flatten();
            let Some(now) = now.filter(|now| *now != *u.steam_installed.borrow()) else { return };
            // Uninstalled in Steam, with no other copy here: it goes now, not after the scan.
            let removed: Vec<u32> = u.steam_installed.borrow().difference(&now).copied().collect();
            let went: Vec<String> = u
                .lib
                .borrow()
                .games
                .iter()
                .filter(|g| !g.gone && !u.is_installing(&g.id) && g.entries.iter().any(|e| e.source == Source::Steam && e.keys.iter().any(|k| matches!(k, Key::SteamApp(id) if removed.contains(id)))))
                .filter(|g| matches!(crate::uninstall::parts(g).as_slice(), [(_, crate::uninstall::How::Steam(id))] if removed.contains(id)))
                .map(|g| g.id.clone())
                .collect();
            if !went.is_empty() {
                u.went(&went);
            }
            u.rescan();
        });
    }

    /// Store lists and update checks more than a few hours old are fetched again in the
    /// background (a minute or so), then the library is looked at again.
    fn refresh_stores(self: &Rc<Self>) {
        if !crate::stores::stale() || self.refreshing_stores.replace(true) {
            return;
        }
        self.show_busy();
        let u = self.clone();
        glib::spawn_future_local(async move {
            let _ = gio::spawn_blocking(|| crate::log::timed("store lists and updates", crate::stores::refresh_stale)).await;
            u.refreshing_stores.set(false);
            u.show_busy();
            u.rescan();
        });
    }

    /// The refresh button (F5): the library and what the store accounts own, looked at now, and
    /// said so while it lasts.
    fn refresh(self: &Rc<Self>) {
        self.busy_asked.set(true);
        self.rescan();
        self.refresh_owned();
    }

    /// What the store accounts own is fetched again now (a few seconds),
    /// then the library is looked at again, so a game just claimed on Epic's or GOG's site
    /// shows and leaves the free games to claim. Steam's are read at each scan anyway.
    fn refresh_owned(self: &Rc<Self>) {
        if !crate::stores::Store::ALL.into_iter().any(|s| s.account().is_some()) || self.refreshing_stores.replace(true) {
            return;
        }
        self.show_busy();
        let u = self.clone();
        glib::spawn_future_local(async move {
            let _ = gio::spawn_blocking(crate::stores::refresh_owned_all).await;
            u.refreshing_stores.set(false);
            u.show_busy();
            u.rescan();
        });
    }

    /// Says under the header what runs: at once when the refresh button was pressed. Lobby's own
    /// looks in the background say nothing (the user's wish: nothing on screen changes unless
    /// it has to), but for a scan over 10 seconds: the first after a restart can walk the
    /// drives for over a minute, and new games seemed missing until then. The first scan into
    /// an empty library has its own page instead.
    fn show_busy(self: &Rc<Self>) {
        let turn = self.busy_turn.get().wrapping_add(1);
        self.busy_turn.set(turn);
        let asked = self.busy_asked.get();
        let text = if self.scanning.get() {
            SCANNING
        } else if self.refreshing_stores.get() && asked {
            "Checking your store accounts for new games and updates…"
        } else {
            ""
        };
        if text.is_empty() || self.lib.borrow().games.is_empty() {
            self.set_busy_shown(false);
            if !self.scanning.get() && !self.refreshing_stores.get() {
                self.busy_asked.set(false);
            }
            return;
        }
        self.busy_label.set_label(text);
        let u = self.clone();
        let show = move || {
            if u.busy_turn.get() == turn && u.busy.opacity() == 0.0 {
                u.set_busy_shown(true);
                crate::log::line(&format!("shown: {}", u.busy_label.label()));
            }
        };
        if asked { show() } else { glib::timeout_add_local_once(std::time::Duration::from_secs(10), show); }
    }

    /// The busy bar's words and spinner shown or not, in the room it always keeps.
    fn set_busy_shown(&self, shown: bool) {
        self.busy.set_opacity(if shown { 1.0 } else { 0.0 });
        self.busy_spinner.set_spinning(shown);
    }

    fn game(&self, id: &str) -> Option<Game> {
        self.lib.borrow().games.iter().find(|g| g.id == id).cloned()
    }

    /// Notes it as played now, and moves its card to the front of Continue playing: the row
    /// was only made again after a scan, so a Steam game played with the window open stayed
    /// behind games played the day before.
    fn played(self: &Rc<Self>, id: &str, entry: Option<Entry>) {
        let _ = self.change_lib(|lib| {
            if let Some(g) = lib.get_mut(id) {
                g.played = Some(store::now());
                g.entries.extend(entry);
            }
        });
        self.fill();
    }

    /// Changes the library as it is saved now, saves it and keeps it: a `lobby` command
    /// (launch options, protection, a scan) may have changed it since this window read it,
    /// and saving the window's own copy would undo that (a launch option set in a terminal
    /// was lost when a game was played from an open window).
    fn change_lib(&self, change: impl FnOnce(&mut Library)) -> Result<(), String> {
        let mut lib = self.lib.borrow_mut();
        if let Some(saved) = Library::load() {
            *lib = saved;
        }
        change(&mut lib);
        lib.save()
    }

    /// Downloads marked as still coming, looked at again: a card changes once one finishes.
    fn look_for_finished_downloads(self: &Rc<Self>) {
        let games = self.lib.borrow().games.clone();
        let u = self.clone();
        glib::spawn_future_local(async move {
            let now = gio::spawn_blocking(still_downloading(&games)).await.unwrap_or_default();
            u.looking_for_downloads.set(false);
            if now != *u.downloading.borrow() {
                u.downloading.replace(now);
                u.fill();
            }
        });
    }

    fn is_installing(&self, id: &str) -> bool {
        self.installing.borrow().iter().any(|(i, ..)| i == id)
    }

    /// Gets a Flash game into Flashpoint, then plays it. Flashpoint isn't here the first time:
    /// asked about, as it's big.
    fn get_flash(self: &Rc<Self>, id: &str, pick: &'static crate::sources::flash::Pick) {
        if self.is_installing(id) {
            return;
        }
        let (u, id) = (self.clone(), id.to_string());
        glib::spawn_future_local(async move {
            if !crate::flashpoint::installed() {
                let alert = adw::AlertDialog::new(
                    Some(&format!("{} needs Flashpoint", pick.name)),
                    Some(&format!("Flashpoint is a free archive that keeps old Flash games playable. Lobby can install it ({}): once, for every Flash game here. Each game is then downloaded from Flashpoint the first time you play it. Flashpoint goes in your app menu too, with everything else it has.", crate::flashpoint::SIZE)),
                );
                alert.add_responses(&[("cancel", "Not now"), ("install", "Install Flashpoint")]);
                alert.set_response_appearance("install", adw::ResponseAppearance::Suggested);
                alert.set_default_response(Some("install"));
                if alert.choose_future(Some(&u.window)).await != "install" {
                    return;
                }
                u.toast("Installing Flashpoint: a few minutes…");
                let done = u.with_progress(&id, "Installing…", crate::flashpoint::install).await.unwrap_or_else(|| Err("it stopped with an error".into()));
                if let Err(e) = done {
                    u.alert("Flashpoint couldn't be installed", &e);
                    return;
                }
            }
            let done = u.with_progress(&id, "Downloading…", move |p| crate::flashpoint::fetch(pick.id, p)).await.unwrap_or_else(|| Err("it stopped with an error".into()));
            if let Err(e) = done {
                u.alert(&format!("{} couldn't be downloaded", pick.name), &e);
                return;
            }
            let _ = u.change_lib(|lib| {
                lib.get_mut(&id).map(crate::sources::flash::is_here);
            });
            u.play(&id);
        });
    }

    /// Unpacks or installs a download, or downloads a game owned in a store, sets it up with
    /// gamefix, then looks for games again, so it shows as installed. The card shows how far
    /// it is meanwhile.
    fn install(self: &Rc<Self>, id: &str) {
        let Some(game) = self.game(id) else { return };
        if self.is_installing(&game.id) {
            return;
        }
        if let Some(appid) = crate::install::steam_owned(&game) {
            match crate::install::install_with_steam(&game, appid) {
                Ok(()) => self.toast(&format!("Steam's install window for {} is opening. Once Steam has installed it, it shows here as installed.", game.name)),
                Err(e) => self.alert(&format!("Steam couldn't be opened for {}", game.name), &e),
            }
            return;
        }
        if let Some(app) = crate::sources::apps::wanted(&game) {
            self.toast(&format!("Installing {} from Flathub for {}…", app.app, game.name));
            let u = self.clone();
            let id = game.id.clone();
            glib::spawn_future_local(async move {
                let result = u.with_progress(&id, "Installing…", move |_| crate::sources::apps::install(app)).await.unwrap_or_else(|| Err("The install stopped with an error.".into()));
                match result {
                    Ok(()) => {
                        u.toast(&format!("{} is installed. {}", app.app, app.first_time_plain));
                        u.rescan();
                    }
                    Err(e) => {
                        u.fill();
                        u.alert(&format!("{} couldn't be installed", game.name), &e);
                    }
                }
            });
            return;
        }
        if game.kind == Kind::Owned {
            let store = crate::install::owned_in(&game).map_or("the store", |(s, _)| s.name());
            self.toast(&format!("Downloading {} from {store}…", game.name));
        } else {
            let Some(file) = crate::install::download(&game) else {
                self.alert(&format!("{} can't be installed", game.name), "Its download isn't there any more.");
                return;
            };
            let installer = !file.extension().is_some_and(|e| ["zip", "rar", "7z", "gz", "tgz", "xz", "bz2"].contains(&e.to_string_lossy().to_lowercase().as_str()));
            self.toast(&if installer { format!("Installing {}: its installer opens in a moment; click through it.", game.name) } else { format!("Unpacking {}…", game.name) });
        }
        let u = self.clone();
        glib::spawn_future_local(async move {
            let g = game.clone();
            // A store's install reports how much is downloaded; unpacking an archive doesn't.
            let what = if game.kind == Kind::Owned { "Downloading…" } else { "Installing…" };
            let placed = u.with_progress(&game.id, what, move |p| crate::install::place(&g, p)).await.unwrap_or_else(|| Err("The install stopped with an error.".into()));
            let result = match placed {
                Ok(placed) => {
                    // Java or a runner from Flathub first, when the game needs one: asked.
                    let target = placed.target.clone();
                    let need = gio::spawn_blocking(move || launch::setup_need(&target).map(|n| {
                        let described = n.describe();
                        (n, described)
                    }))
                    .await
                    .ok()
                    .flatten();
                    if let Some((need, (what, size))) = need {
                        if u.ask_install_need(&game.name, &what, size.as_deref()).await {
                            let installed = u.with_progress(&game.id, "Installing…", move |_| need.install()).await.unwrap_or_else(|| Err("it stopped with an error".into()));
                            if let Err(e) = installed {
                                u.alert(&format!("{what} couldn't be installed"), &e);
                            }
                        }
                    }
                    u.with_progress(&game.id, "Setting up…", move |_| crate::install::set_up(placed)).await.ok_or_else(|| "gamefix stopped with an error.".to_string())
                }
                Err(e) => Err(e),
            };
            if result.is_err() {
                u.fill();
            }
            match result {
                Ok(done) => {
                    // Played inside the install (its installer started it at the end).
                    if let Some((start, end)) = done.played {
                        crate::playtime::session(&game.id, start, end);
                    }
                    let failed = done.lines.iter().any(|l| l.starts_with('✗'));
                    match (&done.entry, failed) {
                        (Some(_), false) if !done.extras.is_empty() => u.toast(&format!("{} is installed, with {} downloaded beside it. Press Play to start it.", game.name, and_list(&done.extras))),
                        (Some(_), false) => u.toast(&format!("{} is installed. Press Play to start it.", game.name)),
                        (Some(_), true) => u.alert(&format!("{} is installed, with a warning", game.name), &done.lines.join("\n")),
                        (None, _) => u.alert(&format!("{} couldn't be set up", game.name), &done.lines.join("\n")),
                    }
                    if done.entry.is_some() {
                        u.just_installed.replace(Some((game.id.clone(), Vec::new())));
                        u.offer_leftover.replace(Some(game.id.clone()));
                    }
                    u.rescan();
                }
                Err(e) => u.alert(&format!("{} couldn't be installed", game.name), &e),
            }
        });
    }

    /// Where the game's files are, with Move… when Lobby can move them (else why not).
    fn files_group(self: &Rc<Self>, game: &Game, page: &Rc<RefCell<Option<adw::Dialog>>>) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::new();
        let row = adw::ActionRow::builder().title("Files").use_markup(false).build();
        match crate::moving::plan(game) {
            Ok(plan) => {
                row.set_subtitle(&format!("{}{}", plan.from.display(), if plan.prefix { " (its Windows setup, with the game in it)" } else { "" }));
                let button = gtk::Button::builder().label("Move…").valign(gtk::Align::Center).tooltip_text("Move it to another folder or drive").build();
                let (u, id, page) = (self.clone(), game.id.clone(), page.clone());
                button.connect_clicked(move |_| {
                    if let Some(d) = page.borrow().as_ref() {
                        d.close();
                    }
                    u.move_game(&id);
                });
                self.page_button(&game.id, &button, "Move…");
                row.add_suffix(&button);
            }
            Err(why) => row.set_subtitle(&why),
        }
        group.add(&row);
        // The download it came from, still on the drive.
        for l in self.leftovers.borrow().iter().filter(|l| l.id == game.id) {
            group.add(&self.download_row(l, page));
        }
        group
    }

    /// A download on its game's page, with Delete….
    fn download_row(self: &Rc<Self>, l: &crate::leftovers::Leftover, page: &Rc<RefCell<Option<adw::Dialog>>>) -> adw::ActionRow {
        let gone_for_good = if l.trash { "" } else { " · its drive has no Trash: deleting is for good" };
        let more = match l.parts.len() {
            0 => String::new(),
            1 => " and 1 more file".into(),
            n => format!(" and {n} more files"),
        };
        let row = adw::ActionRow::builder().title(if l.installed { "Its download" } else { "Delete download" }).subtitle(format!("{}{more} · {} · {}{gone_for_good}", l.path.display(), crate::windows_saves::size_text(l.bytes), l.again.describe())).subtitle_lines(0).use_markup(false).build();
        let button = gtk::Button::builder().label("Delete…").valign(gtk::Align::Center).build();
        if l.installed {
            button.set_tooltip_text(Some("The game stays installed"));
        } else {
            button.add_css_class("destructive-action");
        }
        self.download_rows.borrow_mut().push((l.clone(), row.downgrade(), button.downgrade()));
        let (u, l, page) = (self.clone(), l.clone(), page.clone());
        button.connect_clicked(move |_| {
            if let Some(d) = page.borrow().as_ref() {
                d.close();
            }
            u.confirm_delete_leftovers(vec![l.clone()]);
        });
        row.add_suffix(&button);
        row
    }

    /// Deleting a download that isn't installed, where an installed game's page has Uninstall.
    /// Looked up in the background: a repack's folder is measured, on a drive that may sleep.
    fn delete_download_group(self: &Rc<Self>, game: &Game, page: &Rc<RefCell<Option<adw::Dialog>>>) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::new();
        // In its place from the start: the page is only as tall as what it opens with.
        let looking = adw::ActionRow::builder().title("Delete download").subtitle("Looking at its files…\n").build();
        group.add(&looking);
        let (u, shown, game, games, page) = (self.clone(), group.clone(), game.clone(), self.lib.borrow().games.clone(), page.clone());
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(move || crate::leftovers::of(&game, &games)).await.unwrap_or_default();
            shown.remove(&looking);
            for l in &found {
                shown.add(&u.download_row(l, &page));
            }
            if found.is_empty() {
                shown.add(&adw::ActionRow::builder().title("Delete download").subtitle("Lobby can't tell which files are only this download's: delete them yourself.").build());
            }
            u.show_page_state();
        });
        group
    }

    /// Asks where to (each drive's games folder with its free room, or any folder), confirms,
    /// then moves it with a bar on its card.
    fn move_game(self: &Rc<Self>, id: &str) {
        let Some(game) = self.game(id) else { return };
        let Ok(plan) = crate::moving::plan(&game) else { return };
        let u = self.clone();
        glib::spawn_future_local(async move {
            let from = plan.from.clone();
            let steam = plan.steam.is_some();
            let (choices, (_, bytes)) = gio::spawn_blocking(move || (if steam { crate::moving::steam_libraries() } else { move_choices() }, crate::moving::measure(&from))).await.unwrap_or_default();
            let windows = if plan.prefix { " It lives in its Windows setup (Wine prefix), which Proton needs on a Linux-format drive, so Windows-format ones are greyed out." } else { "" };
            let how = if steam {
                "It's Steam's game, so it goes into the Steam library you pick, with its Windows setup and Workshop files. Steam is closed for the move and opened again after. A library on a Windows-format drive is greyed out: Proton can't keep a game's Windows setup there."
            } else if plan.file {
                "It's one file among other things, so only that file moves, into a folder named after the game in the folder you pick."
            } else {
                "It goes into a folder of its own name in the folder you pick."
            };
            let group = adw::PreferencesGroup::builder().description(format!("{} takes {}. {how}{windows}", glib::markup_escape_text(&game.name), crate::windows_saves::size_text(bytes))).build();
            let page = adw::PreferencesPage::new();
            page.add(&group);
            let view = adw::ToolbarView::new();
            view.add_top_bar(&adw::HeaderBar::new());
            view.set_content(Some(&page));
            let dialog = adw::Dialog::builder().title(format!("Move {}", game.name)).content_width(560).content_height(460).child(&view).build();
            for (title, folder, free, windows) in choices {
                // Where it already is: listed, so the drive isn't missing, but not a choice.
                let here = crate::moving::target(&plan, &folder).is_some_and(|t| crate::library::norm(&t) == crate::library::norm(&plan.from));
                let room = if here { "it's here now".to_string() } else { format!("{} free", crate::windows_saves::size_text(free)) };
                let row = adw::ActionRow::builder().title(&title).subtitle(format!("{} · {room}{}", folder.display(), if windows { " · Windows format" } else { "" })).activatable(true).use_markup(false).build();
                row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
                let tight = free < bytes + bytes / 50 + (100 << 20) && !plan.from.starts_with(&folder);
                row.set_sensitive(!here && !tight && !(windows && (plan.prefix || steam)));
                let (u, d, id) = (u.clone(), dialog.clone(), game.id.clone());
                row.connect_activated(move |_| {
                    d.close();
                    u.move_to(&id, folder.clone(), bytes);
                });
                group.add(&row);
            }
            let other = adw::ActionRow::builder().title("Choose a folder…").activatable(true).build();
            other.add_suffix(&gtk::Image::from_icon_name("folder-open-symbolic"));
            let (u2, d, id) = (u.clone(), dialog.clone(), game.id.clone());
            other.connect_activated(move |_| {
                let (u, d, id) = (u2.clone(), d.clone(), id.clone());
                glib::spawn_future_local(async move {
                    if let Some(into) = gtk::FileDialog::builder().title("Move it into").modal(true).build().select_folder_future(Some(&u.window)).await.ok().and_then(|f| f.path()) {
                        d.close();
                        u.move_to(&id, into, bytes);
                    }
                });
            });
            // Steam's games only go into Steam's libraries.
            if !steam {
                group.add(&other);
            }
            dialog.present(Some(&u.window));
        });
    }

    /// Confirms moving the game into `into`, then moves it with a bar on its card.
    fn move_to(self: &Rc<Self>, id: &str, into: std::path::PathBuf, bytes: u64) {
        let Some(game) = self.game(id) else { return };
        let plan = match crate::moving::plan(&game) {
            Ok(p) => p,
            Err(e) => return self.alert(&format!("{} can't be moved", game.name), &e),
        };
        let Some(to) = crate::moving::target(&plan, &into) else { return };
        let u = self.clone();
        glib::spawn_future_local(async move {
            let dev = |p: &Path| std::fs::metadata(p).ok().map(|m| std::os::unix::fs::MetadataExt::dev(&m));
            let how = if dev(&plan.from) == dev(&into) { "It's the same drive, so it's quick.".to_string() } else { format!("Its files ({}) are copied there and checked; then the old copy in {} is deleted. It can't be played until that's done.", crate::windows_saves::size_text(bytes), plan.from.display()) };
            let alert = adw::AlertDialog::new(Some(&format!("Move {} to {}?", game.name, to.display())), Some(&how));
            alert.add_responses(&[("cancel", "Cancel"), ("move", "Move")]);
            alert.set_response_appearance("move", adw::ResponseAppearance::Suggested);
            if alert.choose_future(Some(&u.window)).await != "move" {
                return;
            }
            let g = game.clone();
            let moved = u.with_progress(&game.id, "Moving…", move |p| crate::moving::move_game(&g, &into, p)).await.unwrap_or_else(|| Err("it stopped with an error".into()));
            match moved {
                Ok(_) => u.toast(&format!("{} is in {} now.", game.name, to.display())),
                Err(e) => u.alert(&format!("{} wasn't moved", game.name), &e),
            }
            u.rescan();
        });
    }

    /// Uninstalling, at the bottom of a game's page: a button when lobby can, else who can.
    fn uninstall_group(self: &Rc<Self>, game: &Game, page: &Rc<RefCell<Option<adw::Dialog>>>) -> adw::PreferencesGroup {
        use crate::uninstall::How;
        let group = adw::PreferencesGroup::new();
        let row = adw::ActionRow::builder().use_markup(false).title("Uninstall").build();
        let parts = crate::uninstall::parts(game);
        match parts.as_slice() {
            [(_, How::Not(why))] => row.set_subtitle(why),
            [(_, how)] => {
                row.set_subtitle(match how {
                    How::Steam(_) => "Steam uninstalls it (it asks first).",
                    How::Found(_) => "Lobby found it on your drive: deletes its folder, its app-menu entry, and if you like its Windows setup.",
                    How::Flashpoint(_) if crate::sources::flash::of_game(&game).is_none() => "Deletes the game's file from Flashpoint. Its saves stay, and playing it in Flashpoint brings it back.",
                    How::Flashpoint(_) => "Deletes the game's file from Flashpoint. Its saves stay, and Play downloads it again.",
                    _ => "Deletes its files, its app-menu entry, and if you like its Windows setup.",
                });
            }
            several => row.set_subtitle(&format!("It's here {}: {}.", times(several.len()), several.iter().map(|(_, h)| copy_line(h)).collect::<Vec<_>>().join("; "))),
        }
        if parts.iter().any(|(_, h)| !matches!(h, How::Not(_))) {
            {
                let button = gtk::Button::builder().label("Uninstall…").valign(gtk::Align::Center).build();
                button.add_css_class("destructive-action");
                self.page_button(&game.id, &button, "Uninstall…");
                row.add_suffix(&button);
                let (u, page, id, steam) = (self.clone(), page.clone(), game.id.clone(), matches!(parts.as_slice(), [(_, How::Steam(_))]));
                button.connect_clicked(move |_| {
                    let Some(page) = page.borrow().clone() else { return };
                    if steam {
                        // Steam asks, but knows nothing of saves that would be lost.
                        let Some(game) = u.game(&id) else { return };
                        let (u, id) = (u.clone(), id.clone());
                        glib::spawn_future_local(async move {
                            match gio::spawn_blocking(move || crate::backups::before_uninstalling(&game)).await.ok().flatten() {
                                Some((true, _)) => u.ask_uninstall(&id, &page),
                                _ => {
                                    page.close();
                                    u.uninstall(&id, false);
                                }
                            }
                        });
                    } else {
                        u.ask_uninstall(&id, &page);
                    }
                });
            }
        }
        group.add(&row);
        group
    }

    /// Asks before uninstalling: what goes, and whether its Wine prefix goes too (not when
    /// another game runs in it).
    fn ask_uninstall(self: &Rc<Self>, id: &str, page: &adw::Dialog) {
        let Some(game) = self.game(id) else { return };
        let folder = game.folder().or_else(|| game.program().and_then(Path::parent)).map(|f| f.display().to_string()).unwrap_or_default();
        let parts = crate::uninstall::parts(&game);
        let body = if parts.len() > 1 {
            format!("It's here {}: {}.", times(parts.len()), parts.iter().map(|(_, h)| copy_line(h)).collect::<Vec<_>>().join("; "))
        } else if matches!(parts.as_slice(), [(_, crate::uninstall::How::Flashpoint(_))]) {
            let back = if crate::sources::flash::of_game(&game).is_some() { "Play downloads it again" } else { "playing it in Flashpoint brings it back" };
            format!("Its file is deleted from Flashpoint. Its saves stay, and {back}.")
        } else {
            format!("Its files in {folder} are deleted.")
        };
        let alert = adw::AlertDialog::new(Some(&format!("Uninstall {}?", game.name)), Some(&body));
        alert.add_responses(&[("cancel", "Cancel"), ("uninstall", "Uninstall")]);
        alert.set_response_appearance("uninstall", adw::ResponseAppearance::Destructive);
        alert.set_default_response(Some("cancel"));
        // What happens to its saves, added once looked up.
        let (a, g, body) = (alert.clone(), game.clone(), body.clone());
        glib::spawn_future_local(async move {
            if let Some((_, note)) = gio::spawn_blocking(move || crate::backups::before_uninstalling(&g)).await.ok().flatten() {
                a.set_body(&format!("{body}\n\n{note}"));
            }
        });
        let check = gtk::CheckButton::builder().label("Also delete its Windows setup").build();
        if let Some(prefix) = crate::log::timed("question: its prefix", || crate::uninstall::prefix(&game)) {
            let shared = crate::log::timed("question: other games in its prefix", || crate::uninstall::prefix_shared_with(&prefix, &game, &self.lib.borrow().games));
            let cloud = crate::log::timed("question: cloud saves?", || crate::stores::installed_in(&game).filter(|(s, i)| crate::stores::saves::supported(*s, i)).map(|(s, _)| s.name()));
            let note = if !shared.is_empty() {
                check.set_sensitive(false);
                let names = if shared.len() > 3 { format!("{} other games ({}, …)", shared.len(), shared[..3].join(", ")) } else { shared.join(", ") };
                format!("Its Windows setup stays: {names} run in it too.")
            } else {
                check.set_active(true);
                match cloud {
                    Some(store) => format!("{}: its settings and saves on this computer. Its saves go to {store}'s cloud first.", prefix.display()),
                    None => format!("{}: its settings on this computer, which go with it.", prefix.display()),
                }
            };
            let label = gtk::Label::builder().label(&note).wrap(true).xalign(0.0).build();
            label.add_css_class("dim-label");
            let extra = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
            extra.append(&check);
            extra.append(&label);
            alert.set_extra_child(Some(&extra));
        }
        let (u, page, id) = (self.clone(), page.clone(), id.to_string());
        alert.connect_response(Some("uninstall"), move |_, _| {
            page.close();
            u.uninstall(&id, check.is_active());
        });
        alert.present(Some(&self.window));
    }

    fn uninstall(self: &Rc<Self>, id: &str, with_prefix: bool) {
        let Some(game) = self.game(id) else { return };
        if self.is_installing(&game.id) {
            return;
        }
        let all = self.lib.borrow().games.clone();
        let steam = crate::uninstall::parts(&game).iter().any(|(_, h)| matches!(h, crate::uninstall::How::Steam(_)));
        let u = self.clone();
        glib::spawn_future_local(async move {
            let g = game.clone();
            let result = u.with_progress(&game.id, UNINSTALLING, move |_| {
                slow_for_checking("uninstall");
                crate::uninstall::uninstall(&g, &all, with_prefix)
            }).await.unwrap_or_else(|| Err("it stopped with an error".into()));
            // Not while Steam asks about its copy.
            if result.is_ok() && !steam {
                u.went(std::slice::from_ref(&game.id));
            } else {
                u.fill();
                u.show_page_state();
            }
            match result {
                Ok(done) if done.iter().all(|l| l.starts_with('✓') || l.starts_with("Steam")) => {
                    let (steam, deleted) = (done.iter().any(|l| l.starts_with("Steam")), done.iter().any(|l| l.starts_with("✓ Deleted") || l.starts_with("✓ Removed")));
                    u.toast(&format!("{}: {}", game.name, match (steam, deleted) {
                        (true, true) => "its copy on the drive is deleted; Steam asks you to confirm for its own.",
                        (true, false) => "Steam asks you to confirm.",
                        _ => "uninstalled.",
                    }))
                }
                Ok(done) => u.alert(&format!("{} is uninstalled", game.name), &done.join("\n")),
                Err(e) => u.alert(&format!("{} couldn't be uninstalled", game.name), &e),
            }
            u.rescan();
        });
    }

    /// A game's DLC on its page, for games lobby installed from a store: what the account owns,
    /// installed or with an Install button. Looked up when the page opens (GOG asks the store);
    /// hidden when there's none.
    /// Also says, in `info`, whether lobby syncs the game's cloud saves.
    /// The game's saves found in a Windows user folder on the drives, and bringing them over.
    /// Where the game keeps its saves here, each with Open (looked up off the main thread: the
    /// manifest's index is a few MB).
    fn fill_save_folders(self: &Rc<Self>, game: &Game, group: &adw::PreferencesGroup) {
        let (u, group, g) = (self.clone(), group.clone(), game.clone());
        let (g_id, g_game) = (game.id.clone(), game.clone());
        glib::spawn_future_local(async move {
            let (found, offer) = gio::spawn_blocking(move || (crate::save_folders::find(&g), crate::backups::offer(&g))).await.unwrap_or_default();
            if let Some(offer) = offer {
                u.saves_offer_row(&g_game, offer, &group);
            }
            for f in found {
                let title = match f.what {
                    _ if f.registry.is_some() => "Saves in its Windows registry".to_string(),
                    "Saves" => "Save folder".to_string(),
                    cloud => format!("Save folder ({cloud})"),
                };
                let place = match &f.registry {
                    Some(key) => format!("{key}, kept in {}", f.path.display()),
                    None => f.path.display().to_string(),
                };
                let row = adw::ActionRow::builder().title(title).subtitle(place).subtitle_selectable(true).use_markup(false).build();
                row.add_css_class("property");
                let open = gtk::Button::builder().label("Open").valign(gtk::Align::Center).build();
                open.set_visible(f.registry.is_none());
                let (w, path) = (u.window.clone(), f.path.clone());
                open.connect_clicked(move |_| {
                    gtk::FileLauncher::new(Some(&gio::File::for_path(&path))).launch(Some(&w), gio::Cancellable::NONE, |_| {});
                });
                row.add_suffix(&open);
                group.add(&row);
                group.set_visible(true);
            }
            if group.is_visible() || !crate::backups::list(&g_id).is_empty() {
                u.backups_row(&g_game, &group);
                group.set_visible(true);
            }
        });
    }

    /// Save backups on a game's page: how many and the newest, Back up now, and Restore with
    /// the list (the saves there now are backed up first).
    fn backups_row(self: &Rc<Self>, game: &Game, group: &adw::PreferencesGroup) {
        let row = adw::ActionRow::builder().title("Backups").use_markup(false).build();
        row.add_css_class("property");
        let restore = gtk::MenuButton::builder().label("Restore").valign(gtk::Align::Center).build();
        let now = gtk::Button::builder().label("Back up now").valign(gtk::Align::Center).build();
        row.add_suffix(&now);
        row.add_suffix(&restore);
        group.add(&row);
        // The row's text and the Restore list, from what's saved.
        let refresh: Rc<dyn Fn()> = {
            let (u, row, restore, game) = (self.clone(), row.clone(), restore.clone(), game.clone());
            Rc::new(move || {
                let list = crate::backups::list(&game.id);
                row.set_subtitle(&match list.first() {
                    None => "None yet. Lobby backs the saves up each time you finish playing, when it finds them changed, and before uninstalling.".to_string(),
                    Some(b) => format!("{} kept, the newest from {}. Lobby backs the saves up each time you finish playing, when it finds them changed, and before uninstalling.", list.len(), crate::backups::time_text(b.when)),
                });
                restore.set_sensitive(!list.is_empty());
                let rows = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
                rows.add_css_class("boxed-list");
                let popover = gtk::Popover::builder().child(&gtk::ScrolledWindow::builder().child(&rows).propagate_natural_height(true).max_content_height(400).hscrollbar_policy(gtk::PolicyType::Never).build()).build();
                for b in list {
                    let item = adw::ActionRow::builder().title(crate::backups::time_text(b.when)).subtitle(format!("{} file{}, {} · {}", b.files, if b.files == 1 { "" } else { "s" }, crate::windows_saves::size_text(b.bytes), b.why)).activatable(true).use_markup(false).build();
                    let (u, game, popover) = (u.clone(), game.clone(), popover.clone());
                    item.connect_activated(move |_| {
                        popover.popdown();
                        u.confirm_restore(&game, b.clone(), || ());
                    });
                    rows.append(&item);
                }
                restore.set_popover(Some(&popover));
            })
        };
        refresh();
        let (u, game, again) = (self.clone(), game.clone(), refresh.clone());
        now.connect_clicked(move |button| {
            button.set_sensitive(false);
            let (u, g, again, button) = (u.clone(), game.clone(), again.clone(), button.clone());
            glib::spawn_future_local(async move {
                let name = g.name.clone();
                let taken = gio::spawn_blocking(move || crate::backups::take(&g, "backed up by hand")).await.unwrap_or_else(|_| Err("it stopped with an error".into()));
                match taken {
                    Ok(Some(b)) => u.toast(&format!("Backed up {} files of {name}'s saves.", b.files)),
                    Ok(None) => u.toast("Nothing changed since the newest backup."),
                    Err(e) => u.alert(&format!("{name}'s saves weren't backed up"), &e),
                }
                button.set_sensitive(true);
                again();
            });
        });
    }

    fn confirm_restore(self: &Rc<Self>, game: &Game, backup: crate::backups::Backup, done: impl Fn() + 'static) {
        let dialog = adw::AlertDialog::new(
            Some(&format!("Put back the saves from {}?", crate::backups::time_text(backup.when))),
            Some(&format!("{} file{} go{} where {} looks for them now, replacing the copies there. The saves there now are backed up first, so this can be undone the same way.", backup.files, if backup.files == 1 { "" } else { "s" }, if backup.files == 1 { "es" } else { "" }, game.name)),
        );
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("restore", "Put back");
        dialog.set_response_appearance("restore", adw::ResponseAppearance::Suggested);
        dialog.set_close_response("cancel");
        let (u, game, done) = (self.clone(), game.clone(), Rc::new(done));
        dialog.connect_response(None, move |_, response| {
            if response != "restore" {
                return;
            }
            // As it is now: moved, or its Windows setup made, since.
            let (u, g, b, done) = (u.clone(), u.game(&game.id).unwrap_or_else(|| game.clone()), backup.clone(), done.clone());
            glib::spawn_future_local(async move {
                let name = g.name.clone();
                match gio::spawn_blocking(move || crate::backups::restore(&g, &b)).await.unwrap_or_else(|_| Err("It stopped with an error.".into())) {
                    Ok(n) => {
                        done();
                        u.toast(&format!("Put back {n} file{} of {name}'s saves.", if n == 1 { "" } else { "s" }));
                    }
                    Err(e) => u.alert(&format!("{name}'s saves weren't put back"), &e),
                }
            });
        });
        dialog.present(Some(&self.window));
    }

    fn fill_windows_saves(self: &Rc<Self>, game: &Game, group: &adw::PreferencesGroup) {
        use crate::windows_saves::{size_text, Saves};
        let (u, group, g) = (self.clone(), group.clone(), game.clone());
        glib::spawn_future_local(async move {
            let id = g.id.clone();
            let saves = gio::spawn_blocking(move || crate::windows_saves::find(&g)).await.unwrap_or(Saves::None);
            let what = |f: &crate::windows_saves::Found| {
                let user = std::env::var("USER").unwrap_or_default();
                let place = f.windows.display().to_string();
                let place = ["/run/media/", "/media/"].iter().find_map(|m| place.strip_prefix(&format!("{m}{user}/"))).map_or(place.clone(), String::from);
                let changed = f.newest.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| format!(", last changed {}", when(d.as_secs()))).unwrap_or_default();
                format!("{} file{} ({}) in {place}{changed}.", f.files, if f.files == 1 { "" } else { "s" }, size_text(f.bytes))
            };
            let row = adw::ActionRow::builder().title("Found in a Windows user folder").use_markup(false).build();
            row.add_css_class("property");
            match saves {
                Saves::None => return,
                Saves::Cloud(cloud, f) => row.set_subtitle(&format!("{} {cloud} keeps them, so they come back by themselves.", what(&f))),
                Saves::NoPrefix(f) => row.set_subtitle(&format!("{} Play it once first (that makes its Windows setup); then Lobby can bring them over.", what(&f))),
                Saves::Found { found, .. } if found.copies.is_empty() => row.set_subtitle(&format!("{} They're all here already.", what(&found))),
                Saves::Found { found, .. } => {
                    let newer = found.copies.iter().filter(|c| c.replaces).count();
                    let missing = found.copies.len() - newer;
                    let mut parts = Vec::new();
                    if missing > 0 {
                        parts.push(format!("{missing} aren't here yet"));
                    }
                    if newer > 0 {
                        parts.push(format!("{newer} are newer than the copies here (those are kept)"));
                    }
                    row.set_subtitle(&format!("{} {}.", what(&found), capitalize(&parts.join("; "))));
                    let button = gtk::Button::builder().label("Bring over").valign(gtk::Align::Center).tooltip_text("Copy them into this game's Windows setup").build();
                    button.add_css_class("suggested-action");
                    let (u, row2) = (u.clone(), row.clone());
                    let found = std::sync::Arc::new(found);
                    button.connect_clicked(move |b| {
                        let found = found.clone();
                        b.set_sensitive(false);
                        let (u, row, b, id) = (u.clone(), row2.clone(), b.clone(), id.clone());
                        glib::spawn_future_local(async move {
                            match gio::spawn_blocking(move || crate::windows_saves::bring_over(&id, &found)).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                                Ok((copied, replaced)) => {
                                    row.remove(&b);
                                    let kept = if replaced > 0 { format!(", {replaced} replacing older ones (kept in Lobby's save-backups folder)") } else { String::new() };
                                    row.set_subtitle(&format!("Brought over {copied} file{}{kept}.", if copied == 1 { "" } else { "s" }));
                                }
                                Err(e) => {
                                    b.set_sensitive(true);
                                    u.alert("The saves couldn't all be brought over", &e);
                                }
                            }
                        });
                    });
                    row.add_suffix(&button);
                }
            }
            group.add(&row);
            group.set_visible(true);
        });
    }

    fn fill_dlc(self: &Rc<Self>, game: &Game, group: &adw::PreferencesGroup, info: &adw::PreferencesGroup, dialog: &adw::Dialog) {
        let Some((store, sid)) = crate::stores::installed_in(game) else {
            group.set_visible(false);
            return;
        };
        let looking = adw::ActionRow::builder().title("Looking for DLC you own…").build();
        looking.add_suffix(&gtk::Spinner::builder().spinning(true).build());
        group.add(&looking);
        let (u, group, info, dialog, id) = (self.clone(), group.clone(), info.clone(), dialog.clone(), game.id.clone());
        glib::spawn_future_local(async move {
            let (found, cloud) = gio::spawn_blocking(move || (store.dlc(&sid), crate::stores::saves::supported(store, &sid))).await.unwrap_or_else(|_| (Err("it stopped with an error".into()), false));
            if cloud {
                let row = adw::ActionRow::builder().title("Cloud saves").subtitle(format!("Lobby brings them down from {} before you play and puts them back after you quit (when you play it from Lobby).", store.name())).build();
                row.add_css_class("property");
                info.add(&row);
            }
            group.remove(&looking);
            match found {
                Ok(list) if list.is_empty() => group.set_visible(false),
                Ok(list) => {
                    let mut page_dlc = Vec::new();
                    for d in list {
                        let row = adw::ActionRow::builder().use_markup(false).title(&d.title).build();
                        if d.installed {
                            let label = gtk::Label::new(Some("Installed"));
                            label.add_css_class("dim-label");
                            row.add_suffix(&label);
                        } else {
                            let button = gtk::Button::builder().label("Install").valign(gtk::Align::Center).build();
                            let (u, dialog, id) = (u.clone(), dialog.clone(), id.clone());
                            button.connect_clicked(move |_| {
                                dialog.close();
                                u.install_dlc(&id, d.clone());
                            });
                            page_dlc.push(button.clone());
                            row.add_suffix(&button);
                        }
                        group.add(&row);
                    }
                    for button in &page_dlc {
                        u.page_button(&id, button, "Install");
                    }
                    u.show_page_state();
                }
                Err(e) => group.add(&adw::ActionRow::builder().use_markup(false).title("Couldn't look for DLC").subtitle(e.as_str()).build()),
            }
        });
    }

    /// Runs a long job for a game off the main thread (an install, an update, DLC), its card
    /// showing how far it is meanwhile. None: the job stopped with an error.
    /// `what` is said while the job doesn't say how far it is ("Installing…").
    async fn with_progress<T: Send + 'static>(self: &Rc<Self>, id: &str, what: &'static str, task: impl FnOnce(&dyn Fn(f64)) -> T + Send + 'static) -> Option<T> {
        let progress = Arc::new(Mutex::new(-1.0));
        self.installing.borrow_mut().push((id.to_string(), progress.clone(), what));
        self.fill();
        self.show_page_state();
        let u = self.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(300), move || {
            u.show_progress();
            if u.installing.borrow().is_empty() { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
        });
        let result = gio::spawn_blocking(move || task(&|p| *progress.lock().unwrap() = p)).await.ok();
        self.installing.borrow_mut().retain(|(i, ..)| i != id);
        // Its card without the bar now, not after the next scan (which can take minutes). An
        // uninstall says itself what's left (`went`): Play came back for a moment first.
        if what != UNINSTALLING {
            self.fill();
            self.show_page_state();
        }
        result
    }

    /// Downloads the store's newer version of a game lobby installed.
    fn update(self: &Rc<Self>, id: &str) {
        let Some(game) = self.game(id) else { return };
        let Some((store, sid)) = crate::stores::installed_in(&game) else { return };
        if self.is_installing(&game.id) {
            return;
        }
        self.toast(&format!("Updating {}…", game.name));
        let u = self.clone();
        glib::spawn_future_local(async move {
            match u.with_progress(&game.id, "Updating…", move |p| store.update(&sid, p)).await.unwrap_or_else(|| Err("it stopped with an error".into())) {
                Ok(()) => {
                    // Not offered again until the scan has read the store's list.
                    let _ = u.change_lib(|lib| {
                        if let Some(g) = lib.get_mut(&game.id) {
                            g.entries.iter_mut().for_each(|e| e.update = None);
                        }
                    });
                    u.fill();
                    u.show_page_state();
                    u.toast(&format!("{} is up to date.", game.name));
                }
                Err(e) => u.alert(&format!("{} couldn't be updated", game.name), &e),
            }
            u.rescan();
        });
    }

    /// Downloads DLC the account owns into a game lobby installed.
    fn install_dlc(self: &Rc<Self>, id: &str, dlc: crate::stores::Dlc) {
        let Some(game) = self.game(id) else { return };
        let Some((store, sid)) = crate::stores::installed_in(&game) else { return };
        if self.is_installing(&game.id) {
            self.toast(&format!("{} is busy downloading: try again when it's done.", game.name));
            return;
        }
        self.toast(&format!("Downloading {}…", dlc.title));
        let u = self.clone();
        glib::spawn_future_local(async move {
            let ids = vec![dlc.id.clone()];
            match u.with_progress(&game.id, "Downloading…", move |p| store.install_dlc(&sid, &ids, p)).await.unwrap_or_else(|| Err("it stopped with an error".into())) {
                Ok(()) => u.toast(&format!("{} is installed.", dlc.title)),
                Err(e) => u.alert(&format!("{} couldn't be installed", dlc.title), &e),
            }
            u.fill();
        });
    }

    /// Each installing game's card: how far it is.
    fn show_progress(&self) {
        let installing = self.installing.borrow();
        for (id, bar) in self.bars.borrow().iter() {
            let Some((_, p, what)) = installing.iter().find(|(i, ..)| i == id) else { continue };
            let p = *p.lock().unwrap();
            if p < 0.0 {
                bar.pulse();
                bar.set_text(Some(what));
            } else {
                bar.set_fraction(p / 100.0);
                // "Moving 37%", "Downloading 37%": the job's own word.
                bar.set_text(Some(&format!("{} {p:.0}%", what.trim_end_matches('…'))));
            }
        }
    }

    /// Folders added to look in (they're looked in from the next scan, which starts now).
    fn add_places(self: &Rc<Self>, folders: &[std::path::PathBuf]) {
        let mut places = crate::places::Places::load();
        for f in folders {
            places.add(f);
        }
        match places.save() {
            Ok(()) => {
                let names: Vec<String> = folders.iter().map(|f| f.display().to_string()).collect();
                self.toast(&format!("Lobby looks in {} now.", names.join(", ")));
                self.rescan();
            }
            Err(e) => self.alert("Couldn't save the folder", &e),
        }
    }

    /// Add a game: the program that starts it (or its installer or archive), picked.
    fn pick_game(self: &Rc<Self>) {
        let chooser = gtk::FileDialog::builder().title("The program that starts the game").modal(true).build();
        let u = self.clone();
        chooser.open(Some(&self.window), gio::Cancellable::NONE, move |r| {
            if let Some(path) = r.ok().and_then(|f| f.path()) {
                u.add_games(&[path]);
            }
        });
    }

    /// Games added by their programs: in the library from the scan that starts now.
    fn add_games(self: &Rc<Self>, programs: &[std::path::PathBuf]) {
        let mut places = crate::places::Places::load();
        for p in programs {
            places.add_program(p);
        }
        match places.save() {
            Ok(()) => {
                let names: Vec<String> = programs.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).collect();
                self.toast(&format!("Adding {}…", names.join(", ")));
                self.rescan();
            }
            Err(e) => self.alert("Couldn't add the game", &e),
        }
    }

    /// App Menu Shortcuts, as a dialog over the window.
    fn windows_shortcuts(&self) {
        let dialog = adw::Dialog::builder().title("App Menu Shortcuts").content_width(600).content_height(720).child(&shortcuts::content()).build();
        dialog.present(Some(&self.window));
    }

    /// Where lobby looks: the folders it looks in by itself, the ones added, the games taken
    /// from the search, and the search of all drives.
    /// "Windows Setups" in the menu: where games' Windows setups are kept (`crate::setups`).
    fn windows_setups(self: &Rc<Self>) {
        use crate::places::Setups;
        let page = adw::PreferencesPage::new();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&page));
        let dialog = adw::Dialog::builder().title("Windows setups").content_width(640).content_height(560).child(&view).build();
        let group = adw::PreferencesGroup::builder()
            .title("Where games keep their Windows setup")
            .description("A Windows game runs in a Windows setup: a folder with its own copy of Windows' files, where the game also keeps its settings and saves.")
            .build();
        let pick = crate::places::Places::load().windows_setups;
        let status = adw::ActionRow::builder().build();
        let say = {
            let (u, status) = (self.clone(), status.clone());
            move |pick: Setups| {
                let n = crate::setups::moves(&u.lib.borrow().games, pick).len();
                status.set_title(&match n {
                    0 => "Every setup is where this says.".to_string(),
                    1 => "1 setup moves there now.".to_string(),
                    n => format!("{n} setups move there now."),
                });
                status.set_subtitle(if n == 0 { "" } else { "One whose game is running waits until it's closed. A link stays at the old place, so shortcuts keep working." });
            }
        };
        let mut first: Option<gtk::CheckButton> = None;
        for (which, title, subtitle) in [
            (Setups::Central, "In one folder in your home", "In ~/.local/share/gamefix/prefixes. Game folders stay as they are; settings and saves stay on this drive whatever happens to a game's folder."),
            (Setups::Beside, "Beside each game", "As \u{201c}<game> (Windows setup)\u{201d} next to the game's folder. Settings and saves are on the game's drive, and go with it when Lobby moves it or you move both folders."),
        ] {
            let check = gtk::CheckButton::builder().valign(gtk::Align::Center).active(pick == which).build();
            match &first {
                Some(f) => check.set_group(Some(f)),
                None => first = Some(check.clone()),
            }
            let row = adw::ActionRow::builder().title(title).subtitle(subtitle).use_markup(false).activatable_widget(&check).build();
            row.add_prefix(&check);
            group.add(&row);
            let (u, say) = (self.clone(), say.clone());
            check.connect_toggled(move |c| {
                if !c.is_active() {
                    return;
                }
                let mut places = crate::places::Places::load();
                if places.windows_setups == which {
                    return;
                }
                places.windows_setups = which;
                match places.save() {
                    Ok(()) => {
                        say(which);
                        u.rescan();
                    }
                    Err(e) => u.toast(&format!("Couldn't save that: {e}")),
                }
            });
        }
        page.add(&group);
        let now = adw::PreferencesGroup::new();
        say(pick);
        now.add(&status);
        page.add(&now);
        let covers = adw::PreferencesGroup::builder()
            .title("Which games")
            .description("Games you run from a folder of their own. Not games put in by an installer (they're inside their setup, or it's beside them already), Steam's and the stores' games, games on a Windows-format drive, or a one-file game in a folder of downloads.")
            .build();
        page.add(&covers);
        dialog.present(Some(&self.window));
    }

    fn places(self: &Rc<Self>) {
        let page = adw::PreferencesPage::new();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&page));
        let dialog = adw::Dialog::builder().title("Where Lobby looks").content_width(640).content_height(720).child(&view).build();
        let places = crate::places::Places::load();
        let home = crate::sources::Home::find();

        let added = adw::PreferencesGroup::builder().title("Folders you added").description("Each folder in them is looked at as a game or a folder of games. You can also drop a folder on Lobby's window.").build();
        let add = gtk::Button::builder().label("Add a folder…").valign(gtk::Align::Center).build();
        add.add_css_class("suggested-action");
        added.set_header_suffix(Some(&add));
        let remove_row = |group: &adw::PreferencesGroup, path: &std::path::Path, which: fn(&mut crate::places::Places) -> &mut Vec<std::path::PathBuf>| {
            let row = adw::ActionRow::builder().use_markup(false).title(path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())).subtitle(path.display().to_string()).build();
            let remove = gtk::Button::builder().icon_name("list-remove-symbolic").tooltip_text("Stop looking here").valign(gtk::Align::Center).build();
            remove.add_css_class("flat");
            row.add_suffix(&remove);
            group.add(&row);
            let (u, path, row, group) = (self.clone(), path.to_path_buf(), row.clone(), group.clone());
            remove.connect_clicked(move |_| {
                let mut places = crate::places::Places::load();
                which(&mut places).retain(|p| p != &path);
                if places.save().is_ok() {
                    group.remove(&row);
                    u.rescan();
                }
            });
        };
        for f in &places.added {
            remove_row(&added, f, |p| &mut p.added);
        }
        page.add(&added);
        let (u, d) = (self.clone(), dialog.clone());
        add.connect_clicked(move |_| {
            let chooser = gtk::FileDialog::builder().title("A folder to look for games in").build();
            let (window, u, d) = (u.window.clone(), u.clone(), d.clone());
            chooser.select_folder(Some(&window), gio::Cancellable::NONE, move |r| {
                if let Some(path) = r.ok().and_then(|f| f.path()) {
                    d.close();
                    u.add_places(&[path]);
                }
            });
        });

        let programs = adw::PreferencesGroup::builder().title("Games you added").description("Each by the program that starts it: the + button, or a game's file dropped on Lobby's window.").build();
        let add_game = gtk::Button::builder().label("Add a game…").valign(gtk::Align::Center).build();
        programs.set_header_suffix(Some(&add_game));
        for p in &places.programs {
            remove_row(&programs, p, |p| &mut p.programs);
        }
        page.add(&programs);
        let (u, d) = (self.clone(), dialog.clone());
        add_game.connect_clicked(move |_| {
            d.close();
            u.pick_game();
        });

        if !places.games.is_empty() {
            let games = adw::PreferencesGroup::builder().title("Games taken from the search").build();
            for g in &places.games {
                remove_row(&games, g, |p| &mut p.games);
            }
            page.add(&games);
        }

        let search = adw::PreferencesGroup::builder()
            .title("Search all drives")
            .description("Looks through every drive for games outside these folders (a while on big drives) and shows what it finds, for you to pick.")
            .build();
        let start = gtk::Button::builder().label("Search…").valign(gtk::Align::Center).build();
        search.set_header_suffix(Some(&start));
        page.add(&search);
        let (u, d) = (self.clone(), dialog.clone());
        start.connect_clicked(move |_| {
            d.close();
            u.search_drives();
        });

        let auto = adw::PreferencesGroup::builder().title("Looked in by itself").description("Games folders, Downloads, and folders on each drive named like them (\"Downloads-old\", \"Old Games\"); in those on other drives, only what shows a game engine counts.").build();
        if let Some(home) = &home {
            let mine = &places.added;
            for r in crate::sources::folders::roots(home).into_iter().filter(|r| !mine.iter().any(|m| crate::library::norm(m) == *r)) {
                auto.add(&adw::ActionRow::builder().use_markup(false).title(r.file_name().map_or_else(|| r.display().to_string(), |n| n.to_string_lossy().into_owned())).subtitle(r.display().to_string()).build());
            }
        }
        page.add(&auto);
        dialog.present(Some(&self.window));
    }

    /// Copies a game from a Steam library Steam doesn't use into one it does, after asking
    /// (its size, where to), then offers to restart Steam so it shows there.
    /// `play`: asked from Play, which starts it once it's there.
    fn move_into_steam(self: &Rc<Self>, id: &str, folder: std::path::PathBuf, appid: u32, play: bool) {
        let Some(game) = self.game(id) else { return };
        let u = self.clone();
        glib::spawn_future_local(async move {
            let f = folder.clone();
            let plan = gio::spawn_blocking(move || {
                let home = crate::sources::Home::find().ok_or("no home folder")?;
                let size = crate::steam_move::size_text(&f);
                let target = crate::steam_move::target(&home, 0)?;
                Ok::<_, String>((size, target))
            })
            .await
            .unwrap_or_else(|_| Err("it stopped with an error".into()));
            let (size, target) = match plan {
                Ok(p) => p,
                Err(e) => return u.alert(&format!("{} can't be moved into Steam", game.name), &e),
            };
            let from = crate::drives::drive_name(&folder);
            let to = crate::drives::drive_name(&target);
            let why = if play { format!("Steam can't start it where it is: in an old Steam folder on {from} that Steam doesn't use. ") } else { String::new() };
            let after = if play { "Steam then restarts and starts it." } else { "Steam restarts afterwards to show it." };
            let alert = adw::AlertDialog::new(Some(&format!("Move {} into Steam?", game.name)), Some(&format!("{why}Lobby moves it ({size}) from {from} into Steam's own library on {to}. {after}")));
            alert.add_responses(&[("cancel", "Cancel"), ("move", if play { "Move and Play" } else { "Move into Steam" })]);
            alert.set_response_appearance("move", adw::ResponseAppearance::Suggested);
            if alert.choose_future(Some(&u.window)).await != "move" {
                return;
            }
            let f = folder.clone();
            let moved = u.with_progress(&game.id, "Moving…", move |p| crate::sources::Home::find().ok_or("no home folder".to_string()).and_then(|h| crate::steam_move::move_into_steam(&h, &f, appid, p))).await.unwrap_or_else(|| Err("it stopped with an error".into()));
            match moved {
                Ok(moved) => {
                    u.toast(&format!("{} is in Steam's library now. {}", game.name, if play { "Steam starts it in a moment…" } else { "Restarting Steam…" }));
                    if let Some(left) = moved.left {
                        u.alert(&format!("{} is in Steam now, but its old copy is still there", game.name), &format!("Lobby couldn't delete all of it: {left}"));
                    }
                    if let Ok(Err(e)) = gio::spawn_blocking(move || crate::steam_move::restart_steam(play.then_some(appid))).await {
                        u.alert("Steam didn't restart", &e);
                    }
                }
                Err(e) => u.alert(&format!("{} couldn't be moved into Steam", game.name), &e),
            }
            u.rescan();
        });
    }

    /// The search of all drives: what it goes through as it goes, then what it found, each
    /// with a box (ticked); the ticked ones are looked at from then on, the others not
    /// suggested again. Steam libraries it found are added to lobby's places by themselves.
    fn search_drives(self: &Rc<Self>) {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let status = adw::StatusPage::builder().title("Searching your drives…").description("Looked through 0 folders").build();
        status.set_child(Some(&gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).build()));
        let stack = gtk::Stack::new();
        stack.add_named(&status, Some("searching"));
        let list = adw::PreferencesGroup::new();
        let page = adw::PreferencesPage::new();
        page.add(&list);
        stack.add_named(&page, Some("found"));
        let header = adw::HeaderBar::new();
        let stop_button = gtk::Button::builder().label("Stop").build();
        let add_button = gtk::Button::builder().label("Add the ticked games").visible(false).build();
        add_button.add_css_class("suggested-action");
        header.pack_start(&stop_button);
        header.pack_end(&add_button);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&stack));
        let dialog = adw::Dialog::builder().title("Search all drives").content_width(720).content_height(720).child(&view).build();
        dialog.present(Some(&self.window));

        let seen = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        stop_button.connect_clicked(move |b| {
            s.store(true, Ordering::Relaxed);
            b.set_sensitive(false);
        });
        let (sn, st, d) = (seen.clone(), status.clone(), dialog.clone());
        glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
            st.set_description(Some(&format!("Looked through {} folders", sn.load(Ordering::Relaxed))));
            if d.root().is_some() && st.is_mapped() { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
        // Closing the window stops the search.
        let s = stop.clone();
        dialog.connect_closed(move |_| s.store(true, Ordering::Relaxed));

        let places = crate::places::Places::load();
        let mut skip: Vec<std::path::PathBuf> = places.games.iter().chain(&places.dismissed).cloned().collect();
        let lib = self.lib.borrow();
        skip.extend(lib.games.iter().flat_map(|g| g.entries.iter().filter_map(|e| e.folder.clone())));
        drop(lib);
        let u = self.clone();
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(move || {
                let Some(home) = crate::sources::Home::find() else { return None };
                let mut skip = skip;
                skip.extend(crate::sources::folders::roots(&home));
                let starts = crate::search::starts(&home);
                Some(crate::log::timed("search of all drives", || crate::search::search(&starts, &skip, &seen, &stop)))
            })
            .await
            .ok()
            .flatten();
            let Some(found) = found else { return };
            stop_button.set_visible(false);
            // Steam libraries: noted, their games show under Steam.
            let mut places = crate::places::Places::load();
            let known_libs = crate::sources::Home::find().map(|h| crate::sources::steam::known_libraries(&h)).unwrap_or_default();
            let new_libs: Vec<std::path::PathBuf> = found.libraries.into_iter().filter(|l| !known_libs.contains(&std::fs::canonicalize(l).unwrap_or(l.clone())) && !places.libraries.contains(l)).collect();
            if !new_libs.is_empty() {
                places.libraries.extend(new_libs.iter().cloned());
                let _ = places.save();
            }
            list.set_title(&format!("Found {} games outside the folders Lobby looks in", found.games.len()));
            if !new_libs.is_empty() {
                list.set_description(Some(&format!("Also {} Steam {} Steam doesn't use ({}): {} games show under Steam, where they can be moved into Steam.", new_libs.len(), if new_libs.len() == 1 { "library" } else { "libraries" }, glib::markup_escape_text(&new_libs.iter().map(|l| l.display().to_string()).collect::<Vec<_>>().join(", ")), if new_libs.len() == 1 { "its" } else { "their" })));
            }
            let mut checks = Vec::new();
            for f in &found.games {
                let name = f.folder.file_name().map_or_else(|| f.folder.display().to_string(), |n| n.to_string_lossy().into_owned());
                let row = adw::ActionRow::builder().use_markup(false).title(&name).subtitle(format!("{} · {}", f.why, f.folder.display())).build();
                let check = gtk::CheckButton::builder().active(true).valign(gtk::Align::Center).build();
                row.add_prefix(&check);
                row.set_activatable_widget(Some(&check));
                list.add(&row);
                checks.push((f.folder.clone(), check));
            }
            add_button.set_visible(!checks.is_empty());
            stack.set_visible_child_name("found");
            let (u2, d) = (u.clone(), dialog.clone());
            add_button.connect_clicked(move |_| {
                let u = &u2;
                let mut places = crate::places::Places::load();
                for (folder, check) in &checks {
                    if check.is_active() { places.games.push(folder.clone()) } else { places.dismissed.push(folder.clone()) }
                }
                match places.save() {
                    Ok(()) => {
                        d.close();
                        u.toast("Added: Lobby looks at them now.");
                        u.rescan();
                    }
                    Err(e) => u.alert("Couldn't save them", &e),
                }
            });
            if !new_libs.is_empty() {
                u.rescan();
            }
        });
    }

    /// What's free to keep now and next, each with whether the account has it and a way to
    /// claim it: Epic's in lobby's window (the user places the order), the rest in the browser.
    fn free_games(self: &Rc<Self>) {
        // Free now and not yours yet, free now and already in your library, free soon, and
        // dismissed. Each group shows only with games in it.
        let group = |title: &str| {
            let flow = gtk::FlowBox::builder().valign(gtk::Align::Start).homogeneous(true).min_children_per_line(2).max_children_per_line(6).column_spacing(12).row_spacing(18).selection_mode(gtk::SelectionMode::None).build();
            let heading = gtk::Label::builder().label(title).xalign(0.0).build();
            heading.add_css_class("title-4");
            let section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).visible(false).build();
            section.append(&heading);
            section.append(&flow);
            (section, flow)
        };
        let (claimable, flow) = group("Free now");
        let (yours, yours_flow) = group("Free now, already in your library");
        let (coming, coming_flow) = group("Coming next");
        let (dismissed, dismissed_flow) = group("Dismissed");
        let nothing = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).build();
        nothing.add_css_class("dim-label");
        let status = adw::StatusPage::builder().title("Looking for free games…").build();
        status.set_child(Some(&gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).build()));
        let stack = gtk::Stack::new();
        stack.add_named(&status, Some("looking"));
        let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).margin_top(12).margin_bottom(24).margin_start(24).margin_end(24).build();
        let daily = adw::SwitchRow::builder().title("Look for new ones every day").subtitle("A notification when something new is free, even with Lobby closed; its Claim button opens the checkout.").active(crate::free::daily_on()).build();
        let settings = adw::PreferencesGroup::new();
        settings.add(&daily);
        page.append(&settings);
        page.append(&nothing);
        page.append(&claimable);
        page.append(&yours);
        page.append(&coming);
        page.append(&dismissed);
        let u = self.clone();
        daily.connect_active_notify(move |row| {
            let on = row.is_active();
            let u = u.clone();
            glib::spawn_future_local(async move {
                if let Ok(Err(e)) = gio::spawn_blocking(move || crate::free::set_daily(on)).await {
                    u.alert("Couldn't change the daily look", &e);
                }
            });
        });
        stack.add_named(&gtk::ScrolledWindow::builder().child(&page).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build(), Some("list"));
        let header = adw::HeaderBar::new();
        let claim_all = gtk::Button::builder().label("Claim all").visible(false).build();
        claim_all.add_css_class("suggested-action");
        header.pack_start(&claim_all);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&stack));
        let dialog = adw::Dialog::builder().title("Free games").content_width(860).content_height(700).child(&view).build();
        dialog.present(Some(&self.window));

        let u = self.clone();
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(|| crate::free::list().map(|games| (games, crate::stores::epic::owned_items()))).await.unwrap_or_else(|_| Err("it stopped with an error".into()));
            let (games, items) = match found {
                Ok(f) => f,
                Err(e) => {
                    status.set_title("Couldn't look for free games");
                    status.set_description(Some(&glib::markup_escape_text(&e)));
                    status.set_child(None::<&gtk::Widget>);
                    return;
                }
            };
            let signed_in = crate::stores::Store::Epic.account().is_some();
            let games: Vec<_> = games.into_iter().map(|g| (crate::free::owned(&g, &items), g)).collect();
            let claimable_now = Rc::new(RefCell::new(Vec::new()));
            let (c, v, d) = (claimable_now.clone(), u.clone(), dialog.clone());
            claim_all.connect_clicked(move |_| {
                d.close();
                v.claim(c.borrow().clone());
            });
            // Puts every game in its group; again when one is dismissed or brought back.
            let fill: Rc<RefCell<Option<Box<dyn Fn()>>>> = Rc::default();
            let (f, d) = (Rc::downgrade(&fill), dialog.clone());
            let groups = [(claimable, flow), (yours, yours_flow), (coming, coming_flow), (dismissed, dismissed_flow)];
            fill.replace(Some(Box::new(move || {
                for (section, flow) in &groups {
                    section.set_visible(false);
                    flow.remove_all();
                }
                let mut claim = claimable_now.borrow_mut();
                claim.clear();
                for (owned, g) in &games {
                    let dismissed = crate::free::dismissed(g);
                    let (section, into) = &groups[match (g.from.is_some(), owned, dismissed) {
                        (true, ..) => 2,
                        (false, true, _) => 1,
                        (false, false, true) => 3,
                        (false, false, false) => 0,
                    }];
                    if !owned && !dismissed && g.from.is_none() && signed_in && g.store == crate::stores::Store::Epic.name() {
                        claim.push(g.clone());
                    }
                    section.set_visible(true);
                    let f = f.clone();
                    let again = move || {
                        if let Some(f) = f.upgrade() {
                            // Not from inside the button being pressed, which goes with its card.
                            glib::idle_add_local_once(move || f.borrow().iter().for_each(|fill| fill()));
                        }
                    };
                    into.append(&u.free_card(g, *owned, dismissed, signed_in, &d, again));
                }
                let [(claimable, _), (yours, _), _, (dismissed, _)] = &groups;
                nothing.set_visible(!claimable.is_visible() && (yours.is_visible() || dismissed.is_visible()));
                nothing.set_label(if dismissed.is_visible() { "Nothing left to claim right now: every game free today is in your library or dismissed." } else { "Nothing new to claim right now: every game free today is already in your library." });
                claim_all.set_label(&format!("Claim all on Epic ({})", claim.len()));
                claim_all.set_visible(!claim.is_empty());
            })));
            fill.borrow().iter().for_each(|fill| fill());
            // Kept as long as the dialog is.
            dialog.connect_closed(move |_| drop(fill.take()));
            stack.set_visible_child_name("list");
        });
    }

    /// Claims every Epic game there is to claim (the notification's Claim);
    /// with none, the free games are shown.
    fn claim_unclaimed(self: &Rc<Self>) {
        self.window.present();
        let u = self.clone();
        glib::spawn_future_local(async move {
            let all = gio::spawn_blocking(|| {
                let epic = crate::stores::epic::owned_items();
                crate::free::list().unwrap_or_default().into_iter().filter(|g| crate::free::to_claim(g, &epic)).collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            // GOG's giveaway has a page of its own: when there's nothing on Epic to claim.
            let gog = all.iter().find(|g| matches!(g.claim, crate::free::Claim::GogGiveaway(_))).cloned().filter(|_| crate::stores::Store::Gog.account().is_some());
            let games: Vec<_> = all.into_iter().filter(|g| g.store == crate::stores::Store::Epic.name()).collect();
            if let (Some(g), true) = (gog, games.is_empty() || crate::stores::Store::Epic.account().is_none()) {
                return u.claim_gog(g);
            }
            if games.is_empty() || crate::stores::Store::Epic.account().is_none() {
                u.free_games();
            } else {
                u.claim(games);
            }
        });
    }

    /// How many games are free to keep now that the account doesn't have (on the header's
    /// button), and a desktop notification for new ones (`lobby free --notify`, whose Claim
    /// button opens the checkout).
    fn check_free(self: &Rc<Self>) {
        let u = self.clone();
        glib::spawn_future_local(async move {
            // A checking run (LOBBY_SNAPSHOT) neither notifies nor marks anything announced.
            let checking = std::env::var_os("LOBBY_SNAPSHOT").is_some();
            let Ok(Ok((count, new))) = gio::spawn_blocking(move || {
                crate::free::list().map(|games| {
                    let epic = crate::stores::epic::owned_items();
                    let count = games.iter().filter(|g| crate::free::to_claim(g, &epic)).count();
                    (count, !checking && crate::free::any_not_announced(&games, &epic))
                })
            })
            .await
            else {
                return;
            };
            u.free_button.set_label(&if count > 0 { format!("Free games ({count})") } else { "Free games".to_string() });
            if new && !checking {
                let _ = std::process::Command::new(crate::me()).args(["free", "--notify"]).stdin(std::process::Stdio::null()).process_group(0).spawn();
            }
        });
    }

    fn free_card(self: &Rc<Self>, g: &crate::free::FreeGame, owned: bool, dismissed: bool, signed_in: bool, dialog: &adw::Dialog, again: impl Fn() + 'static) -> gtk::FlowBoxChild {
        use crate::free::Claim;
        let overlay = gtk::Overlay::builder().width_request(120).height_request(180).overflow(gtk::Overflow::Hidden).halign(gtk::Align::Center).build();
        overlay.add_css_class("cover");
        let back = gtk::Box::new(gtk::Orientation::Vertical, 0);
        back.add_css_class("cover-placeholder");
        back.add_css_class("tint-0");
        overlay.set_child(Some(&back));
        if let Some(cover) = &g.cover {
            add_cover(&overlay, cover, 120, 180);
        }
        let title = gtk::Label::builder().label(&g.title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(1).build();
        title.add_css_class("caption-heading");
        let when = gtk::Label::builder().label(format!("{} · {}", g.store, crate::free::when(g))).xalign(0.0).wrap(true).max_width_chars(1).build();
        when.add_css_class("dim-label");
        when.add_css_class("caption");
        let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).width_request(140).halign(gtk::Align::Center).build();
        body.append(&overlay);
        body.append(&title);
        body.append(&when);
        let epic = matches!(g.claim, Claim::EpicCheckout { .. } | Claim::EpicPage(_));
        let gog = matches!(g.claim, Claim::GogGiveaway(_)) && crate::stores::Store::Gog.account().is_some();
        // Owned or coming games' group says it all: only games to claim get a button.
        // Epic's giveaway can be another store item of a game the account already has (Sker
        // Ritual, Home): its checkout still adds it, but it's the same game, so it isn't offered.
        if !owned && !dismissed && g.from.is_none() {
            let label = if (epic && signed_in) || gog { "Claim" } else if epic { "Sign in to Epic to claim" } else { "Open in browser" };
            let button = gtk::Button::builder().label(label).margin_top(4).sensitive(!epic || signed_in).build();
            button.add_css_class("pill");
            if epic || gog {
                button.add_css_class("suggested-action");
            }
            body.append(&button);
            let (u, d, game) = (self.clone(), dialog.clone(), g.clone());
            button.connect_clicked(move |_| match &game.claim {
                Claim::Browser(url) => gtk::UriLauncher::new(url).launch(Some(&u.window), gio::Cancellable::NONE, |_| {}),
                Claim::GogGiveaway(_) if gog => {
                    d.close();
                    u.claim_gog(game.clone());
                }
                Claim::GogGiveaway(page) => gtk::UriLauncher::new(page).launch(Some(&u.window), gio::Cancellable::NONE, |_| {}),
                _ => {
                    d.close();
                    u.claim(vec![game.clone()]);
                }
            });
        }
        if !owned && g.from.is_none() {
            let button = gtk::Button::builder().label(if dismissed { "Bring back" } else { "Dismiss" }).tooltip_text(if dismissed { "Offer it again" } else { "Not for you: it's no longer counted or announced, and goes to Dismissed below" }).build();
            button.add_css_class("pill");
            button.add_css_class("flat");
            body.append(&button);
            let (u, game) = (self.clone(), g.clone());
            button.connect_clicked(move |_| match crate::free::dismiss(&game, !dismissed) {
                Ok(()) => {
                    again();
                    u.check_free();
                }
                Err(e) => u.alert("Couldn't save that", &e),
            });
        }
        gtk::FlowBoxChild::builder().child(&body).tooltip_text(&g.title).build()
    }

    /// GOG's giveaway: gog.com's front page in Lobby's window, signed in with Lobby's GOG
    /// sign-in (the cookies GOG gives for its token), scrolled to the giveaway, whose button the
    /// user presses (GOG refuses its claim from anything but a browser; Lobby presses nothing on
    /// GOG's pages). Lobby asks GOG every 2 s whether it's claimed; then it fetches the owned
    /// list, says so and closes.
    fn claim_gog(self: &Rc<Self>, game: crate::free::FreeGame) {
        if !self.web_allowed() {
            return;
        }
        let u = self.clone();
        glib::spawn_future_local(async move {
            let cookies = match gio::spawn_blocking(crate::stores::gog::web_cookies).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                Ok(c) => c,
                Err(e) => return u.alert(&format!("{} can't be claimed from here", game.title), &e),
            };
            let session = webkit6::NetworkSession::new_ephemeral();
            let web = webkit6::WebView::builder().network_session(&session).vexpand(true).hexpand(true).build();
            if let Some(jar) = session.cookie_manager() {
                for (name, value) in &cookies {
                    let mut c = webkit6::soup::Cookie::new(name, value, ".gog.com", "/", -1);
                    c.set_secure(true);
                    c.set_http_only(name == "gog-al" || name == "gog_us");
                    let _ = jar.add_cookie_future(&c).await;
                }
            }
            let header = adw::HeaderBar::new();
            let status = gtk::Label::builder().label(format!("Press the giveaway's button to add {} to your library", game.title)).ellipsize(gtk::pango::EllipsizeMode::End).build();
            status.add_css_class("dim-label");
            header.set_title_widget(Some(&status));
            let view = adw::ToolbarView::new();
            view.add_top_bar(&header);
            view.set_content(Some(&web));
            let dialog = adw::Dialog::builder().title(format!("Claim {} on GOG", game.title)).content_width(1100).content_height(800).child(&view).build();
            // The giveaway is on the front page, below the top banners.
            web.connect_load_changed(|web, event| {
                if event == webkit6::LoadEvent::Finished && web.uri().is_some_and(|u| u.starts_with("https://www.gog.com/")) {
                    web.evaluate_javascript("document.getElementById('giveaway')?.scrollIntoView({block: 'center'})", None, None, gio::Cancellable::NONE, |_| {});
                }
            });
            web.load_uri("https://www.gog.com/en/");
            let open = Rc::new(Cell::new(true));
            let o = open.clone();
            let (u2, title) = (u.clone(), game.title.clone());
            dialog.connect_closed(move |_| {
                o.set(false);
                let u3 = u2.clone();
                glib::spawn_future_local(async move {
                    let _ = gio::spawn_blocking(|| crate::stores::Store::Gog.refresh_owned()).await;
                    u3.check_free();
                    u3.rescan();
                });
                crate::log::line(&format!("claim: GOG's giveaway {title}: window closed"));
            });
            dialog.present(Some(&u.window));
            let (d, s, title) = (dialog.clone(), status.clone(), game.title.clone());
            glib::spawn_future_local(async move {
                while open.get() {
                    glib::timeout_future(std::time::Duration::from_secs(2)).await;
                    if gio::spawn_blocking(crate::stores::gog::giveaway_claimed).await.ok().and_then(Result::ok) == Some(true) {
                        s.set_label(&format!("{title} is in your GOG library"));
                        crate::log::line(&format!("claim: GOG's giveaway {title}: claimed"));
                        glib::timeout_future(std::time::Duration::from_secs(3)).await;
                        if open.get() {
                            d.close();
                        }
                        u.toast(&format!("{title} is in your GOG library."));
                        break;
                    }
                }
            });
        });
    }

    /// Claims Epic's free games in lobby's window, signed in to Epic's site with lobby's Epic
    /// sign-in. Games known only by name (GamerPower's) are looked up in the store's search
    /// from inside the signed-in page; then one checkout holds every game, the user places the
    /// order (and answers Epic's captcha when it asks), and the window sees Epic's thanks and
    /// closes. Lobby never presses anything on Epic's pages. Games whose offer wasn't found
    /// open at their store page afterwards, one by one. Closing fetches the owned list again
    /// and says what was added.
    fn claim(self: &Rc<Self>, games: Vec<crate::free::FreeGame>) -> Option<webkit6::WebView> {
        use crate::free::Claim;
        if games.is_empty() || !self.web_allowed() {
            return None;
        }
        let session = webkit6::NetworkSession::new_ephemeral();
        // What Epic's pages ask for and get refused (an order failing with Epic's "network
        // error" said nothing else), into Lobby's log.
        let content = webkit6::UserContentManager::new();
        content.register_script_message_handler("lobby", None);
        content.connect_script_message_received(Some("lobby"), |_, v| crate::log::line(&format!("claim: the page's request: {}", v.to_str())));
        content.add_script(&webkit6::UserScript::new(TELL_FAILED_REQUESTS, webkit6::UserContentInjectedFrames::AllFrames, webkit6::UserScriptInjectionTime::Start, &[], &[]));
        let web = webkit6::WebView::builder().network_session(&session).user_content_manager(&content).vexpand(true).hexpand(true).build();
        web.connect_create(|web, action| {
            if let Some(uri) = action.request().and_then(|r| r.uri()) {
                web.load_uri(&uri);
            }
            None
        });
        let header = adw::HeaderBar::new();
        let status = gtk::Label::builder().label("Signing in to Epic…").build();
        status.add_css_class("dim-label");
        header.pack_start(&status);
        let next = gtk::Button::builder().label("Next game").visible(false).build();
        next.add_css_class("suggested-action");
        header.pack_end(&next);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&web));
        let title = if games.len() == 1 { format!("Claim {}", games[0].title) } else { format!("Claim {} free games", games.len()) };
        let dialog = adw::Dialog::builder().title(title).content_width(1000).content_height(820).child(&view).build();
        dialog.present(Some(&self.window));

        // Signed in at the store's home page, where the search can run.
        let w = web.clone();
        let u = self.clone();
        glib::spawn_future_local(async move {
            match gio::spawn_blocking(|| crate::stores::epic::web_sign_in("https://store.epicgames.com/en-US/")).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                Ok(url) => w.load_uri(&url),
                Err(e) => u.alert("Couldn't sign in to Epic's store", &e),
            }
        });
        let started = Rc::new(Cell::new(false));
        let pages: Rc<RefCell<Vec<String>>> = Rc::default();
        let claimed = games.clone();
        let (st, s, d, p, nx) = (started.clone(), status.clone(), dialog.clone(), pages.clone(), next.clone());
        web.connect_load_changed(move |web, event| {
            if event != webkit6::LoadEvent::Finished || st.get() || !web.uri().is_some_and(|u| u.starts_with("https://store.epicgames.com/")) {
                return;
            }
            st.set(true);
            let (web, s, d, p, nx, games) = (web.clone(), s.clone(), d.clone(), p.clone(), nx.clone(), games.clone());
            glib::spawn_future_local(async move {
                let mut offers = Vec::new();
                let mut in_checkout = Vec::new();
                for g in &games {
                    match &g.claim {
                        Claim::EpicCheckout { namespace, offer } => {
                            offers.push((namespace.clone(), offer.clone()));
                            in_checkout.push(g.clone());
                        }
                        Claim::GogGiveaway(_) => {}
                        Claim::EpicPage(url) | Claim::Browser(url) => {
                            s.set_label(&format!("Finding {}…", g.title));
                            let found = search_store(&web, &crate::free::epic_search_js(&g.title)).await.and_then(|r| crate::free::free_offer(&g.title, &r));
                            crate::log::line(&format!("claim: {}'s offer {}", g.title, if found.is_some() { "found" } else { "not found: its page instead" }));
                            match found {
                                Some(o) => {
                                    offers.push(o);
                                    in_checkout.push(g.clone());
                                }
                                None => p.borrow_mut().push(url.clone()),
                            }
                        }
                    }
                }
                if offers.is_empty() {
                    open_next_page(&web, &p, &s, &nx, &d);
                    return;
                }
                s.set_label(&format!("Place the order to add {} to your library", if offers.len() == 1 { "the game".to_string() } else { format!("all {} games", offers.len()) }));
                web.load_uri(&crate::free::epic_checkout(&offers));
                watch_for_thanks(&web, &p, &s, &nx, &d, in_checkout);
            });
        });
        let (w, s, d, p) = (web.clone(), status.clone(), dialog.clone(), pages.clone());
        next.connect_clicked(move |b| open_next_page(&w, &p, &s, b, &d));

        let u = self.clone();
        dialog.connect_closed(move |_| {
            let (u, games) = (u.clone(), claimed.clone());
            u.toast("Checking your Epic library…");
            glib::spawn_future_local(async move {
                let owned = gio::spawn_blocking(|| crate::stores::Store::Epic.refresh_owned().map(|_| crate::stores::epic::owned_items())).await.unwrap_or_else(|_| Err("it stopped with an error".into()));
                match owned {
                    Ok(items) => {
                        let (got, not): (Vec<_>, Vec<_>) = games.iter().partition(|g| crate::free::owned(g, &items));
                        let names = |l: &[&crate::free::FreeGame]| l.iter().map(|g| g.title.clone()).collect::<Vec<_>>().join(", ");
                        let mut said = Vec::new();
                        if !got.is_empty() {
                            said.push(format!("{} {} in your Epic library now: Not installed has {}.", names(&got), if got.len() == 1 { "is" } else { "are" }, if got.len() == 1 { "it" } else { "them" }));
                        }
                        if !not.is_empty() {
                            said.push(format!("Not added: {}.", names(&not)));
                        }
                        u.toast(&said.join(" "));
                    }
                    Err(e) => u.toast(&format!("Couldn't check your Epic library: {e}")),
                }
                u.rescan();
                u.check_free();
            });
        });
        Some(web)
    }

    /// The stores lobby can sign in to, signed in or not.
    fn accounts(self: &Rc<Self>) {
        let group = adw::PreferencesGroup::builder()
            .title("Store accounts")
            .description("Sign in to Epic and GOG to see the games you own and install them from here. Steam's come from the Steam app signed in on this computer, which keeps doing its own downloads, updates and cloud saves.")
            .build();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        let page = adw::PreferencesPage::new();
        page.add(&group);
        view.set_content(Some(&page));
        let dialog = adw::Dialog::builder().title("Accounts").content_width(560).content_height(560).child(&view).build();
        // Steam: the Steam app's own sign-in, read from its files; nothing to sign in to here.
        let steam = crate::sources::Home::find().and_then(|h| crate::sources::steam_owned::account(&h));
        let row = adw::ActionRow::builder().use_markup(false).title("Steam").build();
        match steam {
            Some(account) => {
                let who = if account.name.is_empty() { String::new() } else { format!(" as {}", account.name) };
                let old = if account.kept > 0 { ". Steam changed its files, so Lobby shows games it saw there before; newly bought ones may be missing until Lobby is updated" } else { "" };
                row.set_subtitle(&format!("Signed in to the Steam app{who} · {} games owned{old}", account.games));
            }
            None => {
                row.set_subtitle("Sign in to the Steam app to see your Steam games here");
                let button = gtk::Button::builder().label("Open Steam").valign(gtk::Align::Center).build();
                button.connect_clicked(|_| {
                    let _ = crate::launch::start("Steam", &["steam".to_string()], None, &crate::store::log_file("steam"));
                });
                row.add_suffix(&button);
            }
        }
        group.add(&row);
        for store in Store::ALL {
            let row = adw::ActionRow::builder().use_markup(false).title(store.name()).build();
            let account = store.account();
            let button = gtk::Button::builder().label(if account.is_some() { "Sign out" } else { "Sign in" }).valign(gtk::Align::Center).build();
            match &account {
                Some(name) => {
                    let who = if name.is_empty() { String::new() } else { format!(" as {name}") };
                    row.set_subtitle(&format!("Signed in{who} · {} games owned", crate::stores::owned(store).len()));
                }
                None => {
                    row.set_subtitle("Not signed in");
                    button.add_css_class("suggested-action");
                }
            }
            row.add_suffix(&button);
            group.add(&row);
            let u = self.clone();
            let d = dialog.clone();
            let signed_in = account.is_some();
            button.connect_clicked(move |_| {
                d.close();
                if signed_in {
                    let u = u.clone();
                    glib::spawn_future_local(async move {
                        match gio::spawn_blocking(move || store.sign_out()).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                            Ok(()) => u.toast(&format!("Signed out of {}.", store.name())),
                            Err(e) => u.alert(&format!("Couldn't sign out of {}", store.name()), &e),
                        }
                        u.rescan();
                    });
                } else {
                    let _ = u.sign_in(store);
                }
            });
        }
        dialog.present(Some(&self.window));
    }

    /// The store's own sign-in page, in a browser view that keeps nothing (no cookies, no
    /// history): once it hands over the sign-in code, the store tool signs in with it.
    fn sign_in(self: &Rc<Self>, store: Store) -> Option<webkit6::WebView> {
        if !self.web_allowed() {
            return None;
        }
        let session = webkit6::NetworkSession::new_ephemeral();
        let web = webkit6::WebView::builder().network_session(&session).vexpand(true).hexpand(true).build();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&web));
        let dialog = adw::Dialog::builder().title(format!("Sign in to {}", store.name())).content_width(600).content_height(800).child(&view).build();
        let done = Rc::new(Cell::new(false));
        let u = self.clone();
        let d = dialog.clone();
        web.connect_load_changed(move |web, event| {
            let Some(url) = web.uri().map(|u| u.to_string()) else { return };
            if done.get() {
                return;
            }
            let finish = {
                let (u, d, done) = (u.clone(), d.clone(), done.clone());
                move |code: String| {
                    if !done.replace(true) {
                        d.close();
                        u.finish_sign_in(store, code);
                    }
                }
            };
            if let Some(code) = crate::stores::code_in(store, &url, None) {
                finish(code);
            } else if store == Store::Epic && event == webkit6::LoadEvent::Finished && url.starts_with("https://www.epicgames.com/id/api/redirect") {
                // Epic's last page is JSON holding the code.
                web.evaluate_javascript("document.body.innerText", None, None, gio::Cancellable::NONE, move |r| {
                    if let Some(code) = r.ok().and_then(|v| crate::stores::code_in(store, &url, Some(&v.to_str()))) {
                        finish(code);
                    }
                });
            }
        });
        // "Sign in with Google/Steam/Xbox" opens a new window: shown in this one instead.
        web.connect_create(|web, action| {
            if let Some(uri) = action.request().and_then(|r| r.uri()) {
                web.load_uri(&uri);
            }
            None
        });
        web.load_uri(store.sign_in_page());
        dialog.present(Some(&self.window));
        Some(web)
    }

    fn finish_sign_in(self: &Rc<Self>, store: Store, code: String) {
        self.toast(&format!("Signing in to {}…", store.name()));
        let u = self.clone();
        glib::spawn_future_local(async move {
            // Signed in, and then the list of games, which can fail on its own (it's tried
            // again by the next scan).
            let result = gio::spawn_blocking(move || store.sign_in(&code).map(|()| store.refresh_owned().map(|g| g.len())))
                .await
                .unwrap_or_else(|_| Err("it stopped with an error".into()));
            match result {
                Ok(Ok(n)) => u.toast(&format!("Signed in to {}: you own {n} games there. The ones not installed are under Not installed.", store.name())),
                Ok(Err(e)) => u.alert(&format!("Signed in to {}", store.name()), &format!("But the list of your games didn't come through yet ({e}). Lobby asks again when it looks for games: press Refresh (F5) in a moment.")),
                Err(e) => u.alert(&format!("Couldn't sign in to {}", store.name()), &e),
            }
            u.rescan();
        });
    }

    /// Whether a web page (a store's sign-in, the checkout) may open: WebKit runs pages in a
    /// sandbox Ubuntu stops until Lobby is allowed (and then quits Lobby with it). Allowing
    /// only covers programs started afterwards: a game is (Play starts Lobby again), but this
    /// window's pages aren't, so Lobby offers to restart. Asks, and says no, when not.
    fn web_allowed(self: &Rc<Self>) -> bool {
        // WebKit's page sandbox runs this program by that path, and quits Lobby without it.
        if !std::path::Path::new("/usr/bin/xdg-dbus-proxy").exists() {
            let how = crate::programs::named("xdg-dbus-proxy").map(|p| crate::programs::install_command(&[p])).unwrap_or_default();
            self.alert("Store pages can't open yet", &format!("They open in a sandbox that needs xdg-dbus-proxy, a small program this computer lacks. Install it in a terminal:\n{how}"));
            return false;
        }
        if !crate::apparmor::blocked_here() {
            return true;
        }
        let u = self.clone();
        glib::spawn_future_local(async move {
            if crate::apparmor::blocked() {
                let alert = adw::AlertDialog::new(Some("Allow Lobby to open store pages?"), Some(&format!("{} Store pages open in a sandbox too. Lobby can add itself to the programs Ubuntu knows (a file in /etc/apparmor.d); you'll be asked for your password once, and Lobby restarts.", crate::apparmor::WHY)));
                alert.add_responses(&[("cancel", "Not now"), ("allow", "Allow Lobby")]);
                alert.set_response_appearance("allow", adw::ResponseAppearance::Suggested);
                alert.set_default_response(Some("allow"));
                if alert.choose_future(Some(&u.window)).await != "allow" {
                    return;
                }
                if let Err(e) = gio::spawn_blocking(|| crate::apparmor::allow(false)).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                    u.alert("Lobby isn't allowed yet", &e);
                    return;
                }
                u.asked_apparmor.set(true);
            } else {
                let alert = adw::AlertDialog::new(Some("Restart Lobby first"), Some("Lobby is allowed now, but this window was opened before: store pages open once it restarts."));
                alert.add_responses(&[("cancel", "Not now"), ("restart", "Restart")]);
                alert.set_response_appearance("restart", adw::ResponseAppearance::Suggested);
                alert.set_default_response(Some("restart"));
                if alert.choose_future(Some(&u.window)).await != "restart" {
                    return;
                }
            }
            u.restart();
        });
        false
    }

    /// Once a day, when Lobby is the AppImage: a newer one from GitHub, downloaded in the
    /// background and put in place, then a toast to restart into it (or, when Lobby can't
    /// replace its own file, one to download it). Failures only go to the log.
    fn self_update(self: &Rc<Self>) {
        if std::env::var_os("LOBBY_SNAPSHOT").is_some() && std::env::var_os("LOBBY_UPDATE_URL").is_none() {
            return;
        }
        let setting = Updates::load();
        if setting == Updates::Off || !crate::appimage::due() {
            return;
        }
        let u = self.clone();
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(move || {
                let Some(up) = crate::appimage::check()? else { return Ok(None) };
                let can = crate::appimage::can_replace();
                if setting == Updates::Automatic && can {
                    let installed = crate::appimage::install(&up);
                    return Ok(Some((up, installed.map(|()| true), true)));
                }
                Ok::<_, String>(Some((up, Ok(false), can)))
            })
            .await
            .unwrap_or_else(|_| Err("it stopped with an error".into()));
            match found {
                Ok(Some((up, Ok(true), _))) => u.update_ready(&up),
                Ok(Some((up, Ok(false), can))) => u.update_out(up, can),
                // Said, not only logged: a refused signature is something to know about.
                Ok(Some((up, Err(e), _))) => {
                    crate::log::line(&format!("self-update: {e}"));
                    let toast = adw::Toast::builder().use_markup(false).title(format!("Lobby {} wasn't installed", up.version)).button_label("Why?").timeout(0).build();
                    let u2 = u.clone();
                    toast.connect_button_clicked(move |_| u2.alert("Lobby wasn't updated", &e));
                    u.toasts.add_toast(toast);
                }
                Ok(None) => {}
                Err(e) => crate::log::line(&format!("self-update: {e}")),
            }
        });
    }

    fn update_ready(self: &Rc<Self>, up: &crate::appimage::Update) {
        let toast = adw::Toast::builder().use_markup(false).title(format!("Lobby {} is ready", up.version)).button_label("Restart").timeout(0).build();
        let u = self.clone();
        toast.connect_button_clicked(move |_| u.restart());
        self.toasts.add_toast(toast);
    }

    /// A new version waiting for the person: Install, or Download when Lobby can't replace its
    /// own file.
    fn update_out(self: &Rc<Self>, up: crate::appimage::Update, can_replace: bool) {
        let toast = adw::Toast::builder().use_markup(false).title(format!("Lobby {} is out", up.version)).button_label(if can_replace { "Install…" } else { "Download" }).timeout(0).build();
        let u = self.clone();
        toast.connect_button_clicked(move |_| {
            if can_replace {
                u.install_update(up.clone());
            } else {
                gtk::UriLauncher::new(&up.page).launch(Some(&u.window), gio::Cancellable::NONE, |_| {});
            }
        });
        self.toasts.add_toast(toast);
    }

    /// Asks, then replaces Lobby with the new version.
    fn install_update(self: &Rc<Self>, up: crate::appimage::Update) {
        let u = self.clone();
        glib::spawn_future_local(async move {
            let alert = adw::AlertDialog::new(Some(&format!("Install Lobby {}?", up.version)), Some("It replaces this program with the new version from GitHub. The new version runs from the next start."));
            alert.set_extra_child(Some(&gtk::LinkButton::builder().label("What changed").uri(&up.page).build()));
            alert.add_responses(&[("cancel", "Not now"), ("install", "Install")]);
            alert.set_response_appearance("install", adw::ResponseAppearance::Suggested);
            alert.set_default_response(Some("install"));
            if alert.choose_future(Some(&u.window)).await != "install" {
                return;
            }
            u.toast(&format!("Downloading Lobby {}…", up.version));
            let to_install = up.clone();
            match gio::spawn_blocking(move || crate::appimage::install(&to_install)).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                Ok(()) => u.update_ready(&up),
                Err(e) => u.alert("Lobby wasn't updated", &e),
            }
        });
    }

    /// The About page's one update button, a step at a time: Check now; then Install (Download
    /// when Lobby can't replace its own file); then Restart. Says how it went on `row`.
    async fn update_step(self: &Rc<Self>, row: &adw::ActionRow, button: &gtk::Button, found: &RefCell<Option<crate::appimage::Update>>) {
        let offer = |label: &str| {
            button.set_label(label);
            button.add_css_class("suggested-action");
        };
        match button.label().as_deref() {
            Some("Restart") => self.restart(),
            Some("Download") => {
                if let Some(up) = found.borrow().as_ref() {
                    gtk::UriLauncher::new(&up.page).launch(Some(&self.window), gio::Cancellable::NONE, |_| {});
                }
            }
            Some("Install") => {
                let Some(up) = found.borrow().clone() else { return };
                row.set_subtitle(&format!("Installing Lobby {}…", up.version));
                let to_install = up.clone();
                match gio::spawn_blocking(move || crate::appimage::install(&to_install)).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                    Ok(()) => {
                        offer("Restart");
                        row.set_subtitle(&format!("Lobby {} is installed. Restart Lobby to use it.", up.version));
                    }
                    Err(e) => row.set_subtitle(&format!("Lobby couldn't install it: {e}")),
                }
            }
            _ => {
                row.set_subtitle("Asking GitHub…");
                let checked = gio::spawn_blocking(|| crate::appimage::check().map(|up| up.map(|up| (up, crate::appimage::can_replace())))).await.unwrap_or_else(|_| Err("it stopped with an error".into()));
                match checked {
                    Ok(None) => row.set_subtitle(&format!("You have the newest version, {}.", env!("CARGO_PKG_VERSION"))),
                    Ok(Some((up, can))) => {
                        row.set_subtitle(&format!("Lobby {} is out.", up.version));
                        offer(if can { "Install" } else { "Download" });
                        found.replace(Some(up));
                    }
                    Err(e) => row.set_subtitle(&format!("Lobby couldn't ask GitHub. {e}")),
                }
            }
        }
    }

    /// About: the version, how updates work and the choice about them, who makes Lobby, and what
    /// it connects to.
    fn about(self: &Rc<Self>) {
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(24).margin_top(12).margin_bottom(24).margin_start(24).margin_end(24).build();
        let link = |label: &str, uri: &str| gtk::LinkButton::builder().label(label).uri(uri).valign(gtk::Align::Center).build();

        let version = env!("CARGO_PKG_VERSION");
        let name = gtk::Label::builder().label("Lobby").xalign(0.0).build();
        name.add_css_class("title-1");
        let number = gtk::Label::builder().label(format!("Version {version}")).xalign(0.0).build();
        number.add_css_class("dim-label");
        let heading = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).build();
        heading.append(&name);
        heading.append(&number);
        content.append(&heading);

        let updates = adw::PreferencesGroup::builder().title("Updates").build();
        let mut pressed = None;
        if crate::appimage::file().is_some() {
            // As Ferret does it: a switch for looking by itself, and one button that goes Check
            // now, then Install (or Download), then Restart.
            let automatic_text = "Once a day Lobby looks for a new version on GitHub and installs it; it's used from the next start. Turned off, Lobby never looks by itself: look below whenever you like.";
            let switch = adw::SwitchRow::builder().title("Automatic updates").subtitle(automatic_text).subtitle_lines(0).active(Updates::load() == Updates::Automatic).build();
            let u = self.clone();
            switch.connect_active_notify(move |row| {
                let setting = if row.is_active() { Updates::Automatic } else { Updates::Off };
                if let Err(e) = setting.save() {
                    u.alert("Lobby couldn't save that", &e);
                }
            });
            updates.add(&switch);
            let check = adw::ActionRow::builder().title("Look for a new version").subtitle(format!("You have {version}.")).build();
            let button = gtk::Button::builder().label("Check now").valign(gtk::Align::Center).build();
            let (u, row) = (self.clone(), check.clone());
            let found: Rc<RefCell<Option<crate::appimage::Update>>> = Rc::default();
            let busy = Rc::new(Cell::new(false));
            button.connect_clicked(move |button| {
                if busy.replace(true) {
                    return;
                }
                let (u, row, button, found, busy) = (u.clone(), row.clone(), button.clone(), found.clone(), busy.clone());
                glib::spawn_future_local(async move {
                    u.update_step(&row, &button, &found).await;
                    busy.set(false);
                });
            });
            check.add_suffix(&button);
            updates.add(&check);
            pressed = Some(button);
            let about_updates = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(12).build();
            let fingerprint = gtk::Label::builder().label("An update is a new program replacing this one, from this project's GitHub page. Lobby installs it only if it carries a signature made with its maker's key, which is kept off GitHub, so someone breaking into that page can't push an update. It shows the update came from its maker, not that it's safe.").wrap(true).xalign(0.0).build();
            fingerprint.add_css_class("dim-label");
            about_updates.append(&fingerprint);
            updates.add(&about_updates);
        } else {
            updates.set_description(Some("This copy isn't an AppImage, so it doesn't update itself: it stays on this version until whatever installed it replaces it."));
        }
        content.append(&updates);

        let who = adw::PreferencesGroup::builder().title("Who makes it").description(crate::about::WHO).build();
        let source = adw::ActionRow::builder().title("The code").subtitle("Open source, under the GPL (version 3 or later).").build();
        source.add_suffix(&link("On GitHub", crate::about::SOURCE));
        who.add(&source);
        let changes = adw::ActionRow::builder().title("What changed").subtitle("Every version, with what's new in it.").build();
        changes.add_suffix(&link("Releases", crate::about::RELEASES));
        who.add(&changes);
        content.append(&who);

        let connects = adw::PreferencesGroup::builder().title("What it connects to").description(crate::about::CONNECTS).build();
        for (what, why) in crate::about::CONNECTIONS {
            connects.add(&adw::ActionRow::builder().title(*what).subtitle(*why).use_markup(false).subtitle_selectable(true).build());
        }
        content.append(&connects);

        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&gtk::ScrolledWindow::builder().child(&content).propagate_natural_height(true).hscrollbar_policy(gtk::PolicyType::Never).build()));
        let dialog = adw::Dialog::builder().title("About Lobby").content_width(640).content_height(720).child(&view).build();
        dialog.present(Some(&self.window));
        // LOBBY_SNAPSHOT_ABOUT=check presses Check now (LOBBY_UPDATE_URL names a test release).
        if std::env::var("LOBBY_SNAPSHOT_ABOUT").is_ok_and(|v| v == "check") && std::env::var_os("LOBBY_UPDATE_URL").is_some() {
            if let Some(button) = pressed {
                button.emit_clicked();
            }
        }
    }

    /// Lobby quits and starts again (a second start would only bring this window up).
    fn restart(&self) {
        let _ = std::process::Command::new("sh").args(["-c", "sleep 1; exec \"$0\""]).arg(crate::me()).stdin(std::process::Stdio::null()).process_group(0).spawn();
        if let Some(app) = self.window.application() {
            app.quit();
        }
    }

    fn play(self: &Rc<Self>, id: &str) {
        // As saved now: its launch options or protection may have been changed elsewhere.
        if let Some(saved) = Library::load() {
            *self.lib.borrow_mut() = saved;
        }
        let Some(game) = self.game(id) else { return };
        if !self.asked_apparmor.get() && crate::apparmor::blocked() {
            self.asked_apparmor.set(true);
            let (u, id) = (self.clone(), id.to_string());
            glib::spawn_future_local(async move {
                let alert = adw::AlertDialog::new(Some("Allow Lobby to start games?"), Some(&format!("{} Lobby can add itself to the programs Ubuntu knows (a file in /etc/apparmor.d); you'll be asked for your password once.", crate::apparmor::WHY)));
                alert.add_responses(&[("cancel", "Not now"), ("allow", "Allow Lobby")]);
                alert.set_response_appearance("allow", adw::ResponseAppearance::Suggested);
                alert.set_default_response(Some("allow"));
                if alert.choose_future(Some(&u.window)).await == "allow" {
                    if let Err(e) = gio::spawn_blocking(|| crate::apparmor::allow(false)).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                        u.alert("Lobby isn't allowed yet", &e);
                        return;
                    }
                }
                u.play(&id);
            });
            return;
        }
        if self.is_just_installed(id) {
            self.forget_installed();
            self.refilter();
        }
        // The protection it starts with is kept (a default can change once it's been played).
        let _ = self.change_lib(|lib| {
            lib.get_mut(id).map(crate::sandbox::settle);
        });
        self.sync_shortcut(id);
        match launch::plan(&game) {
            Plan::Run { command, cwd, protect, .. } => {
                // A store app's game playing in Lobby's prefix of the app for the first time: its
                // saves from where it ran before come too.
                if let Some((client, _)) = crate::clients::needed(&game).filter(|(c, _)| c.installed()) {
                    match crate::clients::bring_saves(&game, client) {
                        Ok(0) => {}
                        Ok(n) => self.toast(&format!("Brought {n} save files of {} over from where it ran before.", game.name)),
                        Err(e) => self.toast(&format!("Its saves couldn't be brought over: {e}")),
                    }
                }
                let final_command = launch::final_command(&game, command, protect);
                // Steam may not start it: played once it's seen running (`look_for_running`).
                let steam = final_command.as_ref().is_ok_and(|c| c.first().is_some_and(|w| w == "steam"));
                match final_command.and_then(|command| launch::start(&game.name, &command, cwd.as_deref(), &store::log_file(&game.id))) {
                    Ok(()) => {
                        self.toast(&format!("Starting {}…", game.name));
                        if !steam {
                            self.played(&game.id, None);
                        }
                    }
                    Err(e) => self.alert(&format!("{} didn't start", game.name), &e),
                }
            }
            // Steam can start it once it's in one of Steam's libraries: Play offers that.
            Plan::Cannot(_) if stray_steam_copy(&game).is_some() => {
                if let Some((folder, appid)) = stray_steam_copy(&game) {
                    self.move_into_steam(&game.id, folder, appid, true);
                }
            }
            Plan::Cannot(why) => self.alert(&format!("{} can't be started", game.name), &why),
            Plan::GetFlash(pick) => self.get_flash(&game.id, pick),
            Plan::NeedsClient { client, .. } => {
                let Some(client) = crate::clients::by_id(client) else { return };
                let (u, id) = (self.clone(), game.id.clone());
                glib::spawn_future_local(async move {
                    let alert = adw::AlertDialog::new(
                        Some(&format!("{} needs the {}", game.name, client.name)),
                        Some(&format!("It only starts with the {0}, which checks your copy. Lobby can install the {0} into a Windows setup of its own (a few minutes). Then the game starts and the {0} asks you to sign in.", client.name)),
                    );
                    alert.add_responses(&[("cancel", "Not now"), ("install", &format!("Install the {}", client.name))]);
                    alert.set_response_appearance("install", adw::ResponseAppearance::Suggested);
                    alert.set_default_response(Some("install"));
                    if alert.choose_future(Some(&u.window)).await != "install" {
                        return;
                    }
                    u.toast(&format!("Installing the {}: a few minutes…", client.name));
                    if let Err(e) = gio::spawn_blocking(move || client.install()).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                        u.alert(&format!("The {} couldn't be installed", client.name), &e);
                        return;
                    }
                    u.toast(&format!("The {} is installed. Starting {}: sign in when it asks.", client.name, game.name));
                    u.play(&id);
                });
            }
            Plan::BattleNet { folder, launch } => {
                let u = self.clone();
                glib::spawn_future_local(async move {
                    if !battlenet::installed() {
                        let alert = adw::AlertDialog::new(
                            Some(&format!("{} needs Battle.net", game.name)),
                            Some("Blizzard's games only start through Blizzard's Battle.net app, which signs you in. Lobby can install it (5 MB, then it downloads the rest) into a Windows setup of its own. Its installer opens: follow it, then sign in to your Blizzard account in Battle.net."),
                        );
                        alert.add_responses(&[("cancel", "Not now"), ("install", "Install Battle.net")]);
                        alert.set_response_appearance("install", adw::ResponseAppearance::Suggested);
                        alert.set_default_response(Some("install"));
                        if alert.choose_future(Some(&u.window)).await != "install" {
                            return;
                        }
                        u.toast("Installing Battle.net: follow its installer…");
                        if let Err(e) = gio::spawn_blocking(battlenet::install).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                            u.alert("Battle.net couldn't be installed", &e);
                            return;
                        }
                        // Battle.net opens once installed; it's restarted with the game added.
                        let alert = adw::AlertDialog::new(Some("Sign in to Battle.net"), Some(&format!("Battle.net is installed. Sign in to your Blizzard account in its window; then Lobby restarts it with {} added and starts the game.", game.name)));
                        alert.add_responses(&[("cancel", "Later"), ("play", &format!("Play {}", game.name))]);
                        alert.set_response_appearance("play", adw::ResponseAppearance::Suggested);
                        alert.set_default_response(Some("play"));
                        if alert.choose_future(Some(&u.window)).await != "play" {
                            return;
                        }
                    }
                    if !battlenet::knows(&folder) {
                        u.toast(&format!("Adding {} to Battle.net…", game.name));
                    }
                    let log = store::log_file(&game.id);
                    let g = u.game(&game.id).unwrap_or(game.clone());
                    match gio::spawn_blocking(move || battlenet::start(&g, &folder, &launch, &log)).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                        Ok(()) => {
                            u.toast(&format!("Starting {} with Battle.net…", game.name));
                            u.played(&game.id, None);
                        }
                        Err(e) => u.alert(&format!("{} didn't start", game.name), &e),
                    }
                });
            }
            Plan::SetUp(folder) => {
                let u = self.clone();
                glib::spawn_future_local(async move {
                    // Java or a runner from Flathub first, when the game needs one: asked.
                    let f = folder.clone();
                    let need = gio::spawn_blocking(move || launch::setup_need(&f).map(|n| {
                        let described = n.describe();
                        (n, described)
                    }))
                    .await
                    .ok()
                    .flatten();
                    if let Some((need, (what, size))) = need {
                        if !u.ask_install_need(&game.name, &what, size.as_deref()).await {
                            return;
                        }
                        u.toast(&format!("Installing {what}…"));
                        if let Err(e) = gio::spawn_blocking(move || need.install()).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                            u.alert(&format!("{what} couldn't be installed"), &e);
                            return;
                        }
                    }
                    u.toast(&format!("Setting up {} with gamefix (only the first time)…", game.name));
                    let (name, g) = (game.name.clone(), game.clone());
                    let result = gio::spawn_blocking(move || -> Result<(Vec<String>, Option<std::path::PathBuf>), String> {
                        let done = launch::set_up(&folder, Some(&name))?;
                        // A launcher's game in a Wine prefix of its own now: its saves come too.
                        if let Some(entry) = &done.1 {
                            if let Err(e) = crate::windows_saves::from_launcher(&g, entry) {
                                crate::log::line(&format!("{}: saves not brought over: {e}", g.name));
                            }
                        }
                        Ok(done)
                    })
                    .await
                    .unwrap_or_else(|_| Err("gamefix stopped with an error.".into()));
                    match result {
                        Ok((lines, Some(entry))) => {
                            let started = std::fs::read_to_string(&entry).ok().and_then(|t| launch::desktop_exec(&t)).ok_or("gamefix's entry has no command".to_string()).and_then(|(command, cwd)| launch::final_command(&game, command, true).and_then(|command| launch::start(&game.name, &command, cwd.as_deref(), &store::log_file(&game.id))));
                            let mut e = Entry::new(Source::AppMenu, game.name.clone());
                            e.keys.push(Key::Desktop(entry));
                            u.played(&game.id, Some(e));
                            u.sync_shortcut(&game.id);
                            match started {
                                Ok(()) => u.toast(&format!("Starting {}…", game.name)),
                                Err(e) => u.alert(&format!("{} didn't start", game.name), &e),
                            }
                            // What couldn't be fixed is worth saying.
                            if lines.iter().any(|l| l.starts_with('✗')) {
                                u.alert(&format!("{}: set up, with a warning", game.name), &lines.join("\n"));
                            }
                        }
                        Ok((lines, None)) => u.alert(&format!("{} couldn't be set up", game.name), &lines.join("\n")),
                        Err(e) => u.alert(&format!("{} couldn't be set up", game.name), &e),
                    }
                });
            }
        }
    }

    /// Asks before installing what a game needs to run (Java, a runner from Flathub).
    async fn ask_install_need(self: &Rc<Self>, game: &str, what: &str, size: Option<&str>) -> bool {
        let size = size.map(|s| format!(" ({s} to download)")).unwrap_or_default();
        let alert = adw::AlertDialog::new(Some(&format!("{game} needs {what}")), Some(&format!("It isn't installed. Lobby can install {what}{size} for you only: no password needed, and other games can use it too.")));
        alert.add_responses(&[("cancel", "Not now"), ("install", &format!("Install {what}"))]);
        alert.set_response_appearance("install", adw::ResponseAppearance::Suggested);
        alert.set_default_response(Some("install"));
        alert.choose_future(Some(&self.window)).await == "install"
    }

    /// A game's page: its cover, Play, where it was found and how it starts.
    fn details(self: &Rc<Self>, id: &str) -> Option<adw::Dialog> {
        let game = self.game(id)?;
        let plan = launch::plan(&game);

        let cover = cover_widget(&game, 200, 300);
        cover.set_valign(gtk::Align::Start);
        let name = gtk::Label::builder().label(&game.name).wrap(true).xalign(0.0).build();
        name.add_css_class("title-1");
        let pick = crate::sources::flash::in_flashpoint(&game);
        let flash_id = crate::sources::flash::flashpoint_id(&game);
        let found_in = match (crate::sources::apps::wanted(&game), pick) {
            (_, Some(p)) => format!("By {}. {}", p.by, p.about),
            _ if flash_id.is_some() => flash_id.and_then(crate::flashpoint::by).map(|by| format!("By {by}. ")).unwrap_or_default() + "You got it in Flashpoint.",
            (Some(app), _) => format!("Free: plays in {}, an app from Flathub. {}", app.app, app.warning),
            _ => format!("Found in: {}", game.found_in()),
        };
        let found = gtk::Label::builder().label(found_in).wrap(true).xalign(0.0).build();
        found.add_css_class("dim-label");

        // The page's dialog, for buttons made before it is.
        let dialog_slot: Rc<RefCell<Option<adw::Dialog>>> = Rc::default();
        let download = matches!(game.kind, Kind::Download | Kind::Owned) && pick.is_none();
        let coming = self.downloading.borrow().contains(&game.id);
        let play_label = if coming { "Still downloading" } else if download { "Install" } else { "Play" };
        let play = gtk::Button::builder().label(play_label).halign(gtk::Align::Start).build();
        play.add_css_class("pill");
        play.add_css_class("suggested-action");
        play.set_sensitive(!coming && (download || !matches!(plan, Plan::Cannot(_)) || self.is_running(&game.id)));
        self.page_button(&game.id, &play, play_label);
        if !download {
            self.run_widgets.borrow_mut().push((game.id.clone(), None, play.downgrade(), true));
        }
        let buttons = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(12).margin_top(12).build();
        buttons.append(&play);
        // In a Steam library Steam doesn't use, and not installed in Steam's own.
        let stray = stray_steam_copy(&game);
        if let Some((folder, appid)) = stray.clone() {
            play.set_visible(false);
            let b = gtk::Button::builder().label("Move into Steam").tooltip_text("Copy it into one of Steam's libraries, where Steam starts it").build();
            b.add_css_class("pill");
            b.add_css_class("suggested-action");
            buttons.prepend(&b);
            let (u, d, id) = (self.clone(), dialog_slot.clone(), game.id.clone());
            b.connect_clicked(move |_| {
                if let Some(d) = d.borrow().as_ref() {
                    d.close();
                }
                u.move_into_steam(&id, folder.clone(), appid, false);
            });
        }
        let update = game.update().map(|_| {
            let b = gtk::Button::builder().label(UPDATE).tooltip_text("Download the store's newer version").build();
            self.page_button(&game.id, &b, UPDATE);
            b.add_css_class("pill");
            buttons.append(&b);
            b
        });
        let change = gtk::Button::builder().label("Change cover").build();
        change.add_css_class("pill");
        buttons.append(&change);
        // Favourite and Hide, as icons at the end.
        let star = gtk::ToggleButton::builder().icon_name(if game.favourite { "starred-symbolic" } else { "non-starred-symbolic" }).active(game.favourite).tooltip_text("Favourite").valign(gtk::Align::Center).build();
        star.add_css_class("circular");
        let (u, id) = (self.clone(), game.id.clone());
        star.connect_toggled(move |b| {
            let on = b.is_active();
            b.set_icon_name(if on { "starred-symbolic" } else { "non-starred-symbolic" });
            u.mark(&id, |g| g.favourite = on);
        });
        // An open eye while it shows, a crossed one once it's hidden.
        let eye = |hidden: bool| if hidden { "view-conceal-symbolic" } else { "view-reveal-symbolic" };
        let hide = gtk::ToggleButton::builder().icon_name(eye(game.hidden)).active(game.hidden).tooltip_text(if game.hidden { "Hidden: press to show it again" } else { "Hide it (Show → Hidden games brings it back)" }).valign(gtk::Align::Center).build();
        hide.add_css_class("circular");
        let (u, id) = (self.clone(), game.id.clone());
        hide.connect_toggled(move |b| {
            let on = b.is_active();
            b.set_icon_name(eye(on));
            b.set_tooltip_text(Some(if on { "Hidden: press to show it again" } else { "Hide it (Show → Hidden games brings it back)" }));
            u.mark(&id, |g| g.hidden = on);
        });
        let folder = game.folder().map(Path::to_path_buf).or_else(|| game.program().and_then(Path::parent).map(Path::to_path_buf)).filter(|f| f.is_dir());
        if let Some(folder) = folder.clone() {
            let open = gtk::Button::builder().label("Open folder").build();
            open.add_css_class("pill");
            let w = self.window.clone();
            open.connect_clicked(move |_| {
                gtk::FileLauncher::new(Some(&gio::File::for_path(&folder))).launch(Some(&w), gio::Cancellable::NONE, |_| {});
            });
            buttons.append(&open);
        }
        buttons.append(&star);
        buttons.append(&hide);

        let info = adw::PreferencesGroup::new();
        let row = |title: &str, value: &str| {
            let r = adw::ActionRow::builder().use_markup(false).title(title).subtitle(value).subtitle_selectable(true).build();
            r.add_css_class("property");
            info.add(&r);
        };
        if let Some(version) = game.update() {
            row("Update", &if version.is_empty() { "A newer version is ready to download.".to_string() } else { format!("Version {version} is ready to download.") });
        }
        row("How it starts", &plan.describe());
        // Where it is first; then the program as a person knows it (not an Unreal game's
        // Shipping build three folders down).
        if let Some(f) = &folder {
            row("Folder", &f.display().to_string());
        }
        // A second copy on disk (an x64 and an x32 build, a copy on another drive).
        let others: Vec<String> = game.copies().into_iter().filter(|c| folder.as_deref().map(crate::library::norm).as_ref() != Some(c)).map(|c| c.display().to_string()).collect();
        if !others.is_empty() {
            row("Also on your drive", &others.join("\n"));
        }
        if let Some(p) = game.shown_program() {
            row(if download { "Download" } else { "Program" }, &p.display().to_string());
        }
        if let Some(p) = game.entries.iter().find_map(|e| e.prefix.as_ref()) {
            row("Windows setup (Wine prefix)", &p.display().to_string());
        }
        let played = crate::playtime::of(&crate::playtime::load(), &game);
        if played.last > 0 {
            row("Last played", &when(played.last));
        }
        if played.seconds() > 0 {
            row("Play time", &crate::playtime::text(played.seconds()));
        }
        if let Some(size) = crate::sizes::known(std::slice::from_ref(&game)).get(&game.id) {
            row("Size", &crate::windows_saves::size_text(*size));
        }
        if game.since() > 0 && game.kind == Kind::Game {
            row("Added", &when(game.since()));
        }

        let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).hexpand(true).build();
        text.append(&name);
        text.append(&found);
        // A game played through an app that isn't signed in yet: how to get in.
        if let Some(note) = crate::sources::apps::of_game(&game).filter(|_| game.kind == Kind::Game).and_then(crate::sources::apps::first_time) {
            let first = gtk::Label::builder().label(note).use_markup(true).wrap(true).xalign(0.0).build();
            text.append(&first);
        }
        text.append(&buttons);
        if let Some(id) = crate::sources::flash::of_game(&game).map(|p| p.id).or(flash_id) {
            text.append(&screenshot(crate::flashpoint::screenshot(id)));
        }
        let top = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(24).build();
        top.append(&cover);
        top.append(&text);
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(24).margin_top(12).margin_bottom(24).margin_start(24).margin_end(24).build();
        content.append(&top);
        let online = self.online_warnings.borrow().get(&game.id).cloned().unwrap_or_default();
        // A Steam game has no log here: Steam started it.
        let log_file = store::log_file(&game.id);
        let has_log = log_file.is_file();
        // LOBBY_SNAPSHOT_FAILED=<id>: a failed start of that game, for a render.
        let pretend = std::env::var("LOBBY_SNAPSHOT_FAILED").is_ok_and(|id| id == game.id).then(|| crate::starts::Failed { when: store::now(), seconds: 4, why: None, sure: true, standard_too: false });
        let failed = crate::starts::failed(&game.id).or(pretend);
        let less_may_help = failed.as_ref().is_some_and(|f| crate::sandbox::less_may_help(&game, f));
        let failed = failed.map(|f| {
            let when = glib::DateTime::from_unix_local(f.when as i64).ok().and_then(|d| d.format("%-d %b, %H:%M").ok()).map(|d| d.to_string()).unwrap_or_default();
            let ended = crate::starts::after(f.seconds);
            let why = f.why.or_else(|| has_log.then(|| "Its log may say why.".to_string()));
            let text = if f.sure { format!("Its last start, {when}, ended {ended} without showing anything.") } else { format!("Its last start, {when}, ended {ended}, so it may not have started.") };
            let text = why.map_or(text.clone(), |w| format!("{text} {w}"));
            if f.standard_too { format!("{text} {}", crate::starts::STANDARD_TOO) } else { text }
        });
        // The fix offered beside a failed start, once gamefix's check says there is one.
        let fix_failed = gtk::Button::builder().label(FIX_IT).valign(gtk::Align::Center).visible(false).build();
        fix_failed.add_css_class("suggested-action");
        let proton_failed = gtk::Button::builder().label(TRY_PROTON).valign(gtk::Align::Center).visible(false).build();
        for (warning, log) in crate::drives::warnings(&game, &crate::drives::mounts()).into_iter().map(|w| (w, false)).chain(online.into_iter().map(|w| (w, false))).chain(failed.map(|w| (w, true))) {
            let icon = gtk::Image::builder().icon_name("dialog-warning-symbolic").valign(gtk::Align::Start).build();
            let text = gtk::Label::builder().label(&warning).wrap(true).xalign(0.0).hexpand(true).build();
            let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(12).build();
            row.add_css_class("drive-warning");
            row.append(&icon);
            row.append(&text);
            // A failed start: what the game printed, and the fix.
            if log {
                if has_log {
                    let button = gtk::Button::builder().label("Show log").valign(gtk::Align::Center).build();
                    let (file, w) = (log_file.clone(), self.window.clone());
                    button.connect_clicked(move |_| gtk::FileLauncher::new(Some(&gio::File::for_path(&file))).launch(Some(&w), gio::Cancellable::NONE, |_| {}));
                    row.append(&button);
                }
                if less_may_help {
                    let button = gtk::Button::builder().label(TRY_LESS).valign(gtk::Align::Center).build();
                    let (u, id, page) = (self.clone(), game.id.clone(), dialog_slot.clone());
                    button.connect_clicked(move |_| u.try_less_protection(&id, page.clone()));
                    row.append(&button);
                }
                row.append(&proton_failed);
                row.append(&fix_failed);
            }
            content.append(&row);
        }
        content.append(&info);
        let fixes = self.gamefix_group(&game, &dialog_slot, &fix_failed, &proton_failed);
        if game.kind == Kind::Game {
            content.append(&fixes);
        }
        let protection = self.protection_group(&game, &plan);
        let proton = self.proton_group(&game, &plan);
        let controller = self.controller_group(&game, &plan);
        if game.kind == Kind::Game {
            content.append(&self.frame_rate_group(&game, &plan));
            content.append(&controller);
            content.append(&proton);
            content.append(&self.options_group(&game, &plan));
            content.append(&protection);
        }
        let dlc = adw::PreferencesGroup::builder().title("DLC").build();
        content.append(&dlc);
        let files = self.files_group(&game, &dialog_slot);
        let save_folders = adw::PreferencesGroup::builder().title("Saves").visible(false).build();
        content.append(&save_folders);
        if game.kind == Kind::Game && !game.gone {
            self.fill_save_folders(&game, &save_folders);
        }
        let saves = adw::PreferencesGroup::builder().title("Saves from Windows").visible(false).build();
        content.append(&saves);
        if game.kind == Kind::Game && !game.gone {
            self.fill_windows_saves(&game, &saves);
        }
        if game.kind == Kind::Game {
            content.append(&files);
            content.append(&self.uninstall_group(&game, &dialog_slot));
        } else if matches!(game.kind, Kind::Download | Kind::WrongSystem) && !game.gone && !game.missing {
            content.append(&self.delete_download_group(&game, &dialog_slot));
        }

        let view = adw::ToolbarView::new();
        // The name is the page's own big heading: not again in the bar.
        view.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
        let scrolled = gtk::ScrolledWindow::builder().child(&content).propagate_natural_height(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        view.set_content(Some(&scrolled));
        // A checking run's snapshot of the page further down (LOBBY_SNAPSHOT_SCROLL=proton|controller|protection|saves).
        if let Some(target) = std::env::var("LOBBY_SNAPSHOT_SCROLL").ok().and_then(|s| match s.as_str() {
            "protection" => Some(protection.clone().upcast::<gtk::Widget>()),
            "proton" => Some(proton.clone().upcast::<gtk::Widget>()),
            "controller" => Some(controller.clone().upcast::<gtk::Widget>()),
            "saves" => Some(save_folders.clone().upcast::<gtk::Widget>()),
            "files" => Some(files.clone().upcast::<gtk::Widget>()),
            "gamefix" => Some(fixes.clone().upcast::<gtk::Widget>()),
            _ => None,
        }) {
            let (scrolled, content) = (scrolled.clone(), content.clone());
            glib::timeout_add_local_once(std::time::Duration::from_secs(2), move || {
                if let Some(at) = target.compute_point(&content, &gtk::graphene::Point::zero()) {
                    scrolled.vadjustment().set_value(at.y() as f64 - 120.0);
                }
            });
        }
        let dialog = adw::Dialog::builder().title(&game.name).content_width(720).child(&view).build();
        dialog_slot.replace(Some(dialog.clone()));
        self.open_page.replace(Some((game.id.clone(), dialog.downgrade())));
        self.show_page_state();
        let u = self.clone();
        let d = dialog.clone();
        let id = game.id.clone();
        play.connect_clicked(move |_| {
            if !u.is_running(&id) {
                d.close();
            }
            if download { u.install(&id) } else { u.play_or_stop(&id) }
        });
        let u = self.clone();
        let d = dialog.clone();
        let id = game.id.clone();
        change.connect_clicked(move |_| u.choose_cover(&id, &d));
        if let Some(update) = update {
            let (u, d, id) = (self.clone(), dialog.clone(), game.id.clone());
            update.connect_clicked(move |_| {
                d.close();
                u.update(&id);
            });
        }
        self.fill_dlc(&game, &dlc, &info, &dialog);
        if self.is_just_installed(&game.id) {
            let u = self.clone();
            dialog.connect_closed(move |_| {
                u.forget_installed();
                u.refilter();
            });
        }
        dialog.present(Some(&self.window));
        Some(dialog)
    }

    /// Show frame rate on a game's page: MangoHud's overlay when Lobby starts it.
    /// What gamefix finds wrong with the game and its fix, as its right-click menu has them; the
    /// check runs in the background. `fix_failed`: the button beside a failed start, shown when
    /// the fix is worth offering; `proton_failed`, when it has another Proton to try.
    fn gamefix_group(self: &Rc<Self>, game: &Game, page: &Rc<RefCell<Option<adw::Dialog>>>, fix_failed: &gtk::Button, proton_failed: &gtk::Button) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::builder().title("gamefix").build();
        let row = adw::ActionRow::builder().title("Checking its files…").use_markup(false).subtitle_selectable(true).build();
        group.add(&row);
        if game.kind != Kind::Game {
            return group;
        }
        let (u, id, game, page, fix_failed, proton_failed, shown) = (self.clone(), game.id.clone(), game.clone(), page.clone(), fix_failed.clone(), proton_failed.clone(), group.clone());
        glib::spawn_future_local(async move {
            let look = gio::spawn_blocking(move || crate::fixing::look(&game)).await.unwrap_or_else(|_| Err("gamefix stopped with an error.".into()));
            let look = match look {
                Ok(Some(look)) => look,
                Ok(None) => return shown.set_visible(false),
                Err(e) => {
                    row.set_title("gamefix can't check it");
                    row.set_subtitle(&e);
                    return;
                }
            };
            row.set_title(look.summary());
            row.set_subtitle(&match &look.how {
                crate::fixing::How::OnlyCheck { why, .. } => format!("{}\n\n{why}", look.text),
                crate::fixing::How::FirstPlay(_) => format!("{}\n\nIts first Play sets it up, with any fixes it needs.", look.text),
                _ if look.set_up => format!("What it found in the files:\n{}", look.text),
                _ => look.text.clone(),
            });
            let buttons = gtk::Box::builder().spacing(6).valign(gtk::Align::Center).build();
            if let Some(label) = look.button() {
                let fix = gtk::Button::builder().label(label).build();
                // Urged only after a failed start: a game that runs may not need it.
                if look.offers_fix() && look.failed {
                    fix.add_css_class("suggested-action");
                }
                let (u, id, page) = (u.clone(), id.clone(), page.clone());
                fix.connect_clicked(move |_| u.fix_game(&id, page.clone()));
                buttons.append(&fix);
            }
            if look.can_undo {
                let undo = gtk::Button::builder().label("Undo").build();
                let (u, id, page) = (u.clone(), id.clone(), page.clone());
                undo.connect_clicked(move |_| u.undo_fix(&id, page.clone()));
                buttons.append(&undo);
            }
            row.add_suffix(&buttons);
            if look.offers_fix() {
                let (u, id, page) = (u.clone(), id.clone(), page.clone());
                fix_failed.connect_clicked(move |_| u.fix_game(&id, page.clone()));
                fix_failed.set_visible(true);
            }
            if !look.protons.is_empty() {
                let (u, id, page) = (u.clone(), id.clone(), page.clone());
                proton_failed.connect_clicked(move |_| u.try_proton(&id, page.clone()));
                proton_failed.set_visible(true);
            }
            let report = adw::ActionRow::builder().title("Report a problem").subtitle("Tell gamefix's developer what went wrong. You see everything before it's sent.").build();
            let button = gtk::Button::builder().label("Report…").valign(gtk::Align::Center).build();
            button.connect_clicked(move |_| u.report_problem(&id));
            report.add_suffix(&button);
            shown.add(&report);
        });
        group
    }

    fn frame_rate_group(self: &Rc<Self>, game: &Game, plan: &Plan) -> adw::PreferencesGroup {
        let unsupported = launch::frame_rate_unsupported(plan);
        let help = unsupported.clone().unwrap_or_else(|| "MangoHud's overlay in the corner: frames per second, frame times, CPU and GPU load. Right Shift+F12 hides it while playing. From Play, and from its app-menu and desktop shortcuts.".into());
        let group = adw::PreferencesGroup::new();
        let row = adw::SwitchRow::builder().use_markup(false).title("Show frame rate").subtitle(&help).subtitle_lines(0).active(game.frame_rate).sensitive(unsupported.is_none() || game.frame_rate).build();
        let (u, id) = (self.clone(), game.id.clone());
        row.connect_active_notify(move |row| {
            let on = row.is_active();
            match u.change_lib(|lib| {
                if let Some(g) = lib.get_mut(&id) {
                    g.frame_rate = on;
                }
            }) {
                Ok(()) => u.toast(if on { "Frame rate shown from the next Play." } else { "Frame rate not shown any more." }),
                Err(e) => u.toast(&format!("Couldn't save the library: {e}")),
            }
        });
        group.add(&row);
        group
    }

    /// The controller as keys on a game's page (`pad_keys`): off, or a layout and its changes.
    fn controller_group(self: &Rc<Self>, game: &Game, plan: &Plan) -> adw::PreferencesGroup {
        use crate::pad_keys::{self, Layout};
        let unsupported = launch::controller_unsupported(plan);
        let help = unsupported.clone().unwrap_or_else(|| "For a game that only knows the keyboard: while it runs, the controller presses keys, and the right stick moves the mouse. Arrow keys suit menus and 2D games, WASD and mouse 3D ones. Leave it off for a game with controller support of its own, or it gets both.".into());
        let group = adw::PreferencesGroup::builder().title("Controller").description(glib::markup_escape_text(&help)).build();
        // A game played through an app with a controller switch of its own (Roblox's Sober),
        // which also needs every input device: on and off, both together.
        if let Some(app) = crate::sources::apps::of_game(game).filter(|a| a.controller.is_some() && game.kind == Kind::Game) {
            use crate::sources::apps;
            let row = adw::SwitchRow::builder()
                .title(format!("{}'s own controller support", game.name))
                .subtitle(format!("On, {} can read every input device: your keyboard and mouse too, even while you type in other windows. Off takes that back.", app.app))
                .subtitle_lines(0)
                .active(apps::controller_on(app))
                .build();
            let u = self.clone();
            row.connect_active_notify(move |row| {
                let on = row.is_active();
                // Set back after a failure: nothing to do.
                if on == apps::controller_on(app) {
                    return;
                }
                let (u, row) = (u.clone(), row.clone());
                glib::spawn_future_local(async move {
                    match gio::spawn_blocking(move || apps::set_controller(app, on)).await.unwrap_or_else(|_| Err("it stopped with an error".into())) {
                        Ok(()) if on => u.toast(&format!("{} gets the controller from the next Play (restart it if it's open).", app.app)),
                        Ok(()) => u.toast(&format!("{} can't read your controller, keyboard or mouse any more.", app.app)),
                        Err(e) => {
                            row.set_active(!on);
                            u.alert(&format!("{}'s controller support couldn't be changed", app.app), &e);
                        }
                    }
                });
            });
            // A checking run flips it as a click would (LOBBY_SNAPSHOT_APP_CONTROLLER=on|off).
            if let Ok(want) = std::env::var("LOBBY_SNAPSHOT_APP_CONTROLLER") {
                let row = row.clone();
                glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || row.set_active(want == "on"));
            }
            group.add(&row);
        }
        let choices = gtk::StringList::new(&["Off", "Arrow keys", "WASD and mouse"]);
        let (base, changes) = game.controller.as_deref().map_or(("arrows", String::new()), pad_keys::split);
        let selected = match (&game.controller, base) {
            (None, _) => 0,
            (_, "wasd") => 2,
            _ => 1,
        };
        let describe = |text: &str| Layout::parse(text).map(|l| l.describe()).unwrap_or_default();
        let combo = adw::ComboRow::builder().title("Controller as keys").model(&choices).selected(selected).sensitive(unsupported.is_none() || game.controller.is_some()).build();
        let buttons = adw::ActionRow::builder().title("Buttons").subtitle(game.controller.as_deref().map(describe).unwrap_or_default()).subtitle_lines(0).visible(selected != 0).build();
        let entry = adw::EntryRow::builder().title("Button changes, like a=z b=x start=enter").text(&changes).show_apply_button(true).visible(selected != 0).sensitive(unsupported.is_none()).build();
        // The choice and the changes are saved together, from either.
        let save: Rc<dyn Fn()> = {
            let (u, id, combo, entry, buttons) = (self.clone(), game.id.clone(), combo.clone(), entry.clone(), buttons.clone());
            Rc::new(move || {
                let text = match combo.selected() {
                    0 => None,
                    i => Some(format!("{} {}", if i == 2 { "wasd" } else { "arrows" }, entry.text().trim()).trim().to_string()),
                };
                if let Some(Err(e)) = text.as_deref().map(Layout::parse) {
                    u.alert("Those button changes can't be used", &e);
                    return;
                }
                let saved = u.change_lib(|lib| {
                    if let Some(g) = lib.get_mut(&id) {
                        g.controller = text.clone();
                    }
                });
                buttons.set_subtitle(&text.as_deref().map(describe).unwrap_or_default());
                buttons.set_visible(text.is_some());
                entry.set_visible(text.is_some());
                match saved {
                    Ok(()) if text.is_some() => u.toast("The controller presses keys from the next Play."),
                    Ok(()) => u.toast("The controller doesn't press keys any more."),
                    Err(e) => u.toast(&format!("Couldn't save the library: {e}")),
                }
            })
        };
        let s = save.clone();
        combo.connect_selected_notify(move |_| s());
        entry.connect_apply(move |_| save());
        // A checking run picks a choice and types changes, as a click would
        // (LOBBY_SNAPSHOT_CONTROLLER=<0|1|2>[:<changes>]); saved to the library it reads.
        if let Some(pick) = std::env::var("LOBBY_SNAPSHOT_CONTROLLER").ok().filter(|_| std::env::var_os("LOBBY_SNAPSHOT").is_some()) {
            let (combo, entry) = (combo.clone(), entry.clone());
            glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || {
                let (choice, changes) = pick.split_once(':').unwrap_or((&pick, ""));
                if !changes.is_empty() {
                    entry.set_text(changes);
                }
                let choice = choice.parse().unwrap_or(0);
                if combo.selected() == choice {
                    entry.emit_by_name::<()>("apply", &[]);
                } else {
                    combo.set_selected(choice);
                }
            });
        }
        // Controller code that crashes under Wine (looked for in the background: it reads the
        // whole .exe the first time): the game never sees the controller, so say this is the way.
        if unsupported.is_none() {
            if let Some(exe) = launch::proton_program(game, plan) {
                let group = group.clone();
                glib::spawn_future_local(async move {
                    if let Ok(Some(version)) = gio::spawn_blocking(move || pad_keys::crashes_with_pad(&exe)).await {
                        group.set_description(Some(&format!("This game's controller code (gilrs {version}) crashes under Proton once a controller is connected, so Lobby keeps the controller hidden from it. To play it with a controller, turn this on: the controller then presses keys, and the right stick moves the mouse. Arrow keys suit menus and 2D games, WASD and mouse 3D ones.")));
                    }
                });
            }
        }
        // Steam's games and the like: only why, as Proton's group does (a layout set before
        // still shows, so it can be turned off).
        if unsupported.is_none() || game.controller.is_some() {
            group.add(&combo);
            group.add(&buttons);
            group.add(&entry);
        }
        group
    }

    /// Launch options on a game's page: what's added to its command when Lobby starts it.
    /// The Proton a game starts with: as it was set up, or one of Steam's picked here. A pick
    /// that may break its Wine setup is asked about first; its saves are backed up before.
    fn proton_group(self: &Rc<Self>, game: &Game, plan: &Plan) -> adw::PreferencesGroup {
        let locked = launch::proton_locked(game, plan, &self.lib.borrow().games);
        let (own, prefix) = launch::proton_and_prefix(game, plan);
        let help = locked.clone().unwrap_or_else(|| "Any Proton Steam has, its own and GE-Proton's. Used from Play and from its app-menu and desktop shortcuts.".into());
        let group = adw::PreferencesGroup::builder().title("Proton").description(glib::markup_escape_text(&help)).build();
        if locked.is_some() {
            // Shared with other games (Heroic's shared prefix): a copy of its own frees it.
            let shares = crate::stores::installed_in(game).is_some_and(|(s, id)| crate::stores::wine_setup(s, &id).is_some()) && !crate::import::sharing(game, &self.lib.borrow().games).1.is_empty();
            if shares {
                let row = adw::ActionRow::builder().title("Its own Windows setup").subtitle("A copy of the shared one, with its settings and saves, used only by this game: then any Proton can be picked for it. The other games keep the shared one.").subtitle_lines(0).build();
                let button = gtk::Button::builder().label("Give it its own").valign(gtk::Align::Center).build();
                row.add_suffix(&button);
                group.add(&row);
                let (u, game) = (self.clone(), game.clone());
                button.connect_clicked(move |button| {
                    button.set_sensitive(false);
                    let (u, g, all) = (u.clone(), game.clone(), u.lib.borrow().games.clone());
                    glib::spawn_future_local(async move {
                        let name = g.name.clone();
                        match gio::spawn_blocking(move || crate::import::own_prefix(&g, &all)).await.unwrap_or_else(|_| Err("It stopped with an error.".into())) {
                            Ok(_) => u.toast(&format!("{name} has its own Windows setup now: open its page again to pick its Proton.")),
                            Err(e) => u.alert(&format!("{name} couldn't get its own Windows setup"), &e),
                        }
                        u.rescan();
                    });
                });
            }
            return group;
        }
        let mut choices: Vec<Option<std::path::PathBuf>> = vec![None];
        choices.extend(launch::protons().into_iter().map(|(_, d)| Some(d)));
        // Picked, then removed: still listed, so the page says so.
        let missing = game.proton.clone().filter(|p| !choices.contains(&Some(p.clone())));
        if missing.is_some() {
            choices.push(missing.clone());
        }
        let own_name = own.as_deref().map_or_else(|| "the one gamefix picks".to_string(), launch::proton_name);
        let names: Vec<String> = choices
            .iter()
            .map(|c| match c {
                None => "As it was set up".to_string(),
                Some(d) if Some(d) == missing.as_ref() => format!("{} (not installed any more)", launch::proton_name(d)),
                Some(d) => launch::proton_name(d),
            })
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let selected = choices.iter().position(|c| *c == game.proton).unwrap_or(0) as u32;
        let combo = adw::ComboRow::builder().title("Starts with").model(&gtk::StringList::new(&names)).selected(selected).subtitle(format!("It was set up with {own_name}.")).build();
        if missing.is_some() {
            combo.set_subtitle("Pick another: Play won't start it with a Proton that's gone.");
        }
        group.add(&combo);
        let (last, reverting) = (Rc::new(Cell::new(selected)), Rc::new(Cell::new(false)));
        let (u, game) = (self.clone(), game.clone());
        combo.connect_selected_notify(move |combo| {
            let i = combo.selected();
            if reverting.get() || i == last.get() {
                return;
            }
            let Some(to) = choices.get(i as usize).cloned() else { return };
            let apply = {
                let (u, game, last) = (u.clone(), game.clone(), last.clone());
                move |to: Option<std::path::PathBuf>| {
                    last.set(i);
                    let saved = u.change_lib(|lib| {
                        if let Some(g) = lib.get_mut(&game.id) {
                            g.proton = to.clone();
                        }
                    });
                    if let Err(e) = saved {
                        u.toast(&format!("Couldn't save the library: {e}"));
                        return;
                    }
                    u.toast(&match &to {
                        None => format!("{} starts with the Proton it was set up with.", game.name),
                        Some(d) => format!("{} starts with {} from now on.", game.name, launch::proton_name(d)),
                    });
                    let g = game.clone();
                    gio::spawn_blocking(move || {
                        if let Err(e) = crate::backups::take(&g, "before changing its Proton") {
                            crate::log::line(&format!("saves not backed up: {}: {e}", g.name));
                        }
                    });
                }
            };
            let Some(risk) = to.as_deref().and_then(|t| launch::proton_change_risk(prefix.as_deref(), t)) else {
                apply(to);
                return;
            };
            let dialog = adw::AlertDialog::new(Some(&format!("Start {} with {}?", game.name, to.as_deref().map(launch::proton_name).unwrap_or_default())), Some(&format!("{risk} Lobby backs up its saves first.")));
            dialog.add_response("cancel", "Cancel");
            dialog.add_response("change", "Change");
            dialog.set_response_appearance("change", adw::ResponseAppearance::Destructive);
            dialog.set_close_response("cancel");
            let (combo, last, reverting) = (combo.clone(), last.clone(), reverting.clone());
            dialog.connect_response(None, move |_, response| {
                if response == "change" {
                    apply(to.clone());
                } else {
                    reverting.set(true);
                    combo.set_selected(last.get());
                    reverting.set(false);
                }
            });
            dialog.present(Some(&u.window));
        });
        group
    }

    fn options_group(self: &Rc<Self>, game: &Game, plan: &Plan) -> adw::PreferencesGroup {
        let unsupported = launch::options_unsupported(plan);
        let help = unsupported.clone().unwrap_or_else(|| "Added after the game's program, like -dx11 -windowed. Variables go before %command%: PROTON_LOG=1 %command% -dx11. Used from Play, and from its app-menu and desktop shortcuts.".into());
        let group = adw::PreferencesGroup::builder().title("Launch options").description(glib::markup_escape_text(&help)).build();
        let row = adw::EntryRow::builder().title("Options").text(game.launch_options.as_deref().unwrap_or_default()).show_apply_button(true).sensitive(unsupported.is_none()).build();
        let (u, id) = (self.clone(), game.id.clone());
        row.connect_apply(move |row| {
            let text = row.text().trim().to_string();
            if let Err(e) = launch::parse_options(&text) {
                u.alert("Those launch options can't be used", &e);
                return;
            }
            let saved = u.change_lib(|lib| {
                if let Some(g) = lib.get_mut(&id) {
                    g.launch_options = (!text.is_empty()).then_some(text.clone());
                }
            });
            match saved {
                Ok(()) => u.toast(if text.is_empty() { "Launch options cleared." } else { "Launch options saved: Play uses them." }),
                Err(e) => u.toast(&format!("Couldn't save the library: {e}")),
            }
        });
        group.add(&row);
        group
    }

    /// Protection on a game's page: its level, internet, and (isolated) the folders it may use.
    fn protection_group(self: &Rc<Self>, game: &Game, plan: &Plan) -> gtk::Box {
        use crate::sandbox::{self, Level};
        let unsupported = launch::protection_unsupported(plan);
        let help = unsupported.clone().unwrap_or_else(|| "What the game can reach when it starts: from Play, and from its app-menu and desktop shortcuts too (not from a shortcut in Steam's library).".into());
        let level = sandbox::level(game);
        let group = adw::PreferencesGroup::builder().title("Protection").description(glib::markup_escape_text(&help)).build();
        let names: Vec<&str> = Level::ALL.iter().map(|l| l.name()).collect();
        let combo = adw::ComboRow::builder()
            .title("Level")
            .model(&gtk::StringList::new(&names))
            .selected(Level::ALL.iter().position(|l| *l == level).unwrap_or(0) as u32)
            .subtitle(level.describe())
            .subtitle_lines(0)
            .build();
        let internet = adw::SwitchRow::builder()
            .title("Internet")
            .subtitle("When off, it can't reach the internet or your network.")
            .active(sandbox::internet(game))
            .sensitive(level != Level::Off)
            .build();
        let store = adw::SwitchRow::builder()
            .title("Saved sign-ins")
            .subtitle("Lets it keep sign-ins in your password store, so it stays signed in (Minecraft's launcher needs this). It can then read the other passwords saved there too.")
            .subtitle_lines(0)
            .active(game.protection.password_store)
            .sensitive(level != Level::Off)
            .build();
        if unsupported.is_none() {
            group.add(&combo);
            group.add(&internet);
            group.add(&store);
        }

        let add = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text("Share a folder with it").valign(gtk::Align::Center).build();
        add.add_css_class("flat");
        let folders = adw::PreferencesGroup::builder()
            .title("Folders it can use")
            .description("Isolated, it sees only its own folder and these (a mods folder, say).")
            .header_suffix(&add)
            .visible(unsupported.is_none() && level == Level::Isolated)
            .build();
        let (u, id, list) = (self.clone(), game.id.clone(), folders.clone());
        let add_row: Rc<dyn Fn(std::path::PathBuf)> = Rc::new(move |folder| {
            let row = adw::ActionRow::builder().use_markup(false).title(folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).subtitle(folder.display().to_string()).build();
            let remove = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text("Stop sharing it").valign(gtk::Align::Center).build();
            remove.add_css_class("flat");
            let (u, id, l, r) = (u.clone(), id.clone(), list.clone(), row.clone());
            remove.connect_clicked(move |_| {
                u.change_protection(&id, |p| p.folders.retain(|f| *f != folder));
                l.remove(&r);
            });
            row.add_suffix(&remove);
            list.add(&row);
        });
        for f in &game.protection.folders {
            add_row(f.clone());
        }
        let (u, id) = (self.clone(), game.id.clone());
        add.connect_clicked(move |_| {
            let chooser = gtk::FileDialog::builder().title("A folder the game can use").build();
            let (u, id, add_row) = (u.clone(), id.clone(), add_row.clone());
            chooser.select_folder(Some(&u.window.clone()), gio::Cancellable::NONE, move |r| {
                let Some(path) = r.ok().and_then(|f| f.path()) else { return };
                let path = std::fs::canonicalize(&path).unwrap_or(path);
                let mut added = false;
                u.change_protection(&id, |p| {
                    if !p.folders.contains(&path) {
                        p.folders.push(path.clone());
                        added = true;
                    }
                });
                if added {
                    add_row(path);
                }
            });
        });

        let (u, id, net, list, keys) = (self.clone(), game.id.clone(), internet.clone(), folders.clone(), store.clone());
        combo.connect_selected_notify(move |row| {
            let level = Level::ALL[row.selected() as usize];
            row.set_subtitle(level.describe());
            net.set_sensitive(level != Level::Off);
            keys.set_sensitive(level != Level::Off);
            list.set_visible(level == Level::Isolated);
            u.change_protection(&id, |p| p.choose(level));
            // Internet not chosen yet: the new level's default (off when isolated).
            if u.game(&id).is_some_and(|g| g.protection.internet.is_none()) {
                net.set_active(level != Level::Isolated);
            }
        });
        let (u, id) = (self.clone(), game.id.clone());
        internet.connect_active_notify(move |row| {
            let on = row.is_active();
            u.change_protection(&id, |p| p.internet = Some(on));
        });
        let (u, id) = (self.clone(), game.id.clone());
        store.connect_active_notify(move |row| {
            let on = row.is_active();
            u.change_protection(&id, |p| p.password_store = on);
            u.toast(if on { "From the next Play it can keep sign-ins in your password store." } else { "From the next Play it can't reach your password store." });
        });
        // A checking run flips it as a click would (LOBBY_SNAPSHOT_PASSWORD_STORE=on|off).
        if let Ok(want) = std::env::var("LOBBY_SNAPSHOT_PASSWORD_STORE").map(|w| w == "on") {
            let store = store.clone();
            glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || store.set_active(want));
        }

        let both = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(24).build();
        both.append(&group);
        both.append(&folders);
        both
    }

    fn change_protection(&self, id: &str, change: impl FnOnce(&mut crate::sandbox::Protection)) {
        let saved = self.change_lib(|lib| {
            if let Some(g) = lib.get_mut(id) {
                change(&mut g.protection);
            }
        });
        if let Err(e) = saved {
            self.toast(&format!("Couldn't save the library: {e}"));
        }
        self.sync_shortcut(id);
    }

    /// The game's app-menu shortcut made to start it as Play does (in the background: gamefix
    /// rebuilds the menu).
    fn sync_shortcut(&self, id: &str) {
        if let Some(game) = self.game(id) {
            gio::spawn_blocking(move || {
                if let Err(e) = crate::sandbox::sync_shortcut(&game) {
                    crate::log::line(&format!("protection: {}'s app-menu entry: {e}", game.name));
                }
            });
        }
    }

    /// Saves the user's cover for a game (None: back to the one found), and shows it.
    fn set_cover(self: &Rc<Self>, id: &str, cover: Option<String>, details: &adw::Dialog) {
        let saved = self.change_lib(|lib| {
            if let Some(g) = lib.get_mut(id) {
                g.chosen_cover = cover;
            }
        });
        if let Err(e) = saved {
            self.toast(&format!("Couldn't save the library: {e}"));
        }
        self.fill();
        details.close();
        self.details(id);
    }

    /// Covers to pick from: the user's own games, Steam's and itch.io's search results for a
    /// name (the game's at first), an image file, or back to the automatic one.
    fn choose_cover(self: &Rc<Self>, id: &str, details: &adw::Dialog) {
        let Some(game) = self.game(id) else { return };
        let search = gtk::SearchEntry::builder().text(&game.name).hexpand(true).build();
        let file = gtk::Button::builder().label("Image file…").build();
        let auto = gtk::Button::builder().label("Automatic").tooltip_text("The cover lobby found by itself").sensitive(game.chosen_cover.is_some()).build();
        let bar = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).margin_start(12).margin_end(12).margin_bottom(6).build();
        bar.append(&search);
        bar.append(&file);
        bar.append(&auto);

        let flow = gtk::FlowBox::builder().valign(gtk::Align::Start).homogeneous(true).min_children_per_line(2).max_children_per_line(8).column_spacing(12).row_spacing(12).selection_mode(gtk::SelectionMode::None).activate_on_single_click(true).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).build();
        let stack = gtk::Stack::new();
        let spinner = gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
        stack.add_named(&spinner, Some("searching"));
        stack.add_named(&gtk::ScrolledWindow::builder().child(&flow).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build(), Some("results"));
        stack.add_named(&adw::StatusPage::builder().icon_name("edit-find-symbolic").title("No covers found").description("Try another name, or pick an image file.").build(), Some("none"));

        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.add_top_bar(&bar);
        view.set_content(Some(&stack));
        let picker = adw::Dialog::builder().title(format!("Cover for {}", game.name)).content_width(820).content_height(640).child(&view).build();

        // Each search's results, in the order the searches were made: a slow one can't
        // overwrite a newer one's.
        let searches = Rc::new(Cell::new(0u32));
        // The covers shown, in the grid's order.
        let shown: Rc<RefCell<Vec<String>>> = Rc::default();
        let (u, p, d, i, sh) = (self.clone(), picker.clone(), details.clone(), id.to_string(), shown.clone());
        flow.connect_child_activated(move |_, child| {
            let cover = sh.borrow().get(child.index() as usize).cloned();
            if let Some(cover) = cover {
                p.close();
                u.set_cover(&i, Some(cover), &d);
            }
        });
        let run = {
            let (flow, stack, searches, shown) = (flow.clone(), stack.clone(), searches.clone(), shown.clone());
            move |query: String| {
                let n = searches.get() + 1;
                searches.set(n);
                stack.set_visible_child_name("searching");
                let (flow, stack, searches, shown) = (flow.clone(), stack.clone(), searches.clone(), shown.clone());
                glib::spawn_future_local(async move {
                    let found = gio::spawn_blocking(move || crate::artwork::candidates(&query)).await.unwrap_or_default();
                    if searches.get() != n {
                        return;
                    }
                    flow.remove_all();
                    for c in &found {
                        flow.append(&candidate_card(c));
                    }
                    stack.set_visible_child_name(if found.is_empty() { "none" } else { "results" });
                    *shown.borrow_mut() = found.into_iter().map(|c| c.cover).collect();
                });
            }
        };
        run(game.name.clone());
        let r = run.clone();
        search.connect_activate(move |s| r(s.text().to_string()));

        let (u, p, d, i) = (self.clone(), picker.clone(), details.clone(), id.to_string());
        auto.connect_clicked(move |_| {
            p.close();
            u.set_cover(&i, None, &d);
        });
        let (u, p, d, i) = (self.clone(), picker.clone(), details.clone(), id.to_string());
        // The file chooser opens in the game's folder: its own pictures are the likeliest pick.
        let folder = game.folder().map(Path::to_path_buf).or_else(|| game.program().and_then(Path::parent).map(Path::to_path_buf));
        file.connect_clicked(move |_| {
            let filter = gtk::FileFilter::new();
            filter.add_mime_type("image/*");
            filter.set_name(Some("Images"));
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let chooser = gtk::FileDialog::builder().title("Choose a cover").filters(&filters).modal(true).build();
            if let Some(folder) = folder.as_ref().filter(|f| f.is_dir()) {
                chooser.set_initial_folder(Some(&gio::File::for_path(folder)));
            }
            let (u, p, d, i) = (u.clone(), p.clone(), d.clone(), i.clone());
            chooser.open(Some(&u.window.clone()), gio::Cancellable::NONE, move |result| {
                let Some(path) = result.ok().and_then(|f| f.path()) else { return };
                if !covers::readable(&path) {
                    u.toast("Lobby can't show that kind of image. Try a PNG, JPEG, WebP, GIF, BMP or ICO file.");
                    return;
                }
                // A copy of its own, so the cover stays if the file is moved or deleted.
                let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "img".into());
                let kept = store::dir().join("covers").join(format!("{i}.{ext}"));
                let saved = std::fs::create_dir_all(kept.parent().unwrap()).and_then(|_| std::fs::copy(&path, &kept));
                match saved {
                    Ok(_) => {
                        p.close();
                        u.set_cover(&i, Some(kept.display().to_string()), &d);
                    }
                    Err(e) => u.toast(&format!("Couldn't use that image: {e}")),
                }
            });
        });
        picker.present(Some(&self.window));
    }
}

/// A cover to pick in the cover picker: the art, its title and where it's from.
fn candidate_card(c: &crate::artwork::Candidate) -> gtk::FlowBoxChild {
    let overlay = gtk::Overlay::builder().width_request(120).height_request(180).overflow(gtk::Overflow::Hidden).halign(gtk::Align::Center).build();
    overlay.add_css_class("cover");
    let back = gtk::Box::new(gtk::Orientation::Vertical, 0);
    back.add_css_class("cover-placeholder");
    back.add_css_class("tint-5");
    overlay.set_child(Some(&back));
    add_cover(&overlay, &c.cover, 120, 180);
    let title = gtk::Label::builder().label(&c.title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(1).build();
    title.add_css_class("caption-heading");
    let from = gtk::Label::builder().label(&c.from).xalign(0.0).build();
    from.add_css_class("dim-label");
    from.add_css_class("caption");
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).width_request(120).halign(gtk::Align::Center).build();
    body.append(&overlay);
    body.append(&title);
    body.append(&from);
    gtk::FlowBoxChild::builder().child(&body).tooltip_text(format!("{} ({})", c.title, c.from)).build()
}

/// Runs the store search's JavaScript in the (signed-in) page and returns what it returned.
async fn search_store(web: &webkit6::WebView, js: &str) -> Option<String> {
    let answer: Rc<RefCell<Option<Option<String>>>> = Rc::default();
    let a = answer.clone();
    web.call_async_javascript_function(js, None, None, None, gio::Cancellable::NONE, move |r| {
        *a.borrow_mut() = Some(r.ok().map(|v| v.to_str().to_string()));
    });
    // Up to 20 s.
    for _ in 0..200 {
        if let Some(got) = answer.borrow_mut().take() {
            return got;
        }
        glib::timeout_future(std::time::Duration::from_millis(100)).await;
    }
    None
}

/// Opens the next store page lobby couldn't put in the checkout (the user presses Get and
/// places the order there); with none left, the window closes.
fn open_next_page(web: &webkit6::WebView, pages: &Rc<RefCell<Vec<String>>>, status: &gtk::Label, next: &gtk::Button, dialog: &adw::Dialog) {
    let page = {
        let mut p = pages.borrow_mut();
        (!p.is_empty()).then(|| p.remove(0))
    };
    match page {
        Some(url) => {
            status.set_label("Lobby couldn't put this one in the checkout: press Get on its page");
            next.set_label(if pages.borrow().is_empty() { "Done" } else { "Next game" });
            next.set_visible(true);
            web.load_uri(&url);
        }
        None => {
            dialog.close();
        }
    }
}

/// Put in every page of a claim window: tells Lobby (the `lobby` message handler) each request
/// the page makes that's refused (400 and up), with the start of the answer. Not those that
/// never got an answer: leaving a page cuts off a dozen of them every time.
/// Addresses go without their query (it can hold codes).
const TELL_FAILED_REQUESTS: &str = r#"(() => {
  const tell = (m) => { try { window.webkit.messageHandlers.lobby.postMessage(String(m)); } catch (e) {} };
  const short = (s) => String(s).replace(/\s+/g, ' ').slice(0, 400);
  const bare = (u) => String(u).split('?')[0];
  const f = window.fetch;
  if (f) window.fetch = function (input, init) {
    const url = bare((input && input.url) || input);
    return f.apply(this, arguments).then((r) => {
      if (r.status >= 400) r.clone().text().then((t) => tell(r.status + ' ' + url + ' ' + short(t)), () => tell(r.status + ' ' + url));
      return r;
    });
  };
  const open = XMLHttpRequest.prototype.open, send = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.open = function (m, u) { this.lobbyUrl = bare(u); return open.apply(this, arguments); };
  XMLHttpRequest.prototype.send = function () {
    this.addEventListener('loadend', () => {
      if (this.status >= 400) {
        let t = ''; try { t = this.responseText || ''; } catch (e) {}
        tell(this.status + ' ' + this.lobbyUrl + ' ' + short(t));
      }
    });
    return send.apply(this, arguments);
  };
})();"#;

/// Watches the checkout (reading the page, pressing nothing): once Epic's order button
/// ("Add to library", "Place order") has been there and is gone, the order was most likely
/// placed (Epic's checkout then goes blank: it's made for Epic's launcher, which closes it),
/// so the Epic library is checked; with every game in it, the window says so and goes on to
/// any store pages left, or closes. A captcha over the button doesn't fool it: the library
/// decides.
fn watch_for_thanks(web: &webkit6::WebView, pages: &Rc<RefCell<Vec<String>>>, status: &gtk::Label, next: &gtk::Button, dialog: &adw::Dialog, games: Vec<crate::free::FreeGame>) {
    // 0: no order button seen yet, 1: seen, 2: checking the library, 3: done.
    let state = Rc::new(Cell::new(0u8));
    let (web, pages, status, next, dialog) = (web.clone(), pages.clone(), status.clone(), next.clone(), dialog.clone());
    let asking = status.label().to_string();
    glib::timeout_add_local(std::time::Duration::from_millis(1500), move || {
        if dialog.root().is_none() || state.get() == 3 {
            return glib::ControlFlow::Break;
        }
        if state.get() == 2 {
            return glib::ControlFlow::Continue;
        }
        let (state, pages, status, next, dialog, w, games, asking) = (state.clone(), pages.clone(), status.clone(), next.clone(), dialog.clone(), web.clone(), games.clone(), asking.clone());
        web.evaluate_javascript("document.body ? document.body.innerText : ''", None, None, gio::Cancellable::NONE, move |r| {
            let shown = r.map(|v| v.to_str().to_string()).unwrap_or_default();
            let text = shown.to_lowercase();
            let button = crate::free::order_button(&text);
            match state.get() {
                0 if button => {
                    crate::log::line("claim: the checkout's order button is up");
                    state.set(1);
                }
                1 if !button || crate::free::order_done(&text) => {
                    crate::log::line("claim: the order button went: checking the Epic library");
                    state.set(2);
                    status.set_label("Checking your Epic library…");
                    glib::spawn_future_local(async move {
                        let owned = gio::spawn_blocking(|| crate::stores::Store::Epic.refresh_owned().map(|_| crate::stores::epic::owned_items())).await;
                        let all = matches!(&owned, Ok(Ok(items)) if games.iter().all(|g| crate::free::owned(g, items)));
                        if all {
                            crate::log::line("claim: every game is in the library");
                            state.set(3);
                            status.set_label(&format!("Added to your Epic library: {}", games.iter().map(|g| g.title.as_str()).collect::<Vec<_>>().join(", ")));
                            glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || open_next_page(&w, &pages, &status, &next, &dialog));
                        } else {
                            crate::log::line(&format!("claim: not in the library yet: watching on. The page says: {}", shown.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(600).collect::<String>()));
                            state.set(1);
                            status.set_label(&asking);
                        }
                    });
                }
                _ => {}
            }
        });
        glib::ControlFlow::Continue
    });
}

/// "today", "yesterday", "3 days ago", or the date.
fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn when(t: u64) -> String {
    let days = store::now().saturating_sub(t) / 86_400;
    match days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        d if d < 30 => format!("{d} days ago"),
        _ => glib::DateTime::from_unix_local(t as i64).ok().and_then(|d| d.format("%-d %B %Y").ok()).map_or_else(String::new, |s| s.to_string()),
    }
}

/// A web picture of a game being played. Its place is kept free until it's here: the page doesn't
/// grow once it's open.
fn screenshot(url: String) -> gtk::Picture {
    let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).halign(gtk::Align::Start).height_request(230).margin_top(12).overflow(gtk::Overflow::Hidden).alternative_text("Screenshot").build();
    picture.add_css_class("screenshot");
    let p = picture.clone();
    glib::spawn_future_local(async move {
        let file = gio::spawn_blocking(move || crate::covers::web_copy(&url)).await.ok().flatten();
        match file.and_then(|f| gdk::Texture::from_filename(f).ok()) {
            Some(t) => {
                p.set_width_request((230 * t.width() / t.height().max(1)).min(430));
                p.set_paintable(Some(&t));
            }
            None => p.set_visible(false),
        }
    });
    picture
}

/// The cover, or a tinted placeholder with the game's name (and icon, if it has one).
fn cover_widget(g: &Game, width: i32, height: i32) -> gtk::Overlay {
    let overlay = gtk::Overlay::builder().width_request(width).height_request(height).overflow(gtk::Overflow::Hidden).halign(gtk::Align::Center).build();
    overlay.add_css_class("cover");
    let placeholder = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).valign(gtk::Align::Fill).build();
    placeholder.add_css_class("cover-placeholder");
    let tint = g.name.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 6;
    placeholder.add_css_class(&format!("tint-{tint}"));
    let inner = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).valign(gtk::Align::Center).vexpand(true).margin_start(14).margin_end(14).build();
    let label = gtk::Label::builder().label(&g.name).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).lines(5).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(8).build();
    label.add_css_class("cover-name");
    inner.append(&label);
    placeholder.append(&inner);
    overlay.set_child(Some(&placeholder));
    // Reading an icon takes memory too: only for a card that shows it.
    let icon = g.icon().map(|i| i.to_owned());
    let show_icon = move || {
        if let Some(icon) = icon {
            let image = gtk::Image::from_file(icon);
            image.set_pixel_size(64);
            inner.prepend(&image);
        }
    };
    match g.cover() {
        Some(cover) => add_cover_or(&overlay, cover, width, height, Some(Box::new(show_icon))),
        None => show_icon(),
    }
    overlay
}

/// The cover over what's under it, once it's near the screen. Both pictures are made at once, so
/// overlays added after (Play) stay on top. A cover wider than the card (itch.io's are 315x250)
/// is shown whole over a blurred copy of itself.
fn add_cover(overlay: &gtk::Overlay, cover: &str, width: i32, height: i32) {
    add_cover_or(overlay, cover, width, height, None);
}

fn add_cover_or(overlay: &gtk::Overlay, cover: &str, width: i32, height: i32, unreadable: Option<Box<dyn FnOnce()>>) {
    let backdrop = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).visible(false).build();
    backdrop.add_css_class("cover-backdrop");
    let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).visible(false).build();
    overlay.add_overlay(&backdrop);
    overlay.add_overlay(&picture);
    covers::show(overlay, backdrop, picture, cover, width as f64 / height as f64, unreadable);
}

/// What to run off the main thread (a drive may have to wake up): the ids of the downloads
/// still coming. LOBBY_SNAPSHOT_DOWNLOADING=<id> marks one for a render.
fn still_downloading(games: &[Game]) -> impl FnOnce() -> std::collections::HashSet<String> + Send + 'static {
    let games: Vec<Game> = games.iter().filter(|g| g.kind == Kind::Download && !g.gone && !g.missing).cloned().collect();
    move || crate::log::timed_cpu(&format!("downloads still coming, of {}", games.len()), || crate::install::still_coming(&games)).into_iter().chain(std::env::var("LOBBY_SNAPSHOT_DOWNLOADING")).collect()
}

/// A game only in a Steam library Steam doesn't use (not installed in Steam's own): that copy's
/// folder and Steam's id for it.
fn stray_steam_copy(game: &Game) -> Option<(std::path::PathBuf, u32)> {
    if game.entries.iter().any(|e| e.source == Source::Steam && e.kind != Kind::Owned) {
        return None;
    }
    let e = game.entries.iter().find(|e| e.source == Source::SteamElsewhere)?;
    Some((e.folder.clone()?, e.keys.iter().find_map(|k| if let Key::SteamApp(id) = k { Some(*id) } else { None })?))
}

/// What a card says under the name: where the game came from, in a word or two.
fn origin(g: &Game) -> String {
    if g.kind == Kind::WrongSystem {
        return g.entries.iter().find_map(|e| e.note.clone()).unwrap_or_else(|| "For another system".into());
    }
    if g.kind == Kind::Download {
        return "Not installed yet".into();
    }
    if let Some(app) = crate::sources::apps::wanted(g) {
        return format!("Free · plays in {}", app.app);
    }
    if crate::sources::flash::flashpoint_id(g).is_some() {
        return "Flash · Flashpoint".into();
    }
    if g.kind == Kind::Owned {
        let store = if crate::install::steam_owned(g).is_some() { "Steam" } else { crate::install::owned_in(g).map_or("A store", |(s, _)| s.name()) };
        return format!("{store} · not installed");
    }
    // A store's game is labelled with the store's name, taken over or not.
    let store = g.entries.iter().any(|e| matches!(e.source, Source::Steam | Source::SteamElsewhere | Source::Epic | Source::Gog | Source::Amazon | Source::Heroic));
    if g.entries.iter().any(|e| e.source == Source::Lobby) && !store {
        return "Lobby".into();
    }
    if g.unknown_to_launchers() && !store {
        return if g.entries.iter().any(|e| e.source == Source::Itch) { "itch.io · on your drive".into() } else { "On your drive".into() };
    }
    let s = g.sources();
    // A Flatpak app's own entry, which Flatpak keeps in its folder of exported entries.
    let flatpak = g.entries.iter().filter(|e| e.source == Source::AppMenu).flat_map(|e| e.keys.iter()).any(|k| matches!(k, Key::Desktop(p) if p.components().any(|c| c.as_os_str() == "flatpak")));
    let label = |src: Source| match src {
        Source::Steam => "Steam",
        Source::SteamElsewhere => "Steam (not added)",
        Source::Epic => "Epic",
        Source::Gog => "GOG",
        Source::Amazon => "Amazon",
        Source::Heroic => "Heroic",
        Source::Lobby => "Lobby",
        Source::Lutris => "Lutris",
        Source::Faugus => "Faugus",
        Source::Itch => "itch.io",
        Source::Artwork => "On your drive",
        Source::SteamShortcut => "Steam shortcut",
        Source::AppMenu if flatpak => "Flatpak",
        Source::Gamefix | Source::AppMenu => "App menu",
        Source::Prefix | Source::Folder => "On your drive",
    };
    // Found artwork says nothing about where the game is.
    s.iter().find(|&&src| src != Source::Artwork).or(s.first()).map(|&src| label(src).to_string()).unwrap_or_default()
}

fn flashpoint_ids() -> Vec<String> {
    crate::flashpoint::kept().into_iter().map(|k| k.id).collect()
}

fn card(ui: &Rc<Ui>, g: &Game) -> gtk::FlowBoxChild {
    let cover = cover_widget(g, 180, 270);
    // Play, or Install for a download (Play gets a Flash game of Flashpoint's first).
    let flash = crate::sources::flash::in_flashpoint(g).is_some();
    let download = matches!(g.kind, Kind::Download | Kind::Owned) && !flash;
    let (icon, tip) = if download { ("folder-download-symbolic", format!("Install {}", g.name)) } else { ("media-playback-start-symbolic", format!("Play {}", g.name)) };
    let play = gtk::Button::builder().icon_name(icon).tooltip_text(tip).halign(gtk::Align::End).valign(gtk::Align::End).margin_end(10).margin_bottom(10).build();
    play.add_css_class("circular");
    play.add_css_class("suggested-action");
    play.add_css_class("play-button");
    if g.kind == Kind::WrongSystem {
        play.set_visible(false);
    }
    if ui.downloading.borrow().contains(&g.id) {
        play.set_visible(false);
        let badge = gtk::Label::builder().label("Still downloading").halign(gtk::Align::Start).valign(gtk::Align::Start).margin_start(10).margin_top(10).tooltip_text("Install works once it's finished").build();
        badge.add_css_class("update-badge");
        cover.add_overlay(&badge);
    }
    let u = ui.clone();
    let id = g.id.clone();
    play.connect_clicked(move |_| if download { u.install(&id) } else { u.play_or_stop(&id) });
    // Running: a badge, and Stop in place of Play (`Ui::show_running`).
    let running_badge = (!download).then(|| {
        let b = gtk::Label::builder().label("Running").halign(gtk::Align::Start).valign(gtk::Align::End).margin_start(10).margin_bottom(14).visible(false).build();
        b.add_css_class("running-badge");
        cover.add_overlay(&b);
        b.upcast::<gtk::Widget>()
    });
    if !download {
        ui.run_widgets.borrow_mut().push((g.id.clone(), running_badge, play.downgrade(), false));
    }
    cover.add_overlay(&play);
    if ui.is_installing(&g.id) {
        play.set_visible(false);
        let bar = gtk::ProgressBar::builder().show_text(true).text(ui.installing.borrow().iter().find(|(i, ..)| *i == g.id).map_or("", |(_, _, what)| *what)).valign(gtk::Align::End).margin_start(10).margin_end(10).margin_bottom(10).build();
        bar.add_css_class("install-progress");
        cover.add_overlay(&bar);
        ui.bars.borrow_mut().push((g.id.clone(), bar));
    }
    if g.favourite {
        let star = gtk::Image::builder().icon_name("starred-symbolic").halign(gtk::Align::End).valign(gtk::Align::Start).margin_end(10).margin_top(10).tooltip_text("A favourite").build();
        star.add_css_class("favourite-badge");
        cover.add_overlay(&star);
    }
    let just_installed = ui.is_just_installed(&g.id);
    if g.update().is_some() && !just_installed {
        let badge = gtk::Label::builder().label("Update").halign(gtk::Align::Start).valign(gtk::Align::Start).margin_start(10).margin_top(10).tooltip_text("A newer version is ready to download: open the game's page").build();
        badge.add_css_class("update-badge");
        cover.add_overlay(&badge);
    }
    if just_installed {
        let badge = gtk::Label::builder().label("Installed").halign(gtk::Align::Start).valign(gtk::Align::Start).margin_start(10).margin_top(10).build();
        badge.add_css_class("installed-badge");
        cover.add_overlay(&badge);
        if let Some((_, badges)) = ui.just_installed.borrow_mut().as_mut() {
            badges.push(badge.upcast());
        }
    }

    // Up to two lines before it's cut ("A Game About Feeding A Black Hole"); the whole name
    // is the card's tooltip.
    let name = gtk::Label::builder().label(&g.name).xalign(0.0).yalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(1).hexpand(true).build();
    name.add_css_class("card-name");
    let from = gtk::Label::builder().label(origin(g)).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(1).hexpand(true).build();
    from.add_css_class("dim-label");
    from.add_css_class("caption");
    // What it's sorted by (when not by name): "3 days ago", "12 h", "4.2 GB".
    let text = ui.facts.borrow().get(&g.id).and_then(|f| f.text(ui.sort.get()));
    let value = gtk::Label::builder().label(text.as_deref().unwrap_or_default()).visible(text.is_some()).xalign(1.0).build();
    value.add_css_class("dim-label");
    value.add_css_class("caption");
    ui.values.borrow_mut().push((g.id.clone(), value.clone()));
    let line = gtk::Box::builder().spacing(6).build();
    line.append(&from);
    line.append(&value);
    // At the top of its cell: a row's cards are as tall as its tallest (a two-line name), and
    // the cover must not grow to fill a shorter one's.
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).width_request(180).halign(gtk::Align::Center).valign(gtk::Align::Start).build();
    body.append(&cover);
    let words = words::Words::new(4);
    words.append(&name);
    words.append(&line);
    body.append(&words);
    // No wider than the cover: a long name made its card wider than the rest, and Continue
    // playing's cards unevenly spaced.
    let clamp = adw::Clamp::builder().child(&body).maximum_size(180).tightening_threshold(180).build();
    let child = gtk::FlowBoxChild::builder().child(&clamp).name(&g.id).tooltip_text(&g.name).build();
    child.add_css_class("game-card");
    if g.hidden {
        child.add_css_class("is-hidden");
    }
    // Right-click (or a long press): favourite, hide.
    let menu = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    let popover = gtk::Popover::builder().child(&menu).has_arrow(false).build();
    popover.set_parent(&child);
    for (label, action) in [(if g.favourite { "Remove from favourites" } else { "Add to favourites" }, 0), (if g.hidden { "Show again" } else { "Hide" }, 1)] {
        let b = gtk::Button::builder().label(label).build();
        b.add_css_class("flat");
        b.child().and_downcast::<gtk::Label>().inspect(|l| l.set_xalign(0.0));
        let (u, id, p) = (ui.clone(), g.id.clone(), popover.clone());
        b.connect_clicked(move |_| {
            p.popdown();
            // After the menu has closed: marking rebuilds the card it belongs to.
            let (u, id) = (u.clone(), id.clone());
            glib::idle_add_local_once(move || u.mark(&id, |g| if action == 0 { g.favourite = !g.favourite } else { g.hidden = !g.hidden }));
        });
        menu.append(&b);
    }
    let pop = popover.clone();
    let right = gtk::GestureClick::builder().button(3).build();
    right.connect_pressed(move |_, _, x, y| {
        pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pop.popup();
    });
    child.add_controller(right);
    let pop = popover.clone();
    let long = gtk::GestureLongPress::new();
    long.connect_pressed(move |_, x, y| {
        pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pop.popup();
    });
    child.add_controller(long);
    // The popover goes with the card.
    child.connect_destroy(move |_| popover.unparent());
    // (A Flash game of Flashpoint's is ready to play as it is.)
    if g.kind == Kind::Owned && !flash {
        child.add_css_class("not-installed");
    }
    if matches!(g.kind, Kind::Download | Kind::WrongSystem) {
        child.add_css_class("download");
    }
    if just_installed {
        child.add_css_class("just-installed");
    }
    child
}

/// The widget with this name inside `w` (the snapshot's way to press a button).
fn find_named(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    if w.widget_name() == name {
        return Some(w.clone());
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Some(found) = find_named(&c, name) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

/// The first widget of this type inside `w`.
fn find_type<T: IsA<gtk::Widget>>(w: &gtk::Widget) -> Option<T> {
    if let Some(t) = w.downcast_ref::<T>() {
        return Some(t.clone());
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Some(found) = find_type(&c) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

/// Where a game can go: each drive's games folder (its Games, else its top), and Lobby's games
/// folder at home; with the free room there and whether it's a Windows-format drive.
fn move_choices() -> Vec<(String, std::path::PathBuf, u64, bool)> {
    let user = std::env::var("USER").unwrap_or_default();
    let mounts = crate::drives::mounts();
    let mut out = Vec::new();
    let windows = |f: &Path| crate::drives::mount_of(f, &mounts).is_some_and(|m| m.windows_format());
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    if let Some(free) = crate::moving::free_space(&home.join("Games")).filter(|_| home.join("Games").is_dir()) {
        out.push(("Games in your home folder".to_string(), home.join("Games"), free, windows(&home.join("Games"))));
    }
    let mut drives: Vec<&crate::drives::Mount> = mounts.iter().filter(|m| m.point.parent() == Some(Path::new(&format!("/run/media/{user}")))).collect();
    drives.sort_by_key(|m| m.point.clone());
    drives.dedup_by_key(|m| m.point.clone());
    for m in drives {
        let name = m.point.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let folder = ["Games", "games"].iter().map(|g| m.point.join(g)).find(|g| g.is_dir()).unwrap_or_else(|| m.point.clone());
        if let Some(free) = crate::moving::free_space(&folder) {
            out.push((format!("The {name} drive"), folder, free, m.windows_format()));
        }
    }
    // gamefix's games folder, when it's somewhere else again.
    let gamefix = gamefix::setup::games_folder();
    if gamefix.is_dir() && !out.iter().any(|(_, f, ..)| crate::library::norm(f) == crate::library::norm(&gamefix)) {
        if let Some(free) = crate::moving::free_space(&gamefix) {
            out.push(("gamefix's games folder".to_string(), gamefix.clone(), free, windows(&gamefix)));
        }
    }
    out
}

/// "a", "a and b", "a, b and c".
fn and_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn times(n: usize) -> String {
    if n == 2 { "twice".into() } else { format!("{n} times") }
}

/// One copy Uninstall takes away, for the game's page and the question before it.
fn copy_line(how: &crate::uninstall::How) -> String {
    use crate::uninstall::How;
    match how {
        How::Steam(_) => "Steam uninstalls the Steam copy (it asks first)".into(),
        How::Store(store, _) => format!("the {} copy's files are deleted", store.name()),
        How::SteamCopy(f, _) | How::Folder(f) | How::Found(f) => format!("the copy in {} is deleted", f.display()),
        How::Flashpoint(_) => "the copy in Flashpoint is deleted".into(),
        How::Not(why) => format!("a copy stays ({})", why.trim_end_matches('.')),
    }
}
