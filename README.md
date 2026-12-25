# KursorAI

Agen desktop Windows ringan mirip DeskDive/Skydive: floating bar
always-on-top (Tauri v2 + Rust). Tulis perintah, Gemini melihat
screenshot layar, lalu menggerakkan kursor, mengklik, dan mengetik
untukmu — satu aksi per langkah, maksimal 20 langkah.

Palet UI hanya 4 warna: `#0F172A` (latar), `#1E293B` (panel/input),
`#38BDF8` (aksen), `#FFFFFF` (teks/ikon).

## Cara pakai

1. Download `KursorAI-Setup.exe` (installer, tanpa hak admin) atau
   `KursorAI.exe` (portable) dari halaman Releases.
2. Isi **API Key Gemini** (dari Google AI Studio). Key disimpan lokal
   di `localStorage` aplikasi, tidak dikirim ke mana-mana selain
   header `x-goog-api-key` ke Google.
3. **Model ID** default `gemini-3.5-flash-lite`, bisa diganti model
   Gemini lain yang mendukung gambar + JSON terstruktur.
4. Tulis perintah, misalnya: `buka Notepad lalu ketik halo dunia`.
5. Klik **Jalankan** (atau Ctrl+Enter). Status tiap langkah tampil di
   bar bawah.
6. Berhenti kapan saja: tombol **Stop** atau tombol **Esc** (saat
   jendela KursorAI fokus).

### Abaikan keyboard/mouse pengguna

Toggle ini **mati secara bawaan**. Kalau diaktifkan, selama agen
jalan input keyboard/mouse **fisik** diblokir lewat `BlockInput`
(Windows) — berguna kalau keyboard sering kepencet sendiri. Input
sintetis agen (klik/ketik dari enigo) tetap jalan.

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
klik kanan yang direncanakan Gemini menunggu persetujuanmu di UI
(Setujui klik / Tolak). Menolak menghentikan loop. Matikan toggle
hanya kalau kamu benar-benar percaya perintahnya dan siap mengawasi.

## Cara kerja

- Screenshot monitor utama diambil dengan crate `xcap`, diperkecil
  maks. lebar 1280px, dikompres JPEG, dikirim base64 sebagai
  `inlineData` ke
  `https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent`
  (crate `reqwest`, header `x-goog-api-key`).
- Balasan dipaksa JSON terstruktur lewat
  `generationConfig.responseMimeType: "application/json"` +
  `responseSchema`: `action` (`click`, `double_click`, `right_click`,
  `type`, `press_enter`, `press_key`, `done`), koordinat desimal
  `x`/`y` (0.0–1.0), `text`, `key` (`windows`/`escape`/`tab`), dan
  `reason` singkat. Riwayat 8 aksi terakhir ikut dikirim supaya
  Gemini tidak mengulang langkah yang sama.
- Membuka aplikasi diutamakan lewat pencarian Windows (tombol
  Windows → ketik nama aplikasi → Enter), bukan mengklik ikon
  desktop/taskbar yang gampang salah baca. Prompt juga menyuruh
  Gemini memeriksa dulu apakah perintah sudah selesai di screenshot
  sebelum bertindak, dan loop berhenti sendiri kalau aksi yang sama
  persis diulang 3 kali berturut-turut (rem anti-loop, hemat token).
- Aksi dieksekusi crate `enigo` (gerak kursor, klik kiri/kanan,
  ketik teks, Enter, tombol Windows/Escape/Tab). Ada jeda 0,9 detik
  antar aksi.
- Kalau Gemini sibuk sesaat (HTTP 429/500/503, mis. "model
  experiencing high demand"), permintaan dicoba lagi otomatis
  maks. 4 percobaan dengan jeda 2/5/10 detik. Tombol Stop tetap
  bisa menghentikan selama jeda tunggu.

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


GIF lucu di UI (kucing pakai mouse + keyboard) di-embed sebagai base64 di `src/funny-gif.js` biar jalan offline. Sumber: https://www.pinterest.com.au/nome20/80s-party/

## Lisensi

MIT © 2026 epep32 (Alvino). Lihat [LICENSE](LICENSE).

## Cara build sendiri dan push ke GitHub (build otomatis)

### Prasyarat

- Rust stable (dari [rustup.rs](https://rustup.rs))
- Node.js 20
- WebView2 Runtime (biasanya sudah ada di Windows 10/11)

### Build lokal

```powershell
npm install
python scripts/make_icon.py
npm run tauri dev     # jalan untuk pengembangan
npm run tauri build   # installer NSIS di src-tauri/target/release/bundle
```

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
mengompilasi aplikasi di `windows-latest`, membuat ikon default,
lalu menerbitkan Release berisi `KursorAI-Setup.exe` (installer)
dan `KursorAI.exe` (portable), otomatis jadi release "latest".

Hasil build di-download dari halaman **Releases** repo GitHub-nya.
