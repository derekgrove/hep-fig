/* The yields report: the bins of one or more runs as table, 3D bars or 2D map, with histograms and exclusion contour.

   data.js answers every "how much is in this bin?" question. This file puts the bins in rows and columns, draws them and
   handles the controls. HepFigReport.mount(root, model) is called once per page.

   `state` holds what the user chose, `now` what follows from it, `ui` the elements that are redrawn. A change of the
   state ends in refresh(), which works everything out again, or in mark(), which only moves the highlight to another bin. */
(function () {
  "use strict";

  let model, root;
  const ui = {};
  let now = {};
  const state = {
    run: 0, signal: -1, erasOff: new Set(), partsOff: new Set(), partition: "process",
    slice: "", rows: "", columns: "", controls: false, openRows: new Set(), openColumns: new Set(),
    mode: "table", quantity: "weighted", minYield: 0, ratioToRoot: false, logZ: false, matchZ: false, theme: "cms_light",
    pin: -1, hover: -1, part: null,
    contour: false, zoom: null, point: -1,
    under: false, over: false, logY: true, norm: false,
    camera: null
  };

  /* ---- constants ---- */

  const THEMES = { cms_light: "CMS Light", paper: "Paper Minimal", slate: "Slate Studio" };
  // Colours inside the canvases, in the order of THEMES. Everything else takes its colours from the style sheet.
  const CANVAS_COLORS = {
    bg: ["#ffffff", "#ffffff", "#111927"],
    floor: ["#f6f8fc", "#fafafa", "#172235"],
    floorAlt: ["#ebf1f8", "#f2f4f7", "#1c2b43"],
    floorGrid: ["rgba(132,152,180,.26)", "rgba(100,116,139,.24)", "rgba(148,163,184,.17)"],
    gutter: ["rgba(95,118,150,.40)", "rgba(51,65,85,.45)", "rgba(148,163,184,.34)"],
    wallX: ["#f1f5fa", "#fcfcfc", "#162133"],
    wallY: ["#e8eff7", "#f6f7f9", "#121b2c"],
    wallGrid: ["rgba(148,166,192,.48)", "rgba(100,116,139,.36)", "rgba(148,163,184,.23)"],
    wallGutter: ["rgba(148,166,192,.24)", "rgba(100,116,139,.20)", "rgba(148,163,184,.12)"],
    axis: ["#293548", "#0b1120", "#94a3b8"],
    tick: ["#334155", "#1e293b", "#cbd5e1"],
    title: ["#0f172a", "#0b1120", "#f1f5f9"],
    hint: ["rgba(91,107,130,.78)", "rgba(91,107,130,.78)", "rgba(148,163,184,.72)"],
    message: ["#64748b", "#475569", "#94a3b8"],
    barEdge: ["18,28,45", "11,17,32", "6,10,18"],
    emptyTile: ["rgba(182,198,220,.24)", "rgba(203,213,225,.22)", "rgba(51,65,85,.26)"],
    emptyEdge: ["rgba(148,166,192,.42)", "rgba(148,163,184,.44)", "rgba(100,116,139,.36)"],
    emptyCell: ["rgb(248,250,252)", "rgb(248,250,252)", "rgb(24,34,52)"],
    cellEdge: ["rgba(255,255,255,.75)", "rgba(255,255,255,.75)", "rgba(10,16,28,.65)"],
    alarm: ["#dc2626", "#dc2626", "#f87171"],
    alarmFill: ["rgba(239,68,68,.22)", "rgba(239,68,68,.22)", "rgba(239,68,68,.32)"],
    hover: ["#0068a8", "#0f172a", "#38bdf8"],
    hoverFill: ["rgba(0,104,168,.18)", "rgba(15,23,42,.14)", "rgba(56,189,248,.24)"],
    pin: ["#d97706", "#b45309", "#fbbf24"],
    pinFill: ["rgba(245,158,11,.22)", "rgba(217,119,6,.20)", "rgba(251,191,36,.28)"],
    // histograms and contour
    paper: ["#ffffff", "#ffffff", "#141e30"],
    plot: ["#ffffff", "#ffffff", "#0f172a"],
    frame: ["#111111", "#111111", "#cbd5e1"],
    text: ["#111111", "#111111", "#f1f5f9"],
    muted: ["#475569", "#475569", "#94a3b8"],
    grid: ["rgba(0,0,0,.16)", "rgba(0,0,0,.16)", "rgba(148,163,184,.18)"],
    box: ["rgba(255,255,255,.93)", "rgba(255,255,255,.93)", "rgba(15,23,42,.92)"],
    boxEdge: ["#bbbbbb", "#bbbbbb", "#3b5175"],
    excluded: ["#15803d", "#15803d", "#4ade80"],
    excludedText: ["#166534", "#166534", "#4ade80"],
    allowed: ["#64748b", "#64748b", "#94a3b8"],
    allowedText: ["#475569", "#475569", "#94a3b8"]
  };
  const CAMERAS = {
    Iso: { yaw: -0.98, pitch: 0.50, zoom: 1.00, panX: 0, panY: 0 },
    Front: { yaw: -1.32, pitch: 0.28, zoom: 1.06, panX: 0, panY: 0 },
    Steep: { yaw: -0.84, pitch: 0.85, zoom: 1.00, panX: 0, panY: 0 },
    High: { yaw: -0.92, pitch: 1.34, zoom: 1.02, panX: 0, panY: 0 }
  };
  const QUANTITIES = {
    weighted: { name: "Weighted", axis: "Yield", hint: "Weighted event yields (respects Min Yield)" },
    raw: { name: "Raw", axis: "Raw Events", hint: "Exact unweighted MC event counts (ignores Min Yield; highlights 0-event bins)" },
    effective: { name: "Effective", axis: "N_eff", hint: "Effective statistics N_eff = yield² / err²" },
    sb: { name: "S/B", axis: "S / B", ratio: true, hint: "Signal-to-background ratio S / B" },
    ssb: { name: "S/√B", axis: "S / √B", ratio: true, hint: "S/√B: simple ranking number without systematic uncertainties" }
  };
  const TINY = 1e-9;             // below this a yield counts as nothing: sums of floats rarely hit zero exactly

  /* ---- small helpers ---- */

  const clamp = (v, low, high) => Math.min(high, Math.max(low, v));
  const range = n => Array.from({ length: n }, (_, i) => i);
  const total = list => list.reduce((sum, v) => sum + v, 0);
  const plural = (n, word) => n + " " + word + (n === 1 ? "" : "s");
  const toggle = (set, key) => set.delete(key) || set.add(key);

  // Position of the largest value, or -1 if none is above `floor`.
  function argMax(list, value, floor = 0) {
    let best = -1, top = floor;
    for (const item of list) if (value(item) > top) { top = value(item); best = item; }
    return best;
  }

  // el("button.yr-btn.yr-btn-sm", { text: "Reset", onclick: f }, children) builds one element.
  function el(what, attributes = {}, children = []) {
    const [tag, ...classes] = what.split("."), node = document.createElement(tag);
    if (classes.length) node.className = classes.join(" ");
    for (const [key, value] of Object.entries(attributes)) {
      if (value === null || value === undefined || value === false) continue;
      if (key === "text") node.textContent = value;
      else if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
      else node.setAttribute(key, value === true ? "" : value);
    }
    node.append(...[children].flat().filter(child => child !== null && child !== undefined && child !== false));
    return node;
  }
  const show = (node, yes) => node && node.classList.toggle("yr-is-none", !yes);

  // A row of buttons of which one is on. sync(key) moves the mark.
  function segmented(choices, pick, attributes = {}, cls = "yr-seg") {
    const buttons = {};
    const node = el("div." + cls, { role: "group", ...attributes }, choices.map(([key, content, title]) =>
      buttons[key] = el("button.yr-seg-btn", { type: "button", title, onclick: () => pick(key) }, content)));
    const sync = key => Object.keys(buttons).forEach(k => {
      buttons[k].classList.toggle("is-active", k === String(key));
      buttons[k].setAttribute("aria-pressed", k === String(key));
    });
    return { node, buttons, sync };
  }

  // A check box with its label. sync(on) shows the state.
  function checkbox(content, change, title) {
    const box = el("input", { type: "checkbox", onchange: () => change(box.checked) });
    const node = el("label.yr-check", { title }, [box].concat(content));
    return { node, sync: on => { box.checked = on; node.classList.toggle("is-checked", on); } };
  }

  // Runs a drawing at most once per frame.
  function onFrame(draw) {
    let waiting = false;
    return () => {
      if (waiting) return;
      waiting = true;
      requestAnimationFrame(() => { waiting = false; draw(); });
    };
  }

  /* ---- numbers as text ---- */

  const grouped = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });
  const countText = v => grouped.format(Math.round(v));
  const short = v => String(+v.toPrecision(6));                                // 0.7, 250, 1.4442: enough for edges and masses

  // Few digits, so that columns of very different yields stay readable.
  function yieldText(v) {
    const a = Math.abs(v), sign = v < 0 ? "-" : "";
    if (a < TINY) return "0";
    if (a < 0.001) return v < 0 ? ">-0.001" : "<0.001";
    if (a < 100) return sign + a.toFixed(a < 0.1 ? 3 : a < 10 ? 2 : 1);
    return sign + countText(a);
  }
  function ratioText(v) {
    if (v === Infinity) return "∞";
    return !(Math.abs(v) >= TINY) ? "—" : Math.abs(v) >= 100 ? v.toFixed(1) : yieldText(v);
  }
  const effectiveText = v => v < TINY ? "0" : v < 0.01 ? "<0.01" : v < 10 ? v.toFixed(v < 1 ? 2 : 1) : countText(v);
  // A signal is excluded where r is below 1, so r close to 1 gets the digits that show its side.
  function limitText(r) {
    if (r === null) return "—";
    if (r < 0.01) return "<0.01";
    if (r >= 10) return r < 100 ? r.toFixed(1) : countText(r);
    return r.toFixed([2, 3, 4, 5].find(digits => +r.toFixed(digits) !== 1) || 2);
  }
  const titleParts = title => title.match(/^(.*?)(?:\s*\[(.*)\])?$/s).slice(1);       // "m_parent [GeV]" → "m_parent", "GeV"
  // A share of nothing or of a negative sum has no meaning.
  const percent = (part, whole, digits) => whole > TINY ? (100 * part / whole).toFixed(digits) + "%" : "—";
  const withError = (v, e2) => yieldText(v) + (e2 > 1e-8 ? " ± " + yieldText(Math.sqrt(e2)) : "");

  const tickText = v => Math.abs(v) >= 1000 ? short(v / 1000) + "k" : short(v);
  // Numbers inside the cells of the 2D map.
  function mapText(v) {
    if (now.quantity === "raw") return countText(v);
    if (v < 0) return v > -0.005 ? ">-0.01" : "-" + mapText(-v);
    if (v < 0.005) return v ? "<0.01" : "0";
    return v >= 1000 ? (v / 1000).toFixed(1) + "k" : v.toFixed(v < 0.1 ? 2 : v < 10 ? 1 : 0);
  }
  const raised = c => "⁻⁰¹²³⁴⁵⁶⁷⁸⁹"["-0123456789".indexOf(c)];
  const powerText = n => n === 0 ? "1" : n === 1 ? "10" : "10" + [...String(n)].map(raised).join("");

  /* ---- colours ---- */

  const WHITE = [255, 255, 255], NIGHT = [23, 33, 50];
  const isDark = () => state.theme === "slate";
  const canvasColors = () => {
    const i = Object.keys(THEMES).indexOf(state.theme);
    return Object.fromEntries(Object.entries(CANVAS_COLORS).map(([name, list]) => [name, list[i]]));
  };
  const rgb = hex => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16));
  const css = (c, alpha = 1) => `rgba(${c.map(Math.round).join(",")},${alpha})`;
  const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
  const shade = (c, factor) => c.map(v => clamp(v * factor, 0, 255));
  const brightness = c => 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
  function ramp(stops, t) {
    const x = clamp(t, 0, 1) * (stops.length - 1), i = Math.min(stops.length - 2, Math.floor(x));
    return mix(stops[i], stops[i + 1], x - i);
  }

  // All shades made from one colour: text accent, soft background, border, bar and map ramps.
  function shadesOf(hex, dark) {
    if (hex.toUpperCase() === "#D94E28") return dark ? ORANGE.dark : ORANGE.light;
    const c = rgb(hex), accent = dark ? mix(c, WHITE, 0.28) : c;
    return dark ? {
      accent, soft: css(accent, 0.16), border: css(accent, 0.46),
      bars: [mix(c, WHITE, 0.36), mix(c, WHITE, 0.10), shade(c, 0.80)],
      map: [NIGHT, mix(NIGHT, c, 0.5), c, mix(c, WHITE, 0.34), mix(c, WHITE, 0.72)]
    } : {
      accent, soft: css(mix(c, WHITE, 0.90)), border: css(mix(c, WHITE, 0.55)),
      bars: [mix(c, WHITE, 0.50), c, shade(c, 0.72)],
      map: [mix(c, WHITE, 0.94), mix(c, WHITE, 0.72), mix(c, WHITE, 0.38), c, shade(c, 0.60)]
    };
  }
  // The default signal colour has hand-picked ramps: mixing orange with white alone looks washed out.
  const ORANGE = {
    light: {
      accent: [217, 78, 40], soft: "rgb(251,237,234)", border: "rgb(238,177,160)",
      bars: [[246, 168, 134], [228, 82, 38], [182, 32, 18]],
      map: [[255, 250, 247], [254, 216, 192], [246, 144, 96], [224, 72, 34], [154, 20, 18]]
    },
    dark: {
      accent: [251, 113, 69], soft: "rgba(251,113,69,.15)", border: "rgba(251,113,69,.44)",
      bars: [[246, 150, 112], [244, 96, 52], [226, 52, 34]],
      map: [NIGHT, [120, 44, 32], [210, 80, 38], [248, 142, 70], [254, 222, 144]]
    }
  };
  const BLUE_MAP = {
    light: [[248, 251, 255], [208, 228, 246], [118, 173, 218], [48, 109, 170], [18, 52, 102]],
    dark: [NIGHT, [34, 70, 112], [56, 132, 190], [100, 194, 228], [202, 242, 255]]
  };
  const signalColor = () => state.signal < 0 ? "#D94E28" : model.signals[state.signal].color;
  const signalShades = () => shadesOf(signalColor(), isDark());

  // The dark theme lifts dark run and process colours to one brightness, or their lines would vanish.
  function lineColor(hex) {
    const c = rgb(hex), light = brightness(c), wanted = 165, pale = [226, 232, 240];
    return css(isDark() && light < wanted ? mix(c, pale, (wanted - light) / (brightness(pale) - light)) : c);
  }
  /* ---- which bins are shown, and in which rows and columns ---- */

  const splitDims = () => model.view.split.map(model.dim);
  const positions = (dim, bins) => [...new Set(bins.map(b => dim.at[b.idx]))].sort((a, b) => a - b);
  const axisTitle = dim => dim.label + (dim.unit ? " [" + dim.unit + "]" : "");
  const indices = bins => bins.map(b => b.idx);

  // "OS ee", or "R 0.7–0.75": a range says little without its name. -1 means that the bin does not cut on it.
  function valueText(dim, position, name = dim.short) {
    if (position < 0) return "any " + name;
    return dim.ranges ? name + " " + dim.values[position] : dim.values[position];
  }
  // The same for places where the full range does not fit: "R 0.7", or "0.7–0.75" where two of the ranges start at 0.7.
  function lowTexts(dim, shown) {
    if (!dim.ranges) return shown.map(p => valueText(dim, p));
    const texts = shown.map(p => {
      const [low, high] = dim.ranges[p] || [];
      return p < 0 ? valueText(dim, p) : dim.short + " " + (low === null ? "<" + short(high) : short(low));
    });
    return new Set(texts).size === texts.length ? texts : shown.map((p, i) => dim.values[p] || texts[i]);
  }
  const cutNames = (dims, bin) => dims.map(dim => valueText(dim, dim.at[bin.idx]));

  function visibleBins() {
    const main = model.bins.filter(b => !b.control);
    return state.controls || !main.length ? model.bins : main;
  }
  const inSlice = (slice, bin) => slice.want.every(([dim, position]) => dim.at[bin.idx] === position);

  // Two slices can have the same label, "SR low" + "ee" and "SR" + "low ee". The key tells them apart.
  const sliceKey = want => want.map(([dim, position]) => dim.idx + "=" + position).sort().join();

  // The parts one can step through: each combination of the split dimensions, "All <second value>", then everything.
  function slicesOf(bins) {
    const split = splitDims(), slices = [], seen = new Set();
    const add = (label, want, group = "Combined") => {
      const key = sliceKey(want);
      if (!seen.has(key)) slices.push({ key, label, want, group });
      seen.add(key);
    };
    if (state.start) add(state.start.label, state.start.want, "Start");
    if (split.length) for (const b of [...bins].sort(byPositions(split))) {
      add(cutNames(split, b).join(" "), split.map(dim => [dim, dim.at[b.idx]]), cutNames(split, b)[0]);
    }
    if (split.length === 2 && split.every(dim => positions(dim, bins).length > 1)) {
      for (const p of positions(split[1], bins)) add("All " + valueText(split[1], p), [[split[1], p]]);
    }
    if (slices.length !== 1) add(bins.length < model.bins.length ? "All main bins" : "All bins", []);
    return slices;
  }

  // Bins in the order of the declared values, dimension by dimension.
  function byPositions(dims) {
    return (a, b) => {
      for (const dim of dims) if (dim.at[a.idx] !== dim.at[b.idx]) return dim.at[a.idx] - dim.at[b.idx];
      return a.idx - b.idx;
    };
  }
  function groupBy(list, key) {
    const groups = new Map();
    for (const item of list) {
      const k = key(item);
      if (!groups.has(k)) groups.set(k, []);
      groups.get(k).push(item);
    }
    return groups;
  }

  // Rows and columns offer the dimensions that the slice buttons do not step through.
  function axisDims() {
    const { split, rows, columns } = model.view;
    const free = model.dims.filter(dim => !split.includes(dim.key) || dim.key === rows || dim.key === columns);
    return free.length ? free : model.dims;
  }

  /* A grid has rows { key, label, bins }, blocks { key, label, low, from, n, bins: [bins of each row] } and columns
     { block, lines, bins: [one bin or -1 per row] }. A cell never holds more than one bin, so a 3D bar is always one bin. */
  function gridOf(bins) {
    const rows = model.dim(state.rows), columns = model.dim(state.columns);
    const grid = columns ? dimensionGrid(bins, rows, columns)
      : axisDims().length > 1 ? compactGrid(bins)
      : dimensionGrid(bins, null, rows);                                               // a single dimension: its values side by side
    grid.place = new Map();
    grid.cols.forEach((col, c) => col.bins.forEach((bin, r) => { if (bin >= 0) grid.place.set(bin, [r, c]); }));
    return grid;
  }

  function dimensionGrid(bins, rowDim, colDim) {
    const split = splitDims().filter(dim => dim !== rowDim && dim !== colDim);
    const mixed = split.filter(dim => positions(dim, bins).length > 1);                // several regions: rows are grouped by them
    const rowDims = [...mixed, rowDim].filter(Boolean);
    const inner = model.dims.filter(dim => ![rowDim, colDim, ...split].includes(dim)); // the cuts within one block

    const sorted = [...bins].sort(byPositions([...rowDims, colDim, ...inner]));
    const byRow = [...groupBy(sorted, cutKey(rowDims))];
    const rows = byRow.map(([key, list]) => ({ key, label: cutNames(rowDims, list[0]).join(" ") || now.slice.label, bins: indices(list) }));
    const blocks = [], cols = [], shown = positions(colDim, bins), lows = lowTexts(colDim, shown);
    shown.forEach((p, i) => {
      const lists = byRow.map(([, list]) => list.filter(b => colDim.at[b.idx] === p));
      const label = valueText(colDim, p), columns = columnsOf(lists, inner), n = columns.length;
      blocks.push({ key: colDim.key + "=" + p, label, low: lows[i], from: cols.length, n, bins: lists.map(indices) });
      if (n === 1) columns[0].lines = [label];
      for (const { lines, bins: list } of columns) cols.push({ block: i, lines, bins: list.map(b => b ? b.idx : -1) });
    });
    return {
      rows, blocks, cols, compact: false, name: [rowDim, colDim].filter(Boolean).map(dim => dim.label).join(" × "),
      rowTitle: [...mixed.map(dim => dim.label), rowDim && axisTitle(rowDim)].filter(Boolean).join(" / "), colTitle: axisTitle(colDim)
    };
  }
  const cutKey = dims => b => dims.map(dim => dim.at[b.idx]).join("|");

  // The columns of one block. Equal cuts stand below each other, unless most cells would stay empty or a row has the
  // same cuts twice: then the bins are only numbered. `lists` holds the bins of each row.
  function columnsOf(lists, inner) {
    const cuts = cutKey(inner), most = Math.max(...lists.map(list => list.length));
    const byCuts = groupBy(lists.flat().sort(byPositions(inner)), cuts), rows = lists.map(list => new Map(list.map(b => [cuts(b), b])));
    const isFull = byCuts.size <= Math.max(1.45 * most, most + 4), isUnique = lists.every((list, r) => rows[r].size === list.length);
    if (!isFull || !isUnique) return range(most).map(k => ({ lines: ["#" + (k + 1)], bins: lists.map(list => list[k]) }));
    return [...byCuts].map(([key, [first]]) => ({
      lines: cutNames(inner.filter(dim => dim.at[first.idx] >= 0), first), bins: rows.map(row => row.get(key))
    }));
  }

  // All bins in a nearly square grid without gaps, for a look at many bins at once.
  function compactGrid(bins) {
    const first = [state.rows, ...model.view.split].map(model.dim);
    const sorted = indices([...bins].sort(byPositions([...first, ...model.dims])));
    const width = Math.max(1, Math.ceil(Math.sqrt(1.25 * bins.length)));
    const rows = range(Math.ceil(bins.length / width)).map(r => (
      { key: "#" + r, label: String(r + 1), bins: sorted.slice(r * width, (r + 1) * width) }));
    const cols = range(width).map(c => ({ block: c, lines: [String(c + 1)], bins: rows.map(row => row.bins[c] ?? -1) }));
    const blocks = cols.map(({ lines: [label], bins: list }, c) => (
      { key: "#" + c, label, low: label, from: c, n: 1, bins: list.map(b => b < 0 ? [] : [b]) }));
    return { rows, blocks, cols, compact: true, name: "Compact Grid", rowTitle: "Row", colTitle: "Column" };
  }

  /* ---- the numbers of the active run ---- */

  // The sum of some bins in one table. Cells, blocks, rows and badges all come from here, so they always agree.
  function add(table, bins) {
    let y = 0, raw = 0, e2 = 0;
    for (const b of bins) { y += table.y[b]; raw += table.raw[b]; e2 += table.e2[b]; }
    return { y, raw, e2 };
  }
  function merged(tables) {
    const n = model.bins.length, out = { y: new Float64Array(n), raw: new Float64Array(n), e2: new Float64Array(n) };
    for (const t of tables) for (let b = 0; b < n; b++) { out.y[b] += t.y[b]; out.raw[b] += t.raw[b]; out.e2[b] += t.e2[b]; }
    return out;
  }
  // Without background a ratio is infinite, over a negative one it has no meaning.
  const ratio = (s, b) => b > 1e-12 ? s / b : b < -1e-12 ? NaN : s > 1e-12 ? Infinity : 0;
  const rootRatio = (s, b) => ratio(s, b > 0 ? Math.sqrt(b) : b);
  const effective = sum => sum.e2 > 0 ? sum.y * sum.y / sum.e2 : 0;
  // Yields can add up to zero although there are events. This is written as 0, no events as "—" or an empty cell.
  const isZeroSum = (table, bins) => Math.abs(add(table, bins).y) < TINY && bins.some(b => table.raw[b] || table.e2[b]);
  const isRatio = () => !!QUANTITIES[now.quantity].ratio;

  // The chosen quantity of a sum. `below` is the background it is divided by when the quantity is a ratio.
  function amount(sum, below) {
    switch (now.quantity) {
      case "raw": return sum.raw;
      case "effective": return effective(sum);
      case "sb": return ratio(sum.y, below.y);
      case "ssb": return rootRatio(sum.y, below.y);
      default: return sum.y;
    }
  }
  const signalAmount = bins => amount(add(now.signal, bins), add(now.total, bins));
  // Ratios have no background of their own: next to them the plots show the yield.
  const backgroundAmount = (table, bins) => isRatio() ? add(table, bins).y : amount(add(table, bins));
  const aboveMinimum = v => now.quantity === "weighted" && state.minYield > 0 && v < state.minYield ? 0 : v;
  function amountText(v, quantity = now.quantity) {
    if (quantity === "raw") return countText(v);
    if (quantity === "effective") return effectiveText(v);
    return QUANTITIES[quantity].ratio ? ratioText(v) : yieldText(v);
  }

  const broken = {};             // run -> "yields" or "shapes" when its data could not be read
  const hasSignals = () => model.signals.length > 0;
  const hasFakes = () => model.sources.some(source => source.fake);

  function measure() {
    const run = model.runs[state.run], eraOn = run.eras.map(era => !state.erasOff.has(era.key));
    now = { run, eraOn, allEras: eraOn.every(Boolean), eraText: model.eraText(run.idx, eraOn) };
    now.available = { weighted: true, raw: run.hasRaw, effective: run.hasError, sb: hasSignals(), ssb: hasSignals() && state.ratioToRoot };
    now.quantity = now.available[state.quantity] ? state.quantity : "weighted";
    measureBackground();
    measureSignal();
    chooseBins();
    findPeaks();
  }

  function measureBackground() {
    const background = model.background(now.run.idx, now.eraOn), bySource = state.partition === "source";
    const tables = bySource ? background.sources : background.processes;
    now.parts = (bySource ? model.sources : model.processes).map((part, i) => (
      { ...part, on: !state.partsOff.has(part.key), table: tables[i] }));
    now.on = now.parts.filter(part => part.on);
    const complete = now.on.length === now.parts.length;
    now.total = complete ? background.total : merged(now.on.map(part => part.table));

    // the share of the sources marked as fake is known only if the sources add up to the shown total
    now.fake = !hasFakes() ? null
      : bySource ? merged(now.on.filter(part => part.fake).map(part => part.table))
      : complete ? merged(background.sources.filter((_, i) => model.sources[i].fake)) : null;
  }

  // now.gap says why the signal has no numbers. They are never shown as zero.
  function measureSignal() {
    const { run, eraOn } = now;
    now.gap = !hasSignals() ? "no signal"
      : !run.hasSignals || run.lacks[state.signal] ? "not in this run"
      : broken[run.idx] === "yields" ? "damaged data"
      : model.isLoaded(run.idx) ? "" : "…";
    now.signal = now.gap ? null : model.signal(run.idx, state.signal, eraOn);
    now.quiet = now.signal ? now.signal.emptyEras.filter(e => eraOn[e]).map(e => run.eras[e].label) : [];
  }

  function chooseBins() {
    const visible = visibleBins();
    now.slices = slicesOf(visible);
    now.slice = now.slices.find(slice => slice.key === state.slice) || now.slices[0];
    state.slice = now.slice.key;
    const bins = visible.filter(bin => inSlice(now.slice, bin));
    now.bins = indices(bins);
    now.grid = gridOf(bins);
    if (!now.grid.place.has(state.pin)) state.pin = -1;
    if (!now.grid.place.has(state.hover)) state.hover = -1;
  }

  // The value of every bin for the colours, and the bins that the jump buttons go to.
  function findPeaks() {
    const { bins, signal, total: back } = now, finite = v => isFinite(v) ? v : 0;
    const values = value => new Map(bins.map(b => [b, finite(aboveMinimum(value(b)))]));
    now.value = {
      background: values(b => backgroundAmount(back, [b])),
      signal: values(b => signal ? signalAmount([b]) : 0)
    };
    const largest = side => Math.max(0, ...now.value[side].values());
    now.max = { background: largest("background"), signal: largest("signal") };
    const peak = value => signal ? argMax(bins, b => finite(value(b))) : -1;
    now.peak = {
      background: argMax(bins, b => now.value.background.get(b)),
      signal: peak(b => isRatio() ? signal.y[b] : now.value.signal.get(b)),
      sb: peak(b => ratio(signal.y[b], back.y[b])),
      ssb: peak(b => rootRatio(signal.y[b], back.y[b]))
    };
    now.empty = now.run.hasRaw ? bins.filter(b => !back.raw[b]) : [];
    now.bare = signal ? bins.filter(b => signal.y[b] > TINY && !(back.y[b] > 1e-12)).length : 0;
  }
  const bareNote = () => now.bare ? " · " + plural(now.bare, "bin") + " with signal but without background left out" : "";
  /* ---- canvas helpers ---- */

  // Sizes a canvas for the screen's pixel ratio, clears it and returns a context that counts in CSS pixels.
  function prepare(canvas, width, height, scale = Math.min(window.devicePixelRatio || 1, 2.5)) {
    const w = Math.round(width * scale), h = Math.round(height * scale);
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
    const ctx = canvas.getContext("2d");
    ctx.setTransform(scale, 0, 0, scale, 0, 0);
    ctx.clearRect(0, 0, width, height);
    return ctx;
  }

  const FONT = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
  const font = (size, weight = 500, italic = false) => `${italic ? "italic " : ""}${weight} ${size}px ${FONT}`;
  function textWidth(ctx, text, face) {
    ctx.font = face;
    return ctx.measureText(text).width;
  }

  // Writes one line. `room` is the width it may take: longer text ends in "…".
  function write(ctx, text, x, y, { color, size = 10.5, weight = 500, italic, align = "left", base = "middle", room } = {}) {
    ctx.font = font(size, weight, italic);
    ctx.fillStyle = color;
    ctx.textAlign = align;
    ctx.textBaseline = base;
    ctx.fillText(room === undefined ? text : fitted(ctx, text, room), x, y);
  }
  function fitted(ctx, text, room) {
    if (ctx.measureText(text).width <= room) return text;
    let n = text.length;
    while (n && ctx.measureText(text.slice(0, n) + "…").width > room) n--;
    return n ? text.slice(0, n) + "…" : "";
  }
  // Text along a line at angle `turn`, centred on the point.
  function writeTurned(ctx, text, x, y, turn, style) {
    ctx.save();
    ctx.translate(x, y);
    ctx.rotate(turn);
    write(ctx, text, 0, 0, { align: "center", ...style });
    ctx.restore();
  }

  function path(ctx, points, closed) {
    ctx.beginPath();
    points.forEach(([x, y], i) => i ? ctx.lineTo(x, y) : ctx.moveTo(x, y));
    if (closed) ctx.closePath();
  }
  function paint(ctx, fill, stroke, width) {
    if (fill) { ctx.fillStyle = fill; ctx.fill(); }
    if (stroke) { ctx.strokeStyle = stroke; ctx.lineWidth = width; ctx.stroke(); }
  }
  function shape(ctx, points, fill, stroke, width) {
    path(ctx, points, true);
    paint(ctx, fill, stroke, width);
  }
  function line(ctx, points, color, width, dash = []) {
    ctx.save();
    ctx.setLineDash(dash);
    path(ctx, points);
    paint(ctx, null, color, width);
    ctx.restore();
  }
  function dot(ctx, x, y, radius, fill, stroke, width) {
    ctx.beginPath();
    ctx.arc(x, y, radius, 0, 2 * Math.PI);
    paint(ctx, fill, stroke, width);
  }
  const rectangle = (x, y, w, h) => [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
  function rounded(ctx, x, y, w, h, r, fill, stroke) {
    const corners = rectangle(x, y, w, h);
    ctx.beginPath();
    ctx.moveTo(x + r, y);
    [1, 2, 3, 0].forEach(i => ctx.arcTo(...corners[i], ...corners[(i + 1) % 4], r));
    ctx.closePath();
    paint(ctx, fill, stroke, 1);
  }
  // Runs `draw` with everything outside the rectangle cut off.
  function clipped(ctx, x, y, w, h, draw) {
    ctx.save();
    path(ctx, rectangle(x, y, w, h), true);
    ctx.clip();
    draw();
    ctx.restore();
  }

  // Experiment, status and luminosity above a plot, the way figures of the field carry them. In a narrow plot all three
  // get smaller. If that is not enough the status is cut: the luminosity belongs to the numbers.
  function stamp(ctx, left, right, y, color, dim, size = 13, eraText = now.eraText) {
    const experiment = now.run.experiment || "", status = experiment && now.run.status || "";
    const styles = [
      { color, size, weight: 700 }, { color: dim, size: size - 1.5, italic: true }, { color: dim, size: 11.5, weight: 600 }];
    const widths = [experiment, status, eraText].map((text, i) => {
      const { size, weight, italic } = styles[i];
      return textWidth(ctx, text, font(size, weight, italic));
    });
    const scale = clamp((right - left) / (total(widths) + 20), 0.7, 1);
    const [first, second, third] = styles.map(style => ({ ...style, size: style.size * scale, base: "alphabetic" }));
    write(ctx, eraText, right, y, { ...third, align: "right", room: right - left });
    const end = right - ctx.measureText(eraText).width - 10;
    write(ctx, experiment, left, y, first);
    const x = left + ctx.measureText(experiment).width + 5;
    write(ctx, status, x, y, { ...second, room: end - x });
  }

  // 1, 2, 2.5 or 5 times a power of ten, at least `v`.
  function niceStep(v) {
    const power = 10 ** Math.floor(Math.log10(v));
    return power * [1, 2, 2.5, 5, 10].find(step => v / power <= step * 1.0001);
  }
  // Multiples of `step` between low and high. Rounding keeps 0.30000000000000004 off the axis.
  function ticksBetween(low, high, step) {
    const first = Math.ceil(low / step - 1e-6), count = Math.floor(high / step + 1e-6) - first + 1;
    return range(Math.max(0, count)).map(i => +((first + i) * step).toPrecision(10));
  }

  /* ---- what the 3D bars and the 2D map share ---- */

  // The vertical scale: ticks, and map(v) from 0 at the floor to 1 at the top.
  function valueScale(max) {
    const v = max > 0 ? max : 1;
    if (state.logZ) return logScale(v);
    const power = 10 ** Math.floor(Math.log10(v * 1.05)), steps = [1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10];
    const top = power * steps.find(step => v * 1.05 / power <= step * 0.999 || step === 10);
    return { ticks: ticksBetween(0, top, niceStep(top / 5)), map: y => clamp(y / top, 0, 1) };
  }
  // log(1 + v) instead of log(v), so that zero stays on the scale.
  function logScale(v) {
    const top = Math.max(v * 1.15, 0.5), map = y => clamp(Math.log10(1 + Math.max(0, y)) / Math.log10(1 + top), 0, 1);
    const ticks = [0];
    for (let power = 0.1; power <= top; power *= 10) {
      for (const tick of [power, 2 * power, 5 * power]) {
        if (tick <= top * 1.02 && map(tick) - map(ticks[ticks.length - 1]) >= 0.14) ticks.push(tick);
      }
    }
    return { ticks, map };
  }
  // The scale of one side. "Share scale" gives both sides the larger maximum, except for ratios.
  function scaleOf(side) {
    const only = state.mode === "2d" && highlighted();
    const max = { signal: now.max.signal, background: only ? Math.max(...now.bins.map(bin => shareOf(only, bin))) : now.max.background };
    return valueScale(state.matchZ && !isRatio() ? Math.max(max.signal, max.background) : max[side]);
  }
  function valueTitle(side) {
    return (side === "background" && isRatio() ? "B (Yield)" : QUANTITIES[now.quantity].axis) + (state.logZ ? " (log)" : "");
  }

  // The parts of one background bar: positive ones, scaled so that the bar ends at the true total.
  function stackOf(bin) {
    const height = now.value.background.get(bin), column = now.quantity === "raw" ? "raw" : "y";
    const parts = now.on.map(part => ({ part, v: part.table[column][bin] })).filter(q => q.v > 0);
    const scale = height / total(parts.map(q => q.v));
    return height > 0 ? parts.map(q => ({ part: q.part, v: q.v * scale })) : [];
  }
  const shareOf = (key, bin) => (stackOf(bin).find(q => q.part.key === key) || { v: 0 }).v;
  const highlighted = () => now.on.some(part => part.key === state.part) ? state.part : null;
  // A bin without any raw background event, where the raw counts are shown.
  const isAlarm = (side, bin) => side === "background" && now.quantity === "raw" && !now.total.raw[bin];

  // Splits `span` into n equal slots with a gap before each slot in `breaks`.
  function slots(n, start, span, breaks, gap) {
    const size = (span - breaks.length * gap) / n, from = [], gaps = [];
    let x = start;
    for (let i = 0; i < n; i++) {
      if (breaks.includes(i)) { gaps.push(x + gap / 2); x += gap; }
      from.push(x);
      x += size;
    }
    return { size, from, gaps };
  }
  const columnBreaks = grid => grid.compact ? [] : grid.blocks.slice(1).map(block => block.from);
  const rowBreaks = grid => grid.compact ? [] : range(grid.rows.length).slice(1);

  // Labels along the columns: one per block where blocks hold several columns, else one per column.
  function columnLabels(grid) {
    const { blocks, cols } = grid;
    if (cols.length > blocks.length && blocks.length > 1 && blocks.length < 15) {
      return blocks.map(b => ({ first: b.from, last: b.from + b.n - 1, text: b.label, low: b.low }));
    }
    return cols.map((col, c) => {
      const block = blocks[col.block], text = col.lines.join(" · ");
      return { first: c, last: c, text, low: block.n === 1 ? block.low : text };
    });
  }

  // What the mouse does. A page without signals has only one panel and needs only the first text.
  const HINTS = {
    "3d": {
      first: "Drag orbit · Shift+drag pan · Scroll zoom · Click bin to inspect",
      second: "Lockstep synced · Click legend pill to highlight"
    },
    "2d": { first: "Hover cell to sync · Click bin to inspect", second: "Synchronized 2D view · Click legend pill to highlight" }
  };
  const gapMessage = () => now.gap === "…" ? "Loading the signal …" : model.signals[state.signal].label + ": " + now.gap;

  // One panel of the 3D or 2D view. Returns the areas of the bins for the mouse, the topmost last.
  function drawPanel(ctx, W, H, side, live) {
    const c = canvasColors(), view = state.mode === "2d" ? "2d" : "3d", left = side === "signal";
    const message = !now.bins.length ? "No bins in this part." : left && now.gap ? gapMessage() : "";
    let areas = [];
    shape(ctx, rectangle(0, 0, W, H), c.bg);
    if (message) write(ctx, message, W / 2, H / 2, { color: c.message, size: 13, align: "center", room: W - 40 });
    else areas = (view === "2d" ? draw2D : draw3D)(ctx, W, H, side, scaleOf(side), c, live);
    stamp(ctx, 14, W - 14, 24, c.title, c.tick);
    if (live) {
      const { first, second } = HINTS[view], isFirst = left || !hasSignals();
      const style = { color: c.hint, size: 10, align: isFirst ? "left" : "right", base: "bottom", room: W - 24 };
      write(ctx, isFirst ? first : second, isFirst ? 12 : W - 12, H - 7, style);
    }
    return areas;
  }

  function inside(points, x, y) {
    let side = 0;
    for (let i = 0; i < points.length; i++) {
      const [x1, y1] = points[i], [x2, y2] = points[(i + 1) % points.length];
      const cross = (x2 - x1) * (y - y1) - (y2 - y1) * (x - x1);
      if (Math.abs(cross) < 1e-6) continue;
      if (side && Math.sign(cross) !== side) return false;
      side = Math.sign(cross);
    }
    return true;
  }
  function binAt(areas, x, y) {
    for (let i = areas.length - 1; i >= 0; i--) if (areas[i].shapes.some(points => inside(points, x, y))) return areas[i].bin;
    return -1;
  }

  /* ---- 3D bars ---- */

  // The box in its own units: wide grids get a wide floor, but never a strip.
  function boxOf(grid) {
    const nx = grid.cols.length, ny = grid.rows.length, aspect = clamp((nx / ny) ** 0.45, 0.54, 1.88);
    const width = 2.24 * Math.sqrt(aspect), depth = 2.24 / Math.sqrt(aspect);
    const axis = (n, span, breaks, share, most) => {
      const gap = breaks.length ? Math.min(share * span / breaks.length, most * span / n) : 0;
      return slots(n, -span / 2, span, breaks, gap);
    };
    const xs = axis(nx, width, columnBreaks(grid), 0.14, 0.42), ys = axis(ny, depth, rowBreaks(grid), 0.22, 0.48);
    const fill = nx * ny > 260 ? 0.88 : nx * ny > 45 ? 0.84 : 0.78;
    const side = (a, b) => Math.min(a * fill, Math.max(b * 2.35, a * 0.48));           // no wafers when cells are long and thin
    return {
      x: width / 2, y: depth / 2, z: 1.48, xs, barX: side(xs.size, ys.size), barY: side(ys.size, xs.size),
      // the first row is at the back, as in the table
      ys: { size: ys.size, from: ys.from.map(y => -y - ys.size), gaps: ys.gaps.map(y => -y) }
    };
  }

  // Orthographic projection: at(x, y, z) in box units gives a point on the canvas. toX and toY are the sides that
  // face the viewer.
  function projection(W, H, box, live) {
    const { yaw, pitch, zoom, panX, panY } = state.camera;
    const cosP = Math.cos(pitch), sinP = Math.sin(pitch), cosA = Math.cos(yaw), sinA = Math.sin(yaw);
    const w = Math.max(120, W - 108), h = Math.max(120, H - 26 - (live && W < 500 ? 58 : 52)), half = Math.hypot(box.x, box.y);
    const scale = zoom * Math.min(w / (1.98 * half), h / (2 * half * Math.max(0.24, sinP) + box.z * cosP));
    const x0 = 54 + w / 2 + panX, y0 = 26 + h / 2 + panY;
    const at = (x, y, z = 0) => [
      x0 + (cosA * y - sinA * x) * scale,
      y0 + (sinP * (cosA * x + sinA * y) - cosP * (z - box.z / 2)) * scale
    ];
    return { at, scale, cosA, sinA, toX: cosA >= 0 ? 1 : -1, toY: sinA >= 0 ? 1 : -1 };
  }

  function draw3D(ctx, W, H, side, scale, c, live) {
    const grid = now.grid, box = boxOf(grid), view = projection(W, H, box, live);
    drawFloor(ctx, grid, box, view, c);
    drawWalls(ctx, box, view, scale, c, valueTitle(side));
    drawFloorLabels(ctx, W, H, grid, box, view, c, live);
    return drawBars(ctx, grid, box, view, scale, c, side);
  }

  function drawFloor(ctx, grid, { x, y, xs, ys }, { at, scale }, c) {
    const acrossX = (v, color, width) => line(ctx, [at(v, -y), at(v, y)], color, width);
    const acrossY = (v, color, width) => line(ctx, [at(-x, v), at(x, v)], color, width);
    shape(ctx, [at(-x, -y), at(x, -y), at(x, y), at(-x, y)], c.floor);
    if (!grid.compact) ys.from.forEach((low, r) => {
      const high = low + ys.size;
      if (r % 2) shape(ctx, [at(-x, low), at(x, low), at(x, high), at(-x, high)], c.floorAlt);
    });
    if (xs.size * scale >= 6 && grid.cols.length <= 48) xs.from.slice(1).forEach(v => acrossX(v, c.floorGrid, 0.7));
    if (ys.size * scale >= 6 && grid.rows.length <= 48) ys.from.slice(0, -1).forEach(v => acrossY(v, c.floorGrid, 0.7));
    xs.gaps.forEach(v => acrossX(v, c.gutter, 0.9));
    ys.gaps.forEach(v => acrossY(v, c.gutter, 0.9));
  }

  // The two walls at the back with the value axis at their outer left corner.
  function drawWalls(ctx, { x, y, z, xs, ys }, { at, toX, toY }, scale, c, title) {
    const backX = -toX * x, backY = -toY * y, left = [backX, -backY], corner = [backX, backY], right = [-backX, backY];
    const around = height => [left, corner, right].map(p => at(...p, height));
    const wall = (p, q, color) => shape(ctx, [at(...p), at(...q), at(...q, z), at(...p, z)], color);
    wall(left, corner, c.wallX);
    wall(corner, right, c.wallY);
    xs.gaps.forEach(v => line(ctx, [at(v, backY), at(v, backY, z)], c.wallGutter, 0.75));
    ys.gaps.forEach(v => line(ctx, [at(backX, v), at(backX, v, z)], c.wallGutter, 0.75));
    scale.ticks.forEach(tick => line(ctx, around(scale.map(tick) * z), c.wallGrid, 0.8));
    [left, corner, right].forEach(p => line(ctx, [at(...p), at(...p, z)], c.axis, 1.05));
    line(ctx, around(z), c.axis, 1.05);
    shape(ctx, [at(-x, -y), at(x, -y), at(x, y), at(-x, y)], null, c.axis, 1.1);

    const edge = at(...left)[0] <= at(...right)[0] ? left : right, top = at(...edge, z);
    let last = Infinity;
    for (const tick of scale.ticks) {
      const [px, py] = at(...edge, scale.map(tick) * z);
      line(ctx, [[px, py], [px - 5, py]], c.axis, 1);
      if (last - py < 14) continue;
      write(ctx, tickText(tick), px - 8, py, { color: c.tick, align: "right" });
      last = py;
    }
    write(ctx, title, top[0] - 4, top[1] - 12, { color: c.title, weight: 600, align: "right", base: "bottom" });
  }

  function drawFloorLabels(ctx, W, H, grid, box, { at, toX, toY }, c, live) {
    const frontX = toX * box.x, frontY = toY * box.y, { xs, ys } = box;
    const middle = q => (xs.from[q.first] + xs.from[q.last] + xs.size) / 2;
    const columns = columnLabels(grid).map(q => ({ ...q, at: at(middle(q), frontY) }));
    const rows = grid.rows.map((row, r) => ({ text: row.label, low: row.label, at: at(frontX, ys.from[r] + ys.size / 2) }));
    edgeLabels(ctx, W, H, [at(-box.x, frontY), at(box.x, frontY)], at(0, 0), columns, grid.colTitle, c, live);
    edgeLabels(ctx, W, H, [at(frontX, -box.y), at(frontX, box.y)], at(0, 0), rows, grid.rowTitle, c, live);
  }

  // Ticks, labels and title along one edge of the floor, on the side away from `middle`.
  function edgeLabels(ctx, W, H, [p, q], middle, items, title, c, live) {
    const length = Math.hypot(q[0] - p[0], q[1] - p[1]), centre = [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2];
    if (length < 24) return;
    let nx = (p[1] - q[1]) / length, ny = (q[0] - p[0]) / length;                      // unit vector away from the floor
    if (nx * (centre[0] - middle[0]) + ny * (centre[1] - middle[1]) < 0) { nx = -nx; ny = -ny; }
    const align = Math.abs(nx) < 0.25 ? "center" : nx > 0 ? "left" : "right";
    const base = ny > 0.35 ? "top" : ny < -0.35 ? "bottom" : "middle";

    // the full text only where all of them have room
    ctx.font = font(10.5);
    const most = 0.3 * W, width = text => Math.min(most, ctx.measureText(text).width);
    const isFree = key => items.every(({ at: [x, y], [key]: text }, i) => {
      if (!i) return true;
      const before = items[i - 1], widths = [width(text), width(before[key])];
      const needed = align === "center" ? (widths[0] + widths[1]) / 2 : Math.max(...widths);
      return Math.abs(y - before.at[1]) >= 12 || Math.abs(x - before.at[0]) >= needed + 6;
    });
    const key = isFree("text") ? "text" : "low", labels = { widest: 0, bottom: 0 };
    let last = null;
    for (const { at: [x, y], [key]: text } of items) {
      if (last && items.length > 4 && Math.hypot(x - last[0], y - last[1]) < 34) continue;
      last = [x, y];
      const tx = x + nx * 8, room = align === "center" ? most : clamp(align === "left" ? W - tx - 3 : tx - 3, 30, most);
      line(ctx, [last, [x + nx * 5, y + ny * 5]], c.axis, 0.9);
      write(ctx, text, tx, y + ny * 8, { color: c.tick, align, base, room });
      labels.widest = Math.max(labels.widest, width(text));
      labels.bottom = Math.max(labels.bottom, y + ny * 8);
    }
    if (title) edgeTitle(ctx, W, H - (live ? 23 : 10), [p, q], centre, [nx, ny], labels, title, c);
  }

  // The title runs along the edge behind the labels. Near the border it slides along; without room it stands below them.
  function edgeTitle(ctx, W, H, [p, q], centre, [nx, ny], labels, title, c) {
    let turn = Math.atan2(q[1] - p[1], q[0] - p[0]);
    if (Math.abs(turn) > Math.PI / 2) turn -= Math.sign(turn) * Math.PI;
    const half = textWidth(ctx, title, font(10.5, 600)) / 2, style = { color: c.title, weight: 600 };
    const w = Math.abs(Math.cos(turn)) * half + 14, h = Math.abs(Math.sin(turn)) * half + 6, top = 36 + h;
    const beside = Math.abs(nx) > 0.25 ? labels.widest * Math.abs(nx) : 0;
    const distance = Math.max(26, 20 + beside + 12 * Math.abs(ny));
    const inX = x => clamp(x, w, Math.max(w, W - w)), inY = y => clamp(y, top, Math.max(top, H - h));
    const missing = (x, y) => distance - (x - centre[0]) * nx - (y - centre[1]) * ny;
    const x = inX(centre[0] + nx * distance), y = inY(centre[1] + ny * distance), lack = missing(x, y);
    const place = [[x, y], [inX(x + lack / nx), y], [x, inY(y + lack / ny)]].find(at => missing(...at) < 3);
    const align = nx > 0 ? "right" : "left";
    if (place) writeTurned(ctx, title, ...place, turn, style);
    else write(ctx, title, nx > 0 ? W - 14 : 14, Math.min(H - 6, labels.bottom + 20), { ...style, align, room: W - 28 });
  }

  // Draws all bars from the back to the front and returns their areas for the mouse.
  function drawBars(ctx, grid, box, view, scale, c, side) {
    const style = barStyle(box, view, c), areas = [], marks = [];
    const columns = range(grid.cols.length), rows = range(grid.rows.length);
    if (view.toX < 0) columns.reverse();
    if (view.toY > 0) rows.reverse();
    for (const col of columns) for (const row of rows) {
      const bin = grid.cols[col].bins[row];
      if (bin < 0) continue;
      const v = now.value[side].get(bin), top = v > 1e-12 ? Math.max(0.008, scale.map(v) * box.z) : 0;
      const bar = barFaces(box, view, col, row), rim = bin === state.pin ? "pin" : bin === state.hover ? "hover" : "";
      if (rim) shape(ctx, bar.cell, c[rim + "Fill"], c[rim], 1.4);
      if (top) paintBar(ctx, bar, barPieces(side, bin, top, scale, box), style);
      else paintTile(ctx, bar.lid(0), isAlarm(side, bin), style.smallest, c);
      if (rim && top) {
        shape(ctx, bar.lid(top), null, c[rim], 2.1);
        line(ctx, bar.edge(top), c[rim], 2.1);
      }
      if (rim) marks.push({ lid: bar.lid(top), centre: bar.centre(top), color: c[rim] });
      areas.push({ bin, shapes: top ? [bar.lid(top), bar.faceX(0, top), bar.faceY(0, top)] : [bar.lid(0)] });
    }
    // drawn last, so the marked bin can be found behind taller bars
    for (const { lid, centre, color } of marks) {
      line(ctx, [...lid, lid[0]], color, 1.6, [4, 3]);
      dot(ctx, ...centre, 3.2, color, c.bg, 1.2);
    }
    return areas;
  }

  // The corners of one bar between two heights: its lid and the two faces the viewer sees.
  function barFaces({ xs, ys, barX, barY }, { at, toX, toY }, col, row) {
    const left = xs.from[col], front = ys.from[row], x = left + xs.size / 2, y = front + ys.size / 2;
    const x0 = x - barX / 2, x1 = x + barX / 2, y0 = y - barY / 2, y1 = y + barY / 2, nearX = toX > 0 ? x1 : x0, nearY = toY > 0 ? y1 : y0;
    return {
      cell: [at(left, front), at(left + xs.size, front), at(left + xs.size, front + ys.size), at(left, front + ys.size)],
      lid: z => [at(x0, y0, z), at(x1, y0, z), at(x1, y1, z), at(x0, y1, z)],
      faceX: (a, b) => [at(nearX, y0, a), at(nearX, y1, a), at(nearX, y1, b), at(nearX, y0, b)],
      faceY: (a, b) => [at(x0, nearY, a), at(x1, nearY, a), at(x1, nearY, b), at(x0, nearY, b)],
      edge: z => [at(nearX, nearY), at(nearX, nearY, z)],
      centre: z => at(x, y, z)
    };
  }

  // Thin and faint outlines keep dense grids readable. The two faces get different shades.
  function barStyle(box, { scale, toX, toY, cosA, sinA }, c) {
    const smallest = Math.min(box.barX, box.barY) * scale;
    const [alpha, width] = smallest >= 8 ? [0.72, 0.85] : smallest >= 3.5 ? [0.48, 0.55] : [0.28, 0.35];
    return {
      smallest, width, edge: `rgba(${c.barEdge},${alpha})`, faintEdge: `rgba(${c.barEdge},${alpha * 0.42})`,
      shadeX: 0.78 + 0.10 * toX * sinA, shadeY: 0.78 - 0.10 * toY * cosA
    };
  }

  // What a bar consists of, from the floor up: { to: height, color, on }. While one part is highlighted the others are grey.
  function barPieces(side, bin, top, scale, box) {
    if (side === "signal") return [{ to: top, color: ramp(signalShades().bars, top / box.z), on: true }];
    const only = highlighted(), grey = isDark() ? [50, 63, 84] : [214, 222, 233];
    let sum = 0;
    const pieces = stackOf(bin).map(({ part, v }) => {
      const on = !only || part.key === only;
      return { to: scale.map(sum += v) * box.z, color: on ? rgb(part.color) : grey, on };
    });
    pieces[pieces.length - 1].to = top;
    return pieces;
  }

  function paintBar(ctx, bar, pieces, { edge, faintEdge, width, shadeX, shadeY }) {
    let from = 0;
    pieces.forEach(({ to, color, on }, i) => {
      const stroke = on ? edge : faintEdge;
      if (to - from > 1e-5) {
        shape(ctx, bar.faceX(from, to), css(shade(color, shadeX)), stroke, width);
        shape(ctx, bar.faceY(from, to), css(shade(color, shadeY)), stroke, width);
      }
      if (i === pieces.length - 1) shape(ctx, bar.lid(to), css(color), stroke, width);
      from = to;
    });
  }
  // An empty bin is a flat tile, red where no background event is left.
  function paintTile(ctx, tile, alarm, smallest, c) {
    if (alarm) shape(ctx, tile, c.alarmFill, c.alarm, 1.15);
    else shape(ctx, tile, c.emptyTile, smallest >= 4 ? c.emptyEdge : null, 0.55);
  }

  /* ---- 2D map ---- */

  function draw2D(ctx, W, H, side, scale, c) {
    const grid = now.grid, left = clamp(W * 0.16, 58, 118), top = 50;
    const w = Math.max(80, W - left - 66), h = Math.max(80, H - top - 72), area = { left, top, w, h };
    const spread = (n, start, span, breaks, most) => slots(n, start, span, breaks, Math.min(most, 0.1 * span / (breaks.length || 1)));
    const xs = spread(grid.cols.length, left, w, columnBreaks(grid), 5), ys = spread(grid.rows.length, top, h, rowBreaks(grid), 6);
    const only = side === "background" && now.on.find(part => part.key === highlighted());
    const blue = BLUE_MAP[isDark() ? "dark" : "light"];
    const stops = side === "signal" ? signalShades().map : only ? shadesOf(only.color, isDark()).map : blue;
    const table = only ? only.table : side === "signal" ? now.signal : now.total;
    const color = t => ramp(stops, 0.08 + 0.92 * t), value = only ? bin => shareOf(only.key, bin) : bin => now.value[side].get(bin);

    const areas = [];
    grid.cols.forEach((col, i) => col.bins.forEach((bin, r) => {
      const cell = [xs.from[i], ys.from[r], xs.size, ys.size];
      if (bin < 0) return shape(ctx, rectangle(...cell), c.floor);
      areas.push({ bin, shapes: [rectangle(...cell)] });
      const v = value(bin), hasNumber = Math.abs(v) > TINY || isZeroSum(table, [bin]);
      if (isAlarm(side, bin)) paintAlarmCell(ctx, ...cell, c);
      else paintMapCell(ctx, ...cell, v, hasNumber, color(scale.map(v)), c);
    }));
    for (const [bin, rim] of [[state.hover, c.hover], [state.pin, c.pin]]) {
      if (!grid.place.has(bin)) continue;
      const [r, i] = grid.place.get(bin);
      shape(ctx, rectangle(xs.from[i] + 1, ys.from[r] + 1, xs.size - 2, ys.size - 2), null, rim, 2.4);
    }
    shape(ctx, rectangle(left, top, w, h), null, c.axis, 1);
    drawMapLabels(ctx, H, grid, xs, ys, area, c);
    drawColorBar(ctx, W, area, scale, color, only ? only.label : valueTitle(side), c);
    return areas;
  }

  // Zero and negative sums have no colour, only a number, or a minus sign where the number has no room.
  function paintMapCell(ctx, x, y, w, h, v, hasNumber, fill, c) {
    shape(ctx, rectangle(x, y, w, h), v > 1e-12 ? css(fill) : c.emptyCell);
    shape(ctx, rectangle(x + 0.25, y + 0.25, w - 0.5, h - 0.5), null, c.cellEdge, w >= 10 ? 0.9 : 0.4);
    const hasRoom = w >= 34 && h >= 18, ink = v <= 1e-12 ? c.tick : brightness(fill) < 142 ? "#f8fafc" : "#0f172a";
    const text = hasRoom && hasNumber ? mapText(v) : v < -TINY ? "−" : "";
    write(ctx, text, x + w / 2, y + h / 2, { color: ink, size: 10, weight: 600, align: "center" });
  }
  function paintAlarmCell(ctx, x, y, w, h, c) {
    shape(ctx, rectangle(x + 0.5, y + 0.5, w - 1, h - 1), c.alarmFill, c.alarm, 1.1);
    if (w >= 14 && h >= 13) write(ctx, "0", x + w / 2, y + h / 2, { color: c.alarm, size: 10, weight: 700, align: "center" });
  }

  function drawMapLabels(ctx, H, grid, xs, ys, { left, top, w, h }, c) {
    let last = -Infinity;
    grid.rows.forEach((row, r) => {
      const y = ys.from[r] + ys.size / 2;
      if (y - last < 13) return;
      last = y;
      write(ctx, row.label, left - 7, y, { color: c.tick, align: "right", room: left - 12 });
    });

    const face = font(10.5), labels = columnLabels(grid).map(q => {
      const from = xs.from[q.first], to = xs.from[q.last] + xs.size;
      return { ...q, x: (from + to) / 2, room: to - from };
    });
    const key = labels.every(q => textWidth(ctx, q.text, face) <= q.room) ? "text" : "low";
    let end = -Infinity;
    for (const q of labels) {
      const room = Math.max(q.room, 56), half = Math.min(room, textWidth(ctx, q[key], face)) / 2;
      if (q.x - half < end + 5) continue;
      end = q.x + half;
      write(ctx, q[key], q.x, top + h + 7, { color: c.tick, align: "center", base: "top", room });
    }
    write(ctx, grid.colTitle, left + w / 2, H - 24, { color: c.title, weight: 600, align: "center", base: "bottom" });
  }

  function drawColorBar(ctx, W, { left, top, w, h }, scale, color, title, c) {
    const x = left + w + 12, steps = Math.max(32, Math.round(h / 2));
    write(ctx, title, W - 10, top - 7, { color: c.title, size: 9.5, weight: 600, align: "right", base: "bottom", room: 78 });
    for (let i = 0; i < steps; i++) {
      shape(ctx, rectangle(x, top + i * h / steps, 12, h / steps + 1), css(color(1 - i / (steps - 1))));
    }
    shape(ctx, rectangle(x, top, 12, h), null, c.axis, 0.85);
    let last = Infinity;
    for (const tick of scale.ticks) {
      const y = top + h * (1 - scale.map(tick));
      if (last - y < 14) continue;
      last = y;
      line(ctx, [[x + 12, y], [x + 15, y]], c.axis, 0.85);
      write(ctx, tickText(tick), x + 17, y, { color: c.tick, size: 10 });
    }
  }
  /* ---- axes with ticks on all four sides, and boxes of text, for histograms and contour ---- */

  // An axis over the pixels `from`..`to`: place(v) is the pixel of a value. `spacing` is the least room for one label.
  function linearAxis(low, high, from, to, spacing) {
    const place = v => from + (v - low) / (high - low) * (to - from);
    const step = niceStep(spacing * (high - low) / Math.abs(to - from));
    const isMinor = v => v > low && v < high && Math.abs(v / step - Math.round(v / step)) > 1e-3;
    return { place, text: tickText, major: ticksBetween(low, high, step), minor: ticksBetween(low, high, step / 4).filter(isMinor) };
  }
  function logAxis(low, high, from, to) {
    const place = v => from + Math.log10(v / low) / Math.log10(high / low) * (to - from), shown = v => v > low && v < high;
    const first = Math.floor(Math.log10(low)), last = Math.ceil(Math.log10(high));
    const powers = range(last - first + 1).map(i => 10 ** (first + i));
    return {
      place, text: v => powerText(Math.round(Math.log10(v))), major: powers.filter(shown),
      minor: powers.flatMap(p => [2, 3, 4, 5, 6, 7, 8, 9].map(k => k * p)).filter(shown)
    };
  }

  const areaOf = (left, top, right, bottom) => ({ left, top, right, bottom, width: right - left, height: bottom - top });
  const middleOf = area => [(area.left + area.right) / 2, (area.top + area.bottom) / 2];
  const crisp = v => Math.round(v) + 0.5;                                              // thin lines on whole pixels are sharp
  const upright = (ctx, area, x, ...style) => line(ctx, [[crisp(x), area.top], [crisp(x), area.bottom]], ...style);
  const level = (ctx, area, y, ...style) => line(ctx, [[area.left, crisp(y)], [area.right, crisp(y)]], ...style);

  // The empty plot: paper, plotting area and grid lines.
  function drawPaper(ctx, W, H, area, c) {
    shape(ctx, rectangle(0, 0, W, H), c.paper);
    shape(ctx, rectangle(area.left, area.top, area.width, area.height), c.plot);
  }
  function drawGrid(ctx, area, x, y, c) {
    for (const v of x.major) upright(ctx, area, x.place(v), c.grid, 0.8, [4, 4]);
    for (const v of y.major) level(ctx, area, y.place(v), c.grid, 0.8, [4, 4]);
  }

  const FRAMES = {
    histogram: { size: 10.5, title: 11.5, major: 6, minor: 3, below: 5, beside: 6, titleX: 15, titleY: 8 },
    contour: { size: 9.5, title: 10.2, major: 4.5, minor: 2.5, below: 3.5, beside: 4.5, titleX: 11, titleY: 5 },
    export: { size: 11.5, title: 13, major: 6, minor: 3, below: 6, beside: 7, titleX: 17, titleY: 11 }
  };
  // Frame, ticks, numbers and titles, drawn on top of the data.
  function drawFrame(ctx, area, x, y, H, frame, c, xTitle, yTitle) {
    const s = FRAMES[frame], { left, right, top, bottom } = area, ink = { color: c.text, size: s.size };
    shape(ctx, rectangle(crisp(left), crisp(top), Math.round(area.width), Math.round(area.height)), null, c.frame, 1.2);
    for (const kind of ["major", "minor"]) {
      const long = s[kind];
      for (const at of x[kind].map(v => crisp(x.place(v)))) {
        line(ctx, [[at, bottom], [at, bottom - long]], c.frame, 1);
        line(ctx, [[at, top], [at, top + long]], c.frame, 1);
      }
      for (const at of y[kind].map(v => crisp(y.place(v)))) {
        line(ctx, [[left, at], [left + long, at]], c.frame, 1);
        line(ctx, [[right, at], [right - long, at]], c.frame, 1);
      }
    }
    for (const v of x.major) write(ctx, x.text(v), x.place(v), bottom + s.below, { ...ink, align: "center", base: "top" });
    let last = Infinity;
    for (const v of y.major) {
      if (last - y.place(v) < s.size) continue;
      last = y.place(v);
      write(ctx, y.text(v), left - s.beside, last, { ...ink, align: "right" });
    }
    writeTitle(ctx, xTitle, (left + right) / 2, H - s.titleY, 0, s.title, c.text);
    writeTitle(ctx, yTitle, s.titleX, (top + bottom) / 2, -Math.PI / 2, s.title, c.text);
  }

  // The titles of the contour can have a subscript: "m_parent [GeV]" → "m", "parent", " [GeV]".
  const withSubscript = title => (title.match(/^([^_\s]+)_(\S+)(.*)$/s) || [title, title]).slice(1);
  // An axis title, centred. The second piece is the subscript.
  function writeTitle(ctx, pieces, x, y, turn, size, color) {
    const face = i => font(i === 1 ? Math.max(7.2, size * 0.76) : size, 600);
    const widths = pieces.map((text, i) => textWidth(ctx, text, face(i)));
    ctx.save();
    ctx.translate(x, y);
    ctx.rotate(turn);
    ctx.fillStyle = color;
    ctx.textAlign = "left";
    ctx.textBaseline = "alphabetic";
    let at = -total(widths) / 2;
    pieces.forEach((text, i) => {
      ctx.font = face(i);
      ctx.fillText(text, at, (turn ? size * 0.35 : 0) + (i === 1 ? size * 0.25 : 0));
      at += widths[i];
    });
    ctx.restore();
  }

  /* A box of text rows in a corner of a plot, or at the middle of a side ("top", "right"). It is measured before it is
     drawn, because labels keep clear of it.
     A row is { text, bold, faint, ink } with an optional mark in front: { color, line: width, dash }, { color, dot } or
     { color, ring }. The look is { size, step: row height, mark: room for marks, pad, inset, most: largest width, align }. */
  function cornerBox(ctx, area, corner, entries, look) {
    const { size, step, mark = 0, pad = [7, 5], inset = 7, most = area.width - 18, align = "left" } = look;
    const face = row => font(size, row.bold ? 700 : 500), lead = mark ? mark + 6 : 0, around = lead + 2 * pad[0] + 2;
    const rows = entries.flatMap(row => wrapped(ctx, row, face(row), most - around));
    const widths = rows.map(row => textWidth(ctx, row.text, face(row)));
    const w = Math.min(Math.ceil(Math.max(...widths) + around), Math.floor(most)), h = Math.round(2 * pad[1] + rows.length * step);
    const at = (first, last, low, high, length) => corner.includes(first) ? low + inset
      : corner.includes(last) ? high - inset - length : (low + high - length) / 2;
    const x = at("left", "right", area.left, area.right, w), y = at("top", "bottom", area.top, area.bottom, h);
    return { x, y, w, h, rows, size, step, mark, pad, align, lead };
  }
  // Breaks a row that is too long between two words. The rows below the first one have no mark.
  function wrapped(ctx, { text, bold, faint, ink, ...mark }, face, room) {
    const lines = text.split(" ").reduce((done, word) => {
      const longer = [...done.slice(-1), word].join(" ");
      return done.length && textWidth(ctx, longer, face) <= room ? [...done.slice(0, -1), longer] : [...done, word];
    }, []);
    return lines.map((line, i) => ({ text: line, bold, faint, ink, ...i ? {} : mark }));
  }
  function drawCornerBox(ctx, { x, y, w, h, rows, size, step, mark, pad, align, lead }, c) {
    const left = x + pad[0], right = x + w - pad[0];
    rounded(ctx, x, y, w, h, 4, c.box, c.boxEdge);
    rows.forEach((row, i) => {
      const at = y + pad[1] + (i + 0.5) * step;
      ctx.globalAlpha = row.faint || 1;
      if (row.line) line(ctx, [[left, at], [left + mark, at]], row.color, row.line, row.dash);
      if (row.dot) dot(ctx, left + 3.5, at, 3, row.color);
      if (row.ring) {
        dot(ctx, left + mark / 2, at, 4.2, null, row.color, 1.8);
        dot(ctx, left + mark / 2, at, 1.8, row.color);
      }
      const style = { color: row.ink || c.text, size, weight: row.bold ? 700 : 500, room: right - left - lead, align };
      write(ctx, row.text, align === "right" ? right : left + lead, at + 0.5, style);
      ctx.globalAlpha = 1;
    });
  }
  const covers = (box, x, y, margin = 0) =>
    x > box.x - margin && x < box.x + box.w + margin && y > box.y - margin && y < box.y + box.h + margin;

  /* ---- histograms of the marked bin ---- */

  const DASHES = [[], [8, 4], [8, 3, 2, 3], [2, 3], [12, 3]];
  const shownBin = () => state.pin >= 0 ? state.pin : state.hover;
  // Runs without histograms still show empty frames, so the page does not jump when the run changes.
  const variables = () => (now.run.variables ? now.run : model.runs.find(run => run.variables) || {}).variables || [];
  const allErasNote = () => now.allEras ? "" : ", all eras";

  // The histograms of a bin for each variable, or null while there is nothing to show.
  function histogramsOf(bin) {
    if (histogramGap(bin)) return null;
    return model.hists(state.run, [bin], state.partition, now.eraOn, now.gap ? -1 : state.signal);
  }
  function histogramGap(bin) {
    if (!now.run.variables) return "No distributions in " + now.run.label;
    if (bin < 0) return "Hover or click any bin to inspect distributions";
    if (broken[now.run.idx]) return "The distributions of this run are damaged";
    return model.histsLoaded(now.run.idx) ? "" : "Loading distributions …";
  }

  // One curve per part that has entries, and the signal. The first and the last slot are underflow and overflow.
  function curvesOf(hist) {
    const curve = (slots, look) => {
      const all = [...slots];
      return { ...look, counts: all.slice(1, -1), under: all[0], over: all[all.length - 1], sum: total(all), any: all.some(Boolean) };
    };
    const curves = now.parts.map((part, i) => part.on && curve(hist.parts[i],
      { key: part.key, label: part.label, color: lineColor(part.color), dash: DASHES[i % DASHES.length] }));
    if (hist.signal && !now.gap) curves.push(curve(hist.signal,
      { signal: true, label: model.signals[state.signal].label + allErasNote(), color: css(signalShades().accent), dash: [] }));
    return curves.filter(q => q && q.any);
  }

  const objectOf = (variable, bin) => bin >= 0 && model.bins[bin].object || variable.object;
  function histogramTitles(variable, bin) {
    const { edges, label, unit } = variable, object = objectOf(variable, bin), width = edges[1] - edges[0];
    const isEven = edges.every((edge, i) => !i || Math.abs(edge - edges[i - 1] - width) < 1e-4 * Math.abs(width) + 1e-9);
    const slot = isEven ? short(width) + (unit ? " " + unit : "") : "bin";
    return {
      x: [object, label, unit && "[" + unit + "]"].filter(Boolean).join(" "),
      y: state.norm ? "Normalized Fraction" : "Weighted " + (object || "entries") + " / " + slot
    };
  }

  // Lowest and highest value of the y axis, with room above the curves for a legend of this height.
  function countRange(curves, height, legendHeight) {
    const values = curves.flatMap(q => q.shown), high = Math.max(0, ...values), low = Math.min(0, ...values);
    const covered = clamp((legendHeight + 14) / height, 0.16, 0.5);
    if (!state.logY) return [low * 1.1, (high || 1) * Math.max(1.62, 1 / Math.max(0.46, 1 - covered))];
    const top = high || 1, positive = values.filter(v => v > 0), least = positive.length ? Math.min(...positive) : top / 1000;
    const from = Math.max(Math.min(least * 0.35, top * 0.08), top * 1e-4);
    const above = Math.log10(top / from) * covered / Math.max(0.45, 1 - covered);
    return [from, top * 10 ** clamp(above, 1.8, 2.6)];
  }

  function drawHistogram(ctx, W, H, variable, hist, bin, c, exported) {
    const { edges } = variable, area = areaOf(56, exported ? 58 : 23, W - 14, H - 34), titles = histogramTitles(variable, bin);
    const curves = hist ? curvesOf(hist) : [], cuts = cutLines(variable, bin), last = edges.length - 1;
    // a sum at or below zero cannot be scaled to 1
    for (const q of curves) q.shown = !state.norm ? q.counts : q.sum > TINY ? q.counts.map(v => v / q.sum) : [];
    const legend = curves.length ? histogramLegend(ctx, area, curves, cuts.named, variable, c) : [];
    const [low, high] = countRange(curves, area.height, Math.max(0, ...legend.map(box => box.h)));
    const x = linearAxis(edges[0], edges[last], area.left, area.right, 44);
    const y = state.logY ? logAxis(low, high, area.bottom, area.top) : linearAxis(low, high, area.bottom, area.top, area.height / 5.2);

    drawPaper(ctx, W, H, area, c);
    stamp(ctx, area.left, area.right, area.top - 6, c.text, c.muted, 14);
    const middle = middleOf(area), style = { color: c.muted, align: "center" };
    if (exported) [now.run.label, titles.x + " — " + cutTexts(bin).join(" · ")].forEach((text, i) => {
      write(ctx, text, middle[0], 5 + 15 * i, { ...style, size: 11, weight: i ? 500 : 700, base: "top", room: area.width });
    });
    clipped(ctx, area.left, area.top, area.width, area.height, () => {
      drawGrid(ctx, area, x, y, c);
      if (low < 0) level(ctx, area, y.place(0), c.muted, 1);
      for (const q of cuts.all) upright(ctx, area, x.place(q.x), lineColor(q.color), 1.7, [2, 3.5]);
      drawCurves(ctx, edges, curves, x, y, area);
      legend.forEach(box => drawCornerBox(ctx, box, c));
      const reason = curves.length ? "" : histogramGap(bin) || "No entries in this bin";
      write(ctx, reason, ...middle, { ...style, size: 12, room: area.width - 20 });
    });
    drawFrame(ctx, area, x, y, H, "histogram", c, [titles.x], [titles.y]);
  }

  // The vertical lines of a variable that concern this bin. Lines with the same label appear once in the legend.
  function cutLines({ edges, lines }, bin) {
    const object = bin >= 0 ? model.bins[bin].object : null;
    const all = lines.filter(q => q.x > edges[0] && q.x < edges[edges.length - 1] && !q.hide_for.includes(object));
    return { all, named: all.filter((q, i) => q.label && all.findIndex(p => p.label === q.label) === i) };
  }

  // The signal is drawn last, just before it the highlighted part. The other parts step back.
  function drawCurves(ctx, edges, curves, x, y, area) {
    const only = highlighted(), order = q => q.signal ? 2 : q.key === only ? 1 : 0;
    for (const q of [...curves].sort((a, b) => order(a) - order(b))) {
      const isFaint = only && !order(q);
      ctx.globalAlpha = isFaint ? 0.22 : 1;
      drawSteps(ctx, edges, q, x, y, area, q.signal ? 2.4 : isFaint ? 1.9 : only ? 2.8 : 2.2);
      ctx.globalAlpha = 1;
    }
  }
  // The outline of one histogram. A log axis has no place for slots at or below zero: the line leaves the plot there.
  function drawSteps(ctx, edges, curve, x, y, area, width) {
    const height = v => state.logY && v <= 0 ? area.bottom + 6 : y.place(v);
    const points = curve.shown.flatMap((v, i) => [[x.place(edges[i]), height(v)], [x.place(edges[i + 1]), height(v)]]);
    line(ctx, points, curve.color, width, curve.dash);
  }

  // The boxes of the legend: underflow and overflow on the right, curves and lines on the left.
  function histogramLegend(ctx, area, curves, cuts, variable, c) {
    const only = highlighted(), faint = q => only && !q.signal && q.key !== only ? 0.36 : 1;
    const flow = !state.under && !state.over ? []
      : flowRows(curves, variable).map((row, i) => i ? { ...row, ink: c.muted, faint: faint(curves[i - 1]) } : row);
    const rows = curves.map(q => ({
      text: `${q.label} (Σ=${yieldText(q.sum)}${q.shown.length ? "" : ", not drawn"})`, color: q.color, dash: q.dash,
      line: q.signal ? 2.4 : 2, bold: q.signal || q.key === only, faint: faint(q)
    }));
    const lines = cuts.map(q => ({ text: q.label, color: lineColor(q.color), dash: [2, 3.5], line: 1.7 }));
    const right = columnBoxes(ctx, area, "top-right", flow, { size: 9.2, step: 12.8, most: area.width / 2, align: "right" });
    const used = area.right - Math.min(area.right, ...right.map(box => box.x));
    const look = { size: 9.8, step: 14, mark: 19, most: area.width - 18 - used };
    return [...right, ...columnBoxes(ctx, area, "top-left", [...rows, ...lines], look)];
  }
  // One box in a corner, or several side by side where the rows are too many for the height of the plot.
  function columnBoxes(ctx, area, corner, rows, look) {
    const boxes = [];
    for (let columns = 1; columns <= rows.length; columns++) {
      const each = Math.ceil(rows.length / columns), room = { ...area }, narrow = { ...look, most: look.most / columns };
      boxes.length = 0;
      for (let i = 0; i < rows.length; i += each) {
        const box = cornerBox(ctx, room, corner, rows.slice(i, i + each), narrow);
        if (corner.includes("left")) room.left = box.x + box.w; else room.right = box.x;
        boxes.push(box);
      }
      if (boxes.every(box => box.h < area.height - 14)) break;
    }
    return boxes;
  }
  // How much of each curve lies outside the edges: a heading and one row per curve.
  function flowRows(curves, { edges, unit }) {
    const { under, over } = state, first = short(edges[0]), last = short(edges[edges.length - 1]) + (unit ? " " + unit : "");
    const text = (v, q) => yieldText(v) + (q.sum > TINY ? " (" + percent(v, q.sum, 1) + ")" : "");
    const both = under && over;
    const head = both ? `UF (<${first}) / OF (≥${last})` : under ? `Underflow (<${first})` : `Overflow (≥${last})`;
    return [{ text: head, bold: true }, ...curves.map(q => ({
      text: q.label + ": " + (both ? `UF ${text(q.under, q)}, OF ${text(q.over, q)}` : text(under ? q.under : q.over, q))
    }))];
  }

  /* ---- exclusion contour ---- */

  const hasLimits = () => model.runs.some(run => run.hasLimits);
  function contourModel() {
    if (state.signal >= 0) return model.models[model.signals[state.signal].modelIdx];
    return model.models.find(about => model.runs.some(run => model.limits(run.idx, about.key)));
  }

  // Everything drawn for one model: the references of a single-run page, then the runs.
  function limitSets(key) {
    const sets = model.runs.map(run => (
      { label: run.label, color: run.color, limits: model.limits(run.idx, key), active: run.idx === state.run }));
    return [...model.references(state.run, key).map(q => ({ ...q, reference: true })), ...sets.filter(q => q.limits)];
  }
  const excludedCount = limits => limits.r.filter(r => r < 1).length;
  function limitAt(limits, { x, y }) {
    const i = limits.x.findIndex((v, k) => v === x && limits.y[k] === y);
    return i < 0 ? null : limits.r[i];
  }
  // All points that any of the sets has a limit for, each once.
  function limitPoints(sets) {
    const points = sets.flatMap(({ limits }) => limits.x.map((x, i) => ({ x, y: limits.y[i] })));
    return [...new Map(points.map(p => [p.x + "|" + p.y, p])).values()];
  }

  // The range the file asks for, or all points with a margin. It always holds the whole of every line.
  function contourRange(about, sets, axis) {
    const asked = about[axis + "_range"], values = sets.flatMap(q => q.limits[axis]);
    const lines = sets.flatMap(q => q.limits.lines.flat().map(p => p[axis === "x" ? 0 : 1]));
    const low = Math.min(...values), high = Math.max(...values), margin = 0.05 * (high - low) || 1;
    const [from, to] = asked || [low - margin, high + margin];
    return [Math.min(from, ...lines), Math.max(to, ...lines)];
  }

  // Sizes that differ between the page and the exported figure.
  const CONTOUR = {
    page: {
      frame: "contour", room: [58, 38], wide: 0, dot: 0, label: 8.8, pad: [2.4, 1.5], halo: 2.6, away: 4.5, awayFirst: 9, clear: 6.5,
      beacon: [9, 5.2, 2.3, 2], legend: { size: 9.3, step: 13.5, mark: 16, pad: [6.5, 4.5], inset: 6 }, most: 0.62
    },
    export: {
      frame: "export", room: [84, 64], wide: 0.5, dot: 0.65, label: 10.2, pad: [3, 2], halo: 3.2, away: 6, awayFirst: 11.5, clear: 8,
      beacon: [11.5, 6.5, 2.8, 2.4], legend: { size: 11.5, step: 17, mark: 22, pad: [9, 7], inset: 10 }, most: 0.46
    }
  };

  // Returns what the mouse needs: the axes and all points, or null when this model has no limits.
  function drawContour(ctx, W, H, c, exported) {
    const about = contourModel(), sets = about ? limitSets(about.key) : [], s = CONTOUR[exported ? "export" : "page"];
    const area = exported ? areaOf(64, 56, W - 24, H - 54) : areaOf(40, 10, W - 10, H - 31);
    drawPaper(ctx, W, H, area, c);
    if (exported) contourHeading(ctx, W, area, about, c);
    if (!sets.length) {
      const text = "No limits for " + (about ? about.label : "this signal"), style = { color: c.muted, size: 11.5, align: "center" };
      shape(ctx, rectangle(area.left, area.top, area.width, area.height), null, c.frame, 1.1);
      write(ctx, text, ...middleOf(area), { ...style, room: area.width - 16 });
      return null;
    }

    const whole = { x: contourRange(about, sets, "x"), y: contourRange(about, sets, "y") }, shown = !exported && state.zoom || whole;
    const x = linearAxis(...shown.x, area.left, area.right, s.room[0]), y = linearAxis(...shown.y, area.bottom, area.top, s.room[1]);
    const points = limitPoints(sets), place = p => [x.place(p.x), y.place(p.y)], active = sets.find(q => q.active);
    const point = state.signal >= 0 ? model.signals[state.signal] : null, signal = point && point.x !== null ? point : null;
    const hovered = exported ? null : points[state.point], accent = css(signalShades().accent);
    const curves = sets.flatMap(q => q.limits.lines).map(points => points.map(([x, y]) => place({ x, y })));
    const boxes = [contourLegend(ctx, area, sets, [...points.map(place), ...curves.flatMap(along)], exported && signal, accent, s)];
    if (hovered) boxes.push(pointBox(ctx, area, about, sets, hovered, place(hovered), boxes[0], c));

    clipped(ctx, area.left, area.top, area.width, area.height, () => {
      drawGrid(ctx, area, x, y, c);
      if (active) drawLimitPoints(ctx, active.limits, place, s, c);
      drawLimitLines(ctx, sets, place, s, c);
      if (signal) {
        ctx.globalAlpha = 0.42;
        upright(ctx, area, x.place(signal.x), accent, 1, [3, 3]);
        level(ctx, area, y.place(signal.y), accent, 1, [3, 3]);
        ctx.globalAlpha = 1;
      }
      if (active) drawLimitLabels(ctx, area, active.limits, place, boxes, signal, hovered, accent, s, c);
      if (hovered) dot(ctx, ...place(hovered), 5.2, null, c.hover, 1.6);
      if (signal) drawBeacon(ctx, area, place(signal), accent, s.beacon, c);
      boxes.forEach(box => drawCornerBox(ctx, box, c));
    });
    drawFrame(ctx, area, x, y, H, s.frame, c, withSubscript(about.x_title), withSubscript(about.y_title));
    return { area, points, whole, shown, place, model: about.key };
  }

  function contourHeading(ctx, W, area, about, c) {
    const text = [about.label, "95% CL Expected Exclusion" + allErasNote(), "Active: " + now.run.label].join("  ·  ");
    const style = { color: c.muted, size: 12.5, weight: 600, align: "center", base: "top", room: W - 20 };
    write(ctx, text, (area.left + area.right) / 2, 12, style);
    stamp(ctx, area.left, area.right, area.top - 7, c.text, c.muted, 16, model.eraText(state.run, now.run.eras.map(() => true)));
  }

  // Points on a line, close enough together to notice a box that covers a part of it.
  const along = points => points.slice(1).flatMap(([x, y], i) => {
    const [a, b] = points[i], n = Math.ceil(Math.hypot(x - a, y - b) / 8);
    return range(n).map(k => [a + (x - a) * k / n, b + (y - b) * k / n]);
  });
  // The legend goes where it hides the least of points and lines, if possible to the upper right.
  const LEGEND_PLACES = ["top-right", "bottom-right", "top-left", "bottom-left", "right", "top", "bottom", "left"];
  function contourLegend(ctx, area, sets, places, signal, accent, s) {
    const rows = sets.map(q => ({
      text: `${q.label} (${excludedCount(q.limits)})`, color: lineColor(q.color), line: (q.active ? 2.3 : 1.4) + s.wide,
      dash: q.reference ? [4, 3] : [], bold: q.active, faint: q.active ? 1 : 0.62
    }));
    if (signal) {
      const text = signal.label + ", r = " + limitText(model.limit(state.run, signal.idx));
      rows.push({ text, color: accent, ring: true, bold: true });
    }
    const boxes = LEGEND_PLACES.map(corner => cornerBox(ctx, area, corner, rows, { ...s.legend, most: area.width * s.most }));
    const hidden = boxes.map(box => places.filter(p => covers(box, ...p, 4)).length);
    return boxes[hidden.indexOf(Math.min(...hidden))];
  }

  // r of every run at the point below the mouse, in a corner away from the legend and from the point.
  function pointBox(ctx, area, about, sets, point, place, legend, c) {
    const rows = sets.map(q => {
      const r = limitAt(q.limits, point), ink = r !== null && r < 1 ? c.excludedText : c.muted;
      return { text: limitText(r) + "  " + q.label, color: lineColor(q.color), dot: true, bold: q.active, ink };
    });
    rows.unshift({ text: pointText(about, point), bold: true });
    const look = { size: 9.3, step: 13, mark: 5, inset: 6, most: area.width * 0.72 };
    const boxes = ["bottom-right", "bottom-left", "top-left", "top-right"].map(corner => cornerBox(ctx, area, corner, rows, look));
    const isFree = box => !covers(box, ...place, 14)
      && (box.x + box.w < legend.x || legend.x + legend.w < box.x || box.y + box.h < legend.y || legend.y + legend.h < box.y);
    return boxes.find(isFree) || boxes[0];
  }
  const pointText = (about, p) => [[about.x_title, p.x], [about.y_title, p.y]].map(([title, v]) => {
    const [name, unit] = titleParts(title);
    return name + " = " + short(v) + (unit ? " " + unit : "");
  }).join(", ");

  function drawLimitPoints(ctx, limits, place, s, c) {
    limits.r.forEach((r, i) => {
      ctx.globalAlpha = r < 1 ? 0.82 : 0.54;
      dot(ctx, ...place({ x: limits.x[i], y: limits.y[i] }), (r < 1 ? 2.5 : 2) + s.dot, r < 1 ? c.excluded : c.allowed);
    });
    ctx.globalAlpha = 1;
  }
  // The other lines first and thin. A halo keeps the active one readable on the points.
  function drawLimitLines(ctx, sets, place, s, c) {
    const curve = (q, alpha, color, width, dash) => {
      ctx.globalAlpha = alpha;
      for (const points of q.limits.lines) line(ctx, points.map(([x, y]) => place({ x, y })), color, width, dash);
      ctx.globalAlpha = 1;
    };
    ctx.lineJoin = "round";
    for (const q of sets.filter(q => !q.active)) curve(q, 0.6, lineColor(q.color), 1.5 + s.wide, q.reference ? [5, 4] : []);
    for (const q of sets.filter(q => q.active)) {
      curve(q, 0.74, c.plot, 4.2 + 2 * s.wide);
      curve(q, 1, lineColor(q.color), 2.5 + s.wide);
    }
  }

  // r next to the points, most interesting first: the selected one, the hovered one, then those near r = 1. A label that
  // finds no free place is left out; zooming in makes room.
  function drawLimitLabels(ctx, area, limits, place, boxes, signal, hovered, accent, s, c) {
    const taken = boxes.map(b => [b.x - 4, b.y - 4, b.x + b.w + 4, b.y + b.h + 4]);
    if (signal) {
      const [x, y] = place(signal);
      taken.push([x - s.clear, y - s.clear, x + s.clear, y + s.clear]);
    }
    const isAt = (p, i) => p && p.x === limits.x[i] && p.y === limits.y[i], toOne = i => Math.abs(limits.r[i] - 1);
    const dots = limits.r.map((_, i) => place({ x: limits.x[i], y: limits.y[i] }));
    const rank = i => isAt(signal, i) ? 0 : isAt(hovered, i) ? 1 : toOne(i) <= 0.65 ? 2 : 3;
    for (const i of range(limits.r.length).sort((a, b) => rank(a) - rank(b) || toOne(a) - toOne(b))) {
      const [x, y] = dots[i], r = limits.r[i], isFirst = rank(i) < 2, text = limitText(r);
      if (x < area.left + 3 || x > area.right - 3 || y < area.top + 3 || y > area.bottom - 3) continue;
      const style = {
        size: s.label, weight: isFirst || r < 1 ? 700 : 500, align: "center",
        color: isAt(signal, i) ? accent : r < 1 ? c.excludedText : c.allowedText
      };
      const w = textWidth(ctx, text, font(s.label, style.weight));
      const free = freePlace(area, taken, isFirst ? [] : dots, [x, y], w, s, isFirst);
      if (!free) continue;
      ctx.lineJoin = "round";
      ctx.lineWidth = s.halo;
      ctx.strokeStyle = c.plot;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.strokeText(text, ...free);
      write(ctx, text, ...free, style);
    }
  }
  // The first free place for a label above, below or beside its point. It is taken from then on. A place that is closer to
  // another one of the `dots`, or covers it, is not free: the reader would take r for the limit of that point.
  function freePlace(area, taken, dots, [x, y], w, { label: size, pad, away, awayFirst }, isFirst) {
    const h = size + 1.5, d = isFirst ? awayFirst : away, up = d + h / 2, side = d + w / 2;
    return [[x, y - up], [x, y + up], [x + side, y], [x - side, y]].find(([cx, cy]) => {
      const [left, top, right, bottom] = [cx - w / 2 - pad[0], cy - h / 2 - pad[1], cx + w / 2 + pad[0], cy + h / 2 + pad[1]];
      if (left < area.left || right > area.right || top < area.top || bottom > area.bottom) return false;
      if (taken.some(t => left < t[2] && right > t[0] && top < t[3] && bottom > t[1])) return false;
      const own = Math.hypot(x - cx, y - cy);
      const isWrong = ([px, py]) => (px !== x || py !== y)
        && (Math.hypot(px - cx, py - cy) <= own || px > left && px < right && py > top && py < bottom);
      if (dots.some(isWrong)) return false;
      taken.push([left, top, right, bottom]);
      return true;
    });
  }

  // The selected point, or an arrow at the edge when zooming has moved it out of sight.
  function drawBeacon(ctx, area, [x, y], accent, [glow, ring, core, width], c) {
    if (x >= area.left && x <= area.right && y >= area.top && y <= area.bottom) {
      ctx.globalAlpha = 0.22;
      dot(ctx, x, y, glow, accent);
      ctx.globalAlpha = 1;
      dot(ctx, x, y, ring, c.plot, accent, width);
      dot(ctx, x, y, core, accent);
      return;
    }
    const at = [clamp(x, area.left + 7, area.right - 7), clamp(y, area.top + 7, area.bottom - 7)];
    ctx.save();
    ctx.translate(...at);
    ctx.rotate(Math.atan2(y - at[1], x - at[0]));
    shape(ctx, [[5.5, 0], [-4, -4], [-4, 4]], accent);
    ctx.restore();
  }
  /* ---- the page ----
     Each function below builds one part of the page and registers how it follows the state: onRefresh for new numbers or
     another layout, onMark when only the pinned or hovered bin changed. */

  const refreshers = [], markers = [];
  const onRefresh = update => refreshers.push(update);
  const onMark = update => { refreshers.push(update); markers.push(update); };

  function refresh() {
    measure();
    refreshers.forEach(update => update());
  }
  const mark = () => markers.forEach(update => update());
  const set = change => { Object.assign(state, change); refresh(); };

  function pin(bin) {
    state.pin = bin;
    mark();
  }
  function hover(bin) {
    if (bin === state.hover) return;
    state.hover = bin;
    mark();
  }
  // Selects a bin that may be out of sight.
  function goTo(bin) {
    pin(bin);
    scrollToBin(bin);
  }

  const button = (cls, text, title, onclick) => el("button." + cls, { type: "button", text, title, onclick });
  const separator = () => el("span.yr-pill-sep", { "aria-hidden": "true" });
  const swatch = color => el("span.yr-swatch", { style: "background:" + color });

  // A value that opens the browser's own list. sync(texts, index) fills it, groups[i] is the heading above entry i.
  function chooser(kind, title, choose) {
    const text = el("span.yr-sel-chip-txt");
    const list = el("select.yr-sig-sel", { "aria-label": title, onchange: () => choose(list.selectedIndex) });
    const node = el("span.yr-sel-chip." + kind, { title }, [text, list]);
    let filled = "";
    function sync(texts, index, groups = []) {
      const key = JSON.stringify([texts, groups]);
      if (key !== filled) list.replaceChildren(...listEntries(texts, groups));
      filled = key;
      list.selectedIndex = index;
      text.textContent = texts[index] ?? "—";
    }
    return { node, sync };
  }
  function listEntries(texts, groups) {
    const entries = texts.map(text => el("option", { text })), heads = [...new Set(groups)];
    if (heads.length < 2) return entries;
    return heads.map(label => el("optgroup", { label }, entries.filter((_, i) => groups[i] === label)));
  }
  // ‹ value › : the same with a button on each side.
  function stepper(kind, title, choose) {
    const chip = chooser(kind, title, choose);
    let at = 0;
    const arrow = (cls, glyph, word, by) => el("button.yr-step-btn." + cls,
      { type: "button", title: word, onclick: () => choose(at + by) }, el("span.yr-step-glyph", { text: glyph }));
    const back = arrow("is-prev", "‹", "Previous", -1), forward = arrow("is-next", "›", "Next", 1);
    function sync(texts, index, groups) {
      at = index;
      chip.sync(texts, index, groups);
      back.disabled = index <= 0;
      forward.disabled = index < 0 || index >= texts.length - 1;
    }
    return { node: el("span.yr-stepper", {}, [back, chip.node, forward]), chip: chip.node, sync };
  }

  /* ---- first row: title, run switch, quantity, export, options ---- */

  function topBar() {
    const save = button("yr-btn.yr-btn-sm", "Export", "Save the table and the figures as PNG files", () => ui.exports.toggle(true));
    return el("div.yr-topbar", {}, [
      el("div.yr-title-wrap", {}, [
        el("h2.yr-title", { text: model.title, title: model.title }), model.runs.length > 1 && runSwitch(), emptyBinAlarm()]),
      el("div.yr-topbar-controls", {}, [quantitySwitch(), save, optionsMenu()])
    ]);
  }

  function runSwitch() {
    const dots = model.runs.map(() => el("span.yr-run-dot"));
    const choices = model.runs.map(({ label }, i) => [i, [dots[i], label], label + (i < 9 ? " (key " + (i + 1) + ")" : "")]);
    const seg = segmented(choices, i => showRun(+i), { "aria-label": "Compare runs" }, "yr-seg.yr-run-seg");
    onRefresh(() => {
      seg.sync(state.run);
      dots.forEach((dot, i) => { dot.style.background = lineColor(model.runs[i].color); });
    });
    return seg.node;
  }
  function showRun(i) {
    if (i === state.run || !model.runs[i]) return;
    state.run = i;
    const eras = model.runs[i].eras;
    if (eras.every(era => state.erasOff.has(era.key))) eras.forEach(era => state.erasOff.delete(era.key));
    refresh();
    loadRun(i);
  }

  function quantitySwitch() {
    const { runs } = model, possible = {
      weighted: true, raw: runs.some(run => run.hasRaw), effective: runs.some(run => run.hasError), sb: hasSignals(), ssb: hasSignals()
    };
    const names = Object.keys(QUANTITIES).filter(name => possible[name]);
    const choices = names.map(name => [name, QUANTITIES[name].name, QUANTITIES[name].hint]);
    const seg = segmented(choices, quantity => set({ quantity }), { "aria-label": "Quantity" });
    onRefresh(() => {
      seg.sync(now.quantity);
      for (const name of names) seg.buttons[name].disabled = !now.available[name];
      show(seg.buttons.ssb, state.ratioToRoot);
    });
    return names.length > 1 && seg.node;
  }

  // Bins without any background event make a fit unstable, so they are announced wherever they are. Only the whole
  // background counts: a fit still has the events that the reader has switched off.
  function emptyBinAlarm() {
    let place = null;
    const text = el("span.yr-zero-banner-msg"), go = button("yr-zero-banner-btn", "", null, () => {
      if (!now.empty.length) set({ slice: place.key, pin: -1 });
      if (now.empty.length) goTo(now.empty[0]);
    });
    const node = el("div.yr-zero-banner", { role: "alert", "aria-live": "polite" }, [text, go]);
    onRefresh(() => {
      const isWhole = now.allEras && now.on.length === now.parts.length;
      const here = now.empty.length, others = here || !now.run.hasRaw ? [] : visibleBins().filter(b => !now.total.raw[b.idx]);
      const count = plural(here || others.length, "bin");
      place = others.length ? now.slices.find(slice => inSlice(slice, others[0])) : now.slice;
      text.textContent = "⚠ " + count + (here ? "" : " (" + place.label + ")") + ": 0 raw bkg";
      node.title = count + " without any raw background event, for example in " + place.label + " (a fit can become unstable)";
      go.textContent = here ? "Jump" : "Open";
      node.classList.toggle("is-active", isWhole && here + others.length > 0);
    });
    return node;
  }

  function optionsMenu() {
    const open = el("button.yr-btn.yr-btn-sm.yr-opt-btn", { type: "button", "aria-expanded": "false", onclick: () => ui.options.toggle() },
      ["Options ▾", el("span.yr-opt-dot", { "aria-hidden": "true" })]);
    const section = (title, content) => el("div.yr-pop-sec", {}, [el("div.yr-pop-title", { text: title }), content]);
    const popover = el("div.yr-popover", { role: "dialog", "aria-label": "Options" }, [
      axisDims().length > 1 && section("Bin Organization", axisChoice()),
      section("Minimum Weighted Yield", minimumChoice()),
      section("Regions & Scale", el("div.yr-pop-row", {}, scaleChecks())),
      section("Appearance", themeChoice()),
      section("About", aboutRun())
    ]);
    const { rows, columns } = state;
    onRefresh(() => open.classList.toggle("has-mods", state.rows !== rows || state.columns !== columns
      || state.minYield > 0 || state.controls || state.logZ || state.matchZ || state.ratioToRoot));
    ui.options = {
      isOpen: false,
      toggle(on = !this.isOpen) {
        this.isOpen = on;
        popover.classList.toggle("is-open", on);
        open.classList.toggle("is-active", on);
        open.setAttribute("aria-expanded", on);
      }
    };
    const node = el("div.yr-opt-wrap", {}, [open, popover]);
    document.addEventListener("click", event => { if (ui.options.isOpen && !node.contains(event.target)) ui.options.toggle(false); });
    return node;
  }

  // Choosing the dimension of the other axis swaps the two.
  function axisChoice() {
    const dims = axisDims(), named = dims.map(dim => [dim.key, dim.label]);
    const list = (choices, change) => el("select", { onchange: event => change(event.target.value) },
      choices.map(([value, text]) => el("option", { value, text })));
    const rows = list(named, key => set({ rows: key, columns: key === state.columns ? state.rows : state.columns }));
    const columns = list([...named, ["compact", "Compact Grid"]], key => {
      const other = state.columns !== "compact" ? state.columns : dims.find(dim => dim.key !== key).key;
      set({ columns: key, rows: key === state.rows ? other : state.rows });
    });
    onRefresh(() => { rows.value = state.rows; columns.value = state.columns; });
    const field = (text, node) => el("label.yr-field", {}, [el("span", { text }), node]);
    return el("div.yr-pop-grid", {}, [field("Rows (Y)", rows), field("Columns (X)", columns)]);
  }

  function minimumChoice() {
    const input = el("input.yr-num-in", {
      type: "number", step: "any", min: "0", value: "0", "aria-label": "Minimum yield",
      oninput: () => set({ minYield: Math.max(0, parseFloat(input.value) || 0) })
    });
    const reset = button("yr-btn.yr-btn-sm", "Reset", null, () => { input.value = "0"; set({ minYield: 0 }); });
    onRefresh(() => { reset.disabled = !state.minYield; });
    return el("div", {}, [
      el("div.yr-pop-row", {}, [el("span.yr-pop-lbl", { text: "Min Yield:" }), input, reset]),
      el("div.yr-pop-note", { text: "Smaller yields are hidden in the cells. Sums and raw counts stay complete." })
    ]);
  }

  // Log Z and the shared scale are also above the plots, so these check boxes exist twice.
  function logCheck() {
    const check = checkbox("Log Z", logZ => set({ logZ }), "Logarithmic scale of bars and colours");
    onRefresh(() => check.sync(state.logZ));
    return check.node;
  }
  function shareCheck() {
    const lock = el("span.yr-lock-ico");
    const check = checkbox([lock, "Share Yield Scale"], matchZ => set({ matchZ }), "Same scale for signal and background");
    onRefresh(() => {
      check.sync(state.matchZ);
      lock.textContent = state.matchZ ? "🔒" : "🔓";
      check.node.classList.toggle("is-disabled", isRatio());
    });
    return check.node;
  }
  function scaleChecks() {
    const controls = checkbox("Include " + model.controlLabel, on => set({ controls: on }));
    const root = checkbox("Show S/√B", ratioToRoot => {
      set({ ratioToRoot, quantity: state.quantity === "ssb" ? "sb" : state.quantity });
    }, QUANTITIES.ssb.hint);
    onRefresh(() => { controls.sync(state.controls); root.sync(state.ratioToRoot); });
    const isMixed = model.bins.some(b => b.control) && model.bins.some(b => !b.control);
    return [isMixed && controls.node, logCheck(), hasSignals() && shareCheck(), hasSignals() && root.node];
  }

  function themeChoice() {
    const seg = segmented(Object.entries(THEMES), theme => set({ theme }), { "aria-label": "Theme" });
    onRefresh(() => {
      seg.sync(state.theme);
      for (const node of [root, document.body]) node.setAttribute("data-theme", state.theme);
      const { accent, soft, border, bars } = signalShades(), signal = { sig: css(accent), "sig-soft": soft, "sig-border": border };
      signal["sig-bar"] = bars.map(c => css(c)).join(", ");
      for (const [name, value] of Object.entries(signal)) root.style.setProperty("--" + name, value);
    });
    return el("div.yr-pop-row", {}, [seg.node]);
  }

  // Where the numbers of the active run come from.
  function aboutRun() {
    const node = el("dl.yr-about"), text = v => typeof v === "object" ? JSON.stringify(v) : String(v);
    onRefresh(() => {
      const { label, provenance, files } = now.run, rows = [
        ["Run", label], ["Page made by", model.meta.made_by],
        ...Object.entries(provenance).map(([key, v]) => [key.replace(/_/g, " "), text(v)]),
        ...files.map(file => [file.name, "sha256 " + file.sha256.slice(0, 12)])
      ];
      node.replaceChildren(...rows.flatMap(([name, value]) => [el("dt", { text: name }), el("dd", { text: value, title: value })]));
    });
    return node;
  }

  /* ---- second row: slice, jumps to notable bins, eras ---- */

  function sliceBar() {
    const jumps = [jump("Peak B", "peak", "Bin with the most background", () => now.peak.background,
      b => amountText(now.value.background.get(b), plain()))];
    if (hasSignals()) {
      const ofSignal = value => b => ratioText(value(now.signal.y[b], now.total.y[b]));
      jumps.unshift(jump("Peak S", "peak", "Bin with the most signal", () => now.peak.signal,
        b => amountText(isRatio() ? now.signal.y[b] : signalAmount([b]), plain())));
      jumps.push(jump("Peak S/B", "peak-sb", "Bin with the highest S/B", () => now.peak.sb, ofSignal(ratio), bareNote));
      const root = jump("Peak S/√B", "peak-ssb", QUANTITIES.ssb.hint, () => now.peak.ssb, ofSignal(rootRatio), bareNote);
      onRefresh(() => show(root, state.ratioToRoot));
      jumps.push(root);
    }
    return el("div.yr-slice-bar", {}, [
      el("div.yr-slice-left", {}, [
        ...model.view.split.length ? [sliceStepper(), separator()] : [],
        el("div.yr-slice-jumps", {}, [model.runs.some(run => run.hasRaw) && emptyJump(), ...jumps])]),
      el("div.yr-slice-meta", {}, eraButtons())
    ]);
  }
  // Next to a ratio, S and B are shown as yields.
  const plain = () => isRatio() ? "weighted" : now.quantity;

  function sliceStepper() {
    const choice = stepper("is-slice", "Part of the bins", i => set({ slice: now.slices[i].key, pin: -1, hover: -1 }));
    choice.node.classList.add("yr-is-slice");
    onRefresh(() => {
      const { slices, slice } = now;
      choice.sync(slices.map(s => s.label), slices.indexOf(slice), slices.map(s => s.group));
    });
    return el("div.yr-sig-inline", {}, [el("span.yr-era-lbl", { text: "Slice" }), choice.node]);
  }

  // A button that selects the bin that find() returns. text(bin) describes it, note() adds to the hint.
  function jump(name, kind, title, find, text, note = () => "") {
    const node = button("yr-jump-link.yr-act-" + kind, "", "", () => goTo(find()));
    onRefresh(() => {
      const bin = find();
      node.title = title + note();
      node.textContent = name + " · " + (bin >= 0 ? text(bin) : now.gap === "…" ? "…" : "—");
      node.disabled = bin < 0;
    });
    return node;
  }
  function emptyJump() {
    const node = button("yr-jump-link.yr-act-zero", "", "First bin without any raw background event", () => goTo(now.empty[0]));
    onRefresh(() => {
      node.textContent = "0-raw: " + now.empty.length;
      node.disabled = !now.empty.length;
      node.classList.toggle("has-zero", now.empty.length > 0);
    });
    return node;
  }

  function eraButtons() {
    const group = el("div.yr-era-group"), text = el("span.yr-meta-text");
    onRefresh(() => {
      const { eras } = now.run, count = plural(now.bins.length, "bin") + " · ";
      const pills = eras.map((era, i) => el("button.yr-era-pill" + (now.eraOn[i] ? ".is-on" : ""), {
        type: "button", text: era.label, "aria-pressed": String(now.eraOn[i]), onclick: () => toggleEra(era.key),
        title: "Toggle " + era.label + (era.lumi_fb === null ? "" : " (" + era.lumi_fb + " fb⁻¹)")
      }));
      group.replaceChildren(...eras.length > 1 ? [el("span.yr-era-lbl", { text: "Eras" }), ...pills, separator()] : []);
      text.textContent = count + now.eraText;
      text.dataset.widest = count + model.eraText(state.run, eras.map(() => true));
    });
    return [group, text];
  }
  function toggleEra(key) {
    toggle(state.erasOff, key);
    refresh();
  }

  /* ---- the signal: model, x and y, or a plain list where the points form no grid ---- */

  // The models with signals. isGrid: every point has its own x and y, so that two steppers can reach it.
  function signalModels() {
    return model.models.map((about, i) => {
      const points = model.signals.filter(s => s.modelIdx === i), places = new Set(points.map(p => p.x + "|" + p.y));
      const values = axis => [...new Set(points.map(p => p[axis]))].sort((a, b) => a - b);
      const isGrid = places.size === points.length && points.every(p => p.x !== null && p.y !== null);
      return { about, points, isGrid, x: values("x"), y: values("y") };
    }).filter(m => m.points.length);
  }
  // The closest of some points to (x, y), each axis measured in units of its own range.
  function closest(m, points, { x, y }) {
    const span = axis => m[axis][m[axis].length - 1] - m[axis][0] || 1;
    const far = p => Math.abs(p.x - x) / span("x") + Math.abs(p.y - y) / span("y");
    return points.reduce((best, p) => far(p) < far(best) ? p : best);
  }

  function signalControl() {
    const models = signalModels(), current = () => model.signals[state.signal];
    const active = () => models.find(m => m.points.includes(current()));
    const which = chooser("is-model", "Signal model", i => {
      const m = models[i], before = current(), isNear = m.isGrid && before.x !== null && before.y !== null;
      selectSignal((isNear ? closest(m, m.points, before) : m.points[0]).idx);
    });
    // Steps along one axis. Where the grid has no such point, the other coordinate moves too and flashes.
    const step = (axis, other, i) => {
      const m = active(), before = current(), value = m[axis][i];
      const point = closest(m, m.points.filter(p => p[axis] === value), { ...before, [axis]: value });
      selectSignal(point.idx);
      if (point[other] !== before[other]) flash(axes.find(q => q.axis === other).choice.chip);
    };
    const axes = [["x", "y", "First"], ["y", "x", "Second"]].map(([axis, other, word]) => {
      const name = el("span.yr-sig-lbl"), title = word + " coordinate of the signal";
      const choice = stepper("is-" + axis, title, i => step(axis, other, i));
      return { axis, name, choice, node: el("span.yr-sig-axis", {}, [name, choice.node]) };
    });
    const list = stepper("is-fallback", "Signal point", i => selectSignal(active().points[i].idx));

    onRefresh(() => {
      const m = active(), signal = current(), titles = axes.map(({ axis }) => titleParts(m.about[axis + "_title"]));
      // without the subscript, as long as this leaves two different names
      const [full, brief] = [titles.map(([word]) => word), titles.map(([word]) => word.split("_")[0])];
      which.sync(models.map(q => q.about.label), models.indexOf(m));
      for (const [i, { axis, name, choice, node }] of axes.entries()) {
        const unit = titles[i][1], after = axis === "x" && unit ? " " + unit : "";
        name.textContent = (brief[0] === brief[1] ? full : brief)[i];
        node.title = m.about[axis + "_title"];
        if (m.isGrid) choice.sync(m[axis].map(v => short(v) + after), m[axis].indexOf(signal[axis]));
        show(node, m.isGrid);
      }
      if (!m.isGrid) list.sync(m.points.map(p => p.label), m.points.indexOf(signal));
      show(list.node, !m.isGrid);
    });
    return el("div.yr-sig-inline", {}, [
      el("span.yr-dot.yr-dot-sig"), el("span.yr-sig-lbl.yr-sig-word", { text: "Model" }), which.node,
      ...axes.map(({ node }) => node), list.node
    ]);
  }
  function selectSignal(idx) {
    if (model.signals[idx].model !== contourModel().key) state.zoom = null;
    set({ signal: idx, point: -1 });
  }
  function flash(node) {
    node.classList.add("is-snapped");
    setTimeout(() => node.classList.remove("is-snapped"), 650);
  }

  /* ---- the background: split by process or source, one button per part ---- */

  function splitSwitch() {
    if (!model.sources.length) return null;
    const choices = [
      ["process", "By Process", "Split the background by process"], ["source", "By Source", "Split the background by source"]];
    const seg = segmented(choices, partition => {
      if (partition !== state.partition) set({ partition, partsOff: new Set(), part: null });
    }, { "aria-label": "Split of the background" }, "yr-sub-seg");
    onRefresh(() => seg.sync(state.partition));
    return seg.node;
  }

  function partButtons() {
    const node = el("div.yr-leg-pills-wrap");
    onRefresh(() => {
      const pills = now.parts.map(({ key, label, color, on }) => el("button.yr-leg-pill" + (on ? "" : ".is-disabled"), {
        type: "button", "data-part": key, "aria-pressed": String(on),
        title: on ? "Hover to highlight " + label + " · Click to leave it out" : "Click to bring " + label + " back",
        onmouseenter: () => on && highlight(key), onmouseleave: () => highlight(null),
        onclick: () => { toggle(state.partsOff, key); set({ part: null }); }
      }, [swatch(color), label]));
      const all = button("yr-jump-link.yr-all-btn", "All", "Bring back all parts of the background",
        () => set({ partsOff: new Set(), part: null }));
      all.disabled = now.on.length === now.parts.length;
      node.replaceChildren(...pills, all);
    });
    return node;
  }

  // Highlights one part everywhere without rebuilding anything: a rebuilt button would lose the mouse.
  function highlight(key) {
    if (key === state.part) return;
    state.part = key;
    markParts();
    ui.badges();
    drawPanels();
    drawHistograms();
  }
  function markParts() {
    for (const node of root.querySelectorAll("[data-part]")) {
      node.classList.toggle("is-hi", node.dataset.part === state.part);
      node.classList.toggle("is-dim", !!state.part && node.dataset.part !== state.part);
    }
  }

  /* ---- the stage: table or plots, with the sums above and the contour beside it ---- */

  function stage() {
    ui.signal = hasSignals() ? signalControl() : null;
    ui.split = splitSwitch();
    ui.parts = partButtons();
    ui.expand = expandButton();
    ui.table = tableElement();
    ui.scroller = el("div.yr-table-scroll", {}, ui.table);
    ui.tableBar = el("div.yr-card-legend");
    ui.tablePane = el("div.yr-yt-pane", {}, [ui.tableBar, ui.scroller]);
    const panels = [hasSignals() && plotPanel("signal", "Signal"), plotPanel("background", "Background")];
    ui.plots = el("div.yr-dual-pane" + (hasSignals() ? "" : ".is-single"), {}, panels);
    ui.stage = el("div.yr-stage-wrap", {}, [ui.tablePane, ui.plots]);
    ui.shell = el("div.yr-stage-shell", {}, [
      el("div.yr-top-band", {}, [el("div.yr-stage-left", {}, [stageHead(), ui.stage]), hasLimits() && contourColumn()]),
      inspector(), ...histogramRow()
    ]);
    onMark(drawPanels);
    return ui.shell;
  }

  function stageHead() {
    const modes = segmented([["table", "Yield Table"], ["3d", "3D"], ["2d", "2D"]], showMode, { "aria-label": "View" });
    const summary = ui.summary = el("span.yr-stage-summary"), camera = cameraButtons(), gap = separator();
    const scale = el("div.yr-plot-scale-group", {}, [logCheck(), hasSignals() && shareCheck()]);
    const centre = el("div.yr-stage-center", {}, [summary, camera, gap, scale]);
    onRefresh(() => {
      const { mode, minYield } = state, minimum = now.quantity === "weighted" && minYield > 0 && "min ≥ " + minYield;
      modes.sync(mode);
      centre.classList.toggle("is-rigid", mode === "3d");
      show(summary, mode !== "3d");
      show(camera, mode === "3d");
      show(gap, mode !== "table");
      show(scale, mode !== "table");
      summary.textContent = [now.slice.label, now.grid.name, QUANTITIES[now.quantity].name, minimum].filter(Boolean).join(" · ");
      summary.title = summary.textContent;
    });
    return el("div.yr-stage-head", {}, [modes.node, centre, sumBadges()]);
  }

  // The sums over the shown bins, for the badges and the exported figures.
  function signalSum() {
    const isRaw = now.quantity === "raw", name = (isRaw ? "Raw " : "Σ") + "S";
    if (now.gap) return name + (now.gap === "…" ? " = …" : ": " + now.gap);
    const sum = add(now.signal, now.bins), quiet = now.quiet.length > 2 ? plural(now.quiet.length, "era") : now.quiet.join(", ");
    const text = isRatio() ? "Max " + QUANTITIES[now.quantity].name + " " + ratioText(now.max.signal)
      : name + " = " + (isRaw ? countText(sum.raw) : yieldText(sum.y));
    return text + (quiet ? " (no events in " + quiet + ")" : "");
  }
  function backgroundSum() {
    const isRaw = now.quantity === "raw", all = add(now.total, now.bins), only = now.on.find(part => part.key === state.part);
    const sum = only ? add(only.table, now.bins) : all, text = isRaw ? countText(sum.raw) : yieldText(sum.y);
    const share = isRaw || !(all.y > TINY) ? "" : only ? percent(sum.y, all.y, 0)
      : now.fake ? percent(add(now.fake, now.bins).y, all.y, 0) + " fake" : "";
    return (only ? only.label + ": " : (isRaw ? "Raw " : "Σ") + "B = ") + text + (share && " (" + share + ")");
  }
  const sumTexts = () => ({ signal: hasSignals() && signalSum(), background: backgroundSum() });

  function sumBadges() {
    const signal = hasSignals() && el("span.yr-sum-badge.yr-sum-sig");
    const background = el("span.yr-sum-badge.yr-sum-bkg" + (hasFakes() ? "" : ".is-no-fake"));
    ui.badges = () => {
      background.textContent = backgroundSum();
      if (!signal) return;
      signal.textContent = signalSum();
      signal.title = model.signals[state.signal].label + (now.quiet.length ? " · no events in " + now.quiet.join(", ") : "")
        + (isRatio() ? bareNote() : "");
    };
    onRefresh(ui.badges);
    return el("div.yr-stage-badges", {}, [signal, background, hasLimits() && contourTab()]);
  }

  // The signal control and the background buttons exist once. They move to the view that is shown.
  function placeControls() {
    const isTable = state.mode === "table", { signal, background } = ui.panels;
    const inBar = [isTable && !state.contour && ui.signal, ui.split, isTable && ui.expand, ui.parts].filter(Boolean)
      .flatMap((node, i) => i ? [separator(), node] : [node]);
    if (isTable) ui.tableBar.replaceChildren(...inBar);
    else background.bar.replaceChildren(background.tag, ...inBar);
    if (state.contour && ui.signal) ui.contourBar.append(ui.signal);
    else if (!isTable && ui.signal) signal.tag.after(ui.signal);
    show(ui.tablePane, isTable);
    show(ui.plots, !isTable);
    show(ui.contourTab, !state.contour);
    ui.shell.classList.toggle("is-contour-open", state.contour);
  }
  function rearrange(change) {
    Object.assign(state, change);
    placeControls();
    refresh();
    sizeStage();
    scrollToBin(state.pin);
  }
  const showMode = mode => rearrange({ mode });
  const showContour = open => rearrange({ contour: open });

  // Table and plots get the same height, so that nothing below moves when the view changes.
  function sizeStage() {
    const width = Math.max(300, ui.stage.clientWidth), isPair = hasSignals();
    const stacked = isPair && (window.innerWidth <= 920 || width <= 660);
    const height = clamp(Math.round((isPair && !stacked ? width / 2 : width) / 2), 284, 314);
    ui.plots.classList.toggle("is-stacked", stacked);
    ui.shell.classList.toggle("is-compact", width < 1100);
    ui.scroller.style.maxHeight = height + "px";
    Object.values(ui.panels).forEach(panel => { panel.wrap.style.height = height + "px"; });
  }
  /* ---- the table ---- */

  const BLUE = "#2d5f9a";
  const isClosed = block => block.n > 1 && !state.openColumns.has(block.key);
  const chevron = open => el("span.yr-yt-chev", { text: open ? "▾" : "▸" });
  const classes = (...names) => names.filter(Boolean).map(name => "." + name).join("");
  let cellsOf = new Map();       // bin -> the cells that show it
  let placeOf = new Map();       // cell -> { bins, block }, or { row } for the cells that open a row

  // A closed block is one column with the sum of its bins, an open one has a column for every bin.
  function tableColumns() {
    const { blocks, cols } = now.grid;
    return blocks.flatMap((block, i) => {
      if (isClosed(block)) return [{ block, closed: true, starts: i > 0, bins: block.bins }];
      return cols.slice(block.from, block.from + block.n).map((col, k) => (
        { block, closed: false, starts: i > 0 && !k, lines: col.lines, bins: col.bins.map(b => b < 0 ? [] : [b]) }));
    });
  }

  // The lines of one row: signal and background, and the parts of the background when the row is open.
  // A ratio is a single line that opens into S and B.
  function tableLines(row) {
    const signal = { color: css(signalShades().accent), gap: now.gap, table: now.signal, value: signalAmount };
    const yields = table => ({ table, value: bins => add(table, bins).y, quantity: "weighted" });
    const background = table => ({ table, value: bins => backgroundAmount(table, bins) });
    const lines = isRatio() ? [
      { kind: "sig", label: QUANTITIES[now.quantity].axis, ...signal, opens: true },
      { kind: "comp", label: "Signal (S)", ...signal, ...yields(now.signal) },
      { kind: "comp", label: "Total Bkg (B)", color: BLUE, ...yields(now.total) }
    ] : [
      ...hasSignals() ? [{ kind: "sig", label: "Signal", ...signal }] : [],
      { kind: "bkg", label: "Total Bkg", color: BLUE, ...background(now.total), opens: now.on.length > 0 },
      ...now.on.map(({ key, label, color, table }) => ({ kind: "comp", label, color, part: key, ...background(table) }))
    ];
    return lines.filter(line => line.kind !== "comp" || state.openRows.has(row.key));
  }

  // Tint of a cell at zero, what the largest value adds, and from which share on the number is bold.
  const TINTS = {
    light: {
      sig: { bin: [0.06, 0.30, 0.42], block: [0.07, 0.31, 0.30] },
      bkg: { bin: [0.04, 0.20, 0.55], block: [0.05, 0.22, 0.45] }
    },
    dark: {
      sig: { bin: [0.08, 0.34, 0.42], block: [0.09, 0.34, 0.30] },
      bkg: { bin: [0.07, 0.24, 0.55], block: [0.07, 0.25, 0.45] }
    }
  };
  // Text, class and tint of one cell. `largest` holds the largest value of single bins and of closed blocks.
  function tableCell(line, bins, closed, largest) {
    if (!bins.length) return { text: "·", cls: "is-zero" };
    if (line.gap) return { text: "…", cls: "is-zero" };
    const quantity = line.quantity || now.quantity, v = aboveMinimum(line.value(bins)), nothing = !(Math.abs(v) >= TINY);
    const text = nothing && quantity === "weighted" && !isZeroSum(line.table, bins) ? "—" : amountText(v, quantity);
    if (line.kind === "bkg" && quantity === "raw") {
      const empty = bins.filter(b => !now.total.raw[b]).length;
      if (empty) return { text, cls: v ? "is-has-zero-inside" : "is-zero-raw", title: plural(empty, "bin") + " with 0 raw bkg" };
    }
    if (line.kind === "bkg" && quantity === "effective" && v < 1) return { text, cls: "is-low-eff" };
    if (nothing) return { text, cls: "is-zero" };
    if (line.kind === "comp") return { text };
    return { text, ...tintOf(line.kind, v, closed ? "block" : "bin", largest) };
  }
  function tintOf(kind, v, size, largest) {
    const [base, more, bold] = TINTS[isDark() ? "dark" : "light"][kind][size], share = clamp(v / largest[kind][size], 0, 1);
    const color = kind === "sig" ? signalShades().accent : isDark() ? [96, 165, 250] : rgb(BLUE);
    return { cls: share >= bold ? "is-peak" : "", tint: css(color, base + more * share) };
  }

  function drawTable() {
    if (state.mode !== "table") return;
    buildTable();
    markTable();
    markParts();
  }

  function buildTable() {
    const { rows } = now.grid, columns = tableColumns(), [head, body] = ui.table.children;
    const closed = columns.filter(col => col.closed).flatMap(col => col.bins).filter(bins => bins.length);
    const most = value => Math.max(TINY, ...closed.map(bins => aboveMinimum(value(bins))).filter(isFinite));
    const largest = {
      sig: { bin: Math.max(TINY, now.max.signal), block: now.signal ? most(signalAmount) : 1 },
      bkg: { bin: Math.max(TINY, now.max.background), block: most(bins => backgroundAmount(now.total, bins)) }
    };
    cellsOf = new Map();
    placeOf = new Map();
    head.replaceChildren(...tableHead(columns));
    body.replaceChildren(...rows.flatMap((row, r) => tableRow(row, r, columns, largest)));
    if (!rows.length) body.append(el("tr", {}, el("td.yr-empty", { colspan: 4, text: "No bins in this part." })));
    ui.expand.textContent = rows.every(row => state.openRows.has(row.key)) ? "Collapse" : "Expand all";
    ui.expand.disabled = !now.on.length && !isRatio();
  }
  // Remembers that `cell` shows these bins, so that they can be marked there.
  const shows = (cell, bins) => bins.forEach(bin => cellsOf.has(bin) ? cellsOf.get(bin).push(cell) : cellsOf.set(bin, [cell]));

  // One line of block titles and, where a block is open, a second line with the cuts of its columns.
  function tableHead(columns) {
    const single = columns.filter(col => !col.closed && col.block.n > 1), rowspan = single.length ? 2 : null;
    const sum = isRatio() ? "Row" : now.quantity === "effective" ? "Row N_eff" : "Sum";
    const titles = [now.grid.rowTitle, isRatio() ? "Metric" : "Component", sum];
    const fixed = titles.map((text, i) => el("th.yr-yt-st" + (i + 1), { rowspan, text, title: text }));
    const first = el("tr.yr-yt-h1", {}, [...fixed, ...now.grid.blocks.map((block, i) => blockTitle(block, i > 0, rowspan))]);
    if (!single.length) return [first];
    return [first, el("tr.yr-yt-h2", {}, single.map(({ starts, lines }) => el("th" + classes(starts && "yr-yt-blk-start"),
      { title: lines.join(" · ") }, (lines.length ? lines : ["·"]).map(text => el("span.yr-yt-subline", { text })))))];
  }
  function blockTitle(block, starts, rowspan) {
    const { n, label } = block, many = n > 1, closed = isClosed(block);
    const content = [many && chevron(!closed), el("span", { text: label }), closed && el("span.yr-yt-colcnt", { text: "(" + n + ")" })];
    const th = el("th" + classes(many && "yr-yt-colgrp-th", starts && "yr-yt-blk-start", closed && "is-col-collapsed"), {
      colspan: closed ? null : n, rowspan: closed || !many ? rowspan : null, onclick: many && (() => toggleBlock(block)),
      title: many && "Click to " + (closed ? "expand " + label + " (" + n + " bins)" : "collapse " + label)
    }, el("span.yr-yt-colgrp-inner", {}, content));
    if (closed) shows(th, block.bins.flat());
    return th;
  }

  function tableRow(row, r, columns, largest) {
    const lines = tableLines(row), isLast = r === now.grid.rows.length - 1;
    const name = el("td.yr-yt-st1.yr-yt-grp" + classes(isLast && "is-last-grp"),
      { rowspan: lines.length, title: row.label, text: row.label });
    return lines.map((line, i) => {
      const tr = el("tr" + classes("is-" + line.kind + "-row", r % 2 && "is-alt-grp", !i && "is-grp-start"), { "data-part": line.part });
      if (!i) tr.append(name);
      tr.append(...lineTitle(line, row));
      // a reason is one sentence across the row, not a dash in every cell
      if (line.gap && line.gap !== "…") tr.append(gapCell(line.gap, columns.length));
      else tr.append(...columns.map(column => tableTd(line, column, column.bins[r], largest)));
      return tr;
    });
  }
  const gapCell = (gap, colspan) => el("td.yr-yt-gap", { colspan }, el("span", { text: now.run.label + ": " + gap }));

  // Name and sum of a line. They open and close the row where there is something to open.
  function lineTitle(line, row) {
    const { label, color, opens, gap } = line, isOpen = state.openRows.has(row.key), cls = classes(opens && "yr-yt-toggle");
    const title = opens ? "Click to " + (isOpen ? "close" : "open") + " the breakdown (Tab)" : null;
    const sum = !gap ? amountText(line.value(row.bins), line.quantity) : gap === "…" ? "…" : "—";
    const inner = el("span.yr-yt-comp-inner", {}, [opens && chevron(isOpen), swatch(color), label]);
    const cells = [el("td.yr-yt-st2" + cls, { title: title || label }, inner), el("td.yr-yt-st3" + cls, { title, text: sum })];
    if (opens) cells.forEach(td => placeOf.set(td, { row }));
    return cells;
  }

  function tableTd(line, { block, closed, starts }, bins, largest) {
    const { text, cls, tint, title } = tableCell(line, bins, closed, largest);
    const about = closed && block.label + " (" + plural(bins.length, "bin") + ") · click to inspect, double-click to expand";
    const td = el("td" + classes(closed ? "yr-yt-col-collapsed" : "yr-yt-cell", starts && "yr-yt-blk-start", cls), {
      text, style: tint && "background-color:" + tint, title: [about, title].filter(Boolean).join(" · ") || null
    });
    if (bins.length) {
      placeOf.set(td, { bins, block: closed && block });
      shows(td, bins);
    }
    return td;
  }

  function markTable() {
    for (const [name, bin] of [["is-hover-col", state.hover], ["is-pin-col", state.pin]]) {
      ui.table.querySelectorAll("." + name).forEach(cell => cell.classList.remove(name));
      (cellsOf.get(bin) || []).forEach(cell => cell.classList.add(name));
    }
  }

  // The bin a cell stands for: in a closed block the one with the most signal, or with the most background.
  function mainBin(bins) {
    const best = now.signal ? argMax(bins, b => now.signal.y[b]) : -1;
    return best >= 0 ? best : argMax(bins, b => now.total.y[b], -Infinity);
  }

  function tableElement() {
    const body = el("tbody"), placeAt = event => placeOf.get(event.target.closest("td")) || {};
    body.addEventListener("mouseover", event => hover(mainBin(placeAt(event).bins || [])));
    body.addEventListener("mouseleave", () => hover(-1));
    body.addEventListener("click", event => {
      const { row, bins } = placeAt(event);
      if (row) toggleRow(row);
      if (bins) pin(bins.includes(state.pin) ? -1 : mainBin(bins));
    });
    body.addEventListener("dblclick", event => {
      const { bins, block } = placeAt(event);
      if (!bins) return;
      pin(mainBin(bins));
      if (block) toggleBlock(block); else showMode("3d");
    });
    onRefresh(drawTable);
    onMark(markTable);
    return el("table.yr-yt", {}, [el("thead"), body]);
  }

  function toggleRow(row) {
    toggle(state.openRows, row.key);
    drawTable();
  }
  function toggleBlock(block) {
    toggle(state.openColumns, block.key);
    drawTable();
    if (block.bins.some(bins => bins.includes(state.pin))) scrollToBin(state.pin);
  }
  function expandButton() {
    return button("yr-btn.yr-btn-sm.yr-expand-btn", "Expand all", "Open or close the breakdown of all rows", () => {
      const keys = now.grid.rows.map(row => row.key), isOpen = keys.every(key => state.openRows.has(key));
      keys.forEach(key => isOpen ? state.openRows.delete(key) : state.openRows.add(key));
      drawTable();
    });
  }

  // Scrolls the table until the bin is clear of the fixed titles on the left and at the top.
  function scrollToBin(bin) {
    const cell = (cellsOf.get(bin) || []).find(node => node.tagName === "TD"), view = ui.scroller;
    if (state.mode !== "table" || !cell) return;
    const left = cell.offsetLeft, right = left + cell.offsetWidth, top = cell.offsetTop, head = ui.table.tHead.offsetHeight;
    const side = total([1, 2, 3].map(i => ui.table.querySelector("th.yr-yt-st" + i).offsetWidth));
    if (left < view.scrollLeft + side) view.scrollLeft = left - side - 12;
    else if (right > view.scrollLeft + view.clientWidth) view.scrollLeft = right - view.clientWidth + 16;
    if (top < view.scrollTop + head || top + 40 > view.scrollTop + view.clientHeight) view.scrollTop = top - head - 12;
  }

  // Moves the selection by one column or one row and skips empty cells. In the table a closed block counts as one column.
  function step(dx, dy) {
    const { grid } = now, { rows, cols } = grid, start = shownBin();
    const columns = state.mode === "table" ? tableColumns() : cols.map(col => ({ bins: col.bins.map(b => b < 0 ? [] : [b]) }));
    if (start < 0) return goTo(rows.flatMap((_, r) => columns.flatMap(col => col.bins[r]))[0] ?? -1);
    const [row, col] = grid.place.get(start);
    let c = columns.findIndex(q => q.bins[row].includes(start)) + dx, r = row + dy;
    for (; columns[c] && rows[r]; c += dx, r += dy) {
      // up and down stay in the column, or take the closest one with a bin in this row
      const near = dy ? range(columns.length).sort((a, b) => Math.abs(a - c) - Math.abs(b - c)) : [c];
      const hit = near.find(k => columns[k].bins[r].length);
      if (hit === undefined) continue;
      const bins = columns[hit].bins[r], same = cols[col].bins[r];
      return goTo(dy && bins.includes(same) ? same : dx < 0 || hit < c ? bins[bins.length - 1] : bins[0]);
    }
  }
  /* ---- the plots: two panels, one camera ---- */

  ui.panels = {};
  function plotPanel(side, name) {
    const isSignal = side === "signal", canvas = el("canvas.yr-canvas"), wrap = el("div.yr-canvas-wrap", {}, canvas);
    const mark = el("span.yr-dot.yr-dot-" + (isSignal ? "sig" : "bkg")), word = el("span", { text: name });
    const tag = el("span.yr-panel-tag", {}, [mark, word]);
    const scale = isSignal && el("span.yr-leg-grad", { title: "Colour of the bars" }, ["Low", el("span.yr-grad-bar"), "Peak"]);
    const bar = el("div.yr-card-legend", {}, [tag, scale]), panel = { bar, tag, wrap, canvas, areas: [] };
    ui.panels[side] = panel;
    onRefresh(() => {
      if (scale) scale.classList.toggle("is-hidden", state.mode !== "3d");
      word.textContent = !isSignal && state.contour ? "Bkg" : name;
    });
    movePlots(panel);
    return el("div.yr-pane-col" + (isSignal ? ".has-divider" : ""), {}, [bar, wrap]);
  }

  const drawPanels = onFrame(() => {
    if (state.mode === "table") return;
    for (const [side, panel] of Object.entries(ui.panels)) {
      const width = panel.wrap.clientWidth, height = panel.wrap.clientHeight;
      panel.areas = drawPanel(prepare(panel.canvas, width, height), width, height, side, true);
    }
  });

  let flight = 0;                // the running camera animation
  function moveCamera(target) {
    const from = { ...state.camera }, start = performance.now(), way = key => target[key] - from[key];
    const turn = (way("yaw") + 3 * Math.PI) % (2 * Math.PI) - Math.PI;                 // the short way round
    cancelAnimationFrame(flight);
    const frame = time => {
      const t = clamp((time - start) / 240, 0, 1), ease = 1 - (1 - t) ** 3;
      for (const key of Object.keys(target)) state.camera[key] = from[key] + (key === "yaw" ? turn : way(key)) * ease;
      drawPanels();
      if (t < 1) flight = requestAnimationFrame(frame);
    };
    flight = requestAnimationFrame(frame);
  }
  function zoomPlots(factor) {
    state.camera.zoom = clamp(state.camera.zoom * factor, 0.55, 2.8);
    drawPanels();
  }
  function cameraButtons() {
    const small = (text, title, action) => button("yr-btn.yr-btn-sm", text, title, action);
    return el("div.yr-cam-group", {}, [
      ...Object.keys(CAMERAS).map(name => small(name, name + " view", () => moveCamera(CAMERAS[name]))),
      small("−", "Zoom out", () => zoomPlots(0.86)), small("+", "Zoom in", () => zoomPlots(1.16)),
      small("Reset", "Reset the camera", () => moveCamera(CAMERAS.Iso))
    ]);
  }

  const pointerAt = (canvas, event) => {
    const box = canvas.getBoundingClientRect();
    return [event.clientX - box.left, event.clientY - box.top];
  };
  /* Mouse handling that both plots and the contour share: drag(dx, dy) while a button is down and the mouse has moved
     more than 4 pixels, click(x, y) when it has not, move(x, y) without a button, leave() at the end. */
  function onPointer(canvas, { start, drag, click, move, leave }) {
    let from = null, moved = false;
    const end = () => { from = null; canvas.classList.remove("is-dragging"); };
    canvas.addEventListener("pointerdown", event => {
      if (event.button !== 0 && event.button !== 2) return;
      from = [event.clientX, event.clientY];
      moved = false;
      canvas.setPointerCapture(event.pointerId);
      start(event);
    });
    canvas.addEventListener("pointermove", event => {
      if (!from) return move(...pointerAt(canvas, event));
      const dx = event.clientX - from[0], dy = event.clientY - from[1];
      moved = moved || Math.hypot(dx, dy) > 4;
      if (moved) canvas.classList.add("is-dragging");
      if (moved) drag(dx, dy);
    });
    canvas.addEventListener("pointerup", event => {
      if (from && !moved) click(...pointerAt(canvas, event));
      end();
    });
    canvas.addEventListener("pointercancel", end);
    canvas.addEventListener("pointerleave", () => { if (!from) leave(); });
  }

  function movePlots(panel) {
    const { canvas } = panel;
    let before = null, isPan = false;
    onPointer(canvas, {
      start(event) {
        cancelAnimationFrame(flight);
        before = { ...state.camera };
        isPan = event.shiftKey || event.button === 2;
      },
      drag(dx, dy) {
        if (state.mode !== "3d") return;
        const { panX, panY, yaw, pitch } = before;
        Object.assign(state.camera, isPan ? { panX: panX + dx, panY: panY + dy }
          : { yaw: yaw - 0.0082 * dx, pitch: clamp(pitch + 0.0072 * dy, 0.09, 1.46) });
        drawPanels();
      },
      click(x, y) {
        const bin = binAt(panel.areas, x, y);
        pin(bin === state.pin ? -1 : bin);
      },
      move(x, y) {
        const bin = binAt(panel.areas, x, y);
        canvas.classList.toggle("is-hovering", bin >= 0);
        hover(bin);
      },
      leave() { hover(-1); }
    });
    canvas.addEventListener("contextmenu", event => { if (state.mode === "3d") event.preventDefault(); });
    canvas.addEventListener("wheel", event => {
      if (state.mode !== "3d") return;
      event.preventDefault();
      zoomPlots(event.deltaY < 0 ? 1.09 : 0.917);
    }, { passive: false });
  }

  /* ---- the inspector: name and cuts of the marked bin, its numbers, the parts of its background ---- */

  // The cuts of a bin in words, the split dimensions first.
  function cutTexts(bin) {
    const split = splitDims(), dims = [...split, ...model.dims.filter(dim => !split.includes(dim))];
    const text = dim => valueText(dim, dim.at[bin], dim.label) + (dim.ranges && dim.unit ? " " + dim.unit : "");
    return dims.filter(dim => dim.at[bin] >= 0).map(text);
  }

  function inspector() {
    const left = el("div.yr-insp-left"), centre = el("div.yr-insp-center"), right = el("div.yr-insp-right"), tip = numberTip();
    const node = el("div.yr-inspector", {}, [left, centre, right]);
    const box = ({ cls, label, value, head, body }) => {
      const words = /^[a-z]/i.test(value) ? ".is-note" : "", content = [
        el("span.yr-kpi-lbl", { text: label }), el("span.yr-kpi-val" + words, { text: value })];
      return el("div.yr-kpi." + cls, { onmouseenter: event => tip.show(event.target, head, body), onmouseleave: tip.hide }, content);
    };
    onMark(() => {
      const bin = shownBin();
      node.classList.toggle("is-pinned", state.pin >= 0);
      node.classList.toggle("has-ssb", state.ratioToRoot);
      tip.hide();
      left.replaceChildren(...binName(bin));
      const cuts = left.querySelector(".yr-insp-attr-strip");
      if (cuts) cuts.classList.toggle("is-cut", cuts.scrollWidth > cuts.clientWidth);
      centre.replaceChildren(el("div.yr-kpi-strip" + (bin < 0 ? ".is-idle" : ""), {}, keyNumbers(bin).map(box)));
      right.replaceChildren(partValues(bin));
      countHidden(right.firstChild);
      markParts();
    });
    return node;
  }

  function binName(bin) {
    if (bin < 0) return [
      el("span.yr-insp-idle-msg", { text: "Hover any bin above to inspect" }),
      el("span.yr-insp-idle-sub", { text: "Click a bin to select · Click bin name to copy" })];
    const { key } = model.bins[bin], cuts = cutTexts(bin);
    const code = el("code.yr-bin-code", { title: key + " · click to copy", onclick: () => copy(key, code) },
      [key, el("span.yr-bin-code-toast", { text: "Copied!" })]);
    return [code, el("div.yr-insp-attr-strip", { title: cuts.join(" · ") }, cuts.map(text => el("span.yr-attr-tag", { text })))];
  }
  async function copy(text, node) {
    try { await navigator.clipboard.writeText(text); } catch (error) { copyByHand(text); }
    node.classList.add("is-copied");
    setTimeout(() => node.classList.remove("is-copied"), 1050);
  }
  // Browsers block the clipboard on some pages that are opened as files.
  function copyByHand(text) {
    const area = el("textarea", { style: "position:fixed;opacity:0" });
    area.value = text;
    document.body.append(area);
    area.select();
    document.execCommand("copy");
    area.remove();
  }

  // The numbers in the middle, each with a longer explanation. Without a bin the values are dashes.
  function keyNumbers(bin) {
    const quantity = plain(), isBin = bin >= 0, kind = { raw: " (Raw)", effective: " (Eff)" }[quantity];
    const b = isBin ? add(now.total, [bin]) : null, s = isBin && now.signal ? add(now.signal, [bin]) : null;
    const value = sum => quantity === "raw" ? countText(sum.raw)
      : quantity === "effective" ? effectiveText(effective(sum)) : withError(sum.y, sum.e2);
    const list = [
      { cls: "is-bkg" + (b && quantity === "raw" && !b.raw ? ".is-zero-raw" : ""), label: kind ? "Bkg" + kind : "Background",
        value: b ? value(b) : "—", ...explained("Background", b) }];
    if (hasSignals()) {
      const text = s ? value(s) : isBin && now.gap || "—";
      list.unshift({ cls: "is-sig", label: "Signal" + (kind || ""), value: text, ...explained("Signal", s) });
      list.push(...ratioNumbers(s, b));
    }
    if (hasFakes()) list.push({
      cls: "is-fake", label: "Fake", value: b && now.fake ? percent(now.fake.y[bin], b.y, 1) : "—", head: "Fake share of the background",
      body: now.fake ? "Part of the weighted background from the sources marked as fake." : "Not known while processes are switched off."
    });
    return list;
  }
  function ratioNumbers(s, b) {
    const signal = s ? `Signal (${yieldText(s.y)})` : "Weighted signal", below = b ? ` (${yieldText(b.y)}).` : ".";
    const text = value => s ? ratioText(value(s.y, b.y)) : "—";
    const list = [{
      cls: "is-sb", label: "S / B", value: text(ratio), head: "Signal-to-background ratio S / B",
      body: signal + " divided by the total background" + below
    }];
    if (state.ratioToRoot) list.push({
      cls: "is-ssb", label: "S / √B", value: text(rootRatio), head: QUANTITIES.ssb.hint,
      body: signal + " divided by the square root of the total background" + below
    });
    return list;
  }
  // Heading and text of the hover box of a sum.
  function explained(word, sum) {
    const { hasError, hasRaw } = now.run;
    switch (plain()) {
      case "raw": return {
        head: word + " raw MC events" + (sum ? ": " + countText(sum.raw) : ""),
        body: "Unweighted MC events, summed over the enabled eras."
      };
      case "effective": return {
        head: word + " effective MC events" + (sum ? ": " + effectiveText(effective(sum)) : ""),
        body: "N_eff = (Σw)² / Σw², from the weighted yield and its statistical uncertainty."
      };
    }
    const error = sum && hasError ? " ± " + yieldText(Math.sqrt(sum.e2)) : "";
    const raw = sum && hasRaw ? "  (N_raw = " + countText(sum.raw) + ")" : "";
    return {
      head: word + (sum ? ": " + yieldText(sum.y) + error + raw : " weighted yield"),
      body: hasError ? "The error is the MC statistical uncertainty √(Σw²), summed in quadrature across the enabled eras. "
        + "It has no systematic part." : "The input has no uncertainties."
    };
  }

  function partValues(bin) {
    const idle = text => el("span.yr-insp-idle-sub", { text });
    if (bin < 0) return idle("Per-component breakdown appears on hover / select");
    if (!now.on.length) return idle("No active background components");
    const all = now.on.map(part => ({ part, v: backgroundAmount(part.table, [bin]) }));
    const filled = all.filter(({ v }) => Math.abs(v) > TINY);
    return el("div.yr-proc-pills", {}, (filled.length ? filled : all).map(({ part: { key, label, color }, v }) => (
      el("span.yr-proc-pill", { "data-part": key }, [swatch(color), label + " ", el("b", { text: amountText(v, plain()) })]))));
  }

  // There is room for two lines. The last button counts the parts that do not fit, and its hint lists them.
  function countHidden(box) {
    const parts = [...box.children], hidden = [], more = el("span.yr-proc-pill");
    while (parts.length > 1 && box.scrollHeight > box.clientHeight) {
      hidden.unshift(parts.pop());
      hidden[0].remove();
      more.textContent = "+" + hidden.length + " more";
      box.append(more);
    }
    more.title = hidden.map(part => part.textContent).join(" · ");
  }

  // The explanation of a number, above it or, without room there, below it.
  function numberTip() {
    const head = el("div.yr-kpi-tip-head"), body = el("div.yr-kpi-tip-body");
    const node = el("div.yr-kpi-tip", { role: "tooltip" }, [head, body]);
    const hide = () => node.classList.remove("is-open");
    root.append(node);
    window.addEventListener("scroll", hide, true);
    window.addEventListener("resize", hide);
    function show(target, title, text) {
      head.textContent = title;
      body.textContent = text;
      node.classList.add("is-open");
      const box = target.getBoundingClientRect(), { offsetWidth: w, offsetHeight: h } = node;
      node.style.left = clamp(box.left + (box.width - w) / 2, 8, window.innerWidth - w - 8) + "px";
      node.style.top = (box.top - h - 8 >= 8 ? box.top - h - 8 : box.bottom + 8) + "px";
    }
    return { show, hide };
  }

  /* ---- histograms ---- */

  const HISTOGRAM_HEIGHT = 238;
  function histogramRow() {
    if (!model.runs.some(run => run.variables)) return [];
    const grid = el("div.yr-hists-grid");
    ui.histograms = [];
    onRefresh(() => {                                            // another run can have other variables
      const n = variables().length;
      if (n === ui.histograms.length) return;
      ui.histograms = range(n).map(() => el("canvas.yr-hist-canvas"));
      grid.replaceChildren(...ui.histograms.map(canvas => el("div.yr-hist-col", {}, canvas)));
      grid.classList.toggle("is-single", n === 1);
    });
    onMark(drawHistograms);
    return [grid, el("div.yr-hists-foot", {}, el("div.yr-hists-controls", {}, histogramControls()))];
  }
  function histogramControls() {
    const check = (key, text, title) => {
      const box = checkbox(text, on => set({ [key]: on }), title);
      onRefresh(() => box.sync(state[key]));
      return box.node;
    };
    const either = (key, off, on, label) => {
      const seg = segmented([[false, off], [true, on]], choice => set({ [key]: choice }), { "aria-label": label });
      onRefresh(() => seg.sync(state[key]));
      return seg.node;
    };
    return [
      check("under", "UF", "Show what lies below the first edge"), check("over", "OF", "Show what lies above the last edge"),
      either("logY", "Lin", "Log Y", "Scale of the y axis"), either("norm", "Weighted", "Norm", "Normalization")];
  }
  const drawHistograms = onFrame(() => {
    if (!ui.histograms) return;
    const bin = shownBin(), hists = histogramsOf(bin), colors = canvasColors();
    variables().forEach((variable, i) => {
      const canvas = ui.histograms[i], width = canvas.clientWidth, ctx = prepare(canvas, width, HISTOGRAM_HEIGHT);
      drawHistogram(ctx, width, HISTOGRAM_HEIGHT, variable, hists && hists[i], bin, colors, false);
    });
  });

  /* ---- the contour beside the stage ---- */

  // r of this run at the selected signal. A value of another run is never shown in its place.
  function limitNow() {
    const r = state.signal < 0 ? null : model.limit(state.run, state.signal), isExcluded = r !== null && r < 1;
    const eras = now.allEras || r === null ? "" : " (all eras)";
    const title = r === null ? "no limit for this point in this run"
      : "Expected 95% CL limit r, " + (isExcluded ? "excluded" : "not excluded") + eras;
    return { text: "r = " + limitText(r) + eras, title, isExcluded };
  }
  function contourTab() {
    ui.contourTab = button("yr-contour-reopen-btn", "", null, () => showContour(true));
    onRefresh(() => {
      const { text, title, isExcluded } = limitNow();
      ui.contourTab.textContent = "« Contour · " + text;
      ui.contourTab.title = title + " · click to open the contour (L)";
      ui.contourTab.classList.toggle("is-excl", isExcluded);
    });
    return ui.contourTab;
  }

  function contourColumn() {
    const canvas = el("canvas.yr-contour-canvas",
      { title: "Click a point to select its signal · Scroll to zoom · Drag to pan · Double-click to reset" });
    const wrap = el("div.yr-contour-canvas-wrap", {}, canvas), badge = el("span.yr-contour-r-badge");
    const whole = button("yr-contour-zoom-btn", "1×", "Show the whole range", () => zoomContour(null));
    const close = button("yr-contour-collapse-btn", "»", "Close the contour (L)", () => showContour(false));
    ui.contour = { canvas, wrap, view: null, sync: () => whole.classList.toggle("is-visible", !!state.zoom) };
    ui.contourBar = el("div.yr-contour-sigbar");
    onRefresh(() => {
      const { text, title, isExcluded } = limitNow();
      badge.textContent = text;
      badge.title = title;
      badge.classList.toggle("is-excl", isExcluded);
      ui.contour.sync();
      drawLimits();
    });
    moveContour();
    const head = [el("span.yr-contour-title", { text: "95% CL Exclusion" }), el("div.yr-contour-head-right", {}, [badge, whole, close])];
    return el("div.yr-contour-col", {}, [el("div.yr-contour-head", {}, head), ui.contourBar, wrap]);
  }
  const drawLimits = onFrame(() => {
    if (!state.contour) return;
    const { canvas, wrap } = ui.contour, width = wrap.clientWidth, height = wrap.clientHeight;
    ui.contour.view = drawContour(prepare(canvas, width, height), width, height, canvasColors(), false);
  });
  function zoomContour(zoom) {
    state.zoom = zoom;
    state.point = -1;
    ui.contour.sync();
    drawLimits();
  }
  function hoverPoint(i) {
    if (i === state.point) return;
    state.point = i;
    drawLimits();
  }

  // A range of the given width that starts at `from`, moved so that it stays inside `whole`.
  function within([least, most], from, width) {
    const low = clamp(from, least, most - width);
    return [low, low + width];
  }
  // The shown range after one turn of the wheel. What is below the mouse stays there.
  function zoomed({ area, shown, whole }, [px, py], factor) {
    const scaled = (axis, share) => {
      const [low, high] = shown[axis], all = whole[axis][1] - whole[axis][0], width = clamp((high - low) * factor, 0.08 * all, all);
      return within(whole[axis], low + clamp(share, 0, 1) * (high - low - width), width);
    };
    const zoom = { x: scaled("x", (px - area.left) / area.width), y: scaled("y", (area.bottom - py) / area.height) };
    const isWhole = axis => zoom[axis][1] - zoom[axis][0] > 0.992 * (whole[axis][1] - whole[axis][0]);
    return isWhole("x") && isWhole("y") ? null : zoom;
  }
  function dragged({ area, whole }, { x, y }, dx, dy) {
    const moved = ([low, high], limits, share) => within(limits, low + share * (high - low), high - low);
    return { x: moved(x, whole.x, -dx / area.width), y: moved(y, whole.y, dy / area.height) };
  }
  // Index of the limit point closest to the mouse within `reach` pixels, or -1.
  function pointNear({ area, points, place }, px, py, reach) {
    const isShown = ([x, y]) => x > area.left - 4 && x < area.right + 4 && y > area.top - 4 && y < area.bottom + 4;
    let best = -1;
    points.map(place).forEach((at, i) => {
      const distance = Math.hypot(at[0] - px, at[1] - py);
      if (distance < reach && isShown(at)) { reach = distance; best = i; }
    });
    return best;
  }

  // The view is null while the model of the signal has no limits.
  function moveContour() {
    const { canvas } = ui.contour, view = () => ui.contour.view;
    let before = null;
    onPointer(canvas, {
      start() { before = state.zoom; },
      drag(dx, dy) { if (before && view()) zoomContour(dragged(view(), before, dx, dy)); },
      click(x, y) {
        const point = view() && view().points[pointNear(view(), x, y, 22)];
        const signal = point ? model.signalAt(view().model, point.x, point.y) : -1;
        if (signal >= 0) selectSignal(signal);
      },
      move(x, y) {
        hoverPoint(view() ? pointNear(view(), x, y, 18) : -1);
        canvas.classList.toggle("is-hovering", state.point >= 0);
        canvas.classList.toggle("is-pannable", state.point < 0 && !!state.zoom);
      },
      leave() { hoverPoint(-1); }
    });
    canvas.addEventListener("dblclick", () => zoomContour(null));
    canvas.addEventListener("wheel", event => {
      if (!view()) return;
      event.preventDefault();
      zoomContour(zoomed(view(), pointerAt(canvas, event), event.deltaY < 0 ? 0.8 : 1.25));
    }, { passive: false });
  }

  /* ---- below the stage: the top bins and the list of keys ---- */

  // The columns of the top bins: value(bin) and how it is written. value is null where a number is not known.
  function topColumns() {
    const ofSignal = value => b => now.signal ? value(now.signal.y[b], now.total.y[b]) : null;
    const ofFakes = value => b => now.fake ? value(now.fake.y[b], now.total.y[b]) : null;
    return [
      { title: "Bin", value: b => model.bins[b].key, text: key => key },
      hasSignals() && { title: "Signal S", value: ofSignal(s => s), text: yieldText, sorts: true },
      { title: "Total Bkg", value: b => now.total.y[b], text: yieldText, sorts: true },
      hasFakes() && { title: "Fakes", value: ofFakes(f => f), text: yieldText, sorts: true },
      hasFakes() && { title: "Fake %", value: ofFakes((f, b) => percent(f, b, 1)), text: share => share },
      hasSignals() && { title: "S / √B", value: ofSignal(rootRatio), text: ratioText, sorts: true, hint: QUANTITIES.ssb.hint }
    ].filter(Boolean);
  }

  function topBins() {
    const columns = topColumns(), sorts = columns.filter(col => col.sorts), about = el("span.yr-drawer-about"), body = el("tbody");
    let by = sorts[0];
    const sort = el("select", { "aria-label": "Sort by", onchange: () => { by = sorts[sort.selectedIndex]; draw(); } },
      sorts.map(({ title }) => el("option", { text: title })));
    const head = el("tr", {}, [{ title: "#" }, ...columns].map(({ title, hint }) => el("th", { text: title, title: hint })));
    const drawer = el("details.yr-drawer", { ontoggle: () => draw() }, [
      el("summary", {}, [
        el("span", {}, [el("span.yr-drawer-caret", { text: "▸" }), "Top Bins Summary (Hover or Click Row to Highlight)"]), about]),
      el("div.yr-drawer-body", {}, [
        el("div.yr-drawer-tools", {}, [
          el("span", { text: "Top 10 bins of this slice" }), el("label.yr-pop-row", {}, ["Sort by:", sort])]),
        el("div.yr-tbl-wrap", {}, el("table.yr-tbl", {}, [el("thead", {}, head), body]))
      ])
    ]);
    const rank = bin => Number.isNaN(by.value(bin)) ? -Infinity : by.value(bin);     // S / √B over a negative background
    const row = (bin, i) => el("tr", {
      "data-bin": bin, onmouseenter: () => hover(bin), onmouseleave: () => hover(-1), onclick: () => goTo(bin === state.pin ? -1 : bin)
    }, [i + 1, ...columns.map(({ value, text }) => value(bin) === null ? "—" : text(value(bin)))].map(text => el("td", { text })));
    const markPinned = () => { for (const tr of body.rows) tr.classList.toggle("is-pinned", +tr.dataset.bin === state.pin); };
    function draw() {
      about.textContent = "Sorted by " + by.title + " · " + plural(now.bins.length, "bin");
      if (!drawer.open) return;
      const best = [...now.bins].sort((a, b) => rank(b) - rank(a) || a - b).slice(0, 10);
      body.replaceChildren(...best.map(row));
      markPinned();
    }
    onRefresh(draw);
    markers.push(markPinned);
    return drawer;
  }

  function keyTable() {
    const several = model.runs.length > 1, rows = [
      several && [["1", "–", String(Math.min(9, model.runs.length))], "Show that run"],
      several && [["[", "]"], "Previous or next run"],
      [["←", "→", "↑", "↓"], "Move the bin selection in the table (closed columns included), in 3D and in 2D"],
      [["Space"], "Switch between Yield Table and 3D"],
      [["Enter", "or", "C"], "Expand or collapse the column of the selected bin in the table"],
      [["Tab"], "Open or close the breakdown of the selected row in the table"],
      hasLimits() && [["L"], "Open or close the exclusion contour"],
      [["Esc"], "Unselect the bin, or close an open menu or dialog"]
    ].filter(Boolean);
    const key = text => ["–", "or"].includes(text) ? " " + text + " " : el("kbd.yr-kbd", { text });
    const row = ([keys, action]) => el("tr", {}, [el("td", {}, keys.map(key)), el("td", { text: action })]);
    const head = el("thead", {}, el("tr", {}, [el("th", { text: "Key" }), el("th", { text: "Action" })]));
    return el("div.yr-controls-card", {}, [
      el("div.yr-controls-head", { text: "Controls" }), el("table.yr-controls-tbl", {}, [head, el("tbody", {}, rows.map(row))])]);
  }
  /* ---- export: PNG files at twice the size of the screen ---- */

  function sheet(width, height, scale = 2) {
    const canvas = document.createElement("canvas");
    return { canvas, ctx: prepare(canvas, width, height, scale) };
  }
  // The colours of the style sheet by name, so that files look like the page.
  function pageColors() {
    const style = getComputedStyle(root);
    return name => style.getPropertyValue("--" + name).trim();
  }
  const slug = text => text.replace(/[^A-Za-z0-9]+/g, "_").replace(/^_+|_+$/g, "").slice(0, 80);
  const joined = (...texts) => texts.filter(Boolean).join("  ·  ");
  const signalLabel = () => state.signal >= 0 && model.signals[state.signal].label;
  const runLabel = () => now.run.label !== model.title && now.run.label;               // not twice where it is the title

  function sheetTitle(ctx, left, width, top, color, about) {
    const title = [model.title, runLabel()].filter(Boolean).join(" — ");
    write(ctx, title, left, top, { color: color("text"), size: 17, weight: 700, base: "top", room: width });
    write(ctx, about, left, top + 25, { color: color("muted"), size: 12.5, base: "top", room: width });
  }

  /* The table as the page shows it, but with columns as wide as their texts need. Its cells are read from the page:
     then the file has the same texts, colours and marks without a second description of the table. */
  function tableSheet() {
    buildTable();
    markTable();
    const pad = 22, head = 76, { cells, x, y } = tableLayout(), w = x[x.length - 1], h = y[y.length - 1], color = pageColors();
    const width = Math.max(680, w + 2 * pad), height = h + head + 2 * pad;
    const { canvas, ctx } = sheet(width, height, Math.min(2, 14000 / width, 14000 / height));       // browsers limit the size
    const { signal, background } = sumTexts(), about = joined("Yield Table", ui.summary.textContent, signal, background, signalLabel());
    shape(ctx, rectangle(0, 0, width, height), color("bg"));
    sheetTitle(ctx, pad, width - 2 * pad, pad, color, about);
    stamp(ctx, pad, pad + w, pad + head - 8, color("text"), color("muted"));
    for (const { r, c, rows, cols, ...cell } of cells) {
      paintCell(ctx, cell, pad + x[c], pad + head + y[r], x[c + cols] - x[c], y[r + rows] - y[r]);
    }
    shape(ctx, rectangle(pad, pad + head, w, h), null, color("border-strong"), 1.2);
    return canvas;
  }
  // The cells with their row and column, and where rows and columns start.
  function tableLayout() {
    const taken = new Set(), widths = [], cells = [], heights = [];
    [...ui.table.rows].forEach((tr, r) => {
      let c = 0, lines = 1;
      for (const node of tr.cells) {
        while (taken.has(r + "|" + c)) c++;                                            // covered by a cell from above
        const cell = { ...cellContent(node), r, c, rows: node.rowSpan, cols: node.colSpan };
        for (const i of range(cell.rows)) for (const k of range(cell.cols)) taken.add((r + i) + "|" + (c + k));
        if (cell.cols === 1) widths[c] = Math.max(widths[c] || [102, 118, 70][c] || 62, Math.ceil(cell.width) + 18);
        cells.push(cell);
        c += cell.cols;
        lines = Math.max(lines, cell.lines.length);
      }
      heights.push(Math.max(tr.parentNode.tagName === "THEAD" ? 30 : 27, 12 * lines + 10));
    });
    for (const { width, c, cols } of cells) {                                          // a wide title widens the columns below it
      const missing = width + 20 - total(widths.slice(c, c + cols));
      if (cols > 1 && missing > 0) for (const k of range(cols)) widths[c + k] += missing / cols;
    }
    const starts = sizes => sizes.reduce((sums, size) => [...sums, sums[sums.length - 1] + size], [0]);
    return { cells, x: starts(widths), y: starts(heights) };
  }
  function cellContent(node) {
    const style = getComputedStyle(node), mark = node.querySelector(".yr-swatch"), arrow = node.querySelector(".yr-yt-chev");
    const inner = node.querySelector(".yr-yt-comp-inner, .yr-yt-colgrp-inner") || node, sub = [...node.querySelectorAll(".yr-yt-subline")];
    const words = [...inner.childNodes].filter(child => child !== mark && child !== arrow).map(child => child.textContent);
    const lines = sub.length ? sub.map(q => q.textContent) : [words.join(" ")], face = style.fontWeight + " " + style.fontSize + " " + FONT;
    const width = Math.max(...lines.map(text => textWidth(ruler, text, face))) + (arrow ? 14 : 0) + (mark ? 13 : 0);
    return { style, lines, width, face, mark: mark && mark.style.backgroundColor, arrow: arrow && arrow.textContent };
  }
  function paintCell(ctx, { style, face, lines, mark, arrow, width }, x, y, w, h) {
    paintCellBox(ctx, style, rectangle(x, y, w, h));
    let left = x + (w - width) / 2;
    const middle = y + h / 2;
    ctx.globalAlpha = +style.opacity;
    ctx.font = face;
    ctx.fillStyle = style.color;
    ctx.textBaseline = "middle";
    ctx.textAlign = lines.length > 1 ? "center" : "left";
    if (arrow) { ctx.fillText(arrow, left, middle); left += 14; }
    if (mark) { shape(ctx, rectangle(left, middle - 4, 8, 8), mark); left += 13; ctx.fillStyle = style.color; }
    if (lines.length > 1) left = x + w / 2;
    lines.forEach((text, i) => ctx.fillText(text, left, middle + 12 * (i - (lines.length - 1) / 2) + 0.5));
    ctx.globalAlpha = 1;
  }
  // Background, borders and, on marked cells, the overlay and the ring of the style sheet.
  function paintCellBox(ctx, style, box) {
    const overlay = style.backgroundImage.match(/rgba?\([^)]*\)/), ring = style.boxShadow.match(/^(rgba?\([^)]*\)).* ([\d.]+)px inset$/);
    shape(ctx, box, style.backgroundColor);
    if (overlay) shape(ctx, box, overlay[0]);
    for (const [side, p, q] of [["Top", 0, 1], ["Right", 1, 2], ["Bottom", 3, 2], ["Left", 0, 3]]) {
      const thick = parseFloat(style["border" + side + "Width"]);
      if (thick) line(ctx, [box[p], box[q]], style["border" + side + "Color"], thick);
    }
    const [[x, y], , [right, bottom]] = box;
    if (ring && +ring[2]) shape(ctx, rectangle(x + 1, y + 1, right - x - 2, bottom - y - 2), null, ring[1], +ring[2]);
  }

  // Where items of these widths stand when they fill lines of `room`.
  function inLines(widths, room) {
    let x = 0, line = 0;
    return widths.map(w => {
      if (x && x + w > room) { x = 0; line++; }
      x += w;
      return { x: x - w, line };
    });
  }
  const ruler = document.createElement("canvas").getContext("2d");                    // measures texts before their canvas exists

  // Signal and background side by side as on the page. The selected bin is described above them.
  function plotSheet() {
    const sides = Object.keys(ui.panels), bin = shownBin(), pad = 24, gap = 18, w = 680, h = 490, color = pageColors();
    const width = 2 * pad + sides.length * (w + gap) - gap, box = bin >= 0 && binBox(bin, width - 2 * pad, color);
    const parts = legendParts(w - 28), top = pad + 58 + (box ? box.height + 14 : 0);
    const bar = 64 + 17 * Math.max(0, ...parts.map(part => part.line)), height = top + bar + h + pad;
    const { canvas, ctx } = sheet(width, height), scale = state.logZ ? "Log Z" : "Linear Z";
    shape(ctx, rectangle(0, 0, width, height), color("bg"));
    sheetTitle(ctx, pad, width - 2 * pad, pad, color, joined(ui.summary.textContent, scale, state.matchZ && "Shared Scale"));
    if (box) box.draw(ctx, pad, pad + 58);
    sides.forEach((side, i) => {
      const x = pad + i * (w + gap);
      panelHead(ctx, x, top, w, bar, side, parts, color);
      clipped(ctx, x, top + bar, w, h, () => {
        ctx.translate(x, top + bar);
        drawPanel(ctx, w, h, side, false);
      });
      shape(ctx, rectangle(x, top, w, bar + h), null, color("border-strong"), 1);
    });
    return canvas;
  }
  // The parts of the background with their places in the legend.
  function legendParts(room) {
    const widths = now.on.map(part => textWidth(ruler, part.label, font(10.5, 600)) + 26);
    return inLines(widths, room).map((place, i) => ({ ...place, ...now.on[i] }));
  }
  // Title and sum of one panel, below them its colours.
  function panelHead(ctx, x, top, w, bar, side, parts, color) {
    const isSignal = side === "signal", text = { color: color("text-2"), size: 12, weight: 600 }, split = ["By Process", "By Source"];
    const title = isSignal ? "Signal — " + signalLabel() : "Background — " + split[+(state.partition === "source")];
    shape(ctx, rectangle(x, top, w, 38), color("raised"));
    shape(ctx, rectangle(x, top + 38, w, bar - 38), color("surface"), color("border"), 1);
    write(ctx, title, x + 14, top + 19, { color: color("text"), size: 13, weight: 700, room: w - 230 });
    write(ctx, sumTexts()[side], x + w - 14, top + 19, { ...text, align: "right" });

    const low = top + 51, word = (label, at) => {
      write(ctx, label, at, low, { ...text, size: 10.5 });
      return at + ctx.measureText(label).width;
    };
    if (isSignal && state.mode !== "2d") {
      const from = word("Low", x + 14) + 8, fill = ctx.createLinearGradient(from, 0, from + 72, 0);
      signalShades().bars.forEach((c, i) => fill.addColorStop(i / 2, css(c)));
      shape(ctx, rectangle(from, low - 5, 72, 10), fill, color("border-strong"), 0.7);
      word("Peak", from + 80);
    }
    if (!isSignal) for (const part of parts) {
      const at = x + 14 + part.x, middle = low + 17 * part.line;
      shape(ctx, rectangle(at, middle - 4.5, 9, 9), part.color);
      write(ctx, part.label, at + 13, middle, { ...text, size: 10.5 });
    }
  }

  // The selected bin in a box: its name, its cuts, and its numbers with the parts of the background. Each of the three
  // starts a new line and may need several. Returns the height of the box and draw(ctx, x, y).
  function binBox(bin, width, color) {
    const chip = (text, look) => chipItem(text, color, look), items = [];
    const parts = now.on.map(part => ({ ...part, v: backgroundAmount(part.table, [bin]) })).filter(({ v }) => Math.abs(v) > TINY);
    let lines = 0;
    for (const group of [
      [chip("SELECTED", { fill: "pin-soft", edge: "pin-border", ink: "pin", size: 10, weight: 800, round: 9 }),
        chip(model.bins[bin].key, { ink: "text", size: 12 })],
      cutTexts(bin).map(text => chip(text)),
      [...keyNumbers(bin).map(number => numberItem(number, color)), ...parts.map(({ label, color: part, v }) =>
        chip(label, { weight: 500, round: 9, part, value: amountText(v, plain()) }))]
    ]) {
      const first = lines;
      inLines(group.map(item => item.w), width - 27).forEach(({ x, line }, i) => {
        lines = first + line + 1;
        items.push({ draw: group[i].draw, x: x + 13, y: 19 + 27 * (lines - 1) });
      });
    }
    const height = 13 + 27 * lines;
    function draw(ctx, x, y) {
      rounded(ctx, x, y, width, height, 9, color("surface"), color("pin-border"));
      rounded(ctx, x, y, width, height, 9, color("pin-soft"), null);
      for (const item of items) item.draw(ctx, x + item.x, y + item.y);
    }
    return { height, draw };
  }
  // An item of the box is as wide as `w` and draws itself around the line `middle`.
  function numberItem({ cls, label, value }, color) {
    const inks = { "is-sig": "sig", "is-bkg": "bkg", "is-bkg.is-zero-raw": "zero-fg" }, name = label + ": ";
    const lead = textWidth(ruler, name, font(12)), w = lead + textWidth(ruler, value, font(12, 700)) + 15;
    function draw(ctx, x, middle) {
      write(ctx, name, x, middle, { color: color("muted"), size: 12 });
      write(ctx, value, x + lead, middle, { color: color(inks[cls] || "text"), size: 12, weight: 700 });
    }
    return { w, draw };
  }
  // A small box with a text, and with the colour and the value of a part.
  function chipItem(text, color, look = {}) {
    const { fill = "raised", edge = "border", ink = "text-2", size = 11, weight = 600, round = 4, part, value } = look;
    const more = value ? textWidth(ruler, value, font(size, 700)) + 4 : 0, words = textWidth(ruler, text, font(size, weight));
    const lead = part ? 13 : 0, w = lead + words + more + 14;
    function draw(ctx, x, middle) {
      rounded(ctx, x, middle - 9.5, w, 19, round, color(fill), color(edge));
      if (part) shape(ctx, rectangle(x + 7, middle - 4, 8, 8), part);
      write(ctx, text, x + 7 + lead, middle + 0.5, { color: color(ink), size, weight });
      if (value) write(ctx, value, x + 11 + lead + words, middle + 0.5, { color: color("text"), size, weight: 700 });
    }
    return { w: w + 6, draw };
  }

  function histogramSheet(i) {
    const { canvas, ctx } = sheet(760, 500), bin = shownBin();
    drawHistogram(ctx, 760, 500, variables()[i], histogramsOf(bin)[i], bin, canvasColors(), true);
    return canvas;
  }
  function contourSheet() {
    const { canvas, ctx } = sheet(820, 620);
    drawContour(ctx, 820, 620, canvasColors(), true);
    return canvas;
  }

  // What can be saved: name, description, file name and drawing, or `missing` with the reason why it cannot.
  function exportChoices() {
    const bin = shownBin(), run = runLabel() ? "_" + slug(runLabel()) : "", slice = "_" + slug(now.slice.label);
    const name = bin < 0 ? "" : "_" + slug(model.bins[bin].key), view = state.mode === "2d" ? "2D" : "3D";
    const closed = now.grid.blocks.filter(isClosed).length, columns = closed ? plural(closed, "closed column") : "all columns open";
    const sides = hasSignals() ? "Signal and background side by side" : "Background", scale = state.logZ ? "Log Z" : "Linear Z";
    return [{
      name: "Yield Table", file: "yield_table" + run + slice, draw: tableSheet,
      about: joined(QUANTITIES[now.quantity].name, plural(now.bins.length, "bin"), columns)
    }, {
      name: view + " Plot View", file: view.toLowerCase() + run + slice + name, draw: plotSheet,
      about: joined(sides, scale, bin >= 0 && "with the selected bin")
    }, ...contourChoice(run), ...histogramChoices(bin, run, name)];
  }
  function contourChoice(run) {
    const about = contourModel();
    if (!hasLimits() || !about) return [];
    return [{
      name: "Exclusion Contour (95% CL)", file: "contour_" + slug(about.key) + run, draw: contourSheet,
      about: joined(about.label, now.run.label, state.signal >= 0 && limitNow().text),
      missing: limitSets(about.key).length ? "" : "No limits for " + about.label
    }];
  }
  function histogramChoices(bin, run, name) {
    const hists = histogramsOf(bin), flow = joined(state.under && "UF", state.over && "OF");
    const about = joined(state.logY ? "Log Y" : "Linear Y", state.norm ? "Normalized" : "Weighted", flow, bin >= 0 && model.bins[bin].key);
    const missing = i => bin < 0 ? "Select a bin first" : histogramGap(bin) || (curvesOf(hists[i]).length ? "" : "No entries in this bin");
    return variables().map((variable, i) => ({
      name: [objectOf(variable, bin), variable.label].filter(Boolean).join(" ") + " Distribution (1D)",
      file: slug(variable.key) + run + name, draw: () => histogramSheet(i), about, missing: missing(i)
    }));
  }

  function saveCanvas(canvas, name) {
    canvas.toBlob(blob => {
      const link = el("a", { href: URL.createObjectURL(blob), download: name });
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 4000);
    }, "image/png");
  }

  function exportDialog() {
    let cards = [];
    const about = el("div.yr-modal-sub"), list = el("div.yr-modal-body"), count = el("span"), close = () => ui.exports.toggle(false);
    const chosen = () => cards.filter(card => card.box.checked);
    const save = button("yr-btn.yr-btn-primary", "", null, () => {
      // one after the other: browsers drop downloads that start together
      chosen().forEach((card, i) => setTimeout(() => saveCanvas(card.draw(), "hepfig_" + card.file + ".png"), 180 * i));
      setTimeout(close, 180 * chosen().length);
    });
    const sync = () => {
      const n = chosen().length;
      cards.forEach(card => card.node.classList.toggle("is-selected", card.box.checked));
      count.textContent = n + " of " + cards.filter(card => !card.missing).length + " selected";
      save.textContent = "Save Selected" + (n ? " (" + n + ")" : "");
      save.disabled = !n;
    };
    const all = (text, on) => button("yr-exp-link", text, null, () => {
      cards.forEach(card => { card.box.checked = on && !card.missing; });
      sync();
    });
    const dialog = el("div.yr-modal", { role: "dialog", "aria-modal": "true", "aria-label": "Export Figures" }, [
      el("div.yr-modal-head", {}, [
        el("div", {}, [el("h3.yr-modal-title", { text: "Export Figures" }), about]), button("yr-modal-close", "×", "Close", close)]),
      list,
      el("div.yr-modal-foot", {}, [
        el("div.yr-modal-foot-left", {}, [all("Select all", true), "·", all("None", false), "·", count]),
        el("div.yr-modal-foot-right", {}, [button("yr-btn", "Cancel", null, close), save])])
    ]);
    const back = el("div.yr-modal-backdrop", { onclick: event => { if (event.target === back) close(); } }, dialog);
    function toggleDialog(on) {
      this.isOpen = on;
      back.classList.toggle("is-open", on);
      if (!on) return;
      const eras = now.eraText.replace(/ /g, "\u00a0");                              // no line break between number and unit
      about.textContent = joined(runLabel(), ui.summary.textContent, signalLabel(), eras);
      cards = exportChoices().map(choice => exportCard(choice, sync));
      list.replaceChildren(...cards.map(card => card.node));
      sync();
      save.focus();
    }
    ui.exports = { isOpen: false, toggle: toggleDialog };
    return back;
  }
  function exportCard(choice, sync) {
    const { name, about, missing } = choice, text = missing || about;
    const box = el("input", { type: "checkbox", disabled: !!missing, onchange: sync });
    box.checked = !missing;
    const node = el("label.yr-exp-card" + (missing ? ".is-disabled" : ""), {}, [
      box, el("div.yr-exp-text", {}, [el("div.yr-exp-name", { text: name }), el("div.yr-exp-desc", { text, title: text })]),
      el("span.yr-exp-badge", { text: "PNG" })
    ]);
    return { ...choice, box, node };
  }
  /* ---- keys, window size, loading and start ---- */

  function onKey(event) {
    const { key } = event, inForm = document.activeElement.closest("input, select, textarea");
    if (key === "Escape") {
      if (ui.exports.isOpen) ui.exports.toggle(false);
      else if (ui.options.isOpen) ui.options.toggle(false);
      else pin(-1);
      return;
    }
    if (inForm || ui.exports.isOpen || ui.options.isOpen || event.ctrlKey || event.metaKey || event.altKey) return;
    const action = keyActions()[key.length === 1 ? key.toLowerCase() : key];
    if (!action) return;
    event.preventDefault();
    if (document.activeElement !== document.body) document.activeElement.blur();       // or Space presses the last button again
    action();
  }
  // A list or box that was used with the mouse gives the keys back to the page. Else "2" would look for an entry "2…" in
  // the list instead of showing the second run. No event tells that a list was closed without a choice.
  function listenToKeys() {
    let byMouse = false;
    const isClosed = node => node.tagName === "SELECT" && CSS.supports("selector(:open)") && !node.matches(":open");
    document.addEventListener("pointerdown", () => { byMouse = true; }, true);
    document.addEventListener("keydown", event => {
      if (byMouse && isClosed(document.activeElement)) document.activeElement.blur();
      byMouse = false;
      onKey(event);
    });
    root.addEventListener("change", ({ target }) => { if (byMouse && target.type !== "number") target.blur(); });
  }
  // What each key does at the moment. A key that is missing here keeps its meaning in the browser.
  function keyActions() {
    const actions = {
      ArrowLeft: () => step(-1, 0), ArrowRight: () => step(1, 0), ArrowUp: () => step(0, -1), ArrowDown: () => step(0, 1),
      " ": () => showMode(state.mode === "table" ? "3d" : "table")
    };
    if (hasLimits()) actions.l = () => showContour(!state.contour);
    const { grid } = now, n = model.runs.length, place = state.mode === "table" && grid.place.get(state.pin);
    if (n > 1) {
      model.runs.slice(0, 9).forEach((_, i) => { actions[i + 1] = () => showRun(i); });
      actions["["] = () => showRun((state.run + n - 1) % n);
      actions["]"] = () => showRun((state.run + 1) % n);
    }
    if (place) {
      const row = grid.rows[place[0]], block = grid.blocks[grid.cols[place[1]].block];
      actions.Tab = () => { toggleRow(row); scrollToBin(state.pin); };
      if (block.n > 1) actions.Enter = actions.c = () => toggleBlock(block);
    }
    return actions;
  }

  function followSize() {
    let width = 0;
    new ResizeObserver(() => {
      if (ui.stage.clientWidth === width) return;
      width = ui.stage.clientWidth;
      sizeStage();
      drawPanels();
      drawHistograms();
    }).observe(ui.stage);
    if (ui.contour) new ResizeObserver(drawLimits).observe(ui.contour.wrap);
  }

  // The signal and the histograms of a run. What cannot be read is noted, and the page says so where the numbers belong.
  async function loadRun(i) {
    const again = () => { if (i === state.run) refresh(); };
    const failed = part => error => {
      console.error(error);
      broken[i] = broken[i] || part;
    };
    await model.load(i).catch(failed("yields"));
    again();
    await model.loadHists(i).catch(failed("shapes"));
    again();
  }
  // The active run first, then the others while the user looks around, so that a later switch is immediate.
  async function loadAll() {
    const later = window.requestIdleCallback ? done => requestIdleCallback(done, { timeout: 2000 }) : done => setTimeout(done, 50);
    await loadRun(state.run);
    for (const run of model.runs) {
      await new Promise(later);
      if (!model.histsLoaded(run.idx) && !broken[run.idx]) await loadRun(run.idx);
    }
  }

  // view.start names values. Where they are no entry of the stepper, they become its first entry.
  function startSlice(start) {
    const want = Object.entries(start).map(([key, text]) => [model.dim(key), model.dim(key).values.indexOf(text)]);
    if (!want.length) return;
    const slice = { want, label: want.map(cut => valueText(...cut)).join(" ") }, bins = model.bins.filter(bin => inSlice(slice, bin));
    state.controls = bins.length > 0 && bins.every(bin => bin.control) && bins.length < model.bins.length;
    state.slice = sliceKey(want);
    if (!slicesOf(visibleBins()).some(({ key }) => key === state.slice)) state.start = slice;
  }

  function mount(where, data) {
    root = where;
    model = data;
    const { view, signals, sources, runs } = model;
    const wanted = model.signalByKey(view.signal) || signals.find(signal => !runs[0].lacks[signal.idx]) || signals[0];
    Object.assign(state, {
      rows: view.rows, columns: view.columns, mode: view.mode, theme: view.theme, logZ: view.log_z, matchZ: view.match_z,
      partition: sources.length ? view.background : "process", signal: wanted ? wanted.idx : -1,
      contour: view.contour_open && hasLimits(), camera: { ...CAMERAS.Iso }
    });
    startSlice(view.start);
    root.append(topBar(), sliceBar(), stage(), topBins(), keyTable(), exportDialog());
    listenToKeys();
    placeControls();
    refresh();
    sizeStage();
    followSize();
    requestAnimationFrame(() => setTimeout(loadAll));                                  // the table is shown before the decoding starts
  }

  window.HepFigReport = { mount };
})();
