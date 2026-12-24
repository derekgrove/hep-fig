/* Data layer of the yields report: decodes the page's compact streams and answers "how much is in this bin?".
   No drawing and no DOM, so the tests run this same file under Node and compare every number with the input tables.

   const model = HepFigData.open(meta, stream);    meta: the page's metadata, stream(run, name): Promise of a Uint8Array
   model.background(run, eraOn)                    at once
   model.load(run).then(...)       -> model.signal(run, signal, eraOn)
   model.loadHists(run).then(...)  -> model.hists(run, bins, partition, eraOn, signal)

   run, signal and bin are positions in model.runs, model.signals and model.bins. eraOn holds one boolean per era of the run.
   docs/yields_report.md, "Page format", describes every stream and the words cell, pair, guess and slot. */
(function (root) {
  "use strict";

  /* ---- bytes ---- */

  // Little-endian numbers. The copy starts at a multiple of their size, as typed arrays want it.
  const little = (Type, bytes) => new Type(bytes.slice().buffer);

  // The same, but stored as all first bytes, then all second bytes, and so on.
  function planes(Type, bytes) {
    const width = Type.BYTES_PER_ELEMENT, n = bytes.length / width, out = new Uint8Array(bytes.length);
    for (let k = 0; k < width; k++) {
      for (let i = 0; i < n; i++) out[i * width + k] = bytes[k * n + i];
    }
    return new Type(out.buffer);
  }

  const bit = (bytes, i) => bytes[i >> 3] >> (7 - i % 8) & 1;
  const BITS = new Uint8Array(256);                                                    // number of bits that are set in a byte
  for (let i = 1; i < 256; i++) BITS[i] = BITS[i >> 1] + i % 2;

  // Hands out the entries of a stream one after the other.
  class Reader {
    constructor(entries) {
      this.entries = entries;
      this.at = 0;
    }
    next() { return this.entries[this.at++]; }
  }
  // In a damaged page the streams do not fit together: some entries are left over or missing.
  function check(isRight) {
    if (!isRight) throw new Error("the numbers do not add up");
  }
  const checkUsed = (...readers) => readers.forEach(({ at, entries }) => check(at === entries.length));

  /* ---- signal yields: events, yield and error of every cell ---- */

  const yieldOf = q => Math.exp(q / 1024), errorOf = q => Math.exp(q / 512);

  // L(n) of the guide. Most counts are small and come many times, so the results are kept.
  const logs = new Int32Array(1 << 17);
  function log(n) {
    if (n === 1) return 0;
    return logs[n] || (logs[n] = Math.floor(1024 * Math.log(n) + 0.5));                // beyond the end nothing is kept
  }

  // `base` holds the cells of an earlier run. Then the streams have only the cells that differ from it.
  function decodeSignals(about, streams, base, size) {
    const cells = readCells(streams[base ? "chg" : "occ"], size);
    const events = readEvents(cells, streams, base, size);
    const yields = readYields(cells, streams, events, base, size);
    const errors = readErrors(cells, streams, events, yields, base, about, size);
    return { events, yields, errors, listed: readListed(streams, size), e1: about.e1 };
  }
  const copyOr = (Type, before, { cells }) => before ? before.slice() : new Type(cells);

  // occ, chg: the numbers of the cells that have a bit. Every bin starts a new byte.
  function readCells(bits, { bins, perBin }) {
    const bytesPerBin = (perBin + 7) >> 3, cells = new Uint32Array(bits.reduce((sum, byte) => sum + BITS[byte], 0));
    check(bits.length === bins * bytesPerBin);
    let n = 0;
    bits.forEach((byte, i) => {
      const first = Math.floor(i / bytesPerBin) * perBin + i % bytesPerBin * 8;
      while (byte) {
        const place = Math.clz32(byte) - 24;
        cells[n++] = first + place;
        byte &= 127 >> place;
      }
    });
    return cells;
  }

  // n, nx: how many events, or how many more than in the base run.
  function readEvents(cells, streams, base, size) {
    const events = copyOr(Uint32Array, base && base.events, size), isElsewhere = base ? 0 : 255;
    const small = new Reader(streams.n), large = new Reader(little(Uint32Array, streams.nx));
    for (const cell of cells) {
      const n = small.next();
      events[cell] = n === isElsewhere ? large.next() : base ? events[cell] + n - 128 : n;
    }
    checkUsed(small, large);
    return events;
  }

  // a, f, vh, vl, vx: the yields as distances from a guess.
  function readYields(cells, streams, events, base, size) {
    const yields = copyOr(Int16Array, base && base.yields, size), { eras, perBin } = size;
    const a = planes(Int16Array, streams.a), f = planes(Int16Array, streams.f), { vl } = streams;
    const high = new Reader(streams.vh), full = new Reader(little(Int32Array, streams.vx));
    for (const cell of cells) {
      const n = events[cell], before = base ? base.events[cell] : 0;
      if (!n) {
        yields[cell] = 0;
        continue;
      }
      const weight = before ? yields[cell] - log(before) : a[cell % perBin] + f[Math.floor(cell / perBin) * eras + cell % eras];
      const low = high.at % 2 ? vl[high.at >> 1] & 15 : vl[high.at >> 1] >> 4, h = high.next();
      yields[cell] = log(n) + weight + (h ? (h - 128) * 16 + low : full.next());
    }
    checkUsed(high, full);
    return yields;
  }

  // e, ex: the errors as distances from yield / √n.
  function readErrors(cells, streams, events, yields, base, about, size) {
    const errors = copyOr(Int16Array, base && base.errors, size);
    const small = new Reader(streams.e), large = new Reader(little(Uint32Array, streams.ex));
    for (const cell of cells) {
      const n = events[cell];
      if (!n || !size.hasError || n === 1 && about.e1) {
        errors[cell] = 0;
        continue;
      }
      const e = small.next(), distance = e === 255 ? large.next() : e;
      errors[cell] = distance + about.p0 + ((2 * yields[cell] - log(n) + 2) >> 2);
    }
    checkUsed(small, large);
    return errors;
  }

  // xi, xv, xe: zero, negative and extreme yields in full, as signal -> cell -> [yield, error].
  function readListed(streams, { eras, perBin }) {
    const [yields, errors] = [streams.xv, streams.xe].map(bytes => little(Float32Array, bytes)), listed = new Map();
    little(Uint32Array, streams.xi).forEach((cell, i) => {
      const signal = Math.floor(cell % perBin / eras);
      if (!listed.has(signal)) listed.set(signal, new Map());
      listed.get(signal).set(cell, [yields[i], errors[i]]);
    });
    return listed;
  }

  /* ---- histograms. Only their places are worked out at once, the slots when a bin is shown ---- */

  // All slots of a run in one row: where each variable starts and ends, and which slots are underflow or overflow.
  function layoutOf(variables) {
    const isFlow = [], ranges = variables.map(({ edges }) => {
      const from = isFlow.length;
      for (let slot = 0; slot <= edges.length; slot++) isFlow.push(slot === 0 || slot === edges.length);
      return { from, to: isFlow.length };
    });
    const flowBits = new Uint8Array((isFlow.length + 7) >> 3);
    isFlow.forEach((yes, slot) => { if (yes) flowBits[slot >> 3] |= 128 >> slot % 8; });
    return { slots: isFlow.length, isFlow, flowBits, ranges };
  }

  /* `earlier` are the runs whose histograms this one may use. The result has for every pair
       scale   its column in hr, or -1 without histograms
       home    the run whose streams hold its slots
       place   its position in these streams */
  function decodeHists(run, streams, earlier, events, layout, size) {
    const { pairs, sums } = readPairs(streams, events, size), n = size.signals * size.bins;
    const scale = new Int32Array(n).fill(-1), home = new Int8Array(n).fill(-1), place = new Int32Array(n);
    pairs.forEach((pair, i) => { scale[pair] = i; });

    let asked = 0;
    for (const other of earlier) for (const pair of pairs) {
      if (home[pair] >= 0 || other.scale[pair] < 0 || !hasSameEvents(pair, events, other.events, size)) continue;
      if (!bit(streams.hs, asked++)) continue;
      home[pair] = other.home[pair];
      place[pair] = other.place[pair];
    }

    // The others stand in order of their events, then of the pair. Sorting one number that holds both is fast.
    const most = 2 ** 20 - 1, order = pairs.filter(pair => home[pair] < 0).map(pair => Math.min(sums[pair], most) * n + pair);
    Float64Array.from(order).sort().forEach((both, i) => {
      home[both % n] = run;
      place[both % n] = i;
    });
    const hr = planes(Int16Array, streams.hr);
    check(hr.length === pairs.length * layout.ranges.length);
    const slots = { ...slotStreams(streams, order.length, layout), ...backgroundStreams(streams) };
    return { events, scale, home, place, hr, scales: pairs.length, ...slots };
  }

  const firstCell = (pair, { bins, signals, eras }) => (pair % bins * signals + Math.floor(pair / bins)) * eras;
  function hasSameEvents(pair, events, others, size) {
    const first = firstCell(pair, size);
    for (let cell = first; cell < first + size.eras; cell++) if (events[cell] !== others[cell]) return false;
    return true;
  }
  // hp: the pairs that have histograms, and the number of events of every pair.
  function readPairs({ hp }, events, size) {
    const sums = new Float64Array(size.signals * size.bins), pairs = [];
    let asked = 0;
    for (let pair = 0; pair < sums.length; pair++) {
      const first = firstCell(pair, size);
      for (let cell = first; cell < first + size.eras; cell++) sums[pair] += events[cell];
      if (sums[pair] && bit(hp, asked++)) pairs.push(pair);
    }
    return { pairs, sums };
  }

  // hm, hc, ho: which slots of the `n` pairs are filled, their contents, and where these start for each pair.
  function slotStreams({ hm, hc, ho: flowBytes }, n, { flowBits }) {
    const ho = planes(Uint16Array, flowBytes), innerAt = new Uint32Array(n + 1), flowAt = new Uint32Array(n + 1);
    for (let i = 0; i < n; i++) {
      innerAt[i + 1] = innerAt[i];
      flowAt[i + 1] = flowAt[i];
      for (let k = 0; k < flowBits.length; k++) {
        const filled = hm[k * n + i];
        innerAt[i + 1] += BITS[filled & ~flowBits[k]];
        flowAt[i + 1] += BITS[filled & flowBits[k]];
      }
    }
    check(hm.length === flowBits.length * n && hc.length === innerAt[n] && ho.length === flowAt[n]);
    return { n, hm, hc, ho, innerAt, flowAt };
  }
  const backgroundStreams = ({ bo, be, bc, bs, bv }) => ({
    bo: little(Uint32Array, bo), be, bc: planes(Uint16Array, bc), bs: planes(Uint16Array, bs), bv: planes(Float32Array, bv)
  });

  // The slots of one pair. Only their ratios count.
  function slotsAt({ n, hm, hc, ho, innerAt, flowAt }, place, { slots, isFlow }) {
    const out = new Float64Array(slots), content = (code, minus) => code & minus ? -((code - minus) ** 2) : code ** 2;
    let inner = innerAt[place], flow = flowAt[place];
    isFlow.forEach((yes, slot) => {
      if (!(hm[(slot >> 3) * n + place] >> (7 - slot % 8) & 1)) return;
      out[slot] = yes ? content(ho[flow++], 1 << 15) : content(hc[inner++], 1 << 7);
    });
    return out;
  }

  /* ---- the model the viewer works with ---- */

  function open(meta, stream) {
    if (!meta || meta.format !== 2) throw new Error("unknown page format");
    const { processes, sources, models } = meta, table = meta.signals;
    const dims = meta.dimensions.map((dim, idx) => ({ idx, ...dim, at: meta.bins.at[dim.key] }));
    const bins = meta.bins.key.map((key, idx) => ({ idx, key, control: !!meta.bins.control[idx], object: meta.bins.object[idx] }));
    const signals = table.key.map((key, idx) => {
      const { key: model, color } = models[table.model[idx]];
      return { idx, key, model, modelIdx: table.model[idx], x: table.x[idx], y: table.y[idx], label: table.label[idx], color };
    });
    const runs = meta.runs.map((run, idx) => {
      const missing = new Set(run.missing);
      return {
        idx, label: run.label, color: run.color, experiment: run.experiment, status: run.status, eras: run.eras,
        provenance: run.provenance, files: run.files, variables: run.hists && run.hists.variables,
        hasRaw: run.has_raw, hasError: run.has_error, hasSignals: !!run.signal, hasLimits: !!run.limits,
        lacks: signals.map(signal => missing.has(signal.idx))
      };
    });
    const layouts = runs.map(run => run.variables && layoutOf(run.variables));
    const sizes = runs.map(({ eras: { length: eras }, hasError }) => {
      const perBin = signals.length * eras;
      return { bins: bins.length, signals: signals.length, eras, perBin, cells: bins.length * perBin, hasError };
    });

    /* ---- loading ---- */

    const tables = [], shapes = [];                                                    // what is decoded, by run
    const once = work => {
      const jobs = [];
      return run => jobs[run] || (jobs[run] = work(run));
    };
    async function fetchAll(run, names) {
      const parts = await Promise.all(names.map(name => stream(run, name)));
      return Object.fromEntries(names.map((name, i) => [name, parts[i]]));
    }
    const load = once(async run => {
      const about = meta.runs[run].signal;
      if (!about) return;
      const isFirst = about.base === null;
      const names = [isFirst ? "occ" : "chg", "n", "nx", "a", "f", "vh", "vl", "vx", "e", "ex", "xi", "xv", "xe"];
      const [streams] = await Promise.all([fetchAll(run, names), isFirst || load(about.base)]);
      tables[run] = decodeSignals(about, streams, isFirst ? null : tables[about.base], sizes[run]);
    });
    const loadHists = once(async run => {
      const about = meta.runs[run].hists;
      if (!about) return;
      const names = ["hp", "hr", "hs", "hm", "hc", "ho", "bo", "be", "bc", "bs", "bv"];
      const [streams] = await Promise.all([fetchAll(run, names), load(run), ...about.same_as.map(loadHists)]);
      const { events } = tables[run] || { events: new Uint32Array(sizes[run].cells) };
      shapes[run] = decodeHists(run, streams, about.same_as.map(other => shapes[other]), events, layouts[run], sizes[run]);
    });

    /* ---- yields ---- */

    // A table holds the yield, the events and the squared error of every bin.
    function newTable() {
      const [y, raw, e2] = [1, 2, 3].map(() => new Float64Array(bins.length));
      return { y, raw, e2 };
    }
    function addTo(table, bin, y, raw, error) {
      table.y[bin] += y;
      table.raw[bin] += raw;
      table.e2[bin] += error * error;
    }

    // One table for the total, one per process and one per source.
    function background(run, eraOn) {
      const { era, bin, process, source, raw, value, error } = meta.runs[run].background;
      const total = newTable(), byProcess = processes.map(newTable), bySource = sources.map(newTable);
      value.forEach((y, i) => {
        if (!eraOn[era[i]]) return;
        const parts = [total, byProcess[process[i]]];
        if (source) parts.push(bySource[source[i]]);
        for (const part of parts) addTo(part, bin[i], y, raw ? raw[i] : 0, error ? error[i] : 0);
      });
      return { total, processes: byProcess, sources: bySource };
    }

    // One table, and as `emptyEras` the eras in which this signal has no event in any bin.
    function signal(run, s, eraOn) {
      const { eras, hasRaw, hasError } = runs[run], out = newTable(), isFilled = eras.map(() => false);
      if (tables[run]) bins.forEach((_, bin) => cellsOf(run, bin, s).forEach(({ era, n, y, error }) => {
        isFilled[era] = true;
        if (eraOn[era]) addTo(out, bin, y, hasRaw ? n : 0, hasError ? error : 0);
      }));
      out.emptyEras = eras.map((_, era) => era).filter(era => !isFilled[era]);
      return out;
    }
    // The filled cells of one bin and signal.
    function cellsOf(run, bin, s) {
      const { events, yields, errors, listed, e1 } = tables[run], cells = [], inFull = listed.get(s), { eras } = sizes[run];
      for (let era = 0; era < eras; era++) {
        const cell = (bin * signals.length + s) * eras + era, n = events[cell], full = inFull && inFull.get(cell);
        if (!n) continue;
        const y = full ? full[0] : yieldOf(yields[cell]);
        cells.push({ era, n, y, error: full ? full[1] : n === 1 && e1 ? y : errorOf(errors[cell]), isFull: !!full });
      }
      return cells;
    }

    /* ---- histograms ---- */

    // For every variable { parts: [slots of each process or source], signal: slots or null }, added up over the bins in `which`.
    // Slot 0 is the underflow, the last one the overflow.
    function hists(run, which, partition, eraOn, s) {
      const shape = shapes[run], layout = layouts[run], bySource = partition === "source";
      if (!shape) return null;
      const newSlots = () => new Float64Array(layout.slots);
      const parts = (bySource ? sources : processes).map(newSlots), first = bySource ? processes.length : 0;
      const signal = s >= 0 && tables[run] ? newSlots() : null, { bo, be, bc, bs, bv } = shape;
      for (const bin of which) {
        for (let row = bo[bin]; row < bo[bin + 1]; row++) {
          const part = parts[bc[row] - first];
          if (part && eraOn[be[row]]) part[bs[row]] += bv[row];
        }
        if (signal) addShape(signal, run, bin, s);
      }
      const cut = (slots, { from, to }) => slots.subarray(from, to);
      return layout.ranges.map(range => ({ parts: parts.map(part => cut(part, range)), signal: signal && cut(signal, range) }));
    }
    // hr holds how much each histogram adds up to, compared with the yield of the pair over all eras. Where one of
    // these yields is listed in full, their sum can be zero. Then hr is not divided by it.
    function addShape(sum, run, bin, s) {
      const shape = shapes[run], layout = layouts[run], pair = s * bins.length + bin, column = shape.scale[pair];
      if (column < 0) return;
      const slots = slotsAt(shapes[shape.home[pair]], shape.place[pair], layout), cells = cellsOf(run, bin, s);
      const size = cells.some(cell => cell.isFull) ? 1 : cells.reduce((all, { y }) => all + y, 0);
      layout.ranges.forEach(({ from, to }, v) => {
        const own = slots.subarray(from, to), all = own.reduce((all, content) => all + Math.abs(content), 0);
        const scale = all && yieldOf(shape.hr[v * shape.scales + column]) * size / all;
        own.forEach((content, i) => { sum[from + i] += content * scale; });
      });
    }

    /* ---- limits, names and luminosity ---- */

    const limitsOf = meta.runs.map(run => new Map(Object.entries(run.limits || {})));
    const limits = (run, model) => limitsOf[run].get(model) || null;                   // { x, y, r, lines }
    // r of exactly this point in exactly this run, or null.
    function limit(run, s) {
      const { model, x, y } = signals[s], all = limits(run, model);
      const i = all ? all.x.findIndex((v, k) => v === x && all.y[k] === y) : -1;
      return i < 0 ? null : all.r[i];
    }
    const references = (run, model) => meta.runs[run].references.flatMap(({ label, color, limits }) => {
      const own = new Map(Object.entries(limits)).get(model);
      return own ? [{ label, color, limits: own }] : [];
    });

    const dimOf = new Map(dims.map(dim => [dim.key, dim])), signalOf = new Map(signals.map(signal => [signal.key, signal]));
    const signalAt = (model, x, y) => signals.findIndex(signal => signal.model === model && signal.x === x && signal.y === y);

    // "137.6 fb⁻¹ (13 TeV) + 62.4 fb⁻¹ (13.6 TeV)" from the eras that are on, or their names if a luminosity is missing.
    function eraText(run, eraOn) {
      const on = runs[run].eras.filter((_, i) => eraOn[i]), sums = new Map();
      if (!on.length) return "no era selected";
      if (on.some(era => era.lumi_fb === null)) return on.map(era => era.label).join(" + ");
      for (const { energy_tev: tev, lumi_fb: lumi } of on) sums.set(tev, (sums.get(tev) || 0) + lumi);
      // 4.25 lies in the middle, where JavaScript and Rust round to different sides. A hair more decides it.
      const text = ([tev, lumi]) => (lumi + 1e-9).toFixed(1) + " fb⁻¹" + (tev === null ? "" : " (" + tev + " TeV)");
      return [...sums].map(text).join(" + ");
    }

    return {
      meta, title: meta.title, view: meta.view, controlLabel: meta.control_label, runs, bins, dims, processes, sources, models, signals,
      dim: key => dimOf.get(key) || null, signalByKey: key => signalOf.get(key) || null, signalAt,
      background, load, isLoaded: run => !runs[run].hasSignals || !!tables[run], signal,
      loadHists, histsLoaded: run => !!shapes[run], hists, limits, limit, references, eraText
    };
  }

  root.HepFigData = { open };
  if (typeof module !== "undefined" && module.exports) module.exports = root.HepFigData;
})(typeof self !== "undefined" ? self : globalThis);
