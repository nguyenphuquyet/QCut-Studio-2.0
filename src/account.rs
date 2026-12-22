//! QCut AI account, token wallet and payments (SePay / GPMPay / PayOS / TinoPay).
//!
//! The desktop app talks to the update/platform server (`update-server/`):
//! register/login, token usage, and the OpenAI-compatible AI proxy.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use eframe::egui::Context;
use serde_json::{json, Value};

const DEFAULT_BASE: &str = "https://qcut-studio-update.vercel.app";

#[derive(Default, Clone)]
struct Session {
    root: Option<PathBuf>,
    token: Option<String>,
    email: String,
}

fn session() -> &'static Mutex<Session> {
    static SESSION: OnceLock<Mutex<Session>> = OnceLock::new();
    SESSION.get_or_init(|| Mutex::new(Session::default()))
}

/// Load the saved login token from `<data>/account.json`.
pub fn init(root: &Path) {
    let file = root.join("account.json");
    let parsed = fs::read_to_string(&file)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok());
    let token = parsed
        .as_ref()
        .and_then(|v| v.get("token").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let email = parsed
        .as_ref()
        .and_then(|v| v.get("email").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    if let Ok(mut s) = session().lock() {
        s.root = Some(root.to_path_buf());
        s.token = token;
        s.email = email;
    }
}

pub fn token() -> Option<String> {
    session()
        .lock()
        .ok()
        .and_then(|s| s.token.clone().filter(|t| !t.trim().is_empty()))
}

pub fn saved_email() -> String {
    session()
        .lock()
        .ok()
        .map(|s| s.email.clone())
        .unwrap_or_default()
}

fn set_session(root: &Path, token: Option<String>, email: &str) -> Result<(), String> {
    if let Ok(mut s) = session().lock() {
        s.root = Some(root.to_path_buf());
        s.token = token.clone();
        s.email = email.to_string();
    }
    let file = root.join("account.json");
    match token {
        Some(t) if !t.trim().is_empty() => {
            fs::create_dir_all(root).map_err(|e| e.to_string())?;
            let body = json!({ "token": t, "email": email });
            let text = serde_json::to_string_pretty(&body).map_err(|e| e.to_string())?;
            let tmp = root.join("account.json.tmp");
            fs::write(&tmp, &text).map_err(|e| e.to_string())?;
            if fs::rename(&tmp, &file).is_err() {
                let _ = fs::remove_file(&file);
                fs::rename(&tmp, &file).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        _ => {
            let _ = fs::remove_file(&file);
            Ok(())
        }
    }
}

fn same_session_token(token: &str) -> bool {
    session()
        .lock()
        .ok()
        .map(|s| s.token.as_deref() == Some(token))
        .unwrap_or(false)
}

/// Base URL of the platform/update server derived from the configured update URL
/// (or `QCUT_PLATFORM_URL` when set).
pub fn api_base(update_url: &str) -> String {
    if let Ok(v) = std::env::var("QCUT_PLATFORM_URL") {
        let v = v.trim().trim_end_matches('/');
        if !v.is_empty() {
            return v.to_string();
        }
    }
    let mut base = update_url.trim().trim_end_matches('/').to_string();
    if let Some(stripped) = base.strip_suffix("/api/latest") {
        base = stripped.trim_end_matches('/').to_string();
    }
    if base.is_empty() {
        base = DEFAULT_BASE.to_string();
    }
    base
}

/// OpenAI-compatible base URL for the platform AI proxy.
pub fn ai_proxy_base(update_url: &str) -> String {
    format!("{}/api/ai", api_base(update_url))
}

#[derive(Clone, Default)]
pub struct AccountState {
    pub loaded: bool,
    pub logged_in: bool,
    pub email: String,
    pub name: String,
    pub tokens: f64,
    pub usage_percent: f64,
    pub remaining_percent: f64,
    pub total_input_tokens: f64,
    pub total_output_tokens: f64,
    pub tokens_spent: f64,
    pub tokens_purchased: f64,
    pub pricing_input: f64,
    pub pricing_output: f64,
    pub free_tokens: f64,
    pub packages: Vec<Value>,
    pub providers: Vec<Value>,
    pub ai_configured: bool,
    pub payment: Option<Value>,
    pub payment_id: String,
    pub busy: bool,
    pub message: String,
    pub error: String,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(45))
        .redirects(4)
        .build()
}

fn request_json(
    method: &str,
    url: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> Result<Value, String> {
    let req = match method {
        "POST" => agent().post(url),
        _ => agent().get(url),
    };
    let mut req = req.set("Accept", "application/json");
    if let Some(t) = token.filter(|t| !t.trim().is_empty()) {
        req = req.set("Authorization", &format!("Bearer {}", t));
    }
    let result = match body {
        Some(b) => req
            .set("Content-Type", "application/json")
            .send_string(&b.to_string()),
        None => req.call(),
    };
    let (status, text) = match result {
        Ok(resp) => (
            resp.status(),
            resp.into_string().map_err(|e| e.to_string())?,
        ),
        Err(ureq::Error::Status(code, resp)) => (
            code,
            resp.into_string().unwrap_or_default(),
        ),
        Err(e) => return Err(format!("Không kết nối được máy chủ: {}", e)),
    };
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        let msg = parsed
            .get("error")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| text.chars().take(160).collect());
        return Err(if msg.is_empty() {
            format!("HTTP {}", status)
        } else {
            msg
        });
    }
    if parsed.is_null() {
        return Err(format!(
            "Máy chủ trả dữ liệu không hợp lệ: {}",
            text.chars().take(120).collect::<String>()
        ));
    }
    Ok(parsed)
}

fn f64_field(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn apply_user(state: &mut AccountState, user: &Value) {
    state.logged_in = true;
    state.email = user
        .get("email")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    state.name = user
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    state.tokens = user
        .get("balanceVnd")
        .and_then(Value::as_f64)
        .or_else(|| user.get("tokens").and_then(Value::as_f64))
        .unwrap_or(0.0);
    state.usage_percent = f64_field(user, "usagePercent");
    state.remaining_percent = f64_field(user, "remainingPercent");
    state.total_input_tokens = f64_field(user, "totalInputTokens");
    state.total_output_tokens = f64_field(user, "totalOutputTokens");
    state.tokens_spent = user
        .get("tokensSpentVnd")
        .and_then(Value::as_f64)
        .or_else(|| user.get("tokensSpent").and_then(Value::as_f64))
        .unwrap_or(0.0);
    state.tokens_purchased = user
        .get("tokensPurchasedVnd")
        .and_then(Value::as_f64)
        .or_else(|| user.get("tokensPurchased").and_then(Value::as_f64))
        .unwrap_or(0.0);
}

fn apply_me(state: &mut AccountState, data: &Value) {
    if let Some(user) = data.get("user") {
        apply_user(state, user);
    }
    if let Some(pricing) = data.get("pricing") {
        state.pricing_input = pricing
            .get("inputVndPer1m")
            .and_then(Value::as_f64)
            .or_else(|| {
                pricing
                    .get("inputVndPer1k")
                    .and_then(Value::as_f64)
                    .map(|v| v * 1000.0)
            })
            .or_else(|| pricing.get("inputTokensPer1k").and_then(Value::as_f64).map(|v| v * 1000.0))
            .unwrap_or(0.0);
        state.pricing_output = pricing
            .get("outputVndPer1m")
            .and_then(Value::as_f64)
            .or_else(|| {
                pricing
                    .get("outputVndPer1k")
                    .and_then(Value::as_f64)
                    .map(|v| v * 1000.0)
            })
            .or_else(|| pricing.get("outputTokensPer1k").and_then(Value::as_f64).map(|v| v * 1000.0))
            .unwrap_or(0.0);
        state.free_tokens = f64_field(pricing, "freeTokensOnSignup");
    }
    if let Some(packages) = data.get("packages").and_then(Value::as_array) {
        state.packages = packages.clone();
    }
    if let Some(providers) = data.get("providers").and_then(Value::as_array) {
        state.providers = providers.clone();
    }
    if let Some(configured) = data.get("aiConfigured").and_then(Value::as_bool) {
        state.ai_configured = configured;
    }
    state.loaded = true;
}

fn finish(state: &Arc<Mutex<AccountState>>, ctx: Option<&Context>) {
    if let Ok(mut s) = state.lock() {
        s.busy = false;
    }
    if let Some(c) = ctx {
        c.request_repaint();
    }
}

fn set_busy(state: &Arc<Mutex<AccountState>>, ctx: Option<&Context>) {
    if let Ok(mut s) = state.lock() {
        s.busy = true;
        s.error.clear();
        s.message.clear();
    }
    if let Some(c) = ctx {
        c.request_repaint();
    }
}

fn set_error(state: &Arc<Mutex<AccountState>>, error: String, ctx: Option<&Context>) {
    if let Ok(mut s) = state.lock() {
        s.busy = false;
        s.loaded = true;
        s.error = error;
    }
    if let Some(c) = ctx {
        c.request_repaint();
    }
}

fn set_message(state: &Arc<Mutex<AccountState>>, message: String, ctx: Option<&Context>) {
    if let Ok(mut s) = state.lock() {
        s.busy = false;
        s.message = message;
    }
    if let Some(c) = ctx {
        c.request_repaint();
    }
}

/// Fetch the current user + pricing/packages/providers.
pub fn refresh(
    state: Arc<Mutex<AccountState>>,
    base: String,
    token: String,
    ctx: Option<Context>,
) {
    std::thread::spawn(move || {
        set_busy(&state, ctx.as_ref());
        let url = format!("{}/api/auth/me", base.trim_end_matches('/'));
        match request_json("GET", &url, Some(&token), None) {
            Ok(data) => {
                // Bỏ qua kết quả cũ nếu người dùng đã đăng nhập/đăng ký tài khoản khác
                // trong lúc request này đang chạy.
                if !same_session_token(&token) {
                    return;
                }
                if let Ok(mut s) = state.lock() {
                    apply_me(&mut s, &data);
                    s.busy = false;
                    s.loaded = true;
                }
            }
            Err(e) => {
                if !same_session_token(&token) {
                    return;
                }
                if e.contains("Chưa đăng nhập") || e.contains("không tồn tại") {
                    let root = session().lock().ok().and_then(|s| s.root.clone());
                    if let Some(root) = root {
                        let _ = set_session(&root, None, "");
                    }
                }
                set_error(&state, e, ctx.as_ref());
            }
        }
        finish(&state, ctx.as_ref());
    });
}

fn finish_auth(
    state: &Arc<Mutex<AccountState>>,
    base: &str,
    root: &Path,
    fallback_email: &str,
    token: String,
    user: &Value,
    success_message: &str,
) {
    let mail = user
        .get("email")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_email.trim())
        .to_string();
    let save_err = set_session(root, Some(token.clone()), &mail).err();
    if let Ok(mut s) = state.lock() {
        apply_user(&mut s, user);
        s.loaded = true;
        s.error.clear();
        s.message.clear();
    }
    let me_url = format!("{}/api/auth/me", base.trim_end_matches('/'));
    if let Ok(me) = request_json("GET", &me_url, Some(&token), None) {
        if let Ok(mut s) = state.lock() {
            apply_me(&mut s, &me);
            s.loaded = true;
            s.error.clear();
        }
    }
    if let Ok(mut s) = state.lock() {
        s.message = match save_err {
            Some(e) => format!("{} (chưa lưu được phiên: {})", success_message, e),
            None => success_message.to_string(),
        };
    }
}

pub fn login_async(
    state: Arc<Mutex<AccountState>>,
    base: String,
    root: PathBuf,
    email: String,
    password: String,
    ctx: Option<Context>,
) {
    std::thread::spawn(move || {
        set_busy(&state, ctx.as_ref());
        let url = format!("{}/api/auth/login", base.trim_end_matches('/'));
        let body = json!({ "email": email.trim(), "password": password });
        match request_json("POST", &url, None, Some(&body)) {
            Ok(data) => {
                let token = data
                    .get("token")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if token.trim().is_empty() {
                    set_error(&state, "Máy chủ không trả token đăng nhập".into(), ctx.as_ref());
                    return;
                }
                let user = data.get("user").cloned().unwrap_or(Value::Null);
                finish_auth(
                    &state,
                    &base,
                    &root,
                    &email,
                    token,
                    &user,
                    "Đăng nhập QCut AI thành công",
                );
            }
            Err(e) => set_error(&state, e, ctx.as_ref()),
        }
        finish(&state, ctx.as_ref());
    });
}

pub fn register_async(
    state: Arc<Mutex<AccountState>>,
    base: String,
    root: PathBuf,
    email: String,
    password: String,
    name: String,
    ctx: Option<Context>,
) {
    std::thread::spawn(move || {
        set_busy(&state, ctx.as_ref());
        let url = format!("{}/api/auth/register", base.trim_end_matches('/'));
        let body = json!({ "email": email.trim(), "password": password, "name": name.trim() });
        match request_json("POST", &url, None, Some(&body)) {
            Ok(mut data) => {
                let mut token = data
                    .get("token")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if token.trim().is_empty() {
                    // Một số bản máy chủ chỉ trả thông tin tài khoản sau khi đăng ký.
                    // Tự đăng nhập ngay bằng tài khoản vừa tạo để luôn có phiên.
                    let login_url = format!("{}/api/auth/login", base.trim_end_matches('/'));
                    let login_body = json!({ "email": email.trim(), "password": password });
                    match request_json("POST", &login_url, None, Some(&login_body)) {
                        Ok(login_data) => {
                            token = login_data
                                .get("token")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            if token.trim().is_empty() {
                                set_error(
                                    &state,
                                    "Đã tạo tài khoản nhưng máy chủ không trả token đăng nhập"
                                        .into(),
                                    ctx.as_ref(),
                                );
                                return;
                            }
                            data = login_data;
                        }
                        Err(e) => {
                            set_error(
                                &state,
                                format!("Đã tạo tài khoản nhưng chưa tự đăng nhập được: {}", e),
                                ctx.as_ref(),
                            );
                            return;
                        }
                    }
                }
                let user = data.get("user").cloned().unwrap_or(Value::Null);
                finish_auth(
                    &state,
                    &base,
                    &root,
                    &email,
                    token,
                    &user,
                    "Đăng ký thành công, đã tự đăng nhập và nhận token miễn phí",
                );
            }
            Err(e) => set_error(&state, e, ctx.as_ref()),
        }
        finish(&state, ctx.as_ref());
    });
}

pub fn logout_async(
    state: Arc<Mutex<AccountState>>,
    base: String,
    root: PathBuf,
    token: String,
    ctx: Option<Context>,
) {
    std::thread::spawn(move || {
        set_busy(&state, ctx.as_ref());
        let url = format!("{}/api/auth/logout", base.trim_end_matches('/'));
        let _ = request_json("POST", &url, Some(&token), None);
        let _ = set_session(&root, None, "");
        if let Ok(mut s) = state.lock() {
            let packages = s.packages.clone();
            let providers = s.providers.clone();
            let pricing_input = s.pricing_input;
            let pricing_output = s.pricing_output;
            let free_tokens = s.free_tokens;
            *s = AccountState {
                loaded: true,
                packages,
                providers,
                pricing_input,
                pricing_output,
                free_tokens,
                message: "Đã đăng xuất".into(),
                ..Default::default()
            };
        }
        finish(&state, ctx.as_ref());
    });
}

/// Load token packages + enabled payment providers (works without login).
pub fn load_packages(state: Arc<Mutex<AccountState>>, base: String, ctx: Option<Context>) {
    std::thread::spawn(move || {
        let url = format!("{}/api/payments/packages", base.trim_end_matches('/'));
        if let Ok(data) = request_json("GET", &url, None, None) {
            if let Ok(mut s) = state.lock() {
                if let Some(packages) = data.get("packages").and_then(Value::as_array) {
                    s.packages = packages.clone();
                }
                if let Some(providers) = data.get("providers").and_then(Value::as_array) {
                    s.providers = providers.clone();
                }
                if let Some(pricing) = data.get("pricing") {
                    s.pricing_input = pricing
                        .get("inputVndPer1m")
                        .and_then(Value::as_f64)
                        .or_else(|| {
                            pricing
                                .get("inputVndPer1k")
                                .and_then(Value::as_f64)
                                .map(|v| v * 1000.0)
                        })
                        .or_else(|| {
                            pricing
                                .get("inputTokensPer1k")
                                .and_then(Value::as_f64)
                                .map(|v| v * 1000.0)
                        })
                        .unwrap_or(0.0);
                    s.pricing_output = pricing
                        .get("outputVndPer1m")
                        .and_then(Value::as_f64)
                        .or_else(|| {
                            pricing
                                .get("outputVndPer1k")
                                .and_then(Value::as_f64)
                                .map(|v| v * 1000.0)
                        })
                        .or_else(|| {
                            pricing
                                .get("outputTokensPer1k")
                                .and_then(Value::as_f64)
                                .map(|v| v * 1000.0)
                        })
                        .unwrap_or(0.0);
                    s.free_tokens = f64_field(pricing, "freeTokensOnSignup");
                }
                s.loaded = true;
            }
        }
        if let Some(c) = ctx {
            c.request_repaint();
        }
    });
}

pub fn create_payment_async(
    state: Arc<Mutex<AccountState>>,
    base: String,
    token: String,
    package_id: String,
    provider: String,
    ctx: Option<Context>,
) {
    std::thread::spawn(move || {
        set_busy(&state, ctx.as_ref());
        let url = format!("{}/api/payments/create", base.trim_end_matches('/'));
        let body = json!({ "packageId": package_id, "provider": provider });
        match request_json("POST", &url, Some(&token), Some(&body)) {
            Ok(data) => {
                let tx_id = data
                    .get("transaction")
                    .and_then(|t| t.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if let Ok(mut s) = state.lock() {
                    s.payment = Some(data);
                    s.payment_id = tx_id;
                    s.busy = false;
                    s.message = "Đã tạo giao dịch. Hoàn tất thanh toán rồi bấm Kiểm tra.".into();
                }
            }
            Err(e) => set_error(&state, e, ctx.as_ref()),
        }
        finish(&state, ctx.as_ref());
    });
}

pub fn check_payment_async(
    state: Arc<Mutex<AccountState>>,
    base: String,
    token: String,
    tx_id: String,
    ctx: Option<Context>,
) {
    std::thread::spawn(move || {
        set_busy(&state, ctx.as_ref());
        let url = format!(
            "{}/api/payments/status/{}",
            base.trim_end_matches('/'),
            tx_id
        );
        match request_json("GET", &url, Some(&token), None) {
            Ok(data) => {
                let status = data
                    .get("transaction")
                    .and_then(|t| t.get("status"))
                    .and_then(Value::as_str)
                    .unwrap_or("pending")
                    .to_string();
                if let Ok(mut s) = state.lock() {
                    if let Some(user) = data.get("user") {
                        apply_user(&mut s, user);
                    }
                    s.busy = false;
                    s.message = match status.as_str() {
                        "paid" => "Thanh toán thành công! Token đã được cộng.".into(),
                        "failed" => "Giao dịch thất bại hoặc bị hủy.".into(),
                        _ => "Giao dịch vẫn đang chờ thanh toán.".into(),
                    };
                }
            }
            Err(e) => set_error(&state, e, ctx.as_ref()),
        }
        finish(&state, ctx.as_ref());
    });
}

pub fn set_message_from_ui(state: &Arc<Mutex<AccountState>>, message: &str) {
    if let Ok(mut s) = state.lock() {
        s.error.clear();
        s.message = message.to_string();
    }
}
