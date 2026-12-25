//! Bytes on their way between the page and the disk. They travel in pieces, because the web view
//! hands every request and answer over on the main thread, where it blocks the window: 100 MB at
//! once took a second in each direction.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;

use crate::error::{Code, FileError};
use crate::files::MAX_FILE_BYTES;

/// Keeps the window blocked for less than 50 ms. The page sends pieces of the same size.
const PIECE_BYTES: usize = 2 * 1024 * 1024;

/// By window label and number of the transfer.
type Blocks = HashMap<(String, u32), Vec<u8>>;

#[derive(Default)]
pub struct Transfers {
    /// Numbered by the page.
    to_disk: Mutex<Blocks>,
    to_page: Mutex<(u32, Blocks)>,
}

/// Bytes that wait for the page to fetch them.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Parcel {
    number: u32,
    size: usize,
}

impl Transfers {
    /// Takes over a piece of what the page wants to save.
    pub fn add(
        &self,
        window: &str,
        number: u32,
        offset: usize,
        piece: &[u8],
    ) -> Result<(), FileError> {
        let key = (window.to_owned(), number);
        let mut blocks = lock(&self.to_disk);
        let bytes = blocks.entry(key.clone()).or_default();
        if offset > bytes.len() {
            return Err(FileError::new(Code::Failed, "a piece is missing"));
        }
        // A piece whose answer got lost is sent again.
        bytes.truncate(offset);
        let is_too_large = (offset + piece.len()) as u64 > MAX_FILE_BYTES;
        if is_too_large || bytes.try_reserve(piece.len()).is_err() {
            blocks.remove(&key);
            return Err(FileError::new(Code::TooLarge, "too many bytes to save"));
        }
        bytes.extend_from_slice(piece);
        Ok(())
    }

    /// Everything the page has sent under this number; it can be taken once.
    pub fn take(&self, window: &str, number: u32) -> Result<Vec<u8>, FileError> {
        let bytes = lock(&self.to_disk).remove(&(window.to_owned(), number));
        bytes.ok_or_else(|| unknown(number))
    }

    pub fn offer(&self, window: &str, bytes: Vec<u8>) -> Parcel {
        let mut to_page = lock(&self.to_page);
        let (last, blocks) = &mut *to_page;
        *last = last.wrapping_add(1);
        let parcel = Parcel {
            number: *last,
            size: bytes.len(),
        };
        // Nobody fetches a piece of nothing, so it would stay for ever.
        if !bytes.is_empty() {
            blocks.insert((window.to_owned(), parcel.number), bytes);
        }
        parcel
    }

    /// The bytes are forgotten with their last piece.
    pub fn piece(&self, window: &str, number: u32, offset: usize) -> Result<Vec<u8>, FileError> {
        let key = (window.to_owned(), number);
        let mut to_page = lock(&self.to_page);
        let (_, blocks) = &mut *to_page;
        let rest = blocks
            .get(&key)
            .and_then(|bytes| bytes.get(offset..))
            .ok_or_else(|| unknown(number))?;
        let piece = rest.get(..PIECE_BYTES).unwrap_or(rest).to_owned();
        if piece.len() == rest.len() {
            blocks.remove(&key);
        }
        Ok(piece)
    }

    /// The page is gone and will not finish what it began.
    pub fn forget(&self, window: &str) {
        lock(&self.to_disk).retain(|(owner, _), _| owner != window);
        lock(&self.to_page)
            .1
            .retain(|(owner, _), _| owner != window);
    }
}

fn unknown(number: u32) -> FileError {
    FileError::new(Code::Failed, format!("no transfer {number}"))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sent_pieces_become_one_block_that_can_be_taken_once() {
        let transfers = Transfers::default();
        transfers.add("main", 1, 0, b"abc").unwrap();
        transfers.add("main", 2, 0, b"").unwrap();
        transfers.add("main", 1, 3, b"def").unwrap();
        transfers.add("main", 1, 3, b"def").unwrap();
        assert!(transfers.add("main", 1, 7, b"h").is_err());
        assert_eq!(transfers.take("main", 1).unwrap(), b"abcdef");
        assert_eq!(transfers.take("main", 2).unwrap(), b"");
        assert_eq!(transfers.take("main", 1).unwrap_err().code, Code::Failed);
    }

    #[test]
    fn a_large_block_is_fetched_in_pieces_and_then_forgotten() {
        let transfers = Transfers::default();
        let bytes: Vec<u8> = (0..PIECE_BYTES + 3).map(|n| (n % 251) as u8).collect();
        let parcel = transfers.offer("main", bytes.clone());
        assert_eq!(parcel.size, bytes.len());
        let mut fetched = Vec::new();
        while fetched.len() < parcel.size {
            let piece = transfers.piece("main", parcel.number, fetched.len());
            fetched.extend(piece.unwrap());
        }
        assert_eq!(fetched, bytes);
        assert!(transfers.piece("main", parcel.number, 0).is_err());
        assert_eq!(transfers.offer("main", Vec::new()).size, 0);
        assert!(lock(&transfers.to_page).1.is_empty());
    }

    #[test]
    fn windows_do_not_mix_and_a_closed_one_leaves_nothing() {
        let transfers = Transfers::default();
        transfers.add("main", 1, 0, b"a").unwrap();
        transfers.add("second", 1, 0, b"b").unwrap();
        let parcel = transfers.offer("main", b"c".to_vec());
        assert!(transfers.piece("second", parcel.number, 0).is_err());
        transfers.forget("main");
        assert!(transfers.take("main", 1).is_err());
        assert!(transfers.piece("main", parcel.number, 0).is_err());
        assert_eq!(transfers.take("second", 1).unwrap(), b"b");
    }
}
