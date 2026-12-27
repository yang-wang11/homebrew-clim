use clim::{
    artifact::{unpack, verify},
    config::{Backend, Format, Source, Tool},
    network::Transport,
    plan::resolve,
};
use std::{collections::BTreeMap, fs};
use tempfile::tempdir;

fn archive(path: &str, data: &[u8], kind: tar::EntryType) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    // Raw name fixture deliberately bypasses tar Builder's path validation.
    header.as_mut_bytes()[..path.len()].copy_from_slice(path.as_bytes());
    header.set_mode(0o755);
    header.set_size(data.len() as u64);
    header.set_entry_type(kind);
    header.set_cksum();
    builder.append(&header, data).unwrap();
    builder.into_inner().unwrap()
}
#[test]
fn verifies_sha256_and_rejects_tampering() {
    let hash = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    verify(b"hello", hash).unwrap();
    assert!(verify(b"world", hash).is_err());
}
#[test]
fn extracts_regular_files_and_rejects_escaping_paths_and_links() {
    let tmp = tempdir().unwrap();
    unpack(
        &archive("dir/tool", b"hello", tar::EntryType::Regular),
        Format::Tar,
        tmp.path(),
    )
    .unwrap();
    assert_eq!(fs::read(tmp.path().join("dir/tool")).unwrap(), b"hello");
    for (path, kind) in [
        ("../escape", tar::EntryType::Regular),
        ("/absolute", tar::EntryType::Regular),
        ("link", tar::EntryType::Symlink),
        ("hard", tar::EntryType::Link),
        ("device", tar::EntryType::Char),
    ] {
        let dest = tempdir().unwrap();
        assert!(unpack(&archive(path, b"", kind), Format::Tar, dest.path()).is_err());
    }
}
struct Fixture(Vec<u8>);
impl Transport for Fixture {
    fn get(&self, _: &str, _: usize) -> anyhow::Result<Vec<u8>> {
        Ok(self.0.clone())
    }
}
fn tool(source: Source) -> Tool {
    Tool {
        runtime: None,
        backend: Backend::Binary,
        version: "latest".into(),
        package: None,
        source: Some(source),
        commands: BTreeMap::from([("demo".into(), "demo".into())]),
        allow_builds: vec![],
    }
}
#[test]
fn resolves_platform_metadata_to_a_fixed_artifact() {
    let platform = format!(
        "darwin-{}",
        if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "amd64"
        }
    );
    let metadata = serde_json::json!({"version":"1.2.3", "artifacts":{platform:{"url":"https://example.org/demo","sha256":"a".repeat(64),"format":"raw"}}});
    let resolved = resolve(
        &tool(Source::Metadata {
            url: "https://example.org/latest.json".into(),
        }),
        &Fixture(serde_json::to_vec(&metadata).unwrap()),
    )
    .unwrap();
    assert_eq!(resolved.version, "1.2.3");
    assert_eq!(resolved.url.as_deref(), Some("https://example.org/demo"));
}
#[test]
fn rejects_ambiguous_release_assets_and_nonmatching_fixed_version() {
    let mut t = tool(Source::GithubRelease {
        repo: "acme/demo".into(),
        asset_template: "demo-{tag}-{os}-{arch}.tar.gz".into(),
        sha256: None,
    });
    let name = format!(
        "demo-v1.2.3-darwin-{}.tar.gz",
        if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "amd64"
        }
    );
    let asset = serde_json::json!({"name":name,"browser_download_url":"https://github.com/acme/demo/releases/download/v1.2.3/demo.tar.gz","digest":format!("sha256:{}", "a".repeat(64))});
    let release = serde_json::json!({"tag_name":"v1.2.3","draft":false,"prerelease":false,"assets":[asset.clone(),asset]});
    assert!(resolve(&t, &Fixture(serde_json::to_vec(&release).unwrap())).is_err());
    t.version = "v2.0.0".into();
    let release =
        serde_json::json!({"tag_name":"v1.2.3","draft":false,"prerelease":false,"assets":[]});
    assert!(resolve(&t, &Fixture(serde_json::to_vec(&release).unwrap())).is_err());
}
#[test]
fn raw_artifacts_do_not_overwrite_existing_files() {
    let tmp = tempdir().unwrap();
    unpack(b"first", Format::Raw, tmp.path()).unwrap();
    assert!(unpack(b"second", Format::Raw, tmp.path()).is_err());
    assert_eq!(fs::read(tmp.path().join("artifact")).unwrap(), b"first");
}

#[test]
fn standard_tar_current_directory_root_entries_are_accepted() {
    for root in [".", "./", "././"] {
        let mut bytes = archive(root, b"", tar::EntryType::Directory);
        bytes.truncate(bytes.len() - 1024);
        bytes.extend(archive(
            "./demo",
            b"#!/bin/sh\nexit 0\n",
            tar::EntryType::Regular,
        ));
        for format in [Format::Tar, Format::TarGz] {
            let data = if format == Format::TarGz {
                let mut encoder =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
                std::io::Write::write_all(&mut encoder, &bytes).unwrap();
                encoder.finish().unwrap()
            } else {
                bytes.clone()
            };
            let destination = tempdir().unwrap();
            unpack(&data, format, destination.path()).unwrap();
            assert_eq!(
                fs::read(destination.path().join("demo")).unwrap(),
                b"#!/bin/sh\nexit 0\n"
            );
        }
    }
}

#[test]
fn archive_directory_payloads_are_not_exempt_from_validation() {
    let tmp = tempdir().unwrap();
    assert!(
        unpack(
            &archive("dir", b"hidden data", tar::EntryType::Directory),
            Format::Tar,
            tmp.path()
        )
        .is_err()
    );
}

#[test]
fn extension_metadata_is_bounded_before_tar_preprocessing() {
    let tmp = tempdir().unwrap();
    let bytes = archive(
        "././@LongLink",
        &vec![b'a'; 65 * 1024],
        tar::EntryType::GNULongName,
    );
    let error = unpack(&bytes, Format::Tar, tmp.path()).unwrap_err();
    assert!(format!("{error:#}").contains("metadata exceeds"));
}

#[test]
fn gzip_expansion_limit_includes_non_file_data() {
    use std::io::Read;
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut builder = tar::Builder::new(encoder);
    let mut header = tar::Header::new_gnu();
    header.set_path("dir").unwrap();
    header.set_mode(0o755);
    header.set_size(clim::artifact::EXPANDED_LIMIT + 512);
    header.set_entry_type(tar::EntryType::Directory);
    header.set_cksum();
    builder
        .append(
            &header,
            std::io::repeat(0).take(clim::artifact::EXPANDED_LIMIT + 512),
        )
        .unwrap();
    let bytes = builder.into_inner().unwrap().finish().unwrap();
    let tmp = tempdir().unwrap();
    let error = unpack(&bytes, Format::TarGz, tmp.path()).unwrap_err();
    assert!(format!("{error:#}").contains("expanded size limit"));
}
