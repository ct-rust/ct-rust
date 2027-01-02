use std::process::Command;

#[test]
fn bare_command_prints_help_and_succeeds() {
    let cli = env!("CARGO_BIN_EXE_ct-cli");
    let bare = Command::new(cli).output().unwrap();
    let help = Command::new(cli).arg("--help").output().unwrap();
    assert_eq!(bare.status.code(), Some(0));
    assert!(bare.stderr.is_empty());
    assert!(!bare.stdout.is_empty());
    assert_eq!(bare.stdout, help.stdout);
    let text = String::from_utf8(bare.stdout).unwrap();
    assert!(text.contains("Usage: ct-cli <COMMAND>"));
    let dir = tempfile::tempdir().unwrap();
    let mut count = 0;
    for line in text
        .lines()
        .filter_map(|line| line.strip_prefix("  ct-cli "))
    {
        let out = Command::new(cli)
            .current_dir(dir.path())
            .args(line.split_whitespace())
            .output()
            .unwrap();
        assert!(out.status.success(), "{line}: {out:?}");
        count += 1;
    }
    assert_eq!(count, 3);
    assert!(dir.path().join("demo.png").is_file());
}

#[test]
fn bare_fake_shows_help_without_creating_or_replacing_files() {
    let dir = tempfile::tempdir().unwrap();
    let phantom = dir.path().join("phantom.nii.gz");
    let fake = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .current_dir(dir.path())
            .arg("fake")
            .args(args)
            .output()
            .unwrap()
    };
    let help = fake(&["--help"]);
    assert!(String::from_utf8_lossy(&help.stdout).contains("Usage: ct-cli fake"));
    for existing in [false, true] {
        if existing {
            std::fs::write(&phantom, b"keep me").unwrap();
        }
        let bare = fake(&[]);
        assert_eq!(bare.status.code(), Some(0));
        assert!(bare.stderr.is_empty());
        assert_eq!(bare.stdout, help.stdout);
        assert_eq!(
            dir.path().read_dir().unwrap().count(),
            usize::from(existing)
        );
    }
    let conflict = fake(&["--seed", "42"]);
    assert_eq!(conflict.status.code(), Some(1));
    let message = String::from_utf8_lossy(&conflict.stderr);
    assert!(message.contains("phantom.nii.gz") && message.contains("--output"));
    assert_eq!(std::fs::read(&phantom).unwrap(), b"keep me");
    assert!(
        fake(&["--shape", "4,5,6", "-o", "sample.nii.gz"])
            .status
            .success()
    );
    assert!(dir.path().join("sample.nii.gz").is_file());
    let conflict = fake(&["-o", "sample.nii.gz"]);
    assert_eq!(conflict.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("--output"));
}

#[test]
fn subcommands_show_examples_for_the_invoked_binary() {
    for cmd in [
        "fake",
        "series",
        "import",
        "import-seg",
        "resample",
        "seg",
        "segments",
        "measure",
        "locate",
        "crop",
        "uncrop-mask",
        "compare",
        "info",
        "convert",
        "window",
        "normalize",
        "threshold",
        "islands",
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .args(["help", cmd])
            .output()
            .unwrap();
        assert!(out.status.success() && out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains(&format!("  ct-cli {cmd} ")), "{text}");
    }
}

#[test]
fn dicom_selection_options_are_exclusive_before_io() {
    for args in [
        &["import", "missing", "scan.nii"][..],
        &[
            "seg",
            "missing",
            "mask.nii",
            "out.dcm",
            "--algorithm",
            "manual",
        ],
        &["import-seg", "missing", "region.dcm", "out.nii"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .args(args)
            .args(["--series-number", "7", "--series-from", "member.dcm"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(message.contains("--series-number") && message.contains("--series-from"));
    }
}

#[test]
fn numeric_argument_errors_precede_file_io() {
    let tmp = tempfile::tempdir().unwrap();
    for (cmd, flag, value) in [
        ("resample", "--spacing", "0"),
        ("resample", "--spacing", "inf"),
        ("window", "--width", "0.99"),
        ("window", "--center", "NaN"),
        ("window", "--slab", "0"),
        ("threshold", "--cutoff", "NaN"),
        ("resample", "--fill", "inf"),
    ] {
        let mut args = vec![cmd, "missing.nii", "out.nii", flag, value];
        if flag == "--fill" {
            args.extend(["--spacing", "1"]);
        }
        let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .current_dir(tmp.path())
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains(flag));
    }
    assert_eq!(tmp.path().read_dir().unwrap().count(), 0);
}

#[test]
fn region_options_validate_before_reading_the_image() {
    for (cmd, flags) in [
        ("threshold", &["--cutoff", "-1", "--upper", "-2"][..]),
        ("threshold", &["--cutoff", "0", "--upper", "inf"]),
        ("islands", &[]),
        ("islands", &["--seed", "1,2"]),
        ("islands", &["--seed", "1,2,3,4"]),
        ("islands", &["--seed", "1,-1,0"]),
        ("islands", &["--min-size", "0"]),
        ("islands", &["--largest", "--min-size", "2"]),
        ("islands", &["--seed", "1,2,3", "--largest"]),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .args([cmd, "missing.nii", "out.nii"])
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{cmd} {flags:?}");
        assert!(out.stdout.is_empty());
        let flag = match cmd {
            "threshold" => "--upper",
            _ => flags.first().copied().unwrap_or("--largest"),
        };
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(flag),
            "{cmd} {flags:?}"
        );
    }
}

#[test]
fn window_reports_the_usable_range_on_the_selected_plane() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("input.nii");
    ct_nifti::write(path, &ct_fake::phantom([8, 9, 10], 42).unwrap()).unwrap();
    for (slab, start, expected) in [
        ("9", "0", "--slab must be between 1 and 8"),
        ("3", "6", "--slice must be between 0 and 5"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .current_dir(tmp.path())
            .args([
                "window",
                "input.nii",
                "preview.png",
                "--plane",
                "yz",
                "--slab",
                slab,
                "--slice",
                start,
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains(expected));
        assert!(!tmp.path().join("preview.png").exists());
    }
}

#[test]
fn info_json_reports_xyz_and_handles_unknown_units() {
    let tmp = tempfile::tempdir().unwrap();
    let mut volume = ct_fake::phantom([8, 9, 10], 42).unwrap();
    volume.geometry.spacing = [0.5, 1., 2.5];
    let stats = ct_process::stats(&volume).unwrap();
    for (code, units) in [(2, Some("mm")), (0, None)] {
        volume.geometry.units = code;
        let path = tmp.path().join(format!("scan-{code}.nii.gz"));
        ct_nifti::write(&path, &volume).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .arg("info")
            .arg(path)
            .arg("--json")
            .output()
            .unwrap();
        assert!(out.status.success() && out.stderr.is_empty());
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "shape": [8,9,10], "spacing": [0.5,1.,2.5], "voxel_count": 720,
                "units": units, "min":stats.min, "max":stats.max, "mean":stats.mean,
            })
        );
    }
}

#[test]
fn locate_without_calibration_and_crop_file_safety() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut mask = ct_core::Volume::new([4, 1, 1], vec![0., 0., 1., 0.]).unwrap();
    mask.geometry.sform_code = 0;
    ct_nifti::write(root.join("mask.nii"), &mask).unwrap();
    let call = |args: &[&str], code| {
        let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let report: serde_json::Value =
        serde_json::from_str(&call(&["locate", "mask.nii", "--json"], 0)).unwrap();
    assert_eq!(report["centroid_voxel"], serde_json::json!([2.0, 0.0, 0.0]));
    assert_eq!(
        report.get("centroid_ras_mm"),
        Some(&serde_json::Value::Null)
    );
    assert!(call(&["locate", "mask.nii"], 0).contains("unavailable"));
    call(
        &[
            "crop",
            "missing.nii",
            "mask.nii",
            "out.nii",
            "--margin",
            "-1",
        ],
        2,
    );
    assert!(!root.join("out.nii").exists());
    call(
        &["crop", "mask.nii", "mask.nii", "out.nii", "--margin", "1"],
        0,
    );
    call(&["crop", "mask.nii", "mask.nii", "out.nii"], 1);
    let out = ct_nifti::read(root.join("out.nii")).unwrap();
    assert_eq!(out.voxels(), &[0., 1., 0.]);
    call(
        &[
            "uncrop-mask",
            "out.nii",
            "mask.nii",
            "full.nii",
            "--margin",
            "1",
        ],
        0,
    );
    assert!(ct_nifti::read(root.join("full.nii")).unwrap() == mask);
    call(
        &[
            "uncrop-mask",
            "out.nii",
            "mask.nii",
            "out.nii",
            "--margin",
            "1",
        ],
        1,
    );
    assert!(ct_nifti::read(root.join("out.nii")).unwrap() == out);
}

#[test]
fn compare_reports_empty_masks_and_rejects_invalid_outputs() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut mask = ct_core::Volume::new([2, 1, 1], vec![0., 0.]).unwrap();
    ct_nifti::write(root.join("empty.nii"), &mask).unwrap();
    let compare = |args: &[&str], code| {
        let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .current_dir(root)
            .args(["compare", "empty.nii"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
        if code != 0 {
            assert!(out.stdout.is_empty());
        }
        String::from_utf8(out.stdout).unwrap()
    };
    let report: serde_json::Value =
        serde_json::from_str(&compare(&["empty.nii", "--json"], 0)).unwrap();
    assert_eq!(
        report,
        serde_json::json!({
            "intersection":0,"reference_only":0,"candidate_only":0,"union":0,
            "difference":0,"dice":null,"jaccard":null
        })
    );
    assert!(compare(&["empty.nii"], 0).contains("Dice: unavailable"));
    mask.voxels_mut()[1] = 1.;
    ct_nifti::write(root.join("one.nii"), &mask).unwrap();
    assert!(compare(&["one.nii"], 0).contains("Jaccard: 0"));
    compare(&["one.nii", "--difference", "empty.nii", "--json"], 1);
    assert_eq!(
        ct_nifti::read(root.join("empty.nii")).unwrap().voxels(),
        &[0., 0.]
    );
    mask.geometry.affine[2][3] = 4.;
    ct_nifti::write(root.join("shifted.nii"), &mask).unwrap();
    mask.geometry.affine[2][3] = 0.;
    mask.voxels_mut()[1] = 0.2;
    ct_nifti::write(root.join("invalid.nii"), &mask).unwrap();
    for name in ["shifted.nii", "invalid.nii"] {
        compare(&[name, "--difference", "bad.nii", "--json"], 1);
        assert!(!root.join("bad.nii").exists());
    }
}

#[test]
fn documentation_insert_is_one_connected_region() {
    let scan = ct_fake::phantom([128, 128, 41], 42).unwrap();
    let mut mask = scan.clone();
    ct_process::threshold_range(&mut mask, 300., 700.).unwrap();
    assert_eq!(ct_process::measure(&scan, &mask).unwrap().count, 19769);
    let mut largest = mask.clone();
    ct_process::filter_islands(&mut mask, ct_process::IslandSelection::Seed([90, 37, 20])).unwrap();
    ct_process::filter_islands(&mut largest, ct_process::IslandSelection::Largest).unwrap();
    assert!(mask == largest);
    let insert = ct_process::measure(&scan, &mask).unwrap();
    assert_eq!((insert.count, insert.min, insert.max), (8996, 442., 458.));
    let region = ct_process::locate(&mask).unwrap();
    assert_eq!(region.min_voxel, [80, 28, 0]);
    assert_eq!(region.max_voxel, [99, 47, 40]);
    let mut detail = ct_process::crop(&scan, &mask, 4).unwrap();
    let labels = ct_process::crop(&mask, &mask, 4).unwrap();
    assert_eq!(detail.shape(), [28, 28, 41]);
    assert_eq!(ct_process::measure(&detail, &labels).unwrap(), insert);
    ct_process::threshold(&mut detail, 450.).unwrap();
    let mut full = mask.clone();
    ct_process::uncrop_mask(&mut full, &detail, 4).unwrap();
    let result = ct_process::compare_masks(&mask, &full).unwrap();
    assert_eq!(
        (
            result.intersection,
            result.reference_only,
            result.candidate_only
        ),
        (4810, 4186, 0)
    );
}

#[test]
fn synthetic_pipeline() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str], success: bool| {
        let result = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.success(), success, "{args:?}: {result:?}");
        String::from_utf8(result.stdout).unwrap()
    };
    assert!(run(&["fake", "--help"], true).contains("--seed"));
    run(&["fake", "--shape", "0,1,2"], false);
    run(&["fake", "--output", "x.dcm"], false);
    let args = ["fake", "--shape", "8,9,10", "--seed", "42"];
    run(&args, true);
    run(&args, false);
    run(&["convert", "phantom.nii.gz", "test.nii"], true);
    assert!(run(&["info", "test.nii"], true).contains("8 × 9 × 10"));
    let preview = [
        "window",
        "test.nii",
        "slice.png",
        "--center",
        "-200",
        "--width",
        "1000",
    ];
    run(&preview, true);
    run(&preview, false);
    run(&["window", "test.nii", "bad.png", "--slice", "10"], false);
    run(&["window", "test.nii", "bad.png", "--width", "0"], false);
    assert!(!dir.path().join("bad.png").exists());
    for args in [
        ["--slab", "0"],
        ["--slab", "11"],
        ["--plane", "axial"],
        ["--projection", "other"],
        ["--slice", "18446744073709551615"],
    ] {
        run(&["window", "test.nii", "bad.png", args[0], args[1]], false);
    }
    assert!(!dir.path().join("bad.png").exists());
    let file = std::fs::read(dir.path().join("slice.png")).unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(file))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; 72];
    let frame = decoder.next_frame(&mut pixels).unwrap();
    assert_eq!((frame.width, frame.height), (8, 9));
    let v = ct_fake::phantom([8, 9, 10], 42).unwrap();
    assert_eq!(pixels, ct_process::window(&v, 5, -200., 1000.).unwrap());
    run(&["normalize", "test.nii", "scaled.nii"], true);
    run(
        &["threshold", "scaled.nii", "mask.nii.gz", "--cutoff", "0.5"],
        true,
    );
    let mask = ct_nifti::read(dir.path().join("mask.nii.gz")).unwrap();
    assert!(mask.voxels().iter().all(|&v| v == 0. || v == 1.));
    assert!(mask.voxels().contains(&0.) && mask.voxels().contains(&1.));
    run(
        &["threshold", "scaled.nii", "bad.nii", "--cutoff", "NaN"],
        false,
    );
    assert!(!dir.path().join("bad.nii").exists());
}

#[test]
fn phantom_dicom_rejects_conflicting_outputs_existing_paths_and_excess_records() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let fail = |args: &[&str], code| {
        let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .current_dir(root)
            .args(["fake", "--dicom", "study"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        if args.is_empty() {
            assert!(String::from_utf8_lossy(&out.stderr).contains("--dicom"));
        }
    };
    fail(&["-o", "both.nii"], 2);
    fail(&["--shape", "1,1,32765"], 1);
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
    let study = root.join("study");
    std::fs::create_dir(&study).unwrap();
    fail(&[], 1);
    assert_eq!(std::fs::read_dir(&study).unwrap().count(), 0);
    let index = study.join("DICOMDIR");
    std::fs::write(&index, b"original").unwrap();
    fail(&[], 1);
    assert_eq!(std::fs::read(index).unwrap(), b"original");
    assert!(!study.join("CT").exists());
}

#[test]
fn segment_numbers_are_positive_before_file_io() {
    for value in ["0", "65536", "other"] {
        let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .args([
                "import-seg",
                "missing",
                "missing.dcm",
                "out.nii",
                "--segment-number",
                value,
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("--segment-number"));
    }
}
