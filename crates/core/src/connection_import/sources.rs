use super::ImportApp;
use std::path::{Path, PathBuf};

const MAX_SOURCES: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportSource {
    pub app: ImportApp,
    pub title: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct ImportLocations {
    pub home: PathBuf,
    pub data: Vec<PathBuf>,
    pub settings: Vec<PathBuf>,
}

impl ImportLocations {
    pub fn for_user() -> Option<Self> {
        let home = home()?;
        let variable = |name| std::env::var_os(name).map(PathBuf::from);
        let mac = home.join("Library");
        let local = home.join(".local/share");
        let config = home.join(".config");
        Some(Self {
            data: [
                Some(mac.clone()),
                variable("XDG_DATA_HOME").or(Some(local)),
                variable("APPDATA"),
                Some(home.join("snap/dbeaver-ce/current/.local/share")),
                Some(home.join(".var/app/io.dbeaver.DBeaverCommunity/data")),
            ]
            .into_iter()
            .flatten()
            .collect(),
            settings: [
                Some(mac.join("Application Support")),
                variable("XDG_CONFIG_HOME").or(Some(config)),
                variable("APPDATA"),
            ]
            .into_iter()
            .flatten()
            .collect(),
            home,
        })
    }

    pub(super) fn jetbrains(&self) -> Vec<PathBuf> {
        self.settings
            .iter()
            .flat_map(|settings| folders(&settings.join("JetBrains")))
            .collect()
    }
}

pub(super) fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
}

pub fn import_sources(locations: &ImportLocations) -> Vec<ImportSource> {
    let mut found = Vec::new();
    for settings in &locations.settings {
        for folder in ["com.tinyapp.TablePlus", "com.tinyapp.TablePlus-setapp"] {
            add(
                &mut found,
                ImportApp::TablePlus,
                None,
                settings.join(folder).join("Data/Connections.plist"),
            );
        }
    }
    for data in &locations.data {
        for project in ["DBeaverData", ".DBeaverData"]
            .iter()
            .flat_map(|folder| folders(&data.join(folder).join("workspace6")))
        {
            add(
                &mut found,
                ImportApp::DBeaver,
                name(&project),
                project.join(".dbeaver/data-sources.json"),
            );
        }
    }
    for ide in locations.jetbrains() {
        for file in [
            "options/dataSources.xml",
            "projects/default/.idea/dataSources.xml",
        ] {
            add(&mut found, ImportApp::DataGrip, name(&ide), ide.join(file));
        }
    }
    for project in folders(&locations.home.join("DataGripProjects")) {
        add(
            &mut found,
            ImportApp::DataGrip,
            name(&project),
            project.join(".idea/dataSources.xml"),
        );
    }
    found.truncate(MAX_SOURCES);
    found
}

fn add(found: &mut Vec<ImportSource>, app: ImportApp, place: Option<String>, path: PathBuf) {
    let path = with_system_separators(&path);
    if !path.is_file() || found.iter().any(|source| source.path == path) {
        return;
    }
    let title = place.map_or_else(
        || app.title().to_owned(),
        |place| format!("{} ({place})", app.title()),
    );
    found.push(ImportSource { app, title, path });
}

fn with_system_separators(path: &Path) -> PathBuf {
    path.components().collect()
}

fn name(folder: &Path) -> Option<String> {
    folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

fn folders(parent: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut folders: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    folders
}

pub(super) fn login_name() -> Option<String> {
    ["USER", "USERNAME"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|name| !name.is_empty())
}
