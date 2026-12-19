#!/bin/bash
# Stage Apple's open source HFS for the SWEET built-in filesystem (bsd/sweet_hfs).
# dxb runs patches/*.sh from the XNU source root before applying *.patch.
set -eu

case "${MACHINE_CONFIG}" in
SWEET|A5XELTE|PRA|BACH2)
    ;;
*)
    exit 0
    ;;
esac
if [ "${MACOS_VERSION:-}" = "13.5" ]; then
    echo 'SWEET HFS integration requires xnu-8796.141.3 (macOS 13.5)' >&2
    exit 1
fi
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
[ "$(git -C "$hfs_tmp" rev-parse HEAD)" = "$hfs_sha" ] || exit 1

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
    _text = _text.replace(b'#include "hfs_encodings/', b'#include "hfs_encodings/')
    # Add sweet_hfs_compat.h include
    if b'#include "hfs_encodings/hfs_encodings.h"' in _text:
        _text = _text.replace(b'#include "hfs_encodings/hfs_encodings.h"',
                          b'#include "hfs_encodings/hfs_encodings.h"\n#include "sweet_hfs_compat.h"\n')
    else:
        # No hfs_encodings.h include - add sweet_hfs_compat.h at the beginning
        _text = b'#include "sweet_hfs_compat.h"\n' + _text
    write_bytes(hfs_h, _text)

# Fix #include paths in HFS source files so they resolve without -I flags.
# Files in core/: #include "X.h" -> #include "../X.h"
# Files at root:  #include "X.h" -> #include "./X.h"
for c_file in list((target / 'core').glob('*.c')) + [target / 'sweet_hfs_iokit.c']:
    if not c_file.exists():
        continue
    _text = read_bytes(c_file)
    is_core = c_file.parent.name == 'core'
    prefix = b'../' if is_core else b'./'
    _text = _text.replace(b'#include "hfs.h"', b'#include "' + prefix + b'hfs.h"')
    _text = _text.replace(b'#include "hfs_encodings/', b'#include "' + prefix + b'hfs_encodings/')
    # Add sweet_hfs_compat.h include for Content Protection stubs and RL_OVERLAP* enum
    compat_include = b'#include "sweet_hfs_compat.h"\n'
    if b'#include "sweet_hfs_compat.h"' not in _text:
        # If file includes hfs.h, add compat after hfs.h include line
        hfs_include = b'#include "' + prefix + b'hfs.h"\n'
        if hfs_include in _text:
            _text = _text.replace(hfs_include, hfs_include + compat_include)
        else:
            # No hfs.h include - add compat at the very top of the file
            _text = compat_include + _text
    write_bytes(c_file, _text)
PY

# Kernel builds use -nostdinc; HFS's kext-config.h needs the SDK's target macros.
# Add include paths so sweet_hfs_compat.h and TargetConditionals.h are found.
hfs_sdk=$(xcrun --sdk macosx --show-sdk-path)
cp "$hfs_sdk/usr/include/TargetConditionals.h" bsd/sweet_hfs/
# Add -I/-isystem flags for HFS object files so they find sweet_hfs_compat.h
# (in bsd/sweet_hfs/), TargetConditionals.h (copied to bsd/sweet_hfs/), and
# kext-config.h (in bsd/sweet_hfs/core/).
cat >> bsd/conf/files << EOF
# SWEET HFS: add include paths for sweet_hfs_compat.h and TargetConditionals.h
	\$(foreach o,\$(SWEET_HFS_OBJS),\$(eval \$(o)_CFLAGS_ADD += -I\$(SRCROOT)/bsd/sweet_hfs -I\$(SRCROOT)/bsd/sweet_hfs/core -isystem$hfs_sdk/usr/include))

EOF
echo "Staged hfs-627.100.6 ($hfs_sha) for SWEET"
