//! CT volume tools with optional DICOM CT import, binary SEG reading and writing, NIfTI, processing, synthetic data and CLI features.
//! Enable both `dicom` and `fake` for `ct::dicom::write_phantom`.
//!
//! For a smaller library build, disable defaults and enable just the features you use.
//! ```
//! # #[cfg(all(feature = "fake", feature = "process"))] {
//! let mut volume = ct::fake::phantom([32, 32, 16], 7)?;
//! ct::process::normalize(&mut volume)?;
//! assert_eq!(ct::process::stats(&volume)?.max, 1.0);
//! # }
//! # Ok::<(), ct::Error>(())
//! ```
#[cfg(feature = "cli")]
pub use ct_cli as cli;
pub use ct_core::*;
#[cfg(feature = "dicom")]
pub use ct_dicom as dicom;
#[cfg(feature = "fake")]
pub use ct_fake as fake;
#[cfg(feature = "nifti")]
pub use ct_nifti as nifti;
#[cfg(feature = "process")]
pub use ct_process as process;
