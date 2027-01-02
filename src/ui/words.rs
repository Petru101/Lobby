//! Text that leaves no specks of older text behind (GTK issue 8340). When a text changes, GTK
//! repaints up to a pixel less than it drew: tops of the old letters stay, or the new ones lose
//! theirs. It repaints the whole of a background that changed, so text gets one too faint to see.

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Enough for a label whose size changes with its text; `Words` is for those that keep theirs.
/// Below the theme, so labels it gives a background keep that.
pub fn repaint_whole(display: &gdk::Display) {
    let css = gtk::CssProvider::new();
    // The AppImage's GTK (4.14) doesn't know "rgb(0 0 0 / 0.4%)".
    css.load_from_string("label, text { background-color: rgba(0, 0, 0, 0.004); }");
    gtk::style_context_add_provider_for_display(display, &css, gtk::STYLE_PROVIDER_PRIORITY_THEME - 100);
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Words;

    #[glib::object_subclass]
    impl ObjectSubclass for Words {
        const NAME: &'static str = "LobbyWords";
        type Type = super::Words;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for Words {}
    impl BoxImpl for Words {}
    impl WidgetImpl for Words {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let w = self.obj();
            let mut hash = DefaultHasher::new();
            add_text(w.upcast_ref(), &mut hash);
            let [r, g, b, ..] = hash.finish().to_le_bytes().map(|b| f32::from(b) / 255.0);
            snapshot.append_color(&gdk::RGBA::new(r, g, b, 0.004), &graphene::Rect::new(0.0, 0.0, w.width() as f32, w.height() as f32));
            self.parent_snapshot(snapshot);
        }
    }

    fn add_text(w: &gtk::Widget, hash: &mut DefaultHasher) {
        if let Some(l) = w.downcast_ref::<gtk::Label>() {
            l.text().hash(hash);
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            add_text(&c, hash);
            child = c.next_sibling();
        }
    }
}

glib::wrapper! {
    /// A box of labels, its faint colour made from what they say: other words, another colour.
    pub struct Words(ObjectSubclass<imp::Words>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl Words {
    pub fn new(spacing: i32) -> Self {
        glib::Object::builder().property("orientation", gtk::Orientation::Vertical).property("spacing", spacing).build()
    }
}
