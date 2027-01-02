//! Synthetic file set with links that run both forward and backward.
use super::{element, numbered_slice};
use ct_dicom::{Error, SeriesSelector, list_series, list_series_recursive};
use std::{fs, path::Path, process::Command};

fn index(undefined: bool) -> Vec<u8> {
    let mut bytes = vec![0; 128];
    bytes.extend(b"DICM");
    let mut meta = Vec::new();
    element(&mut meta, 0x20001, "OB", &[0, 1]);
    element(&mut meta, 0x20002, "UI", b"1.2.840.10008.1.3.10");
    element(&mut meta, 0x20003, "UI", b"2.25.901");
    element(&mut meta, 0x20010, "UI", b"1.2.840.10008.1.2.1");
    element(&mut meta, 0x20012, "UI", b"2.25.900");
    element(
        &mut bytes,
        0x20000,
        "UL",
        &(meta.len() as u32).to_le_bytes(),
    );
    bytes.extend(meta);
    element(&mut bytes, 0x41130, "CS", b"SYNTHETIC");
    let root = bytes.len() + 8;
    element(&mut bytes, 0x41200, "UL", &[0; 4]);
    element(&mut bytes, 0x41202, "UL", &[0; 4]);
    element(&mut bytes, 0x41212, "US", &[0; 2]);
    element(&mut bytes, 0x41220, "SQ", &[]);
    let start = bytes.len();
    let mut positions = Vec::new();
    for (i, kind) in ["IMAGE", "STUDY", "IMAGE", "PATIENT", "SERIES"]
        .iter()
        .enumerate()
    {
        positions.push(bytes.len());
        let mut body = Vec::new();
        element(&mut body, 0x41400, "UL", &[0; 4]);
        element(&mut body, 0x41410, "US", &[255; 2]);
        element(&mut body, 0x41420, "UL", &[0; 4]);
        element(&mut body, 0x41430, "CS", kind.as_bytes());
        match *kind {
            "PATIENT" => element(&mut body, 0x100010, "PN", b"SYNTHETIC^TEST"),
            "STUDY" => element(&mut body, 0x20000d, "UI", b"2.25.800"),
            "SERIES" => {
                element(&mut body, 0x80060, "CS", b"CT");
                element(&mut body, 0x20000e, "UI", b"2.25.42");
                element(&mut body, 0x200011, "IS", b"7");
            }
            _ => {
                element(
                    &mut body,
                    0x41500,
                    "CS",
                    if i == 0 { br"CT\B\IMG2" } else { br"CT\A\IMG1" },
                );
                element(&mut body, 0x41510, "UI", b"1.2.840.10008.5.1.4.1.1.2");
                element(
                    &mut body,
                    0x41511,
                    "UI",
                    if i == 0 { b"2.25.2" } else { b"2.25.1" },
                );
                element(&mut body, 0x41512, "UI", b"1.2.840.10008.1.2.1");
            }
        }
        bytes.extend([0xfe, 0xff, 0, 0xe0]);
        let length = if undefined {
            u32::MAX
        } else {
            body.len() as u32
        };
        bytes.extend(length.to_le_bytes());
        bytes.extend(body);
        if undefined {
            bytes.extend([0xfe, 0xff, 0x0d, 0xe0, 0, 0, 0, 0]);
        }
    }
    let len = if undefined {
        u32::MAX
    } else {
        (bytes.len() - start) as u32
    };
    bytes[start - 4..start].copy_from_slice(&len.to_le_bytes());
    if undefined {
        bytes.extend([0xfe, 0xff, 0xdd, 0xe0, 0, 0, 0, 0]);
    }
    // The next-record and child pointers are 16 and 38 bytes from the item tag.
    for (p, target) in [
        (root, 3),
        (root + 12, 3),
        (positions[3] + 38, 1),
        (positions[1] + 38, 4),
        (positions[4] + 38, 0),
        (positions[0] + 16, 2),
    ] {
        bytes[p..p + 4].copy_from_slice(&(positions[target] as u32).to_le_bytes());
    }
    bytes
}

fn study(root: &Path) {
    for (folder, id, x) in [("A", 1, 10), ("B", 2, 13)] {
        let dir = root.join("CT").join(folder);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(format!("IMG{id}")),
            numbered_slice(id, 42, x, Some("7")),
        )
        .unwrap();
    }
}

fn run(root: &Path, args: &[&str], code: i32) -> Vec<u8> {
    let out = Command::new(env!("CARGO_BIN_EXE_ct-cli"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
    for data in [&out.stdout, &out.stderr] {
        let text = String::from_utf8_lossy(data);
        for private in ["SYNTHETIC", "2.25.", "IMG1", "IMG2"] {
            assert!(!text.contains(private), "{text}");
        }
    }
    out.stdout
}

#[test]
fn nested_and_indexed_reads_match_and_preserve_seg_references() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    study(root);
    let dir = root.join("CT");
    assert!(list_series(&dir).unwrap().is_empty());
    let summary = list_series_recursive(&dir).unwrap();
    assert_eq!(summary[0].shape, [3, 2, 2]);
    assert_eq!(summary[0].files, 2);
    let listing = run(root, &["series", "CT", "--recursive", "--json"], 0);
    run(root, &["import", "CT", "bad.nii"], 1);
    assert!(!root.join("bad.nii").exists());
    run(
        root,
        &["import", "CT", "scan.nii", "-r", "--series-number", "7"],
        0,
    );
    run(
        root,
        &["threshold", "scan.nii", "mask.nii", "--cutoff", "0"],
        0,
    );
    run(
        root,
        &[
            "seg",
            "CT",
            "mask.nii",
            "seg.dcm",
            "-r",
            "--series-from",
            "CT/A/IMG1",
            "--algorithm",
            "ct threshold",
        ],
        0,
    );
    run(
        root,
        &[
            "import-seg",
            "CT",
            "seg.dcm",
            "recursive.nii",
            "-r",
            "--series-number",
            "7",
        ],
        0,
    );
    for undefined in [false, true] {
        let path = root.join("DICOMDIR");
        fs::write(&path, index(undefined)).unwrap();
        assert_eq!(run(root, &["series", "DICOMDIR", "--json"], 0), listing);
        assert_eq!(list_series(&path).unwrap(), summary);
        let volume = ct_dicom::read(&path).unwrap();
        assert!(volume == ct_nifti::read(root.join("scan.nii")).unwrap());
        assert_eq!(volume.geometry.affine[0], [0., 0., -3., -10.]);
    }
    run(
        root,
        &[
            "import",
            "DICOMDIR",
            "indexed.nii",
            "--series-from",
            "CT/B/IMG2",
        ],
        0,
    );
    run(
        root,
        &[
            "import-seg",
            "DICOMDIR",
            "seg.dcm",
            "restored.nii",
            "--series-number",
            "7",
        ],
        0,
    );
    run(
        root,
        &[
            "seg",
            "DICOMDIR",
            "restored.nii",
            "indexed.dcm",
            "--algorithm",
            "ct threshold",
        ],
        0,
    );
    let mask = ct_nifti::read(root.join("mask.nii")).unwrap();
    for name in ["restored.nii", "recursive.nii"] {
        assert!(ct_nifti::read(root.join(name)).unwrap() == mask);
    }
    assert!(
        SeriesSelector::Number(7)
            .reader(true)
            .read_seg(dir, root.join("indexed.dcm"))
            .unwrap()
            == mask
    );
}

#[test]
fn invalid_links_and_mismatched_references_fail_before_output() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    study(root);
    let path = root.join("DICOMDIR");
    let good = index(false);
    let at = |s: &[u8]| good.windows(s.len()).position(|w| w == s).unwrap();
    let first_item = at(b"\xfe\xff\x00\xe0");
    let root_pointer = at(b"\x04\x00\x00\x12UL") + 8;
    let reject = |bytes: &[u8]| {
        fs::write(&path, bytes).unwrap();
        assert!(list_series(&path).is_err());
        assert!(run(root, &["import", "DICOMDIR", "bad.nii"], 1).is_empty());
        assert!(!root.join("bad.nii").exists());
    };
    for (position, value) in [
        (first_item + 16, first_item as u32),     // cycle
        (first_item + 16, 0),                     // unreachable record
        (first_item + 16, first_item as u32 + 8), // offset inside an item
        (root_pointer + 12, first_item as u32),   // wrong last root
        (root_pointer, 0),
    ] {
        let mut bad = good.clone();
        bad[position..position + 4].copy_from_slice(&value.to_le_bytes());
        reject(&bad);
    }
    for (needle, change) in [
        (&b"2.25.800"[..], b'1'),               // study
        (b"2.25.42", b'9'),                     // series
        (b"2.25.2", b'9'),                      // SOP instance
        (br"CT\A\IMG1", b'9'),                  // missing file
        (b"\x04\x00\x12\x12US\x02\x00\x00", 1), // inconsistent file set
    ] {
        let mut bad = good.clone();
        bad[at(needle) + needle.len() - 1] = change;
        reject(&bad);
    }
    let mut syntax = good.clone();
    syntax[at(b"\x04\x00\x12\x15UI") + 8] = b'9';
    reject(&syntax);
    let mut inactive = good.clone();
    inactive[first_item + 28..first_item + 30].fill(0);
    reject(&inactive);
    let mut repeated = good.clone();
    let p = at(br"CT\A\IMG1");
    repeated[p..p + 9].copy_from_slice(br"CT\B\IMG2");
    reject(&repeated);
    fs::write(&path, &good).unwrap();
    fs::write(root.join("CT/A/IMG1"), numbered_slice(3, 42, 10, Some("7"))).unwrap();
    reject(&good);
}

#[test]
fn recursive_walk_has_a_depth_limit_and_does_not_expand_indices() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut dir = root.to_path_buf();
    for _ in 0..32 {
        dir.push("X");
    }
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("IMG1"), numbered_slice(1, 42, 10, Some("7"))).unwrap();
    assert_eq!(list_series_recursive(root).unwrap()[0].files, 1);
    fs::create_dir(dir.join("X")).unwrap();
    assert_eq!(list_series_recursive(root), Err(Error::Size));
    fs::write(root.join("DICOMDIR"), index(false)).unwrap();
    assert_eq!(list_series(root), Err(Error::DirectoryInput));
}

#[cfg(unix)]
#[test]
fn directory_links_are_skipped_in_scans_and_rejected_in_index_paths() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    study(root);
    let dir = root.join("CT");
    symlink(&dir, dir.join("LOOP")).unwrap();
    symlink(dir.join("A/IMG1"), dir.join("COPY")).unwrap();
    assert_eq!(list_series_recursive(&dir).unwrap()[0].files, 2);
    let index_path = root.join("DICOMDIR");
    fs::write(&index_path, index(false)).unwrap();
    fs::rename(dir.join("A"), root.join("OTHER")).unwrap();
    symlink(root.join("OTHER"), dir.join("A")).unwrap();
    assert_eq!(list_series(&index_path), Err(Error::Directory));
}
