//! p27-tail console ring (PRALOG1, 4 MiB) — pull and decode.
//!
//! Layout on eMMC (see PLAN.md §3, §4):
//!   LBA 794623: header sector  { magic[8]="PRALOG1\0", version u32=1,
//!                                size u32=4 MiB, total u64, seq u64 }
//!   LBA 794624..=802815: 4 MiB data ring (8192 sectors)
//! Total span: 8193 sectors from LBA 794623.

use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

pub const RING_LBA: u64 = 794_623;
pub const RING_SECTORS: u64 = 8_193;
pub const RING_HEADER_BYTES: usize = 512;
pub const RING_MAGIC: &[u8; 8] = b"PRALOG1\0";
/// Absolute byte offset of the ring header in p27 (`erecovery_kernel`).
pub const RING_OFFSET_IN_P27: u64 = (RING_LBA - 753_664) * 512;
/// Largest image that can live at the start of p27 without touching the ring.
pub const P27_MAX_IMAGE_BYTES: u64 = RING_OFFSET_IN_P27;

fn adb_cmd(serial: Option<&str>, exec_out: bool) -> Command {
    let mut c = Command::new("adb");
    if let Some(s) = serial {
        c.arg("-s").arg(s);
    }
    if exec_out {
        c.arg("exec-out");
    }
    c
}

/// Decode the raw `dd` output of the ring span into the log text.
///
/// Mirrors `tools/pra_readlog.sh`: the header `total` is only rewritten on a
/// flush, so a boot cut before its next flush leaves the *previous* boot's
/// total behind. When the ring has not wrapped, the first NUL byte is the real
/// end of this boot's text.
pub fn decode_raw(data: &[u8]) -> Result<(Vec<u8>, RingHeader)> {
    if data.len() < RING_HEADER_BYTES {
        bail!("ring dump too short: {} bytes (need ≥512)", data.len());
    }
    if &data[..8] != RING_MAGIC {
        let preview: String = data[..512.min(data.len())]
            .iter()
            .map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' })
            .collect();
        bail!("no PRALOG1 header in first sector; preview: {preview}");
    }
    let version = u32::from_le_bytes(data[8..12].try_into().unwrap());
    let size = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
    let total = u64::from_le_bytes(data[16..24].try_into().unwrap());
    let seq = u64::from_le_bytes(data[24..32].try_into().unwrap());
    if version != 1 {
        bail!("unsupported ring version {version}");
    }
    if size == 0 || size > data.len() - RING_HEADER_BYTES {
        bail!(
            "ring size {size} bytes does not fit this {}-byte dump",
            data.len()
        );
    }
    let ring = &data[RING_HEADER_BYTES..RING_HEADER_BYTES + size];
    let hdr = RingHeader { version, size, total, seq };
    if total < size as u64 {
        let nul = ring.iter().position(|&b| b == 0).unwrap_or(ring.len());
        let mut real = total;
        if nul as u64 > total {
            real = nul as u64;
        }
        let n = real.min(size as u64) as usize;
        Ok((ring[..n].to_vec(), RingHeader { total: real, ..hdr }))
    } else {
        // Wrapped: the newest `min(total,size)` bytes start at total % size.
        let n = total.min(size as u64) as usize;
        let start = ((total - n as u64) % size as u64) as usize;
        let mut buf = Vec::with_capacity(n);
        buf.extend_from_slice(&ring[start..]);
        if buf.len() < n {
            let need = n - buf.len();
            buf.extend_from_slice(&ring[..need]);
        }
        Ok((buf, hdr))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RingHeader {
    pub version: u32,
    pub size: usize,
    pub total: u64,
    pub seq: u64,
}

const MARKS: &[(&str, &str)] = &[
    ("ADT/shim", "PRA XNU loader"),
    ("BACH2 loader", "BACH2 XNU loader"),
    ("host mapped", "PRA eMMC: host"),
    ("GPT parsed", "PRA EMMC: GPT"),
    ("root device", "BSD root:"),
    ("mount ok", "mountroot"),
    ("launchd", "launchd"),
    ("backboardd", "backboardd"),
    ("SpringBoard", "SpringBoard"),
    ("setup/Hello", "Setup"),
    ("reprobe", "card busy"),
    ("log write fail", "PRA LOG: write failed"),
    ("hfs error", "hfs_mountfs"),
    ("panic", "panic"),
];

fn print_decoded(data: &[u8], header: &RingHeader, tail: usize) {
    let text = String::from_utf8_lossy(data).replace('\r', "");
    println!(
        "ring: version {} size {} MiB total {} seq {} ({} bytes of text)",
        header.version,
        header.size >> 20,
        header.total,
        header.seq,
        data.len()
    );
    println!("---- boot marks ----");
    for (label, needle) in MARKS {
        let hits = text.matches(needle).count();
        println!("  {:3} {:16} {}", if hits > 0 { "yes" } else { "no" }, label, hits);
    }
    let mut exec_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("exec ") {
            let name = rest.split('(').next().unwrap_or(rest).trim();
            *exec_counts.entry(name).or_default() += 1;
        }
    }
    if !exec_counts.is_empty() {
        let mut v: Vec<(&str, usize)> = exec_counts.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        println!("---- exec counts (top 12) ----");
        for (name, count) in v.into_iter().take(12) {
            println!("  {count:5}  {name}");
        }
    }
    let crashes: Vec<&str> = text.lines().filter(|l| l.starts_with("CRSH ")).collect();
    if !crashes.is_empty() {
        let mut by_name: BTreeMap<&str, usize> = BTreeMap::new();
        for line in &crashes {
            let name = line.split_whitespace().nth(1).unwrap_or("?");
            *by_name.entry(name).or_default() += 1;
        }
        println!("---- crashes: {} ----", crashes.len());
        let mut v: Vec<(&str, usize)> = by_name.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        for (name, count) in v.into_iter().take(12) {
            println!("  {count:5}  {name}");
        }
        for line in crashes.iter().take(6) {
            println!("  {line}");
        }
    }
    let bytes: &[u8] = if tail == 0 {
        b""
    } else if tail * 4 >= data.len() {
        data
    } else {
        &data[data.len() - tail * 4..]
    };
    let shown = String::from_utf8_lossy(bytes);
    println!("---- newest {} bytes ----", bytes.len());
    println!("{shown}");
}

/// Decode an in-memory raw ring dump and print summary + newest text.
pub fn decode_bytes(raw: &[u8], tail: usize) -> Result<()> {
    let (data, header) = decode_raw(raw)?;
    print_decoded(&data, &header, tail);
    Ok(())
}

/// Decode a raw ring dump file. Writes plain text next to `out` if given.
pub fn decode(path: &Path, out: Option<&Path>, tail: usize) -> Result<()> {
    let raw = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let (data, header) = decode_raw(&raw)?;
    if let Some(out) = out {
        fs::write(out, &data).with_context(|| format!("writing {}", out.display()))?;
        println!("---- full ring written to {} ({} bytes) ----", out.display(), data.len());
    }
    print_decoded(&data, &header, tail);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth(size: usize, total: u64, seq: u64, ring: &[u8]) -> Vec<u8> {
        let mut v = vec![0u8; RING_HEADER_BYTES + size];
        v[..8].copy_from_slice(RING_MAGIC);
        v[8..12].copy_from_slice(&1u32.to_le_bytes());
        v[12..16].copy_from_slice(&(size as u32).to_le_bytes());
        v[16..24].copy_from_slice(&total.to_le_bytes());
        v[24..32].copy_from_slice(&seq.to_le_bytes());
        v[RING_HEADER_BYTES..RING_HEADER_BYTES + ring.len()].copy_from_slice(ring);
        v
    }

    #[test]
    fn decodes_simple_ring() {
        let text = b"BACH2 XNU loader\npanic: test\n";
        let raw = synth(4096, text.len() as u64, 2, text);
        let (out, h) = decode_raw(&raw).unwrap();
        assert_eq!(out, text);
        assert_eq!(h.seq, 2);
    }

    #[test]
    fn stale_total_uses_nul_end() {
        let text = b"old boot\nnew boot is longer than old\n";
        let raw = synth(4096, 5, 1, text); // header total stale (5)
        let (out, h) = decode_raw(&raw).unwrap();
        assert_eq!(out, text);
        assert_eq!(h.total, text.len() as u64);
    }

    #[test]
    fn wrapped_ring_returns_newest_bytes() {
        let size = 8usize;
        // total=11 over an 8-byte ring: bytes 3..8 then 0..3 are the newest 8.
        let ring = b"fghijabc";
        let raw = synth(size, 11, 3, ring);
        let (out, _) = decode_raw(&raw).unwrap();
        // start = (11 - 8) % 8 = 3 -> ring[3..] + ring[..3]
        assert_eq!(out, b"ijabcfgh");
    }

    #[test]
    fn ring_geometry_matches_p27_tail() {
        assert_eq!(RING_LBA + RING_SECTORS, 753_664 + 49_152);
        assert_eq!(RING_LBA - 753_664, 40_959);
        assert_eq!(RING_OFFSET_IN_P27, 40_959 * 512);
        assert_eq!(RING_OFFSET_IN_P27, 20_971_008);
    }
}

/// Pull the p27-tail ring span off the device into `out` and decode it.
///
/// Android (Magisk): `su -c 'dd ...'`; TWRP / root adb (`use_su = false`):
/// plain `dd ...`. Read-only on the device.
pub fn pull(out: &Path, serial: Option<&str>, use_su: bool) -> Result<Vec<u8>> {
    let dd = format!(
        "dd if=/dev/block/mmcblk0 bs=512 skip={RING_LBA} count={RING_SECTORS} 2>/dev/null"
    );
    let cmd = if use_su { format!("su -c '{dd}'") } else { dd };
    let output = adb_cmd(serial, true)
        .arg(&cmd)
        .output()
        .context("running adb (is adb in PATH?)")?;
    if !output.status.success() {
        bail!(
            "adb exec-out failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let raw = output.stdout;
    let want = (RING_SECTORS * 512) as usize;
    if raw.len() != want {
        bail!("ring pull returned {} bytes, expected {want}", raw.len());
    }
    fs::write(out, &raw).with_context(|| format!("writing {}", out.display()))?;
    println!("dump: {} ({} bytes, LBA {RING_LBA} + {RING_SECTORS})", out.display(), raw.len());
    Ok(raw)
}
