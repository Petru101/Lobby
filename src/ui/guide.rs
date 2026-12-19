//! How Lobby Works (main menu): what Lobby does for a game, and Linux for someone coming from
//! Windows, as questions that open (`crate::guide` has the text).

use super::Ui;
use crate::guide::{self, Opens};
use adw::prelude::*;
use std::rc::Rc;

impl Ui {
    /// `open`: every answer shown at once, as tall as the window (for checking).
    pub(super) fn guide(self: &Rc<Self>, open: bool) {
        if open {
            self.window.set_default_size(1280, 3400);
        }
        let page = adw::PreferencesPage::new();
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/you".into());
        page.add(&adw::PreferencesGroup::builder().description(guide::INTRO).build());
        for part in guide::PARTS {
            let group = adw::PreferencesGroup::builder().title(part.title).build();
            for answer in part.answers {
                let row = adw::ExpanderRow::builder().title(answer.question).use_markup(false).expanded(open).build();
                let inside = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(14).margin_start(14).margin_end(14).build();
                inside.append(&gtk::Label::builder().label(answer.text.replace("{home}", &home)).wrap(true).xalign(0.0).build());
                if let Some(opens) = answer.opens {
                    let button = gtk::Button::builder().label(opens.label()).halign(gtk::Align::Start).build();
                    let u = self.clone();
                    button.connect_clicked(move |_| match opens {
                        Opens::Setups => u.windows_setups(),
                        Opens::Protons => u.proton_versions(None),
                        Opens::Saves => u.saved_games(None),
                        Opens::Places => u.places(),
                    });
                    inside.append(&button);
                }
                row.add_row(&gtk::ListBoxRow::builder().child(&inside).activatable(false).selectable(false).focusable(answer.opens.is_none()).build());
                group.add(&row);
            }
            page.add(&group);
        }
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&page));
        adw::Dialog::builder().title("How Lobby works").content_width(640).content_height(if open { 4000 } else { 760 }).child(&view).build().present(Some(&self.window));
    }
}
