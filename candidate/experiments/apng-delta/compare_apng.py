"""Check APNG chunk bytes/CRC exactly, ignoring only original wall-clock tIME."""
from __future__ import annotations

import hashlib
from pathlib import Path
import struct
import sys
import zlib

PNG = b'\x89PNG\r\n\x1a\n'

def normalized(path: Path) -> bytes:
    raw = path.read_bytes()
    if not raw.startswith(PNG):
        raise ValueError(f'{path}: not a PNG file')
    result = bytearray(PNG)
    pos = len(PNG)
    ended = False
    while pos + 12 <= len(raw):
        size, tag = struct.unpack_from('>I4s', raw, pos)
        end = pos + 12 + size
        if end > len(raw):
            raise ValueError(f'{path}: chunk crosses end of file')
        crc, = struct.unpack_from('>I', raw, end - 4)
        if zlib.crc32(raw[pos+4:end-4]) != crc:
            raise ValueError(f'{path}: invalid CRC for {tag!r}')
        if tag == b'tIME':
            if size != 7:
                raise ValueError(f'{path}: invalid tIME size')
            result.extend(b'\x00\x00\x00\x07tIME' + b'\x00' * 11)
        else:
            result.extend(raw[pos:end])
        pos = end
        if tag == b'IEND':
            ended = True
            break
    if not ended or pos != len(raw):
        raise ValueError(f'{path}: invalid IEND')
    return bytes(result)

if __name__ == '__main__':
    if len(sys.argv) < 3:
        sys.exit('Usage: python3 compare_apng.py ORIGINAL.apng CANDIDATE.apng [...]')
    baseline = normalized(Path(sys.argv[1]))
    for candidate in sys.argv[2:]:
        if normalized(Path(candidate)) != baseline:
            sys.exit(f'{candidate}: differs outside tIME')
    print(f'{len(sys.argv)-1} APNGs match all chunks/content except tIME timestamp.')
    print(f"Normalized SHA-256: {hashlib.sha256(baseline).hexdigest()}")
