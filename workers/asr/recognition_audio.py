"""Streaming PCM selection/resampling for transcription; source samples stay on disk."""
import math
from pathlib import Path
import numpy as np
from scipy.signal import resample_poly
from pcm_wav import inspect_pcm_wav, InvalidPCM

MAX_DECODED_BYTES = 512 * 1024 * 1024


def selected_blocks(path, target_rate, channel=None):
    info = inspect_pcm_wav(path, MAX_DECODED_BYTES)
    if (channel is not None and (isinstance(channel, bool) or not isinstance(channel, int)
                                or not 0 <= channel < info.channels)):
        raise ValueError('invalid_audio_channel')
    if info.frames < info.rate/40 or info.frames/info.rate > 7200:
        raise ValueError('unsupported_audio')
    divisor = math.gcd(info.rate, target_rate)
    up, down = target_rate//divisor, info.rate//divisor
    # Whole-second chunk boundaries keep the polyphase resampler phase exact.
    # Context exceeds the default FIR's support and is discarded after resampling.
    context = info.rate//10
    stride = info.channels * info.width
    with Path(path).open('rb') as stream:
        for first in range(0, info.frames, info.rate):
            last = min(first+info.rate, info.frames)
            a, b = max(0, first-context), min(info.frames, last+context)
            # Align the left context to the resampling phase (down input frames).
            a -= a % down
            stream.seek(info.offset+a*stride)
            raw = stream.read((b-a)*stride)
            if len(raw) != (b-a)*stride:
                raise InvalidPCM()
            if info.width == 1:
                values = (np.frombuffer(raw,np.uint8).astype(np.float32)-128)/128
            elif info.width == 3:
                v = np.frombuffer(raw,np.uint8).reshape(-1,3).astype(np.int32)
                v = v[:,0] | v[:,1]<<8 | v[:,2]<<16
                values = ((v^0x800000)-0x800000).astype(np.float32)/8388608
            else:
                values = np.frombuffer(raw,'<i2' if info.width==2 else '<i4').astype(np.float32)/(2**(info.width*8-1))
            values = values.reshape(-1,info.channels)
            mono = values.mean(axis=1) if channel is None else values[:,channel]
            output = mono if info.rate==target_rate else resample_poly(mono,up,down).astype(np.float32)
            begin = ((first-a)*target_rate)//info.rate
            stop = math.ceil((last-a)*target_rate/info.rate)
            yield output[begin:stop]


def load_selected_audio(path, noise=None, channel=None):
    info = inspect_pcm_wav(path, MAX_DECODED_BYTES)
    selection_metadata(path, channel)
    expected = math.ceil(info.frames*16000/info.rate)
    result = np.empty(expected+2,np.float32)
    used = 0
    session = noise.begin() if noise is not None else None
    for block in selected_blocks(path,48000 if session else 16000,channel):
        block = session.push(block) if session else block
        if used+len(block)>len(result):
            raise ValueError('audio_duration_mismatch')
        result[used:used+len(block)] = block
        used += len(block)
    if session:
        tail = session.finish()
        if used+len(tail)>len(result):
            raise ValueError('audio_duration_mismatch')
        result[used:used+len(tail)] = tail
        used += len(tail)
    if abs(used-expected)>1 or used<400 or not np.isfinite(result[:used]).all():
        raise ValueError('audio_duration_mismatch')
    if used<expected:
        result[used:expected] = 0
    return result[:expected]


def selection_metadata(path, channel=None):
    info = inspect_pcm_wav(path, MAX_DECODED_BYTES)
    if channel is not None and (isinstance(channel,bool) or not isinstance(channel,int) or not 0 <= channel < info.channels):
        raise ValueError('invalid_audio_channel')
    return {'channel':channel,'channels':info.channels,'sample_rate':info.rate}
