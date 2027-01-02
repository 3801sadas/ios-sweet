# ios-sweet

**Apple's iOS 16 running on a Redmi Note 10 Pro (`sweet`) and a Huawei MediaPad M5 Lite 10 (`BACH2`).**

This project ports Apple's open-source XNU kernel (xnu-8796, the iOS 16 generation) to:

- **`sweet`** — Xiaomi Redmi Note 10 Pro (Qualcomm SM7150 / Snapdragon 732G). On top of it runs the **unmodified iOS 16.7.16 (20H392) userland of the iPhone X**: launchd, the system daemons, backboardd, SpringBoard and the stock apps. As of **2026-10-18** the phone boots to the **iOS home screen**.
- **`BACH2`** — Huawei MediaPad M5 Lite 10, BAH2-W19 (hi6250 / Kirin 659, 8× Cortex-A53, 4 GB RAM, Mali-T830 MP2). Phase A bring-up: boot the XNU kernel from p30 and get early console output to the framebuffer. The iOS userland is not yet running on BACH2.

> Experimental bring-up, not a usable phone OS. Many things are missing or stubbed (see below), and Apple's security model is mostly switched off. `sweet` installs into the `userdata` partition and so **erases Android's user data**. BACH2 Phase A only flashes p30 and does not touch userdata.


## What works

| Area | State (`sweet`) | State (`BACH2`) |
| --- | --- | --- |
| Boot | Stock Xiaomi bootloader → `fastboot boot` of our shim → XNU. Nothing is flashed to the boot partitions | Stock Huawei fastboot → `fastboot flash kernel` p30 (or rooted `dd`) → shim loader → XNU. Phase A under bring-up: XNU enters but currently panics early in DTrace/blist code before the fbcon console |
| CPU | 6 of the 8 cores (the six Cortex-A55s) via PSCI, 16K pages, GICv3 interrupts, timers | 8× Cortex-A53, PSCI, GICv2, arch timer 1.92 MHz (not yet SMP bring-up) |
| Memory | About 3.95 GiB of the upper DDR bank | 1 GiB XNU window `0x88000000..0xC8000000`; FB carveout `0x5D000000` |
| Storage | Own UFS host driver; the iOS root is a journaled HFS+ volume in `userdata`, read/write | eMMC SDHCI `0xFF390000` IRQ 137; not yet wired as root |
| iOS userland | Real iPhone X 16.7.16 root filesystem and shared cache; launchd and the system daemons run | Not yet (Phase A = kernel only, no root filesystem) |
| Display | Kernel IOSurface + IOMobileFramebuffer (`AppleCLCD`) services; CoreAnimation renders in software; frames are copied into the bootloader's framebuffer. Presented to iOS as an iPhone X panel (1125×2436) | Framebuffer `0x5D000000` 1200×1920 stride 4800 mapped via `bach2-fbcon` ADT node; fbcon init patched (0226), but early boot currently stops in DTrace/blist diagnostics before text output |
| GUI | backboardd, SpringBoard, lock screen, home screen, Control Center, notification center, Settings | Not yet |
| Touch | Goodix GT9896 over I²C (GENI), rail enabled through RPMh, delivered as HID digitizer events | Elan KTF `ekth5512c` on `ts_kit` (FDT known); driver not yet ported |
| Buttons | Power, volume up/down (PMIC through SPMI) as HID consumer keys; lock/wake works | HI6555 PMIC PONKEY known; not yet ported |
| Battery | IOPMPowerSource service (static 100 %, charging icon; real fuel-gauge readout prepared) | Not yet |
| Device identity | iPhone X (`iPhone10,3` / `D22AP`): no Home button, gesture UI | `BACH2`, chip-id `0x8015` (ADT) |
| Activation | Native "Hactivation" path of mobileactivationd, chosen through device-tree security status. No Apple servers involved | Not yet |

## What does not work (yet)

- **Navigation:** you cannot leave an app (the home gesture and AssistiveTouch Home do nothing yet).
- **No Wi-Fi, Bluetooth, cellular, audio, camera, sensors, GPS or SEP / Face ID.** Daemons for them start and fail or keep relaunching.
- **No GPU.** Everything is drawn by the CPU at roughly 20–30 fps. The two Cortex-A76 cores are not used yet.
- **Few apps.** The image has only what is on the system volume. There is no App Store, no Apple ID, and some Settings pages are empty.
- **Slow boot:** about 4 minutes on the Apple logo.
- **Security is off:** permissive code signing (AMFI) and sandbox policies, a stub AppleKeyStore, no data protection. Do not put anything personal on it.

## How it boots

### `sweet` (Redmi Note 10 Pro)

```
ABL (stock Xiaomi bootloader, unlocked)
  -> fastboot boot shim-boot.img              (temporary; nothing is flashed to boot)
     -> shim: own MMU setup, reads the live FDT, loads the payload from the ramdisk
        -> XNU Mach-O + generated Apple Device Tree (ADT) + boot-args
           -> XNU -> UFS driver -> HFS+ root in the userdata partition
              -> dyld + shared cache -> launchd -> daemons -> backboardd + SpringBoard
```

There is no serial port (the debug UART is wired as SPI on this board). The kernel draws its console into the framebuffer that ABL leaves at `0x9c000000`, and keeps a persistent 4 MiB log ring at the end of `userdata`. You read that log from OrangeFox recovery with `tools/sweet-log-pull.sh`, so you don't have to film the screen.

### `BACH2` (Huawei MediaPad M5 Lite 10)

```
LK (stock Huawei fastboot, unlocked)
  -> fastboot flash kernel bach2-xnu.img   (writes p30, 24 MiB; or rooted dd)
     -> shim: own MMU setup, reads the live FDT, loads the SWEETXNU payload
        -> XNU Mach-O + generated Apple Device Tree (ADT) + boot-args
           -> XNU -> early bring-up -> (currently early DTrace/blist panic before fbcon; no root yet)
```

- p30 start LBA = 901120 (440 MiB). Flash routes: `fastboot flash kernel IMG` (guaranteed restore path) or rooted `dd if=IMG of=/dev/block/mmcblk0 bs=1048576 seek=440 conv=notrunc` with readback sha256.
- `fastboot boot` / `fastboot flash boot` / `fastboot flash ramdisk` are **not** used on BACH2.
- The M5 Lite is **not latched** into recovery (`enter_recovery=0`), so a normal power-on loads p30 — exactly what we need.
- Console debug: persistent 4 MiB PRALOG1 ring at the tail of p27 (`LBA 794623..802815`), pulled with `m5tool boot-log pull` and decoded with `m5tool boot-log decode`. No serial port; UART0 `0xFDF02000` is routed to fbcon via `gPESF` (framebuffer console).
- Early console requires cmdline `debug=0xc serial=3 -enable_kprintf_spam` (DEVELOPMENT build mutes `kprintf()` otherwise). Patch `0225` fixes the early-console low-VA reservation; patch `0226` makes `fbcon_init()` idempotent so the second `serial_init()` call doesn't wipe the screen.
- **Current blocker (2027-01-02):** early boot still panics in DTrace/blist code before fbcon initialises. Recent panics: `dtrace_glue.c:672 Assertion failed: align != 0`, `vmem_alloc: failure after blist_resize!`, `vmem_alloc: zero size`, `blist_meta_alloc: allocation too large`, `blst_radix_free: freeing free block`. Patches `0227`–`0231` are diagnostics and workarounds for this path; see `NOTES.md` for the latest verified state.

## How to do it yourself

You need a Redmi Note 10 Pro (`sweet`, global or Indian variant, SM7150) with an **unlocked bootloader**, a Linux PC, and a GitHub account for the kernel build. This is the exact path used for the screenshots above; other variants or firmware may need changes. **Everything on `userdata` is lost.** Bootloaders, recovery, modem and persist partitions are never touched.

### 0. Back up the phone

Boot OrangeFox (or any recovery with adb root) temporarily and pull at least `persist`, `modemst1`, `modemst2`, `fsg`, `fsc` and `boot`, `dtbo`, `vbmeta`. They contain per-device calibration data. Keep them off git; `.gitignore` already excludes `backup/`, `dtb/` and `recovery/`.

The shim needs the stock DTB. Unpack your phone's stock `boot.img`:

```sh
python3 tools/unpack_bootv2.py backup/boot.img dtb/boot_unpacked   # -> dtb/boot_unpacked/dtb
```

### 1. Build the kernel

The kernel builds on GitHub's macOS runners with [blacktop/darwin-xnu-build](https://github.com/blacktop/darwin-xnu-build). The workflow fetches xnu-8796, applies `xnu/patches/` in order, and also stages the pinned open-source libpthread, HFS and BearSSL sources it needs. Fork the repo (public repos get free macOS minutes) and run:

```sh
gh workflow run xnu.yml -R YOU/ios-sweet
gh run download RUN_ID -R YOU/ios-sweet -n xnu-kernel -D xnu/out
```

To check a patch locally before spending a CI run, `tools/xnu-cc.py` replays the compile commands of a previous CI log for single files.

### 2. Build the iOS root image

Download the iPhone X (iPhone10,3) iOS 16.7.16 (20H392) IPSW from Apple. Then, on Linux, with `apfs-fuse`, `hfsprogs` and sudo:

```sh
# OS, SystemOS and AppOS disk images from the IPSW (see BuildManifest.plist for their names)
tools/mkiosroot.sh OS.dmg SystemOS.dmg AppOS.dmg ios16-root.img 16G
sudo fsck.hfsplus -fy ios16-root.img
sudo mount -t hfsplus -o loop,force ios16-root.img /mnt/iosroot
sudo python3 tools/sweet-root-tweaks.py /mnt/iosroot
sudo umount /mnt/iosroot
img2simg ios16-root.img ios16-root.simg
```

`mkiosroot.sh` copies the OS volume and both cryptexes into one case-sensitive journaled HFS+ volume. It adds the dyld cache links, the plain system keybag and the log directories the daemons expect. `sweet-root-tweaks.py` applies the bring-up changes: it skips Setup, seeds the activation state, removes the baseband daemon, disables the watchdogs that kill slow apps and the crash-looping media paths, and so on. The script's header explains each change.

The device tree builder copies `/product` from the real iPhone X device tree, which MobileGestalt needs. Extract it once, without downloading the whole IPSW:

```sh
python3 tools/remotezip.py IPSW_URL DeviceTree.d22ap.im4p research/ipsw-x/dt
ipsw img4 im4p extract research/ipsw-x/dt/Firmware/all_flash/DeviceTree.d22ap.im4p -o research/ipsw-x/d22ap.adt
```

### 3. Build the boot image

Needs `aarch64-linux-gnu-gcc` and `mkbootimg`.

```sh
python3 tools/mkadt.py shim/out/sweet.adt --highmem
python3 tools/mkpayload.py xnu/out/kernel.development.sweet shim/out/sweet.adt shim/out/payload.bin \
    --cmdline 'debug=0xc serial=3 cpus=6 keepsyms=1 -enable_kprintf_spam -noprogress rd=ufsroot0 unentitled_ios_sim_launch=1 ignition_level=1 wdt_test=no_user_checkin ufsrw=1 rootrw=1 launchd_unsecure_cache=1 wdt=-1 sweetfb_noconsole=1 sweetfb_hz=30'
shim/build.sh ../shim/out/payload.bin      # -> shim/out/shim-boot.img
```

What the less obvious boot-args do:

| Boot-arg | Effect |
| --- | --- |
| `rd=ufsroot0 ufsrw=1 rootrw=1` | Root on the `userdata` partition, writable |
| `cpus=6` | Start the six A55 cores; `cpus=1` is the safe fallback |
| `launchd_unsecure_cache=1` | launchd accepts its job cache without AMFI |
| `wdt=-1 wdt_test=no_user_checkin` | No hardware watchdog |
| `sweetfb_noconsole=1` | Stop drawing kernel text over the GUI. It still goes to the persistent log; panics are drawn |
| `sweetfb_hz=30` | Panel refresh rate of the CPU copy |
| `sweettouch=0`, `sweetkeys=0` | Disable the touch or button driver |

### 4. Flash the root and boot

```sh
fastboot -S 512M flash userdata ios16-root.simg   # ~7 minutes; do not unplug
# Xiaomi's fastboot often hangs after a large flash: re-enter fastboot with Power + Volume down
fastboot boot shim/out/shim-boot.img
```

The first boot takes about 4–5 minutes on the Apple logo, then the lock screen appears. Swipe up to unlock. To get back to fastboot, hold Power + Volume down.

### 5. Read the kernel log

```sh
fastboot boot recovery/recovery.img        # OrangeFox, temporary
tools/sweet-log-pull.sh logs/boot.txt      # 4 MiB console ring from the end of userdata
adb reboot bootloader
```

The log contains crash reports with backtraces (`CRASH name ...`), IOKit traces of backboardd and SpringBoard, and the drivers' `SWEET ...` lines. `tools/sweet-crash.py` symbolicates them against the shared cache.

### QEMU

`tools/qemu-sweet.py` boots the same kernel on QEMU `virt` with a test RAM-disk root. It is useful for kernel-only changes; see `NOTES.md`.

### BACH2 kernel build (CI)

The BACH2 kernel builds on GitHub's macOS runners with [blacktop/darwin-xnu-build](https://github.com/blacktop/darwin-xnu-build). The workflow (`.github/workflows/xnu.yml`) is triggered on push to `main` (paths `xnu/patches/**` and `.github/workflows/xnu.yml`) or via `gh workflow run xnu.yml`. It applies `xnu/patches/*.patch` in order, builds `xnu-8796` for `MACHINE_CONFIG=BACH2` `KERNEL_CONFIG=DEVELOPMENT`, runs an LSE instruction check (Cortex-A53 has none), and uploads `kernel.development.bach2` as the `xnu-kernel` artifact.

```sh
gh workflow run xnu.yml -R 3801sadas/ios-sweet
gh run download RUN_ID -R 3801sadas/ios-sweet -n xnu-kernel -D xnu/out
```

macOS-15 runners can take a while to be assigned. If a push run stalls in the queue, dispatch manually with `gh workflow run xnu.yml`.

The build is DEVELOPMENT, so the boot-args must include `debug=0xc serial=3 -enable_kprintf_spam` for `kprintf()` to print. `m5tool image verify` hard-gates these three args.

### BACH2 boot image build & verify

```sh
cd tools/m5tool
cargo build --release
./target/release/m5tool image build --loader shim/bach2/outxnu/loader.bin \
    --kernel xnu/out/kernel.development.bach2 --adt shim/bach2/outxnu/adt-bach2.bin \
    --cmdline 'debug=0xc serial=3 cpus=4 keepsyms=1 rd=sdhcroot0 emmcroot=userdata emmcprobe=1 emmcwrite=1 rootrw=1 unentitled_ios_sim_launch=1 launchd_unsecure_cache=1 ignition_level=1 wdt_test=no_user_checkin wdt=-1 emmcstats=1 pralog=1 praloglba=794623 sweetfb_noconsole=1 a5fb_noconsole=1 a5fb_keep_on=1 sweetfb_hz=1 sweetsample=Setup praexecskip=locationd,WirelessRadioManagerd,fairplayd.H2,bluetoothd,nanotimekitcompaniond,CommCenter bootfailclear=1 -enable_kprintf_spam' \
    --output bach2-xnu-boot.img
./target/release/m5tool image verify bach2-xnu-boot.img --partition p30
```

The image must pass all gates: boot v0 header, gzip → arm64 Image (`ARMd`), `SWEETXNU` payload, ADT with `dram-size=0x40000000` and `bach2-fbcon` 1200×1920 stride 4800, every critical cmdline arg, and size ≤ 24 MiB (p30 gate). The sha256 is printed before any flash.

## Repository layout

| Path | What |
| --- | --- |
| `shim/` | Bare-metal boot shim (C + asm) packed as an Android boot.img v2 (`sweet`); `shim/bach2/` BACH2 loader (`start.S`, `boot_main.c`, `console.c`, `xnu_jump.S`, `xnu_boot.ld`, `build-xnu.sh`) |
| `xnu/patches/` | The XNU patch series (applied in order by CI), plus staging scripts for libpthread, HFS and BearSSL. BACH2 series `0216–0231` |
| `.github/workflows/xnu.yml` | Kernel CI build (macos-15, `MACHINE_CONFIG=BACH2`, `KERNEL_CONFIG=DEVELOPMENT`) |
| `tools/m5tool/` | BACH2 host CLI (Rust): `image build/verify`, `boot-log pull/decode`, `phone preflight/backup/ring-pull` |
| `tools/mkadt_bach2.py` | Generates the BACH2 ADT (hisilicon,hi6250, 8 CPUs, `bach2-fbcon` 0x5D000000, `bach2-emmc`, GIC, UART) |
| `tools/mkadt.py` | Generates the Apple Device Tree from sweet's MMIO layout and the iPhone X identity |
| `tools/mkpayload.py` | Packs kernel + ADT + boot-args into the shim payload |
| `tools/mkiosroot.sh` | Builds the HFS+ iOS root from the IPSW images |
| `tools/sweet-root-tweaks.py` | Bring-up changes to the root (Setup skip, activation, daemons) |
| `tools/sweet-log-pull.sh`, `sweet-log.py` | Read the persistent kernel log from recovery |
| `tools/sweet-crash.py` | Symbolicate console crash reports |
| `tools/xnu-cc.py` | Local single-file compile check from a CI log |
| `tools/qemu-sweet.py` | QEMU test boots with framebuffer text decoding |
| `tools/adt.py`, `remotezip.py`, `unpack_bootv2.py`, `sparsediff.py` | Helpers |
| `NOTES.md` | Detailed engineering log: every boot, crash and decision, plus hardware facts |
| `PLAN.md` | BACH2 full port workflow: partition map, cmdline gates, step-by-step roadmap, risk register |

Not in git: partition backups, live device trees, recovery images, Apple firmware and root images, and downloaded or generated build trees. They contain device serials and calibration data, or Apple's copyrighted files.

## Kernel patches

| # | What |
| --- | --- |
| 0001–0009 | Toolchain compatibility, SWEET machine config, non-PAC arm64, stubs for Apple-internal pieces |
| 0010–0018 | Early framebuffer console, physmap fix, PRNG without corecrypto, device-tree platform expert, timer PPI, boot CPU driver |
| 0019–0020 | Apple open-source libpthread kernel provider; BearSSL AES |
| 0021–0027 | RAM-disk root, mockfs, SHA-256, minimal AMFI, Apple open-source HFS+, MD5 |
| 0028–0034 | UFS host driver and root device, read/write root, DMA above 4 GiB |
| 0035–0045 | Entitlements, bindfs, AppleKeyStore stub, IOWatchdog, console crash reports |
| 0046 | IOSurface (IOCoreSurfaceRoot) and IOMobileFramebuffer (AppleCLCD) services |
| 0047–0055 | Diagnostics: persistent log, /dev/null tee, IOKit trace, heap strings and user stack sampler on crash; permissive Sandbox policy; HFS rename-swap; AppleKeyStore selectors |
| 0056–0057 | Throttled panel copy; no external identity resolver |
| 0058 | HID event services. Apple's IOHIDFamily-1915.140.3 user client and event queue, matching the iOS 16.7 userland |
| 0059 | iPhone X identity (`hw.product` / `hw.target` from the device tree) |
| 0060 | Power and volume keys over SPMI; touch over GENI I²C |
| 0061 | Present the display as 1125×2436 |
| 0062 | RPMh regulator vote for the touch rail; battery power source |
| 0063 | GENI FIFO packing fix and the Goodix GT9896 protocol |
| 0064 | Grant PRIV_WORK_INTERVAL (UIKit's CoreAnimation work interval) |
| 0065 | SMP: secondary A55 cores via PSCI CPU_ON |
| 0066–0067 | Fault-region crash info; console mute |
| 0068 | IOSurface lookup semantics for already-mapped surfaces |
| 0069 | Batched persistent-log flushes |
| 0216–0219 | **BACH2:** board target (`config/MASTER.arm64.bach2`, `Makedefs/MakeInc.def`), `pexpert/arm64/BACH2.h`, guard widening (`KernelConfigTables.cpp`, `pe_serial.c`, `IOKitBSDInit.cpp`) |
| 0220 | **BACH2:** p48 `bootfailclear` XIFB zero patch |
| 0221 | **BACH2:** share PRA paths |
| 0222 | **BACH2:** sweet early arm64 config |
| 0225 | **BACH2:** sweet early console init — pmap low-VA reservation fix (computed `max(default, (1+fb_blocks)*ARM_TT_L2_SIZE)`, 12 MB BACH2/PRA) |
| 0226 | **BACH2:** fbcon idempotent init — `fbcon_initialized` guard so `serial_init()` called twice doesn't wipe stage 19 / first kprintf line |
| 0227 | **BACH2:** DTrace `dt_kmem_alloc_aligned_tag` assertf diagnostic — prints `size`, `kmflag`, `tag`, `caller` for `align != 0` |
| 0228 | **BACH2:** replace DTrace blist-backed `vmem` with a monotonic ID counter (full blist removal from vmem path) |
| 0229 | **BACH2:** tolerate zero-size requests in DTrace `vmem_alloc` instead of panicking |
| 0230 | **BACH2:** diagnostic caller recording in `blist_alloc` for the `allocation too large` panic |
| 0231 | **BACH2:** diagnostic caller recording in `blist_free` for the `freeing free block` panic |

## Key hardware facts

- RAM: payloads use the upper bank, `0x100000000` + `0xfcc00000` (about 3.95 GiB), above Qualcomm's protected carve-outs.
- GICv3 with security extensions: the timer goes through Group 1 IRQ (virtual timer INTID 19), not FIQ as on Apple silicon.
- PSCI through `smc`, 19.2 MHz timer, ARMv8.2 without pointer authentication. MPIDR uses Aff1 for the core number.
- Panel: 1080×2400 DSC video mode, continuous splash from ABL, no refresh kick needed.
- Touch: Goodix GT9896 at I²C `0x5d` on QUP SE7 (`0xa84000`), powered by PM6150L LDO11 through RPMh.
- Buttons: power and volume down on the PM6150 PON block, volume up on PM6150L GPIO2 (SPMI SID 4).

More in [`NOTES.md`](NOTES.md).

## Credits

Built on Apple's open-source releases (xnu, IOHIDFamily, libpthread, hfs), [BearSSL](https://bearssl.org), [blacktop/darwin-xnu-build](https://github.com/blacktop/darwin-xnu-build), [ipsw](https://github.com/blacktop/ipsw), Qualcomm/Xiaomi's published Linux kernel sources for the hardware details, and [OrangeFox Recovery](https://orangefox.download). iOS itself is Apple's and is not distributed here.
