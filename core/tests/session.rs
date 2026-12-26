//! The safety copy and the list of recent projects. One test, because the settings folder is shared.

use laserdesk_core::document::Document;
use laserdesk_core::laser::settings::set_config_dir;
use laserdesk_core::session::{SafetyCopy, note_recent, recent, unsaved};

#[test]
fn unsaved_work_comes_back_and_saved_work_does_not() {
    let dir = std::env::temp_dir().join(format!("laserdesk-session-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    set_config_dir(dir.clone());
    let doc = Document { mark_count: 12, path: Some(dir.join("ring.gfm")), ..Default::default() };

    let copy = SafetyCopy::new().unwrap();
    copy.save(&doc, 1).unwrap();
    assert!(unsaved().is_empty(), "the program that owns it still runs");
    drop(copy);
    let found = unsaved();
    assert_eq!(found.len(), 1);
    let back = found[0].open().unwrap();
    assert_eq!((back.mark_count, back.path), (12, doc.path.clone()));
    found[0].delete();
    assert!(unsaved().is_empty());

    // saved: nothing is left, and a copy that was still on its way does not come back
    let copy = SafetyCopy::new().unwrap();
    copy.save(&doc, 1).unwrap();
    copy.clear(2);
    copy.save(&doc, 2).unwrap();
    drop(copy);
    assert!(unsaved().is_empty());
    // a damaged copy is not offered and does no harm
    std::fs::write(dir.join("autosave/x.gfm"), "{").unwrap();
    assert!(unsaved().is_empty());

    for i in 0..12 {
        note_recent(&dir.join(format!("{i}.gfm")), true);
    }
    note_recent(&dir.join("5.gfm"), true);
    let list = note_recent(&dir.join("11.gfm"), false);
    assert_eq!(list, recent());
    assert_eq!(list.len(), 8);
    assert!(list[0].ends_with("5.gfm") && list[1].ends_with("10.gfm"));
    let _ = std::fs::remove_dir_all(&dir);
}
