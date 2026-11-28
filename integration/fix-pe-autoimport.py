#!/usr/bin/env python3
"""Repair MinGW auto-import IAT slots that GNU ld leaves unresolved.

GNU ld can emit references to __imp_* slots after the null terminator of an
import descriptor's lookup table. Windows then treats the hint/name RVA in
that slot as a function address and faults before main(). Rebuild the lookup
tables (and add descriptors when the trailing slots belong to another DLL)
from the RVAs still present in the on-disk IAT.
"""
from __future__ import annotations

import os
import re
import shutil
import struct
import subprocess
import sys
from pathlib import Path


def u16(data: bytes, off: int) -> int:
    return struct.unpack_from('<H', data, off)[0]


def u32(data: bytes, off: int) -> int:
    return struct.unpack_from('<I', data, off)[0]


def align(value: int, alignment: int) -> int:
    return (value + alignment - 1) & ~(alignment - 1)


def main(path: Path) -> None:
    data = bytearray(path.read_bytes())
    pe = u32(data, 0x3C)
    num_sections = u16(data, pe + 6)
    opt_size = u16(data, pe + 20)
    opt = pe + 24
    magic = u16(data, opt)
    section_alignment = u32(data, opt + 32)
    file_alignment = u32(data, opt + 36)
    image_size_off = opt + 56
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
        fields = struct.unpack_from('<IIIII', data, off)
        if not any(fields):
            break
        oft, stamp, chain, name_rva, ft = fields
        descriptors.append({'off': off, 'oft': oft or ft, 'ft': ft,
                            'name_rva': name_rva,
                            'name': cstr(name_rva, skip_hint=False),
                            'fields': fields})
        off += 20

    # IAT slots that executable code actually calls or jumps through.
    disasm = subprocess.check_output(['objdump', '-d', str(path)], text=True, errors='replace')
    max_rva = max(s['va'] + max(s['vsize'], s['raw_size']) for s in sections)
    referenced = set()
    for addr in re.findall(r'#\s+([0-9a-fA-F]+)\s+<__imp_', disasm):
        rva = int(addr, 16) - image_base
        if 0 <= rva < max_rva:
            referenced.add(rva)

    # Slots the loader will fill from the current lookup tables.
    covered = set()
    name_rvas = []
    known_symbol_dll: dict[str, str] = {}
    for d in descriptors:
        i = 0
        while True:
            v = u64_rva(d['oft'] + 8 * i)
            if not v:
                break
            covered.add(d['ft'] + 8 * i)
            name_rvas.append(v)
            known_symbol_dll.setdefault(cstr(v), d['name'].lower())
            i += 1

    orphan_refs = sorted(referenced - covered)
    if not orphan_refs:
        print('  import table already complete')
        return

    name_start = min(name_rvas)
    descriptor_dlls = {d['name'].lower() for d in descriptors}
    name_rva_by_dll = {d['name'].lower(): d['name_rva'] for d in descriptors}
    orphan_names = set()

    def hint_name(rva: int) -> str | None:
        try:
            return cstr(rva)
        except (ValueError, UnicodeDecodeError):
            return None

    candidates: dict[str, set[str]] = {}
    for rva in orphan_refs:
        v = u64_rva(rva)
        if not v:
            continue
        name = hint_name(v)
        if name:
            orphan_names.add(name)

    nm = os.environ.get('NM') or shutil.which('llvm-nm') or shutil.which('nm')
    lib_dir = os.environ.get('MINGW_LIB_DIR')
    if orphan_names and not nm:
        raise RuntimeError('llvm-nm or nm is required to map imports to DLLs')
    if orphan_names and not lib_dir:
        raise RuntimeError('MINGW_LIB_DIR is required to map imports to DLLs')
    if nm and lib_dir:
        for archive in sorted(Path(lib_dir).glob('lib*.a')):
            stem = archive.stem[3:] if archive.stem.startswith('lib') else archive.stem
            dll = f'{stem}.dll'.lower()
            try:
                output = subprocess.check_output([nm, '-g', '--defined-only', str(archive)],
                                                 text=True, errors='replace')
            except (subprocess.CalledProcessError, OSError):
                continue
            for line in output.splitlines():
                parts = line.split()
                if not parts:
                    continue
                symbol = parts[-1].removeprefix('__imp_')
                if symbol in orphan_names:
                    candidates.setdefault(symbol, set()).add(dll)

    def resolve_dll(name: str) -> str:
        if name.lower() in known_symbol_dll:
            return known_symbol_dll[name.lower()]
        matches = {dll for dll in candidates.get(name, set()) if dll in descriptor_dlls}
        if len(matches) == 1:
            return matches.pop()
        if matches:
            return sorted(matches)[0]
        raise RuntimeError(f'cannot determine which DLL exports {name!r}')

    # Collect contiguous runs of orphaned slots for each DLL.
    groups: list[tuple[str, list[tuple[int, int, str]]]] = []
    by_dll: dict[str, list[tuple[int, int, str]]] = {}
    for rva in orphan_refs:
        v = u64_rva(rva)
        if not v:
            continue
        name = hint_name(v)
        if name is None:
            continue
        by_dll.setdefault(resolve_dll(name), []).append((rva, v, name))
    for dll, slots in by_dll.items():
        slots.sort()
        run: list[tuple[int, int, str]] = []
        for slot in slots:
            if run and slot[0] != run[-1][0] + 8:
                groups.append((dll, run))
                run = []
            run.append(slot)
        if run:
            groups.append((dll, run))

    if not groups:
        raise RuntimeError('referenced import slots could not be repaired')

    # Allocate new lookup tables and descriptor array past the last section,
    # inside an extended .reloc section (already mapped, read-only memory).
    reloc = next(s for s in sections if s['name'] == '.reloc')
    cursor = align(reloc['raw_ptr'] + reloc['raw_size'], file_alignment)
    allocated: list[tuple[int, int]] = []

    def allocate(size: int) -> tuple[int, int]:
        nonlocal cursor
        raw = cursor
        cursor = align(cursor + size, 8)
        rva = reloc['va'] + raw - reloc['raw_ptr']
        allocated.append((raw, rva))
        return raw, rva

    new_descriptors = []
    for d in descriptors:
        new_descriptors.append(d['fields'])
    for dll, slots in groups:
        values = [v for _rva, v, _name in slots]
        raw, oft = allocate((len(values) + 1) * 8)
        struct.pack_into(f'<{len(values) + 1}Q', data, raw, *values, 0)
        if dll not in name_rva_by_dll:
            raise RuntimeError(f'no import descriptor supplies the name of {dll}')
        new_descriptors.append((oft, 0, 0, name_rva_by_dll[dll], slots[0][0]))
        names = ', '.join(name for _rva, _v, name in slots)
        print(f"  {dll}: repaired {len(slots)} IAT slot(s): {names}")
    new_descriptors.append((0, 0, 0, 0, 0))

    desc_raw, desc_rva = allocate(len(new_descriptors) * 20)
    for i, fields in enumerate(new_descriptors):
        struct.pack_into('<IIIII', data, desc_raw + i * 20, *fields)

    new_desc_size = len(new_descriptors) * 20
    struct.pack_into('<II', data, dd_off + 8, desc_rva, new_desc_size)

    new_raw_end = align(cursor, file_alignment)
    new_vsize = new_raw_end - reloc['raw_ptr']
    struct.pack_into('<II', data, reloc['header'] + 8, new_vsize, reloc['va'])
    struct.pack_into('<II', data, reloc['header'] + 16, new_raw_end - reloc['raw_ptr'], reloc['raw_ptr'])
    struct.pack_into('<I', data, image_size_off,
                     align(reloc['va'] + new_vsize, section_alignment))

    if len(data) < new_raw_end:
        raise RuntimeError(f'PE file is too small to extend .reloc to {new_raw_end:#x}')
    path.write_bytes(data)
    print(f'  rebuilt import directory in {path.name} with {len(groups)} new descriptor(s)')


if __name__ == '__main__':
    main(Path(sys.argv[1]))
