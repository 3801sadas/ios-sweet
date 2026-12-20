//! Minimal Mach-O 64-bit parser for extracting segments and entry point.
//!
//! Parses just enough of the Mach-O format to extract:
//! - All LC_SEGMENT_64 segments (vmaddr, vmsize, fileoff, filesize, file data)
//! - LC_UNIXTHREAD entry point (PC register from ARM_THREAD_STATE64)

use anyhow::{bail, Result};

const MH_MAGIC_64: u32 = 0xfeedfacf;
const LC_SEGMENT_64: u32 = 0x19;
const LC_UNIXTHREAD: u32 = 0x5;

/// ARM_THREAD_STATE64 flavor value
const ARM_THREAD_STATE64: u32 = 5;

/// Offset of PC within arm_thread_state64 struct
const PC_OFFSET_IN_THREAD_STATE: usize = 256;

/// Alignment for payload segments
const ALIGN: u64 = 16;

#[derive(Debug, Clone)]
pub struct Segment64 {
    pub segname: [u8; 16],
    pub vmaddr: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    pub file_data: Vec<u8>,
}

#[derive(Debug)]
pub struct MachO {
    pub segments: Vec<Segment64>,
    pub entry_va: u64,
    pub virt_base: u64,
}

/// Parse a Mach-O 64-bit binary and extract segments + entry point.
///
/// Only handles the load commands needed for building a SWEETXNU payload:
/// - LC_SEGMENT_64: memory segments with file data
/// - LC_UNIXTHREAD: entry point (PC register)
pub fn parse_macho(data: &[u8]) -> Result<MachO> {
    if data.len() < 32 {
        bail!("Mach-O too small");
    }
    let magic = u32::from_le_bytes(data[0..4].try_into().unwrap());
    if magic != MH_MAGIC_64 {
        bail!("not a Mach-O 64-bit file (magic {:#x})", magic);
    }
    let ncmds = u32::from_le_bytes(data[16..20].try_into().unwrap()) as usize;
    let sizeofcmds = u32::from_le_bytes(data[20..24].try_into().unwrap()) as usize;
    if 32 + sizeofcmds > data.len() {
        bail!("sizeofcmds {sizeofcmds} extends past end of file");
    }

    let mut segments = Vec::new();
    let mut entry_va: Option<u64> = None;

    let mut off = 32usize;
    let load_cmds_end = 32 + sizeofcmds;
    for _ in 0..ncmds {
        if off >= load_cmds_end {
            bail!("ran past end of load commands ({load_cmds_end:#x}) before reading {ncmds} commands");
        }
        if off + 8 > data.len() {
            bail!("truncated load command at {off:#x}");
        }
        let cmd = u32::from_le_bytes(data[off..off + 4].try_into().unwrap());
        let cmdsize = u32::from_le_bytes(data[off + 4..off + 8].try_into().unwrap()) as usize;
        if cmdsize < 8 || off + cmdsize > load_cmds_end {
            bail!("truncated or out-of-bounds load command at {off:#x} (cmdsize {cmdsize})");
        }

        match cmd {
            LC_SEGMENT_64 => {
                if off + 72 > data.len() || off + cmdsize > data.len() {
                    bail!("truncated segment command at {off:#x}");
                }
                let segname = data[off + 8..off + 24].try_into().unwrap();
                let vmaddr = u64::from_le_bytes(data[off + 24..off + 32].try_into().unwrap());
                let vmsize = u64::from_le_bytes(data[off + 32..off + 40].try_into().unwrap());
                let fileoff = u64::from_le_bytes(data[off + 40..off + 48].try_into().unwrap());
                let filesize = u64::from_le_bytes(data[off + 48..off + 56].try_into().unwrap());
                let _maxprot = u32::from_le_bytes(data[off + 56..off + 60].try_into().unwrap());
                let _initprot = u32::from_le_bytes(data[off + 60..off + 64].try_into().unwrap());
                let _nsects = u32::from_le_bytes(data[off + 64..off + 68].try_into().unwrap());
                let _flags = u32::from_le_bytes(data[off + 68..off + 72].try_into().unwrap());

                let file_data = if filesize > 0 {
                    let start = fileoff as usize;
                    let end = start + filesize as usize;
                    if end > data.len() {
                        bail!("segment file data extends past end of file");
                    }
                    data[start..end].to_vec()
                } else {
                    Vec::new()
                };

                segments.push(Segment64 {
                    segname,
                    vmaddr,
                    vmsize,
                    fileoff,
                    filesize,
                    file_data,
                });
            }
            LC_UNIXTHREAD => {
                if off + 16 > data.len() {
                    bail!("truncated thread command at {off:#x}");
                }
                let _flavor = u32::from_le_bytes(data[off + 8..off + 12].try_into().unwrap());
                let _count = u32::from_le_bytes(data[off + 12..off + 16].try_into().unwrap());
                // cmdsize=288 == arm_thread_state64 (16 header + 272 state); accept any flavor.
                if cmdsize < 16 + PC_OFFSET_IN_THREAD_STATE + 8 {
                    off += cmdsize;
                    continue;
                }
                // PC register is at offset 256 within thread state struct
                entry_va = Some(u64::from_le_bytes(
                    data[off + 16 + PC_OFFSET_IN_THREAD_STATE..off + 16 + PC_OFFSET_IN_THREAD_STATE + 8]
                        .try_into()
                        .unwrap(),
                ));
            }
            _ => {}
        }
        off += cmdsize;
    }

    let entry_va = entry_va.ok_or_else(|| anyhow::anyhow!("no LC_UNIXTHREAD load command found"))?;

    // virt_base = lowest segment vmaddr, aligned to 2MiB
    let virt_base = segments
        .iter()
        .map(|s| s.vmaddr)
        .min()
        .unwrap_or(0)
        & !(ALIGN as u64 - 1);

    Ok(MachO {
        segments,
        entry_va,
        virt_base,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_macho_magic() {
        // Create a minimal Mach-O header with no load commands
        let mut data = vec![0u8; 32];
        data[0..4].copy_from_slice(&MH_MAGIC_64.to_le_bytes());
        data[20..24].copy_from_slice(&0u32.to_le_bytes()); // ncmds = 0
        data[24..28].copy_from_slice(&0u32.to_le_bytes()); // sizeofcmds = 0

        let result = parse_macho(&data);
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("no LC_UNIXTHREAD"));
    }
}
