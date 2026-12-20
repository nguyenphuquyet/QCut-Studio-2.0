//! Lọc và gom kết quả RapidOCR thành phụ đề cứng sạch.
//!
//! - `subtitle_text`: mỗi frame chỉ giữ MỘT khối phụ đề (bỏ tiêu đề / logo / watermark nghiêng /
//!   chữ nhỏ / chữ cố định suốt video), nối các dòng thành một câu duy nhất (không chèn `\n`).
//! - `find_static_lines`: từ vài frame lấy mẫu rải đều video, tìm chữ lặp lại ở cùng vị trí (watermark, tên kênh).
//! - `SubtitleTracker`: gom các frame thành câu có thời gian, chống nhiễu 1 frame và nháy chữ.

use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;

/// Chữ nghiêng quá mức này (độ) coi là watermark / trang trí, không phải phụ đề.
const MAX_TILT_DEG: f64 = 7.0;
/// Chữ cố định phải xuất hiện ở ít nhất tỉ lệ này của các frame lấy mẫu.
const STATIC_FRACTION: f64 = 0.65;
/// Sai lệch vị trí (tỉ lệ khung) tối đa khi coi hai dòng là cùng một chữ cố định.
const STATIC_POS_TOL: f64 = 0.06;
pub const STATIC_MIN_SAMPLES: usize = 5;

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

pub fn text_key(text: &str) -> String {
    text.nfc().filter(|c| !c.is_whitespace()).collect()
}

/// Port of Python difflib.SequenceMatcher(None, a, b, autojunk=False).ratio().
pub fn sequence_ratio(a: &[char], b: &[char]) -> f64 {
    let la = a.len();
    let lb = b.len();
    if la == 0 && lb == 0 {
        return 1.0;
    }
    let mut b2j: HashMap<char, Vec<usize>> = HashMap::new();
    for (j, ch) in b.iter().enumerate() {
        b2j.entry(*ch).or_default().push(j);
    }
    let find_longest = |alo: usize, ahi: usize, blo: usize, bhi: usize| -> (usize, usize, usize) {
        let mut best_i = alo;
        let mut best_j = blo;
        let mut best_size = 0usize;
        let mut j2len: HashMap<usize, usize> = HashMap::new();
        for i in alo..ahi {
            let mut new_j2len: HashMap<usize, usize> = HashMap::new();
            if let Some(indices) = b2j.get(&a[i]) {
                for &j in indices {
                    if j < blo {
                        continue;
                    }
                    if j >= bhi {
                        break;
                    }
                    let k = if j > 0 {
                        j2len.get(&(j - 1)).copied().unwrap_or(0) + 1
                    } else {
                        1
                    };
                    new_j2len.insert(j, k);
                    if k > best_size {
                        best_i = i + 1 - k;
                        best_j = j + 1 - k;
                        best_size = k;
                    }
                }
            }
            j2len = new_j2len;
        }
        while best_i > alo
            && best_j > blo
            && a[best_i - 1] == b[best_j - 1]
        {
            best_i -= 1;
            best_j -= 1;
            best_size += 1;
        }
        while best_i + best_size < ahi
            && best_j + best_size < bhi
            && a[best_i + best_size] == b[best_j + best_size]
        {
            best_size += 1;
        }
        (best_i, best_j, best_size)
    };
    let mut queue: Vec<(usize, usize, usize, usize)> = vec![(0, la, 0, lb)];
    let mut blocks: Vec<(usize, usize, usize)> = Vec::new();
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = find_longest(alo, ahi, blo, bhi);
        if k > 0 {
            blocks.push((i, j, k));
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    blocks.sort();
    let mut matches = 0usize;
    let mut i1 = 0usize;
    let mut j1 = 0usize;
    let mut k1 = 0usize;
    for (i2, j2, k2) in blocks {
        if i1 + k1 == i2 && j1 + k1 == j2 {
            k1 += k2;
        } else {
            if k1 > 0 {
                matches += k1;
            }
            i1 = i2;
            j1 = j2;
            k1 = k2;
        }
    }
    if k1 > 0 {
        matches += k1;
    }
    (2.0 * matches as f64) / (la + lb) as f64
}


fn is_cjk(c: char) -> bool {
    let u = c as u32;
    (0x3000..=0x9FFF).contains(&u)
        || (0xAC00..=0xD7AF).contains(&u)
        || (0xFF00..=0xFFEF).contains(&u)
        || (0x20000..=0x2FFFF).contains(&u)
}

/// Nối các đoạn chữ: giữa hai ký tự CJK không thêm dấu cách, còn lại thêm một dấu cách.
pub fn join_texts<S: AsRef<str>>(parts: &[S]) -> String {
    let mut out = String::new();
    for part in parts {
        let part = part.as_ref().trim();
        if part.is_empty() {
            continue;
        }
        if let (Some(a), Some(b)) = (out.chars().last(), part.chars().next()) {
            if !(is_cjk(a) && is_cjk(b)) {
                out.push(' ');
            }
        }
        out.push_str(part);
    }
    out
}

pub fn same_subtitle(left: &str, right: &str) -> bool {
    let a = text_key(left);
    let b = text_key(right);
    if a == b {
        return true;
    }
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let min_len = a_chars.len().min(b_chars.len());
    if min_len < 2 {
        return false;
    }
    // Câu hiện dần (dòng 1 hiện trước, dòng 2 hiện sau): coi là cùng một câu.
    let (short, long) = if a_chars.len() <= b_chars.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    if min_len >= 6 && (long.starts_with(short.as_str()) || long.ends_with(short.as_str())) {
        return true;
    }
    // Câu ngắn phải khớp tuyệt đối: hai câu khác nhau một chữ là hai câu khác nhau.
    if min_len < 8 {
        return false;
    }
    let a_digits: Vec<char> = a_chars.iter().copied().filter(|c| c.is_numeric()).collect();
    let b_digits: Vec<char> = b_chars.iter().copied().filter(|c| c.is_numeric()).collect();
    if a_digits != b_digits {
        return false;
    }
    let threshold = if min_len >= 16 { 0.9 } else { 0.88 };
    sequence_ratio(&a_chars, &b_chars) >= threshold
}

// ---------------------------------------------------------------------------------------------
// Lọc dòng trong một frame
// ---------------------------------------------------------------------------------------------

/// Một dòng chữ do OCR trả về (toạ độ pixel của ảnh đã crop/scale đưa vào OCR).
#[derive(Clone, Debug)]
pub struct RawLine {
    pub text: String,
    pub score: f64,
    pub points: Vec<[f64; 2]>,
}

/// Chữ lặp lại ở cùng vị trí trong nhiều frame (watermark, tên kênh, tiêu đề cố định).
#[derive(Clone, Debug)]
pub struct StaticLine {
    key: String,
    cx: f64,
    cy: f64,
}

#[derive(Clone, Debug)]
struct LineBox {
    text: String,
    key: String,
    score: f64,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
    tilted: bool,
}
impl LineBox {
    fn cx(&self) -> f64 {
        (self.min_x + self.max_x) / 2.0
    }
    fn cy(&self) -> f64 {
        (self.min_y + self.max_y) / 2.0
    }
    fn h(&self) -> f64 {
        (self.max_y - self.min_y).max(1.0)
    }
}

fn to_box(line: &RawLine, confidence: f64) -> Option<LineBox> {
    let text = line.text.trim().to_string();
    if text.is_empty() || !line.score.is_finite() || line.score < confidence {
        return None;
    }
    if line.points.is_empty() {
        return None;
    }
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in &line.points {
        min_x = min_x.min(p[0]);
        max_x = max_x.max(p[0]);
        min_y = min_y.min(p[1]);
        max_y = max_y.max(p[1]);
    }
    if !(min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite()) {
        return None;
    }
    // Góc nghiêng theo cạnh DÀI hơn của hộp (không phụ thuộc thứ tự điểm).
    let mut tilted = false;
    let chars = text.chars().count();
    if line.points.len() >= 3 && chars >= 2 {
        let e1 = (
            line.points[1][0] - line.points[0][0],
            line.points[1][1] - line.points[0][1],
        );
        let e2 = (
            line.points[2][0] - line.points[1][0],
            line.points[2][1] - line.points[1][1],
        );
        let len1 = e1.0.hypot(e1.1);
        let len2 = e2.0.hypot(e2.1);
        let e = if len1 >= len2 { e1 } else { e2 };
        if e.0.hypot(e.1) > 0.0 {
            let mut angle = e.1.atan2(e.0).to_degrees().abs();
            if angle > 90.0 {
                angle = 180.0 - angle;
            }
            tilted = angle > MAX_TILT_DEG;
        }
    }
    Some(LineBox {
        key: text_key(&text),
        text,
        score: line.score,
        min_x,
        max_x,
        min_y,
        max_y,
        tilted,
    })
}

fn same_static(key: &str, a: &str) -> bool {
    if key == a {
        return true;
    }
    let ka: Vec<char> = key.chars().collect();
    let kb: Vec<char> = a.chars().collect();
    ka.len().min(kb.len()) >= 4 && sequence_ratio(&ka, &kb) >= 0.8
}

fn is_static(b: &LineBox, w: f64, h: f64, statics: &[StaticLine]) -> bool {
    let cx = b.cx() / w;
    let cy = b.cy() / h;
    statics.iter().any(|s| {
        (cx - s.cx).abs() <= STATIC_POS_TOL
            && (cy - s.cy).abs() <= STATIC_POS_TOL
            && same_static(&s.key, &b.key)
    })
}

struct Row {
    boxes: Vec<LineBox>,
    cy: f64,
}
impl Row {
    fn min_x(&self) -> f64 {
        self.boxes.iter().map(|b| b.min_x).fold(f64::INFINITY, f64::min)
    }
    fn max_x(&self) -> f64 {
        self.boxes.iter().map(|b| b.max_x).fold(f64::NEG_INFINITY, f64::max)
    }
    fn cx(&self) -> f64 {
        (self.min_x() + self.max_x()) / 2.0
    }
    fn h(&self) -> f64 {
        let sum: f64 = self.boxes.iter().map(|b| b.h()).sum();
        sum / self.boxes.len() as f64
    }
    fn chars(&self) -> usize {
        self.boxes.iter().map(|b| b.key.chars().count()).sum()
    }
}

fn group_rows(mut boxes: Vec<LineBox>) -> Vec<Row> {
    boxes.sort_by(|a, b| a.cy().total_cmp(&b.cy()).then_with(|| a.min_x.total_cmp(&b.min_x)));
    let mut rows: Vec<Row> = Vec::new();
    for b in boxes {
        let cy = b.cy();
        let h = b.h();
        if let Some(last) = rows.last_mut() {
            // Cùng hàng: lệch tâm nhỏ VÀ cỡ chữ tương đương (logo/chữ nhỏ không bị gộp vào phụ đề).
            let ratio = h / last.h();
            if (cy - last.cy).abs() <= f64::max(4.0, f64::min(h, last.h()) * 0.5)
                && (0.6..=1.7).contains(&ratio)
            {
                last.boxes.push(b);
                let n = last.boxes.len() as f64;
                last.cy = last.boxes.iter().map(|x| x.cy()).sum::<f64>() / n;
                continue;
            }
        }
        rows.push(Row { cy, boxes: vec![b] });
    }
    for r in &mut rows {
        r.boxes.sort_by(|a, b| a.min_x.total_cmp(&b.min_x));
    }
    rows
}

/// Chọn khối dòng là phụ đề: neo vào dòng dài nhất ưu tiên căn giữa và nằm thấp (vùng phụ đề),
/// rồi mở rộng lên/xuống sang các dòng liền kề có cỡ chữ và căn lề tương tự. Mọi dòng còn lại bị bỏ.
fn pick_block(rows: Vec<Row>, w: f64, h: f64) -> Vec<Row> {
    if rows.len() <= 1 {
        return rows;
    }
    let weight = |r: &Row| -> f64 {
        let off = ((r.cx() / w) - 0.5).abs() * 2.0;
        let y = (r.cy / h).clamp(0.0, 1.0);
        // Ưu tiên nhẹ dòng thấp hơn để tiêu đề ở phía trên không đè lên phụ đề thật.
        r.chars() as f64 * (1.2 - off).max(0.2) * (0.65 + 0.55 * y)
    };
    let mut anchor = 0usize;
    let mut best = f64::NEG_INFINITY;
    for (i, r) in rows.iter().enumerate() {
        let wt = weight(r);
        if wt > best {
            best = wt;
            anchor = i;
        }
    }
    let (a_cx, a_h, a_min_x) = (rows[anchor].cx(), rows[anchor].h(), rows[anchor].min_x());
    let accept = |prev: &Row, next: &Row| -> bool {
        let gap = (next.cy - prev.cy).abs();
        let ratio = next.h() / a_h;
        let aligned = (next.cx() - a_cx).abs() <= 0.2 * w || (next.min_x() - a_min_x).abs() <= 0.05 * w;
        gap <= 2.4 * a_h && (0.6..=1.7).contains(&ratio) && aligned
    };
    let mut lo = anchor;
    while lo > 0 && accept(&rows[lo], &rows[lo - 1]) {
        lo -= 1;
    }
    let mut hi = anchor;
    while hi + 1 < rows.len() && accept(&rows[hi], &rows[hi + 1]) {
        hi += 1;
    }
    rows.into_iter().enumerate().filter(|(i, _)| *i >= lo && *i <= hi).map(|(_, r)| r).collect()
}

/// Văn bản phụ đề của một frame (một dòng duy nhất) và độ tin cậy trung bình.
/// `w`,`h`: kích thước ảnh đưa vào OCR (pixel).
pub fn subtitle_text(
    lines: &[RawLine],
    w: f64,
    h: f64,
    confidence: f64,
    statics: &[StaticLine],
) -> (String, f64) {
    let w = w.max(1.0);
    let h = h.max(1.0);
    let boxes: Vec<LineBox> = lines
        .iter()
        .filter_map(|l| to_box(l, confidence))
        .filter(|b| !b.tilted)
        .filter(|b| !is_static(b, w, h, statics))
        .collect();
    if boxes.is_empty() {
        return (String::new(), 0.0);
    }
    let block = pick_block(group_rows(boxes), w, h);
    let mut row_texts: Vec<String> = Vec::new();
    let (mut sum, mut n) = (0.0f64, 0usize);
    for row in &block {
        let parts: Vec<&str> = row.boxes.iter().map(|b| b.text.as_str()).collect();
        row_texts.push(join_texts(&parts));
        for b in &row.boxes {
            sum += b.score;
            n += 1;
        }
    }
    let avg = if n > 0 { sum / n as f64 } else { 0.0 };
    (join_texts(&row_texts), avg)
}

/// Tìm chữ cố định từ các frame lấy mẫu rải đều video. Trả về rỗng nếu quá ít mẫu.
pub fn find_static_lines(
    samples: &[Vec<RawLine>],
    w: f64,
    h: f64,
    confidence: f64,
) -> Vec<StaticLine> {
    if samples.len() < STATIC_MIN_SAMPLES {
        return Vec::new();
    }
    let w = w.max(1.0);
    let h = h.max(1.0);
    struct Cluster {
        line: StaticLine,
        frames: usize,
        last_frame: usize,
    }
    let mut clusters: Vec<Cluster> = Vec::new();
    for (fi, frame) in samples.iter().enumerate() {
        for line in frame {
            let Some(b) = to_box(line, confidence) else { continue };
            let (cx, cy) = (b.cx() / w, b.cy() / h);
            let found = clusters.iter_mut().find(|c| {
                (c.line.cx - cx).abs() <= STATIC_POS_TOL
                    && (c.line.cy - cy).abs() <= STATIC_POS_TOL
                    && same_static(&c.line.key, &b.key)
            });
            match found {
                Some(c) => {
                    if c.last_frame != fi {
                        c.frames += 1;
                        c.last_frame = fi;
                    }
                }
                None => clusters.push(Cluster {
                    line: StaticLine { key: b.key, cx, cy },
                    frames: 1,
                    last_frame: fi,
                }),
            }
        }
    }
    let need = ((samples.len() as f64) * STATIC_FRACTION).ceil().max(3.0) as usize;
    clusters.into_iter().filter(|c| c.frames >= need).map(|c| c.line).collect()
}

// ---------------------------------------------------------------------------------------------
// Theo dõi phụ đề theo thời gian
// ---------------------------------------------------------------------------------------------

pub struct TrackerSegment {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

type Votes = Vec<(String, u64, f64)>;

/// Chọn bản chữ tốt nhất: nhiều phiếu nhất; bản "dài hơn" (câu hiện dần) được cộng phiếu của
/// các bản ngắn nằm trong nó, nhưng chỉ khi bản dài đã xuất hiện đủ nhiều lần (chống nhiễu).
fn best_text(votes: &Votes) -> String {
    let total: u64 = votes.iter().map(|v| v.1).sum();
    let min_own = std::cmp::max(2, (total + 3) / 4);
    let keys: Vec<String> = votes.iter().map(|v| text_key(&v.0)).collect();
    let mut best = 0usize;
    let mut best_rank = (0u64, 0u64, f64::NEG_INFINITY);
    for i in 0..votes.len() {
        let mut support = votes[i].1;
        if votes[i].1 >= min_own {
            for j in 0..votes.len() {
                if i != j && keys[i].len() > keys[j].len() && keys[i].contains(keys[j].as_str()) {
                    support += votes[j].1;
                }
            }
        }
        let rank = (support, votes[i].1, votes[i].2);
        if rank.0 > best_rank.0
            || (rank.0 == best_rank.0 && (rank.1 > best_rank.1 || (rank.1 == best_rank.1 && rank.2 > best_rank.2)))
        {
            best = i;
            best_rank = rank;
        }
    }
    votes[best].0.clone()
}

struct Cand {
    first: f64,
    last: f64,
    count: u32,
    text: String,
    votes: Votes,
}
impl Cand {
    fn new(ts: f64, text: &str, score: f64) -> Self {
        Self {
            first: ts,
            last: ts,
            count: 1,
            text: text.to_string(),
            votes: vec![(text.to_string(), 1, score.max(0.0))],
        }
    }
    fn add(&mut self, ts: f64, text: &str, score: f64) {
        self.last = ts;
        self.count += 1;
        if let Some(v) = self.votes.iter_mut().find(|v| v.0 == text) {
            v.1 += 1;
            if score > v.2 {
                v.2 = score;
            }
        } else {
            self.votes.push((text.to_string(), 1, score.max(0.0)));
        }
        self.text = best_text(&self.votes);
    }
}

struct Active {
    cand: Cand,
    start: f64,
}

pub struct SubtitleTracker {
    interval: f64,
    duration: f64,
    /// Số frame liên tiếp phải thấy cùng một chữ mới công nhận (chống nhiễu 1 frame).
    confirm: u32,
    /// Số frame liên tiếp được phép "mất chữ" mà chưa kết thúc câu.
    max_gap: u32,
    active: Option<Active>,
    pending: Option<Cand>,
    missing: u32,
    last_end: f64,
}

impl SubtitleTracker {
    pub fn new(interval: f64, duration: f64) -> Self {
        let dense = interval <= 1.0 / 3.0 + 1e-9; // >= 3 mẫu/giây
        Self {
            interval,
            duration,
            confirm: if dense { 2 } else { 1 },
            max_gap: if dense { 1 } else { 0 },
            active: None,
            pending: None,
            missing: 0,
            last_end: 0.0,
        }
    }

    pub fn observe(&mut self, ts: f64, text: &str, score: f64) -> Vec<TrackerSegment> {
        let mut done = Vec::new();
        if text.is_empty() {
            self.pending = None;
            if self.active.is_some() {
                self.missing += 1;
                if self.missing > self.max_gap {
                    if let Some(seg) = self.finish(None) {
                        done.push(seg);
                    }
                }
            }
            return done;
        }
        let matches_active = self
            .active
            .as_ref()
            .map(|a| same_subtitle(&a.cand.text, text))
            .unwrap_or(false);
        if matches_active {
            if let Some(a) = self.active.as_mut() {
                a.cand.add(ts, text, score);
            }
            self.missing = 0;
            self.pending = None;
            return done;
        }
        // Chữ khác chữ đang hiển thị: gom thành ứng viên, đủ số frame liên tiếp mới chuyển câu.
        let continues = self
            .pending
            .as_ref()
            .map(|p| same_subtitle(&p.text, text))
            .unwrap_or(false);
        if continues {
            if let Some(p) = self.pending.as_mut() {
                p.add(ts, text, score);
            }
        } else {
            self.pending = Some(Cand::new(ts, text, score));
        }
        if self.active.is_some() {
            self.missing += 1;
        }
        let confirmed = self.pending.as_ref().map(|p| p.count >= self.confirm).unwrap_or(false);
        if confirmed {
            if let Some(p) = self.pending.take() {
                // Câu mới xuất hiện từ frame đầu tiên của ứng viên (trừ nửa chu kỳ lấy mẫu).
                let boundary = (p.first - self.interval / 2.0).max(0.0);
                if let Some(seg) = self.finish(Some(boundary)) {
                    done.push(seg);
                }
                let start = self.last_end.max(boundary);
                self.active = Some(Active { cand: p, start });
                self.missing = 0;
            }
        } else if self.active.is_some() && self.missing > self.max_gap {
            if let Some(seg) = self.finish(None) {
                done.push(seg);
            }
        }
        done
    }

    pub fn finish(&mut self, limit: Option<f64>) -> Option<TrackerSegment> {
        let a = self.active.take()?;
        self.missing = 0;
        let mut end = (a.cand.last + self.interval / 2.0).min(self.duration);
        if let Some(l) = limit {
            end = end.min(l);
        }
        let start = round3(a.start);
        let end = round3(end);
        if end <= start {
            return None;
        }
        self.last_end = end;
        Some(TrackerSegment {
            start,
            end,
            text: a.cand.text,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, x0: f64, y0: f64, x1: f64, y1: f64) -> RawLine {
        RawLine {
            text: text.into(),
            score: 0.95,
            points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
        }
    }
    fn tilted(text: &str) -> RawLine {
        RawLine {
            text: text.into(),
            score: 0.95,
            points: vec![[500.0, 300.0], [700.0, 240.0], [710.0, 275.0], [510.0, 335.0]],
        }
    }

    #[test]
    fn drops_title_small_text_and_tilted_watermark_and_joins_rows() {
        // Khung 1280x360. Phụ đề 2 dòng căn giữa, chữ cao ~40.
        let lines = vec![
            line("青梅老师住我家", 10.0, 10.0, 260.0, 40.0), // tiêu đề trái-trên, nhỏ
            tilted("AIGC"),
            line("我们今天一起去", 400.0, 250.0, 880.0, 292.0),
            line("公园玩好不好", 430.0, 300.0, 850.0, 342.0),
            line("@kenh123", 1100.0, 330.0, 1270.0, 352.0), // logo nhỏ ở góc
        ];
        let (t, s) = subtitle_text(&lines, 1280.0, 360.0, 0.65, &[]);
        assert_eq!(t, "我们今天一起去公园玩好不好");
        assert!(s > 0.9);
    }

    #[test]
    fn static_lines_are_removed() {
        let wm = |i: usize| line("频道名称AI", 30.0, 20.0 + (i % 2) as f64, 300.0, 55.0);
        let mut samples = Vec::new();
        for i in 0..10 {
            let mut f = vec![wm(i)];
            if i % 3 == 0 {
                f.push(line(&format!("字幕内容第{}句话在这里", i), 300.0, 300.0, 900.0, 340.0));
            }
            samples.push(f);
        }
        let statics = find_static_lines(&samples, 1280.0, 360.0, 0.65);
        assert_eq!(statics.len(), 1);
        let frame = vec![
            wm(0),
            line("真正的字幕内容在这里", 300.0, 300.0, 900.0, 340.0),
        ];
        let (t, _) = subtitle_text(&frame, 1280.0, 360.0, 0.65, &statics);
        assert_eq!(t, "真正的字幕内容在这里");
    }

    #[test]
    fn same_subtitle_rules() {
        assert!(same_subtitle("你好 世界", "你好世界"));
        assert!(!same_subtitle("你今天去哪里了", "你明天去哪里了")); // 7 ký tự: khác 1 chữ = khác câu
        assert!(same_subtitle("今天我们一起去公园玩耍", "今天我们一起去公园玩要")); // 10 ký tự, 1 chữ OCR sai
        assert!(!same_subtitle("今天我们一起去公园玩耍1", "今天我们一起去公园玩耍2")); // khác chữ số
        assert!(same_subtitle("我们今天一起去", "我们今天一起去公园玩")); // hiện dần
        assert!(!same_subtitle("是的", "是的没错")); // quá ngắn để coi là hiện dần
    }

    fn run(tr: &mut SubtitleTracker, frames: &[(f64, &str)]) -> Vec<(f64, f64, String)> {
        let mut out = Vec::new();
        for (t, txt) in frames {
            for s in tr.observe(*t, txt, 0.9) {
                out.push((s.start, s.end, s.text));
            }
        }
        if let Some(s) = tr.finish(None) {
            out.push((s.start, s.end, s.text));
        }
        out
    }

    #[test]
    fn tracker_timing_and_noise() {
        let mut tr = SubtitleTracker::new(0.25, 20.0);
        let a = "大家好欢迎来到我的频道";
        let b = "今天我们来聊聊新的话题";
        let frames: Vec<(f64, &str)> = vec![
            (0.0, ""),
            (0.25, ""),
            (0.5, "乱码噪声"),  // nhiễu 1 frame -> bị bỏ
            (0.75, ""),
            (1.0, a),
            (1.25, a),
            (1.5, ""), // rớt 1 frame -> không cắt câu
            (1.75, a),
            (2.0, a),
            (2.25, b),
            (2.5, b),
            (2.75, b),
            (3.0, ""),
            (3.25, ""),
        ];
        let out = run(&mut tr, &frames);
        assert_eq!(out.len(), 2, "{:?}", out);
        assert_eq!(out[0].2, a);
        assert!((out[0].0 - 0.875).abs() < 1e-6, "{:?}", out);
        assert!((out[0].1 - 2.125).abs() < 1e-6, "{:?}", out);
        assert_eq!(out[1].2, b);
        assert!((out[1].0 - 2.125).abs() < 1e-6, "{:?}", out);
        assert!((out[1].1 - 2.875).abs() < 1e-6, "{:?}", out);
    }

    #[test]
    fn tracker_progressive_second_line() {
        let mut tr = SubtitleTracker::new(0.25, 20.0);
        let l1 = "我们今天一起去";
        let full = "我们今天一起去公园玩好不好";
        let frames: Vec<(f64, &str)> = vec![
            (1.0, l1),
            (1.25, l1),
            (1.5, l1),
            (1.75, full),
            (2.0, full),
            (2.25, full),
            (2.5, full),
            (2.75, ""),
            (3.0, ""),
        ];
        let out = run(&mut tr, &frames);
        assert_eq!(out.len(), 1, "{:?}", out);
        assert_eq!(out[0].2, full);
        assert!((out[0].0 - 0.875).abs() < 1e-6);
    }

    #[test]
    fn low_fps_confirms_immediately() {
        let mut tr = SubtitleTracker::new(1.0, 30.0);
        let out = run(&mut tr, &[(1.0, "第一句话在这里"), (2.0, "第一句话在这里"), (3.0, "第二句话在这里"), (4.0, "")]);
        assert_eq!(out.len(), 2, "{:?}", out);
        assert!((out[0].1 - 2.5).abs() < 1e-6 && (out[1].0 - 2.5).abs() < 1e-6, "{:?}", out);
    }

    #[test]
    fn lower_row_beats_longer_top_title() {
        let lines = vec![
            // Tiêu đề dài hơn nhưng nằm cao, căn giữa.
            line("欢迎订阅我的频道每天更新", 340.0, 60.0, 940.0, 104.0),
            // Phụ đề ngắn hơn, nằm thấp.
            line("今天天气真不错啊哈", 400.0, 560.0, 880.0, 604.0),
        ];
        let (t, _) = subtitle_text(&lines, 1280.0, 720.0, 0.65, &[]);
        assert_eq!(t, "今天天气真不错啊哈");
    }

    #[test]
    fn five_sample_static_needs_four_frames() {
        let wm_a = |i: usize| line("频道名称ABC", 30.0, 20.0 + (i % 2) as f64, 300.0, 55.0);
        let wm_b = |i: usize| line("关注我看更多", 900.0, 20.0 + (i % 2) as f64, 1150.0, 55.0);
        let mut samples = Vec::new();
        for i in 0..5 {
            let mut f = Vec::new();
            if i < 4 {
                f.push(wm_a(i));
            }
            if i < 3 {
                f.push(wm_b(i));
            }
            samples.push(f);
        }
        let statics = find_static_lines(&samples, 1280.0, 720.0, 0.65);
        assert_eq!(statics.len(), 1, "{:?}", statics.iter().map(|s| &s.key).collect::<Vec<_>>());
        assert_eq!(statics[0].key, text_key("频道名称ABC"));
    }
}
