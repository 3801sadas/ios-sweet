#!/bin/bash
# Stage Apple's open source HFS for the SWEET built-in filesystem (bsd/sweet_hfs).
# dxb runs patches/*.sh from the XNU source root before applying *.patch.
set -euo pipefail

case "${MACHINE_CONFIG:-}" in SWEET|A5XELTE|PRA|BACH2) ;; *) exit 0 ;; esac
[[ "${MACOS_VERSION:-}" == 13.5 ]] || {
    echo 'SWEET HFS integration requires xnu-8796.141.3 (macOS 13.5)' >&2
    exit 1
}
[[ -f bsd/kern/bsd_init.c ]] || exit 1

# hfs-627.100.6 is paired with xnu-8796.141.3 in Apple's macos-135
# release.json. Fetch the immutable commit, never a moving branch/tag.
hfs_sha=31d5ec238dfab485e78a9a30b8b92d13e8914f03
hfs_tmp=$(mktemp -d)
trap 'rm -rf "$hfs_tmp"' EXIT
git init -q "$hfs_tmp"
git -C "$hfs_tmp" fetch -q --depth 1 \
    https://github.com/apple-oss-distributions/hfs "$hfs_sha"
git -C "$hfs_tmp" checkout -q FETCH_HEAD
[[ "$(git -C "$hfs_tmp" rev-parse HEAD)" == "$hfs_sha" ]]

python3 - "$hfs_tmp" <<'PY'
from pathlib import Path
import shutil
import sys

source = Path(sys.argv[1])
target = Path('bsd/sweet_hfs')
if target.exists():
    raise SystemExit(f'refusing to overwrite existing HFS sources: {target}')
# Preserve upstream copyright/license headers; no downloaded sources in git.
for directory in ('core', 'hfs_encodings'):
    shutil.copytree(source / directory, target / directory)

# Read/write files as bytes to avoid UTF-8 decode errors on HFS source files
# that may contain non-UTF-8 bytes (binary data, Latin-1 content, etc.).
def read_bytes(p):
    return Path(p).read_bytes()

def write_bytes(p, data):
    Path(p).write_bytes(data)

# SWEET has no AppleKeyStore (content protection is not built, see
# sweet_hfs_compat.h); skip the key-wrapping include unconditionally.
path = target / 'core' / 'hfs_iokit.h'
text = read_bytes(path)
include = b'#include <AppleKeyStore/AppleKeyStoreFSServices.h>\n'
first = b'int hfs_unwrap_key('
end = b'__END_DECLS'
if text.count(include) != 1 or text.count(first) != 1 or text.count(end) != 1:
    raise SystemExit(f'HFS source changed: {path}')
text = text.replace(include, b'#if 0\n' + include + b'#endif\n')
i, j = text.index(first), text.index(end)
text = text[:i] + b'#if 0\n' + text[i:j].rstrip(b'\n') + b'\n#endif\n\n' + text[j:]
write_bytes(path, text)

# HFS headers are included with quote form from files at target root;
# copy all core/*.h (including the modified hfs_iokit.h) to root so they
# are found regardless of include path.
for h in (target / 'core').glob('*.h'):
    shutil.copy2(h, target / h.name)

# hfs.h is copied from core/ to the root, but its #include "../hfs_encodings/"
# is relative to core/. Fix it to resolve from the new root location.
hfs_h = target / 'hfs.h'
if hfs_h.exists():
    _text = read_bytes(hfs_h)
    _text = _text.replace(b'#include "../hfs_encodings/hfs_encodings.h"',
                          b'#include "hfs_encodings/hfs_encodings.h"')
    write_bytes(hfs_h, _text)

# Add #include "sweet_hfs_compat.h" to hfs.h so every HFS source file that
# includes hfs.h automatically gets the Content Protection compat declarations.
# This does not depend on the makefile $(eval ...) mechanism adding -I flags.
if hfs_h.exists():
    _text = read_bytes(hfs_h)
    if b'#include "sweet_hfs_compat.h"' not in _text:
        # Insert after the last #include in the file
        lines = _text.split(b'\n')
        insert_at = 0
        for idx, line in enumerate(lines):
            if line.startswith(b'#include '):
                insert_at = idx + 1
        lines.insert(insert_at, b'#include "sweet_hfs_compat.h"')
        write_bytes(hfs_h, b'\n'.join(lines))

# Fix #include paths in HFS source files so they resolve without -I flags.
# The makefile $(eval ...) mechanism that adds -I$(SWEET_HFS_ROOT) is not
# working, so we use relative includes instead.
# Files in core/: #include "X.h" -> #include "../X.h"
# Files at root:  #include "X.h" -> #include "./X.h"
for c_file in list((target / 'core').glob('*.c')) + [target / 'sweet_hfs_iokit.c']:
    if not c_file.exists():
        continue
    _text = read_bytes(c_file)
    is_core = c_file.parent.name == 'core'
    prefix = b'../' if is_core else b'./'
    _text = _text.replace(b'#include "hfs.h"', prefix + b'hfs.h"')
    _text = _text.replace(b'#include "hfs_encodings/', prefix + b'hfs_encodings/')
    write_bytes(c_file, _text)
PY

# Kernel builds use -nostdinc; HFS's kext-config.h needs the SDK's target macros.
hfs_sdk=$(xcrun --sdk macosx --show-sdk-path)
cp "$hfs_sdk/usr/include/TargetConditionals.h" bsd/sweet_hfs/
echo "Staged hfs-627.100.6 ($hfs_sha) for SWEET"
