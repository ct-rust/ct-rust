use std::process::Command;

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
