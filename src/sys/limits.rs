//! How much of an AI plan is used, from what the programs themselves say; Hull reads no key.
//!
//! - **Claude Code** hands its limits to its status line. `hull limits claude`, set as that command, writes them down, a file
//!   for each account: whose they are is in `.claude.json`, beside its settings. It is also asked (`refresh`), by a request
//!   that is answered without a model: nothing of the plan is used.
//! - **Codex** writes them into its sessions (`~/.codex/sessions`, a line for each count of tokens); the newest is read. Its
//!   account is only in the file with its keys, which stays closed.
//! - **Anything else**: a file in `%LOCALAPPDATA%\Hull\limits` like
//!   `{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": 1798761600}]}`.
//!
//! Two accounts of one program each have a folder of their own (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`).

use std::path::{Path, PathBuf};

use crate::cli::json::J;

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// "5 h", "7 d", or what its file calls it.
    pub label: String,
    /// 0 to 1.
    pub used: f32,
    /// When it starts over, in seconds since 1970.
    pub resets: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    /// Its file's name, or its folder: what taking it away goes by.
    pub id: String,
    /// The program or the company: "Claude", "Codex", or what its file calls it.
    pub name: String,
    /// Who is signed in, and the plan ("Max 5x"); empty when it is not known.
    pub email: String,
    pub plan: String,
    pub windows: Vec<Window>,
}

/// Codex in its usual folder, as an account goes by.
pub const CODEX: &str = "codex";

/// What the user chose: more folders to read, and which accounts not to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub folders: Vec<String>,
    pub off: Vec<String>,
}

impl Account {
    /// The most used of its limits: the one that ends the work first.
    pub fn worst(&self) -> f32 {
        self.windows.iter().map(|w| w.used).fold(0.0, f32::max)
    }

    /// Whose it is in a word or two: the address (its beginning, unless `whole`), or the folder of one that says none.
    pub fn who(&self, whole: bool) -> String {
        if self.email.is_empty() {
            return if self.id.contains(['\\', '/']) { crate::util::file_name(&self.id).trim_start_matches('.').to_string() } else { String::new() };
        }
        if whole { self.email.clone() } else { masked(&self.email) }
    }

    /// Its line's name, beside its logo: whose it is, with the program's name where the logo or the address do not say it.
    pub fn title(&self, whole: bool) -> String {
        let who = self.who(whole);
        if who.is_empty() {
            self.name.clone()
        } else if !self.email.is_empty() && matches!(self.name.as_str(), "Claude" | "Codex") {
            who
        } else {
            format!("{}, {who}", self.name)
        }
    }

    /// "5 h 17%, 7 d 90%".
    pub fn said(&self) -> String {
        self.windows.iter().map(|w| format!("{} {:.0}%", w.label, w.used * 100.0).trim_start().to_string()).collect::<Vec<_>>().join(", ")
    }
}

/// "ana.smith@mail.example" → "an•••@mail.example": enough to tell two apart, not enough to write to. Pure.
pub fn masked(email: &str) -> String {
    let (name, at) = email.split_once('@').unwrap_or((email, ""));
    let keep = if name.chars().count() > 4 { 2 } else { 1 };
    let start: String = name.chars().take(keep).collect();
    if at.is_empty() { format!("{start}•••") } else { format!("{start}•••@{at}") }
}

/// "claude_max" and "default_claude_max_5x" → "Max 5x". Pure.
fn plan_name(kind: &str, tier: &str) -> String {
    let times = ["20x", "5x"].into_iter().find(|t| tier.ends_with(t));
    let word = kind.trim_start_matches("claude_").replace('_', " ");
    let mut c = word.chars();
    let word = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    match times {
        Some(t) if !word.is_empty() => format!("{word} {t}"),
        _ => word,
    }
}

pub fn folder() -> PathBuf {
    crate::aside::data_folder().join("limits")
}

/// "5 h", "7 d". Pure.
fn length(minutes: f64) -> String {
    // Codex says 299 for five hours.
    let h = (minutes / 60.0).round() as i64;
    if h >= 48 { format!("{} d", (h as f64 / 24.0).round()) } else { format!("{} h", h.max(1)) }
}

/// A limit that has started over since is unused. Pure.
fn window(label: String, percent: f64, resets: Option<i64>, now: i64) -> Window {
    let over = resets.is_some_and(|r| r <= now);
    Window { label, used: if over { 0.0 } else { (percent / 100.0).clamp(0.0, 1.0) as f32 }, resets: resets.filter(|_| !over) }
}

/// What Claude Code gives its status line. Pure.
pub fn claude(j: &J, now: i64) -> Option<Account> {
    let r = j.get("rate_limits")?;
    let windows: Vec<Window> = [("five_hour", "5 h"), ("seven_day", "7 d"), ("spend_limit", "Spend")]
        .iter()
        .filter_map(|(k, label)| {
            let w = r.get(k)?;
            Some(window(label.to_string(), w.get("used_percentage")?.num()?, w.get("resets_at").and_then(J::num).map(|n| n as i64), now))
        })
        .collect();
    (!windows.is_empty()).then(|| Account { id: "claude.json".into(), name: "Claude".into(), windows, ..Default::default() })
}

/// The last limits in what Codex wrote; `written`: when that was. Pure.
fn codex(text: &str, written: i64, now: i64) -> Option<Account> {
    let j = text.lines().rev().filter(|l| l.contains("\"rate_limits\"")).find_map(|l| {
        let j = J::parse(l)?;
        let r = j.get("payload").and_then(|p| p.get("rate_limits")).or_else(|| j.get("rate_limits"))?.clone();
        (r.get("primary").is_some() || r.get("secondary").is_some()).then_some(r)
    })?;
    let windows: Vec<Window> = ["primary", "secondary"]
        .iter()
        .filter_map(|k| {
            let w = j.get(k)?;
            let n = |k: &str| w.get(k).and_then(J::num);
            // Older versions said in how long, not when.
            let resets = n("resets_at").map(|t| t as i64).or_else(|| n("resets_in_seconds").map(|s| written + s as i64));
            Some(window(length(n("window_minutes").unwrap_or(300.0)), n("used_percent")?, resets, now))
        })
        .collect();
    let plan = j.get("plan_type").and_then(J::str).map(|p| plan_name(p, "")).unwrap_or_default();
    (!windows.is_empty()).then(|| Account { id: CODEX.into(), name: "Codex".into(), plan, windows, ..Default::default() })
}

/// A file of the user's own, or one written down for Claude. Pure.
fn own(id: &str, j: &J, now: i64) -> Option<Account> {
    let windows: Vec<Window> = j
        .get("windows")?
        .list()
        .iter()
        .filter_map(|w| {
            let used = w.get("used")?.num()?;
            let percent = match w.get("of").and_then(J::num) {
                Some(of) if of > 0.0 => used / of * 100.0,
                _ => used,
            };
            let resets = w.get("resets_at").and_then(|r| r.num().map(|n| n as i64).or_else(|| super::when::date(r.str()?).map(|d| d * 86_400)));
            Some(window(w.get("label").and_then(J::str).unwrap_or("").to_string(), percent, resets, now))
        })
        .collect();
    let s = |k: &str| j.get(k).and_then(J::str).unwrap_or("").to_string();
    let name = Some(s("name")).filter(|n| !n.is_empty()).unwrap_or("Limits".into());
    (!windows.is_empty()).then(|| Account { id: id.into(), name, email: s("email"), plan: s("plan"), windows })
}

fn to_json(a: &Account) -> J {
    let w = a.windows.iter().map(|w| J::obj([("label", J::s(&w.label)), ("used", J::N((w.used as f64 * 1000.0).round() / 10.0)), ("resets_at", J::opt(w.resets, |r| J::N(r as f64)))])).collect();
    J::obj([("name", J::s(&a.name)), ("email", J::s(&a.email)), ("plan", J::s(&a.plan)), ("windows", J::A(w))])
}

/// The file of a Claude account: one for each address, which is not in its name. Pure.
fn claude_file(email: &str) -> String {
    if email.is_empty() {
        return "claude.json".into();
    }
    // FNV-1a: the same in every version of Hull, which the standard library's is not.
    let h = email.trim().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("claude-{:08x}.json", h as u32)
}

/// Whose limits these are: whoever is signed in to Claude Code in the folder now.
pub fn signed(mut a: Account, folder: &Path) -> Account {
    (a.email, a.plan) = signed_in(folder);
    a.id = claude_file(&a.email);
    a
}

/// Writes an account down (`hull limits claude`), if it says something new.
pub fn keep(a: &Account) -> std::io::Result<()> {
    // Before Hull told accounts apart there was one file.
    if a.id != "claude.json" {
        let _ = std::fs::remove_file(folder().join("claude.json"));
    }
    let p = folder().join(&a.id);
    let text = to_json(a).to_string();
    if std::fs::read_to_string(&p).is_ok_and(|t| t == text) {
        return Ok(());
    }
    std::fs::create_dir_all(folder())?;
    // Several sessions may write at once.
    let new = p.with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&new, text)?;
    std::fs::rename(&new, p)
}

/// How Claude Code is set up: whether Hull is its status line, which is where it says its limits.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Link {
    /// It is not on this PC.
    #[default]
    Missing,
    /// It has no status line yet.
    Can,
    Ours,
    /// It has another one, or settings that cannot be read: they are left alone.
    Other,
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default()
}

/// The folder of Claude Code, and of Codex, where no other is chosen.
pub fn claude_folder() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| home().join(".claude"))
}

fn codex_folder() -> PathBuf {
    std::env::var_os("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".codex"))
}

pub fn claude_settings(folder: &Path) -> PathBuf {
    folder.join("settings.json")
}

/// Who is signed in to Claude Code, and the plan. No key is in that file.
fn signed_in(folder: &Path) -> (String, String) {
    // Its usual folder has the file beside it, any other one inside.
    let usual = std::env::var_os("CLAUDE_CONFIG_DIR").is_none() && folder == claude_folder();
    let p = if usual { home().join(".claude.json") } else { folder.join(".claude.json") };
    let j = std::fs::read_to_string(p).ok().and_then(|t| J::parse(t.trim_start_matches('\u{feff}')));
    j.as_ref().and_then(|j| j.get("oauthAccount")).map(whose).unwrap_or_default()
}

/// Pure.
fn whose(j: &J) -> (String, String) {
    let s = |k: &str| j.get(k).and_then(J::str).unwrap_or("");
    let tier = Some(s("userRateLimitTier")).filter(|t| !t.is_empty()).unwrap_or(s("organizationRateLimitTier"));
    (s("emailAddress").to_string(), plan_name(s("organizationType"), tier))
}

/// What its settings (None: there is no file) say of the status line. Pure.
fn link_in(text: Option<&str>) -> Link {
    let Some(t) = text.map(|t| t.trim_start_matches('\u{feff}')).filter(|t| !t.trim().is_empty()) else { return Link::Can };
    match J::parse(t) {
        Some(j @ J::O(_)) => match j.get("statusLine") {
            None => Link::Can,
            Some(l) if l.get("command").and_then(J::str).is_some_and(|c| c.contains("limits claude")) => Link::Ours,
            Some(_) => Link::Other,
        },
        _ => Link::Other,
    }
}

fn settings_text(p: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(p) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Claude's settings could not be read ({e})")),
    }
}

fn link(folder: &Path) -> Link {
    if !folder.is_dir() {
        return Link::Missing;
    }
    settings_text(&claude_settings(folder)).map_or(Link::Other, |t| link_in(t.as_deref()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Claude,
    Codex,
}

/// Claude Code or Codex in a folder of this PC.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub tool: Tool,
    pub folder: PathBuf,
    /// Its usual folder, not one more.
    pub usual: bool,
    /// Who is signed in (Claude Code only).
    pub email: String,
    /// Of Codex: `Ours` while it is read, `Can` while it is not.
    pub link: Link,
}

impl Place {
    /// As an account of Codex goes by.
    pub fn id(&self) -> String {
        if self.usual { CODEX.into() } else { self.folder.to_string_lossy().into_owned() }
    }

    pub fn name(&self) -> &'static str {
        if self.tool == Tool::Claude { "Claude" } else { "Codex" }
    }

    /// Whose it is, or the folder that tells it from the usual one.
    pub fn title(&self, whole: bool) -> String {
        let id = if self.usual { String::new() } else { self.id() };
        let a = Account { id, name: self.name().into(), email: self.email.clone(), ..Default::default() };
        if self.email.is_empty() && self.tool == Tool::Claude { a.title(whole).replacen("Claude", "Claude Code", 1) } else { a.title(whole) }
    }
}

/// Which program a folder is of, by the files it has. None: neither.
pub fn tool_of(folder: &Path) -> Option<Tool> {
    let has = |n: &str| folder.join(n).exists();
    if has(".claude.json") || has("settings.json") || has("projects") {
        Some(Tool::Claude)
    } else if has("sessions") || has("auth.json") || has("config.toml") {
        Some(Tool::Codex)
    } else {
        None
    }
}

/// Every folder of Claude Code and Codex: the usual ones, those beside them (`.claude-work`), and the chosen ones.
pub fn places(c: &Choice) -> Vec<Place> {
    let (claude, codex) = (claude_folder(), codex_folder());
    let mut beside: Vec<PathBuf> = std::fs::read_dir(home())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.starts_with(".claude") || n.starts_with(".codex")
        })
        .map(|e| e.path())
        .collect();
    beside.sort();
    let mut all: Vec<(Tool, PathBuf, bool)> = Vec::new();
    all.extend(claude.is_dir().then(|| (Tool::Claude, claude.clone(), true)));
    all.extend(codex.is_dir().then(|| (Tool::Codex, codex.clone(), true)));
    for p in beside.into_iter().chain(c.folders.iter().map(PathBuf::from)).filter(|p| p.is_dir()) {
        if !all.iter().any(|a| a.1 == p) {
            all.extend(tool_of(&p).map(|t| (t, p, false)));
        }
    }
    all.into_iter()
        .map(|(tool, folder, usual)| {
            let mut p = Place { tool, email: String::new(), link: Link::Can, folder, usual };
            if tool == Tool::Claude {
                (p.email, p.link) = (signed_in(&p.folder).0, link(&p.folder));
            } else if codex_shown(&p.id(), c) {
                p.link = Link::Ours;
            }
            p
        })
        .collect()
}

/// Codex is read in its usual folder unless it was taken away, and in the chosen ones. Pure.
fn codex_shown(id: &str, c: &Choice) -> bool {
    if id == CODEX { !c.off.iter().any(|o| o == CODEX) } else { c.folders.iter().any(|f| f == id) }
}

/// Hull's status line as it stands in the settings of Claude Code.
pub fn status_line() -> String {
    let exe = std::env::current_exe().unwrap_or_default().with_file_name("hull.com");
    // Claude Code runs it in Git Bash or PowerShell: whole slashes, and no spaces to quote, are read alike by both.
    let short = if exe.to_string_lossy().contains(' ') { short_path(&exe) } else { None };
    let p = short.unwrap_or_else(|| exe.to_string_lossy().into_owned()).replace('\\', "/");
    let p = if p.contains(' ') { format!("\"{p}\"") } else { p };
    let line = J::obj([("type", J::s("command")), ("command", J::s(format!("{p} limits claude")))]);
    format!("\"statusLine\": {line}")
}

fn short_path(p: &Path) -> Option<String> {
    let w = crate::util::wide(&p.to_string_lossy());
    let mut b = [0u16; 512];
    let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(windows::core::PCWSTR(w.as_ptr()), Some(&mut b)) } as usize;
    (n > 0 && n < b.len()).then(|| String::from_utf16_lossy(&b[..n]))
}

/// The settings with the status line put in first; everything else stays as it is written. None: not without breaking them.
/// Pure.
fn with_line(text: Option<&str>, line: &str) -> Option<String> {
    let t = text.unwrap_or("");
    if t.trim_start_matches('\u{feff}').trim().is_empty() {
        return Some(format!("{{\n  {line}\n}}\n"));
    }
    if link_in(Some(t)) != Link::Can {
        return None;
    }
    let (before, after) = t.split_at(t.find('{')? + 1);
    let comma = if after.trim_start().starts_with('}') { "\n" } else { "," };
    let new = format!("{before}\n  {line}{comma}{after}");
    (link_in(Some(&new)) == Link::Ours).then_some(new)
}

/// Where the value under a name of the outermost object is: from the name's quote to the value's end. Pure.
fn span_of(t: &str, key: &str) -> Option<(usize, usize)> {
    let b = t.as_bytes();
    let string_end = |mut i: usize| {
        i += 1;
        while i < b.len() && b[i] != b'"' {
            i += if b[i] == b'\\' { 2 } else { 1 };
        }
        i + 1
    };
    let (mut i, mut depth) = (0, 0);
    let mut from = None;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let end = string_end(i);
                let after = t.get(end..)?.trim_start();
                if depth == 1 && from.is_none() && after.starts_with(':') && t.get(i + 1..end - 1) == Some(key) {
                    from = Some(i);
                }
                i = end;
                continue;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth -= 1;
                if depth == 0 && let Some(f) = from {
                    return Some((f, i));
                }
            }
            b',' if depth == 1 && let Some(f) = from => return Some((f, i)),
            _ => {}
        }
        i += 1;
    }
    None
}

/// The settings without Hull's status line; everything else stays as it is written. None: not without breaking them. Pure.
fn without_line(t: &str) -> Option<String> {
    if link_in(Some(t)) != Link::Ours {
        return None;
    }
    let (from, to) = span_of(t, "statusLine")?;
    let (before, after) = (&t[..from], &t[to..]);
    // The comma after it goes with it, or the one before it when it was the last.
    let new = match after.strip_prefix(',') {
        Some(rest) => format!("{}{}", before.trim_end(), rest),
        None => format!("{}{}", before.trim_end().trim_end_matches(','), after),
    };
    let rest = |t: &str| match J::parse(t.trim_start_matches('\u{feff}')) {
        Some(J::O(mut v)) => {
            v.retain(|x| x.0 != "statusLine");
            Some(v)
        }
        _ => None,
    };
    (link_in(Some(&new)) == Link::Can && rest(&new) == rest(t)).then_some(new)
}

fn write_settings(p: &Path, text: &str) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Claude's settings could not be written ({e})");
    let tmp = p.with_file_name("settings.json.hull-new");
    std::fs::write(&tmp, text).map_err(failed)?;
    std::fs::rename(&tmp, p).map_err(failed)
}

/// Makes Hull the status line of the Claude Code in a folder. Its settings as they were stay beside them.
pub fn connect(folder: &Path) -> Result<(), String> {
    let p = claude_settings(folder);
    let old = settings_text(&p)?;
    let new = with_line(old.as_deref(), &status_line()).ok_or("Claude's settings could not be changed")?;
    if old.is_some() {
        std::fs::copy(&p, p.with_file_name("settings.json.before-hull")).map_err(|e| format!("Claude's settings could not be written ({e})"))?;
    }
    write_settings(&p, &new)
}

/// Takes Hull's status line out again. One that is not there, or another one, is left as it is.
pub fn disconnect(folder: &Path) -> Result<(), String> {
    let p = claude_settings(folder);
    match settings_text(&p)? {
        Some(t) if link_in(Some(&t)) == Link::Ours => write_settings(&p, &without_line(&t).ok_or("Claude's settings could not be changed")?),
        _ => Ok(()),
    }
}

/// Takes a Claude account away: what was written down for it, and Hull's status line where it is the one signed in, or
/// it would be back with the next answer.
pub fn forget_claude(a: &Account, c: &Choice) -> Result<(), String> {
    for p in places(c).iter().filter(|p| p.tool == Tool::Claude && p.email.eq_ignore_ascii_case(&a.email)) {
        disconnect(&p.folder)?;
    }
    match std::fs::remove_file(folder().join(&a.id)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("It could not be deleted ({e})")),
        _ => Ok(()),
    }
}

/// Whether Hull wrote it down for Claude Code, and did not find it in a file of another program. Pure.
pub fn is_claude(id: &str) -> bool {
    id == "claude.json" || id.strip_prefix("claude-").and_then(|r| r.strip_suffix(".json")).is_some_and(|h| h.len() == 8 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A file to fill in for any other program: it shows at once. Its path.
pub fn make_own() -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder())?;
    let p = (1..100).map(|i| folder().join(if i == 1 { "my-limit.json".into() } else { format!("my-limit-{i}.json") })).find(|p| !p.exists()).unwrap_or_else(|| folder().join("my-limit.json"));
    let text = "{\n  \"name\": \"My limit\",\n  \"email\": \"\",\n  \"plan\": \"\",\n  \"windows\": [\n    { \"label\": \"Month\", \"used\": 40, \"of\": 200, \"resets_at\": \"2027-02-01\" }\n  ]\n}\n";
    std::fs::File::create_new(&p).and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))?;
    Ok(p)
}

/// The end of a file: sessions grow to many megabytes.
fn tail(p: &Path, most: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(p).ok()?;
    let n = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(n.saturating_sub(most))).ok()?;
    let mut b = Vec::new();
    f.take(most).read_to_end(&mut b).ok()?;
    Some(String::from_utf8_lossy(&b).into_owned())
}

/// The newest sessions of Codex: its folders are named by year, month and day.
fn sessions(folder: &Path) -> Vec<(PathBuf, i64)> {
    let mut dirs = vec![folder.join("sessions")];
    // The last two of each, so the first of a month still finds the day before.
    for _ in 0..3 {
        let mut next: Vec<PathBuf> = dirs.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
        next.sort();
        dirs = next.split_off(next.len().saturating_sub(2));
    }
    let mut files: Vec<(PathBuf, i64)> = dirs
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)))
        .collect();
    files.sort_by_key(|f| -f.1);
    files.truncate(4);
    files
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Every account there is something about: by company, those of one beside each other.
pub fn read(c: &Choice) -> Vec<Account> {
    let now = unix_now();
    let mut out: Vec<Account> = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    for p in files.into_iter().take(24) {
        let id = crate::util::file_name(&p.to_string_lossy()).to_string();
        if c.off.contains(&id) {
            continue;
        }
        let a = std::fs::read_to_string(&p).ok().filter(|t| t.len() < 1 << 20).and_then(|t| J::parse(&t)).and_then(|j| own(&id, &j, now));
        // Written before Hull told accounts apart: it is of whoever is signed in.
        out.extend(a.map(|a| if id == "claude.json" { signed(a, &claude_folder()) } else { a }).inspect(|a| {
            if a.id != id {
                let _ = keep(a);
            }
        }));
    }
    let chosen = c.folders.iter().map(PathBuf::from).filter(|p| tool_of(p) == Some(Tool::Codex)).map(|p| (p.to_string_lossy().into_owned(), p));
    for (id, folder) in [(CODEX.to_string(), codex_folder())].into_iter().chain(chosen).filter(|x| codex_shown(&x.0, c)) {
        let a = sessions(&folder).into_iter().find_map(|(p, at)| codex(&tail(&p, 512 << 10)?, at, now));
        out.extend(a.map(|a| Account { id, ..a }));
    }
    let rank = |a: &Account| match a.name.as_str() {
        "Claude" => 0,
        "Codex" => 1,
        _ => 2,
    };
    out.sort_by(|a, b| (rank(a), &a.name, &a.email, &a.id).cmp(&(rank(b), &b.name, &b.email, &b.id)));
    out.dedup_by(|a, b| a.id == b.id);
    out
}

/// "2026-12-28T08:30:00.12+00:00" in seconds since 1970. Pure.
fn moment(s: &str) -> Option<i64> {
    let (day, rest) = (super::when::date(s.get(..10)?)?, s.get(11..)?);
    let two = |s: &str, i: usize| s.get(i..i + 2)?.parse::<i64>().ok();
    let secs = two(rest, 0)? * 3600 + two(rest, 3)? * 60 + two(rest, 6).unwrap_or(0);
    let off = match rest.find(['+', '-']) {
        Some(i) => (two(rest, i + 1)? * 3600 + two(rest, i + 4).unwrap_or(0) * 60) * if rest[i..].starts_with('-') { -1 } else { 1 },
        None => 0,
    };
    Some(day * 86_400 + secs - off)
}

/// What Claude Code answers when it is asked for its limits: a line of its output. None: another line. Pure.
fn answer(line: &str, now: i64) -> Option<Result<Vec<Window>, String>> {
    let j = J::parse(line)?;
    let r = j.get("response").filter(|_| j.get("type").and_then(J::str) == Some("control_response"))?;
    let limits = r.get("response").and_then(|r| r.get("rate_limits"));
    let v: Vec<Window> = [("five_hour", "5 h"), ("seven_day", "7 d")]
        .iter()
        .filter_map(|(k, label)| {
            let w = limits?.get(k)?;
            Some(window(label.to_string(), w.get("utilization")?.num()?, w.get("resets_at").and_then(J::str).and_then(moment), now))
        })
        .collect();
    Some(if v.is_empty() { Err("Claude Code told no limits".into()) } else { Ok(v) })
}

/// Asks the Claude Code of a folder for its limits. It asks its own company, signed in as it is; the request goes to no
/// model. None of its settings, hooks or servers are loaded, and nothing is kept of it.
pub fn ask_claude(folder: &Path, usual: bool) -> Result<Vec<Window>, String> {
    use std::io::{BufRead, Write};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const FLAGS: [&str; 10] = ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--strict-mcp-config", "--no-session-persistence", "--setting-sources", ""];
    let start = |exe: &Path| {
        let mut c = Command::new(exe);
        c.args(FLAGS).current_dir(std::env::temp_dir()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
        if !usual {
            c.env("CLAUDE_CONFIG_DIR", folder);
        }
        c.spawn().ok()
    };
    let own = home().join(r".local\bin\claude.exe");
    let mut p = [own.as_path(), Path::new("claude.exe"), Path::new("claude.cmd")].into_iter().find_map(start).ok_or("Claude Code was not found")?;
    let (mut to, from) = (p.stdin.take().ok_or("")?, p.stdout.take().ok_or("")?);
    let _ = to.write_all(b"{\"type\":\"control_request\",\"request_id\":\"hull\",\"request\":{\"subtype\":\"get_usage\",\"skip_behaviors\":true}}\n");
    let _ = to.flush();
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut lines = std::io::BufReader::new(from).lines().map_while(Result::ok);
        if let Some(a) = lines.find_map(|l| answer(&l, unix_now())) {
            let _ = tell.send(a);
        }
        // Read to the end, so that it can end.
        lines.for_each(drop);
    });
    let r = told.recv_timeout(std::time::Duration::from_secs(20)).unwrap_or_else(|_| Err("Claude Code did not answer".into()));
    // With nothing more to read it ends by itself.
    drop(to);
    for _ in 0..30 {
        if !matches!(p.try_wait(), Ok(None)) {
            return r;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = p.kill();
    let _ = p.wait();
    r
}

/// Has every Claude Code that is connected, or whose limits show, tell them anew, and writes them down. Codex tells only what is
/// in its sessions.
pub fn refresh(c: &Choice) -> Result<(), String> {
    let mut r = Ok(());
    for p in places(c).into_iter().filter(|p| p.tool == Tool::Claude) {
        let mut a = signed(Account { name: "Claude".into(), ..Default::default() }, &p.folder);
        let known = std::fs::read_to_string(folder().join(&a.id)).ok().and_then(|t| J::parse(&t)).and_then(|j| own(&a.id, &j, unix_now()));
        // One that was taken away stays away.
        if c.off.contains(&a.id) || p.link != Link::Ours && known.is_none() {
            continue;
        }
        match ask_claude(&p.folder, p.usual) {
            Ok(v) => {
                a.windows = v;
                // What only its status line tells stays as it was.
                let more = known.into_iter().flat_map(|k| k.windows).filter(|w| !a.windows.iter().any(|n| n.label == w.label)).collect::<Vec<_>>();
                a.windows.extend(more);
                r = r.and(keep(&a).map_err(|e| e.to_string()));
            }
            Err(e) => r = Err(e),
        }
    }
    r
}

/// What agents tell: `hull agent` reads it from their hooks.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub who: String,
    pub title: String,
    pub body: String,
    /// It waits for the user.
    pub asks: bool,
}

/// A hook of Claude Code (`Stop`, `Notification`) or the `notify` program of Codex, as JSON. None: nothing to tell. Pure.
pub fn told(j: &J) -> Option<Told> {
    let s = |k: &str| j.get(k).and_then(J::str).unwrap_or("").trim().to_string();
    let short = |t: String| {
        let line = t.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string();
        if line.chars().count() > 140 { line.chars().take(139).collect::<String>() + "…" } else { line }
    };
    let dir = s("cwd");
    let project = crate::util::file_name(dir.trim_end_matches(['\\', '/'])).to_string();
    let head = |said: &str| if project.is_empty() { said.to_string() } else { format!("{project}: {said}") };
    if s("type") == "agent-turn-complete" {
        return Some(Told { who: "Codex".into(), title: head("done"), body: short(s("last-assistant-message")), asks: false });
    }
    let who = "Claude Code".to_string();
    match s("hook_event_name").as_str() {
        "Stop" => Some(Told { who, title: head("done"), body: short(s("last_assistant_message")), asks: false }),
        "Notification" => {
            let title = match s("notification_type").as_str() {
                "permission_prompt" => "needs your permission",
                "auth_success" => return None,
                "agent_completed" => "an agent is done",
                _ => "is waiting for you",
            };
            Some(Told { who, title: head(title), body: short(s("message")), asks: title != "an agent is done" })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_code_answers_with_its_limits() {
        let line = r#"{"type":"control_response","response":{"subtype":"success","request_id":"hull","response":{"rate_limits":{"five_hour":{"utilization":41,"resets_at":"2026-12-28T08:30:00.5+00:00"},"seven_day":{"utilization":93,"resets_at":"2026-12-29T09:30:00+05:30"},"seven_day_opus":null}}}}"#;
        let v = answer(line, 0).unwrap().unwrap();
        assert_eq!(v.iter().map(|w| (w.label.as_str(), (w.used * 100.0).round(), w.resets)).collect::<Vec<_>>(), [("5 h", 41.0, Some(1_798_446_600)), ("7 d", 93.0, Some(1_798_516_800))]);
        // Started over since.
        assert_eq!(answer(line, 1_798_446_600).unwrap().unwrap()[0].used, 0.0);
        // No plan, a request it does not know, and what is no answer.
        assert!(answer(r#"{"type":"control_response","response":{"subtype":"success","response":{"rate_limits":null}}}"#, 0).unwrap().is_err());
        assert!(answer(r#"{"type":"control_response","response":{"subtype":"error","error":"x"}}"#, 0).unwrap().is_err());
        assert!(answer(r#"{"type":"system"}"#, 0).is_none() && answer("x", 0).is_none());
    }

    #[test]
    fn claude_code_is_connected_without_touching_the_rest() {
        let line = status_line();
        // Built in a folder with a space in its name, the program's path stands in quotes.
        let bare = line.replace("\\\"", "");
        assert!(bare.ends_with("hull.com limits claude\"}") && !bare.contains('\\'), "{line}");
        for old in [None, Some(""), Some("{}"), Some("{ }"), Some("{\n  \"model\": \"opus\",\n  \"hooks\": {}\n}\n"), Some("\u{feff}{\"a\":1}")] {
            assert_eq!(link_in(old), Link::Can);
            let new = with_line(old, &line).unwrap();
            assert_eq!(link_in(Some(&new)), Link::Ours, "{new}");
            // What was there is all still there, as it was written.
            if let Some(o) = old.filter(|o| o.contains(':')) {
                assert!(new.ends_with(o.trim_start_matches('\u{feff}').trim_start_matches('{')), "{new}");
            }
            assert_eq!(with_line(Some(&new), &line), None);
        }
        // Another status line, or settings with a mistake in them, are left alone.
        for other in ["{\"statusLine\":{\"type\":\"command\",\"command\":\"mine\"}}", "{\"a\":", "[1]"] {
            assert_eq!((link_in(Some(other)), with_line(Some(other), &line)), (Link::Other, None));
        }
    }

    #[test]
    fn claude_code_is_let_go_without_touching_the_rest() {
        let line = status_line();
        // As Hull put it in, and as Claude Code writes its settings again: in the middle, at the end, alone.
        for old in ["{}", "{\n  \"model\": \"opus\",\n  \"hooks\": {}\n}\n", "\u{feff}{\"a\":1}"] {
            let back = without_line(&with_line(Some(old), &line).unwrap()).unwrap();
            assert_eq!(J::parse(back.trim_start_matches('\u{feff}')), J::parse(old.trim_start_matches('\u{feff}')), "{back}");
        }
        let odd = format!("{{\"a\": \"x, \\\"statusLine\\\": {{\", \"b\": {{\"statusLine\": 1}}, {line}}}");
        assert_eq!(without_line(&odd).unwrap(), "{\"a\": \"x, \\\"statusLine\\\": {\", \"b\": {\"statusLine\": 1}}");
        let middle = format!("{{\n  \"a\": [1, 2],\n  {line},\n  \"b\": 3\n}}");
        assert_eq!(without_line(&middle).unwrap(), "{\n  \"a\": [1, 2],\n  \"b\": 3\n}");
        for not in ["{}", "{\"statusLine\":{\"command\":\"mine\"}}", "{\"a\":"] {
            assert_eq!(without_line(not), None);
        }
    }

    #[test]
    fn a_folder_is_connected_and_let_go() {
        let d = std::env::temp_dir().join(format!("hull-test-claude-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!((link(&d), tool_of(&d)), (Link::Missing, None));
        std::fs::create_dir_all(&d).unwrap();
        let old = "{\n  \"model\": \"opus\"\n}\n";
        std::fs::write(claude_settings(&d), old).unwrap();
        std::fs::write(d.join(".claude.json"), r#"{"oauthAccount":{"emailAddress":"ana@b.example","organizationType":"claude_max"}}"#).unwrap();
        assert_eq!((link(&d), tool_of(&d)), (Link::Can, Some(Tool::Claude)));
        assert_eq!(signed_in(&d), ("ana@b.example".into(), "Max".into()));
        connect(&d).unwrap();
        assert_eq!(link(&d), Link::Ours);
        assert_eq!(std::fs::read_to_string(d.join("settings.json.before-hull")).unwrap(), old);
        assert!(connect(&d).is_err(), "once is enough");
        disconnect(&d).unwrap();
        assert_eq!((link(&d), J::parse(&std::fs::read_to_string(claude_settings(&d)).unwrap())), (Link::Can, J::parse(old)));
        assert_eq!(disconnect(&d), Ok(()), "nothing to take out");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn accounts_are_told_apart() {
        assert_eq!(masked("ana.smith@mail.example"), "an•••@mail.example");
        assert_eq!((masked("ana@b.example").as_str(), masked("ana").as_str()), ("a•••@b.example", "a•••"));
        let j = J::parse(r#"{"emailAddress":"ana@b.example","organizationType":"claude_max","organizationRateLimitTier":"default_claude_max_5x","userRateLimitTier":null}"#).unwrap();
        assert_eq!(whose(&j), ("ana@b.example".into(), "Max 5x".into()));
        assert_eq!((plan_name("claude_pro", "default_claude_ai"), plan_name("", "")), ("Pro".into(), String::new()));
        // One file for an address, however it is written, and it does not say whose.
        let f = claude_file("Ana@b.example");
        assert_eq!(f, claude_file("ana@b.example"));
        assert!(f != claude_file("bea@b.example") && !f.contains("ana") && is_claude(&f) && is_claude("claude.json") && !is_claude("claude-budget.json"), "{f}");
        let a = |id: &str, email: &str| Account { id: id.into(), email: email.into(), ..Default::default() };
        assert_eq!(a("x", "ana.smith@b.example").who(true), "ana.smith@b.example");
        let named = |name: &str, x: Account| Account { name: name.into(), ..x }.title(false);
        assert_eq!((named("Claude", a("x", "ana@b.example")), named("Codex", a(CODEX, ""))), ("a•••@b.example".into(), "Codex".into()));
        assert_eq!((named("Budget", a("x", "ana@b.example")), named("Codex", a(r"D:\.codex-2", ""))), ("Budget, a•••@b.example".into(), "Codex, codex-2".into()));
        assert_eq!((a(CODEX, "").who(false), a(r"C:\Users\x\.codex-work", "").who(false)), (String::new(), "codex-work".into()));
        let c = Choice { folders: vec!["D:\\c".into()], off: vec![CODEX.into()] };
        assert_eq!((codex_shown(CODEX, &c), codex_shown("D:\\c", &c), codex_shown("D:\\d", &c), codex_shown(CODEX, &Choice::default())), (false, true, false, true));
    }

    #[test]
    fn claude_and_codex_are_read() {
        let j = J::parse(r#"{"model":{"id":"x"},"rate_limits":{"five_hour":{"used_percentage":23.5,"resets_at":2000},"seven_day":{"used_percentage":80,"resets_at":500},"spend_limit":null}}"#).unwrap();
        let a = claude(&j, 1000).unwrap();
        assert_eq!(a.windows, [Window { label: "5 h".into(), used: 0.235, resets: Some(2000) }, Window { label: "7 d".into(), used: 0.0, resets: None }], "the second started over");
        assert_eq!(own("claude.json", &to_json(&a), 1000).unwrap(), a, "written down and read again");
        assert_eq!(claude(&J::parse(r#"{"model":{}}"#).unwrap(), 0), None);
        let lines = "{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"rate_limits\":{\"primary\":{\"used_percent\":12.0,\"window_minutes\":299,\"resets_at\":5000},\"secondary\":{\"used_percent\":40.0,\"window_minutes\":10080,\"resets_in_seconds\":60}}}}\n{\"payload\":{\"rate_limits\":null}}\n{\"cut off \"rate_limits\"";
        let c = codex(lines, 1000, 1000).unwrap();
        assert_eq!(c.windows.iter().map(|w| (w.label.as_str(), w.resets)).collect::<Vec<_>>(), [("5 h", Some(5000)), ("7 d", Some(1060))]);
        assert_eq!(c.worst(), 0.4);
    }

    #[test]
    fn files_of_ones_own() {
        let j = J::parse(r#"{"name":"Budget","windows":[{"label":"Tokens","used":50,"of":200,"resets_at":"2027-02-01"},{"used":130},{"label":"x"}]}"#).unwrap();
        let a = own("budget.json", &j, 0).unwrap();
        assert!(!is_claude(&a.id) && a.who(false).is_empty());
        assert_eq!(a.windows.iter().map(|w| w.used).collect::<Vec<_>>(), [0.25, 1.0]);
        assert_eq!(a.windows[0].resets, Some(super::super::when::day_of(2027, 2, 1) * 86_400));
    }

    #[test]
    fn agents_are_heard() {
        let t = |s: &str| told(&J::parse(s).unwrap());
        let a = t(r#"{"hook_event_name":"Notification","notification_type":"permission_prompt","message":"Claude needs your permission to use Bash","cwd":"C:\\code\\hull"}"#).unwrap();
        assert_eq!((a.title.as_str(), a.asks), ("hull: needs your permission", true));
        assert_eq!(t(r#"{"hook_event_name":"Stop","cwd":"/home/x/site/","last_assistant_message":"\n\nAll done.\nMore"}"#).unwrap().body, "All done.");
        assert_eq!(t(r#"{"type":"agent-turn-complete","cwd":"","last-assistant-message":"ok"}"#).unwrap().title, "done");
        assert_eq!((t(r#"{"hook_event_name":"PreToolUse"}"#), t("{}")), (None, None));
    }
}
