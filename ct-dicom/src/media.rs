//! Bounded directory traversal and explicit DICOMDIR file-set reads.
use crate::{CLASSIC, Dataset, ENHANCED, Error, Result, Syntax, read_file};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

pub(super) const DIRECTORY: &str = "1.2.840.10008.1.3.10";

fn link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Reparse points include directory junctions as well as symlinks.
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.is_symlink()
}

pub(super) fn visit(
    path: &Path,
    recursive: bool,
    mut add: impl FnMut(Dataset<'_>, Syntax) -> Result<()>,
) -> Result<()> {
    if path.is_file() {
        let bytes = read_file(path)?;
        let (d, syntax) = Dataset::parse(&bytes)?;
        if d.uid(0x00020002)? == DIRECTORY {
            // Only explicitly named DICOMDIR inputs may open referenced files.
            if !path
                .file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case("DICOMDIR"))
                || syntax != Syntax::Explicit
                || link(&fs::symlink_metadata(path)?)
            {
                return Err(Error::Directory);
            }
            let root = path.parent().ok_or(Error::Directory)?;
            return from_index(root, &d, &mut add);
        }
        return add(d, syntax);
    }
    if !path.is_dir() {
        return Err(Error::Io);
    }
    let mut remaining = 131_072usize;
    let mut dirs = vec![(fs::read_dir(path)?, 0)];
    while let Some((entries, depth)) = dirs.last_mut() {
        let Some(entry) = entries.next() else {
            dirs.pop();
            continue;
        };
        let entry = entry?;
        if recursive {
            remaining = remaining.checked_sub(1).ok_or(Error::Size)?;
        }
        let metadata = entry.metadata()?;
        if link(&metadata) {
            continue;
        }
        if metadata.is_dir() && recursive {
            let child_depth = *depth + 1;
            if child_depth > 32 {
                return Err(Error::Size);
            }
            dirs.push((fs::read_dir(entry.path())?, child_depth));
        } else if metadata.is_file() {
            let bytes = read_file(&entry.path())?;
            let (d, syntax) = Dataset::parse(&bytes)?;
            if d.uid(0x00020002)? == DIRECTORY {
                return Err(Error::DirectoryInput);
            }
            add(d, syntax)?;
        }
    }
    Ok(())
}

fn offset(d: &Dataset<'_>, tag: u32) -> Result<usize> {
    let raw = d
        .bytes(tag, b"UL")?
        .try_into()
        .map_err(|_| Error::Directory)?;
    Ok(u32::from_le_bytes(raw) as usize)
}

// PS3.10 sections 8.2 and 8.5. Validate the complete ID before file access.
fn file_id(raw: &[u8]) -> Result<&str> {
    let id =
        std::str::from_utf8(raw.strip_suffix(b" ").unwrap_or(raw)).map_err(|_| Error::Directory)?;
    for (i, name) in id.split('\\').enumerate() {
        if i >= 8
            || !(1..=8).contains(&name.len())
            || !name
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
        {
            return Err(Error::Directory);
        }
    }
    Ok(id)
}

// Reject links in every component, including the final file.
fn file_path(root: &Path, id: &str) -> Result<PathBuf> {
    let mut path = root.to_owned();
    let mut parts = id.split('\\').peekable();
    while let Some(name) = parts.next() {
        path.push(name);
        let meta = fs::symlink_metadata(&path)?;
        let valid = if parts.peek().is_some() {
            meta.is_dir()
        } else {
            meta.is_file()
        };
        if link(&meta) || !valid {
            return Err(Error::Directory);
        }
    }
    Ok(path)
}

#[derive(Clone, Copy)]
enum Parent<'a> {
    Root,
    Patient,
    Study(&'a str),
    Series(&'a str, &'a str),
    Other,
}

// Follow the linked entities rather than relying on physical item order.
// Removing each offset as it is visited rejects cycles and shared records.
fn from_index(
    root: &Path,
    index: &Dataset<'_>,
    add: &mut impl FnMut(Dataset<'_>, Syntax) -> Result<()>,
) -> Result<()> {
    index.uid(0x00020003)?;
    if index.number(0x00041212)? != 0 {
        return Err(Error::Directory);
    }
    let first = offset(index, 0x00041200)?;
    let last = offset(index, 0x00041202)?;
    let mut records: HashMap<_, _> = index
        .items(0x00041220)?
        .iter()
        .map(|r| (r.item_offset, r))
        .collect();
    let mut stack = vec![(first, Parent::Root)];
    let mut seen = HashSet::new();
    let mut last_root = 0;
    while let Some((pos, parent)) = stack.pop() {
        if pos == 0 {
            continue;
        }
        let record = records.remove(&pos).ok_or(Error::Directory)?;
        if record.number(0x00041410)? == 0 {
            return Err(Error::Directory);
        }
        if matches!(parent, Parent::Root) {
            last_root = pos;
        }
        let kind = record.text(0x00041430, b"CS")?;
        let next = offset(record, 0x00041400)?;
        let child = offset(record, 0x00041420)?;
        if next != 0 {
            stack.push((next, parent));
        }
        if child != 0 {
            let context = match (parent, kind) {
                (Parent::Root, "PATIENT") => Parent::Patient,
                (Parent::Patient, "STUDY") => Parent::Study(record.uid(0x0020000d)?),
                (Parent::Study(study), "SERIES") => Parent::Series(study, record.uid(0x0020000e)?),
                _ => Parent::Other,
            };
            stack.push((child, context));
        }
        if !record.has(0x00041500) {
            if kind == "IMAGE"
                || [0x00041510, 0x00041511, 0x00041512]
                    .iter()
                    .any(|&t| record.has(t))
            {
                return Err(Error::Directory);
            }
            continue;
        }
        let id = file_id(record.bytes(0x00041500, b"CS")?)?;
        if !seen.insert(id) {
            return Err(Error::Directory);
        }
        let class = record.uid(0x00041510)?;
        if !matches!(class, CLASSIC | ENHANCED) {
            continue;
        }
        let Parent::Series(study, series) = parent else {
            return Err(Error::Directory);
        };
        if kind != "IMAGE" {
            return Err(Error::Directory);
        }
        let bytes = read_file(&file_path(root, id)?)?;
        let (d, syntax) = Dataset::parse(&bytes)?;
        let instance = record.uid(0x00041511)?;
        if d.uid(0x00020002)? != class
            || d.uid(0x00080016)? != class
            || d.uid(0x00020003)? != instance
            || d.uid(0x00080018)? != instance
            || d.uid(0x00020010)? != record.uid(0x00041512)?
            || d.uid(0x0020000d)? != study
            || d.uid(0x0020000e)? != series
        {
            return Err(Error::Directory);
        }
        add(d, syntax)?;
    }
    if !records.is_empty() || last_root != last {
        return Err(Error::Directory);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_id_components_and_padding() {
        assert_eq!(file_id(br"CT_1\IMG2 "), Ok(r"CT_1\IMG2"));
        assert!(file_id(br"A\B\C\D\E\F\G\12345678").is_ok());
        for id in [
            "",
            " ",
            "A  ",
            " A",
            "a",
            "A.B",
            "A/B",
            r"A\\B",
            r"..\B",
            r"\B",
            "A\\",
            "123456789",
            r"A\B\C\D\E\F\G\H\I",
        ] {
            assert_eq!(file_id(id.as_bytes()), Err(Error::Directory));
        }
    }
}
