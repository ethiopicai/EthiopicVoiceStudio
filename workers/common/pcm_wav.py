"""Bounded integer-PCM WAV input, including extensible PCM on CPython 3.11.

No conversion or source writes: returned bytes are the original interleaved
samples. This keeps editing's untouched samples exact at every supported depth.
"""
from dataclasses import dataclass
from pathlib import Path
import struct

MAX_BYTES = 100 * 1024 * 1024
PCM_GUID = bytes.fromhex('0100000000001000800000aa00389b71')


class InvalidPCM(ValueError):
    def __init__(self):
        super().__init__('invalid_pcm_wav')


@dataclass(frozen=True)
class PCMInput:
    rate: int
    channels: int
    width: int
    data: bytes

    @property
    def frames(self):
        return len(self.data) // (self.channels * self.width)


def read_pcm_wav(path):
    """Reject incomplete/ambiguous containers before exposing any samples."""
    with Path(path).open('rb') as stream:
        stream.seek(0, 2)
        size = stream.tell()
        if not 44 <= size <= MAX_BYTES:
            raise InvalidPCM()
        stream.seek(0)
        blob = stream.read(MAX_BYTES + 1)
    if len(blob) != size or blob[:4] != b'RIFF' or blob[8:12] != b'WAVE':
        raise InvalidPCM()
    end = struct.unpack_from('<I', blob, 4)[0] + 8
    if end != len(blob):
        raise InvalidPCM()
    at, spec, samples = 12, None, None
    while at < end:
        if end - at < 8:
            raise InvalidPCM()
        kind, length = struct.unpack_from('<4sI', blob, at)
        start, stop = at + 8, at + 8 + length
        if stop > end:
            raise InvalidPCM()
        if kind == b'fmt ':
            if spec is not None or length < 16:
                raise InvalidPCM()
            code, channels, rate, byte_rate, block, bits = struct.unpack_from('<HHIIHH', blob, start)
            if code == 65534:
                if length < 40:
                    raise InvalidPCM()
                extension, valid_bits = struct.unpack_from('<HH', blob, start + 16)
                if (extension < 22 or 18 + extension > length
                        or valid_bits > bits or blob[start + 24:start + 40] != PCM_GUID):
                    raise InvalidPCM()
            elif code != 1:
                raise InvalidPCM()
            if (bits not in (8, 16, 24, 32) or not 1 <= channels <= 8
                    or not 8000 <= rate <= 192000
                    or block != channels * (bits // 8) or byte_rate != rate * block):
                raise InvalidPCM()
            spec = (rate, channels, bits // 8, block)
        elif kind == b'data':
            if spec is None or samples is not None or not length or length % spec[3]:
                raise InvalidPCM()
            samples = (start, stop)
        # Some standard wave writers omit padding for the final odd-sized data
        # chunk. Accept that case, but require padding before any next chunk.
        at = stop if stop == end else stop + (length % 2)
    if at != end or spec is None or samples is None:
        raise InvalidPCM()
    return PCMInput(*spec[:3], blob[samples[0]:samples[1]])

@dataclass(frozen=True)
class PCMLayout:
    rate: int
    channels: int
    width: int
    frames: int
    offset: int


def inspect_pcm_wav(path, max_bytes=MAX_BYTES):
    """Bounded header/chunk scan for disk-backed recognition, without reading PCM."""
    with Path(path).open('rb') as stream:
        stream.seek(0, 2)
        size = stream.tell()
        if not 44 <= size <= max_bytes:
            raise InvalidPCM()
        stream.seek(0)
        header = stream.read(12)
        if header[:4] != b'RIFF' or header[8:] != b'WAVE' or struct.unpack_from('<I', header, 4)[0] + 8 != size:
            raise InvalidPCM()
        at, spec, data = 12, None, None
        while at < size:
            if size-at < 8:
                raise InvalidPCM()
            stream.seek(at)
            chunk = stream.read(8)
            kind, count = struct.unpack('<4sI', chunk)
            start, stop = at+8, at+8+count
            if stop > size:
                raise InvalidPCM()
            if kind == b'fmt ':
                if spec is not None or not 16 <= count <= 4096:
                    raise InvalidPCM()
                fmt = stream.read(count)
                block = struct.unpack_from('<H', fmt, 12)[0]
                if not 1 <= block <= 32:
                    raise InvalidPCM()
                # Share the same format rules as the byte reader without a temp file.
                code, channels, rate, byte_rate, stride, bits = struct.unpack_from('<HHIIHH', fmt)
                if code == 65534:
                    if count < 40:
                        raise InvalidPCM()
                    extension, valid = struct.unpack_from('<HH', fmt, 16)
                    if extension < 22 or 18+extension > count or valid > bits or fmt[24:40] != PCM_GUID:
                        raise InvalidPCM()
                elif code != 1:
                    raise InvalidPCM()
                if (bits not in (8,16,24,32) or not 1 <= channels <= 8 or not 8000 <= rate <= 192000
                        or stride != channels*(bits//8) or byte_rate != rate*stride):
                    raise InvalidPCM()
                spec = rate, channels, bits//8, stride
            elif kind == b'data':
                if spec is None or data is not None or not count or count % spec[3]:
                    raise InvalidPCM()
                data = start, count//spec[3]
            at = stop if stop == size else stop+count%2
        if at != size or spec is None or data is None:
            raise InvalidPCM()
        return PCMLayout(*spec[:3], data[1], data[0])
