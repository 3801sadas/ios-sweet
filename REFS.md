# BACH2 references

All references are public GitHub URLs unless marked private. Nothing from a
private dump/vendor tree is copied into this repository.

## Boot / kernel baseline

- **`Kamion008/ios-pra`** (Huawei P8 Lite 2017, PRA-LX1, Kirin 655, hi6250):
  https://github.com/Kamion008/ios-pra
  - commit read for this plan: `e900e21` (2026-12-13), branch `master`.
  - Files studied: `README.md`, `AGENTS.md`, `PRA-LX1-noted.md` (boot-fail
    latch p48, p27 failsafe, ring layout), `PRA-LX1_PROGRESS.md`,
    `HANDOFF_2026-12-13b.md`, `work/boots.md`, `shim/pra/*`,
    `tools/pra_package.sh`, `tools/pra_flash_skip.sh`, `tools/pra_readlog.sh`,
    `tools/mkadt_pra.py`, `tools/mkpayload.py`, `xnu/patches/0001..0215`,
    `.github/workflows/xnu.yml`.
  - Patches 0082–0124 are the A5XELTE/Cortex-A53/GICv2/4K-page/39-bit-VA
    foundation; 0125–0215 are the PRA board + bring-up series.
- **`dipa-studio/ios-sweet`** upstream:
  https://github.com/dipa-studio/ios-sweet
  - local fork: https://github.com/3801sadas/ios-sweet (`main`, starts at
    upstream `45263bee51df4a0f55cdf9c649af886399488ddb`).
  - `tools/mkpayload.py`, `tools/adt.py`, `tools/mkadt.py`, `shim/`,
    `.github/workflows/xnu.yml`, `xnu/patches/0001..0081`.
- **`blacktop/darwin-xnu-build`** (xnu-8796 build harness used by CI):
  https://github.com/blacktop/darwin-xnu-build
  - pinned in `.github/workflows/xnu.yml` (`DXB_SHA`).

## hi6250 / BACH2 hardware drivers (reference only)

- **`LineageOS/android_kernel_huawei_hi6250`**, branch `lineage-17.1`:
  https://github.com/LineageOS/android_kernel_huawei_hi6250
  - BACH2 panel DT/header:
    `arch/arm64/boot/dts/auto-generate/config/hi6250/lcdkit/bach2/bach2_boe_nt51021h_10p1_1200p_video.dtsi`,
    `drivers/devkit/lcdkit/lcdkit1.0/include/bach2_boe_nt51021h_10p1_1200p_video.h`
  - backlight LP8556: `drivers/video/fbdev/hisi/dss/backlight/lp8556.c`
  - Elan ts_kit touch: `drivers/devkit/tpkit/3_0/huawei_ts_kit_core.c`,
    `drivers/devkit/tpkit/3_0/panel/elan/elan_ts.c`, `elan_ts.h`
  - boot-fail monitor: `drivers/hwbfm/{bfm,bfr,common}/`
  - LPM3/HiIPCV230 mailbox: `drivers/hisi/mailbox/hisi_mailbox/`,
    `drivers/hisi/mailbox/hisi_mailbox/hisi_mailbox_dev.c`
  - Wi-Fi/BT Hi1102: `drivers/connectivity/hi11xx/hi1102a/`,
    `drivers/connectivity/hisi/wifi/`
  - audio Hi6402: `sound/soc/hisilicon/hi6250_hi6402.c`,
    `hi6250_hi6555c.c`, `drivers/hisi/hi64xx/`, `drivers/hisi/hi64xx_dsp/`
- **`OpenKirin/android_kernel_huawei_hi6250`**,
  **`TeamWin/android_device_huawei_hi6250`** — additional hi6250 references.

## GPU / EAGL / Midgard v5

- **`egemengunel/ios-a5xelte`** branch `gracerlte`:
  https://github.com/egemengunel/ios-a5xelte/tree/gracerlte
  - `gpu/eagl/*`, `docs/a5xelte-gpu-port.md`,
    `docs/a5xelte-ios-gpu-integration.md`, `.github/workflows/mesa-ios.yml`
  - precedent: Mali Midgard Panfrost GLES under an EAGL/OpenGL ES bridge.
- **`wardevsa/ios-a5xelte`** (`main`),
  **`zoltansepsi2021-afk/ios-s7edge`** (`community-v6`),
  **`hoaan1911/ios-on7xelte`** (`main`) — more A53/Midgard ports.
- Note: PanVK does not support Mali-T830 (Midgard v5); Panfrost GLES does.

## Debug / tooling

- **`akshaynexus/iOSPlus10`**:
  https://github.com/akshaynexus/iOSPlus10
  - `0367-negroni-bootlog` (persistent per-boot ring slots at the end of the
    userdata filesystem, `NEGRBOOT`), `0360-negroni-panic-usb` (panic hold +
    USB control channel), README-bootlog/README-panic/README-usb.
  - `op10tool`: `cargo install --git https://github.com/akshaynexus/iOSPlus10 op10tool`
- **`akshaynexus/OneiOS`**:
  https://github.com/akshaynexus/OneiOS
  - `tools/oneios-tool/crates/*`, `oneencoder`, runtime crates.
  - `oneios-tool`: `cargo install --git https://github.com/akshaynexus/OneiOS oneios-tool`
- **`UniXNU/UniXNU`**: https://github.com/UniXNU/UniXNU
  - surveyed: no Kirin/hi6250/board code; UEFI precondition does not exist
    for this device. Not used as a base; kept as a component reference.

## Tracker

- iOSOnAnd tracker: https://hackios.appaiproxy.com
- Device page: https://hackios.appaiproxy.com/device/huawei-mediapad-m5-lite-10
- Skill: https://hackios.appaiproxy.com/SKILL.md (vendored at
  `.claude/skills/iosonand-tracker/SKILL.md`)
- Fork row: `3801sadas/ios-sweet` (fork of `dipa-studio/ios-sweet`, branch `main`).

## Private local reference data (never committed)

- Live M5 Lite FDT (`/sys/firmware/fdt`), `/proc/cmdline`, `/proc/iomem`,
  dmesg, partition start/size, i2c/input/cpufreq sysfs — read-only, collected
  2026-12-17/18.
- Stock BAH2-W19 firmware dump `kernel.img`, `erecovery_kernel.img`,
  `ramdisk.img`, `recovery_ramdisk.img`, `dts.img`, `dto.img`, `bootfail_info.img`,
  `misc.img`, `vbmeta.img` (used only to verify image format/header fields).
- Prior unlock/root project documentation and backups (private).
