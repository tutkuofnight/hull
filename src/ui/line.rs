//! A line of text being changed where it stands: a thing to do, an appointment. Typed characters go in at the caret; the
//! arrows, Home and End (with Ctrl by the word, with Shift choosing as they go), Backspace and Delete, Ctrl+A, Ctrl+C, Ctrl+X
//! and Ctrl+V do what they do everywhere. So do a click, a drag over some of it and a double click on a word.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;

use super::draw::{self, R, Text, theme};

/// The longest it gets (letters).
const MOST: usize = 200;

/// Between two words: a space, and what parts an address, a path or a file's name.
fn between(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\\' | '/' | '.' | '-')
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub text: String,
    /// Where the caret is, in bytes.
    at: usize,
    /// Where what is chosen began (None: nothing is): from there to the caret, either way round. What is typed takes its place.
    from: Option<usize>,
}

impl Line {
    pub fn new(text: &str) -> Line {
        Line { text: text.to_string(), at: text.len(), from: None }
    }

    /// What is chosen, from where to where.
    pub fn chosen(&self) -> Option<(usize, usize)> {
        self.from.filter(|f| *f != self.at).map(|f| (f.min(self.at), f.max(self.at)))
    }

    /// Takes out what is chosen. False: nothing was.
    fn drop_chosen(&mut self) -> bool {
        let c = self.chosen();
        self.from = None;
        if let Some((a, b)) = c {
            self.text.replace_range(a..b, "");
            self.at = a;
        }
        c.is_some()
    }

    fn put(&mut self, s: &str) {
        self.drop_chosen();
        let room = MOST.saturating_sub(self.text.chars().count());
        let s: String = s.chars().filter(|c| !c.is_control()).take(room).collect();
        self.text.insert_str(self.at, &s);
        self.at += s.len();
    }

    /// The letter before the caret and the one after it, or the word.
    fn before(&self, word: bool) -> usize {
        let t = &self.text[..self.at];
        if word { t.trim_end_matches(between).rfind(between).map_or(0, |i| i + t[i..].chars().next().map_or(1, char::len_utf8)) } else { t.char_indices().next_back().map_or(0, |c| c.0) }
    }
    fn after(&self, word: bool) -> usize {
        let t = &self.text[self.at..];
        let n = if word {
            let end = t.find(between).unwrap_or(t.len());
            t.len() - t[end..].trim_start_matches(between).len()
        } else {
            t.chars().next().map_or(0, char::len_utf8)
        };
        self.at + n
    }

    fn cut(&mut self, from: usize, to: usize) {
        if !self.drop_chosen() {
            self.text.replace_range(from..to, "");
            self.at = from;
        }
    }

    /// A `WM_CHAR`. The control characters are keys, which `key` has seen, but for the two that delete.
    pub fn typed(&mut self, code: u32) {
        match code {
            0x08 => self.cut(self.before(false), self.at),
            0x7F => self.cut(self.before(true), self.at),
            c => {
                if let Some(c) = char::from_u32(c).filter(|c| !c.is_control()) {
                    self.put(c.encode_utf8(&mut [0; 4]));
                }
            }
        }
    }

    /// A key that is not a letter. `shift`: what the caret passes is chosen. `take` and `give`: the clipboard.
    fn press(&mut self, vk: u32, ctrl: bool, shift: bool, take: impl Fn() -> String, give: impl Fn(&str) -> bool) {
        let to = match vk {
            // Without Shift, from what is chosen to its end on that side.
            0x25 => self.chosen().filter(|_| !shift).map_or_else(|| self.before(ctrl), |c| c.0),
            0x27 => self.chosen().filter(|_| !shift).map_or_else(|| self.after(ctrl), |c| c.1),
            0x24 => 0,
            0x23 => self.text.len(),
            0x2E => return self.cut(self.at, self.after(ctrl)),
            0x41 if ctrl => {
                (self.from, self.at) = ((!self.text.is_empty()).then_some(0), self.text.len());
                return;
            }
            0x43 | 0x58 if ctrl => {
                if let Some((a, b)) = self.chosen()
                    && give(&self.text[a..b])
                    && vk == 0x58
                {
                    self.drop_chosen();
                }
                return;
            }
            0x56 if ctrl => return self.put(take().lines().next().unwrap_or("")),
            _ => return,
        };
        self.from = if shift { self.from.or(Some(self.at)) } else { None };
        self.at = to;
    }

    /// A `WM_KEYDOWN` of `owner`'s. Not from inside `with_app`: the clipboard may tell another of Hull's windows something.
    pub fn key(&mut self, owner: HWND, vk: u32) {
        let (ctrl, shift) = unsafe { (GetKeyState(0x11) < 0, GetKeyState(0x10) < 0) };
        self.press(vk, ctrl, shift, || crate::sys::apps::clipboard_text().unwrap_or_default(), |t| crate::sys::clip::write(owner, t));
    }

    /// How far it is moved to the left in `w`, to keep the caret in sight.
    fn shift(&self, w: f32, t: &Text) -> f32 {
        (draw::measure(&self.text[..self.at], t) + 3.0 - w).max(0.0)
    }

    /// How far the caret is from the beginning of the words' place, `w` wide (for one who draws the caret itself).
    pub fn caret_x(&self, w: f32, t: &Text) -> f32 {
        draw::measure(&self.text[..self.at], t) - self.shift(w, t)
    }

    /// Between which letters `x` is, from the line's beginning.
    fn near(&self, x: f32, w: f32, t: &Text) -> usize {
        let x = x + self.shift(w, t);
        let ends = self.text.char_indices().map(|c| c.0).chain([self.text.len()]);
        let near = |i: &usize| (draw::measure(&self.text[..*i], t) - x).abs();
        ends.min_by(|a, b| near(a).total_cmp(&near(b))).unwrap_or(0)
    }

    /// The caret goes where it was clicked, `x` from the line's beginning.
    pub fn click(&mut self, x: f32, w: f32, t: &Text) {
        (self.at, self.from) = (self.near(x, w, t), None);
    }

    /// The pointer is dragged to `x`: from where it was pressed to there is chosen.
    pub fn drag(&mut self, x: f32, w: f32, t: &Text) {
        self.from = self.from.or(Some(self.at));
        self.at = self.near(x, w, t);
    }

    /// A double click at `x`: the word there is chosen.
    pub fn word(&mut self, x: f32, w: f32, t: &Text) {
        self.at = self.near(x, w, t);
        let (a, b) = word_at(&self.text, self.at);
        (self.from, self.at) = ((a != b).then_some(a), b);
    }

    /// Draws it with its caret; `r` is only the words' place.
    pub fn draw(&self, c: &mut draw::Canvas, r: R, t: &Text) {
        self.draw_with(c, r, t, true, 16.0);
    }

    /// The same, with a caret `high` that shows or (between two blinks) does not.
    pub fn draw_with(&self, c: &mut draw::Canvas, r: R, t: &Text, caret: bool, high: f32) {
        let from = r.x - self.shift(r.w, t);
        let x = |i: usize| from + draw::measure(&self.text[..i], t);
        c.push_clip(r);
        if let Some((a, b)) = self.chosen() {
            c.rrect(x(a), r.cy() - high / 2.0 - 1.0, x(b) - x(a), high + 2.0, 3.0, theme::accent().alpha(0.35));
        }
        c.text(&self.text, from, r.y, draw::measure(&self.text, t) + 4.0, r.h, t);
        if caret && self.chosen().is_none() {
            let wide = if high > 16.0 { 2.0 } else { 1.5 };
            c.rrect(x(self.at), r.cy() - high / 2.0, wide, high, wide / 2.0, theme::accent());
        }
        c.pop_clip();
    }
}

/// The word around `at` in `text` (the same place twice where there is none). Pure.
fn word_at(text: &str, at: usize) -> (usize, usize) {
    let a = text[..at].rfind(between).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let b = text[at..].find(between).map_or(text.len(), |i| at + i);
    (a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_changed_at_its_caret() {
        let mut l = Line::new("call Ána now");
        let key = |l: &mut Line, vk, ctrl| l.press(vk, ctrl, false, || "one\ntwo".into(), |_| true);
        key(&mut l, 0x25, true);
        assert_eq!(&l.text[l.at..], "now");
        l.typed(0x08);
        l.typed(0x08);
        l.typed('é' as u32);
        assert_eq!(l.text, "call Ánénow");
        key(&mut l, 0x24, false);
        key(&mut l, 0x2E, true);
        assert_eq!((l.text.as_str(), l.at), ("Ánénow", 0));
        key(&mut l, 0x56, true);
        assert_eq!(l.text, "oneÁnénow", "the first line of what was copied");
        l.typed(0x0D);
        key(&mut l, 0x41, true);
        l.typed('x' as u32);
        assert_eq!((l.text.as_str(), l.at), ("x", 1));
        l.typed(0x7F);
        key(&mut l, 0x25, false);
        l.typed(0x08);
        key(&mut l, 0x2E, false);
        assert_eq!(l, Line::default());
    }

    #[test]
    fn an_address_goes_part_by_part() {
        let left = |t: &str| {
            let mut l = Line::new(t);
            std::iter::from_fn(|| (!l.text.is_empty()).then(|| { l.typed(0x7F); l.text.clone() })).collect::<Vec<_>>()
        };
        assert_eq!(left("github.com/vyeos/hull"), ["github.com/vyeos/", "github.com/", "github.", ""]);
        assert_eq!(left("/docs/plan.md"), ["/docs/plan.", "/docs/", "/", ""]);
        assert_eq!(left("call Ána  now "), ["call Ána  ", "call ", ""]);
        // The arrows and a double click have the same words.
        let mut l = Line::new("github.com/vyeos");
        l.at = 0;
        l.press(0x27, true, false, String::new, |_| true);
        assert_eq!(&l.text[l.at..], "com/vyeos");
        assert_eq!(word_at("github.com/vyeos", 8), (7, 10));
    }

    #[test]
    fn some_of_a_line_is_chosen() {
        let mut l = Line::new("open the pod bay doors");
        let given = std::cell::RefCell::new(String::new());
        let key = |l: &mut Line, vk, ctrl, shift| l.press(vk, ctrl, shift, String::new, |t| { *given.borrow_mut() = t.to_string(); true });
        // Shift with the arrows: two words back.
        key(&mut l, 0x25, true, true);
        key(&mut l, 0x25, true, true);
        assert_eq!(l.chosen().map(|(a, b)| &l.text[a..b]), Some("bay doors"));
        key(&mut l, 0x43, true, false);
        assert_eq!(given.borrow().as_str(), "bay doors", "Ctrl+C gives what is chosen, and it stays");
        assert_eq!(l.text, "open the pod bay doors");
        // An arrow alone goes to that end of it, and nothing is chosen any more.
        key(&mut l, 0x25, false, false);
        assert_eq!((l.chosen(), &l.text[l.at..]), (None, "bay doors"));
        key(&mut l, 0x23, false, true);
        key(&mut l, 0x58, true, false);
        assert_eq!((l.text.as_str(), given.borrow().as_str()), ("open the pod ", "bay doors"), "Ctrl+X takes it out");
        // What is typed takes the place of what is chosen; so does Backspace, once.
        key(&mut l, 0x24, false, true);
        l.typed('x' as u32);
        assert_eq!((l.text.as_str(), l.at), ("x", 1));
        key(&mut l, 0x41, true, false);
        l.typed(0x08);
        assert_eq!(l, Line::default());
        key(&mut l, 0x41, true, false);
        assert_eq!(l.chosen(), None, "nothing to choose");
        assert_eq!([word_at("to the moon", 5), word_at("to the moon", 0), word_at("to the moon", 11), word_at("a  b", 2)], [(3, 6), (0, 2), (7, 11), (2, 2)]);
    }
}
