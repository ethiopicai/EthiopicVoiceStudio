"""Disk-backed channel selection must preserve time and the original recording."""
import hashlib
import tempfile
import unittest
import wave
from pathlib import Path
import numpy as np
from scipy.signal import resample_poly
from recognition_audio import load_selected_audio, selection_metadata, selected_blocks


class RecognitionAudioTests(unittest.TestCase):
    def test_resident_reuses_model_and_saves_channel_provenance(self):
        from resident_worker import Resident, Requests
        with tempfile.TemporaryDirectory() as directory:
            path=Path(directory)/'stereo.wav'
            with wave.open(str(path),'wb') as writer:
                writer.setparams((2,2,16000,0,'NONE','not compressed'))
                writer.writeframes(np.tile(np.array([3000,-7000],dtype='<i2'),1600).tobytes())
            loads=[]
            class Model:
                version='test-v1'
                def transcribe(self,audio):
                    expected=-7000/32768 if not loads[1:] else (3000-7000)/2/32768
                    np.testing.assert_allclose(audio,expected,atol=1e-7)
                    loads.append('job')
                    return {'text':'last','words':[{'word':'last','start':.05,'end':.1}],'model_version':self.version}
            def factory(bundle):
                loads.append('model');return Model(),None
            resident=Resident(directory,lambda **event:None,model_factory=factory)
            for index,channel in enumerate((1,None)):
                output=Path(directory)/f'{index}.json'
                resident.process({'type':'transcribe','audio':str(path),'output':str(output),'channel':channel})
                import json
                result=json.loads(output.read_text())
                self.assertEqual(result['audio_selection'],{'channel':channel,'channels':2,'sample_rate':16000})
                self.assertEqual(result['words'][-1]['end'],.1)
            self.assertEqual(loads,['model','job','job'])
            for channel in (True,-1,8,'1'):
                with self.assertRaisesRegex(ValueError,'invalid_audio_channel'):
                    Requests(lambda code:None).accept({'type':'transcribe','audio':str(path),'output':str(output),'channel':channel})

    def test_mix_and_each_channel_match_reference_resampling(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'stereo.wav'
            for rate in (16000, 44100, 48000):
                t = np.arange(rate*3+137)/rate
                samples = np.round(np.column_stack((.2*np.sin(t*439*2*np.pi), .3*np.cos(t*881*2*np.pi)))*32767).astype('<i2')
                with wave.open(str(path),'wb') as writer:
                    writer.setparams((2,2,rate,0,'NONE','not compressed'))
                    writer.writeframes(samples.tobytes())
                original = hashlib.sha256(path.read_bytes()).digest()
                for channel in (None,0,1):
                    value = samples.astype(np.float32)/32768
                    mono = value.mean(axis=1) if channel is None else value[:,channel]
                    from math import gcd
                    divisor = gcd(rate,16000)
                    expected = resample_poly(mono,16000//divisor,rate//divisor) if rate!=16000 else mono
                    actual = load_selected_audio(path,channel=channel)
                    np.testing.assert_allclose(actual,expected,atol=2e-7,rtol=2e-6)
                    self.assertEqual(selection_metadata(path,channel),{'channel':channel,'channels':2,'sample_rate':rate})
                    self.assertLessEqual(max(map(len,selected_blocks(path,16000,channel))),16000)
                self.assertEqual(hashlib.sha256(path.read_bytes()).digest(),original)

    def test_eight_channels_and_integer_sample_widths(self):
        with tempfile.TemporaryDirectory() as directory:
            path=Path(directory)/'multichannel.wav'
            for width in (1,2,3,4):
                values = np.tile(np.arange(8,dtype=np.int32)*100, (1600,1)).ravel()
                if width==1:
                    raw=(values//100+128).astype('u1').tobytes()
                    expected=np.arange(8)/128
                elif width==3:
                    raw=np.column_stack((values&255,(values>>8)&255,(values>>16)&255)).astype('u1').tobytes()
                    expected=np.arange(8)*100/8388608
                else:
                    raw=values.astype('<i2' if width==2 else '<i4').tobytes()
                    expected=np.arange(8)*100/(2**(width*8-1))
                with wave.open(str(path),'wb') as writer:
                    writer.setparams((8,width,16000,0,'NONE','not compressed'));writer.writeframes(raw)
                for channel in range(8):
                    np.testing.assert_allclose(load_selected_audio(path,channel=channel),expected[channel],atol=1e-8)
                np.testing.assert_allclose(load_selected_audio(path),expected.mean(),atol=1e-8)
                for invalid in (-1,8,True,'1',.5):
                    with self.assertRaisesRegex(ValueError,'invalid_audio_channel'):
                        load_selected_audio(path,channel=invalid)


if __name__=='__main__':
    unittest.main()
