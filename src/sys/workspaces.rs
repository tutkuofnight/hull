//! The workspaces the desktops item shows: Windows' desktops, or those of a tiling program (komorebi, GlazeWM) while one
//! runs. All of them are turned into the same few plain things here, so that whoever draws them does not need to know
//! whose they are.

mod komorebi;

/// How to get to a workspace.
#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    /// Windows' desktop, by its place.
    Desktop(usize),
    /// komorebi's: the screen's place and the workspace's on it.
    Komorebi(usize, usize),
    /// GlazeWM's: the messages to send, in order.
    Glaze(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub name: String,
    /// The one its screen shows.
    pub here: bool,
    /// It holds a window.
    pub filled: bool,
    pub go: Go,
}

/// A screen and its workspaces.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// Its top left corner in pixels. None: these are on every screen (Windows' desktops).
    pub at: Option<(i32, i32)>,
    pub spaces: Vec<Space>,
}

/// No bar has room for more.
const MOST: usize = 20;

/// Windows' desktops: how many, and which one shows. Pure.
pub fn windows(count: usize, current: usize) -> Vec<Screen> {
    let spaces = (0..count.clamp(1, 9)).map(|i| Space { name: (i + 1).to_string(), here: i == current, filled: true, go: Go::Desktop(i) }).collect();
    vec![Screen { at: None, spaces }]
}

/// Whose workspaces show, by the setting (`config::SPACES_FROM`) and what each program that runs has. None: Windows' desktops.
/// Pure.
pub fn choose<T>(from: &str, komorebi: Option<T>, glaze: Option<T>) -> Option<T> {
    match from {
        "auto" => komorebi.or(glaze),
        "komorebi" => komorebi,
        "glazewm" => glaze,
        _ => None,
    }
}

/// The place in the list of the screen with this top left corner. Pure.
pub fn on_screen(v: &[Screen], at: (i32, i32)) -> Option<usize> {
    v.iter().position(|s| s.at.is_none_or(|a| a == at))
}

/// The places of the workspaces that show. `empty`: the ones without a window too; `squeeze`: how little room there is (0 to
/// 2). Pure.
pub fn shown(spaces: &[Space], empty: bool, squeeze: u8) -> Vec<usize> {
    if spaces.iter().any(|s| matches!(s.go, Go::Desktop(_))) {
        return (0..spaces.len()).collect();
    }
    let v: Vec<usize> = (0..spaces.len()).filter(|i| spaces[*i].here || squeeze < 2 && (empty || spaces[*i].filled)).collect();
    // Around the one in view, when there are too many.
    let here = v.iter().position(|i| spaces[*i].here).unwrap_or(0);
    let from = here.saturating_sub(MOST / 2).min(v.len().saturating_sub(MOST));
    v.into_iter().skip(from).take(MOST).collect()
}

/// How to get to a workspace by its place. None: it is gone since it was drawn. Pure.
pub fn go_of(v: &[Screen], screen: usize, space: usize) -> Option<Go> {
    Some(v.get(screen)?.spaces.get(space)?.go.clone())
}

/// What a workspace is called: its name, else its number. Pure.
pub fn called(name: Option<&str>, index: usize) -> String {
    name.map(str::trim).filter(|n| !n.is_empty()).map_or_else(|| (index + 1).to_string(), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp(name: &str, here: bool, filled: bool) -> Space {
        Space { name: name.into(), here, filled, go: Go::Komorebi(0, 0) }
    }

    fn at(x: i32, y: i32) -> Screen {
        Screen { at: Some((x, y)), spaces: vec![] }
    }

    #[test]
    fn windows_desktops_are_one_to_nine() {
        assert_eq!(windows(0, 0)[0].spaces.len(), 1);
        assert_eq!(windows(12, 3)[0].spaces.len(), 9);
        let v = windows(3, 1);
        assert_eq!(v[0].spaces.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["1", "2", "3"]);
        assert_eq!(v[0].spaces.iter().map(|s| s.here).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!(v[0].spaces[2].go, Go::Desktop(2));
        assert_eq!(v[0].at, None);
    }

    #[test]
    fn the_setting_says_whose_workspaces() {
        assert_eq!(choose("auto", Some(1), Some(2)), Some(1));
        assert_eq!(choose("auto", None, Some(2)), Some(2));
        assert_eq!(choose("auto", None::<i32>, None), None);
        assert_eq!(choose("glazewm", Some(1), None), None);
        assert_eq!(choose("glazewm", Some(1), Some(2)), Some(2));
        assert_eq!(choose("komorebi", None, Some(2)), None);
        assert_eq!(choose("windows", Some(1), Some(2)), None);
    }

    #[test]
    fn each_screen_has_its_own() {
        let two = [at(0, 0), at(-1920, 0)];
        assert_eq!(on_screen(&two, (-1920, 0)), Some(1));
        assert_eq!(on_screen(&two, (1920, 0)), None, "a screen it does not know");
        assert_eq!(on_screen(&windows(2, 0), (1920, 0)), Some(0), "Windows' desktops are on all");
    }

    #[test]
    fn empty_ones_show_when_asked_for() {
        let v = [sp("1", false, true), sp("2", true, false), sp("3", false, false)];
        assert_eq!(shown(&v, false, 0), [0, 1]);
        assert_eq!(shown(&v, true, 1), [0, 1, 2]);
        assert_eq!(shown(&v, true, 2), [1], "no room: only the one in view");
        assert_eq!(shown(&windows(4, 0)[0].spaces, false, 2), [0, 1, 2, 3], "Windows' stay as they were");
        assert!(shown(&[], true, 2).is_empty());
    }

    #[test]
    fn many_are_cut_around_the_one_in_view() {
        for here in [0, 12, 25, 29] {
            let many: Vec<Space> = (0..30).map(|i| sp("x", i == here, true)).collect();
            let v = shown(&many, true, 0);
            assert!(v.len() == 20 && v.contains(&here), "{here}: {v:?}");
        }
    }

    #[test]
    fn a_click_on_what_is_gone_does_nothing() {
        assert_eq!(go_of(&windows(3, 0), 0, 2), Some(Go::Desktop(2)));
        assert_eq!(go_of(&windows(3, 0), 0, 4), None);
        assert_eq!(go_of(&windows(3, 0), 7, 0), None);
    }

    #[test]
    fn one_without_a_name_has_its_number() {
        assert_eq!([called(None, 2), called(Some("  "), 0), called(Some("web"), 5)], ["3", "1", "web"]);
    }
}
