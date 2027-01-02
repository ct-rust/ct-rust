//! Cross-check the two compressed formats with separately encoded Part 10 files.
use super::{AFFINE, check_seg, dicom::*, fs, nifti, reject, run};
use Input::*;
use Syntax::*;

fn check_samples(voxels: &[f32], size: [u16; 2], frames: usize, bits: u8, signed: bool) {
    let plane = usize::from(size[0]) * usize::from(size[1]);
    assert_eq!(voxels.len(), plane * frames);
    for (i, &actual) in voxels.iter().enumerate() {
        let z = (i / plane) as i32;
        let mut stored = i32::from(sample((i % plane) as u32, z as u16, bits));
        if signed && stored >= 1 << (bits - 1) {
            stored -= 1 << bits;
        }
        assert_eq!(
            actual,
            (stored * (z + 1) + z * 10 - 100) as f32,
            "voxel {i}"
        );
    }
}

#[test]
fn every_precision_preserves_signed_and_unsigned_samples() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("ct.dcm");
    for bits in 12..=16 {
        for signed in [false, true] {
            for syntax in [JpegLs(bits, signed), Jpeg2000(bits, signed)] {
                for (input, frames, table, split, size) in [
                    (Classic(0), 1, Table::Basic, false, [17, 13]),
                    (Enhanced, 3, Table::Empty, true, [5, 3]),
                    (Enhanced, 3, Table::Basic, true, [5, 3]),
                    (Enhanced, 3, Table::Extended, false, [32, 32]),
                ] {
                    fs::write(&path, encoded(syntax, input, size, table, split)).unwrap();
                    let volume = ct_dicom::read(&path)
                        .unwrap_or_else(|e| panic!("{syntax:?} {table:?} {size:?}: {e}"));
                    check_samples(volume.voxels(), size, frames, bits, signed);
                }
            }
        }
    }
}

#[test]
fn full_size_slice_covers_the_entire_sixteen_bit_range() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("ct.dcm");
    for syntax in [JpegLs(16, true), Jpeg2000(16, true)] {
        let size = [512, 512];
        fs::write(&path, fixture(syntax, Classic(0), size)).unwrap();
        let volume = ct_dicom::read(&path).unwrap();
        check_samples(volume.voxels(), size, 1, 16, true);
    }
}

#[test]
fn inventory_import_and_seg_keep_the_original_frame_references() {
    for syntax in [JpegLs(12, true), Jpeg2000(12, true)] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let size = [7, 5];
        let source = encoded(syntax, Enhanced, size, Table::Empty, true);
        fs::write(root.join("source.dcm"), source).unwrap();
        let summary: serde_json::Value =
            serde_json::from_slice(&run(root, &["series", "source.dcm", "--json"])).unwrap();
        assert_eq!(summary[0]["shape"], serde_json::json!([7, 5, 3]));
        run(root, &["import", "source.dcm", "scan.nii"]);
        let voxels = nifti(&root.join("scan.nii"), [7, 5, 3], AFFINE);
        check_samples(&voxels, size, 3, 12, true);
        run(
            root,
            &["threshold", "scan.nii", "mask.nii", "--cutoff", "0"],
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
        let expected: Vec<_> = voxels.iter().map(|&v| v >= 0.).collect();
        check_seg(&root.join("seg.dcm"), &expected, true);
    }
}

fn at(bytes: &[u8], pattern: &[u8]) -> usize {
    bytes
        .windows(pattern.len())
        .position(|b| b == pattern)
        .unwrap_or_else(|| panic!("missing marker {pattern:x?}"))
}

#[test]
fn reject_inconsistent_and_damaged_frames_before_writing_output() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let invalid = |data: &[u8]| {
        fs::write(root.join("source.dcm"), data).unwrap();
        reject(root, &["import", "source.dcm", "bad.nii"]);
    };
    for syntax in [JpegLs(12, false), Jpeg2000(12, false)] {
        let original = encoded(syntax, Classic(0), [5, 3], Table::Empty, false);
        let set_us = |data: &mut [u8], tag: &[u8], n: u16| {
            let i = at(data, tag) + 8;
            data[i..i + 2].copy_from_slice(&n.to_le_bytes());
        };
        // Same number of pixels, wrong shape.
        let mut data = original.clone();
        set_us(&mut data, b"\x28\0\x10\0US", 5);
        set_us(&mut data, b"\x28\0\x11\0US", 3);
        invalid(&data);
        let mut data = original.clone();
        set_us(&mut data, b"\x28\0\x01\x01US", 13);
        set_us(&mut data, b"\x28\0\x02\x01US", 12);
        invalid(&data);
        let mut data = original.clone();
        set_us(&mut data, b"\x28\0\x10\0US", 4097);
        set_us(&mut data, b"\x28\0\x11\0US", 4096);
        let path = root.join("source.dcm");
        fs::write(&path, data).unwrap();
        assert!(matches!(ct_dicom::read(&path), Err(ct_dicom::Error::Size)));

        let mut data = original.clone();
        let uid = at(&data, b"1.2.840.10008.1.2.4.") + b"1.2.840.10008.1.2.4.".len();
        data[uid + 1] = b'1'; // .81 or .91
        invalid(&data);
        let fragment = at(&original, b"\xe0\x7f\x10\0OB") + 12 + 8;
        let frame = &original[fragment + 8..original.len() - 8];
        let replace_frame = |mut frame: Vec<u8>| {
            if frame.len() % 2 == 1 {
                frame.push(0);
            }
            let mut data = original[..fragment].to_vec();
            data.extend(item(&frame));
            data.extend(&original[original.len() - 8..]);
            invalid(&data);
        };
        let end = at(frame, &[0xff, 0xd9]);
        replace_frame(frame[..end].to_vec());
        replace_frame([frame, &[0xff, 0xd9]].concat());
        replace_frame([&frame[..end + 2], &[1]].concat());
        let mut data = frame.to_vec();
        data[4..6].copy_from_slice(&1u16.to_be_bytes()); // invalid marker length
        replace_frame(data);
        if matches!(syntax, JpegLs(..)) {
            let mut near = Vec::new();
            let mut options = jpegls::EncodeOptions::default();
            options.precision = Some(12);
            options.near = 1;
            jpegls::encode_image(&[42; 15], 5, 3, 1, &options, &mut near).unwrap();
            replace_frame(near);
        } else {
            let mut data = original.clone();
            set_us(&mut data, b"\x28\0\x03\x01US", 1);
            invalid(&data);
            let options = j2k_native::EncodeOptions {
                reversible: false,
                use_ht_block_coding: false,
                use_mct: false,
                num_decomposition_levels: 1,
                ..Default::default()
            };
            replace_frame(j2k_native::encode(&[0; 30], 5, 3, 1, 12, false, &options).unwrap());
            // Irreversible wavelet, default quantization and HT.
            for (marker, offset, value) in [(0x52, 13, 0), (0x5c, 4, 0x21), (0x51, 4, 0x40)] {
                let mut bytes = frame.to_vec();
                let i = at(frame, &[0xff, marker]) + offset;
                bytes[i] = value;
                replace_frame(bytes);
            }
            // A component quantization override before the first tile.
            let mut bytes = frame.to_vec();
            let tile = at(frame, &[0xff, 0x90]);
            bytes.splice(tile..tile, [0xff, 0x5d, 0, 6, 0, 0x21, 0x60, 0]);
            replace_frame(bytes);
        }

        let mut extended = encoded(syntax, Enhanced, [5, 3], Table::Extended, false);
        let second_length = at(&extended, b"\xe0\x7f\x02\0OV") + 12 + 8;
        extended[second_length] ^= 1;
        invalid(&extended);
        let mut basic = encoded(syntax, Enhanced, [5, 3], Table::Basic, true);
        let second_start = at(&basic, b"\xe0\x7f\x10\0OB") + 12 + 8 + 4;
        basic[second_start..second_start + 4].copy_from_slice(&10u32.to_le_bytes());
        invalid(&basic);
    }
}
