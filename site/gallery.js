// Widget gallery (gallery.html). Shows gallery/gallery.json, which is made by
// scripts/gallery.py from the repository's gallery/ and widgets/ folders.
// app.js handles the page's texts and says which language is on.
(() => {
  "use strict";

  const TEXT = {
    en: { get: "Download", code: "See the code", by: "by", bundled: "Comes with Breezedesk", web: "Uses the internet", script: "Runs a script", needs: "Needs version" },
    pt: { get: "Baixar", code: "Ver o código", by: "por", bundled: "Já vem com o Breezedesk", web: "Usa a internet", script: "Roda um script", needs: "Precisa da versão" },
  };
  const cards = document.getElementById("cards");
  const filters = document.querySelectorAll("#filters button");
  let widgets = [];
  let lang = "en";
  let category = "";

  function add(parent, tag, className, text) {
    const n = document.createElement(tag);
    if (className) n.className = className;
    if (text) n.textContent = text;
    parent.append(n);
    return n;
  }

  function card(w) {
    const t = TEXT[lang];
    const el = document.createElement("article");
    el.className = "card";
    el.id = w.id;
    const img = add(add(el, "div", "card-img sky"), "img");
    img.loading = "lazy";
    img.width = w.width;
    img.height = w.height;
    img.alt = "";
    img.src = `gallery/${w.id}.png`;
    const body = add(el, "div", "card-body");
    add(body, "h2", "", w.title[lang]);
    add(body, "p", "", w.description[lang]);
    const tags = [w.bundled && t.bundled, w.needs && `${t.needs} ${w.needs}`, w.web && t.web, w.script && t.script];
    add(body, "p", "tags", [...tags.filter(Boolean), `${t.by} ${w.author}`].join(" · "));
    const links = add(body, "div", "card-links");
    const get = add(links, "a", "btn small", t.get);
    get.href = `gallery/${w.id}.breeze`;
    get.download = "";
    get.setAttribute("aria-label", `${t.get}: ${w.title[lang]}`);
    const code = add(links, "a", "", t.code);
    code.href = w.source;
    code.setAttribute("aria-label", `${t.code}: ${w.title[lang]}`);
    return el;
  }

  function show() {
    cards.replaceChildren(...widgets.filter((w) => !category || w.category === category).map(card));
  }

  document.addEventListener("breezedesk:lang", (e) => { lang = e.detail; show(); });
  filters.forEach((b) => b.addEventListener("click", () => {
    category = b.dataset.cat;
    filters.forEach((x) => x.setAttribute("aria-pressed", String(x === b)));
    show();
  }));

  fetch("gallery/gallery.json")
    .then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status)))))
    .then((list) => {
      widgets = list;
      show();
      // Links to one widget (gallery.html#todo): the card was not there at first.
      const target = location.hash.length > 1 && document.getElementById(location.hash.slice(1));
      if (target) target.scrollIntoView();
    })
    .catch(() => { document.getElementById("gallery-error").hidden = false; });
})();
