/* Uses a yields report like a reader and compares what it shows with the input files.

     node check_viewer.js PAGE.html RUN [RUN ...]        RUN: the folders the page was made from, in the same order

   It goes through runs, eras, parts of the bins, quantities and signals. It reads the table with its sums, and for every bin the
   numbers below the table and in the legends of the histograms. The browser is a stand-in (stand_in.js), so this says nothing
   about looks. Ends with "OK", or with "FAIL", the first differences and exit code 1. */
"use strict";
const { openPage } = require("./stand_in.js"), { readJson, pointsOf, histogramsOf } = require("./check_page.js");

const differences = [];
let compared = 0;
function expect(isRight, where, shown, want) {
  compared++;
  if (!isRight) differences.push(`${where}: page "${shown}", file ${want}`);
}

/* Compares a number on the page with one from the files. They may differ by the digits that are not shown, and by `lost`: what
   packing may have changed. "—" stands for nothing, and for a ratio without a meaning. */
function reads(where, shown, [want, lost]) {
  const value = Number(shown.replace(/[<>,%]/g, "")), digits = (shown.replace("%", "").split(".")[1] || "").length;
  const isRight = shown === "—" ? !(Math.abs(want) >= 1e-9)
    : shown === "∞" ? want === Infinity
    : shown === "0" ? Math.abs(want) <= lost + 1e-9
    : shown[0] === "<" ? want > -lost && want < value + lost
    : shown[0] === ">" ? want < lost && want > value - lost
    : Math.abs(value - want) <= 0.501 * 10 ** -digits + lost;
  expect(isRight, where, shown, want);
}

/* ---- the page: only what a reader can see */

let page;
const all = (selector, place) => page.shown(selector, place);
function one(selector, place) {
  const [node] = all(selector, place);
  if (!node) throw new Error(`the page shows no "${selector}"`);
  return node;
}
const options = (list) => list.querySelectorAll("option");
function choose(list, i) {
  list.selectedIndex = i;
  list.dispatch("change");
}
function press(selector, name) {
  const button = all(selector).find((node) => node.textContent === name);
  if (!button || button.disabled) return false;
  button.click();
  return true;
}
const showQuantity = (name) => press(".yr-topbar-controls .yr-seg-btn", name);

/* Waits until the page shows the numbers of a run, and selects a bin to see its histograms. */
async function loaded() {
  const texts = () => [
    ...all(".yr-sum-badge, .yr-boot").map((node) => node.textContent), ...all(".yr-hist-canvas").flatMap((node) => node.getContext().texts)];
  for (let i = 0; i < 2000 && (!texts().length || /= …|Loading/.test(texts().join())); i++) {
    await new Promise((resolve) => setTimeout(resolve, 5));
    if (!all(".yr-bin-code").length) page.dispatch("keydown", { key: "ArrowRight" });
  }
  if (page.problems.length || all(".yr-boot").length) throw new Error(["the page shows", ...texts(), ...page.problems].join("\n    "));
}
/* Opens the columns of all blocks and the parts of the background. */
function openTable() {
  for (let title; (title = all("th.is-col-collapsed")[0]);) title.click();
  press(".yr-expand-btn", "Expand all");
}
/* Calls check(name) for every part of the bins that the page offers. Returns what the last call returned. */
function everySlice(check) {
  const list = () => all(".is-slice select")[0];
  const names = list() ? options(list()).map((option) => option.textContent) : ["All bins"];
  return names.map((name, i) => {
    if (list()) choose(list(), i);
    openTable();
    return check(name);
  }).pop();
}

/* ---- the files: sums over rows of a table. Packing may change a signal yield by 0.05% and its error by 0.1%, but no background. */

const NOTHING = { y: 0, raw: 0, e2: 0, lost: 0 };
const plus = (a, b) => ({ y: a.y + b.y, raw: a.raw + b.raw, e2: a.e2 + b.e2, lost: a.lost + b.lost });

/* A quantity of a sum, as [number, lost]. */
function amount(quantity, { y, raw, e2, lost }, below) {
  switch (quantity) {
    case "Raw": return [raw, 0];
    case "Error": return [Math.sqrt(e2), 1e-3 * Math.sqrt(e2)];
    case "Effective": return e2 ? [y * y / e2, (2 * Math.abs(y) * lost + 3e-3 * y * y) / e2] : [0, 0];
    case "S/B": return below.y > 1e-12 ? [y / below.y, lost / below.y] : [below.y < -1e-12 ? NaN : y > 1e-12 ? Infinity : 0, 0];
    default: return [y, lost];
  }
}

/* Puts the rows of a table into groups. groupOf(row) is the number of a group. */
function grouped(table, groupOf) {
  const groups = new Map();
  if (table) table.value.forEach((_, row) => {
    const group = groupOf(row);
    if (!groups.has(group)) groups.set(group, []);
    groups.get(group).push(row);
  });
  return groups;
}

class Run {
  constructor(folder) {
    const { background, signal, bins } = this.yields = readJson(folder, "yields.json");
    this.limits = (readJson(folder, "limits.json") || { points: {} }).points;
    this.eraOn = this.yields.eras.map(() => true);
    this.signal = -1;                                                            /* position in `signals`, -1: not in this run */
    this.isBySource = false;
    const hists = readJson(folder, "hists.json");
    this.histograms = hists ? histogramsOf(this.yields, hists) : [];
    this.backgroundRows = grouped(background, (row) => background.bin[row]);
    this.signalRows = grouped(signal, (row) => signal.signal[row] * bins.length + signal.bin[row]);
  }

  /* The sum of some rows, as far as their eras are chosen. */
  sum(table, rows) {
    return rows.filter((row) => this.eraOn[table.era[row]]).map((row) => ({
      y: table.value[row], raw: table.raw ? table.raw[row] : 0, e2: table.error ? table.error[row] ** 2 : 0,
      lost: table === this.yields.signal ? 5e-4 * Math.abs(table.value[row]) : 0
    })).reduce(plus, NOTHING);
  }
  signalIn(bins) {
    const first = this.signal * this.yields.bins.length;
    return this.sum(this.yields.signal, bins.flatMap((bin) => this.signalRows.get(first + bin) || []));
  }
  /* isWanted(row) chooses a process or a source. */
  backgroundIn(bins, isWanted = () => true) {
    return this.sum(this.yields.background, bins.flatMap((bin) => this.backgroundRows.get(bin) || []).filter(isWanted));
  }
  /* The share of the fake sources in percent. */
  fakeIn(bins) {
    const { background, sources } = this.yields, total = this.backgroundIn(bins).y;
    return [total > 1e-9 ? 100 * this.backgroundIn(bins, (row) => sources[background.source[row]].fake).y / total : 0, 0];
  }
  /* The process or source with this key. */
  partIn(bins, key) {
    const { background, processes, sources = [] } = this.yields, isBySource = sources.some((source) => source.key === key);
    const [column, list] = isBySource ? [background.source, sources] : [background.process, processes];
    return this.backgroundIn(bins, (row) => list[column[row]].key === key);
  }

  /* The page names the chosen signal in the hint of its sum. */
  findSignal() {
    const { signals = [], models = [] } = this.yields;
    if (!signals.length) return;
    const modelOf = (signal) => models.find((model) => model.key === signal.model);
    const label = (s) => s.label || (s.x === undefined ? s.key : `${modelOf(s).label || s.model} (${s.x}, ${s.y})`);
    [this.label] = one(".yr-sum-sig").title.split(" · ");
    this.signal = signals.findIndex((signal) => label(signal) === this.label);
  }

  /* What a line of the table has to say about some bins. */
  wanted(line, quantity, bins) {
    const signal = this.signalIn(bins), background = this.backgroundIn(bins);
    if (line.matches(".is-sig-row")) return amount(quantity, signal, background);
    if (line.matches(".is-bkg-row")) return amount(quantity, background);
    if (line.dataset.part) return amount(quantity, this.partIn(bins, line.dataset.part));
    return amount("Weighted", line.textContent.includes("Signal (S)") ? signal : background);      /* the two lines below a ratio */
  }

  /* The table with its sums. Returns the bins it shows. */
  checkTable(where, quantity) {
    const shown = [], below = { box: one(".yr-inspector"), canvases: all(".yr-hist-canvas") };
    let row;                                                                     /* the bins of one row, which has several lines */
    for (const line of all(".yr-yt tbody tr")) {
      const part = (cls) => line.children.filter((cell) => cell.matches(cls)), [name] = part(".yr-yt-st2"), [gap] = part(".yr-yt-gap");
      const cells = part(".yr-yt-cell").filter((cell) => cell.textContent !== "·"), place = `${where}, ${name.textContent}`;
      if (line.matches(".is-grp-start")) row = [];
      if (gap) {                                                                 /* one text instead of all numbers */
        expect(this.signal < 0, place, gap.textContent, "numbers");
        continue;
      }
      if (!row.length) shown.push(...row = cells.map((cell) => this.checkBin(where, quantity, cell, below)));
      cells.forEach((cell, i) => {
        reads(`${place}, ${this.yields.bins[row[i]].key}`, cell.textContent, this.wanted(line, quantity, [row[i]]));
      });
      reads(`${place}, sum`, part(".yr-yt-st3")[0].textContent, this.wanted(line, quantity, row));
    }
    this.checkSums(where, quantity, shown);
    return shown;
  }

  /* Selects the bin of a cell and compares the numbers below the table. Returns the bin. */
  checkBin(where, quantity, cell, { box, canvases }) {
    if (!cell.matches(".is-pin-col")) cell.click();
    const [key] = one(".yr-bin-code", box).title.split(" · "), bin = this.yields.bins.findIndex((b) => b.key === key);
    const signal = this.signalIn([bin]), background = this.backgroundIn([bin]), what = quantity === "S/B" ? "Weighted" : quantity;
    const compare = (name, want, wantedError) => all(`.yr-kpi.is-${name} .yr-kpi-val`, box).forEach(({ textContent }) => {
      const [number, error] = textContent.split(" ± ");
      reads(`${where}, ${key}, ${name} below the table`, number, want);
      if (error) reads(`${where}, ${key}, error of ${name}`, error, wantedError);
    });
    compare("bkg", amount(what, background), amount("Error", background));
    if (this.signal >= 0) {
      compare("sig", amount(what, signal), amount("Error", signal));
      compare("sb", amount("S/B", signal, background));
    }
    if (this.yields.sources) compare("fake", this.fakeIn([bin]));
    this.checkLegends(`${where}, ${key}`, bin, canvases);
    return bin;
  }

  /* The legend of a histogram has a line for each part with entries, and one for the signal: "Top (Σ=139)". */
  checkLegends(where, bin, canvases) {
    const [split, list] = this.isBySource ? ["source", this.yields.sources] : ["process", this.yields.processes];
    this.histograms.forEach((histograms, v) => {
      const place = `${where}, legend of variable ${v}`, slotsOf = (name) => [...(histograms.get(`${bin}|${name}`) || [])];
      const inEras = (part) => this.eraOn.flatMap((on, era) => (on ? slotsOf(`${split}|${part}|${era}`) : []));
      const parts = list.map(({ key, label = key }, i) => [label, inEras(i), 0.005]);
      const wanted = [...parts, [this.label, slotsOf(`signal|${this.signal}`), 0.03]].filter(([, slots]) => slots.some(Boolean));

      const lines = canvases[v].getContext().texts.map((text) => text.match(/^(.*) \(Σ=(\S+)\)$/s)).filter(Boolean);
      const isRight = lines.length === wanted.length && lines.every(([, name], i) => name.startsWith(wanted[i][0]));
      expect(isRight, place, lines.map(([line]) => line), wanted.map(([name]) => name));
      if (isRight) lines.forEach(([, name, sum], i) => {
        const [, slots, lost] = wanted[i], add = (a, b) => a + b;
        reads(`${place}, ${name}`, sum, [slots.reduce(add), lost * slots.map(Math.abs).reduce(add)]);
      });
    });
  }

  /* The sums above the table: "ΣS = 30.1", "Raw S = 344" or "Max S/B 0.047", and "ΣB = 1,104 (50% fake)". */
  checkSums(where, quantity, bins) {
    const signal = this.signalIn(bins), background = this.backgroundIn(bins), what = quantity === "Raw" ? "Raw" : "Weighted";
    const [, sum, share] = one(".yr-sum-bkg").textContent.match(/= (\S+)(?: \((\S+) fake\))?/);
    reads(`${where}, ΣB`, sum, amount(what, background));
    if (share) reads(`${where}, fake share`, share, this.fakeIn(bins));
    if (this.signal < 0) return;
    const ratios = bins.map((bin) => amount("S/B", this.signalIn([bin]), this.backgroundIn([bin]))).filter(([ratio]) => isFinite(ratio));
    const highest = ratios.reduce((best, ratio) => (ratio[0] > best[0] ? ratio : best), [0, 0]);
    reads(`${where}, ΣS`, one(".yr-sum-sig").textContent.match(/(?:= |S\/B )(\S+)/)[1], quantity === "S/B" ? highest : amount(what, signal));
  }

  /* Goes through the lists of models, x and y, and compares sum and limit of every signal of this run. */
  checkSignals(where, bins, depth = 0) {
    const lists = () => ["model", "x", "y", "fallback"].flatMap((name) => all(`.is-${name} select`));
    if (depth < lists().length) {
      options(lists()[depth]).forEach((_, i) => { choose(lists()[depth], i); this.checkSignals(where, bins, depth + 1); });
      return;
    }
    this.findSignal();
    if (this.signal < 0) return;
    const { key, model, x, y } = this.yields.signals[this.signal];
    const [, , r = 0] = pointsOf(this.limits, model).find((point) => point[0] === x && point[1] === y) || [];
    this.checkSums(`${where}, ${key}`, "Weighted", bins);
    for (const { textContent } of all(".yr-contour-reopen-btn")) reads(`${where}, r of ${key}`, textContent.match(/r = (\S+)/)[1], [r, 0]);
  }
}

function checkRun(run, where) {
  const { eras, bins, sources, signals } = run.yields, main = bins.filter((bin) => !bin.control);
  run.findSignal();
  if (signals && run.signal < 0) {                                /* the page keeps the signal of the run before: try the last one */
    const list = one(".is-x select, .is-fallback select");
    choose(list, options(list).length - 1);
    run.findSignal();
  }
  let shown;
  for (const quantity of ["Raw", "Effective", "S/B", "Weighted"]) {
    if (!showQuantity(quantity) && quantity !== "Weighted") continue;
    shown = everySlice((slice) => run.checkTable(`${where}, ${slice}, ${quantity}`, quantity));
  }
  expect(shown.length === (main.length || bins.length), `${where}, number of bins`, shown.length, main.length || bins.length);
  if (eras.length > 1) {
    all(".yr-era-pill")[0].click();
    run.eraOn[0] = false;
    everySlice((slice) => run.checkTable(`${where}, ${slice}, without ${eras[0].key}`, "Weighted"));
    all(".yr-era-pill")[0].click();
    run.eraOn[0] = true;
  }
  if (sources) {
    run.isBySource = press(".yr-sub-seg .yr-seg-btn", "By Source");
    everySlice((slice) => run.checkTable(`${where}, ${slice}, by source`, "Weighted"));
    run.isBySource = !press(".yr-sub-seg .yr-seg-btn", "By Process");
  }
  run.checkSignals(where, shown);
}

async function main([file, ...folders]) {
  page = openPage(file);
  for (const [r, folder] of folders.entries()) {
    if (folders.length > 1) page.dispatch("keydown", { key: String(r + 1) });
    await loaded();
    checkRun(new Run(folder), `run ${r + 1}`);
  }
  console.log(`${compared} numbers compared`);
  if (!differences.length) return console.log("OK");
  console.log(`FAIL: ${differences.length} differences\n  ` + differences.slice(0, 12).join("\n  "));
  process.exitCode = 1;
}
main(process.argv.slice(2)).catch((error) => { console.log("FAIL", error.stack || error); process.exitCode = 1; });
