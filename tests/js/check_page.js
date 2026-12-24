/* Compares every number and text of a yields report with the input files.

     node check_page.js PAGE.html RUN [RUN ...]        RUN: the folders the page was made from, in the same order

   The page's own data.js unpacks the numbers, as it does for the viewer. Ends with "OK", or with "FAIL", the first differences
   and exit code 1. */
"use strict";
const crypto = require("crypto"), fs = require("fs"), path = require("path"), zlib = require("zlib");

/* How far a number on the page may be from the file, relative to its size. Signal yields and histograms are packed with fewer
   digits; the slots of a signal histogram are measured by the highest one inside the axis, unless almost everything is outside. */
const YIELD = 4.9e-4, ERROR = 9.9e-4, BACKGROUND = 1e-9, BACKGROUND_SLOT = 0.004, SIGNAL_SLOT = 0.03, LIMIT = 1e-9;

const differences = [], largest = {};
let compared = 0;

/* `got` is from the page, `want` from the file. `where` makes the name of the place, only when it is needed. */
function near(what, where, got, want, allowed, size = Math.abs(want)) {
  const distance = Math.abs(got - want);
  compared++;
  if (size) largest[what] = Math.max(largest[what] || 0, distance / size);
  if (!(distance <= allowed * size + 1e-30)) differences.push(`${what}, ${where()}: page ${got}, file ${want}`);
}
function same(what, got, want) {
  compared++;
  got = JSON.stringify(got); want = JSON.stringify(want);
  if (got !== want) differences.push(`${what}: page ${got}, file ${want}`);
}

const unpack = (text) => zlib.gunzipSync(Buffer.from(text, "base64"));

function openPage(file) {
  const html = fs.readFileSync(file, "utf8"), tag = 'id="hep-fig-page">', start = html.indexOf(tag) + tag.length;
  const page = JSON.parse(html.slice(start, html.indexOf("</script>", start))), module = { exports: {} };
  new Function("module", "self", unpack(page.data).toString())(module, undefined);
  const stream = async (run, name) => new Uint8Array(unpack(page.runs[run][name]));
  return module.exports.open(JSON.parse(unpack(page.meta)), stream);
}
/* Like hep-fig, this tells a gzipped file by its first byte and not by its name. */
function readJson(folder, name) {
  const file = [name, name + ".gz"].map((option) => path.join(folder, option)).find(fs.existsSync);
  if (!file) return null;
  const bytes = fs.readFileSync(file);
  return JSON.parse(bytes[0] === 0x1f ? zlib.gunzipSync(bytes) : bytes);
}

const all = (list) => list.map(() => true);
const only = (list, i) => list.map((_, k) => k === i);
const orNull = (value) => (value === undefined ? null : value);
/* The points of a model in limits.json. A model may have a name like "constructor", which every object knows. */
const pointsOf = (points, model) => (Object.hasOwn(points, model) ? points[model] : []);
/* Is there a line r = 1 between these points? Not if they all lie in a row. */
function hasContour(points) {
  const [[x0, y0] = [], [x1, y1] = []] = points, isOffRow = ([x, y]) => (x - x0) * (y1 - y0) !== (y - y0) * (x1 - x0);
  return points.some(([, , r]) => r < 1) && points.some(([, , r]) => r > 1) && points.some(isOffRow);
}

/* A map of number arrays that are made when they are first used. */
class Sums extends Map {
  of(key, size) {
    if (!this.has(key)) this.set(key, new Float64Array(size));
    return this.get(key);
  }
}

/* Bins, eras and signals. Returns the position on the page of every signal of the file. */
function checkLists(model, run, yields) {
  same("raw and error", [run.hasRaw, run.hasError], [!!yields.background.raw, !!yields.background.error]);
  same("eras", run.eras.map((e) => [e.key, e.lumi_fb, e.energy_tev]), yields.eras.map((e) => [e.key, orNull(e.lumi_fb), orNull(e.energy_tev)]));
  for (const list of ["bins", "processes", "sources"]) same(list, model[list].map((x) => x.key), (yields[list] || []).map((x) => x.key));
  yields.bins.forEach((bin, b) => {
    same(`control of bin ${bin.key}`, model.bins[b].control, bin.control === true);
    for (const dim of model.dims) {
      const at = dim.at[b], cut = at < 0 ? undefined : dim.ranges ? dim.ranges[at] : dim.values[at];
      same(`${dim.key} of bin ${bin.key}`, cut, bin.at[dim.key]);
    }
  });
  const own = yields.signals || [], keys = new Set(own.map((signal) => signal.key));
  for (const { idx, key } of model.signals) same(`the run lacks ${key}`, !!run.lacks[idx], !keys.has(key));
  return own.map((signal) => {
    const found = model.signalByKey(signal.key);
    same(`signal ${signal.key}`, [found.model, found.x, found.y], [signal.model, orNull(signal.x), orNull(signal.y)]);
    return found.idx;
  });
}

/* Labels, colours, units, titles and ranges. What the files leave out gets a default, which the tests in Rust check. */
function checkTexts(model, r, folder, yields, hists) {
  const run = model.runs[r], { dimensions, models = [], signals = [], processes, sources = [], bins, eras } = yields;
  const compare = (name, shown, given, fields) => given.forEach((entry, i) => fields.forEach((field) => {
    if (entry[field] !== undefined) same(`${name} ${i}, ${field}`, shown[i][field], entry[field]);
  }));
  compare("run", [run], [yields], ["experiment", "status"]);
  compare("era", run.eras, eras, ["label"]);
  if (r === 0) {                                                                /* the other runs are shown with the lists of the first */
    compare("page", [{ control_label: model.controlLabel }], [yields], ["control_label"]);
    compare("bin", model.bins, bins, ["object"]);
    compare("process", model.processes, processes, ["label", "color"]);
    compare("source", model.sources, sources, ["label", "color"]);
    same("fake sources", model.sources.map(({ fake }) => !!fake), sources.map(({ fake }) => !!fake));
    compare("dimension", model.dims, dimensions, ["label", "short", "unit"]);
    compare("model", model.models, models, ["label", "color", "x_title", "y_title", "x_range", "y_range"]);
    compare("signal", signals.map(({ key }) => model.signalByKey(key)), signals, ["label"]);
  }
  for (const { key, model: name, x, y } of signals) {
    if (x !== undefined) same(`signal at (${x}, ${y})`, model.signals[model.signalAt(name, x, y)].key, key);
  }
  (hists ? hists.variables : []).forEach((variable, v) => {
    compare("variable", [run.variables[v]], [variable], ["label", "unit", "object"]);
    compare(`line of variable ${v},`, run.variables[v].lines, variable.lines || [], ["label", "color", "hide_for"]);
  });

  const lumi = new Map(), shown = [...model.eraText(r, all(eras)).matchAll(/([\d.]+) fb⁻¹(?: \((\S+) TeV\))?/g)];
  for (const { lumi_fb: fb, energy_tev: tev } of eras) if (fb) lumi.set(tev && String(tev), (lumi.get(tev && String(tev)) || 0) + fb);
  const isRight = ([, fb, tev]) => Math.abs(fb - lumi.get(tev)) < 0.0501;
  same("luminosity by energy", shown.map((sum) => [sum[2], isRight(sum)]), [...lumi.keys()].map((tev) => [tev, true]));

  const sorted = (entries) => Object.entries(entries).sort(([a], [b]) => (a < b ? -1 : 1));
  same("provenance", sorted(run.provenance), sorted(yields.provenance || {}));
  const sha256 = (name) => crypto.createHash("sha256").update(fs.readFileSync(path.join(folder, name))).digest("hex");
  const names = fs.readdirSync(folder).filter((name) => /^(yields|hists|limits)\.json(\.gz)?$/.test(name)).sort();
  same("files", run.files.map((file) => [file.name, file.sha256]), names.map((name) => [name, sha256(name)]));
}

function checkSignals(model, r, yields, signalAt) {
  const { eras, bins } = yields, table = yields.signal || { value: [] }, rowsOf = new Map();
  table.value.forEach((_, row) => {
    const key = signalAt[table.signal[row]] + "|" + table.era[row];
    rowsOf.has(key) ? rowsOf.get(key).push(row) : rowsOf.set(key, [row]);
  });
  for (const signal of model.signals) {
    const sum = new Float64Array(bins.length), size = new Float64Array(bins.length);
    eras.forEach((era, e) => {
      const page = model.signal(r, signal.idx, only(eras, e)), rows = rowsOf.get(signal.idx + "|" + e) || [], filled = new Set();
      for (const row of rows) {
        const b = table.bin[row], value = table.value[row], where = () => `${signal.key}, era ${era.key}, bin ${bins[b].key}`;
        near("signal yield", where, page.y[b], value, YIELD);
        if (table.raw) near("signal events", where, page.raw[b], table.raw[row], 0);
        if (table.error) near("signal error", where, Math.sqrt(page.e2[b]), table.error[row], ERROR);
        filled.add(b); sum[b] += value; size[b] += Math.abs(value);
      }
      const extra = bins.filter((_, b) => !filled.has(b) && (page.y[b] || page.raw[b] || page.e2[b]));
      if (extra.length) differences.push(`${signal.key}, era ${era.key}: the file has nothing in ${extra.map((bin) => bin.key)}`);
      same(`${signal.key} has no events in era ${era.key}`, page.emptyEras.includes(e), rows.length === 0);
    });
    const page = model.signal(r, signal.idx, all(eras));
    bins.forEach((bin, b) => near("signal, all eras", () => `${signal.key}, bin ${bin.key}`, page.y[b], sum[b], YIELD, size[b]));
  }
}

function checkBackground(model, r, yields) {
  const { eras, bins } = yields, table = yields.background;
  eras.forEach((era, e) => {
    const sums = new Sums();
    table.value.forEach((value, row) => {
      if (table.era[row] !== e) return;
      const parts = ["total", "process " + table.process[row]];
      if (table.source) parts.push("source " + table.source[row]);
      for (const part of parts) {
        const sum = sums.of(part + "|" + table.bin[row], 3);
        sum[0] += value; sum[1] += table.raw ? table.raw[row] : 0; sum[2] += table.error ? table.error[row] ** 2 : 0;
      }
    });
    const page = model.background(r, only(eras, e)), parts = [["total", page.total]];
    page.processes.forEach((part, i) => parts.push(["process " + i, part]));
    page.sources.forEach((part, i) => parts.push(["source " + i, part]));
    for (const [name, part] of parts) bins.forEach((bin, b) => {
      const [y, raw, e2] = sums.of(name + "|" + b, 3), where = () => `${name}, era ${era.key}, bin ${bin.key}`;
      near("background yield", where, part.y[b], y, BACKGROUND);
      near("background events", where, part.raw[b], raw, 0);
      near("background error squared", where, part.e2[b], e2, BACKGROUND);
    });
  });
}

/* The histograms of the file, for each variable by "bin|process|1|era" or "bin|source|0|era", and by "bin|signal|3" over all eras.
   All numbers are positions in the lists of yields.json. */
function histogramsOf(yields, hists) {
  const at = (list, own = []) => own.map((key) => yields[list].findIndex((x) => x.key === key));
  const [eraAt, binAt, processAt, sourceAt, signalAt] = ["eras", "bins", "processes", "sources", "signals"].map((list) => at(list, hists[list]));
  return hists.variables.map(({ edges, background, signal }) => {
    const sums = new Sums(), slots = edges.length + 1;
    background.value.forEach((value, row) => {
      const era = eraAt[background.era[row]], bin = binAt[background.bin[row]], slot = background.slot[row];
      sums.of(`${bin}|process|${processAt[background.process[row]]}|${era}`, slots)[slot] += value;
      if (background.source) sums.of(`${bin}|source|${sourceAt[background.source[row]]}|${era}`, slots)[slot] += value;
    });
    if (signal) signal.value.forEach((value, row) => {
      sums.of(`${binAt[signal.bin[row]]}|signal|${signalAt[signal.signal[row]]}`, slots)[signal.slot[row]] = value;
    });
    return sums;
  });
}

function checkHists(model, r, yields, hists, signalAt) {
  const { eras, bins } = yields, wanted = histogramsOf(yields, hists), splits = model.sources.length ? ["process", "source"] : ["process"];
  bins.forEach((bin, b) => eras.forEach((era, e) => splits.forEach((split) => {
    model.hists(r, [b], split, only(eras, e), -1).forEach(({ parts }, v) => parts.forEach((slots, part) => {
      const want = wanted[v].of(`${b}|${split}|${part}|${e}`, slots.length);
      const where = () => `${hists.variables[v].key}, ${split} ${part}, era ${era.key}, bin ${bin.key}`;
      slots.forEach((got, slot) => near("background histogram", where, got, want[slot], BACKGROUND_SLOT));
    }));
  })));

  for (const signal of model.signals) bins.forEach((bin, b) => {
    const key = `${b}|signal|${signalAt.indexOf(signal.idx)}`, there = wanted.some((sums) => sums.has(key));
    if (!there && (signal.idx + b) % 97) return;       /* of the empty ones a sample is enough */
    model.hists(r, [b], "process", all(eras), signal.idx).forEach(({ signal: slots }, v) => {
      const want = wanted[v].of(key, slots.length), size = Array.from(want, Math.abs);
      const inside = Math.max(...size.slice(1, -1)), highest = Math.max(...size);
      const peak = inside ? Math.max(inside, highest / 270000) : highest;
      const where = () => `${hists.variables[v].key}, ${signal.key}, bin ${bin.key}`;
      slots.forEach((got, slot) => near("signal histogram", where, got, want[slot], SIGNAL_SLOT, Math.max(peak, size[slot])));
    });
  });
}

/* The points of all contours. Reference contours are only on pages with one run. */
function checkLimits(model, r, limits, alone) {
  const { points, references = [] } = limits || { points: {} }, limitAt = new Map();
  const compare = (name, page, list = []) => {
    same(`points of ${name}`, page ? page.x.map((x, i) => [x, page.y[i]]) : [], list.map(([x, y]) => [x, y]));
    list.forEach(([x, y, limit], i) => near("limit", () => `${name} (${x}, ${y})`, page ? page.r[i] : NaN, limit, LIMIT));
  };
  for (const { key } of model.models) {
    const own = model.limits(r, key), given = pointsOf(points, key);
    compare(key, own, given);
    if (hasContour(given)) same(`${key} has a contour`, own.lines.length > 0, true);
    for (const [x, y, limit] of given) limitAt.set(`${key}|${x}|${y}`, limit);
    const shown = model.references(r, key), wanted = alone ? references.filter((reference) => pointsOf(reference.points, key).length) : [];
    same(`references of ${key}`, shown.map((x) => x.label), wanted.map((x) => x.label));
    shown.forEach((reference, i) => compare(`${key}, ${reference.label}`, reference.limits, wanted[i] && wanted[i].points[key]));
  }
  /* The limit of a signal belongs to this run and this point: no other point or run may lend its value. */
  for (const { idx, key, model: name, x, y } of model.signals) {
    const got = model.limit(r, idx), want = limitAt.get(`${name}|${x}|${y}`);
    if (want === undefined) same(`limit of ${key}`, got, null);
    else near("limit", () => key, got === null ? NaN : got, want, LIMIT);
  }
}

async function main([file, ...folders]) {
  const model = openPage(file);
  same("number of runs", model.runs.length, folders.length);
  for (const [r, folder] of folders.entries()) {
    const yields = readJson(folder, "yields.json"), hists = readJson(folder, "hists.json"), run = model.runs[r];
    const signalAt = checkLists(model, run, yields);
    checkTexts(model, r, folder, yields, hists);
    await model.load(r);
    checkSignals(model, r, yields, signalAt);
    checkBackground(model, r, yields);
    await model.loadHists(r);
    const variables = (list) => list && list.map(({ key, edges, lines = [] }) => [key, edges, lines.map((line) => line.x)]);
    same("variables", variables(run.variables), variables(hists && hists.variables));
    if (hists) checkHists(model, r, yields, hists, signalAt);
    checkLimits(model, r, readJson(folder, "limits.json"), folders.length === 1);
  }
  const report = Object.entries(largest).filter(([, x]) => x > 1e-6).map(([what, x]) => `${what} ${(100 * x).toFixed(2)}%`);
  console.log(`${compared} numbers compared; largest relative differences: ${report.join(", ")}`);
  if (!differences.length) return console.log("OK");
  console.log(`FAIL: ${differences.length} differences\n  ` + differences.slice(0, 12).join("\n  "));
  process.exitCode = 1;
}
module.exports = { readJson, pointsOf, histogramsOf };
if (require.main === module) main(process.argv.slice(2)).catch((error) => { console.log("FAIL", error.stack); process.exitCode = 1; });
