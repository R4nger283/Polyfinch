//! The small part of the ZIP format that a `.polyfinch` file needs: up to 65 535 entries that are
//! stored or deflated, in less than 4 GB. Source: PKWARE's APPNOTE.TXT.
//!
//! Not the `zip` crate: it brings a random number generator, `wasm-bindgen` and system calls for
//! unpacking to the disk along, and the core has to stay free of all three.

use std::borrow::Cow;
use std::collections::BTreeMap;

use miniz_oxide::deflate::compress_to_vec;
use miniz_oxide::inflate::decompress_to_vec_with_limit;

use super::FileError;

const LOCAL_HEADER: &[u8; 4] = b"PK\x03\x04";
const DIRECTORY_ENTRY: &[u8; 4] = b"PK\x01\x02";
const DIRECTORY_END: &[u8; 4] = b"PK\x05\x06";
/// Length of [`DIRECTORY_END`] with its fields, before the comment.
const END_LENGTH: usize = 22;

const STORED: u16 = 0;
const DEFLATED: u16 = 8;

/// Quick rather than small: higher levels take several times longer for a few percent.
const LEVEL: u8 = 1;

#[derive(Default)]
pub(crate) struct ZipWriter {
    bytes: Vec<u8>,
    /// The table of contents, which comes after all entries.
    directory: Vec<u8>,
    count: usize,
}

impl ZipWriter {
    /// `compress` is a waste of time for what is compressed already, such as a PNG.
    pub fn add(&mut self, name: &str, data: &[u8], compress: bool) -> Result<(), FileError> {
        let deflated = compress.then(|| compress_to_vec(data, LEVEL));
        // Compressing can make small entries larger.
        let deflated = deflated.filter(|deflated| deflated.len() < data.len());
        let (method, packed) = match &deflated {
            Some(deflated) => (DEFLATED, &deflated[..]),
            None => (STORED, data),
        };

        let mut fields = Vec::with_capacity(26);
        for value in [20, 0, method, 0, 0x21] {
            // Version 2.0, no flags, and always 1 January 1980: the core has no clock, and the
            // same document gives the same file.
            fields.extend(u16::to_le_bytes(value));
        }
        fields.extend(crc32fast::hash(data).to_le_bytes());
        fields.extend(field32(packed.len())?);
        fields.extend(field32(data.len())?);
        fields.extend(field16(name.len())?);
        fields.extend([0; 2]); // no extra field

        self.directory.extend(DIRECTORY_ENTRY);
        self.directory.extend([20, 0]); // written by version 2.0
        self.directory.extend(&fields);
        self.directory.extend([0; 10]); // no comment, first disk, no attributes
        self.directory.extend(field32(self.bytes.len())?);
        self.directory.extend(name.as_bytes());

        self.bytes.extend(LOCAL_HEADER);
        self.bytes.extend(&fields);
        self.bytes.extend(name.as_bytes());
        self.bytes.extend(packed);
        self.count += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Result<Vec<u8>, FileError> {
        let start = field32(self.bytes.len())?;
        let length = field32(self.directory.len())?;
        let count = field16(self.count)?;
        self.bytes.append(&mut self.directory);
        self.bytes.extend(DIRECTORY_END);
        self.bytes.extend([0; 4]); // the only disk
        self.bytes.extend(count);
        self.bytes.extend(count);
        self.bytes.extend(length);
        self.bytes.extend(start);
        self.bytes.extend([0; 2]); // no comment
        Ok(self.bytes)
    }
}

// The highest values announce the 64-bit variant of the format, which is not written here.

fn field16(value: usize) -> Result<[u8; 2], FileError> {
    let value = u16::try_from(value).ok().filter(|&value| value < u16::MAX);
    Ok(value.ok_or(FileError::TooLarge)?.to_le_bytes())
}

fn field32(value: usize) -> Result<[u8; 4], FileError> {
    let value = u32::try_from(value).ok().filter(|&value| value < u32::MAX);
    Ok(value.ok_or(FileError::TooLarge)?.to_le_bytes())
}

struct Entry {
    encrypted: bool,
    method: u16,
    checksum: u32,
    packed_size: usize,
    size: usize,
    header: usize,
}

/// Trusts nothing in the file: every place and length is checked before it is used.
pub(crate) struct ZipReader<'a> {
    bytes: &'a [u8],
    entries: BTreeMap<&'a [u8], Entry>,
    /// The names as the table of contents lists them.
    order: Vec<&'a [u8]>,
}

impl<'a> ZipReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, FileError> {
        // A file that was cut off begins like an archive but has lost the end of it.
        let not_an_archive = if bytes.starts_with(b"PK") {
            FileError::unreadable("the archive", "its table of contents is missing")
        } else {
            FileError::NotPolyfinch
        };
        let end = find_end(bytes).ok_or(not_an_archive)?;
        let damaged = || FileError::unreadable("the archive", "damaged table of contents");
        let count = u16_at(bytes, end + 10).ok_or_else(damaged)?;
        let mut at = usize_at(bytes, end + 16).ok_or_else(damaged)?;
        let mut entries = BTreeMap::new();
        let mut order = Vec::new();
        for _ in 0..count {
            let (name, entry, next) = directory_entry(bytes, at).ok_or_else(damaged)?;
            if entries.insert(name, entry).is_some() {
                return Err(FileError::unreadable(
                    "the archive",
                    "two parts share one name",
                ));
            }
            order.push(name);
            at = next;
        }
        Ok(Self {
            bytes,
            entries,
            order,
        })
    }

    /// In the order of the file.
    pub fn names(&self) -> impl Iterator<Item = Result<&'a str, FileError>> {
        self.order.iter().map(|name| {
            std::str::from_utf8(name)
                .map_err(|_| FileError::unreadable("the archive", "a name that is no text"))
        })
    }

    /// Name, checksum and unpacked size of every part, sorted by name: the same whatever way the
    /// parts are packed.
    pub fn contents(&self) -> impl Iterator<Item = (&'a [u8], u32, usize)> {
        let entries = self.entries.iter();
        entries.map(|(&name, entry)| (name, entry.checksum, entry.size))
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name.as_bytes())
    }

    /// Refuses more than `limit` bytes before unpacking them.
    pub fn read(&self, name: &str, limit: usize) -> Result<Cow<'a, [u8]>, FileError> {
        let entry = self.entries.get(name.as_bytes());
        let entry = entry.ok_or_else(|| FileError::MissingPart(name.to_owned()))?;
        let damaged = |reason: &str| FileError::unreadable(name, reason);
        if entry.size > limit {
            return Err(FileError::TooLarge);
        }
        if entry.encrypted {
            return Err(damaged("encrypted"));
        }
        let packed = self
            .packed(entry)
            .ok_or_else(|| damaged("not where the table of contents says"))?;
        let data = match entry.method {
            STORED => Cow::Borrowed(packed),
            // Grows with what really comes out, so a wrong size does not reserve memory.
            DEFLATED => decompress_to_vec_with_limit(packed, entry.size)
                .map_err(|_| damaged("cannot be unpacked"))?
                .into(),
            _ => return Err(damaged("unknown way of compressing")),
        };
        if data.len() != entry.size || crc32fast::hash(&data) != entry.checksum {
            return Err(damaged("wrong checksum"));
        }
        Ok(data)
    }

    fn packed(&self, entry: &Entry) -> Option<&'a [u8]> {
        let header = entry.header;
        self.bytes
            .get(header..)?
            .starts_with(LOCAL_HEADER)
            .then_some(())?;
        // The lengths are repeated here because the extra field may differ from the directory.
        let name = usize::from(u16_at(self.bytes, header + 26)?);
        let extra = usize::from(u16_at(self.bytes, header + 28)?);
        let start = header.checked_add(30 + name + extra)?;
        self.bytes.get(start..start.checked_add(entry.packed_size)?)
    }
}

/// The last one, because a comment of up to 65 535 bytes may follow it.
fn find_end(bytes: &[u8]) -> Option<usize> {
    let last = bytes.len().checked_sub(END_LENGTH)?;
    let first = last.saturating_sub(usize::from(u16::MAX));
    (first..=last)
        .rev()
        .find(|&at| bytes[at..].starts_with(DIRECTORY_END))
}

fn directory_entry(bytes: &[u8], at: usize) -> Option<(&[u8], Entry, usize)> {
    bytes
        .get(at..)?
        .starts_with(DIRECTORY_ENTRY)
        .then_some(())?;
    let entry = Entry {
        encrypted: u16_at(bytes, at + 8)? & 1 == 1,
        method: u16_at(bytes, at + 10)?,
        checksum: u32_at(bytes, at + 16)?,
        packed_size: usize_at(bytes, at + 20)?,
        size: usize_at(bytes, at + 24)?,
        header: usize_at(bytes, at + 42)?,
    };
    let [name, extra, comment] = [28, 30, 32].map(|field| u16_at(bytes, at + field));
    let name_start = at + 46;
    let name_end = name_start + usize::from(name?);
    let next = name_end + usize::from(extra?) + usize::from(comment?);
    Some((bytes.get(name_start..name_end)?, entry, next))
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let field = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(field.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let field = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(field.try_into().ok()?))
}

fn usize_at(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32_at(bytes, at)?).ok()
}
