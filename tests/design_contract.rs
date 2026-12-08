//! Release and migration contract, independent of a user's Windows profile.
use std::path::Path;

#[test]
fn installer_tracks_major_release_version() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let install = std::fs::read_to_string(root.join("installer/tuneforge.iss")).unwrap();
    assert_eq!(env!("CARGO_PKG_VERSION_MAJOR"), "1");
    assert!(install.contains(&format!(
        "#define MyAppVersion \"{}\"",
        env!("CARGO_PKG_VERSION")
    )));
}
