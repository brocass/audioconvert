#!/usr/bin/env python3
"""Repair MinGW auto-import IAT slots that GNU ld leaves unresolved."""
from __future__ import annotations
import re
import struct
import subprocess
import sys
from pathlib import Path


def u16(data: bytes, off: int) -> int:
    return struct.unpack_from('<H', data, off)[0]


def u32(data: bytes, off: int) -> int:
    return struct.unpack_from('<I', data, off)[0]


STARTUP_IMPORTS = {'GetModuleHandleA', 'LoadLibraryA', 'GetProcAddress', 'Sleep'}


def main(path: Path) -> None:
    data = bytearray(path.read_bytes())
    pe = u32(data, 0x3C)
    num_sections = u16(data, pe + 6)
    opt_size = u16(data, pe + 20)
    opt = pe + 24
    magic = u16(data, opt)
    dd_off = opt + (112 if magic == 0x20B else 96)
    image_base = struct.unpack_from('<Q', data, opt + 24)[0] if magic == 0x20B else u32(data, opt + 28)
    import_rva, _import_size = struct.unpack_from('<II', data, dd_off + 8)

    sections = []
    sec_table = opt + opt_size
    for i in range(num_sections):
        off = sec_table + i * 40
        name = bytes(data[off:off + 8]).rstrip(b'\0').decode('ascii', 'replace')
        vsize, va, raw_size, raw_ptr = struct.unpack_from('<IIII', data, off + 8)
        sections.append({'name': name, 'vsize': vsize, 'va': va,
                         'raw_size': raw_size, 'raw_ptr': raw_ptr, 'header': off})

    idata = next(s for s in sections if s['name'] == '.idata')

    def rva_to_off(rva: int) -> int:
        for s in sections:
            if s['va'] <= rva < s['va'] + max(s['vsize'], s['raw_size']):
                return s['raw_ptr'] + rva - s['va']
        raise ValueError(f'RVA {rva:#x} is outside all sections')

    def u64_rva(rva: int) -> int:
        return struct.unpack_from('<Q', data, rva_to_off(rva))[0]

    def cstr(rva: int, skip_hint: bool = True) -> str:
        off = rva_to_off(rva) + (2 if skip_hint else 0)
        end = data.index(0, off)
        return data[off:end].decode('ascii', 'replace')

    descriptors = []
    off = rva_to_off(import_rva)
    while True:
        oft, stamp, chain, name_rva, ft = struct.unpack_from('<IIIII', data, off)
        if not (oft or stamp or chain or name_rva or ft):
            break
        descriptors.append({'off': off, 'oft': oft or ft, 'ft': ft,
                            'name': cstr(name_rva, skip_hint=False)})
        off += 20

    # IAT slots that executable code actually calls or jumps through.
    disasm = subprocess.check_output(['objdump', '-d', str(path)], text=True, errors='replace')
    referenced = set()
    for addr in re.findall(r'#\s+([0-9a-fA-F]+)\s+<__imp_', disasm):
        rva = int(addr, 16) - image_base
        if idata['va'] <= rva < idata['va'] + idata['vsize']:
            referenced.add(rva)

    name_rvas = []
    for d in descriptors:
        i = 0
        while True:
            v = u64_rva(d['oft'] + 8 * i)
            if not v:
                break
            name_rvas.append(v)
            i += 1
    name_start = min(name_rvas)

    sorted_fts = sorted(d['ft'] for d in descriptors)
    planned = []
    for d in descriptors:
        n = 0
        while u64_rva(d['oft'] + 8 * n):
            n += 1
        fts_after = [ft for ft in sorted_fts if ft > d['ft']]
        end = min(fts_after[0] if fts_after else name_start, name_start)
        refs = sorted(r for r in referenced if d['ft'] <= r < end and (r - d['ft']) % 8 == 0)
        max_index = max(((r - d['ft']) // 8 for r in refs), default=n - 1)
        if max_index < n:
            continue
        original = [u64_rva(d['oft'] + 8 * i) for i in range(n)]
        extras = []
        for i in range(n + 1, max_index + 1):
            v = u64_rva(d['ft'] + 8 * i)
            extras.append(v if v else (original[-1] if original else v))
        # GNU ld leaves CRT imports (GetModuleHandleA, LoadLibraryA,
        # GetProcAddress, Sleep) after the null terminator of a kernel32
        # descriptor. Other trailing slots belong to other DLLs; patching
        # those with the wrong DLL would break module loading.
        extra_names = [cstr(v) for v in extras]
        if not extra_names or not all(name in STARTUP_IMPORTS for name in extra_names):
            continue
        # The loader stops at the first null, so insert one filler entry at
        # that slot to keep the referenced IAT slots aligned with their names.
        filler = extras[0] if extras else (original[-1] if original else 0)
        values = original + [filler] + extras + [0]
        planned.append((d, values, refs, extra_names))

    if not planned:
        print('  import table already complete')
        return

    needed = sum(len(values) * 8 for _d, values, _refs, _names in planned)
    occupied = sorted((s['raw_ptr'], s['raw_ptr'] + max(s['raw_size'], 1)) for s in sections)
    gap = None
    for (start, end), (next_start, _next_end) in zip(occupied, occupied[1:]):
        candidate = (start + 7) & ~7
        if candidate >= idata['raw_ptr'] + idata['vsize'] and candidate + needed <= next_start:
            gap = candidate
            break
    if gap is None:
        raise RuntimeError(f'no file gap large enough for {needed} bytes of import tables')

    cursor = gap
    for d, values, refs, names in planned:
        struct.pack_into(f'<{len(values)}Q', data, cursor, *values)
        new_oft = idata['va'] + cursor - idata['raw_ptr']
        struct.pack_into('<I', data, d['off'], new_oft)
        print(f"  {d['name']}: repaired {len(refs)} IAT slot(s): {', '.join(names)}")
        cursor += len(values) * 8

    end_raw = (cursor + 7) & ~7
    idata['vsize'] = end_raw - idata['raw_ptr']
    idata['raw_size'] = end_raw - idata['raw_ptr']
    struct.pack_into('<II', data, idata['header'] + 8, idata['vsize'], idata['va'])
    struct.pack_into('<II', data, idata['header'] + 16, idata['raw_size'], idata['raw_ptr'])
    path.write_bytes(data)
    print(f'  repaired {len(planned)} import descriptor(s) in {path.name}')


if __name__ == '__main__':
    main(Path(sys.argv[1]))
