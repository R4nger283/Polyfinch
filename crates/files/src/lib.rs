//! Writing files so that nothing gets lost, for every Polyfinch program that touches the disk:
//! the desktop shell and `polyfinch-cli`. The core stays free of all this.

#![forbid(unsafe_code)]

pub mod disk;
pub mod error;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
