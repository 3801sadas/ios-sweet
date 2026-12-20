//! SWEETXNU v1 payload builder.
//!
//! Payload format (from PRA tools/mkpayload.py):
//!   [0x0000 - 0x0007]  magic "SWEETXNU"
//!   [0x0008 - 0x000B]  version (u32 = 1)
//!   [0x000C - 0x000F]  nsegs (u32)
//!   [0x0010 - 0x0017]  virt_base (u64)
//!   [0x0018 - 0x001F]  entry_va (u64)
//!   [0x0020 - 0x0027]  adt_off (u64)
//!   [0x0028 - 0x002F]  adt_size (u64)
//!   [0x0030 - 0x0037]  kernel_end (u64)
//!   [0x0038 - 0x003F]  phys_base (u64)
//!   [0x0040 - 0x0047]  mem_size (u64)
//!   [0x0048 - 0x02A7]  cmdline (608 bytes, NUL-padded)
//!   [0x02A8 - ...]     segment table (32 bytes per segment)
//!   [aligned]          segment data (16-byte aligned)
//!   [aligned]          ADT data (16-byte aligned)

use anyhow::{bail, Result};

use crate::macho::{MachO, Segment64};

pub const PAYLOAD_MAGIC: &[u8; 8] = b"SWEETXNU";
pub const PAYLOAD_VERSION: u32 = 1;
pub const PAYLOAD_HEADER_SIZE: usize = 0x2a8;
pub const PAYLOAD_SEG_SIZE: usize = 32;
pub const CMDLINE_LEN: usize = 608;
pub const ALIGN: usize = 16;

#[derive(Debug, Clone, Copy)]
pub struct PayloadSeg {
    pub vmaddr: u64,
    pub vmsize: u64,
    pub file_off: u64,
    pub file_size: u64,
}

#[derive(Debug)]
pub struct Payload {
    pub virt_base: u64,
    pub entry_va: u64,
    pub adt_off: u64,
    pub adt_size: u64,
    pub kernel_end_va: u64,
    pub phys_base: u64,
    pub mem_size: u64,
    pub cmdline: [u8; CMDLINE_LEN],
    pub segs: Vec<PayloadSeg>,
    pub adt_data: Vec<u8>,
}

/// Build a SWEETXNU v1 payload from a parsed Mach-O, ADT binary, and cmdline.
/// Build a SWEETXNU v1 payload from a parsed Mach-O, ADT binary, and cmdline.
/// `phys_base` and `mem_size` describe the board's XNU load window (e.g.
/// BACH2: phys_base=0x88000000, mem_size=0x40000000 for the 1 GiB window).
pub fn build_payload(macho: &MachO, adt_data: &[u8], cmdline: &str, phys_base: u64, mem_size: u64) -> Result<Vec<u8>, anyhow::Error> {
    // Collect segments with VM extent (skip vmsize==0 page-zero-style entries)
    let segs: Vec<&Segment64> = macho.segments
        .iter()
        .filter(|s| !s.file_data.is_empty() && s.vmsize > 0)
        .collect();

    // Calculate segment data offsets (16-byte aligned)
    let header_size = PAYLOAD_HEADER_SIZE as u64;
    let segs_table_size = PAYLOAD_SEG_SIZE as u64 * segs.len() as u64;
    let segs_table_start = header_size;
    let segs_table_end = segs_table_start + segs_table_size;

    let mut current_offset = segs_table_end;
    let mut seg_entries: Vec<PayloadSeg> = Vec::with_capacity(segs.len());

    for seg in &segs {
        let aligned_offset = (current_offset + ALIGN as u64 - 1) & !(ALIGN as u64 - 1);
        seg_entries.push(PayloadSeg {
            vmaddr: seg.vmaddr,
            vmsize: seg.vmsize,
            file_off: aligned_offset,
            file_size: seg.file_data.len() as u64,
        });
        current_offset = aligned_offset + seg.file_data.len() as u64;
    }

    // ADT offset (16-byte aligned)
    let adt_off = (current_offset + ALIGN as u64 - 1) & !(ALIGN as u64 - 1);
    let adt_size = adt_data.len() as u64;

    // Calculate kernel_end (max vmaddr + vmsize across all segments, aligned)
    let mut kernel_end_va = 0u64;
    for seg in &segs {
        let seg_end = seg.vmaddr + seg.vmsize;
        if seg_end > kernel_end_va {
            kernel_end_va = seg_end;
        }
    }
    kernel_end_va = (kernel_end_va + ALIGN as u64 - 1) & !(ALIGN as u64 - 1);

    // Build payload
    let mut payload = Vec::new();

    // Header (0x2a8 bytes)
    payload.extend_from_slice(PAYLOAD_MAGIC);
    payload.extend_from_slice(&PAYLOAD_VERSION.to_le_bytes());
    payload.extend_from_slice(&(segs.len() as u32).to_le_bytes());
    payload.extend_from_slice(&macho.virt_base.to_le_bytes());
    payload.extend_from_slice(&macho.entry_va.to_le_bytes());
    payload.extend_from_slice(&adt_off.to_le_bytes());
    payload.extend_from_slice(&adt_size.to_le_bytes());
    payload.extend_from_slice(&kernel_end_va.to_le_bytes());
    payload.extend_from_slice(&phys_base.to_le_bytes());
    payload.extend_from_slice(&mem_size.to_le_bytes());

    // cmdline (608 bytes, NUL-padded)
    let mut cmdline_bytes = [0u8; CMDLINE_LEN];
    let cmdline_bytes_slice = cmdline.as_bytes();
    if cmdline_bytes_slice.len() > CMDLINE_LEN {
        bail!(
            "cmdline too long: {} bytes (max {})",
            cmdline_bytes_slice.len(),
            CMDLINE_LEN
        );
    }
    cmdline_bytes[..cmdline_bytes_slice.len()].copy_from_slice(cmdline_bytes_slice);
    payload.extend_from_slice(&cmdline_bytes);

    // Segments table
    for seg in &seg_entries {
        payload.extend_from_slice(&seg.vmaddr.to_le_bytes());
        payload.extend_from_slice(&seg.vmsize.to_le_bytes());
        payload.extend_from_slice(&seg.file_off.to_le_bytes());
        payload.extend_from_slice(&seg.file_size.to_le_bytes());
    }

    // Segment data (16-byte aligned)
    for seg in &segs {
        let cur = payload.len();
        let aligned = (cur + ALIGN - 1) & !(ALIGN - 1);
        if aligned > cur {
            payload.extend_from_slice(&vec![0u8; aligned - cur]);
        }
        payload.extend_from_slice(&seg.file_data);
    }

    // ADT data (16-byte aligned)
    let cur = payload.len();
    let aligned = (cur + ALIGN - 1) & !(ALIGN - 1);
    if aligned > cur {
        payload.extend_from_slice(&vec![0u8; aligned - cur]);
    }
    payload.extend_from_slice(adt_data);

    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_payload_minimal() {
        // Create a minimal Mach-O with one segment
        let mut macho_data = vec![0u8; 32];
        macho_data[0..4].copy_from_slice(&0xfeedfacfu32.to_le_bytes()); // MH_MAGIC_64
        macho_data[20..24].copy_from_slice(&1u32.to_le_bytes()); // ncmds = 1
        macho_data[24..28].copy_from_slice(&72u32.to_le_bytes()); // sizeofcmds

        // LC_SEGMENT_64 command at offset 32
        macho_data[32..36].copy_from_slice(&0x19u32.to_le_bytes()); // LC_SEGMENT_64
        macho_data[36..40].copy_from_slice(&72u32.to_le_bytes()); // cmdsize
        macho_data[40..56].copy_from_slice(b"__TEXT\0\0\0\0\0\0\0"); // segname
        macho_data[56..64].copy_from_slice(&0x88000000u64.to_le_bytes()); // vmaddr
        macho_data[64..72].copy_from_slice(&0x1000u64.to_le_bytes()); // vmsize
        macho_data[72..80].copy_from_slice(&0u64.to_le_bytes()); // fileoff
        macho_data[80..88].copy_from_slice(&0x1000u64.to_le_bytes()); // filesize
        macho_data[88..92].copy_from_slice(&7u32.to_le_bytes()); // maxprot
        macho_data[92..96].copy_from_slice(&5u32.to_le_bytes()); // initprot
        macho_data[96..100].copy_from_slice(&1u32.to_le_bytes()); // nsects
        macho_data[100..104].copy_from_slice(&0u32.to_le_bytes()); // flags

        // Segment data at file offset 0
        let seg_data = vec![0xde, 0xad, 0xbe, 0xef];
        let mut macho_data_full = macho_data;
        macho_data_full.extend_from_slice(&seg_data);

        let macho = super::macho::parse_macho(&macho_data_full).unwrap();
        assert_eq!(macho.segments.len(), 1);
        assert_eq!(macho.segments[0].vmaddr, 0x88000000);
        assert_eq!(macho.segments[0].file_data, seg_data);

        let adt_data = vec![0u8; 100];
        let cmdline = "test=1";

        let payload = build_payload(&macho, &adt_data, cmdline).unwrap();
        assert!(payload.starts_with(PAYLOAD_MAGIC));
        assert_eq!(payload.len(), 4096); // 0x2a8 + 32 + 16 + 100 padded to 4096

        // Verify ADT offset points to ADT data
        let adt_off = u64::from_le_bytes(payload[0x20..0x28].try_into().unwrap());
        let adt_size = u64::from_le_bytes(payload[0x28..0x30].try_into().unwrap());
        assert_eq!(adt_size, 100);
        assert_eq!(&payload[adt_off as usize..adt_off as usize + adt_size as usize], adt_data);
    }
}
