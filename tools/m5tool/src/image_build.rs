//! Boot image v0 builder.
//!
//! Builds a complete Android boot image v0 from:
//!   - Loader binary (compiled C/ASM from shim/bach2/)
//!   - XNU kernel Mach-O
//!   - ADT binary
//!   - Cmdline string
//!
//! Output: gzip(Image) wrapped in Android boot v0 header.
//!
//! Image layout:
//!   [0x0000, 0x0800)  boot_img_hdr_v0
//!   [0x0800, ...)     gzip(flat arm64 Image)
//! flat Image:
//!   [0x000000, 0x080000)  loader (linked at 0x480000)
//!   [0x080000, ...)       SWEETXNU payload (at 0x500000)

use anyhow::{bail, Context, Result};
use flate2::write::GzEncoder;
use flate2::Compression;
use std::io::Write;
use std::path::Path;

use crate::image::{
    ANDROID_MAGIC, LOADER_BASE, PAYLOAD_OFF_IN_IMAGE, XNU_MEM_SIZE, XNU_PHYS_BASE,
};
use crate::macho::MachO;
use crate::payload::build_payload;

/// Build options for the image build command.
pub struct BuildOptions {
    /// Path to the compiled loader binary (shim/bach2/outxnu/loader.bin)
    pub loader: std::path::PathBuf,
    /// Path to the XNU kernel Mach-O file
    pub kernel: std::path::PathBuf,
    /// Path to the ADT binary
    pub adt: std::path::PathBuf,
    /// Boot command line string
    pub cmdline: String,
    /// Output path for the boot image
    pub output: std::path::PathBuf,
}

/// Partition size limits (from image.rs)
pub const P30_MAX_IMAGE_BYTES: u64 = 25_165_824; // 24 MiB
pub const P27_MAX_IMAGE_BYTES: u64 = 20_971_008; // 20,971,008

/// Build a complete Android boot image v0.
pub fn build_image(opts: &BuildOptions) -> Result<()> {
    // 1. Read input files
    let loader_data = std::fs::read(&opts.loader)
        .with_context(|| format!("reading loader: {}", opts.loader.display()))?;
    let kernel_data = std::fs::read(&opts.kernel)
        .with_context(|| format!("reading kernel: {}", opts.kernel.display()))?;
    let adt_data = std::fs::read(&opts.adt)
        .with_context(|| format!("reading ADT: {}", opts.adt.display()))?;

    // 2. Parse Mach-O kernel
    let macho = crate::macho::parse_macho(&kernel_data)?;

    // 3. Build SWEETXNU payload
    let payload = build_payload(&macho, &adt_data, &opts.cmdline, XNU_PHYS_BASE, XNU_MEM_SIZE)?;

    // 4. Build flat Image: loader at 0x480000, payload at 0x500000
    let mut image = Vec::new();

    // Loader data at 0x480000 (image offset 0)
    if loader_data.len() > PAYLOAD_OFF_IN_IMAGE {
        bail!(
            "loader is {} bytes, exceeds {} byte limit to payload address",
            loader_data.len(),
            PAYLOAD_OFF_IN_IMAGE
        );
    }
    image.extend_from_slice(&loader_data);

    // Pad to payload offset
    let payload_off = PAYLOAD_OFF_IN_IMAGE;
    if payload_off > image.len() {
        image.extend_from_slice(&vec![0u8; payload_off - image.len()]);
    }

    // Append payload
    image.extend_from_slice(&payload);

    // Patch pra_payload_size symbol in loader with the total payload region
    // size (including page padding), which is what the verify step checks.
    let payload_len = payload.len() as u64;
    let image_total_unpadded = PAYLOAD_OFF_IN_IMAGE as u64 + payload_len;
    let image_total_padded = (image_total_unpadded + 4095) & !4095;
    let plen = image_total_padded - PAYLOAD_OFF_IN_IMAGE as u64;
    let sentinel: u64 = 0x5041594c4f4144; // "PAYLOAD"
    let mut patched = false;
    for i in (0..image.len() - 8).step_by(8) {
        let val = u64::from_le_bytes(image[i..i + 8].try_into().unwrap());
        if val == sentinel {
            // Patch the payload region size into this location
            for j in 0..8 {
                image[i + j] = (plen >> (j * 8)) as u8;
            }
            patched = true;
            break;
        }
    }
    if !patched {
        bail!("pra_payload_size symbol (0x{:x}) not found in loader; did build-xnu.sh run?", sentinel);
    }

    // Patch ARM64 Image header fields at start of image
    let img_len = image.len() as u64;
    le64_into(&mut image, 8, PAYLOAD_OFF_IN_IMAGE as u64);  // text_offset
    le64_into(&mut image, 16, img_len);          // image_size
    le64_into(&mut image, 24, 0x0a);                        // flags: LE, 4K pages
    eprintln!("DEBUG: image[8..16] = {:02x?}", &image[8..16]);
    eprintln!("DEBUG: image[16..24] = {:02x?}", &image[16..24]);
    eprintln!("DEBUG: image[24..32] = {:02x?}", &image[24..32]);

    // 5. Pad image to page alignment
    let image_size = (image.len() + 4095) & !4095;
    image.extend_from_slice(&vec![0u8; image_size - image.len()]);

    // 6. Gzip compress
    let mut gz = GzEncoder::new(Vec::new(), Compression::new(9));
    gz.write_all(&image)?;
    let gz = gz.finish()?;

    // 7. Build Android boot v0 header
    let mut hdr = vec![0u8; 2048];
    hdr[0..8].copy_from_slice(ANDROID_MAGIC);

    // kernel_size, kernel_addr, ramdisk_size, ramdisk_addr
    le32_into(&mut hdr, 8, gz.len() as u32);
    le32_into(&mut hdr, 12, LOADER_BASE as u32);
    le32_into(&mut hdr, 16, 0);
    le32_into(&mut hdr, 20, 0x0800_0000);

    // second_size, second_addr, tags_addr
    le32_into(&mut hdr, 24, 0);
    le32_into(&mut hdr, 28, 0x0130_0000);
    le32_into(&mut hdr, 32, 0x07e0_0000);

    // page_size, header_version, os_version
    le32_into(&mut hdr, 36, 2048);
    le32_into(&mut hdr, 40, 0);
    le32_into(&mut hdr, 44, 0x1000_0137);

    // name (16 bytes, offset 48) - leave as zeros

    // cmdline (512 bytes, offset 64)
    let cmdline_bytes = opts.cmdline.as_bytes();
    if cmdline_bytes.len() > 512 {
        bail!("cmdline too long: {} bytes (max 512)", cmdline_bytes.len());
    }
    hdr[64..64 + cmdline_bytes.len()].copy_from_slice(cmdline_bytes);

    // id (32 bytes, offset 576) - leave as zeros
    // extra (1024 bytes, offset 608) - leave as zeros

    // 8. Assemble final image: header + gzip
    let mut boot_img = hdr;
    boot_img.extend_from_slice(&gz);

    // Pad to page alignment
    let boot_size = (boot_img.len() + 4095) & !4095;
    boot_img.extend_from_slice(&vec![0u8; boot_size - boot_img.len()]);

    // 9. Write output
    std::fs::write(&opts.output, &boot_img)?;

    println!("loader    : {} bytes", loader_data.len());
    println!("payload   : {} bytes", payload.len());
    println!("image     : {:#x} bytes ({} bytes)", image.len(), image.len());
    println!("gzip      : {} bytes", gz.len());
    println!("boot.img  : {} bytes", boot_img.len());
    println!("sha256    : {}", sha256(&boot_img));

    Ok(())
}

fn le32_into(buf: &mut [u8], off: usize, val: u32) {
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

fn le64_into(buf: &mut [u8], off: usize, val: u64) {
    buf[off..off + 8].copy_from_slice(&val.to_le_bytes());
}

fn sha256(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}
