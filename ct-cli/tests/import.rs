// Synthetic, deliberately tiny Part 10 files. No patient records.
use ct_dicom::Error;
use std::{fs, process::Command};

fn element(out: &mut Vec<u8>, tag: u32, vr: &str, raw: &[u8]) {
    let mut data = raw.to_vec();
    if data.len() % 2 == 1 {
        data.push(if vr == "UI" { 0 } else { b' ' });
    }
    out.extend(((tag >> 16) as u16).to_le_bytes());
    out.extend((tag as u16).to_le_bytes());
    out.extend(vr.as_bytes());
    if matches!(vr, "OW" | "OB" | "SQ") {
        out.extend([0, 0]);
        out.extend((data.len() as u32).to_le_bytes());
    } else {
        out.extend((data.len() as u16).to_le_bytes());
    }
    out.extend(data);
}

fn slice(id: u32, series: u32, x: i32) -> Vec<u8> {
    numbered_slice(id, series, x, None)
}

fn numbered_slice(id: u32, series: u32, x: i32, number: Option<&str>) -> Vec<u8> {
    let mut file = vec![0; 128];
    file.extend(b"DICM");
    let ct = "1.2.840.10008.5.1.4.1.1.2";
    let uid = format!("2.25.{id}");
    let mut meta = Vec::new();
    element(&mut meta, 0x00020001, "OB", &[0, 1]);
    element(&mut meta, 0x00020002, "UI", ct.as_bytes());
    element(&mut meta, 0x00020003, "UI", uid.as_bytes());
    element(&mut meta, 0x00020010, "UI", b"1.2.840.10008.1.2.1");
    element(&mut meta, 0x00020012, "UI", b"2.25.900");
    element(
        &mut file,
        0x00020000,
        "UL",
        &(meta.len() as u32).to_le_bytes(),
    );
    file.extend(meta);
    for (tag, vr, value) in [
        (0x00080008, "CS", r"ORIGINAL\PRIMARY\AXIAL"),
        (0x00080016, "UI", ct),
        (0x00080018, "UI", &uid),
        (0x00080060, "CS", "CT"),
        (0x00100010, "PN", "SYNTHETIC^TEST"),
        (0x00180050, "DS", "5"),
        (0x0020000D, "UI", "2.25.800"),
        (0x0020000E, "UI", &format!("2.25.{series}")),
        (0x00200032, "DS", &format!(r"{x}\20\30")),
        (0x00200037, "DS", r"0\1\0\0\0\1"),
        (0x00200052, "UI", "2.25.700"),
    ] {
        element(&mut file, tag, vr, value.as_bytes());
        if tag == 0x0020000E
            && let Some(number) = number
        {
            element(&mut file, 0x00200011, "IS", number.as_bytes());
        }
    }
    element(&mut file, 0x00280002, "US", &1u16.to_le_bytes());
    element(&mut file, 0x00280004, "CS", b"MONOCHROME2");
    element(&mut file, 0x00280010, "US", &2u16.to_le_bytes());
    element(&mut file, 0x00280011, "US", &3u16.to_le_bytes());
    element(&mut file, 0x00280030, "DS", br"2\0.5");
    for (tag, n) in [
        (0x00280100, 16u16),
        (0x00280101, 12),
        (0x00280102, 11),
        (0x00280103, 1),
    ] {
        element(&mut file, tag, "US", &n.to_le_bytes());
    }
    element(&mut file, 0x00281052, "DS", b"-10");
    element(
        &mut file,
        0x00281053,
        "DS",
        if id == 1 { b"2" } else { b"1" },
    );
    let raw: Vec<u8> = [0xa800u16, 0x0fff, 0, 1, 2, 0x07ff]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    element(&mut file, 0x7fe00010, "OW", &raw);
    file
}

#[test]
fn mixed_series_listing_selection_and_seg_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("study");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("private-a"),
        numbered_slice(2, 42, 13, Some("007")),
    )
    .unwrap();
    fs::write(dir.join("private-z"), numbered_slice(1, 42, 10, Some("7"))).unwrap();
    fs::write(dir.join("private-b"), numbered_slice(3, 43, 30, Some("-2"))).unwrap();
    fs::write(dir.join("private-c"), numbered_slice(4, 44, 50, Some(""))).unwrap();
    fs::create_dir(dir.join("nested")).unwrap();
    fs::write(dir.join("nested/ignored"), b"not a file in the series").unwrap();
    let call = |args: &[&str], code| {
        let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
        for output in [&out.stdout, &out.stderr] {
            let text = String::from_utf8_lossy(output);
            for private in ["SYNTHETIC", "2.25.", "private-"] {
                assert!(!text.contains(private), "{text}");
            }
        }
        if code != 0 {
            assert!(out.stdout.is_empty());
        }
        String::from_utf8(out.stdout).unwrap()
    };
    let listing = || call(&["series", "study", "--json"], 0);
    let before = listing();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&before).unwrap(),
        serde_json::json!([
            {"series_number":-2,"unique_number":true,"kind":"classic","files":1,"shape":[3,2,1]},
            {"series_number":7,"unique_number":true,"kind":"classic","files":2,"shape":[3,2,2]},
            {"series_number":null,"unique_number":false,"kind":"classic","files":1,"shape":[3,2,1]}
        ])
    );
    assert!(call(&["series", "study"], 0).contains("--series-from FILE"));
    call(&["import", "study", "bad.nii"], 1);
    call(&["import", "study", "bad.nii", "--series-number", "8"], 1);
    call(&["import", "study", "scan.nii", "--series-number", "7"], 0);
    let image = ct_nifti::read(root.join("scan.nii")).unwrap();
    assert_eq!(image.shape(), [3, 2, 2]);
    assert_eq!(image.geometry.affine[0], [0., 0., -3., -10.]);
    call(
        &["import", "study", "other.nii", "--series-number", "-2"],
        0,
    );
    assert_eq!(
        ct_nifti::read(root.join("other.nii"))
            .unwrap()
            .geometry
            .affine[0][3],
        -30.
    );
    call(
        &[
            "import",
            "study",
            "empty-number.nii",
            "--series-from",
            "study/private-c",
        ],
        0,
    );
    assert_eq!(
        ct_nifti::read(root.join("empty-number.nii"))
            .unwrap()
            .geometry
            .affine[0][3],
        -50.
    );
    call(&["threshold", "scan.nii", "mask.nii", "--cutoff", "0"], 0);
    call(
        &[
            "seg",
            "study",
            "mask.nii",
            "region.dcm",
            "--algorithm",
            "ct threshold",
            "--series-from",
            "study/private-z",
        ],
        0,
    );
    fs::copy(root.join("region.dcm"), dir.join("private-seg")).unwrap();
    assert_eq!(listing(), before);
    call(
        &[
            "import-seg",
            "study",
            "region.dcm",
            "restored.nii",
            "--series-number",
            "7",
        ],
        0,
    );
    assert!(
        ct_nifti::read(root.join("restored.nii")).unwrap()
            == ct_nifti::read(root.join("mask.nii")).unwrap()
    );
    call(
        &[
            "import-seg",
            "study",
            "region.dcm",
            "bad.nii",
            "--series-number",
            "-2",
        ],
        1,
    );
    assert!(!root.join("bad.nii").exists());
}

#[test]
fn repeated_numbers_require_a_member_and_inconsistent_metadata_fails() {
    use ct_dicom::{SeriesSelector, list_series};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("study");
    fs::create_dir(&dir).unwrap();
    let first = dir.join("first");
    let second = dir.join("second");
    fs::write(&first, numbered_slice(1, 42, 10, Some("3"))).unwrap();
    fs::write(&second, numbered_slice(2, 43, 20, Some("3"))).unwrap();
    let listing = list_series(&dir).unwrap();
    assert_eq!(listing.len(), 2);
    assert!(listing.iter().all(|s| !s.unique_number));
    assert_eq!(
        SeriesSelector::Number(3).read(&dir).err(),
        Some(Error::AmbiguousSeries)
    );
    let selected = SeriesSelector::FromFile(&second).read(&dir).unwrap();
    assert!(selected == ct_dicom::read(&second).unwrap());
    let missing = root.join("not-in-study");
    fs::write(&missing, numbered_slice(3, 43, 22, Some("3"))).unwrap();
    assert_eq!(
        SeriesSelector::FromFile(&missing).read(&dir).err(),
        Some(Error::SeriesNotFound)
    );
    fs::write(&second, numbered_slice(2, 42, 20, Some("4"))).unwrap();
    assert_eq!(list_series(&dir), Err(Error::Series));
    assert_eq!(
        SeriesSelector::Number(3).read(&dir).err(),
        Some(Error::Series)
    );
    fs::copy(&first, &second).unwrap();
    assert_eq!(list_series(&dir), Err(Error::Series));
    fs::write(&second, b"broken").unwrap();
    assert_eq!(list_series(&dir), Err(Error::Malformed));
    assert_eq!(
        SeriesSelector::Number(3).read(&dir).err(),
        Some(Error::Malformed)
    );
}

#[test]
fn import_project_measure() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("series");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a"), slice(2, 42, 13)).unwrap();
    fs::write(dir.join("z.dcm"), slice(1, 42, 10)).unwrap();
    let run = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
            .current_dir(root.path())
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{args:?} {result:?}");
        result.stdout
    };
    run(&["import", "series", "scan.nii"]);
    let image = ct_nifti::read(root.path().join("scan.nii")).unwrap();
    assert_eq!(image.shape(), [3, 2, 2]);
    assert_eq!(
        image.voxels(),
        &[
            -4106., -12., -10., -8., -6., 4084., -2058., -11., -10., -9., -8., 2037.
        ]
    );
    assert_eq!(image.geometry.spacing, [0.5, 2., 3.]);
    assert_eq!(
        image.geometry.affine,
        [[0., 0., -3., -10.], [-0.5, 0., 0., -20.], [0., 2., 0., 30.]]
    );
    run(&[
        "window",
        "scan.nii",
        "proj.png",
        "--plane",
        "yz",
        "--projection",
        "max",
        "--slab",
        "3",
        "--center",
        "0",
        "--width",
        "1",
    ]);
    let png = fs::read(root.path().join("proj.png")).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut pixels = [0; 4];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (2, 2));
    assert_eq!(pixels, [0, 255, 0, 255]);
    run(&["threshold", "scan.nii", "mask.nii.gz", "--cutoff", "0"]);
    let m: serde_json::Value =
        serde_json::from_slice(&run(&["measure", "scan.nii", "mask.nii.gz", "--json"])).unwrap();
    assert_eq!(m["count"], 2);
    assert_eq!(m["volume_mm3"], 6.);
    assert_eq!(m["mean"], 3060.5);
    assert!(m["sample_stddev"].as_f64().unwrap() > 1400.);
}

#[test]
fn inconsistent_stacks_and_malformed_files_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let read = || ct_dicom::read(dir.path());
    assert_eq!(read().err(), Some(Error::Empty));
    fs::write(dir.path().join("a"), slice(1, 42, 10)).unwrap();
    assert_eq!(read().unwrap().geometry.spacing[2], 5.);
    let b = dir.path().join("b");
    for (data, err) in [
        (slice(1, 42, 12), Error::Series),
        (slice(2, 99, 12), Error::Series),
        (slice(2, 42, 10), Error::Geometry),
        (vec![0; 130], Error::Malformed),
    ] {
        fs::write(&b, data).unwrap();
        assert_eq!(read().err(), Some(err));
    }
    let original = slice(2, 42, 12);
    for (match_bytes, expected) in [
        (&b"1.2.840.10008.1.2.1"[..], Error::Unsupported),
        (&b"MONOCHROME2"[..], Error::Unsupported),
        (&br"0\1\0\0\0\1"[..], Error::Geometry),
    ] {
        let mut bytes = original.clone();
        let pos = bytes
            .windows(match_bytes.len())
            .position(|w| w == match_bytes)
            .unwrap();
        bytes[pos] = b'9';
        fs::write(&b, bytes).unwrap();
        assert_eq!(read().err(), Some(expected));
    }
    fs::write(&b, &original[..original.len() - 1]).unwrap();
    assert_eq!(read().err(), Some(Error::Malformed));
    fs::write(&b, original).unwrap();
    fs::write(dir.path().join("c"), slice(3, 42, 15)).unwrap();
    assert_eq!(read().err(), Some(Error::Geometry));
    let out = tempfile::tempdir().unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
        .current_dir(out.path())
        .arg("import")
        .arg(dir.path())
        .arg("bad.nii")
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!out.path().join("bad.nii").exists());
    assert!(!String::from_utf8_lossy(&result.stderr).contains("SYNTHETIC"));
}

#[test]
fn seg_references_are_retained_and_masks_must_match() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("source.dcm");
    fs::write(&source, slice(1, 42, 10)).unwrap();
    let output = tmp.path().join("seg.dcm");
    let mut mask = ct_dicom::read(&source).unwrap();
    let save =
        |v: &ct_core::Volume, algorithm: &str| ct_dicom::write_seg(&source, v, &output, algorithm);
    assert_eq!(save(&mask, "manual"), Err(Error::Mask));
    mask.voxels_mut().fill(0.);
    assert_eq!(save(&mask, "manual"), Err(Error::Mask));
    mask.voxels_mut()[3] = 1.;
    mask.geometry.affine[0][3] += 1.;
    assert_eq!(save(&mask, "manual"), Err(Error::Mask));
    mask.geometry.affine[0][3] -= 1.;
    assert_eq!(save(&mask, ""), Err(Error::Algorithm));
    assert!(!output.exists());
    save(&mask, "manual").unwrap();
    let seg = fs::read(&output).unwrap();
    assert_eq!(&seg[128..132], b"DICM");
    assert!(seg.ends_with(&[8, 0]));
    let contains = |id: &[u8]| seg.windows(id.len()).any(|w| w == id);
    for uid in ["2.25.700", "2.25.800", "2.25.42", "MANUAL", "BINARY"] {
        assert!(contains(uid.as_bytes()));
    }
    assert!(!contains(b"SYNTHETIC"));
    assert_eq!(save(&mask, "manual"), Err(Error::Exists));
    assert_eq!(seg, fs::read(output).unwrap());
}

#[path = "support/media.rs"]
mod media;
