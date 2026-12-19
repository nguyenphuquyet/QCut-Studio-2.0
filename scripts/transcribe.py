import argparse, json, sys
from pathlib import Path

# Report native crashes to the worker instead of blocking on a Windows dialog.
if sys.platform == 'win32':
    import ctypes
    ctypes.windll.kernel32.SetErrorMode(0x0001 | 0x0002)

import faulthandler
faulthandler.enable()
from faster_whisper import WhisperModel
from faster_whisper.audio import decode_audio
from faster_whisper.vad import VadOptions, get_speech_timestamps
# The bundled Windows Python uses an isolated ._pth and omits the script folder.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from vad_clips import speech_window_clips

sys.stdout.reconfigure(encoding='utf-8')

p = argparse.ArgumentParser()
p.add_argument('--input', required=True)
p.add_argument('--model', default='large-v3')
p.add_argument('--language', default='auto')
p.add_argument('--device', default='cpu')
p.add_argument('--compute', default='int8')
p.add_argument('--no-vad', action='store_true', help='Disable the ONNX speech activity filter')
p.add_argument('--lead', type=float, default=0.05,
               help='Seconds to show the subtitle before the first word (avoids clipping the onset)')
a = p.parse_args()
model = WhisperModel(a.model, device=a.device, compute_type=a.compute)
# Apply VAD on the original timeline. The built-in filter concatenates speech
# across pauses, which can collapse dialogue into a single long subtitle.
audio = a.input
clip_options = {}
if not a.no_vad:
    extractor = model.feature_extractor
    audio = decode_audio(a.input, sampling_rate=extractor.sampling_rate)
    speech = get_speech_timestamps(audio, VadOptions(speech_pad_ms=120),
                                   sampling_rate=extractor.sampling_rate)
    clips = speech_window_clips(speech, len(audio), extractor.sampling_rate,
                                extractor.n_samples)
    if not clips:
        # An empty clip list means "whole file" to faster-whisper, not silence.
        print(json.dumps({'language': a.language}), flush=True)
        sys.exit(0)
    clip_options['clip_timestamps'] = clips

# Keep the existing word-based subtitle start/end calculation below.
segments, info = model.transcribe(audio, language=None if a.language == 'auto' else a.language,
    beam_size=5, vad_filter=False, **clip_options, condition_on_previous_text=True,
    word_timestamps=True)
print(json.dumps({'language': info.language}), flush=True)
prev_end = 0.0
for s in segments:
    words = [w for w in (s.words or []) if w.start is not None and w.end is not None]
    if words:
        start = words[0].start - a.lead
        end = words[-1].end
    else:
        start, end = s.start, s.end
    start = max(0.0, prev_end if start < prev_end else start)
    if end <= start:
        end = start + 0.1
    prev_end = end
    print(json.dumps({'start': round(start, 3), 'end': round(end, 3), 'text': s.text, 'language': info.language}, ensure_ascii=False), flush=True)
