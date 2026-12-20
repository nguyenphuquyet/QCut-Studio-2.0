#!/usr/bin/env python3
"""Piper CLI shim matching the native piper.exe interface used by QCut Studio.

On Linux/macOS the bundled Piper runtime is the ``piper-tts`` Python package
(piper1-gpl, prebuilt wheels for Linux/macOS/Windows) installed into the
bundled ``tools/python`` environment. This shim accepts the same flags as the
native Piper binary so the app can call it the same way on every platform.
"""

import argparse
import sys
import wave


def load_symbols():
    try:
        from piper_tts import PiperVoice, SynthesisConfig  # piper-tts >= 1.9
    except ImportError:  # pragma: no cover - older piper-tts releases
        from piper import PiperVoice, SynthesisConfig
    return PiperVoice, SynthesisConfig


def main(argv=None):
    parser = argparse.ArgumentParser(
        prog="piper",
        description="Piper neural text-to-speech (bundled piper-tts runtime).",
    )
    parser.add_argument("--model", "-m", dest="model", help="Path to the voice .onnx model")
    parser.add_argument(
        "--output_file",
        "--output-file",
        "-f",
        dest="output_file",
        help="Path of the WAV file to write",
    )
    parser.add_argument(
        "--length_scale",
        "--length-scale",
        dest="length_scale",
        type=float,
        help="Speaking speed: higher is slower",
    )
    parser.add_argument(
        "--speaker",
        "--speaker_id",
        dest="speaker",
        type=int,
        help="Speaker id for multi-speaker voices",
    )
    parser.add_argument("--cuda", action="store_true", help="Use CUDA if available")
    args, _unknown = parser.parse_known_args(argv)
    if not args.model or not args.output_file:
        parser.print_help()
        return 2
    text = sys.stdin.read().strip()
    if not text:
        print("piper: no input text on stdin", file=sys.stderr)
        return 1
    PiperVoice, SynthesisConfig = load_symbols()
    voice = PiperVoice.load(args.model, use_cuda=bool(args.cuda))
    config_args = {}
    if args.length_scale is not None:
        config_args["length_scale"] = args.length_scale
    if args.speaker is not None:
        config_args["speaker_id"] = args.speaker
    syn_config = SynthesisConfig(**config_args) if config_args else None
    with wave.open(args.output_file, "wb") as wav_file:
        if syn_config is not None:
            voice.synthesize_wav(text, wav_file, syn_config=syn_config)
        else:
            voice.synthesize_wav(text, wav_file)
    return 0


if __name__ == "__main__":
    sys.exit(main())
