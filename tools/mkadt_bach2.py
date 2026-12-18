#!/usr/bin/env python3
"""Build an entry-only BACH2 (Huawei MediaPad M5 Lite 10, hi6250 / Kirin 659)
ADT for the SWEETXNU payload.

Hardware facts from the live BACH2 boot:
- timer at 1.92 MHz, 8x Cortex-A53 in two clusters of four (MPIDR 0..3 and
  0x100..0x103), PL011 at 0xFDF02000, GIC at 0xE82B1000/0xE82B2000.
- Framebuffer at 0x5D000000, 1200x1920, stride 4800 bytes.
- eMMC Arasan at 0xFF390000 IRQ 137.

XNU's pe_arm_get_soc_base_phys() takes the *parent* base from /arm-io "ranges"
cell 1, and every /arm-io child "reg" is an offset from that base. The parent
window here is 0xE0000000..0x100000000, so the child regs are written relative
to it (0x82B1000 -> 0xE82B1000, 0x1DF02000 -> 0xFDF02000). The root-level
fbcon is different: fbcon_probe() calls ml_io_map_wcomb(reg[0], reg[1]) with
no soc offset, so bach2-fbcon stays absolute.
"""
import argparse
import os
from pathlib import Path

import adt
import mkadt


def set_prop(node, name, value):
    for i, (key, flags, _) in enumerate(node.props):
        if key == name:
            node.props[i] = (key, flags, value)
            return
    node.props.append((name, 0, value))


def child(node, name):
    for candidate in node.children:
        if candidate.prop('name') == mkadt.cstr(name):
            return candidate
    raise ValueError(f'missing donor ADT node {name}')


# Kirin 659 SoC MMIO window: pe_arm_get_soc_base_phys() returns ranges cell 1,
# and the arm-io children publish offsets from it.
SOC_BASE = 0xE0000000
SOC_SIZE = 0x20000000
TIMEBASE = 1920000          # 1.92 MHz architected timer
CORTEX_A53 = 1709000000     # 1.709 GHz A53 cluster 0
CORTEX_A53_HI = 2112000000  # 2.112 GHz cluster 1

DRAM_MB = 1024              # 1 GiB at 0x88000000..0xc8000000


def build():
    root = mkadt.build(seed=os.urandom(64), qemu=True)
    set_prop(root, 'compatible', mkadt.cstr('hisilicon,hi6250') +
             mkadt.cstr('AppleARM'))
    chosen = child(root, 'chosen')
    buttons = child(root, 'buttons')
    set_prop(buttons, 'home-button-type', mkadt.u32(1))
    set_prop(buttons, 'button-names', b''.join(mkadt.cstr(name) for name in
                                               ('volup', 'voldown', 'hold')))
    # XNU's single boot_args window, in MiB, from dram-base 0x88000000.
    # 0x88000000..0xc8000000 is one contiguous System RAM range; the 32 KiB
    # hole at 0x87b00000..0x87b07fff stays outside.
    set_prop(chosen, 'dram-base', mkadt.u64(0x88000000))
    set_prop(chosen, 'dram-size', mkadt.u64(DRAM_MB << 20))
    set_prop(chosen, 'firmware-version', mkadt.cstr('bach2-hi6250-entry'))
    set_prop(chosen, 'system-firmware-version', mkadt.cstr('bach2-hi6250-entry'))
    set_prop(chosen, 'display-scale', mkadt.u32(3))
    set_prop(chosen, 'unique-chip-id', mkadt.u64(0x4241433200000001))  # 'BACH2'
    set_prop(chosen, 'chip-id', mkadt.u32(0x8015))
    set_prop(chosen, 'crypto-hash-method', mkadt.cstr('sha2-384'))
    set_prop(chosen, 'certificate-production-status', mkadt.u32(0))
    set_prop(chosen, 'effective-production-status-ap', mkadt.u32(0))
    set_prop(chosen, 'certificate-security-mode', mkadt.u32(1))
    set_prop(chosen, 'effective-security-mode-sep', mkadt.u32(1))
    cpus = child(root, 'cpus')
    cpu0 = child(cpus, 'cpu0')
    set_prop(cpu0, 'compatible', mkadt.cstr('arm,cortex-a53') +
             mkadt.cstr('ARM,v8'))
    set_prop(cpu0, 'reg', mkadt.u32(0x000))
    set_prop(cpu0, 'state', mkadt.cstr('running'))
    set_prop(cpu0, 'timebase-frequency', mkadt.u32(TIMEBASE))
    set_prop(cpu0, 'clock-frequency', mkadt.u32(CORTEX_A53))
    set_prop(cpu0, 'bus-frequency', mkadt.u32(100000000))
    set_prop(cpu0, 'memory-frequency', mkadt.u32(933000000))
    set_prop(cpu0, 'peripheral-frequency', mkadt.u32(TIMEBASE))
    set_prop(cpu0, 'fixed-frequency', mkadt.u32(TIMEBASE))
    set_prop(cpu0, 'cluster-id', mkadt.u32(0))
    set_prop(cpu0, 'cluster-type', mkadt.u32(0))
    set_prop(cpu0, 'die-cluster-id', mkadt.u32(0))
    set_prop(cpu0, 'cluster-core-id', mkadt.u32(0))
    set_prop(cpu0, 'l2-cache-id', mkadt.u32(0))
    set_prop(cpu0, 'l3-cache-id', mkadt.u32(0))
    for logical in range(1, 8):
        cluster, core = divmod(logical, 4)
        mpidr = (cluster << 8) | core
        cpus.children.append(mkadt.node(f'cpu{logical}', [
            ('device_type', mkadt.cstr('cpu')),
            ('compatible', mkadt.cstr('arm,cortex-a53') +
             mkadt.cstr('ARM,v8')),
            ('reg', mkadt.u32(mpidr)),
            ('cpu-id', mkadt.u32(logical)),
            ('cluster-id', mkadt.u32(cluster)),
            ('cluster-type', mkadt.u32(0)),
            ('die-cluster-id', mkadt.u32(cluster)),
            ('cluster-core-id', mkadt.u32(core)),
            ('l2-cache-id', mkadt.u32(cluster)),
            ('l3-cache-id', mkadt.u32(0)),
            ('state', mkadt.cstr('stopped')),
            ('timebase-frequency', mkadt.u32(TIMEBASE)),
            ('clock-frequency', mkadt.u32(CORTEX_A53_HI if cluster else CORTEX_A53)),
            ('bus-frequency', mkadt.u32(100000000)),
            ('memory-frequency', mkadt.u32(933000000)),
            ('peripheral-frequency', mkadt.u32(TIMEBASE)),
            ('fixed-frequency', mkadt.u32(TIMEBASE)),
        ]))
    arm_io = child(root, 'arm-io')
    set_prop(arm_io, 'device_type', mkadt.cstr('bach2-io'))
    set_prop(arm_io, 'compatible', mkadt.cstr('hisilicon,hi6250-io') +
             mkadt.cstr('arm-io'))
    set_prop(arm_io, 'ranges', mkadt.u64(0, SOC_BASE, SOC_SIZE))
    arm_io.children = [n for n in arm_io.children if n.prop('name') ==
                       mkadt.cstr('wdt')]
    # Kirin 659 has a GICv2 distributor plus banked CPU interface, not GICv3.
    arm_io.children.append(mkadt.node('gic', [
        ('compatible', mkadt.cstr('arm,cortex-a15-gic')),
        ('interrupt-controller', mkadt.cstr('master')),
        ('virtual-timer-intid', mkadt.u32(27)),
        ('reg', mkadt.u64(0x82B1000, 0x1000, 0x82B2000, 0x1000)),
    ]))
    # BACH2 framebuffer: 1200x1920, stride 4800 bytes.
    arm_io.children.append(mkadt.node('disp0', [
        ('device_type', mkadt.cstr('display-subsystem')),
        ('compatible', mkadt.cstr('hisilicon,hi6250-display')),
        ('canvas-width', mkadt.u32(1200)),
        ('canvas-height', mkadt.u32(1920)),
    ]))
    # UART0 at 0xFDF02000 IRQ 74.
    arm_io.children.append(mkadt.node('uart0', [
        ('compatible', mkadt.cstr('arm,pl011') + mkadt.cstr('arm,primecell')),
        ('reg', mkadt.u64(0x1DF02000, 0x1000)),
        ('interrupt', mkadt.u32(74)),
    ]))
    root.children = [n for n in root.children if n.prop('name') not in
                     (mkadt.cstr('sweet-fbcon'), mkadt.cstr('sweet-ufs'))]
    # bach2-fbcon: root-level, absolute reg (ml_io_map_wcomb maps reg[0]
    # directly, no soc_base offset). 1200*1920*4 = 0x7D0000 bytes for the
    # console scanout region.
    root.children.append(mkadt.node('bach2-fbcon', [
        ('reg', mkadt.u64(0x5D000000, 1200 * 1920 * 4)),
        ('width', mkadt.u32(1200)),
        ('height', mkadt.u32(1920)),
        ('stride', mkadt.u32(4800)),
    ]))
    # eMMC Arasan at 0xFF390000: root-level, absolute reg.
    root.children.append(mkadt.node('bach2-emmc', [
        ('reg', mkadt.u64(0xFF390000, 0x1000)),
    ]))
    # Mali-T830 MP2 GPU.
    root.children.append(mkadt.node('bach2-gpu', [
        ('compatible', mkadt.cstr('hisilicon,hi6250-mali') +
                       mkadt.cstr('arm,mali-midgard')),
        ('reg', mkadt.u64(0xE8970000, 0x4000)),
        ('interrupt', mkadt.u32(258, 259, 260)),
        ('interrupt-names', mkadt.cstr('JOB') + mkadt.cstr('MMU') +
                            mkadt.cstr('GPU')),
    ]))
    # GPU memory carveout.
    root.children.append(mkadt.node('bach2-gpu-mem', [
        ('reg', mkadt.u64(0x31000000, 0x01a40000)),
    ]))
    # Touch: Elan KTF CYTT21403 at 0xFFD73000 IRQ gpio224.
    root.children.append(mkadt.node('bach2-touch', [
        ('reg', mkadt.u64(0xFFD73000, 0x1000, 0xFFF1D000, 0x1000)),
    ]))
    return root


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    blob = adt.serialize(build())
    args.output.write_bytes(blob)
    print(f'{args.output}: {len(blob)} bytes')
