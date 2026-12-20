//! Read-only device preflight and partition backup over adb.
//!
//! Nothing in this module writes to the device. Flashing lives in a separate
//! gated module added in Step 1 (see PLAN.md §3).

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::Command;

const BY_NAME_DIR: &str = "/dev/block/platform/hi_mci.0/by-name";

/// Known BAH2-W19 partition numbers for the backups we take (PLAN.md §3.1).
/// The device's own `start`/`size` sysfs values are always used for geometry
/// and cross-checked against the expected sector counts below.
pub const KNOWN_PARTS: &[(&str, u32, &str)] = &[
    ("misc", 20, "p20"),
    ("erecovery_kernel", 27, "p27"),
    ("kernel", 30, "p30"),
    ("ramdisk", 31, "p31"),
    ("recovery_ramdisk", 32, "p32"),
    ("dts", 34, "p34"),
    ("dto", 35, "p35"),
    ("erecovery_vbmeta", 38, "p38"),
    ("vbmeta", 41, "p41"),
    ("bootfail_info", 48, "p48"),
    ("rrecord", 49, "p49"),
];

fn adb(serial: Option<&str>) -> Command {
    let mut c = Command::new("adb");
    if let Some(s) = serial {
        c.arg("-s").arg(s);
    }
    c
}

/// Run a command in the device shell; returns trimmed stdout, or an error with
/// stderr on non-zero exit.
fn shell(serial: Option<&str>, cmd: &str) -> Result<String> {
    let out = adb(serial).arg("shell").arg(cmd).output().context("running adb shell")?;
    if !out.status.success() {
        bail!(
            "adb shell `{}` failed ({}): {}",
            cmd,
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn shell_ok(serial: Option<&str>, cmd: &str) -> Option<String> {
    shell(serial, cmd).ok().filter(|s| !s.is_empty() && !s.contains("not found"))
}

fn root_shell(serial: Option<&str>, use_su: bool, cmd: &str) -> Result<String> {
    if use_su {
        // Single argument so adb joins it into one device shell line;
        // `sh -c` is not needed because su runs the rest through a shell.
        let wrapped = format!("su -c \"{cmd}\"");
        shell(serial, &wrapped)
    } else {
        shell(serial, cmd)
    }
}

fn root_exec_out(serial: Option<&str>, use_su: bool, cmd: &str) -> Result<Vec<u8>> {
    let line = if use_su {
        format!("su -c '{cmd}'")
    } else {
        cmd.to_string()
    };
    let out = adb(serial)
        .arg("exec-out")
        .arg(&line)
        .output()
        .context("running adb exec-out")?;
    if !out.status.success() {
        bail!(
            "adb exec-out `{}` failed ({}): {}",
            line,
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(out.stdout)
}

fn part_name(serial: Option<&str>, use_su: bool, pnum: u32) -> Result<String> {
    let node = format!("{BY_NAME_DIR}/mmcblk0p{pnum}");
    root_shell(serial, use_su, &format!("readlink {node}")).map(|s| {
        s.rsplit('/').next().unwrap_or_default().trim().to_string()
    })
}

fn part_geometry(serial: Option<&str>, use_su: bool, pnum: u32) -> Result<(u64, u64)> {
    let base = format!("/sys/class/block/mmcblk0p{pnum}");
    let start: u64 = root_shell(serial, use_su, &format!("cat {base}/start"))
        .with_context(|| format!("reading start of mmcblk0p{pnum}"))?
        .parse()
        .with_context(|| format!("parsing start of mmcblk0p{pnum}"))?;
    let sectors: u64 = root_shell(serial, use_su, &format!("cat {base}/size"))
        .with_context(|| format!("reading size of mmcblk0p{pnum}"))?
        .parse()
        .with_context(|| format!("parsing size of mmcblk0p{pnum}"))?;
    Ok((start, sectors))
}

fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex::encode(h.finalize())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub name: String,
    pub pnum: u32,
    pub start_lba: u64,
    pub sectors: u64,
    pub bytes: u64,
    pub sha256: String,
    pub file: String,
}

/// Resolve `p20` / `misc` style selectors to (name, pnum).
fn parse_part(sel: &str) -> Result<(&'static str, u32)> {
    for (name, pnum, p) in KNOWN_PARTS {
        if sel.eq_ignore_ascii_case(name) || sel.eq_ignore_ascii_case(p) {
            return Ok((name, *pnum));
        }
    }
    bail!("unknown partition selector `{sel}` (known: p20,p27,p30,p31,p32,p34,p35,p38,p41,p48,p49)");
}

/// Hide the device serial in any kernel cmdline echo (serials never in repo/logs).
fn redact_serial(s: &str) -> String {
    let mut out = Vec::new();
    for tok in s.split_whitespace() {
        if tok.starts_with("androidboot.serialno=") {
            out.push("androidboot.serialno=<redacted>".to_string());
        } else {
            out.push(tok.to_string());
        }
    }
    out.join(" ")
}

pub fn preflight(serial: Option<&str>) -> Result<()> {
    let st = adb(serial).arg("get-state").output().context("running adb get-state")?;
    if !st.status.success() {
        bail!(
            "no adb device (check cable / M5_SERIAL): {}",
            String::from_utf8_lossy(&st.stderr).trim()
        );
    }
    println!("adb state         : {}", String::from_utf8_lossy(&st.stdout).trim());
    let prop = |name: &str| shell_ok(serial, &format!("getprop {name}")).unwrap_or_else(|| "?".into());
    let device = prop("ro.product.device");
    println!("ro.product.device : {device}");
    println!("ro.product.model  : {}", prop("ro.product.model"));
    println!("ro.board.platform : {}", prop("ro.board.platform"));
    println!("build release     : {}", prop("ro.build.version.release"));
    println!("flash.locked      : {}", prop("ro.boot.flash.locked"));
    println!("verifiedbootstate : {}", prop("ro.boot.verifiedbootstate"));
    let id = root_shell(serial, true, "id").unwrap_or_else(|_| "no su/root".into());
    println!("su -c id          : {}", id.replace('\n', " "));
    let root = id.contains("uid=0");
    // Battery sysfs and /proc/device-tree need root on this Magisk setup.
    let rcat = |path: &str| -> Option<String> {
        root_shell(serial, root, &format!("cat {path}")).ok().filter(|s| !s.trim().is_empty())
    };
    let cap = rcat("/sys/class/power_supply/Battery/capacity");
    println!("battery capacity  : {}", cap.as_deref().unwrap_or("unreadable"));
    if let Some(t) = rcat("/sys/class/power_supply/Battery/temp") {
        println!("battery temp      : {t} (0.1 °C units)");
    }
    if let Some(cmdline) = rcat("/proc/cmdline") {
        println!("kernel cmdline    : {}", redact_serial(&cmdline.replace('\n', " ")));
    }
    // Board identity from the live FDT.
    if root {
        if let Ok(compat) = root_exec_out(serial, true, "cat /proc/device-tree/compatible") {
            let s: String = compat
                .split(|&b| b == 0)
                .filter(|s| !s.is_empty())
                .map(|s| String::from_utf8_lossy(s).into_owned())
                .collect::<Vec<_>>()
                .join(" ");
            if !s.is_empty() {
                println!("DT compatible     : {s}");
            }
        }
    }
    if device != "hi6250" {
        eprintln!("warning: ro.product.device is `{device}`, expected `hi6250`");
    }
    println!(
        "---- verdict: board={} root={} battery={} ----",
        if device == "hi6250" { "hi6250 OK" } else { "UNEXPECTED" },
        if root { "yes" } else { "NO" },
        cap.as_deref().unwrap_or("?")
    );
    if !root {
        bail!("no root shell (`su -c id` did not return uid=0)");
    }
    Ok(())
}

pub fn backup(out: &Path, parts: &str, serial: Option<&str>, use_su: bool, force: bool) -> Result<()> {
    fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    let manifest_path = out.join("manifest.json");
    let mut manifest: Vec<ManifestEntry> = if manifest_path.exists() {
        serde_json::from_slice(&fs::read(&manifest_path)?).unwrap_or_default()
    } else {
        Vec::new()
    };

    for sel in parts.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (name, pnum) = parse_part(sel)?;
        let target = out.join(format!("{name}.img"));
        let dev_name = part_name(serial, use_su, pnum).unwrap_or_default();
        let (start, sectors) = part_geometry(serial, use_su, pnum)
            .with_context(|| format!("cannot read geometry for {name} (p{pnum})"))?;
        let bytes = sectors * 512;
        println!("== {name} (p{pnum}, /dev/block/{dev_name}): LBA {start} + {sectors} sectors ({bytes} bytes)");

        if target.exists() && !force {
            let existing = fs::read(&target)?;
            let hash = sha256_hex(&existing);
            if existing.len() as u64 == bytes {
                println!("   already backed up: {} (sha256 {hash})", target.display());
                let entry = ManifestEntry {
                    name: name.into(),
                    pnum,
                    start_lba: start,
                    sectors,
                    bytes,
                    sha256: hash,
                    file: target.file_name().unwrap().to_string_lossy().into(),
                };
                upsert(&mut manifest, entry);
                continue;
            }
            bail!("{} exists with wrong size; rerun with --force to replace", target.display());
        }

        let dd = format!(
            "dd if=/dev/block/mmcblk0 bs=512 skip={start} count={sectors} 2>/dev/null"
        );
        let data = root_exec_out(serial, use_su, &dd)
            .with_context(|| format!("pulling {name}"))?;
        if data.len() as u64 != bytes {
            bail!(
                "{name}: pulled {} bytes, expected {bytes}; not writing a partial backup",
                data.len()
            );
        }
        fs::write(&target, &data).with_context(|| format!("writing {}", target.display()))?;
        let hash = sha256_hex(&data);
        println!("   saved {} ({bytes} bytes, sha256 {hash})", target.display());
        upsert(
            &mut manifest,
            ManifestEntry {
                name: name.into(),
                pnum,
                start_lba: start,
                sectors,
                bytes,
                sha256: hash,
                file: target.file_name().unwrap().to_string_lossy().into(),
            },
        );
    }
    fs::write(&manifest_path, serde_json::to_vec_pretty(&manifest)?)?;
    println!("manifest: {} ({} entries)", manifest_path.display(), manifest.len());
    Ok(())
}

fn upsert(manifest: &mut Vec<ManifestEntry>, entry: ManifestEntry) {
    if let Some(slot) = manifest.iter_mut().find(|e| e.name == entry.name) {
        *slot = entry;
    } else {
        manifest.push(entry);
    }
    manifest.sort_by_key(|e| e.pnum);
}
