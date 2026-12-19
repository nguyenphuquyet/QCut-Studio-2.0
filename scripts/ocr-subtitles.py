"""Read hardcoded subtitles using RapidOCR / ONNX Runtime, without audio ASR."""
import argparse
import contextlib
import json
import math
import os
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ocr_support import RECOGNITION_LANGUAGES, SubtitleTracker, recognized_lines, validate_region


def emit(event):
    print(json.dumps(event, ensure_ascii=False), flush=True)


def make_engine(language, models, device):
    from rapidocr import RapidOCR, EngineType, LangDet, LangRec, ModelType, OCRVersion
    from rapidocr.inference_engine.base import InferSession
    # rapidocr 3.4.1 caches built-in downloads here; keep models out of app builds.
    InferSession.DEFAULT_MODEL_PATH = Path(models).resolve()
    InferSession.DEFAULT_MODEL_PATH.mkdir(parents=True, exist_ok=True)
    import onnxruntime
    cuda_available = 'CUDAExecutionProvider' in onnxruntime.get_available_providers()
    if device == 'cuda' and not cuda_available:
        raise RuntimeError('Đã chọn GPU / CUDA nhưng ONNX Runtime không có CUDAExecutionProvider')
    use_cuda = device == 'cuda' or (device == 'auto' and cuda_available)
    params = {
        'Global.log_level': 'error', 'Global.use_cls': False,
        'Det.engine_type': EngineType.ONNXRUNTIME,
        'Cls.engine_type': EngineType.ONNXRUNTIME,
        'Rec.engine_type': EngineType.ONNXRUNTIME,
        'Det.lang_type': LangDet.CH, 'Det.ocr_version': OCRVersion.PPOCRV5,
        'Det.model_type': ModelType.MOBILE,
        'Rec.lang_type': LangRec(RECOGNITION_LANGUAGES[language]),
        'Rec.ocr_version': OCRVersion.PPOCRV5, 'Rec.model_type': ModelType.MOBILE,
        'EngineConfig.onnxruntime.use_cuda': use_cuda,
        'EngineConfig.onnxruntime.use_dml': False,
        'EngineConfig.onnxruntime.intra_op_num_threads': min(4, os.cpu_count() or 1),
        'EngineConfig.onnxruntime.inter_op_num_threads': 1,
        'Det.limit_type': 'max',
    }
    return RapidOCR(params=params)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--input', required=True)
    parser.add_argument('--language', choices=RECOGNITION_LANGUAGES, default='zh')
    parser.add_argument('--fps', type=float, default=4)
    parser.add_argument('--confidence', type=float, default=0.65)
    parser.add_argument('--duration', type=float, required=True)
    parser.add_argument('--region', type=json.loads, default={'left': 0, 'top': 0.7, 'right': 1, 'bottom': 1})
    parser.add_argument('--models', required=True)
    parser.add_argument('--device', choices=('cpu', 'cuda'), default='cpu')
    # Mốc bắt đầu quét (giây) khi chạy tiếp một job bị lỗi giữa chừng.
    parser.add_argument('--start', type=float, default=0)
    args = parser.parse_args()
    if not 1 <= args.fps <= 12 or not 0.1 <= args.confidence <= 1 or not math.isfinite(args.duration) or args.duration <= 0:
        parser.error('Invalid OCR sampling, confidence or duration')
    if not math.isfinite(args.start) or args.start < 0 or args.start >= args.duration:
        parser.error('Invalid OCR start position')
    region = validate_region(args.region)
    import av
    import cv2
    with av.open(args.input) as video:
        if not video.streams.video:
            raise ValueError('RapidOCR requires a video stream, not audio only')
        stream = video.streams.video[0]
        # Keep stdout exclusively for the worker's JSON event protocol.
        with contextlib.redirect_stdout(sys.stderr):
            engine = make_engine(args.language, args.models, args.device)
        emit({'language': args.language, 'progress': min(99, args.start / args.duration * 100)})
        interval, next_sample = 1 / args.fps, args.start
        origin = float((stream.start_time or 0) * stream.time_base)
        if args.start > 0:
            # Seek gần mốc resume để không giải mã lại toàn bộ video từ đầu.
            try:
                video.seek(int((origin + args.start) / float(stream.time_base)), stream=stream)
            except Exception:
                pass
        tracker = SubtitleTracker(interval, args.duration)
        count = 0
        for frame in video.decode(stream):
            if frame.time is None:
                raise ValueError('Video frame is missing its presentation timestamp')
            timestamp = max(0.0, float(frame.time) - origin)
            if timestamp >= args.duration:
                break
            if timestamp + 1e-6 < next_sample:
                continue
            next_sample = (math.floor(timestamp / interval) + 1) * interval
            image = frame.to_ndarray(format='bgr24')
            height, width = image.shape[:2]
            left, right = int(region['left'] * width), math.ceil(region['right'] * width)
            top, bottom = int(region['top'] * height), math.ceil(region['bottom'] * height)
            crop = image[top:bottom, left:right]
            if crop.size == 0:
                raise ValueError('OCR region is empty')
            if crop.shape[1] > 1280:
                crop = cv2.resize(crop, (1280, max(1, round(crop.shape[0] * 1280 / crop.shape[1]))))
            with contextlib.redirect_stdout(sys.stderr):
                result = engine(crop, use_cls=False, text_score=args.confidence)
            text, score = recognized_lines(result, args.confidence)
            for segment in tracker.observe(timestamp, text, score):
                emit(segment)
                count += 1
            emit({'progress': min(99, timestamp / args.duration * 100)})
        segment = tracker.finish()
        if segment:
            emit(segment)
            count += 1
        emit({'progress': 100, 'segments': count})


if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8')
    sys.stderr.reconfigure(encoding='utf-8')
    if sys.platform == 'win32':
        import ctypes
        ctypes.windll.kernel32.SetErrorMode(0x0001 | 0x0002)
    try:
        main()
    except Exception as error:
        print(f'RapidOCR: {error}', file=sys.stderr, flush=True)
        sys.exit(1)
