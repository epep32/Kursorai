//! KursorAI — agen desktop ringan untuk Windows dan Linux/ArusinOS
//! (Tauri v2 + Rust). Bagian dari ekosistem Arus:
//! ArusinOS · Arus Browser · KursorAI.
//!
//! Alur loop (maks 20 langkah):
//! 1. Screenshot monitor utama (xcap) -> JPEG base64.
//! 2. Kirim ke Gemini `generateContent` (reqwest, header `x-goog-api-key`)
//!    dengan `responseMimeType: application/json` + `responseSchema`,
//!    sehingga balasan selalu JSON terstruktur satu aksi. Prompt
//!    disesuaikan per-OS (`cfg!(windows)`): di Windows membuka aplikasi
//!    lewat pencarian Windows, di Linux lewat start menu/taskbar
//!    ArusinOS (tombol Super = `press_key` "windows").
//! 3. Eksekusi aksi (enigo): click / double_click / right_click /
//!    type / press_enter / press_key (windows/escape/tab) /
//!    open_arus / done. Membuka aplikasi diutamakan lewat pencarian /
//!    start menu, bukan klik ikon. Membuka situs diutamakan lewat
//!    `open_arus`: spawn binary Arus Browser dengan URL sebagai
//!    argumen (cari di env `ARUS_BIN`, lalu PATH, lalu lokasi install
//!    umum di Windows); kalau Arus tidak ketemu, fallback membuka URL
//!    di browser default (xdg-open / cmd start) dan log menyebut
//!    jujur jalur mana yang dipakai. URL hanya http/https.
//! 4. Ulangi sampai Gemini bilang `done`, langkah habis, aksi identik
//!    diulang 3 kali berturut-turut (rem anti-loop), atau user
//!    menekan Stop / Esc.
//!
//! Keamanan:
//! - `stop` (AtomicBool) dicek sebelum & sesudah request dan sebelum aksi.
//! - Toggle "Confirm before click": klik dan `open_arus` menunggu
//!   persetujuan user di UI; ditolak = loop berhenti.
//! - Toggle "Abaikan keyboard/mouse pengguna" (Windows saja): selama
//!   loop jalan, input fisik diblokir via `BlockInput` (user32) supaya
//!   keyboard yang kepencet sendiri tidak mengganggu; input sintetis
//!   enigo tetap jalan. Blokir dilepas sementara saat menunggu
//!   konfirmasi, dan selalu dilepas di semua jalan keluar (RAII guard
//!   `Drop`). Selama blokir aktif Stop/Esc fisik tidak bisa dipakai;
//!   jalan keluar darurat Ctrl+Alt+Del (sistem melepas blokir) dan
//!   batas 20 langkah. Di Linux toggle ini TIDAK memblokir apa pun
//!   (tidak ada padanan BlockInput yang aman tanpa hak root); agen
//!   memberi tahu lewat log dan lanjut tanpa blokir.
//! - API key tidak pernah ditulis ke log / pesan error.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use enigo::{Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::oneshot;

const MAX_STEPS: u32 = 20;
const STEP_DELAY: Duration = Duration::from_millis(900);
const MAX_SCREENSHOT_WIDTH: u32 = 1280;

// ---------------------------------------------------------------- state

#[derive(Default)]
struct AgentState {
    running: AtomicBool,
    stop: AtomicBool,
    /// Saluran jawaban konfirmasi klik yang sedang ditunggu (kalau ada).
    pending_confirm: Mutex<Option<oneshot::Sender<bool>>>,
}

impl AgentState {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
    fn resolve_confirm(&self, approved: bool) {
        if let Ok(mut slot) = self.pending_confirm.lock() {
            if let Some(tx) = slot.take() {
                let _ = tx.send(approved);
            }
        }
    }
}

// ---------------------------------------------------------------- event

fn emit_status(app: &AppHandle, state: &str, message: String) {
    let _ = app.emit(
        "kursorai-status",
        json!({ "state": state, "message": message }),
    );
}

// ------------------------------------------------- blokir input fisik

/// `BlockInput` dari user32: memblokir keyboard/mouse FISIK supaya tidak
/// sampai ke aplikasi. Input sintetis (SendInput, dipakai enigo) tetap
/// jalan, jadi agen tetap bisa klik/ketik. Ctrl+Alt+Del selalu bisa
/// menembus dan melepas blokir (dijamin sistem).
#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn BlockInput(block: i32) -> i32;
}

#[cfg(windows)]
fn block_input(block: bool) -> bool {
    // SAFETY: FFI sederhana, satu argumen BOOL, tanpa pointer.
    unsafe { BlockInput(if block { 1 } else { 0 }) != 0 }
}

#[cfg(not(windows))]
fn block_input(_block: bool) -> bool {
    false
}

/// Guard RAII untuk blokir input fisik. `Drop` melepas blokir di semua
/// jalan keluar loop: done, stop, error, maks langkah, dan unwind panik.
/// (Profil release memakai panic=abort; kalau proses mati, Windows
/// melepas blokirnya sendiri.)
struct InputBlock {
    enabled: bool,
    active: bool,
    /// Catatan "tidak memblokir di Linux" cukup sekali per loop,
    /// bukan tiap engage ulang setelah konfirmasi.
    noted_no_block: bool,
    app: AppHandle,
}

impl InputBlock {
    fn new(enabled: bool, app: AppHandle) -> Self {
        Self { enabled, active: false, noted_no_block: false, app }
    }

    /// Pasang blokir. Gagal = peringatan di log, loop lanjut tanpa blokir.
    /// Di Linux blokir fisik memang tidak tersedia (BlockInput itu
    /// Windows-only), jadi log-nya bilang apa adanya, bukan "gagal".
    fn engage(&mut self) {
        if !self.enabled || self.active {
            return;
        }
        if cfg!(not(windows)) {
            if !self.noted_no_block {
                self.noted_no_block = true;
                emit_status(
                    &self.app,
                    "running",
                    "catatan: toggle abaikan-input tidak memblokir keyboard/mouse fisik \
                     di Linux (BlockInput hanya ada di Windows), lanjut tanpa blokir."
                        .to_string(),
                );
            }
            return;
        }
        if block_input(true) {
            self.active = true;
            emit_status(
                &self.app,
                "running",
                "input keyboard/mouse fisik diblokir selama agen jalan. Darurat: Ctrl+Alt+Del."
                    .to_string(),
            );
        } else {
            emit_status(
                &self.app,
                "running",
                "peringatan: gagal memblokir input fisik, lanjut tanpa blokir."
                    .to_string(),
            );
        }
    }

    fn disengage(&mut self) {
        if self.active {
            block_input(false);
            self.active = false;
            emit_status(
                &self.app,
                "running",
                "blokir input fisik dilepas.".to_string(),
            );
        }
    }
}

impl Drop for InputBlock {
    fn drop(&mut self) {
        if self.active {
            block_input(false);
            self.active = false;
        }
    }
}

// ---------------------------------------------------------------- aksi

#[derive(Debug, Clone, Deserialize)]
struct AgentAction {
    action: String,
    #[serde(default)]
    x: Option<f64>,
    #[serde(default)]
    y: Option<f64>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    key: Option<String>,
    /// Khusus aksi `open_arus`: URL situs yang dibuka di Arus Browser.
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

impl AgentAction {
    fn is_click(&self) -> bool {
        matches!(self.action.as_str(), "click" | "double_click" | "right_click")
    }
    /// Aksi yang menunggu persetujuan user kalau toggle
    /// "Confirm before click" aktif: klik dan membuka situs di Arus.
    fn needs_confirm(&self) -> bool {
        self.is_click() || self.action == "open_arus"
    }
    fn describe(&self) -> String {
        match self.action.as_str() {
            "click" | "double_click" | "right_click" => format!(
                "{} di ({:.2}, {:.2})",
                self.action,
                self.x.unwrap_or(0.5),
                self.y.unwrap_or(0.5)
            ),
            "type" => format!("mengetik \"{}\"", self.text.clone().unwrap_or_default()),
            "press_enter" => "menekan Enter".to_string(),
            "press_key" => format!(
                "menekan tombol {}",
                self.key.clone().unwrap_or_default()
            ),
            "open_arus" => format!(
                "membuka {} di Arus Browser",
                self.url.clone().unwrap_or_default()
            ),
            "done" => "selesai".to_string(),
            other => other.to_string(),
        }
    }
    /// Tanda tangan aksi untuk rem anti-loop: aksi yang sama persis
    /// (klik di titik yang sama, teks yang sama, tombol yang sama)
    /// yang diulang berturut-turut biasanya tanda model tidak sadar
    /// tugasnya sudah selesai atau macet.
    fn signature(&self) -> String {
        format!(
            "{}|{:.2}|{:.2}|{}|{}|{}",
            self.action,
            self.x.unwrap_or(0.5),
            self.y.unwrap_or(0.5),
            self.text.clone().unwrap_or_default(),
            self.key.clone().unwrap_or_default(),
            self.url.clone().unwrap_or_default()
        )
    }
}

// ------------------------------------------------------- jembatan Arus

/// Validasi URL untuk `open_arus` / tautan ekosistem: hanya http/https,
/// tanpa spasi/karakter kontrol, host tidak kosong. Ini pagar supaya
/// balasan model tidak bisa menyuruh membuka skema lain (file:, dll)
/// atau menyelipkan argumen tambahan ke proses yang di-spawn.
fn validate_url(raw: &str) -> Result<String, String> {
    let url = raw.trim();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(|| format!("URL ditolak, hanya http/https yang boleh: {url}"))?;
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("URL ditolak, mengandung spasi/karakter kontrol: {url}"));
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return Err(format!("URL ditolak, host kosong: {url}"));
    }
    Ok(url.to_string())
}

fn is_executable_file(path: &std::path::Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        return path
            .metadata()
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false);
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Cari binary Arus Browser, urutan:
/// 1. env `ARUS_BIN` (path lengkap, kalau diset dan file-nya ada),
/// 2. PATH: Linux `arus`/`Arus`/`arus-browser`,
///    Windows `Arus.exe`/`arus.exe`,
/// 3. Windows: lokasi install umum `%LOCALAPPDATA%\Arus\Arus.exe`
///    dan `%ProgramFiles%\Arus\Arus.exe`.
fn find_arus_binary() -> Option<std::path::PathBuf> {
    if let Ok(custom) = std::env::var("ARUS_BIN") {
        let candidate = std::path::PathBuf::from(custom.trim());
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }

    let names: &[&str] = if cfg!(windows) {
        &["Arus.exe", "arus.exe"]
    } else {
        &["arus", "Arus", "arus-browser"]
    };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            for name in names {
                let candidate = dir.join(name);
                if is_executable_file(&candidate) {
                    return Some(candidate);
                }
            }
        }
    }

    if cfg!(windows) {
        for var in ["LOCALAPPDATA", "ProgramFiles"] {
            if let Ok(base) = std::env::var(var) {
                let candidate = std::path::PathBuf::from(base).join("Arus").join("Arus.exe");
                if is_executable_file(&candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Buka URL di browser default sistem. Dipakai sebagai fallback
/// `open_arus` dan untuk tautan ekosistem di footer UI.
fn open_in_default_browser(url: &str) -> Result<(), String> {
    let url = validate_url(url)?;
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", &url]);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(&url);
        c
    };
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("gagal membuka browser default untuk {url}: {e}"))?;
    Ok(())
}

/// Aksi `open_arus`: spawn Arus Browser dengan URL sebagai argumen.
/// Kalau Arus tidak ketemu, fallback ke browser default. Mengembalikan
/// catatan jujur jalur mana yang dipakai, untuk ditampilkan di log.
fn open_arus(raw_url: &str) -> Result<String, String> {
    let url = validate_url(raw_url)?;
    if let Some(bin) = find_arus_binary() {
        std::process::Command::new(&bin)
            .arg(&url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("gagal menjalankan Arus ({}): {e}", bin.display()))?;
        return Ok(format!("dibuka di Arus Browser ({})", bin.display()));
    }
    open_in_default_browser(&url)?;
    Ok(
        "Arus Browser tidak ketemu (cek env ARUS_BIN / PATH), \
         URL dibuka di browser default"
            .to_string(),
    )
}

/// Screenshot monitor utama -> (jpeg_base64, lebar_px, tinggi_px, asal_x, asal_y).
/// Koordinat klik dihitung dari ukuran gambar asli, bukan gambar yang
/// diperkecil untuk dikirim ke Gemini.
fn capture_screen() -> Result<(String, u32, u32, i32, i32), String> {
    let monitors = xcap::Monitor::all().map_err(|e| format!("gagal membaca daftar monitor: {e}"))?;
    let monitor = monitors
        .into_iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .ok_or_else(|| "monitor utama tidak ditemukan".to_string())?;

    let origin_x = monitor.x().unwrap_or(0);
    let origin_y = monitor.y().unwrap_or(0);
    let shot = monitor
        .capture_image()
        .map_err(|e| format!("gagal mengambil screenshot: {e}"))?;
    let (w, h) = (shot.width(), shot.height());

    // Perkecil secukupnya supaya payload ke Gemini ringan, rasio tetap.
    let mut img = image::DynamicImage::ImageRgba8(shot);
    if w > MAX_SCREENSHOT_WIDTH {
        let new_h = ((h as u64 * MAX_SCREENSHOT_WIDTH as u64) / w as u64).max(1) as u32;
        img = img.resize(
            MAX_SCREENSHOT_WIDTH,
            new_h,
            image::imageops::FilterType::Triangle,
        );
    }
    let rgb = img.to_rgb8();
    let mut jpeg: Vec<u8> = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 70);
    encoder
        .encode_image(&rgb)
        .map_err(|e| format!("gagal mengompres screenshot jadi JPEG: {e}"))?;

    Ok((STANDARD.encode(&jpeg), w, h, origin_x, origin_y))
}

/// Eksekusi satu aksi. Jalan di thread blocking. Mengembalikan
/// catatan tambahan untuk log kalau ada (mis. jalur `open_arus`).
fn perform_action(
    action: &AgentAction,
    screen: (u32, u32, i32, i32),
) -> Result<Option<String>, String> {
    // Aksi yang tidak butuh kursor/keyboard ditangani sebelum enigo
    // disiapkan, supaya tetap jalan walau kontrol input lagi bermasalah
    // (mis. sesi Wayland yang membatasi injeksi input).
    match action.action.as_str() {
        "open_arus" => {
            let url = action
                .url
                .as_deref()
                .ok_or_else(|| "aksi open_arus tanpa url dari Gemini".to_string())?;
            return open_arus(url).map(Some);
        }
        "done" => return Ok(None),
        _ => {}
    }

    let (w, h, origin_x, origin_y) = screen;
    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| format!("gagal menyiapkan kontrol kursor/keyboard: {e}"))?;

    let point = |a: &AgentAction| -> (i32, i32) {
        // Koordinat desimal 0.0..=1.0 dari Gemini, di-clamp defensif.
        let fx = a.x.unwrap_or(0.5).clamp(0.0, 1.0);
        let fy = a.y.unwrap_or(0.5).clamp(0.0, 1.0);
        (
            origin_x + (fx * (w.saturating_sub(1)) as f64).round() as i32,
            origin_y + (fy * (h.saturating_sub(1)) as f64).round() as i32,
        )
    };

    match action.action.as_str() {
        "click" | "double_click" | "right_click" => {
            let (px, py) = point(action);
            enigo
                .move_mouse(px, py, Coordinate::Abs)
                .map_err(|e| format!("gagal menggerakkan kursor: {e}"))?;
            std::thread::sleep(Duration::from_millis(180));
            let button = if action.action == "right_click" {
                Button::Right
            } else {
                Button::Left
            };
            enigo
                .button(button, Direction::Click)
                .map_err(|e| format!("gagal klik: {e}"))?;
            if action.action == "double_click" {
                std::thread::sleep(Duration::from_millis(120));
                enigo
                    .button(Button::Left, Direction::Click)
                    .map_err(|e| format!("gagal klik kedua: {e}"))?;
            }
        }
        "type" => {
            let text = action.text.clone().unwrap_or_default();
            if !text.is_empty() {
                enigo
                    .text(&text)
                    .map_err(|e| format!("gagal mengetik teks: {e}"))?;
            }
        }
        "press_enter" => {
            enigo
                .key(Key::Return, Direction::Click)
                .map_err(|e| format!("gagal menekan Enter: {e}"))?;
        }
        "press_key" => {
            // Daftar putih kecil saja: "windows" = tombol Windows di
            // Windows (membuka pencarian aplikasi) / tombol Super di
            // Linux (membuka start menu ArusinOS) — enigo Key::Meta
            // memetakan keduanya. Jalur paling akurat buat membuka
            // aplikasi, tidak bergantung membaca ikon kecil. Escape
            // dan Tab untuk navigasi dasar.
            let key = match action.key.as_deref() {
                Some("windows") => Key::Meta,
                Some("escape") => Key::Escape,
                Some("tab") => Key::Tab,
                other => {
                    return Err(format!(
                        "tombol tidak dikenal dari Gemini: {}",
                        other.unwrap_or("(kosong)")
                    ))
                }
            };
            enigo
                .key(key, Direction::Click)
                .map_err(|e| format!("gagal menekan tombol: {e}"))?;
        }
        other => return Err(format!("aksi tidak dikenal dari Gemini: {other}")),
    }
    Ok(None)
}

// ---------------------------------------------------------------- gemini

fn action_schema() -> Value {
    json!({
        "type": "OBJECT",
        "properties": {
            "action": {
                "type": "STRING",
                "enum": ["click", "double_click", "right_click", "type", "press_enter", "press_key", "open_arus", "done"]
            },
            "x": { "type": "NUMBER" },
            "y": { "type": "NUMBER" },
            "text": { "type": "STRING" },
            "key": {
                "type": "STRING",
                "enum": ["windows", "escape", "tab"]
            },
            "url": { "type": "STRING" },
            "reason": { "type": "STRING" }
        },
        "required": ["action", "reason"],
        "propertyOrdering": ["action", "x", "y", "text", "key", "url", "reason"]
    })
}

async fn ask_gemini(
    app: &AppHandle,
    state: &AgentState,
    client: &reqwest::Client,
    api_key: &str,
    model: &str,
    command: &str,
    history: &[String],
    jpeg_base64: &str,
    step: u32,
) -> Result<AgentAction, String> {
    let history_text = if history.is_empty() {
        "belum ada aksi sebelumnya.".to_string()
    } else {
        history.join("\n")
    };
    // Prompt disesuaikan per-OS: nama sistem + cara membuka aplikasi.
    // Di Linux, press_key "windows" = tombol Super yang membuka
    // start menu ArusinOS; membuka situs selalu lewat open_arus.
    let (os_name, open_app_hint) = if cfg!(windows) {
        (
            "Windows",
            "Untuk MEMBUKA aplikasi, utamakan jalur pencarian Windows daripada \
             mengklik ikon desktop/taskbar: press_key windows, lalu type nama \
             aplikasinya, lalu press_enter, lalu periksa screenshot berikutnya \
             dan jawab done kalau aplikasinya sudah terbuka.",
        )
    } else {
        (
            "Linux (ArusinOS atau distro Linux lain)",
            "Untuk MEMBUKA aplikasi, utamakan start menu ArusinOS daripada \
             mengklik ikon kecil di taskbar/desktop: press_key windows (itu \
             tombol Super, membuka start menu), lalu type nama aplikasinya, \
             lalu press_enter, lalu periksa screenshot berikutnya dan jawab \
             done kalau aplikasinya sudah terbuka. Mengklik ikon taskbar/start \
             menu hanya kalau ikonnya terlihat jelas.",
        )
    };
    let prompt = format!(
        "Kamu adalah agen yang mengendalikan komputer {os_name} lewat screenshot ini. \
         Kamu bagian dari ekosistem Arus (ArusinOS, Arus Browser, KursorAI).\n\
         Perintah pengguna: \"{command}\"\n\
         Ini langkah {step} dari maksimal {MAX_STEPS}.\n\
         Riwayat aksi sebelumnya:\n{history_text}\n\n\
         PERTAMA, periksa apakah perintah SUDAH selesai di screenshot ini. \
         Kalau aplikasi/jendela/teks/situs yang diminta sudah terlihat, langsung jawab done. \
         Jangan membuka aplikasi yang jendelanya sudah terbuka, dan jangan mengulang \
         aksi dari riwayat kalau hasilnya sudah terlihat di layar.\n\
         Kalau belum selesai, tentukan SATU aksi berikutnya yang paling tepat:\n\
         - open_arus: untuk MEMBUKA SITUS / halaman web, SELALU utamakan aksi ini \
         daripada mengklik ikon browser atau mengetik alamat manual. Isi url dengan \
         alamat lengkap http/https (mis. https://www.youtube.com). Situs akan dibuka \
         di Arus Browser. Setelah itu periksa screenshot berikutnya; jangan mengulang \
         open_arus dengan url yang sama kalau halamannya sudah terbuka.\n\
         - click / double_click / right_click: isi x dan y sebagai desimal 0.0 sampai 1.0 \
         (0,0 = pojok kiri atas layar, 1,1 = pojok kanan bawah), arahkan ke tengah elemen target.\n\
         - type: isi text dengan teks yang harus diketik di kolom yang sedang fokus.\n\
         - press_enter: tekan tombol Enter.\n\
         - press_key: isi key dengan windows, escape, atau tab. {open_app_hint}\n\
         - done: perintah sudah selesai, atau tidak bisa dilanjutkan dengan aman.\n\
         Isi reason singkat dalam bahasa Indonesia. Jangan mengklik hal berbahaya, \
         jangan menghapus file, dan jangan menyetujui pembayaran/izin apa pun."
    );

    let body = json!({
        "contents": [{
            "role": "user",
            "parts": [
                { "text": prompt },
                { "inlineData": { "mimeType": "image/jpeg", "data": jpeg_base64 } }
            ]
        }],
        "generationConfig": {
            "temperature": 0.2,
            "responseMimeType": "application/json",
            "responseSchema": action_schema()
        }
    });

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
    );

    // Gemini kadang sibuk sesaat (429 kuota/rate, 500/503 server penuh,
    // mis. "model experiencing high demand"). Coba lagi maks 4 percobaan
    // dengan jeda bertingkat; jeda bisa diinterupsi Stop.
    const MAX_ATTEMPTS: u32 = 4;
    const RETRY_DELAYS: [Duration; 3] = [
        Duration::from_secs(2),
        Duration::from_secs(5),
        Duration::from_secs(10),
    ];
    let mut attempt: u32 = 0;
    let text = loop {
        attempt += 1;
        if state.stopped() {
            return Err("__stopped__".to_string());
        }
        let response = client
            .post(&url)
            .header("x-goog-api-key", api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("gagal menghubungi Gemini (cek koneksi internet): {e}"))?;

        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| format!("gagal membaca balasan Gemini: {e}"))?;

        if status.is_success() {
            break text;
        }

        let code = status.as_u16();
        let retryable = matches!(code, 429 | 500 | 503);
        if retryable && attempt < MAX_ATTEMPTS {
            let delay = RETRY_DELAYS[(attempt - 1) as usize];
            emit_status(
                app,
                "running",
                format!(
                    "gemini sibuk ({code}), coba lagi {}/{MAX_ATTEMPTS} dalam {} detik…",
                    attempt + 1,
                    delay.as_secs()
                ),
            );
            // Jeda bertingkat, dicek Stop tiap 100 ms supaya responsif.
            let mut waited = Duration::ZERO;
            while waited < delay {
                if state.stopped() {
                    return Err("__stopped__".to_string());
                }
                let tick = Duration::from_millis(100).min(delay - waited);
                tokio::time::sleep(tick).await;
                waited += tick;
            }
            continue;
        }

        // Potongan body saja, tanpa API key (key hanya ada di header).
        let snippet: String = text.chars().take(300).collect();
        if retryable {
            return Err(format!(
                "Gemini masih sibuk (HTTP {code}) setelah {MAX_ATTEMPTS} percobaan. \
                 Tunggu sebentar lalu coba lagi, atau ganti model. Detail: {snippet}"
            ));
        }
        return Err(format!(
            "Gemini menolak permintaan (HTTP {code}). Periksa API key dan nama model \"{model}\". Detail: {snippet}"
        ));
    };

    let parsed: Value = serde_json::from_str(&text)
        .map_err(|e| format!("balasan Gemini bukan JSON yang valid: {e}"))?;
    let answer = parsed
        .pointer("/candidates/0/content/parts/0/text")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            "Gemini tidak memberi jawaban aksi (mungkin terblokir filter keamanan). \
             Coba perintah lain."
                .to_string()
        })?;

    // Parse defensif: buang pagar kode ```json kalau model tetap menambahkannya.
    let cleaned = answer
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let mut action: AgentAction = serde_json::from_str(cleaned)
        .map_err(|e| format!("format aksi dari Gemini tidak sesuai skema: {e}"))?;
    if let Some(x) = action.x {
        action.x = Some(x.clamp(0.0, 1.0));
    }
    if let Some(y) = action.y {
        action.y = Some(y.clamp(0.0, 1.0));
    }
    Ok(action)
}

// ---------------------------------------------------------------- command

#[tauri::command]
async fn start_agent(
    app: AppHandle,
    state: State<'_, AgentState>,
    api_key: String,
    model: String,
    command: String,
    confirm_before_click: bool,
    ignore_user_input: bool,
) -> Result<(), String> {
    if state.running.swap(true, Ordering::SeqCst) {
        return Err("agen sedang berjalan, tekan Stop dulu".to_string());
    }
    state.stop.store(false, Ordering::SeqCst);

    let result = run_loop(&app, &state, &api_key, &model, &command, confirm_before_click, ignore_user_input).await;

    state.running.store(false, Ordering::SeqCst);
    state.resolve_confirm(false);
    match &result {
        Ok(()) => {}
        Err(msg) if msg == "__stopped__" => {
            emit_status(&app, "stopped", "dihentikan oleh pengguna.".to_string());
            return Ok(());
        }
        Err(msg) => {
            emit_status(&app, "error", format!("berhenti karena error: {msg}"));
            return Err(msg.clone());
        }
    }
    Ok(())
}

async fn run_loop(
    app: &AppHandle,
    state: &AgentState,
    api_key: &str,
    model: &str,
    command: &str,
    confirm_before_click: bool,
    ignore_user_input: bool,
) -> Result<(), String> {
    // Guard blokir input fisik: Drop-nya melepas blokir di semua
    // jalan keluar fungsi ini (done/stop/error/maks langkah/panik).
    let mut input_block = InputBlock::new(ignore_user_input, app.clone());
    input_block.engage();

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| format!("gagal menyiapkan klien HTTP: {e}"))?;
    let mut history: Vec<String> = Vec::new();
    // Rem anti-loop: hitung aksi identik berturut-turut.
    let mut last_signature = String::new();
    let mut repeat_count: u32 = 0;

    for step in 1..=MAX_STEPS {
        if state.stopped() {
            return Err("__stopped__".to_string());
        }
        emit_status(
            app,
            "running",
            format!("langkah {step}/{MAX_STEPS}: melihat layar…"),
        );

        let (jpeg, w, h, ox, oy) = tauri::async_runtime::spawn_blocking(capture_screen)
            .await
            .map_err(|e| format!("thread screenshot gagal: {e}"))??;

        if state.stopped() {
            return Err("__stopped__".to_string());
        }
        let action = ask_gemini(app, state, &client, api_key, model, command, &history, &jpeg, step).await?;
        if state.stopped() {
            return Err("__stopped__".to_string());
        }

        let reason = action.reason.clone().unwrap_or_default();
        emit_status(
            app,
            "running",
            format!("langkah {step}/{MAX_STEPS}: {} — {reason}", action.describe()),
        );

        if action.action == "done" {
            input_block.disengage();
            emit_status(
                app,
                "done",
                format!("selesai di langkah {step}. {reason}"),
            );
            return Ok(());
        }

        // Rem anti-loop: aksi identik ketiga berturut-turut tidak
        // dijalankan. Model lite kadang mengklik ikon yang sama lagi
        // padahal aplikasinya sudah terbuka; berhenti di sini
        // menghemat token dan mencegah klik berulang tanpa henti.
        let signature = action.signature();
        if signature == last_signature {
            repeat_count += 1;
        } else {
            last_signature = signature;
            repeat_count = 1;
        }
        if repeat_count >= 3 {
            input_block.disengage();
            emit_status(
                app,
                "done",
                format!(
                    "berhenti di langkah {step}: aksi yang sama ({}) diulang 3 kali, \
                     kemungkinan tugas sudah selesai atau model macet. \
                     Periksa layar, lalu jalankan lagi kalau belum beres.",
                    action.describe()
                ),
            );
            return Ok(());
        }

        if confirm_before_click && action.needs_confirm() {
            // Lepas blokir supaya user bisa klik Setujui/Tolak.
            input_block.disengage();
            let (tx, rx) = oneshot::channel::<bool>();
            {
                let mut slot = state
                    .pending_confirm
                    .lock()
                    .map_err(|_| "state konfirmasi terkunci".to_string())?;
                *slot = Some(tx);
            }
            let _ = app.emit(
                "kursorai-confirm",
                json!({
                    "step": step,
                    "action": action.action,
                    "x": action.x,
                    "y": action.y,
                    "url": action.url,
                    "reason": reason,
                }),
            );
            emit_status(
                app,
                "running",
                format!("menunggu persetujuan aksi langkah {step}…"),
            );
            let approved = rx.await.unwrap_or(false);
            if !approved || state.stopped() {
                return Err("__stopped__".to_string());
            }
            input_block.engage();
        }

        if state.stopped() {
            return Err("__stopped__".to_string());
        }
        let action_for_thread = action.clone();
        let note = tauri::async_runtime::spawn_blocking(move || {
            perform_action(&action_for_thread, (w, h, ox, oy))
        })
        .await
        .map_err(|e| format!("thread aksi gagal: {e}"))??;
        // Catatan jujur dari eksekusi (mis. open_arus jatuh ke browser
        // default karena Arus tidak ketemu) tampil di log status.
        if let Some(note) = note {
            emit_status(
                app,
                "running",
                format!("langkah {step}/{MAX_STEPS}: {note}."),
            );
        }

        history.push(format!("langkah {step}: {}", action.describe()));
        if history.len() > 8 {
            history.remove(0);
        }

        // Jeda antar aksi supaya UI target sempat bereaksi;
        // tetap responsif terhadap Stop.
        let mut waited = Duration::ZERO;
        while waited < STEP_DELAY {
            if state.stopped() {
                return Err("__stopped__".to_string());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            waited += Duration::from_millis(50);
        }
    }

    input_block.disengage();
    emit_status(
        app,
        "done",
        format!("berhenti: batas {MAX_STEPS} langkah tercapai. Perintah mungkin belum tuntas."),
    );
    Ok(())
}

#[tauri::command]
fn stop_agent(state: State<'_, AgentState>) {
    state.stop.store(true, Ordering::SeqCst);
    // Bangunkan loop yang sedang menunggu konfirmasi klik.
    state.resolve_confirm(false);
}

#[tauri::command]
fn confirm_action(state: State<'_, AgentState>, approved: bool) {
    if !approved {
        state.stop.store(true, Ordering::SeqCst);
    }
    state.resolve_confirm(approved);
}

/// Buka tautan (footer ekosistem) di browser default. URL tetap
/// divalidasi http/https, sama seperti `open_arus`.
#[tauri::command]
fn open_link(url: String) -> Result<(), String> {
    open_in_default_browser(&url)
}

#[tauri::command]
fn minimize_window(app: AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.minimize();
    }
}

#[tauri::command]
fn close_window(app: AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.close();
    }
}

// ---------------------------------------------------------------- entry

pub fn run() {
    tauri::Builder::default()
        .manage(AgentState::default())
        .invoke_handler(tauri::generate_handler![
            start_agent,
            stop_agent,
            confirm_action,
            open_link,
            minimize_window,
            close_window
        ])
        .run(tauri::generate_context!())
        .expect("gagal menjalankan KursorAI");
}
