// KursorAI frontend — vanilla JS, tanpa framework.
// Command Rust: start_agent, stop_agent, confirm_action, open_link,
// minimize_window, close_window.
// Event Rust: "kursorai-status", "kursorai-confirm".

// GIF lucu di bawah log (base64 lokal, jalan offline).
// Dipasang paling awal, sebelum akses __TAURI__, biar tetap tampil
// walau dibuka di luar Tauri.
document.getElementById("funnyGif").src = window.KURSORAI_FUNNY_GIF || "";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const els = {
  apiKey: $("apiKey"),
  model: $("model"),
  command: $("command"),
  confirm: $("confirmBeforeClick"),
  ignore: $("ignoreUserInput"),
  run: $("btnRun"),
  stop: $("btnStop"),
  status: $("status"),
  confirmBox: $("confirmBox"),
  confirmText: $("confirmText"),
  approve: $("btnApprove"),
  reject: $("btnReject"),
  min: $("btnMin"),
  close: $("btnClose"),
  ecosystemLink: $("ecosystemLink"),
};

const LS = { key: "kursorai.apiKey", model: "kursorai.model", confirm: "kursorai.confirm", ignore: "kursorai.ignoreUserInput" };

let running = false;

// --- muat + simpan pengaturan di localStorage ---
els.apiKey.value = localStorage.getItem(LS.key) || "";
els.model.value = localStorage.getItem(LS.model) || "gemini-3.5-flash-lite";
els.confirm.checked = localStorage.getItem(LS.confirm) !== "0";
els.apiKey.addEventListener("input", () => localStorage.setItem(LS.key, els.apiKey.value.trim()));
els.model.addEventListener("input", () => localStorage.setItem(LS.model, els.model.value.trim()));
els.confirm.addEventListener("change", () =>
  localStorage.setItem(LS.confirm, els.confirm.checked ? "1" : "0")
);
// Default mati: hanya aktif kalau user pernah menyalakannya.
els.ignore.checked = localStorage.getItem(LS.ignore) === "1";
els.ignore.addEventListener("change", () =>
  localStorage.setItem(LS.ignore, els.ignore.checked ? "1" : "0")
);

function setStatus(text) {
  els.status.textContent = text;
}
function setRunning(on) {
  running = on;
  els.run.disabled = on;
  els.stop.disabled = !on;
  if (!on) els.confirmBox.classList.add("hidden");
}

// --- status + konfirmasi dari Rust ---
listen("kursorai-status", (e) => {
  const p = e.payload || {};
  if (p.message) setStatus(p.message);
  if (p.state === "running") setRunning(true);
  if (p.state === "done" || p.state === "stopped" || p.state === "error") setRunning(false);
});

listen("kursorai-confirm", (e) => {
  const p = e.payload || {};
  if (p.action === "open_arus") {
    els.confirmText.textContent =
      `Langkah ${p.step}: Gemini mau membuka ${p.url || ""} di Arus Browser. ${p.reason || ""} Setujui?`;
    els.approve.textContent = "Setujui buka";
  } else {
    const where =
      typeof p.x === "number" && typeof p.y === "number"
        ? ` di (${p.x.toFixed(2)}, ${p.y.toFixed(2)})`
        : "";
    els.confirmText.textContent =
      `Langkah ${p.step}: Gemini mau ${p.action}${where}. ${p.reason || ""} Setujui?`;
    els.approve.textContent = "Setujui klik";
  }
  els.confirmBox.classList.remove("hidden");
  els.approve.focus();
});

async function answerConfirm(approved) {
  els.confirmBox.classList.add("hidden");
  try {
    await invoke("confirm_action", { approved });
  } catch (err) {
    setStatus("gagal mengirim jawaban konfirmasi: " + err);
  }
}
els.approve.addEventListener("click", () => answerConfirm(true));
els.reject.addEventListener("click", () => answerConfirm(false));

// --- jalankan / berhenti ---
els.run.addEventListener("click", async () => {
  const apiKey = els.apiKey.value.trim();
  const model = els.model.value.trim() || "gemini-3.5-flash-lite";
  const command = els.command.value.trim();
  if (!apiKey) return setStatus("isi API Key Gemini dulu ya.");
  if (!command) return setStatus("tulis perintahnya dulu, misalnya: buka Notepad lalu ketik halo.");
  setRunning(true);
  setStatus("mulai… mengambil screenshot layar.");
  try {
    await invoke("start_agent", {
      apiKey,
      model,
      command,
      confirmBeforeClick: els.confirm.checked,
      ignoreUserInput: els.ignore.checked,
    });
  } catch (err) {
    setRunning(false);
    setStatus("error: " + err);
  }
});

async function stop() {
  if (!running) return;
  setStatus("menghentikan…");
  try {
    await invoke("stop_agent");
  } catch (err) {
    setStatus("gagal menghentikan: " + err);
  }
}
els.stop.addEventListener("click", stop);

// Esc menghentikan loop seketika (saat jendela KursorAI fokus).
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    stop();
  }
  if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !running) {
    els.run.click();
  }
});

// --- tombol jendela custom (frame bawaan OS dimatikan) ---
els.min.addEventListener("click", () => invoke("minimize_window").catch(() => {}));
els.close.addEventListener("click", () => invoke("close_window").catch(() => {}));

// --- tautan ekosistem Arus: buka di browser default lewat Rust,
// jangan navigasi webview aplikasi ini sendiri ---
els.ecosystemLink.addEventListener("click", async (e) => {
  e.preventDefault();
  try {
    await invoke("open_link", { url: els.ecosystemLink.href });
  } catch (err) {
    setStatus("gagal membuka tautan ekosistem: " + err);
  }
});
