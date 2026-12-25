const invoke = window.__TAURI__?.core?.invoke;

const message = document.querySelector("#message");
const jobsList = document.querySelector("#jobs");
const credentialStatus = document.querySelector("#credentialStatus");

function report(text) {
  message.textContent = text;
}

function renderJobs(jobs) {
  jobsList.replaceChildren();
  if (jobs.length === 0) {
    const item = document.createElement("li");
    item.textContent = "هنوز Jobی ثبت نشده است.";
    jobsList.append(item);
    return;
  }

  for (const job of jobs) {
    const item = document.createElement("li");
    const title = job.sourceName || job.id;
    item.textContent = `${title} — ${job.source} / ${job.engine} — ${job.state}`;
    jobsList.append(item);
  }
}

async function refreshJobs() {
  if (!invoke) {
    report("رابط Tauri در دسترس نیست.");
    return;
  }
  try {
    renderJobs(await invoke("list_jobs", { limit: 50 }));
  } catch (error) {
    report(String(error));
  }
}

async function loadPreferences() {
  if (!invoke) return;
  const settings = [
    ["idle_unload_seconds", "#idleUnload"],
    ["worker_threads", "#workerThreads"],
    ["update_mode", "#updateMode"],
  ];
  for (const [key, selector] of settings) {
    try {
      const value = await invoke("get_preference", { key });
      if (value !== null) document.querySelector(selector).value = value;
    } catch (error) {
      report(String(error));
    }
  }
}

async function refreshCredentialStatus() {
  if (!invoke) return;
  try {
    const exists = await invoke("has_gemini_api_key");
    credentialStatus.textContent = exists
      ? "کلید Gemini در مخزن امن سیستم‌عامل ذخیره شده است."
      : "کلیدی ذخیره نشده است.";
  } catch (error) {
    credentialStatus.textContent = String(error);
  }
}

document.querySelector("#createJob").addEventListener("click", async () => {
  if (!invoke) return report("رابط Tauri در دسترس نیست.");
  const source = document.querySelector("#source").value;
  const sourceName = document.querySelector("#sourceName").value.trim() || null;
  try {
    const job = await invoke("create_job", { source, sourceName });
    report(`Job ${job.id} در پایگاه محلی ثبت شد.`);
    await refreshJobs();
  } catch (error) {
    report(String(error));
  }
});

document.querySelector("#saveSettings").addEventListener("click", async () => {
  if (!invoke) return report("رابط Tauri در دسترس نیست.");
  const settings = [
    ["idle_unload_seconds", document.querySelector("#idleUnload").value],
    ["worker_threads", document.querySelector("#workerThreads").value],
    ["update_mode", document.querySelector("#updateMode").value],
  ];
  try {
    for (const [key, value] of settings) {
      await invoke("set_preference", { key, value: String(value) });
    }
    report("تنظیمات ذخیره شد.");
  } catch (error) {
    report(String(error));
  }
});

document.querySelector("#saveKey").addEventListener("click", async () => {
  if (!invoke) return report("رابط Tauri در دسترس نیست.");
  const input = document.querySelector("#geminiKey");
  const apiKey = input.value;
  if (!apiKey.trim()) return report("ابتدا کلید Gemini را وارد کنید.");
  try {
    await invoke("save_gemini_api_key", { apiKey });
    input.value = "";
    report("کلید در مخزن امن سیستم‌عامل ذخیره شد.");
    await refreshCredentialStatus();
  } catch (error) {
    report(String(error));
  }
});

document.querySelector("#clearKey").addEventListener("click", async () => {
  if (!invoke) return report("رابط Tauri در دسترس نیست.");
  try {
    await invoke("clear_gemini_api_key");
    document.querySelector("#geminiKey").value = "";
    report("کلید ذخیره‌شده حذف شد.");
    await refreshCredentialStatus();
  } catch (error) {
    report(String(error));
  }
});

document.querySelector("#refresh").addEventListener("click", refreshJobs);
loadPreferences();
refreshJobs();
refreshCredentialStatus();
