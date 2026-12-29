# m5tool — BACH2 host tooling

Host CLI for the **Huawei MediaPad M5 Lite 10 (BAH2-W19, board BACH2, hi6250 /
Kirin 659)** iOS 16 port. See `PLAN.md` at the repository root for the full
workflow, image layout, partition map and approval gates.

Rust (crates.io libraries first), no Python. Device serials are read from
`--serial` or `M5_SERIAL` and are never written to the repo; `preflight`
redacts `androidboot.serialno` from any echoed cmdline.

## Build

```sh
cd tools/m5tool
cargo build --release      # target/release/m5tool
cargo test                 # ring/ADT/payload unit tests
```

## Commands

| Command | What it does | Writes to device? |
|---|---|---|
| `m5tool phone preflight` | adb state, board id, unlock state, battery, root (`su -c id`), redacted cmdline, DT compatible | no |
| `m5tool phone backup --out DIR [--parts p20,p27,...] [--no-su] [--force]` | raw `dd` backup of the listed partitions with geometry + sha256 into `DIR/manifest.json` | no |
| `m5tool boot-log pull --out ring.bin [--no-su]` | pulls p27 tail LBA 794623 + 8193 sectors (header + 4 MiB ring) and decodes it | no |
| `m5tool boot-log decode --file ring.bin [--out ring.txt] [--tail N]` | decodes a PRALOG1 ring: boot marks, exec/crash counts, newest text | no |
| `m5tool image verify IMG [--partition p30\|p27]` | gates boot v0 header, gzip/ARM64 header, SWEETXNU payload, ADT (1 GiB window, 1200×1920 fbcon), critical cmdline args, size | no |

`--no-su` is for TWRP or a root adb shell (`adb root`), where `su` does not
exist. On rooted Android (Magisk) the default `su -c ...` path is used.

## Ring layout (PLAN.md §3.1, §4)

- header sector: LBA 794623 → magic `PRALOG1\0`, `version=1`, `size=4 MiB`,
  `total`, `seq`.
- data ring: LBA 794624..=802815 (4 MiB).
- offset inside p27 `erecovery_kernel`: `(794623 - 753664) * 512 = 20,971,008`
  bytes — the hard size gate for any image written to the start of p27.

## Gates enforced by `image verify`

- `ANDROID!` boot image v0, page 2048, `kernel_addr=0x480000`,
  `ramdisk_size=second_size=0`, no attached ramdisk.
- gzip stream → flat arm64 Image (`ARMd` at +56, `text_offset=0x80000`,
  flags with LE + 4K bits).
- `SWEETXNU` v1 payload at image offset `0x80000` (physical `0x500000`),
  `phys_base=0x88000000`, `mem_size=0x40000000`, `kernel_end` below the
  managed-RAM end, segment file ranges inside the payload.
- the loader carries the patched payload length (`pra_payload_size`).
- ADT: root `device-tree`, compatible includes `hisilicon,hi6250`,
  `/chosen` dram-base/size match the payload, root `/bach2-fbcon`
  0x5D000000 1200×1920 stride 4800, 8 CPU nodes.
- cmdline contains every critical arg: `debug=0xc serial=3
  -enable_kprintf_spam cpus=4 rd=sdhcroot0
  emmcroot=userdata emmcprobe=1 emmcwrite=1 rootrw=1 emmcstats=1 pralog=1
  praloglba=794623 wdt=-1 wdt_test=no_user_checkin bootfailclear=1`;
  rejects `cpus=8` and `emmcmulti=1`.
- size ≤ 25,165,824 B for p30, ≤ 20,971,008 B for p27.

Flashing/restore commands are added in Step 1 behind their own gates and are
never run without an explicit user OK.
