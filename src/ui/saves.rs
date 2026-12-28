//! Saved games (main menu): every game Lobby keeps save backups of, the ones not installed any
//! more first, each with its backups to open, put back or delete. And the offer to put a game's
//! saves back once it's installed again (`backups::offer`).

use super::{add_cover, Ui};
use crate::backups::{self, Backup};
use crate::library::Game;
use crate::windows_saves::size_text;
use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::rc::Rc;

fn files_text(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

impl Ui {
    /// `open`: that game's backups shown from the start (for checking).
    pub(super) fn saved_games(self: &Rc<Self>, open: Option<String>) {
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build()));
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&view));
        let dialog = adw::Dialog::builder().title("Saved games").content_width(680).content_height(720).child(&toasts).build();
        dialog.present(Some(&self.window));
        let u = self.clone();
        glib::spawn_future_local(async move {
            let all = gio::spawn_blocking(backups::all).await.unwrap_or_default();
            if all.is_empty() {
                view.set_content(Some(&adw::StatusPage::builder().icon_name("document-save-symbolic").title("No saved games yet").description("Lobby copies a game's saves each time you finish playing, and keeps them here even after the game is uninstalled.").build()));
                return;
            }
            let mut rows: Vec<(String, Option<Game>, Vec<Backup>)> = all.into_iter().map(|(id, list)| (u.game(&id).map_or_else(|| backups::name_of(&id, &list), |g| g.name.clone()), u.game(&id), list)).collect();
            rows.sort_by_key(|(name, ..)| name.to_lowercase());
            let (here, gone): (Vec<_>, Vec<_>) = rows.into_iter().partition(|(_, g, _)| g.as_ref().is_some_and(backups::installed));
            let page = adw::PreferencesPage::new();
            for (title, about, rows) in [
                ("Not installed", "Lobby keeps the saves of games you uninstalled. Install one again, and Lobby offers to put them back.", gone),
                ("Installed", "Copies made each time you finish playing. Putting one back replaces the saves there now, which are copied first.", here),
            ] {
                if rows.is_empty() {
                    continue;
                }
                let group = adw::PreferencesGroup::builder().title(title).description(about).build();
                for (name, game, list) in rows {
                    let row = u.saved_game_row(&name, game, list, &group, &dialog, &toasts);
                    if open.as_deref() == Some(row.widget_name().as_str()) {
                        row.set_expanded(true);
                    }
                }
                page.add(&group);
            }
            view.set_content(Some(&page));
        });
    }

    /// A game: its cover, how many backups, and opened, each of them.
    fn saved_game_row(self: &Rc<Self>, name: &str, game: Option<Game>, list: Vec<Backup>, group: &adw::PreferencesGroup, dialog: &adw::Dialog, toasts: &adw::ToastOverlay) -> adw::ExpanderRow {
        let row = adw::ExpanderRow::builder().title(name).use_markup(false).build();
        if let Some(id) = list[0].dir.parent().and_then(|d| d.file_name()) {
            row.set_widget_name(&id.to_string_lossy());
        }
        let picture = gtk::Overlay::builder().width_request(32).height_request(48).margin_top(6).margin_bottom(6).valign(gtk::Align::Center).overflow(gtk::Overflow::Hidden).build();
        picture.add_css_class("saved-game-cover");
        picture.set_child(Some(&match game.as_ref().and_then(Game::icon) {
            Some(icon) => gtk::Image::builder().file(icon.to_string_lossy()).pixel_size(28).build(),
            None => gtk::Image::builder().icon_name("applications-games-symbolic").pixel_size(16).build(),
        }));
        if let Some(cover) = game.as_ref().and_then(Game::cover) {
            add_cover(&picture, cover, 32, 48);
        }
        row.add_prefix(&picture);
        group.add(&row);

        let left = Rc::new(RefCell::new(list.clone()));
        let say: Rc<dyn Fn()> = {
            let (row, group, left) = (row.clone(), group.clone(), left.clone());
            Rc::new(move || {
                let left = left.borrow();
                match left.first() {
                    Some(newest) => row.set_subtitle(&format!("{} · {} · {}", backups::time_text(newest.when), if left.len() == 1 { "1 copy".into() } else { format!("{} copies", left.len()) }, size_text(left.iter().map(|b| b.bytes).sum()))),
                    None => group.remove(&row),
                }
            })
        };
        say();

        // The backups' rows are made the first time it's opened: there can be 20 for each game.
        let (u, name, dialog, toasts) = (self.clone(), name.to_string(), dialog.clone(), toasts.clone());
        let made = std::cell::Cell::new(false);
        row.connect_expanded_notify(move |row| {
            if made.replace(true) {
                return;
            }
            let here = game.as_ref().is_some_and(backups::installed);
            let items: Rc<RefCell<Vec<(Backup, adw::ActionRow)>>> = Rc::default();
            let delete: Rc<dyn Fn(Vec<Backup>)> = {
                let (u, name, row, left, items, say, toasts) = (u.clone(), name.clone(), row.clone(), left.clone(), items.clone(), say.clone(), toasts.clone());
                Rc::new(move |chosen: Vec<Backup>| {
                    let (row, left, items, say, toasts) = (row.clone(), left.clone(), items.clone(), say.clone(), toasts.clone());
                    let last = chosen.len() == left.borrow().len();
                    u.confirm_delete_backups(&name, here, last, chosen, move |deleted| {
                        left.borrow_mut().retain(|b| !deleted.contains(&b.dir));
                        items.borrow_mut().retain(|(b, item)| {
                            let stays = !deleted.contains(&b.dir);
                            if !stays {
                                row.remove(item);
                            }
                            stays
                        });
                        say();
                        toasts.add_toast(adw::Toast::builder().use_markup(false).title(if deleted.len() == 1 { "It's in the Trash.".to_string() } else { format!("{} copies are in the Trash.", deleted.len()) }).timeout(4).build());
                    });
                })
            };
            for b in &list {
                let item = adw::ActionRow::builder().title(backups::time_text(b.when)).subtitle(format!("{}, {} · {}", files_text(b.files), size_text(b.bytes), b.why)).use_markup(false).build();
                if let Some(game) = game.clone().filter(|_| here) {
                    let back = gtk::Button::builder().label("Put back…").valign(gtk::Align::Center).build();
                    let (u, b, d) = (u.clone(), b.clone(), dialog.clone());
                    back.connect_clicked(move |_| {
                        d.close();
                        u.confirm_restore(&game, b.clone(), || ());
                    });
                    item.add_suffix(&back);
                }
                let button = |icon: &str, tip: &str| {
                    let b = gtk::Button::builder().icon_name(icon).tooltip_text(tip).valign(gtk::Align::Center).build();
                    b.add_css_class("flat");
                    item.add_suffix(&b);
                    b
                };
                let (w, dir) = (u.window.clone(), b.dir.clone());
                button("folder-open-symbolic", "Open its folder").connect_clicked(move |_| {
                    gtk::FileLauncher::new(Some(&gio::File::for_path(&dir))).launch(Some(&w), gio::Cancellable::NONE, |_| {});
                });
                let (d, one) = (delete.clone(), b.clone());
                button("user-trash-symbolic", "Delete this copy…").connect_clicked(move |_| d(vec![one.clone()]));
                row.add_row(&item);
                items.borrow_mut().push((b.clone(), item));
            }
            if list.len() > 1 {
                let all = adw::ActionRow::builder().title("All of them").build();
                let button = gtk::Button::builder().label("Delete all…").valign(gtk::Align::Center).build();
                button.add_css_class("destructive-action");
                let left = left.clone();
                button.connect_clicked(move |_| {
                    let chosen = left.borrow().clone();
                    delete(chosen);
                });
                all.add_suffix(&button);
                row.add_row(&all);
            }
        });
        row
    }

    /// Asks, then puts them in the Trash; `done` gets the folders that went.
    fn confirm_delete_backups(self: &Rc<Self>, name: &str, installed: bool, last: bool, chosen: Vec<Backup>, done: impl Fn(Vec<std::path::PathBuf>) + 'static) {
        let heading = match chosen.as_slice() {
            [one] => format!("Delete {name}'s saves from {}?", backups::time_text(one.when)),
            more => format!("Delete all {} copies of {name}'s saves?", more.len()),
        };
        let body = match (installed, last) {
            (false, true) => format!("{name} isn't installed, so these may be the only saves of it you have. They go to the Trash."),
            (true, _) => "Only Lobby's copy goes, to the Trash. The saves the game uses stay as they are.".to_string(),
            (false, false) => "It goes to the Trash. The other copies stay.".to_string(),
        };
        let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("delete", "Delete");
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let (u, name, done) = (self.clone(), name.to_string(), Rc::new(done));
        dialog.connect_response(Some("delete"), move |_, _| {
            let (u, name, chosen, done) = (u.clone(), name.clone(), chosen.clone(), done.clone());
            glib::spawn_future_local(async move {
                let (deleted, failed) = gio::spawn_blocking(move || {
                    let (mut deleted, mut failed) = (Vec::new(), None);
                    for b in chosen {
                        match backups::delete(&b) {
                            Ok(()) => deleted.push(b.dir),
                            Err(e) => failed = Some(e),
                        }
                    }
                    (deleted, failed)
                })
                .await
                .unwrap_or_else(|_| (Vec::new(), Some("It stopped with an error.".into())));
                if !deleted.is_empty() {
                    done(deleted);
                }
                if let Some(e) = failed {
                    u.alert(&format!("{name}'s saves couldn't be deleted"), &e);
                }
            });
        });
        dialog.present(Some(&self.window));
    }

    /// Offers the saves of games that were removed and are back, once each while the window is
    /// open; the offer stays on the game's page until it's answered. Looked for after each scan,
    /// and when a game stops (one just installed has no place for saves before its first start).
    pub(super) async fn offer_saves(self: &Rc<Self>) {
        let games = self.lib.borrow().games.clone();
        let offers = gio::spawn_blocking(move || games.iter().filter_map(|g| Some((g.clone(), backups::offer(g).filter(|(_, why_not)| why_not.is_none())?.0))).collect::<Vec<_>>()).await.unwrap_or_default();
        for (game, backup) in offers {
            if self.running.borrow().contains(&game.id) || !self.saves_offered.borrow_mut().insert(game.id.clone()) {
                continue;
            }
            crate::log::line(&format!("offering saves: {} from {}", game.name, backup.dir.display()));
            let toast = adw::Toast::builder().title(format!("{} is back. Lobby has your saves from {}.", glib::markup_escape_text(&game.name), backups::time_text(backup.when))).button_label("Put back…").timeout(20).build();
            let u = self.clone();
            toast.connect_button_clicked(move |_| u.confirm_restore(&game, backup.clone(), || ()));
            self.toasts.add_toast(toast);
        }
    }

    /// The same offer on the game's page.
    pub(super) fn saves_offer_row(self: &Rc<Self>, game: &Game, (backup, why_not): (Backup, Option<String>), group: &adw::PreferencesGroup) {
        let what = format!("{} from {}, before {} was removed.", files_text(backup.files), backups::time_text(backup.when), game.name);
        let row = adw::ActionRow::builder().title("Your saves from before").subtitle(why_not.as_ref().map_or(what.clone(), |why| format!("{what} {why}"))).subtitle_lines(0).use_markup(false).build();
        if why_not.is_none() {
            let back = gtk::Button::builder().label("Put back…").valign(gtk::Align::Center).build();
            back.add_css_class("suggested-action");
            let (u, g, shown) = (self.clone(), game.clone(), row.downgrade());
            back.connect_clicked(move |_| {
                let row = shown.clone();
                u.confirm_restore(&g, backup.clone(), move || {
                    if let Some(r) = row.upgrade() {
                        r.set_visible(false);
                    }
                });
            });
            row.add_suffix(&back);
        }
        let no = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text("Don't offer this again (they stay in Saved games)").valign(gtk::Align::Center).build();
        no.add_css_class("flat");
        let (id, r) = (game.id.clone(), row.downgrade());
        no.connect_clicked(move |_| {
            backups::dont_offer(&id);
            if let Some(r) = r.upgrade() {
                r.set_visible(false);
            }
        });
        row.add_suffix(&no);
        group.add(&row);
        group.set_visible(true);
    }
}
