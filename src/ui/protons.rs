//! Proton Versions (main menu): the GE-Protons and the like in Steam's folder, the games using
//! each, removing one nothing uses, and getting the newest GE-Proton. And the offer of a newer
//! one, at most once a month (`protons::due`).

use super::Ui;
use crate::protons::{self, Installed};
use crate::windows_saves::size_text;
use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::rc::Rc;

/// About how big GE-Proton's download is.
const DOWNLOAD: &str = "570 MB";

impl Ui {
    /// A newer GE-Proton is out: a toast that opens the page. Dismissed counts as an answer.
    pub(super) fn offer_proton(self: &Rc<Self>) {
        if std::env::var_os("LOBBY_SNAPSHOT").is_some() && std::env::var_os("LOBBY_SNAPSHOT_PROTON_OFFER").is_none() {
            return;
        }
        let u = self.clone();
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(|| {
                protons::clean_up();
                if protons::due() { protons::newer() } else { Ok(None) }
            }).await.unwrap_or_else(|_| Err("it stopped with an error".into()));
            match found {
                Ok(Some(name)) => {
                    let toast = adw::Toast::builder().use_markup(false).title(format!("{name} is out")).button_label("See").timeout(0).build();
                    toast.connect_dismissed(|_| protons::answered());
                    let u2 = u.clone();
                    toast.connect_button_clicked(move |_| u2.proton_versions(Some(name.clone())));
                    u.toasts.add_toast(toast);
                }
                Ok(None) => {}
                Err(e) => crate::log::line(&format!("protons: {e}")),
            }
        });
    }

    /// `newer`: a newer GE-Proton already found, offered from the start.
    pub(super) fn proton_versions(self: &Rc<Self>, newer: Option<String>) {
        let page = adw::PreferencesPage::new();
        let new = adw::PreferencesGroup::builder().title("GE-Proton").description("Proton runs Windows games on Linux. GE-Proton is a version of it made by the community, which Lobby uses for games that aren't from Steam.").build();
        let look = adw::ActionRow::builder().use_markup(false).title("Look for a new version").subtitle("Games you already have keep the one they were set up with. Only games set up from then on use the new one.").subtitle_lines(0).build();
        let button = gtk::Button::builder().label("Check now").valign(gtk::Align::Center).build();
        look.add_suffix(&button);
        new.add(&look);
        let by_itself = adw::SwitchRow::builder().title("Tell me about new ones").subtitle("Lobby asks GitHub when it opens, and tells you about a new one at most once a month. It's only downloaded if you say so.").subtitle_lines(0).active(protons::by_itself()).build();
        let u = self.clone();
        by_itself.connect_active_notify(move |row| {
            if let Err(e) = protons::set_by_itself(row.is_active()) {
                u.alert("Lobby couldn't save that", &e);
            }
        });
        new.add(&by_itself);
        page.add(&new);
        let here = adw::PreferencesGroup::builder().title("On this computer").description("Steam's own Protons (Experimental, 9.0 and so on) aren't listed: Steam updates those itself.").build();
        page.add(&here);

        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&page));
        let dialog = adw::Dialog::builder().title("Proton versions").content_width(640).content_height(640).child(&view).build();
        dialog.present(Some(&self.window));

        let rows: Rc<RefCell<Vec<adw::ExpanderRow>>> = Rc::default();
        self.list_protons(&here, &rows);
        let offer = {
            let (look, button) = (look.clone(), button.clone());
            move |name: &str| {
                look.set_title(&format!("{name} is out"));
                button.set_label("Download");
                button.add_css_class("suggested-action");
                look.set_subtitle(&format!("About {DOWNLOAD} to download, and 1.5 GB on the disk. Games you already have keep the one they were set up with. Only games set up from then on use the new one."));
            }
        };
        if protons::getting() {
            // Started from this page, closed and opened again.
            button.set_visible(false);
            let (u, here, rows, look) = (self.clone(), here.clone(), rows.clone(), look.clone());
            glib::spawn_future_local(async move {
                progress(&look).await;
                look.set_title("Look for a new version");
                look.set_subtitle("It's finished.");
                u.list_protons(&here, &rows);
            });
        } else if let Some(name) = &newer {
            offer(name);
        }
        let u = self.clone();
        button.connect_clicked(move |button| {
            button.set_sensitive(false);
            let (u, look, button, offer, here, rows) = (u.clone(), look.clone(), button.clone(), offer.clone(), here.clone(), rows.clone());
            glib::spawn_future_local(async move {
                if button.label().is_some_and(|l| l == "Download") {
                    u.get_proton(&look, &button).await;
                    u.list_protons(&here, &rows);
                    return;
                }
                look.set_subtitle("Asking GitHub…");
                match gio::spawn_blocking(protons::newer).await.unwrap_or_else(|_| Err("It stopped with an error.".into())) {
                    Ok(Some(name)) => offer(&name),
                    Ok(None) => look.set_subtitle("You have the newest one, or none yet: Lobby gets the newest when a game first needs it."),
                    Err(e) => look.set_subtitle(&e),
                }
                button.set_sensitive(true);
            });
        });
    }

    /// Downloads the newest GE-Proton, saying on `look` how far it is; goes on with the page
    /// closed, and says so when it's done.
    async fn get_proton(self: &Rc<Self>, look: &adw::ActionRow, button: &gtk::Button) {
        protons::answered();
        button.set_visible(false);
        let getting = gio::spawn_blocking(protons::get);
        // Its first moments, before it says it's started.
        glib::timeout_future(std::time::Duration::from_millis(300)).await;
        progress(look).await;
        match getting.await.unwrap_or_else(|_| Err("It stopped with an error.".into())) {
            Ok(name) => {
                look.set_title(&format!("{name} is ready"));
                look.set_subtitle("Games set up from now on use it. To use it for a game you already have, pick it under Proton on the game's page. Steam lists it after a restart.");
                self.toast(&format!("{name} is ready"));
            }
            Err(e) => {
                button.set_visible(true);
                button.set_sensitive(true);
                look.set_subtitle(&e);
                self.alert("GE-Proton wasn't downloaded", &e);
            }
        }
    }

    /// The installed ones, newest first, read in the background.
    fn list_protons(self: &Rc<Self>, group: &adw::PreferencesGroup, rows: &Rc<RefCell<Vec<adw::ExpanderRow>>>) {
        let (u, group, rows, games) = (self.clone(), group.clone(), rows.clone(), self.lib.borrow().games.clone());
        glib::spawn_future_local(async move {
            let all = gio::spawn_blocking(move || protons::installed(&games).into_iter().map(|p| (protons::size(&p.dir), p)).collect::<Vec<_>>()).await.unwrap_or_default();
            for row in rows.take() {
                group.remove(&row);
            }
            for (bytes, p) in all {
                let row = u.proton_row(bytes, p, &group, &rows);
                group.add(&row);
                rows.borrow_mut().push(row);
            }
        });
    }

    fn proton_row(self: &Rc<Self>, bytes: u64, p: Installed, group: &adw::PreferencesGroup, rows: &Rc<RefCell<Vec<adw::ExpanderRow>>>) -> adw::ExpanderRow {
        let used = match p.users.len() {
            0 => "No game uses it".to_string(),
            1 => format!("Used by {}", p.users[0]),
            n => format!("Used by {} and {} more", p.users[0], n - 1),
        };
        let row = adw::ExpanderRow::builder().title(&p.name).subtitle(format!("{}{used} · {}", if p.for_new { "For new games · " } else { "" }, size_text(bytes))).use_markup(false).enable_expansion(!p.users.is_empty()).build();
        for user in &p.users {
            row.add_row(&adw::ActionRow::builder().title(user).use_markup(false).build());
        }
        if p.kept().is_some() {
            return row;
        }
        let remove = gtk::Button::builder().label("Remove…").valign(gtk::Align::Center).build();
        row.add_suffix(&remove);
        let (u, group, rows) = (self.clone(), group.clone(), rows.clone());
        remove.connect_clicked(move |_| {
            let (u, p, group, rows) = (u.clone(), p.clone(), group.clone(), rows.clone());
            glib::spawn_future_local(async move {
                let alert = adw::AlertDialog::new(Some(&format!("Remove {}?", p.name)), Some(&format!("No game uses it. It's deleted, not put in the Trash, and frees {}. You can still get it again from GE-Proton's page on GitHub.", size_text(bytes))));
                if !p.name.starts_with("GE-Proton") {
                    alert.set_body(&format!("No game uses it. It's deleted, not put in the Trash, and frees {}.", size_text(bytes)));
                }
                alert.add_responses(&[("cancel", "Cancel"), ("remove", "Remove")]);
                alert.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
                alert.set_close_response("cancel");
                if alert.choose_future(Some(&u.window)).await != "remove" {
                    return;
                }
                let (dir, games) = (p.dir.clone(), u.lib.borrow().games.clone());
                match gio::spawn_blocking(move || protons::remove(&dir, &games)).await.unwrap_or_else(|_| Err("It stopped with an error.".into())) {
                    Ok(()) => u.toast(&format!("{} is gone", p.name)),
                    Err(e) => u.alert(&format!("{} wasn't removed", p.name), &e),
                }
                u.list_protons(&group, &rows);
            });
        });
        row
    }
}

/// Says on the row how much has been downloaded, until it's done.
async fn progress(look: &adw::ActionRow) {
    look.set_title("Downloading GE-Proton");
    let (mut last, mut still) = (0, 0);
    while protons::getting() {
        let got = protons::got();
        still = if got == last { still + 1 } else { 0 };
        last = got;
        // All of it is here and being unpacked: the file stopped growing.
        look.set_subtitle(&if got == 0 { "Starting…".to_string() } else if still >= 6 { "Unpacking…".to_string() } else { format!("{} of about {DOWNLOAD}", size_text(got)) });
        glib::timeout_future(std::time::Duration::from_millis(500)).await;
    }
}
