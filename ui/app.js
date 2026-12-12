"use strict";
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
let queue = {
  jobs: [],
  paused: false,
  folder: "",
  setupComplete: false,
  videoContainer: "mp4",
  videoCodec: "auto",
};
let video = null;
let request = 0;
let adding = false;
let savingPreferences = false;
let platform = "macos";
let toastTimer;
let pasteTimer;
let activeJob = null;
const defaultHint = "Video, MP3 or subtitles.";
let links = [];
let importing = false;
let onboarding = false;
let keyboardInput = false;
const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
function animateEntry(node, origin = "center top") {
  if (reducedMotion.matches || keyboardInput) return;
  node.getAnimations().forEach((animation) => animation.cancel());
  node.style.transformOrigin = origin;
  node.animate(
    [
      { opacity: 0, transform: "translateY(-5px) scale(.98)" },
      { opacity: 1, transform: "translateY(0) scale(1)" },
    ],
    { duration: 220, easing: "cubic-bezier(.23,1,.32,1)" },
  );
}
document.addEventListener("keydown", () => {
  keyboardInput = true;
  document.body.classList.add("keyboard");
});
document.addEventListener("pointerdown", () => {
  keyboardInput = false;
  document.body.classList.remove("keyboard");
});
let deps = [];
let hasOpened = false;
let startupReady = false;
const jobNodes = new Map();

function toast(message, error = false) {
  clearTimeout(toastTimer);
  $("toast-message").textContent = String(message);
  $("toast").classList.toggle("error", error);
  $("toast").inert = false;
  $("toast").hidden = false;
  $("toast-message").scrollTop = 0;
  requestAnimationFrame(() => $("toast").classList.add("visible"));
  $("toast").onfocusin = $("toast").onmouseenter = () =>
    clearTimeout(toastTimer);
  $("toast").onfocusout = $("toast").onmouseleave = () => {
    clearTimeout(toastTimer);
    if (!$("toast").matches(":focus-within, :hover"))
      toastTimer = setTimeout(hideToast, 2500);
  };
  toastTimer = setTimeout(hideToast, error ? 8000 : 3500);
}
function hideToast() {
  $("toast").classList.remove("visible");
  $("toast").inert = true;
}
function report(error) {
  toast(error, true);
}
function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}
function duration(seconds) {
  if (!seconds || seconds < 0) return "";
  if (seconds < 60) return `${Math.ceil(seconds)} sec`;
  const minutes = Math.floor(seconds / 60);
  return minutes >= 60
    ? `${Math.floor(minutes / 60)}h ${minutes % 60}m`
    : `${minutes} min`;
}
const sizeNumber = new Intl.NumberFormat(undefined, {
  maximumFractionDigits: 1,
});
function formatBytes(bytes) {
  if (!Number.isFinite(bytes) || bytes < 0) return "";
  if (bytes < 1000) return `${Math.round(bytes)} B`;
  if (bytes < 1000 ** 2) return `${sizeNumber.format(bytes / 1000)} KB`;
  if (bytes < 1000 ** 3) return `${sizeNumber.format(bytes / 1000 ** 2)} MB`;
  return `${sizeNumber.format(bytes / 1000 ** 3)} GB`;
}
function size(bytes) {
  return bytes > 0 ? ` · ≈ ${formatBytes(bytes)}` : "";
}
function resetVideo() {
  video = null;
  $("video-card").hidden = true;
  $("link-hint").textContent = defaultHint;
  $("thumbnail").removeAttribute("src");
}
function updateDownloadButton() {
  const format = $("quality").value;
  const pending = queue.jobs.some((j) =>
    ["queued", "downloading", "processing"].includes(j.status),
  );
  $("download").hidden = pending;
  $("add-queue").className = pending ? "primary" : "secondary";
  $("download").disabled =
    adding ||
    !video ||
    !format ||
    savingPreferences ||
    (format === "subtitles" && !$("subtitle").value);
  $("add-queue").disabled = $("download").disabled;
  $("quality").title = $("quality").selectedOptions[0]?.text || "";
  $("subtitle").title = $("subtitle").selectedOptions[0]?.text || "";
  $("output-note").textContent = !format
    ? "Choose Automatic in Settings to see other codecs."
    : format === "mp3"
      ? "MP3 audio"
      : format === "subtitles"
        ? "SRT subtitles"
        : `${(queue.videoContainer || "mp4").toUpperCase()} video${video?.videoCodec === "av1" ? " · AV1" : ""}`;
  const sub = video?.subtitles.find((s) => s.id === $("subtitle").value);
  $("subtitle-note").textContent =
    format === "subtitles" && !sub
      ? "Select a language to continue."
      : sub
        ? sub.automatic
          ? "Auto-generated · SRT"
          : "Creator-provided · SRT"
        : video && !video.subtitles.length
          ? "No subtitles are available for this video."
          : "";
}
async function inspect() {
  const url = $("url").value.trim();
  if (!url || $("inspect").disabled) return;
  clearTimeout(pasteTimer);
  const current = ++request;
  resetVideo();
  hideToast();
  $("metadata-loading").hidden = false;
  $("inspect").disabled = true;
  $("link-hint").hidden = true;
  try {
    const result = await invoke("inspect_video", { url });
    if (current !== request) return;
    video = result;
    $("video-title").textContent = video.title;
    $("video-title").title = video.title;
    $("video-channel").textContent = video.channel;
    $("video-channel").title = video.channel;
    $("video-duration").textContent = duration(video.duration);
    if (video.thumbnail) {
      $("thumbnail").src = video.thumbnail;
      $("thumbnail").hidden = false;
    } else {
      $("thumbnail").hidden = true;
    }
    $("quality").replaceChildren();
    const videoGroup = element("optgroup");
    videoGroup.label = "Video with audio";
    video.qualities.forEach((quality, index) => {
      const option = element(
        "option",
        "",
        `${quality.label}${index === 0 ? " · Best" : ""}${size(quality.size)}`,
      );
      option.value = quality.id;
      videoGroup.append(option);
    });
    if (video.qualities.length) $("quality").append(videoGroup);
    else {
      const unavailable = new Option("AV1 unavailable", "");
      unavailable.disabled = true;
      unavailable.selected = true;
      $("quality").append(unavailable);
    }
    const extras = element("optgroup");
    extras.label = "Audio & subtitles";
    for (const [value, label] of [
      ["mp3", "MP3 · Audio only"],
      ["subtitles", "Subtitles only · SRT"],
    ]) {
      const option = element("option", "", label);
      option.value = value;
      option.disabled = value === "subtitles" && video.subtitles.length === 0;
      extras.append(option);
    }
    $("quality").append(extras);
    $("subtitle").replaceChildren(new Option("None", ""));
    for (const automatic of [false, true]) {
      const tracks = video.subtitles.filter((s) => s.automatic === automatic);
      if (!tracks.length) continue;
      const group = element("optgroup");
      group.label = automatic
        ? "Automatic captions & translations"
        : "Creator-provided subtitles";
      tracks.forEach((sub) =>
        group.append(new Option(`${sub.name} (${sub.language})`, sub.id)),
      );
      $("subtitle").append(group);
    }
    $("subtitle").disabled = !video.subtitles.length;
    $("video-card").hidden = false;
    animateEntry($("video-card"));
    $("link-hint").textContent = "";
    updateDownloadButton();
  } catch (error) {
    if (current === request) {
      $("link-hint").textContent =
        "Could not load this video. Check the link and try again.";
      report(error);
    }
  } finally {
    if (current === request) {
      $("link-hint").hidden = false;
      $("metadata-loading").hidden = true;
      $("inspect").disabled = false;
    }
  }
}

async function addDownload(hold) {
  if (!video || adding) return;
  const selection = video;
  adding = true;
  updateDownloadButton();
  try {
    await invoke("enqueue", {
      hold,
      videoId: video.id,
      format: $("quality").value,
      subtitleId: $("subtitle").value || null,
    });
    // A new paste can arrive while the previous job is being saved.
    if (video === selection) {
      ++request;
      resetVideo();
      $("url").value = "";
      $("link-hint").textContent = "Added. Paste another link.";
      $("url").focus();
    }
  } catch (error) {
    report(error);
  } finally {
    adding = false;
    updateDownloadButton();
  }
}
async function queueAction(action, id = null) {
  try {
    await invoke("queue_action", { action, id });
  } catch (error) {
    report(error);
  }
}
function actionButton(label, symbol, action, id) {
  const button = element("button", "", symbol);
  button.title = label;
  button.setAttribute("aria-label", label);
  button.addEventListener("click", () => queueAction(action, id));
  return button;
}
function createJobNode(job) {
  const node = element("article", "job");
  const top = element("div", "job-top");
  const number = element("span", "job-number");
  const info = element("button", "job-info");
  info.setAttribute("aria-expanded", "false");
  info.onclick = () => {
    const expanded = info.getAttribute("aria-expanded") === "true";
    info.setAttribute("aria-expanded", String(!expanded));
    updateQueueEdges();
  };
  const title = element("span", "job-title", job.video.title);
  title.title = job.video.title;
  const detail = element("span", "job-detail");
  info.append(title, detail);
  const actions = element("div", "job-actions");
  top.append(number, info, actions);
  const progress = element("div", "job-progress");
  const track = element("div", "progress-track");
  track.setAttribute("role", "progressbar");
  track.setAttribute("aria-label", `${job.video.title} download`);
  track.setAttribute("aria-valuemin", "0");
  track.setAttribute("aria-valuemax", "100");
  const fill = element("div", "progress-fill");
  track.append(fill);
  const meta = element("div", "progress-meta");
  const percent = element("span");
  const speed = element("span");
  meta.append(percent, speed);
  progress.append(track, meta);
  const error = element("p", "job-error");
  node.append(top, progress, error);
  return {
    node,
    number,
    detail,
    actions,
    progress,
    track,
    fill,
    percent,
    speed,
    error,
    status: null,
  };
}
function renderProgress(row, job) {
  const processing = job.status === "processing";
  const known = job.progress >= 0;
  const percent = Math.floor(job.progress);
  row.fill.style.transform = `scaleX(${known ? job.progress / 100 : 0})`;
  if (known) row.track.setAttribute("aria-valuenow", percent);
  else row.track.removeAttribute("aria-valuenow");
  const label = known
    ? `${job.estimated && !processing ? "≈ " : ""}${percent}%`
    : formatBytes(job.received);
  row.percent.textContent = processing ? `${label} · Finishing…` : label;
  const speed = job.speed
    ? processing
      ? `Last ${job.speed}`
      : job.speed
    : "—";
  row.speed.textContent = [speed, job.eta ? `${job.eta} left` : ""]
    .filter(Boolean)
    .join(" · ");
}

// A partial row at either edge should look scrollable. Remove the fade
// at the actual boundary and while navigating the list with the keyboard.
function updateQueueEdges() {
  const list = $("queue");
  const remaining = list.scrollHeight - list.clientHeight - list.scrollTop;
  list.classList.toggle("more-above", list.scrollTop > 1);
  list.classList.toggle("more-below", remaining > 1);
}
$("queue").addEventListener("scroll", updateQueueEdges, { passive: true });
new ResizeObserver(updateQueueEdges).observe($("queue"));

function renderQueue() {
  const active = queue.jobs.find((j) =>
    ["downloading", "processing"].includes(j.status),
  );
  const changedActive = active && activeJob?.id !== active.id;
  activeJob = active;
  const pending = queue.jobs.filter((j) => j.status === "queued");
  const finished = queue.jobs.filter((j) =>
    ["completed", "failed", "canceled"].includes(j.status),
  );
  $("queue-count").textContent = pending.length + (active ? 1 : 0);
  $("activity").textContent = active
    ? active.status === "processing"
      ? "Processing"
      : "Downloading"
    : queue.paused && !queue.staged
      ? "Paused"
      : "";
  $("activity").hidden = !active && (!queue.paused || queue.staged);
  $("activity").classList.toggle("running", !!active);
  $("pause").hidden = !active && !pending.length;
  $("pause").disabled = importing && queue.paused;
  $("pause").textContent = queue.staged
    ? "Start Queue"
    : queue.paused
      ? "Resume"
      : "Pause";
  $("pause").classList.toggle("start", queue.paused);
  $("pause").title = queue.paused
    ? "Start waiting downloads"
    : "Pause after the current download";
  $("clear-history").hidden = !finished.length;
  $("queue-description").textContent =
    queue.paused && active ? "Pausing after this download." : "";
  $("close-detail").textContent = active
    ? "Quitting stops the current download. Your queue will reopen paused."
    : pending.length
      ? "Quitting stops the queue. You can resume it next time."
      : importing
        ? "Quitting stops the import."
        : "This will fully close the app.";
  $("empty").hidden = queue.jobs.length > 0;
  $("choose-folder").textContent = queue.folder.replace(
    /^\/Users\/[^/]+\//,
    "~/",
  );
  $("choose-folder").title = `Save to ${queue.folder}. Click to change.`;
  renderPreferences();
  $("footer-status").textContent =
    active && platform === "windows" ? "Minimize to keep downloading" : "";
  const ordered = [
    ...(active ? [active] : []),
    ...pending,
    ...finished.slice().reverse(),
  ];
  const ids = new Set(ordered.map((j) => j.id));
  for (const [id, row] of jobNodes) {
    if (!ids.has(id)) {
      row.node.remove();
      jobNodes.delete(id);
    }
  }
  let waiting = 0;
  ordered.forEach((job, index) => {
    const isNew = !jobNodes.has(job.id);
    if (isNew) jobNodes.set(job.id, createJobNode(job));
    const row = jobNodes.get(job.id);
    const running = ["downloading", "processing"].includes(job.status);
    row.node.className = `job ${job.status}`;
    row.number.className = `job-number${running ? " active" : ""}`;
    row.number.textContent = running
      ? "↓"
      : job.status === "completed"
        ? "✓"
        : job.status === "failed"
          ? "!"
          : job.status === "canceled"
            ? "−"
            : ++waiting;
    const videoFormat = !["mp3", "subtitles"].includes(job.format);
    row.detail.textContent = [
      {
        queued: "Waiting",
        completed: "Saved",
        failed: "Failed",
        canceled: "Canceled",
      }[job.status],
      job.qualityLabel,
      videoFormat && (job.container || "mkv").toUpperCase(),
      videoFormat && job.video.videoCodec === "av1" && "AV1",
      job.subtitle?.name,
    ]
      .filter(Boolean)
      .join(" · ");
    row.progress.hidden = !running;
    row.progress.classList.toggle("processing", job.status === "processing");
    if (running) renderProgress(row, job);
    row.error.hidden = !job.error;
    row.error.textContent = job.error || "";
    if (row.status !== job.status) {
      row.actions.replaceChildren();
      if (job.status === "queued")
        row.actions.append(
          actionButton("Move earlier", "↑", "up", job.id),
          actionButton("Move later", "↓", "down", job.id),
        );
      if (running || job.status === "queued")
        row.actions.append(
          actionButton("Cancel download", "×", "cancel", job.id),
        );
      if (["failed", "canceled"].includes(job.status))
        row.actions.append(
          actionButton("Retry download", "↻", "retry", job.id),
        );
      if (job.status === "completed") {
        const reveal = element("button", "", "↗");
        reveal.title = "Show in folder";
        reveal.setAttribute("aria-label", "Show in folder");
        reveal.onclick = () =>
          invoke("reveal_folder", { id: job.id }).catch(report);
        row.actions.append(reveal);
      }
      row.status = job.status;
    }
    if (job.status === "queued") {
      row.actions.children[0].disabled = waiting === 1;
      row.actions.children[1].disabled = waiting === pending.length;
    }
    if ($("queue").children[index] !== row.node)
      $("queue").insertBefore(row.node, $("queue").children[index] || null);
    if (isNew) animateEntry(row.node);
  });
  if (changedActive) $("queue").scrollTop = 0;
  updateQueueEdges();
  updateDownloadButton();
}
function renderPreferences() {
  $("settings-folder").textContent = queue.folder.replace(
    /^\/Users\/[^/]+\//,
    "~/",
  );
  $("settings-folder").title = queue.folder;
  if (!savingPreferences) {
    $("default-container").value = queue.videoContainer || "mp4";
    $("default-codec").value = queue.videoCodec || "auto";
    $("notifications").checked = queue.notifications ?? platform !== "windows";
  }
}
async function savePreferences() {
  if (savingPreferences) return;
  const codecChanged =
    $("default-codec").value !== (queue.videoCodec || "auto");
  savingPreferences = true;
  updateSetup();
  $("default-container").disabled = true;
  $("default-codec").disabled = true;
  $("notifications").disabled = true;
  updateDownloadButton();
  try {
    await invoke("save_preferences", {
      container: $("default-container").value,
      codec: $("default-codec").value,
      notifications: $("notifications").checked,
    });
    queue.videoContainer = $("default-container").value;
    queue.videoCodec = $("default-codec").value;
    queue.notifications = $("notifications").checked;
    if (guided() && currentPage === "alerts" && queue.notifications)
      settingsPage("general");
    if (codecChanged && (video || !$("metadata-loading").hidden)) {
      $("inspect").disabled = false;
      void inspect();
    }
  } catch (error) {
    report(error);
  } finally {
    savingPreferences = false;
    updateSetup();
    $("default-container").disabled = false;
    $("default-codec").disabled = false;
    $("notifications").disabled = false;
    renderPreferences();
    updateDownloadButton();
  }
}
const pages = document.querySelectorAll("#settings-pages button");
const steps = ["tools", "alerts", "general"];
let currentPage;
let installing = false;
let scanning = false;
let finishing = false;
let advanceTimer;
let refreshTimer;
let autoAdvance = false;
const guided = () => onboarding && platform === "windows";
const toolsReady = () =>
  deps.length && deps.every((d) => !d.required || d.version);
const viewingTools = () => !$("setup").hidden && currentPage === "tools";

function settingsPage(id, back = false) {
  currentPage = id;
  autoAdvance = guided() && id === "tools" && !back;
  for (const button of pages) {
    const selected = button.dataset.page === id;
    button.setAttribute("aria-pressed", String(selected));
    $(button.dataset.page).hidden = !selected;
  }
  $("settings-pages").hidden = $("continue").hidden = guided();
  $("steps").hidden = $("step-count").hidden = !guided();
  $("guide").hidden = !guided() || id === "tools";
  $("setup-title").textContent = "Settings";
  if (guided()) {
    const step = steps.indexOf(id);
    $("step-count").textContent = `Step ${step + 1} of 3`;
    [...$("steps").children].forEach((item, index) => {
      item.setAttribute("aria-current", index === step ? "step" : "false");
      item.classList.toggle("past", index < step);
    });
    $("setup-title").textContent = [
      "Download tools",
      "Desktop notifications",
      "Download defaults",
    ][step];
    $("guide").textContent = [
      "",
      "Choose whether to get alerts. Next keeps your current setting.",
      "Choose where to save downloads, the video format and the codec. You can pick the quality for each video on the main screen.",
    ][step];
    $("guide-next").textContent = id === "general" ? "Finish" : "Next";
    $("guide-back").hidden = step === 0;
    $("setup-title").focus({ preventScroll: true });
  }
  document.querySelector("main").scrollTop = 0;
  updateSetup();
  animateEntry($(id));
  if (platform === "windows" && startupReady && id === "tools" && !installing)
    void scan(true);
}

function updateSetup() {
  const busy = scanning || installing;
  $("rescan").disabled = $("install-tools").disabled = busy;
  $("copy-powershell").disabled = installing;
  for (const button of pages) button.disabled = installing;
  $("run-setup").hidden = platform !== "windows" || onboarding || installing;
  $("continue").disabled =
    installing || savingPreferences || (onboarding && !toolsReady());
  $("guide-actions").hidden =
    !guided() || (currentPage === "tools" && (autoAdvance || !toolsReady()));
  $("guide-next").disabled = $("guide-back").disabled =
    savingPreferences || finishing || busy;
  clearTimeout(advanceTimer);
  if (viewingTools() && autoAdvance && toolsReady() && !busy) {
    advanceTimer = setTimeout(() => settingsPage("alerts"), 800);
  }
  clearTimeout(refreshTimer);
  if (
    platform === "windows" &&
    viewingTools() &&
    !document.hidden &&
    !busy &&
    deps.length &&
    !toolsReady()
  ) {
    refreshTimer = setTimeout(() => scan(true), 10000);
  }
}
for (const button of pages)
  button.onclick = () => settingsPage(button.dataset.page);
function showSetup(page = "general") {
  $("settings-button").hidden = true;
  $("setup").hidden = false;
  $("downloads").hidden = true;
  renderPreferences();
  settingsPage(page);
}
function showDownloads() {
  document.querySelector("main").scrollTop = 0;
  $("settings-button").hidden = false;
  $("setup").hidden = true;
  $("downloads").hidden = false;
  updateSetup();
  renderQueue();
}
function renderDependencies(results) {
  const changed = JSON.stringify(deps) !== JSON.stringify(results);
  deps = results;
  if (changed) $("manual-commands").hidden = true;
  if (changed || !startupReady) {
    $("dependencies").replaceChildren();
    deps.forEach((dep) => {
      const row = element("div", "dependency");
      const state = element(
        "span",
        `dependency-state${dep.version ? "" : " missing"}`,
        dep.version ? "✓" : "!",
      );
      state.setAttribute("aria-hidden", "true");
      const info = element("div", "dependency-info");
      info.append(
        element("strong", "", dep.name),
        element("p", "", dep.purpose),
      );
      const shortVersion = dep.version?.match(/\d+\.\d+(?:\.\d+)?/)?.[0];
      const version = element(
        "span",
        "dependency-version",
        dep.version
          ? shortVersion || "Installed"
          : dep.path
            ? "Can’t run"
            : "Missing",
      );
      version.title = dep.path
        ? `${dep.version || "Version check failed"}\n${dep.path}`
        : "Install this tool, then check again.";
      row.append(state, info, version);
      $("dependencies").append(row);
    });
  }
  const missing = deps.filter((d) => d.required && !d.version);
  const windows = platform === "windows";
  $("install-help").hidden = windows || !missing.length;
  $("install-tools").hidden = $("win-install").hidden =
    !windows || !missing.length;
  $("install-command").textContent = "brew install yt-dlp ffmpeg deno";
  $("setup-description").textContent = missing.length
    ? windows
      ? missing.some((d) => d.path)
        ? "Some tools couldn’t start. Check their paths or reinstall them."
        : "Install the missing tools here or use PowerShell."
      : "Restore the missing tools to continue downloading."
    : "All download tools are installed.";
  $("dependency-warning").hidden = !missing.length;
  $("dependency-warning").textContent =
    `Unavailable: ${missing.map((d) => d.name).join(", ")} · Open Settings`;
  if (!missing.length) installStatus("");
  updateSetup();
}

function installStatus(message, error = false) {
  $("install-status").textContent = message;
  $("install-status").hidden = !message;
  $("install-status").classList.toggle("error", error);
  if (message && viewingTools())
    $("install-status").scrollIntoView({ block: "nearest" });
}
async function scan(quiet = false) {
  if (scanning || installing) return;
  scanning = true;
  if (!quiet) {
    $("rescan").textContent = "Checking…";
    installStatus("");
  }
  updateSetup();
  try {
    renderDependencies(await invoke("scan_dependencies"));
  } catch (error) {
    if (!quiet) report(error);
  } finally {
    scanning = false;
    $("rescan").textContent = "Check again";
    updateSetup();
  }
}

$("copy-powershell").onclick = async () => {
  try {
    const commands = await invoke("install_commands");
    if (!commands) return;
    try {
      await navigator.clipboard.writeText(commands);
      toast("Commands copied. Paste them into PowerShell.");
    } catch {
      $("manual-commands").textContent = commands;
      $("manual-commands").hidden = false;
    }
  } catch (error) {
    report(error);
  }
};
$("install-tools").onclick = async () => {
  if (scanning || installing) return;
  installing = true;
  installStatus("Checking installed tools…");
  $("install-tools").textContent = "Installing…";
  updateSetup();
  try {
    await invoke("install_dependencies");
    installStatus("");
  } catch (error) {
    installStatus(String(error), true);
  } finally {
    installing = false;
    $("install-tools").textContent = "Install missing tools";
    updateSetup();
  }
};
$("run-setup").onclick = () => {
  onboarding = true;
  showSetup("tools");
};
$("guide-back").onclick = () =>
  settingsPage(steps[steps.indexOf(currentPage) - 1], true);
$("guide-next").onclick = () => {
  if (currentPage === "general") return finishSetup();
  settingsPage(steps[steps.indexOf(currentPage) + 1]);
};
$("link-form").addEventListener("submit", (event) => {
  event.preventDefault();
  if (links.length) addLinks();
  else inspect();
});
$("dismiss-toast").onclick = hideToast;
$("thumbnail").onerror = () => {
  $("thumbnail").hidden = true;
};
// Read the clipboard before a single-line URL input strips line breaks.
$("url").addEventListener("paste", (event) => {
  const values =
    event.clipboardData?.getData("text/plain").trim().split(/\s+/) || [];
  if (values.length < 2 || !values.every((link) => /^https?:\/\//i.test(link)))
    return;
  event.preventDefault();
  $("url").value = "";
  $("url").dispatchEvent(new Event("input"));
  previewLinks(values);
});
function previewLinks(values) {
  links = values;
  $("url").value = links.join(" ");

  $("inspect").disabled = true;
  $("bulk").hidden = false;
  $("bulk-label").textContent = `${links.length} links · Best quality`;
  $("link-hint").textContent = "No subtitles. Paste separately to customize.";
}
async function addLinks() {
  if (importing || !links.length) return;
  importing = true;
  const failed = [];
  const errors = [];
  const controls = [
    "url",
    "bulk-add",
    "bulk-clear",
    "default-codec",
    "default-container",
    "notifications",
    "settings-button",
  ];
  for (const id of controls) $(id).disabled = true;
  renderQueue();
  try {
    for (const [index, url] of links.entries()) {
      $("bulk-label").textContent = `Loading ${index + 1} of ${links.length}…`;
      try {
        const result = await invoke("inspect_video", { url });
        const best = result.qualities[0];
        if (!best) throw new Error("No matching quality.");
        await invoke("enqueue", {
          videoId: result.id,
          format: best.id,
          subtitleId: null,
          hold: true,
        });
      } catch (error) {
        failed.push(url);
        errors.push(`Link ${index + 1} · ${error}`);
      }
    }
  } finally {
    importing = false;
    for (const id of controls) $(id).disabled = false;
    $("url").value = "";
    $("url").dispatchEvent(new Event("input"));
    if (failed.length) {
      previewLinks(failed);
      report(errors.join("\n"));
    } else $("link-hint").textContent = "Added to queue.";
    renderQueue();
    $("url").focus();
  }
}
$("bulk-add").onclick = addLinks;
$("bulk-clear").onclick = () => {
  $("url").value = "";
  $("url").dispatchEvent(new Event("input"));
  $("url").focus();
};
$("url").addEventListener("input", (event) => {
  ++request;
  links = [];
  $("bulk").hidden = true;
  $("metadata-loading").hidden = true;
  $("inspect").disabled = false;
  clearTimeout(pasteTimer);
  resetVideo();
  $("link-hint").hidden = false;
  hideToast();
  // The input event follows paste, so schedule the lookup after invalidation.
  if (event.inputType === "insertFromPaste") {
    pasteTimer = setTimeout(inspect, 250);
  }
});
$("clear-video").onclick = () => {
  ++request;
  resetVideo();
  $("url").value = "";
  $("url").focus();
};
$("quality").onchange = updateDownloadButton;
$("subtitle").onchange = updateDownloadButton;
$("download").onclick = () => addDownload(false);
$("add-queue").onclick = () => addDownload(true);
$("pause").onclick = () => queueAction(queue.paused ? "resume" : "pause");
$("clear-history").onclick = () => queueAction("clear");
async function chooseFolder() {
  try {
    const folder = await invoke("choose_folder");
    if (folder) {
      queue.folder = folder;
      renderQueue();
    }
  } catch (error) {
    report(error);
  }
}
$("choose-folder").onclick = chooseFolder;
$("settings-folder").onclick = chooseFolder;
$("settings-choose-folder").onclick = chooseFolder;
$("default-container").onchange = savePreferences;
$("default-codec").onchange = savePreferences;
$("open-folder").onclick = () =>
  invoke("reveal_folder", { id: null }).catch(report);
$("notifications").onchange = savePreferences;
$("settings-button").onclick = () => showSetup();
$("dependency-warning").onclick = () => showSetup("tools");
function confirmClose() {
  if (!$("close-dialog").open) $("close-dialog").showModal();
}
$("footer-quit").onclick = () =>
  platform === "windows" ? confirmClose() : invoke("quit_app").catch(report);
$("close-dialog").onclose = () => {
  const choice = $("close-dialog").returnValue;
  $("close-dialog").returnValue = "";
  if (choice === "quit") invoke("quit_app").catch(report);
  if (choice === "tray")
    invoke("window_action", { action: "tray" }).catch(report);
};
async function pin(action) {
  try {
    const pinned = await invoke("window_action", { action });
    $("pin").setAttribute("aria-pressed", String(pinned));
    $("pin").title = pinned ? "Unpin window" : "Always on top";
  } catch (error) {
    report(error);
  }
}
$("pin").onclick = () => pin("pin");
$("rescan").onclick = () => scan();
$("continue").onclick = finishSetup;
async function finishSetup() {
  if (finishing || savingPreferences || installing) return;
  finishing = true;
  updateSetup();
  try {
    if (onboarding) await invoke("complete_setup");
    onboarding = false;
    queue.setupComplete = true;
    showDownloads();
    $("url").focus();
  } catch (error) {
    report(error);
  } finally {
    finishing = false;
    updateSetup();
  }
}
$("copy-command").onclick = () =>
  navigator.clipboard
    .writeText($("install-command").textContent)
    .then(() => toast("Install command copied."))
    .catch(() => toast("Select and copy the command above."));
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && platform === "macos")
    invoke("dismiss").catch(report);
});
function setupWindow() {
  document
    .querySelector(".topbar")
    .setAttribute("data-tauri-drag-region", "deep");
  document
    .querySelector(".header-actions")
    .setAttribute("data-tauri-drag-region", "false");
  $("caption-buttons").hidden = false;
  $("footer-quit").hidden = true;
  $("win-minimize").onclick = () =>
    invoke("window_action", { action: "tray" }).catch(report);
  $("win-close").onclick = confirmClose;
  const maximize = $("win-maximize");
  async function updateMaximize(action) {
    try {
      const full = await invoke("window_action", { action });
      maximize.classList.toggle("restore", full);
      maximize.title = full ? "Restore down" : "Maximize";
      maximize.setAttribute("aria-label", maximize.title);
    } catch (error) {
      report(error);
    }
  }
  maximize.onclick = () => updateMaximize("maximize");
  void updateMaximize("maximized");
  let resizeTimer;
  window.addEventListener("resize", () => {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => updateMaximize("maximized"), 100);
  });
  const refresh = () => {
    if (
      startupReady &&
      !document.hidden &&
      deps.length &&
      (viewingTools() || !toolsReady())
    )
      void scan(true);
    else updateSetup();
  };
  window.addEventListener("focus", refresh);
  document.addEventListener("visibilitychange", refresh);
}
async function start() {
  await listen("queue-changed", (event) => {
    queue = event.payload;
    renderQueue();
  });
  await listen("job-progress", ({ payload }) => {
    if (activeJob?.id !== payload.id) return;
    Object.assign(activeJob, payload);
    renderProgress(jobNodes.get(payload.id), activeJob);
  });
  await listen("confirm-close", confirmClose);
  await listen("tool-install-progress", ({ payload }) => {
    if (installing) installStatus(payload);
  });
  await listen("app-error", (event) => report(event.payload));
  await listen("dependencies-checked", (event) =>
    renderDependencies(event.payload),
  );
  await listen("panel-open", (event) => {
    // AppKit animates the popover itself. Avoid a second content entrance.
    if (
      !event.payload?.preserveView &&
      hasOpened &&
      queue.setupComplete &&
      !onboarding
    )
      showDownloads();
    hasOpened = true;
    if (startupReady && !video && !$("downloads").hidden) $("url").focus();
  });
  const initial = await invoke("bootstrap");
  queue = initial.queue;
  platform = initial.platform;
  $("app-version").textContent = initial.versionLabel;
  document.body.dataset.platform = platform;
  if (platform === "windows") {
    $("open-folder").title = "Open in File Explorer";
    setupWindow();
    $("pin").hidden = false;
    void pin("state");
  }
  onboarding = initial.firstLaunch;
  if (initial.dependencies || deps.length)
    renderDependencies(initial.dependencies || deps);
  if (onboarding) {
    renderQueue();
    showSetup("tools");
  } else showDownloads();
  startupReady = true;
  if (platform === "macos") {
    let lastHeight = 0;
    const resize = () => {
      const height = Math.ceil($("app").getBoundingClientRect().height);
      if (Math.abs(height - lastHeight) > 1) {
        lastHeight = height;
        invoke("resize_panel", { height }).catch(report);
      }
    };
    new ResizeObserver(resize).observe($("app"));
    resize();
  }
}
start().catch(report);
