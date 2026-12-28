// SPDX-License-Identifier: MPL-2.0
//! The reader of MaSzyna's text formats (`.scn`, `.scm`, `.inc`, `.ctr`, `.fiz`, `.mmd`, `.mat`, `.t3d`): it takes a text
//! apart into tokens, leaves the comments out, puts the included files in place of their directives, and tells where
//! everything came from. [`Reader`] is the way in; faults of the content go to [`Diagnostics`].
//!
//! The crate does no I/O of its own: files come from [`Files`], random choices from [`RandomSource`].
//!
//! ```
//! use rsz_text::{Diagnostics, MemoryFiles, Reader};
//!
//! let mut files = MemoryFiles::default();
//! files.insert("scenery/main.scn", "range: 250 include lamp.inc 1.5 end // a comment");
//! files.insert("scenery/lamp.inc", "Height: (p1)");
//! let diagnostics = Diagnostics::default();
//! let mut reader = Reader::open(&files, "scenery/", "main.scn", &diagnostics)?;
//! while let Some(token) = reader.token() {
//!     match token.text {
//!         "range:" => assert_eq!(reader.read::<i32>("the range"), Some(250)),
//!         "height:" => assert_eq!(reader.read::<f64>("the height"), Some(1.5)),
//!         other => panic!("{other} at {}", token.location()),
//!     }
//! }
//! assert!(diagnostics.is_empty());
//! # Ok::<(), std::io::Error>(())
//! ```

mod diagnostics;
mod encoding;
mod files;
mod message;
mod reader;
mod scan;
mod value;

pub use diagnostics::{Diagnostic, Diagnostics, Location, Severity};
pub use encoding::{decode, decode_1250, encode_1250};
pub use files::{FileBytes, Files, MemoryFiles, NoFiles};
pub use message::{Message, Phrase};
pub use reader::{
    Include, IncludeAction, MAX_INCLUDED_BYTES, Place, RandomSource, Reader, Rest, Template, Token,
};
pub use scan::{Breaks, Case};
pub use value::{FromToken, Parsed, leading_f64, leading_i64};
