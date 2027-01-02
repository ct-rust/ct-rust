//! Independent fixtures and byte-level checks for the installed command's file formats.
#[path = "support/dicom.rs"]
mod dicom;
#[path = "support/lossless.rs"]
mod lossless;
use dicom::{Input::*, Syntax::*, Table, encoded, fixture};
use dicom_object::{InMemDicomObject, Tag};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::Command,
};

fn run(dir: &Path, args: &[&str]) -> Vec<u8> {
    let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
fn reject(dir: &Path, args: &[&str]) {
    let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{args:?}");
    assert!(!String::from_utf8_lossy(&out.stderr).contains("NEVER"));
    let output = if matches!(args[0], "seg" | "import-seg" | "crop" | "uncrop-mask") {
        3
    } else {
        2
    };
    assert!(!dir.join(args[output]).exists());
}
fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect()
}
fn nifti(path: &Path, shape: [u16; 3], affine: [f32; 12]) -> Vec<f32> {
    let mut bytes = vec![];
    if path.extension().unwrap() == "gz" {
        GzDecoder::new(fs::File::open(path).unwrap())
            .read_to_end(&mut bytes)
            .unwrap();
    } else {
        bytes = fs::read(path).unwrap();
    }
    assert_eq!(bytes[344..348], *b"n+1\0");
    assert_eq!(
        bytes[40..48],
        [3, shape[0], shape[1], shape[2]]
            .map(u16::to_le_bytes)
            .as_flattened()[..]
    );
    assert_eq!(bytes[70..74], [16, 0, 32, 0]);
    assert_eq!(floats(&bytes[108..120]), [352., 1., 0.]);
    assert_eq!(bytes[123] & 7, 2);
    assert_ne!(bytes[254..256], [0, 0]);
    assert_eq!(
        bytes.len(),
        352 + 4 * shape.map(usize::from).iter().product::<usize>()
    );
    for (got, want) in floats(&bytes[280..328]).into_iter().zip(affine) {
        assert!((got - want).abs() < 1e-5, "{got} vs {want}");
    }
    floats(&bytes[352..])
}
const AFFINE: [f32; 12] = [-0.5, 0., 0., -10., 0., -1.5, 0., -20., 0., 0., 2., 0.];

fn children(obj: &InMemDicomObject, t: Tag) -> &[InMemDicomObject] {
    obj.element(t).unwrap().items().unwrap()
}
fn value(obj: &InMemDicomObject, t: Tag) -> String {
    obj.element(t)
        .unwrap()
        .to_str()
        .unwrap()
        .trim_end_matches(['\0', ' '])
        .into()
}
fn check_seg(path: &Path, expected: &[bool], enhanced: bool) {
    let file = fs::read(path).unwrap();
    for marker in ["NEVER", "TEST-ID"] {
        assert!(!file.windows(marker.len()).any(|b| b == marker.as_bytes()));
    }
    let seg = dicom_object::open_file(path).unwrap();
    assert!(seg.element(Tag(8, 0x1c)).is_err());
    assert_eq!(value(&seg, Tag(0x62, 1)), "BINARY");
    assert_eq!(value(&seg, Tag(0x20, 0x0d)), "2.25.40");
    assert_eq!(value(&seg, Tag(0x20, 0x52)), "2.25.42");
    let series = &children(&seg, Tag(8, 0x1115))[0];
    assert_eq!(value(series, Tag(0x20, 0x0e)), "2.25.41");
    assert_eq!(
        children(series, Tag(8, 0x114a)).len(),
        if enhanced { 1 } else { 3 }
    );
    let frames = children(&seg, Tag(0x5200, 0x9230));
    assert_eq!(frames.len(), 3);
    for (i, f) in frames.iter().enumerate() {
        let deriv = &children(f, Tag(8, 0x9124))[0];
        let image = &children(deriv, Tag(8, 0x2112))[0];
        assert_eq!(
            value(image, Tag(8, 0x1150)),
            if enhanced {
                dicom::ENHANCED
            } else {
                dicom::CLASSIC
            }
        );
        assert_eq!(
            value(image, Tag(8, 0x1155)),
            format!("2.25.{}", 8000 + if enhanced { 0 } else { i })
        );
        if enhanced {
            assert_eq!(value(image, Tag(8, 0x1160)), ["2", "3", "1"][i]);
        }
        let plane = &children(f, Tag(0x20, 0x9113))[0];
        assert_eq!(value(plane, Tag(0x20, 0x32)), format!(r"10\20\{}", 2 * i));
    }
    let bits = seg.element(Tag(0x7fe0, 16)).unwrap().to_bytes().unwrap();
    assert_eq!(bits.len(), expected.len().div_ceil(16) * 2);
    for i in 0..bits.len() * 8 {
        assert_eq!(
            bits[i / 8] & (1 << (i % 8)) != 0,
            expected.get(i).copied().unwrap_or(false),
            "bit {i}"
        );
    }
    // 45 samples, 8 zeros followed by 37 ones. The last five must survive.
    if expected.len() == 45 {
        assert_eq!(&*bits, &[0, 255, 255, 255, 255, 31]);
    }
}

#[test]
fn classic_and_enhanced_encodings() {
    for syntax in [Explicit, Implicit, Rle, Jpeg] {
        for enhanced in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            let bytes = fixture(syntax, if enhanced { Enhanced } else { Classic(0) }, [5, 3]);
            fs::write(root.join("in.dcm"), bytes).unwrap();
            run(root, &["import", "in.dcm", "ct.nii"]);
            let n = if enhanced { 3 } else { 1 };
            let data = nifti(&root.join("ct.nii"), [5, 3, n], AFFINE);
            for (i, &sample) in data.iter().enumerate() {
                let z = i / 15;
                let raw = i % 15 + if syntax == Jpeg { 0 } else { 2000 * z };
                assert_eq!(
                    sample,
                    (raw * (z + 1) + 10 * z) as f32 - 100.,
                    "{syntax:?} {i}"
                );
            }
            if enhanced && syntax == Explicit {
                run(
                    root,
                    &["threshold", "ct.nii", "mask.nii", "--cutoff", "-92"],
                );
                run(
                    root,
                    &[
                        "seg",
                        "in.dcm",
                        "mask.nii",
                        "seg.dcm",
                        "--algorithm",
                        "ct threshold",
                    ],
                );
                check_seg(
                    &root.join("seg.dcm"),
                    &data.iter().map(|&x| x >= -92.).collect::<Vec<_>>(),
                    true,
                );
                run(
                    root,
                    &[
                        "resample",
                        "mask.nii",
                        "ras.nii",
                        "--spacing",
                        "0.5",
                        "--labels",
                    ],
                );
                let labels = floats(&fs::read(root.join("ras.nii")).unwrap()[352..]);
                assert!(
                    labels.contains(&1.)
                        && labels.contains(&0.)
                        && labels.iter().all(|&v| v == 0. || v == 1.)
                );
                reject(
                    root,
                    &[
                        "seg",
                        "in.dcm",
                        "ras.nii",
                        "bad.dcm",
                        "--algorithm",
                        "manual",
                    ],
                );
            }
        }
    }
}
#[test]
fn shuffled_stacks_and_aligned_masks() {
    for (s, enhanced) in [
        (Explicit, false),
        (Implicit, false),
        (Rle, false),
        (Explicit, true),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("src");
        fs::create_dir(&dir).unwrap();
        if enhanced {
            fs::write(dir.join("in"), fixture(s, Enhanced, [32, 32])).unwrap();
        } else {
            for z in 0..3 {
                fs::write(
                    dir.join((3 - z).to_string()),
                    fixture(s, Classic(z), [32, 32]),
                )
                .unwrap();
            }
        }
        run(root, &["import", "src", "ct.nii"]);
        let data = nifti(&root.join("ct.nii"), [32, 32, 3], AFFINE);
        for (i, &v) in data.iter().enumerate() {
            let z = i / 1024;
            let raw = i % 1024 + 2000 * z;
            let expected = if enhanced {
                raw * (z + 1) + 10 * z
            } else {
                raw
            };
            assert_eq!(v, expected as f32 - 100.);
        }
        run(
            root,
            &["threshold", "ct.nii", "mask.nii", "--cutoff", "300"],
        );
        run(
            root,
            &[
                "seg",
                "src",
                "mask.nii",
                "seg.dcm",
                "--algorithm",
                "ct threshold",
            ],
        );
        check_seg(
            &root.join("seg.dcm"),
            &data.iter().map(|&x| x >= 300.).collect::<Vec<_>>(),
            enhanced,
        );
        run(root, &["import-seg", "src", "seg.dcm", "restored.nii.gz"]);
        let restored = nifti(&root.join("restored.nii.gz"), [32, 32, 3], AFFINE);
        assert_eq!(restored, nifti(&root.join("mask.nii"), [32, 32, 3], AFFINE));
    }
}

#[test]
fn region_filter_preserves_the_grid_through_seg_and_measurement() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("source.dcm"), fixture(Explicit, Enhanced, [5, 3])).unwrap();
    run(root, &["import", "source.dcm", "scan.nii"]);
    run(
        root,
        &[
            "threshold",
            "scan.nii",
            "range.nii",
            "--cutoff",
            "-99",
            "--upper",
            "-95",
        ],
    );
    let range = nifti(&root.join("range.nii"), [5, 3, 3], AFFINE);
    assert_eq!(&range[..6], &[0., 1., 1., 1., 1., 1.]);
    assert!(range[6..].iter().all(|&v| v == 0.));

    // In this five-column frame, indices 4 and 5 meet across a row
    // boundary in memory, but their voxels are physically disconnected.
    let mut mask = ct_nifti::read(root.join("range.nii")).unwrap();
    mask.voxels_mut()[16] = 1.;
    mask.voxels_mut()[44] = 1.;
    ct_nifti::write(root.join("mask.nii"), &mask).unwrap();
    for (output, flags, indices) in [
        ("largest.nii", &["--largest"][..], &[1, 2, 3, 4, 16][..]),
        ("kept.nii", &["--min-size", "5"], &[1, 2, 3, 4, 16]),
        ("seed.nii.gz", &["--seed", "0,1,0"], &[5]),
        ("empty.nii", &["--min-size", "6"], &[]),
    ] {
        run(
            root,
            &[&["islands", "mask.nii", output][..], flags].concat(),
        );
        let actual = nifti(&root.join(output), [5, 3, 3], AFFINE);
        let mut expected = [0.; 45];
        for &i in indices {
            expected[i] = 1.;
        }
        assert_eq!(actual, expected);
    }
    run(
        root,
        &[
            "seg",
            "source.dcm",
            "largest.nii",
            "region.dcm",
            "--algorithm",
            "ct islands",
        ],
    );
    run(
        root,
        &["import-seg", "source.dcm", "region.dcm", "restored.nii"],
    );
    assert_eq!(
        nifti(&root.join("restored.nii"), [5, 3, 3], AFFINE),
        nifti(&root.join("largest.nii"), [5, 3, 3], AFFINE)
    );
    let stats: serde_json::Value = serde_json::from_slice(&run(
        root,
        &["measure", "scan.nii", "restored.nii", "--json"],
    ))
    .unwrap();
    assert_eq!(stats["count"], 5);
    for seed in ["0,0,0", "5,0,0"] {
        reject(root, &["islands", "mask.nii", "bad.nii", "--seed", seed]);
    }
    reject(root, &["islands", "empty.nii", "bad.nii", "--largest"]);
    reject(root, &["islands", "scan.nii", "bad.nii", "--largest"]);
}

#[test]
fn downloadable_seg_sample_matches_the_source_and_reference_mask() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let data = include_bytes!("fixtures/seg-45.zip");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
    let files = [
        "README.txt",
        "study/DICOMDIR",
        "study/CT/IM000001",
        "study/CT/IM000002",
        "study/CT/IM000003",
        "scan.nii",
        "mask.nii",
        "mask.dcm",
    ];
    assert_eq!(archive.len(), files.len());
    fs::create_dir_all(root.join("study/CT")).unwrap();
    for name in files {
        let mut entry = archive.by_name(name).unwrap();
        let mut out = fs::File::create_new(root.join(name)).unwrap();
        std::io::copy(&mut entry, &mut out).unwrap();
    }
    for name in [
        "study/CT/IM000001",
        "study/CT/IM000002",
        "study/CT/IM000003",
        "mask.dcm",
    ] {
        let obj = dicom_object::open_file(root.join(name)).unwrap();
        assert_eq!(value(&obj, Tag(8, 0x1c)), "YES");
    }
    let scan = ct_dicom::read(root.join("study/DICOMDIR")).unwrap();
    assert_eq!(scan.shape(), [5, 3, 3]);
    assert_eq!(
        scan.voxels(),
        ct_fake::phantom([5, 3, 3], 0).unwrap().voxels()
    );
    assert_eq!(
        scan.voxels(),
        ct_nifti::read(root.join("scan.nii")).unwrap().voxels()
    );
    let expected = ct_nifti::read(root.join("mask.nii")).unwrap();
    assert_eq!(expected.shape(), scan.shape());
    assert_eq!(expected.geometry, scan.geometry);
    let counts: Vec<_> = expected
        .voxels()
        .as_chunks::<15>()
        .0
        .iter()
        .map(|slice| slice.iter().filter(|&&v| v == 1.).count())
        .collect();
    assert_eq!(counts, [12, 12, 13]);
    assert_eq!(&expected.voxels()[40..], &[1.; 5]);
    for (&sample, &label) in scan.voxels().iter().zip(expected.voxels()) {
        assert_eq!(label, f32::from(sample >= -997.));
    }
    let info: serde_json::Value =
        serde_json::from_slice(&run(root, &["segments", "mask.dcm", "--json"])).unwrap();
    assert_eq!(info[0]["foreground_voxels"], 37);
    run(
        root,
        &["import-seg", "study/DICOMDIR", "mask.dcm", "restored.nii"],
    );
    let compared: serde_json::Value = serde_json::from_slice(&run(
        root,
        &["compare", "mask.nii", "restored.nii", "--json"],
    ))
    .unwrap();
    assert_eq!(compared["difference"], 0);
    assert_eq!(compared["dice"], 1.);
}

#[test]
fn seg_keeps_every_partial_byte_and_ignores_final_padding() {
    // Nine rows per volume makes 9 * width cover every remainder modulo 16.
    // Leave the first byte clear and select every subsequent voxel, including
    // the last one. Width 5 reproduces the 37-of-45 reader regression.
    for width in 1..=16u16 {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source.dcm");
        let seg = tmp.path().join("mask.dcm");
        fs::write(&source, fixture(Explicit, Enhanced, [width, 3])).unwrap();
        let mut mask = ct_dicom::read(&source).unwrap();
        let total = 9 * usize::from(width);
        let expected: Vec<bool> = (0..total).map(|i| i >= 8).collect();
        mask.voxels_mut().fill(1.);
        mask.voxels_mut()[..8].fill(0.);
        ct_dicom::write_seg(&source, &mask, &seg, "test mask").unwrap();
        check_seg(&seg, &expected, true);

        let check_import = || {
            let counts = ct_dicom::list_segments(&seg).unwrap();
            assert_eq!(counts.len(), 1);
            assert_eq!(counts[0].frames, 3);
            assert_eq!(counts[0].foreground_voxels, total - 8, "width {width}");
            let restored = ct_dicom::read_seg(&source, &seg).unwrap();
            assert_eq!(restored.shape(), mask.shape());
            assert_eq!(restored.geometry, mask.geometry);
            assert_eq!(restored.voxels(), mask.voxels(), "width {width}");
        };
        check_import();

        // Pixel Data is the writer's last field. Set all unused bits in the
        // last word, including a whole padding byte when present.
        if !total.is_multiple_of(16) {
            let mut file = fs::read(&seg).unwrap();
            let start = file.len() - total.div_ceil(16) * 2;
            for bit in total..total.next_multiple_of(16) {
                file[start + bit / 8] |= 1 << (bit % 8);
            }
            fs::write(&seg, file).unwrap();
            check_import();
        }
    }
}

#[test]
fn seg_recovers_partial_byte_and_overlays_the_last_plane() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("source.dcm"), fixture(Explicit, Enhanced, [5, 3])).unwrap();
    run(root, &["import", "source.dcm", "scan.nii"]);
    run(
        root,
        &["threshold", "scan.nii", "mask.nii", "--cutoff", "-92"],
    );
    run(
        root,
        &[
            "seg",
            "source.dcm",
            "mask.nii",
            "region.dcm",
            "--algorithm",
            "ct threshold",
        ],
    );
    run(
        root,
        &["import-seg", "source.dcm", "region.dcm", "restored.nii"],
    );
    let labels = nifti(&root.join("restored.nii"), [5, 3, 3], AFFINE);
    assert_eq!(labels, nifti(&root.join("mask.nii"), [5, 3, 3], AFFINE));
    assert_eq!(&labels[40..], &[1.; 5]);
    let stats: serde_json::Value = serde_json::from_slice(&run(
        root,
        &["measure", "scan.nii", "restored.nii", "--json"],
    ))
    .unwrap();
    assert_eq!(stats["count"], 37);
    for (slice, name, first) in [("0", "first.png", 8), ("2", "last.png", 0)] {
        run(
            root,
            &[
                "window",
                "scan.nii",
                name,
                "--slice",
                slice,
                "--mask",
                "restored.nii",
                "--width",
                "1",
            ],
        );
        let mut png = png::Decoder::new(std::io::Cursor::new(fs::read(root.join(name)).unwrap()))
            .read_info()
            .unwrap();
        let mut pixels = [0; 45];
        let info = png.next_frame(&mut pixels).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgb);
        let gray = if slice == "0" { 0_u8 } else { 255 };
        for (i, pixel) in pixels.as_chunks::<3>().0.iter().enumerate() {
            let want = if i < first {
                [gray; 3]
            } else {
                [255, 112, 48].map(|c| gray.midpoint(c))
            };
            assert_eq!(*pixel, want);
        }
    }
    reject(
        root,
        &["window", "scan.nii", "bad.png", "--mask", "scan.nii"],
    );
}

#[test]
fn seg_maps_sparse_reversed_frames_and_rejects_conflicting_references() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = root.join("source.dcm");
    fs::write(&path, fixture(Explicit, Enhanced, [5, 3])).unwrap();
    let mut mask = ct_dicom::read(&path).unwrap();
    mask.voxels_mut().fill(1.);
    ct_dicom::write_seg(&path, &mask, root.join("all.dcm"), "manual").unwrap();
    let all = fs::read(root.join("all.dcm")).unwrap();
    let at = |data: &[u8], tag: &[u8]| data.windows(tag.len()).position(|w| w == tag).unwrap();
    // Keep the third frame followed by the first, dropping the middle plane.
    let groups = at(&all, b"\x00\x52\x30\x92SQ") + 12;
    let mut items = Vec::new();
    let mut next = groups;
    for _ in 0..3 {
        let len = u32::from_le_bytes(all[next + 4..next + 8].try_into().unwrap()) as usize;
        items.push(&all[next..next + 8 + len]);
        next += 8 + len;
    }
    let mut sparse = all[..groups].to_vec();
    let count = at(&sparse, b"\x28\x00\x08\x00IS") + 8;
    sparse[count] = b'2';
    let size = (items[2].len() + items[0].len()) as u32;
    sparse[groups - 4..].copy_from_slice(&size.to_le_bytes());
    sparse.extend(items[2]);
    sparse.extend(items[0]);
    sparse.extend(&all[next..next + 8]);
    sparse.extend(4u32.to_le_bytes());
    // 15 ones, 8 zeros, 7 ones, 2 unused bits.
    sparse.extend([0xff, 0x7f, 0x80, 0x3f]);
    fs::write(root.join("sparse.dcm"), &sparse).unwrap();
    run(root, &["import-seg", "source.dcm", "sparse.dcm", "out.nii"]);
    let labels = nifti(&root.join("out.nii"), [5, 3, 3], AFFINE);
    assert_eq!(&labels[..8], &[0.; 8]);
    assert_eq!(&labels[8..15], &[1.; 7]);
    assert_eq!(&labels[15..30], &[0.; 15]);
    assert_eq!(&labels[30..], &[1.; 15]);
    let reject_seg = |data: &[u8]| {
        fs::write(root.join("invalid.dcm"), data).unwrap();
        reject(
            root,
            &["import-seg", "source.dcm", "invalid.dcm", "bad.nii"],
        );
    };
    for (needle, replacement) in [
        (&b"2.25.40"[..], b'9'),                // study
        (b"2.25.41", b'9'),                     // series
        (b"2.25.42", b'9'),                     // frame of reference
        (b"2.25.8000", b'9'),                   // referenced SOP instance
        (b"10\\20\\4", b'3'),                   // physical position
        (b"1.5\\0.5", b'6'),                    // pixel spacing
        (b"\x18\x00\x50\x00DS\x02\x002", b'3'), // thickness
        (b"\x08\x00\x60\x11IS\x02\x001", b'2'), // wrong frame
        (b"YES", b'X'),                         // spatial locations
        (b"\x62\x00\x0b\x00US\x02\x00\x01", 2), // wrong segment
        (b"BINARY", b'X'),
    ] {
        let mut bad = sparse.clone();
        let i = at(&bad, needle) + needle.len() - 1;
        bad[i] = replacement;
        reject_seg(&bad);
    }
    // Repeat an entire item so both frame references have valid positions.
    let mut duplicate = sparse.clone();
    duplicate.splice(groups..groups + items[2].len(), items[0].iter().copied());
    duplicate[groups - 4..groups].copy_from_slice(&(2 * items[0].len() as u32).to_le_bytes());
    reject_seg(&duplicate);
    let end = sparse.len();
    sparse[end - 4..].fill(0);
    reject_seg(&sparse);
    sparse[end - 8..end - 4].copy_from_slice(&2u32.to_le_bytes());
    reject_seg(&sparse[..end - 2]);
}

#[test]
fn every_even_jpeg_split_decodes_the_same_ramp() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("ramp.dcm");
    let original = encoded(Jpeg, Classic(0), [5, 3], Table::Empty, false);
    let start = original.windows(2).position(|w| w == [0xff, 0xd8]).unwrap();
    let end = original.len() - 8; // Sequence Delimitation Item
    let codestream = &original[start..end];
    assert_eq!(codestream.len(), 74);
    let expected: Vec<_> = (0..15).map(|n| n as f32 - 100.).collect();
    for split in (2..codestream.len()).step_by(2) {
        let mut bytes = original[..start - 8].to_vec();
        bytes.extend(dicom::item(&codestream[..split]));
        bytes.extend(dicom::item(&codestream[split..]));
        bytes.extend(&original[end..]);
        fs::write(&file, bytes).unwrap();
        let scan = ct_dicom::read(&file).unwrap_or_else(|e| panic!("split at {split}: {e}"));
        assert_eq!(scan.voxels(), expected, "split at {split}");
    }
    // The general Process 14 UID also allows this predictor. Feed a stream
    // consisting entirely of the smallest legal two-byte items.
    let mut bytes = original[..start - 8].to_vec();
    let uid = b"1.2.840.10008.1.2.4.70";
    let pos = bytes.windows(uid.len()).position(|w| w == uid).unwrap() + uid.len();
    bytes[pos - 2..pos].copy_from_slice(b"57");
    for pair in codestream.as_chunks::<2>().0 {
        bytes.extend(dicom::item(pair));
    }
    bytes.extend(&original[end..]);
    fs::write(&file, bytes).unwrap();
    assert_eq!(ct_dicom::read(&file).unwrap().voxels(), expected);
}

#[test]
fn jpeg_fragmentation_and_extended_tables_preserve_values_and_references() {
    for (syntax, table, split) in [
        (Jpeg, Table::Empty, true),
        (Jpeg, Table::Basic, true),
        (Jpeg, Table::Extended, false),
        (Rle, Table::Empty, false),
        (Rle, Table::Extended, false),
    ] {
        for enhanced in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            let input = if enhanced { Enhanced } else { Classic(0) };
            let bytes = encoded(syntax, input, [5, 3], table, split);
            fs::write(root.join("source.dcm"), bytes).unwrap();
            run(root, &["import", "source.dcm", "scan.nii"]);
            let data = nifti(
                &root.join("scan.nii"),
                [5, 3, if enhanced { 3 } else { 1 }],
                AFFINE,
            );
            for (i, &v) in data.iter().enumerate() {
                let z = i / 15;
                let raw = i % 15 + if syntax == Rle { 2000 * z } else { 0 };
                assert_eq!(
                    v,
                    (raw * (z + 1) + z * 10) as f32 - 100.,
                    "{syntax:?} {table:?} voxel {i}"
                );
            }
            if enhanced && split {
                run(
                    root,
                    &["threshold", "scan.nii", "mask.nii", "--cutoff", "-92"],
                );
                run(
                    root,
                    &[
                        "seg",
                        "source.dcm",
                        "mask.nii",
                        "seg.dcm",
                        "--algorithm",
                        "ct threshold",
                    ],
                );
                let expected: Vec<_> = (0..45).map(|i| i >= 8).collect();
                check_seg(&root.join("seg.dcm"), &expected, true);
            }
        }
    }
}

#[test]
fn rejects_ambiguous_fragment_boundaries_and_invalid_tables() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let invalid = |bytes: Vec<u8>| {
        fs::write(root.join("source.dcm"), bytes).unwrap();
        reject(root, &["import", "source.dcm", "bad.nii"]);
    };
    let at = |bytes: &[u8], pattern: &[u8]| {
        bytes
            .windows(pattern.len())
            .position(|b| b == pattern)
            .unwrap()
    };
    invalid(encoded(Rle, Enhanced, [5, 3], Table::Basic, true));
    invalid(encoded(Jpeg, Enhanced, [5, 3], Table::Extended, true));
    let mut basic = encoded(Jpeg, Enhanced, [5, 3], Table::Basic, true);
    let bot = at(&basic, b"\xfe\xff\x00\xe0\x0c\x00\x00\x00") + 8;
    // The second fragment is a real item boundary inside the first frame.
    basic[bot + 4..bot + 8].copy_from_slice(&16u32.to_le_bytes());
    invalid(basic);

    let extended = encoded(Jpeg, Enhanced, [5, 3], Table::Extended, false);
    let offsets = at(&extended, b"\xe0\x7f\x01\x00OV");
    let lengths = at(&extended, b"\xe0\x7f\x02\x00OV");
    let pixels = at(&extended, b"\xe0\x7f\x10\x00OB");
    for start in [offsets + 12, offsets + 20, lengths + 20] {
        let mut bytes = extended.clone();
        bytes[start..start + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        invalid(bytes);
    }
    for missing in [offsets..lengths, lengths..pixels] {
        let mut bytes = extended.clone();
        bytes.drain(missing);
        invalid(bytes);
    }
    let mut both = extended;
    both[pixels + 16..pixels + 20].copy_from_slice(&12u32.to_le_bytes());
    both.splice(pixels + 20..pixels + 20, [0; 12]);
    invalid(both);

    let empty = encoded(Jpeg, Classic(0), [5, 3], Table::Empty, true);
    let end = empty.len() - 8;
    let mut zero_length = empty.clone();
    zero_length.splice(end - 10..end - 10, dicom::item(&[]));
    invalid(zero_length);
    let mut extra = empty.clone();
    extra.splice(end..end, [0xfe, 0xff, 0x00, 0xe0, 2, 0, 0, 0, 0, 0]);
    invalid(extra);
    let mut padding = empty.clone();
    padding[end - 1] = 1;
    invalid(padding);
    let mut truncated = empty;
    truncated.drain(end - 10..end);
    invalid(truncated);
}

#[test]
fn rejects_padding_broken_sequences_and_offsets() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let corrupt =
        |mut bytes: Vec<u8>, needle: &[u8], offset: usize, old_len: usize, replacement: &[u8]| {
            let start = bytes
                .windows(needle.len())
                .position(|w| w == needle)
                .unwrap()
                + offset;
            bytes.splice(start..start + old_len, replacement.iter().copied());
            fs::write(root.join("malformed"), bytes).unwrap();
            reject(root, &["import", "malformed", "bad.nii"]);
        };
    corrupt(
        fixture(Explicit, Enhanced, [5, 3]),
        b"\xfe\xff\x0d\xe0",
        2,
        1,
        &[14],
    );
    corrupt(
        fixture(Implicit, Enhanced, [5, 3]),
        b"\x00\x52\x29\x92",
        4,
        4,
        &2u32.to_le_bytes(),
    );
    corrupt(
        fixture(Rle, Enhanced, [5, 3]),
        b"\xfe\xff\x00\xe0\x0c\0\0\0",
        8,
        4,
        &2u32.to_le_bytes(),
    );
    corrupt(
        fixture(Explicit, Classic(0), [5, 3]),
        b"\x28\0\x52\x10DS",
        0,
        0,
        b"\x28\0\x20\x01US\x02\0\0\0",
    );
}

#[test]
fn inventory_counts_enhanced_frames_and_skips_unselected_pixel_decoding() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("study");
    fs::create_dir(&dir).unwrap();
    let enhanced = dir.join("multi.dcm");
    fs::write(&enhanced, fixture(Rle, Enhanced, [5, 3])).unwrap();
    // Put another series in the directory with unsupported Bits Allocated.
    // The independent implicit VR fixture has a different SOP instance.
    let mut other = fixture(Implicit, Classic(1), [4, 2]);
    let at = |bytes: &[u8], tag: &[u8]| bytes.windows(tag.len()).position(|w| w == tag).unwrap();
    let uid = at(&other, b"2.25.41");
    other[uid + 6] = b'9';
    let bits = at(&other, b"\x28\x00\x00\x01\x02\x00\x00\x00\x10\x00");
    other[bits + 8] = 8;
    fs::write(dir.join("other.dcm"), other).unwrap();
    let summary: serde_json::Value =
        serde_json::from_slice(&run(root, &["series", "study", "--json"])).unwrap();
    assert_eq!(
        summary,
        serde_json::json!([
            {"series_number":null, "unique_number":false,"kind":"enhanced","files":1,"shape":[5,3,3]},
            {"series_number":null, "unique_number":false,"kind":"classic","files":1,"shape":[4,2,1]}
        ])
    );
    run(
        root,
        &[
            "import",
            "study",
            "selected.nii",
            "--series-from",
            "study/multi.dcm",
        ],
    );
    assert_eq!(
        nifti(&root.join("selected.nii"), [5, 3, 3], AFFINE),
        ct_dicom::read(&enhanced).unwrap().voxels()
    );
    reject(
        root,
        &[
            "import",
            "study",
            "bad.nii",
            "--series-from",
            "study/other.dcm",
        ],
    );
}

#[test]
fn oblique_unsigned_series_and_statistics() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("src")).unwrap();
    for k in [2, 0, 1] {
        fs::write(
            root.join(format!("src/{}", 3 - k)),
            fixture(Explicit, Oblique(k), [5, 4]),
        )
        .unwrap();
    }
    run(root, &["import", "src", "scan.nii.gz"]);
    let data = nifti(
        &root.join("scan.nii.gz"),
        [5, 4, 3],
        [-0.3, 0., -2., -10., -0.4, 0., 1.5, -20., 0., 2., 0., 30.],
    );
    for (i, &v) in data.iter().enumerate() {
        assert_eq!(v, i as f32 * 500. - 1024.);
    }
    run(
        root,
        &["threshold", "scan.nii.gz", "mask.nii", "--cutoff", "300"],
    );
    let report: serde_json::Value = serde_json::from_slice(&run(
        root,
        &["measure", "scan.nii.gz", "mask.nii", "--json"],
    ))
    .unwrap();
    // Arithmetic progression with indices 3..=59, sample variance d² n(n+1)/12.
    assert_eq!(report["count"], 57);
    assert_eq!(report["mean"], 14476.);
    assert!((report["volume_mm3"].as_f64().unwrap() - 142.5).abs() < 1e-4);
    assert!(
        (report["sample_stddev"].as_f64().unwrap() - 500. * (57. * 58. / 12_f64).sqrt()).abs()
            < 1e-6
    );
}

#[test]
fn crop_preserves_both_world_spaces_and_region_statistics() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let affine = [-2., 0.5, 0., 30., 0., 3., 1., -5., 0., 0., 4., 40.];
    let mut scan = header([5, 4, 4], affine, 16, 32);
    scan[76..92].copy_from_slice([-1_f32, 2., 3., 4.].map(f32::to_le_bytes).as_flattened());
    scan[252] = 2;
    scan[256..280].copy_from_slice(
        [0_f32, 0., 1., 4., 8., 12.]
            .map(f32::to_le_bytes)
            .as_flattened(),
    );
    let mut mask = scan.clone();
    for i in 0..80 {
        scan.extend((i as f32).to_le_bytes());
        mask.extend(f32::from(matches!(i, 31 | 33 | 56 | 58)).to_le_bytes());
    }
    fs::write(root.join("scan.nii"), scan).unwrap();
    fs::write(root.join("mask.nii"), &mask).unwrap();
    let locate = |name| -> serde_json::Value {
        serde_json::from_slice(&run(root, &["locate", name, "--json"])).unwrap()
    };
    let before = locate("mask.nii");
    assert_eq!(
        before,
        serde_json::json!({
            "count":4, "min_voxel":[1,2,1], "max_voxel":[3,3,2],
            "centroid_voxel":[2.0,2.5,1.5], "centroid_ras_mm":[27.25,4.0,46.0]
        })
    );
    run(root, &["crop", "scan.nii", "mask.nii", "part.nii"]);
    run(root, &["crop", "mask.nii", "mask.nii", "labels.nii.gz"]);
    let after = locate("labels.nii.gz");
    assert_eq!(before["centroid_ras_mm"], after["centroid_ras_mm"]);
    assert_eq!(after["centroid_voxel"], serde_json::json!([1.0, 0.5, 0.5]));
    run(
        root,
        &["uncrop-mask", "labels.nii.gz", "mask.nii", "full.nii"],
    );
    let full = fs::read(root.join("full.nii")).unwrap();
    assert_eq!(&full[252..328], &mask[252..328]);
    assert_eq!(&full[352..], &mask[352..]);
    reject(
        root,
        &[
            "uncrop-mask",
            "labels.nii.gz",
            "mask.nii",
            "bad.nii",
            "--margin",
            "1",
        ],
    );
    reject(root, &["uncrop-mask", "part.nii", "mask.nii", "bad.nii"]);
    let expected = [-2., 0.5, 0., 29., 0., 3., 1., 2., 0., 0., 4., 44.];
    let part = root.join("part.nii");
    assert_eq!(
        nifti(&part, [3, 2, 2], expected),
        [31., 32., 33., 36., 37., 38., 51., 52., 53., 56., 57., 58.]
    );
    let bytes = fs::read(&part).unwrap();
    assert_eq!(&bytes[76..92], &mask[76..92]);
    assert_eq!(&bytes[252..268], &mask[252..268]);
    assert_eq!(floats(&bytes[268..280]), [2., 2., 8.]);
    assert_eq!(
        run(root, &["measure", "scan.nii", "mask.nii", "--json"]),
        run(root, &["measure", "part.nii", "labels.nii.gz", "--json"])
    );
    reject(root, &["crop", "scan.nii", "labels.nii.gz", "bad.nii"]);
    reject(root, &["crop", "scan.nii", "scan.nii", "bad.nii"]);
    mask[352..].fill(0);
    fs::write(root.join("empty.nii"), mask).unwrap();
    reject(root, &["crop", "scan.nii", "empty.nii", "bad.nii"]);
}

// Little-endian NIfTI-1 generated by standard offsets, independent of ct-nifti.
fn header(shape: [u16; 3], affine: [f32; 12], datatype: u16, bits: u16) -> Vec<u8> {
    let mut b = vec![0; 352];
    b[..4].copy_from_slice(&348u32.to_le_bytes());
    b[40..56].copy_from_slice(
        [3, shape[0], shape[1], shape[2], 1, 1, 1, 1]
            .map(u16::to_le_bytes)
            .as_flattened(),
    );
    b[70..74].copy_from_slice([datatype, bits].map(u16::to_le_bytes).as_flattened());
    b[76..92].copy_from_slice([1_f32; 4].map(f32::to_le_bytes).as_flattened());
    b[108..116].copy_from_slice([352., 1.].map(f32::to_le_bytes).as_flattened());
    b[123] = 2;
    b[254] = 1;
    b[280..328].copy_from_slice(affine.map(f32::to_le_bytes).as_flattened());
    b[344..348].copy_from_slice(b"n+1\0");
    b
}
#[test]
fn calibrated_gzip_qform_and_reflection() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let affine = [0., -1.25, 0., 52., 1., 0., 0., 20., 0., 0., -2.5, 15.];
    let mut b = header([4, 5, 3], affine, 4, 16);
    b[76..92].copy_from_slice([-1., 1., 1.25, 2.5].map(f32::to_le_bytes).as_flattened());
    b[112..120].copy_from_slice([1.5, -7.].map(f32::to_le_bytes).as_flattened());
    b[252] = 1;
    b[264..280].copy_from_slice(
        [std::f32::consts::FRAC_1_SQRT_2, 52., 20., 15.]
            .map(f32::to_le_bytes)
            .as_flattened(),
    );
    let mut zip = GzEncoder::new(
        fs::File::create(root.join("in.nii.gz")).unwrap(),
        Compression::default(),
    );
    zip.write_all(&b).unwrap();
    for i in 0..60i16 {
        zip.write_all(&i.to_le_bytes()).unwrap();
    }
    zip.finish().unwrap();
    run(root, &["convert", "in.nii.gz", "out.nii"]);
    let data = nifti(&root.join("out.nii"), [4, 5, 3], affine);
    for (i, v) in data.iter().enumerate() {
        assert_eq!(*v, i as f32 * 1.5 - 7.);
    }
    let out = fs::read(root.join("out.nii")).unwrap();
    assert_eq!(out[252..280], b[252..280]);
    assert_eq!(out[76..92], b[76..92]);
}
#[test]
fn tilted_resampling_matches_analytic_ramp() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut b = header(
        [4, 5, 6],
        [0.6, -1.6, 0.5, 1., 0.8, 1.2, 0., 2., 0., 0., 2.5, 3.],
        16,
        32,
    );
    for k in 0..6 {
        for j in 0..5 {
            for i in 0..4 {
                b.extend(((30 * i + 6 * j + k) as f32).to_le_bytes());
            }
        }
    }
    fs::write(root.join("in.nii"), b).unwrap();
    run(
        root,
        &[
            "resample",
            "in.nii",
            "out.nii",
            "--spacing",
            "0.5",
            "--fill",
            "-300",
        ],
    );
    let out = nifti(
        &root.join("out.nii"),
        [23, 16, 26],
        [0.5, 0., 0., -5.4, 0., 0.5, 0., 2., 0., 0., 0.5, 3.],
    );
    for (i, &sample) in out.iter().enumerate() {
        // Undo shear then rotation analytically. Trilinear interpolation preserves a linear ramp.
        let z = (i / (23 * 16)) as f64 / 5.;
        let u = (i % 23) as f64 * 0.5 - 6.4 - 0.5 * z;
        let v = (i / 23 % 16) as f64 * 0.5;
        let x = 0.6 * u + 0.8 * v;
        let y = -0.4 * u + 0.3 * v;
        let margins = [x + 0.5, 3.5 - x, y + 0.5, 4.5 - y];
        if margins.iter().any(|d| d.abs() < 1e-5) {
            continue;
        }
        let want = if margins.iter().any(|d| *d < 0.) {
            -300.
        } else {
            30. * x.clamp(0., 3.) + 6. * y.clamp(0., 4.) + z
        };
        assert!(
            (sample as f64 - want).abs() < 1e-4,
            "voxel {i}: {sample} vs {want}"
        );
    }
}

#[test]
fn edited_crop_round_trips_through_enhanced_seg_and_maps_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("source.dcm"), fixture(Explicit, Enhanced, [5, 3])).unwrap();
    let mut original = ct_dicom::read(root.join("source.dcm")).unwrap();
    original.voxels_mut().fill(0.);
    for i in [6, 7, 21, 22] {
        original.voxels_mut()[i] = 1.;
    }
    ct_nifti::write(root.join("original.nii"), &original).unwrap();
    run(
        root,
        &[
            "crop",
            "original.nii",
            "original.nii",
            "part.nii",
            "--margin",
            "1",
        ],
    );
    let mut part = ct_nifti::read(root.join("part.nii")).unwrap();
    assert_eq!(part.shape(), [4, 3, 3]);
    part.voxels_mut()[5] = 0.; // full index 6
    part.voxels_mut()[0] = 1.; // full index 0
    part.voxels_mut()[35] = 1.; // full index 43
    ct_nifti::write(root.join("edited.nii.gz"), &part).unwrap();
    run(
        root,
        &[
            "uncrop-mask",
            "edited.nii.gz",
            "original.nii",
            "full.nii",
            "--margin",
            "1",
        ],
    );
    run(
        root,
        &[
            "seg",
            "source.dcm",
            "full.nii",
            "mask.dcm",
            "--algorithm",
            "manual",
        ],
    );
    run(
        root,
        &["import-seg", "source.dcm", "mask.dcm", "restored.nii.gz"],
    );
    let report: serde_json::Value = serde_json::from_slice(&run(
        root,
        &[
            "compare",
            "original.nii",
            "restored.nii.gz",
            "--difference",
            "diff.nii.gz",
            "--json",
        ],
    ))
    .unwrap();
    assert_eq!(
        report,
        serde_json::json!({
            "intersection":3, "reference_only":1, "candidate_only":2,
            "union":6,"difference":3,"dice":2./3.,"jaccard":0.5
        })
    );
    for (file, expected) in [
        ("diff.nii.gz", &[0, 6, 43][..]),
        ("restored.nii.gz", &[0, 7, 21, 22, 43]),
    ] {
        let data = nifti(&root.join(file), [5, 3, 3], AFFINE);
        for (i, &value) in data.iter().enumerate() {
            assert_eq!(value, f32::from(expected.contains(&i)));
        }
    }
}

#[test]
fn phantom_dicomdir_pixels_geometry_and_seg_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    run(
        root,
        &[
            "fake", "--seed", "42", "--shape", "17,13,5", "--dicom", "study",
        ],
    );
    assert!(!root.join("phantom.nii.gz").exists());
    let expected = ct_fake::phantom([17, 13, 5], 42).unwrap();
    let index = dicom_object::open_file(root.join("study/DICOMDIR")).unwrap();
    let records = children(&index, Tag(4, 0x1220));
    assert_eq!(records.len(), 8);
    for (record, kind) in records.iter().zip(["PATIENT", "STUDY", "SERIES"]) {
        assert_eq!(value(record, Tag(4, 0x1430)), kind);
    }
    let mut instances = std::collections::HashSet::new();
    for (z, record) in records[3..].iter().enumerate() {
        let name = format!("IM{:06}", z + 1);
        assert_eq!(value(record, Tag(4, 0x1430)), "IMAGE");
        assert_eq!(value(record, Tag(4, 0x1500)), format!(r"CT\{name}"));
        let image = dicom_object::open_file(root.join("study/CT").join(name)).unwrap();
        assert_eq!(value(&image, Tag(8, 0x16)), "1.2.840.10008.5.1.4.1.1.2");
        assert_eq!(value(&image, Tag(8, 0x1c)), "YES");
        assert_eq!(value(&image, Tag(8, 0x18)), value(record, Tag(4, 0x1511)));
        assert!(instances.insert(value(&image, Tag(8, 0x18))));
        for (parent, tag) in [(1, Tag(0x20, 0xd)), (2, Tag(0x20, 0xe))] {
            assert_eq!(value(&image, tag), value(&records[parent], tag));
        }
        assert_eq!(value(&image, Tag(0x20, 0x32)), format!(r"0\0\{z}"));
        assert_eq!(value(&image, Tag(0x20, 0x37)), r"-1\0\0\0\-1\0");
        assert_eq!(
            image
                .element(Tag(0x28, 0x103))
                .unwrap()
                .to_int::<u16>()
                .unwrap(),
            1
        );
        let pixels = image
            .element(Tag(0x7fe0, 0x10))
            .unwrap()
            .to_bytes()
            .unwrap();
        let bytes: Vec<_> = expected
            .slice(z)
            .unwrap()
            .iter()
            .flat_map(|&v| (v as i16).to_le_bytes())
            .collect();
        assert_eq!(pixels.as_ref(), bytes);
    }

    let source = "study/DICOMDIR";
    let listing: serde_json::Value =
        serde_json::from_slice(&run(root, &["series", source, "--json"])).unwrap();
    assert_eq!(
        listing,
        serde_json::json!([{"files":5, "kind":"classic", "series_number":1, "shape":[17,13,5], "unique_number":true}])
    );
    let affine = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.];
    for (input, file) in [(source, "scan.nii.gz"), ("study/CT", "direct.nii")] {
        run(root, &["import", input, file]);
        assert_eq!(
            nifti(&root.join(file), [17, 13, 5], affine),
            expected.voxels()
        );
    }
    run(
        root,
        &["threshold", "scan.nii.gz", "mask.nii.gz", "--cutoff", "300"],
    );
    run(
        root,
        &[
            "seg",
            source,
            "mask.nii.gz",
            "region.dcm",
            "--algorithm",
            "ct threshold",
        ],
    );
    let seg = dicom_object::open_file(root.join("region.dcm")).unwrap();
    assert_eq!(value(&seg, Tag(8, 0x1c)), "YES");
    run(
        root,
        &["import-seg", "study/CT", "region.dcm", "restored.nii.gz"],
    );
    assert_eq!(
        nifti(&root.join("restored.nii.gz"), [17, 13, 5], affine),
        nifti(&root.join("mask.nii.gz"), [17, 13, 5], affine)
    );
}

#[test]
fn phantom_seed_repeats_pixels_with_new_dicom_identifiers() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let [a, b] = ["one", "two"].map(|dir| {
        run(root, &["fake", "--shape", "9,7,1", "--dicom", dir]);
        let volume = ct_dicom::read(root.join(dir).join("DICOMDIR")).unwrap();
        assert_eq!(
            volume.voxels(),
            ct_fake::phantom([9, 7, 1], 0).unwrap().voxels()
        );
        dicom_object::open_file(root.join(dir).join("CT/IM000001")).unwrap()
    });
    for tag in [
        Tag(8, 0x18),
        Tag(0x20, 0xd),
        Tag(0x20, 0xe),
        Tag(0x20, 0x52),
    ] {
        assert_ne!(value(&a, tag), value(&b, tag));
    }
}

fn overlapping_seg(root: &Path) -> Vec<u8> {
    let source = root.join("source.dcm");
    fs::write(&source, fixture(Explicit, Enhanced, [5, 3])).unwrap();
    let mut mask = ct_dicom::read(&source).unwrap();
    for (name, step) in [("first.nii", 2), ("second.nii", 5)] {
        for (i, v) in mask.voxels_mut().iter_mut().enumerate() {
            *v = f32::from((44 - i) % step == 0);
        }
        ct_nifti::write(root.join(name), &mask).unwrap();
    }
    run(
        root,
        &[
            "seg",
            "source.dcm",
            "first.nii",
            "both.dcm",
            "--add-mask",
            "second.nii",
            "--algorithm",
            "manual",
        ],
    );
    fs::read(root.join("both.dcm")).unwrap()
}

#[test]
fn overlapping_segments_share_bytes_but_restore_independently() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    overlapping_seg(root);
    let seg = dicom_object::open_file(root.join("both.dcm")).unwrap();
    let defs = children(&seg, Tag(0x62, 2));
    assert_eq!(defs.len(), 2);
    let frames = children(&seg, Tag(0x5200, 0x9230));
    assert_eq!(frames.len(), 6);
    for (i, frame) in frames.iter().enumerate() {
        let id = (i / 3 + 1) as u16;
        let def = &defs[i / 3];
        assert_eq!(
            def.element(Tag(0x62, 4)).unwrap().to_int::<u16>().unwrap(),
            id
        );
        let group = &children(frame, Tag(0x62, 0xa))[0];
        assert_eq!(
            group
                .element(Tag(0x62, 0xb))
                .unwrap()
                .to_int::<u16>()
                .unwrap(),
            id
        );
        let content = &children(frame, Tag(0x20, 0x9111))[0];
        assert_eq!(
            content
                .element(Tag(0x20, 0x9157))
                .unwrap()
                .to_multi_int::<u32>()
                .unwrap(),
            [u32::from(id), (i % 3) as u32 + 1]
        );
        let image = &children(&children(frame, Tag(8, 0x9124))[0], Tag(8, 0x2112))[0];
        assert_eq!(value(image, Tag(8, 0x1160)), ["2", "3", "1"][i % 3]);
    }
    let bits = seg.element(Tag(0x7fe0, 16)).unwrap().to_bytes().unwrap();
    assert_eq!(bits.len(), 12);
    for i in 0..96 {
        let expected = i < 90 && (44 - i % 45) % [2, 5][i / 45] == 0;
        assert_eq!(bits[i / 8] & (1 << (i % 8)) != 0, expected, "bit {i}");
    }
    let records: serde_json::Value =
        serde_json::from_slice(&run(root, &["segments", "both.dcm", "--json"])).unwrap();
    assert_eq!(
        records,
        serde_json::json!([
            {"segment_number":1,"frames":3,"foreground_voxels":23},
            {"segment_number":2,"frames":3,"foreground_voxels":9}
        ])
    );
    for (n, original) in [("1", "first.nii"), ("2", "second.nii")] {
        let restored = format!("restored-{n}.nii.gz");
        run(
            root,
            &[
                "import-seg",
                "source.dcm",
                "both.dcm",
                &restored,
                "--segment-number",
                n,
            ],
        );
        assert_eq!(
            nifti(&root.join(restored), [5, 3, 3], AFFINE),
            nifti(&root.join(original), [5, 3, 3], AFFINE)
        );
    }
    reject(root, &["import-seg", "source.dcm", "both.dcm", "bad.nii"]);
    reject(
        root,
        &[
            "import-seg",
            "source.dcm",
            "both.dcm",
            "bad.nii",
            "--segment-number",
            "3",
        ],
    );
    run(root, &["import", "source.dcm", "scan.nii"]);
    reject(
        root,
        &[
            "seg",
            "source.dcm",
            "first.nii",
            "bad.dcm",
            "--algorithm",
            "manual",
            "--add-mask",
            "scan.nii",
        ],
    );
}

#[test]
fn sparse_interleaved_segments_validate_even_unselected_frames() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut data = overlapping_seg(root);
    let at = |bytes: &[u8], tag: &[u8]| bytes.windows(tag.len()).position(|w| w == tag).unwrap();
    let item_len = |data: &[u8]| 8 + u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    // Reverse segment definitions. Their item indices are not Segment Numbers.
    let defs = at(&data, b"\x62\x00\x02\x00SQ") + 12;
    let size = item_len(&data[defs..]);
    let size2 = item_len(&data[defs + size..]);
    data[defs..defs + size + size2].rotate_left(size);
    let count = at(&data, b"\x28\x00\x08\x00IS") + 8;
    data[count] = b'4';
    let start = at(&data, b"\x00\x52\x30\x92SQ") + 12;
    let mut end = start;
    let items: Vec<_> = (0..6)
        .map(|_| {
            let pos = end;
            end += item_len(&data[pos..]);
            &data[pos..end]
        })
        .collect();
    // Four 15-bit frames. Set all four unused padding bits to expose overcounting.
    let make = |order: [usize; 4]| {
        let mut bytes = data[..start].to_vec();
        for index in order {
            bytes.extend(items[index]);
        }
        let size = (bytes.len() - start) as u32;
        bytes[start - 4..start].copy_from_slice(&size.to_le_bytes());
        bytes.extend(&data[end..end + 8]);
        bytes.extend(8u32.to_le_bytes());
        bytes.extend((1u64 | (1 << 15) | (1 << 44) | (1 << 59) | (15 << 60)).to_le_bytes());
        bytes
    };
    let sparse = make([5, 2, 3, 1]);
    let path = root.join("sparse.dcm");
    fs::write(&path, &sparse).unwrap();
    let counts = ct_dicom::list_segments(&path).unwrap();
    assert_eq!(counts.len(), 2);
    for (i, indices) in [[30, 29], [30, 14]].into_iter().enumerate() {
        assert_eq!((counts[i].frames, counts[i].foreground_voxels), (2, 2));
        let mask = ct_dicom::read_segment(root.join("source.dcm"), &path, i as u16 + 1).unwrap();
        for (j, &v) in mask.voxels().iter().enumerate() {
            assert_eq!(v, f32::from(indices.contains(&j)));
        }
    }
    let bad = |bytes: &[u8]| {
        fs::write(&path, bytes).unwrap();
        reject(
            root,
            &[
                "import-seg",
                "source.dcm",
                "sparse.dcm",
                "bad.nii",
                "--segment-number",
                "1",
            ],
        );
    };
    bad(&make([5, 2, 5, 1]));
    for (tag, new) in [
        (&b"\x62\x00\x04\x00US\x02\x00"[..], 1), // duplicate definition
        (b"\x62\x00\x04\x00US\x02\x00", 3),      // missing segment 2
        (b"\x62\x00\x0b\x00US\x02\x00", 0),      // undeclared segment
        (b"10\\20\\", b'3'),                     // geometry of unselected segment
    ] {
        let mut corrupted = sparse.clone();
        let pos = at(&corrupted, tag) + tag.len();
        corrupted[pos] = new;
        bad(&corrupted);
    }
}
