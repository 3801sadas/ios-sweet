//! BACH2 boot image inspection and gates (PLAN.md §2.2, §3.4).
//!
//! Image layout (Android boot image v0, page 2048):
//!   [0x0000, 0x0800)  boot_img_hdr_v0 (M5 Lite stock constants, our cmdline)
//!   [0x0800, ...)     gzip( flat arm64 Image )
//! flat Image:
//!   [0x000000, 0x080000)  EL1 loader linked at 0x480000 (active part ends
//!                         with the `pra_payload_size` u64 patched in)
//!   [0x080000, ...)       SWEETXNU v1 payload (loader base 0x480000, so
//!                         image offset 0x80000 == physical 0x500000)

use anyhow::{bail, Context, Result};
use clap::ValueEnum;
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::Path;

pub const ANDROID_MAGIC: &[u8; 8] = b"ANDROID!";
pub const ARM64_MAGIC_OFF: usize = 56;
pub const ARM64_MAGIC: &[u8; 4] = b"ARMd";
pub const LOADER_BASE: u64 = 0x48_0000;
pub const PAYLOAD_PA: u64 = 0x50_0000;
pub const PAYLOAD_OFF_IN_IMAGE: usize = (PAYLOAD_PA - LOADER_BASE) as usize;
pub const PAYLOAD_MAGIC: &[u8; 8] = b"SWEETXNU";
pub const PAYLOAD_CMDLINE_OFF: usize = 0x48;
pub const BOOT_LINE_LENGTH: usize = 608;
pub const PAYLOAD_SEGS_OFF: usize = 0x2a8;

pub const P30_SECTORS: u64 = 49_152;
pub const P30_MAX_IMAGE_BYTES: u64 = P30_SECTORS * 512; // 25,165,824 (24 MiB)
pub const P27_MAX_IMAGE_BYTES: u64 = crate::ring::P27_MAX_IMAGE_BYTES; // 20,971,008

/// XNU-managed RAM window on BACH2 (PLAN.md §2.2): 1 GiB above the 0x87b00000
/// hole, the PRA-proven size. 1408 MiB panicked early VM init on PRA.
pub const XNU_PHYS_BASE: u64 = 0x8800_0000;
pub const XNU_MEM_SIZE: u64 = 0x4000_0000;
pub const XNU_RAM_END: u64 = 0xE000_0000;

pub const FB_BASE: u64 = 0x5D00_0000;
pub const FB_WIDTH: u32 = 1200;
pub const FB_HEIGHT: u32 = 1920;
pub const FB_STRIDE_BYTES: u32 = FB_WIDTH * 4;

/// Critical cmdline args — every one has a proven failure mode (PLAN.md §2.3).
pub const CRITICAL_ARGS: &[&str] = &[
    // Early console: debug=0xc sets DB_KPRT (allows serial output), serial=3
    // routes cons_ops through the serial/fbcon path, and the DEVELOPMENT build
    // only prints kprintf() with -enable_kprintf_spam.
    "debug=0xc",
    "serial=3",
    "-enable_kprintf_spam",
    "cpus=4",
    "rd=sdhcroot0",
    "emmcroot=userdata",
    "emmcprobe=1",
    "emmcwrite=1",
    "rootrw=1",
    "emmcstats=1",
    "pralog=1",
    "praloglba=794623",
    "wdt=-1",
    "wdt_test=no_user_checkin",
    "bootfailclear=1",
];

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Partition {
    P30,
    P27,
}

impl Partition {
    pub fn max_bytes(self) -> u64 {
        match self {
            Partition::P30 => P30_MAX_IMAGE_BYTES,
            Partition::P27 => P27_MAX_IMAGE_BYTES,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Partition::P30 => "p30 kernel (24 MiB)",
            Partition::P27 => "p27 erecovery_kernel (ring tail at 20,971,008 B)",
        }
    }
}

#[derive(Debug)]
#[allow(dead_code)]
pub struct BootV0Header {
    pub kernel_size: u32,
    pub kernel_addr: u32,
    pub ramdisk_size: u32,
    pub ramdisk_addr: u32,
    pub second_size: u32,
    pub second_addr: u32,
    pub tags_addr: u32,
    pub page_size: u32,
    pub header_version: u32,
    pub os_version: u32,
    pub name: Vec<u8>,
    pub cmdline: String,
    pub id: [u8; 32],
    pub extra_cmdline: String,
}

fn le32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap())
}
fn le64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(b[off..off + 8].try_into().unwrap())
}
fn cstr_bytes(b: &[u8]) -> Vec<u8> {
    b.iter().copied().take_while(|&c| c != 0).collect()
}

pub fn parse_boot_v0(data: &[u8]) -> Result<BootV0Header> {
    if data.len() < 2048 || &data[..8] != ANDROID_MAGIC {
        bail!("not an Android boot image (missing ANDROID! magic / <2 KiB)");
    }
    let h = BootV0Header {
        kernel_size: le32(data, 8),
        kernel_addr: le32(data, 12),
        ramdisk_size: le32(data, 16),
        ramdisk_addr: le32(data, 20),
        second_size: le32(data, 24),
        second_addr: le32(data, 28),
        tags_addr: le32(data, 32),
        page_size: le32(data, 36),
        header_version: le32(data, 40),
        os_version: le32(data, 44),
        name: cstr_bytes(&data[48..64]),
        cmdline: String::from_utf8_lossy(&cstr_bytes(&data[64..64 + 512])).into_owned(),
        id: data[576..608].try_into().unwrap(),
        extra_cmdline: String::from_utf8_lossy(&cstr_bytes(&data[608..608 + 1024])).into_owned(),
    };
    Ok(h)
}

#[derive(Debug)]
pub struct Payload {
    pub version: u32,
    pub nsegs: u32,
    pub virt_base: u64,
    pub entry_va: u64,
    pub adt_off: u64,
    pub adt_size: u64,
    pub kernel_end_va: u64,
    pub phys_base: u64,
    pub mem_size: u64,
    pub cmdline: String,
    pub segs: Vec<PayloadSeg>,
}

#[derive(Debug, Clone, Copy)]
pub struct PayloadSeg {
    pub vmaddr: u64,
    pub vmsize: u64,
    pub file_off: u64,
    pub file_size: u64,
}

/// Parse a SWEETXNU v1 payload out of a larger buffer (flat Image or payload).
pub fn parse_payload(buf: &[u8]) -> Result<Payload> {
    if buf.len() < PAYLOAD_SEGS_OFF {
        bail!("buffer too small for SWEETXNU header");
    }
    if &buf[..8] != PAYLOAD_MAGIC {
        bail!("missing SWEETXNU magic (found {:?})", &buf[..8]);
    }
    let version = le32(buf, 8);
    let nsegs = le32(buf, 12);
    if version != 1 {
        bail!("unsupported payload version {version}");
    }
    if nsegs == 0 || nsegs > 32 {
        bail!("bad nsegs {nsegs}");
    }
    let segs_end = PAYLOAD_SEGS_OFF + 32 * nsegs as usize;
    if buf.len() < segs_end {
        bail!("segment table exceeds buffer");
    }
    let mut segs = Vec::with_capacity(nsegs as usize);
    for i in 0..nsegs as usize {
        let o = PAYLOAD_SEGS_OFF + 32 * i;
        segs.push(PayloadSeg {
            vmaddr: le64(buf, o),
            vmsize: le64(buf, o + 8),
            file_off: le64(buf, o + 16),
            file_size: le64(buf, o + 24),
        });
    }
    Ok(Payload {
        version,
        nsegs,
        virt_base: le64(buf, 0x10),
        entry_va: le64(buf, 0x18),
        adt_off: le64(buf, 0x20),
        adt_size: le64(buf, 0x28),
        kernel_end_va: le64(buf, 0x30),
        phys_base: le64(buf, 0x38),
        mem_size: le64(buf, 0x40),
        cmdline: String::from_utf8_lossy(&cstr_bytes(
            &buf[PAYLOAD_CMDLINE_OFF..PAYLOAD_CMDLINE_OFF + BOOT_LINE_LENGTH],
        ))
        .into_owned(),
        segs,
    })
}

/// Minimal Apple Device Tree reader (adt.py parse) for verify gates.
pub struct AdtNode {
    pub props: Vec<(String, Vec<u8>)>,
    pub children: Vec<AdtNode>,
}

impl AdtNode {
    pub fn name(&self) -> &str {
        self.props
            .iter()
            .find(|(k, _)| k == "name")
            .map(|(_, v)| std::str::from_utf8(v).unwrap_or("?").trim_end_matches('\0'))
            .unwrap_or("?")
    }
    pub fn prop(&self, key: &str) -> Option<&[u8]> {
        self.props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_slice())
    }
    pub fn child(&self, name: &str) -> Option<&AdtNode> {
        self.children.iter().find(|c| c.name() == name)
    }
}

pub fn parse_adt(buf: &[u8]) -> Result<AdtNode> {
    let (node, end) = parse_adt_node(buf, 0).context("parsing ADT")?;
    if end != buf.len() {
        bail!("ADT has {} trailing bytes", buf.len() - end);
    }
    Ok(node)
}

fn parse_adt_node(buf: &[u8], mut off: usize) -> Result<(AdtNode, usize)> {
    if off + 8 > buf.len() {
        bail!("truncated node header at {off:#x}");
    }
    let nprops = le32(buf, off) as usize;
    let nchild = le32(buf, off + 4) as usize;
    off += 8;
    let mut props = Vec::with_capacity(nprops);
    for _ in 0..nprops {
        if off + 36 > buf.len() {
            bail!("truncated property at {off:#x}");
        }
        let name = String::from_utf8_lossy(&cstr_bytes(&buf[off..off + 32])).into_owned();
        let size = le32(buf, off + 32);
        let ln = (size & 0x7fff_ffff) as usize;
        if off + 36 + ln > buf.len() {
            bail!("property `{name}` value runs past end");
        }
        let val = buf[off + 36..off + 36 + ln].to_vec();
        props.push((name, val));
        off += 36 + ((ln + 3) & !3);
    }
    let mut children = Vec::with_capacity(nchild);
    for _ in 0..nchild {
        let (c, next) = parse_adt_node(buf, off)?;
        children.push(c);
        off = next;
    }
    Ok((AdtNode { props, children }, off))
}

fn u32_cells(v: &[u8], what: &str) -> Result<u32> {
    if v.len() < 4 {
        bail!("{what}: expected ≥4 bytes, got {}", v.len());
    }
    Ok(u32::from_le_bytes(v[..4].try_into().unwrap()))
}
fn u64_cells(v: &[u8], what: &str) -> Result<u64> {
    if v.len() < 8 {
        bail!("{what}: expected ≥8 bytes, got {}", v.len());
    }
    Ok(u64::from_le_bytes(v[..8].try_into().unwrap()))
}

pub fn verify(path: &Path, part: Partition) -> Result<()> {
    let data = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let mut h = Sha256::new();
    h.update(&data);
    let file_hash = hex::encode(h.finalize());
    println!("file      : {} ({} bytes, sha256 {file_hash})", path.display(), data.len());

    // --- size gate -------------------------------------------------------
    let max = part.max_bytes();
    if data.len() as u64 > max {
        bail!(
            "image is {} bytes, over the {} gate of {max} bytes",
            data.len(),
            part.label()
        );
    }
    if data.len() < 4096 {
        bail!("image suspiciously small ({} bytes)", data.len());
    }

    // --- boot image v0 header -------------------------------------------
    let hdr = parse_boot_v0(&data)?;
    println!("boot v0   : page={} version={} os_version={:#x}", hdr.page_size, hdr.header_version, hdr.os_version);
    println!(
        "            kernel_size={} kernel_addr={:#x} ramdisk_size={} ramdisk_addr={:#x}",
        hdr.kernel_size, hdr.kernel_addr, hdr.ramdisk_size, hdr.ramdisk_addr
    );
    println!(
        "            second_size={} tags_addr={:#x} name={:?}",
        hdr.second_size, hdr.tags_addr, String::from_utf8_lossy(&hdr.name)
    );
    println!("hdr cmdline: {}", hdr.cmdline);
    if hdr.header_version != 0 {
        bail!("header_version {} != 0 (M5 Lite stock is boot image v0)", hdr.header_version);
    }
    if hdr.page_size != 2048 {
        bail!("page_size {} != 2048 (M5 Lite stock)", hdr.page_size);
    }
    if hdr.kernel_addr != LOADER_BASE as u32 {
        bail!("kernel_addr {:#x} != {LOADER_BASE:#x} (M5 Lite stock load address)", hdr.kernel_addr);
    }
    if hdr.ramdisk_size != 0 || hdr.second_size != 0 {
        bail!("unexpected attached ramdisk/second stage ({} / {})", hdr.ramdisk_size, hdr.second_size);
    }
    let kstart = hdr.page_size as usize;
    let kend = kstart
        .checked_add(hdr.kernel_size as usize)
        .context("kernel_size overflow")?;
    if kend > data.len() {
        bail!("kernel blob [{kstart:#x}, {kend:#x}) exceeds file ({} bytes)", data.len());
    }

    // --- gzip(Image) -----------------------------------------------------
    let mut gz = GzDecoder::new(&data[kstart..kend]);
    let mut image = Vec::new();
    gz.read_to_end(&mut image).context("kernel blob is not valid gzip")?;
    println!("Image     : gzip -> {} bytes ({} MiB)", image.len(), image.len() >> 20);
    if image.len() < PAYLOAD_OFF_IN_IMAGE + PAYLOAD_SEGS_OFF {
        bail!("decompressed Image too small ({} bytes)", image.len());
    }
    if &image[ARM64_MAGIC_OFF..ARM64_MAGIC_OFF + 4] != ARM64_MAGIC {
        bail!("flat Image missing ARMd magic at +{ARM64_MAGIC_OFF}");
    }
    let text_offset = le64(&image, 8);
    let image_size = le64(&image, 16);
    let flags = le64(&image, 24);
    println!(
        "ARM64 hdr : text_offset={text_offset:#x} image_size={image_size:#x} flags={flags:#x}"
    );
    if text_offset != 0x80000 {
        bail!("text_offset {text_offset:#x} != 0x80000");
    }
    if flags & 0xa != 0xa {
        bail!("flags {flags:#x} lacks little-endian/4K bits (want 0xa)");
    }
    if image_size as usize > image.len() || image_size < (PAYLOAD_OFF_IN_IMAGE as u64) {
        bail!("image_size {image_size:#x} inconsistent with file ({} bytes)", image.len());
    }

    // --- SWEETXNU payload ------------------------------------------------
    let payload = parse_payload(&image[PAYLOAD_OFF_IN_IMAGE..])?;
    println!(
        "payload   : SWEETXNU v{} nsegs={} virt_base={:#x} entry={:#x} phys_base={:#x} mem_size={:#x}",
        payload.version, payload.nsegs, payload.virt_base, payload.entry_va, payload.phys_base, payload.mem_size
    );
    println!(
        "            adt_off={:#x} adt_size={:#x} kernel_end_va={:#x}",
        payload.adt_off, payload.adt_size, payload.kernel_end_va
    );
    for (i, s) in payload.segs.iter().enumerate() {
        println!(
            "  seg[{i}]   vmaddr={:#x} vmsize={:#x} file_off={:#x} file_size={:#x}",
            s.vmaddr, s.vmsize, s.file_off, s.file_size
        );
        if s.file_size > s.vmsize {
            bail!("seg[{i}] file_size > vmsize");
        }
        if s.vmaddr < payload.virt_base || s.vmaddr - payload.virt_base > payload.mem_size {
            bail!("seg[{i}] vmaddr outside the XNU window");
        }
    }
    if payload.phys_base != XNU_PHYS_BASE {
        bail!("phys_base {:#x} != {XNU_PHYS_BASE:#x}", payload.phys_base);
    }
    if payload.mem_size != XNU_MEM_SIZE {
        bail!(
            "mem_size {:#x} != {XNU_MEM_SIZE:#x} (1 GiB proven window; 1408 MiB panicked PRA)",
            payload.mem_size
        );
    }
    if payload.phys_base + payload.mem_size > XNU_RAM_END {
        bail!("window exceeds RAM_END {XNU_RAM_END:#x}");
    }
    if payload.entry_va < payload.virt_base || payload.kernel_end_va < payload.virt_base {
        bail!("entry/kernel_end below virt_base");
    }
    if payload.phys_base + (payload.kernel_end_va - payload.virt_base) >= payload.phys_base + payload.mem_size {
        bail!("kernel_end reaches end of managed RAM (no room for ADT/boot_args)");
    }
    let plen = image.len() - PAYLOAD_OFF_IN_IMAGE;
    if payload.adt_off.checked_add(payload.adt_size).map_or(true, |e| e as usize > plen) || payload.adt_off >= plen as u64 {
        bail!("ADT range lies outside the payload");
    }
    for (i, s) in payload.segs.iter().enumerate() {
        if s.file_off.checked_add(s.file_size).map_or(true, |e| e > plen as u64) {
            bail!("seg[{i}] file range lies outside the payload");
        }
    }
    if !image[PAYLOAD_OFF_IN_IMAGE..].starts_with(PAYLOAD_MAGIC) {
        bail!("payload magic mismatch");
    }
    // The loader's patched payload length (`pra_payload_size`, u64) must
    // equal the appended payload length; the symbol sits inside the loader.
    let patched = image[..PAYLOAD_OFF_IN_IMAGE]
        .chunks_exact(8)
        .any(|w| u64::from_le_bytes(w.try_into().unwrap()) == plen as u64);
    if !patched {
        bail!(
            "loader does not carry the patched payload length {plen:#x} (pra_payload_size); \
             did the build step run?"
        );
    }

    // --- ADT gates -------------------------------------------------------
    let adt_start = PAYLOAD_OFF_IN_IMAGE + payload.adt_off as usize;
    let adt_blob = &image[adt_start..adt_start + payload.adt_size as usize];
    let root = parse_adt(adt_blob).context("parsing payload ADT")?;
    let compatible = root.prop("compatible").map(|v| cstr_bytes(v)).unwrap_or_default();
    let compats: Vec<String> = compatible
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    println!("ADT       : root={} compatible={:?} size={}", root.name(), compats, adt_blob.len());
    if root.name() != "device-tree" {
        bail!("ADT root is `{}`, expected device-tree", root.name());
    }
    if !compats.iter().any(|c| c == "hisilicon,hi6250") {
        bail!("ADT compatible lacks hisilicon,hi6250");
    }
    let chosen = root.child("chosen").context("ADT has no /chosen")?;
    let dram_base = u64_cells(chosen.prop("dram-base").context("ADT /chosen lacks dram-base")?, "dram-base")?;
    let dram_size = u64_cells(chosen.prop("dram-size").context("ADT /chosen lacks dram-size")?, "dram-size")?;
    println!("            dram-base={dram_base:#x} dram-size={dram_size:#x}");
    if dram_base != payload.phys_base || dram_size != payload.mem_size {
        bail!(
            "ADT dram {dram_base:#x}+{dram_size:#x} != payload {:#x}+{:#x}",
            payload.phys_base,
            payload.mem_size
        );
    }
    let fb = root
        .child("bach2-fbcon")
        .context("ADT lacks root-level /bach2-fbcon node")?;
    let fb_reg = fb.prop("reg").context("bach2-fbcon lacks reg")?;
    let fb_base = u64_cells(fb_reg, "fbcon reg")?;
    let fb_size = u64_cells(&fb_reg[8..], "fbcon reg size")?;
    let width = u32_cells(fb.prop("width").context("fbcon lacks width")?, "fbcon width")?;
    let height = u32_cells(fb.prop("height").context("fbcon lacks height")?, "fbcon height")?;
    let stride = u32_cells(fb.prop("stride").context("fbcon lacks stride")?, "fbcon stride")?;
    println!("fbcon     : base={fb_base:#x} size={fb_size:#x} {width}x{height} stride={stride}");
    if fb_base != FB_BASE || width != FB_WIDTH || height != FB_HEIGHT || stride != FB_STRIDE_BYTES {
        bail!(
            "fbcon mismatch: want base {FB_BASE:#x} {FB_WIDTH}x{FB_HEIGHT} stride {FB_STRIDE_BYTES}"
        );
    }
    if fb_size < (FB_WIDTH * FB_HEIGHT * 4) as u64 {
        bail!("fbcon reg size {fb_size:#x} smaller than one 1200x1920x4 frame");
    }
    let cpus = root.child("cpus").context("ADT lacks /cpus")?;
    println!("cpus      : {} nodes", cpus.children.len());
    if cpus.children.len() != 8 {
        bail!("ADT /cpus has {} nodes, expected 8", cpus.children.len());
    }

    // --- cmdline gate ----------------------------------------------------
    let cmd = payload.cmdline.as_str();
    println!("cmdline   : ({}) {cmd}", cmd.len());
    let missing: Vec<&str> = CRITICAL_ARGS
        .iter()
        .copied()
        .filter(|a| !cmd.split_whitespace().any(|t| t == *a))
        .collect();
    if !missing.is_empty() {
        bail!("cmdline is MISSING critical args: {}", missing.join(" "));
    }
    if cmd.split_whitespace().any(|t| t == "cpus=8") {
        bail!("cmdline has cpus=8, which panicked PRA on pset0.sched_lock; use cpus=4");
    }
    if cmd.split_whitespace().any(|t| t == "emmcmulti=1") {
        bail!("cmdline has emmcmulti=1 (unproven CMD23 experiment); leave it out");
    }
    println!("cmdline OK: all {} critical args present", CRITICAL_ARGS.len());

    println!(
        "PASS: {} fits {} ({} / {max} bytes)",
        path.display(),
        part.label(),
        data.len()
    );
    Ok(())
}
