//! What this window takes from Ghostty's configuration, where that is on this
//! machine: the colours it gives the terminals it owns, and the fonts their
//! text is drawn in. Rex has each client say its own colours, and a pane shows
//! its owner's. Without Ghostty's this one says none, and a pane then keeps the
//! colours it has.
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    env,
    ffi::{CString, OsString},
    fs::{self, File},
    io::{self, Read},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Map, Value, json};
use tokio::sync::watch;

/// The colours Ghostty's configuration gives the terminals, as they are now.
/// None, where it gives none.
pub type Theme = watch::Receiver<Option<Value>>;

/// How long after something changes the configuration is read again: a save
/// is several things done to a directory, and is read once they all are.
const SETTLE: Duration = Duration::from_millis(200);
/// The longest a burst of filesystem events may postpone a reload.
const MAX_SETTLE: Duration = Duration::from_secs(2);
/// Limits on how much a chain of `config-file` directives may read.
const MAX_CONFIG_FILES: usize = 64;
const MAX_INCLUDES: usize = 256;
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 4 * 1024 * 1024;

fn var(name: &str) -> Option<OsString> {
    env::var_os(name).filter(|value| !value.is_empty())
}

/// The user's home directory, for expanding `~` in configuration paths.
fn user_home() -> Option<PathBuf> {
    var("HOME").map(PathBuf::from)
}

/// Read a regular file without blocking on FIFOs or special files, and without
/// reading past `MAX_CONFIG_BYTES`.
fn read_regular(path: &Path) -> Option<String> {
    let file = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let mut text = String::new();
    file.take(MAX_CONFIG_BYTES + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= MAX_CONFIG_BYTES).then_some(text)
}

/// Ghostty's configuration, and the directory that the user's are kept under.
/// It is in `config.ghostty`, or `config` as it was first named, or both: Ghostty
/// reads the old name first, so that what the new one says stands over it, and
/// follows every `config-file` they name.
fn config() -> Option<(PathBuf, String)> {
    let home = home()?;
    let config = read_config(&home)?;
    Some((home, config))
}

/// The directory the user's configuration is kept under.
fn home() -> Option<PathBuf> {
    let home = var("XDG_CONFIG_HOME").map(PathBuf::from);
    home.or_else(|| Some(user_home()?.join(".config")))
}

struct LoadedConfig {
    text: String,
    referenced: Vec<PathBuf>,
}

enum Include {
    Reset,
    Path { path: PathBuf, relative: bool },
}

/// Strip one matching pair of surrounding double quotes, if present.
fn unquote(value: &str) -> &str {
    value.strip_prefix('"').and_then(|inner| inner.strip_suffix('"')).unwrap_or(value)
}

/// Expand a leading `~` or `~/` against the user's home directory.
fn expand_tilde(path: &str, home: Option<&Path>) -> Option<PathBuf> {
    if path == "~" {
        return home.map(Path::to_path_buf);
    }
    if let Some(tail) = path.strip_prefix("~/") {
        return home.map(|home| home.join(tail));
    }
    Some(PathBuf::from(path))
}

/// Every `config-file` directive in `text`, resolved against `base` and `user_home`.
/// Optional `?` prefixes (outside or inside quotes) are stripped, and an empty
/// value clears previously queued entries as Ghostty does.
fn config_files<'a>(
    text: &'a str,
    base: &'a Path,
    user_home: Option<&'a Path>,
) -> impl Iterator<Item = Include> + 'a {
    let lines = text.lines().filter(|line| !line.trim_start().starts_with('#'));
    lines.filter_map(move |line| {
        let (key, raw) = line.split_once('=')?;
        if key.trim() != "config-file" {
            return None;
        }
        let raw = raw.trim();
        if raw.is_empty() || raw == "\"\"" {
            return Some(Include::Reset);
        }
        let stripped = raw.strip_prefix('?').unwrap_or(raw);
        let stripped = unquote(stripped);
        let stripped = stripped.strip_prefix('?').unwrap_or(stripped);
        if stripped.is_empty() {
            return None;
        }
        let path = expand_tilde(stripped, user_home)?;
        let relative = path.is_relative();
        let resolved = if relative { base.join(path) } else { path };
        Some(Include::Path { path: resolved, relative })
    })
}

/// Queue the `config-file` directives from one file onto `includes`, honoring
/// empty-value resets and the pending queue cap.
fn queue_includes(
    text: &str,
    base: &Path,
    user_home: Option<&Path>,
    includes: &mut Vec<(PathBuf, bool)>,
) {
    for item in config_files(text, base, user_home) {
        match item {
            Include::Reset => includes.clear(),
            Include::Path { path, relative } => {
                if includes.len() < MAX_INCLUDES {
                    includes.push((path, relative));
                }
            }
        }
    }
}

/// Load Ghostty's configuration under `home`, following `config-file` directives
/// in Ghostty's order: both top-level files first, then queued includes by index.
/// Relative includes resolve through symlinks; absolute and `~/` includes keep
/// their written path, and deduplication follows those expanded paths as Ghostty does.
fn load_config_in(home: &Path, user_home: Option<&Path>) -> Option<LoadedConfig> {
    let mut sections: Vec<String> = Vec::new();
    let mut total_bytes: usize = 0;
    let mut referenced: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut includes: Vec<(PathBuf, bool)> = Vec::new();

    for file in ["ghostty/config", "ghostty/config.ghostty"] {
        let path = home.join(file);
        referenced.push(path.clone());
        let Some(text) = read_regular(&path) else { continue };
        if total_bytes.saturating_add(text.len()) > MAX_TOTAL_BYTES {
            break;
        }
        total_bytes += text.len();
        let base = path.parent().unwrap_or(home);
        queue_includes(&text, base, user_home, &mut includes);
        sections.push(text);
    }

    let mut index = 0;
    while index < includes.len() && sections.len() < MAX_CONFIG_FILES {
        let (path, relative) = includes[index].clone();
        index += 1;
        referenced.push(path.clone());
        // Relative includes expand through symlinks; absolute and `~/` includes
        // keep their written path so distinct symlinks to the same file still
        // resolve their own nested relative includes.
        let expanded = if relative {
            let Ok(canon) = fs::canonicalize(&path) else { continue };
            canon
        } else {
            path.clone()
        };
        if !seen.insert(expanded.clone()) {
            continue;
        }
        let Some(text) = read_regular(&expanded) else { continue };
        if total_bytes.saturating_add(text.len()) > MAX_TOTAL_BYTES {
            break;
        }
        total_bytes += text.len();
        let base = expanded.parent().unwrap_or(home);
        queue_includes(&text, base, user_home, &mut includes);
        sections.push(text);
    }

    // Keep any remaining active queued paths (such as missing optional files)
    // in `referenced` without letting discarded pre-reset entries crowd them out.
    for (path, _) in includes.into_iter().skip(index) {
        referenced.push(path);
    }

    (!sections.is_empty()).then(|| LoadedConfig { text: sections.join("\n"), referenced })
}

/// The files of Ghostty's configuration under `home`, read as one, in the order
/// Ghostty reads them. None, where there is neither.
fn read_config(home: &Path) -> Option<String> {
    read_config_in(home, user_home().as_deref())
}

fn read_config_in(home: &Path, user_home: Option<&Path>) -> Option<String> {
    load_config_in(home, user_home).map(|loaded| loaded.text)
}

/// The theme Ghostty would use here, as it is now and as it comes to be.
/// Ghostty reads its configuration again when it is asked to. This follows the
/// files themselves, so that what is saved shows without asking.
pub fn theme() -> Theme {
    home().map_or_else(|| watch::channel(None).1, follow)
}

/// Arm watches on every directory the configuration depends on, re-checking
/// once watches are in place so a newly added include cannot slip between
/// discovery and registration.
fn arm_in(heard: &mut Heard, home: &Path, user_home: Option<&Path>) -> bool {
    let mut prev = Vec::new();
    for _ in 0..4 {
        let dirs = kept_in(home, user_home);
        let ok = heard.of(&dirs);
        if dirs == prev {
            return ok;
        }
        prev = dirs;
    }
    !heard.watches.is_empty()
}

/// Re-read the theme under `home` and publish it only when the colours changed.
fn publish_in(home: &Path, user_home: Option<&Path>, sender: &watch::Sender<Option<Value>>) {
    let Some(now) = theme_in(home, user_home) else { return };
    sender.send_if_modified(|current| {
        let changed = current.as_ref() != Some(&now);
        if changed {
            *current = Some(now);
        }
        changed
    });
}

/// The theme of the configuration under `home`, read again whenever something
/// changes where it is kept: the kernel says when, to a thread of its own,
/// which sleeps until then. A theme that goes is not followed: what the
/// terminals have, they keep, and those still to come are given the same.
/// Where nothing can be heard of, the theme stays as it was first read.
fn follow(home: PathBuf) -> Theme {
    follow_in(home, user_home())
}

fn follow_in(home: PathBuf, user_home: Option<PathBuf>) -> Theme {
    // Heard of before the first read, so that nothing changes unheard between.
    let heard = Heard::new()
        .and_then(|mut heard| arm_in(&mut heard, &home, user_home.as_deref()).then_some(heard));
    let (sender, theme) = watch::channel(theme_in(&home, user_home.as_deref()));
    let Some(mut heard) = heard else {
        return theme;
    };
    let watching = thread::Builder::new().name("ghostty-theme".into()).spawn(move || {
        while heard.wait() && !sender.is_closed() {
            // A directory made since, swapped in, or one a link made since leads to.
            arm_in(&mut heard, &home, user_home.as_deref());
            publish_in(&home, user_home.as_deref(), &sender);
        }
    });
    if let Err(error) = watching {
        eprintln!("Cannot follow Ghostty's theme: {error}");
    }
    theme
}

/// Watch `parent` if it exists, or walk up to the nearest existing directory
/// that is not too broad to watch.
fn watch_parent_or_ancestor(
    parent: &Path,
    is_broad: &impl Fn(&Path) -> bool,
    dirs: &mut BTreeSet<PathBuf>,
) {
    if parent.is_dir() {
        dirs.insert(parent.to_path_buf());
        return;
    }
    let mut ancestor = parent.parent();
    while let Some(dir) = ancestor {
        if is_broad(dir) {
            break;
        }
        if dir.is_dir() {
            dirs.insert(dir.to_path_buf());
            break;
        }
        ancestor = dir.parent();
    }
}

/// Watch the directory holding `path`'s symlink target, keeping that watch even
/// while the symlink is temporarily dangling during a save.
fn watch_target_dir(path: &Path, is_broad: &impl Fn(&Path) -> bool, dirs: &mut BTreeSet<PathBuf>) {
    if let Ok(canon) = fs::canonicalize(path) {
        if let Some(parent) = canon.parent() {
            dirs.insert(parent.to_path_buf());
        }
        return;
    }
    // A symlink whose target was temporarily unlinked during a save cannot be
    // canonicalized; resolve the link chain lexically so we keep watching the
    // target directory until the file is recreated.
    let mut cur = path.to_path_buf();
    for _ in 0..16 {
        let Ok(target) = fs::read_link(&cur) else { break };
        cur = match cur.parent() {
            Some(parent) if target.is_relative() => parent.join(target),
            _ => target,
        };
    }
    if cur != path
        && let Some(parent) = cur.parent()
    {
        watch_parent_or_ancestor(parent, is_broad, dirs);
    }
}

/// The directories the configuration under `home` is kept in: Ghostty's own,
/// that of the user's themes, where any config or included `config-file` lives
/// (and its real target if linked), plus the parent of an external include's
/// directory so atomic directory swaps (such as `rm -rf dir && mv next dir`)
/// wake the watcher and re-arm watches.
fn kept_in(home: &Path, user_home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = BTreeSet::new();
    let own = home.join("ghostty");
    dirs.insert(own.join("themes"));
    dirs.insert(own.clone());

    let loaded = load_config_in(home, user_home);
    let top = [own.join("config"), own.join("config.ghostty")];
    let referenced = loaded.as_ref().map(|loaded| loaded.referenced.as_slice()).unwrap_or(&top);

    let is_broad = |dir: &Path| {
        dir == Path::new("/")
            || dir == Path::new("/home")
            || dir == Path::new("/tmp")
            || dir == home
            || user_home.is_some_and(|u| dir == u)
    };

    for path in referenced {
        if let Some(parent) = path.parent() {
            watch_parent_or_ancestor(parent, &is_broad, &mut dirs);
            if parent.is_dir()
                && !parent.starts_with(&own)
                && let Some(grandparent) = parent.parent()
                && !is_broad(grandparent)
                && grandparent.is_dir()
            {
                dirs.insert(grandparent.to_path_buf());
            }
        }
        watch_target_dir(path, &is_broad, &mut dirs);
        let mut prefix = PathBuf::new();
        for component in path.components() {
            prefix.push(component);
            if prefix == *path {
                break;
            }
            if fs::symlink_metadata(&prefix).is_ok_and(|meta| meta.file_type().is_symlink()) {
                if let Some(parent) = prefix.parent()
                    && !is_broad(parent)
                    && parent.is_dir()
                {
                    dirs.insert(parent.to_path_buf());
                }
                if let Ok(target) = fs::canonicalize(&prefix)
                    && target.is_dir()
                {
                    dirs.insert(target);
                }
            }
        }
    }

    if let Some(loaded) = &loaded
        && let Some(name) = theme_name(&loaded.text)
    {
        let direct = Path::new(name).is_absolute().then(|| PathBuf::from(name));
        for theme_path in theme_candidates(home, name) {
            let is_direct = direct.as_deref() == Some(theme_path.as_path());
            if is_direct || fs::symlink_metadata(&theme_path).is_ok() {
                if let Some(parent) = theme_path.parent() {
                    watch_parent_or_ancestor(parent, &is_broad, &mut dirs);
                    if is_direct
                        && parent.is_dir()
                        && !parent.starts_with(&own)
                        && let Some(grandparent) = parent.parent()
                        && !is_broad(grandparent)
                        && grandparent.is_dir()
                    {
                        dirs.insert(grandparent.to_path_buf());
                    }
                }
                watch_target_dir(&theme_path, &is_broad, &mut dirs);
            }
            if read_regular(&theme_path).is_some() {
                break;
            }
        }
    }

    dirs.into_iter().collect()
}

/// What the kernel says of directories, as their files change (inotify).
struct Heard {
    fd: File,
    watches: HashMap<PathBuf, libc::c_int>,
}

impl Heard {
    /// None, where the kernel will say nothing.
    fn new() -> Option<Self> {
        let heard = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        (heard >= 0)
            .then(|| Self { fd: unsafe { File::from_raw_fd(heard) }, watches: HashMap::new() })
    }

    /// Hear of every file written, made, moved or removed in these directories,
    /// those of them that there are: an editor saves a file by writing it where
    /// it is, or by putting another in its place. Watches for directories no
    /// longer in `dirs` are removed. False where none of them can be heard of.
    fn of(&mut self, dirs: &[PathBuf]) -> bool {
        let changes = libc::IN_CLOSE_WRITE | libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVE;
        let mut next = HashMap::new();
        let mut active = HashSet::new();
        for dir in dirs {
            let Ok(cpath) = CString::new(dir.as_os_str().as_bytes()) else { continue };
            let wd =
                unsafe { libc::inotify_add_watch(self.fd.as_raw_fd(), cpath.as_ptr(), changes) };
            if wd >= 0 {
                next.insert(dir.clone(), wd);
                active.insert(wd);
            }
        }
        for wd in self.watches.values() {
            if !active.contains(wd) {
                unsafe { libc::inotify_rm_watch(self.fd.as_raw_fd(), *wd) };
            }
        }
        self.watches = next;
        !self.watches.is_empty()
    }

    /// Drain all queued inotify events without blocking.
    fn drain(&mut self) -> bool {
        let mut buf = [0u8; 4096];
        loop {
            match self.fd.read(&mut buf) {
                Ok(0) => return false,
                Ok(_) => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return true,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return false,
            }
        }
    }

    /// Sleep until something has changed in one of the watched directories,
    /// then debounce until `SETTLE` passes quietly (or `MAX_SETTLE` elapses) so
    /// multi-step saves and directory swaps settle before reading.
    fn wait(&mut self) -> bool {
        let mut pfd = libc::pollfd { fd: self.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        loop {
            pfd.revents = 0;
            let ready = unsafe { libc::poll(&mut pfd, 1, -1) };
            if ready > 0 {
                if pfd.revents & (libc::POLLERR | libc::POLLNVAL) != 0 {
                    return false;
                }
                break;
            }
            if ready < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return false;
        }
        if !self.drain() {
            return false;
        }
        let began = Instant::now();
        let timeout = SETTLE.as_millis().min(libc::c_int::MAX as u128) as libc::c_int;
        loop {
            let remaining = MAX_SETTLE.saturating_sub(began.elapsed());
            if remaining.is_zero() {
                return true;
            }
            let wait_ms = (remaining.as_millis().min(timeout as u128)) as libc::c_int;
            pfd.revents = 0;
            let ready = unsafe { libc::poll(&mut pfd, 1, wait_ms) };
            if ready == 0 {
                return true;
            }
            if ready < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return false;
            }
            if pfd.revents & (libc::POLLERR | libc::POLLNVAL) != 0 {
                return false;
            }
            if !self.drain() {
                return false;
            }
        }
    }
}

/// The active theme name chosen by `config`, taking the dark half when both
/// light and dark themes are named.
fn theme_name(config: &str) -> Option<&str> {
    // Of a theme for the light of day and one for the dark, the dark: the
    // window's own colours are dark.
    let (_, name) = settings(config).filter(|(key, _)| *key == "theme").last()?;
    let mut parts = name.split(',').map(str::trim);
    let dark = parts.find_map(|part| part.strip_prefix("dark:"));
    let chosen = dark.map_or(name, str::trim);
    (!chosen.is_empty()).then_some(chosen)
}

/// Candidate paths for a theme name: an absolute path directly, or a named file
/// in Ghostty's user or shared themes directories (never the working directory).
fn theme_candidates(home: &Path, name: &str) -> Vec<PathBuf> {
    let shared = var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    theme_candidates_in(home, name, &shared)
}

/// Candidate paths for `name` under `home` and the absolute directories of `shared`.
fn theme_candidates_in(home: &Path, name: &str, shared: &std::ffi::OsStr) -> Vec<PathBuf> {
    let direct = Path::new(name).is_absolute().then(|| PathBuf::from(name));
    let own = direct.into_iter().chain([home.join("ghostty/themes").join(name)]);
    let came = env::split_paths(shared)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("ghostty/themes").join(name));
    own.chain(came).collect()
}

/// The theme Ghostty's configuration under `home` comes to, as Rex's
/// `set_theme` takes it.
fn theme_in(home: &Path, user_home: Option<&Path>) -> Option<Value> {
    let config = read_config_in(home, user_home)?;
    let named =
        |name: &str| theme_candidates(home, name).into_iter().find_map(|file| read_regular(&file));
    read(&config, named)
}

/// The families of font Ghostty would draw its text in here, each standing
/// behind the one before it for what that cannot draw. None, where Ghostty is
/// left to its own.
pub fn fonts() -> Vec<String> {
    config().map(|(_, config)| families(&config)).unwrap_or_default()
}

/// The families a configuration names. One named as nothing begins the list
/// again, as it does for Ghostty.
fn families(config: &str) -> Vec<String> {
    let mut named = Vec::new();
    for (_, name) in settings(config).filter(|(key, _)| *key == "font-family") {
        if name.is_empty() {
            named.clear();
        } else {
            named.push(name.to_owned());
        }
    }
    named
}

/// The settings of a file of Ghostty's: a key and its value to a line, with
/// `#` before what is said in passing.
fn settings(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let lines = text.lines().filter(|line| !line.trim_start().starts_with('#'));
    lines.filter_map(|line| {
        let (key, value) = line.split_once('=')?;
        Some((key.trim(), value.trim().trim_matches('"')))
    })
}

/// A colour as Rex takes one, `#rrggbb`, if it is written so. One by name, or
/// that stands for another, is left to the terminal's own.
fn color(value: &str) -> Option<String> {
    let hex = value.strip_prefix('#').unwrap_or(value);
    let whole = hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit());
    whole.then(|| format!("#{hex}"))
}

/// The theme a configuration comes to: the colours of the theme it names, as
/// `named` finds that, with those it sets itself in place of them. Nothing, if
/// it comes to no colour at all.
fn read(config: &str, named: impl Fn(&str) -> Option<String>) -> Option<Value> {
    let theme = theme_name(config).and_then(named);
    let mut colors = Map::new();
    let mut palette = BTreeMap::new();
    for (key, value) in settings(theme.as_deref().unwrap_or_default()).chain(settings(config)) {
        let name = match key {
            "background" | "foreground" => key,
            "cursor-color" => "cursor",
            "palette" => {
                let entry = value.split_once('=');
                let entry = entry.and_then(|(index, value)| {
                    Some((index.trim().parse::<u8>().ok()?, color(value.trim())?))
                });
                palette.extend(entry);
                continue;
            }
            _ => continue,
        };
        // One set to nothing is the terminal's own again.
        match color(value) {
            Some(color) => colors.insert(name.to_owned(), json!(color)),
            None => colors.remove(name),
        };
    }
    if !palette.is_empty() {
        let entries = palette.iter().map(|(index, color)| format!("{index}={color}"));
        colors.insert("palette".into(), entries.collect());
    }
    (!colors.is_empty()).then_some(Value::Object(colors))
}

#[cfg(test)]
#[path = "../tests/unit/ghostty.rs"]
mod tests;
