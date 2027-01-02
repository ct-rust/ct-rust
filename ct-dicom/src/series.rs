//! CT series discovery and explicit selection without disclosing UIDs.
use crate::{
    CLASSIC, Dataset, ENHANCED, Error, Result, Source, decode, dimensions, media::visit, read_file,
    stack,
};
use ct_core::{Volume, voxel_count};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};

/// Choose the source CT series. Unfiltered reads require a dedicated directory.
#[derive(Clone, Copy, Default)]
pub enum SeriesSelector<'a> {
    #[default]
    Strict,
    /// Select a Series Number only if it identifies one series in the source.
    Number(i32),
    /// Use the series of this CT instance. Its SOP instance must be present.
    FromFile(&'a Path),
}

/// Read from a single file, a DICOMDIR, or a directory of DICOM files.
/// Directory traversal is shallow by default.
#[derive(Clone, Copy, Default)]
pub struct SeriesReader<'a> {
    pub selector: SeriesSelector<'a>,
    pub recursive: bool,
}

/// Summary of declared CT dimensions. Discovery does not decode pixels or
/// certify that the frames form a regular volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeriesInfo {
    pub number: Option<i32>,
    pub unique_number: bool,
    pub enhanced: bool,
    pub files: usize,
    /// Columns, rows and total declared frames.
    pub shape: [usize; 3],
}

struct Header<'a> {
    series: &'a str,
    study: &'a str,
    frame_of_reference: &'a str,
    instance: &'a str,
    number: Option<i32>,
    enhanced: bool,
    shape: [usize; 3],
}

fn header<'a>(d: &Dataset<'a>) -> Result<Option<Header<'a>>> {
    let class = d.uid(0x00080016)?;
    if d.uid(0x00020002)? != class {
        return Err(Error::Malformed);
    }
    if !matches!(class, CLASSIC | ENHANCED) {
        return Ok(None);
    }
    let instance = d.uid(0x00080018)?;
    if d.uid(0x00020003)? != instance || d.text(0x00080060, b"CS")? != "CT" {
        return Err(Error::Series);
    }
    let number = if d.has(0x00200011) && !d.bytes(0x00200011, b"IS")?.is_empty() {
        Some(
            d.text(0x00200011, b"IS")?
                .parse()
                .map_err(|_| Error::Malformed)?,
        )
    } else {
        None
    };
    let enhanced = class == ENHANCED;
    let shape = dimensions(d, enhanced)?;
    voxel_count(shape).map_err(|_| Error::Size)?;
    Ok(Some(Header {
        series: d.uid(0x0020000e)?,
        study: d.uid(0x0020000d)?,
        frame_of_reference: d.uid(0x00200052)?,
        instance,
        number,
        enhanced,
        shape,
    }))
}

struct Group {
    study: String,
    frame_of_reference: String,
    info: SeriesInfo,
}

#[derive(Default)]
struct Index {
    groups: BTreeMap<String, Group>,
    instances: HashSet<String>,
}

impl Index {
    fn record(&mut self, h: &Header<'_>) -> Result<()> {
        if self.instances.len() >= 65_536 {
            return Err(Error::Size);
        }
        if !self.instances.insert(h.instance.to_owned()) {
            return Err(Error::Series);
        }
        let [width, height, frames] = h.shape;
        let group = self
            .groups
            .entry(h.series.to_owned())
            .or_insert_with(|| Group {
                study: h.study.to_owned(),
                frame_of_reference: h.frame_of_reference.to_owned(),
                info: SeriesInfo {
                    number: h.number,
                    unique_number: false,
                    enhanced: h.enhanced,
                    files: 0,
                    shape: [width, height, 0],
                },
            });
        let info = &mut group.info;
        if group.study != h.study
            || group.frame_of_reference != h.frame_of_reference
            || info.number != h.number
            || info.enhanced != h.enhanced
            || info.shape[..2] != h.shape[..2]
        {
            return Err(Error::Series);
        }
        info.files += 1;
        info.shape[2] += frames;
        Ok(())
    }
}

/// Group classic and Enhanced CT files by Series Instance UID. Other
/// parseable SOP classes are ignored. Missing numbers sort last. No UIDs,
/// paths or descriptive text are returned.
pub fn list_series(path: impl AsRef<Path>) -> Result<Vec<SeriesInfo>> {
    inventory(path.as_ref(), false)
}

/// As [list_series], including regular files in nested directories.
/// Symbolic links inside the directory tree are skipped.
pub fn list_series_recursive(path: impl AsRef<Path>) -> Result<Vec<SeriesInfo>> {
    inventory(path.as_ref(), true)
}

fn inventory(path: &Path, recursive: bool) -> Result<Vec<SeriesInfo>> {
    let mut index = Index::default();
    visit(path, recursive, |d, _| {
        if let Some(h) = header(&d)? {
            index.record(&h)?;
        }
        Ok(())
    })?;
    let mut counts = HashMap::<i32, usize>::new();
    let mut records: Vec<_> = index.groups.into_values().map(|g| g.info).collect();
    for number in records.iter().filter_map(|s| s.number) {
        *counts.entry(number).or_default() += 1;
    }
    for info in &mut records {
        info.unique_number = info.number.is_some_and(|n| counts[&n] == 1);
    }
    records.sort_by_key(|s| (s.number.is_none(), s.number));
    Ok(records)
}

impl<'a> SeriesSelector<'a> {
    /// Configure whether directory inputs include nested regular files.
    pub fn reader(self, recursive: bool) -> SeriesReader<'a> {
        SeriesReader {
            selector: self,
            recursive,
        }
    }

    /// Import from a file, a DICOMDIR or a single directory level.
    pub fn read(self, path: impl AsRef<Path>) -> Result<Volume> {
        self.reader(false).read(path)
    }
}

impl SeriesReader<'_> {
    /// Import the selected CT series, validating its pixels and geometry.
    pub fn read(self, path: impl AsRef<Path>) -> Result<Volume> {
        Ok(self.load(path.as_ref())?.volume)
    }

    pub(crate) fn load(self, path: &Path) -> Result<Source> {
        let member = if let SeriesSelector::FromFile(file) = self.selector {
            if !file.is_file() {
                return Err(Error::Io);
            }
            let bytes = read_file(file)?;
            let (d, _) = Dataset::parse(&bytes)?;
            let h = header(&d)?.ok_or(Error::SeriesNotFound)?;
            Some((
                h.series.to_owned(),
                h.study.to_owned(),
                h.instance.to_owned(),
            ))
        } else {
            None
        };
        let mut index = Index::default();
        let mut found_member = false;
        let mut slices = Vec::new();
        let mut total = 0usize;
        let strict = matches!(self.selector, SeriesSelector::Strict);
        visit(path, self.recursive, |d, syntax| {
            if !strict {
                let Some(h) = header(&d)? else { return Ok(()) };
                index.record(&h)?;
                if let Some((series, study, instance)) = &member {
                    if h.series != series || h.study != study {
                        return Ok(());
                    }
                    found_member |= h.instance == instance;
                } else if let SeriesSelector::Number(n) = self.selector {
                    if h.number != Some(n) {
                        return Ok(());
                    }
                    if slices
                        .first()
                        .is_some_and(|s: &crate::Slice| s.series[1] != h.series)
                    {
                        return Err(Error::AmbiguousSeries);
                    }
                }
            }
            if slices.len() >= 32767 {
                return Err(Error::Size);
            }
            let batch = decode(d, syntax, ct_core::MAX_VOXELS - total)?;
            if batch.len() + slices.len() > 32767 {
                return Err(Error::Size);
            }
            total += batch.iter().map(|s| s.pixels.len()).sum::<usize>();
            slices.extend(batch);
            Ok(())
        })?;
        if (member.is_some() && !found_member) || (!strict && slices.is_empty()) {
            return Err(Error::SeriesNotFound);
        }
        stack(slices)
    }
}
