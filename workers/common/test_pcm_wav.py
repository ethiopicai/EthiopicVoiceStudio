import struct
import tempfile
import unittest
from pathlib import Path

from pcm_wav import InvalidPCM, MAX_BYTES, read_pcm_wav


def wav_bytes(width=2, channels=2, frames=1600, rate=16000, extensible=True,
              valid_bits=None, metadata=True, pad=True):
    data = (b'\x80' if width == 1 else bytes(range(width))) * channels * frames
    fmt = struct.pack('<HHIIHH', 65534 if extensible else 1, channels, rate,
                      rate * channels * width, channels * width, width * 8)
    if extensible:
        fmt += struct.pack('<HHI', 22, width * 8 if valid_bits is None else valid_bits, 0)
        fmt += bytes.fromhex('0100000000001000800000aa00389b71')
    body = b'WAVEfmt ' + struct.pack('<I', len(fmt)) + fmt
    if metadata:
        body += b'JUNK\x03\0\0\0abc\0'
    body += b'data' + struct.pack('<I', len(data)) + data
    if len(data) % 2 and pad:
        body += b'\0'
    if metadata:
        body += b'LIST\x04\0\0\0INFO'
    return b'RIFF' + struct.pack('<I', len(body)) + body, data


class PCMTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name) / 'input.wav'

    def read(self, blob):
        self.path.write_bytes(blob)
        return read_pcm_wav(self.path)

    def test_classic_and_extensible_preserve_all_depths_and_channels(self):
        for extensible in (False, True):
            for width in (1, 2, 3, 4):
                for channels in (1, 2, 6, 8):
                    with self.subTest(extensible=extensible, width=width, channels=channels):
                        blob, data = wav_bytes(width, channels, extensible=extensible)
                        pcm = self.read(blob)
                        self.assertEqual((pcm.width, pcm.channels, pcm.rate, pcm.frames),
                                         (width, channels, 16000, 1600))
                        self.assertEqual(pcm.data, data)
                        self.assertEqual(self.path.read_bytes(), blob)

    def test_valid_bits_do_not_change_container_stride_or_samples(self):
        for precision in (0, 20, 24, 32):
            pcm = self.read(wav_bytes(4, valid_bits=precision)[0])
            self.assertEqual((pcm.width, pcm.frames), (4, 1600))
        with self.assertRaises(InvalidPCM):
            self.read(wav_bytes(4, valid_bits=33)[0])

    def test_rejects_truncation_even_if_riff_size_is_adjusted(self):
        blob, _ = wav_bytes(metadata=False)
        for missing in (1, 3200):
            for adjust_size in (False, True):
                bad = bytearray(blob[:-missing])
                if adjust_size:
                    struct.pack_into('<I', bad, 4, len(bad) - 8)
                with self.subTest(missing=missing, adjust_size=adjust_size), self.assertRaises(InvalidPCM):
                    self.read(bad)

    def test_rejects_ambiguous_or_unsupported_headers(self):
        blob, _ = wav_bytes(metadata=False)
        cases = []
        for offset, value in [(20, 3), (22, 0), (32, 0), (34, 12), (36, 21), (38, 33)]:
            bad = bytearray(blob)
            struct.pack_into('<H', bad, offset, value)
            cases.append(bad)
        bad = bytearray(blob);bad[44] = 3;cases.append(bad)  # IEEE-float subtype GUID
        bad = bytearray(blob);struct.pack_into('<I', bad, 28, 1);cases.append(bad)
        bad = bytearray(blob);struct.pack_into('<I', bad, 4, 0xffffffff);cases.append(bad)
        bad = bytearray(blob);bad.extend(b'data\0\0\0\0');struct.pack_into('<I', bad, 4, len(bad)-8);cases.append(bad)
        cases.extend([b'', blob[:43], blob + b'trailing'])
        for bad in cases:
            with self.subTest(prefix=bytes(bad[:40])), self.assertRaises(InvalidPCM):
                self.read(bad)

    def test_odd_final_samples_with_and_without_padding(self):
        for width in (1, 3):
            for pad in (False, True):
                blob, data = wav_bytes(width, 1, 401, metadata=False, pad=pad)
                self.assertEqual(self.read(blob).data, data)

    def test_rejects_oversized_file_before_reading_payload(self):
        with self.path.open('wb') as f:
            f.truncate(MAX_BYTES + 1)
        with self.assertRaises(InvalidPCM):
            read_pcm_wav(self.path)


if __name__ == '__main__':
    unittest.main()
