//! What search looks through, kept as things are: the apps and the names of the user's files are read when Hull starts, and
//! again when Windows says that a program was installed or a file came or went. Of the user's files: all in the user's own
//! folder but what is hidden, and what only programs look at (dependencies, build output, games' files). On a thread of its own, which sleeps until
//! then.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Programs, FOLDERID_PublicDesktop, FOLDERID_Videos};

use super::apps::{self, Entry};
use super::find::Files;
use super::watch::{Of, Watch};

/// The most files kept, of all folders together.
pub const MOST: usize = 200_000;

/// What was read. Parts that did not change are `None`.
pub struct News {
    pub apps: Option<Vec<Entry>>,
    pub files: Option<Vec<Arc<Files>>>,
}

/// A folder whose files are listed.
#[derive(Debug, PartialEq)]
struct Root {
    path: PathBuf,
    /// With what is in the folders below it.
    deep: bool,
}

/// The user's own folder and each one in it that shows, one by one: Windows would tell of everything the apps do in the hidden
/// AppData too if the whole were watched. And the user's Documents, Pictures... where they are somewhere else. (Links and Searches have only Windows' shortcuts to the others.)
fn roots() -> Vec<Root> {
    let ids = [FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Music, FOLDERID_Videos];
    let known: Vec<PathBuf> = ids.iter().filter_map(apps::known_folder).collect();
    let Some(home) = apps::known_folder(&FOLDERID_Profile) else { return known.into_iter().map(|path| Root { path, deep: true }).collect() };
    let mut below: Vec<PathBuf> = entries(&home).into_iter().filter(|e| e.folder && enter(&e.name) && !one_of(&["Links", "Searches"], &e.name)).map(|e| home.join(e.name)).collect();
    below.sort();
    all_roots(home, below, known)
}

/// The known ones first: should there be too many files, it is not theirs that are missing. Pure.
fn all_roots(home: PathBuf, below: Vec<PathBuf>, known: Vec<PathBuf>) -> Vec<Root> {
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    let inside = |p: &Path, of: &Path| low(p) == low(of) || low(p).starts_with(&format!("{}\\", low(of).trim_end_matches('\\')));
    let mut out: Vec<PathBuf> = Vec::new();
    for k in known {
        // In a folder that is read anyway (OneDrive), or moved to another disk.
        if below.iter().any(|b| low(b) == low(&k)) || !below.iter().any(|b| inside(&k, b)) && !inside(&k, &home) {
            out.push(k);
        }
    }
    out.extend(below);
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(low(p)));
    std::iter::once(Root { path: home, deep: false }).chain(out.into_iter().map(|path| Root { path, deep: true })).collect()
}

/// What programs put there for themselves.
const SKIP: [&str; 9] = ["node_modules", "target", "$recycle.bin", "appdata", "__pycache__", "venv", "site-packages", "bower_components", "_next"];
/// Found by its own name, but what is in it is nobody's to look for: games and package managers.
const CLOSED: [&str; 12] = ["epic games", "steamapps", "steamlibrary", "xboxgames", "riot games", "gog games", "ea games", "scoop", "anaconda3", "miniconda3", "miniforge3", "flutter"];
/// Files nobody opens.
const JUNK: [&str; 18] = ["dll", "pdb", "o", "a", "lib", "rlib", "rmeta", "pyc", "pyo", "class", "tmp", "temp", "crdownload", "part", "partial", "cache", "ilk", "exp"];
/// How many folders deep.
const DEEP: usize = 12;

fn one_of(list: &[&str], name: &str) -> bool {
    list.iter().any(|s| s.eq_ignore_ascii_case(name))
}

/// Not shown, whatever it is. Pure.
fn skipped(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("~$") || one_of(&SKIP, name)
}

/// A file that is not shown. Pure.
fn junk(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| one_of(&JUNK, e)) || one_of(&["desktop.ini", "thumbs.db"], name)
}

/// Whether what is in a folder is looked at. Pure.
fn enter(name: &str) -> bool {
    !one_of(&CLOSED, name)
}

/// The folders a project's tools write to, told by the files beside them: a "build" of the user's own is no such thing. Pure.
fn made<'a>(beside: impl Iterator<Item = &'a str>) -> Vec<&'static str> {
    let mut out = Vec::new();
    for n in beside.map(str::to_lowercase) {
        let ext = n.rsplit_once('.').map_or("", |(_, e)| e);
        out.extend_from_slice(match (n.as_str(), ext) {
            ("go.mod" | "composer.json", _) => &["build", "dist", "out", "coverage", "vendor"][..],
            ("cargo.toml" | "package.json" | "cmakelists.txt" | "pyproject.toml" | "setup.py" | "build.gradle" | "build.gradle.kts" | "pom.xml" | "pubspec.yaml", _) => &["build", "dist", "out", "coverage"],
            (_, "sln" | "slnx" | "csproj" | "fsproj" | "vbproj" | "vcxproj") => &["bin", "obj", "x64", "debug", "release", "packages"],
            ("projectsettings", _) => &["library", "temp", "logs", "obj"],
            (_, "uproject") => &["binaries", "intermediate", "saved", "deriveddatacache"],
            _ => &[],
        });
    }
    out
}

struct Found {
    name: String,
    folder: bool,
}

/// What shows in a folder: nothing hidden, nothing that is there for programs.
fn entries(dir: &Path) -> Vec<Found> {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN;
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut all = Vec::new();
    for e in rd.flatten() {
        // Windows said this with the name: nothing is asked again.
        let Ok(m) = e.metadata() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        // A Python of its own.
        if name == "pyvenv.cfg" {
            return Vec::new();
        }
        if m.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0 == 0 {
            // A link to a folder is none: it might lead back here.
            all.push(Found { name, folder: m.is_dir() });
        }
    }
    let made = made(all.iter().map(|e| e.name.as_str()));
    all.retain(|e| !(skipped(&e.name) || if e.folder { one_of(&made, &e.name) } else { junk(&e.name) }));
    all
}

/// The names in a folder, and in those below it if `deep`; at most `most` of them.
pub fn read(root: &Path, deep: bool, most: usize) -> Files {
    fn walk(dir: &Path, left: usize, out: &mut Files, most: usize) {
        let all = entries(dir);
        if all.is_empty() || out.len() >= most {
            return;
        }
        let at = out.folder(&dir.to_string_lossy());
        for e in all {
            if out.len() >= most {
                return;
            }
            out.file(at, &e.name);
            if e.folder && left > 0 && enter(&e.name) {
                walk(&dir.join(&e.name), left - 1, out, most);
            }
        }
    }
    let mut out = Files::default();
    walk(root, if deep { DEEP } else { 0 }, &mut out, most);
    out.done()
}

/// Every folder's files, read now.
pub fn read_all() -> Vec<Arc<Files>> {
    read_these(&roots())
}

fn read_these(roots: &[Root]) -> Vec<Arc<Files>> {
    let mut left = MOST;
    roots
        .iter()
        .map(|r| {
            let f = read(&r.path, r.deep, left);
            left -= f.len();
            Arc::new(f)
        })
        .collect()
}

/// Whether a change (its path below a watched folder) is one that search shows. Pure.
fn matters(path: &str) -> bool {
    shows(path) && path.split('\\').count() <= DEEP + 1
}

/// Whether nothing in a path is for programs only. Pure.
pub fn shows(path: &str) -> bool {
    let (folders, name) = path.rsplit_once('\\').unwrap_or(("", path));
    !junk(name) && !skipped(name) && folders.split('\\').all(|p| !skipped(p) && enter(p))
}

/// When something that changed is read again: once it has been quiet for a moment, or a while after the first change when it
/// never is; and never so often that reading takes more than a fiftieth of the time.
#[derive(Default)]
struct Due {
    first: Option<Instant>,
    last: Option<Instant>,
    /// When it may be read again at the earliest.
    not_before: Option<Instant>,
}

const QUIET: Duration = Duration::from_secs(2);
const LONGEST: Duration = Duration::from_secs(30);

impl Due {
    fn changed(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    fn at(&self) -> Option<Instant> {
        let at = (self.last? + QUIET).min(self.first? + LONGEST);
        Some(self.not_before.map_or(at, |n| at.max(n)))
    }

    fn read(&mut self, now: Instant, took: Duration) {
        *self = Due { not_before: Some(now + took * 50), ..Due::default() };
    }
}

/// How many folders are watched: Windows waits for 64 things at once, and the apps' are some of them.
const WATCHED: usize = 56;
/// How often everything is read again, whatever Windows says; and what is not watched (a folder on a server).
const REGULARLY: Duration = Duration::from_secs(6 * 3600);
const UNWATCHED: Duration = Duration::from_secs(30 * 60);

/// Reads everything, tells it, and goes on telling what changes. Never returns: for a thread of its own, with COM.
pub fn follow(tell: impl Fn(News)) {
    let mut first = true;
    loop {
        follow_these(&roots(), &tell, first);
        first = false;
    }
}

/// Until there are other folders than these.
fn follow_these(folders: &[Root], tell: &impl Fn(News), first: bool) {
    let mut w = Watch::default();
    // Watched before it is read: nothing comes in between unnoticed.
    for (i, r) in folders.iter().enumerate().take(WATCHED) {
        w.folder(i, &r.path, if r.deep { Of::Names } else { Of::Here });
    }
    // Where installers put shortcuts, and where each Store app gets a folder.
    let apps_id = folders.len();
    for id in [FOLDERID_Programs, FOLDERID_CommonPrograms, FOLDERID_PublicDesktop] {
        if let Some(p) = apps::known_folder(&id) {
            w.folder(apps_id, &p, Of::Names);
        }
    }
    if let Some(p) = apps::known_folder(&FOLDERID_LocalAppData) {
        w.folder(apps_id, &p.join("Packages"), Of::Folders);
    }

    let mut files = read_these(folders);
    tell(News { apps: first.then(apps::list_apps), files: Some(files.clone()) });
    // From here on it is nobody's hurry: Windows gives this thread the processor and the disk when nobody else wants them.
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }

    let mut due: Vec<Due> = (0..=apps_id).map(|_| Due::default()).collect();
    if !first {
        // What came just now may have been an app's.
        due[apps_id].changed(Instant::now());
    }
    // An installer is not done when its shortcut is there: the apps are read once more a little later.
    // Nor is Windows' list of apps sure to be whole right after sign-in.
    let mut apps_again = first.then(|| Instant::now() + LONGEST);
    let start = Instant::now();
    let (mut regular, mut unwatched) = (start + REGULARLY, start + UNWATCHED);
    loop {
        let next = due.iter().filter_map(Due::at).chain(apps_again).chain([regular, unwatched]).min().unwrap_or(regular);
        if let Some(c) = w.wait(Some(next.saturating_duration_since(Instant::now()))) {
            let all = c.id == apps_id;
            if c.names.is_none_or(|n| all || n.iter().any(|n| matters(n))) {
                due[c.id].changed(Instant::now());
            }
            continue;
        }
        let now = Instant::now();
        if now >= regular {
            regular = now + REGULARLY;
            due.iter_mut().for_each(|d| d.changed(now));
        }
        if now >= unwatched {
            unwatched = now + UNWATCHED;
            (0..=apps_id).filter(|i| !w.has(*i)).for_each(|i| due[i].changed(now));
        }
        let ready = |d: &Due| d.at().is_some_and(|t| t <= now);
        if ready(&due[0]) && roots() != folders {
            return;
        }
        let mut news = News { apps: None, files: None };
        for (i, root) in folders.iter().enumerate() {
            if ready(&due[i]) {
                let others: usize = files.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, f)| f.len()).sum();
                let t = Instant::now();
                files[i] = Arc::new(read(&root.path, root.deep, MOST.saturating_sub(others)));
                due[i].read(Instant::now(), t.elapsed());
                news.files = Some(files.clone());
            }
        }
        let again = apps_again.is_some_and(|t| t <= now);
        if ready(&due[apps_id]) || again {
            let t = Instant::now();
            news.apps = Some(apps::list_apps());
            due[apps_id].read(Instant::now(), t.elapsed());
            apps_again = (!again).then(|| Instant::now() + LONGEST);
        }
        if news.apps.is_some() || news.files.is_some() {
            tell(news);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_folder() {
        let dir = std::env::temp_dir().join(format!("hull-index-test-{}", std::process::id()));
        let deep = (1..=DEEP).map(|n| n.to_string()).collect::<Vec<_>>().join("\\");
        let all = [
            "Plan.txt",
            "a\\b\\deep.txt",
            &format!("{deep}\\in.txt"),
            "node_modules\\x\\no.txt",
            ".hidden\\no.txt",
            "hidden\\no.txt",
            &format!("{deep}\\13\\no.txt"),
            // Made by a project's tools, and a "build" that is not.
            "app\\package.json",
            "app\\dist\\no.txt",
            "house\\build\\wall.txt",
            "python\\pyvenv.cfg",
            "python\\Lib\\no.txt",
            "Epic Games\\Fort\\no.txt",
            "no.dll",
        ];
        for f in all {
            let f = dir.join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "").unwrap();
        }
        assert!(std::process::Command::new("attrib").arg("+h").arg(dir.join("hidden")).status().unwrap().success());
        let files = [Arc::new(read(&dir, true, MOST))];
        let find = |q: &str| crate::sys::find::files_only(&files, q, 9).into_iter().map(|e| e.target).collect::<Vec<_>>();
        assert_eq!(find("deep"), [apps::Target::Path(dir.join("a\\b\\deep.txt").to_string_lossy().into_owned())]);
        assert_eq!((find("plan").len(), find("in.txt").len(), find("wall").len(), find("epic").len()), (1, 1, 1, 1));
        for no in ["no.txt", "no.dll", "dist", "hidden", "node_modules"] {
            assert!(find(no).is_empty(), "{no}");
        }
        assert_eq!(read(&dir, true, 3).len(), 3);
        // The folder itself only: Plan.txt, a, 1, app, house, python, Epic Games.
        assert_eq!(read(&dir, false, MOST).len(), 7);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_users_folder_and_what_is_elsewhere() {
        let p = |s: &str| PathBuf::from(s);
        let r = all_roots(p(r"C:\Users\me"), vec![p(r"C:\Users\me\code"), p(r"C:\Users\me\Desktop"), p(r"C:\Users\me\OneDrive")], vec![p(r"c:\users\me\desktop"), p(r"C:\Users\me\OneDrive\Documents"), p(r"D:\Music"), p(r"C:\Users\me2\Videos")]);
        let paths: Vec<_> = r.iter().map(|r| r.path.to_str().unwrap()).collect();
        assert_eq!(paths, [r"C:\Users\me", r"c:\users\me\desktop", r"D:\Music", r"C:\Users\me2\Videos", r"C:\Users\me\code", r"C:\Users\me\OneDrive"]);
        assert!(!r[0].deep && r[1..].iter().all(|r| r.deep));
    }

    #[test]
    fn only_changes_that_show_matter() {
        assert!(matters("new.txt") && matters(r"a\b\new.txt") && matters(r"1\2\3\4\5\6\7\8\9\10\11\12\in.txt") && matters("steamapps"));
        for no in [r"app\target\debug\x.o", r"web\Node_Modules\y.js", r".git\index.lock", r"1\2\3\4\5\6\7\8\9\10\11\12\13\out.txt", "a.crdownload", "~$letter.docx", r"steamapps\common\a.txt"] {
            assert!(!matters(no), "{no}");
        }
    }

    /// For real, in the user's own folder for some seconds: `cargo test -- --ignored new_folder`.
    #[test]
    #[ignore]
    fn a_new_folder_and_what_comes_into_it() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || crate::util::with_mta(|| follow(|n| _ = tx.send(n))));
        let name = format!("hull index test {}", std::process::id());
        let dir = apps::known_folder(&FOLDERID_Profile).unwrap().join(&name);
        let comes = |q: &str, want: usize| {
            let end = Instant::now() + Duration::from_secs(40);
            while let Ok(n) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
                if n.files.is_some_and(|f| crate::sys::find::files_only(&f, q, 9).len() == want) {
                    return true;
                }
            }
            false
        };
        assert!(comes(&name, 0), "read once");
        std::fs::create_dir(&dir).unwrap();
        let folder = comes(&name, 1);
        std::fs::create_dir(dir.join("below")).unwrap();
        std::fs::write(dir.join("below\\zq hull live.txt"), "").unwrap();
        let file = comes("zq hull live", 1);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(folder && file && comes(&name, 0), "folder {folder}, file {file}");
    }

    #[test]
    fn read_again_soon_but_not_all_the_time() {
        let t = Instant::now();
        let s = Duration::from_secs;
        let mut d = Due::default();
        assert_eq!(d.at(), None);
        d.changed(t);
        assert_eq!(d.at(), Some(t + QUIET));
        // One after another without end: read all the same.
        for i in 1..100 {
            d.changed(t + s(i));
        }
        assert_eq!(d.at(), Some(t + LONGEST));
        // A slow one is not read again and again.
        d.read(t + s(30), s(4));
        assert_eq!(d.at(), None);
        d.changed(t + s(31));
        assert_eq!(d.at(), Some(t + s(230)));
    }
}
