//! m5tool — host tooling for the Huawei MediaPad M5 Lite 10 (BAH2-W19 / BACH2)
//! iOS 16 port.  See PLAN.md at the repository root.

mod image;
mod image_build;
mod macho;
mod payload;
mod phone;
mod ring;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "m5tool", version, about = "BACH2 (Huawei MediaPad M5 Lite 10) port tooling")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Build, inspect and gate BACH2 boot images
    Image {
        #[command(subcommand)]
        cmd: ImageCmd,
    },
    /// Pull and decode the p27-tail console ring (PRALOG1/BACHLOG1)
    BootLog {
        #[command(subcommand)]
        cmd: BootLogCmd,
    },
    /// Device-side helpers (read-only unless stated; flashing is gated separately)
    Phone {
        #[command(subcommand)]
        cmd: PhoneCmd,
    },
}

#[derive(Subcommand)]
enum ImageCmd {
    /// Build a boot image v0 from loader + XNU kernel Mach-O + ADT + cmdline
    Build {
        /// Path to the compiled loader binary (shim/bach2/outxnu/loader.bin)
        #[arg(long)]
        loader: PathBuf,
        /// Path to the XNU kernel Mach-O file (e.g. kernel.development.bach2)
        #[arg(long)]
        kernel: PathBuf,
        /// Path to the ADT binary (shim/bach2/outxnu/adt-bach2.bin)
        #[arg(long)]
        adt: PathBuf,
        /// Boot command line string
        #[arg(long)]
        cmdline: String,
        /// Output path for the boot image
        #[arg(long)]
        output: PathBuf,
    },
    /// Verify boot.img v0 + loader Image + SWEETXNU payload + cmdline gates
    Verify {
        image: PathBuf,
        /// Target partition determines the hard size gate
        #[arg(long, value_enum, default_value_t = image::Partition::P30)]
        partition: image::Partition,
    },
}

#[derive(Subcommand)]
enum BootLogCmd {
    /// Pull the ring from Android (Magisk su) or TWRP/root adb into a raw file
    Pull {
        #[arg(long, default_value = "ring.bin")]
        out: PathBuf,
        /// adb serial (also read from M5_SERIAL); never stored in the repo
        #[arg(long, env = "M5_SERIAL")]
        serial: Option<String>,
        /// Skip `su -c` (TWRP/root adb shell already runs as root)
        #[arg(long)]
        no_su: bool,
    },
    /// Decode a raw ring dump to text and print boot milestones
    Decode {
        #[arg(long = "file", alias = "in")]
        file: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
        /// Number of newest log lines to print
        #[arg(long, default_value_t = 60)]
        tail: usize,
    },
}

#[derive(Subcommand)]
enum PhoneCmd {
    /// Read-only device state checks (adb, board, unlock state, battery, root, cmdline)
    Preflight {
        #[arg(long, env = "M5_SERIAL")]
        serial: Option<String>,
    },
    /// Back up selected partitions via adb root (su) or TWRP/root adb shell
    Backup {
        #[arg(long)]
        out: PathBuf,
        /// Comma-separated names: p20,p27,p30,p31,p32,p34,p35,p38,p41,p48,p49
        #[arg(long, default_value = "p20,p27,p30,p31,p32,p34,p35,p38,p41,p48,p49")]
        parts: String,
        #[arg(long, env = "M5_SERIAL")]
        serial: Option<String>,
        #[arg(long)]
        no_su: bool,
        #[arg(long)]
        force: bool,
    },
    /// Pull the p27-tail ring to a raw file (same as boot-log pull)
    RingPull {
        #[arg(long, default_value = "ring.bin")]
        out: PathBuf,
        #[arg(long, env = "M5_SERIAL")]
        serial: Option<String>,
        #[arg(long)]
        no_su: bool,
    },
}

fn main() {
    if let Err(err) = run() {
        eprintln!("m5tool: error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Image { cmd } => match cmd {
            ImageCmd::Build {
                loader,
                kernel,
                adt,
                cmdline,
                output,
            } => image_build::build_image(&image_build::BuildOptions {
                loader,
                kernel,
                adt,
                cmdline,
                output,
            }),
            ImageCmd::Verify { image, partition } => image::verify(&image, partition),
        },
        Cmd::BootLog { cmd } => match cmd {
            BootLogCmd::Pull { out, serial, no_su } => {
                let raw = ring::pull(&out, serial.as_deref(), !no_su)?;
                ring::decode_bytes(&raw, 60)
            }
            BootLogCmd::Decode { file, out, tail } => ring::decode(&file, out.as_deref(), tail),
        },
        Cmd::Phone { cmd } => match cmd {
            PhoneCmd::Preflight { serial } => phone::preflight(serial.as_deref()),
            PhoneCmd::Backup { out, parts, serial, no_su, force } => {
                phone::backup(&out, &parts, serial.as_deref(), !no_su, force)
            }
            PhoneCmd::RingPull { out, serial, no_su } => {
                let raw = ring::pull(&out, serial.as_deref(), !no_su)?;
                ring::decode_bytes(&raw, 60)
            }
        },
    }
}
