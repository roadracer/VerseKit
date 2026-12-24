// VerseKit — companion for Star Citizen.
// Copyright (C) 2026 Xharig
//
// SPDX-License-Identifier: GPL-3.0-only
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, version 3.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! Only throwaway folders: a Linux-style home with a data folder, a LIVE and a PTU folder under it. The installation
//! of the machine is never touched: the game folder is checked to be the test one before anything is written.

use super::*;
use crate::game_start;
use crate::paths::{ENV_INSTALL_DIR, Host};

const ACTIONMAPS: &str = "<ActionMaps><actionmap name=\"seat_general\"/></ActionMaps>";
const ACTIONMAPS_NEW: &str = "<ActionMaps><actionmap name=\"changed\"/></ActionMaps>";
const PROFILE: &str = "<ActionMaps><actionmap name=\"profile_a\"/></ActionMaps>";
const ATTRIBUTES: &str = "<Attributes><Attr name=\"FOV\" value=\"80\"/></Attributes>";
const TEMPLATE: &[u8] = b"CHF\x00\x01template-bytes";

struct World {
    home: String,
    paths: Paths,
    data: String,
    live: String,
    ptu: String,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// A user whose game is quiet (`age` seconds since the log was written; `5`: it runs), with something of their own in
/// the data folder.
fn world(name: &str, age: u64) -> World {
    world_with_game(name, age, "LIVE")
}

fn world_with_game(name: &str, age: u64, game: &str) -> World {
    let home = crate::testdir::fresh(&format!("backupgame-{name}")).to_string_lossy().replace('\\', "/");
    let data = format!("{home}/daten");
    let live = format!("{home}/StarCitizen/{game}");
    let ptu = format!("{home}/StarCitizen/PTU");
    for folder in [&data, &live, &ptu] {
        std::fs::create_dir_all(folder).expect("folder");
    }
    std::fs::write(format!("{data}/bestand.json"), "{\"a\": 1}").expect("own data");
    std::fs::write(format!("{live}/Game.log"), "x").expect("log");
    let at = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
    std::fs::File::options()
        .write(true)
        .open(format!("{live}/Game.log"))
        .and_then(|f| f.set_modified(at))
        .expect("age");
    let vars = [
        ("VERSEKIT_HOME", data.as_str()),
        ("HOME", home.as_str()),
        (game_start::ENV_NO_PROCESS, "1"),
        (ENV_INSTALL_DIR, live.as_str()),
    ];
    let paths = Paths::new(Host::new(Flavor::Posix, &vars, &home));
    // Never the installation of the machine.
    assert_eq!(paths.game_folder().as_deref(), Some(live.as_str()));
    assert_eq!(paths.app_folder(), data);
    World { home, paths, data, live, ptu }
}

fn put(path: &str, content: &[u8]) {
    std::fs::create_dir_all(Path::new(path).parent().expect("parent")).expect("folder");
    std::fs::write(path, content).expect("file");
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn active(folder: &str) -> String {
    format!("{folder}/USER/Client/0/Profiles/default/actionmaps.xml")
}

fn profile(folder: &str, name: &str) -> String {
    format!("{folder}/USER/Client/0/controls/mappings/{name}")
}

fn template(folder: &str, name: &str) -> String {
    format!("{folder}/user/client/0/CustomCharacters/{name}")
}

/// Both channels with everything: active binding, game settings, a profile, a `user.cfg`, a character template.
fn fill(w: &World) {
    for (folder, language) in [(&w.live, "german_(germany)"), (&w.ptu, "english")] {
        put(&active(folder), ACTIONMAPS.as_bytes());
        put(&format!("{folder}/USER/Client/0/Profiles/default/attributes.xml"), ATTRIBUTES.as_bytes());
        put(&profile(folder, "profile_a.xml"), PROFILE.as_bytes());
        put(&format!("{folder}/user.cfg"), format!("g_language = {language}\nsys_maxfps = 90\n").as_bytes());
        put(&template(folder, "Pilotin.chf"), TEMPLATE);
    }
}

/// A backup of everything, as the page writes it.
fn backup_of(w: &World) -> String {
    let target = format!("{}/sicherung.zip", w.home);
    backup::write(&w.paths, &target, "5.4.0", &bindings_all(&w.paths)).expect("written");
    target
}

fn names_in(archive: &str) -> Vec<String> {
    let data = std::fs::read(archive).expect("archive");
    zip::entries(&data).expect("zip").into_iter().map(|e| e.name).collect()
}

fn mixed_archive(target: &str, members: &[(&str, &[u8])]) {
    let mut builder = zip::Builder::new((2026, 11, 19, 12, 0, 0));
    builder.add(backup::INFO_FILE, format!("{}\r\n", backup::MARKER).as_bytes()).unwrap();
    for (name, content) in members {
        builder.add(name, content).unwrap();
    }
    put(target, &builder.finish().unwrap());
}

#[cfg(windows)]
fn settings_paths(w: &World) -> Paths {
    Paths::new(
        Host::new(
            Flavor::Windows,
            &[
                ("HOME", &w.home),
                ("USERPROFILE", &w.home),
                ("APPDATA", &w.home),
                ("VERSEKIT_HOME", &w.data),
                (game_start::ENV_NO_PROCESS, "1"),
            ],
            &w.home,
        )
        .with_drives(&[]),
    )
}

#[cfg(windows)]
fn choose_ptu(paths: &Paths, folder: &str) {
    use crate::jsonio::Value;
    assert!(paths.set_setting(paths::SETTING_CHANNEL_FOLDERS, Value::Object(vec![("PTU".into(), Value::str(folder))])));
}

#[cfg(windows)]
#[test]
fn updater_detects_conflicting_selected_ptu_even_while_live_is_active() {
    let w = world("ptu-inactive", 7200);
    let paths = settings_paths(&w);
    let live = w.live.replace('/', "\\");
    let chosen = format!("{}/Old/PTU", w.home).replace('/', "\\");
    let launched = format!("{}/New/PTU-custom", w.home).replace('/', "\\");
    assert!(paths.set_setting("spiel_ordner", crate::jsonio::Value::str(&live)));
    put(&format!("{chosen}/user.cfg"), b"sys_maxfps = 30");
    choose_ptu(&paths, &chosen);
    let good = backup::write_before_hobokit_update(&paths, "5.13.2 r1", &"1".repeat(40)).unwrap();
    let good_file = good.path().to_str().unwrap().to_string();
    good.keep();

    put(&format!("{}/user.cfg", w.ptu), b"sys_maxfps = 60");
    let attempt = backup::write_before_hobokit_update(&paths, "5.13.2 r1", &"2".repeat(40));
    assert!(matches!(attempt, Err(backup::WriteError::Failed(reason)) if reason.contains("channel PTU")));
    std::fs::remove_file(format!("{}/user.cfg", w.ptu)).unwrap();

    put(&format!("{launched}/user.cfg"), b"sys_maxfps = 90");
    put(&active(&launched), ACTIONMAPS.as_bytes());
    put(
        &format!("{}/rsilauncher/logs/{}", w.home, crate::launcher_log::OLD_LOG_FILE),
        format!("[Launcher::launch] Launching Star Citizen PTU from ({launched})").as_bytes(),
    );
    assert_eq!(paths.game_folder().as_deref(), Some(live.as_str()));
    let attempt = backup::write_before_hobokit_update(&paths, "5.13.2 r1", &"2".repeat(40));
    assert!(matches!(attempt, Err(backup::WriteError::Failed(reason))
        if reason.contains("channel PTU") && reason.contains("PTU-custom")));
    assert!(matches!(restore(&paths, &good_file, true), Err(BindingsError::Failed(reason))
        if reason.contains("channel PTU") && reason.contains("PTU-custom")));
    assert_eq!(read(&format!("{chosen}/user.cfg")), "sys_maxfps = 30");
    assert_eq!(read(&format!("{launched}/user.cfg")), "sys_maxfps = 90");
}

#[cfg(windows)]
#[test]
fn manual_and_auto_backups_keep_identical_controls_from_separate_ptu_folders() {
    let w = world_with_game("manual-auto-ptu", 7200, "PTU");
    let paths = settings_paths(&w);
    let active_folder = w.live.replace('/', "\\");
    let chosen = format!("{}/Old/PTU", w.home).replace('/', "\\");
    assert!(paths.set_setting("spiel_ordner", crate::jsonio::Value::str(&active_folder)));
    put(&active(&chosen), ACTIONMAPS.as_bytes());
    put(&format!("{chosen}/USER/Client/0/Profiles/default/attributes.xml"), ATTRIBUTES.as_bytes());
    put(&profile(&chosen, "profile_a.xml"), PROFILE.as_bytes());
    choose_ptu(&paths, &chosen);
    assert_eq!(paths.game_folder().as_deref(), Some(active_folder.as_str()));
    let attributes = format!("{active_folder}/USER/Client/0/Profiles/default/attributes.xml");
    put(&active(&active_folder), ACTIONMAPS.as_bytes());
    put(&attributes, ATTRIBUTES.as_bytes());
    let mapping = profile(&active_folder, "profile_a.xml");
    put(&mapping, PROFILE.as_bytes());

    let manual = format!("{}/manual.zip", w.home);
    backup::write(&paths, &manual, "5.13.2 r1", &bindings_all(&paths)).unwrap();
    let trigger = crate::backup_auto::Trigger::Start;
    assert!(crate::backup_auto::set_enabled(&paths, trigger, true));
    let auto = crate::backup_auto::write(&paths, "5.13.2 r1", trigger).unwrap().unwrap();
    for archive in [&manual, &auto] {
        let contents = restore_contents(archive);
        assert!(contents.legacy.active && contents.legacy.game_settings);
        assert_eq!(contents.legacy.profiles, ["profile_a"]);
        assert_eq!(contents.channels.len(), 1);
        assert_eq!(contents.channels[0].channel, "PTU");

        for path in [&active(&active_folder), &attributes, &mapping] {
            std::fs::remove_file(path).unwrap();
        }
        let look = preview(&paths, archive);
        let legacy = look.iter().find(|channel| channel.legacy).unwrap();
        assert_eq!(legacy.active.len(), 2);
        assert!(legacy.active.iter().all(|item| item.change == Change::New));
        assert_eq!(legacy.additive[0].change, Change::New);
        let result = restore(&paths, archive, true).unwrap();
        assert_eq!(result.skipped, 0, "{result:?}");
        assert_eq!(result.count, 6, "{result:?}");
        assert_eq!(read(&active(&active_folder)), ACTIONMAPS);
        assert_eq!(read(&attributes), ATTRIBUTES);
        assert_eq!(read(&mapping), PROFILE);
        assert_eq!(read(&active(&chosen)), ACTIONMAPS);
    }
}

#[cfg(windows)]
#[test]
fn mixed_backup_restores_missing_controls_when_other_active_folder_data_survives() {
    let w = world_with_game("partial-ptu", 7200, "PTU");
    let paths = settings_paths(&w);
    let active_folder = w.live.replace('/', "\\");
    let chosen = format!("{}/Old/PTU", w.home).replace('/', "\\");
    assert!(paths.set_setting("spiel_ordner", crate::jsonio::Value::str(&active_folder)));
    put(&active(&chosen), ACTIONMAPS_NEW.as_bytes());
    choose_ptu(&paths, &chosen);
    let cfg = format!("{active_folder}/user.cfg");
    put(&cfg, b"sys_maxfps = 75");
    let mapping = profile(&active_folder, "profile_a.xml");
    put(&mapping, PROFILE.as_bytes());
    let lost = active(&active_folder);
    put(&lost, ACTIONMAPS.as_bytes());
    let archive = format!("{}/partial.zip", w.home);
    backup::write(&paths, &archive, "5.13.2 r1", &bindings_all(&paths)).unwrap();

    std::fs::remove_file(&lost).unwrap();
    assert!(
        preview(&paths, &archive).iter().any(|channel| channel.legacy
            && channel.active.iter().any(|item| item.name == ACTIVE && item.change == Change::New))
    );
    let result = restore(&paths, &archive, true).unwrap();
    assert_eq!(result.skipped, 0, "{result:?}");
    assert_eq!(read(&lost), ACTIONMAPS);
    assert_eq!(read(&mapping), PROFILE);
    assert_eq!(read(&cfg), "sys_maxfps = 75");
    assert_eq!(read(&active(&chosen)), ACTIONMAPS_NEW);
}

#[cfg(windows)]
#[test]
fn different_controls_for_one_missing_target_through_a_junction_are_refused() {
    let w = world("mixed-junction", 7200);
    let paths = settings_paths(&w);
    let chosen = w.ptu.replace('/', "\\");
    let active_folder = format!("{}/Alias", w.home).replace('/', "\\");
    std::fs::rename(format!("{}/Game.log", w.live), format!("{chosen}/Game.log")).unwrap();
    crate::testdir::link_folder(Path::new(&active_folder), Path::new(&chosen));
    choose_ptu(&paths, &chosen);
    assert!(paths.set_setting("spiel_ordner", crate::jsonio::Value::str(&active_folder)));
    let locations = paths.backup_game_locations(true).unwrap();
    assert_eq!(locations.active.as_deref(), Some(active_folder.as_str()));
    assert!(locations.candidates.contains(&("PTU".into(), chosen.clone())));

    let archive = format!("{}/junction.zip", w.home);
    mixed_archive(
        &archive,
        &[
            ("Steuerung/mappings/profile_a.xml", PROFILE.as_bytes()),
            ("Steuerung/actionmaps.xml", ACTIONMAPS.as_bytes()),
            ("Steuerung/Kanaele/PTU/actionmaps.xml", ACTIONMAPS_NEW.as_bytes()),
            ("Steuerung/Kanaele/PTU/user.cfg", b"sys_maxfps = 25"),
        ],
    );
    assert!(!Path::new(&active(&chosen)).exists());
    assert!(matches!(restore(&paths, &archive, true), Err(BindingsError::Failed(reason))
        if reason.contains("different game files") && reason.contains("actionmaps.xml")));
    assert!(!Path::new(&active(&chosen)).exists());
    assert!(!Path::new(&profile(&chosen, "profile_a.xml")).exists());
    assert!(!Path::new(&format!("{chosen}/user.cfg")).exists());
}

#[cfg(windows)]
#[test]
fn named_channels_resolve_missing_targets_through_a_shared_user_junction() {
    let w = world("named-user-junction", 7200);
    let paths = settings_paths(&w);
    let live = w.live.replace('/', "\\");
    let ptu = w.ptu.replace('/', "\\");
    assert!(paths.set_setting("spiel_ordner", crate::jsonio::Value::str(&live)));
    choose_ptu(&paths, &ptu);
    let locations = paths.backup_game_locations(true).unwrap();
    assert!(locations.candidates.contains(&("LIVE".into(), live.clone())));
    assert!(locations.candidates.contains(&("PTU".into(), ptu.clone())));

    let live_user = Path::new(&live).join("USER");
    let ptu_user = Path::new(&ptu).join("USER");
    std::fs::create_dir(&live_user).unwrap();
    crate::testdir::link_folder(&ptu_user, &live_user);
    let archive = format!("{}/named.zip", w.home);
    let independent = profile(&live, "profile_a.xml");
    mixed_archive(
        &archive,
        &[
            ("Steuerung/Kanaele/LIVE/mappings/profile_a.xml", PROFILE.as_bytes()),
            ("Steuerung/Kanaele/LIVE/actionmaps.xml", ACTIONMAPS.as_bytes()),
            ("Steuerung/Kanaele/PTU/actionmaps.xml", ACTIONMAPS_NEW.as_bytes()),
        ],
    );
    assert!(!live_user.join("Client").exists());
    let result = restore(&paths, &archive, true);
    assert!(
        matches!(&result, Err(BindingsError::Failed(reason))
            if reason.contains("different game files") && reason.contains("actionmaps.xml")),
        "{result:?}"
    );
    assert!(preview(&paths, &archive).is_empty());
    assert!(!live_user.join("Client").exists());
    assert!(!Path::new(&independent).exists());

    mixed_archive(
        &archive,
        &[
            ("Steuerung/Kanaele/LIVE/actionmaps.xml", ACTIONMAPS.as_bytes()),
            ("Steuerung/Kanaele/PTU/actionmaps.xml", ACTIONMAPS.as_bytes()),
        ],
    );
    assert_eq!(restore(&paths, &archive, true).unwrap().count, 1);
    assert_eq!(read(&active(&live)), ACTIONMAPS);
    assert_eq!(read(&active(&ptu)), ACTIONMAPS);
    assert!(game_files::backups(&active(&live)).is_empty());

    std::fs::remove_dir(&ptu_user).unwrap();
    assert_eq!(restore(&paths, &archive, true).unwrap().count, 2);
    assert_eq!(read(&active(&live)), ACTIONMAPS);
    assert_eq!(read(&active(&ptu)), ACTIONMAPS);
}

#[cfg(windows)]
#[test]
fn a_profile_alias_cannot_restore_an_active_binding_without_active_confirmation() {
    let w = world("profile-active-alias", 7200);
    let active = active(&w.live);
    put(&active, ACTIONMAPS.as_bytes());
    let controls = Path::new(&w.live).join("USER/Client/0/controls");
    std::fs::create_dir(&controls).unwrap();
    crate::testdir::link_folder(&controls.join("mappings"), Path::new(&active).parent().unwrap());
    let archive = format!("{}/profile-active.zip", w.home);
    mixed_archive(
        &archive,
        &[
            ("Steuerung/Kanaele/LIVE/mappings/actionmaps.xml", ACTIONMAPS_NEW.as_bytes()),
            ("Steuerung/Kanaele/LIVE/actionmaps.xml", ACTIONMAPS_NEW.as_bytes()),
        ],
    );

    assert!(matches!(restore(&w.paths, &archive, false), Err(BindingsError::Failed(_))));
    assert_eq!(read(&active), ACTIONMAPS);
    assert!(game_files::backups(&active).is_empty());
}

#[cfg(windows)]
#[test]
fn updater_backs_up_and_restores_exact_game_folders() {
    for (from_launcher, name) in [(false, "PU-special"), (true, "LIVE"), (true, "PU-special")] {
        let home = crate::testdir::fresh(&format!("backupgame-directory-{from_launcher}-{name}"));
        let root = home.to_str().unwrap();
        let data = home.join("data");
        let dir = home.join("New").join(name);
        let ptu = dir.with_file_name("PTU");
        let stale = home.join("Old").join("LIVE");
        for folder in [&data, &dir, &ptu, &stale] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let paths = Paths::new(
            Host::new(
                Flavor::Windows,
                &[
                    ("HOME", root),
                    ("USERPROFILE", root),
                    ("APPDATA", root),
                    ("VERSEKIT_HOME", data.to_str().unwrap()),
                    (game_start::ENV_NO_PROCESS, "1"),
                ],
                root,
            )
            .with_drives(&[]),
        );
        let setup = if from_launcher { &stale } else { &dir };
        assert!(paths.set_setting("spiel_ordner", crate::jsonio::Value::str(setup.to_str().unwrap())));
        put(&dir.join("Data.p4k").to_string_lossy(), b"fake installation");
        let log = dir.join("Game.log");
        put(&log.to_string_lossy(), b"fake game log");
        std::fs::OpenOptions::new()
            .write(true)
            .open(&log)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(7200))
            .unwrap();
        if from_launcher {
            let launcher_log = home.join("rsilauncher").join("logs").join(crate::launcher_log::OLD_LOG_FILE);
            put(
                &launcher_log.to_string_lossy(),
                format!("[Launcher::launch] Launching Star Citizen LIVE from ({})", dir.display()).as_bytes(),
            );
        }
        assert_eq!(paths.game_folder().as_deref(), dir.to_str());
        let active = active(dir.to_str().unwrap());
        let profile = profile(dir.to_str().unwrap(), "profile_a.xml");
        let template = template(dir.to_str().unwrap(), "Pilotin.chf");
        let cfg = dir.join("user.cfg");
        let ptu_cfg = ptu.join("user.cfg");
        for (path, bytes) in [
            (active.as_str(), ACTIONMAPS.as_bytes()),
            (profile.as_str(), PROFILE.as_bytes()),
            (template.as_str(), TEMPLATE),
            (cfg.to_str().unwrap(), b"sys_maxfps = 90"),
            (ptu_cfg.to_str().unwrap(), b"sys_maxfps = 120"),
        ] {
            put(path, bytes);
        }
        let snapshot = backup::write_before_hobokit_update(&paths, "5.13.2 r1", &"1".repeat(40)).unwrap();
        snapshot.verify().unwrap();
        let archive = snapshot.path().to_str().unwrap().to_string();
        snapshot.keep();
        let names = names_in(&archive);
        for name in [
            "Steuerung/actionmaps.xml",
            "Steuerung/mappings/profile_a.xml",
            "Steuerung/Kanaele/LIVE/actionmaps.xml",
            "Steuerung/Kanaele/LIVE/mappings/profile_a.xml",
            "Steuerung/Kanaele/LIVE/CustomCharacters/Pilotin.chf",
            "Steuerung/Kanaele/LIVE/user.cfg",
            "Steuerung/Kanaele/PTU/user.cfg",
        ] {
            assert!(names.iter().any(|entry| entry == name), "{name} missing in {names:?}");
        }
        for path in [active.as_str(), profile.as_str(), template.as_str(), cfg.to_str().unwrap()] {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_file(&ptu_cfg).unwrap();
        if from_launcher {
            // A second LIVE with player data cannot safely share one archive label or destination.
            put(&stale.join("user.cfg").to_string_lossy(), b"sys_maxfps = 60");
            let attempt = backup::write_before_hobokit_update(&paths, "5.13.2 r1", &"2".repeat(40));
            assert!(matches!(attempt, Err(backup::WriteError::Failed(reason)) if reason.contains("channel LIVE")));
            assert!(
                matches!(restore(&paths, &archive, true), Err(BindingsError::Failed(reason)) if reason.contains("channel LIVE"))
            );
            assert!(!Path::new(&profile).exists());
            std::fs::remove_file(stale.join("user.cfg")).unwrap();
        }
        let restored = restore(&paths, &archive, true).unwrap();
        assert_eq!(restored.count, 5, "{restored:?}");
        assert_eq!(restored.skipped, 0);
        assert_eq!(read(&active), ACTIONMAPS);
        assert_eq!(read(&profile), PROFILE);
        assert_eq!(std::fs::read(&template).unwrap(), TEMPLATE);
        assert!(read(cfg.to_str().unwrap()).contains("sys_maxfps = 90"));
        assert!(read(ptu_cfg.to_str().unwrap()).contains("sys_maxfps = 120"));
        assert_eq!(std::fs::read_dir(&stale).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&home);
    }
}

/// Every installed channel brings its `user.cfg`, its character templates and its controls along under its own name;
/// the channel that is set up stands the old way too, so that older versions still find its controls.
#[test]
fn a_backup_holds_the_files_of_the_game_of_every_channel_and_the_old_way_of_the_set_up_one() {
    let w = world("alle", 7200);
    fill(&w);
    let names = names_in(&backup_of(&w));
    for channel in ["LIVE", "PTU"] {
        for rest in
            ["actionmaps.xml", "attributes.xml", "mappings/profile_a.xml", "user.cfg", "CustomCharacters/Pilotin.chf"]
        {
            let name = format!("{CHANNELS_PREFIX}{channel}/{rest}");
            assert!(names.contains(&name), "{name} missing in {names:?}");
        }
    }
    for old in ["Steuerung/actionmaps.xml", "Steuerung/attributes.xml", "Steuerung/mappings/profile_a.xml"] {
        assert!(names.contains(&old.to_string()), "{old} missing in {names:?}");
    }
    // What lies there is told by channel.
    let contents = in_archive(&backup_of(&w));
    assert_eq!(contents.iter().map(|c| c.channel.as_str()).collect::<Vec<_>>(), ["LIVE", "PTU"]);
    assert!(contents.iter().all(|c| c.active && c.game_settings && c.user_cfg));
    assert!(contents.iter().all(|c| c.profiles == ["profile_a"] && c.templates == ["Pilotin"]));
    let all = restore_contents(&backup_of(&w));
    assert!(!all.legacy.has_active() && !all.legacy.has_additive(), "the legacy copies are shown only once");
}

#[test]
fn an_old_mixed_backup_restores_legacy_controls_and_named_ptu_settings() {
    let w = world_with_game("mixed-old", 7200, "PU-special");
    fill(&w);
    let archive = format!("{}/mixed.zip", w.home);
    mixed_archive(
        &archive,
        &[
            ("Steuerung/actionmaps.xml", ACTIONMAPS.as_bytes()),
            ("Steuerung/mappings/profile_a.xml", PROFILE.as_bytes()),
            ("Steuerung/Kanaele/PTU/user.cfg", b"sys_maxfps = 90"),
        ],
    );

    put(&active(&w.live), ACTIONMAPS_NEW.as_bytes());
    let mapping = profile(&w.live, "profile_a.xml");
    std::fs::remove_file(&mapping).unwrap();
    put(&format!("{}/user.cfg", w.ptu), b"sys_maxfps = 25");
    let look = preview(&w.paths, &archive);
    let legacy = look.iter().find(|c| c.legacy).unwrap();
    assert_eq!(legacy.channel, "PU-special");
    assert!(legacy.additive.iter().any(|item| item.change == Change::New));
    assert_eq!(look.iter().filter(|c| !c.legacy).count(), 1);

    let result = restore(&w.paths, &archive, false).unwrap();
    assert_eq!(result.count, 1, "{result:?}");
    assert_eq!(read(&mapping), PROFILE);
    assert_eq!(read(&active(&w.live)), ACTIONMAPS_NEW);
    assert_eq!(read(&format!("{}/user.cfg", w.ptu)), "sys_maxfps = 25");

    let result = restore(&w.paths, &archive, true).unwrap();
    assert_eq!(result.skipped, 0, "{result:?}");
    assert_eq!(read(&active(&w.live)), ACTIONMAPS);
    assert!(read(&format!("{}/user.cfg", w.ptu)).contains("sys_maxfps = 90"));
    assert_eq!(read(&game_files::backups(&active(&w.live))[0]), ACTIONMAPS_NEW);
}

#[test]
fn an_old_mixed_backup_omits_a_complete_legacy_copy() {
    let w = world("old-copy", 7200);
    let archive = format!("{}/old-copy.zip", w.home);
    mixed_archive(
        &archive,
        &[
            ("Steuerung/actionmaps.xml", ACTIONMAPS.as_bytes()),
            ("Steuerung/Kanaele/PTU/actionmaps.xml", ACTIONMAPS.as_bytes()),
        ],
    );
    assert!(!restore_contents(&archive).legacy.has_active());
    assert_eq!(preview(&w.paths, &archive).len(), 1);
    assert_eq!(restore(&w.paths, &archive, true).unwrap().count, 1);
    assert!(!Path::new(&active(&w.live)).exists());
    assert_eq!(read(&active(&w.ptu)), ACTIONMAPS);
}

#[test]
fn mixed_backup_with_different_controls_for_one_target_is_refused_before_any_file_is_restored() {
    let w = world("mixed-conflict", 7200);
    fill(&w);
    let archive = format!("{}/conflict.zip", w.home);
    let mut bindings = backup::bindings(&w.paths, None);
    let other = format!("{}/different.xml", w.home);
    put(&other, ACTIONMAPS_NEW.as_bytes());
    bindings.push(Binding { full: other, name: format!("{CHANNELS_PREFIX}LIVE/actionmaps.xml") });
    bindings.extend(channel_bindings(&w.paths, "PTU", &w.ptu).into_iter().filter(|b| b.name.ends_with("/user.cfg")));
    backup::write(&w.paths, &archive, "5.4.0", &bindings).unwrap();

    let mapping = profile(&w.live, "profile_a.xml");
    std::fs::remove_file(&mapping).unwrap();
    put(&format!("{}/user.cfg", w.ptu), b"sys_maxfps = 25");
    assert!(matches!(restore(&w.paths, &archive, true), Err(BindingsError::Failed(reason))
        if reason.contains("different game files") && reason.contains("actionmaps.xml")));
    assert!(!Path::new(&mapping).exists());
    assert_eq!(read(&active(&w.live)), ACTIONMAPS);
    assert_eq!(read(&format!("{}/user.cfg", w.ptu)), "sys_maxfps = 25");
}

/// The way of older versions: the restore of the data writes nothing of `Steuerung/` into the data folder, and the
/// controls they read are the ones of the set-up channel only.
#[test]
fn an_older_version_reads_only_the_old_way_and_never_writes_the_channels_into_the_data_folder() {
    let w = world("aelter", 7200);
    fill(&w);
    let archive = backup_of(&w);
    let (active_in, profiles) = backup::bindings_in_archive(&archive);
    assert!(active_in);
    assert_eq!(profiles, ["profile_a"], "the channels are not counted twice");
    backup::restore(&w.paths, &archive, &[]).expect("restored");
    assert!(!Path::new(&format!("{}/Steuerung", w.data)).exists(), "nothing of the game lands in the data folder");
    assert!(!Path::new(&format!("{}/Kanaele", w.data)).exists());
}

/// First yes: profiles and templates come back, the active state stays. Second yes: the active binding, the game
/// settings and the `user.cfg` too, with a copy of the old ones and the language line of the target kept.
#[test]
fn what_only_adds_comes_back_alone_and_the_active_state_only_when_asked_with_copies_and_the_own_language() {
    let w = world("zurueck", 7200);
    fill(&w);
    let archive = backup_of(&w);
    // Afterwards the player lost the profile and the template of PTU and changed the active state of LIVE.
    std::fs::remove_file(profile(&w.ptu, "profile_a.xml")).expect("gone");
    std::fs::remove_file(template(&w.ptu, "Pilotin.chf")).expect("gone");
    put(&active(&w.live), ACTIONMAPS_NEW.as_bytes());
    put(&format!("{}/user.cfg", w.live), b"g_language = english\nsys_maxfps = 30\n");

    let done = restore(&w.paths, &archive, false).expect("restored");
    assert_eq!(read(&profile(&w.ptu, "profile_a.xml")), PROFILE);
    assert_eq!(std::fs::read(template(&w.ptu, "Pilotin.chf")).expect("template"), TEMPLATE);
    assert_eq!(read(&active(&w.live)), ACTIONMAPS_NEW, "the active binding stays without the second yes");
    assert!(read(&format!("{}/user.cfg", w.live)).contains("sys_maxfps = 30"));
    assert!(done.missing.is_empty() && done.count > 0, "{done:?}");

    restore(&w.paths, &archive, true).expect("restored");
    assert_eq!(read(&active(&w.live)), ACTIONMAPS);
    let copies = game_files::backups(&active(&w.live));
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(read(&copies[0]), ACTIONMAPS_NEW, "the replaced binding has a copy");
    let cfg = read(&format!("{}/user.cfg", w.live));
    assert!(cfg.contains("sys_maxfps = 90"), "{cfg}");
    assert!(cfg.contains("g_language = english") && !cfg.contains("german"), "the language line stays: {cfg}");
}

/// A channel of the backup that is not installed here is named and nothing of it is written anywhere else.
#[test]
fn a_channel_that_is_not_installed_here_is_named_and_written_nowhere() {
    let w = world("fehlt", 7200);
    fill(&w);
    let archive = backup_of(&w);
    std::fs::remove_dir_all(&w.ptu).expect("PTU gone");
    std::fs::remove_file(profile(&w.live, "profile_a.xml")).expect("gone");
    let done = restore(&w.paths, &archive, true).expect("restored");
    assert_eq!(done.missing, ["PTU"]);
    assert!(!Path::new(&w.ptu).exists(), "no folder of the missing channel is made");
    assert_eq!(read(&profile(&w.live, "profile_a.xml")), PROFILE, "the installed one comes back");
    let preview = preview(&w.paths, &archive);
    let ptu = preview.iter().find(|c| c.channel == "PTU").expect("PTU in the look");
    assert!(!ptu.installed);
    assert!(ptu.additive.iter().chain(&ptu.active).all(|item| item.change == Change::NoPlace), "{ptu:?}");
}

/// While the game runs nothing of the game is written, not even what only adds.
#[test]
fn nothing_of_the_game_is_written_while_it_runs() {
    let w = world("laeuft", 7200);
    fill(&w);
    let archive = backup_of(&w);
    std::fs::remove_file(profile(&w.ptu, "profile_a.xml")).expect("gone");
    // The log is written right now: the game runs.
    std::fs::write(format!("{}/Game.log", w.live), "y").expect("log written now");
    assert!(matches!(restore(&w.paths, &archive, true), Err(BindingsError::GameNotQuiet(_))));
    assert!(!Path::new(&profile(&w.ptu, "profile_a.xml")).exists());
}

/// A name from the archive must not lead out of its folder, and what is no binding or no valid `user.cfg` is left out.
#[test]
fn names_that_lead_out_and_files_that_are_not_fit_are_left_out() {
    let w = world("fremd", 7200);
    fill(&w);
    let archive = format!("{}/fremd.zip", w.home);
    let mut builder = zip::Builder::new((2026, 11, 19, 12, 0, 0));
    builder.add(backup::INFO_FILE, format!("{}\r\n", backup::MARKER).as_bytes()).expect("info");
    builder.add("bestand.json", b"{}").expect("data");
    for (name, content) in [
        ("Steuerung/Kanaele/LIVE/CustomCharacters/../../../evil.chf", TEMPLATE),
        ("Steuerung/Kanaele/LIVE/CustomCharacters/start.exe", TEMPLATE),
        ("Steuerung/Kanaele/LIVE/mappings/kein.xml", b"<NotActionMaps/>".as_slice()),
        ("Steuerung/Kanaele/LIVE/user.cfg", b"this is no line of a cfg\n".as_slice()),
        ("Steuerung/Kanaele/LIVE/mappings/gut.xml", PROFILE.as_bytes()),
    ] {
        builder.add(name, content).expect("member");
    }
    put(&archive, &builder.finish().expect("zip"));
    let before_cfg = read(&format!("{}/user.cfg", w.live));
    let done = restore(&w.paths, &archive, true).expect("restored");
    assert_eq!(done.count, 1, "only the good profile: {done:?}");
    assert_eq!(done.skipped, 4, "{done:?}");
    assert_eq!(read(&profile(&w.live, "gut.xml")), PROFILE);
    assert!(!Path::new(&format!("{}/evil.chf", w.home)).exists());
    assert!(!Path::new(&format!("{}/StarCitizen/evil.chf", w.home)).exists());
    assert!(!Path::new(&format!("{}/evil.chf", w.live)).exists());
    assert!(!Path::new(&format!("{}/user/evil.chf", w.live)).exists());
    assert_eq!(read(&format!("{}/user.cfg", w.live)), before_cfg, "an invalid user.cfg is not written");
}

/// A backup with the controls the old way only (5.0 to 5.4) goes the old way: nothing by channel, the active binding
/// of the set-up channel only on the second yes.
#[test]
fn a_backup_of_the_old_way_is_put_back_the_old_way() {
    let w = world("alt", 7200);
    fill(&w);
    let archive = format!("{}/alt.zip", w.home);
    backup::write(&w.paths, &archive, "5.3.0", &backup::bindings(&w.paths, None)).expect("written");
    assert!(in_archive(&archive).is_empty());
    put(&active(&w.live), ACTIONMAPS_NEW.as_bytes());
    std::fs::remove_file(profile(&w.live, "profile_a.xml")).expect("gone");
    restore(&w.paths, &archive, false).expect("restored");
    assert_eq!(read(&profile(&w.live, "profile_a.xml")), PROFILE);
    assert_eq!(read(&active(&w.live)), ACTIONMAPS_NEW);
    let look = preview(&w.paths, &archive);
    assert_eq!(look.len(), 1, "{look:?}");
    assert_eq!(look[0].channel, "LIVE");
    restore(&w.paths, &archive, true).expect("restored");
    assert_eq!(read(&active(&w.live)), ACTIONMAPS);
}

#[cfg(windows)]
#[test]
fn legacy_controls_with_distinct_names_cannot_overwrite_one_physical_profile_twice() {
    let w = world("legacy-case-alias", 7200);
    put(&active(&w.live), ACTIONMAPS.as_bytes());
    let archive = format!("{}/old.zip", w.home);
    let independent = profile(&w.live, "other.xml");
    let shared = profile(&w.live, "profile_a.xml");
    mixed_archive(
        &archive,
        &[
            ("Steuerung/mappings/other.xml", PROFILE.as_bytes()),
            ("Steuerung/mappings/profile_a.xml", PROFILE.as_bytes()),
            ("Steuerung/mappings/PROFILE_A.xml", ACTIONMAPS_NEW.as_bytes()),
        ],
    );
    let result = backup::restore_bindings(&w.paths, &archive, false, None);
    assert!(
        matches!(&result, Err(BindingsError::Failed(reason)) if reason.contains("different game files")),
        "{result:?}"
    );
    assert!(matches!(restore(&w.paths, &archive, false), Err(BindingsError::Failed(_))));
    assert!(preview(&w.paths, &archive).is_empty());
    assert!(!Path::new(&independent).exists());
    assert!(!Path::new(&shared).exists());

    mixed_archive(
        &archive,
        &[
            ("Steuerung/mappings/profile_a.xml", PROFILE.as_bytes()),
            ("Steuerung/mappings/PROFILE_A.xml", PROFILE.as_bytes()),
        ],
    );
    assert_eq!(restore(&w.paths, &archive, false).unwrap().count, 1);
    assert_eq!(read(&shared), PROFILE);
    assert!(game_files::backups(&shared).is_empty());
}

#[cfg(windows)]
fn windows_profile_restore(w: &World, named_channel: bool, profiles: &[(&str, &str)]) -> Result<usize, BindingsError> {
    let prefix = if named_channel { "Steuerung/Kanaele/LIVE/mappings/" } else { "Steuerung/mappings/" };
    let members: Vec<_> = profiles.iter().map(|(name, data)| (format!("{prefix}{name}"), data.as_bytes())).collect();
    let members: Vec<_> = members.iter().map(|(name, data)| (name.as_str(), *data)).collect();
    let archive = format!("{}/windows.zip", w.home);
    mixed_archive(&archive, &members);
    if named_channel {
        let paths = settings_paths(w);
        let live = w.live.replace('/', "\\");
        assert!(paths.set_setting("spiel_ordner", crate::jsonio::Value::str(&live)));
        assert_eq!(paths.game_folder().as_deref(), Some(live.as_str()));
        restore(&paths, &archive, false).map(|result| result.count)
    } else {
        backup::restore_bindings(&w.paths, &archive, false, None).map(|result| result.count)
    }
}

#[cfg(windows)]
#[test]
fn windows_unicode_aliases_are_refused_before_any_profile_is_written() {
    for named_channel in [false, true] {
        let w = world("unicode-alias", 7200);
        put(&active(&w.live), ACTIONMAPS.as_bytes());
        let upper = "aΣ_z.xml";
        let lower = "aσ_z.xml";
        let upper_path = profile(&w.live, upper);
        let lower_path = profile(&w.live, lower);
        // Establish what this filesystem actually does, then start with both destinations absent.
        put(&upper_path, PROFILE.as_bytes());
        assert_eq!(read(&lower_path), PROFILE);
        fs::remove_file(&upper_path).unwrap();
        let profiles = [("independent.xml", PROFILE), (upper, PROFILE), (lower, ACTIONMAPS_NEW)];
        let result = windows_profile_restore(&w, named_channel, &profiles);
        assert!(
            matches!(&result, Err(BindingsError::Failed(reason))
            if reason.contains("cannot distinguish restore destinations")),
            "{result:?}"
        );
        assert!(!Path::new(&profile(&w.live, "independent.xml")).exists());
        assert!(!Path::new(&upper_path).exists());
        assert!(!Path::new(&lower_path).exists());

        // When the entry exists, Windows can identify it by its actual spelling. Disagreement still stops restore.
        put(&upper_path, ACTIONMAPS.as_bytes());
        let result = windows_profile_restore(&w, named_channel, &profiles);
        assert!(
            matches!(&result, Err(BindingsError::Failed(reason))
            if reason.contains("different game files")),
            "{result:?}"
        );
        assert_eq!(read(&upper_path), ACTIONMAPS);
        assert!(!Path::new(&profile(&w.live, "independent.xml")).exists());
        assert_eq!(windows_profile_restore(&w, named_channel, &[(upper, PROFILE), (lower, PROFILE)]).unwrap(), 1);
        assert_eq!(read(&lower_path), PROFILE);
    }
}

#[cfg(windows)]
#[test]
fn windows_distinct_unicode_names_restore_to_two_profiles() {
    for named_channel in [false, true] {
        let w = world("unicode-distinct", 7200);
        put(&active(&w.live), ACTIONMAPS.as_bytes());
        let kelvin = "profile_K.xml";
        let latin = "profile_k.xml";
        let kelvin_path = profile(&w.live, kelvin);
        let latin_path = profile(&w.live, latin);
        put(&kelvin_path, ACTIONMAPS.as_bytes());
        assert!(!Path::new(&latin_path).exists());
        fs::remove_file(&kelvin_path).unwrap();
        assert_eq!(windows_profile_restore(&w, named_channel, &[(kelvin, PROFILE), (latin, PROFILE)]).unwrap(), 2);
        assert_eq!(read(&kelvin_path), PROFILE);
        assert_eq!(read(&latin_path), PROFILE);
        assert_ne!(paths::file_identity(&kelvin_path), paths::file_identity(&latin_path));
    }
}

#[cfg(windows)]
#[test]
fn windows_restore_writes_both_hard_link_directory_entries() {
    for named_channel in [false, true] {
        let w = world("hard-links", 7200);
        put(&active(&w.live), ACTIONMAPS.as_bytes());
        let a = profile(&w.live, "left.xml");
        let b = profile(&w.live, "right.xml");
        put(&a, ACTIONMAPS_NEW.as_bytes());
        fs::hard_link(&a, &b).unwrap();
        assert_eq!(paths::file_identity(&a), paths::file_identity(&b));

        assert_eq!(
            windows_profile_restore(&w, named_channel, &[("left.xml", PROFILE), ("right.xml", PROFILE)]).unwrap(),
            2
        );
        assert_eq!(read(&a), PROFILE);
        assert_eq!(read(&b), PROFILE);
        assert_ne!(paths::file_identity(&a), paths::file_identity(&b));
        for path in [&a, &b] {
            let copies = game_files::backups(path);
            assert_eq!(copies.len(), 1);
            assert_eq!(read(&copies[0]), ACTIONMAPS_NEW);
        }
    }
}

#[cfg(windows)]
#[test]
fn a_missing_restore_destination_cannot_replace_an_entry_created_after_planning() {
    let w = world("restore-appeared", 7200);
    let planned = profile(&w.live, "aΣ_z.xml");
    let alias = profile(&w.live, "aσ_z.xml");
    let destination = destination(&planned).unwrap();
    assert!(destination.missing);
    put(&alias, ACTIONMAPS.as_bytes());
    let result = game_files::write_restore(&w.paths, &planned, PROFILE.as_bytes(), destination.missing);
    assert!(
        matches!(&result, Err(WriteError::Failed(error)) if error.kind() == io::ErrorKind::AlreadyExists),
        "{result:?}"
    );
    assert_eq!(read(&alias), ACTIONMAPS);
    assert!(game_files::backups(&alias).is_empty());
}

/// The look before a restore says, file by file, what would be new, replaced or stay the same, for the data and for
/// the game, and it changes nothing.
#[test]
fn the_look_before_a_restore_tells_new_replaced_and_same_and_writes_nothing() {
    let w = world("vorschau", 7200);
    fill(&w);
    let archive = backup_of(&w);
    // Changed afterwards: one data file, the active binding of LIVE; gone: the template of PTU; a new data file.
    std::fs::write(format!("{}/bestand.json", w.data), "{\"a\": 2}").expect("changed");
    std::fs::write(format!("{}/nur-hier.json", w.data), "{}").expect("new here");
    put(&active(&w.live), ACTIONMAPS_NEW.as_bytes());
    std::fs::remove_file(template(&w.ptu, "Pilotin.chf")).expect("gone");

    let data = backup::preview_data(&w.paths, &archive).expect("a backup");
    let bestand = data.iter().find(|item| item.name == "bestand.json").expect("in the look");
    assert_eq!(bestand.change, Change::Replaced);
    assert!(!data.iter().any(|item| item.name == "nur-hier.json"), "a file not in the backup is not touched");
    assert!(!data.iter().any(|item| item.name.starts_with("Steuerung")), "{data:?}");

    let game = preview(&w.paths, &archive);
    let live = game.iter().find(|c| c.channel == "LIVE").expect("LIVE");
    let ptu = game.iter().find(|c| c.channel == "PTU").expect("PTU");
    let change = |items: &[PreviewItem], name: &str| items.iter().find(|i| i.name == name).map(|i| i.change);
    assert_eq!(change(&live.active, "actionmaps.xml"), Some(Change::Replaced));
    assert_eq!(change(&live.active, "user.cfg"), Some(Change::Same));
    assert_eq!(change(&live.additive, "mappings/profile_a.xml"), Some(Change::Same));
    assert_eq!(change(&ptu.additive, "CustomCharacters/Pilotin.chf"), Some(Change::New));
    // Nothing was written by the look.
    assert_eq!(read(&active(&w.live)), ACTIONMAPS_NEW);
    assert!(!Path::new(&template(&w.ptu, "Pilotin.chf")).exists());
    assert_eq!(read(&format!("{}/bestand.json", w.data)), "{\"a\": 2}");
    assert!(backup::preview_data(&w.paths, &format!("{}/bestand.json", w.data)).is_none(), "no backup, no look");
}

/// The backups before an update, before a start of the test build and before a change of version hold the controls
/// of every channel, as the backups of the schedule and of the button do.
#[test]
fn the_backups_before_an_update_a_test_start_and_a_change_of_version_hold_the_controls_too() {
    let w = world("vor-allem", 7200);
    fill(&w);
    type Writer = fn(&Paths, &str) -> Result<String, backup::WriteError>;
    let writers: [(&str, Writer); 3] = [
        ("before an update", backup::write_before_update),
        ("before the test build", backup::write_before_test_start),
        ("before a change of version", backup::write_before_version_change),
    ];
    for (what, write) in writers {
        let target = write(&w.paths, "5.12.0").unwrap_or_else(|e| panic!("{what}: {e:?}"));
        let names = names_in(&target);
        for needed in ["Steuerung/actionmaps.xml", "Steuerung/mappings/profile_a.xml"] {
            assert!(names.iter().any(|n| n == needed), "{what}: {needed} is missing in {names:?}");
        }
        assert!(names.iter().any(|n| n.ends_with("PTU/actionmaps.xml")), "{what}: the PTU controls: {names:?}");
        assert!(names.iter().any(|n| n == "bestand.json"), "{what}: the own data: {names:?}");
    }
}
