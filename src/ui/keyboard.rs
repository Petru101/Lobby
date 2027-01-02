//! The on-screen keyboard for Search, for a controller (`Ui::pad`): along the window's bottom,
//! so the games found show above it as the name is typed.

use gtk::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Char(char),
    Delete,
    Done,
}

const ROWS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm-.&"];
/// Where it starts: the middle.
const START: char = 'g';

/// Puts the keys in `panel`.
pub fn fill(panel: &gtk::Box, press: impl Fn(Key) + Clone + 'static) {
    let grid = gtk::Grid::builder().row_spacing(6).column_spacing(6).column_homogeneous(true).halign(gtk::Align::Center).hexpand(true).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).build();
    let key = |label: &str, key: Key, column: i32, row: i32, width: i32| {
        let b = gtk::Button::builder().label(label).name(format!("key-{label}")).width_request(54).height_request(42).build();
        let press = press.clone();
        b.connect_clicked(move |_| press(key));
        grid.attach(&b, column, row, width, 1);
    };
    for (row, keys) in ROWS.iter().enumerate() {
        for (column, c) in keys.chars().enumerate() {
            key(&c.to_uppercase().to_string(), Key::Char(c), column as i32, row as i32, 1);
        }
    }
    let last = ROWS.len() as i32;
    key("Delete", Key::Delete, 0, last, 3);
    key("Space", Key::Char(' '), 3, last, 4);
    key("Done", Key::Done, 7, last, 3);
    panel.append(&grid);
}

/// The key it starts on.
pub fn start(panel: &gtk::Box) -> Option<gtk::Widget> {
    super::find_named(panel.upcast_ref(), &format!("key-{}", START.to_uppercase()))
}

/// What's typed after a key.
pub fn typed(text: &str, key: Key) -> String {
    let mut text = text.to_string();
    match key {
        Key::Char(c) => text.push(c),
        Key::Delete => {
            text.pop();
        }
        Key::Done => {}
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing() {
        let keys = [Key::Char('w'), Key::Char('a'), Key::Char('é'), Key::Delete, Key::Char(' '), Key::Done];
        assert_eq!(keys.iter().fold(String::new(), |t, k| typed(&t, *k)), "wa ");
        assert_eq!(typed("", Key::Delete), "");
        assert!(ROWS.iter().all(|r| r.chars().count() == 10));
    }
}
