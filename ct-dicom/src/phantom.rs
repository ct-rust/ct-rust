//! Classic CT test file sets. Only the built-in phantom can be written here.
use crate::{
    CLASSIC, Error, Result,
    media::DIRECTORY,
    write::{EXPLICIT, Writer, tag, uid},
};
use std::{fs, path::Path};
use time::OffsetDateTime;

const NAME: &str = "SYNTHETIC^PHANTOM";
const ID: &str = "CTFAKE";
const DESCRIPTION: &str = "Synthetic CT phantom for testing";

struct Study {
    study: String,
    series: String,
    frame: String,
    date: String,
    time: String,
}

impl Study {
    fn new() -> Result<Self> {
        let now = OffsetDateTime::now_utc();
        Ok(Self {
            study: uid()?,
            series: uid()?,
            frame: uid()?,
            date: format!("{:04}{:02}{:02}", now.year(), now.month() as u8, now.day()),
            time: format!("{:02}{:02}{:02}", now.hour(), now.minute(), now.second()),
        })
    }

    fn image(
        &self,
        instance: &str,
        z: usize,
        width: usize,
        height: usize,
        pixels: &[f32],
    ) -> Writer {
        let mut out = Writer::part10(CLASSIC, instance);
        out.text(0x00080008, "CS", r"DERIVED\SECONDARY\AXIAL");
        out.text(0x00080016, "UI", CLASSIC);
        out.text(0x00080018, "UI", instance);
        out.text(0x0008001c, "CS", "YES");
        out.text(0x00080020, "DA", &self.date);
        out.text(0x00080023, "DA", &self.date);
        out.text(0x00080030, "TM", &self.time);
        out.text(0x00080033, "TM", &self.time);
        out.text(0x00080050, "SH", "");
        out.text(0x00080060, "CS", "CT");
        out.text(0x00080070, "LO", "CT Rust");
        out.text(0x00080090, "PN", "");
        out.text(0x00080201, "SH", "+0000");
        out.text(0x00081030, "LO", DESCRIPTION);
        out.text(0x0008103e, "LO", DESCRIPTION);
        out.text(0x00081090, "LO", "ct-fake");
        out.text(0x00100010, "PN", NAME);
        out.text(0x00100020, "LO", ID);
        out.text(0x00100030, "DA", "");
        out.text(0x00100040, "CS", "");
        out.text(0x00180050, "DS", "1");
        out.text(0x00180060, "DS", "");
        out.text(0x00181020, "LO", env!("CARGO_PKG_VERSION"));
        out.text(0x00185100, "CS", "");
        out.text(0x0020000d, "UI", &self.study);
        out.text(0x0020000e, "UI", &self.series);
        out.text(0x00200010, "SH", "1");
        out.text(0x00200011, "IS", "1");
        out.text(0x00200012, "IS", "");
        out.text(0x00200013, "IS", &(z + 1).to_string());
        // The phantom is an identity RAS grid. DICOM uses LPS coordinates.
        out.ds(0x00200032, &[0., 0., z as f64]);
        out.ds(0x00200037, &[-1., 0., 0., 0., -1., 0.]);
        out.text(0x00200052, "UI", &self.frame);
        out.text(0x00201040, "LO", "");
        out.us(0x00280002, 1);
        out.text(0x00280004, "CS", "MONOCHROME2");
        out.us(0x00280010, height as u16);
        out.us(0x00280011, width as u16);
        out.text(0x00280030, "DS", r"1\1");
        out.us(0x00280100, 16);
        out.us(0x00280101, 16);
        out.us(0x00280102, 15);
        out.us(0x00280103, 1);
        out.text(0x00281052, "DS", "0");
        out.text(0x00281053, "DS", "1");
        out.text(0x00281054, "LO", "HU");
        out.text(0x00282110, "CS", "00");
        // ct_fake produces integral values in the signed 16-bit range.
        out.header(0x7fe00010, "OW", pixels.len() * 2);
        out.0.reserve(pixels.len() * 2);
        out.0
            .extend(pixels.iter().flat_map(|&v| (v as i16).to_le_bytes()));
        out
    }

    fn directory(&self, instances: &[String]) -> Result<Writer> {
        let mut out = Writer::part10(DIRECTORY, &uid()?);
        out.text(0x00041130, "CS", ID);
        let first = placeholder(&mut out, 0x00041200);
        let last = placeholder(&mut out, 0x00041202);
        out.us(0x00041212, 0);
        out.header(0x00041220, "SQ", 0);
        let start = out.0.len();
        // One patient, one study, one series, then an IMAGE sibling chain.
        patch(&mut out, first, start);
        patch(&mut out, last, start);
        let patient = record(&mut out, "PATIENT", |w| {
            w.text(0x00100010, "PN", NAME);
            w.text(0x00100020, "LO", ID);
        });
        let study = record(&mut out, "STUDY", |w| {
            w.text(0x00080020, "DA", &self.date);
            w.text(0x00080030, "TM", &self.time);
            w.text(0x00080050, "SH", "");
            w.text(0x00081030, "LO", DESCRIPTION);
            w.text(0x0020000d, "UI", &self.study);
            w.text(0x00200010, "SH", "1");
        });
        let series = record(&mut out, "SERIES", |w| {
            w.text(0x00080060, "CS", "CT");
            w.text(0x0020000e, "UI", &self.series);
            w.text(0x00200011, "IS", "1");
        });
        patch(&mut out, patient.child, study.start);
        patch(&mut out, study.child, series.start);
        let mut link = series.child;
        for (z, instance) in instances.iter().enumerate() {
            let image = record(&mut out, "IMAGE", |w| {
                w.text(0x00041500, "CS", &format!(r"CT\{}", filename(z)));
                w.text(0x00041510, "UI", CLASSIC);
                w.text(0x00041511, "UI", instance);
                w.text(0x00041512, "UI", EXPLICIT);
                w.text(0x00200013, "IS", &(z + 1).to_string());
            });
            patch(&mut out, link, image.start);
            link = image.next;
        }
        let size = out.0.len() - start;
        patch(&mut out, start - 4, size);
        Ok(out)
    }
}

fn filename(z: usize) -> String {
    format!("IM{:06}", z + 1)
}

// All offsets are absolute file positions. The record limit and bounded
// values above keep the entire directory well below the 32-bit UL limit.
fn placeholder(w: &mut Writer, t: u32) -> usize {
    w.field(t, "UL", &[0; 4]);
    w.0.len() - 4
}
fn patch(w: &mut Writer, at: usize, value: usize) {
    w.0[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

struct Record {
    start: usize,
    next: usize,
    child: usize,
}

fn record(w: &mut Writer, kind: &str, keys: impl FnOnce(&mut Writer)) -> Record {
    let start = w.0.len();
    w.0.extend(tag(0xfffee000));
    w.0.extend([0; 4]);
    let next = placeholder(w, 0x00041400);
    w.us(0x00041410, 0xffff);
    let child = placeholder(w, 0x00041420);
    w.text(0x00041430, "CS", kind);
    keys(w);
    let len = w.0.len() - start - 8;
    patch(w, start + 4, len);
    Record { start, next, child }
}

/// Generate a classic CT series in a new directory with a DICOMDIR index.
/// The seed controls pixel values. UIDs and creation timestamps are fresh.
/// The index permits at most 32,764 slices plus three parent records.
///
/// ```
/// let tmp = tempfile::tempdir()?;
/// let study = tmp.path().join("study");
/// ct_dicom::write_phantom(&study, [32, 24, 5], 42)?;
/// let volume = ct_dicom::read(study.join("DICOMDIR"))?;
/// assert_eq!(volume.shape(), [32, 24, 5]);
/// # Ok::<(), ct_dicom::Error>(())
/// ```
pub fn write_phantom(directory: impl AsRef<Path>, shape: [usize; 3], seed: u64) -> Result<()> {
    let dest = directory.as_ref();
    let [width, height, depth] = shape;
    if depth > 32764 {
        return Err(Error::Size);
    }
    if dest.try_exists()? {
        return Err(Error::Exists);
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let staged = tempfile::tempdir_in(parent)?;
    let files = staged.path().join("CT");
    fs::create_dir(&files)?;
    let phantom = ct_fake::phantom(shape, seed).map_err(|_| Error::Size)?;
    let study = Study::new()?;
    let mut instances = Vec::with_capacity(depth);
    for (z, pixels) in phantom.voxels().chunks_exact(width * height).enumerate() {
        let instance = uid()?;
        let slice = study.image(&instance, z, width, height, pixels);
        fs::write(files.join(filename(z)), slice.0)?;
        instances.push(instance);
    }
    let index = staged.path().join("DICOMDIR");
    fs::write(&index, study.directory(&instances)?.0)?;
    // Reserve the destination without replacing even an existing empty
    // directory. Publish the index only once the entire series is in place.
    fs::create_dir(dest).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            Error::Exists
        } else {
            Error::Io
        }
    })?;
    if fs::rename(&files, dest.join("CT")).is_err() {
        let _ = fs::remove_dir(dest);
        return Err(Error::Io);
    }
    if fs::rename(index, dest.join("DICOMDIR")).is_err() {
        let _ = fs::rename(dest.join("CT"), files);
        let _ = fs::remove_dir(dest);
        return Err(Error::Io);
    }
    Ok(())
}
