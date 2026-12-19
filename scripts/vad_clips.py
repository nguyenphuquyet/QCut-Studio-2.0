"""Use VAD to skip silent windows without concatenating distant utterances."""


def speech_window_clips(speech_chunks, audio_samples, sampling_rate, window_samples):
    """Return original-timeline clips covering model windows containing speech.

    Keep pauses and quiet dialogue within each selected window. Cutting exactly
    at VAD boundaries can remove quiet words and join unrelated speakers into
    one Whisper segment. Adjacent selected windows form one continuous clip so
    Whisper retains its normal decoding/segment boundaries.
    """
    if sampling_rate <= 0 or window_samples <= 0:
        raise ValueError("Sample rate and window size must be positive")
    windows = []
    for chunk in speech_chunks:
        start = max(0, min(audio_samples, chunk["start"]))
        end = max(0, min(audio_samples, chunk["end"]))
        if end <= start:
            continue
        start = (start // window_samples) * window_samples
        end = min(audio_samples, ((end + window_samples - 1) // window_samples) * window_samples)
        if windows and start <= windows[-1][1]:
            windows[-1][1] = max(windows[-1][1], end)
        else:
            windows.append([start, end])
    return [sample / sampling_rate for window in windows for sample in window]
