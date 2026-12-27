use crate::config::Format;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
};
pub const DOWNLOAD_LIMIT: usize = 256 * 1024 * 1024;
pub const EXPANDED_LIMIT: u64 = 512 * 1024 * 1024;
pub const ENTRY_LIMIT: usize = 10_000;
pub const METADATA_LIMIT: u64 = 64 * 1024;
pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub fn file_digest(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}
pub fn verify(data: &[u8], expected: &str) -> Result<()> {
    crate::config::validate_digest(expected)?;
    ensure!(
        digest(data).eq_ignore_ascii_case(expected),
        "artifact SHA-256 mismatch"
    );
    Ok(())
}
pub fn unpack(data: &[u8], format: Format, destination: &Path) -> Result<()> {
    unpack_inner(data, format, destination, false)
}
/// Official manager distributions may deduplicate regular files with hard links.
/// Materialize only direct archive-file targets as bounded independent copies.
pub(crate) fn unpack_manager(data: &[u8], format: Format, destination: &Path) -> Result<()> {
    unpack_inner(data, format, destination, true)
}
fn unpack_inner(data: &[u8], format: Format, destination: &Path, manager: bool) -> Result<()> {
    ensure!(
        data.len() <= DOWNLOAD_LIMIT,
        "artifact exceeds download limit"
    );
    fs::create_dir_all(destination)?;
    ensure!(
        fs::symlink_metadata(destination)?.is_dir(),
        "payload is not a directory"
    );
    match format {
        Format::Raw => {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(destination.join("artifact"))?;
            file.write_all(data)?;
            file.sync_all()?;
            file.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        Format::Tar => extract_tar(data, destination, manager)?,
        Format::TarGz => extract_tar(flate2::read::GzDecoder::new(data), destination, manager)?,
    }
    Ok(())
}
fn extract_tar<R: Read>(reader: R, destination: &Path, manager: bool) -> Result<()> {
    // Bound every decompressed byte before tar can allocate extension metadata or skip data.
    let mut expanded = tempfile::NamedTempFile::new_in(destination)?;
    let consumed = io::copy(&mut reader.take(EXPANDED_LIMIT + 1), &mut expanded)?;
    ensure!(
        consumed <= EXPANDED_LIMIT,
        "archive exceeds expanded size limit"
    );
    let mut raw = tar::Archive::new(expanded.reopen()?);
    for (index, entry) in raw.entries()?.raw(true).enumerate() {
        ensure!(index < ENTRY_LIMIT, "archive exceeds entry limit");
        let entry = entry?;
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            ensure!(entry.size() == 0, "archive directory contains data");
        } else if !kind.is_file() {
            ensure!(
                entry.size() <= METADATA_LIMIT,
                "archive metadata exceeds size limit"
            );
        }
    }
    let mut archive = tar::Archive::new(expanded.reopen()?);
    let mut total = 0u64;
    let mut regular_files = BTreeSet::new();
    let mut copies = Vec::new();
    for (index, entry) in archive.entries()?.enumerate() {
        ensure!(index < ENTRY_LIMIT, "archive exceeds entry limit");
        let mut entry = entry?;
        let relative = entry.path()?.into_owned();
        let name = relative.to_str().context("non-UTF8 archive path")?;
        // Some archives explicitly include a harmless root directory entry.
        if relative.components().eq([std::path::Component::CurDir])
            && entry.header().entry_type().is_dir()
        {
            continue;
        }
        crate::config::validate_relative(name)?;
        let path = destination.join(relative);
        crate::storage::reject_symlink_ancestors(&path, destination)?;
        let kind = entry.header().entry_type();
        if manager && kind.is_hard_link() {
            ensure!(entry.size() == 0, "archive hard link contains data");
            let target = entry
                .link_name()?
                .context("missing archive hard link target")?
                .into_owned();
            crate::config::validate_relative(
                target.to_str().context("non-UTF8 archive hard link")?,
            )?;
            copies.push((path, destination.join(target)));
            continue;
        }
        ensure!(
            kind.is_file() || kind.is_dir(),
            "archive contains a link or special file"
        );
        if kind.is_dir() {
            fs::create_dir_all(&path)?;
            continue;
        }
        total = total
            .checked_add(entry.size())
            .context("archive size overflow")?;
        ensure!(
            total <= EXPANDED_LIMIT,
            "archive exceeds expanded size limit"
        );
        fs::create_dir_all(path.parent().context("missing archive parent")?)?;
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)?;
        let actual = io::copy(&mut entry, &mut file)?;
        ensure!(actual == entry.size(), "truncated archive entry");
        let mode = entry.header().mode()?;
        file.set_permissions(fs::Permissions::from_mode(if mode & 0o111 != 0 {
            0o755
        } else {
            0o644
        }))?;
        file.sync_all()?;
        regular_files.insert(path);
    }
    for (path, source) in copies {
        ensure!(
            regular_files.contains(&source),
            "hard link target is not a regular file from this archive"
        );
        crate::storage::reject_symlink_ancestors(&source, destination)?;
        crate::storage::reject_symlink_ancestors(&path, destination)?;
        let metadata = fs::symlink_metadata(&source)?;
        ensure!(metadata.is_file(), "hard link target is not a regular file");
        total = total
            .checked_add(metadata.len())
            .context("archive size overflow")?;
        ensure!(
            total <= EXPANDED_LIMIT,
            "archive copies exceed expanded size limit"
        );
        fs::create_dir_all(path.parent().context("missing archive parent")?)?;
        let mut input = File::open(&source)?;
        let mut file = OpenOptions::new().create_new(true).write(true).open(path)?;
        let copied = io::copy(
            &mut Read::by_ref(&mut input).take(metadata.len() + 1),
            &mut file,
        )?;
        ensure!(copied == metadata.len(), "archive hard link source changed");
        file.set_permissions(metadata.permissions())?;
        file.sync_all()?;
    }
    Ok(())
}
