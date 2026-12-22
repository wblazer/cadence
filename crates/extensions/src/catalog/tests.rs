use super::*;
use std::{fs, os::unix::fs::symlink};

const ID: &str = "jam.afterglow";

#[test]
fn update_by_id_requires_exact_review_and_can_restore_after_restart() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("extensions");
    let original = install(&dir, TEMPLATE, None).unwrap();
    assert!(!original.get(ID).unwrap().has_previous);
    let file = dir.join("old name.cadenza");
    fs::rename(dir.join(format!("{ID}.cadenza")), &file).unwrap();
    let changed = TEMPLATE.replace("1 7 |", "1 4 |");
    assert!(install(&dir, &changed, None).is_err());
    assert!(install(&dir, &changed, Some(original.get(ID).unwrap())).is_err());
    let review = Catalog::refresh(&dir);
    let old = review.get(ID).unwrap();
    fs::write(&file, format!("// user's edit\n{TEMPLATE}")).unwrap();
    assert!(install(&dir, &changed, Some(old)).is_err());
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .starts_with("// user's edit")
    );
    fs::write(&file, TEMPLATE).unwrap();
    let new = install(&dir, &changed, Some(old)).unwrap();
    assert_eq!(new.get(ID).unwrap().script.source, changed);
    assert_eq!(fs::read_to_string(&file).unwrap(), changed);
    assert!(install(&dir, TEMPLATE, Some(old)).is_err());
    let restart = Catalog::refresh(&dir);
    let current = restart.get(ID).unwrap();
    assert!(current.has_previous);
    let restore = previous(&dir, current).unwrap();
    assert_eq!(restore, TEMPLATE);
    let restored = install(&dir, &restore, Some(current)).unwrap();
    assert_eq!(previous(&dir, restored.get(ID).unwrap()).unwrap(), changed);
    assert_eq!(fs::read_to_string(file).unwrap(), TEMPLATE);
    assert!(restored.issues.is_empty());
}

#[test]
fn refuse_collisions_invalid_files_and_duplicate_ids() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let target = dir.join(format!("{ID}.cadenza"));
    fs::write(&target, "unfinished").unwrap();
    assert!(install(dir, TEMPLATE, None).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "unfinished");
    fs::remove_file(target).unwrap();
    assert!(install(dir, &TEMPLATE.replace(ID, "cadence.evil"), None).is_err());
    assert!(install(dir, "fn main(){}", None).is_err());
    fs::write(dir.join("A.cadenza"), TEMPLATE).unwrap();
    fs::write(dir.join("B.cadenza"), TEMPLATE).unwrap();
    assert!(Catalog::refresh(dir).duplicates.contains(ID));
    assert!(install(dir, TEMPLATE, None).is_err());
    let fork = install(dir, &TEMPLATE.replace(ID, "local.mine"), None).unwrap();
    assert!(fork.get("local.mine").is_ok());
    assert!(fork.get(ID).is_err());
}

#[test]
fn no_links_devices_oversize_or_stolen_backups() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("extensions");
    let incoming = root.path().join("handoff.CADENZA");
    fs::write(&incoming, TEMPLATE).unwrap();
    assert_eq!(read_drop(&incoming).unwrap(), TEMPLATE);
    let link = root.path().join("link.cadenza");
    symlink(&incoming, &link).unwrap();
    assert!(read_drop(&link).is_err());
    symlink(root.path(), root.path().join("alias")).unwrap();
    assert!(read_drop(&root.path().join("alias/handoff.CADENZA")).is_err());
    assert!(install(&root.path().join("alias/extensions"), TEMPLATE, None).is_err());
    assert!(!dir.exists());
    fs::create_dir(&dir).unwrap();
    let dest = dir.join(format!("{ID}.cadenza"));
    symlink(&incoming, &dest).unwrap();
    assert!(install(&dir, TEMPLATE, None).is_err());
    assert!(dest.is_symlink());
    fs::remove_file(&dest).unwrap();
    fs::hard_link(&incoming, &dest).unwrap();
    assert!(read_drop(&incoming).is_err());
    assert!(install(&dir, TEMPLATE, None).is_err());
    fs::remove_file(&dest).unwrap();
    let installed = install(&dir, TEMPLATE, None).unwrap();
    let before = installed.get(ID).unwrap();
    fs::remove_dir(dir.join(".versions").join(ID)).unwrap();
    symlink(root.path(), dir.join(".versions").join(ID)).unwrap();
    assert!(install(&dir, &TEMPLATE.replace("1 7 |", "1 3 |"), Some(before)).is_err());
    assert!(!root.path().join("1").exists());
    assert_eq!(fs::read_to_string(dest).unwrap(), TEMPLATE);
    fs::write(&incoming, vec![32; crate::MAX_BYTES + 1]).unwrap();
    assert!(read_drop(&incoming).is_err());
    fs::write(&incoming, [0xff]).unwrap();
    assert!(read_drop(&incoming).is_err());
    fs::remove_file(&incoming).unwrap();
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &incoming,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR,
        0,
    )
    .unwrap();
    assert!(read_drop(&incoming).is_err());
}
