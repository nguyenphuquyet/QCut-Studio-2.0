use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

use crate::db::Db;
use crate::model::*;
use crate::process::{self, resolve_tools};

pub const OV_SIZE: usize = 960;
pub const OV_FPS: usize = 30;
pub const OV_SECONDS: usize = 8;
const N: usize = OV_FPS * OV_SECONDS;
const W: usize = OV_SIZE;
const H: usize = OV_SIZE;

fn rng(mut seed: i32) -> impl FnMut() -> f64 {
    move || {
        seed = seed.wrapping_add(0x6d2b79f5u32 as i32);
        let s = seed as u32;
        let mut t = (s ^ (s >> 15)).wrapping_mul(1u32 | s);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61u32 | t)) ^ t;
        (((t ^ (t >> 14)) as u32) as f64) / 4294967296.0
    }
}

type Rgb = [f64; 3];

#[derive(Clone, Copy, PartialEq)]
enum OvKind {
    Dot,
    Streak,
}

#[derive(Clone)]
struct Pattern {
    kind: OvKind,
    x0: f64,
    y0: f64,
    wraps_y: i32,
    wraps_x: i32,
    sway_a: f64,
    sway_m: i32,
    phase: f64,
    r: f64,
    len: f64,
    a: f64,
    color: Rgb,
    twinkle: i32,
    dir: i32,
}

struct Ovr {
    r: Box<dyn FnMut() -> f64>,
}
impl Ovr {
    fn f(&mut self) -> f64 {
        (self.r)()
    }
    fn ri(&mut self, a: i32, b: i32) -> i32 {
        a + ((self.f() * (b - a + 1) as f64).floor() as i32)
    }
}

fn build_overlay(id: &str) -> Vec<Pattern> {
    let seed: u32 = id
        .chars()
        .fold(7u32, |a, c| a.wrapping_mul(31).wrapping_add(c as u32));
    let mut r = Ovr {
        r: Box::new(rng(seed as i32)),
    };
    let mut out: Vec<Pattern> = Vec::new();
    let mut add = |n: usize,
                   r: &mut Ovr,
                   mut f: Box<dyn FnMut(&mut Ovr, usize, Pattern) -> Pattern>| {
        for i in 0..n {
            let base = Pattern {
                kind: OvKind::Dot,
                x0: r.f() * W as f64,
                y0: r.f() * H as f64,
                wraps_y: 1,
                wraps_x: 0,
                sway_a: 0.0,
                sway_m: 1,
                phase: r.f() * std::f64::consts::PI * 2.0,
                r: 2.0,
                len: 0.0,
                a: 1.0,
                color: [255.0, 255.0, 255.0],
                twinkle: 0,
                dir: 1,
            };
            out.push(f(r, i, base));
        }
    };
    match id {
        "snow" => add(
            260,
            &mut r,
            Box::new(|r, _, b| {
                let d = r.f();
                Pattern {
                    r: 3.0 + d * 7.0,
                    a: 0.6 + d * 0.4,
                    wraps_y: if d > 0.6 { 2 } else { 1 },
                    sway_a: 10.0 + r.f() * 30.0,
                    sway_m: r.ri(1, 3),
                    ..b
                }
            }),
        ),
        "blizzard" => add(
            520,
            &mut r,
            Box::new(|r, _, b| {
                let d = r.f();
                Pattern {
                    r: 2.5 + d * 6.0,
                    a: 0.55 + d * 0.45,
                    wraps_y: r.ri(2, 4),
                    wraps_x: -r.ri(1, 2),
                    sway_a: 6.0 + r.f() * 14.0,
                    sway_m: r.ri(2, 5),
                    ..b
                }
            }),
        ),
        "rain" => add(
            330,
            &mut r,
            Box::new(|r, _, b| {
                let d = r.f();
                Pattern {
                    kind: OvKind::Streak,
                    r: 1.3 + d * 1.5,
                    len: 40.0 + d * 90.0,
                    a: 0.35 + d * 0.5,
                    wraps_y: r.ri(9, 14),
                    wraps_x: -1,
                    color: [190.0, 210.0, 255.0],
                    ..b
                }
            }),
        ),
        "sparkle" => add(
            150,
            &mut r,
            Box::new(|r, _, b| {
                let d = r.f();
                Pattern {
                    r: 3.0 + d * 6.0,
                    a: 0.7 + d * 0.3,
                    wraps_y: 1,
                    dir: -1,
                    sway_a: 14.0 + r.f() * 26.0,
                    sway_m: r.ri(1, 3),
                    twinkle: r.ri(2, 6),
                    color: [255.0, 220.0, 130.0],
                    ..b
                }
            }),
        ),
        "bokeh" => add(
            26,
            &mut r,
            Box::new(|r, _, b| {
                let pal: [Rgb; 4] = [
                    [255.0, 200.0, 230.0],
                    [190.0, 220.0, 255.0],
                    [255.0, 240.0, 190.0],
                    [200.0, 255.0, 230.0],
                ];
                Pattern {
                    r: 28.0 + r.f() * 60.0,
                    a: 0.12 + r.f() * 0.16,
                    wraps_y: 1,
                    dir: -1,
                    sway_a: 30.0 + r.f() * 50.0,
                    sway_m: 1,
                    twinkle: r.ri(1, 2),
                    color: pal[r.ri(0, 3) as usize],
                    ..b
                }
            }),
        ),
        "embers" => add(
            120,
            &mut r,
            Box::new(|r, _, b| {
                let d = r.f();
                Pattern {
                    r: 2.5 + d * 4.5,
                    a: 0.7 + d * 0.3,
                    wraps_y: r.ri(1, 2),
                    dir: -1,
                    wraps_x: if r.f() < 0.5 { 0 } else { 1 },
                    sway_a: 20.0 + r.f() * 40.0,
                    sway_m: r.ri(1, 3),
                    twinkle: r.ri(3, 8),
                    color: [255.0, 140.0 + r.ri(0, 60) as f64, 40.0],
                    ..b
                }
            }),
        ),
        _ => {}
    }
    out
}

fn add_rgb(buf: &mut [u8], i: usize, c: Rgb, k: f64) {
    for ch in 0..3 {
        let v = (buf[i + ch] as f64 + c[ch] * k).min(255.0);
        buf[i + ch] = v as u8;
    }
}

fn splat(buf: &mut [u8], cx: f64, cy: f64, r: f64, c: Rgb, a: f64, soft: f64) {
    let x0 = (cx - r).floor().max(0.0) as i64;
    let x1 = (cx + r).ceil().min((W - 1) as f64) as i64;
    let y0 = (cy - r).floor().max(0.0) as i64;
    let y1 = (cy + r).ceil().min((H - 1) as f64) as i64;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = ((x as f64 + 0.5 - cx).hypot(y as f64 + 0.5 - cy)) / r;
            if d >= 1.0 {
                continue;
            }
            let k = (1.0 - d).powf(soft) * a;
            let i = (y as usize * W + x as usize) * 3;
            add_rgb(buf, i, c, k);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn streak(
    buf: &mut [u8],
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
    len: f64,
    th: f64,
    c: Rgb,
    a: f64,
) {
    let ex = x - dx * len;
    let ey = y - dy * len;
    let x0 = (x.min(ex) - th - 1.0).floor().max(0.0) as i64;
    let x1 = (x.max(ex) + th + 1.0).ceil().min((W - 1) as f64) as i64;
    let y0 = (y.min(ey) - th - 1.0).floor().max(0.0) as i64;
    let y1 = (y.max(ey) + th + 1.0).ceil().min((H - 1) as f64) as i64;
    let vx = ex - x;
    let vy = ey - y;
    let l2 = if vx * vx + vy * vy == 0.0 {
        1.0
    } else {
        vx * vx + vy * vy
    };
    for yy in y0..=y1 {
        for xx in x0..=x1 {
            let t = ((((xx as f64 + 0.5 - x) * vx + (yy as f64 + 0.5 - y) * vy) / l2).clamp(0.0, 1.0));
            let d = ((xx as f64 + 0.5 - (x + vx * t)).hypot(yy as f64 + 0.5 - (y + vy * t))) / th;
            if d >= 1.0 {
                continue;
            }
            let k = (1.0 - d) * a * (1.0 - t * 0.8);
            let i = (yy as usize * W + xx as usize) * 3;
            add_rgb(buf, i, c, k);
        }
    }
}

fn frame(ps: &[Pattern], f: usize, buf: &mut [u8]) {
    buf.fill(0);
    let u = f as f64 / N as f64;
    let tau = std::f64::consts::PI * 2.0;
    for p in ps {
        let mut x = p.x0 + p.wraps_x as f64 * W as f64 * u + p.sway_a * (tau * p.sway_m as f64 * u + p.phase).sin();
        let mut y = p.y0 + p.dir as f64 * p.wraps_y as f64 * H as f64 * u;
        x = ((x % W as f64) + W as f64) % W as f64;
        y = ((y % H as f64) + H as f64) % H as f64;
        let a = if p.twinkle != 0 {
            p.a * (0.35 + 0.65 * (0.5 + 0.5 * (tau * p.twinkle as f64 * u + p.phase).sin()))
        } else {
            p.a
        };
        let pad = if p.kind == OvKind::Streak { p.len + p.r } else { p.r };
        for ox in [-(W as f64), 0.0, W as f64] {
            if x + ox + pad < 0.0 || x + ox - pad >= W as f64 {
                continue;
            }
            for oy in [-(H as f64), 0.0, H as f64] {
                if y + oy + pad < 0.0 || y + oy - pad >= H as f64 {
                    continue;
                }
                if p.kind == OvKind::Streak {
                    let vx = (p.wraps_x as f64 * W as f64) / (p.wraps_y as f64 * H as f64);
                    let n = vx.hypot(1.0);
                    streak(buf, x + ox, y + oy, vx / n, 1.0 / n, p.len, p.r, p.color, a);
                } else {
                    let soft = if p.r > 15.0 { 0.8 } else { 1.0 };
                    splat(buf, x + ox, y + oy, p.r, p.color, a, soft);
                }
            }
        }
    }
}

fn hidden_cmd(exe: &str, args: &[String]) -> Command {
    let mut cmd = Command::new(exe);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

fn generate_overlay(ffmpeg: &str, id: &str, out: &str) -> Result<(), String> {
    let ps = build_overlay(id);
    if ps.is_empty() {
        return Err(format!("Overlay không tồn tại: {}", id));
    }
    let args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-y".into(),
        "-f".into(),
        "rawvideo".into(),
        "-pix_fmt".into(),
        "rgb24".into(),
        "-s".into(),
        format!("{}x{}", W, H),
        "-r".into(),
        OV_FPS.to_string(),
        "-i".into(),
        "pipe:0".into(),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "20".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-movflags".into(),
        "+faststart".into(),
        out.into(),
    ];
    let mut child = hidden_cmd(ffmpeg, &args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("FFmpeg overlay: {}", e))?;
    let mut stderr = child.stderr.take();
    let err_handle = std::thread::spawn(move || {
        use std::io::Read;
        let mut text = String::new();
        if let Some(ref mut s) = stderr {
            let mut b = [0u8; 4096];
            while let Ok(n) = s.read(&mut b) {
                if n == 0 {
                    break;
                }
                text.push_str(&String::from_utf8_lossy(&b[..n]));
            }
        }
        text
    });
    let mut stdin = child.stdin.take().ok_or("FFmpeg overlay: stdin")?;
    let mut buf = vec![0u8; W * H * 3];
    let mut write_err: Option<String> = None;
    for f in 0..N {
        frame(&ps, f, &mut buf);
        if let Err(e) = stdin.write_all(&buf) {
            write_err = Some(e.to_string());
            break;
        }
    }
    drop(stdin);
    let status = child.wait().map_err(|e| e.to_string())?;
    let err = err_handle.join().unwrap_or_default();
    if !status.success() {
        let tail: String = err
            .chars()
            .rev()
            .take(400)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return Err(format!("FFmpeg overlay: {}", tail));
    }
    if let Some(e) = write_err {
        return Err(format!("FFmpeg overlay: {}", e));
    }
    Ok(())
}

// ---- Music: pad/arpeggio synthesized with aevalsrc. Frequencies snap to k/LEN Hz for seamless loop. ----
pub const MUSIC_SECONDS: f64 = 48.0;
fn snap(f: f64) -> f64 {
    (f * MUSIC_SECONDS).round() / MUSIC_SECONDS
}
fn hz(semi: f64) -> f64 {
    snap(440.0 * 2f64.powf(semi / 12.0))
}
fn jn(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{}", v)
    }
}

struct MusicDef {
    chords: Vec<Vec<f64>>,
    bar: f64,
    style: &'static str,
    vol: f64,
    lp: f64,
    echo: &'static str,
}

fn music_def(id: &str) -> Option<MusicDef> {
    let am = vec![-24.0, -12.0, -9.0, -5.0];
    let f = vec![-28.0, -16.0, -12.0, -8.0];
    let c = vec![-33.0, -21.0, -17.0, -14.0];
    let g = vec![-26.0, -14.0, -10.0, -7.0];
    let cm9 = vec![-21.0, -9.0, -5.0, -2.0];
    let ab = vec![-28.0, -16.0, -12.0, -9.0];
    Some(match id {
        "calm" => MusicDef {
            chords: vec![am.clone(), f.clone(), c.clone(), g.clone()],
            bar: 12.0,
            style: "pad",
            vol: 0.16,
            lp: 1800.0,
            echo: "0.8:0.6:900|1400:0.35|0.25",
        },
        "warm" => MusicDef {
            chords: vec![c.clone(), g.clone(), am.clone(), f.clone()],
            bar: 12.0,
            style: "pad",
            vol: 0.17,
            lp: 2400.0,
            echo: "0.8:0.5:700:0.3",
        },
        "dream" => MusicDef {
            chords: vec![cm9.clone(), ab.clone(), cm9.clone(), ab.clone()],
            bar: 12.0,
            style: "bell",
            vol: 0.2,
            lp: 3200.0,
            echo: "0.8:0.7:1100|1700:0.5|0.4",
        },
        "pulse" => MusicDef {
            chords: vec![am, f, c, g],
            bar: 12.0,
            style: "arp",
            vol: 0.22,
            lp: 3000.0,
            echo: "0.8:0.5:350:0.3",
        },
        _ => return None,
    })
}

fn music_expression(d: &MusicDef) -> String {
    let n = d.chords.len();
    let l = d.bar;
    let seg = format!("floor(mod(t,{})/{})", jn(l * n as f64), jn(l));
    let u = format!("mod(t,{})", jn(l));
    let pick = |v: usize| -> String {
        let last = &d.chords[n - 1];
        let mut e = jn(hz(last[v % last.len()]));
        for i in (0..n - 1).rev() {
            let chord = &d.chords[i];
            e = format!(
                "if(lt({},{ }),{}, {})",
                seg,
                i + 1,
                jn(hz(chord[v % chord.len()])),
                e
            );
        }
        e
    };
    match d.style {
        "pad" => {
            let env = format!("pow(sin(PI*{}/{}),0.7)", u, jn(l));
            let voice = |v: usize| -> String {
                let p = pick(v);
                format!(
                    "(sin(2*PI*{}*t)+0.25*sin(4*PI*{}*t)+0.4*sin(2*PI*({}+0.167)*t))",
                    p, p, p
                )
            };
            let lfo = format!("(0.85+0.15*sin(2*PI*t/{}))", jn(MUSIC_SECONDS / 6.0));
            let voices: Vec<String> = (0..4).map(voice).collect();
            format!("{}*{}*{}*({})", jn(d.vol / 2.0), env, lfo, voices.join("+"))
        }
        "bell" => {
            let s = 3.0;
            let k = format!("floor(mod(t,{})/{})", jn(l), jn(s));
            let lt = format!("mod(t,{})", jn(s));
            let tone = |v: usize, oct: i32| -> String {
                format!("sin(2*PI*{}*{}*t)*exp(-{}*1.3)", oct, pick(v), lt)
            };
            let choose = format!(
                "if(lt(mod({},4),1),{},if(lt(mod({},4),2),{},if(lt(mod({},4),3),{},{})))",
                k,
                tone(0, 4),
                k,
                tone(2, 4),
                k,
                tone(1, 4),
                tone(3, 2)
            );
            let padv = format!(
                "0.35*pow(sin(PI*{}/{}),0.7)*(sin(2*PI*{}*t)+sin(2*PI*{}*t))",
                u,
                jn(l),
                pick(0),
                pick(2)
            );
            format!("{}*(0.6*({})+{})", jn(d.vol), choose, padv)
        }
        _ => {
            let s = 0.5;
            let k = format!("floor(mod(t,{})/{})", jn(l), jn(s));
            let lt = format!("mod(t,{})", jn(s));
            let idx = format!("mod({},6)", k);
            let tone = |v: usize, oct: i32| -> String {
                format!("sin(2*PI*{}*{}*t)*exp(-{}*7)", oct, pick(v), lt)
            };
            let arp = format!(
                "if(lt({},1),{},if(lt({},2),{},if(lt({},3),{},if(lt({},4),{},if(lt({},5),{},{})))))",
                idx,
                tone(0, 4),
                idx,
                tone(1, 4),
                idx,
                tone(2, 4),
                idx,
                tone(3, 4),
                idx,
                tone(2, 4),
                tone(1, 4)
            );
            let bass = format!(
                "0.5*pow(sin(PI*{}/{}),0.5)*sin(2*PI*{}*t)",
                u,
                jn(l),
                pick(0)
            );
            format!("{}*(0.55*({})+{})", jn(d.vol), arp, bass)
        }
    }
}

fn generate_music(ffmpeg: &str, id: &str, out: &str) -> Result<(), String> {
    let d = music_def(id).ok_or_else(|| format!("Nhạc không tồn tại: {}", id))?;
    let expr = music_expression(&d);
    let args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-y".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!(
            "aevalsrc=exprs='{}|{}':s=44100:d={}",
            expr,
            expr,
            jn(MUSIC_SECONDS)
        ),
        "-af".into(),
        format!(
            "lowpass=f={},aecho={},volume=1.6,alimiter=limit=0.9",
            jn(d.lp),
            d.echo
        ),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "128k".into(),
        out.into(),
    ];
    let output = hidden_cmd(ffmpeg, &args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let tail: String = err.chars().rev().take(400).collect::<Vec<_>>().into_iter().rev().collect();
        return Err(format!("FFmpeg music: {}", tail));
    }
    Ok(())
}

static LIB_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn valid_library_file(file: &str) -> Option<bool> {
    if OVERLAY_CATALOG.iter().any(|x| x.file == file) {
        return Some(true);
    }
    if MUSIC_CATALOG.iter().any(|x| x.file == file) {
        return Some(false);
    }
    None
}

fn nonempty_file(p: &std::path::Path) -> bool {
    fs::metadata(p).map(|m| m.is_file() && m.len() > 0).unwrap_or(false)
}

/// Ensure a library file exists in data/assets; copy from LIBRARY_DIR if present, else synthesize.
pub fn ensure_library_file(db: &Db, file: &str) -> Result<(String, f64), String> {
    let Some(is_overlay) = valid_library_file(file) else {
        return Err(format!("File thư viện không hợp lệ: {}", file));
    };
    let lock = LIB_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock.lock().map_err(|_| "library lock".to_string())?;
    let dest = db.asset(file)?;
    if !nonempty_file(&dest) {
        let mut copied = false;
        let src = process::library_root().join(file);
        if nonempty_file(&src) {
            let tmp = db.asset(&format!("tmp-{}-{}", new_id(), file))?;
            let r = fs::copy(&src, &tmp)
                .map_err(|e| e.to_string())
                .and_then(|_| fs::rename(&tmp, &dest).map_err(|e| e.to_string()));
            let _ = fs::remove_file(&tmp);
            r?;
            copied = true;
        }
        if !copied {
            let settings = resolve_tools(db.get_settings(false)?, &db.root);
            let tmp = db.asset(&format!("tmp-{}-{}", new_id(), file))?;
            let result = if is_overlay {
                generate_overlay(&settings.ffmpeg, file, &tmp.to_string_lossy())
            } else {
                generate_music(&settings.ffmpeg, file, &tmp.to_string_lossy())
            };
            let result = result.and_then(|_| fs::rename(&tmp, &dest).map_err(|e| e.to_string()));
            let _ = fs::remove_file(&tmp);
            result?;
        }
    }
    let settings = resolve_tools(db.get_settings(false)?, &db.root);
    let info = process::probe(db, &settings.ffprobe, &dest)?;
    let duration = info
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| d.as_f64()))
        .unwrap_or(0.0);
    Ok((file.to_string(), duration))
}

pub fn library_catalog_json() -> serde_json::Value {
    let overlays: Vec<_> = OVERLAY_CATALOG
        .iter()
        .map(|x| {
            serde_json::json!({
                "id": x.id, "name": x.name, "desc": x.desc, "file": x.file, "kind": "overlay",
            })
        })
        .collect();
    let music: Vec<_> = MUSIC_CATALOG
        .iter()
        .map(|x| {
            serde_json::json!({
                "id": x.id, "name": x.name, "desc": x.desc, "file": x.file, "kind": "music",
            })
        })
        .collect();
    let mut map: HashMap<&str, serde_json::Value> = HashMap::new();
    map.insert("overlays", serde_json::Value::Array(overlays));
    map.insert("music", serde_json::Value::Array(music));
    serde_json::to_value(map).unwrap_or_default()
}
