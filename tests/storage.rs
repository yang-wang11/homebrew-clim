use clim::storage::Layout;
use std::{fs, os::unix::fs::symlink, path::Path};

#[test]
fn filesystem_root_is_rejected_after_alias_resolution() {
    let tmp = tempfile::tempdir().unwrap();
    let alias = tmp.path().join("root-alias");
    symlink("/", &alias).unwrap();
    for root in [Path::new("/").to_path_buf(), alias.clone(), alias.join(".")] {
        assert!(Layout::new(root).is_err(), "filesystem root alias accepted");
    }
    assert_eq!(fs::read_link(alias).unwrap(), Path::new("/"));
}

#[test]
fn ordinary_root_aliases_and_missing_children_remain_supported() {
    let tmp = tempfile::tempdir().unwrap();
    let directory = tmp.path().join("real");
    fs::create_dir(&directory).unwrap();
    let alias = tmp.path().join("alias");
    symlink(&directory, &alias).unwrap();
    assert_eq!(
        Layout::new(alias.clone()).unwrap().root,
        directory.canonicalize().unwrap()
    );
    assert_eq!(
        Layout::new(alias.join("new/cli")).unwrap().root,
        directory.canonicalize().unwrap().join("new/cli")
    );
    assert!(!directory.join("new").exists());
}
