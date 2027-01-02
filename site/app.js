// Breezedesk website: download button, example desktop, playground.
// The pages' texts are in the HTML (Portuguese: scripts/pages.py).
(() => {
  "use strict";

  const pt = document.documentElement.lang === "pt-BR";
  const $ = (id) => document.getElementById(id);
  const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  // ------------------------------------------------------------ language
  // Remembers the choice: the English pages send Portuguese speakers to pt/.
  document.querySelectorAll(".lang a").forEach((a) => a.addEventListener("click", () => {
    try { localStorage.setItem("breezedesk-lang", a.dataset.lang); } catch (e) { /* storage unavailable */ }
  }));

  // ------------------------------------------------------------ download
  // Linux visitors get the Linux archive as the main button.
  const ua = navigator.userAgent;
  if (/Linux/.test(ua) && !/Android/.test(ua)) {
    const rel = "https://github.com/JoaoVictorCoder/Breezedesk/releases/latest/download/";
    const arch = /aarch64|arm64/i.test(ua) ? "aarch64" : "x86_64";
    document.querySelectorAll("a.dl").forEach((a) => { a.href = `${rel}Breezedesk-linux-${arch}.tar.gz`; });
    document.querySelectorAll(".dl-label").forEach((n) => { n.textContent = pt ? "Baixar para Linux" : "Download for Linux"; });
    document.querySelectorAll("a.dl-other").forEach((a) => { a.href = `${rel}Breezedesk-Setup.exe`; a.textContent = pt ? "Também para Windows 10 e 11" : "Also for Windows 10 and 11"; });
  }
  if ($("version")) {
    fetch("https://api.github.com/repos/JoaoVictorCoder/Breezedesk/releases/latest")
      .then((r) => (r.ok ? r.json() : null))
      .then((r) => { if (r && r.tag_name) $("version").textContent = `${pt ? "Versão" : "Version"} ${r.tag_name.replace(/^v/, "")}`; })
      .catch(() => {});
  }

  // ------------------------------------------------------------ nav
  const nav = $("nav");
  const onScroll = () => nav.classList.toggle("scrolled", window.scrollY > 8);
  window.addEventListener("scroll", onScroll, { passive: true });
  onScroll();
  const menu = (open) => { nav.classList.toggle("open", open); $("menu").setAttribute("aria-expanded", String(open)); };
  $("menu").addEventListener("click", () => menu(!nav.classList.contains("open")));
  $("links").addEventListener("click", () => menu(false));
  document.addEventListener("keydown", (e) => { if (e.key === "Escape") menu(false); });

  // ------------------------------------------------------------ example desktop
  const desk = $("desk");
  if (desk) {
    const loc = pt ? "pt-BR" : "en-US";
    const turn = (id, deg) => $(id).setAttribute("transform", `rotate(${deg} 100 100)`);
    const tick = () => {
      const now = new Date();
      const [h, m, s] = [now.getHours(), now.getMinutes(), now.getSeconds()];
      const hm = now.toLocaleTimeString(loc, { hour: "2-digit", minute: "2-digit", hour12: false });
      const date = now.toLocaleDateString(loc, { weekday: "long", day: "numeric", month: "long" });
      $("lc-time").textContent = $("tb-clock").textContent = hm;
      $("lc-date").textContent = date.charAt(0).toUpperCase() + date.slice(1);
      turn("la-h", (h % 12) * 30 + m / 2);
      turn("la-m", m * 6 + s / 10);
      turn("la-s", s * 6);
    };

    const ctx = $("ls-graph").getContext("2d");
    const number = (v, digits) => v.toLocaleString(loc, { minimumFractionDigits: digits, maximumFractionDigits: digits });
    const next = (v) => {
      const spike = Math.random() < 0.08 ? 35 + Math.random() * 40 : 0;
      return Math.max(3, Math.min(97, v * 0.75 + (8 + Math.random() * 22) * 0.25 + spike * 0.4));
    };
    const near = (v, by, min, max) => Math.max(min, Math.min(max, v + (Math.random() - 0.5) * by));
    const cpu = [18];
    while (cpu.length < 60) cpu.push(next(cpu[cpu.length - 1]));
    let ram = 7.4, gpu = 68, net = 4.2;
    const drawSystem = () => {
      const { width: w, height: h } = ctx.canvas;
      const now = cpu[cpu.length - 1];
      const color = now > 80 ? "#ff453a" : "#5ac8fa";
      ctx.clearRect(0, 0, w, h);
      ctx.beginPath();
      cpu.forEach((v, i) => ctx.lineTo((i / (cpu.length - 1)) * w, h - 2 - (v / 100) * (h - 4)));
      ctx.strokeStyle = color; ctx.lineWidth = 3; ctx.lineJoin = "round"; ctx.stroke();
      ctx.lineTo(w, h); ctx.lineTo(0, h);
      ctx.fillStyle = color + "33"; ctx.fill();
      $("ls-cpu").textContent = `${Math.round(now)}%`;
      $("ls-ram").textContent = `${number(ram, 1)} / 16 GB`;
      $("ls-ram-bar").style.width = `${(ram / 16) * 100}%`;
      $("ls-gpu").textContent = `${Math.round(gpu)}%`;
      $("ls-gpu-bar").style.width = `${gpu}%`;
      $("ls-net").textContent = `↓ ${number(net, 1)} MB/s`;
    };
    tick();
    drawSystem();
    let seen = true;
    new IntersectionObserver((e) => { seen = e[0].isIntersecting; }).observe(desk);
    setInterval(() => {
      if (!seen || document.hidden) return; // like the real one: no work when nobody sees it
      tick();
      if (reduce) return;
      cpu.push(next(cpu[cpu.length - 1])); cpu.shift();
      ram = near(ram, 0.2, 6.8, 8.2); gpu = near(gpu, 8, 50, 84); net = near(net, 1.6, 0.4, 9);
      drawSystem();
    }, 1000);

    // Dragging, with the snap of the real program: edges stick to the edges of
    // the other widgets (Shift moves freely). Only with a mouse or pen: on a
    // touch screen the same gesture scrolls the page.
    const hero = $("hero");
    const widgets = Array.from(desk.querySelectorAll(".w"));
    const SNAP = 9, GAP = 16;
    let top = 1;
    widgets.forEach((w) => {
      let x = 0, y = 0;
      w.addEventListener("dragstart", (e) => e.preventDefault()); // the browser's own image dragging
      w.addEventListener("pointerdown", (e) => {
        if (e.pointerType === "touch" || e.button !== 0) return;
        e.preventDefault();
        w.setPointerCapture(e.pointerId);
        w.style.zIndex = String(++top);
        w.classList.add("dragging");
        const from = { x: e.clientX - x, y: e.clientY - y };
        const box = w.getBoundingClientRect();
        const home = { x: box.left - x, y: box.top - y };
        const area = hero.getBoundingClientRect();
        const bottom = hero.querySelector(".taskbar").getBoundingClientRect().top;
        const others = widgets.filter((o) => o !== w && !o.classList.contains("off")).map((o) => o.getBoundingClientRect());
        const snap = (at, size, lines) => {
          let best = at, d = SNAP;
          lines.forEach((l) => [l, l - size].forEach((p) => { if (Math.abs(p - at) < d) { d = Math.abs(p - at); best = p; } }));
          return best;
        };
        const move = (ev) => {
          let l = home.x + ev.clientX - from.x, t = home.y + ev.clientY - from.y;
          if (!ev.shiftKey) {
            l = snap(l, box.width, others.flatMap((o) => [o.left, o.right, o.left - GAP, o.right + GAP]));
            t = snap(t, box.height, others.flatMap((o) => [o.top, o.bottom, o.top - GAP, o.bottom + GAP]));
          }
          l = Math.max(area.left, Math.min(area.right - box.width, l));
          t = Math.max(area.top, Math.min(bottom - box.height, t));
          x = l - home.x; y = t - home.y;
          w.style.translate = `${x}px ${y}px`;
        };
        const end = () => { w.classList.remove("dragging"); w.removeEventListener("pointermove", move); };
        w.addEventListener("pointermove", move);
        w.addEventListener("pointerup", end, { once: true });
        w.addEventListener("pointercancel", end, { once: true });
      });
      window.addEventListener("resize", () => { x = y = 0; w.style.translate = ""; });
    });
    document.querySelectorAll("#toggles button").forEach((b) => b.addEventListener("click", () => {
      const on = b.getAttribute("aria-pressed") !== "true";
      b.setAttribute("aria-pressed", String(on));
      $(`w-${b.dataset.w}`).classList.toggle("off", !on);
    }));
  }

  // ------------------------------------------------------------ playground
  const pg = {
    label: $("pg-label"),
    glass: $("pg-glass"),
    ring: $("pg-ring"),
    hot: $("pg-hot"),
    widget: $("pg-widget"),
    title: $("pg-title"),
    value: $("pg-value"),
    arc: $("pg-arc"),
    ringSvg: $("pg-ringsvg"),
    code: $("pg-code"),
    load: $("pg-load"),
    loadOut: $("pg-load-out"),
  };
  let accent = "#5AC8FA";
  let demo = 42;
  const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));

  function renderPlayground() {
    if (!pg.widget) return;
    const label = (pg.label.value || "CPU").replace(/["\\{}]/g, "");
    const shown = pg.hot.checked && demo > 80 ? "#FF453A" : accent;
    pg.widget.style.setProperty("--accent", shown);
    pg.widget.classList.toggle("glass", pg.glass.checked);
    pg.title.textContent = label;
    pg.value.textContent = Math.round(demo) + "%";
    if (pg.load && document.activeElement !== pg.load) pg.load.value = String(Math.round(demo));
    if (pg.loadOut) pg.loadOut.textContent = Math.round(demo) + "%";
    pg.ringSvg.style.display = pg.ring.checked ? "" : "none";
    pg.arc.style.strokeDashoffset = String(163.4 * (1 - demo / 100));

    const color = pg.hot.checked ? `"cpu > 80 ? '#FF453A' : '${accent}'"` : `"${accent}"`;
    const L = [];
    const c = (s) => `<span class="c">${s}</span>`, k = (s) => `<span class="k">${s}</span>`;
    const st = (s) => `<span class="s">${esc(s)}</span>`, n = (s) => `<span class="n">${s}</span>`;
    const t = (s) => `[<span class="t">${s}</span>]`, tt = (s) => `[[<span class="t">${s}</span>]]`;
    L.push(c(pt ? "# widgets/meu-widget.toml" : "# widgets/my-widget.toml"));
    L.push(`${k("name")} = ${st('"my-widget"')}`);
    L.push(`${k("width")} = ${n(pg.ring.checked ? 270 : 200)}`, `${k("height")} = ${n(90)}`, "");
    L.push(t("background"));
    L.push(`${k("color")} = ${st(pg.glass.checked ? '"#0E0F1470"' : '"#0E0F14"')}`);
    L.push(`${k("radius")} = ${n(18)}`);
    if (pg.glass.checked) L.push(`${k("blur")} = ${st('"acrylic"')}`);
    if (pg.ring.checked) {
      L.push("", tt("element"), `${k("type")} = ${st('"ring"')}`, `${k("x")} = ${n(48)}`, `${k("y")} = ${n(45)}`,
        `${k("radius")} = ${n(26)}`, `${k("value")} = ${st('"cpu"')}`, `${k("color")} = ${st(color)}`, `${k("animate")} = ${n(400)}`);
    }
    const x = pg.ring.checked ? 96 : 24;
    L.push("", tt("element"), `${k("type")} = ${st('"text"')}`, `${k("x")} = ${n(x)}`, `${k("y")} = ${n(12)}`,
      `${k("text")} = ${st(`"${label}"`)}`);
    L.push("", tt("element"), `${k("type")} = ${st('"text"')}`, `${k("x")} = ${n(x)}`, `${k("y")} = ${n(34)}`,
      `${k("size")} = ${n(34)}`, `${k("text")} = ${st('"{cpu}%"')}`, `${k("color")} = ${st(color)}`);
    pg.code.innerHTML = L.join("\n");
  }

  if (pg.widget) {
    [pg.label, pg.glass, pg.ring, pg.hot].forEach((el) => el.addEventListener("input", renderPlayground));
    document.querySelectorAll("#pg-swatches button").forEach((b) => b.addEventListener("click", () => {
      accent = b.dataset.c;
      document.querySelectorAll("#pg-swatches button").forEach((x) => x.setAttribute("aria-pressed", String(x === b)));
      renderPlayground();
    }));
    // The value moves like a real CPU (sometimes above 80%) until the visitor
    // takes over with the slider.
    let phase = 0;
    let manual = false;
    pg.load.addEventListener("input", () => { manual = true; demo = Number(pg.load.value); renderPlayground(); });
    setInterval(() => {
      if (manual) return;
      phase++;
      demo = phase % 6 === 5 ? 86 + Math.random() * 8 : 25 + Math.random() * 40;
      renderPlayground();
    }, reduce ? 4000 : 1800);
    renderPlayground();
  }
})();
