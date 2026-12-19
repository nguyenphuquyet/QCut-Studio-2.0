"""Language selection and conservative merging of consecutive OCR observations."""
import math
import unicodedata
from difflib import SequenceMatcher

RECOGNITION_LANGUAGES = {
    'zh': 'ch', 'ja': 'ch', 'en': 'en', 'ko': 'korean',
    'vi': 'latin', 'fr': 'latin', 'de': 'latin', 'es': 'latin',
}


def validate_region(region):
    values = [region[k] for k in ('left', 'top', 'right', 'bottom')]
    if not all(isinstance(v, (int, float)) and math.isfinite(v) and 0 <= v <= 1 for v in values):
        raise ValueError('OCR region values must be between 0 and 1')
    if region['left'] >= region['right'] or region['top'] >= region['bottom']:
        raise ValueError('OCR region must have positive width and height')
    return region


def text_key(text):
    # Keep punctuation, case and digits: small dialogue changes are meaningful.
    return ''.join(unicodedata.normalize('NFC', text).split())


def same_subtitle(left, right):
    a, b = text_key(left), text_key(right)
    if a == b:
        return True
    # Never merge different numeric values or short Chinese utterances.
    if min(len(a), len(b)) < 20 or [c for c in a if c.isdigit()] != [c for c in b if c.isdigit()]:
        return False
    return SequenceMatcher(None, a, b, autojunk=False).ratio() >= 0.96


def recognized_lines(result, confidence):
    if result.txts is None or result.boxes is None or result.scores is None:
        return '', 0.0
    entries = []
    for box, text, score in zip(result.boxes, result.txts, result.scores):
        text = str(text).strip()
        if text and math.isfinite(float(score)) and score >= confidence:
            xs, ys = [float(p[0]) for p in box], [float(p[1]) for p in box]
            entries.append((min(xs), min(ys), max(ys), text, float(score)))
    entries.sort(key=lambda item: (item[1], item[0]))
    rows = []
    for entry in entries:
        center = (entry[1] + entry[2]) / 2
        if rows and abs(center - rows[-1][0]) <= max(4, (entry[2] - entry[1]) * 0.5):
            rows[-1][1].append(entry)
        else:
            rows.append((center, [entry]))
    text = '\n'.join(' '.join(e[3] for e in sorted(row, key=lambda e: e[0])) for _, row in rows)
    return text, sum(e[4] for e in entries) / len(entries) if entries else 0.0


class SubtitleTracker:
    def __init__(self, interval, duration):
        self.interval = interval
        self.duration = duration
        self.active = None
        self.last_end = 0.0

    def observe(self, timestamp, text, score):
        boundary = max(0, timestamp - self.interval / 2)
        completed = []
        if self.active and (not text or not same_subtitle(self.active['text'], text)):
            segment = self.finish(boundary)
            if segment:
                completed.append(segment)
        if text:
            if self.active is None:
                self.active = {'start': max(self.last_end, boundary), 'last': timestamp,
                               'text': text, 'variants': {}}
            self.active['last'] = timestamp
            votes = self.active['variants']
            count, best = votes.get(text, (0, 0))
            votes[text] = (count + 1, max(best, score))
            self.active['text'] = max(votes, key=lambda candidate: votes[candidate])
        return completed

    def finish(self, boundary=None):
        active, self.active = self.active, None
        if active is None:
            return None
        end = min(self.duration, active['last'] + self.interval / 2)
        if boundary is not None:
            end = min(end, boundary)
        start, end = round(active['start'], 3), round(end, 3)
        if end <= start:
            return None
        self.last_end = end
        return {'type': 'segment', 'start': start, 'end': end, 'text': active['text']}
