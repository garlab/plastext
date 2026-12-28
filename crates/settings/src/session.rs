//! Bounded folder sessions. Disk access is explicit and belongs on a worker.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

const VERSION: u32 = 1;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_FOLDERS: usize = 20;
const MAX_PANES: usize = 64;
const MAX_TABS: usize = 4096;
const MAX_EXPANDED_DIRS: usize = 4096;
const MAX_EXPANDED_BYTES: usize = 128 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub layout: SessionLayout,
    pub panes: Vec<SessionPane>,
    pub active_pane: usize,
    pub sidebar_width: f32,
    /// Only expanded directories, relative to the folder. The root is implicit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expanded_dirs: Vec<PathBuf>,
    pub zoom: u16,
    pub sync_scroll: bool,
}

fn valid_directory(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.to_str().is_some_and(|s| !s.contains('\0'))
        && path.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Limit the sidebar independently so a large tree can't prevent saving the tabs.
/// The tree supplies sorted paths, with each parent before its descendants.
pub fn expanded_dirs<'a>(paths: impl Iterator<Item = &'a Path>) -> Vec<PathBuf> {
    let mut bytes = 0;
    paths
        .filter(|path| valid_directory(path))
        .take(MAX_EXPANDED_DIRS)
        .take_while(|path| {
            bytes += path.as_os_str().len();
            bytes <= MAX_EXPANDED_BYTES
        })
        .map(Path::to_owned)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SessionLayout {
    Pane(usize),
    Split {
        vertical: bool,
        children: Vec<SessionChild>,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionChild {
    pub layout: SessionLayout,
    pub weight: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionPane {
    pub tabs: Vec<SessionTab>,
    pub active: Option<usize>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionTab {
    pub path: PathBuf,
    /// The transient, italic tab rather than its document viewing mode.
    pub preview: bool,
    pub view: ViewState,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewMode {
    #[default]
    Source,
    Rendered,
    Pdf,
    Binary,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewState {
    pub mode: ViewMode,
    pub offset: u64,
    pub scroll: Option<SessionScroll>,
    pub pdf: Option<PdfPosition>,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourcePosition {
    pub start: u64,
    pub end: u64,
    pub fraction: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionScroll {
    pub source: SourcePosition,
    pub rendered: Option<(usize, SourcePosition)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PdfPosition {
    pub page: u32,
    pub fit_page: bool,
    pub pan: [f64; 2],
}

impl Session {
    pub fn validate(&self) -> io::Result<()> {
        fn layout(node: &SessionLayout, depth: usize, seen: &mut [bool]) -> bool {
            if depth > 32 {
                return false;
            }
            match node {
                SessionLayout::Pane(id) => match seen.get_mut(*id) {
                    Some(found) if !*found => {
                        *found = true;
                        true
                    }
                    _ => false,
                },
                SessionLayout::Split { children, .. } => {
                    children.len() >= 2
                        && children.len() <= MAX_PANES
                        && children.iter().all(|c| {
                            c.weight.is_finite()
                                && c.weight > 0.
                                && c.weight <= 1_000_000.
                                && layout(&c.layout, depth + 1, seen)
                        })
                }
            }
        }
        if self.panes.is_empty() || self.panes.len() > MAX_PANES {
            return Err(invalid(format!(
                "The layout has {} panes. A folder can have 1 to {MAX_PANES} panes.",
                self.panes.len()
            )));
        }
        if self.active_pane >= self.panes.len() {
            return Err(invalid("The selected pane is missing from the layout."));
        }
        if !(0. ..=10000.).contains(&self.sidebar_width) || !(50..=200).contains(&self.zoom) {
            return Err(invalid(
                "The sidebar width or zoom is outside the supported range.",
            ));
        }
        if self.expanded_dirs.len() > MAX_EXPANDED_DIRS
            || self
                .expanded_dirs
                .iter()
                .map(|p| p.as_os_str().len())
                .sum::<usize>()
                > MAX_EXPANDED_BYTES
        {
            return Err(invalid(
                "The list of expanded folders exceeds the sidebar storage limit.",
            ));
        }
        if self.expanded_dirs.iter().any(|path| !valid_directory(path)) {
            return Err(invalid("An expanded folder has an invalid relative path."));
        }
        let mut seen = vec![false; self.panes.len()];
        if !layout(&self.layout, 0, &mut seen) || seen.contains(&false) {
            return Err(invalid(
                "The split layout has invalid pane references, nesting or proportions.",
            ));
        }
        let count = self.panes.iter().map(|p| p.tabs.len()).sum::<usize>();
        if count > MAX_TABS {
            return Err(invalid(format!(
                "There are {count} tabs. Close some tabs to stay within the {MAX_TABS} tab limit."
            )));
        }
        for (index, pane) in self.panes.iter().enumerate() {
            let number = index + 1;
            if pane.active.is_some_and(|i| i >= pane.tabs.len())
                || (!pane.tabs.is_empty() && pane.active.is_none())
            {
                return Err(invalid(format!(
                    "Pane {number} has an invalid tab selection."
                )));
            }
            if pane.tabs.iter().filter(|t| t.preview).count() > 1 {
                return Err(invalid(format!(
                    "Pane {number} has multiple temporary previews. Double-click the italic tabs to keep them open."
                )));
            }
            let mut paths = std::collections::HashSet::new();
            for (i, tab) in pane.tabs.iter().enumerate() {
                if !tab.path.is_absolute()
                    || tab.path.as_os_str().len() > 8192
                    || tab.path.to_str().is_none()
                {
                    return Err(invalid(format!(
                        "Tab {} in pane {number} has an invalid or overly long path.",
                        i + 1
                    )));
                }
                if !paths.insert(&tab.path) {
                    return Err(invalid(format!(
                        "Pane {number} contains duplicate tabs for {}.",
                        tab.path.display()
                    )));
                }
                if !tab.view.valid() {
                    return Err(invalid(format!(
                        "The reading position for {} in pane {number} is invalid.",
                        tab.path.display()
                    )));
                }
            }
        }
        Ok(())
    }
}
impl ViewState {
    fn valid(&self) -> bool {
        let position = |p: SourcePosition| {
            p.end >= p.start && p.fraction.is_finite() && (0. ..=1.).contains(&p.fraction)
        };
        self.scroll
            .is_none_or(|s| position(s.source) && s.rendered.is_none_or(|(_, p)| position(p)))
            && self
                .pdf
                .is_none_or(|p| p.page > 0 && p.pan.iter().all(|n| n.is_finite() && n.abs() <= 1e9))
    }
}
fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn validate_folder(root: &Path, session: &Session) -> io::Result<()> {
    if !root.is_absolute() || root.to_str().is_none() {
        return Err(invalid("The project folder needs an absolute UTF-8 path."));
    }
    session
        .validate()
        .map_err(|error| invalid(format!("{} — {error}", root.display())))
}

#[derive(Serialize, Deserialize)]
struct Saved {
    root: PathBuf,
    session: Session,
}
#[derive(Serialize, Deserialize)]
struct Store {
    version: u32,
    folders: Vec<Saved>,
}
impl Default for Store {
    fn default() -> Self {
        Self {
            version: VERSION,
            folders: Vec::new(),
        }
    }
}
fn root_key(root: &Path) -> PathBuf {
    fs::canonicalize(root).unwrap_or_else(|_| root.to_owned())
}
fn read(path: &Path) -> io::Result<Store> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Store::default()),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(invalid("The saved layouts file exceeds the 4 MiB limit."));
    }
    let store: Store = serde_json::from_slice(&bytes)
        .map_err(|e| invalid(format!("The saved layouts file is malformed. {e}")))?;
    if store.version != VERSION {
        return Err(invalid(format!(
            "Saved layout version {} is unsupported. This build reads version {VERSION}.",
            store.version
        )));
    }
    if store.folders.len() > MAX_FOLDERS {
        return Err(invalid(format!(
            "The saved layouts file has more than {MAX_FOLDERS} folders."
        )));
    }
    for folder in &store.folders {
        validate_folder(&folder.root, &folder.session)?;
    }
    Ok(store)
}

/// Small metadata only; never contains document contents or unsaved edits.
pub struct Sessions;
impl Sessions {
    pub fn path() -> Option<PathBuf> {
        Some(crate::Settings::path()?.with_file_name("sessions.json"))
    }
    pub fn load(path: &Path, root: &Path) -> io::Result<Option<Session>> {
        let key = root_key(root);
        Ok(read(path)?
            .folders
            .into_iter()
            .find(|f| f.root == key)
            .map(|f| f.session))
    }
    /// One atomic write for a batch of windows; identical records do not write.
    /// Returns whether storage changed. Call only after a close is approved.
    pub fn save(path: &Path, sessions: Vec<(PathBuf, Session)>) -> io::Result<bool> {
        if sessions.is_empty() {
            return Ok(false);
        }
        let mut store = read(path)?;
        let mut changed = false;
        for (root, session) in sessions {
            let root = root_key(&root);
            validate_folder(&root, &session)?;
            if store
                .folders
                .iter()
                .any(|f| f.root == root && f.session == session)
            {
                continue;
            }
            store.folders.retain(|f| f.root != root);
            store.folders.insert(0, Saved { root, session });
            store.folders.truncate(MAX_FOLDERS);
            changed = true;
        }
        if !changed {
            return Ok(false);
        }
        let bytes = loop {
            let bytes = serde_json::to_vec(&store)?;
            if bytes.len() < MAX_BYTES {
                break bytes;
            }
            if store.folders.len() <= 1 {
                return Err(invalid(
                    "This folder layout exceeds the 4 MiB limit. Close some tabs or collapse folders and try again.",
                ));
            }
            store.folders.pop();
        };
        let parent = path
            .parent()
            .ok_or_else(|| invalid("The saved layouts file has no parent folder."))?;
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(&bytes)?;
        file.write_all(b"\n")?;
        file.persist(path).map_err(|e| e.error)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session(root: &Path) -> Session {
        Session {
            layout: SessionLayout::Pane(0),
            active_pane: 0,
            sidebar_width: 240.,
            expanded_dirs: Vec::new(),
            zoom: 100,
            sync_scroll: false,
            panes: vec![SessionPane {
                active: Some(0),
                tabs: vec![SessionTab {
                    path: root.join("notes.tex"),
                    preview: false,
                    view: ViewState {
                        mode: ViewMode::Rendered,
                        offset: 400,
                        scroll: Some(SessionScroll {
                            source: SourcePosition {
                                start: 400,
                                end: 420,
                                fraction: 0.5,
                            },
                            rendered: None,
                        }),
                        pdf: None,
                    },
                }],
            }],
        }
    }
    #[test]
    fn sidebar_paths_are_optional_relative_and_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = session(dir.path());
        let legacy = serde_json::to_string(&state).unwrap();
        assert!(!legacy.contains("expanded_dirs"));
        assert_eq!(serde_json::from_str::<Session>(&legacy).unwrap(), state);
        for invalid in ["", ".", "../outside", "a/../b", "bad\0path", "/absolute"] {
            state.expanded_dirs = vec![invalid.into()];
            assert!(state.validate().is_err(), "{invalid:?}");
        }
        let paths: Vec<_> = (0..MAX_EXPANDED_DIRS + 1)
            .map(|i| PathBuf::from(format!("src/{i:04}")))
            .collect();
        state.expanded_dirs = expanded_dirs(paths.iter().map(PathBuf::as_path));
        assert_eq!(state.expanded_dirs, paths[..MAX_EXPANDED_DIRS]);
        state.validate().unwrap();
        state.expanded_dirs = paths;
        assert!(state.validate().is_err());

        let long = PathBuf::from("x".repeat(128));
        state.expanded_dirs = expanded_dirs(std::iter::repeat(long.as_path()));
        assert_eq!(state.expanded_dirs.len(), MAX_EXPANDED_BYTES / 128);
        state.validate().unwrap();
        state.expanded_dirs.push(long);
        assert!(state.validate().is_err());
    }

    #[test]
    fn roundtrip_skip_unchanged_and_bound_folder_history() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state/sessions.json");
        for n in 0..25 {
            let root = dir.path().join(format!("folder-{n}"));
            Sessions::save(&file, vec![(root.clone(), session(&root))]).unwrap();
        }
        assert_eq!(read(&file).unwrap().folders.len(), MAX_FOLDERS);
        let root = dir.path().join("folder-24");
        let state = session(&root);
        assert_eq!(Sessions::load(&file, &root).unwrap(), Some(state.clone()));
        let before = fs::metadata(&file).unwrap().modified().unwrap();
        assert!(!Sessions::save(&file, vec![(root.clone(), state)]).unwrap());
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), before);
        assert!(
            Sessions::load(&file, &dir.path().join("folder-0"))
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn invalid_session_identifies_folder_and_problem_without_replacing_saved_layouts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("papers");
        let file = dir.path().join("sessions.json");
        let mut state = session(&root);
        Sessions::save(&file, vec![(root.clone(), state.clone())]).unwrap();
        let original = fs::read(&file).unwrap();
        let pane = &mut state.panes[0];
        pane.tabs[0].preview = true;
        let mut tab = pane.tabs[0].clone();
        tab.path = root.join("paper.tex");
        pane.tabs.push(tab);
        let error = Sessions::save(&file, vec![(root, state.clone())]).unwrap_err();
        let message = error.to_string();
        assert!(
            message.contains("papers")
                && message.contains("Pane 1")
                && message.contains("multiple temporary previews")
        );
        assert_eq!(fs::read(&file).unwrap(), original);
        state.panes[0].tabs[0].preview = false;
        state.panes[0].tabs[1].path = state.panes[0].tabs[0].path.clone();
        assert!(
            state
                .validate()
                .unwrap_err()
                .to_string()
                .contains("duplicate tabs")
        );
    }

    #[test]
    fn validates_layout_indices_weights_and_untrusted_state() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = session(dir.path());
        state.layout = SessionLayout::Split {
            vertical: false,
            children: vec![
                SessionChild {
                    layout: SessionLayout::Pane(0),
                    weight: 1.,
                },
                SessionChild {
                    layout: SessionLayout::Pane(0),
                    weight: 1.,
                },
            ],
        };
        assert!(state.validate().is_err());
        state.layout = SessionLayout::Pane(0);
        state.panes[0].active = Some(4);
        assert!(state.validate().is_err());
        let file = dir.path().join("sessions.json");
        fs::write(&file, "{\"version\":999,\"folders\":[]}").unwrap();
        assert!(Sessions::load(&file, dir.path()).is_err());
        fs::write(&file, vec![b' '; MAX_BYTES + 1]).unwrap();
        assert!(Sessions::load(&file, dir.path()).is_err());
    }
}
