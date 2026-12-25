#!/usr/bin/env python3
"""QCut Studio speech-to-text worker (faster-whisper / CTranslate2).

Protocol: raw 16 kHz mono float32 little-endian samples are read from stdin and
JSON-line events are written to stdout (flushed after every line):

    {"t":"lang","v":"vi"}
    {"t":"prog","v":42.5,"p":"asr","i":2,"n":8,"w":48.0}
    {"t":"seg","s":12.3,"e":15.0,"text":"...","lang":"vi"}
    {"t":"done"}
    {"t":"err","v":"..."}
"""

import json
import logging
import math
import os
import sys
import traceback
from pathlib import Path

os.environ.setdefault("HF_HUB_DISABLE_TELEMETRY", "1")
os.environ.setdefault("HF_HUB_DISABLE_PROGRESS_BARS", "1")
os.environ.setdefault("TOKENIZERS_PARALLELISM", "false")

SAMPLE_RATE = 16000
WINDOW_SECONDS = 30.0


def emit(event):
    sys.stdout.write(json.dumps(event, ensure_ascii=True, separators=(",", ":")) + "\n")
    sys.stdout.flush()


def read_stdin_samples(n_samples):
    if n_samples <= 0:
        return None
    import numpy as np

    needed = n_samples * 4
    buf = bytearray()
    stream = sys.stdin.buffer
    while len(buf) < needed:
        chunk = stream.read(min(1 << 20, needed - len(buf)))
        if not chunk:
            break
        buf.extend(chunk)
    if len(buf) != needed:
        raise RuntimeError(
            "Tiến trình nhận dạng không nhận đủ dữ liệu âm thanh (%d/%d byte)"
            % (len(buf), needed)
        )
    return np.frombuffer(bytes(buf), dtype="<f4").astype(np.float32, copy=False)


def resolve_model_arg(root, model_arg):
    model_path = Path(model_arg)
    if model_path.is_dir() and (model_path / "config.json").is_file():
        return str(model_path), False
    local_dir = root / "models" / "faster-whisper" / model_arg
    if local_dir.is_dir() and (local_dir / "config.json").is_file():
        return str(local_dir), False
    # Fall back to a faster-whisper model id; it will be cached under
    # <data_dir>/models/faster-whisper/.
    return model_arg, True


def cuda_device_count():
    """Best-effort probe: số GPU CUDA mà CTranslate2 có thể dùng."""
    try:
        import ctranslate2

        return int(ctranslate2.get_cuda_device_count())
    except Exception:
        return 0


def load_model(model_arg, data_root, device_mode):
    from faster_whisper import WhisperModel

    threads = max(1, min(8, os.cpu_count() or 4))
    target, needs_download = resolve_model_arg(data_root, model_arg)
    models_root = data_root / "models" / "faster-whisper"
    download_root = str(models_root) if needs_download else None
    mode = (device_mode or "auto").strip().lower()
    try_gpu = mode in ("gpu", "auto")
    if mode == "auto" and try_gpu and cuda_device_count() <= 0:
        sys.stderr.write(
            "QCut Whisper: tự động chọn CPU/int8 (không tìm thấy GPU CUDA khả dụng).\n"
        )
        sys.stderr.flush()
        try_gpu = False

    if try_gpu:
        try:
            model = WhisperModel(
                target,
                device="cuda",
                device_index=0,
                compute_type="float16",
                cpu_threads=threads,
                num_workers=1,
                download_root=download_root,
            )
            sys.stderr.write("QCut Whisper: dùng GPU CUDA float16.\n")
            sys.stderr.flush()
            return model, True
        except Exception as exc:  # CUDA runtime/driver missing -> CPU fallback
            sys.stderr.write(
                "QCut Whisper: CUDA/float16 không khả dụng (%s), chuyển sang CPU/int8.\n"
                % exc
            )
            sys.stderr.flush()

    model = WhisperModel(
        target,
        device="cpu",
        compute_type="int8",
        cpu_threads=threads,
        num_workers=1,
        download_root=download_root,
    )
    sys.stderr.write("QCut Whisper: dùng CPU/int8.\n")
    sys.stderr.flush()
    return model, False


def transcribe(args):
    root = Path(args[0])
    model_arg = args[1]
    use_vad = args[2] == "1"
    raw_language = args[3].strip()
    n_samples = int(args[4])
    device_pref = args[5].strip().lower() if len(args) > 5 else "auto"

    explicit_language = None
    if raw_language and raw_language.lower() != "auto":
        explicit_language = raw_language

    audio = read_stdin_samples(n_samples)
    if audio is None or audio.size == 0:
        emit({"t": "lang", "v": raw_language or "auto"})
        emit({"t": "done"})
        return 0

    duration = max(float(audio.shape[0]) / SAMPLE_RATE, 0.001)

    emit({"t": "prog", "v": 0.0, "p": "load", "i": 0, "n": 0, "w": 0.0})
    model, using_gpu = load_model(model_arg, root, device_pref)
    if use_vad:
        emit({"t": "prog", "v": 0.0, "p": "vad", "i": 0, "n": 0, "w": 0.0})

    kwargs = {
        "language": explicit_language,
        "task": "transcribe",
        "beam_size": 5 if using_gpu else 1,
        "best_of": 5 if using_gpu else 1,
        "patience": 1.0,
        "condition_on_previous_text": False,
        "vad_filter": bool(use_vad),
        "word_timestamps": False,
        "without_timestamps": False,
        "log_progress": False,
    }
    if not using_gpu:
        # Fast deterministic greedy decode on CPU (works on all x86/ARM CPUs
        # because CTranslate2 uses the int8 CPU backend).
        kwargs["temperature"] = 0.0

    segments, info = model.transcribe(audio, **kwargs)

    detected = getattr(info, "language", None) or explicit_language or raw_language or "auto"
    emit({"t": "lang", "v": detected})

    if use_vad:
        emit({"t": "prog", "v": 0.0, "p": "vad", "i": 0, "n": 0, "w": 100.0})

    try:
        info_duration = float(getattr(info, "duration", 0.0) or 0.0)
        if info_duration > duration:
            duration = info_duration
    except (TypeError, ValueError):
        pass

    total_windows = max(1, int(math.ceil(duration / WINDOW_SECONDS)))
    last_percent = 0.0
    emit(
        {
            "t": "prog",
            "v": 0.0,
            "p": "asr",
            "i": 1,
            "n": total_windows,
            "w": 0.0,
        }
    )

    for seg in segments:
        raw_start = float(getattr(seg, "start", 0.0) or 0.0)
        raw_end = float(getattr(seg, "end", 0.0) or 0.0)
        if not math.isfinite(raw_start) or not math.isfinite(raw_end):
            continue
        start = max(0.0, raw_start)
        end = max(start, raw_end)
        if end <= start:
            end = start + 0.1
        timeline = min(max(end, 0.0), duration)
        percent = min(99.0, max(last_percent, timeline / duration * 100.0))
        last_percent = percent
        window_index = min(total_windows, max(1, int(timeline // WINDOW_SECONDS) + 1))
        if percent >= 99.0 and window_index >= total_windows:
            window_percent = 100.0
        else:
            window_percent = (timeline % WINDOW_SECONDS) / WINDOW_SECONDS * 100.0
        emit(
            {
                "t": "prog",
                "v": round(percent, 3),
                "p": "asr",
                "i": window_index,
                "n": total_windows,
                "w": round(window_percent, 2),
            }
        )

        text = (getattr(seg, "text", "") or "").strip()
        if not text:
            continue
        emit(
            {
                "t": "seg",
                "s": round(start, 3),
                "e": round(end, 3),
                "text": text,
                "lang": detected,
            }
        )

    emit(
        {
            "t": "prog",
            "v": 100.0,
            "p": "asr",
            "i": total_windows,
            "n": total_windows,
            "w": 100.0,
        }
    )
    emit({"t": "done"})
    return 0


def main():
    logging.basicConfig(stream=sys.stderr, level=logging.WARNING)
    if hasattr(sys.stdout, "reconfigure"):
        try:
            sys.stdout.reconfigure(encoding="utf-8", newline="\n")
            sys.stderr.reconfigure(encoding="utf-8", errors="replace")
        except Exception:
            pass
    args = sys.argv[1:]
    if len(args) < 6:
        emit({"t": "err", "v": "Thiếu tham số cho whisper_worker.py"})
        return 2
    try:
        return transcribe(args)
    except Exception as exc:
        traceback.print_exc(file=sys.stderr)
        sys.stderr.flush()
        emit({"t": "err", "v": str(exc) or exc.__class__.__name__})
        return 1


if __name__ == "__main__":
    sys.exit(main())
