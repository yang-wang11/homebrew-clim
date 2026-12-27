use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;

pub const YAML_LIMIT: u64 = 2 * 1024 * 1024;
pub const IGNORE: &str = "/tools.yaml\n/installed.yaml\n/environments.yaml\n/bin/\n/tools/\n/state/\n/cache/\n/managers/\n/runtimes/\n/data/\n";

#[derive(Debug, Clone)]
pub struct Layout {
    pub root: PathBuf,
}
impl Layout {
    pub fn new(root: PathBuf) -> Result<Self> {
        let root = if root.is_absolute() {
            root
        } else {
            std::env::current_dir()?.join(root)
        };
        ensure!(
            !root.components().any(|c| matches!(c, Component::ParentDir)),
            "root must not contain .."
        );
        ensure!(
            root != Path::new("/"),
            "filesystem root is not a management directory"
        );
        // Resolve the existing prefix even for a new root (macOS /var aliases /private/var).
        let ancestor = root
            .ancestors()
            .find(|path| path.exists())
            .context("root has no existing ancestor")?;
        let root = ancestor.canonicalize()?.join(root.strip_prefix(ancestor)?);
        ensure!(
            root != Path::new("/"),
            "filesystem root is not a management directory"
        );
        Ok(Self { root })
    }
    pub fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }
    pub fn init(&self) -> Result<()> {
        for name in [
            "", "bin", "tools", "state", "cache", "managers", "runtimes", "data",
        ] {
            self.directory(&self.path(name))?;
        }
        let config = self.path("tools.yaml");
        if !config.exists() {
            write_yaml(&config, &crate::config::Config::default())?;
        }
        let ignore = self.path(".gitignore");
        regular_or_absent(&ignore)?;
        let mut content = if ignore.exists() {
            fs::read_to_string(&ignore)?
        } else {
            String::new()
        };
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        for line in IGNORE.lines() {
            if !content.lines().any(|l| l == line) {
                content.push_str(line);
                content.push('\n');
            }
        }
        atomic_write(&ignore, content.as_bytes())?;
        Ok(())
    }
    pub fn directory(&self, path: &Path) -> Result<()> {
        ensure!(
            path.starts_with(&self.root),
            "directory outside management root"
        );
        reject_symlink_ancestors(path, &self.root)?;
        create_directory(path)?;
        reject_symlink_ancestors(path, &self.root)?;
        ensure!(fs::symlink_metadata(path)?.is_dir(), "expected directory");
        Ok(())
    }
    pub fn lock(&self) -> Result<File> {
        self.directory(&self.path("state"))?;
        let path = self.path("state/change.lock");
        regular_or_absent(&path)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        fs2::FileExt::try_lock_exclusive(&file).context("another clim mutation is running")?;
        Ok(file)
    }
}
/// Configure only directories created by this call; never chmod existing user directories.
pub fn create_directory(path: &Path) -> Result<()> {
    let mut missing = Vec::new();
    for ancestor in path.ancestors() {
        match fs::metadata(ancestor) {
            Ok(meta) => {
                ensure!(meta.is_dir(), "expected directory {}", ancestor.display());
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => missing.push(ancestor),
            Err(error) => return Err(error).context("cannot inspect directory"),
        }
    }
    for directory in missing.into_iter().rev() {
        match fs::create_dir(directory) {
            Ok(()) => fs::set_permissions(directory, fs::Permissions::from_mode(0o755))?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                ensure!(
                    fs::symlink_metadata(directory)?.is_dir(),
                    "expected directory"
                );
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("cannot create directory {}", directory.display()));
            }
        }
    }
    Ok(())
}
pub fn reject_symlink_ancestors(path: &Path, root: &Path) -> Result<()> {
    for ancestor in path.ancestors() {
        if !ancestor.starts_with(root) {
            break;
        }
        if let Ok(meta) = fs::symlink_metadata(ancestor) {
            ensure!(
                !meta.file_type().is_symlink(),
                "managed directory is a symbolic link"
            );
        }
    }
    Ok(())
}
pub fn regular_or_absent(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => ensure!(
            meta.is_file() && !meta.file_type().is_symlink(),
            "refusing non-regular state file"
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
pub fn read_yaml<T: DeserializeOwned>(path: &Path) -> Result<T> {
    regular_or_absent(path)?;
    let mut data = Vec::new();
    File::open(path)?
        .take(YAML_LIMIT + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= YAML_LIMIT, "YAML exceeds size limit");
    // Validate duplicate mapping keys before typed deserialization into a BTreeMap.
    let _: yaml_serde::Value = yaml_serde::from_slice(&data).context("invalid YAML")?;
    yaml_serde::from_slice(&data).context("invalid YAML schema")
}
pub fn write_yaml<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    atomic_write(path, yaml_serde::to_string(value)?.as_bytes())
}
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    regular_or_absent(path)?;
    let parent = path.parent().context("missing parent directory")?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}
