//! End-to-end checks for the client -> dedicated server flow, using temporary
//! directories only. No real game data is touched.

use mod_analyzer::{BaroConfig, ModList, write_enabled_mods};
use mod_targets::{
    ClientLayout, DetectEnv, FILELIST_FILE, InstallRequest, ModSource, ServerLayout, Strategy,
    install, uninstall,
};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const CLIENT_CONFIG: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<config language="English" autosaveintervalseconds="300">
  <!-- client settings must survive a server profile apply -->
  <graphicssettings width="1920" height="1080" />
  <contentpackages>
    <corepackage path="Content/ContentPackages/Vanilla.xml" />
    <regularpackages>
      <package path="LocalMods/111/filelist.xml" />
      <package path="Workshop/ClientOnly/filelist.xml" />
    </regularpackages>
  </contentpackages>
  <player name="ClientPlayer" />
</config>
"#;

const SERVER_CONFIG: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<config language="Simplified Chinese">
  <!-- dedicated server settings -->
  <contentpackages>
    <corepackage path="Content/ContentPackages/Vanilla.xml" />
    <regularpackages>
    </regularpackages>
  </contentpackages>
  <serversettings port="27015" />
</config>
"#;

struct Fixture {
    _root: TempDir,
    root: PathBuf,
    client: ClientLayout,
    server: ServerLayout,
}

fn write_mod(client_data: &Path, folder: &str, name: &str, data: &str) -> PathBuf {
    let dir = client_data.join("LocalMods").join(folder);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join(FILELIST_FILE),
        format!(
            r#"<contentpackage name="{name}" modversion="1.0" corepackage="False" steamworkshopid="{folder}" gameversion="1.0" expectedhash="" />"#
        ),
    )
    .unwrap();
    fs::write(dir.join("data.txt"), data).unwrap();
    dir
}

fn fixture() -> Fixture {
    let root = TempDir::new().unwrap();
    let client_data = root.path().join("client");
    let server_dir = root.path().join("server");
    fs::create_dir_all(client_data.join("LocalMods")).unwrap();
    fs::create_dir_all(client_data.join("ModLists")).unwrap();
    fs::create_dir_all(server_dir.join("LocalMods")).unwrap();
    fs::write(client_data.join("config_player.xml"), CLIENT_CONFIG).unwrap();
    fs::write(server_dir.join("config_player.xml"), SERVER_CONFIG).unwrap();

    let client = ClientLayout::detect(&client_data).unwrap();
    let server = ServerLayout::detect_with_env(
        &server_dir,
        None,
        &DetectEnv {
            xdg_data_home: Some(root.path().join("data")),
            home: Some(root.path().join("home")),
        },
    )
    .unwrap();

    Fixture {
        root: root.path().to_path_buf(),
        _root: root,
        client,
        server,
    }
}

#[test]
fn install_from_client_to_server_keeps_the_source_and_client_config() {
    for (strategy, folder) in [
        (Strategy::Copy, "111"),
        (Strategy::Softlink, "222"),
        (Strategy::Hardlink, "333"),
    ] {
        let fixture = fixture();
        let source = write_mod(
            &fixture.client.data_dir,
            folder,
            &format!("Mod {folder}"),
            "client data",
        );
        let client_config_before = fs::read_to_string(fixture.client.config_file.clone()).unwrap();

        let found = ModSource::from_client(&fixture.client)
            .find(folder)
            .expect("client source should be discoverable");
        assert_eq!(found, source);

        let outcome = install(&InstallRequest {
            source: found,
            destination_root: fixture.server.local_mods_dir.clone(),
            name: folder.to_string(),
            strategy,
            replace: false,
            trash_root: Some(fixture.server.local_mods_dir.join(".trash")),
        })
        .unwrap();

        assert_eq!(outcome.strategy, strategy);
        assert_eq!(
            fs::read(outcome.target.join("data.txt")).unwrap(),
            b"client data"
        );
        assert!(outcome.target.join(FILELIST_FILE).is_file());

        #[cfg(unix)]
        if strategy == Strategy::Hardlink {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(
                fs::metadata(source.join("data.txt")).unwrap().ino(),
                fs::metadata(outcome.target.join("data.txt")).unwrap().ino()
            );
        }

        let report = write_enabled_mods(
            &fixture.server.config_file,
            &[folder.to_string()],
            &fixture.root.join("backups"),
            5,
        )
        .unwrap();
        assert!(report.changed);
        let server_config = fs::read_to_string(fixture.server.config_file.clone()).unwrap();
        assert!(server_config.contains(&format!("LocalMods/{folder}/filelist.xml")));
        assert!(server_config.contains("<!-- dedicated server settings -->"));
        assert!(server_config.contains(r#"<serversettings port="27015" />"#));
        assert_eq!(
            BaroConfig::from_file(&fixture.server.config_file)
                .unwrap()
                .enabled_folders(),
            vec![folder.to_string()]
        );

        // Applying the server config never rewrites the client config.
        assert_eq!(
            fs::read_to_string(fixture.client.config_file.clone()).unwrap(),
            client_config_before
        );

        // Uninstalling only moves the server entry; the client mod remains.
        let removed = uninstall(
            &fixture.server.local_mods_dir,
            folder,
            &fixture.server.local_mods_dir.join(".trash"),
            3,
        )
        .unwrap();
        assert!(!outcome.target.exists());
        assert!(removed.trashed_to.exists());
        assert!(source.join(FILELIST_FILE).is_file());
        assert_eq!(fs::read(source.join("data.txt")).unwrap(), b"client data");
        assert_eq!(
            fs::read_to_string(fixture.client.config_file).unwrap(),
            client_config_before
        );
    }
}

#[test]
fn profile_import_export_roundtrip_preserves_order_and_special_characters() {
    let fixture = fixture();
    let profile_dir = fixture.server.mod_lists_dir.clone();
    fs::create_dir_all(&profile_dir).unwrap();
    let profile = ModList {
        profile_name: "Imported from client".to_string(),
        base_package: "Vanilla".to_string(),
        mods: vec![
            "Vanilla QoL & Fixes".to_string(),
            "Real Sonar".to_string(),
            "木萌BaldFix".to_string(),
        ],
    };
    profile
        .save_to_file(profile_dir.join("imported.xml"))
        .unwrap();

    let loaded = ModList::from_xml_path(profile_dir.join("imported.xml")).unwrap();
    assert_eq!(loaded.profile_name, profile.profile_name);
    assert_eq!(loaded.mods, profile.mods);
    assert_eq!(loaded.base_package, profile.base_package);

    let export = fixture.root.join("exported.xml");
    fs::copy(profile_dir.join("imported.xml"), &export).unwrap();
    let imported = ModList::from_xml_path(&export).unwrap();
    assert_eq!(imported.mods, profile.mods);
    assert!(
        fs::read_to_string(&export)
            .unwrap()
            .contains("Vanilla QoL &amp; Fixes")
    );
}

#[test]
fn server_layout_overrides_and_backups_are_independent() {
    let fixture = fixture();
    let client_config_before = fs::read_to_string(&fixture.client.config_file).unwrap();
    let backup_dir = fixture.root.join("server-backups");

    let report = write_enabled_mods(
        &fixture.server.config_file,
        &["444".to_string()],
        &backup_dir,
        5,
    )
    .unwrap();
    let backup = report.backup.expect("a backup must be created");
    assert!(backup.exists());
    assert!(
        fs::read_to_string(&backup)
            .unwrap()
            .contains("<!-- dedicated server settings -->")
    );
    assert_eq!(
        fs::read_to_string(&fixture.client.config_file).unwrap(),
        client_config_before
    );

    // Restoring the server backup leaves the client config alone as well.
    mod_analyzer::restore_config_backup(&fixture.server.config_file, &backup, &backup_dir, 5)
        .unwrap();
    assert!(
        !fs::read_to_string(&fixture.server.config_file)
            .unwrap()
            .contains("LocalMods/444")
    );
    assert_eq!(
        fs::read_to_string(&fixture.client.config_file).unwrap(),
        client_config_before
    );
}

#[test]
fn profile_names_cannot_escape_the_profile_directory() {
    assert!(ModList::validate_profile_name("../client").is_err());
    assert!(ModList::validate_profile_name("a/b").is_err());
    assert!(ModList::validate_profile_name("valid name").is_ok());
}
