# KursorAI

Agen desktop ringan mirip DeskDive/Skydive untuk **Windows dan
Linux/ArusinOS**: floating bar always-on-top (Tauri v2 + Rust).
Tulis perintah, Gemini melihat screenshot layar, lalu menggerakkan
kursor, mengklik, mengetik, dan membuka situs di Arus Browser
untukmu — satu aksi per langkah, maksimal 20 langkah.

Palet UI hanya 4 warna: `#0F172A` (latar), `#1E293B` (panel/input),
`#38BDF8` (aksen), `#FFFFFF` (teks/ikon).

## Ekosistem Arus

KursorAI adalah bagian dari ekosistem Arus:

- **ArusinOS** — distro Linux-nya (basis Ubuntu + XFCE).
- **Arus Browser** — browser-nya; KursorAI membuka situs lewat
  Arus (lihat [Jembatan ke Arus Browser](#jembatan-ke-arus-browser)).
- **KursorAI** — agen desktop ini: tangan + mata Gemini di layar.

Situs ekosistem: https://epep32.github.io/ArusinOS/

## Cara pakai

1. Download dari halaman Releases sesuai OS:
   - Windows: `KursorAI-Setup.exe` (installer, tanpa hak admin) atau
     `KursorAI.exe` (portable).
   - Linux/ArusinOS: `KursorAI-linux-amd64.deb` (pasang dengan
     `sudo apt install ./KursorAI-linux-amd64.deb`) atau
     `KursorAI-linux-x86_64.AppImage` (beri izin jalan:
     `chmod +x KursorAI-linux-x86_64.AppImage`, lalu jalankan).
2. Isi **API Key Gemini** (dari Google AI Studio). Key disimpan lokal
   di `localStorage` aplikasi, tidak dikirim ke mana-mana selain
   header `x-goog-api-key` ke Google.
3. **Model ID** default `gemini-3.5-flash-lite`, bisa diganti model
   Gemini lain yang mendukung gambar + JSON terstruktur.
4. Tulis perintah, misalnya: `buka youtube.com di Arus` atau
   `buka Notepad lalu ketik halo dunia`.
5. Klik **Jalankan** (atau Ctrl+Enter). Status tiap langkah tampil di
   bar bawah.
6. Berhenti kapan saja: tombol **Stop** atau tombol **Esc** (saat
   jendela KursorAI fokus).

### Abaikan keyboard/mouse pengguna

Toggle ini **mati secara bawaan** dan **hanya bekerja di Windows**.
Kalau diaktifkan di Windows, selama agen jalan input keyboard/mouse
**fisik** diblokir lewat `BlockInput` — berguna kalau keyboard
sering kepencet sendiri. Input sintetis agen (klik/ketik dari
enigo) tetap jalan.

Di **Linux/ArusinOS toggle ini tidak memblokir apa pun** (tidak ada
padanan `BlockInput` yang aman tanpa hak root). Agen memberi tahu
lewat log status dan lanjut jalan tanpa blokir, jadi jangan
mengandalkan toggle ini di Linux.

- Blokir dilepas sementara saat menunggu konfirmasi
  **Confirm before click**, supaya kamu bisa klik Setujui/Tolak,
  lalu dipasang lagi setelah disetujui.
- Blokir selalu dilepas saat agen selesai, dihentikan, error, atau
  mencapai batas 20 langkah.
- **Peringatan:** selama blokir aktif, tombol Stop/Esc fisik tidak
  bisa dipakai. Jalan keluar darurat: **Ctrl+Alt+Del** (sistem
  melepas blokir), atau tunggu loop berhenti sendiri (maks. 20
  langkah). Kalau blokir gagal dipasang, agen lanjut tanpa blokir
  dan memberi peringatan di status.

### Confirm before click

Toggle ini **aktif secara bawaan**: setiap klik / double-click /
klik kanan, dan setiap aksi `open_arus` (membuka situs di Arus),
yang direncanakan Gemini menunggu persetujuanmu di UI
(Setujui klik / Setujui buka / Tolak). Menolak menghentikan loop.
Matikan toggle hanya kalau kamu benar-benar percaya perintahnya dan
siap mengawasi.

## Cara kerja

- Screenshot monitor utama diambil dengan crate `xcap`, diperkecil
  maks. lebar 1280px, dikompres JPEG, dikirim base64 sebagai
  `inlineData` ke
  `https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent`
  (crate `reqwest`, header `x-goog-api-key`).
- Balasan dipaksa JSON terstruktur lewat
  `generationConfig.responseMimeType: "application/json"` +
  `responseSchema`: `action` (`click`, `double_click`, `right_click`,
  `type`, `press_enter`, `press_key`, `open_arus`, `done`),
  koordinat desimal `x`/`y` (0.0–1.0), `text`,
  `key` (`windows`/`escape`/`tab`), `url` (khusus `open_arus`), dan
  `reason` singkat. Riwayat 8 aksi terakhir ikut dikirim supaya
  Gemini tidak mengulang langkah yang sama.
- Prompt disesuaikan per-OS. Membuka aplikasi diutamakan lewat
  pencarian/start menu, bukan mengklik ikon desktop/taskbar yang
  gampang salah baca: di Windows tombol Windows → ketik nama
  aplikasi → Enter; di Linux/ArusinOS tombol Super
  (`press_key` `windows`) membuka start menu → ketik nama → Enter.
  Membuka situs selalu diutamakan lewat `open_arus`. Prompt juga
  menyuruh Gemini memeriksa dulu apakah perintah sudah selesai di
  screenshot sebelum bertindak, dan loop berhenti sendiri kalau aksi
  yang sama persis diulang 3 kali berturut-turut (rem anti-loop,
  hemat token).
- Aksi mouse/keyboard dieksekusi crate `enigo` (gerak kursor, klik
  kiri/kanan, ketik teks, Enter, tombol Windows/Super/Escape/Tab).
  Ada jeda 0,9 detik antar aksi. Aksi `open_arus` tidak lewat enigo,
  langsung spawn proses Arus (lihat di bawah).
- Kalau Gemini sibuk sesaat (HTTP 429/500/503, mis. "model
  experiencing high demand"), permintaan dicoba lagi otomatis
  maks. 4 percobaan dengan jeda 2/5/10 detik. Tombol Stop tetap
  bisa menghentikan selama jeda tunggu.

## Jembatan ke Arus Browser

Untuk membuka situs, Gemini memakai aksi khusus:

```json
{"action": "open_arus", "url": "https://www.youtube.com", "reason": "membuka YouTube di Arus"}
```

KursorAI menjalankan binary Arus Browser dengan URL sebagai
argumen — tanpa klik ikon browser, tanpa ketik alamat manual.
Binary dicari berurutan:

1. Env `ARUS_BIN` (path lengkap ke binary Arus, kalau diset).
2. `PATH`: Linux `arus`, `Arus`, `arus-browser`;
   Windows `Arus.exe`, `arus.exe`.
3. Windows saja: lokasi install umum
   `%LOCALAPPDATA%\Arus\Arus.exe` dan `%ProgramFiles%\Arus\Arus.exe`.

Kalau Arus tidak ketemu di mana pun, URL dibuka di **browser
default** (`xdg-open` di Linux, `cmd start` di Windows) dan log
status menyebut jujur jalur mana yang dipakai. URL hanya diterima
kalau `http://`/`https://` (skema lain ditolak). Aksi ini juga
menunggu persetujuan kalau toggle "Confirm before click" aktif,
dan ikut rem anti-loop seperti aksi lain.

Kalau Arus terpasang di lokasi tidak standar, arahkan sendiri,
mis. di Linux: `ARUS_BIN=/opt/arus/arus ./KursorAI...AppImage`.

## Linux / ArusinOS

- Paket: `.deb` (Ubuntu/Debian/ArusinOS) dan `.AppImage`
  (portable). Dependensi `.deb`: `libwebkit2gtk-4.1-0`,
  `libgtk-3-0t64`, `libpipewire-0.3-0t64`, `libxcb-randr0`,
  `libxkbcommon0`, `libgbm1` (apt memasangnya otomatis).
- Screenshot: crate `xcap` di Linux memakai X11 (xcb) atau portal
  screenshot + PipeWire. Klik/ketik: crate `enigo` jalur X11
  (`x11rb`). ArusinOS memakai XFCE (sesi X11), jadi jalur utamanya
  memang itu. Di sesi **Wayland murni**, compositor bisa membatasi
  screenshot/injeksi input — klik/ketik mungkin tidak jalan di
  sana; pakai sesi X11.
- Toggle "Abaikan keyboard/mouse pengguna" **tidak memblokir**
  input fisik di Linux (`BlockInput` itu Windows-only), lihat
  bagian toggle di atas.
- Status jujur: port Linux ini baru. Kode ter-compile untuk Linux,
  tapi klik/screenshot di ArusinOS nyata masih perlu diuji di
  hardware beneran sebelum dianggap beres.

## Peringatan keamanan otomasi

- **Agen ini benar-benar mengendalikan mouse dan keyboard-mu.**
  Model bisa salah klik. Awasi selalu, terutama perintah yang
  menyentuh file, akun, pembayaran, atau pengaturan sistem.
- Screenshot layar dikirim ke Google Gemini. Jangan jalankan saat
  layar menampilkan password, data pribadi, atau dokumen rahasia.
- API key tersimpan di `localStorage` WebView (tidak terenkripsi).
  Jangan pakai key yang sama dengan produksi; buat key khusus dan
  batasi kuotanya di Google AI Studio.
- Prompt sistem melarang klik berbahaya, tapi itu bukan jaminan.
  "Confirm before click" adalah pengaman utamanya.

## Batasan yang diketahui

- **Monitor utama saja.** Multi-monitor: klik hanya di monitor
  utama; jendela di monitor lain tidak terlihat Gemini.
- **Skala DPI:** koordinat dihitung dari piksel screenshot. Pada
  scaling Windows 125%/150% umumnya tetap pas karena screenshot dan
  klik sama-sama di ruang piksel fisik, tapi aplikasi lama yang
  tidak DPI-aware bisa meleset beberapa piksel.
- Esc hanya bekerja saat jendela KursorAI fokus (bukan global
  hotkey). Kalau fokus sedang di aplikasi lain, klik bar KursorAI
  dulu lalu tekan Esc, atau pakai tombol Stop. Loop juga berhenti
  sendiri setelah 20 langkah.
- Jendela KursorAI ikut ter-screenshot (dia always-on-top), jadi
  Gemini melihat bar-nya sendiri di layar. Geser bar ke pojok yang
  tidak menutupi target.
- Aplikasi yang berjalan sebagai Administrator tidak bisa diklik
  KursorAI biasa (isolasi hak Windows/UIPI).
- **Linux:** sesi Wayland murni bisa membatasi screenshot dan
  injeksi klik/ketik; jalur yang didukung adalah sesi X11
  (ArusinOS/XFCE). Toggle abaikan-input tidak memblokir apa pun di
  Linux. Port Linux belum teruji di hardware ArusinOS nyata.


GIF lucu di UI (kucing pakai mouse + keyboard) di-embed sebagai base64 di `src/funny-gif.js` biar jalan offline. Sumber: https://www.pinterest.com.au/nome20/80s-party/

## Lisensi

MIT © 2026 epep32 (Alvino). Lihat [LICENSE](LICENSE).

## Cara build sendiri dan push ke GitHub (build otomatis)

### Prasyarat

- Rust stable (dari [rustup.rs](https://rustup.rs))
- Node.js 20
- Windows: WebView2 Runtime (biasanya sudah ada di Windows 10/11)
- Linux (Ubuntu 24.04/ArusinOS): paket dev Tauri + xcap/enigo:

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev \
  libayatana-appindicator3-dev librsvg2-dev libssl-dev \
  build-essential libpipewire-0.3-dev libspa-0.2-dev \
  libxkbcommon-dev libxcb-randr0-dev libgbm-dev clang libclang-dev \
  pkg-config patchelf file
```

### Build lokal

Windows (PowerShell):

```powershell
npm install
python scripts/make_icon.py
npm run tauri dev     # jalan untuk pengembangan
npm run tauri build -- --bundles nsis   # installer NSIS
```

Linux:

```bash
npm install
python3 scripts/make_icon.py
npm run tauri dev                              # pengembangan
npm run tauri build -- --bundles deb,appimage  # .deb + .AppImage
```

Hasil bundle ada di `src-tauri/target/release/bundle/`.

### Push ke GitHub

Buat dulu repo kosong di GitHub (tanpa README), lalu:

```powershell
git init
git add .
git commit -m "kursorai v0.1.0"
git branch -M main
git remote add origin https://github.com/<username>/kursorai.git
git push -u origin main
```

### Build otomatis (GitHub Actions)

Repo ini menyertakan `.github/workflows/build.yml`: setiap push ke
`main` (atau run manual dari tab **Actions**) GitHub akan
mengompilasi aplikasi di `windows-latest` **dan** `ubuntu-24.04`,
membuat ikon default, lalu satu job release menerbitkan Release
berisi `KursorAI-Setup.exe` (installer Windows), `KursorAI.exe`
(portable), `KursorAI-linux-amd64.deb`, dan
`KursorAI-linux-x86_64.AppImage`, otomatis jadi release "latest".

Hasil build di-download dari halaman **Releases** repo GitHub-nya.
