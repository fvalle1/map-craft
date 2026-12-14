#![forbid(unsafe_code)]
#[path = "../../../../crates/osm/tests/it/fixture.rs"]
mod fixture;
#[path = "../../../../crates/legacy/tests/it/synth.rs"]
mod legacy_fixture;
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
