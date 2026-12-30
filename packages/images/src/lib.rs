//! Explicit image slots with exact lengths. All input buffers remain caller owned.
mod archive;
mod image_set;
pub use archive::{MAX_ZIP_BYTES, decode_vbf_zip};
pub use image_set::{
    BOOT_ROM_SIZE, BOOT_WINDOW_BASE, BOOT_WINDOW_SIZE, Boot, CHIP_SIZE, DATA_FLASH_SIZE, DATA_SIZE,
    Encoding, ImageError, ImageSet, PBL_SIZE, PROGRAM_SIZE, Slot,
};
mod compression;
mod forscan;
mod vbf;
pub use forscan::as_built;
pub use vbf::{MAX_BYTES, crc32, decode_vbf};
