#![forbid(unsafe_code)]
#[path = "../../../../crates/osm/tests/it/fixture.rs"]
mod fixture;
#[path = "../../../../crates/legacy/tests/it/synth.rs"]
mod legacy_fixture;
#[path = "../../../../crates/gmap/tests/it/fixture.rs"]
pub mod map_fixture;
use std::{fs, process::Command};

#[test]
fn legacy_preview_uses_no_scratch_files_and_counts_existing_imports() {
    let dir = std::env::temp_dir().join(format!("mapcraft-cli-preview-{}", std::process::id()));
    let src = dir.join("source");
    legacy_fixture::library().write(&src);
    let file = dir.join("library #1%20.mapcraft");
    let preview = || {
        // Scratch directories cannot be created below this regular file.
        let no_temp = src.join("Database/4.8/AllData.gdb");
        let output = Command::new(env!("CARGO_BIN_EXE_mapcraft-cli"))
            .env("TMPDIR", &no_temp)
            .env("TMP", &no_temp)
            .env("TEMP", &no_temp)
            .args(["import-legacy", "--dry-run", "--json", "--path"])
            .arg(&src)
            .arg("--library")
            .arg(&file)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let first = preview();
    assert_eq!(first["new"]["tracks"], 1);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

    {
        let lib = library::Library::open(&file).unwrap();
        let data = legacy::read_library(&src).unwrap();
        let plan = legacy::prepare(&data, &lib, 0).unwrap();
        lib.transaction(|l| plan.apply(l, 0)).unwrap();
        // The committed import is still in the live write-ahead log.
        assert_eq!(preview()["already_imported"], first["new"]);
    }
    let before = fs::read(&file).unwrap();
    {
        let preview_lib = library::Library::open_for_preview(&file).unwrap();
        assert!(
            preview_lib
                .new_list("Must not be written", None, None)
                .is_err()
        );
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    }
    assert_eq!(preview()["already_imported"], first["new"]);
    assert_eq!(fs::read(&file).unwrap(), before);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn route_on_map_reports_unknowns_in_json_and_gpx_and_avoids_writes_into_the_map() {
    let dir = tempfile::tempdir().unwrap();
    let map = map_fixture::network(dir.path());
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mapcraft-cli"))
            .env("XDG_CACHE_HOME", &map)
            .env("HOME", &map)
            .env("LOCALAPPDATA", &map)
            .args(["route", "plan", "--map"])
            .arg(&map)
            .args([
                "--profile",
                "hiking",
                "--via",
                "46,6.992",
                "--via",
                "46,7.008",
            ])
            .args(extra)
            .output()
            .unwrap()
    };
    let output = run(&["--json"]);
    assert!(output.status.success(), "{output:?}");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(json["complete"].as_bool().unwrap());
    let source = json["source"].as_str().unwrap();
    assert!(source.contains("Local Trails") && source.contains("one-way and access unknown"));
    let output = run(&[]);
    let route = gpx::parse(&output.stdout).unwrap().routes.remove(0);
    assert!(route.line.desc.unwrap().contains(source));
    assert_eq!(fs::read_dir(map).unwrap().count(), 2);
}

#[test]
fn build_then_plan_offline() {
    let dir = std::env::temp_dir().join(format!("mapcraft-cli-it-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let extract = dir.join("test.osm.pbf");
    let graph = dir.join("regional.graph");
    fs::write(&extract, fixture::snapshot(true)).unwrap();
    let cli = || Command::new(env!("CARGO_BIN_EXE_mapcraft-cli"));
    let build = cli()
        .args(["route", "build-graph"])
        .arg(&extract)
        .arg("-o")
        .arg(&graph)
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    for (profile, model) in [
        ("cycling", "Touring speed"),
        ("mtb", "MTB speed"),
        ("direct", "Tobler"),
    ] {
        let run = |end: &str| {
            let mut cmd = cli();
            cmd.args([
                "route",
                "plan",
                "--profile",
                profile,
                "--via",
                "0,0.002",
                "--via",
                end,
                "--json",
            ]);
            if profile != "direct" {
                cmd.arg("--graph").arg(&graph);
            }
            cmd.output().unwrap()
        };
        let res = run("0,0");
        assert!(res.status.success(), "{res:?}");
        let doc: serde_json::Value = serde_json::from_slice(&res.stdout).unwrap();
        assert_eq!(doc["profile"], profile);
        assert_eq!(doc["model"], model);
        let geometry = doc["legs"][0]["geometry"].as_array().unwrap();
        if profile == "direct" {
            assert_eq!(geometry.len(), 2);
            assert!(run("1,1").status.success());
        } else {
            assert_eq!(geometry.len(), 3);
            assert!(doc["unpaved_m"].as_f64().unwrap() > 300.);
            let failure = run("1,1");
            assert!(!failure.status.success());
            assert!(String::from_utf8_lossy(&failure.stderr).contains("No cycling route"));
        }
    }
    let plan = |end: &str, json: bool| {
        let mut cmd = cli();
        cmd.args(["route", "plan", "--graph"]).arg(&graph).args([
            "--profile",
            "hiking",
            "--via",
            "0,0",
            "--via",
            end,
        ]);
        if json {
            cmd.arg("--json");
        }
        cmd.output().unwrap()
    };
    let gpx = plan("0,0.002", false);
    assert!(gpx.status.success());
    let xml = String::from_utf8(gpx.stdout).unwrap();
    assert!(xml.contains("<rtept") && xml.contains("Elevation unavailable"));
    let route = gpx::parse(xml.as_bytes()).unwrap().routes.remove(0);
    assert_eq!(route.points.len(), 2);
    assert!(route.points.iter().all(|p| p.role == gpx::Role::Via));
    assert!(route.points[0].path.len() > route.points.len());
    assert_eq!(
        route.points[0].path.first(),
        Some(&route.points[0].point.at)
    );
    assert_eq!(route.points[0].path.last(), Some(&route.points[1].point.at));
    assert!(route.points[1].path.is_empty());
    let json = plan("0,0.002", true);
    assert!(json.status.success());
    let doc = String::from_utf8(json.stdout).unwrap();
    assert!(doc.contains(r#""status":"routed""#) && doc.contains(r#""elevation_available":false"#));
    let failure = plan("1,1", true);
    assert!(!failure.status.success());
    assert!(
        String::from_utf8(failure.stdout)
            .unwrap()
            .contains("no path near this point")
    );
    let incomplete = plan("1,1", false);
    assert!(!incomplete.status.success() && incomplete.stdout.is_empty());
    assert!(!plan("0,0", true).status.success());
    assert!(!plan("NaN,0", true).status.success());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn help_lists_every_subcommand() {
    let out = Command::new(env!("CARGO_BIN_EXE_mapcraft-cli"))
        .arg("--help")
        .output()
        .expect("runs");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    for sub in [
        "route build-graph",
        "route plan",
        "command list",
        "command run",
        "import-legacy",
    ] {
        assert!(
            text.contains(&format!("mapcraft-cli {sub}")),
            "help lacks {sub}:\n{text}"
        );
    }
    // A wrong invocation shows the same full usage.
    let bad = Command::new(env!("CARGO_BIN_EXE_mapcraft-cli"))
        .arg("nope")
        .output()
        .expect("runs");
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("import-legacy"));
}

#[test]
fn command_runner_exchanges_gpx_between_libraries() {
    let dir = std::env::temp_dir().join(format!("mapcraft-cli-gpx-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("input.gpx");
    let output = dir.join("export.gpx");
    fs::write(&input,r#"<gpx version="1.0" creator="MapCraft"><wpt lat="47" lon="11"><name>Meadow</name></wpt></gpx>"#).unwrap();
    for (db, id, path) in [
        ("a", "library.import", &input),
        ("a", "library.export", &output),
        ("b", "library.import", &output),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_mapcraft-cli"))
            .args(["command", "run", id, "--library"])
            .arg(dir.join(db))
            .arg("--args")
            .arg(serde_json::json!({"path":path}).to_string())
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    }
    let names = |db: &str| {
        library::Library::open(&dir.join(db))
            .unwrap()
            .summaries(library::View::All)
            .unwrap()
            .into_iter()
            .map(|s| s.name)
            .collect::<Vec<_>>()
    };
    assert!(!names("a").is_empty());
    assert_eq!(names("a"), names("b"));
    fs::remove_dir_all(dir).unwrap();
}

fn isolated_cli(root: &std::path::Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mapcraft-cli"));
    cmd.env("HOME", root)
        .env("USERPROFILE", root)
        .env("LOCALAPPDATA", root.join("Local"))
        .env("XDG_DATA_HOME", root.join("Data"));
    cmd
}

fn data_folder(root: &std::path::Path) -> std::path::PathBuf {
    if cfg!(target_os = "macos") {
        root.join("Library/Application Support")
    } else if cfg!(windows) {
        root.join("Local")
    } else {
        root.join("Data")
    }
    .join("MapCraft")
}

#[test]
fn commands_share_a_default_library_unless_overridden() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("mapcraft-cli-home-{}", std::process::id()));
    fs::create_dir(&root)?;
    let data = data_folder(&root);
    let default = data.join("library.mapcraft");
    let explicit = root.join("another.mapcraft");
    for args in [&["--help"][..], &["command", "list"]] {
        assert!(isolated_cli(&root).args(args).output()?.status.success());
    }
    assert!(!data.exists());

    let create_folder = |name| {
        let mut cmd = isolated_cli(&root);
        cmd.args(["command", "run", "library.new_folder", "--args"])
            .arg(serde_json::json!({"name": name}).to_string());
        cmd
    };
    let other = create_folder("Other")
        .arg("--library")
        .arg(&explicit)
        .output()?;
    assert!(other.status.success(), "{other:?}");
    assert!(explicit.is_file());
    assert!(!data.exists());
    for name in ["First", "Second"] {
        let result = create_folder(name).output()?;
        assert!(result.status.success(), "{result:?}");
    }
    assert!(default.is_file());
    let mut names: Vec<_> = library::Library::open(&default)?
        .folders()?
        .into_iter()
        .map(|folder| folder.name)
        .collect();
    names.sort();
    assert_eq!(names, ["First", "Second"]);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
#[test]
fn relative_data_directory_falls_back_to_home() -> std::io::Result<()> {
    let root = std::env::temp_dir().join(format!("mapcraft-cli-fallback-{}", std::process::id()));
    fs::create_dir(&root)?;
    let result = isolated_cli(&root)
        .current_dir(&root)
        .env("XDG_DATA_HOME", "relative")
        .args([
            "command",
            "run",
            "library.new_folder",
            "--args",
            r#"{"name":"Local"}"#,
        ])
        .output()?;
    assert!(result.status.success(), "{result:?}");
    assert!(!root.join("relative").exists());
    assert!(
        root.join(".local/share/MapCraft/library.mapcraft")
            .is_file()
    );
    fs::remove_dir_all(root)
}

#[test]
fn legacy_import_creates_default_only_after_preview() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("mapcraft-cli-import-{}", std::process::id()));
    fs::create_dir(&root)?;
    let source = root.join("source");
    legacy_fixture::library().write(&source);
    let data = data_folder(&root);
    let import = || {
        let mut cmd = isolated_cli(&root);
        cmd.args(["import-legacy", "--path"]).arg(&source);
        cmd
    };
    let preview = import().arg("--dry-run").output()?;
    assert!(preview.status.success(), "{preview:?}");
    assert!(!data.exists());
    let saved = import().output()?;
    assert!(saved.status.success(), "{saved:?}");
    let file = data.join("library.mapcraft");
    assert!(file.is_file());
    assert!(
        !library::Library::open(&file)?
            .summaries(library::View::All)?
            .is_empty()
    );
    let again = import().args(["--dry-run", "--json"]).output()?;
    assert!(again.status.success(), "{again:?}");
    let report: serde_json::Value = serde_json::from_slice(&again.stdout)?;
    assert_eq!(report["new"]["tracks"], 0);
    assert_eq!(report["already_imported"]["tracks"], 1);
    let before = fs::read(&file)?;
    let refused = import().output()?;
    assert!(!refused.status.success());
    let message = String::from_utf8(refused.stderr)?;
    assert!(
        message.contains("--on-duplicate") && message.contains("unchanged"),
        "{message}"
    );
    assert_eq!(fs::read(&file)?, before);
    let copies = import().args(["--on-duplicate", "copy"]).output()?;
    assert!(copies.status.success(), "{copies:?}");
    assert!(String::from_utf8(copies.stdout)?.contains(" copied, 0 replaced"));
    assert!(
        library::Library::open(&file)?
            .summaries(library::View::All)?
            .iter()
            .any(|s| s.name.ends_with(" (2)"))
    );
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn explicit_device_folder_supports_receive_preview_and_send()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("mapcraft-cli-usb-{}", std::process::id()));
    fs::create_dir(&root)?;
    let folder = root.join("GPX");
    fs::create_dir(&folder)?;
    let original=br#"<gpx version="1.1" creator="MapCraft" xmlns="http://www.topografix.com/GPX/1/1"><wpt lat="40" lon="7"><name>Spring</name></wpt></gpx>"#;
    fs::write(folder.join("walk.gpx"), original)?;
    let run = |id: &str,
               args: serde_json::Value|
     -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        let out = isolated_cli(&root)
            .args(["command", "run", id, "--device-folder"])
            .arg(&root)
            .arg("--args")
            .arg(args.to_string())
            .output()?;
        assert!(out.status.success(), "{out:?}");
        Ok(serde_json::from_slice(&out.stdout)?)
    };
    let received = run("device.receive", serde_json::json!({"file":"walk.gpx"}))?;
    let args = serde_json::json!({"items":received["created"]});
    run("device.preview", args.clone())?;
    assert_eq!(fs::read_dir(&folder)?.count(), 1);
    run("device.send", args)?;
    assert_eq!(fs::read_dir(&folder)?.count(), 2);
    assert_eq!(fs::read(folder.join("walk.gpx"))?, original);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn map_cache_reuses_an_area_retries_once_and_invalidates_changed_files() {
    let dir = tempfile::tempdir().unwrap();
    let map = map_fixture::network(dir.path());
    let root = dir.path().join("cache");
    let cache = if cfg!(target_os = "macos") {
        root.join("Library/Caches")
    } else {
        root.clone()
    }
    .join("MapCraft/map-graphs");
    let plan = |destination: &str| {
        Command::new(env!("CARGO_BIN_EXE_mapcraft-cli"))
            .env("XDG_CACHE_HOME", &root)
            .env("HOME", &root)
            .env("LOCALAPPDATA", &root)
            .args(["route", "plan", "--map"])
            .arg(&map)
            .args([
                "--profile",
                "hiking",
                "--via",
                "46,6.992",
                "--via",
                destination,
                "--json",
            ])
            .output()
            .unwrap()
    };
    let first = plan("46,7.008");
    assert!(first.status.success());
    let entries = || fs::read_dir(&cache).unwrap().count();
    assert_eq!(entries(), 1);
    let path = fs::read_dir(&cache)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let good = fs::read(&path).unwrap();
    fs::write(&path, b"broken cache").unwrap();
    assert_eq!(plan("46,7.008").stdout, first.stdout);
    assert_eq!(fs::read(path).unwrap(), good);
    assert_eq!(entries(), 1);
    let net = map.join("Product1/00000001/00000001.NET");
    let mut bytes = fs::read(&net).unwrap();
    bytes.push(0);
    fs::write(net, bytes).unwrap();
    assert!(plan("46,7.008").status.success());
    assert_eq!(entries(), 2);
    // No coverage at the destination. Both the first and expanded
    // attempts have distinct bounds and reuse the same files on retry.
    for _ in 0..2 {
        assert!(!plan("46.2,7.008").status.success());
        assert_eq!(entries(), 4);
    }
}

#[test]
fn duplicate_imports_require_an_explicit_cli_choice_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("GPX");
    fs::create_dir(&folder).unwrap();
    let gpx = folder.join("day.gpx");
    fs::write(
        &gpx,
        r#"<gpx version="1.1"><wpt lat="47" lon="8"><name>Spring</name></wpt></gpx>"#,
    )
    .unwrap();
    let file = dir.path().join("trips.mapcraft");
    let run = |id: &str, choice: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mapcraft-cli"));
        cmd.args(["command", "run", id, "--library"]).arg(&file);
        let args = if id == "device.receive" {
            cmd.arg("--device-folder").arg(dir.path());
            serde_json::json!({"file":"day.gpx"})
        } else {
            serde_json::json!({"path":gpx})
        };
        cmd.args(choice)
            .arg("--args")
            .arg(args.to_string())
            .output()
            .unwrap()
    };
    assert!(run("library.import", &[]).status.success());
    let before = fs::read(&file).unwrap();
    for id in ["library.import", "device.receive"] {
        let denied = run(id, &[]);
        assert!(!denied.status.success());
        let msg = String::from_utf8_lossy(&denied.stderr);
        assert!(
            msg.contains("Spring") && msg.contains("--on-duplicate") && msg.contains("unchanged"),
            "{msg}"
        );
        assert_eq!(fs::read(&file).unwrap(), before);
        let skip = run(id, &["--on-duplicate", "skip"]);
        assert!(skip.status.success(), "{skip:?}");
        assert!(String::from_utf8_lossy(&skip.stdout).contains("1 skipped"));
    }
    assert!(
        library::Library::open(&file)
            .unwrap()
            .lists()
            .unwrap()
            .is_empty()
    );
    assert!(
        run("device.receive", &["--on-duplicate", "copy"])
            .status
            .success()
    );
    let lib = library::Library::open(&file).unwrap();
    let list = lib.lists().unwrap()[0].id;
    assert_eq!(
        lib.summaries(library::View::List(list)).unwrap()[0].name,
        "Spring (2)"
    );
}

#[path = "../../../../crates/fit/tests/it/fixture.rs"]
mod fit_fixture;

#[test]
fn import_reports_each_fit_file_and_requires_a_duplicate_choice() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let activity = root.join("trip.fit");
    let other = root.join("settings.fit");
    let course = root.join("course.FIT");
    fs::write(&activity, fit_fixture::file(4)).unwrap();
    fs::write(&other, fit_fixture::file(2)).unwrap();
    fs::write(&course, fit_fixture::file(6)).unwrap();
    let out = isolated_cli(root)
        .arg("import")
        .args([&activity, &other, &course])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("trip.fit") && stdout.contains("course.FIT"),
        "{out:?}"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("settings.fit") && stderr.contains("not a track or course"),
        "{out:?}"
    );
    let file = data_folder(root).join("library.mapcraft");
    let before = fs::read(&file).unwrap();
    let again = isolated_cli(root)
        .arg("import")
        .arg(&activity)
        .output()
        .unwrap();
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("--on-duplicate"));
    assert_eq!(before, fs::read(file).unwrap());
    assert!(
        isolated_cli(root)
            .args(["import", "--on-duplicate", "skip"])
            .arg(activity)
            .output()
            .unwrap()
            .status
            .success()
    );
}
