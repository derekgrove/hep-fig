/* hep-fig yields3d — zero-dependency offline Canvas2D 3D & 2D yield viewer */
(function () {
  "use strict";

  if (typeof window === "undefined" || typeof document === "undefined") {
    return;
  }
  if (typeof window.__hepfigYields3dInit === "function") {
    window.__hepfigYields3dInit();
    return;
  }

  /* ── Palette & Theme Tokens ─────────────────────────────────────────────── */
  var THEMES = {
    cms_light: {
      name: "CMS Light",
      isDark: false,
      bg: "#ffffff",
      floor: "#f6f8fc",
      floorAlt: "#ebf1f8",
      floorGrid: "rgba(132, 152, 180, 0.26)",
      gutterLine: "rgba(95, 118, 150, 0.40)",
      wallX: "#f1f5fa",
      wallY: "#e8eff7",
      wallGrid: "rgba(148, 166, 192, 0.48)",
      wallVGrid: "rgba(148, 166, 192, 0.24)",
      axis: "#293548",
      tickText: "#334155",
      axisTitle: "#0f172a",
      barEdgeRgb: "18, 28, 45",
      zeroTile: "rgba(182, 198, 220, 0.24)",
      zeroEdge: "rgba(148, 166, 192, 0.42)",
      hoverRim: "#0068a8",
      hoverFill: "rgba(0, 104, 168, 0.18)",
      pinRim: "#d97706",
      pinFill: "rgba(245, 158, 11, 0.22)",
      emptyText: "#64748b"
    },
    paper: {
      name: "Paper Minimal",
      isDark: false,
      bg: "#ffffff",
      floor: "#fafafa",
      floorAlt: "#f2f4f7",
      floorGrid: "rgba(100, 116, 139, 0.24)",
      gutterLine: "rgba(51, 65, 85, 0.45)",
      wallX: "#fcfcfc",
      wallY: "#f6f7f9",
      wallGrid: "rgba(100, 116, 139, 0.36)",
      wallVGrid: "rgba(100, 116, 139, 0.20)",
      axis: "#0b1120",
      tickText: "#1e293b",
      axisTitle: "#0b1120",
      barEdgeRgb: "11, 17, 32",
      zeroTile: "rgba(203, 213, 225, 0.22)",
      zeroEdge: "rgba(148, 163, 184, 0.44)",
      hoverRim: "#0f172a",
      hoverFill: "rgba(15, 23, 42, 0.14)",
      pinRim: "#b45309",
      pinFill: "rgba(217, 119, 6, 0.20)",
      emptyText: "#475569"
    },
    slate: {
      name: "Slate Studio",
      isDark: true,
      bg: "#111927",
      floor: "#172235",
      floorAlt: "#1c2b43",
      floorGrid: "rgba(148, 163, 184, 0.17)",
      gutterLine: "rgba(148, 163, 184, 0.34)",
      wallX: "#162133",
      wallY: "#121b2c",
      wallGrid: "rgba(148, 163, 184, 0.23)",
      wallVGrid: "rgba(148, 163, 184, 0.12)",
      axis: "#94a3b8",
      tickText: "#cbd5e1",
      axisTitle: "#f1f5f9",
      barEdgeRgb: "6, 10, 18",
      zeroTile: "rgba(51, 65, 85, 0.26)",
      zeroEdge: "rgba(100, 116, 139, 0.36)",
      hoverRim: "#38bdf8",
      hoverFill: "rgba(56, 189, 248, 0.24)",
      pinRim: "#fbbf24",
      pinFill: "rgba(251, 191, 36, 0.28)",
      emptyText: "#94a3b8"
    }
  };

  var CAMERA_PRESETS = {
    iso: { yaw: -0.98, pitch: 0.50, zoom: 1.0, panX: 0, panY: 0 },
    front: { yaw: -1.32, pitch: 0.28, zoom: 1.06, panX: 0, panY: 0 },
    steep: { yaw: -0.84, pitch: 0.85, zoom: 1.0, panX: 0, panY: 0 },
    high: { yaw: -0.92, pitch: 1.34, zoom: 1.02, panX: 0, panY: 0 }
  };

  var DEFAULT_ERA_LUMI_FB = {
    "2016APV": 19.52,
    "2016": 16.81,
    "2017": 41.48,
    "2018": 59.83,
    "2022": 7.98,
    "2022EE": 26.67,
    "2023": 17.79,
    "2023BPix": 9.45,
    "2024": 109.0,
    "2025": 100.0
  };

  /* ── Binary Gzip Signal Blob Decoder (Zero CDN, native DecompressionStream) */
  function b64ToBytes(b64) {
    if (!b64 || typeof b64 !== "string") return new Uint8Array(0);
    var bin = window.atob(b64);
    var len = bin.length;
    var out = new Uint8Array(len);
    for (var i = 0; i < len; i++) out[i] = bin.charCodeAt(i);
    return out;
  }

  function gunzipMaybe(bytes) {
    if (bytes.length >= 2 && bytes[0] === 0x1f && bytes[1] === 0x8b && typeof DecompressionStream === "function") {
      var stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"));
      return new Response(stream).arrayBuffer().then(function (ab) {
        return new Uint8Array(ab);
      });
    }
    return Promise.resolve(bytes);
  }

  function unshuffle4ToBuffer(bytes, offset, n) {
    var out = new Uint8Array(n * 4);
    var p0 = offset;
    var p1 = offset + n;
    var p2 = offset + 2 * n;
    var p3 = offset + 3 * n;
    for (var i = 0; i < n; i++) {
      var j = i * 4;
      out[j] = bytes[p0 + i];
      out[j + 1] = bytes[p1 + i];
      out[j + 2] = bytes[p2 + i];
      out[j + 3] = bytes[p3 + i];
    }
    return out.buffer;
  }

  function gunzipB64(b64) {
    if (!b64 || typeof b64 !== "string") return Promise.resolve(new Uint8Array(0));
    return gunzipMaybe(b64ToBytes(b64));
  }

  function sliceBytesBuf(bytes) {
    return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
  }

  function decodeSignalBlobGz(blob) {
    if (!blob || !blob.offsets_b64 || !blob.data_b64) {
      return Promise.resolve(null);
    }
    return Promise.all([gunzipB64(blob.offsets_b64), gunzipB64(blob.data_b64)]).then(function (parts) {
      var offBytes = parts[0];
      var datBytes = parts[1];
      var offsets = new Uint32Array(sliceBytesBuf(offBytes));
      var n = Math.floor(datBytes.byteLength / 14);
      var binBuf = datBytes.buffer.slice(datBytes.byteOffset, datBytes.byteOffset + 2 * n);
      var binIdx = new Uint16Array(binBuf);
      var raw = new Uint32Array(unshuffle4ToBuffer(datBytes, 2 * n, n));
      var yld = new Float32Array(unshuffle4ToBuffer(datBytes, 6 * n, n));
      var err = new Float32Array(unshuffle4ToBuffer(datBytes, 10 * n, n));
      var nEras = Number(blob.n_eras) || 1;
      var nSignals = Number(blob.n_signals) || 0;
      return {
        offsets: offsets,
        binIdx: binIdx,
        raw: raw,
        yld: yld,
        err: err,
        nEras: nEras,
        nSignals: nSignals,
        nRecords: n
      };
    });
  }

  function decodeBinHistsGz(blob) {
    if (!blob || !Array.isArray(blob.variables) || blob.variables.length === 0) {
      return Promise.resolve(null);
    }
    var vars = blob.variables.map(function (v, vi) {
      var edges = Array.isArray(v.edges) ? v.edges.map(Number) : [];
      var nb = Math.max(0, edges.length - 1);
      var slotOffset = typeof v.slot_offset === "number" ? v.slot_offset : 0;
      var nSlots = typeof v.n_slots === "number" ? v.n_slots : (nb + 2);
      var vlines = Array.isArray(v.vlines)
        ? v.vlines.filter(function (vl) { return vl && typeof vl.x === "number" && isFinite(vl.x); }).map(function (vl) {
            return {
              x: Number(vl.x),
              label: cleanLatexText(vl.label || ""),
              color: vl.color || "#555555"
            };
          })
        : [];
      return {
        idx: vi,
        key: String(v.key || ("var_" + vi)),
        label: cleanLatexText(v.label || v.key || ("Var " + (vi + 1))),
        xlabel: cleanLatexText(v.xlabel || v.label || v.key || ""),
        ylabel_unit: cleanLatexText(v.ylabel_unit || ""),
        edges: edges,
        nb: nb,
        vlines: vlines,
        slot_offset: slotOffset,
        n_slots: nSlots
      };
    });
    var totalSlots = Number(blob.total_slots) || 0;
    for (var vi0 = 0; vi0 < vars.length; vi0++) {
      var endSlot = vars[vi0].slot_offset + vars[vi0].n_slots;
      if (endSlot > totalSlots) totalSlots = endSlot;
    }
    var slotToVar = new Int16Array(totalSlots);
    slotToVar.fill(-1);
    for (var vi1 = 0; vi1 < vars.length; vi1++) {
      var so = vars[vi1].slot_offset;
      var ns = vars[vi1].n_slots;
      for (var sk = 0; sk < ns && (so + sk) < totalSlots; sk++) {
        slotToVar[so + sk] = vi1;
      }
    }

    return Promise.all([
      gunzipB64(blob.bkg_offsets_b64),
      gunzipB64(blob.bkg_data_b64),
      gunzipB64(blob.sig_offsets_b64),
      gunzipB64(blob.sig_pair_bins_b64),
      gunzipB64(blob.sig_pair_mult_b64),
      gunzipB64(blob.sig_pair_offsets_b64),
      gunzipB64(blob.sig_hbin_b64),
      gunzipB64(blob.sig_q_b64)
    ]).then(function (p) {
      var bkgOffsets = p[0].byteLength >= 4 ? new Uint32Array(sliceBytesBuf(p[0])) : new Uint32Array(0);
      var bkgDat = p[1];
      var nBkg = Math.floor(bkgDat.byteLength / 7);
      var bkgEra = nBkg > 0 ? bkgDat.subarray(0, nBkg) : new Uint8Array(0);
      var bkgPartComp = nBkg > 0 ? bkgDat.subarray(nBkg, 2 * nBkg) : new Uint8Array(0);
      var bkgFlatHbin = nBkg > 0 ? bkgDat.subarray(2 * nBkg, 3 * nBkg) : new Uint8Array(0);
      var bkgVal = nBkg > 0 ? new Float32Array(unshuffle4ToBuffer(bkgDat, 3 * nBkg, nBkg)) : new Float32Array(0);

      var sigOffsets = p[2].byteLength >= 4 ? new Uint32Array(sliceBytesBuf(p[2])) : new Uint32Array(0);
      var sigPairBins = p[3].byteLength >= 2 ? new Uint16Array(sliceBytesBuf(p[3])) : new Uint16Array(0);
      var sigPairMult = p[4].byteLength >= 2 ? new Uint16Array(sliceBytesBuf(p[4])) : new Uint16Array(0);
      var sigPairOffsets = p[5].byteLength >= 4 ? new Uint32Array(sliceBytesBuf(p[5])) : new Uint32Array(0);
      var sigHbin = p[6];
      var sigQ = p[7];

      return {
        variables: vars,
        totalSlots: totalSlots,
        slotToVar: slotToVar,
        nBins: Number(blob.n_bins) || 0,
        nBkgRecords: nBkg,
        bkgOffsets: bkgOffsets,
        bkgEra: bkgEra,
        bkgPartComp: bkgPartComp,
        bkgFlatHbin: bkgFlatHbin,
        bkgVal: bkgVal,
        nSignals: Number(blob.n_signals) || 0,
        sigOffsets: sigOffsets,
        sigPairBins: sigPairBins,
        sigPairMult: sigPairMult,
        sigPairOffsets: sigPairOffsets,
        sigHbin: sigHbin,
        sigQ: sigQ
      };
    });
  }

  var FALLBACK_COLORS = [
    "#4E79A7", "#F28E2B", "#E15759", "#76B7B2",
    "#59A14F", "#EDC948", "#B07AA1", "#FF9DA7",
    "#9C755F", "#BAB0AC"
  ];

  var DEFAULT_PROMPT_RGB = [78, 121, 167];
  var DEFAULT_FAKE_RGB = [242, 142, 43];
  var DEFAULT_TOTAL_BKG_RGB = [62, 114, 168];

  /* ── Color Helpers ──────────────────────────────────────────────────────── */
  function clamp(v, lo, hi) {
    return v < lo ? lo : v > hi ? hi : v;
  }

  function parseHex(hex, fallback) {
    if (!hex || typeof hex !== "string") return fallback || [100, 116, 139];
    var h = hex.trim();
    if (h[0] === "#") h = h.slice(1);
    if (h.length === 3) {
      return [
        parseInt(h[0] + h[0], 16) || 0,
        parseInt(h[1] + h[1], 16) || 0,
        parseInt(h[2] + h[2], 16) || 0
      ];
    }
    if (h.length >= 6) {
      return [
        parseInt(h.slice(0, 2), 16) || 0,
        parseInt(h.slice(2, 4), 16) || 0,
        parseInt(h.slice(4, 6), 16) || 0
      ];
    }
    return fallback || [100, 116, 139];
  }

  function rgbCss(rgb, a) {
    if (a === undefined || a >= 1) {
      return "rgb(" + Math.round(rgb[0]) + "," + Math.round(rgb[1]) + "," + Math.round(rgb[2]) + ")";
    }
    return "rgba(" + Math.round(rgb[0]) + "," + Math.round(rgb[1]) + "," + Math.round(rgb[2]) + "," + a + ")";
  }

  function shadeRgb(rgb, factor) {
    return [
      clamp(Math.round(rgb[0] * factor), 0, 255),
      clamp(Math.round(rgb[1] * factor), 0, 255),
      clamp(Math.round(rgb[2] * factor), 0, 255)
    ];
  }

  function mixRgb(a, b, t) {
    var k = clamp(t, 0, 1);
    return [
      a[0] + (b[0] - a[0]) * k,
      a[1] + (b[1] - a[1]) * k,
      a[2] + (b[2] - a[2]) * k
    ];
  }

  function sampleRamp(stops, t) {
    var k = clamp(t, 0, 1);
    var n = stops.length - 1;
    var scaled = k * n;
    var idx = Math.min(n - 1, Math.floor(scaled));
    return mixRgb(stops[idx], stops[idx + 1], scaled - idx);
  }

  function isDarkRgb(rgb) {
    return 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2] < 142;
  }

  function signalColorSpec(sigColorHex, isDark) {
    var upper = (sigColorHex || "").trim().toUpperCase();
    var useDefaultWarm = !upper || upper === "#D94E28" || upper === "#D95F02" || upper === "#E04A1F" || upper === "#DC4419" || upper === "#E45224";
    if (useDefaultWarm) {
      var acc = isDark ? [251, 113, 69] : [217, 78, 40];
      return {
        accent: acc,
        soft: isDark ? rgbCss(acc, 0.15) : rgbCss(mixRgb(acc, [255, 255, 255], 0.90)),
        border: isDark ? rgbCss(acc, 0.44) : rgbCss(mixRgb(acc, [255, 255, 255], 0.56)),
        barStops: isDark
          ? [[246, 150, 112], [244, 96, 52], [226, 52, 34]]
          : [[246, 168, 134], [228, 82, 38], [182, 32, 18]],
        heatStops: isDark
          ? [[23, 33, 50], [120, 44, 32], [210, 80, 38], [248, 142, 70], [254, 222, 144]]
          : [[255, 250, 247], [254, 216, 192], [246, 144, 96], [224, 72, 34], [154, 20, 18]]
      };
    }
    var base = parseHex(sigColorHex, [217, 78, 40]);
    var accCustom = isDark ? mixRgb(base, [255, 255, 255], 0.28) : base;
    return {
      accent: accCustom,
      soft: isDark ? rgbCss(accCustom, 0.16) : rgbCss(mixRgb(base, [255, 255, 255], 0.90)),
      border: isDark ? rgbCss(accCustom, 0.46) : rgbCss(mixRgb(base, [255, 255, 255], 0.55)),
      barStops: isDark
        ? [mixRgb(base, [255, 255, 255], 0.36), mixRgb(base, [255, 255, 255], 0.10), shadeRgb(base, 0.80)]
        : [mixRgb(base, [255, 255, 255], 0.50), base, shadeRgb(base, 0.72)],
      heatStops: isDark
        ? [[23, 33, 50], mixRgb([23, 33, 50], base, 0.50), base, mixRgb(base, [255, 255, 255], 0.34), mixRgb(base, [255, 255, 255], 0.72)]
        : [mixRgb(base, [255, 255, 255], 0.94), mixRgb(base, [255, 255, 255], 0.72), mixRgb(base, [255, 255, 255], 0.38), base, shadeRgb(base, 0.60)]
    };
  }

  function signalBarRgb(normH, sigColorHex, isDark) {
    return sampleRamp(signalColorSpec(sigColorHex, isDark).barStops, clamp(normH, 0, 1));
  }

  var MATRIX_RAMPS = {
    sig_light: [[255, 250, 247], [254, 216, 192], [246, 144, 96], [224, 72, 34], [154, 20, 18]],
    sig_dark: [[23, 33, 50], [120, 44, 32], [210, 80, 38], [248, 142, 70], [254, 222, 144]],
    bkg_light: [[248, 251, 255], [208, 228, 246], [118, 173, 218], [48, 109, 170], [18, 52, 102]],
    bkg_dark: [[23, 33, 50], [34, 70, 112], [56, 132, 190], [100, 194, 228], [202, 242, 255]],
    fake_light: [[255, 251, 244], [253, 224, 176], [240, 160, 68], [202, 92, 24], [126, 40, 14]],
    fake_dark: [[23, 33, 50], [110, 60, 26], [198, 114, 34], [244, 174, 68], [254, 232, 156]]
  };

  /* ── Text, Number & Natural Physics Sorting Helpers ─────────────────────── */
  function cleanLatexText(s) {
    if (!s) return "";
    return String(s)
      .replace(/\$\^\{-1\}\$/g, "\u207b\u00b9")
      .replace(/\$\\Delta\s*m\$/g, "\u0394m")
      .replace(/\$\\pm\$/g, "\u00b1")
      .replace(/\\infty/g, "\u221e")
      .replace(/\$/g, "");
  }

  function prettyCategory(cat, sbShort) {
    if (!cat) return "";
    var s = String(cat);
    if (/^sideband$/i.test(s)) return sbShort || "Sideband";
    return s
      .replace(/_mumu\b/g, " \u03bc\u03bc")
      .replace(/_emu\b/g, " e\u03bc")
      .replace(/_ee\b/g, " ee")
      .replace(/noOSSF/g, "no-OSSF")
      .replace(/_/g, " ");
  }

  function baseRegionOf(r) {
    return String(r || "").replace(/(?:_sideband|_sb)$/i, "");
  }

  function fmtYield(v) {
    if (v === null || v === undefined || !isFinite(v)) return "0";
    var av = Math.abs(v);
    if (av < 1e-9) return "0";
    if (av < 0.001) return v < 0 ? "-<0.001" : "<0.001";
    if (av < 0.1) return v.toFixed(3);
    if (av < 10) return v.toFixed(2);
    if (av < 100) return v.toFixed(1);
    return Math.round(v).toLocaleString("en-US");
  }

  function fmtInt(v) {
    if (v === null || v === undefined || !isFinite(v)) return "0";
    return Math.max(0, Math.round(v)).toLocaleString("en-US");
  }

  function fmtEff(v) {
    if (v === null || v === undefined || !isFinite(v) || v <= 1e-9) return "0";
    if (v < 0.01) return "<0.01";
    if (v < 1) return v.toFixed(2);
    if (v < 10) return v.toFixed(1);
    return Math.round(v).toLocaleString("en-US");
  }

  function fmtQtyCell(v, qtyMode, isInf) {
    if (isInf) return "\u221e";
    if (qtyMode === "raw") return fmtInt(v);
    if (qtyMode === "effective") return fmtEff(v);
    if (qtyMode === "sb" || qtyMode === "ssqrtb") {
      if (!isFinite(v) || v <= 1e-9) return "\u2014";
      if (v < 0.001) return "<0.001";
      if (v < 0.1) return v.toFixed(3);
      if (v < 10) return v.toFixed(2);
      return v.toFixed(1);
    }
    return v <= 1e-9 ? "\u2014" : fmtYield(v);
  }

  function qtyModeLabel(mode) {
    if (mode === "raw") return "Raw";
    if (mode === "effective") return "Effective";
    if (mode === "sb") return "S/B";
    if (mode === "ssqrtb") return "S/\u221aB";
    return "Weighted";
  }

  function qtyAxisTitle(mode, panelKind, logZ) {
    var base = "Yield";
    if (mode === "raw") base = "Raw Events";
    else if (mode === "effective") base = "N_eff";
    else if (mode === "sb") base = panelKind === "sig" ? "S / B" : "B (Yield)";
    else if (mode === "ssqrtb") base = panelKind === "sig" ? "S / \u221aB" : "B (Yield)";
    return logZ ? (base + " (log)") : base;
  }

  function fmtTick(v) {
    if (!isFinite(v) || Math.abs(v) < 1e-12) return "0";
    var av = Math.abs(v);
    if (av >= 10000) return (v / 1000).toFixed(0) + "k";
    if (av >= 1000) {
      var k = v / 1000;
      return Math.abs(k - Math.round(k)) < 1e-6 ? Math.round(k) + "k" : k.toFixed(1) + "k";
    }
    if (av >= 10) return Math.round(v).toString();
    if (av >= 1) return Math.abs(v - Math.round(v)) < 1e-6 ? Math.round(v).toString() : v.toFixed(1);
    if (av >= 0.1) return Number(v.toFixed(2)).toString();
    return Number(v.toFixed(3)).toString();
  }

  function fmtCellNum(v) {
    if (!isFinite(v) || v <= 1e-9) return "";
    if (v < 0.005) return "<0.01";
    if (v < 0.1) return v.toFixed(2);
    if (v < 10) return v.toFixed(1);
    if (v < 1000) return Math.round(v).toString();
    return (v / 1000).toFixed(1) + "k";
  }

  function fmtRatio(s, b) {
    if (b <= 1e-12) return s > 1e-12 ? "\u221e" : "0";
    var r = s / b;
    if (r < 0.001) return "<0.001";
    if (r < 0.1) return r.toFixed(3);
    if (r < 10) return r.toFixed(2);
    return r.toFixed(1);
  }

  function rangeSortKey(str) {
    if (!str) return [1e9, 1e9, ""];
    var s = String(str).trim();
    if (s.toLowerCase() === "all") return [-1, -1, s];
    var m = s.match(/(-?\d+(?:\.\d+)?)\s*(?:[\u2013\u2014\-]|to)?\s*(-?\d+(?:\.\d+)?|\+|inf|\u221e)?/i);
    if (!m) return [1e8, 1e8, s];
    var lo = parseFloat(m[1]);
    var hi = lo;
    if (m[2]) {
      if (m[2] === "+" || m[2] === "\u221e" || m[2].toLowerCase() === "inf") {
        hi = 1e9;
      } else {
        hi = parseFloat(m[2]);
      }
    }
    return [isFinite(lo) ? lo : 1e8, isFinite(hi) ? hi : 1e8, s];
  }

  function cmpRange(a, b) {
    var ka = rangeSortKey(a);
    var kb = rangeSortKey(b);
    if (ka[0] !== kb[0]) return ka[0] - kb[0];
    if (ka[1] !== kb[1]) return ka[1] - kb[1];
    return ka[2].localeCompare(kb[2]);
  }

  var TIER_RANK = { Gold: 0, Silver: 1, Bronze: 2 };
  function cmpTier(a, b) {
    var ra = TIER_RANK.hasOwnProperty(a) ? TIER_RANK[a] : 99;
    var rb = TIER_RANK.hasOwnProperty(b) ? TIER_RANK[b] : 99;
    if (ra !== rb) return ra - rb;
    return String(a).localeCompare(String(b));
  }

  function regionSortKey(r) {
    var s = String(r || "");
    var sb = /(?:_sideband|_sb|sideband)$/i.test(s) ? 1 : 0;
    var base = baseRegionOf(s);
    var m = base.match(/^(\d+)L(\d+)SJ/i);
    if (m) return [parseInt(m[1], 10), parseInt(m[2], 10), sb, s];
    var m2 = base.match(/^(\d+)L/i);
    if (m2) return [parseInt(m2[1], 10), 99, sb, s];
    return [99, 99, sb, s];
  }

  function cmpRegion(a, b) {
    var ka = regionSortKey(a);
    var kb = regionSortKey(b);
    for (var i = 0; i < 3; i++) {
      if (ka[i] !== kb[i]) return ka[i] - kb[i];
    }
    return ka[3].localeCompare(kb[3]);
  }

  var CAT_RANK = {
    OS_ee: 0, OS_mumu: 1, OS_emu: 2,
    OSSF: 3, noOSSF: 4,
    SS: 5, SS_ee: 6, SS_mumu: 7, SS_emu: 8,
    sideband: 90, Sideband: 90
  };
  function cmpCategory(a, b) {
    var ra = CAT_RANK.hasOwnProperty(a) ? CAT_RANK[a] : 99;
    var rb = CAT_RANK.hasOwnProperty(b) ? CAT_RANK[b] : 99;
    if (ra !== rb) return ra - rb;
    return String(a).localeCompare(String(b));
  }

  function cmpBinNatural(a, b) {
    var c = cmpRegion(a.region, b.region);
    if (c !== 0) return c;
    c = cmpTier(a.tier, b.tier);
    if (c !== 0) return c;
    c = cmpCategory(a.category, b.category);
    if (c !== 0) return c;
    c = cmpRange(a.RISR, b.RISR);
    if (c !== 0) return c;
    c = cmpRange(a.PTISR, b.PTISR);
    if (c !== 0) return c;
    c = cmpRange(a.Mperp, b.Mperp);
    if (c !== 0) return c;
    c = cmpRange(a.lephad, b.lephad);
    if (c !== 0) return c;
    return String(a.bin).localeCompare(String(b.bin));
  }

  function cmpKinNatural(a, b) {
    var c = cmpRange(a.RISR, b.RISR);
    if (c !== 0) return c;
    c = cmpRange(a.PTISR, b.PTISR);
    if (c !== 0) return c;
    c = cmpRange(a.Mperp, b.Mperp);
    if (c !== 0) return c;
    return cmpRange(a.lephad, b.lephad);
  }

  function getSigValue(bin, sigKey) {
    if (!sigKey || !bin || !bin.signals) return 0;
    var v = bin.signals[sigKey];
    if (typeof v === "number") return isFinite(v) ? Math.max(0, v) : 0;
    if (v && typeof v === "object" && typeof v.s === "number") {
      return isFinite(v.s) ? Math.max(0, v.s) : 0;
    }
    return 0;
  }

  /* ── Z-Scale & Tick Calculation ─────────────────────────────────────────── */
  function niceCeilLinear(maxVal) {
    if (!isFinite(maxVal) || maxVal <= 0) return 1;
    var exp = Math.floor(Math.log10(maxVal));
    var base = Math.pow(10, exp);
    var norm = maxVal / base;
    var steps = [1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10];
    for (var i = 0; i < steps.length; i++) {
      if (norm <= steps[i] * 0.999) return steps[i] * base;
    }
    return 10 * base;
  }

  function buildZScale(maxVal, logZ) {
    var safeMax = isFinite(maxVal) && maxVal > 0 ? maxVal : 1;
    if (!logZ) {
      var top = niceCeilLinear(safeMax * 1.05);
      var rawStep = top / 5;
      var exp = Math.floor(Math.log10(rawStep));
      var mag = Math.pow(10, exp);
      var r = rawStep / mag;
      var step = (r <= 1 ? 1 : r <= 2 ? 2 : r <= 2.5 ? 2.5 : r <= 5 ? 5 : 10) * mag;
      var ticks = [];
      for (var t = 0; t <= top + step * 1e-6; t += step) {
        if (t <= top * 1.001) ticks.push(Number(t.toPrecision(8)));
      }
      if (ticks.length < 2) ticks = [0, top];
      return {
        logZ: false,
        zTop: top,
        ticks: ticks,
        map: function (v) {
          if (!isFinite(v) || v <= 0) return 0;
          return clamp(v / top, 0, 1);
        }
      };
    }

    /* Smooth log10(1 + z) scale */
    var topLogVal = Math.max(safeMax * 1.15, 0.5);
    var logTop = Math.log10(1 + topLogVal);
    var candidates = [0, 0.2, 0.5, 1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000, 50000, 100000, 500000, 1000000];
    var usable = [];
    for (var i = 0; i < candidates.length; i++) {
      if (candidates[i] <= topLogVal * 1.02) usable.push(candidates[i]);
    }
    /* Filter ticks so fractional spacing >= 0.13 */
    var picked = [0];
    var lastFrac = 0;
    for (var j = 1; j < usable.length; j++) {
      var f = Math.log10(1 + usable[j]) / logTop;
      if (f - lastFrac >= 0.14) {
        picked.push(usable[j]);
        lastFrac = f;
      }
    }
    if (picked.length < 2) {
      picked = [0, Number(safeMax.toPrecision(2))];
    }
    return {
      logZ: true,
      zTop: topLogVal,
      ticks: picked,
      map: function (v) {
        if (!isFinite(v) || v <= 0) return 0;
        return clamp(Math.log10(1 + v) / logTop, 0, 1);
      }
    };
  }

  /* ── 2D Point-in-Convex-Quad Hit Testing ────────────────────────────────── */
  function pointInQuad(px, py, q) {
    var sign = 0;
    for (var i = 0; i < 4; i++) {
      var x1 = q[i * 2];
      var y1 = q[i * 2 + 1];
      var x2 = q[((i + 1) % 4) * 2];
      var y2 = q[((i + 1) % 4) * 2 + 1];
      var cross = (x2 - x1) * (py - y1) - (y2 - y1) * (px - x1);
      if (Math.abs(cross) < 1e-6) continue;
      if (sign === 0) sign = cross > 0 ? 1 : -1;
      else if ((cross > 0 ? 1 : -1) !== sign) return false;
    }
    return true;
  }

  function hitTestItems(items, mx, my) {
    for (var i = items.length - 1; i >= 0; i--) {
      var it = items[i];
      if (mx < it.minX || mx > it.maxX || my < it.minY || my > it.maxY) continue;
      if (it.rect) return it.cellIdx;
      var quads = it.quads;
      for (var q = 0; q < quads.length; q++) {
        if (pointInQuad(mx, my, quads[q])) return it.cellIdx;
      }
    }
    return -1;
  }

  /* ── DOM Construction Helper ────────────────────────────────────────────── */
  function el(tag, attrs, children) {
    var node = document.createElement(tag);
    if (attrs) {
      for (var k in attrs) {
        if (!Object.prototype.hasOwnProperty.call(attrs, k)) continue;
        var val = attrs[k];
        if (val === null || val === undefined) continue;
        if (k === "className") node.className = val;
        else if (k === "text") node.textContent = val;
        else if (k === "html") node.innerHTML = val;
        else if (k === "style" && typeof val === "object") {
          for (var sk in val) {
            if (Object.prototype.hasOwnProperty.call(val, sk)) node.style[sk] = val[sk];
          }
        } else if (k.slice(0, 2) === "on" && typeof val === "function") {
          node.addEventListener(k.slice(2).toLowerCase(), val);
        } else {
          node.setAttribute(k, String(val));
        }
      }
    }
    if (children !== undefined && children !== null) {
      var arr = Array.isArray(children) ? children : [children];
      for (var i = 0; i < arr.length; i++) {
        var c = arr[i];
        if (c === null || c === undefined || c === false) continue;
        node.appendChild(typeof c === "string" ? document.createTextNode(c) : c);
      }
    }
    return node;
  }

  /* ── Normalize Incoming Payload ─────────────────────────────────────────── */
  function normalizeComponentList(arr) {
    if (!Array.isArray(arr) || arr.length === 0) return [];
    return arr.map(function (p, idx) {
      var col = p.color || FALLBACK_COLORS[idx % FALLBACK_COLORS.length];
      return {
        key: String(p.key),
        label: String(p.label || p.key),
        color: col,
        rgb: parseHex(col, parseHex(FALLBACK_COLORS[idx % FALLBACK_COLORS.length])),
        is_fake: Boolean(p.is_fake)
      };
    });
  }

  function normalizePayload(raw, opts) {
    var payload = raw && typeof raw === "object" ? raw : {};
    var o = opts && typeof opts === "object" ? opts : {};

    var processes = normalizeComponentList(payload.processes);
    var fakes = normalizeComponentList(payload.fakes);
    var binsRaw = Array.isArray(payload.bins) ? payload.bins : [];

    /* Auto-discover processes if omitted */
    if (processes.length === 0 && binsRaw.length > 0) {
      var seenProc = {};
      for (var bi = 0; bi < binsRaw.length; bi++) {
        var bk = binsRaw[bi].bkg;
        if (bk && typeof bk === "object") {
          for (var pk in bk) {
            if (Object.prototype.hasOwnProperty.call(bk, pk) && !seenProc[pk]) {
              seenProc[pk] = true;
              var col2 = FALLBACK_COLORS[processes.length % FALLBACK_COLORS.length];
              processes.push({
                key: pk,
                label: pk.replace(/_/g, " "),
                color: col2,
                rgb: parseHex(col2),
                is_fake: /fake|lf_|hf_|nonprompt/i.test(pk)
              });
            }
          }
        }
      }
    }

    /* Auto-discover fake partition from bkg_by_fake if fakes metadata omitted */
    if (fakes.length === 0 && binsRaw.length > 0) {
      var seenFake = {};
      for (var bf = 0; bf < binsRaw.length; bf++) {
        var bkf = binsRaw[bf].bkg_by_fake;
        if (bkf && typeof bkf === "object") {
          for (var fk in bkf) {
            if (Object.prototype.hasOwnProperty.call(bkf, fk) && !seenFake[fk]) {
              seenFake[fk] = true;
              var colF = FALLBACK_COLORS[fakes.length % FALLBACK_COLORS.length];
              fakes.push({
                key: fk,
                label: fk.replace(/_/g, " "),
                color: colF,
                rgb: parseHex(colF),
                is_fake: /fake|lf_|hf_|nonprompt/i.test(fk)
              });
            }
          }
        }
      }
    }

    var procFakeKeys = {};
    for (var pi = 0; pi < processes.length; pi++) {
      if (processes[pi].is_fake) procFakeKeys[processes[pi].key] = true;
    }
    var fakePartKeys = {};
    for (var fi = 0; fi < fakes.length; fi++) {
      if (fakes[fi].is_fake) fakePartKeys[fakes[fi].key] = true;
    }

    var bins = binsRaw.map(function (b, idx) {
      var bkgMap = {};
      var sumBkg = 0;
      var sumProcFakes = 0;
      var rawBkg = b.bkg && typeof b.bkg === "object" ? b.bkg : {};
      for (var i = 0; i < processes.length; i++) {
        var k = processes[i].key;
        var val = typeof rawBkg[k] === "number" && isFinite(rawBkg[k]) ? Math.max(0, rawBkg[k]) : 0;
        bkgMap[k] = val;
        sumBkg += val;
        if (procFakeKeys[k]) sumProcFakes += val;
      }

      var fakeMap = {};
      var sumFakePartBkg = 0;
      var sumFakePartFakes = 0;
      var rawByFake = b.bkg_by_fake && typeof b.bkg_by_fake === "object" ? b.bkg_by_fake : {};
      for (var j = 0; j < fakes.length; j++) {
        var k2 = fakes[j].key;
        var v2 = typeof rawByFake[k2] === "number" && isFinite(rawByFake[k2]) ? Math.max(0, rawByFake[k2]) : 0;
        fakeMap[k2] = v2;
        sumFakePartBkg += v2;
        if (fakePartKeys[k2]) sumFakePartFakes += v2;
      }

      var totB = typeof b.total_bkg === "number" && isFinite(b.total_bkg)
        ? Math.max(0, b.total_bkg)
        : (sumBkg > 0 ? sumBkg : sumFakePartBkg);
      var totF = typeof b.total_fakes === "number" && isFinite(b.total_fakes)
        ? Math.max(0, b.total_fakes)
        : (fakes.length > 0 ? sumFakePartFakes : sumProcFakes);
      var errB = typeof b.bkg_err === "number" && isFinite(b.bkg_err) ? Math.max(0, b.bkg_err) : 0;
      var rawB = typeof b.total_raw === "number" && isFinite(b.total_raw) ? Math.max(0, Math.round(b.total_raw)) : 0;
      var effB = (totB > 0 && errB > 0) ? (totB * totB) / (errB * errB) : 0;
      var regStr = String(b.region || "All");
      var isSb = Boolean(b.is_sideband) || /(?:_sideband|_sb)$/i.test(regStr);
      var rawAttrs = (b.attrs && typeof b.attrs === "object" && !Array.isArray(b.attrs)) ? b.attrs : {};
      var cleanAttrs = {};
      for (var ak in rawAttrs) {
        if (Object.prototype.hasOwnProperty.call(rawAttrs, ak) && rawAttrs[ak] !== null && rawAttrs[ak] !== undefined) {
          cleanAttrs[ak] = String(rawAttrs[ak]);
        }
      }
      return {
        idx: idx,
        bin: String(b.bin || ("bin_" + idx)),
        region: regStr,
        base_region: baseRegionOf(regStr),
        is_sideband: isSb,
        tier: String(b.tier || "All"),
        category: String(b.category || "All"),
        PTISR: String(b.PTISR || "all"),
        RISR: String(b.RISR || "all"),
        Mperp: String(b.Mperp || "all"),
        lephad: String(b.lephad || "all"),
        attrs: cleanAttrs,
        bkg: bkgMap,
        bkg_raw: {},
        bkg_err_map: {},
        bkg_eff: {},
        bkg_by_fake: fakeMap,
        bkg_by_fake_raw: {},
        bkg_by_fake_err: {},
        bkg_by_fake_eff: {},
        bkg_err: errB,
        total_bkg: totB,
        total_raw: rawB,
        total_eff: effB,
        total_fakes: totF,
        total_fakes_raw: 0,
        legacy_bkg: bkgMap,
        legacy_fake: fakeMap,
        legacy_total_bkg: totB,
        legacy_bkg_err: errB,
        legacy_total_raw: rawB,
        legacy_total_fakes: totF,
        signals: b.signals && typeof b.signals === "object" ? b.signals : {}
      };
    });

    /* Normalize optional 95% CL exclusion contour limits payload */
    function normalizeLimits(rawLimits) {
      if (!rawLimits || typeof rawLimits !== "object" || !Array.isArray(rawLimits.curves) || rawLimits.curves.length === 0) {
        return null;
      }
      var curvesOut = [];
      var seenModels = {};
      var modelOrder = [];
      var curveIdSet = {};
      for (var ci = 0; ci < rawLimits.curves.length; ci++) {
        var cRaw = rawLimits.curves[ci];
        if (!cRaw || typeof cRaw !== "object") continue;
        var cid = String(cRaw.id || ("curve_" + ci));
        var clbl = cleanLatexText(String(cRaw.label || cid));
        var ccol = String(cRaw.color || FALLBACK_COLORS[ci % FALLBACK_COLORS.length]);
        var modelsOut = {};
        var rawModels = cRaw.models && typeof cRaw.models === "object" ? cRaw.models : {};
        for (var mk in rawModels) {
          if (!Object.prototype.hasOwnProperty.call(rawModels, mk)) continue;
          var mRaw = rawModels[mk];
          if (!mRaw || typeof mRaw !== "object") continue;
          var ptsRaw = Array.isArray(mRaw.points) ? mRaw.points : [];
          var pts = [];
          var byKey = {};
          var byCoord = {};
          var minM = Infinity, maxM = -Infinity, minDm = Infinity, maxDm = -Infinity;
          var calcExcl = 0;
          for (var pi = 0; pi < ptsRaw.length; pi++) {
            var pr = ptsRaw[pi];
            if (!pr || typeof pr !== "object") continue;
            var pm = Number(pr.m);
            var pdm = Number(pr.dm);
            var prVal = Number(pr.r);
            if (!isFinite(pm) || !isFinite(pdm) || !isFinite(prVal) || prVal <= 0) continue;
            var pk = pr.k ? String(pr.k) : "";
            var ptObj = { m: pm, dm: pdm, r: prVal, k: pk };
            pts.push(ptObj);
            if (pk) byKey[pk] = ptObj;
            byCoord[Math.round(pm * 10) + "|" + Math.round(pdm * 10)] = ptObj;
            if (pm < minM) minM = pm;
            if (pm > maxM) maxM = pm;
            if (pdm < minDm) minDm = pdm;
            if (pdm > maxDm) maxDm = pdm;
            if (prVal < 1.0) calcExcl++;
          }
          var contRaw = Array.isArray(mRaw.contours) ? mRaw.contours : [];
          var conts = [];
          for (var cti = 0; cti < contRaw.length; cti++) {
            var poly = contRaw[cti];
            if (!Array.isArray(poly) || poly.length < 2) continue;
            var cleanPoly = [];
            for (var pti = 0; pti < poly.length; pti++) {
              var pair = poly[pti];
              if (Array.isArray(pair) && pair.length >= 2) {
                var cx = Number(pair[0]);
                var cy = Number(pair[1]);
                if (isFinite(cx) && isFinite(cy)) cleanPoly.push([cx, cy]);
              }
            }
            if (cleanPoly.length >= 2) conts.push(cleanPoly);
          }
          if (pts.length === 0 && conts.length === 0) continue;
          var xr = (Array.isArray(mRaw.x_range) && mRaw.x_range.length >= 2 &&
            isFinite(Number(mRaw.x_range[0])) && isFinite(Number(mRaw.x_range[1])) &&
            Number(mRaw.x_range[1]) > Number(mRaw.x_range[0]))
            ? [Number(mRaw.x_range[0]), Number(mRaw.x_range[1])]
            : (isFinite(minM) ? [minM - Math.max(10, (maxM - minM) * 0.06), maxM + Math.max(10, (maxM - minM) * 0.06)] : [100, 350]);
          var yr = (Array.isArray(mRaw.y_range) && mRaw.y_range.length >= 2 &&
            isFinite(Number(mRaw.y_range[0])) && isFinite(Number(mRaw.y_range[1])) &&
            Number(mRaw.y_range[1]) > Number(mRaw.y_range[0]))
            ? [Number(mRaw.y_range[0]), Number(mRaw.y_range[1])]
            : (isFinite(minDm) ? [Math.max(0, minDm - Math.max(2, (maxDm - minDm) * 0.08)), maxDm + Math.max(5, (maxDm - minDm) * 0.12)] : [0, 60]);
          var nExcl = (typeof mRaw.n_excluded === "number" && isFinite(mRaw.n_excluded))
            ? Math.max(0, Math.round(mRaw.n_excluded))
            : calcExcl;
          modelsOut[mk] = {
            x_label: cleanLatexText(String(mRaw.x_label || "m_parent [GeV]")),
            y_label: cleanLatexText(String(mRaw.y_label || "\u0394m [GeV]")),
            x_range: xr,
            y_range: yr,
            n_excluded: nExcl,
            points: pts,
            contours: conts,
            byKey: byKey,
            byCoord: byCoord
          };
          if (!seenModels[mk]) {
            seenModels[mk] = true;
            modelOrder.push(mk);
          }
        }
        curveIdSet[cid] = true;
        curvesOut.push({
          id: cid,
          label: clbl,
          color: ccol,
          models: modelsOut
        });
      }
      if (curvesOut.length === 0) return null;
      var activeId = (rawLimits.active_id && curveIdSet[String(rawLimits.active_id)])
        ? String(rawLimits.active_id)
        : curvesOut[0].id;
      return {
        active_id: activeId,
        curves: curvesOut,
        modelOrder: modelOrder
      };
    }

    var limits = normalizeLimits(payload.limits);

    /* Normalize optional Multi-ID Comparison variants (when present, top-level blobs may be null) */
    var rawVariants = Array.isArray(payload.variants) && payload.variants.length > 0 ? payload.variants : null;
    var variants = [];
    var defaultVariantId = "";
    var activeVariantInit = null;
    var anyVariantHasBkgEras = false;
    var anyBinHistsGz = null;
    var topBinHistsGz = (payload.bin_hists_gz && typeof payload.bin_hists_gz === "object" &&
      Array.isArray(payload.bin_hists_gz.variables) && payload.bin_hists_gz.variables.length > 0)
      ? payload.bin_hists_gz
      : null;

    if (rawVariants) {
      var seenVarId = {};
      for (var vi0 = 0; vi0 < rawVariants.length; vi0++) {
        var vr = rawVariants[vi0];
        if (!vr || typeof vr !== "object") continue;
        var vid = String(vr.id || ("variant_" + vi0));
        if (seenVarId[vid]) vid = vid + "_" + vi0;
        seenVarId[vid] = true;
        var vBkgEras = Array.isArray(vr.bkg_eras) && vr.bkg_eras.length > 0 ? vr.bkg_eras : null;
        if (vBkgEras) anyVariantHasBkgEras = true;
        var vSigBlob = (vr.signal_blob_gz && typeof vr.signal_blob_gz === "object" && vr.signal_blob_gz.data_b64)
          ? vr.signal_blob_gz
          : null;
        var vSigSparse = Array.isArray(vr.signal_sparse) ? vr.signal_sparse : null;
        var vBinHists = (vr.bin_hists_gz && typeof vr.bin_hists_gz === "object" &&
          Array.isArray(vr.bin_hists_gz.variables) && vr.bin_hists_gz.variables.length > 0)
          ? vr.bin_hists_gz
          : null;
        if (vBinHists && !anyBinHistsGz) anyBinHistsGz = vBinHists;
        variants.push({
          idx: variants.length,
          id: vid,
          label: cleanLatexText(String(vr.label || vid)),
          title: cleanLatexText(String(vr.title || vr.label || vid)),
          color: String(vr.color || FALLBACK_COLORS[variants.length % FALLBACK_COLORS.length]),
          bkgEras: vBkgEras,
          signalBlobGz: vSigBlob,
          signalSparse: vSigSparse,
          binHistsGz: vBinHists
        });
      }
      if (variants.length > 0) {
        var reqVarId = payload.default_variant ? String(payload.default_variant) : "";
        for (var vi1 = 0; vi1 < variants.length; vi1++) {
          if (variants[vi1].id === reqVarId) { activeVariantInit = variants[vi1]; break; }
        }
        if (!activeVariantInit) activeVariantInit = variants[0];
        defaultVariantId = activeVariantInit.id;
      }
    }
    if (!anyBinHistsGz) anyBinHistsGz = topBinHistsGz;

    /* Normalize eras list ([{ key, lumi }] or plain strings) */
    var rawEras = Array.isArray(payload.eras) ? payload.eras : [];
    var eras = rawEras.map(function (e, idx) {
      var isObj = e && typeof e === "object";
      var key = String(isObj ? (e.key || e.era || e.name || e.id || ("Era" + idx)) : e);
      var lbl = String(isObj ? (e.label || e.key || e.era || e.name || key) : e);
      var lumiVal = isObj && typeof e.lumi === "number" && isFinite(e.lumi)
        ? e.lumi
        : (isObj && typeof e.lumi_fb === "number" && isFinite(e.lumi_fb) ? e.lumi_fb : null);
      if (lumiVal === null && DEFAULT_ERA_LUMI_FB.hasOwnProperty(key)) {
        lumiVal = DEFAULT_ERA_LUMI_FB[key];
      }
      return { idx: idx, key: key, label: lbl, lumi: lumiVal };
    });

    var topBkgEras = Array.isArray(payload.bkg_eras) && payload.bkg_eras.length > 0 ? payload.bkg_eras : null;
    var bkgEras = activeVariantInit ? (activeVariantInit.bkgEras || topBkgEras) : topBkgEras;
    if (eras.length === 0 && bkgEras && bkgEras.length > 0) {
      eras = bkgEras.map(function (eb, idx) {
        var k = String((eb && eb.era) || ("Era" + idx));
        return { idx: idx, key: k, label: k, lumi: DEFAULT_ERA_LUMI_FB.hasOwnProperty(k) ? DEFAULT_ERA_LUMI_FB[k] : null };
      });
    }
    if (eras.length === 0) {
      eras = [{ idx: 0, key: "all", label: "All", lumi: null }];
    }

    var signals = Array.isArray(payload.signals)
      ? payload.signals.map(function (s, idx) {
          var model = String(s.model || "Signal");
          var mp = typeof s.m_parent === "number" && isFinite(s.m_parent) ? s.m_parent : null;
          var dm = typeof s.delta_m === "number" && isFinite(s.delta_m) ? s.delta_m : null;
          var label = s.label ? cleanLatexText(s.label) : (
            model + (mp !== null ? " (" + mp + ", \u0394m=" + dm + ")" : "")
          );
          return {
            sigIdx: idx,
            key: String(s.key),
            model: model,
            point: String(s.point || s.key),
            m_parent: mp,
            delta_m: dm,
            label: label,
            color: s.color || "#D94E28"
          };
        })
      : [];

    var topSignalSparse = Array.isArray(payload.signal_sparse) ? payload.signal_sparse : null;
    var topSignalBlobGz = (payload.signal_blob_gz && typeof payload.signal_blob_gz === "object" && payload.signal_blob_gz.data_b64)
      ? payload.signal_blob_gz
      : null;
    var signalSparse = activeVariantInit ? (activeVariantInit.signalSparse || topSignalSparse) : topSignalSparse;
    var signalBlobGz = activeVariantInit ? (activeVariantInit.signalBlobGz || topSignalBlobGz) : topSignalBlobGz;
    var binHistsGz = activeVariantInit ? (activeVariantInit.binHistsGz || topBinHistsGz) : topBinHistsGz;

    var title = (o.title && o.title !== "hep-fig yields3d")
      ? o.title
      : (payload.title || o.title || "hep-fig yields3d");
    var subtitle = o.subtitle ? o.subtitle : (payload.subtitle || "");
    var rawTheme = (o.theme && o.theme !== "cms_light")
      ? o.theme
      : (payload.default_theme || o.theme || "cms_light");
    var theme = THEMES[rawTheme] ? rawTheme : "cms_light";
    var rawView = String(payload.default_view || "").trim().toLowerCase();
    var defaultView = (rawView === "3d" || rawView === "2d") ? rawView : "table";
    var rawBkgMode = String(payload.default_bkg_mode || "").trim().toLowerCase();
    var defaultBkgMode = (rawBkgMode === "fake" && fakes.length > 0) ? "fake" : (processes.length > 0 ? "process" : "fake");

    /* Resolve capabilities cleanly (payload.capabilities + safe auto-detected fallbacks) */
    var rawCap = payload.capabilities && typeof payload.capabilities === "object" ? payload.capabilities : null;
    var capHasSignals = rawCap && typeof rawCap.has_signals === "boolean" ? rawCap.has_signals : (signals.length > 0);
    var capHasFakes = rawCap && typeof rawCap.has_fakes === "boolean" ? rawCap.has_fakes : (fakes.length > 0);
    var capHasMultiEras = rawCap && typeof rawCap.has_multi_eras === "boolean" ? rawCap.has_multi_eras : (eras.length >= 2);
    var capHasSidebands = rawCap && typeof rawCap.has_sidebands === "boolean"
      ? rawCap.has_sidebands
      : bins.some(function (b) { return b.is_sideband; });
    var capHasRaw = rawCap && typeof rawCap.has_raw === "boolean"
      ? rawCap.has_raw
      : (Boolean(bkgEras) || anyVariantHasBkgEras || bins.some(function (b) { return b.legacy_total_raw > 0; }));
    var capHasErr = rawCap && typeof rawCap.has_err === "boolean"
      ? rawCap.has_err
      : (Boolean(bkgEras) || anyVariantHasBkgEras || bins.some(function (b) { return b.legacy_bkg_err > 0; }));
    var capHasEffective = rawCap && typeof rawCap.has_effective === "boolean"
      ? rawCap.has_effective
      : capHasErr;
    var hasKuRegions = bins.some(function (b) { return /^\d+L\d+SJ/i.test(b.base_region); });
    var sidebandLabel = (rawCap && typeof rawCap.sideband_label === "string" && rawCap.sideband_label.trim())
      ? rawCap.sideband_label.trim()
      : (hasKuRegions ? "b-tagged sidebands" : "sidebands");
    var sidebandShort = /b-?tag/i.test(sidebandLabel) ? "b-tag SB" : "Sideband";

    var capabilities = {
      has_raw: capHasRaw,
      has_err: capHasErr,
      has_effective: capHasEffective,
      has_signals: capHasSignals && signals.length > 0,
      has_fakes: capHasFakes && fakes.length > 0,
      has_sidebands: capHasSidebands,
      has_multi_eras: capHasMultiEras && eras.length >= 2,
      has_limits: Boolean(limits),
      has_variants: variants.length > 1,
      sideband_label: sidebandLabel,
      sideband_short: sidebandShort
    };

    /* Resolve available bin-organization dimensions (payload.dimensions or auto-detected varying dims) */
    var dimensions = [];
    var dimLabelMap = {};
    var compactLabel = "Compact Grid";
    var hasExplicitDims = Array.isArray(payload.dimensions) && payload.dimensions.length > 0;
    if (hasExplicitDims) {
      var seenDim = {};
      for (var di = 0; di < payload.dimensions.length; di++) {
        var dObj = payload.dimensions[di];
        if (!dObj || !dObj.key) continue;
        var dKey = String(dObj.key);
        var dLbl = cleanLatexText(String(dObj.label || dimLabel(dKey)));
        if (dKey === "compact") {
          compactLabel = dLbl || "Compact Grid";
          continue;
        }
        if (seenDim[dKey]) continue;
        seenDim[dKey] = true;
        dimensions.push({ key: dKey, label: dLbl });
        dimLabelMap[dKey] = dLbl;
      }
      if (dimensions.length === 0) {
        dimensions.push({ key: "bin", label: "Bin" });
        dimLabelMap["bin"] = "Bin";
      }
    }
    if (!hasExplicitDims) {
      var builtInOrder = [
        ["category", "Charge / Flavor"],
        ["RISR", "R(ISR)"],
        ["PTISR", "pT(ISR)"],
        ["Mperp", "M\u22a5"],
        ["region", "Region"],
        ["tier", "Tier"],
        ["region_tier", "Region \u00b7 Tier"],
        ["lephad", "lep/had E"]
      ];
      for (var biD = 0; biD < builtInOrder.length; biD++) {
        var bkKey = builtInOrder[biD][0];
        var bkLbl = builtInOrder[biD][1];
        var valSet = {};
        var nonTriv = 0;
        for (var bIdxD = 0; bIdxD < bins.length; bIdxD++) {
          var dv0 = dimValue(bins[bIdxD], bkKey);
          if (dv0 && dv0 !== "all" && dv0 !== "All") {
            if (!valSet[dv0]) { valSet[dv0] = true; nonTriv++; }
          }
        }
        if (nonTriv >= 2 || (bkKey === "category" && nonTriv >= 1)) {
          dimensions.push({ key: bkKey, label: bkLbl });
          dimLabelMap[bkKey] = bkLbl;
        }
      }
      /* Auto-discover any custom per-bin attrs keys */
      var attrKeySet = {};
      for (var ba = 0; ba < bins.length; ba++) {
        for (var ak2 in bins[ba].attrs) {
          if (Object.prototype.hasOwnProperty.call(bins[ba].attrs, ak2) && !dimLabelMap[ak2]) {
            attrKeySet[ak2] = true;
          }
        }
      }
      var customKeys = Object.keys(attrKeySet).sort();
      for (var ck = 0; ck < customKeys.length; ck++) {
        var cKey = customKeys[ck];
        var cLbl = cKey.replace(/_/g, " ");
        dimensions.push({ key: cKey, label: cLbl });
        dimLabelMap[cKey] = cLbl;
      }
      if (dimensions.length === 0) {
        dimensions.push({ key: "bin", label: "Bin" });
        dimLabelMap["bin"] = "Bin";
      }
    }
    dimLabelMap["compact"] = compactLabel;

    var validDimKeys = {};
    for (var vk = 0; vk < dimensions.length; vk++) validDimKeys[dimensions[vk].key] = true;
    var defaultRowDim = (payload.default_row_dim && validDimKeys[payload.default_row_dim])
      ? String(payload.default_row_dim)
      : dimensions[0].key;
    var defaultColDim = (payload.default_col_dim && (validDimKeys[payload.default_col_dim] || payload.default_col_dim === "compact"))
      ? String(payload.default_col_dim)
      : (dimensions.length >= 2 ? (dimensions[0].key === defaultRowDim ? dimensions[1].key : dimensions[0].key) : "compact");
    if (defaultColDim === defaultRowDim) {
      defaultColDim = "compact";
      for (var dc = 0; dc < dimensions.length; dc++) {
        if (dimensions[dc].key !== defaultRowDim) { defaultColDim = dimensions[dc].key; break; }
      }
    }

    return {
      title: cleanLatexText(title),
      subtitle: cleanLatexText(subtitle),
      cms_label: cleanLatexText(payload.cms_label || ""),
      lumi_label: cleanLatexText(payload.lumi_label || ""),
      energy_label: cleanLatexText(payload.energy_label || ""),
      eras: eras,
      bkgEras: bkgEras,
      hasBkgEras: Boolean(bkgEras),
      capabilities: capabilities,
      dimensions: dimensions,
      dimLabelMap: dimLabelMap,
      default_row_dim: defaultRowDim,
      default_col_dim: defaultColDim,
      default_region: payload.default_region || "",
      default_tier: payload.default_tier || "",
      default_signal: payload.default_signal || "",
      default_bkg_mode: defaultBkgMode,
      default_view: defaultView,
      default_theme: theme,
      default_log_z: Boolean(o.log_z || payload.default_log_z),
      default_match_z: Boolean(o.match_z || payload.default_match_z),
      processes: processes,
      fakes: fakes,
      hasFakesPartition: capabilities.has_fakes,
      signals: signals,
      signalSparse: signalSparse,
      signalBlobGz: signalBlobGz,
      binHistsGz: binHistsGz,
      anyBinHistsGz: anyBinHistsGz,
      limits: limits,
      variants: variants,
      default_variant: defaultVariantId,
      hasVariants: variants.length > 1,
      bins: bins
    };
  }

  /* Fast <0.5ms per-era background aggregation (linear yield & raw, quadrature err, exact N_eff) */
  function reaggregateBkgForEras(data, enabledEras) {
    var bins = data.bins;
    var nBins = bins.length;
    var procs = data.processes;
    var fakes = data.fakes;
    var nP = procs.length;
    var nF = fakes.length;

    if (!data.hasBkgEras) {
      var anyOn = false;
      for (var eo = 0; eo < enabledEras.length; eo++) { if (enabledEras[eo]) { anyOn = true; break; } }
      for (var bi0 = 0; bi0 < nBins; bi0++) {
        var b0 = bins[bi0];
        var m = anyOn ? 1 : 0;
        b0.total_bkg = b0.legacy_total_bkg * m;
        b0.bkg_err = b0.legacy_bkg_err * m;
        b0.total_raw = b0.legacy_total_raw * m;
        b0.total_fakes = b0.legacy_total_fakes * m;
        b0.total_eff = (b0.total_bkg > 0 && b0.bkg_err > 0) ? (b0.total_bkg * b0.total_bkg) / (b0.bkg_err * b0.bkg_err) : 0;
        b0.bkg = anyOn ? b0.legacy_bkg : {};
        b0.bkg_by_fake = anyOn ? b0.legacy_fake : {};
      }
      return;
    }

    var totY = new Float64Array(nBins);
    var totR = new Float64Array(nBins);
    var totE2 = new Float64Array(nBins);
    var totFY = new Float64Array(nBins);
    var totFR = new Float64Array(nBins);

    var pY = new Array(nP);
    var pR = new Array(nP);
    var pE2 = new Array(nP);
    for (var p = 0; p < nP; p++) {
      pY[p] = new Float64Array(nBins);
      pR[p] = new Float64Array(nBins);
      pE2[p] = new Float64Array(nBins);
    }

    var fY = new Array(nF);
    var fR = new Array(nF);
    var fE2 = new Array(nF);
    for (var f = 0; f < nF; f++) {
      fY[f] = new Float64Array(nBins);
      fR[f] = new Float64Array(nBins);
      fE2[f] = new Float64Array(nBins);
    }

    var useProcForTotal = nP > 0;
    var bkgEras = data.bkgEras;
    for (var ei = 0; ei < bkgEras.length; ei++) {
      if (!enabledEras[ei]) continue;
      var eb = bkgEras[ei];
      if (!eb) continue;

      var procSlices = Array.isArray(eb.proc) ? eb.proc : [];
      for (var pi = 0; pi < nP && pi < procSlices.length; pi++) {
        var arrP = procSlices[pi];
        if (!Array.isArray(arrP)) continue;
        var pyArr = pY[pi], prArr = pR[pi], peArr = pE2[pi];
        var isPFake = procs[pi].is_fake;
        for (var k = 0; k + 3 < arrP.length; k += 4) {
          var bi = arrP[k];
          if (bi < 0 || bi >= nBins) continue;
          var vy = arrP[k + 1] > 0 ? arrP[k + 1] : 0;
          var vr = arrP[k + 2] > 0 ? arrP[k + 2] : 0;
          var ve = arrP[k + 3] || 0;
          var ve2 = ve * ve;
          pyArr[bi] += vy;
          prArr[bi] += vr;
          peArr[bi] += ve2;
          if (useProcForTotal) {
            totY[bi] += vy;
            totR[bi] += vr;
            totE2[bi] += ve2;
          }
          if (nF === 0 && isPFake) {
            totFY[bi] += vy;
            totFR[bi] += vr;
          }
        }
      }

      var fakeSlices = Array.isArray(eb.fake) ? eb.fake : [];
      for (var fi = 0; fi < nF && fi < fakeSlices.length; fi++) {
        var arrF = fakeSlices[fi];
        if (!Array.isArray(arrF)) continue;
        var fyArr = fY[fi], frArr = fR[fi], feArr = fE2[fi];
        var isFFake = fakes[fi].is_fake;
        for (var kf = 0; kf + 3 < arrF.length; kf += 4) {
          var bif = arrF[kf];
          if (bif < 0 || bif >= nBins) continue;
          var vyf = arrF[kf + 1] > 0 ? arrF[kf + 1] : 0;
          var vrf = arrF[kf + 2] > 0 ? arrF[kf + 2] : 0;
          var vef = arrF[kf + 3] || 0;
          var vef2 = vef * vef;
          fyArr[bif] += vyf;
          frArr[bif] += vrf;
          feArr[bif] += vef2;
          if (!useProcForTotal) {
            totY[bif] += vyf;
            totR[bif] += vrf;
            totE2[bif] += vef2;
          }
          if (isFFake) {
            totFY[bif] += vyf;
            totFR[bif] += vrf;
          }
        }
      }
    }

    for (var b = 0; b < nBins; b++) {
      var bn = bins[b];
      var yT = totY[b];
      var rT = Math.round(totR[b]);
      var e2T = totE2[b];
      bn.total_bkg = yT;
      bn.total_raw = rT;
      bn.bkg_err = Math.sqrt(e2T);
      bn.total_eff = (yT > 0 && e2T > 0) ? (yT * yT) / e2T : 0;
      bn.total_fakes = totFY[b];
      bn.total_fakes_raw = Math.round(totFR[b]);

      var bm = {};
      var bmr = {};
      var bme = {};
      var bmeff = {};
      for (var p2 = 0; p2 < nP; p2++) {
        var pk = procs[p2].key;
        var yv = pY[p2][b];
        var rv = Math.round(pR[p2][b]);
        var ev2 = pE2[p2][b];
        bm[pk] = yv;
        bmr[pk] = rv;
        bme[pk] = Math.sqrt(ev2);
        bmeff[pk] = (yv > 0 && ev2 > 0) ? (yv * yv) / ev2 : 0;
      }
      bn.bkg = bm;
      bn.bkg_raw = bmr;
      bn.bkg_err_map = bme;
      bn.bkg_eff = bmeff;

      var fm = {};
      var fmr = {};
      var fme = {};
      var fmeff = {};
      for (var f2 = 0; f2 < nF; f2++) {
        var fk = fakes[f2].key;
        var yvf = fY[f2][b];
        var rvf = Math.round(fR[f2][b]);
        var ev2f = fE2[f2][b];
        fm[fk] = yvf;
        fmr[fk] = rvf;
        fme[fk] = Math.sqrt(ev2f);
        fmeff[fk] = (yvf > 0 && ev2f > 0) ? (yvf * yvf) / ev2f : 0;
      }
      bn.bkg_by_fake = fm;
      bn.bkg_by_fake_raw = fmr;
      bn.bkg_by_fake_err = fme;
      bn.bkg_by_fake_eff = fmeff;
    }
  }

  /* ── Complete Region × Tier Slice Catalog (grouped for stepper chip + dropdown) */
  function buildQuickSlices(bins, defaultRegion, defaultTier) {
    var mainBins = bins.filter(function (b) { return !b.is_sideband; });
    var source = mainBins.length > 0 ? mainBins : bins;

    var regSet = {};
    var tierSet = {};
    var pairCounts = {};
    for (var i = 0; i < source.length; i++) {
      var b = source[i];
      regSet[b.region] = true;
      tierSet[b.tier] = true;
      var pk = b.region + "\x00" + b.tier;
      pairCounts[pk] = (pairCounts[pk] || 0) + 1;
    }

    var regions = Object.keys(regSet).sort(cmpRegion);
    var tiers = Object.keys(tierSet).sort(cmpTier);

    if (regions.length <= 1 && tiers.length <= 1) {
      return {
        slices: [{ id: "all", label: "All Bins", region: "ALL", tier: "ALL", group: "All", sepBefore: false }],
        defaultId: "all",
        hidePills: true
      };
    }

    var slices = [];
    var added = {};
    function pushSlice(id, label, region, tier, group, sepBefore) {
      if (added[id]) return;
      added[id] = true;
      slices.push({
        id: id,
        label: label,
        region: region,
        tier: tier,
        group: group || "Slices",
        sepBefore: Boolean(sepBefore)
      });
    }

    /* 1. Every present (Region × Tier) combination, ordered by Region then Tier (Gold, Silver, Bronze...) */
    var hasMultiTiers = tiers.length > 1 || (tiers.length === 1 && tiers[0] !== "All");
    if (regions.length > 1 && hasMultiTiers) {
      for (var r = 0; r < regions.length; r++) {
        for (var t = 0; t < tiers.length; t++) {
          if (pairCounts[regions[r] + "\x00" + tiers[t]]) {
            pushSlice(
              regions[r] + "|" + tiers[t],
              regions[r] + " " + tiers[t],
              regions[r],
              tiers[t],
              regions[r],
              false
            );
          }
        }
      }
    } else if (regions.length > 1) {
      for (var r2 = 0; r2 < regions.length; r2++) {
        pushSlice(regions[r2] + "|ALL", regions[r2], regions[r2], "ALL", "Regions", false);
      }
    } else {
      for (var t0 = 0; t0 < tiers.length; t0++) {
        pushSlice("ALL|" + tiers[t0], tiers[t0], "ALL", tiers[t0], "Tiers", false);
      }
    }

    /* 2. Combined aggregate slices (All Gold, All Silver, All Bronze, All Main / All Bins) */
    var addedAllGroup = false;
    if (regions.length > 1 && hasMultiTiers) {
      for (var t2 = 0; t2 < tiers.length; t2++) {
        pushSlice("ALL|" + tiers[t2], "All " + tiers[t2], "ALL", tiers[t2], "Combined", !addedAllGroup);
        addedAllGroup = true;
      }
    }
    pushSlice("ALL|ALL", mainBins.length < bins.length ? "All Main" : "All Bins", "ALL", "ALL", "Combined", !addedAllGroup);

    /* Choose default slice cleanly */
    var defaultId = slices[0].id;
    var reqId = defaultRegion && defaultTier ? (defaultRegion + "|" + defaultTier) : "";
    if (reqId && added[reqId]) {
      defaultId = reqId;
    } else if (added["2L0SJ|Gold"]) {
      defaultId = "2L0SJ|Gold";
    } else if (defaultRegion && added[defaultRegion + "|Gold"]) {
      defaultId = defaultRegion + "|Gold";
    } else if (defaultRegion && added[defaultRegion + "|ALL"]) {
      defaultId = defaultRegion + "|ALL";
    }

    return { slices: slices, defaultId: defaultId, hidePills: false };
  }

  /* ── Grid Layout Builder ────────────────────────────────────────────────── */
  function dimValue(b, dim) {
    switch (dim) {
      case "category": return b.category;
      case "region": return b.region;
      case "tier": return b.tier;
      case "region_tier": return b.region + " \u00b7 " + b.tier;
      case "PTISR": return b.PTISR;
      case "RISR": return b.RISR;
      case "Mperp": return b.Mperp;
      case "lephad": return b.lephad;
      case "kin": {
        var parts = [];
        if (b.RISR && b.RISR !== "all") parts.push("R" + b.RISR);
        if (b.PTISR && b.PTISR !== "all") parts.push("P" + b.PTISR);
        if (b.Mperp && b.Mperp !== "all") parts.push("M" + b.Mperp);
        if (b.lephad && b.lephad !== "all") parts.push("LH" + b.lephad);
        return parts.length > 0 ? parts.join(" \u00b7 ") : b.bin;
      }
      case "bin": return b.bin;
      default: {
        if (b.attrs && Object.prototype.hasOwnProperty.call(b.attrs, dim)) {
          return b.attrs[dim];
        }
        return b.bin;
      }
    }
  }

  function dimLabel(dim, data) {
    if (data && data.dimLabelMap && data.dimLabelMap[dim]) return data.dimLabelMap[dim];
    switch (dim) {
      case "category": return "Charge / Flavor";
      case "region": return "Region";
      case "tier": return "Tier";
      case "region_tier": return "Region \u00b7 Tier";
      case "PTISR": return "pT(ISR)";
      case "RISR": return "R(ISR)";
      case "Mperp": return "M\u22a5";
      case "lephad": return "lep/had E";
      case "compact": return "Compact Square";
      case "kin": return "Kinematics";
      default: return dim ? String(dim).replace(/_/g, " ") : "Bin";
    }
  }

  function formatDimVal(dim, val, data) {
    var sbShort = (data && data.capabilities) ? data.capabilities.sideband_short : "Sideband";
    if (dim === "category") return prettyCategory(val, sbShort);
    if (/^sideband$/i.test(String(val || ""))) return sbShort;
    return String(val || "");
  }

  function formatMilestone(dim, val, data) {
    var s = String(val || "");
    if (!s || s === "all") return "";
    var sbShort = (data && data.capabilities) ? data.capabilities.sideband_short : "Sideband";
    if (dim === "RISR") return "R " + s.split(/[\u2013\-]/)[0];
    if (dim === "PTISR") return "pT " + s;
    if (dim === "Mperp") return "M\u22a5 " + s;
    if (dim === "category") return prettyCategory(s, sbShort);
    return s;
  }

  function looksNumericRange(s) {
    return /^\s*-?\d+(?:\.\d+)?/.test(String(s || ""));
  }

  function cmpDim(dim, a, b) {
    if (dim === "category") return cmpCategory(a, b);
    if (dim === "region") return cmpRegion(a, b);
    if (dim === "tier") return cmpTier(a, b);
    if (dim === "region_tier") {
      var pa = String(a).split(" \u00b7 ");
      var pb = String(b).split(" \u00b7 ");
      var cr = cmpRegion(pa[0] || "", pb[0] || "");
      return cr !== 0 ? cr : cmpTier(pa[1] || "", pb[1] || "");
    }
    if (dim === "PTISR" || dim === "RISR" || dim === "Mperp" || dim === "lephad") return cmpRange(a, b);
    if (looksNumericRange(a) && looksNumericRange(b)) return cmpRange(a, b);
    return String(a).localeCompare(String(b));
  }

  function activePartitionList(data, partition) {
    if (partition === "fake" && data.hasFakesPartition) return data.fakes;
    return data.processes;
  }

  function buildSegmentsForCell(cell, data, partition, disabledKeys, hoverCompKey, qtyMode, minYield) {
    var comps = activePartitionList(data, partition);
    var useFake = partition === "fake" && data.hasFakesPartition;
    var map;
    var targetTotal = 0;

    if (qtyMode === "raw") {
      map = useFake ? cell.bkg_by_fake_raw : cell.bkg_raw;
      targetTotal = cell.total_raw;
    } else if (qtyMode === "effective") {
      /* Divide exact total_eff proportionally across enabled components by weighted share */
      map = useFake ? cell.bkg_by_fake : cell.bkg;
      targetTotal = cell.total_eff;
    } else if (qtyMode === "weighted") {
      map = useFake ? cell.bkg_by_fake : cell.bkg;
      targetTotal = cell.total_bkg >= minYield ? cell.total_bkg : 0;
    } else {
      /* S/B and S/sqrt(B): Background panel displays weighted B */
      map = useFake ? cell.bkg_by_fake : cell.bkg;
      targetTotal = cell.total_bkg;
    }

    var activeHover = (hoverCompKey && !(disabledKeys && disabledKeys[hoverCompKey])) ? hoverCompKey : null;
    var anyHi = Boolean(activeHover);

    var segs = [];
    var rawSum = 0;
    var selSum = 0;
    if (targetTotal > 1e-12) {
      for (var i = 0; i < comps.length; i++) {
        var c = comps[i];
        if (disabledKeys && disabledKeys[c.key]) continue;
        var v = map[c.key] || 0;
        if (v > 0) {
          var isHi = !anyHi || c.key === activeHover;
          segs.push({
            key: c.key,
            label: c.label,
            color: c.color,
            rgb: c.rgb,
            val: v,
            highlighted: isHi
          });
          rawSum += v;
          if (anyHi && c.key === activeHover) selSum += v;
        }
      }

      if (rawSum > 1e-12) {
        var scale = targetTotal / rawSum;
        for (var s = 0; s < segs.length; s++) {
          segs[s].val = segs[s].val * scale;
        }
        selSum = selSum * scale;
      } else if (!(disabledKeys && comps.length > 0)) {
        segs.push({
          key: "total_bkg",
          label: "Total Bkg",
          color: "#3E72A8",
          rgb: DEFAULT_TOTAL_BKG_RGB,
          val: targetTotal,
          highlighted: !anyHi
        });
      }
    }

    cell.segments = segs;
    cell.vis_bkg = targetTotal;
    cell.sel_bkg = anyHi ? selSum : targetTotal;
  }

  function buildGrid(filteredBins, data, state, sigBuffers) {
    var rowDim = state.rowDim || "category";
    var colDim = state.colDim || "RISR";
    var qtyMode = state.qtyMode || "weighted";
    var minYield = (qtyMode === "weighted" && isFinite(state.minYield) && state.minYield > 0) ? state.minYield : 0;
    var sigKey = state.signalKey;
    var nBins = filteredBins.length;

    if (nBins === 0) {
      return {
        nx: 0, ny: 0, xLabels: [], yLabels: [],
        xGroups: [], yGroups: [], xGroupLabels: [], yGroupLabels: [],
        xTitle: "", yTitle: "", cells: [],
        maxSig: 0, maxBkg: 0, maxSelBkg: 0,
        sumSig: 0, sumSigRaw: 0, sumBkg: 0, sumBkgRaw: 0, sumFakes: 0, sumFakesRaw: 0, sumVisBkg: 0, sumSelBkg: 0,
        zeroRawBkgCount: 0, firstZeroRawCellIdx: -1,
        hasHoverHighlight: false, anyDisabled: false, fakesExact: true,
        peakSigCellIdx: -1, peakBkgCellIdx: -1, peakSBCellIdx: -1, peakSSqrtBCellIdx: -1
      };
    }

    var nx = 1;
    var ny = 1;
    var xLabels = [];
    var yLabels = [];
    var xGroups = [];
    var yGroups = [];
    var xGroupLabels = [];
    var yGroupLabels = [];
    var xTitle = "";
    var yTitle = "";
    var buckets = []; /* array of length nx*ny, each holding individual bin(s) */

    function initBuckets(w, h) {
      nx = w;
      ny = h;
      buckets = new Array(nx * ny);
      for (var i = 0; i < buckets.length; i++) buckets[i] = [];
    }

    var sorted = filteredBins.slice().sort(cmpBinNatural);

    /* Check multiplicity of base regions & tiers in active slice (2L0SJ + 2L0SJ_sideband = 1 base region!) */
    var baseRegMap = {};
    var tierMap = {};
    for (var bi = 0; bi < sorted.length; bi++) {
      baseRegMap[sorted[bi].base_region] = true;
      tierMap[sorted[bi].tier] = true;
    }
    var nBaseRegs = Object.keys(baseRegMap).length;
    var nTiers = Object.keys(tierMap).length;

    if (colDim === "compact") {
      /* Compact Square grid ordered by Rows (Y) then natural physics order */
      var compSorted = sorted.slice().sort(function (a, b) {
        var c = cmpDim(rowDim, dimValue(a, rowDim), dimValue(b, rowDim));
        return c !== 0 ? c : cmpBinNatural(a, b);
      });
      var w = Math.max(1, Math.ceil(Math.sqrt(compSorted.length * 1.25)));
      var h = Math.ceil(compSorted.length / w);
      initBuckets(w, h);
      xTitle = "Column";
      yTitle = "Row";
      for (var cx = 0; cx < w; cx++) {
        xLabels.push(String(cx + 1));
        xGroups.push("c");
        xGroupLabels.push("");
      }
      for (var cy = 0; cy < h; cy++) {
        yLabels.push(String(cy + 1));
        yGroups.push("r");
        yGroupLabels.push("");
      }
      for (var idx = 0; idx < compSorted.length; idx++) {
        var rIdx = Math.floor(idx / w);
        var cIdx = idx % w;
        buckets[rIdx * w + cIdx].push(compSorted[idx]);
      }
    } else {
      /* Always show every individual analysis bin organized cleanly by Rows (Y) x Columns (X) */
      var axisUsesRegion = rowDim === "region" || colDim === "region" || rowDim === "region_tier" || colDim === "region_tier";
      var axisUsesTier = rowDim === "tier" || colDim === "tier" || rowDim === "region_tier" || colDim === "region_tier";
      var splitReg = nBaseRegs > 1 && !axisUsesRegion;
      var splitTier = nTiers > 1 && !axisUsesTier;

      function getRowKey(b) {
        var rv = dimValue(b, rowDim);
        var parts = [];
        if (splitReg) parts.push(b.base_region);
        if (splitTier) parts.push(b.tier);
        parts.push(rv);
        return parts.join("\x00");
      }

      function getRowDisplay(b) {
        var rv = formatDimVal(rowDim, dimValue(b, rowDim), data);
        var parts = [];
        if (splitReg) parts.push(b.base_region);
        if (splitTier) parts.push(b.tier);
        parts.push(rv);
        return parts.join(" ");
      }

      var rowMeta = {};
      var colSet = {};
      for (var i = 0; i < sorted.length; i++) {
        var b0 = sorted[i];
        var rk = getRowKey(b0);
        if (!rowMeta[rk]) {
          rowMeta[rk] = {
            key: rk,
            region: b0.base_region,
            tier: b0.tier,
            rowVal: dimValue(b0, rowDim),
            display: getRowDisplay(b0)
          };
        }
        colSet[dimValue(b0, colDim)] = true;
      }

      var rowOrder = Object.keys(rowMeta).sort(function (ka, kb) {
        var ma = rowMeta[ka];
        var mb = rowMeta[kb];
        var c = 0;
        if (splitReg) { c = cmpRegion(ma.region, mb.region); if (c !== 0) return c; }
        if (splitTier) { c = cmpTier(ma.tier, mb.tier); if (c !== 0) return c; }
        return cmpDim(rowDim, ma.rowVal, mb.rowVal);
      });
      var colBlocks = Object.keys(colSet).sort(function (a, b) { return cmpDim(colDim, a, b); });

      var rowIdxMap = {};
      for (var ry0 = 0; ry0 < rowOrder.length; ry0++) {
        rowIdxMap[rowOrder[ry0]] = ry0;
      }

      /* Remaining sub-dimensions for natural ordering & cross-row alignment within each column block */
      var subDimPool = ["RISR", "PTISR", "Mperp", "category", "lephad", "region", "tier"];
      if (data && Array.isArray(data.dimensions)) {
        for (var dd = 0; dd < data.dimensions.length; dd++) {
          var dk = data.dimensions[dd].key;
          if (dk && dk !== "region_tier" && dk !== "bin" && subDimPool.indexOf(dk) === -1) {
            subDimPool.push(dk);
          }
        }
      }
      var subDims = [];
      for (var sd = 0; sd < subDimPool.length; sd++) {
        var dName = subDimPool[sd];
        if (dName === rowDim || dName === colDim) continue;
        if ((rowDim === "region_tier" || colDim === "region_tier") && (dName === "region" || dName === "tier")) continue;
        if ((splitReg || nBaseRegs <= 1) && dName === "region") continue;
        if ((splitTier || nTiers <= 1) && dName === "tier") continue;
        subDims.push(dName);
      }

      function subTupleKey(b) {
        var out = [];
        for (var s = 0; s < subDims.length; s++) out.push(dimValue(b, subDims[s]));
        return out.join("|");
      }

      function subShortLabel(b) {
        var out = [];
        var sbShort = (data && data.capabilities) ? data.capabilities.sideband_short : "Sideband";
        for (var s = 0; s < subDims.length; s++) {
          var dn = subDims[s];
          var dv = dimValue(b, dn);
          if (!dv || dv === "all" || dv === "All") continue;
          if (dn === "RISR") out.push("R " + dv);
          else if (dn === "PTISR") out.push("pT " + dv);
          else if (dn === "Mperp") out.push("M\u22a5 " + dv);
          else if (dn === "category") out.push(prettyCategory(dv, sbShort));
          else out.push(dv);
        }
        if (out.length === 0 && b.is_sideband) out.push(sbShort);
        return out.join(" \u00b7 ");
      }

      function cmpSubBin(a, b) {
        for (var s = 0; s < subDims.length; s++) {
          var dn = subDims[s];
          var c = cmpDim(dn, dimValue(a, dn), dimValue(b, dn));
          if (c !== 0) return c;
        }
        return cmpBinNatural(a, b);
      }

      /* Partition bins into blockBuckets[cbIdx][rowIdx] */
      var blockBuckets = [];
      for (var cb0 = 0; cb0 < colBlocks.length; cb0++) {
        var perRow = new Array(rowOrder.length);
        for (var r0 = 0; r0 < rowOrder.length; r0++) perRow[r0] = [];
        blockBuckets.push(perRow);
      }
      var colIdxMap = {};
      for (var cb1 = 0; cb1 < colBlocks.length; cb1++) colIdxMap[colBlocks[cb1]] = cb1;

      for (var i2 = 0; i2 < sorted.length; i2++) {
        var b1 = sorted[i2];
        var cbi = colIdxMap[dimValue(b1, colDim)];
        var ryi = rowIdxMap[getRowKey(b1)];
        blockBuckets[cbi][ryi].push(b1);
      }

      /* Detect colliding short milestone prefixes (e.g. sideband 0.7–0.8 vs main 0.7–0.75) */
      var mileCounts = {};
      for (var mc = 0; mc < colBlocks.length; mc++) {
        var shortM = formatMilestone(colDim, colBlocks[mc], data);
        mileCounts[shortM] = (mileCounts[shortM] || 0) + 1;
      }

      /* Lay out columns block by block so every bin is cleanly grouped under Columns (X) */
      var placements = []; /* { col, row, bin } */
      var colCursor = 0;

      for (var cb = 0; cb < colBlocks.length; cb++) {
        var cVal = colBlocks[cb];
        var shortLblM = formatMilestone(colDim, cVal, data);
        var milestoneLbl = (mileCounts[shortLblM] > 1 && colDim === "RISR")
          ? ("R " + cVal)
          : shortLblM;
        var perRowBins = blockBuckets[cb];
        var maxInBlock = 0;
        var tupleRep = {};
        var canAlign = true;

        for (var r1 = 0; r1 < rowOrder.length; r1++) {
          var rArr = perRowBins[r1];
          rArr.sort(cmpSubBin);
          if (rArr.length > maxInBlock) maxInBlock = rArr.length;
          var seenInRow = {};
          for (var j1 = 0; j1 < rArr.length; j1++) {
            var tk = subTupleKey(rArr[j1]);
            if (seenInRow[tk]) canAlign = false;
            seenInRow[tk] = true;
            if (!tupleRep[tk]) tupleRep[tk] = rArr[j1];
          }
        }

        if (maxInBlock === 0) continue;

        var tupleKeys = Object.keys(tupleRep);
        if (canAlign && tupleKeys.length > Math.max(maxInBlock * 1.45, maxInBlock + 4)) {
          canAlign = false;
        }

        if (canAlign) {
          tupleKeys.sort(function (ka, kb) { return cmpSubBin(tupleRep[ka], tupleRep[kb]); });
          var tIdxMap = {};
          for (var ti = 0; ti < tupleKeys.length; ti++) {
            tIdxMap[tupleKeys[ti]] = colCursor + ti;
            var sLbl = subShortLabel(tupleRep[tupleKeys[ti]]);
            xLabels.push(tupleKeys.length === 1 ? formatDimVal(colDim, cVal, data) : (sLbl || formatDimVal(colDim, cVal, data)));
            xGroups.push(cVal);
            xGroupLabels.push(milestoneLbl);
          }
          for (var r2 = 0; r2 < rowOrder.length; r2++) {
            var rArr2 = perRowBins[r2];
            for (var j2 = 0; j2 < rArr2.length; j2++) {
              placements.push({ col: tIdxMap[subTupleKey(rArr2[j2])], row: r2, bin: rArr2[j2] });
            }
          }
          colCursor += tupleKeys.length;
        } else {
          /* Dense per-block packing across rows */
          for (var si2 = 0; si2 < maxInBlock; si2++) {
            xLabels.push(maxInBlock === 1 ? formatDimVal(colDim, cVal, data) : (milestoneLbl + " #" + (si2 + 1)));
            xGroups.push(cVal);
            xGroupLabels.push(milestoneLbl);
          }
          for (var r3 = 0; r3 < rowOrder.length; r3++) {
            var rArr3 = perRowBins[r3];
            for (var j3 = 0; j3 < rArr3.length; j3++) {
              placements.push({ col: colCursor + j3, row: r3, bin: rArr3[j3] });
            }
          }
          colCursor += maxInBlock;
        }
      }

      initBuckets(Math.max(1, colCursor), rowOrder.length);
      for (var ry3 = 0; ry3 < rowOrder.length; ry3++) {
        var disp = rowMeta[rowOrder[ry3]].display;
        yLabels.push(disp);
        yGroups.push(rowOrder[ry3]);
        yGroupLabels.push(disp);
      }
      for (var pl = 0; pl < placements.length; pl++) {
        var pItem = placements[pl];
        buckets[pItem.row * nx + pItem.col].push(pItem.bin);
      }

      yTitle = (splitReg ? "Region / " : "") + dimLabel(rowDim, data);
      xTitle = dimLabel(colDim, data);
    }

    /* Materialize individual bin cells with exact Weighted / Raw / Effective / S/B / S/√B metrics */
    var cells = new Array(nx * ny);
    var maxSig = 0;
    var maxBkg = 0;
    var maxSelBkg = 0;
    var sumSig = 0;
    var sumSigRaw = 0;
    var sumBkg = 0;
    var sumBkgRaw = 0;
    var sumFakes = 0;
    var sumFakesRaw = 0;
    var sumVisBkg = 0;
    var sumSelBkg = 0;
    var zeroRawBkgCount = 0;
    var firstZeroRawCellIdx = -1;
    var peakSigCellIdx = -1;
    var maxPeakSigVal = 0;
    var peakBkgCellIdx = -1;
    var maxFiniteSB = -1;
    var peakSBCellIdx = -1;
    var infSBSig = -1;
    var infSBCellIdx = -1;
    var maxFiniteSSqrtB = -1;
    var peakSSqrtBCellIdx = -1;
    var infSSqrtBSig = -1;
    var infSSqrtBCellIdx = -1;
    var activeCompsList = activePartitionList(data, state.bkgPartition);
    var useFakePartGrid = state.bkgPartition === "fake" && data.hasFakesPartition;
    var disabledKeys = state.disabledKeys || {};
    var anyDisabled = false;
    for (var dc = 0; dc < activeCompsList.length; dc++) {
      if (disabledKeys[activeCompsList[dc].key]) {
        anyDisabled = true;
        break;
      }
    }
    var activeHoverKey = (state.hoverCompKey && !disabledKeys[state.hoverCompKey]) ? state.hoverCompKey : null;
    var hasHoverHighlight = Boolean(activeHoverKey);
    var fakesExact = !anyDisabled || useFakePartGrid;

    var sigYArr = sigBuffers ? sigBuffers.y : null;
    var sigRArr = sigBuffers ? sigBuffers.r : null;
    var sigE2Arr = sigBuffers ? sigBuffers.e2 : null;

    for (var iy = 0; iy < ny; iy++) {
      for (var ix = 0; ix < nx; ix++) {
        var cIdx2 = iy * nx + ix;
        var list = buckets[cIdx2];
        if (!list || list.length === 0) {
          cells[cIdx2] = null;
          continue;
        }

        var sTot = 0;
        var sRaw = 0;
        var sErrSq = 0;
        var bTot = 0;
        var bRaw = 0;
        var fTot = 0;
        var fRaw = 0;
        var errSq = 0;
        var procSum = {};
        var procRawSum = {};
        var procE2Sum = {};
        var procEffSum = {};
        var fakeSum = {};
        var fakeRawSum = {};
        var fakeE2Sum = {};
        var fakeEffSum = {};
        for (var p = 0; p < data.processes.length; p++) {
          var pk0 = data.processes[p].key;
          procSum[pk0] = 0; procRawSum[pk0] = 0; procE2Sum[pk0] = 0;
        }
        for (var f0 = 0; f0 < data.fakes.length; f0++) {
          var fk0 = data.fakes[f0].key;
          fakeSum[fk0] = 0; fakeRawSum[fk0] = 0; fakeE2Sum[fk0] = 0;
        }

        for (var li = 0; li < list.length; li++) {
          var bn = list[li];
          sTot += sigYArr ? sigYArr[bn.idx] : getSigValue(bn, sigKey);
          sRaw += sigRArr ? sigRArr[bn.idx] : 0;
          sErrSq += sigE2Arr ? sigE2Arr[bn.idx] : 0;
          bTot += bn.total_bkg;
          bRaw += bn.total_raw;
          fTot += bn.total_fakes;
          fRaw += bn.total_fakes_raw;
          errSq += bn.bkg_err * bn.bkg_err;
          for (var p2 = 0; p2 < data.processes.length; p2++) {
            var pk2 = data.processes[p2].key;
            procSum[pk2] += (bn.bkg[pk2] || 0);
            procRawSum[pk2] += (bn.bkg_raw[pk2] || 0);
            var pe2 = bn.bkg_err_map[pk2] || 0;
            procE2Sum[pk2] += pe2 * pe2;
          }
          for (var f2 = 0; f2 < data.fakes.length; f2++) {
            var fk2 = data.fakes[f2].key;
            fakeSum[fk2] += (bn.bkg_by_fake[fk2] || 0);
            fakeRawSum[fk2] += (bn.bkg_by_fake_raw[fk2] || 0);
            var fe2 = bn.bkg_by_fake_err[fk2] || 0;
            fakeE2Sum[fk2] += fe2 * fe2;
          }
        }

        for (var p3 = 0; p3 < data.processes.length; p3++) {
          var pk3 = data.processes[p3].key;
          procEffSum[pk3] = (procSum[pk3] > 0 && procE2Sum[pk3] > 0) ? (procSum[pk3] * procSum[pk3]) / procE2Sum[pk3] : 0;
        }
        for (var f3 = 0; f3 < data.fakes.length; f3++) {
          var fk3 = data.fakes[f3].key;
          fakeEffSum[fk3] = (fakeSum[fk3] > 0 && fakeE2Sum[fk3] > 0) ? (fakeSum[fk3] * fakeSum[fk3]) / fakeE2Sum[fk3] : 0;
        }

        /* When any component chip is toggled OFF, recompute total Bkg/raw/err/fakes from enabled components only */
        if (anyDisabled && activeCompsList.length > 0) {
          bTot = 0;
          bRaw = 0;
          errSq = 0;
          if (useFakePartGrid) {
            fTot = 0;
            fRaw = 0;
          }
          for (var aci = 0; aci < activeCompsList.length; aci++) {
            var ac = activeCompsList[aci];
            if (disabledKeys[ac.key]) continue;
            var cy = useFakePartGrid ? (fakeSum[ac.key] || 0) : (procSum[ac.key] || 0);
            var cr = useFakePartGrid ? (fakeRawSum[ac.key] || 0) : (procRawSum[ac.key] || 0);
            var ce2 = useFakePartGrid ? (fakeE2Sum[ac.key] || 0) : (procE2Sum[ac.key] || 0);
            bTot += cy;
            bRaw += cr;
            errSq += ce2;
            if (useFakePartGrid && ac.is_fake) {
              fTot += cy;
              fRaw += cr;
            }
          }
        }

        var bEff = (bTot > 0 && errSq > 0) ? (bTot * bTot) / errSq : 0;
        var sEff = (sTot > 0 && sErrSq > 0) ? (sTot * sTot) / sErrSq : 0;
        var sqrtB = Math.sqrt(Math.max(0, bTot));
        var sOverB = bTot > 1e-12 ? (sTot / bTot) : (sTot > 1e-12 ? Infinity : 0);
        var sOverSqrtB = sqrtB > 1e-12 ? (sTot / sqrtB) : (sTot > 1e-12 ? Infinity : 0);

        var sigPlot = 0;
        if (qtyMode === "raw") sigPlot = Math.round(sRaw);
        else if (qtyMode === "effective") sigPlot = sEff;
        else if (qtyMode === "sb") sigPlot = isFinite(sOverB) ? sOverB : 0;
        else if (qtyMode === "ssqrtb") sigPlot = isFinite(sOverSqrtB) ? sOverSqrtB : 0;
        else sigPlot = sTot >= minYield ? sTot : 0;

        var cell = {
          ix: ix,
          iy: iy,
          cellIdx: cIdx2,
          bins: list,
          isSingle: list.length === 1,
          sig: sTot,
          sig_raw: Math.round(sRaw),
          sig_err: Math.sqrt(sErrSq),
          sig_eff: sEff,
          sig_plot: sigPlot,
          s_over_b: sOverB,
          s_over_sqrt_b: sOverSqrtB,
          sqrt_b: sqrtB,
          bkg: procSum,
          bkg_raw: procRawSum,
          bkg_eff: procEffSum,
          bkg_by_fake: fakeSum,
          bkg_by_fake_raw: fakeRawSum,
          bkg_by_fake_eff: fakeEffSum,
          bkg_err: Math.sqrt(errSq),
          total_bkg: bTot,
          total_raw: Math.round(bRaw),
          total_eff: bEff,
          total_fakes: fTot,
          total_fakes_raw: Math.round(fRaw),
          is_zero_raw_bkg: Math.round(bRaw) === 0,
          is_zero_raw_sig: Math.round(sRaw) === 0,
          vis_bkg: 0,
          sel_bkg: 0,
          segments: [],
          displayTitle: list.length === 1
            ? list[0].bin
            : (yLabels[iy] + " \u00b7 " + xLabels[ix])
        };

        buildSegmentsForCell(cell, data, state.bkgPartition, disabledKeys, activeHoverKey, qtyMode, minYield);
        cells[cIdx2] = cell;

        sumSig += cell.sig;
        sumSigRaw += cell.sig_raw;
        sumBkg += cell.total_bkg;
        sumBkgRaw += cell.total_raw;
        sumFakes += cell.total_fakes;
        sumFakesRaw += cell.total_fakes_raw;
        sumVisBkg += cell.vis_bkg;
        sumSelBkg += cell.sel_bkg;
        if (cell.is_zero_raw_bkg) {
          zeroRawBkgCount++;
          if (firstZeroRawCellIdx < 0) firstZeroRawCellIdx = cIdx2;
        }
        var peakSigMetric = qtyMode === "raw" ? cell.sig_raw : (qtyMode === "effective" ? cell.sig_eff : (qtyMode === "weighted" ? cell.sig_plot : cell.sig));
        if (cell.sig_plot > maxSig) { maxSig = cell.sig_plot; }
        if (peakSigMetric > maxPeakSigVal) { maxPeakSigVal = peakSigMetric; peakSigCellIdx = cIdx2; }
        if (cell.vis_bkg > maxBkg) { maxBkg = cell.vis_bkg; peakBkgCellIdx = cIdx2; }
        if (cell.sel_bkg > maxSelBkg) { maxSelBkg = cell.sel_bkg; }
        if (cell.sig > 1e-12) {
          if (isFinite(cell.s_over_b)) {
            if (cell.s_over_b > maxFiniteSB) { maxFiniteSB = cell.s_over_b; peakSBCellIdx = cIdx2; }
          } else if (cell.sig > infSBSig) {
            infSBSig = cell.sig; infSBCellIdx = cIdx2;
          }
          if (isFinite(cell.s_over_sqrt_b)) {
            if (cell.s_over_sqrt_b > maxFiniteSSqrtB) { maxFiniteSSqrtB = cell.s_over_sqrt_b; peakSSqrtBCellIdx = cIdx2; }
          } else if (cell.sig > infSSqrtBSig) {
            infSSqrtBSig = cell.sig; infSSqrtBCellIdx = cIdx2;
          }
        }
      }
    }
    if (peakSBCellIdx < 0 && infSBCellIdx >= 0) peakSBCellIdx = infSBCellIdx;
    if (peakSSqrtBCellIdx < 0 && infSSqrtBCellIdx >= 0) peakSSqrtBCellIdx = infSSqrtBCellIdx;

    return {
      nx: nx,
      ny: ny,
      xLabels: xLabels,
      yLabels: yLabels,
      xGroups: xGroups,
      yGroups: yGroups,
      xGroupLabels: xGroupLabels,
      yGroupLabels: yGroupLabels,
      xTitle: xTitle,
      yTitle: yTitle,
      cells: cells,
      maxSig: maxSig,
      maxBkg: maxBkg,
      maxSelBkg: maxSelBkg,
      sumSig: sumSig,
      sumSigRaw: sumSigRaw,
      sumBkg: sumBkg,
      sumBkgRaw: sumBkgRaw,
      sumFakes: sumFakes,
      sumFakesRaw: sumFakesRaw,
      sumVisBkg: sumVisBkg,
      sumSelBkg: sumSelBkg,
      zeroRawBkgCount: zeroRawBkgCount,
      firstZeroRawCellIdx: firstZeroRawCellIdx,
      hasHoverHighlight: hasHoverHighlight,
      anyDisabled: anyDisabled,
      fakesExact: fakesExact,
      peakSigCellIdx: peakSigCellIdx,
      peakBkgCellIdx: peakBkgCellIdx,
      peakSBCellIdx: peakSBCellIdx,
      peakSSqrtBCellIdx: peakSSqrtBCellIdx
    };
  }

  /* ── Layout Geometry for 3D Box (with Group Gutters) ────────────────────── */
  function computeBoxGeometry(grid) {
    var nx = Math.max(grid.nx, 1);
    var ny = Math.max(grid.ny, 1);
    var aspect = clamp(Math.pow(nx / ny, 0.45), 0.54, 1.88);
    var boxX = 2.24 * Math.sqrt(aspect);
    var boxY = 2.24 / Math.sqrt(aspect);
    var boxH = 1.48;

    function buildAxisSlots(n, span, groups, maxGutterFrac, maxGutterRel, reverse) {
      var transitions = [];
      for (var i = 1; i < n; i++) {
        if (groups && groups[i] !== groups[i - 1]) transitions.push(i);
      }
      var nG = transitions.length;
      var gutter = 0;
      if (nG > 0 && nG < n) {
        gutter = Math.min((span * maxGutterFrac) / nG, (span / n) * maxGutterRel);
      }
      var cellSize = (span - nG * gutter) / n;
      var centers = new Array(n);
      var edges0 = new Array(n);
      var edges1 = new Array(n);
      var gutterCoords = [];
      if (reverse) {
        var cursorR = span * 0.5;
        for (var kr = 0; kr < n; kr++) {
          if (kr > 0 && groups && groups[kr] !== groups[kr - 1] && gutter > 0) {
            gutterCoords.push(cursorR - gutter * 0.5);
            cursorR -= gutter;
          }
          edges1[kr] = cursorR;
          edges0[kr] = cursorR - cellSize;
          centers[kr] = cursorR - cellSize * 0.5;
          cursorR -= cellSize;
        }
      } else {
        var cursor = -span * 0.5;
        for (var k = 0; k < n; k++) {
          if (k > 0 && groups && groups[k] !== groups[k - 1] && gutter > 0) {
            gutterCoords.push(cursor + gutter * 0.5);
            cursor += gutter;
          }
          edges0[k] = cursor;
          edges1[k] = cursor + cellSize;
          centers[k] = cursor + cellSize * 0.5;
          cursor += cellSize;
        }
      }
      return {
        cellSize: cellSize,
        gutter: gutter,
        centers: centers,
        edges0: edges0,
        edges1: edges1,
        gutterCoords: gutterCoords,
        reversed: Boolean(reverse)
      };
    }

    var xAxis = buildAxisSlots(nx, boxX, grid.xGroups, 0.14, 0.42, false);
    /* Put row iy=0 (top of Yield Table & 2D) at +hy (back/top) so 3D matches Table & 2D 1-to-1! */
    var yAxis = buildAxisSlots(ny, boxY, grid.yGroups, 0.22, 0.48, true);

    /* Balanced bar footprint: crisp 3D blocks without extreme wafer distortion */
    var totalCells = nx * ny;
    var fill = totalCells > 260 ? 0.88 : (totalCells > 45 ? 0.84 : 0.78);
    var barW = Math.min(xAxis.cellSize * fill, Math.max(yAxis.cellSize * 2.35, xAxis.cellSize * 0.48));
    var barD = Math.min(yAxis.cellSize * fill, Math.max(xAxis.cellSize * 2.35, yAxis.cellSize * 0.48));

    return {
      boxX: boxX,
      boxY: boxY,
      boxH: boxH,
      hx: boxX * 0.5,
      hy: boxY * 0.5,
      xAxis: xAxis,
      yAxis: yAxis,
      barHalfW: barW * 0.5,
      barHalfD: barD * 0.5
    };
  }

  /* ── Canvas2D 3D Bar Renderer ───────────────────────────────────────────── */
  function drawPoly(ctx, pts) {
    ctx.beginPath();
    ctx.moveTo(pts[0], pts[1]);
    for (var i = 2; i < pts.length; i += 2) {
      ctx.lineTo(pts[i], pts[i + 1]);
    }
    ctx.closePath();
  }

  function drawCanvasChrome(ctx, W, H, data, theme, panelKind, viewMode, forExport, state) {
    ctx.save();
    /* Top-left: official CMS-style bold + italic experiment label inside each plot */
    if (data && data.cms_label) {
      var parts = data.cms_label.trim().split(/\s+/);
      var first = parts[0] || "";
      var rest = parts.slice(1).join(" ");
      ctx.textAlign = "left";
      ctx.textBaseline = "top";
      ctx.fillStyle = theme.axisTitle;
      ctx.font = "700 13px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
      ctx.fillText(first, 14, 13);
      if (rest) {
        var fw = ctx.measureText(first).width;
        ctx.fillStyle = theme.tickText;
        ctx.font = "italic 500 11.5px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
        ctx.fillText(" " + rest, 14 + fw + 1, 14.5);
      }
    }

    /* Top-right: dynamic luminosity / energy label inside each plot */
    var lumiTxt = (state && state.activeLumiLabel) ? state.activeLumiLabel : (data ? data.lumi_label : "");
    if (lumiTxt) {
      ctx.textAlign = "right";
      ctx.textBaseline = "top";
      ctx.fillStyle = theme.tickText;
      ctx.font = "600 11.5px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
      ctx.fillText(lumiTxt, W - 14, 14);
    }

    /* Bottom corner interaction hint (omitted in exported PNGs) */
    if (!forExport) {
      ctx.fillStyle = theme.isDark ? "rgba(148, 163, 184, 0.72)" : "rgba(91, 107, 130, 0.78)";
      ctx.font = "500 10px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
      ctx.textBaseline = "bottom";
      if (panelKind === "sig") {
        ctx.textAlign = "left";
        var sHint = viewMode === "3d"
          ? "Drag orbit \u00b7 Shift+drag pan \u00b7 Scroll zoom \u00b7 Click bin to inspect"
          : "Hover cell to sync \u00b7 Click bin to inspect";
        ctx.fillText(sHint, 12, H - 7);
      } else {
        ctx.textAlign = "right";
        var bHint = viewMode === "3d"
          ? "Lockstep synced \u00b7 Click legend pill to highlight"
          : "Synchronized 2D view \u00b7 Click legend pill to highlight";
        ctx.fillText(bHint, W - 12, H - 7);
      }
    }
    ctx.restore();
  }

  function render3DPanel(ctx, W, H, grid, panelKind, zScale, cam, theme, state, data, forExport) {
    ctx.clearRect(0, 0, W, H);
    ctx.fillStyle = theme.bg;
    ctx.fillRect(0, 0, W, H);

    var hitItems = [];
    if (grid.nx === 0 || grid.ny === 0) {
      ctx.fillStyle = theme.emptyText;
      ctx.font = "500 13px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText("No bins in active slice.", W * 0.5, H * 0.5);
      drawCanvasChrome(ctx, W, H, data, theme, panelKind, "3d", forExport, state);
      return hitItems;
    }

    var geom = computeBoxGeometry(grid);
    var hx = geom.hx;
    var hy = geom.hy;
    var boxH = geom.boxH;

    /* Pure continuous orthographic 3D projection at EVERY camera angle (zero abrupt mode snap!) */
    var cosP = Math.cos(cam.pitch);
    var sinP = Math.sin(cam.pitch);
    var cosA = Math.cos(cam.yaw);
    var sinA = Math.sin(cam.yaw);

    var cx = cosP * cosA;
    var cy = cosP * sinA;
    /* R = (-sinA, cosA, 0)  |  U = (-sinP*cosA, -sinP*sinA, cosP) */
    var rx = -sinA;
    var ry = cosA;
    var ux = -sinP * cosA;
    var uy = -sinP * sinA;
    var uz = cosP;

    var padL = 54;
    var padR = 54;
    var padT = 26;
    var padB = (!forExport && W < 500) ? 58 : 52;
    var availW = Math.max(120, W - padL - padR);
    var availH = Math.max(120, H - padT - padB);

    var diagHalf = Math.hypot(hx, hy);
    var horizBound = 2 * diagHalf * 0.99;
    var vertBound = (2 * diagHalf * Math.max(0.24, sinP) + boxH * cosP) * 1.00;
    var baseScale = Math.min(availW / horizBound, availH / vertBound);
    var scale = baseScale * cam.zoom;

    var zMid = boxH * 0.5;
    var originX = padL + availW * 0.5 + cam.panX;
    var originY = padT + availH * 0.5 + cam.panY;

    function projX(x, y) {
      return originX + (rx * x + ry * y) * scale;
    }
    function projY(x, y, z) {
      return originY - (ux * x + uy * y + uz * (z - zMid)) * scale;
    }

    /* Auto-flipping back walls & front edges (strictly continuous with yaw) */
    var dirX = cx >= 0 ? 1 : -1;
    var dirY = cy >= 0 ? 1 : -1;
    var backX = dirX >= 0 ? -hx : hx;
    var frontX = -backX;
    var backY = dirY >= 0 ? -hy : hy;
    var frontY = -backY;

    /* 1. Floor Base Polygon */
    var fQuad = [
      projX(-hx, -hy), projY(-hx, -hy, 0),
      projX(hx, -hy), projY(hx, -hy, 0),
      projX(hx, hy), projY(hx, hy, 0),
      projX(-hx, hy), projY(-hx, hy, 0)
    ];
    drawPoly(ctx, fQuad);
    ctx.fillStyle = theme.floor;
    ctx.fill();

    /* 2. Alternating Category / Y-Group Floor Tint Bands */
    var yAxis = geom.yAxis;
    var xAxis = geom.xAxis;
    if (grid.ny > 1) {
      var bandIdx = 0;
      var runStart = 0;
      for (var iyB = 0; iyB <= grid.ny; iyB++) {
        var isEnd = iyB === grid.ny || grid.yGroups[iyB] !== grid.yGroups[runStart];
        if (isEnd) {
          if (bandIdx % 2 === 1) {
            var y0b = Math.min(yAxis.edges0[runStart], yAxis.edges0[iyB - 1]);
            var y1b = Math.max(yAxis.edges1[runStart], yAxis.edges1[iyB - 1]);
            drawPoly(ctx, [
              projX(-hx, y0b), projY(-hx, y0b, 0),
              projX(hx, y0b), projY(hx, y0b, 0),
              projX(hx, y1b), projY(hx, y1b, 0),
              projX(-hx, y1b), projY(-hx, y1b, 0)
            ]);
            ctx.fillStyle = theme.floorAlt;
            ctx.fill();
          }
          bandIdx++;
          runStart = iyB;
        }
      }
    }

    /* 3. Subtle Floor Grid & Group Gutter Lines */
    ctx.save();
    ctx.lineWidth = 0.7;
    ctx.strokeStyle = theme.floorGrid;
    var pxPerX = xAxis.cellSize * scale;
    var pxPerY = yAxis.cellSize * scale;
    if (pxPerX >= 6 && grid.nx <= 48) {
      ctx.beginPath();
      for (var gx = 1; gx < grid.nx; gx++) {
        var xe = xAxis.edges0[gx];
        ctx.moveTo(projX(xe, -hy), projY(xe, -hy, 0));
        ctx.lineTo(projX(xe, hy), projY(xe, hy, 0));
      }
      ctx.stroke();
    }
    if (pxPerY >= 6 && grid.ny <= 48) {
      ctx.beginPath();
      for (var gy = 1; gy < grid.ny; gy++) {
        var ye = yAxis.reversed ? yAxis.edges1[gy] : yAxis.edges0[gy];
        ctx.moveTo(projX(-hx, ye), projY(-hx, ye, 0));
        ctx.lineTo(projX(hx, ye), projY(hx, ye, 0));
      }
      ctx.stroke();
    }

    /* Emphasized group gutter dividers */
    ctx.strokeStyle = theme.gutterLine;
    ctx.lineWidth = 0.9;
    ctx.beginPath();
    for (var gxi = 0; gxi < xAxis.gutterCoords.length; gxi++) {
      var xgc = xAxis.gutterCoords[gxi];
      ctx.moveTo(projX(xgc, -hy), projY(xgc, -hy, 0));
      ctx.lineTo(projX(xgc, hy), projY(xgc, hy, 0));
    }
    for (var gyi = 0; gyi < yAxis.gutterCoords.length; gyi++) {
      var ygc = yAxis.gutterCoords[gyi];
      ctx.moveTo(projX(-hx, ygc), projY(-hx, ygc, 0));
      ctx.lineTo(projX(hx, ygc), projY(hx, ygc, 0));
    }
    ctx.stroke();
    ctx.restore();

    /* 4. Two Auto-Flipping Back Walls (always drawn continuously in 3D) */
    var wallXQuad = [
      projX(backX, -hy), projY(backX, -hy, 0),
      projX(backX, hy), projY(backX, hy, 0),
      projX(backX, hy), projY(backX, hy, boxH),
      projX(backX, -hy), projY(backX, -hy, boxH)
    ];
    drawPoly(ctx, wallXQuad);
    ctx.fillStyle = theme.wallX;
    ctx.fill();

    var wallYQuad = [
      projX(-hx, backY), projY(-hx, backY, 0),
      projX(hx, backY), projY(hx, backY, 0),
      projX(hx, backY), projY(hx, backY, boxH),
      projX(-hx, backY), projY(-hx, backY, boxH)
    ];
    drawPoly(ctx, wallYQuad);
    ctx.fillStyle = theme.wallY;
    ctx.fill();

    /* Subtle vertical wall gridlines at group gutters */
    ctx.save();
    ctx.strokeStyle = theme.wallVGrid;
    ctx.lineWidth = 0.75;
    ctx.beginPath();
    for (var vg1 = 0; vg1 < xAxis.gutterCoords.length; vg1++) {
      var xv2 = xAxis.gutterCoords[vg1];
      ctx.moveTo(projX(xv2, backY), projY(xv2, backY, 0));
      ctx.lineTo(projX(xv2, backY), projY(xv2, backY, boxH));
    }
    for (var vg2 = 0; vg2 < yAxis.gutterCoords.length; vg2++) {
      var yv2 = yAxis.gutterCoords[vg2];
      ctx.moveTo(projX(backX, yv2), projY(backX, yv2, 0));
      ctx.lineTo(projX(backX, yv2), projY(backX, yv2, boxH));
    }
    ctx.stroke();

    /* Horizontal Z-tick gridlines across both back walls */
    ctx.strokeStyle = theme.wallGrid;
    ctx.lineWidth = 0.8;
    ctx.beginPath();
    for (var ti = 0; ti < zScale.ticks.length; ti++) {
      var zv = zScale.map(zScale.ticks[ti]) * boxH;
      ctx.moveTo(projX(backX, frontY), projY(backX, frontY, zv));
      ctx.lineTo(projX(backX, backY), projY(backX, backY, zv));
      ctx.lineTo(projX(frontX, backY), projY(frontX, backY, zv));
    }
    ctx.stroke();

    /* Crisp back-wall corner & top border frame */
    ctx.strokeStyle = theme.axis;
    ctx.lineWidth = 1.05;
    ctx.beginPath();
    ctx.moveTo(projX(backX, backY), projY(backX, backY, 0));
    ctx.lineTo(projX(backX, backY), projY(backX, backY, boxH));
    ctx.moveTo(projX(backX, frontY), projY(backX, frontY, 0));
    ctx.lineTo(projX(backX, frontY), projY(backX, frontY, boxH));
    ctx.moveTo(projX(frontX, backY), projY(frontX, backY, 0));
    ctx.lineTo(projX(frontX, backY), projY(frontX, backY, boxH));
    ctx.moveTo(projX(backX, frontY), projY(backX, frontY, boxH));
    ctx.lineTo(projX(backX, backY), projY(backX, backY, boxH));
    ctx.lineTo(projX(frontX, backY), projY(frontX, backY, boxH));
    ctx.stroke();
    ctx.restore();

    /* Floor perimeter frame */
    ctx.save();
    drawPoly(ctx, fQuad);
    ctx.strokeStyle = theme.axis;
    ctx.lineWidth = 1.1;
    ctx.stroke();
    ctx.restore();

    /* 5. Outer-Left Z-Axis Ticks & Title (mathematically guaranteed silhouette edge!) */
    var corners = [
      [backX, frontY],
      [frontX, backY]
    ];
    var zCorner = projX(corners[0][0], corners[0][1]) <= projX(corners[1][0], corners[1][1])
      ? corners[0]
      : corners[1];
    var zx = zCorner[0];
    var zy = zCorner[1];
    var axisScreenX = projX(zx, zy);

    ctx.save();
    ctx.strokeStyle = theme.axis;
    ctx.fillStyle = theme.tickText;
    ctx.lineWidth = 1.0;
    ctx.font = "500 10.5px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";

    var lastLabelY = Infinity;
    for (var zti = 0; zti < zScale.ticks.length; zti++) {
      var tickVal = zScale.ticks[zti];
      var tz = zScale.map(tickVal) * boxH;
      var ty = projY(zx, zy, tz);
      ctx.beginPath();
      ctx.moveTo(axisScreenX, ty);
      ctx.lineTo(axisScreenX - 5, ty);
      ctx.stroke();
      if (Math.abs(lastLabelY - ty) >= 14) {
        ctx.fillText(fmtTick(tickVal), axisScreenX - 8, ty);
        lastLabelY = ty;
      }
    }

    /* Z-axis title cleanly above top of Z spine */
    ctx.fillStyle = theme.axisTitle;
    ctx.font = "600 10.5px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
    ctx.textAlign = "right";
    ctx.textBaseline = "bottom";
    var topSpineY = projY(zx, zy, boxH);
    ctx.fillText(qtyAxisTitle(state.qtyMode, panelKind, zScale.logZ), axisScreenX - 4, topSpineY - 12);
    ctx.restore();

    /* 6. Front-Edge X & Y Axis Ticks & Labels */
    drawFloorAxisLabels(ctx, W, H, projX, projY, hx, hy, frontX, frontY, xAxis, yAxis, grid, theme, scale, forExport);

    /* 7. Exact Back-to-Front Painter's Traversal */
    var ixStart = dirX >= 0 ? 0 : grid.nx - 1;
    var ixEnd = dirX >= 0 ? grid.nx : -1;
    var ixStep = dirX >= 0 ? 1 : -1;

    var yAsc = (dirY >= 0) !== Boolean(yAxis.reversed);
    var iyStart = yAsc ? 0 : grid.ny - 1;
    var iyEnd = yAsc ? grid.ny : -1;
    var iyStep = yAsc ? 1 : -1;

    /* Smooth camera-anchored directional shading (top 1.00, left ~0.86, right ~0.70) */
    var sxSign = dirX;
    var sySign = dirY;
    var xFaceVis = Math.abs(cx) > 1e-4;
    var yFaceVis = Math.abs(cy) > 1e-4;
    var xShadeFactor = 0.78 - 0.10 * (sxSign * rx);
    var yShadeFactor = 0.78 - 0.10 * (sySign * ry);

    /* Adaptive stroke opacity so dense 893-bin slices stay vibrant */
    var approxBarPx = Math.min(geom.barHalfW, geom.barHalfD) * 2 * scale;
    var edgeAlpha = approxBarPx >= 8 ? 0.72 : (approxBarPx >= 3.5 ? 0.48 : 0.28);
    var edgeWidth = approxBarPx >= 8 ? 0.85 : (approxBarPx >= 3.5 ? 0.55 : 0.35);
    var barStroke = "rgba(" + theme.barEdgeRgb + "," + edgeAlpha + ")";

    var hoverIdx = state.hoverCellIdx;
    var pinIdx = state.pinnedCellIdx;
    var activeSig = state.activeSignal;
    var sigColorHex = activeSig ? activeSig.color : "#D94E28";
    var highlightPost = [];

    for (var ix = ixStart; ix !== ixEnd; ix += ixStep) {
      var xc = xAxis.centers[ix];
      var bx0 = xc - geom.barHalfW;
      var bx1 = xc + geom.barHalfW;
      var xVis = cx >= 0 ? bx1 : bx0;

      for (var iy = iyStart; iy !== iyEnd; iy += iyStep) {
        var cIdx = iy * grid.nx + ix;
        var cell = grid.cells[cIdx];
        if (!cell) continue;

        var yc = yAxis.centers[iy];
        var by0 = yc - geom.barHalfD;
        var by1 = yc + geom.barHalfD;
        var yVis = cy >= 0 ? by1 : by0;

        var isPinned = cIdx === pinIdx;
        var isHovered = cIdx === hoverIdx;

        /* Floor highlight pad beneath active cell */
        if (isPinned || isHovered) {
          var tx0 = xAxis.edges0[ix];
          var tx1 = xAxis.edges1[ix];
          var ty0 = yAxis.edges0[iy];
          var ty1 = yAxis.edges1[iy];
          drawPoly(ctx, [
            projX(tx0, ty0), projY(tx0, ty0, 0),
            projX(tx1, ty0), projY(tx1, ty0, 0),
            projX(tx1, ty1), projY(tx1, ty1, 0),
            projX(tx0, ty1), projY(tx0, ty1, 0)
          ]);
          ctx.fillStyle = isPinned ? theme.pinFill : theme.hoverFill;
          ctx.fill();
          ctx.strokeStyle = isPinned ? theme.pinRim : theme.hoverRim;
          ctx.lineWidth = 1.4;
          ctx.stroke();
        }

        /* Determine segments for this panel */
        var totalVal = panelKind === "sig" ? cell.sig_plot : cell.vis_bkg;
        var isZeroRawTile = state.qtyMode === "raw" && panelKind === "bkg" && cell.is_zero_raw_bkg;
        if (totalVal <= 1e-12) {
          /* Flat floor tile — crimson diagnostic marker in Raw mode for 0-event bins! */
          var fTile = [
            projX(bx0, by0), projY(bx0, by0, 0),
            projX(bx1, by0), projY(bx1, by0, 0),
            projX(bx1, by1), projY(bx1, by1, 0),
            projX(bx0, by1), projY(bx0, by1, 0)
          ];
          drawPoly(ctx, fTile);
          if (isZeroRawTile) {
            ctx.fillStyle = theme.isDark ? "rgba(239, 68, 68, 0.34)" : "rgba(239, 68, 68, 0.24)";
            ctx.fill();
            ctx.strokeStyle = theme.isDark ? "#f87171" : "#dc2626";
            ctx.lineWidth = 1.15;
            ctx.stroke();
          } else {
            ctx.fillStyle = theme.zeroTile;
            ctx.fill();
            if (approxBarPx >= 4) {
              ctx.strokeStyle = theme.zeroEdge;
              ctx.lineWidth = 0.55;
              ctx.stroke();
            }
          }
          hitItems.push({
            cellIdx: cIdx,
            minX: Math.min(fTile[0], fTile[2], fTile[4], fTile[6]),
            maxX: Math.max(fTile[0], fTile[2], fTile[4], fTile[6]),
            minY: Math.min(fTile[1], fTile[3], fTile[5], fTile[7]),
            maxY: Math.max(fTile[1], fTile[3], fTile[5], fTile[7]),
            quads: [fTile]
          });
          if (isPinned || isHovered) {
            highlightPost.push({ quad: fTile, isPinned: isPinned, cx: projX(xc, yc), cy: projY(xc, yc, 0) });
          }
          continue;
        }

        /* Build list of [z0, z1, rgb, highlighted] segments */
        var drawSegs = [];
        var zTopTotal = zScale.map(totalVal) * boxH;
        if (zTopTotal < 0.008) zTopTotal = 0.008;
        var mutedSegRgb = theme.isDark ? [50, 63, 84] : [214, 222, 233];
        var mutedStroke = "rgba(" + theme.barEdgeRgb + "," + (edgeAlpha * 0.42).toFixed(2) + ")";

        if (panelKind === "sig") {
          var normH = clamp(zTopTotal / boxH, 0, 1);
          drawSegs.push({
            z0: 0,
            z1: zTopTotal,
            rgb: signalBarRgb(normH, sigColorHex, theme.isDark),
            highlighted: true
          });
        } else {
          var cum = 0;
          for (var si = 0; si < cell.segments.length; si++) {
            var seg = cell.segments[si];
            var nextCum = cum + seg.val;
            var sz0 = zScale.map(cum) * boxH;
            var sz1 = zScale.map(nextCum) * boxH;
            if (sz1 > sz0 + 1e-5) {
              drawSegs.push({
                z0: sz0,
                z1: sz1,
                rgb: seg.highlighted ? seg.rgb : mutedSegRgb,
                highlighted: seg.highlighted
              });
            }
            cum = nextCum;
          }
          if (drawSegs.length === 0) {
            drawSegs.push({ z0: 0, z1: zTopTotal, rgb: DEFAULT_TOTAL_BKG_RGB, highlighted: true });
          }
        }

        /* Precompute projected base XY corners once per bar */
        var p00x = projX(bx0, by0), p10x = projX(bx1, by0), p11x = projX(bx1, by1), p01x = projX(bx0, by1);
        var xA0 = projX(xVis, by0), xA1 = projX(xVis, by1);
        var yA0 = projX(bx0, yVis), yA1 = projX(bx1, yVis);

        ctx.lineWidth = edgeWidth;
        ctx.lineJoin = "bevel";

        for (var ds = 0; ds < drawSegs.length; ds++) {
          var dseg = drawSegs[ds];
          var isTopSeg = ds === drawSegs.length - 1;
          ctx.strokeStyle = dseg.highlighted ? barStroke : mutedStroke;

          /* Visible X side face */
          if (xFaceVis) {
            var qX = [
              xA0, projY(xVis, by0, dseg.z0),
              xA1, projY(xVis, by1, dseg.z0),
              xA1, projY(xVis, by1, dseg.z1),
              xA0, projY(xVis, by0, dseg.z1)
            ];
            drawPoly(ctx, qX);
            ctx.fillStyle = rgbCss(shadeRgb(dseg.rgb, xShadeFactor));
            ctx.fill();
            ctx.stroke();
          }

          /* Visible Y side face */
          if (yFaceVis) {
            var qY = [
              yA0, projY(bx0, yVis, dseg.z0),
              yA1, projY(bx1, yVis, dseg.z0),
              yA1, projY(bx1, yVis, dseg.z1),
              yA0, projY(bx0, yVis, dseg.z1)
            ];
            drawPoly(ctx, qY);
            ctx.fillStyle = rgbCss(shadeRgb(dseg.rgb, yShadeFactor));
            ctx.fill();
            ctx.stroke();
          }

          /* Top face (only topmost segment) */
          if (isTopSeg) {
            var qT = [
              p00x, projY(bx0, by0, dseg.z1),
              p10x, projY(bx1, by0, dseg.z1),
              p11x, projY(bx1, by1, dseg.z1),
              p01x, projY(bx0, by1, dseg.z1)
            ];
            drawPoly(ctx, qT);
            ctx.fillStyle = rgbCss(dseg.rgb);
            ctx.fill();
            ctx.stroke();
          }
        }

        /* Full-height hit-test polygons (top + visible X + visible Y) */
        var topZ = drawSegs[drawSegs.length - 1].z1;
        var hitQuads = [];
        var hTop = [
          p00x, projY(bx0, by0, topZ),
          p10x, projY(bx1, by0, topZ),
          p11x, projY(bx1, by1, topZ),
          p01x, projY(bx0, by1, topZ)
        ];
        hitQuads.push(hTop);
        var minX = Math.min(hTop[0], hTop[2], hTop[4], hTop[6]);
        var maxX = Math.max(hTop[0], hTop[2], hTop[4], hTop[6]);
        var minY = Math.min(hTop[1], hTop[3], hTop[5], hTop[7]);
        var maxY = Math.max(hTop[1], hTop[3], hTop[5], hTop[7]);

        if (xFaceVis) {
          var hX = [
            xA0, projY(xVis, by0, 0),
            xA1, projY(xVis, by1, 0),
            xA1, projY(xVis, by1, topZ),
            xA0, projY(xVis, by0, topZ)
          ];
          hitQuads.push(hX);
          maxY = Math.max(maxY, hX[1], hX[3]);
        }
        if (yFaceVis) {
          var hY = [
            yA0, projY(bx0, yVis, 0),
            yA1, projY(bx1, yVis, 0),
            yA1, projY(bx1, yVis, topZ),
            yA0, projY(bx0, yVis, topZ)
          ];
          hitQuads.push(hY);
          maxY = Math.max(maxY, hY[1], hY[3]);
        }

        hitItems.push({
          cellIdx: cIdx,
          minX: minX,
          maxX: maxX,
          minY: minY,
          maxY: maxY,
          quads: hitQuads
        });

        /* Crisp in-place selection rim */
        if (isPinned || isHovered) {
          ctx.save();
          ctx.strokeStyle = isPinned ? theme.pinRim : theme.hoverRim;
          ctx.lineWidth = 2.1;
          drawPoly(ctx, hTop);
          ctx.stroke();
          ctx.beginPath();
          ctx.moveTo(projX(xVis, yVis), projY(xVis, yVis, 0));
          ctx.lineTo(projX(xVis, yVis), projY(xVis, yVis, topZ));
          ctx.stroke();
          ctx.restore();
          highlightPost.push({
            quad: hTop,
            isPinned: isPinned,
            cx: projX(xc, yc),
            cy: projY(xc, yc, topZ)
          });
        }
      }
    }

    /* 8. Subtle Post-Pass Beacon so matching bin is ALWAYS spot-able across both panels */
    for (var hp = 0; hp < highlightPost.length; hp++) {
      var hpi = highlightPost[hp];
      ctx.save();
      ctx.strokeStyle = hpi.isPinned ? theme.pinRim : theme.hoverRim;
      ctx.lineWidth = 1.6;
      ctx.setLineDash([4, 3]);
      drawPoly(ctx, hpi.quad);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.beginPath();
      ctx.arc(hpi.cx, hpi.cy, 3.2, 0, Math.PI * 2);
      ctx.fillStyle = hpi.isPinned ? theme.pinRim : theme.hoverRim;
      ctx.fill();
      ctx.strokeStyle = theme.bg;
      ctx.lineWidth = 1.2;
      ctx.stroke();
      ctx.restore();
    }

    drawCanvasChrome(ctx, W, H, data, theme, panelKind, "3d", forExport, state);
    return hitItems;
  }

  function drawFloorAxisLabels(ctx, W, H, projX, projY, hx, hy, frontX, frontY, xAxis, yAxis, grid, theme, scale, forExport) {
    ctx.save();
    ctx.font = "500 10.5px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";

    function drawEdge(isXEdge) {
      var n = isXEdge ? grid.nx : grid.ny;
      var axis = isXEdge ? xAxis : yAxis;
      var labels = isXEdge ? grid.xLabels : grid.yLabels;
      var groups = isXEdge ? grid.xGroups : grid.yGroups;
      var groupLabels = isXEdge ? grid.xGroupLabels : grid.yGroupLabels;
      var title = isXEdge ? grid.xTitle : grid.yTitle;

      var xStart = isXEdge ? -hx : frontX;
      var yStart = isXEdge ? frontY : -hy;
      var xEnd = isXEdge ? hx : frontX;
      var yEnd = isXEdge ? frontY : hy;

      var sx0 = projX(xStart, yStart), sy0 = projY(xStart, yStart, 0);
      var sx1 = projX(xEnd, yEnd), sy1 = projY(xEnd, yEnd, 0);
      var edgeLen = Math.hypot(sx1 - sx0, sy1 - sy0);
      if (edgeLen < 24) return;

      /* Outward normal in screen space (pointing away from floor center (0,0,0)) */
      var midX = (sx0 + sx1) * 0.5;
      var midY = (sy0 + sy1) * 0.5;
      var cx0 = projX(0, 0), cy0 = projY(0, 0, 0);
      var ex = (sx1 - sx0) / edgeLen;
      var ey = (sy1 - sy0) / edgeLen;
      var nx1 = -ey, ny1 = ex;
      if (nx1 * (midX - cx0) + ny1 * (midY - cy0) < 0) {
        nx1 = -nx1;
        ny1 = -ny1;
      }

      var align = Math.abs(nx1) < 0.25 ? "center" : (nx1 > 0 ? "left" : "right");
      var baseline = ny1 > 0.35 ? "top" : (ny1 < -0.35 ? "bottom" : "middle");

      /* Label group milestones whenever multiple cells share each Columns (X) block */
      var useMilestones = false;
      var milestoneItems = [];
      if (groupLabels && groupLabels.length === n) {
        var seenG = {};
        for (var gi = 0; gi < n; gi++) {
          if (groupLabels[gi] && !seenG[groups[gi]]) {
            seenG[groups[gi]] = true;
            milestoneItems.push({ idx: gi, text: groupLabels[gi] });
          }
        }
        if (n > milestoneItems.length && milestoneItems.length >= 2 && milestoneItems.length <= 14) {
          useMilestones = true;
        }
      }

      ctx.strokeStyle = theme.axis;
      ctx.fillStyle = theme.tickText;
      ctx.lineWidth = 0.9;
      ctx.textAlign = align;
      ctx.textBaseline = baseline;

      var itemsToDraw = [];
      if (useMilestones) {
        for (var m = 0; m < milestoneItems.length; m++) {
          var mi = milestoneItems[m];
          /* Center milestone on its group span */
          var gEnd = mi.idx;
          while (gEnd + 1 < n && groups[gEnd + 1] === groups[mi.idx]) gEnd++;
          var pos = axis.reversed
            ? (axis.edges1[mi.idx] + axis.edges0[gEnd]) * 0.5
            : (axis.edges0[mi.idx] + axis.edges1[gEnd]) * 0.5;
          itemsToDraw.push({ pos: pos, text: mi.text });
        }
      } else {
        for (var k = 0; k < n; k++) {
          itemsToDraw.push({ pos: axis.centers[k], text: labels[k] });
        }
      }

      var minSep = 34;
      var lastPx = -1e9;
      var lastPy = -1e9;
      var maxLblW = 0;
      for (var d = 0; d < itemsToDraw.length; d++) {
        var it = itemsToDraw[d];
        var wx = isXEdge ? it.pos : frontX;
        var wy = isXEdge ? frontY : it.pos;
        var px = projX(wx, wy);
        var py = projY(wx, wy, 0);
        if (Math.hypot(px - lastPx, py - lastPy) < minSep && itemsToDraw.length > 4) continue;
        lastPx = px;
        lastPy = py;

        ctx.beginPath();
        ctx.moveTo(px, py);
        ctx.lineTo(px + nx1 * 5, py + ny1 * 5);
        ctx.stroke();

        var lbl = String(it.text || "");
        if (lbl.length > 16) lbl = lbl.slice(0, 15) + "\u2026";
        var tw = ctx.measureText(lbl).width;
        if (tw > maxLblW) maxLblW = tw;
        ctx.fillText(lbl, px + nx1 * 8, py + ny1 * 8);
      }

      /* Axis Title aligned cleanly parallel to the floor edge with exact tick & bottom-footnote clearance */
      if (title) {
        var ang = Math.atan2(sy1 - sy0, sx1 - sx0);
        if (ang > Math.PI * 0.5) ang -= Math.PI;
        else if (ang < -Math.PI * 0.5) ang += Math.PI;
        ctx.save();
        ctx.font = "600 10.5px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
        var titleW = ctx.measureText(title).width;
        var halfTitleW = Math.abs(Math.cos(ang)) * (titleW * 0.5) + 6;
        var halfTitleH = Math.abs(Math.sin(ang)) * (titleW * 0.5) + 6;
        var horizProj = Math.abs(nx1) > 0.25 ? maxLblW * Math.abs(nx1) * 0.88 : 0;
        var vertProj = 12 * Math.abs(ny1);
        var maxDist = W < 480 ? 48 : 60;
        var titleDist = clamp(10 + horizProj + vertProj + 10, 26, maxDist);
        var minTy = 36 + halfTitleH;
        var maxTy = Math.max(minTy, H - (forExport ? 10 : 23) - halfTitleH);
        var tx = clamp(midX + nx1 * titleDist, 8 + halfTitleW, Math.max(8 + halfTitleW, W - 8 - halfTitleW));
        var ty = clamp(midY + ny1 * titleDist, minTy, maxTy);
        ctx.translate(tx, ty);
        ctx.rotate(ang);
        ctx.fillStyle = theme.axisTitle;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(title, 0, 0);
        ctx.restore();
      }
    }

    drawEdge(true);
    drawEdge(false);
    ctx.restore();
  }

  /* ── Canvas2D Synchronized 2D Matrix Renderer ───────────────────────────── */
  function render2DPanel(ctx, W, H, grid, panelKind, zScale, theme, state, data, forExport) {
    ctx.clearRect(0, 0, W, H);
    ctx.fillStyle = theme.bg;
    ctx.fillRect(0, 0, W, H);

    var hitItems = [];
    if (grid.nx === 0 || grid.ny === 0) {
      ctx.fillStyle = theme.emptyText;
      ctx.font = "500 13px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText("No bins in active slice.", W * 0.5, H * 0.5);
      drawCanvasChrome(ctx, W, H, data, theme, panelKind, "2d", forExport, state);
      return hitItems;
    }

    var padL = Math.min(118, Math.max(58, W * 0.16));
    var padR = 66;
    var padT = 50;
    var padB = 72;
    var plotW = Math.max(80, W - padL - padR);
    var plotH = Math.max(80, H - padT - padB);

    /* Compute guttered X and Y pixel boxes */
    function buildPxSlots(n, start, span, groups, maxG) {
      var nG = 0;
      for (var i = 1; i < n; i++) {
        if (groups && groups[i] !== groups[i - 1]) nG++;
      }
      var g = nG > 0 && nG < n ? Math.min(maxG, (span * 0.10) / nG) : 0;
      var sz = (span - nG * g) / n;
      var x0 = new Array(n);
      var cur = start;
      for (var k = 0; k < n; k++) {
        if (k > 0 && groups && groups[k] !== groups[k - 1]) cur += g;
        x0[k] = cur;
        cur += sz;
      }
      return { pos: x0, size: sz };
    }

    var sx = buildPxSlots(grid.nx, padL, plotW, grid.xGroups, 5);
    var sy = buildPxSlots(grid.ny, padT, plotH, grid.yGroups, 6);

    var sigColorHex = state.activeSignal ? state.activeSignal.color : "#D94E28";
    var ramp;
    var cbTag = "";
    if (panelKind === "sig") {
      ramp = signalColorSpec(sigColorHex, theme.isDark).heatStops;
    } else if (grid.hasHoverHighlight && state.hoverCompKey) {
      var comps = activePartitionList(data, state.bkgPartition);
      var hovComp = null;
      for (var hc = 0; hc < comps.length; hc++) {
        if (comps[hc].key === state.hoverCompKey) { hovComp = comps[hc]; break; }
      }
      if (hovComp) {
        ramp = signalColorSpec(hovComp.color, theme.isDark).heatStops;
        cbTag = hovComp.label;
      } else {
        ramp = MATRIX_RAMPS[theme.isDark ? "bkg_dark" : "bkg_light"];
      }
    } else {
      ramp = MATRIX_RAMPS[theme.isDark ? "bkg_dark" : "bkg_light"];
    }

    var showNums = sx.size >= 34 && sy.size >= 18;
    var hoverIdx = state.hoverCellIdx;
    var pinIdx = state.pinnedCellIdx;

    for (var iy = 0; iy < grid.ny; iy++) {
      /* Draw Y=0 at bottom or top? Top-down natural table reading puts row 0 (OS_ee) at top! */
      var py = sy.pos[iy];
      for (var ix = 0; ix < grid.nx; ix++) {
        var cIdx = iy * grid.nx + ix;
        var cell = grid.cells[cIdx];
        var px = sx.pos[ix];
        if (!cell) {
          ctx.fillStyle = theme.floor;
          ctx.fillRect(px, py, sx.size, sy.size);
          continue;
        }

        var val = panelKind === "sig" ? cell.sig_plot : (grid.hasHoverHighlight ? cell.sel_bkg : cell.vis_bkg);
        var isZeroRawHm = state.qtyMode === "raw" && panelKind === "bkg" && cell.is_zero_raw_bkg;
        var norm = zScale.map(val);
        if (isZeroRawHm) {
          ctx.fillStyle = theme.isDark ? "rgba(239, 68, 68, 0.28)" : "#fee2e2";
          ctx.fillRect(px, py, sx.size, sy.size);
          ctx.strokeStyle = theme.isDark ? "#f87171" : "#dc2626";
          ctx.lineWidth = 1.1;
          ctx.strokeRect(px + 0.5, py + 0.5, sx.size - 1, sy.size - 1);
          if (sx.size >= 14 && sy.size >= 13) {
            ctx.fillStyle = theme.isDark ? "#fca5a5" : "#b91c1c";
            ctx.font = "700 10px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.fillText("0", px + sx.size * 0.5, py + sy.size * 0.5);
          }
        } else {
          var rgb = val <= 1e-12
            ? (theme.isDark ? [24, 34, 52] : [248, 250, 252])
            : sampleRamp(ramp, 0.08 + 0.92 * norm);

          ctx.fillStyle = rgbCss(rgb);
          ctx.fillRect(px, py, sx.size, sy.size);

          ctx.strokeStyle = theme.isDark ? "rgba(10,16,28,0.65)" : "rgba(255,255,255,0.75)";
          ctx.lineWidth = sx.size >= 10 ? 0.9 : 0.4;
          ctx.strokeRect(px + 0.25, py + 0.25, sx.size - 0.5, sy.size - 0.5);

          if (showNums && val > 1e-9) {
            ctx.fillStyle = isDarkRgb(rgb) ? "#f8fafc" : "#0f172a";
            ctx.font = "600 10px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.fillText(state.qtyMode === "raw" ? fmtInt(val) : fmtCellNum(val), px + sx.size * 0.5, py + sy.size * 0.5);
          }
        }

        hitItems.push({
          cellIdx: cIdx,
          rect: true,
          minX: px,
          maxX: px + sx.size,
          minY: py,
          maxY: py + sy.size
        });
      }
    }

    /* Highlight hovered & pinned cells crisply on top */
    var hiList = [];
    if (hoverIdx >= 0 && grid.cells[hoverIdx]) hiList.push({ idx: hoverIdx, pin: false });
    if (pinIdx >= 0 && grid.cells[pinIdx]) hiList.push({ idx: pinIdx, pin: true });
    for (var hi = 0; hi < hiList.length; hi++) {
      var hCell = grid.cells[hiList[hi].idx];
      var hx0 = sx.pos[hCell.ix];
      var hy0 = sy.pos[hCell.iy];
      ctx.save();
      ctx.strokeStyle = hiList[hi].pin ? theme.pinRim : theme.hoverRim;
      ctx.lineWidth = 2.4;
      ctx.strokeRect(hx0 + 1, hy0 + 1, sx.size - 2, sy.size - 2);
      ctx.restore();
    }

    /* Outer plot border */
    ctx.strokeStyle = theme.axis;
    ctx.lineWidth = 1.0;
    ctx.strokeRect(padL, padT, plotW, plotH);

    /* Y-Axis Labels */
    ctx.save();
    ctx.fillStyle = theme.tickText;
    ctx.font = "500 10.5px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    var lastY = -1e9;
    for (var yl = 0; yl < grid.ny; yl++) {
      var yc = sy.pos[yl] + sy.size * 0.5;
      if (yc - lastY < 13 && grid.ny > 6) continue;
      lastY = yc;
      var yTxt = String(grid.yLabels[yl] || "");
      if (yTxt.length > 15) yTxt = yTxt.slice(0, 14) + "\u2026";
      ctx.fillText(yTxt, padL - 7, yc);
    }

    /* X-Axis Labels (milestone-aware for grouped 1-to-1 columns) */
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    var hmMilestones = [];
    if (grid.xGroupLabels && grid.xGroupLabels.length === grid.nx) {
      var seenHm = {};
      for (var xm0 = 0; xm0 < grid.nx; xm0++) {
        if (grid.xGroupLabels[xm0] && !seenHm[grid.xGroups[xm0]]) {
          seenHm[grid.xGroups[xm0]] = true;
          hmMilestones.push({ idx: xm0, text: grid.xGroupLabels[xm0] });
        }
      }
    }
    var useMile = grid.nx > hmMilestones.length && hmMilestones.length >= 2 && hmMilestones.length <= 14;
    if (useMile) {
      for (var hm = 0; hm < hmMilestones.length; hm++) {
        var hmi = hmMilestones[hm];
        var gEnd2 = hmi.idx;
        while (gEnd2 + 1 < grid.nx && grid.xGroups[gEnd2 + 1] === grid.xGroups[hmi.idx]) gEnd2++;
        var xMid = (sx.pos[hmi.idx] + sx.pos[gEnd2] + sx.size) * 0.5;
        ctx.fillText(hmi.text, xMid, padT + plotH + 7);
      }
    } else {
      var lastX = -1e9;
      for (var xl = 0; xl < grid.nx; xl++) {
        var xc = sx.pos[xl] + sx.size * 0.5;
        if (xc - lastX < 40 && grid.nx > 6) continue;
        lastX = xc;
        var xTxt = String(grid.xLabels[xl] || "");
        if (xTxt.length > 10) xTxt = xTxt.slice(0, 9) + "\u2026";
        ctx.fillText(xTxt, xc, padT + plotH + 7);
      }
    }

    /* X Title (well clear of inside-canvas bottom hint line) */
    if (grid.xTitle) {
      ctx.fillStyle = theme.axisTitle;
      ctx.font = "600 10.5px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
      ctx.textAlign = "center";
      ctx.textBaseline = "bottom";
      ctx.fillText(grid.xTitle, padL + plotW * 0.5, H - 24);
    }

    /* Vertical Colorbar */
    var cbX = padL + plotW + 12;
    var cbW = 12;
    var cbY = padT;
    var cbH = plotH;
    var cbHeading = cbTag || qtyAxisTitle(state.qtyMode, panelKind, zScale.logZ);
    if (cbHeading) {
      ctx.fillStyle = theme.axisTitle;
      ctx.font = "600 9.5px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
      ctx.textAlign = "right";
      ctx.textBaseline = "bottom";
      var shortTag = cbHeading.length > 15 ? cbHeading.slice(0, 14) + "\u2026" : cbHeading;
      ctx.fillText(shortTag, W - 10, cbY - 7);
    }
    var steps = Math.max(32, Math.round(cbH / 2));
    for (var cs = 0; cs < steps; cs++) {
      var frac = 1 - cs / (steps - 1);
      var col = sampleRamp(ramp, 0.08 + 0.92 * frac);
      ctx.fillStyle = rgbCss(col);
      ctx.fillRect(cbX, cbY + (cs / steps) * cbH, cbW, cbH / steps + 1);
    }
    ctx.strokeStyle = theme.axis;
    ctx.lineWidth = 0.85;
    ctx.strokeRect(cbX, cbY, cbW, cbH);

    ctx.fillStyle = theme.tickText;
    ctx.font = "500 10px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
    ctx.textAlign = "left";
    ctx.textBaseline = "middle";
    var lastCbY = Infinity;
    for (var cti = 0; cti < zScale.ticks.length; cti++) {
      var tv = zScale.ticks[cti];
      var ty = cbY + cbH * (1 - zScale.map(tv));
      if (Math.abs(lastCbY - ty) < 14) continue;
      lastCbY = ty;
      ctx.beginPath();
      ctx.moveTo(cbX + cbW, ty);
      ctx.lineTo(cbX + cbW + 3, ty);
      ctx.stroke();
      ctx.fillText(fmtTick(tv), cbX + cbW + 5, ty);
    }
    ctx.restore();
    drawCanvasChrome(ctx, W, H, data, theme, panelKind, "2d", forExport, state);

    return hitItems;
  }

  /* ── CMS-Style 1D In-Bin Kinematic Distributions Engine ─────────────────── */
  var BKG_HIST_DASHES = [
    [],
    [8, 4],
    [8, 3, 2, 3],
    [2, 3],
    [12, 3]
  ];

  var SUP_DIGITS = {
    "0": "\u2070", "1": "\u00b9", "2": "\u00b2", "3": "\u00b3", "4": "\u2074",
    "5": "\u2075", "6": "\u2076", "7": "\u2077", "8": "\u2078", "9": "\u2079", "-": "\u207b"
  };

  function toSuperscript(n) {
    var s = String(n);
    var out = "";
    for (var i = 0; i < s.length; i++) out += SUP_DIGITS[s[i]] || s[i];
    return out;
  }

  function fmtLogDecade(exp) {
    if (exp === 0) return "1";
    if (exp === 1) return "10";
    return "10" + toSuperscript(exp);
  }

  function fmtEdgeNum(v) {
    if (!isFinite(v)) return "";
    if (Math.abs(v) < 1e-9) return "0";
    if (Math.abs(v - Math.round(v)) < 1e-6) return String(Math.round(v));
    return Number(v.toFixed(2)).toString();
  }

  function fmtHistStat(v) {
    if (!isFinite(v) || Math.abs(v) < 1e-9) return "0.0";
    var av = Math.abs(v);
    if (av < 0.05) return v.toFixed(2);
    if (av < 100) return v.toFixed(1);
    return Math.round(v).toLocaleString("en-US");
  }

  function shortHistLabel(label, maxLen) {
    var s = String(label || "");
    var lim = maxLen || 13;
    if (s.length <= lim) return s;
    return s.slice(0, lim - 1) + "\u2026";
  }

  function bsearchU16(arr, lo, hi, target) {
    var l = lo;
    var r = hi - 1;
    while (l <= r) {
      var mid = (l + r) >>> 1;
      var v = arr[mid];
      if (v === target) return mid;
      if (v < target) l = mid + 1;
      else r = mid - 1;
    }
    return -1;
  }

  function histCurveColor(hexColor, isDark) {
    var rgb = parseHex(hexColor, [78, 121, 167]);
    if (isDark) {
      var lum = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
      if (lum < 108) rgb = mixRgb(rgb, [255, 255, 255], 0.30);
    }
    return rgbCss(rgb);
  }

  function drawRoundedRectPath(ctx, x, y, w, h, r) {
    var rad = Math.min(r, w * 0.5, h * 0.5);
    ctx.beginPath();
    ctx.moveTo(x + rad, y);
    ctx.lineTo(x + w - rad, y);
    ctx.quadraticCurveTo(x + w, y, x + w, y + rad);
    ctx.lineTo(x + w, y + h - rad);
    ctx.quadraticCurveTo(x + w, y + h, x + w - rad, y + h);
    ctx.lineTo(x + rad, y + h);
    ctx.quadraticCurveTo(x, y + h, x, y + h - rad);
    ctx.lineTo(x, y + rad);
    ctx.quadraticCurveTo(x, y, x + rad, y);
    ctx.closePath();
  }

  function uniformBinWidth(edges) {
    if (!edges || edges.length < 2) return null;
    var w0 = edges[1] - edges[0];
    if (!(w0 > 0)) return null;
    for (var i = 2; i < edges.length; i++) {
      var wi = edges[i] - edges[i - 1];
      if (Math.abs(wi - w0) > Math.max(1e-5, Math.abs(w0) * 1e-4)) return null;
    }
    return w0;
  }

  function niceHistXTicks(xMin, xMax, plotW) {
    var span = xMax - xMin;
    if (!(span > 0)) return { majors: [xMin], minors: [] };
    var step;
    if (Math.abs(xMin + 2.5) < 1e-5 && Math.abs(xMax - 2.5) < 1e-5) {
      step = plotW >= 400 ? 0.5 : 1.0;
    } else if (xMin >= 0 && xMin <= 5 && Math.abs(xMax - 40) < 1e-5) {
      step = plotW >= 340 ? 5 : 10;
    } else {
      var target = Math.max(4, Math.min(9, Math.floor(plotW / 68)));
      var raw = span / target;
      var exp = Math.floor(Math.log10(raw));
      var mag = Math.pow(10, exp);
      var r = raw / mag;
      step = (r <= 1 ? 1 : r <= 2 ? 2 : r <= 2.5 ? 2.5 : r <= 5 ? 5 : 10) * mag;
    }
    var eps = step * 1e-5;
    var startK = Math.ceil((xMin - eps) / step);
    var endK = Math.floor((xMax + eps) / step);
    var majors = [];
    for (var k = startK; k <= endK; k++) {
      var v = Number((k * step).toPrecision(10));
      if (v >= xMin - eps && v <= xMax + eps) majors.push(v);
    }
    var minorStep = step / 4;
    var mStart = Math.ceil((xMin - eps) / minorStep);
    var mEnd = Math.floor((xMax + eps) / minorStep);
    var minors = [];
    for (var m = mStart; m <= mEnd; m++) {
      var mv = Number((m * minorStep).toPrecision(10));
      if (mv <= xMin + eps || mv >= xMax - eps) continue;
      if (Math.abs(mv / step - Math.round(mv / step)) < 1e-4) continue;
      minors.push(mv);
    }
    return { majors: majors, minors: minors };
  }

  function niceHistYTicksLinear(yTop) {
    var safeTop = isFinite(yTop) && yTop > 0 ? yTop : 1;
    var raw = safeTop / 5.2;
    var exp = Math.floor(Math.log10(raw));
    var mag = Math.pow(10, exp);
    var r = raw / mag;
    var step = (r <= 1 ? 1 : r <= 2 ? 2 : r <= 2.5 ? 2.5 : r <= 5 ? 5 : 10) * mag;
    var eps = step * 1e-5;
    var majors = [];
    for (var t = 0; t <= safeTop + eps; t += step) {
      var v = Number(t.toPrecision(10));
      if (v <= safeTop + eps) majors.push(v);
    }
    if (majors.length < 2) majors = [0, safeTop];
    var minorStep = step / 4;
    var minors = [];
    for (var m = 1; m * minorStep < safeTop - eps; m++) {
      var mv = m * minorStep;
      if (Math.abs(mv / step - Math.round(mv / step)) < 1e-4) continue;
      minors.push(mv);
    }
    return { majors: majors, minors: minors };
  }

  function niceHistYTicksLog(yMin, yTop) {
    var loExp = Math.floor(Math.log10(yMin));
    var hiExp = Math.ceil(Math.log10(yTop));
    var majors = [];
    var minors = [];
    for (var k = loExp; k <= hiExp; k++) {
      var base = Math.pow(10, k);
      if (base >= yMin * 0.9999 && base <= yTop * 1.0001) {
        majors.push({ val: base, exp: k });
      }
      for (var d = 2; d <= 9; d++) {
        var mv = d * base;
        if (mv > yMin * 1.0001 && mv < yTop * 0.9999) {
          minors.push(mv);
        }
      }
    }
    return { majors: majors, minors: minors };
  }

  function extractCellHists(decodedHists, cell, data, state, sigBuffers) {
    var vars = decodedHists.variables;
    var nVars = vars.length;
    var totalSlots = decodedHists.totalSlots;
    var perVar = new Array(nVars);
    for (var vi = 0; vi < nVars; vi++) {
      perVar[vi] = { curves: [] };
    }
    if (!cell || !cell.bins || cell.bins.length === 0) return perVar;

    var useFake = state.bkgPartition === "fake" && data.hasFakesPartition;
    var comps = activePartitionList(data, state.bkgPartition);
    var disabledKeys = state.disabledKeys || {};
    var enabledEras = state.enabledEras || [];

    /* 1. Extract enabled background curves across enabled eras & active partition */
    var compSlots = new Array(comps.length);
    for (var ci = 0; ci < comps.length; ci++) {
      compSlots[ci] = disabledKeys[comps[ci].key] ? null : new Float64Array(totalSlots);
    }

    var bkgOffsets = decodedHists.bkgOffsets;
    var bkgEra = decodedHists.bkgEra;
    var bkgPartComp = decodedHists.bkgPartComp;
    var bkgFlatHbin = decodedHists.bkgFlatHbin;
    var bkgVal = decodedHists.bkgVal;

    if (bkgOffsets.length > 1) {
      for (var bi = 0; bi < cell.bins.length; bi++) {
        var bIdx = cell.bins[bi].idx;
        if (bIdx < 0 || bIdx + 1 >= bkgOffsets.length) continue;
        var r0 = bkgOffsets[bIdx];
        var r1 = bkgOffsets[bIdx + 1];
        for (var r = r0; r < r1; r++) {
          var eraIdx = bkgEra[r];
          if (enabledEras.length > 0 && !enabledEras[eraIdx]) continue;
          var pc = bkgPartComp[r];
          var isFakeRec = (pc & 0x80) !== 0;
          if (isFakeRec !== useFake) continue;
          var cIdx = pc & 0x7f;
          var slotArr = cIdx < compSlots.length ? compSlots[cIdx] : null;
          if (!slotArr) continue;
          var fh = bkgFlatHbin[r];
          if (fh < totalSlots) slotArr[fh] += bkgVal[r];
        }
      }
    }

    for (var ci2 = 0; ci2 < comps.length; ci2++) {
      var sArr = compSlots[ci2];
      if (!sArr) continue;
      var comp = comps[ci2];
      var dash = BKG_HIST_DASHES[ci2 % BKG_HIST_DASHES.length];
      for (var vi2 = 0; vi2 < nVars; vi2++) {
        var v = vars[vi2];
        var so = v.slot_offset;
        var nb = v.nb;
        if (nb <= 0 || so + nb + 1 >= totalSlots) continue;
        var uf = sArr[so];
        var of = sArr[so + nb + 1];
        var counts = new Float64Array(nb);
        var tot = uf + of;
        for (var k = 0; k < nb; k++) {
          var cv = sArr[so + 1 + k];
          counts[k] = cv;
          tot += cv;
        }
        if (tot > 1e-9) {
          perVar[vi2].curves.push({
            kind: "bkg",
            key: comp.key,
            label: comp.label,
            shortLabel: shortHistLabel(comp.label, 12),
            color: comp.color,
            dash: dash,
            counts: counts,
            uf: uf,
            of: of,
            tot: tot,
            compIdx: ci2
          });
        }
      }
    }

    /* 2. Extract active signal curve via binary search on sigPairBins */
    var actSig = state.activeSignal;
    if (actSig && data.capabilities.has_signals && decodedHists.nSignals > 0 && decodedHists.sigOffsets.length > 1) {
      var sigIdx = actSig.sigIdx;
      if (sigIdx >= 0 && sigIdx + 1 < decodedHists.sigOffsets.length) {
        var p0 = decodedHists.sigOffsets[sigIdx];
        var p1 = decodedHists.sigOffsets[sigIdx + 1];
        if (p1 > p0) {
          var sigSlots = new Float64Array(totalSlots);
          var qSum = new Float64Array(nVars);
          var slotToVar = decodedHists.slotToVar;
          var sigPairBins = decodedHists.sigPairBins;
          var sigPairMult = decodedHists.sigPairMult;
          var sigPairOffsets = decodedHists.sigPairOffsets;
          var sigHbin = decodedHists.sigHbin;
          var sigQ = decodedHists.sigQ;

          for (var bs = 0; bs < cell.bins.length; bs++) {
            var bn = cell.bins[bs];
            var sYield = sigBuffers && sigBuffers.y ? sigBuffers.y[bn.idx] : getSigValue(bn, state.signalKey);
            if (!(sYield > 1e-12)) continue;
            var pairIdx = bsearchU16(sigPairBins, p0, p1, bn.idx);
            if (pairIdx < 0 || pairIdx + 1 >= sigPairOffsets.length) continue;
            var mult = sigPairMult[pairIdx] / 1000.0;
            var e0 = sigPairOffsets[pairIdx];
            var e1 = sigPairOffsets[pairIdx + 1];
            qSum.fill(0);
            for (var e = e0; e < e1; e++) {
              var fh0 = sigHbin[e];
              if (fh0 < totalSlots) {
                var vIdx0 = slotToVar[fh0];
                if (vIdx0 >= 0) qSum[vIdx0] += sigQ[e];
              }
            }
            var totalLeps = sYield * mult;
            for (var e2 = e0; e2 < e1; e2++) {
              var fh1 = sigHbin[e2];
              if (fh1 < totalSlots) {
                var vIdx1 = slotToVar[fh1];
                if (vIdx1 >= 0 && qSum[vIdx1] > 0) {
                  sigSlots[fh1] += totalLeps * (sigQ[e2] / qSum[vIdx1]);
                }
              }
            }
          }

          var sigFullLbl = (actSig.m_parent !== null && actSig.delta_m !== null)
            ? (actSig.model + " (" + actSig.m_parent + ", \u0394m=" + actSig.delta_m + ")")
            : actSig.label;
          var sigShortLbl = shortHistLabel(actSig.model || "Signal", 11);

          for (var vi3 = 0; vi3 < nVars; vi3++) {
            var v3 = vars[vi3];
            var so3 = v3.slot_offset;
            var nb3 = v3.nb;
            if (nb3 <= 0 || so3 + nb3 + 1 >= totalSlots) continue;
            var uf3 = sigSlots[so3];
            var of3 = sigSlots[so3 + nb3 + 1];
            var c3 = new Float64Array(nb3);
            var tot3 = uf3 + of3;
            for (var k3 = 0; k3 < nb3; k3++) {
              var cv3 = sigSlots[so3 + 1 + k3];
              c3[k3] = cv3;
              tot3 += cv3;
            }
            if (tot3 > 1e-9) {
              perVar[vi3].curves.push({
                kind: "sig",
                key: actSig.key,
                label: sigFullLbl,
                shortLabel: sigShortLbl,
                color: actSig.color || "#D94E28",
                dash: [],
                counts: c3,
                uf: uf3,
                of: of3,
                tot: tot3,
                compIdx: -1
              });
            }
          }
        }
      }
    }

    return perVar;
  }

  function render1DHistCanvas(ctx, W, H, varMeta, histData, cell, state, data, theme, isLoading, forExport) {
    var isDark = theme.isDark;
    var outerBg = isDark ? "#141e30" : "#ffffff";
    var plotBg = isDark ? "#0f172a" : "#ffffff";
    var frameCol = isDark ? "#cbd5e1" : "#111111";
    var textCol = isDark ? "#f1f5f9" : "#111111";
    var mutedCol = isDark ? "#94a3b8" : "#475569";
    var gridCol = isDark ? "rgba(148, 163, 184, 0.18)" : "rgba(0, 0, 0, 0.16)";
    var boxBg = isDark ? "rgba(15, 23, 42, 0.92)" : "rgba(255, 255, 255, 0.93)";
    var boxBorder = isDark ? "#3b5175" : "#bbbbbb";

    ctx.clearRect(0, 0, W, H);
    ctx.fillStyle = outerBg;
    ctx.fillRect(0, 0, W, H);

    var showSubLine = Boolean(forExport);
    var padL = 56;
    var padR = 14;
    var padT = showSubLine ? 44 : 23;
    var padB = 34;
    var plotL = padL;
    var plotT = padT;
    var plotW = Math.max(120, W - padL - padR);
    var plotH = Math.max(100, H - padT - padB);
    var plotR = plotL + plotW;
    var plotB = plotT + plotH;

    var edges = varMeta.edges;
    var nb = varMeta.nb;
    var xMin = nb > 0 ? edges[0] : 0;
    var xMax = nb > 0 ? edges[nb] : 1;
    var xSpan = (xMax - xMin) > 0 ? (xMax - xMin) : 1;

    function xPx(val) {
      return plotL + ((val - xMin) / xSpan) * plotW;
    }

    /* Flavor-aware axis labels & vlines (for KU bins when var is eta or pt) */
    var singleBin = (cell && cell.isSingle && cell.bins && cell.bins[0]) ? cell.bins[0] : null;
    var binName = singleBin ? singleBin.bin : "";
    var isEE = /(?:^|_)ee(?:_|$)/i.test(binName);
    var isMuMu = /(?:^|_)mumu(?:_|$)/i.test(binName);
    var lepSym = isEE ? "e\u00b1" : (isMuMu ? "\u03bc\u00b1" : null);

    var xTitle = varMeta.xlabel || varMeta.label || varMeta.key;
    var varShortTitle = varMeta.label || varMeta.key;
    if (lepSym && varMeta.key === "eta") {
      xTitle = lepSym + " \u03b7";
      varShortTitle = lepSym + " \u03b7";
    } else if (lepSym && varMeta.key === "pt") {
      xTitle = lepSym + " pT [GeV]";
      varShortTitle = lepSym + " pT";
    }

    var bw = uniformBinWidth(edges);
    var unitPart = varMeta.ylabel_unit ? (" " + varMeta.ylabel_unit) : "";
    var yTitle;
    if (state.histNorm) {
      yTitle = "Normalized Fraction";
    } else if (lepSym) {
      yTitle = bw !== null
        ? ("Weighted " + lepSym + " / " + fmtEdgeNum(bw) + unitPart)
        : ("Weighted " + lepSym + " / bin");
    } else {
      yTitle = bw !== null
        ? ("Weighted entries / " + fmtEdgeNum(bw) + unitPart)
        : "Weighted entries / bin";
    }

    var vlines = (varMeta.vlines || []).filter(function (vl) {
      if (isMuMu) {
        if (/LPE|Std\s*e|e[\u00b1+-]|ECAL/i.test(vl.label)) return false;
        if (varMeta.key === "eta" && (Math.abs(Math.abs(vl.x) - 1.4442) < 0.01 || Math.abs(Math.abs(vl.x) - 1.566) < 0.01)) return false;
      }
      return vl.x > xMin && vl.x < xMax;
    });

    /* Subtitle (exported standalone PNGs only; live view already shows bin boundaries right above!) */
    var fontFamily = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
    ctx.save();
    if (showSubLine && cell) {
      var shortParts = [];
      if (singleBin) {
        if (singleBin.region !== "All") shortParts.push(singleBin.region);
        if (singleBin.tier !== "All") shortParts.push(singleBin.tier);
        if (singleBin.category !== "All" && singleBin.category !== "all") {
          shortParts.push(prettyCategory(singleBin.category, data.capabilities.sideband_short));
        }
        if (singleBin.PTISR !== "all") shortParts.push("pT " + singleBin.PTISR);
        if (singleBin.RISR !== "all") shortParts.push("R " + singleBin.RISR);
        if (singleBin.Mperp !== "all") shortParts.push("M\u22a5 " + singleBin.Mperp);
      }
      var binBrief = shortParts.length > 0 ? shortParts.join(" \u00b7 ") : (cell.displayTitle || binName);
      var subTxt = varShortTitle + " \u2014 " + binBrief;
      ctx.font = "500 11px " + fontFamily;
      ctx.fillStyle = mutedCol;
      ctx.textAlign = "center";
      ctx.textBaseline = "top";
      var maxSubW = plotW;
      if (ctx.measureText(subTxt).width > maxSubW) {
        while (subTxt.length > 8 && ctx.measureText(subTxt + "\u2026").width > maxSubW) {
          subTxt = subTxt.slice(0, -1);
        }
        subTxt += "\u2026";
      }
      ctx.fillText(subTxt, plotL + plotW * 0.5, 5);
    }

    /* Flush-above-spine CMS bold + italic rest (left) & lumi (right) */
    var cmsY = plotT - 6;
    if (data.cms_label) {
      var cmsParts = data.cms_label.trim().split(/\s+/);
      var firstW = cmsParts[0] || "";
      var restW = cmsParts.slice(1).join(" ");
      ctx.textAlign = "left";
      ctx.textBaseline = "alphabetic";
      ctx.fillStyle = textCol;
      ctx.font = "700 14px " + fontFamily;
      ctx.fillText(firstW, plotL, cmsY);
      if (restW) {
        var fw = ctx.measureText(firstW + " ").width;
        ctx.font = "italic 500 12px " + fontFamily;
        ctx.fillStyle = mutedCol;
        ctx.fillText(restW, plotL + fw, cmsY);
      }
    }
    if (state.activeLumiLabel) {
      ctx.textAlign = "right";
      ctx.textBaseline = "alphabetic";
      ctx.font = "500 11.5px " + fontFamily;
      ctx.fillStyle = textCol;
      ctx.fillText(state.activeLumiLabel, plotR, cmsY);
    }
    ctx.restore();

    /* Plot interior background */
    ctx.fillStyle = plotBg;
    ctx.fillRect(plotL, plotT, plotW, plotH);

    /* Compute Y range & prepare plotted curve arrays */
    var curves = (histData && histData.curves) ? histData.curves : [];
    var isLog = Boolean(state.histLogY);
    var isNorm = Boolean(state.histNorm);
    var plotted = [];
    var yMaxData = 0;
    var yMinPos = Infinity;

    for (var ci = 0; ci < curves.length; ci++) {
      var c = curves[ci];
      var denom = isNorm ? c.tot : 1.0;
      var vals = new Float64Array(nb);
      for (var k = 0; k < nb; k++) {
        var yv = denom > 0 ? (c.counts[k] / denom) : 0;
        vals[k] = yv;
        if (yv > yMaxData) yMaxData = yv;
        if (yv > 1e-12 && yv < yMinPos) yMinPos = yv;
      }
      plotted.push({ curve: c, vals: vals });
    }

    /* Count legend rows to guarantee clean headroom below both corner boxes */
    var uniqueVlines = [];
    var seenVl = {};
    for (var vi = 0; vi < vlines.length; vi++) {
      var vlLbl = vlines[vi].label;
      if (vlLbl && !seenVl[vlLbl]) {
        seenVl[vlLbl] = true;
        uniqueVlines.push(vlines[vi]);
      }
    }
    var showUF = Boolean(state.histShowUF);
    var showOF = Boolean(state.histShowOF);
    var showFlowBox = showUF || showOF;
    var nLegRows = plotted.length + uniqueVlines.length;
    var nUfRows = (showFlowBox && plotted.length > 0) ? (plotted.length + 1) : 0;
    var estBoxH = Math.max(nLegRows * 14 + 12, nUfRows * 13 + 12);
    var boxFrac = clamp((estBoxH + 14) / plotH, 0.16, 0.50);
    var linHeadroom = Math.max(1.62, 1 / Math.max(0.46, 1 - boxFrac));

    var yMin = 0;
    var yTop = 1;
    if (isLog) {
      var safeMax = yMaxData > 1e-12 ? yMaxData : 1.0;
      var safeMinPos = isFinite(yMinPos) ? yMinPos : (safeMax * 1e-3);
      yMin = Math.max(Math.min(safeMinPos * 0.35, safeMax * 0.08), safeMax * 1e-4);
      var logSpanNeeded = Math.max(1.8, Math.log10(safeMax / yMin) * (boxFrac / Math.max(0.45, 1 - boxFrac)));
      yTop = safeMax * Math.pow(10, Math.min(2.6, logSpanNeeded));
    } else {
      yMin = 0;
      yTop = yMaxData > 1e-12 ? (yMaxData * linHeadroom) : (isNorm ? 1.0 : 1.0);
    }

    var logMin = isLog ? Math.log10(yMin) : 0;
    var logSpan = isLog ? Math.max(1e-6, Math.log10(yTop) - logMin) : 1;

    function yPx(v) {
      if (isLog) {
        if (!(v > 0)) return plotB + 6;
        var f = (Math.log10(v) - logMin) / logSpan;
        return plotB - f * plotH;
      }
      return plotB - (v / yTop) * plotH;
    }

    var xTicks = niceHistXTicks(xMin, xMax, plotW);
    var yTicksLin = !isLog ? niceHistYTicksLinear(yTop) : null;
    var yTicksLog = isLog ? niceHistYTicksLog(yMin, yTop) : null;

    /* Clipped interior: subtle dashed grid + vertical cut lines + stepped curves */
    ctx.save();
    ctx.beginPath();
    ctx.rect(plotL, plotT, plotW, plotH);
    ctx.clip();

    /* Subtle dashed grid aligned to major ticks */
    ctx.strokeStyle = gridCol;
    ctx.lineWidth = 0.8;
    ctx.setLineDash([4, 4]);
    ctx.beginPath();
    for (var gx = 0; gx < xTicks.majors.length; gx++) {
      var xv = xTicks.majors[gx];
      if (xv <= xMin + 1e-9 || xv >= xMax - 1e-9) continue;
      var xx = Math.round(xPx(xv)) + 0.5;
      ctx.moveTo(xx, plotT);
      ctx.lineTo(xx, plotB);
    }
    if (!isLog) {
      for (var gy = 0; gy < yTicksLin.majors.length; gy++) {
        var yv0 = yTicksLin.majors[gy];
        if (yv0 <= 1e-12) continue;
        var yy0 = Math.round(yPx(yv0)) + 0.5;
        if (yy0 > plotT + 1 && yy0 < plotB - 1) {
          ctx.moveTo(plotL, yy0);
          ctx.lineTo(plotR, yy0);
        }
      }
    } else {
      for (var gyl = 0; gyl < yTicksLog.majors.length; gyl++) {
        var yyl = Math.round(yPx(yTicksLog.majors[gyl].val)) + 0.5;
        if (yyl > plotT + 1 && yyl < plotB - 1) {
          ctx.moveTo(plotL, yyl);
          ctx.lineTo(plotR, yyl);
        }
      }
    }
    ctx.stroke();
    ctx.setLineDash([]);

    /* Vertical dotted cut lines (vlines) */
    for (var vi2 = 0; vi2 < vlines.length; vi2++) {
      var vl = vlines[vi2];
      var vx = Math.round(xPx(vl.x)) + 0.5;
      ctx.save();
      ctx.strokeStyle = histCurveColor(vl.color || "#555555", isDark);
      ctx.lineWidth = 1.7;
      ctx.setLineDash([2, 3.5]);
      ctx.beginPath();
      ctx.moveTo(vx, plotT);
      ctx.lineTo(vx, plotB);
      ctx.stroke();
      ctx.restore();
    }

    /* Stepped histogram curves (bkg first with hover-chip highlight, active signal solid on top) */
    var activeHoverKey = (state.hoverCompKey && !(state.disabledKeys && state.disabledKeys[state.hoverCompKey]))
      ? state.hoverCompKey
      : null;

    var bkgNormal = [];
    var bkgHovered = [];
    var sigList = [];
    for (var pi = 0; pi < plotted.length; pi++) {
      var item = plotted[pi];
      if (item.curve.kind === "sig") sigList.push(item);
      else if (activeHoverKey && item.curve.key === activeHoverKey) bkgHovered.push(item);
      else bkgNormal.push(item);
    }

    function drawStairsCurve(item, lw, alpha) {
      var c = item.curve;
      var vals = item.vals;
      if (nb <= 0) return;
      ctx.save();
      ctx.strokeStyle = c.kind === "sig"
        ? rgbCss(signalColorSpec(c.color, isDark).accent)
        : histCurveColor(c.color, isDark);
      ctx.lineWidth = lw;
      ctx.lineJoin = "miter";
      ctx.lineCap = "butt";
      ctx.globalAlpha = alpha;
      ctx.setLineDash(c.dash || []);
      ctx.beginPath();
      var x0 = xPx(edges[0]);
      var y0 = yPx(vals[0]);
      ctx.moveTo(x0, y0);
      for (var k = 0; k < nb; k++) {
        var xR = xPx(edges[k + 1]);
        var yK = yPx(vals[k]);
        if (k > 0) ctx.lineTo(xPx(edges[k]), yK);
        ctx.lineTo(xR, yK);
      }
      ctx.stroke();
      ctx.restore();
    }

    for (var b0 = 0; b0 < bkgNormal.length; b0++) {
      drawStairsCurve(bkgNormal[b0], activeHoverKey ? 1.9 : 2.2, activeHoverKey ? 0.22 : 1.0);
    }
    for (var b1 = 0; b1 < bkgHovered.length; b1++) {
      drawStairsCurve(bkgHovered[b1], 2.8, 1.0);
    }
    for (var s0 = 0; s0 < sigList.length; s0++) {
      drawStairsCurve(sigList[s0], 2.4, 1.0);
    }

    /* Empty / loading centered message */
    if (!cell || plotted.length === 0) {
      ctx.fillStyle = mutedCol;
      ctx.font = "500 12px " + fontFamily;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      var emptyMsg = isLoading
        ? "Loading distributions\u2026"
        : (!cell
          ? "Hover or click any bin to inspect distributions"
          : (state.noHistsForVariant
            ? ("No 1D distributions for " + state.noHistsForVariant)
            : "No entries in active slice / eras"));
      ctx.fillText(emptyMsg, plotL + plotW * 0.5, plotT + plotH * 0.5);
    }

    /* Upper-left Legend Box & Upper-right UF/OF Box (only when cell has curves!) */
    if (cell && plotted.length > 0) {
      var boxPadX = 7;
      var boxPadY = 5;
      var lineH = 14;

      /* Build legend rows (bkg curves + signal + unique vlines) */
      var legRows = [];
      for (var li = 0; li < plotted.length; li++) {
        var lc = plotted[li].curve;
        var isHovLeg = activeHoverKey && lc.kind === "bkg" && lc.key === activeHoverKey;
        var isDimLeg = activeHoverKey && lc.kind === "bkg" && lc.key !== activeHoverKey;
        legRows.push({
          color: lc.kind === "sig" ? rgbCss(signalColorSpec(lc.color, isDark).accent) : histCurveColor(lc.color, isDark),
          dash: lc.dash || [],
          lw: lc.kind === "sig" ? 2.4 : (isHovLeg ? 2.6 : 2.0),
          text: lc.label + " (\u03a3=" + fmtYield(lc.tot) + ")",
          alpha: isDimLeg ? 0.36 : 1.0,
          bold: Boolean(isHovLeg || lc.kind === "sig")
        });
      }
      for (var lv = 0; lv < uniqueVlines.length; lv++) {
        legRows.push({
          color: histCurveColor(uniqueVlines[lv].color || "#555555", isDark),
          dash: [2, 3.5],
          lw: 1.7,
          text: uniqueVlines[lv].label,
          alpha: 0.9,
          bold: false
        });
      }

      /* Build UF/OF lines only for enabled flow toggles */
      var ufHeader = "";
      var ufRows = [];
      var ufBoxW = 0;
      var ufLineH = 12.8;
      var ufBoxH = 0;
      if (showFlowBox) {
        if (showUF && showOF) {
          ufHeader = "UF (<" + fmtEdgeNum(xMin) + ") / OF (\u2265" + fmtEdgeNum(xMax) + unitPart + ")";
        } else if (showUF) {
          ufHeader = "Underflow (<" + fmtEdgeNum(xMin) + unitPart + ")";
        } else {
          ufHeader = "Overflow (\u2265" + fmtEdgeNum(xMax) + unitPart + ")";
        }
        for (var ui = 0; ui < plotted.length; ui++) {
          var uc = plotted[ui].curve;
          var ufPct = uc.tot > 1e-12 ? (100 * uc.uf / uc.tot) : 0;
          var ofPct = uc.tot > 1e-12 ? (100 * uc.of / uc.tot) : 0;
          var isDimUf = activeHoverKey && uc.kind === "bkg" && uc.key !== activeHoverKey;
          var isHovUf = activeHoverKey && uc.kind === "bkg" && uc.key === activeHoverKey;
          var flowTxt;
          if (showUF && showOF) {
            flowTxt = uc.shortLabel + ": UF " + fmtHistStat(uc.uf) + " (" + ufPct.toFixed(1) + "%), OF " + fmtHistStat(uc.of) + " (" + ofPct.toFixed(1) + "%)";
          } else if (showUF) {
            flowTxt = uc.shortLabel + ": " + fmtHistStat(uc.uf) + " (" + ufPct.toFixed(1) + "%)";
          } else {
            flowTxt = uc.shortLabel + ": " + fmtHistStat(uc.of) + " (" + ofPct.toFixed(1) + "%)";
          }
          ufRows.push({
            text: flowTxt,
            alpha: isDimUf ? 0.36 : 1.0,
            bold: Boolean(isHovUf)
          });
        }

        /* Measure flow box and guard against collision on narrow canvases */
        ctx.font = "600 9.4px " + fontFamily;
        var ufW = ctx.measureText(ufHeader).width;
        ctx.font = "500 9.2px " + fontFamily;
        for (var u2 = 0; u2 < ufRows.length; u2++) {
          var mw = ctx.measureText(ufRows[u2].text).width;
          if (mw > ufW) ufW = mw;
        }
        ufBoxW = Math.min(Math.ceil(ufW + boxPadX * 2 + 2), Math.floor(plotW * 0.50));
        ufBoxH = Math.round(boxPadY * 2 + (ufRows.length + 1) * ufLineH);
      }

      var maxLegBoxW = showFlowBox ? Math.max(120, plotW - ufBoxW - 22) : Math.max(140, plotW - 18);
      var swatchW = 19;
      var legTextW = 0;
      for (var l2 = 0; l2 < legRows.length; l2++) {
        ctx.font = (legRows[l2].bold ? "600 " : "500 ") + "9.8px " + fontFamily;
        var tw = ctx.measureText(legRows[l2].text).width;
        if (tw > legTextW) legTextW = tw;
      }
      var legBoxW = Math.min(Math.ceil(boxPadX * 2 + swatchW + 6 + legTextW + 2), maxLegBoxW);
      var legBoxH = Math.round(boxPadY * 2 + legRows.length * lineH);
      var availLegTxtW = Math.max(40, legBoxW - boxPadX * 2 - swatchW - 6);

      /* Draw upper-left Legend Box */
      var lx = plotL + 7;
      var ly = plotT + 7;
      ctx.save();
      drawRoundedRectPath(ctx, lx, ly, legBoxW, legBoxH, 4);
      ctx.fillStyle = boxBg;
      ctx.fill();
      ctx.strokeStyle = boxBorder;
      ctx.lineWidth = 1;
      ctx.stroke();

      for (var l3 = 0; l3 < legRows.length; l3++) {
        var lr = legRows[l3];
        var ry = ly + boxPadY + (l3 + 0.5) * lineH;
        ctx.save();
        ctx.globalAlpha = lr.alpha;
        ctx.strokeStyle = lr.color;
        ctx.lineWidth = lr.lw;
        ctx.setLineDash(lr.dash);
        ctx.beginPath();
        ctx.moveTo(lx + boxPadX, ry);
        ctx.lineTo(lx + boxPadX + swatchW, ry);
        ctx.stroke();
        ctx.setLineDash([]);

        ctx.fillStyle = textCol;
        ctx.font = (lr.bold ? "600 " : "500 ") + "9.8px " + fontFamily;
        ctx.textAlign = "left";
        ctx.textBaseline = "middle";
        var lTxt = lr.text;
        if (ctx.measureText(lTxt).width > availLegTxtW) {
          while (lTxt.length > 5 && ctx.measureText(lTxt + "\u2026").width > availLegTxtW) {
            lTxt = lTxt.slice(0, -1);
          }
          lTxt += "\u2026";
        }
        ctx.fillText(lTxt, lx + boxPadX + swatchW + 6, ry + 0.5);
        ctx.restore();
      }
      ctx.restore();

      /* Draw upper-right UF / OF Box only when toggled ON */
      if (showFlowBox) {
        var ux = plotR - 7 - ufBoxW;
        var uy = plotT + 7;
        ctx.save();
        drawRoundedRectPath(ctx, ux, uy, ufBoxW, ufBoxH, 4);
        ctx.fillStyle = boxBg;
        ctx.fill();
        ctx.strokeStyle = boxBorder;
        ctx.lineWidth = 1;
        ctx.stroke();

        ctx.textAlign = "right";
        ctx.textBaseline = "middle";
        ctx.fillStyle = textCol;
        ctx.font = "700 9.4px " + fontFamily;
        ctx.fillText(ufHeader, ux + ufBoxW - boxPadX, uy + boxPadY + ufLineH * 0.5);

        var availUfW = Math.max(60, ufBoxW - boxPadX * 2);
        for (var u3 = 0; u3 < ufRows.length; u3++) {
          var ur = ufRows[u3];
          var ury = uy + boxPadY + (u3 + 1.5) * ufLineH;
          ctx.save();
          ctx.globalAlpha = ur.alpha;
          ctx.fillStyle = mutedCol;
          ctx.font = (ur.bold ? "700 " : "500 ") + "9.1px " + fontFamily;
          var uTxt = ur.text;
          if (ctx.measureText(uTxt).width > availUfW) {
            while (uTxt.length > 6 && ctx.measureText(uTxt + "\u2026").width > availUfW) {
              uTxt = uTxt.slice(0, -1);
            }
            uTxt += "\u2026";
          }
          ctx.fillText(uTxt, ux + ufBoxW - boxPadX, ury);
          ctx.restore();
        }
        ctx.restore();
      }
    }

    ctx.restore(); /* End plot interior clip */

    /* Solid 4-sided CMS black frame + inward major (6px) & minor (3px) ticks on ALL 4 sides */
    ctx.save();
    ctx.strokeStyle = frameCol;
    ctx.lineWidth = 1.2;
    ctx.strokeRect(Math.round(plotL) + 0.5, Math.round(plotT) + 0.5, Math.round(plotW), Math.round(plotH));

    ctx.lineWidth = 1.0;
    ctx.beginPath();
    /* X major ticks (bottom & top, inward 6px) */
    for (var tx = 0; tx < xTicks.majors.length; tx++) {
      var xtx = Math.round(xPx(xTicks.majors[tx])) + 0.5;
      ctx.moveTo(xtx, plotB); ctx.lineTo(xtx, plotB - 6);
      ctx.moveTo(xtx, plotT); ctx.lineTo(xtx, plotT + 6);
    }
    /* X minor ticks (bottom & top, inward 3px) */
    for (var tmx = 0; tmx < xTicks.minors.length; tmx++) {
      var xm = Math.round(xPx(xTicks.minors[tmx])) + 0.5;
      ctx.moveTo(xm, plotB); ctx.lineTo(xm, plotB - 3);
      ctx.moveTo(xm, plotT); ctx.lineTo(xm, plotT + 3);
    }
    /* Y major & minor ticks (left & right, inward 6px / 3px) */
    if (!isLog) {
      for (var ty = 0; ty < yTicksLin.majors.length; ty++) {
        var yty = Math.round(yPx(yTicksLin.majors[ty])) + 0.5;
        if (yty >= plotT - 0.5 && yty <= plotB + 0.5) {
          ctx.moveTo(plotL, yty); ctx.lineTo(plotL + 6, yty);
          ctx.moveTo(plotR, yty); ctx.lineTo(plotR - 6, yty);
        }
      }
      for (var tmy = 0; tmy < yTicksLin.minors.length; tmy++) {
        var ymy = Math.round(yPx(yTicksLin.minors[tmy])) + 0.5;
        if (ymy > plotT + 1 && ymy < plotB - 1) {
          ctx.moveTo(plotL, ymy); ctx.lineTo(plotL + 3, ymy);
          ctx.moveTo(plotR, ymy); ctx.lineTo(plotR - 3, ymy);
        }
      }
    } else {
      for (var tyl = 0; tyl < yTicksLog.majors.length; tyl++) {
        var ytyl = Math.round(yPx(yTicksLog.majors[tyl].val)) + 0.5;
        if (ytyl >= plotT - 0.5 && ytyl <= plotB + 0.5) {
          ctx.moveTo(plotL, ytyl); ctx.lineTo(plotL + 6, ytyl);
          ctx.moveTo(plotR, ytyl); ctx.lineTo(plotR - 6, ytyl);
        }
      }
      for (var tmyl = 0; tmyl < yTicksLog.minors.length; tmyl++) {
        var ymyl = Math.round(yPx(yTicksLog.minors[tmyl])) + 0.5;
        if (ymyl > plotT + 1 && ymyl < plotB - 1) {
          ctx.moveTo(plotL, ymyl); ctx.lineTo(plotL + 3, ymyl);
          ctx.moveTo(plotR, ymyl); ctx.lineTo(plotR - 3, ymyl);
        }
      }
    }
    ctx.stroke();

    /* X-axis tick numbers & centered title */
    ctx.fillStyle = textCol;
    ctx.font = "500 10.5px " + fontFamily;
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    for (var lbx = 0; lbx < xTicks.majors.length; lbx++) {
      var lxVal = xTicks.majors[lbx];
      ctx.fillText(fmtEdgeNum(lxVal), xPx(lxVal), plotB + 5);
    }
    ctx.font = "600 11.5px " + fontFamily;
    ctx.textBaseline = "bottom";
    ctx.fillText(xTitle, plotL + plotW * 0.5, H - 5);

    /* Y-axis tick numbers & rotated title */
    ctx.font = "500 10.5px " + fontFamily;
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    if (!isLog) {
      for (var lby = 0; lby < yTicksLin.majors.length; lby++) {
        var lyVal = yTicksLin.majors[lby];
        var lyy = yPx(lyVal);
        if (lyy >= plotT - 2 && lyy <= plotB + 2) {
          ctx.fillText(fmtTick(lyVal), plotL - 6, lyy);
        }
      }
    } else {
      for (var lbyl = 0; lbyl < yTicksLog.majors.length; lbyl++) {
        var lobj = yTicksLog.majors[lbyl];
        var lyyl = yPx(lobj.val);
        if (lyyl >= plotT - 2 && lyyl <= plotB + 2) {
          ctx.fillText(fmtLogDecade(lobj.exp), plotL - 6, lyyl);
        }
      }
    }

    ctx.save();
    ctx.translate(15, plotT + plotH * 0.5);
    ctx.rotate(-Math.PI * 0.5);
    ctx.font = "600 11.5px " + fontFamily;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = textCol;
    ctx.fillText(yTitle, 0, 0);
    ctx.restore();
    ctx.restore();
  }

  /* ── 95% CL Exclusion Contour Plane Renderer (Live Minimap + 2x Export) ─── */
  function contourCurveColor(hexColor, isDark) {
    var rgb = parseHex(hexColor, [31, 41, 55]);
    if (isDark) {
      var lum = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
      if (lum < 96) rgb = mixRgb(rgb, [226, 232, 240], 0.72);
      else if (lum < 136) rgb = mixRgb(rgb, [241, 245, 249], 0.34);
    }
    return rgbCss(rgb);
  }

  function fmtRVal(r) {
    if (r === null || r === undefined || !isFinite(r) || r <= 0) return "\u2014";
    if (r < 0.01) return "<0.01";
    if (r < 10) return r.toFixed(2);
    if (r < 100) return r.toFixed(1);
    return Math.round(r).toString();
  }

  function niceLinearTicks(minV, maxV, plotPx, minStepPx) {
    var span = maxV - minV;
    if (!(span > 0)) return { majors: [minV], minors: [] };
    var target = Math.max(3, Math.min(8, Math.floor(plotPx / (minStepPx || 56))));
    var raw = span / target;
    var exp = Math.floor(Math.log10(raw));
    var mag = Math.pow(10, exp);
    var r = raw / mag;
    var step = (r <= 1 ? 1 : r <= 2 ? 2 : r <= 2.5 ? 2.5 : r <= 5 ? 5 : 10) * mag;
    var eps = step * 1e-5;
    var startK = Math.ceil((minV - eps) / step);
    var endK = Math.floor((maxV + eps) / step);
    var majors = [];
    for (var k = startK; k <= endK; k++) {
      var v = Number((k * step).toPrecision(10));
      if (v >= minV - eps && v <= maxV + eps) majors.push(v);
    }
    var minorStep = step / 4;
    var mStart = Math.ceil((minV - eps) / minorStep);
    var mEnd = Math.floor((maxV + eps) / minorStep);
    var minors = [];
    for (var m = mStart; m <= mEnd; m++) {
      var mv = Number((m * minorStep).toPrecision(10));
      if (mv <= minV + eps || mv >= maxV - eps) continue;
      if (Math.abs(mv / step - Math.round(mv / step)) < 1e-4) continue;
      minors.push(mv);
    }
    return { majors: majors, minors: minors };
  }

  function lookupLimitPoint(mData, sigKey, mParent, deltaM) {
    if (!mData) return null;
    if (sigKey && mData.byKey && Object.prototype.hasOwnProperty.call(mData.byKey, sigKey)) {
      return mData.byKey[sigKey];
    }
    if (mParent !== null && mParent !== undefined && deltaM !== null && deltaM !== undefined &&
      isFinite(mParent) && isFinite(deltaM)) {
      var ck = Math.round(mParent * 10) + "|" + Math.round(deltaM * 10);
      if (mData.byCoord && Object.prototype.hasOwnProperty.call(mData.byCoord, ck)) {
        return mData.byCoord[ck];
      }
      var pts = mData.points || [];
      for (var i = 0; i < pts.length; i++) {
        if (Math.abs(pts[i].m - mParent) < 0.06 && Math.abs(pts[i].dm - deltaM) < 0.06) {
          return pts[i];
        }
      }
    }
    return null;
  }

  function resolveModelLimits(limits, modelName, activeLimitsId) {
    if (!limits || !Array.isArray(limits.curves) || limits.curves.length === 0 || !modelName) {
      return null;
    }
    var curvesForModel = [];
    var activeEntry = null;
    var x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
    for (var i = 0; i < limits.curves.length; i++) {
      var c = limits.curves[i];
      var md = c.models && Object.prototype.hasOwnProperty.call(c.models, modelName) ? c.models[modelName] : null;
      if (!md) continue;
      var isAct = c.id === activeLimitsId;
      var entry = { curve: c, mData: md, isActive: isAct };
      curvesForModel.push(entry);
      if (isAct) activeEntry = entry;
      if (md.x_range && md.x_range.length >= 2) {
        if (md.x_range[0] < x0) x0 = md.x_range[0];
        if (md.x_range[1] > x1) x1 = md.x_range[1];
      }
      if (md.y_range && md.y_range.length >= 2) {
        if (md.y_range[0] < y0) y0 = md.y_range[0];
        if (md.y_range[1] > y1) y1 = md.y_range[1];
      }
    }
    if (curvesForModel.length === 0) return null;
    if (!activeEntry) {
      for (var j = 0; j < curvesForModel.length; j++) {
        if (curvesForModel[j].curve.id === limits.active_id) {
          activeEntry = curvesForModel[j];
          activeEntry.isActive = true;
          break;
        }
      }
      if (!activeEntry) {
        activeEntry = curvesForModel[0];
        activeEntry.isActive = true;
      }
    }
    var baseX = (activeEntry.mData.x_range && activeEntry.mData.x_range.length >= 2)
      ? [activeEntry.mData.x_range[0], activeEntry.mData.x_range[1]]
      : [isFinite(x0) ? x0 : 100, isFinite(x1) ? x1 : 350];
    var baseY = (activeEntry.mData.y_range && activeEntry.mData.y_range.length >= 2)
      ? [activeEntry.mData.y_range[0], activeEntry.mData.y_range[1]]
      : [isFinite(y0) ? y0 : 0, isFinite(y1) ? y1 : 60];
    return {
      curvesForModel: curvesForModel,
      activeEntry: activeEntry,
      baseXRange: baseX,
      baseYRange: baseY,
      xLabel: activeEntry.mData.x_label || "m_parent [GeV]",
      yLabel: activeEntry.mData.y_label || "\u0394m [GeV]"
    };
  }

  function boxesOverlap(a, b) {
    return !(a.x1 <= b.x0 || a.x0 >= b.x1 || a.y1 <= b.y0 || a.y0 >= b.y1);
  }

  /* Render centered axis text with clean lowered subscripts for tokens like m_parent [GeV] */
  function drawTextWithSubscriptsCentered(ctx, text, cx, baselineY, weight, fontSize, fontFamily) {
    var s = String(text || "");
    var re = /([A-Za-z\u0391-\u03c9])_(?:\{([^}]+)\}|([A-Za-z0-9]+))/g;
    var parts = [];
    var last = 0;
    var m;
    while ((m = re.exec(s)) !== null) {
      if (m.index > last) parts.push({ txt: s.slice(last, m.index), sub: false });
      parts.push({ txt: m[1], sub: false });
      parts.push({ txt: m[2] || m[3], sub: true });
      last = m.index + m[0].length;
    }
    if (last < s.length) parts.push({ txt: s.slice(last), sub: false });
    if (parts.length === 0) return;

    var baseFont = weight + " " + fontSize + "px " + fontFamily;
    var subSize = Math.max(7.2, Number((fontSize * 0.76).toFixed(2)));
    var subFont = weight + " " + subSize + "px " + fontFamily;
    var subDrop = fontSize * 0.25;

    var totalW = 0;
    var widths = new Array(parts.length);
    for (var i = 0; i < parts.length; i++) {
      ctx.font = parts[i].sub ? subFont : baseFont;
      var w = ctx.measureText(parts[i].txt).width;
      widths[i] = w;
      totalW += w;
    }
    var curX = cx - totalW * 0.5;
    ctx.textAlign = "left";
    ctx.textBaseline = "alphabetic";
    for (var j = 0; j < parts.length; j++) {
      ctx.font = parts[j].sub ? subFont : baseFont;
      ctx.fillText(parts[j].txt, curX, parts[j].sub ? (baselineY + subDrop) : baselineY);
      curX += widths[j];
    }
  }

  function renderContourCanvas(ctx, W, H, limits, modelName, activeLimitsId, viewBounds, activeSig, hoverPt, data, state, theme, forExport) {
    var isDark = theme.isDark;
    var outerBg = isDark ? "#141e30" : "#ffffff";
    var plotBg = isDark ? "#0f172a" : "#ffffff";
    var frameCol = isDark ? "#cbd5e1" : "#111111";
    var textCol = isDark ? "#f1f5f9" : "#111111";
    var mutedCol = isDark ? "#94a3b8" : "#475569";
    var gridCol = isDark ? "rgba(148, 163, 184, 0.16)" : "rgba(0, 0, 0, 0.13)";
    var boxBg = isDark ? "rgba(15, 23, 42, 0.93)" : "rgba(255, 255, 255, 0.94)";
    var boxBorder = isDark ? "#3b5175" : "#bbbbbb";
    var exclCol = isDark ? "#4ade80" : "#15803d";
    var exclTxtCol = isDark ? "#4ade80" : "#166534";
    var nonExclDotCol = isDark ? "#94a3b8" : "#64748b";
    var nonExclTxtCol = isDark ? "#94a3b8" : "#475569";
    var fontFamily = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";

    ctx.clearRect(0, 0, W, H);
    ctx.fillStyle = outerBg;
    ctx.fillRect(0, 0, W, H);

    var padL = forExport ? 64 : 40;
    var padR = forExport ? 24 : 10;
    var padT = forExport ? 56 : 10;
    var padB = forExport ? 54 : 31;
    var plotL = padL;
    var plotT = padT;
    var plotW = Math.max(90, W - padL - padR);
    var plotH = Math.max(90, H - padT - padB);
    var plotR = plotL + plotW;
    var plotB = plotT + plotH;

    var resolved = resolveModelLimits(limits, modelName, activeLimitsId);

    /* Export top CMS header + model/ID subtitle */
    if (forExport) {
      ctx.save();
      var titleY = 12;
      var activeCurveLbl = resolved ? resolved.activeEntry.curve.label : "";
      var subTxt = [
        modelName || "Signal",
        "95% CL Expected Exclusion",
        activeCurveLbl ? ("Active: " + activeCurveLbl) : ""
      ].filter(Boolean).join("  \u00b7  ");
      ctx.font = "600 12.5px " + fontFamily;
      ctx.fillStyle = mutedCol;
      ctx.textAlign = "center";
      ctx.textBaseline = "top";
      ctx.fillText(subTxt, plotL + plotW * 0.5, titleY);

      var cmsY = plotT - 7;
      if (data && data.cms_label) {
        var cmsParts = data.cms_label.trim().split(/\s+/);
        var firstW = cmsParts[0] || "";
        var restW = cmsParts.slice(1).join(" ");
        ctx.textAlign = "left";
        ctx.textBaseline = "alphabetic";
        ctx.fillStyle = textCol;
        ctx.font = "700 16px " + fontFamily;
        ctx.fillText(firstW, plotL, cmsY);
        if (restW) {
          var fw = ctx.measureText(firstW + " ").width;
          ctx.font = "italic 500 13px " + fontFamily;
          ctx.fillStyle = mutedCol;
          ctx.fillText(restW, plotL + fw, cmsY);
        }
      }
      var lumiStr = (state && state.activeLumiLabel) ? state.activeLumiLabel : (data ? data.lumi_label : "");
      if (lumiStr) {
        ctx.textAlign = "right";
        ctx.textBaseline = "alphabetic";
        ctx.font = "500 12.5px " + fontFamily;
        ctx.fillStyle = textCol;
        ctx.fillText(lumiStr, plotR, cmsY);
      }
      ctx.restore();
    }

    /* Plot interior background */
    ctx.fillStyle = plotBg;
    ctx.fillRect(plotL, plotT, plotW, plotH);

    if (!resolved) {
      ctx.strokeStyle = frameCol;
      ctx.lineWidth = 1.1;
      ctx.strokeRect(Math.round(plotL) + 0.5, Math.round(plotT) + 0.5, Math.round(plotW), Math.round(plotH));
      ctx.fillStyle = mutedCol;
      ctx.font = "500 11.5px " + fontFamily;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText("No 95% CL limit data for " + (modelName || "active model"), plotL + plotW * 0.5, plotT + plotH * 0.5);
      return null;
    }

    var xMin = (viewBounds && isFinite(viewBounds.xMin)) ? viewBounds.xMin : resolved.baseXRange[0];
    var xMax = (viewBounds && isFinite(viewBounds.xMax)) ? viewBounds.xMax : resolved.baseXRange[1];
    var yMin = (viewBounds && isFinite(viewBounds.yMin)) ? viewBounds.yMin : resolved.baseYRange[0];
    var yMax = (viewBounds && isFinite(viewBounds.yMax)) ? viewBounds.yMax : resolved.baseYRange[1];
    if (!(xMax > xMin)) { xMin = 100; xMax = 350; }
    if (!(yMax > yMin)) { yMin = 0; yMax = 60; }
    var xSpan = xMax - xMin;
    var ySpan = yMax - yMin;

    function xPx(m) { return plotL + ((m - xMin) / xSpan) * plotW; }
    function yPx(dm) { return plotB - ((dm - yMin) / ySpan) * plotH; }

    var xTicks = niceLinearTicks(xMin, xMax, plotW, forExport ? 84 : 58);
    var yTicks = niceLinearTicks(yMin, yMax, plotH, forExport ? 64 : 38);

    var actEntry = resolved.activeEntry;
    var actCurve = actEntry.curve;
    var actMData = actEntry.mData;
    var actPoints = actMData.points || [];
    var actMp = (activeSig && activeSig.m_parent !== null && isFinite(activeSig.m_parent)) ? activeSig.m_parent : null;
    var actDm = (activeSig && activeSig.delta_m !== null && isFinite(activeSig.delta_m)) ? activeSig.delta_m : null;
    var actKey = activeSig ? activeSig.key : "";
    var activeLimitPt = lookupLimitPoint(actMData, actKey, actMp, actDm);

    /* Build unique union of points across curves for hover/click hit-testing */
    var seenPt = {};
    var allPoints = [];
    for (var pi0 = 0; pi0 < actPoints.length; pi0++) {
      var pA = actPoints[pi0];
      var ckA = Math.round(pA.m * 10) + "|" + Math.round(pA.dm * 10);
      seenPt[ckA] = true;
      allPoints.push(pA);
    }
    for (var ciU = 0; ciU < resolved.curvesForModel.length; ciU++) {
      var cPts = resolved.curvesForModel[ciU].mData.points || [];
      for (var piU = 0; piU < cPts.length; piU++) {
        var pU = cPts[piU];
        var ckU = Math.round(pU.m * 10) + "|" + Math.round(pU.dm * 10);
        if (!seenPt[ckU]) {
          seenPt[ckU] = true;
          allPoints.push(pU);
        }
      }
    }

    /* Pre-measure Legend Box (top-right corner) so numeric r labels avoid it cleanly */
    var legFontSz = forExport ? 11.5 : 9.3;
    var legLineH = forExport ? 17 : 13.5;
    var legPadX = forExport ? 9 : 6.5;
    var legPadY = forExport ? 7 : 4.5;
    var swatchW = forExport ? 22 : 16;
    var legRows = [];
    for (var lrI = 0; lrI < resolved.curvesForModel.length; lrI++) {
      var ce = resolved.curvesForModel[lrI];
      legRows.push({
        color: contourCurveColor(ce.curve.color, isDark),
        isActive: ce.isActive,
        text: ce.curve.label + " (" + ce.mData.n_excluded + ")",
        kind: "curve"
      });
    }
    if (forExport && actMp !== null && actDm !== null) {
      var actRStr = activeLimitPt ? (", r=" + fmtRVal(activeLimitPt.r)) : "";
      legRows.push({
        color: rgbCss(signalColorSpec(activeSig ? activeSig.color : "#D94E28", isDark).accent),
        isActive: true,
        text: "Selected (" + fmtEdgeNum(actMp) + ", \u0394m=" + fmtEdgeNum(actDm) + actRStr + ")",
        kind: "marker"
      });
    }
    var maxLegTextW = 0;
    for (var lmI = 0; lmI < legRows.length; lmI++) {
      ctx.font = (legRows[lmI].isActive ? "700 " : "500 ") + legFontSz + "px " + fontFamily;
      var twL = ctx.measureText(legRows[lmI].text).width;
      if (twL > maxLegTextW) maxLegTextW = twL;
    }
    var maxLegBoxW = Math.floor(plotW * (forExport ? 0.46 : 0.62));
    var legBoxW = Math.min(Math.ceil(legPadX * 2 + swatchW + 6 + maxLegTextW + 2), maxLegBoxW);
    var legBoxH = Math.round(legPadY * 2 + legRows.length * legLineH);
    var legX = plotR - (forExport ? 10 : 6) - legBoxW;
    var legY = plotT + (forExport ? 10 : 6);

    /* Pre-measure Hover Readout Box (bottom-right, flipping to bottom-left if hover point is near bottom-right) */
    var hovBox = null;
    if (!forExport && hoverPt) {
      var hHeadTxt = "m = " + fmtEdgeNum(hoverPt.m) + ", \u0394m = " + fmtEdgeNum(hoverPt.dm) + " GeV";
      var hRows = [];
      for (var hcI = 0; hcI < resolved.curvesForModel.length; hcI++) {
        var hce = resolved.curvesForModel[hcI];
        var hPtMatch = lookupLimitPoint(hce.mData, hoverPt.k, hoverPt.m, hoverPt.dm);
        var hrVal = hPtMatch ? hPtMatch.r : null;
        hRows.push({
          color: contourCurveColor(hce.curve.color, isDark),
          isActive: hce.isActive,
          label: hce.curve.label,
          rVal: hrVal,
          rTxt: fmtRVal(hrVal),
          excl: hrVal !== null && hrVal < 1.0
        });
      }
      var hPadX = 7;
      var hPadY = 5;
      var hLineH = 13;
      ctx.font = "700 9.4px " + fontFamily;
      var hMaxW = ctx.measureText(hHeadTxt).width;
      for (var hrI = 0; hrI < hRows.length; hrI++) {
        ctx.font = (hRows[hrI].isActive ? "700 " : "500 ") + "9.2px " + fontFamily;
        var rowW = 11 + ctx.measureText(hRows[hrI].label + ": " + hRows[hrI].rTxt).width;
        if (rowW > hMaxW) hMaxW = rowW;
      }
      var hBoxW = Math.min(Math.ceil(hMaxW + hPadX * 2 + 4), Math.floor(plotW * 0.72));
      var hBoxH = Math.round(hPadY * 2 + (hRows.length + 1) * hLineH);
      var hPxX = xPx(hoverPt.m);
      var hPxY = yPx(hoverPt.dm);
      var putLeft = (hPxX > plotL + plotW * 0.52 && hPxY > plotT + plotH * 0.48);
      var hBoxX = putLeft ? (plotL + 6) : (plotR - 6 - hBoxW);
      var hBoxY = plotB - 6 - hBoxH;
      hovBox = {
        x: hBoxX, y: hBoxY, w: hBoxW, h: hBoxH,
        padX: hPadX, padY: hPadY, lineH: hLineH,
        headTxt: hHeadTxt, rows: hRows
      };
    }

    /* Clipped interior rendering */
    ctx.save();
    ctx.beginPath();
    ctx.rect(plotL, plotT, plotW, plotH);
    ctx.clip();

    /* 1. Subtle dashed grid */
    ctx.strokeStyle = gridCol;
    ctx.lineWidth = 0.8;
    ctx.setLineDash([4, 4]);
    ctx.beginPath();
    for (var gx = 0; gx < xTicks.majors.length; gx++) {
      var xv = xTicks.majors[gx];
      if (xv <= xMin + 1e-6 || xv >= xMax - 1e-6) continue;
      var xx = Math.round(xPx(xv)) + 0.5;
      ctx.moveTo(xx, plotT);
      ctx.lineTo(xx, plotB);
    }
    for (var gy = 0; gy < yTicks.majors.length; gy++) {
      var yv = yTicks.majors[gy];
      if (yv <= yMin + 1e-6 || yv >= yMax - 1e-6) continue;
      var yy = Math.round(yPx(yv)) + 0.5;
      ctx.moveTo(plotL, yy);
      ctx.lineTo(plotR, yy);
    }
    ctx.stroke();
    ctx.setLineDash([]);

    /* 2. Active curve's grid mass point dots (green r<1 excluded, slate r>=1) */
    var dotR_excl = forExport ? 3.2 : 2.5;
    var dotR_non = forExport ? 2.6 : 2.0;
    for (var pdI = 0; pdI < actPoints.length; pdI++) {
      var ptD = actPoints[pdI];
      var dpx = xPx(ptD.m);
      var dpy = yPx(ptD.dm);
      if (dpx < plotL - 4 || dpx > plotR + 4 || dpy < plotT - 4 || dpy > plotB + 4) continue;
      var isExclPt = ptD.r < 1.0;
      ctx.beginPath();
      ctx.arc(dpx, dpy, isExclPt ? dotR_excl : dotR_non, 0, Math.PI * 2);
      ctx.fillStyle = isExclPt ? exclCol : nonExclDotCol;
      ctx.globalAlpha = isExclPt ? 0.82 : 0.54;
      ctx.fill();
    }
    ctx.globalAlpha = 1.0;

    /* 3. Inactive curves' r_exp = 1.0 exclusion contours (dimmed dashed) */
    function strokePolylines(contours, strokeCol, lw, dash, alpha) {
      if (!contours || contours.length === 0) return;
      ctx.save();
      ctx.strokeStyle = strokeCol;
      ctx.lineWidth = lw;
      ctx.lineJoin = "round";
      ctx.lineCap = "round";
      ctx.globalAlpha = alpha;
      ctx.setLineDash(dash || []);
      for (var piC = 0; piC < contours.length; piC++) {
        var poly = contours[piC];
        if (!poly || poly.length < 2) continue;
        ctx.beginPath();
        ctx.moveTo(xPx(poly[0][0]), yPx(poly[0][1]));
        for (var kC = 1; kC < poly.length; kC++) {
          ctx.lineTo(xPx(poly[kC][0]), yPx(poly[kC][1]));
        }
        ctx.stroke();
      }
      ctx.restore();
    }

    for (var ciIn = 0; ciIn < resolved.curvesForModel.length; ciIn++) {
      var ceIn = resolved.curvesForModel[ciIn];
      if (ceIn.isActive) continue;
      strokePolylines(
        ceIn.mData.contours,
        contourCurveColor(ceIn.curve.color, isDark),
        forExport ? 2.0 : 1.5,
        [5, 4],
        0.42
      );
    }

    /* 4. Active curve's r_exp = 1.0 exclusion contour (crisp halo + bold solid) */
    var actColCss = contourCurveColor(actCurve.color, isDark);
    strokePolylines(actMData.contours, plotBg, forExport ? 5.2 : 4.2, [], 0.74);
    strokePolylines(actMData.contours, actColCss, forExport ? 3.0 : 2.5, [], 1.0);

    /* 5. Live active (m_parent, Δm) thin dashed crosshair lines */
    var sigAccentCss = rgbCss(signalColorSpec(activeSig ? activeSig.color : "#D94E28", isDark).accent);
    var actPxX = actMp !== null ? xPx(actMp) : null;
    var actPxY = actDm !== null ? yPx(actDm) : null;
    var actInPlot = actPxX !== null && actPxY !== null &&
      actPxX >= plotL && actPxX <= plotR && actPxY >= plotT && actPxY <= plotB;

    if (actPxX !== null && actPxY !== null) {
      ctx.save();
      ctx.strokeStyle = sigAccentCss;
      ctx.globalAlpha = 0.42;
      ctx.lineWidth = 1.0;
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      if (actPxX >= plotL && actPxX <= plotR) {
        var cxLine = Math.round(actPxX) + 0.5;
        ctx.moveTo(cxLine, plotT);
        ctx.lineTo(cxLine, plotB);
      }
      if (actPxY >= plotT && actPxY <= plotB) {
        var cyLine = Math.round(actPxY) + 0.5;
        ctx.moveTo(plotL, cyLine);
        ctx.lineTo(plotR, cyLine);
      }
      ctx.stroke();
      ctx.restore();
    }

    /* 6. Greedy screen-space collision-avoidant numeric r_exp grid labels */
    var occupied = [
      { x0: legX - 4, y0: legY - 4, x1: legX + legBoxW + 4, y1: legY + legBoxH + 4 }
    ];
    if (hovBox) {
      occupied.push({
        x0: hovBox.x - 4, y0: hovBox.y - 4,
        x1: hovBox.x + hovBox.w + 4, y1: hovBox.y + hovBox.h + 4
      });
    }
    if (actInPlot) {
      var bPad = forExport ? 8 : 6.5;
      occupied.push({
        x0: actPxX - bPad, y0: actPxY - bPad,
        x1: actPxX + bPad, y1: actPxY + bPad
      });
    }

    var candidates = [];
    for (var clI = 0; clI < actPoints.length; clI++) {
      var cpt = actPoints[clI];
      var cpx = xPx(cpt.m);
      var cpy = yPx(cpt.dm);
      if (cpx < plotL + 3 || cpx > plotR - 3 || cpy < plotT + 3 || cpy > plotB - 3) continue;
      var isActP = activeLimitPt === cpt || (actMp !== null && actDm !== null &&
        Math.abs(cpt.m - actMp) < 0.06 && Math.abs(cpt.dm - actDm) < 0.06);
      var isHovP = Boolean(!forExport && hoverPt &&
        Math.abs(cpt.m - hoverPt.m) < 0.06 && Math.abs(cpt.dm - hoverPt.dm) < 0.06);
      var dist1 = Math.abs(cpt.r - 1.0);
      var tier = isActP ? 0 : (isHovP ? 1 : (dist1 <= 0.65 ? 2 : 3));
      candidates.push({
        pt: cpt,
        px: cpx,
        py: cpy,
        isAct: isActP,
        isHov: isHovP,
        tier: tier,
        dist1: dist1
      });
    }
    candidates.sort(function (a, b) {
      if (a.tier !== b.tier) return a.tier - b.tier;
      if (a.dist1 !== b.dist1) return a.dist1 - b.dist1;
      if (a.pt.m !== b.pt.m) return a.pt.m - b.pt.m;
      return a.pt.dm - b.pt.dm;
    });

    var numFontSz = forExport ? 10.2 : 8.8;
    var padXBox = forExport ? 3.0 : 2.4;
    var padYBox = forExport ? 2.0 : 1.5;

    for (var ciL = 0; ciL < candidates.length; ciL++) {
      var cand = candidates[ciL];
      var txtR = fmtRVal(cand.pt.r);
      var isExclL = cand.pt.r < 1.0;
      var isBoldL = cand.isAct || cand.isHov || isExclL;
      ctx.font = (isBoldL ? "700 " : "500 ") + numFontSz + "px " + fontFamily;
      var twN = ctx.measureText(txtR).width;
      var thN = numFontSz + 1.5;

      var offY = (cand.isAct || cand.isHov) ? (forExport ? 11.5 : 9.0) : (forExport ? 6 : 4.5);
      var tries = [
        { cx: cand.px, cy: cand.py - offY - thN * 0.5 },
        { cx: cand.px, cy: cand.py + offY + thN * 0.5 }
      ];
      if (cand.isAct || cand.isHov) {
        tries.push({ cx: cand.px + offY + twN * 0.5, cy: cand.py });
        tries.push({ cx: cand.px - offY - twN * 0.5, cy: cand.py });
      }

      var placedPos = null;
      for (var tI = 0; tI < tries.length; tI++) {
        var tr = tries[tI];
        var bx0 = tr.cx - twN * 0.5;
        var by0 = tr.cy - thN * 0.5;
        var bx1 = tr.cx + twN * 0.5;
        var by1 = tr.cy + thN * 0.5;
        if (bx0 < plotL + 2 || bx1 > plotR - 2 || by0 < plotT + 2 || by1 > plotB - 2) continue;
        var boxTry = { x0: bx0 - padXBox, y0: by0 - padYBox, x1: bx1 + padXBox, y1: by1 + padYBox };
        var hit = false;
        for (var oI = 0; oI < occupied.length; oI++) {
          if (boxesOverlap(boxTry, occupied[oI])) { hit = true; break; }
        }
        if (!hit) {
          occupied.push(boxTry);
          placedPos = tr;
          break;
        }
      }

      if (placedPos) {
        ctx.save();
        ctx.font = (isBoldL ? "700 " : "500 ") + numFontSz + "px " + fontFamily;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.lineWidth = forExport ? 3.2 : 2.6;
        ctx.lineJoin = "round";
        ctx.strokeStyle = plotBg;
        ctx.strokeText(txtR, placedPos.cx, placedPos.cy);
        ctx.fillStyle = cand.isAct ? sigAccentCss : (isExclL ? exclTxtCol : nonExclTxtCol);
        ctx.fillText(txtR, placedPos.cx, placedPos.cy);
        ctx.restore();
      }
    }

    /* 7. Hovered point ring */
    if (!forExport && hoverPt) {
      var hpx = xPx(hoverPt.m);
      var hpy = yPx(hoverPt.dm);
      if (hpx >= plotL - 6 && hpx <= plotR + 6 && hpy >= plotT - 6 && hpy <= plotB + 6) {
        ctx.save();
        ctx.beginPath();
        ctx.arc(hpx, hpy, 5.2, 0, Math.PI * 2);
        ctx.strokeStyle = theme.hoverRim;
        ctx.lineWidth = 1.6;
        ctx.stroke();
        ctx.restore();
      }
    }

    /* 8. Glowing active (m_parent, Δm) beacon (or frame edge indicator if panned out of view) */
    if (actPxX !== null && actPxY !== null) {
      ctx.save();
      if (actInPlot) {
        ctx.beginPath();
        ctx.arc(actPxX, actPxY, forExport ? 11.5 : 9.0, 0, Math.PI * 2);
        ctx.fillStyle = sigAccentCss;
        ctx.globalAlpha = 0.22;
        ctx.fill();

        ctx.globalAlpha = 1.0;
        ctx.beginPath();
        ctx.arc(actPxX, actPxY, forExport ? 6.5 : 5.2, 0, Math.PI * 2);
        ctx.fillStyle = plotBg;
        ctx.fill();
        ctx.strokeStyle = sigAccentCss;
        ctx.lineWidth = forExport ? 2.4 : 2.0;
        ctx.stroke();

        ctx.beginPath();
        ctx.arc(actPxX, actPxY, forExport ? 2.8 : 2.3, 0, Math.PI * 2);
        ctx.fillStyle = sigAccentCss;
        ctx.fill();
      } else {
        /* Directional edge marker pointing toward active mass point when zoomed elsewhere */
        var clX = clamp(actPxX, plotL + 7, plotR - 7);
        var clY = clamp(actPxY, plotT + 7, plotB - 7);
        var ang = Math.atan2(actPxY - clY, actPxX - clX);
        ctx.translate(clX, clY);
        ctx.rotate(ang);
        ctx.beginPath();
        ctx.moveTo(5.5, 0);
        ctx.lineTo(-4, -4);
        ctx.lineTo(-4, 4);
        ctx.closePath();
        ctx.fillStyle = sigAccentCss;
        ctx.fill();
      }
      ctx.restore();
    }

    /* 9. Corner Legend Box (top-right inside plot) */
    ctx.save();
    drawRoundedRectPath(ctx, legX, legY, legBoxW, legBoxH, 4);
    ctx.fillStyle = boxBg;
    ctx.fill();
    ctx.strokeStyle = boxBorder;
    ctx.lineWidth = 1;
    ctx.stroke();
    var availLegW = Math.max(40, legBoxW - legPadX * 2 - swatchW - 6);
    for (var lDraw = 0; lDraw < legRows.length; lDraw++) {
      var lRow = legRows[lDraw];
      var lry = legY + legPadY + (lDraw + 0.5) * legLineH;
      ctx.save();
      ctx.globalAlpha = lRow.isActive ? 1.0 : 0.62;
      if (lRow.kind === "marker") {
        var mx0 = legX + legPadX + swatchW * 0.5;
        ctx.beginPath();
        ctx.arc(mx0, lry, 4.2, 0, Math.PI * 2);
        ctx.strokeStyle = lRow.color;
        ctx.lineWidth = 1.8;
        ctx.stroke();
        ctx.beginPath();
        ctx.arc(mx0, lry, 1.8, 0, Math.PI * 2);
        ctx.fillStyle = lRow.color;
        ctx.fill();
      } else {
        ctx.strokeStyle = lRow.color;
        ctx.lineWidth = lRow.isActive ? (forExport ? 2.8 : 2.3) : (forExport ? 1.8 : 1.4);
        ctx.setLineDash(lRow.isActive ? [] : [4, 3]);
        ctx.beginPath();
        ctx.moveTo(legX + legPadX, lry);
        ctx.lineTo(legX + legPadX + swatchW, lry);
        ctx.stroke();
        ctx.setLineDash([]);
      }
      ctx.fillStyle = textCol;
      ctx.font = (lRow.isActive ? "700 " : "500 ") + legFontSz + "px " + fontFamily;
      ctx.textAlign = "left";
      ctx.textBaseline = "middle";
      var lt = lRow.text;
      if (ctx.measureText(lt).width > availLegW) {
        while (lt.length > 5 && ctx.measureText(lt + "\u2026").width > availLegW) lt = lt.slice(0, -1);
        lt += "\u2026";
      }
      ctx.fillText(lt, legX + legPadX + swatchW + 6, lry + 0.5);
      ctx.restore();
    }
    ctx.restore();

    /* 10. Floating Hover Readout Box inside canvas corner (0.0px DOM shift!) */
    if (hovBox) {
      ctx.save();
      drawRoundedRectPath(ctx, hovBox.x, hovBox.y, hovBox.w, hovBox.h, 4);
      ctx.fillStyle = boxBg;
      ctx.fill();
      ctx.strokeStyle = boxBorder;
      ctx.lineWidth = 1;
      ctx.stroke();

      ctx.textAlign = "left";
      ctx.textBaseline = "middle";
      ctx.fillStyle = textCol;
      ctx.font = "700 9.4px " + fontFamily;
      ctx.fillText(hovBox.headTxt, hovBox.x + hovBox.padX, hovBox.y + hovBox.padY + hovBox.lineH * 0.5);

      var availHW = Math.max(40, hovBox.w - hovBox.padX * 2 - 11);
      for (var hdI = 0; hdI < hovBox.rows.length; hdI++) {
        var hrD = hovBox.rows[hdI];
        var hry = hovBox.y + hovBox.padY + (hdI + 1.5) * hovBox.lineH;
        ctx.save();
        ctx.globalAlpha = hrD.isActive ? 1.0 : 0.78;
        ctx.beginPath();
        ctx.arc(hovBox.x + hovBox.padX + 3.5, hry, 3.0, 0, Math.PI * 2);
        ctx.fillStyle = hrD.color;
        ctx.fill();

        ctx.font = (hrD.isActive ? "700 " : "500 ") + "9.2px " + fontFamily;
        var valStr = " " + hrD.rTxt;
        var valW = ctx.measureText(valStr).width;
        var lblTxt = hrD.label + ":";
        var maxLblW = Math.max(24, availHW - valW);
        if (ctx.measureText(lblTxt).width > maxLblW) {
          while (lblTxt.length > 4 && ctx.measureText(lblTxt + "\u2026:").width > maxLblW) lblTxt = lblTxt.slice(0, -1);
          lblTxt += "\u2026:";
        }
        var lblW = ctx.measureText(lblTxt).width;
        ctx.fillStyle = textCol;
        ctx.fillText(lblTxt, hovBox.x + hovBox.padX + 10, hry + 0.5);
        ctx.fillStyle = hrD.excl ? exclTxtCol : mutedCol;
        ctx.fillText(valStr, hovBox.x + hovBox.padX + 10 + lblW, hry + 0.5);
        ctx.restore();
      }
      ctx.restore();
    }

    ctx.restore(); /* End plot interior clip */

    /* 11. Solid 4-sided CMS frame + inward major/minor ticks on all 4 sides */
    ctx.save();
    ctx.strokeStyle = frameCol;
    ctx.lineWidth = forExport ? 1.3 : 1.1;
    ctx.strokeRect(Math.round(plotL) + 0.5, Math.round(plotT) + 0.5, Math.round(plotW), Math.round(plotH));

    var majLen = forExport ? 6 : 4.5;
    var minLen = forExport ? 3 : 2.5;
    ctx.lineWidth = 0.95;
    ctx.beginPath();
    for (var tx = 0; tx < xTicks.majors.length; tx++) {
      var xtx = Math.round(xPx(xTicks.majors[tx])) + 0.5;
      if (xtx >= plotL - 0.5 && xtx <= plotR + 0.5) {
        ctx.moveTo(xtx, plotB); ctx.lineTo(xtx, plotB - majLen);
        ctx.moveTo(xtx, plotT); ctx.lineTo(xtx, plotT + majLen);
      }
    }
    for (var tmx = 0; tmx < xTicks.minors.length; tmx++) {
      var xmx = Math.round(xPx(xTicks.minors[tmx])) + 0.5;
      if (xmx > plotL + 1 && xmx < plotR - 1) {
        ctx.moveTo(xmx, plotB); ctx.lineTo(xmx, plotB - minLen);
        ctx.moveTo(xmx, plotT); ctx.lineTo(xmx, plotT + minLen);
      }
    }
    for (var ty = 0; ty < yTicks.majors.length; ty++) {
      var yty = Math.round(yPx(yTicks.majors[ty])) + 0.5;
      if (yty >= plotT - 0.5 && yty <= plotB + 0.5) {
        ctx.moveTo(plotL, yty); ctx.lineTo(plotL + majLen, yty);
        ctx.moveTo(plotR, yty); ctx.lineTo(plotR - majLen, yty);
      }
    }
    for (var tmy = 0; tmy < yTicks.minors.length; tmy++) {
      var ymy = Math.round(yPx(yTicks.minors[tmy])) + 0.5;
      if (ymy > plotT + 1 && ymy < plotB - 1) {
        ctx.moveTo(plotL, ymy); ctx.lineTo(plotL + minLen, ymy);
        ctx.moveTo(plotR, ymy); ctx.lineTo(plotR - minLen, ymy);
      }
    }
    ctx.stroke();

    /* X-axis tick numbers & centered title */
    var tickFontSz = forExport ? 11.5 : 9.5;
    var titleFontSz = forExport ? 13 : 10.2;
    ctx.fillStyle = textCol;
    ctx.font = "500 " + tickFontSz + "px " + fontFamily;
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    for (var lbx = 0; lbx < xTicks.majors.length; lbx++) {
      var lxVal = xTicks.majors[lbx];
      var lxx = xPx(lxVal);
      if (lxx >= plotL - 2 && lxx <= plotR + 2) {
        ctx.fillText(fmtEdgeNum(lxVal), lxx, plotB + (forExport ? 6 : 3.5));
      }
    }
    drawTextWithSubscriptsCentered(ctx, resolved.xLabel, plotL + plotW * 0.5, H - (forExport ? 11 : 5), "600", titleFontSz, fontFamily);

    /* Y-axis tick numbers & rotated title */
    ctx.font = "500 " + tickFontSz + "px " + fontFamily;
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    for (var lby = 0; lby < yTicks.majors.length; lby++) {
      var lyVal = yTicks.majors[lby];
      var lyy = yPx(lyVal);
      if (lyy >= plotT - 2 && lyy <= plotB + 2) {
        ctx.fillText(fmtEdgeNum(lyVal), plotL - (forExport ? 7 : 4.5), lyy);
      }
    }

    ctx.save();
    ctx.translate(forExport ? 17 : 11, plotT + plotH * 0.5);
    ctx.rotate(-Math.PI * 0.5);
    ctx.font = "600 " + titleFontSz + "px " + fontFamily;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = textCol;
    ctx.fillText(resolved.yLabel, 0, 0);
    ctx.restore();
    ctx.restore();

    return {
      plotL: plotL,
      plotT: plotT,
      plotR: plotR,
      plotB: plotB,
      plotW: plotW,
      plotH: plotH,
      xMin: xMin,
      xMax: xMax,
      yMin: yMin,
      yMax: yMax,
      baseXRange: resolved.baseXRange,
      baseYRange: resolved.baseYRange,
      activePoints: actPoints,
      allPoints: allPoints
    };
  }

  /* ── Viewer Instance Mounting ───────────────────────────────────────────── */
  function mountViewer(root) {
    if (!root || root.getAttribute("data-hf3d-ready") === "1") return;
    root.setAttribute("data-hf3d-ready", "1");

    var payloadScript = root.querySelector("script.hf3d-payload");
    var optsScript = root.querySelector("script.hf3d-opts");
    var rawPayload = null;
    var rawOpts = {};

    if (payloadScript && payloadScript.textContent) {
      try { rawPayload = JSON.parse(payloadScript.textContent); } catch (e) { rawPayload = null; }
    }
    if (!rawPayload && window.__HEPFIG_YIELDS3D__) {
      rawPayload = window.__HEPFIG_YIELDS3D__;
    }
    if (optsScript && optsScript.textContent) {
      try { rawOpts = JSON.parse(optsScript.textContent); } catch (e2) { rawOpts = {}; }
    }
    if (rawPayload) {
      window.__HEPFIG_YIELDS3D__ = rawPayload;
    }

    var data = normalizePayload(rawPayload || {}, rawOpts);
    var cap = data.capabilities;
    var sliceInfo = buildQuickSlices(data.bins, data.default_region, data.default_tier);
    var hasSignals = cap.has_signals;
    var hasSidebands = cap.has_sidebands;
    var hasMultiEras = cap.has_multi_eras;
    var hasLimits = Boolean(data.limits && Array.isArray(data.limits.curves) && data.limits.curves.length > 0);
    var hasVariants = Boolean(data.hasVariants);

    /* Compact reusable typed arrays for instant <0.2ms signal & multi-era switching */
    var nBinsTotal = data.bins.length;
    var sigBuffers = {
      y: new Float64Array(nBinsTotal),
      r: new Uint32Array(nBinsTotal),
      e2: new Float64Array(nBinsTotal),
      eff: new Float64Array(nBinsTotal)
    };
    var decodedSigBlob = null;
    var sigBlobLoading = Boolean(data.signalBlobGz);
    var decodedBinHists = null;
    var binHistsLoading = Boolean(data.binHistsGz);

    /* Per-variant lazy decode cache for <5ms multi-ID comparison switching */
    var variantCache = {};
    var variantById = {};
    for (var vci = 0; vci < data.variants.length; vci++) {
      var vItem0 = data.variants[vci];
      variantById[vItem0.id] = vItem0;
      variantCache[vItem0.id] = {
        decodedSigBlob: null,
        sigPromise: null,
        sigFailed: false,
        decodedBinHists: null,
        histsPromise: null,
        histsFailed: false
      };
    }

    function energySuffix() {
      if (data.energy_label) return " (" + data.energy_label + ")";
      if (data.lumi_label) {
        var mTev = data.lumi_label.match(/\([^)]*TeV[^)]*\)/i);
        if (mTev) return " " + mTev[0];
      }
      return "";
    }

    function computeActiveLumiLabel(enabledEras) {
      var nOn = 0;
      var lumiSum = 0;
      var allHaveLumi = true;
      var anyHaveLumi = false;
      var onLabels = [];
      for (var i = 0; i < data.eras.length; i++) {
        if (typeof data.eras[i].lumi === "number" && isFinite(data.eras[i].lumi)) anyHaveLumi = true;
        if (!enabledEras[i]) continue;
        nOn++;
        onLabels.push(data.eras[i].label);
        if (typeof data.eras[i].lumi === "number" && isFinite(data.eras[i].lumi)) {
          lumiSum += data.eras[i].lumi;
        } else {
          allHaveLumi = false;
        }
      }
      if (nOn === 0) {
        return anyHaveLumi ? ("0.0 fb\u207b\u00b9" + energySuffix()) : "0 eras";
      }
      if (nOn === data.eras.length && data.lumi_label) return data.lumi_label;
      if (allHaveLumi && lumiSum > 0) {
        var numStr = lumiSum >= 100 ? Math.round(lumiSum).toLocaleString("en-US") : lumiSum.toFixed(1);
        return numStr + " fb\u207b\u00b9" + energySuffix();
      }
      return onLabels.join(" + ");
    }

    function loadActiveSignalArray(sigObj) {
      sigBuffers.y.fill(0);
      sigBuffers.r.fill(0);
      sigBuffers.e2.fill(0);
      sigBuffers.eff.fill(0);
      if (!sigObj) return;
      var sIdx = sigObj.sigIdx;
      var enabledEras = state.enabledEras;

      /* 1. Fast binary gzipped multi-era signal blob */
      if (decodedSigBlob && sIdx >= 0) {
        var nE = decodedSigBlob.nEras;
        var offsets = decodedSigBlob.offsets;
        var binIdx = decodedSigBlob.binIdx;
        var rawArr = decodedSigBlob.raw;
        var yldArr = decodedSigBlob.yld;
        var errArr = decodedSigBlob.err;
        for (var e = 0; e < nE; e++) {
          if (e < enabledEras.length && !enabledEras[e]) continue;
          var slot = sIdx * nE + e;
          if (slot + 1 >= offsets.length) continue;
          var start = offsets[slot];
          var end = offsets[slot + 1];
          for (var p = start; p < end; p++) {
            var b = binIdx[p];
            if (b >= nBinsTotal) continue;
            var vy = yldArr[p];
            var ve = errArr[p];
            if (vy > 0) sigBuffers.y[b] += vy;
            sigBuffers.r[b] += rawArr[p];
            sigBuffers.e2[b] += ve * ve;
          }
        }
        for (var b2 = 0; b2 < nBinsTotal; b2++) {
          var yv = sigBuffers.y[b2];
          var e2v = sigBuffers.e2[b2];
          if (yv > 0 && e2v > 0) sigBuffers.eff[b2] = (yv * yv) / e2v;
        }
        return;
      }

      /* While binary blob is asynchronously decoding, stay cleanly at 0 until ready */
      if (sigBlobLoading) return;

      var anyEraOn = false;
      for (var ea = 0; ea < enabledEras.length; ea++) { if (enabledEras[ea]) { anyEraOn = true; break; } }
      if (!anyEraOn) return;

      /* 2. Legacy signal_sparse fallback */
      if (data.signalSparse && sIdx >= 0 && Array.isArray(data.signalSparse[sIdx])) {
        var pairs = data.signalSparse[sIdx];
        for (var i = 0; i + 1 < pairs.length; i += 2) {
          var bIdx = pairs[i];
          var val = pairs[i + 1];
          if (bIdx >= 0 && bIdx < nBinsTotal && typeof val === "number" && isFinite(val) && val > 0) {
            sigBuffers.y[bIdx] = val;
          }
        }
        return;
      }

      /* 3. Legacy per-bin signals map fallback */
      var sk = sigObj.key;
      for (var bi = 0; bi < nBinsTotal; bi++) {
        sigBuffers.y[bi] = getSigValue(data.bins[bi], sk);
      }
    }

    /* Independent Model / m_parent / Δm index */
    var modelOrder = [];
    var modelIndex = {};
    for (var si = 0; si < data.signals.length; si++) {
      var sg = data.signals[si];
      if (!modelIndex[sg.model]) {
        modelOrder.push(sg.model);
        modelIndex[sg.model] = {
          points: [],
          hasMassGrid: true,
          mParents: [],
          deltaMs: [],
          byPair: {},
          byMp: {},
          byDm: {}
        };
      }
      modelIndex[sg.model].points.push(sg);
    }

    for (var mi = 0; mi < modelOrder.length; mi++) {
      var mInfo = modelIndex[modelOrder[mi]];
      var mpSet = {};
      var dmSet = {};
      for (var pi = 0; pi < mInfo.points.length; pi++) {
        var pt = mInfo.points[pi];
        if (pt.m_parent === null || pt.delta_m === null) {
          mInfo.hasMassGrid = false;
          continue;
        }
        mpSet[pt.m_parent] = pt.m_parent;
        dmSet[pt.delta_m] = pt.delta_m;
        mInfo.byPair[pt.m_parent + "|" + pt.delta_m] = pt;
        if (!mInfo.byMp[pt.m_parent]) mInfo.byMp[pt.m_parent] = [];
        mInfo.byMp[pt.m_parent].push(pt);
        if (!mInfo.byDm[pt.delta_m]) mInfo.byDm[pt.delta_m] = [];
        mInfo.byDm[pt.delta_m].push(pt);
      }
      mInfo.mParents = Object.keys(mpSet).map(Number).sort(function (a, b) { return a - b; });
      mInfo.deltaMs = Object.keys(dmSet).map(Number).sort(function (a, b) { return a - b; });
      if (mInfo.mParents.length === 0 || mInfo.deltaMs.length === 0) mInfo.hasMassGrid = false;
    }

    var initialSignal = null;
    if (hasSignals) {
      for (var s2 = 0; s2 < data.signals.length; s2++) {
        if (data.signals[s2].key === data.default_signal) {
          initialSignal = data.signals[s2];
          break;
        }
      }
      if (!initialSignal) initialSignal = data.signals[0];
    }

    var initEnabledEras = data.eras.map(function () { return true; });
    var state = {
      theme: data.default_theme,
      activeVariantId: data.default_variant || "",
      noHistsForVariant: (hasVariants && !data.binHistsGz && variantById[data.default_variant]) ? variantById[data.default_variant].label : "",
      minimapOpen: hasLimits,
      mmFallbackModel: (hasLimits && data.limits.modelOrder && data.limits.modelOrder.length > 0) ? data.limits.modelOrder[0] : "",
      mmView: null,
      mmHoverPt: null,
      mmGeom: null,
      sliceId: sliceInfo.defaultId,
      includeSidebands: false,
      enabledEras: initEnabledEras,
      activeLumiLabel: computeActiveLumiLabel(initEnabledEras),
      signalModel: initialSignal ? initialSignal.model : "",
      signalKey: initialSignal ? initialSignal.key : "",
      mParent: initialSignal ? initialSignal.m_parent : null,
      deltaM: initialSignal ? initialSignal.delta_m : null,
      activeSignal: initialSignal,
      bkgPartition: data.default_bkg_mode,
      disabledKeys: {},
      hoverCompKey: null,
      rowDim: data.default_row_dim,
      colDim: data.default_col_dim,
      qtyMode: "weighted",
      showSSqrtB: false,
      minYield: 0,
      optionsOpen: false,
      exportModalOpen: false,
      viewMode: data.default_view,
      expandedGroups: {},
      collapsedColGroups: {},
      stageCanvasH: 450,
      logZ: data.default_log_z,
      matchZ: data.default_match_z,
      histLogY: true,
      histNorm: false,
      histShowUF: false,
      histShowOF: false,
      topSort: hasSignals ? "signal" : "bkg",
      hoverCellIdx: -1,
      pinnedCellIdx: -1,
      cam: {
        yaw: CAMERA_PRESETS.iso.yaw,
        pitch: CAMERA_PRESETS.iso.pitch,
        zoom: CAMERA_PRESETS.iso.zoom,
        panX: 0,
        panY: 0
      },
      camAnim: null,
      grid: null,
      sigHits: [],
      bkgHits: []
    };

    reaggregateBkgForEras(data, state.enabledEras);
    loadActiveSignalArray(initialSignal);

    root.setAttribute("data-theme", state.theme);
    if (document.body && document.body.classList.contains("hf3d-page")) {
      document.body.setAttribute("data-theme", state.theme);
    }

    /* Clear container except embedded JSON script tags */
    var keepScripts = [];
    var kids = Array.prototype.slice.call(root.children);
    for (var ci = 0; ci < kids.length; ci++) {
      if (kids[ci].tagName === "SCRIPT") keepScripts.push(kids[ci]);
    }
    root.innerHTML = "";
    for (var ks = 0; ks < keepScripts.length; ks++) root.appendChild(keepScripts[ks]);

    /* ── Build Strict Zero-Movement UI (Δx = 0, Δy = 0 across ALL states) ─── */
    /* View Switcher ([Yield Table | 3D | 2D]) lives inside the shared Stage Header! */
    var btnModeTable = el("button", {
      type: "button",
      className: "hf3d-seg-btn" + (state.viewMode === "table" ? " is-active" : ""),
      text: "Yield Table",
      onClick: function () { setViewMode("table"); }
    });
    var btnMode3d = el("button", {
      type: "button",
      className: "hf3d-seg-btn" + (state.viewMode === "3d" ? " is-active" : ""),
      text: "3D",
      onClick: function () { setViewMode("3d"); }
    });
    var btnMode2d = el("button", {
      type: "button",
      className: "hf3d-seg-btn" + (state.viewMode === "2d" ? " is-active" : ""),
      text: "2D",
      onClick: function () { setViewMode("2d"); }
    });
    var viewModeSeg = el("div", { className: "hf3d-seg", role: "group", "aria-label": "View Mode" }, [
      btnModeTable, btnMode3d, btnMode2d
    ]);

    /* Capability-driven Display Quantity Switcher */
    var qtyChoices = [["weighted", "Weighted", "Weighted event yields (respects Min Yield)"]];
    if (cap.has_raw) {
      qtyChoices.push(["raw", "Raw", "Exact unweighted MC event counts (ignores Min Yield; highlights 0-event bins)"]);
    }
    if (cap.has_effective) {
      qtyChoices.push(["effective", "Effective", "Effective statistics N_eff = yield\u00b2 / err\u00b2"]);
    }
    if (hasSignals) {
      qtyChoices.push(["sb", "S/B", "Signal-to-background ratio S / B"]);
      qtyChoices.push(["ssqrtb", "S/\u221aB", "Significance proxy S / \u221aB"]);
    }
    var qtyBtns = {};
    var qtyModeSeg = qtyChoices.length > 1
      ? el("div", { className: "hf3d-seg", role: "group", "aria-label": "Display Quantity" },
          qtyChoices.map(function (q) {
            var b = el("button", {
              type: "button",
              className: "hf3d-seg-btn" + (state.qtyMode === q[0] ? " is-active" : ""),
              text: q[1],
              title: q[2],
              onClick: function () { setQtyMode(q[0]); }
            });
            qtyBtns[q[0]] = b;
            return b;
          })
        )
      : null;

    function setQtyMode(qm) {
      if (state.qtyMode === qm) return;
      state.qtyMode = qm;
      for (var k in qtyBtns) {
        if (Object.prototype.hasOwnProperty.call(qtyBtns, k)) {
          qtyBtns[k].classList.toggle("is-active", k === qm);
        }
      }
      syncBottomBarControls();
      recomputeAndRender();
    }

    /* Controls inside floating Options ▾ Popover (ZERO layout shift!) */
    /* Hide Region / Tier axis options when Region/Tier quick-slice pills are already on the top-left bar */
    var hideRegionTierDims = !sliceInfo.hidePills;
    var axisDims = data.dimensions.filter(function (d) {
      if (hideRegionTierDims && (d.key === "region" || d.key === "tier" || d.key === "region_tier")) return false;
      return true;
    });
    if (axisDims.length === 0) axisDims = data.dimensions.slice();
    var defaultAxisRowDim = axisDims.some(function (d) { return d.key === data.default_row_dim; })
      ? data.default_row_dim
      : axisDims[0].key;
    var defaultAxisColDim = (data.default_col_dim === "compact" || axisDims.some(function (d) { return d.key === data.default_col_dim; }))
      ? data.default_col_dim
      : (axisDims.length > 1 ? axisDims[1].key : "compact");
    if (defaultAxisColDim === defaultAxisRowDim && axisDims.length > 1) {
      for (var da = 0; da < axisDims.length; da++) {
        if (axisDims[da].key !== defaultAxisRowDim) { defaultAxisColDim = axisDims[da].key; break; }
      }
    }
    state.rowDim = defaultAxisRowDim;
    state.colDim = defaultAxisColDim;

    var rowDimChoices = axisDims.map(function (d) { return [d.key, d.label]; });
    var colDimChoices = axisDims.length > 1
      ? axisDims.map(function (d) { return [d.key, d.label]; })
      : [];
    colDimChoices.push(["compact", data.dimLabelMap["compact"] || "Compact Grid"]);

    var selRowDim = el("select", null, rowDimChoices.map(function (d) {
      return el("option", { value: d[0], text: d[1] });
    }));
    var selColDim = el("select", null, colDimChoices.map(function (d) {
      return el("option", { value: d[0], text: d[1] });
    }));
    selRowDim.value = state.rowDim;
    selColDim.value = state.colDim;

    var minYieldInput = el("input", {
      type: "number",
      className: "hf3d-num-in",
      step: "any",
      min: "0",
      value: "0"
    });
    var btnResetMinYield = el("button", {
      type: "button",
      className: "hf3d-btn hf3d-btn-sm",
      text: "Reset",
      onClick: function () {
        minYieldInput.value = "0";
        state.minYield = 0;
        btnResetMinYield.disabled = true;
        syncOptionsDot();
        recomputeAndRender();
      }
    });
    btnResetMinYield.disabled = true;
    minYieldInput.addEventListener("input", function () {
      var v = parseFloat(minYieldInput.value);
      state.minYield = (isFinite(v) && v > 0) ? v : 0;
      btnResetMinYield.disabled = state.minYield <= 0;
      syncOptionsDot();
      recomputeAndRender();
    });

    var sbChkInput = el("input", { type: "checkbox" });
    var sbChkLabel = el("label", { className: "hf3d-check" }, [sbChkInput, "Include " + cap.sideband_label]);
    sbChkInput.addEventListener("change", function () {
      state.includeSidebands = sbChkInput.checked;
      sbChkLabel.classList.toggle("is-checked", state.includeSidebands);
      state.pinnedCellIdx = -1;
      state.hoverCellIdx = -1;
      syncOptionsDot();
      recomputeAndRender();
    });

    /* Synced Log Z & Share Yield Scale controls (in both Options popover & bottom bar!) */
    var chkLogZPop = el("input", { type: "checkbox" });
    var lblLogZPop = el("label", { className: "hf3d-check" }, [chkLogZPop, "Log Z"]);
    var chkLogZBot = el("input", { type: "checkbox" });
    var lblLogZBot = el("label", { className: "hf3d-check" }, [chkLogZBot, "Log Z"]);

    var chkMatchZPop = el("input", { type: "checkbox" });
    var shareLockPop = el("span", { className: "hf3d-lock-ico", text: "\ud83d\udd13" });
    var lblMatchZPop = el("label", {
      className: "hf3d-check hf3d-check-share",
      title: "Lock Signal and Background to the exact same vertical scale"
    }, [chkMatchZPop, shareLockPop, "Share Yield Scale"]);

    var chkMatchZBot = el("input", { type: "checkbox" });
    var shareLockBot = el("span", { className: "hf3d-lock-ico", text: "\ud83d\udd13" });
    var shareLabelBot = el("span", { text: "Share Yield Scale" });
    var lblMatchZBot = el("label", {
      className: "hf3d-check hf3d-check-share",
      title: "Lock Signal and Background to the exact same vertical scale"
    }, [chkMatchZBot, shareLockBot, shareLabelBot]);

    function setLogZ(val) {
      state.logZ = Boolean(val);
      chkLogZPop.checked = state.logZ;
      chkLogZBot.checked = state.logZ;
      lblLogZPop.classList.toggle("is-checked", state.logZ);
      lblLogZBot.classList.toggle("is-checked", state.logZ);
      syncOptionsDot();
      recomputeAndRender();
    }

    function setMatchZ(val) {
      state.matchZ = Boolean(val);
      chkMatchZPop.checked = state.matchZ;
      chkMatchZBot.checked = state.matchZ;
      lblMatchZPop.classList.toggle("is-checked", state.matchZ);
      lblMatchZBot.classList.toggle("is-checked", state.matchZ);
      var ico = state.matchZ ? "\ud83d\udd12" : "\ud83d\udd13";
      shareLockPop.textContent = ico;
      shareLockBot.textContent = ico;
      syncOptionsDot();
      recomputeAndRender();
    }

    chkLogZPop.checked = state.logZ;
    chkLogZBot.checked = state.logZ;
    lblLogZPop.classList.toggle("is-checked", state.logZ);
    lblLogZBot.classList.toggle("is-checked", state.logZ);
    chkMatchZPop.checked = state.matchZ;
    chkMatchZBot.checked = state.matchZ;
    lblMatchZPop.classList.toggle("is-checked", state.matchZ);
    lblMatchZBot.classList.toggle("is-checked", state.matchZ);
    shareLockPop.textContent = state.matchZ ? "\ud83d\udd12" : "\ud83d\udd13";
    shareLockBot.textContent = state.matchZ ? "\ud83d\udd12" : "\ud83d\udd13";

    chkLogZPop.addEventListener("change", function () { setLogZ(chkLogZPop.checked); });
    chkLogZBot.addEventListener("change", function () { setLogZ(chkLogZBot.checked); });
    chkMatchZPop.addEventListener("change", function () { setMatchZ(chkMatchZPop.checked); });
    chkMatchZBot.addEventListener("change", function () { setMatchZ(chkMatchZBot.checked); });

    var themeBtns = {};
    var themeSeg = el("div", { className: "hf3d-seg", role: "group", "aria-label": "Visual Theme" },
      [
        ["cms_light", "CMS Light"],
        ["paper", "Paper Minimal"],
        ["slate", "Slate Studio"]
      ].map(function (pair) {
        var btn = el("button", {
          type: "button",
          className: "hf3d-seg-btn" + (state.theme === pair[0] ? " is-active" : ""),
          text: pair[1],
          onClick: function () { setTheme(pair[0]); }
        });
        themeBtns[pair[0]] = btn;
        return btn;
      })
    );

    var btnExportOpen = el("button", {
      type: "button",
      className: "hf3d-btn hf3d-btn-sm",
      text: "Export",
      title: "Export Yield Table, 3D/2D view, and 1D distributions as PNGs",
      onClick: function (ev) {
        ev.stopPropagation();
        if (state.optionsOpen) setOptionsOpen(false);
        openExportModal();
      }
    });

    var chkShowSSqrtB = el("input", { type: "checkbox" });
    var lblShowSSqrtB = el("label", {
      className: "hf3d-check",
      title: "Show S / \u221aB metric in the bin metrics bar, Peak jump chip, and display mode switcher"
    }, [chkShowSSqrtB, "Show S/\u221aB"]);
    chkShowSSqrtB.checked = state.showSSqrtB;
    chkShowSSqrtB.addEventListener("change", function () {
      state.showSSqrtB = Boolean(chkShowSSqrtB.checked);
      lblShowSSqrtB.classList.toggle("is-checked", state.showSSqrtB);
      syncSSqrtBVisibility();
      syncOptionsDot();
      if (!state.showSSqrtB && state.qtyMode === "ssqrtb") {
        setQtyMode("sb");
      } else {
        renderInspector();
      }
    });

    function syncSSqrtBVisibility() {
      var hide = !state.showSSqrtB;
      if (qtyBtns["ssqrtb"]) qtyBtns["ssqrtb"].classList.toggle("hf3d-is-none", hide);
      if (inspBtnPeakSSqrtB) inspBtnPeakSSqrtB.classList.toggle("hf3d-is-none", hide);
      if (typeof inspectorEl !== "undefined" && inspectorEl) {
        inspectorEl.classList.toggle("has-ssb", !hide);
      }
    }

    var popoverEl = el("div", { className: "hf3d-popover", role: "dialog", "aria-label": "Viewer Options" }, [
      el("div", { className: "hf3d-pop-sec" }, [
        el("div", { className: "hf3d-pop-title", text: "Bin Organization" }),
        el("div", { className: "hf3d-pop-grid" }, [
          el("div", { className: "hf3d-field" }, [el("label", { text: "Rows (Y)" }), selRowDim]),
          el("div", { className: "hf3d-field" }, [el("label", { text: "Columns (X)" }), selColDim])
        ])
      ]),
      el("div", { className: "hf3d-pop-sec" }, [
        el("div", { className: "hf3d-pop-title", text: "Minimum Weighted Yield" }),
        el("div", { className: "hf3d-pop-row" }, [
          el("span", { style: { fontSize: "12px", color: "var(--hf-text-secondary)", fontWeight: "600" }, text: "Min Yield:" }),
          minYieldInput,
          btnResetMinYield
        ]),
        el("div", { className: "hf3d-pop-note", text: cap.has_raw ? "Applies to Weighted only; Raw always shows exact counts incl. 0." : "Hides bins with weighted yield below this threshold." })
      ]),
      el("div", { className: "hf3d-pop-sec" }, [
        el("div", { className: "hf3d-pop-title", text: "Regions & Scale" }),
        el("div", { className: "hf3d-pop-row" }, [
          hasSidebands ? sbChkLabel : null,
          lblLogZPop,
          hasSignals ? lblMatchZPop : null,
          hasSignals ? lblShowSSqrtB : null
        ])
      ]),
      el("div", { className: "hf3d-pop-sec" }, [
        el("div", { className: "hf3d-pop-title", text: "Appearance" }),
        el("div", { className: "hf3d-pop-row" }, [
          themeSeg
        ])
      ])
    ]);

    var optDot = el("span", { className: "hf3d-opt-dot", "aria-hidden": "true" });
    var btnOptions = el("button", {
      type: "button",
      className: "hf3d-btn hf3d-btn-sm hf3d-opt-btn",
      "aria-expanded": "false",
      onClick: function (ev) {
        ev.stopPropagation();
        setOptionsOpen(!state.optionsOpen);
      }
    }, ["Options \u25be", optDot]);

    function setOptionsOpen(open) {
      state.optionsOpen = Boolean(open);
      popoverEl.classList.toggle("is-open", state.optionsOpen);
      btnOptions.classList.toggle("is-active", state.optionsOpen);
      btnOptions.setAttribute("aria-expanded", state.optionsOpen ? "true" : "false");
    }

    function syncOptionsDot() {
      var hasMod = state.minYield > 0 || state.includeSidebands || state.logZ || state.matchZ || state.showSSqrtB || state.rowDim !== defaultAxisRowDim || state.colDim !== defaultAxisColDim;
      btnOptions.classList.toggle("has-mods", hasMod);
    }

    var optWrap = el("div", { className: "hf3d-opt-wrap" }, [btnOptions, popoverEl]);
    popoverEl.addEventListener("click", function (ev) { ev.stopPropagation(); });
    document.addEventListener("click", function () {
      if (state.optionsOpen) setOptionsOpen(false);
    });

    /* Non-dismissible 0-raw background warning pill tucked inline inside Row 1 (0px wasted vertical space!) */
    var zeroBannerEl = null;
    var zeroBannerMsg = null;
    var zeroBannerJumpBtn = null;
    var pendingZeroJump = null;
    if (cap.has_raw) {
      zeroBannerMsg = el("span", { className: "hf3d-zero-banner-msg", text: "" });
      zeroBannerJumpBtn = el("button", {
        type: "button",
        className: "hf3d-zero-banner-btn",
        text: "Jump",
        onClick: function () {
          if (!pendingZeroJump) return;
          if (pendingZeroJump.sliceId && pendingZeroJump.sliceId !== state.sliceId) {
            state.sliceId = pendingZeroJump.sliceId;
            state.pinnedCellIdx = -1;
            state.hoverCellIdx = -1;
            syncSlicePills();
            recomputeAndRender();
          }
          if (state.grid && state.grid.firstZeroRawCellIdx >= 0) {
            state.pinnedCellIdx = state.grid.firstZeroRawCellIdx;
            renderInspector();
            renderTopBinsTable();
            updateYieldTableHighlights();
            scheduleRender();
            scrollCellIntoTable(state.grid.firstZeroRawCellIdx);
          }
        }
      });
      zeroBannerEl = el("div", {
        className: "hf3d-zero-banner",
        role: "alert",
        "aria-live": "polite"
      }, [zeroBannerMsg, zeroBannerJumpBtn]);
    }

    /* Row 1: Compact Main Bar (Title + [Multi-ID Switcher] + Inline 0-Raw Warning | Quantity Mode | Export | Options ▾) */
    var variantBtns = {};
    var variantDots = {};
    var variantSegEl = null;
    if (hasVariants) {
      var initIsDark = (THEMES[state.theme] || THEMES.cms_light).isDark;
      variantSegEl = el("div", {
        className: "hf3d-seg hf3d-variant-seg",
        role: "group",
        "aria-label": "Compare Lepton IDs"
      }, data.variants.map(function (vObj, vIdx) {
        var dotEl = el("span", {
          className: "hf3d-variant-dot",
          style: { background: contourCurveColor(vObj.color, initIsDark) }
        });
        variantDots[vObj.id] = dotEl;
        var isActV = vObj.id === state.activeVariantId;
        var shortcutHint = vIdx < 9 ? (" (Key " + (vIdx + 1) + ")") : "";
        var vBtn = el("button", {
          type: "button",
          className: "hf3d-seg-btn hf3d-variant-btn" + (isActV ? " is-active" : ""),
          "aria-pressed": isActV ? "true" : "false",
          title: (vObj.title || vObj.label) + shortcutHint,
          onClick: function () { setActiveVariant(vObj.id); }
        }, [dotEl, vObj.label]);
        variantBtns[vObj.id] = vBtn;
        return vBtn;
      }));
    }

    function syncVariantDotColors() {
      if (!hasVariants) return;
      var isDarkNow = (THEMES[state.theme] || THEMES.cms_light).isDark;
      for (var i = 0; i < data.variants.length; i++) {
        var vo = data.variants[i];
        if (variantDots[vo.id]) {
          variantDots[vo.id].style.background = contourCurveColor(vo.color, isDarkNow);
        }
      }
    }

    var topBarEl = el("div", { className: "hf3d-topbar" }, [
      el("div", { className: "hf3d-title-wrap" + (hasVariants ? " has-variants" : "") }, [
        el("h2", {
          className: "hf3d-title",
          text: data.title,
          title: data.subtitle ? (data.title + " \u2014 " + data.subtitle) : data.title
        }),
        variantSegEl,
        zeroBannerEl
      ]),
      el("div", { className: "hf3d-topbar-controls" }, [
        qtyModeSeg,
        btnExportOpen,
        optWrap
      ])
    ]);
    root.appendChild(topBarEl);

    /* Row 2: Slice Stepper Chip + Slice Quick-Jump Chips (0-raw / Peaks) + Per-Era Toggles + Meta */
    function selectSliceById(nextId) {
      if (!nextId || nextId === state.sliceId) return;
      state.sliceId = nextId;
      state.pinnedCellIdx = -1;
      state.hoverCellIdx = -1;
      syncSlicePills();
      recomputeAndRender();
    }

    function stepSlice(delta) {
      if (sliceInfo.slices.length <= 1) return;
      var curIdx = 0;
      for (var si = 0; si < sliceInfo.slices.length; si++) {
        if (sliceInfo.slices[si].id === state.sliceId) { curIdx = si; break; }
      }
      var nextIdx = clamp(curIdx + delta, 0, sliceInfo.slices.length - 1);
      if (nextIdx !== curIdx) selectSliceById(sliceInfo.slices[nextIdx].id);
    }

    var selSlice = el("select", { className: "hf3d-sig-sel", title: "Select Region / Tier slice" });
    var sliceGroupMap = {};
    var sliceGroupOrder = [];
    for (var spIdx = 0; spIdx < sliceInfo.slices.length; spIdx++) {
      var slItem = sliceInfo.slices[spIdx];
      var grpName = slItem.group || "Slices";
      if (!sliceGroupMap[grpName]) {
        sliceGroupMap[grpName] = [];
        sliceGroupOrder.push(grpName);
      }
      sliceGroupMap[grpName].push(slItem);
    }
    if (sliceGroupOrder.length > 1) {
      for (var sg0 = 0; sg0 < sliceGroupOrder.length; sg0++) {
        var gn = sliceGroupOrder[sg0];
        var og = el("optgroup", { label: gn }, sliceGroupMap[gn].map(function (sl) {
          return el("option", { value: sl.id, text: sl.label });
        }));
        selSlice.appendChild(og);
      }
    } else {
      for (var sp2 = 0; sp2 < sliceInfo.slices.length; sp2++) {
        selSlice.appendChild(el("option", { value: sliceInfo.slices[sp2].id, text: sliceInfo.slices[sp2].label }));
      }
    }
    selSlice.addEventListener("change", function () { selectSliceById(selSlice.value); });

    var txtSlice = el("span", { className: "hf3d-sel-chip-txt", text: "" });
    var chipSlice = el("span", { className: "hf3d-sel-chip is-slice", title: "Click to choose any Region / Tier slice" }, [txtSlice, selSlice]);
    var btnSlicePrev = el("button", { type: "button", className: "hf3d-step-btn is-prev", title: "Previous slice", onClick: function () { stepSlice(-1); } }, [el("span", { className: "hf3d-step-glyph", text: "\u2039" })]);
    var btnSliceNext = el("button", { type: "button", className: "hf3d-step-btn is-next", title: "Next slice", onClick: function () { stepSlice(1); } }, [el("span", { className: "hf3d-step-glyph", text: "\u203a" })]);
    var sliceStepperEl = !sliceInfo.hidePills
      ? el("div", { className: "hf3d-sig-inline" }, [
          el("span", { className: "hf3d-era-lbl", text: "Slice" }),
          el("span", { className: "hf3d-stepper is-slice-stepper" }, [btnSlicePrev, chipSlice, btnSliceNext])
        ])
      : null;

    /* Slice-Level Quick-Jump Chips (0-raw / Peak S / Peak B / Peak S/B / Peak S/√B) — live in Row 2! */
    var inspBtnZero = cap.has_raw
      ? el("button", {
          type: "button",
          className: "hf3d-jump-link hf3d-act-zero",
          text: "0-raw: 0",
          title: "Jump to first bin with 0 raw background MC events",
          onClick: function () {
            if (state.grid && state.grid.firstZeroRawCellIdx >= 0) {
              state.pinnedCellIdx = state.grid.firstZeroRawCellIdx;
              renderInspector();
              renderTopBinsTable();
              updateYieldTableHighlights();
              scheduleRender();
              scrollCellIntoTable(state.grid.firstZeroRawCellIdx);
            }
          }
        })
      : null;
    var inspBtnPeakS = hasSignals
      ? el("button", {
          type: "button",
          className: "hf3d-jump-link hf3d-act-peak",
          text: "Peak S \u00b7 \u2014",
          title: "Select bin with highest Signal",
          onClick: function () {
            if (state.grid && state.grid.peakSigCellIdx >= 0) {
              state.pinnedCellIdx = state.grid.peakSigCellIdx;
              renderInspector();
              renderTopBinsTable();
              updateYieldTableHighlights();
              scheduleRender();
              scrollCellIntoTable(state.grid.peakSigCellIdx);
            }
          }
        })
      : null;
    var inspBtnPeakB = el("button", {
      type: "button",
      className: "hf3d-jump-link hf3d-act-peak",
      text: "Peak B \u00b7 \u2014",
      title: "Select bin with highest Background",
      onClick: function () {
        if (state.grid && state.grid.peakBkgCellIdx >= 0) {
          state.pinnedCellIdx = state.grid.peakBkgCellIdx;
          renderInspector();
          renderTopBinsTable();
          updateYieldTableHighlights();
          scheduleRender();
          scrollCellIntoTable(state.grid.peakBkgCellIdx);
        }
      }
    });
    var inspBtnPeakSB = hasSignals
      ? el("button", {
          type: "button",
          className: "hf3d-jump-link hf3d-act-peak-sb",
          text: "Peak S/B \u00b7 \u2014",
          title: "Select bin with highest S / B",
          onClick: function () {
            if (state.grid && state.grid.peakSBCellIdx >= 0) {
              state.pinnedCellIdx = state.grid.peakSBCellIdx;
              renderInspector();
              renderTopBinsTable();
              updateYieldTableHighlights();
              scheduleRender();
              scrollCellIntoTable(state.grid.peakSBCellIdx);
            }
          }
        })
      : null;
    var inspBtnPeakSSqrtB = hasSignals
      ? el("button", {
          type: "button",
          className: "hf3d-jump-link hf3d-act-peak-ssb",
          text: "Peak S/\u221aB \u00b7 \u2014",
          title: "Select bin with highest S / \u221aB",
          onClick: function () {
            if (state.grid && state.grid.peakSSqrtBCellIdx >= 0) {
              state.pinnedCellIdx = state.grid.peakSSqrtBCellIdx;
              renderInspector();
              renderTopBinsTable();
              updateYieldTableHighlights();
              scheduleRender();
              scrollCellIntoTable(state.grid.peakSSqrtBCellIdx);
            }
          }
        })
      : null;

    var sliceJumpsEl = el("div", { className: "hf3d-slice-jumps" }, [
      inspBtnZero,
      inspBtnPeakS,
      inspBtnPeakB,
      inspBtnPeakSB,
      inspBtnPeakSSqrtB
    ]);

    var eraBtnEls = [];
    var eraGroupEl = null;
    if (hasMultiEras) {
      var eraNodes = [el("span", { className: "hf3d-era-lbl", text: "Eras" })];
      for (var ei0 = 0; ei0 < data.eras.length; ei0++) {
        (function (eraObj) {
          var eb = el("button", {
            type: "button",
            className: "hf3d-era-pill is-on",
            text: eraObj.label,
            title: "Toggle " + eraObj.label + (eraObj.lumi ? (" (" + eraObj.lumi + " fb\u207b\u00b9)") : ""),
            onClick: function () {
              state.enabledEras[eraObj.idx] = !state.enabledEras[eraObj.idx];
              eb.classList.toggle("is-on", state.enabledEras[eraObj.idx]);
              state.activeLumiLabel = computeActiveLumiLabel(state.enabledEras);
              reaggregateBkgForEras(data, state.enabledEras);
              loadActiveSignalArray(state.activeSignal);
              recomputeAndRender();
            }
          });
          eraBtnEls.push(eb);
          eraNodes.push(eb);
        })(data.eras[ei0]);
      }
      eraGroupEl = el("div", { className: "hf3d-era-group" }, eraNodes);
    }

    var sliceMetaText = el("span", { className: "hf3d-meta-fixed", text: "" });
    var sliceBar = el("div", { className: "hf3d-slice-bar" }, [
      el("div", { className: "hf3d-slice-left" }, [
        sliceStepperEl,
        sliceStepperEl ? el("span", { className: "hf3d-pill-sep", "aria-hidden": "true" }) : null,
        sliceJumpsEl
      ]),
      el("div", { className: "hf3d-slice-meta" }, [
        eraGroupEl,
        eraGroupEl ? el("span", { className: "hf3d-pill-sep", "aria-hidden": "true" }) : null,
        sliceMetaText
      ])
    ]);
    root.appendChild(sliceBar);

    /* Selected-Bin Metrics Box: Dead-centered Hero KPIs | Left-aligned bin + cuts | Right-aligned 2-row breakdown */
    var inspLeftCol = el("div", { className: "hf3d-insp-left" });
    var inspCenterCol = el("div", { className: "hf3d-insp-center" });
    var inspRightCol = el("div", { className: "hf3d-insp-right" });
    var inspectorEl = el("div", { className: "hf3d-inspector" }, [inspLeftCol, inspCenterCol, inspRightCol]);
    var kpiTipHeadEl = el("div", { className: "hf3d-kpi-tip-head" });
    var kpiTipBodyEl = el("div", { className: "hf3d-kpi-tip-body" });
    var kpiTipEl = el("div", { className: "hf3d-kpi-tip", role: "tooltip" }, [kpiTipHeadEl, kpiTipBodyEl]);
    root.appendChild(kpiTipEl);

    function hideKpiTip() {
      kpiTipEl.classList.remove("is-open");
    }

    function showKpiTip(targetEl, headTxt, bodyTxt) {
      if (!targetEl || (!headTxt && !bodyTxt)) {
        hideKpiTip();
        return;
      }
      kpiTipHeadEl.textContent = headTxt || "";
      kpiTipBodyEl.textContent = bodyTxt || "";
      kpiTipEl.classList.add("is-open");
      var r = targetEl.getBoundingClientRect();
      var tr = kpiTipEl.getBoundingClientRect();
      var pad = 8;
      var left = r.left + (r.width - tr.width) * 0.5;
      var maxL = window.innerWidth - tr.width - pad;
      if (left > maxL) left = maxL;
      if (left < pad) left = pad;
      var top = r.top - tr.height - 8;
      if (top < pad) top = r.bottom + 8;
      kpiTipEl.style.left = Math.round(left) + "px";
      kpiTipEl.style.top = Math.round(top) + "px";
    }
    window.addEventListener("scroll", hideKpiTip, true);
    window.addEventListener("resize", hideKpiTip);
    syncSSqrtBVisibility();

    /* Reusable Compact By Process | By Fake Partition Toggle (synced across Table & Background Card) */
    var partToggleGroups = [];
    function createBkgPartitionToggle() {
      if (!data.hasFakesPartition) return null;
      var bP = el("button", {
        type: "button",
        className: "hf3d-seg-btn" + (state.bkgPartition === "process" ? " is-active" : ""),
        text: "By Process",
        title: "Divide total background by physics process",
        onClick: function () { setBkgPartition("process"); }
      });
      var bF = el("button", {
        type: "button",
        className: "hf3d-seg-btn" + (state.bkgPartition === "fake" ? " is-active" : ""),
        text: "By Fake",
        title: "Divide total background by prompt vs. lepton fake origin",
        onClick: function () { setBkgPartition("fake"); }
      });
      var wrap = el("div", { className: "hf3d-sub-seg" }, [bP, bF]);
      partToggleGroups.push({ bP: bP, bF: bF });
      return wrap;
    }

    function setBkgPartition(part) {
      if (part === "fake" && !data.hasFakesPartition) return;
      if (state.bkgPartition === part) return;
      state.bkgPartition = part;
      state.disabledKeys = {};
      state.hoverCompKey = null;
      for (var i = 0; i < partToggleGroups.length; i++) {
        partToggleGroups[i].bP.classList.toggle("is-active", part === "process");
        partToggleGroups[i].bF.classList.toggle("is-active", part === "fake");
      }
      recomputeAndRender();
    }

    /* ── Reusable Independent Signal Control Group (Model / m_parent / Δm) ── */
    var sigCtrlGroups = [];

    function applyActiveSignal(sigObj, snappedField) {
      if (!sigObj) return;
      var modelChanged = state.signalModel !== sigObj.model;
      state.activeSignal = sigObj;
      state.signalModel = sigObj.model;
      state.signalKey = sigObj.key;
      state.mParent = sigObj.m_parent;
      state.deltaM = sigObj.delta_m;
      if (modelChanged) {
        state.mmView = null;
        state.mmHoverPt = null;
      }
      loadActiveSignalArray(sigObj);
      syncSignalControls();
      if (snappedField) {
        for (var gi = 0; gi < sigCtrlGroups.length; gi++) {
          sigCtrlGroups[gi].flash(snappedField);
        }
      }
      recomputeAndRender();
    }

    function selectModel(newModel) {
      var info = modelIndex[newModel];
      if (!info || info.points.length === 0) return;
      if (!info.hasMassGrid) {
        applyActiveSignal(info.points[0], null);
        return;
      }
      var curMp = state.mParent;
      var curDm = state.deltaM;
      if (curMp !== null && curDm !== null && info.byPair[curMp + "|" + curDm]) {
        applyActiveSignal(info.byPair[curMp + "|" + curDm], null);
        return;
      }
      /* Pick closest point to current (m_parent, Δm) or middle benchmark */
      var best = info.points[Math.floor(info.points.length * 0.5)];
      if (curMp !== null && curDm !== null) {
        var bestDist = Infinity;
        for (var i = 0; i < info.points.length; i++) {
          var p = info.points[i];
          if (p.m_parent === null || p.delta_m === null) continue;
          var d = Math.abs(p.m_parent - curMp) / 50 + Math.abs(p.delta_m - curDm) / 5;
          if (d < bestDist) { bestDist = d; best = p; }
        }
      }
      applyActiveSignal(best, null);
    }

    function selectMParent(newMp) {
      var info = modelIndex[state.signalModel];
      if (!info || !info.hasMassGrid) return;
      if (state.deltaM !== null && info.byPair[newMp + "|" + state.deltaM]) {
        applyActiveSignal(info.byPair[newMp + "|" + state.deltaM], null);
        return;
      }
      var list = info.byMp[newMp] || info.points;
      var targetDm = state.deltaM !== null ? state.deltaM : 0;
      var best = list[0];
      var bestDiff = Infinity;
      for (var i = 0; i < list.length; i++) {
        var diff = Math.abs((list[i].delta_m || 0) - targetDm);
        if (diff < bestDiff) { bestDiff = diff; best = list[i]; }
      }
      applyActiveSignal(best, "dm");
    }

    function selectDeltaM(newDm) {
      var info = modelIndex[state.signalModel];
      if (!info || !info.hasMassGrid) return;
      if (state.mParent !== null && info.byPair[state.mParent + "|" + newDm]) {
        applyActiveSignal(info.byPair[state.mParent + "|" + newDm], null);
        return;
      }
      var list = info.byDm[newDm] || info.points;
      var targetMp = state.mParent !== null ? state.mParent : 0;
      var best = list[0];
      var bestDiff = Infinity;
      for (var i = 0; i < list.length; i++) {
        var diff = Math.abs((list[i].m_parent || 0) - targetMp);
        if (diff < bestDiff) { bestDiff = diff; best = list[i]; }
      }
      applyActiveSignal(best, "mp");
    }

    function stepMParent(delta) {
      var info = modelIndex[state.signalModel];
      if (!info || !info.hasMassGrid || info.mParents.length <= 1) return;
      var idx = info.mParents.indexOf(state.mParent);
      if (idx < 0) {
        idx = 0;
        var bestD = Infinity;
        for (var i = 0; i < info.mParents.length; i++) {
          var d = Math.abs(info.mParents[i] - (state.mParent || 0));
          if (d < bestD) { bestD = d; idx = i; }
        }
      }
      var next = clamp(idx + delta, 0, info.mParents.length - 1);
      if (next !== idx) selectMParent(info.mParents[next]);
    }

    function stepDeltaM(delta) {
      var info = modelIndex[state.signalModel];
      if (!info || !info.hasMassGrid || info.deltaMs.length <= 1) return;
      var idx = info.deltaMs.indexOf(state.deltaM);
      if (idx < 0) {
        idx = 0;
        var bestD = Infinity;
        for (var i = 0; i < info.deltaMs.length; i++) {
          var d = Math.abs(info.deltaMs[i] - (state.deltaM || 0));
          if (d < bestD) { bestD = d; idx = i; }
        }
      }
      var next = clamp(idx + delta, 0, info.deltaMs.length - 1);
      if (next !== idx) selectDeltaM(info.deltaMs[next]);
    }

    function stepFallbackSignal(delta) {
      var info = modelIndex[state.signalModel];
      if (!info || info.hasMassGrid || info.points.length <= 1) return;
      var idx = 0;
      for (var i = 0; i < info.points.length; i++) {
        if (info.points[i].key === state.signalKey) { idx = i; break; }
      }
      var next = clamp(idx + delta, 0, info.points.length - 1);
      if (next !== idx) applyActiveSignal(info.points[next], null);
    }

    function createSignalControlGroup(showDot, compact) {
      var selM = el("select", { className: "hf3d-sig-sel", title: "Signal model" });
      var txtM = el("span", { className: "hf3d-sel-chip-txt", text: "" });
      var chipM = el("span", { className: "hf3d-sel-chip is-model", title: "Signal model" }, [txtM, selM]);

      var selMp = el("select", { className: "hf3d-sig-sel", title: "Parent mass m_parent (GeV)" });
      var txtMp = el("span", { className: "hf3d-sel-chip-txt", text: "" });
      var chipMp = el("span", { className: "hf3d-sel-chip is-mp", title: "Parent mass m_parent (GeV)" }, [txtMp, selMp]);

      var selDm = el("select", { className: "hf3d-sig-sel", title: "Mass splitting \u0394m (GeV)" });
      var txtDm = el("span", { className: "hf3d-sel-chip-txt", text: "" });
      var chipDm = el("span", { className: "hf3d-sel-chip is-dm", title: "Mass splitting \u0394m (GeV)" }, [txtDm, selDm]);

      var selFb = el("select", { className: "hf3d-sig-sel", title: "Signal point" });
      var txtFb = el("span", { className: "hf3d-sel-chip-txt", text: "" });
      var chipFb = el("span", { className: "hf3d-sel-chip is-fallback", title: "Signal point" }, [txtFb, selFb]);

      var btnMpPrev = el("button", { type: "button", className: "hf3d-step-btn is-prev", title: "Previous parent mass", onClick: function () { stepMParent(-1); } }, [el("span", { className: "hf3d-step-glyph", text: "\u2039" })]);
      var btnMpNext = el("button", { type: "button", className: "hf3d-step-btn is-next", title: "Next parent mass", onClick: function () { stepMParent(1); } }, [el("span", { className: "hf3d-step-glyph", text: "\u203a" })]);
      var mpStepper = el("span", { className: "hf3d-stepper" }, [btnMpPrev, chipMp, btnMpNext]);

      var btnDmPrev = el("button", { type: "button", className: "hf3d-step-btn is-prev", title: "Previous \u0394m", onClick: function () { stepDeltaM(-1); } }, [el("span", { className: "hf3d-step-glyph", text: "\u2039" })]);
      var btnDmNext = el("button", { type: "button", className: "hf3d-step-btn is-next", title: "Next \u0394m", onClick: function () { stepDeltaM(1); } }, [el("span", { className: "hf3d-step-glyph", text: "\u203a" })]);
      var dmStepper = el("span", { className: "hf3d-stepper" }, [btnDmPrev, chipDm, btnDmNext]);

      var btnFbPrev = el("button", { type: "button", className: "hf3d-step-btn is-prev", title: "Previous signal point", onClick: function () { stepFallbackSignal(-1); } }, [el("span", { className: "hf3d-step-glyph", text: "\u2039" })]);
      var btnFbNext = el("button", { type: "button", className: "hf3d-step-btn is-next", title: "Next signal point", onClick: function () { stepFallbackSignal(1); } }, [el("span", { className: "hf3d-step-glyph", text: "\u203a" })]);
      var fbStepper = el("span", { className: "hf3d-stepper", style: { display: "none" } }, [btnFbPrev, chipFb, btnFbNext]);

      var lblMp = el("span", { className: "hf3d-sig-lbl", text: "m" });
      var lblDm = el("span", { className: "hf3d-sig-lbl", text: "\u0394m" });

      selM.addEventListener("change", function () { selectModel(selM.value); });
      selMp.addEventListener("change", function () { selectMParent(parseFloat(selMp.value)); });
      selDm.addEventListener("change", function () { selectDeltaM(parseFloat(selDm.value)); });
      selFb.addEventListener("change", function () {
        var info = modelIndex[state.signalModel];
        if (!info) return;
        for (var i = 0; i < info.points.length; i++) {
          if (info.points[i].key === selFb.value) {
            applyActiveSignal(info.points[i], null);
            break;
          }
        }
      });

      var wrap = el("div", { className: "hf3d-sig-inline" }, [
        showDot ? el("span", { className: "hf3d-dot hf3d-dot-sig" }) : null,
        compact ? null : el("span", { className: "hf3d-sig-lbl", text: "Model" }),
        chipM,
        lblMp,
        mpStepper,
        lblDm,
        dmStepper,
        fbStepper
      ]);

      var ctrl = {
        wrap: wrap,
        selM: selM,
        txtM: txtM,
        chipM: chipM,
        selMp: selMp,
        txtMp: txtMp,
        chipMp: chipMp,
        selDm: selDm,
        txtDm: txtDm,
        chipDm: chipDm,
        selFb: selFb,
        txtFb: txtFb,
        chipFb: chipFb,
        mpStepper: mpStepper,
        dmStepper: dmStepper,
        fbStepper: fbStepper,
        btnMpPrev: btnMpPrev,
        btnMpNext: btnMpNext,
        btnDmPrev: btnDmPrev,
        btnDmNext: btnDmNext,
        btnFbPrev: btnFbPrev,
        btnFbNext: btnFbNext,
        lblMp: lblMp,
        lblDm: lblDm,
        flash: function (which) {
          var target = which === "dm" ? chipDm : (which === "mp" ? chipMp : null);
          if (!target) return;
          target.classList.remove("is-snapped");
          void target.offsetWidth;
          target.classList.add("is-snapped");
          setTimeout(function () { target.classList.remove("is-snapped"); }, 650);
        }
      };
      sigCtrlGroups.push(ctrl);
      return ctrl;
    }

    function syncSignalControls() {
      if (!hasSignals) return;
      var info = modelIndex[state.signalModel] || modelIndex[modelOrder[0]];
      if (!info) return;

      for (var g = 0; g < sigCtrlGroups.length; g++) {
        var c = sigCtrlGroups[g];
        if (c.selM.options.length !== modelOrder.length) {
          c.selM.innerHTML = "";
          for (var i = 0; i < modelOrder.length; i++) {
            c.selM.appendChild(el("option", { value: modelOrder[i], text: modelOrder[i] }));
          }
        }
        c.selM.value = state.signalModel;
        c.txtM.textContent = state.signalModel;

        if (info.hasMassGrid) {
          c.lblMp.style.display = "inline";
          c.mpStepper.style.display = "inline-flex";
          c.lblDm.style.display = "inline";
          c.dmStepper.style.display = "inline-flex";
          c.fbStepper.style.display = "none";

          if (c.selMp.getAttribute("data-model") !== state.signalModel) {
            c.selMp.innerHTML = "";
            for (var p = 0; p < info.mParents.length; p++) {
              c.selMp.appendChild(el("option", { value: String(info.mParents[p]), text: info.mParents[p] + " GeV" }));
            }
            c.selMp.setAttribute("data-model", state.signalModel);
          }
          if (c.selDm.getAttribute("data-model") !== state.signalModel) {
            c.selDm.innerHTML = "";
            for (var d = 0; d < info.deltaMs.length; d++) {
              c.selDm.appendChild(el("option", { value: String(info.deltaMs[d]), text: String(info.deltaMs[d]) }));
            }
            c.selDm.setAttribute("data-model", state.signalModel);
          }
          c.selMp.value = String(state.mParent);
          c.selDm.value = String(state.deltaM);
          c.txtMp.textContent = state.mParent !== null ? (state.mParent + " GeV") : "\u2014";
          c.txtDm.textContent = state.deltaM !== null ? String(state.deltaM) : "\u2014";
          var mpIdx = info.mParents.indexOf(state.mParent);
          var dmIdx = info.deltaMs.indexOf(state.deltaM);
          c.btnMpPrev.disabled = mpIdx <= 0;
          c.btnMpNext.disabled = mpIdx < 0 || mpIdx >= info.mParents.length - 1;
          c.btnDmPrev.disabled = dmIdx <= 0;
          c.btnDmNext.disabled = dmIdx < 0 || dmIdx >= info.deltaMs.length - 1;
        } else {
          c.lblMp.style.display = "none";
          c.mpStepper.style.display = "none";
          c.lblDm.style.display = "none";
          c.dmStepper.style.display = "none";
          c.fbStepper.style.display = "inline-flex";

          if (c.selFb.getAttribute("data-model") !== state.signalModel) {
            c.selFb.innerHTML = "";
            for (var f = 0; f < info.points.length; f++) {
              c.selFb.appendChild(el("option", { value: info.points[f].key, text: info.points[f].label }));
            }
            c.selFb.setAttribute("data-model", state.signalModel);
          }
          c.selFb.value = state.signalKey;
          c.txtFb.textContent = state.activeSignal ? state.activeSignal.label : state.signalKey;
          var fbIdx = -1;
          for (var fi2 = 0; fi2 < info.points.length; fi2++) {
            if (info.points[fi2].key === state.signalKey) { fbIdx = fi2; break; }
          }
          c.btnFbPrev.disabled = fbIdx <= 0;
          c.btnFbNext.disabled = fbIdx < 0 || fbIdx >= info.points.length - 1;
        }
      }
    }

    /* Contextual Camera & Z-Scale Controls (live inside the unused center of Stage Header; hidden when N/A!) */
    var camBtns = [
      el("button", { type: "button", className: "hf3d-btn hf3d-btn-sm", text: "Iso", title: "3D Isometric camera", onClick: function () { animateCamera(CAMERA_PRESETS.iso); } }),
      el("button", { type: "button", className: "hf3d-btn hf3d-btn-sm", text: "Front", title: "Front-Low 3D angle", onClick: function () { animateCamera(CAMERA_PRESETS.front); } }),
      el("button", { type: "button", className: "hf3d-btn hf3d-btn-sm", text: "Steep", title: "Steep 3D angle", onClick: function () { animateCamera(CAMERA_PRESETS.steep); } }),
      el("button", { type: "button", className: "hf3d-btn hf3d-btn-sm", text: "High", title: "High oblique 3D angle", onClick: function () { animateCamera(CAMERA_PRESETS.high); } }),
      el("button", { type: "button", className: "hf3d-btn hf3d-btn-sm", text: "\u2212", title: "Zoom out", onClick: function () { zoomBy(0.86); } }),
      el("button", { type: "button", className: "hf3d-btn hf3d-btn-sm", text: "+", title: "Zoom in", onClick: function () { zoomBy(1.16); } }),
      el("button", { type: "button", className: "hf3d-btn hf3d-btn-sm", text: "Reset", title: "Reset camera", onClick: function () { animateCamera(CAMERA_PRESETS.iso); } })
    ];
    var camGroupEl = el("div", { className: "hf3d-cam-group hf3d-is-none" }, camBtns);
    var camScaleSepEl = el("span", { className: "hf3d-pill-sep hf3d-is-none", "aria-hidden": "true" });
    var plotScaleGroupEl = el("div", { className: "hf3d-plot-scale-group hf3d-is-none" }, [
      lblLogZBot,
      hasSignals ? lblMatchZBot : null
    ]);

    /* Row 3: Unified Stage Frame (Shared 36px Header [Yield Table | 3D | 2D] + Contextual Center + ΣS/ΣB) */
    var stageSummaryEl = el("span", { className: "hf3d-stage-summary", text: "" });
    var stageSigBadge = hasSignals
      ? el("span", { className: "hf3d-sum-badge hf3d-sum-sig", text: sigBlobLoading ? "\u03a3S = \u2026" : "\u03a3S = 0" })
      : null;
    var stageBkgBadge = el("span", {
      className: "hf3d-sum-badge hf3d-sum-bkg" + (cap.has_fakes ? "" : " is-no-fake"),
      text: "\u03a3B = 0"
    });
    var btnMinimapReopen = hasLimits
      ? el("button", {
          type: "button",
          className: "hf3d-mm-reopen-btn hf3d-is-none",
          text: "\u00ab Contour \u00b7 \u2014",
          title: "Show 95% CL Exclusion Contour minimap",
          onClick: function () { setMinimapOpen(true); }
        })
      : null;
    var stageHeadEl = el("div", { className: "hf3d-stage-head" }, [
      viewModeSeg,
      el("div", { className: "hf3d-stage-center" }, [
        stageSummaryEl,
        camGroupEl,
        camScaleSepEl,
        plotScaleGroupEl
      ]),
      el("div", { className: "hf3d-stage-badges" }, [stageSigBadge, stageBkgBadge, btnMinimapReopen])
    ]);

    /* 4A. Interactive Yield Table Pane (Default Collapsed: Signal + clickable ▸ Total Bkg) */
    var ytSigCtrl = hasSignals ? createSignalControlGroup(true) : null;
    var ytPartSeg = createBkgPartitionToggle();
    var hasAnyComps = data.processes.length > 0 || data.fakes.length > 0;
    var btnExpandAll = hasAnyComps
      ? el("button", {
          type: "button",
          className: "hf3d-btn hf3d-btn-sm hf3d-expand-btn",
          text: "Expand all",
          title: "Expand or collapse background breakdown rows for all groups",
          onClick: function () {
            var grid = state.grid;
            if (!grid || grid.ny === 0) return;
            var allOpen = areAllGroupsExpanded();
            if (allOpen) {
              state.expandedGroups = {};
            } else {
              for (var gy = 0; gy < grid.ny; gy++) {
                state.expandedGroups[grid.yGroups[gy]] = true;
              }
            }
            syncExpandAllBtn();
            renderYieldTable();
          }
        })
      : null;

    function areAllGroupsExpanded() {
      var grid = state.grid;
      if (!grid || grid.ny === 0) return false;
      for (var gy = 0; gy < grid.ny; gy++) {
        if (!state.expandedGroups[grid.yGroups[gy]]) return false;
      }
      return true;
    }

    function syncExpandAllBtn() {
      if (!btnExpandAll) return;
      var isRatio = hasSignals && (state.qtyMode === "sb" || state.qtyMode === "ssqrtb");
      var compsAll = activePartitionList(data, state.bkgPartition);
      var hasEnabled = false;
      for (var ei = 0; ei < compsAll.length; ei++) {
        if (!state.disabledKeys[compsAll[ei].key]) { hasEnabled = true; break; }
      }
      var canExpand = isRatio || hasEnabled;
      btnExpandAll.disabled = !canExpand;
      btnExpandAll.textContent = (canExpand && areAllGroupsExpanded()) ? "Collapse" : "Expand all";
    }

    var ytLegendPillsWrap = el("div", { style: { display: "inline-flex", alignItems: "center", gap: "5px", flex: "0 0 auto" } });
    var ytSigSep = ytSigCtrl ? el("span", { className: "hf3d-pill-sep", "aria-hidden": "true" }) : null;
    var ytSubBar = el("div", { className: "hf3d-card-legend" }, [
      ytSigCtrl ? ytSigCtrl.wrap : null,
      ytSigSep,
      ytPartSeg,
      ytPartSeg ? el("span", { className: "hf3d-pill-sep", "aria-hidden": "true" }) : null,
      btnExpandAll,
      btnExpandAll ? el("span", { className: "hf3d-pill-sep", "aria-hidden": "true" }) : null,
      ytLegendPillsWrap
    ]);

    var ytTableEl = el("table", { className: "hf3d-yt" });
    var ytThead = el("thead");
    var ytTbody = el("tbody");
    ytTableEl.appendChild(ytThead);
    ytTableEl.appendChild(ytTbody);
    var tableScrollEl = el("div", { className: "hf3d-table-scroll" }, [ytTableEl]);

    var yieldTableCard = el("div", { className: "hf3d-yt-pane" }, [
      ytSubBar,
      tableScrollEl
    ]);

    /* 4B. Side-by-Side 3D / 2D Dual Panes (exact same 36px sub-bar + ch canvas height = 0.0px shift!) */
    var sigGradBar = el("span", { className: "hf3d-grad-bar" });
    var sigGradWrap = el("span", { className: "hf3d-leg-grad" }, [
      el("span", { text: "Low" }),
      sigGradBar,
      el("span", { text: "Peak" })
    ]);
    var sigCardCtrl = hasSignals ? createSignalControlGroup(false) : null;
    var sigPanelTag = el("span", { className: "hf3d-panel-tag" }, [
      el("span", { className: "hf3d-dot hf3d-dot-sig" }),
      el("span", { text: "Signal" })
    ]);
    var sigLegendEl = el("div", { className: "hf3d-card-legend" }, [
      sigPanelTag,
      sigCardCtrl ? sigCardCtrl.wrap : null,
      sigGradWrap
    ]);
    var sigCanvas = el("canvas", { className: "hf3d-canvas hf3d-canvas-sig" });
    var sigWrap = el("div", { className: "hf3d-canvas-wrap" }, [sigCanvas]);
    var sigCard = el("div", { className: "hf3d-pane-col has-divider" }, [
      sigLegendEl,
      sigWrap
    ]);

    var bkgPanelTagLbl = el("span", { text: "Background" });
    var bkgPanelTag = el("span", { className: "hf3d-panel-tag" }, [
      el("span", { className: "hf3d-dot hf3d-dot-bkg" }),
      bkgPanelTagLbl
    ]);
    var bkgPartSegCard = createBkgPartitionToggle();
    var bkgLegendPillsWrap = el("div", { className: "hf3d-leg-pills-wrap" });
    var bkgLegendEl = el("div", { className: "hf3d-card-legend" }, [
      bkgPanelTag,
      bkgPartSegCard,
      bkgPartSegCard ? el("span", { className: "hf3d-pill-sep", "aria-hidden": "true" }) : null,
      bkgLegendPillsWrap
    ]);
    var bkgCanvas = el("canvas", { className: "hf3d-canvas hf3d-canvas-bkg" });
    var bkgWrap = el("div", { className: "hf3d-canvas-wrap" }, [bkgCanvas]);
    var bkgCard = el("div", { className: "hf3d-pane-col" }, [
      bkgLegendEl,
      bkgWrap
    ]);

    var stageGrid = el("div", { className: "hf3d-dual-pane" + (hasSignals ? "" : " is-single") },
      hasSignals ? [sigCard, bkgCard] : [bkgCard]
    );

    var stageWrap = el("div", { className: "hf3d-stage-wrap" }, [yieldTableCard, stageGrid]);

    /* 4C. Optional Collapsible Right-Hand 95% CL Exclusion Contour Minimap (completely omitted when !hasLimits!) */
    var minimapColEl = null;
    var mmRBadgeEl = null;
    var mmZoomResetBtn = null;
    var mmCanvasWrap = null;
    var mmCanvas = null;
    var mmRafPending = false;

    function getActiveVariantObj() {
      if (!state.activeVariantId) return null;
      return variantById[state.activeVariantId] || null;
    }

    function getActiveLimitsId() {
      if (!hasLimits) return "";
      if (hasVariants && state.activeVariantId) {
        for (var ci = 0; ci < data.limits.curves.length; ci++) {
          if (data.limits.curves[ci].id === state.activeVariantId) return state.activeVariantId;
        }
      }
      return data.limits.active_id;
    }

    function getActiveLimitsModel() {
      if (state.signalModel) return state.signalModel;
      if (hasLimits && state.mmFallbackModel) return state.mmFallbackModel;
      if (hasLimits && data.limits.modelOrder && data.limits.modelOrder.length > 0) return data.limits.modelOrder[0];
      return "";
    }

    function updateMinimapHeaderBadge() {
      if (!hasLimits) return;
      var mdl = getActiveLimitsModel();
      var resolved = resolveModelLimits(data.limits, mdl, getActiveLimitsId());
      var pt = (resolved && resolved.activeEntry)
        ? lookupLimitPoint(resolved.activeEntry.mData, state.signalKey, state.mParent, state.deltaM)
        : null;
      var hasVal = Boolean(pt && isFinite(pt.r) && pt.r > 0);
      var isExcl = hasVal && pt.r < 1.0;
      var rStr = hasVal ? fmtRVal(pt.r) : "\u2014";
      if (mmRBadgeEl) {
        mmRBadgeEl.textContent = "r = " + rStr;
        mmRBadgeEl.classList.toggle("is-excl", isExcl);
        mmRBadgeEl.classList.toggle("is-not-excl", hasVal && !isExcl);
        mmRBadgeEl.title = hasVal
          ? ("Active point expected 95% CL r = " + pt.r.toFixed(3) + (isExcl ? " (excluded)" : " (not excluded)"))
          : "No 95% CL limit value at active signal point";
      }
      if (btnMinimapReopen) {
        btnMinimapReopen.textContent = "\u00ab Contour \u00b7 " + rStr;
        btnMinimapReopen.classList.toggle("is-excl", isExcl);
      }
      if (mmZoomResetBtn) {
        mmZoomResetBtn.classList.toggle("is-visible", Boolean(state.mmView && state.mmView.isZoomed));
      }
    }

    function resetMinimapZoom() {
      if (!hasLimits) return;
      state.mmView = null;
      updateMinimapHeaderBadge();
      scheduleMinimapRender();
    }

    function selectSignalFromLimitPoint(pt) {
      if (!pt || !hasSignals) return;
      var mdl = getActiveLimitsModel();
      var info = modelIndex[mdl];
      if (!info || info.points.length === 0) return;
      if (pt.k) {
        for (var i = 0; i < info.points.length; i++) {
          if (info.points[i].key === pt.k) {
            applyActiveSignal(info.points[i], null);
            return;
          }
        }
      }
      if (info.hasMassGrid) {
        var exact = info.byPair[pt.m + "|" + pt.dm];
        if (exact) {
          applyActiveSignal(exact, null);
          return;
        }
        var best = null;
        var bestDist = Infinity;
        for (var j = 0; j < info.points.length; j++) {
          var spt = info.points[j];
          if (spt.m_parent === null || spt.delta_m === null) continue;
          var d = Math.abs(spt.m_parent - pt.m) / 50 + Math.abs(spt.delta_m - pt.dm) / 5;
          if (d < bestDist) { bestDist = d; best = spt; }
        }
        if (best) applyActiveSignal(best, null);
      }
    }

    function renderMinimapNow() {
      if (!hasLimits || !state.minimapOpen || !mmCanvas || !mmCanvasWrap) return;
      var rect = mmCanvasWrap.getBoundingClientRect();
      var cssW = Math.round(rect.width);
      var cssH = Math.round(rect.height);
      if (cssW < 40 || cssH < 40) return;
      var dpr = Math.min(window.devicePixelRatio || 1, 2.5);
      var targetW = Math.round(cssW * dpr);
      var targetH = Math.round(cssH * dpr);
      if (mmCanvas.width !== targetW || mmCanvas.height !== targetH) {
        mmCanvas.width = targetW;
        mmCanvas.height = targetH;
      }
      var ctx = mmCanvas.getContext("2d");
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      var mdl = getActiveLimitsModel();
      if (state.mmView && state.mmView.model !== mdl) {
        state.mmView = null;
      }
      var theme = THEMES[state.theme] || THEMES.cms_light;
      state.mmGeom = renderContourCanvas(
        ctx, cssW, cssH,
        data.limits, mdl, getActiveLimitsId(),
        state.mmView, state.activeSignal, state.mmHoverPt,
        data, state, theme, false
      );
      updateMinimapHeaderBadge();
    }

    function scheduleMinimapRender() {
      if (!hasLimits || !state.minimapOpen) return;
      if (mmRafPending) return;
      mmRafPending = true;
      window.requestAnimationFrame(function () {
        mmRafPending = false;
        renderMinimapNow();
      });
    }

    function syncMinimapVisibility() {
      if (!hasLimits) return;
      var open = Boolean(state.minimapOpen);
      stageShell.classList.toggle("is-minimap-open", open);
      if (minimapColEl) minimapColEl.classList.toggle("is-collapsed", !open);
      if (btnMinimapReopen) btnMinimapReopen.classList.toggle("hf3d-is-none", open);
      if (ytSigCtrl) ytSigCtrl.wrap.classList.toggle("hf3d-is-none", open);
      if (ytSigSep) ytSigSep.classList.toggle("hf3d-is-none", open);
      if (sigCardCtrl) sigCardCtrl.wrap.classList.toggle("hf3d-is-none", open);
      if (bkgPanelTagLbl) bkgPanelTagLbl.textContent = open ? "Bkg" : "Background";
      if (shareLabelBot) shareLabelBot.textContent = open ? "Share Scale" : "Share Yield Scale";
    }

    function setMinimapOpen(open) {
      if (!hasLimits) return;
      var next = Boolean(open);
      if (state.minimapOpen === next) return;
      state.minimapOpen = next;
      state.mmHoverPt = null;
      syncMinimapVisibility();
      syncStageHeight();
      updateMinimapHeaderBadge();
      if (state.viewMode === "table") {
        renderYieldTable();
      } else {
        renderBothCanvases();
      }
      scheduleHistRender();
      if (next) scheduleMinimapRender();
    }

    var stageShellChildren;
    if (hasLimits) {
      mmRBadgeEl = el("span", { className: "hf3d-mm-r-badge", text: "r = \u2014" });
      mmZoomResetBtn = el("button", {
        type: "button",
        className: "hf3d-mm-zoom-btn",
        text: "1\u00d7",
        title: "Reset exclusion contour zoom",
        onClick: function () { resetMinimapZoom(); }
      });
      var mmCollapseBtn = el("button", {
        type: "button",
        className: "hf3d-mm-collapse-btn",
        text: "\u00bb",
        title: "Collapse 95% CL Exclusion minimap",
        onClick: function () { setMinimapOpen(false); }
      });
      var mmHeadEl = el("div", { className: "hf3d-mm-head" }, [
        el("span", { className: "hf3d-mm-title", text: "95% CL Exclusion" }),
        el("div", { className: "hf3d-mm-head-right" }, [mmRBadgeEl, mmZoomResetBtn, mmCollapseBtn])
      ]);

      var mmSigBarContent = null;
      if (hasSignals) {
        var mmSigCtrl = createSignalControlGroup(true, true);
        mmSigBarContent = mmSigCtrl.wrap;
      } else if (data.limits.modelOrder && data.limits.modelOrder.length > 0) {
        var selLimMdl = el("select", { className: "hf3d-sig-sel", title: "Limit signal model" },
          data.limits.modelOrder.map(function (mk) { return el("option", { value: mk, text: mk }); })
        );
        selLimMdl.value = state.mmFallbackModel;
        var txtLimMdl = el("span", { className: "hf3d-sel-chip-txt", text: state.mmFallbackModel });
        selLimMdl.addEventListener("change", function () {
          state.mmFallbackModel = selLimMdl.value;
          txtLimMdl.textContent = state.mmFallbackModel;
          state.mmView = null;
          state.mmHoverPt = null;
          updateMinimapHeaderBadge();
          scheduleMinimapRender();
        });
        mmSigBarContent = el("div", { className: "hf3d-sig-inline" }, [
          el("span", { className: "hf3d-sig-lbl", text: "Model" }),
          el("span", { className: "hf3d-sel-chip is-model" }, [txtLimMdl, selLimMdl])
        ]);
      }
      var mmSigBarEl = el("div", { className: "hf3d-mm-sigbar" }, [mmSigBarContent]);

      mmCanvas = el("canvas", {
        className: "hf3d-mm-canvas",
        title: "Click any mass point to inspect \u00b7 Scroll to zoom \u00b7 Drag to pan \u00b7 Double-click to reset"
      });
      mmCanvasWrap = el("div", { className: "hf3d-mm-canvas-wrap" }, [mmCanvas]);
      minimapColEl = el("div", { className: "hf3d-minimap-col" }, [mmHeadEl, mmSigBarEl, mmCanvasWrap]);

      var stageLeftEl = el("div", { className: "hf3d-stage-left" }, [stageHeadEl, stageWrap]);
      var topBandEl = el("div", { className: "hf3d-top-band" }, [stageLeftEl, minimapColEl]);
      stageShellChildren = [topBandEl, inspectorEl];
    } else {
      stageShellChildren = [stageHeadEl, stageWrap, inspectorEl];
    }

    var initHistsMetaSrc = data.anyBinHistsGz || data.binHistsGz;
    var stageShell = el("div", {
      className: "hf3d-stage-shell" + (initHistsMetaSrc ? " has-hists" : "") + (hasLimits ? " is-minimap-open" : "")
    }, stageShellChildren);
    root.appendChild(stageShell);

    /* Attach Minimap Pointer / Wheel / Pan / Click-to-Snap Interactions */
    if (hasLimits && mmCanvas) {
      var mmDrag = { active: false, moved: false, startX: 0, startY: 0, startView: null };

      function findNearestLimitPoint(mx, my, maxRadiusPx) {
        var g = state.mmGeom;
        if (!g || !g.allPoints || g.allPoints.length === 0) return null;
        if (mx < g.plotL - 8 || mx > g.plotR + 8 || my < g.plotT - 8 || my > g.plotB + 8) return null;
        var xSpan = g.xMax - g.xMin;
        var ySpan = g.yMax - g.yMin;
        if (!(xSpan > 0 && ySpan > 0)) return null;
        var best = null;
        var bestD2 = maxRadiusPx * maxRadiusPx;
        for (var i = 0; i < g.allPoints.length; i++) {
          var p = g.allPoints[i];
          var px = g.plotL + ((p.m - g.xMin) / xSpan) * g.plotW;
          var py = g.plotB - ((p.dm - g.yMin) / ySpan) * g.plotH;
          if (px < g.plotL - 4 || px > g.plotR + 4 || py < g.plotT - 4 || py > g.plotB + 4) continue;
          var dx = px - mx;
          var dy = py - my;
          var d2 = dx * dx + dy * dy;
          if (d2 < bestD2) { bestD2 = d2; best = p; }
        }
        return best;
      }

      mmCanvas.addEventListener("wheel", function (ev) {
        var g = state.mmGeom;
        if (!g || !g.baseXRange || !g.baseYRange) return;
        ev.preventDefault();
        var rect = mmCanvas.getBoundingClientRect();
        var mx = ev.clientX - rect.left;
        var my = ev.clientY - rect.top;
        var fx = clamp((mx - g.plotL) / g.plotW, 0, 1);
        var fy = clamp((g.plotB - my) / g.plotH, 0, 1);
        var curXMin = g.xMin, curXMax = g.xMax;
        var curYMin = g.yMin, curYMax = g.yMax;
        var baseXMin = g.baseXRange[0], baseXMax = g.baseXRange[1];
        var baseYMin = g.baseYRange[0], baseYMax = g.baseYRange[1];
        var baseSpanX = baseXMax - baseXMin;
        var baseSpanY = baseYMax - baseYMin;
        var factor = ev.deltaY < 0 ? 0.80 : 1.25;
        var newSpanX = clamp((curXMax - curXMin) * factor, baseSpanX * 0.08, baseSpanX);
        var newSpanY = clamp((curYMax - curYMin) * factor, baseSpanY * 0.08, baseSpanY);
        var pivotX = curXMin + fx * (curXMax - curXMin);
        var pivotY = curYMin + fy * (curYMax - curYMin);
        var nxMin = pivotX - fx * newSpanX;
        var nxMax = nxMin + newSpanX;
        var nyMin = pivotY - fy * newSpanY;
        var nyMax = nyMin + newSpanY;
        if (nxMin < baseXMin) { nxMax += (baseXMin - nxMin); nxMin = baseXMin; }
        if (nxMax > baseXMax) { nxMin -= (nxMax - baseXMax); nxMax = baseXMax; }
        if (nyMin < baseYMin) { nyMax += (baseYMin - nyMin); nyMin = baseYMin; }
        if (nyMax > baseYMax) { nyMin -= (nyMax - baseYMax); nyMax = baseYMax; }
        nxMin = Math.max(baseXMin, nxMin);
        nxMax = Math.min(baseXMax, nxMax);
        nyMin = Math.max(baseYMin, nyMin);
        nyMax = Math.min(baseYMax, nyMax);
        var zoomed = (nxMax - nxMin) < baseSpanX * 0.992 || (nyMax - nyMin) < baseSpanY * 0.992;
        if (!zoomed) {
          state.mmView = null;
        } else {
          state.mmView = {
            model: getActiveLimitsModel(),
            xMin: nxMin, xMax: nxMax, yMin: nyMin, yMax: nyMax,
            isZoomed: true
          };
        }
        updateMinimapHeaderBadge();
        scheduleMinimapRender();
      }, { passive: false });

      mmCanvas.addEventListener("pointerdown", function (ev) {
        if (ev.button !== 0 || !state.mmGeom) return;
        mmDrag.active = true;
        mmDrag.moved = false;
        mmDrag.startX = ev.clientX;
        mmDrag.startY = ev.clientY;
        mmDrag.startView = state.mmView ? {
          xMin: state.mmView.xMin, xMax: state.mmView.xMax,
          yMin: state.mmView.yMin, yMax: state.mmView.yMax
        } : null;
        if (mmCanvas.setPointerCapture) {
          try { mmCanvas.setPointerCapture(ev.pointerId); } catch (e) { /* ignore */ }
        }
      });

      mmCanvas.addEventListener("pointermove", function (ev) {
        var g = state.mmGeom;
        if (!g) return;
        var rect = mmCanvas.getBoundingClientRect();
        var mx = ev.clientX - rect.left;
        var my = ev.clientY - rect.top;

        if (mmDrag.active && mmDrag.startView && state.mmView && state.mmView.isZoomed) {
          var dxPx = ev.clientX - mmDrag.startX;
          var dyPx = ev.clientY - mmDrag.startY;
          if (Math.hypot(dxPx, dyPx) > 4) mmDrag.moved = true;
          if (mmDrag.moved) {
            mmCanvas.classList.add("is-dragging");
            var spanX = mmDrag.startView.xMax - mmDrag.startView.xMin;
            var spanY = mmDrag.startView.yMax - mmDrag.startView.yMin;
            var dX = -(dxPx / g.plotW) * spanX;
            var dY = (dyPx / g.plotH) * spanY;
            var bX0 = g.baseXRange[0], bX1 = g.baseXRange[1];
            var bY0 = g.baseYRange[0], bY1 = g.baseYRange[1];
            var nx0 = clamp(mmDrag.startView.xMin + dX, bX0, bX1 - spanX);
            var ny0 = clamp(mmDrag.startView.yMin + dY, bY0, bY1 - spanY);
            state.mmView.xMin = nx0;
            state.mmView.xMax = nx0 + spanX;
            state.mmView.yMin = ny0;
            state.mmView.yMax = ny0 + spanY;
            state.mmHoverPt = null;
            scheduleMinimapRender();
            return;
          }
        }

        var hitPt = findNearestLimitPoint(mx, my, 18);
        var isZoomedNow = Boolean(state.mmView && state.mmView.isZoomed);
        mmCanvas.classList.toggle("is-hovering", Boolean(hitPt));
        mmCanvas.classList.toggle("is-pannable", !hitPt && isZoomedNow);
        if (hitPt !== state.mmHoverPt) {
          state.mmHoverPt = hitPt;
          scheduleMinimapRender();
        }
      });

      mmCanvas.addEventListener("pointerup", function (ev) {
        var wasActive = mmDrag.active;
        var wasMoved = mmDrag.moved;
        mmDrag.active = false;
        mmDrag.moved = false;
        mmCanvas.classList.remove("is-dragging");
        if (mmCanvas.releasePointerCapture) {
          try { mmCanvas.releasePointerCapture(ev.pointerId); } catch (e) { /* ignore */ }
        }
        if (wasActive && !wasMoved) {
          var rect = mmCanvas.getBoundingClientRect();
          var mx = ev.clientX - rect.left;
          var my = ev.clientY - rect.top;
          var clickedPt = findNearestLimitPoint(mx, my, 22);
          if (clickedPt) selectSignalFromLimitPoint(clickedPt);
        }
      });

      mmCanvas.addEventListener("pointerleave", function () {
        if (mmDrag.active) return;
        mmCanvas.classList.remove("is-hovering");
        mmCanvas.classList.remove("is-pannable");
        if (state.mmHoverPt !== null) {
          state.mmHoverPt = null;
          scheduleMinimapRender();
        }
      });

      mmCanvas.addEventListener("dblclick", function (ev) {
        ev.preventDefault();
        resetMinimapZoom();
      });
    }

    function syncBottomBarControls() {
      var is3d = state.viewMode === "3d";
      var is2d = state.viewMode === "2d";
      var isTable = state.viewMode === "table";

      /* Show camera/scale ONLY when applicable inside the fixed-height Stage Header (0.0px shift!) */
      stageSummaryEl.classList.toggle("hf3d-is-none", is3d);
      camGroupEl.classList.toggle("hf3d-is-none", !is3d);
      camScaleSepEl.classList.toggle("hf3d-is-none", !is3d && !is2d);
      plotScaleGroupEl.classList.toggle("hf3d-is-none", isTable);

      var diffUnits = state.qtyMode === "sb" || state.qtyMode === "ssqrtb";
      var shareDisabled = isTable || diffUnits;
      chkLogZBot.disabled = isTable;
      lblLogZBot.classList.toggle("is-disabled", isTable);
      chkMatchZBot.disabled = shareDisabled;
      lblMatchZBot.classList.toggle("is-disabled", shareDisabled);
      chkMatchZPop.disabled = diffUnits;
      lblMatchZPop.classList.toggle("is-disabled", diffUnits);
    }

    /* 1D CMS Kinematic Distributions mounted directly inside the unified continuous workspace shell */
    var histShellEl = null;
    var histCanvasItems = [];
    var histRafPending = false;
    var histVarsMeta = [];

    if (initHistsMetaSrc) {
      histVarsMeta = initHistsMetaSrc.variables.map(function (v, vi) {
        var edges = Array.isArray(v.edges) ? v.edges.map(Number) : [];
        return {
          idx: vi,
          key: String(v.key || ("var_" + vi)),
          label: cleanLatexText(v.label || v.key || ("Var " + (vi + 1))),
          xlabel: cleanLatexText(v.xlabel || v.label || v.key || ""),
          ylabel_unit: cleanLatexText(v.ylabel_unit || ""),
          edges: edges,
          nb: Math.max(0, edges.length - 1),
          vlines: Array.isArray(v.vlines) ? v.vlines : [],
          slot_offset: typeof v.slot_offset === "number" ? v.slot_offset : 0,
          n_slots: typeof v.n_slots === "number" ? v.n_slots : (Math.max(0, edges.length - 1) + 2)
        };
      });

      var btnHistLin = el("button", {
        type: "button",
        className: "hf3d-seg-btn" + (!state.histLogY ? " is-active" : ""),
        text: "Lin",
        title: "Linear Y scale",
        onClick: function () { setHistLogY(false); }
      });
      var btnHistLog = el("button", {
        type: "button",
        className: "hf3d-seg-btn" + (state.histLogY ? " is-active" : ""),
        text: "Log Y",
        title: "Logarithmic Y scale",
        onClick: function () { setHistLogY(true); }
      });
      var btnHistWt = el("button", {
        type: "button",
        className: "hf3d-seg-btn" + (!state.histNorm ? " is-active" : ""),
        text: "Weighted",
        title: "Weighted event yields",
        onClick: function () { setHistNorm(false); }
      });
      var btnHistNorm = el("button", {
        type: "button",
        className: "hf3d-seg-btn" + (state.histNorm ? " is-active" : ""),
        text: "Norm",
        title: "Normalized shape (unit area)",
        onClick: function () { setHistNorm(true); }
      });

      var chkHistUF = el("input", { type: "checkbox" });
      chkHistUF.checked = state.histShowUF;
      var lblHistUF = el("label", {
        className: "hf3d-check" + (state.histShowUF ? " is-checked" : ""),
        title: "Show underflow statistics box"
      }, [chkHistUF, "UF"]);
      chkHistUF.addEventListener("change", function () {
        state.histShowUF = Boolean(chkHistUF.checked);
        lblHistUF.classList.toggle("is-checked", state.histShowUF);
        scheduleHistRender();
      });

      var chkHistOF = el("input", { type: "checkbox" });
      chkHistOF.checked = state.histShowOF;
      var lblHistOF = el("label", {
        className: "hf3d-check" + (state.histShowOF ? " is-checked" : ""),
        title: "Show overflow statistics box"
      }, [chkHistOF, "OF"]);
      chkHistOF.addEventListener("change", function () {
        state.histShowOF = Boolean(chkHistOF.checked);
        lblHistOF.classList.toggle("is-checked", state.histShowOF);
        scheduleHistRender();
      });

      function setHistLogY(val) {
        if (state.histLogY === val) return;
        state.histLogY = val;
        btnHistLin.classList.toggle("is-active", !val);
        btnHistLog.classList.toggle("is-active", val);
        scheduleHistRender();
      }

      function setHistNorm(val) {
        if (state.histNorm === val) return;
        state.histNorm = val;
        btnHistWt.classList.toggle("is-active", !val);
        btnHistNorm.classList.toggle("is-active", val);
        scheduleHistRender();
      }

      var histControlsEl = el("div", { className: "hf3d-hists-controls" }, [
        lblHistUF,
        lblHistOF,
        el("div", { className: "hf3d-seg", role: "group", "aria-label": "Y Scale" }, [btnHistLin, btnHistLog]),
        el("div", { className: "hf3d-seg", role: "group", "aria-label": "Normalization" }, [btnHistWt, btnHistNorm])
      ]);
      var histFootEl = el("div", { className: "hf3d-hists-foot" }, [histControlsEl]);

      var histGridCols = [];
      for (var hvi = 0; hvi < histVarsMeta.length; hvi++) {
        var hCanvas = el("canvas", { className: "hf3d-hist-canvas" });
        var hCol = el("div", { className: "hf3d-hist-col" }, [hCanvas]);
        histCanvasItems.push({ canvas: hCanvas, wrap: hCol, meta: histVarsMeta[hvi] });
        histGridCols.push(hCol);
      }

      var histGridEl = el("div", {
        className: "hf3d-hists-grid" + (histVarsMeta.length === 1 ? " is-single" : "")
      }, histGridCols);

      histShellEl = histGridEl;
      stageShell.appendChild(histGridEl);
      stageShell.appendChild(histFootEl);
    }

    function sizeFixedCanvas(canvas, wrap, fixedH) {
      var rect = wrap.getBoundingClientRect();
      var cssW = Math.max(240, Math.round(rect.width));
      var cssH = fixedH;
      var dpr = Math.min(window.devicePixelRatio || 1, 2.5);
      var targetW = Math.round(cssW * dpr);
      var targetH = Math.round(cssH * dpr);
      if (canvas.width !== targetW || canvas.height !== targetH) {
        canvas.width = targetW;
        canvas.height = targetH;
      }
      var ctx = canvas.getContext("2d");
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      return { ctx: ctx, w: cssW, h: cssH };
    }

    function renderBinHistsNow() {
      if (!histShellEl || histCanvasItems.length === 0) return;
      var grid = state.grid;
      var activeIdx = state.pinnedCellIdx >= 0 ? state.pinnedCellIdx : state.hoverCellIdx;
      var cell = (grid && activeIdx >= 0 && grid.cells[activeIdx]) ? grid.cells[activeIdx] : null;
      var theme = THEMES[state.theme] || THEMES.cms_light;

      var perVar = (decodedBinHists && cell)
        ? extractCellHists(decodedBinHists, cell, data, state, sigBuffers)
        : null;

      for (var i = 0; i < histCanvasItems.length; i++) {
        var it = histCanvasItems[i];
        var vMeta = (decodedBinHists && decodedBinHists.variables[i]) ? decodedBinHists.variables[i] : it.meta;
        var surf = sizeFixedCanvas(it.canvas, it.wrap, 238);
        render1DHistCanvas(surf.ctx, surf.w, surf.h, vMeta, perVar ? perVar[i] : null, cell, state, data, theme, binHistsLoading, false);
      }
    }

    function scheduleHistRender() {
      if (!histShellEl) return;
      if (histRafPending) return;
      histRafPending = true;
      window.requestAnimationFrame(function () {
        histRafPending = false;
        renderBinHistsNow();
      });
    }

    /* Row 6: Collapsible Top Bins Drawer (capability-gated Fakes columns & sort option) */
    var selTopSort = el("select", null, [
      hasSignals ? el("option", { value: "signal", text: "Signal S" }) : null,
      hasSignals ? el("option", { value: "s_sqrt_b", text: "S / \u221aB" }) : null,
      cap.has_fakes ? el("option", { value: "fakes", text: "Fakes" }) : null,
      el("option", { value: "bkg", text: "Total Bkg" })
    ]);
    selTopSort.value = state.topSort;
    var topSummaryMeta = el("span", { style: { fontWeight: "500", color: "var(--hf-muted)", fontSize: "11.5px" } });
    var topTbody = el("tbody");

    var drawerEl = el("details", { className: "hf3d-drawer" }, [
      el("summary", null, [
        el("span", null, [
          el("span", { className: "hf3d-drawer-caret", text: "\u25b8" }),
          "Top Bins Summary (Hover or Click Row to Highlight)"
        ]),
        topSummaryMeta
      ]),
      el("div", { className: "hf3d-drawer-body" }, [
        el("div", { className: "hf3d-drawer-tools" }, [
          el("span", { text: "Showing top 10 bins in active slice" }),
          el("span", { style: { display: "inline-flex", alignItems: "center", gap: "6px" } }, [
            el("span", { text: "Sort by:" }),
            selTopSort
          ])
        ]),
        el("div", { className: "hf3d-tbl-wrap" }, [
          el("table", { className: "hf3d-tbl" }, [
            el("thead", null, [
              el("tr", null, [
                el("th", { className: "num", text: "#" }),
                el("th", { className: "txt", text: "Bin" }),
                hasSignals ? el("th", { className: "num", text: "Signal S" }) : null,
                el("th", { className: "num", text: "Total Bkg" }),
                cap.has_fakes ? el("th", { className: "num", text: "Fakes" }) : null,
                cap.has_fakes ? el("th", { className: "num", text: "Fake %" }) : null,
                hasSignals ? el("th", { className: "num", text: "S / \u221aB" }) : null
              ])
            ]),
            topTbody
          ])
        ])
      ])
    ]);
    root.appendChild(drawerEl);

    /* Bottom Controls Table */
    function makeKbd(label) {
      return el("kbd", { className: "hf3d-kbd", text: label });
    }
    var controlsRows = [
      [[makeKbd("\u2190"), makeKbd("\u2192"), makeKbd("\u2191"), makeKbd("\u2193")], "Move bin selection across the Yield Table (including collapsed regions), 3D, and 2D views"],
      [[makeKbd("Space")], "Toggle between Yield Table and 3D view"],
      [[makeKbd("Enter"), " / ", makeKbd("C")], "Expand or collapse the selected column region in the Yield Table"],
      [[makeKbd("Tab")], "Expand or collapse the background breakdown for the selected row group in the Yield Table"],
      [[makeKbd("Esc")], "Unselect active bin, or close an open menu / dialog"]
    ];
    if (hasVariants) {
      var maxNumKey = String(Math.min(9, data.variants.length));
      controlsRows.unshift([
        [makeKbd("1"), "\u2013", makeKbd(maxNumKey), " / ", makeKbd("["), makeKbd("]")],
        "Switch directly to or cycle between compared lepton IDs"
      ]);
    }
    var controlsCardEl = el("div", { className: "hf3d-controls-card" }, [
      el("div", { className: "hf3d-controls-head", text: "Controls" }),
      el("table", { className: "hf3d-controls-tbl" }, [
        el("thead", null, [
          el("tr", null, [
            el("th", { text: "Key" }),
            el("th", { text: "Action" })
          ])
        ]),
        el("tbody", null, controlsRows.map(function (row) {
          return el("tr", null, [
            el("td", null, row[0]),
            el("td", { text: row[1] })
          ]);
        }))
      ])
    ]);
    root.appendChild(controlsCardEl);

    /* ── Stage Height Sync (Flush Table height:auto + capped max-height; fixed 3D/2D canvases) */
    function syncStageHeight() {
      var totalW = Math.max(300, Math.round(stageWrap.getBoundingClientRect().width));
      var stacked = hasSignals && (window.innerWidth <= 920 || totalW <= 660);
      stageGrid.classList.toggle("is-stacked", stacked);
      var halfW = (!stacked && hasSignals) ? Math.round(totalW * 0.5) : totalW;
      var ch = Math.max(284, Math.min(314, Math.round(halfW * 0.50)));
      state.stageCanvasH = ch;
      if (state.viewMode === "table") {
        stageWrap.style.height = "auto";
        tableScrollEl.style.height = "auto";
        tableScrollEl.style.maxHeight = ch + "px";
      } else {
        stageWrap.style.height = stacked ? "auto" : (ch + 32) + "px";
      }
      sigWrap.style.height = ch + "px";
      bkgWrap.style.height = ch + "px";
    }

    function colGroupCount(grid, blkKey) {
      if (!grid || grid.nx <= 0) return 0;
      var cnt = 0;
      var target = String(blkKey);
      for (var ix = 0; ix < grid.nx; ix++) {
        if (String(grid.xGroups[ix]) === target) cnt++;
      }
      return cnt;
    }

    function isColGroupCollapsed(colDim, blkKey, count) {
      if (count <= 1) return false;
      var sk = colGrpStateKey(colDim, blkKey);
      if (Object.prototype.hasOwnProperty.call(state.collapsedColGroups, sk)) {
        return Boolean(state.collapsedColGroups[sk]);
      }
      return true;
    }

    function findCollapsedTarget(cIdx) {
      var grid = state.grid;
      if (!grid || cIdx < 0 || !grid.cells[cIdx] || grid.nx <= 0) return null;
      var ix = cIdx % grid.nx;
      var iy = Math.floor(cIdx / grid.nx);
      var gk = String(grid.xGroups[ix]);
      if (!isColGroupCollapsed(state.colDim, gk, colGroupCount(grid, gk))) return null;
      return { iy: iy, gk: gk, blkAttr: iy + "|" + gk };
    }

    function pickRepCellInColBlk(blkAttr) {
      var grid = state.grid;
      if (!grid || !blkAttr || grid.nx <= 0) return -1;
      var sep = blkAttr.indexOf("|");
      if (sep < 0) return -1;
      var iy = parseInt(blkAttr.slice(0, sep), 10);
      var gk = blkAttr.slice(sep + 1);
      if (isNaN(iy) || iy < 0 || iy >= grid.ny) return -1;
      var bestIdx = -1;
      var bestSig = -1;
      var bestBkg = -1;
      for (var ix = 0; ix < grid.nx; ix++) {
        if (String(grid.xGroups[ix]) !== gk) continue;
        var cIdx = iy * grid.nx + ix;
        var c = grid.cells[cIdx];
        if (!c) continue;
        if (hasSignals && c.sig > bestSig) {
          bestSig = c.sig;
          bestBkg = c.total_bkg;
          bestIdx = cIdx;
        } else if (bestSig <= 0 && c.total_bkg > bestBkg) {
          bestBkg = c.total_bkg;
          bestIdx = cIdx;
        } else if (bestIdx < 0) {
          bestIdx = cIdx;
        }
      }
      return bestIdx;
    }

    function scrollCellIntoTable(cIdx) {
      if (state.viewMode !== "table" || cIdx < 0) return;
      var cellEl = ytTbody.querySelector('td[data-cidx="' + cIdx + '"]');
      if (!cellEl) {
        var cTgt = findCollapsedTarget(cIdx);
        if (cTgt) {
          var cAll = ytTbody.querySelectorAll("td[data-colblk]");
          for (var ciS = 0; ciS < cAll.length; ciS++) {
            if (cAll[ciS].getAttribute("data-colblk") === cTgt.blkAttr) {
              cellEl = cAll[ciS];
              break;
            }
          }
        }
      }
      if (!cellEl) return;
      var stickyLeftW = 286;
      var stickyTopH = ytThead.offsetHeight || 52;
      var left = cellEl.offsetLeft;
      var right = left + cellEl.offsetWidth;
      var viewL = tableScrollEl.scrollLeft + stickyLeftW;
      var viewR = tableScrollEl.scrollLeft + tableScrollEl.clientWidth;
      if (left < viewL) {
        tableScrollEl.scrollLeft = Math.max(0, left - stickyLeftW - 12);
      } else if (right > viewR) {
        tableScrollEl.scrollLeft = Math.max(0, right - tableScrollEl.clientWidth + 16);
      }
      var top = cellEl.offsetTop;
      var viewT = tableScrollEl.scrollTop + stickyTopH;
      var viewB = tableScrollEl.scrollTop + tableScrollEl.clientHeight;
      if (top < viewT || top + 40 > viewB) {
        tableScrollEl.scrollTop = Math.max(0, top - stickyTopH - 12);
      }
    }

    function updateYieldTableHighlights() {
      var prevH = ytTbody.querySelectorAll(".is-hover-col");
      for (var i = 0; i < prevH.length; i++) prevH[i].classList.remove("is-hover-col");
      var prevP = ytTbody.querySelectorAll(".is-pin-col");
      for (var j = 0; j < prevP.length; j++) prevP[j].classList.remove("is-pin-col");
      var prevHeadH = ytThead.querySelectorAll(".is-hover-col");
      for (var ih = 0; ih < prevHeadH.length; ih++) prevHeadH[ih].classList.remove("is-hover-col");
      var prevHeadP = ytThead.querySelectorAll(".is-pin-col");
      for (var jh = 0; jh < prevHeadP.length; jh++) prevHeadP[jh].classList.remove("is-pin-col");

      function applyHiClass(cIdx, cls) {
        if (cIdx < 0) return;
        var direct = ytTbody.querySelectorAll('[data-cidx="' + cIdx + '"]');
        if (direct.length > 0) {
          for (var d0 = 0; d0 < direct.length; d0++) direct[d0].classList.add(cls);
          return;
        }
        var tgt = findCollapsedTarget(cIdx);
        if (!tgt) return;
        var cTds = ytTbody.querySelectorAll("td[data-colblk]");
        for (var c0 = 0; c0 < cTds.length; c0++) {
          if (cTds[c0].getAttribute("data-colblk") === tgt.blkAttr) cTds[c0].classList.add(cls);
        }
        var cThs = ytThead.querySelectorAll("th[data-toggle-colgrp]");
        for (var t0 = 0; t0 < cThs.length; t0++) {
          if (cThs[t0].getAttribute("data-toggle-colgrp") === tgt.gk) cThs[t0].classList.add(cls);
        }
      }

      applyHiClass(state.hoverCellIdx, "is-hover-col");
      applyHiClass(state.pinnedCellIdx, "is-pin-col");
    }

    function colGrpStateKey(colDim, blkKey) {
      return String(colDim) + "::" + String(blkKey);
    }

    function buildVisibleTableCols(grid) {
      var vis = [];
      var ix = 0;
      while (ix < grid.nx) {
        var gk = grid.xGroups[ix];
        var end = ix + 1;
        while (end < grid.nx && grid.xGroups[end] === gk) end++;
        var cnt = end - ix;
        if (isColGroupCollapsed(state.colDim, gk, cnt)) {
          vis.push({ collapsed: true, key: gk, start: ix, count: cnt });
        } else {
          for (var k = ix; k < end; k++) {
            vis.push({ collapsed: false, key: gk, start: k, count: 1 });
          }
        }
        ix = end;
      }
      return vis;
    }

    function toggleColGroupForCell(cIdx) {
      var grid = state.grid;
      if (!grid || cIdx < 0 || !grid.cells[cIdx] || grid.nx <= 0) return false;
      var ix = cIdx % grid.nx;
      var gk = grid.xGroups[ix];
      var cnt = colGroupCount(grid, gk);
      if (cnt <= 1) return false;
      var sk = colGrpStateKey(state.colDim, gk);
      state.collapsedColGroups[sk] = !isColGroupCollapsed(state.colDim, gk, cnt);
      renderYieldTable();
      scrollCellIntoTable(cIdx);
      return true;
    }

    function renderYieldTable() {
      var prevSL = tableScrollEl ? tableScrollEl.scrollLeft : 0;
      var prevST = tableScrollEl ? tableScrollEl.scrollTop : 0;
      ytThead.innerHTML = "";
      ytTbody.innerHTML = "";
      var grid = state.grid;
      if (!grid || grid.nx === 0 || grid.ny === 0) {
        ytTbody.appendChild(el("tr", null, [
          el("td", { className: "hf3d-empty", colSpan: "4", text: "No bins in active slice." })
        ]));
        return;
      }

      var qtyMode = state.qtyMode || "weighted";
      var minY = (qtyMode === "weighted" && isFinite(state.minYield) && state.minYield > 0) ? state.minYield : 0;
      var isDark = THEMES[state.theme].isDark;
      var cHex = state.activeSignal ? state.activeSignal.color : "#D94E28";
      var sigAccent = signalColorSpec(cHex, isDark).accent;
      var bkgTintRgb = isDark ? [96, 165, 250] : [45, 95, 154];
      var useFakePart = state.bkgPartition === "fake" && data.hasFakesPartition;

      /* Group column headers by top-most Columns (X) blocks — multi-column blocks start collapsed by default */
      var colBlocks = [];
      var curBlk = null;
      for (var ix = 0; ix < grid.nx; ix++) {
        var gKey = grid.xGroups[ix];
        var gLbl = (grid.xGroupLabels && grid.xGroupLabels[ix]) ? grid.xGroupLabels[ix] : grid.xLabels[ix];
        if (!curBlk || curBlk.key !== gKey) {
          curBlk = {
            key: gKey,
            label: gLbl,
            start: ix,
            count: 1,
            collapsed: false
          };
          colBlocks.push(curBlk);
        } else {
          curBlk.count++;
        }
      }
      for (var cb0 = 0; cb0 < colBlocks.length; cb0++) {
        colBlocks[cb0].collapsed = isColGroupCollapsed(state.colDim, colBlocks[cb0].key, colBlocks[cb0].count);
      }
      var hasAnyExpandedBlk = false;
      for (var be = 0; be < colBlocks.length; be++) {
        if (!colBlocks[be].collapsed) { hasAnyExpandedBlk = true; break; }
      }
      var hasSubHeader = grid.nx > colBlocks.length && hasAnyExpandedBlk;
      var blkStarts = {};
      for (var b0 = 1; b0 < colBlocks.length; b0++) {
        blkStarts[colBlocks[b0].start] = true;
      }

      var isRatioMode = hasSignals && (qtyMode === "sb" || qtyMode === "ssqrtb");
      var sumColTitle = isRatioMode ? "Row" : (qtyMode === "effective" ? "Row N_eff" : "Sum");
      var compColTitle = isRatioMode ? "Metric" : "Component";
      var rowSpanH = hasSubHeader ? 2 : 1;
      var trH1 = el("tr", { className: "hf3d-yt-h1" }, [
        el("th", { className: "hf3d-yt-st1", rowSpan: String(rowSpanH), text: grid.yTitle || "Row" }),
        el("th", { className: "hf3d-yt-st2", rowSpan: String(rowSpanH), text: compColTitle }),
        el("th", { className: "hf3d-yt-st3", rowSpan: String(rowSpanH), text: sumColTitle })
      ]);
      var hoverBlkTarget = findCollapsedTarget(state.hoverCellIdx);
      var pinBlkTarget = findCollapsedTarget(state.pinnedCellIdx);
      for (var cb = 0; cb < colBlocks.length; cb++) {
        var blkH = colBlocks[cb];
        var blkLbl = blkH.label || grid.xLabels[blkH.start];
        var isCollapsible = blkH.count > 1;
        var thCls = (isCollapsible ? "hf3d-yt-colgrp-th" : "") + (cb > 0 ? " hf3d-yt-blk-start" : "") + (blkH.collapsed ? " is-col-collapsed" : "");
        if (blkH.collapsed) {
          if (hoverBlkTarget && hoverBlkTarget.gk === String(blkH.key)) thCls += " is-hover-col";
          if (pinBlkTarget && pinBlkTarget.gk === String(blkH.key)) thCls += " is-pin-col";
        }
        var thAttrs = {
          colSpan: blkH.collapsed ? "1" : String(blkH.count),
          className: thCls.trim()
        };
        if (isCollapsible) {
          thAttrs["data-toggle-colgrp"] = blkH.key;
          thAttrs.title = blkH.collapsed
            ? ("Click to expand " + blkLbl + " (" + blkH.count + " bins)")
            : ("Click to collapse " + blkLbl);
        }
        if (blkH.collapsed && rowSpanH > 1) {
          thAttrs.rowSpan = String(rowSpanH);
        }
        var innerChildren = [
          isCollapsible ? el("span", { className: "hf3d-yt-chev", text: blkH.collapsed ? "\u25b8" : "\u25be" }) : null,
          el("span", { text: blkLbl }),
          (blkH.collapsed && blkH.count > 1)
            ? el("span", { className: "hf3d-yt-colcnt", text: "(" + blkH.count + ")" })
            : null
        ];
        trH1.appendChild(el("th", thAttrs, [
          el("span", { className: "hf3d-yt-colgrp-inner" }, innerChildren)
        ]));
      }
      ytThead.appendChild(trH1);

      if (hasSubHeader) {
        var trH2 = el("tr", { className: "hf3d-yt-h2" });
        for (var cb2 = 0; cb2 < colBlocks.length; cb2++) {
          var blkH2 = colBlocks[cb2];
          if (blkH2.collapsed) continue;
          for (var ix2 = blkH2.start; ix2 < blkH2.start + blkH2.count; ix2++) {
            var rawSub = String(grid.xLabels[ix2] || "");
            var subLines = rawSub.split(" \u00b7 ").filter(Boolean);
            if (subLines.length === 0) subLines = ["\u00b7"];
            var lineNodes = subLines.map(function (ln) {
              return el("span", { className: "hf3d-yt-subline", text: ln });
            });
            trH2.appendChild(el("th", {
              className: blkStarts[ix2] ? "hf3d-yt-blk-start" : "",
              title: rawSub
            }, lineNodes));
          }
        }
        ytThead.appendChild(trH2);
      }

      var allComps = activePartitionList(data, state.bkgPartition);
      var comps = allComps.filter(function (c) { return !state.disabledKeys[c.key]; });
      var maxSig = Math.max(grid.maxSig, 1e-9);
      var maxBkgRow = Math.max(grid.maxBkg, 1e-9);
      /* Compute collapsed-block peak scales so default collapsed cells get vivid, full-contrast heat tinting */
      var maxColSig = 1e-9;
      var maxColBkg = 1e-9;
      for (var iyM = 0; iyM < grid.ny; iyM++) {
        for (var cbM = 0; cbM < colBlocks.length; cbM++) {
          var blkM = colBlocks[cbM];
          if (!blkM.collapsed) continue;
          var mSigY = 0, mSigR = 0, mSigE2 = 0;
          var mBkgY = 0, mBkgR = 0, mBkgE2 = 0;
          for (var ixM = blkM.start; ixM < blkM.start + blkM.count; ixM++) {
            var cM = grid.cells[iyM * grid.nx + ixM];
            if (!cM) continue;
            mSigY += cM.sig;
            mSigR += cM.sig_raw;
            mSigE2 += cM.sig_err * cM.sig_err;
            mBkgY += cM.total_bkg;
            mBkgR += cM.total_raw;
            mBkgE2 += cM.bkg_err * cM.bkg_err;
          }
          var vS = 0;
          if (qtyMode === "raw") vS = mSigR;
          else if (qtyMode === "effective") vS = (mSigY > 0 && mSigE2 > 0) ? (mSigY * mSigY) / mSigE2 : 0;
          else if (qtyMode === "sb") vS = mBkgY > 1e-12 ? (mSigY / mBkgY) : 0;
          else if (qtyMode === "ssqrtb") vS = mBkgY > 1e-12 ? (mSigY / Math.sqrt(mBkgY)) : 0;
          else vS = mSigY >= minY ? mSigY : 0;
          if (isFinite(vS) && vS > maxColSig) maxColSig = vS;

          var vB = 0;
          if (qtyMode === "raw") vB = mBkgR;
          else if (qtyMode === "effective") vB = (mBkgY > 0 && mBkgE2 > 0) ? (mBkgY * mBkgY) / mBkgE2 : 0;
          else vB = mBkgY >= minY ? mBkgY : 0;
          if (isFinite(vB) && vB > maxColBkg) maxColBkg = vB;
        }
      }
      var maxRawSigYield = 1e-9;
      if (isRatioMode) {
        for (var ciM = 0; ciM < grid.cells.length; ciM++) {
          if (grid.cells[ciM] && grid.cells[ciM].sig > maxRawSigYield) maxRawSigYield = grid.cells[ciM].sig;
        }
      }

      var sigRowName = qtyMode === "sb" ? "S / B" : (qtyMode === "ssqrtb" ? "S / \u221aB" : "Signal");
      var bkgRowName = "Total Bkg";

      var frag = document.createDocumentFragment();
      for (var iy = 0; iy < grid.ny; iy++) {
        var grpKey = grid.yGroups[iy];
        var canExpandGrp = isRatioMode || comps.length > 0;
        var isExpanded = canExpandGrp && Boolean(state.expandedGroups[grpKey]);
        var rowsPerGroup = isRatioMode
          ? (1 + (isExpanded ? 2 : 0))
          : ((hasSignals ? 1 : 0) + 1 + (isExpanded ? comps.length : 0));
        var isAlt = iy % 2 === 1;
        var grpRowStart = true;

        function appendGroupRow(trClass, compLabel, swatchColor, sumText, rowKind, compKey) {
          var trAttrs = {
            className: trClass + (isAlt ? " is-alt-grp" : "") + (grpRowStart ? " is-grp-start" : "")
          };
          if (rowKind === "comp" && compKey) trAttrs["data-comp-key"] = compKey;
          var tr = el("tr", trAttrs);
          if (grpRowStart) {
            tr.appendChild(el("td", {
              className: "hf3d-yt-st1 hf3d-yt-grp" + (iy === grid.ny - 1 ? " is-last-grp" : ""),
              rowSpan: String(rowsPerGroup),
              title: grid.yLabels[iy],
              text: grid.yLabels[iy]
            }));
            grpRowStart = false;
          }

          var isToggleRow = isRatioMode ? (rowKind === "sig") : (rowKind === "bkg" && comps.length > 0);
          var compInner = el("span", { className: "hf3d-yt-comp-inner" }, [
            isToggleRow ? el("span", { className: "hf3d-yt-chev", text: isExpanded ? "\u25be" : "\u25b8" }) : null,
            swatchColor ? el("span", { className: "hf3d-swatch", style: { background: swatchColor } }) : null,
            compLabel
          ]);
          var st2Attrs = { className: "hf3d-yt-st2" + (isToggleRow ? " hf3d-yt-toggle" : "") };
          var st3Attrs = { className: "hf3d-yt-st3" + (isToggleRow ? " hf3d-yt-toggle" : ""), text: sumText };
          if (isToggleRow) {
            st2Attrs["data-toggle-grp"] = grpKey;
            st3Attrs["data-toggle-grp"] = grpKey;
            st2Attrs.title = isRatioMode
              ? (isExpanded ? "Click to hide Signal (S) and Total Bkg (B)" : "Click to show Signal (S) and Total Bkg (B)")
              : (isExpanded ? "Click to collapse background processes" : "Click to expand background processes");
            st3Attrs.title = st2Attrs.title;
          }
          tr.appendChild(el("td", st2Attrs, [compInner]));
          tr.appendChild(el("td", st3Attrs));

          for (var cbR = 0; cbR < colBlocks.length; cbR++) {
            var blkR = colBlocks[cbR];
            if (blkR.collapsed) {
              var cSigY = 0, cSigR = 0, cSigE2 = 0;
              var cBkgY = 0, cBkgR = 0, cBkgE2 = 0;
              var cCompY = 0, cCompR = 0, cCompE2 = 0;
              var nOcc = 0;
              var nZeroRaw = 0;
              for (var ixC = blkR.start; ixC < blkR.start + blkR.count; ixC++) {
                var cCell = grid.cells[iy * grid.nx + ixC];
                if (!cCell) continue;
                nOcc++;
                cSigY += cCell.sig;
                cSigR += cCell.sig_raw;
                cSigE2 += cCell.sig_err * cCell.sig_err;
                cBkgY += cCell.total_bkg;
                cBkgR += cCell.total_raw;
                cBkgE2 += cCell.bkg_err * cCell.bkg_err;
                if (cCell.is_zero_raw_bkg) nZeroRaw++;
                if (rowKind === "comp" && compKey) {
                  var cMapY = useFakePart ? cCell.bkg_by_fake : cCell.bkg;
                  var cMapR = useFakePart ? cCell.bkg_by_fake_raw : cCell.bkg_raw;
                  cCompY += (cMapY[compKey] || 0);
                  cCompR += (cMapR[compKey] || 0);
                  var cBn0 = cCell.bins[0];
                  if (cBn0) {
                    var cErrMap = useFakePart ? cBn0.bkg_by_fake_err : cBn0.bkg_err_map;
                    var ceVal = cErrMap[compKey] || 0;
                    cCompE2 += ceVal * ceVal;
                  }
                }
              }
              var colBlkAttr = iy + "|" + String(blkR.key);
              var colTdCls = "hf3d-yt-col-collapsed" + (cbR > 0 ? " hf3d-yt-blk-start" : "");
              if (hoverBlkTarget && hoverBlkTarget.blkAttr === colBlkAttr) colTdCls += " is-hover-col";
              if (pinBlkTarget && pinBlkTarget.blkAttr === colBlkAttr) colTdCls += " is-pin-col";
              var colTxt = "\u00b7";
              var colStyle = null;
              var colTitle = (blkR.label || blkR.key) + " (" + blkR.count + " bins) \u2014 click to inspect, double-click or click header to expand";
              if (nOcc === 0) {
                colTdCls += " is-zero";
              } else if (rowKind === "sig") {
                var cSigVal = 0;
                var cSigInf = false;
                if (qtyMode === "raw") {
                  cSigVal = cSigR;
                  colTxt = fmtInt(cSigR);
                } else if (qtyMode === "effective") {
                  cSigVal = (cSigY > 0 && cSigE2 > 0) ? (cSigY * cSigY) / cSigE2 : 0;
                  colTxt = fmtEff(cSigVal);
                } else if (qtyMode === "sb") {
                  cSigVal = cBkgY > 1e-12 ? (cSigY / cBkgY) : (cSigY > 0 ? Infinity : 0);
                  cSigInf = !isFinite(cSigVal);
                  colTxt = fmtRatio(cSigY, cBkgY);
                } else if (qtyMode === "ssqrtb") {
                  cSigVal = cBkgY > 1e-12 ? (cSigY / Math.sqrt(cBkgY)) : (cSigY > 0 ? Infinity : 0);
                  cSigInf = !isFinite(cSigVal);
                  colTxt = cBkgY > 1e-12 ? fmtYield(cSigVal) : (cSigY > 0 ? "\u221e" : "0");
                } else {
                  cSigVal = cSigY >= minY ? cSigY : 0;
                  colTxt = cSigVal <= 1e-9 ? "\u2014" : fmtYield(cSigVal);
                }
                if ((qtyMode === "raw" && cSigVal === 0) || (!cSigInf && cSigVal <= 1e-9)) {
                  colTdCls += " is-zero";
                } else {
                  var cns = cSigInf ? 1 : clamp(cSigVal / maxColSig, 0, 1);
                  var cAlphaS = isDark ? (0.09 + 0.34 * cns) : (0.07 + 0.31 * cns);
                  colStyle = { backgroundColor: rgbCss(sigAccent, cAlphaS) };
                  if (cns >= 0.30) colTdCls += " is-peak";
                }
              } else if (rowKind === "ratio_s") {
                colTxt = cSigY <= 1e-9 ? "\u2014" : fmtYield(cSigY);
                if (cSigY <= 1e-9) colTdCls += " is-zero";
              } else if (rowKind === "ratio_b") {
                colTxt = cBkgY <= 1e-9 ? "\u2014" : fmtYield(cBkgY);
                if (cBkgY <= 1e-9) colTdCls += " is-zero";
              } else if (rowKind === "bkg") {
                var cBkgVal = 0;
                if (qtyMode === "raw") {
                  cBkgVal = cBkgR;
                  colTxt = fmtInt(cBkgR);
                } else if (qtyMode === "effective") {
                  cBkgVal = (cBkgY > 0 && cBkgE2 > 0) ? (cBkgY * cBkgY) / cBkgE2 : 0;
                  colTxt = fmtEff(cBkgVal);
                } else {
                  cBkgVal = cBkgY >= minY ? cBkgY : 0;
                  colTxt = cBkgVal <= 1e-9 ? "\u2014" : fmtYield(cBkgVal);
                }
                if (qtyMode === "raw" && cBkgR === 0) {
                  colTdCls += " is-zero-raw";
                } else if (qtyMode === "raw" && nZeroRaw > 0) {
                  colTdCls += " is-has-zero-inside";
                  colTitle += " \u00b7 contains " + nZeroRaw + " bin(s) with 0 raw bkg";
                } else if (qtyMode === "effective" && cBkgVal < 1) {
                  colTdCls += " is-low-eff";
                } else if (cBkgVal <= 1e-9) {
                  colTdCls += " is-zero";
                } else {
                  var cnb = clamp(cBkgVal / maxColBkg, 0, 1);
                  var cAlphaB = isDark ? (0.07 + 0.25 * cnb) : (0.05 + 0.22 * cnb);
                  colStyle = { backgroundColor: rgbCss(bkgTintRgb, cAlphaB) };
                  if (cnb >= 0.45) colTdCls += " is-peak";
                }
              } else {
                if (qtyMode === "raw") {
                  colTxt = fmtInt(cCompR);
                  if (cCompR === 0) colTdCls += " is-zero";
                } else if (qtyMode === "effective") {
                  var cCE = (cCompY > 0 && cCompE2 > 0) ? (cCompY * cCompY) / cCompE2 : 0;
                  colTxt = fmtEff(cCE);
                  if (cCE <= 1e-9) colTdCls += " is-zero";
                } else {
                  var cCompVis = (qtyMode === "weighted" && cCompY < minY) ? 0 : cCompY;
                  colTxt = cCompVis <= 1e-9 ? "\u2014" : fmtYield(cCompVis);
                  if (cCompVis <= 1e-9) colTdCls += " is-zero";
                }
              }
              tr.appendChild(el("td", {
                className: colTdCls,
                style: colStyle,
                "data-colblk": colBlkAttr,
                title: colTitle,
                text: colTxt
              }));
              continue;
            }
            for (var ix3 = blkR.start; ix3 < blkR.start + blkR.count; ix3++) {
              var cIdx = iy * grid.nx + ix3;
              var cell = grid.cells[cIdx];
              var tdCls = "hf3d-yt-cell" + (blkStarts[ix3] ? " hf3d-yt-blk-start" : "");
              if (cIdx === state.hoverCellIdx) tdCls += " is-hover-col";
              if (cIdx === state.pinnedCellIdx) tdCls += " is-pin-col";

              if (!cell) {
                tr.appendChild(el("td", { className: tdCls + " is-zero", text: "\u00b7" }));
                continue;
              }

              var val = 0;
              var isInf = false;
              var cellText = "";
              var styleObj = null;

              if (rowKind === "sig") {
                if (qtyMode === "raw") {
                  val = cell.sig_raw;
                  cellText = fmtInt(val);
                } else if (qtyMode === "effective") {
                  val = cell.sig_eff;
                  cellText = fmtEff(val);
                } else if (qtyMode === "sb") {
                  val = cell.s_over_b;
                  isInf = !isFinite(val);
                  cellText = fmtQtyCell(val, "sb", isInf);
                } else if (qtyMode === "ssqrtb") {
                  val = cell.s_over_sqrt_b;
                  isInf = !isFinite(val);
                  cellText = fmtQtyCell(val, "ssqrtb", isInf);
                } else {
                  val = cell.sig >= minY ? cell.sig : 0;
                  cellText = val <= 1e-9 ? "\u2014" : fmtYield(val);
                }

                if (qtyMode === "raw" && val === 0) {
                  tdCls += " is-zero";
                } else if (!isInf && val <= 1e-9) {
                  tdCls += " is-zero";
                } else {
                  var ns = isInf ? 1 : clamp(val / maxSig, 0, 1);
                  var alphaS = isDark ? (0.08 + 0.34 * ns) : (0.06 + 0.30 * ns);
                  styleObj = { backgroundColor: rgbCss(sigAccent, alphaS) };
                  if (ns >= 0.42) tdCls += " is-peak";
                }
              } else if (rowKind === "ratio_s") {
                val = cell.sig;
                cellText = val <= 1e-9 ? "\u2014" : fmtYield(val);
                if (val <= 1e-9) tdCls += " is-zero";
              } else if (rowKind === "ratio_b") {
                val = cell.total_bkg;
                cellText = val <= 1e-9 ? "\u2014" : fmtYield(val);
                if (val <= 1e-9) tdCls += " is-zero";
              } else if (rowKind === "bkg") {
                if (qtyMode === "raw") {
                  val = cell.total_raw;
                  cellText = fmtInt(val);
                } else if (qtyMode === "effective") {
                  val = cell.total_eff;
                  cellText = fmtEff(val);
                } else {
                  val = cell.total_bkg >= minY ? cell.total_bkg : 0;
                  cellText = val <= 1e-9 ? "\u2014" : fmtYield(val);
                }

                if (qtyMode === "raw" && val === 0) {
                  tdCls += " is-zero-raw";
                } else if (qtyMode === "effective" && val < 1) {
                  tdCls += " is-low-eff";
                } else if (val <= 1e-9) {
                  tdCls += " is-zero";
                } else {
                  var nb = clamp(val / maxBkgRow, 0, 1);
                  var alphaB = isDark ? (0.07 + 0.24 * nb) : (0.04 + 0.20 * nb);
                  styleObj = { backgroundColor: rgbCss(bkgTintRgb, alphaB) };
                  if (nb >= 0.55) tdCls += " is-peak";
                }
              } else {
                /* Component breakdown rows */
                if (qtyMode === "raw") {
                  var rmap = useFakePart ? cell.bkg_by_fake_raw : cell.bkg_raw;
                  val = rmap[compKey] || 0;
                  cellText = fmtInt(val);
                  if (val === 0) tdCls += " is-zero";
                } else if (qtyMode === "effective") {
                  var emap = useFakePart ? cell.bkg_by_fake_eff : cell.bkg_eff;
                  val = emap[compKey] || 0;
                  cellText = fmtEff(val);
                  if (val <= 1e-9) tdCls += " is-zero";
                } else {
                  var wmap = useFakePart ? cell.bkg_by_fake : cell.bkg;
                  var rawW = wmap[compKey] || 0;
                  val = (qtyMode === "weighted" && rawW < minY) ? 0 : rawW;
                  cellText = val <= 1e-9 ? "\u2014" : fmtYield(val);
                  if (val <= 1e-9) tdCls += " is-zero";
                }
              }

              tr.appendChild(el("td", {
                className: tdCls,
                style: styleObj,
                "data-cidx": String(cIdx),
                text: cellText
              }));
            }
          }
          frag.appendChild(tr);
        }

        /* Row sums for this Row Group */
        var rSigY = 0, rSigR = 0, rSigE2 = 0;
        var rBkgY = 0, rBkgR = 0, rBkgE2 = 0;
        for (var xs = 0; xs < grid.nx; xs++) {
          var c0 = grid.cells[iy * grid.nx + xs];
          if (!c0) continue;
          rSigY += c0.sig;
          rSigR += c0.sig_raw;
          rSigE2 += c0.sig_err * c0.sig_err;
          rBkgY += c0.total_bkg;
          rBkgR += c0.total_raw;
          rBkgE2 += c0.bkg_err * c0.bkg_err;
        }

        if (isRatioMode) {
          /* S/B and S/sqrt(B): collapse to ONE crisp figure-of-merit row; click/Tab expands S and B */
          var ratioSumTxt = qtyMode === "sb"
            ? fmtRatio(rSigY, rBkgY)
            : (rBkgY > 1e-12 ? fmtYield(rSigY / Math.sqrt(rBkgY)) : (rSigY > 0 ? "\u221e" : "0"));
          appendGroupRow("is-sig-row", sigRowName, rgbCss(sigAccent), ratioSumTxt, "sig", null);
          if (isExpanded) {
            appendGroupRow("is-comp-row", "Signal (S)", rgbCss(sigAccent), fmtYield(rSigY), "ratio_s", null);
            appendGroupRow("is-comp-row", "Total Bkg (B)", "#2d5f9a", fmtYield(rBkgY), "ratio_b", null);
          }
        } else {
          /* Weighted / Raw / Effective: Signal + clickable Total Bkg (expands background processes) */
          if (hasSignals) {
            var sigSumTxt;
            if (qtyMode === "raw") sigSumTxt = fmtInt(rSigR);
            else if (qtyMode === "effective") sigSumTxt = fmtEff((rSigY > 0 && rSigE2 > 0) ? (rSigY * rSigY) / rSigE2 : 0);
            else sigSumTxt = fmtYield(rSigY);
            appendGroupRow("is-sig-row", sigRowName, rgbCss(sigAccent), sigSumTxt, "sig", null);
          }

          var bkgSumTxt;
          if (qtyMode === "raw") bkgSumTxt = fmtInt(rBkgR);
          else if (qtyMode === "effective") bkgSumTxt = fmtEff((rBkgY > 0 && rBkgE2 > 0) ? (rBkgY * rBkgY) / rBkgE2 : 0);
          else bkgSumTxt = fmtYield(rBkgY);
          appendGroupRow("is-bkg-row", bkgRowName, "#2d5f9a", bkgSumTxt, "bkg", null);

          if (isExpanded) {
            for (var ci2 = 0; ci2 < comps.length; ci2++) {
              var comp = comps[ci2];
              var rCompY = 0, rCompR = 0, rCompE2 = 0;
              for (var xc = 0; xc < grid.nx; xc++) {
                var cc = grid.cells[iy * grid.nx + xc];
                if (!cc) continue;
                var cmY = useFakePart ? cc.bkg_by_fake : cc.bkg;
                var cmR = useFakePart ? cc.bkg_by_fake_raw : cc.bkg_raw;
                rCompY += (cmY[comp.key] || 0);
                rCompR += (cmR[comp.key] || 0);
                var bn0 = cc.bins[0];
                if (bn0) {
                  var cmErr = useFakePart ? bn0.bkg_by_fake_err : bn0.bkg_err_map;
                  var ce0 = cmErr[comp.key] || 0;
                  rCompE2 += ce0 * ce0;
                }
              }
              var compSumTxt = qtyMode === "raw"
                ? fmtInt(rCompR)
                : (qtyMode === "effective"
                  ? fmtEff((rCompY > 0 && rCompE2 > 0) ? (rCompY * rCompY) / rCompE2 : 0)
                  : fmtYield(rCompY));
              var isHiRow = grid.hasHoverHighlight && state.hoverCompKey === comp.key;
              var rowCls = "is-comp-row" + (grid.hasHoverHighlight ? (isHiRow ? " is-comp-hi" : " is-comp-dim") : "");
              appendGroupRow(rowCls, comp.label, comp.color, compSumTxt, "comp", comp.key);
            }
          }
        }
      }
      ytTbody.appendChild(frag);
      if (tableScrollEl) {
        tableScrollEl.scrollLeft = prevSL;
        tableScrollEl.scrollTop = prevST;
      }
      syncExpandAllBtn();
      scheduleMinimapRender();
    }

    /* Click top-level column group header to collapse/expand (persisted across 3D/2D switches!) */
    ytThead.addEventListener("click", function (ev) {
      var th = ev.target && ev.target.closest ? ev.target.closest("th[data-toggle-colgrp]") : null;
      if (!th) return;
      var gk = th.getAttribute("data-toggle-colgrp");
      var cnt = colGroupCount(state.grid, gk);
      if (cnt <= 1) return;
      var sk = colGrpStateKey(state.colDim, gk);
      var wasCollapsed = isColGroupCollapsed(state.colDim, gk, cnt);
      state.collapsedColGroups[sk] = !wasCollapsed;
      renderYieldTable();
      if (wasCollapsed && state.pinnedCellIdx >= 0 && state.grid && state.grid.cells[state.pinnedCellIdx]) {
        var pix = state.pinnedCellIdx % state.grid.nx;
        if (String(state.grid.xGroups[pix]) === String(gk)) {
          scrollCellIntoTable(state.pinnedCellIdx);
        }
      }
    });

    /* Delegated hover, click-to-expand Total Bkg, click-to-pin (incl. collapsed regions), and dblclick on Yield Table */
    ytTbody.addEventListener("mouseover", function (ev) {
      var td = ev.target && ev.target.closest ? ev.target.closest("td[data-cidx]") : null;
      var nextIdx = -1;
      if (td) {
        nextIdx = parseInt(td.getAttribute("data-cidx"), 10);
        if (isNaN(nextIdx)) nextIdx = -1;
      } else {
        var cTd = ev.target && ev.target.closest ? ev.target.closest("td[data-colblk]") : null;
        if (cTd) nextIdx = pickRepCellInColBlk(cTd.getAttribute("data-colblk"));
      }
      if (nextIdx !== state.hoverCellIdx) {
        state.hoverCellIdx = nextIdx;
        if (state.pinnedCellIdx < 0) renderInspector();
        updateYieldTableHighlights();
      }
    });

    ytTbody.addEventListener("mouseleave", function () {
      if (state.hoverCellIdx !== -1) {
        state.hoverCellIdx = -1;
        if (state.pinnedCellIdx < 0) renderInspector();
        updateYieldTableHighlights();
      }
    });

    ytTbody.addEventListener("click", function (ev) {
      var tog = ev.target && ev.target.closest ? ev.target.closest("td[data-toggle-grp]") : null;
      if (tog) {
        var gk = tog.getAttribute("data-toggle-grp");
        if (state.expandedGroups[gk]) delete state.expandedGroups[gk];
        else state.expandedGroups[gk] = true;
        renderYieldTable();
        return;
      }
      var td = ev.target && ev.target.closest ? ev.target.closest("td[data-cidx]") : null;
      if (td) {
        var cIdx = parseInt(td.getAttribute("data-cidx"), 10);
        if (isNaN(cIdx)) return;
        state.pinnedCellIdx = state.pinnedCellIdx === cIdx ? -1 : cIdx;
        renderInspector();
        renderTopBinsTable();
        updateYieldTableHighlights();
        return;
      }
      var cTd = ev.target && ev.target.closest ? ev.target.closest("td[data-colblk]") : null;
      if (cTd) {
        var blkAttr = cTd.getAttribute("data-colblk");
        var curTgt = findCollapsedTarget(state.pinnedCellIdx);
        if (curTgt && curTgt.blkAttr === blkAttr) {
          state.pinnedCellIdx = -1;
        } else {
          var repIdx = pickRepCellInColBlk(blkAttr);
          if (repIdx < 0) return;
          state.pinnedCellIdx = repIdx;
        }
        renderInspector();
        renderTopBinsTable();
        updateYieldTableHighlights();
      }
    });

    ytTbody.addEventListener("dblclick", function (ev) {
      var td = ev.target && ev.target.closest ? ev.target.closest("td[data-cidx]") : null;
      if (td) {
        var cIdx = parseInt(td.getAttribute("data-cidx"), 10);
        if (isNaN(cIdx)) return;
        state.pinnedCellIdx = cIdx;
        setViewMode("3d");
        return;
      }
      var cTd = ev.target && ev.target.closest ? ev.target.closest("td[data-colblk]") : null;
      if (cTd) {
        var blkAttr = cTd.getAttribute("data-colblk") || "";
        var sep = blkAttr.indexOf("|");
        if (sep < 0) return;
        var gk = blkAttr.slice(sep + 1);
        var repIdx = pickRepCellInColBlk(blkAttr);
        if (repIdx >= 0) state.pinnedCellIdx = repIdx;
        state.collapsedColGroups[colGrpStateKey(state.colDim, gk)] = false;
        renderYieldTable();
        renderInspector();
        if (state.pinnedCellIdx >= 0) scrollCellIntoTable(state.pinnedCellIdx);
      }
    });

    function getSliceBaseBins() {
      var activeSlice = null;
      for (var i = 0; i < sliceInfo.slices.length; i++) {
        if (sliceInfo.slices[i].id === state.sliceId) { activeSlice = sliceInfo.slices[i]; break; }
      }
      return data.bins.filter(function (b) {
        if (!state.includeSidebands && b.is_sideband) return false;
        if (activeSlice) {
          if (activeSlice.region !== "ALL") {
            var matchMain = b.region === activeSlice.region;
            var matchSb = state.includeSidebands && b.is_sideband && b.base_region === activeSlice.region;
            if (!matchMain && !matchSb) return false;
          }
          if (activeSlice.tier !== "ALL" && b.tier !== activeSlice.tier) return false;
        }
        return true;
      });
    }

    function syncSlicePills() {
      var curIdx = 0;
      var curLabel = "";
      for (var i = 0; i < sliceInfo.slices.length; i++) {
        if (sliceInfo.slices[i].id === state.sliceId) {
          curIdx = i;
          curLabel = sliceInfo.slices[i].label;
          break;
        }
      }
      selSlice.value = state.sliceId;
      txtSlice.textContent = curLabel || state.sliceId;
      btnSlicePrev.disabled = curIdx <= 0;
      btnSliceNext.disabled = curIdx >= sliceInfo.slices.length - 1;
    }

    function setTheme(themeKey) {
      if (!THEMES[themeKey]) return;
      state.theme = themeKey;
      root.setAttribute("data-theme", themeKey);
      if (document.body && document.body.classList.contains("hf3d-page")) {
        document.body.setAttribute("data-theme", themeKey);
      }
      for (var k in themeBtns) {
        if (Object.prototype.hasOwnProperty.call(themeBtns, k)) {
          themeBtns[k].classList.toggle("is-active", k === themeKey);
        }
      }
      updateSignalGradBar();
      syncVariantDotColors();
      if (state.viewMode === "table") renderYieldTable();
      scheduleRender();
      scheduleHistRender();
      scheduleMinimapRender();
    }

    function setViewMode(mode, skipAnim) {
      state.viewMode = mode;
      var isTable = mode === "table";
      var is2d = mode === "2d";
      var is3d = mode === "3d";

      btnModeTable.classList.toggle("is-active", isTable);
      btnMode3d.classList.toggle("is-active", is3d);
      btnMode2d.classList.toggle("is-active", is2d);

      yieldTableCard.style.display = isTable ? "flex" : "none";
      stageGrid.style.display = isTable ? "none" : "grid";
      if (!skipAnim) {
        var activePane = isTable ? yieldTableCard : stageGrid;
        activePane.classList.remove("hf3d-pane-enter");
        void activePane.offsetWidth;
        activePane.classList.add("hf3d-pane-enter");
      }

      /* Use visibility:hidden (never display:none!) so sub-bar neighbors never shift */
      sigGradWrap.classList.toggle("is-hidden", !is3d);
      syncBottomBarControls();

      syncStageHeight();
      if (isTable) {
        renderYieldTable();
      } else {
        renderBothCanvases();
        scheduleMinimapRender();
      }
    }

    /* ── Interactive Background Legend Pills (Highlight Mode — Synced Across Views) */
    function updateSignalGradBar() {
      var isDark = THEMES[state.theme].isDark;
      var cHex = state.activeSignal ? state.activeSignal.color : "#D94E28";
      var spec = signalColorSpec(cHex, isDark);
      root.style.setProperty("--hf-sig", rgbCss(spec.accent));
      root.style.setProperty("--hf-sig-soft", spec.soft);
      root.style.setProperty("--hf-sig-border", spec.border);
      var c0 = rgbCss(spec.barStops[0]);
      var c1 = rgbCss(spec.barStops[1]);
      var c2 = rgbCss(spec.barStops[2]);
      sigGradBar.style.background = "linear-gradient(90deg, " + c0 + ", " + c1 + ", " + c2 + ")";
    }

    function updateStageBkgBadge() {
      var grid = state.grid;
      if (!grid) return;
      var qm = state.qtyMode;
      var bkgBadgeTxt;
      if (grid.hasHoverHighlight && state.hoverCompKey) {
        var compsH = activePartitionList(data, state.bkgPartition);
        var hovLbl = state.hoverCompKey;
        for (var hi0 = 0; hi0 < compsH.length; hi0++) {
          if (compsH[hi0].key === state.hoverCompKey) { hovLbl = compsH[hi0].label; break; }
        }
        if (qm === "raw") {
          bkgBadgeTxt = hovLbl + ": " + fmtInt(grid.sumSelBkg);
        } else {
          var pctH = grid.sumBkg > 1e-12 ? (100 * grid.sumSelBkg / grid.sumBkg) : 0;
          bkgBadgeTxt = hovLbl + ": " + fmtYield(grid.sumSelBkg) + " (" + pctH.toFixed(0) + "%)";
        }
      } else if (qm === "raw") {
        bkgBadgeTxt = "Raw B = " + fmtInt(grid.sumBkgRaw);
      } else {
        bkgBadgeTxt = "\u03a3B = " + fmtYield(grid.sumBkg);
        if (cap.has_fakes && grid.fakesExact) {
          var sliceFakePct = grid.sumBkg > 1e-12 ? (100 * grid.sumFakes / grid.sumBkg) : 0;
          bkgBadgeTxt += " (" + sliceFakePct.toFixed(0) + "% fake)";
        }
      }
      stageBkgBadge.textContent = bkgBadgeTxt;
      stageBkgBadge.title = bkgBadgeTxt;
    }

    /* Fast in-place hover highlight (NEVER rebuilds legend DOM; 0.0px shift, zero flicker!) */
    function applyHoverComp(compKey) {
      var nextKey = (compKey && !state.disabledKeys[compKey]) ? compKey : null;
      if (state.hoverCompKey === nextKey) return;
      state.hoverCompKey = nextKey;

      var grid = state.grid;
      if (grid) {
        var anyHi = Boolean(nextKey);
        grid.hasHoverHighlight = anyHi;
        var maxSel = 0;
        var sumSel = 0;
        for (var ci = 0; ci < grid.cells.length; ci++) {
          var cell = grid.cells[ci];
          if (!cell) continue;
          var selVal = 0;
          for (var si = 0; si < cell.segments.length; si++) {
            var seg = cell.segments[si];
            seg.highlighted = !anyHi || seg.key === nextKey;
            if (anyHi && seg.key === nextKey) selVal += seg.val;
          }
          cell.sel_bkg = anyHi ? selVal : cell.vis_bkg;
          if (cell.sel_bkg > maxSel) maxSel = cell.sel_bkg;
          sumSel += cell.sel_bkg;
        }
        grid.maxSelBkg = maxSel;
        grid.sumSelBkg = sumSel;
      }

      /* Update legend pill highlight classes in place across both bars */
      var allPills = root.querySelectorAll(".hf3d-leg-pill[data-comp-key]");
      for (var pi = 0; pi < allPills.length; pi++) {
        var pk = allPills[pi].getAttribute("data-comp-key");
        var isOff = Boolean(state.disabledKeys[pk]);
        allPills[pi].classList.toggle("is-hover-hi", Boolean(nextKey && !isOff && pk === nextKey));
        allPills[pi].classList.toggle("is-hover-dim", Boolean(nextKey && !isOff && pk !== nextKey));
      }

      /* Update Yield Table expanded component rows in place */
      if (state.viewMode === "table") {
        var compRows = ytTbody.querySelectorAll("tr[data-comp-key]");
        for (var ri = 0; ri < compRows.length; ri++) {
          var rk = compRows[ri].getAttribute("data-comp-key");
          compRows[ri].classList.toggle("is-comp-hi", Boolean(nextKey && rk === nextKey));
          compRows[ri].classList.toggle("is-comp-dim", Boolean(nextKey && rk !== nextKey));
        }
      } else {
        scheduleRender();
      }
      updateStageBkgBadge();
      scheduleHistRender();
    }

    function populateLegendTarget(container) {
      container.innerHTML = "";
      var comps = activePartitionList(data, state.bkgPartition);
      var anyOff = false;
      for (var ck = 0; ck < comps.length; ck++) {
        if (state.disabledKeys[comps[ck].key]) {
          anyOff = true;
          break;
        }
      }

      for (var i = 0; i < comps.length; i++) {
        (function (comp) {
          var isOff = Boolean(state.disabledKeys[comp.key]);
          var isHov = Boolean(state.hoverCompKey && !isOff && state.hoverCompKey === comp.key);
          var isDim = Boolean(state.hoverCompKey && !isOff && state.hoverCompKey !== comp.key);
          var cls = "hf3d-leg-pill" +
            (isOff ? " is-disabled" : "") +
            (isHov ? " is-hover-hi" : "") +
            (isDim ? " is-hover-dim" : "");
          var btn = el("button", {
            type: "button",
            className: cls,
            "data-comp-key": comp.key,
            "aria-pressed": isOff ? "false" : "true",
            title: isOff
              ? ("Click to restore " + comp.label + " into table and plots")
              : ("Hover to highlight " + comp.label + " · Click to remove from table and plots"),
            onMouseenter: function () {
              if (!state.disabledKeys[comp.key]) applyHoverComp(comp.key);
            },
            onMouseleave: function () {
              if (state.hoverCompKey === comp.key) applyHoverComp(null);
            },
            onClick: function () {
              if (state.disabledKeys[comp.key]) {
                delete state.disabledKeys[comp.key];
              } else {
                state.disabledKeys[comp.key] = true;
              }
              state.hoverCompKey = null;
              recomputeAndRender();
            }
          }, [
            el("span", { className: "hf3d-swatch", style: { background: comp.color } }),
            comp.label
          ]);
          container.appendChild(btn);
        })(comps[i]);
      }

      if (comps.length > 0) {
        var allBtn = el("button", {
          type: "button",
          className: "hf3d-jump-link hf3d-all-btn",
          text: "All",
          title: "Restore all background components",
          onClick: function () {
            state.disabledKeys = {};
            state.hoverCompKey = null;
            recomputeAndRender();
          }
        });
        allBtn.disabled = !anyOff;
        container.appendChild(allBtn);
      }
    }

    function renderBkgLegend() {
      populateLegendTarget(bkgLegendPillsWrap);
      populateLegendTarget(ytLegendPillsWrap);
    }

    /* ── Sticky Bin Inspector Renderer (Immutable 72px Height + Fixed Action Slots!) */
    function renderInspector() {
      var grid = state.grid;
      var activeIdx = state.pinnedCellIdx >= 0 ? state.pinnedCellIdx : state.hoverCellIdx;
      var isPinned = state.pinnedCellIdx >= 0;
      var hasCell = Boolean(grid && activeIdx >= 0 && grid.cells[activeIdx]);
      inspectorEl.classList.toggle("is-pinned", isPinned);

      /* Update permanent fixed-width action buttons in place (0.0000 px shift!) */
      if (inspBtnZero) {
        var zc = grid ? grid.zeroRawBkgCount : 0;
        inspBtnZero.textContent = "0-raw: " + zc;
        inspBtnZero.disabled = zc <= 0;
        inspBtnZero.classList.toggle("has-zero", zc > 0);
      }
      if (inspBtnPeakS) {
        if (grid && grid.peakSigCellIdx >= 0 && grid.cells[grid.peakSigCellIdx]) {
          var pkSCell = grid.cells[grid.peakSigCellIdx];
          var pkSTxt = state.qtyMode === "raw"
            ? fmtInt(pkSCell.sig_raw)
            : (state.qtyMode === "effective" ? fmtEff(pkSCell.sig_eff) : fmtYield(pkSCell.sig));
          inspBtnPeakS.textContent = "Peak S \u00b7 " + pkSTxt;
          inspBtnPeakS.disabled = false;
        } else {
          inspBtnPeakS.textContent = "Peak S \u00b7 \u2014";
          inspBtnPeakS.disabled = true;
        }
      }
      if (grid && grid.peakBkgCellIdx >= 0 && grid.cells[grid.peakBkgCellIdx]) {
        var pkB = grid.cells[grid.peakBkgCellIdx];
        var pkBTxt = state.qtyMode === "raw" ? fmtInt(pkB.total_raw) : fmtYield(pkB.vis_bkg);
        inspBtnPeakB.textContent = "Peak B \u00b7 " + pkBTxt;
        inspBtnPeakB.disabled = false;
      } else {
        inspBtnPeakB.textContent = "Peak B \u00b7 \u2014";
        inspBtnPeakB.disabled = true;
      }
      if (inspBtnPeakSB) {
        if (grid && grid.peakSBCellIdx >= 0 && grid.cells[grid.peakSBCellIdx]) {
          var pkSB = grid.cells[grid.peakSBCellIdx];
          var sbTxt = isFinite(pkSB.s_over_b) ? fmtQtyCell(pkSB.s_over_b, "sb", false) : "\u221e";
          inspBtnPeakSB.textContent = "Peak S/B \u00b7 " + sbTxt;
          inspBtnPeakSB.disabled = false;
        } else {
          inspBtnPeakSB.textContent = "Peak S/B \u00b7 \u2014";
          inspBtnPeakSB.disabled = true;
        }
      }
      if (inspBtnPeakSSqrtB) {
        if (grid && grid.peakSSqrtBCellIdx >= 0 && grid.cells[grid.peakSSqrtBCellIdx]) {
          var pkSSB = grid.cells[grid.peakSSqrtBCellIdx];
          var ssbTxt = isFinite(pkSSB.s_over_sqrt_b) ? fmtQtyCell(pkSSB.s_over_sqrt_b, "ssqrtb", false) : "\u221e";
          inspBtnPeakSSqrtB.textContent = "Peak S/\u221aB \u00b7 " + ssbTxt;
          inspBtnPeakSSqrtB.disabled = false;
        } else {
          inspBtnPeakSSqrtB.textContent = "Peak S/\u221aB \u00b7 \u2014";
          inspBtnPeakSSqrtB.disabled = true;
        }
      }
      hideKpiTip();
      inspLeftCol.innerHTML = "";
      inspCenterCol.innerHTML = "";
      inspRightCol.innerHTML = "";

      var qm = state.qtyMode || "weighted";
      var sigKpiLbl = qm === "raw" ? "Signal (Raw)" : (qm === "effective" ? "Signal (Eff)" : "Signal");
      var bkgKpiLbl = qm === "raw" ? "Bkg (Raw)" : (qm === "effective" ? "Bkg (Eff)" : "Background");

      function makeKpiBox(extraCls, lbl, val, tipHead, tipBody) {
        var box = el("div", {
          className: "hf3d-kpi " + extraCls,
          "aria-label": tipHead ? (tipHead + " — " + tipBody) : lbl
        }, [
          el("span", { className: "hf3d-kpi-lbl", text: lbl }),
          el("span", { className: "hf3d-kpi-val", text: val })
        ]);
        if (tipHead || tipBody) {
          box.addEventListener("mouseenter", function () { showKpiTip(box, tipHead, tipBody); });
          box.addEventListener("mouseleave", hideKpiTip);
        }
        return box;
      }

      function sigTipText(activeCell) {
        if (qm === "raw") {
          return {
            head: activeCell ? ("Signal raw MC count: " + fmtInt(activeCell.sig_raw)) : "Signal raw MC event count",
            body: "Exact unweighted MC events in this bin across enabled eras (no error bar shown in Raw mode)."
          };
        }
        if (qm === "effective") {
          return {
            head: activeCell ? ("Signal effective events: " + fmtEff(activeCell.sig_eff)) : "Signal effective MC events",
            body: "Effective MC count N_eff = (\u03a3w)\u00b2 / \u03a3w\u00b2 from weighted yield and MC stat variance."
          };
        }
        if (!cap.has_err) {
          return {
            head: activeCell ? ("Signal weighted yield: " + fmtYield(activeCell.sig)) : "Signal weighted yield",
            body: "No MC uncertainties supplied in the input JSON."
          };
        }
        var rawNote = (activeCell && cap.has_raw) ? ("  (N_raw = " + fmtInt(activeCell.sig_raw) + ")") : "";
        return {
          head: activeCell
            ? ("Signal: " + fmtYield(activeCell.sig) + " \u00b1 " + fmtYield(activeCell.sig_err) + rawNote)
            : "Signal weighted yield \u00b1 MC stat error",
          body: "Error is weighted MC statistical uncertainty \u221a(\u03a3w\u00b2), summed in quadrature across enabled eras (not \u221aN; excludes systematics)."
        };
      }

      function bkgTipText(activeCell) {
        if (qm === "raw") {
          return {
            head: activeCell ? ("Background raw MC count: " + fmtInt(activeCell.total_raw)) : "Background raw MC event count",
            body: "Exact unweighted MC events across enabled processes and eras (no error bar shown in Raw mode)."
          };
        }
        if (qm === "effective") {
          return {
            head: activeCell ? ("Background effective events: " + fmtEff(activeCell.total_eff)) : "Background effective MC events",
            body: "Effective MC count N_eff = (\u03a3w)\u00b2 / \u03a3w\u00b2 across enabled background processes and eras."
          };
        }
        if (!cap.has_err) {
          return {
            head: activeCell ? ("Total background yield: " + fmtYield(activeCell.total_bkg)) : "Total background weighted yield",
            body: "No MC uncertainties supplied in the input JSON."
          };
        }
        var rawNoteB = (activeCell && cap.has_raw) ? ("  (N_raw = " + fmtInt(activeCell.total_raw) + ")") : "";
        return {
          head: activeCell
            ? ("Background: " + fmtYield(activeCell.total_bkg) + " \u00b1 " + fmtYield(activeCell.bkg_err) + rawNoteB)
            : "Background weighted yield \u00b1 MC stat error",
          body: "Error is weighted MC statistical uncertainty \u221a(\u03a3w\u00b2), summed in quadrature across enabled processes and eras (not \u221aN; excludes systematics)."
        };
      }

      if (!hasCell) {
        inspLeftCol.appendChild(el("span", {
          className: "hf3d-insp-idle-msg",
          text: "Hover any bin above to inspect"
        }));
        inspLeftCol.appendChild(el("span", {
          className: "hf3d-insp-idle-sub",
          text: "Click a bin to select \u00b7 Click bin name to copy"
        }));

        var idleSigTip = sigTipText(null);
        var idleBkgTip = bkgTipText(null);
        var idleKpis = [
          hasSignals ? makeKpiBox("is-sig is-placeholder", sigKpiLbl, "\u2014", idleSigTip.head, idleSigTip.body) : null,
          makeKpiBox("is-bkg is-placeholder", bkgKpiLbl, "\u2014", idleBkgTip.head, idleBkgTip.body),
          hasSignals ? makeKpiBox("is-sb is-placeholder", "S / B", "\u2014", "Signal-to-background ratio (S / B)", "Weighted signal divided by total enabled weighted background.") : null,
          (hasSignals && state.showSSqrtB) ? makeKpiBox("is-ssb is-placeholder", "S / \u221aB", "\u2014", "Significance proxy (S / \u221aB)", "Weighted signal divided by \u221a(enabled weighted background).") : null,
          cap.has_fakes ? makeKpiBox("is-fake is-placeholder", "Fake", "\u2014", "Fake-lepton background fraction", "Percentage of total weighted background coming from fake-lepton components.") : null
        ];
        inspCenterCol.appendChild(el("div", { className: "hf3d-kpi-strip" }, idleKpis));
        inspRightCol.appendChild(el("span", {
          className: "hf3d-insp-idle-sub",
          text: "Per-component breakdown appears on hover / select"
        }));
        scheduleHistRender();
        return;
      }

      var cell = grid.cells[activeIdx];
      var singleBin = cell.isSingle ? cell.bins[0] : null;
      var copyText = singleBin ? singleBin.bin : cell.displayTitle;

      var attrTags = [];
      if (singleBin) {
        if (singleBin.region !== "All") attrTags.push(singleBin.region);
        if (singleBin.tier !== "All") attrTags.push(singleBin.tier);
        if (singleBin.category !== "All" && singleBin.category !== "all") attrTags.push(prettyCategory(singleBin.category, cap.sideband_short));
        if (singleBin.PTISR !== "all") attrTags.push("pT(ISR) " + singleBin.PTISR);
        if (singleBin.RISR !== "all") attrTags.push("R(ISR) " + singleBin.RISR);
        if (singleBin.Mperp !== "all") attrTags.push("M\u22a5 " + singleBin.Mperp);
        if (singleBin.lephad !== "all") attrTags.push("lep/had " + singleBin.lephad);
        var builtInSkip = { region: 1, tier: 1, category: 1, PTISR: 1, RISR: 1, Mperp: 1, lephad: 1 };
        for (var ak3 in singleBin.attrs) {
          if (Object.prototype.hasOwnProperty.call(singleBin.attrs, ak3) && !builtInSkip[ak3]) {
            var av3 = singleBin.attrs[ak3];
            if (av3 && av3 !== "all" && av3 !== "All") {
              attrTags.push(dimLabel(ak3, data) + " " + av3);
            }
          }
        }
      }

      var binCodeEl = el("code", {
        className: "hf3d-bin-code",
        title: copyText + " \u2014 click to copy",
        onClick: function (ev) {
          ev.stopPropagation();
          copyToClipboard(copyText, binCodeEl);
        }
      }, [
        copyText,
        el("span", { className: "hf3d-bin-code-toast", text: "Copied!" })
      ]);
      inspLeftCol.appendChild(binCodeEl);
      if (attrTags.length > 0) {
        inspLeftCol.appendChild(el("div", { className: "hf3d-insp-attr-strip" }, attrTags.map(function (t) {
          return el("span", { className: "hf3d-attr-tag", text: t });
        })));
      }

      var fakePct = cell.total_bkg > 1e-12 ? (100 * cell.total_fakes / cell.total_bkg) : 0;
      var sOverSqrtB = cell.total_bkg > 1e-12 ? (cell.sig / Math.sqrt(cell.total_bkg)) : 0;

      /* Signal & Background KPI values strictly follow the active top-bar quantity mode (with MC stat error ±√Σw² in weighted mode) */
      var sigKpiVal;
      if (sigBlobLoading) sigKpiVal = "\u2026";
      else if (qm === "raw") sigKpiVal = fmtInt(cell.sig_raw);
      else if (qm === "effective") sigKpiVal = fmtEff(cell.sig_eff);
      else sigKpiVal = fmtYield(cell.sig) + (cap.has_err && cell.sig_err > 1e-4 ? (" \u00b1 " + fmtYield(cell.sig_err)) : "");

      var bkgKpiVal;
      var bkgIsZeroRaw = false;
      if (qm === "raw") {
        bkgKpiVal = fmtInt(cell.total_raw);
        bkgIsZeroRaw = cap.has_raw && cell.total_raw === 0;
      } else if (qm === "effective") {
        bkgKpiVal = fmtEff(cell.total_eff);
      } else {
        bkgKpiVal = fmtYield(cell.total_bkg) + (cap.has_err && cell.bkg_err > 1e-4 ? (" \u00b1 " + fmtYield(cell.bkg_err)) : "");
      }

      var useFakeP = state.bkgPartition === "fake" && data.hasFakesPartition;
      var activeComps = activePartitionList(data, state.bkgPartition);
      var activeMap = qm === "raw"
        ? (useFakeP ? cell.bkg_by_fake_raw : cell.bkg_raw)
        : (qm === "effective"
          ? (useFakeP ? cell.bkg_by_fake_eff : cell.bkg_eff)
          : (useFakeP ? cell.bkg_by_fake : cell.bkg));

      var procPills = [];
      for (var i = 0; i < activeComps.length; i++) {
        var pr = activeComps[i];
        if (state.disabledKeys[pr.key]) continue;
        var pv = activeMap[pr.key] || 0;
        if (pv <= 1e-9 && (qm === "raw" ? cell.total_raw > 0 : cell.total_bkg > 1e-9)) continue;
        var isHiPill = Boolean(state.hoverCompKey && state.hoverCompKey === pr.key);
        var pvStr = qm === "raw" ? fmtInt(pv) : (qm === "effective" ? fmtEff(pv) : fmtYield(pv));
        procPills.push(el("span", { className: "hf3d-proc-pill" + (isHiPill ? " is-highlighted" : "") }, [
          el("span", { className: "hf3d-swatch", style: { background: pr.color } }),
          pr.label + " ",
          el("b", { text: pvStr })
        ]));
      }

      var actSigTip = sigTipText(cell);
      var actBkgTip = bkgTipText(cell);
      var activeKpis = [
        hasSignals ? makeKpiBox("is-sig", sigKpiLbl, sigKpiVal, actSigTip.head, actSigTip.body) : null,
        makeKpiBox("is-bkg" + (bkgIsZeroRaw ? " is-zero-raw" : ""), bkgKpiLbl, bkgKpiVal, actBkgTip.head, actBkgTip.body),
        hasSignals ? makeKpiBox("is-sb", "S / B", fmtRatio(cell.sig, cell.total_bkg), "Signal-to-background ratio (S / B)", "Weighted signal (" + fmtYield(cell.sig) + ") divided by total enabled weighted background (" + fmtYield(cell.total_bkg) + ").") : null,
        (hasSignals && state.showSSqrtB) ? makeKpiBox("is-ssb", "S / \u221aB", cell.total_bkg > 1e-12 ? fmtYield(sOverSqrtB) : (cell.sig > 0 ? "\u221e" : "0"), "Significance proxy (S / \u221aB)", "Weighted signal (" + fmtYield(cell.sig) + ") divided by \u221a(" + fmtYield(cell.total_bkg) + ").") : null,
        cap.has_fakes ? makeKpiBox("is-fake", "Fake", grid.fakesExact ? (fakePct.toFixed(1) + "%") : "\u2014", "Fake-lepton background fraction", "Percentage of total weighted background in this bin coming from fake-lepton components.") : null
      ];
      inspCenterCol.appendChild(el("div", { className: "hf3d-kpi-strip" }, activeKpis));
      if (procPills.length > 0) {
        inspRightCol.appendChild(el("div", { className: "hf3d-proc-pills" }, procPills));
      } else {
        inspRightCol.appendChild(el("span", { className: "hf3d-insp-idle-sub", text: "No active background components" }));
      }
      scheduleHistRender();
    }

    function copyToClipboard(text, targetEl) {
      function flash() {
        if (!targetEl) return;
        targetEl.classList.add("is-copied");
        setTimeout(function () { targetEl.classList.remove("is-copied"); }, 1050);
      }
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(text).then(flash, function () { fallbackCopy(text, flash); });
      } else {
        fallbackCopy(text, flash);
      }
    }

    function fallbackCopy(text, cb) {
      try {
        var ta = document.createElement("textarea");
        ta.value = text;
        ta.style.position = "fixed";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        document.execCommand("copy");
        document.body.removeChild(ta);
        cb();
      } catch (e) { /* no-op */ }
    }

    /* ── Top Bins Drawer Table ────────────────────────────────────────────── */
    function renderTopBinsTable() {
      topTbody.innerHTML = "";
      var grid = state.grid;
      if (!grid) return;

      var nonNull = [];
      for (var i = 0; i < grid.cells.length; i++) {
        if (grid.cells[i]) nonNull.push(grid.cells[i]);
      }

      var sortKey = state.topSort;
      function score(c) {
        if (sortKey === "signal") return c.sig;
        if (sortKey === "s_sqrt_b") return c.total_bkg > 1e-12 ? (c.sig / Math.sqrt(c.total_bkg)) : 0;
        if (sortKey === "fakes") return c.total_fakes;
        return c.total_bkg;
      }
      nonNull.sort(function (a, b) { return score(b) - score(a); });

      var top = nonNull.slice(0, 10);
      var sortLabels = { signal: "Signal S", s_sqrt_b: "S/\u221aB", fakes: "Fakes", bkg: "Total Bkg" };
      topSummaryMeta.textContent = "Sorted by " + (sortLabels[sortKey] || "Total Bkg") + " \u00b7 " + nonNull.length + " active cells";

      for (var r = 0; r < top.length; r++) {
        (function (cell, rank) {
          var fakePct = cell.total_bkg > 1e-12 ? (100 * cell.total_fakes / cell.total_bkg).toFixed(1) + "%" : "0.0%";
          var ssb = cell.total_bkg > 1e-12 ? fmtYield(cell.sig / Math.sqrt(cell.total_bkg)) : (cell.sig > 0 ? "\u221e" : "0");
          var tr = el("tr", {
            className: cell.cellIdx === state.pinnedCellIdx ? "is-pinned" : "",
            onMouseenter: function () {
              if (state.hoverCellIdx !== cell.cellIdx) {
                state.hoverCellIdx = cell.cellIdx;
                renderInspector();
                scheduleRender();
              }
            },
            onMouseleave: function () {
              if (state.hoverCellIdx === cell.cellIdx) {
                state.hoverCellIdx = -1;
                renderInspector();
                scheduleRender();
              }
            },
            onClick: function () {
              state.pinnedCellIdx = state.pinnedCellIdx === cell.cellIdx ? -1 : cell.cellIdx;
              renderInspector();
              renderTopBinsTable();
              scheduleRender();
              if (state.pinnedCellIdx >= 0) scrollCellIntoTable(state.pinnedCellIdx);
            }
          }, [
            el("td", { className: "num", text: String(rank) }),
            el("td", { className: "txt hf3d-tbl-bin", text: cell.displayTitle }),
            hasSignals ? el("td", { className: "num", text: fmtYield(cell.sig) }) : null,
            el("td", { className: "num", text: fmtYield(cell.total_bkg) }),
            cap.has_fakes ? el("td", { className: "num", text: grid.fakesExact ? fmtYield(cell.total_fakes) : "\u2014" }) : null,
            cap.has_fakes ? el("td", { className: "num", text: grid.fakesExact ? fakePct : "\u2014" }) : null,
            hasSignals ? el("td", { className: "num", text: ssb }) : null
          ]);
          topTbody.appendChild(tr);
        })(top[r], r + 1);
      }
    }

    /* ── Multi-ID Variant Switching (Lazy-Decode + <5ms Cached Instant Swap) ── */
    function getCurrentPinnedBinName() {
      if (state.pinnedCellIdx < 0 || !state.grid || !state.grid.cells[state.pinnedCellIdx]) return null;
      var cell = state.grid.cells[state.pinnedCellIdx];
      return (cell.isSingle && cell.bins && cell.bins[0]) ? cell.bins[0].bin : cell.displayTitle;
    }

    function ensureVariantDataLoaded(vObj) {
      if (!vObj) return;
      var vId = vObj.id;
      var cache = variantCache[vId];
      if (!cache) {
        cache = { decodedSigBlob: null, sigPromise: null, sigFailed: false, decodedBinHists: null, histsPromise: null, histsFailed: false };
        variantCache[vId] = cache;
      }

      data.bkgEras = vObj.bkgEras;
      data.hasBkgEras = Boolean(vObj.bkgEras);
      data.signalBlobGz = vObj.signalBlobGz;
      data.signalSparse = vObj.signalSparse;
      data.binHistsGz = vObj.binHistsGz;
      state.noHistsForVariant = (!vObj.binHistsGz && hasVariants) ? vObj.label : "";

      /* Signal blob: instant cache hit or lazy async decode */
      if (!vObj.signalBlobGz) {
        decodedSigBlob = null;
        sigBlobLoading = false;
      } else if (cache.decodedSigBlob) {
        decodedSigBlob = cache.decodedSigBlob;
        sigBlobLoading = false;
      } else if (cache.sigFailed) {
        decodedSigBlob = null;
        sigBlobLoading = false;
      } else {
        decodedSigBlob = null;
        sigBlobLoading = true;
        if (!cache.sigPromise) {
          cache.sigPromise = decodeSignalBlobGz(vObj.signalBlobGz).then(function (decoded) {
            cache.decodedSigBlob = decoded;
            if (state.activeVariantId === vId) {
              decodedSigBlob = decoded;
              sigBlobLoading = false;
              loadActiveSignalArray(state.activeSignal);
              recomputeAndRender(getCurrentPinnedBinName());
            }
          }, function () {
            cache.sigFailed = true;
            if (state.activeVariantId === vId) {
              sigBlobLoading = false;
              recomputeAndRender(getCurrentPinnedBinName());
            }
          });
        }
      }

      /* 1D bin hists blob: instant cache hit or lazy async decode */
      if (!vObj.binHistsGz) {
        decodedBinHists = null;
        binHistsLoading = false;
      } else if (cache.decodedBinHists) {
        decodedBinHists = cache.decodedBinHists;
        binHistsLoading = false;
      } else if (cache.histsFailed) {
        decodedBinHists = null;
        binHistsLoading = false;
      } else {
        decodedBinHists = null;
        binHistsLoading = true;
        if (!cache.histsPromise) {
          cache.histsPromise = decodeBinHistsGz(vObj.binHistsGz).then(function (decodedH) {
            cache.decodedBinHists = decodedH;
            if (state.activeVariantId === vId) {
              decodedBinHists = decodedH;
              binHistsLoading = false;
              scheduleHistRender();
            }
          }, function () {
            cache.histsFailed = true;
            if (state.activeVariantId === vId) {
              binHistsLoading = false;
              scheduleHistRender();
            }
          });
        }
      }
    }

    function setActiveVariant(variantId) {
      if (!hasVariants || !variantId || variantId === state.activeVariantId) return;
      var vObj = variantById[variantId];
      if (!vObj) return;

      var savedPinBinName = getCurrentPinnedBinName();
      var savedSL = tableScrollEl ? tableScrollEl.scrollLeft : 0;
      var savedST = tableScrollEl ? tableScrollEl.scrollTop : 0;

      state.activeVariantId = vObj.id;
      for (var k in variantBtns) {
        if (Object.prototype.hasOwnProperty.call(variantBtns, k)) {
          var isAct = k === vObj.id;
          variantBtns[k].classList.toggle("is-active", isAct);
          variantBtns[k].setAttribute("aria-pressed", isAct ? "true" : "false");
        }
      }

      ensureVariantDataLoaded(vObj);
      reaggregateBkgForEras(data, state.enabledEras);
      loadActiveSignalArray(state.activeSignal);
      recomputeAndRender(savedPinBinName);

      if (tableScrollEl) {
        tableScrollEl.scrollLeft = savedSL;
        tableScrollEl.scrollTop = savedST;
      }
    }

    function stepVariant(delta) {
      if (!hasVariants || data.variants.length <= 1) return;
      var curIdx = 0;
      for (var i = 0; i < data.variants.length; i++) {
        if (data.variants[i].id === state.activeVariantId) { curIdx = i; break; }
      }
      var n = data.variants.length;
      var nextIdx = ((curIdx + delta) % n + n) % n;
      setActiveVariant(data.variants[nextIdx].id);
    }

    /* ── Recompute Grid & Header Badges (STRICT ZERO SHIFT!) ──────────────── */
    function recomputeAndRender(preserveBinName) {
      var filtered = getSliceBaseBins();
      var grid = buildGrid(filtered, data, state, sigBuffers);
      state.grid = grid;

      if (preserveBinName) {
        var matchedIdx = -1;
        for (var ciP = 0; ciP < grid.cells.length; ciP++) {
          var ccP = grid.cells[ciP];
          if (!ccP) continue;
          var nmP = (ccP.isSingle && ccP.bins && ccP.bins[0]) ? ccP.bins[0].bin : ccP.displayTitle;
          if (nmP === preserveBinName) { matchedIdx = ciP; break; }
        }
        state.pinnedCellIdx = matchedIdx;
      }

      if (state.pinnedCellIdx >= grid.cells.length || !grid.cells[state.pinnedCellIdx]) {
        state.pinnedCellIdx = -1;
      }
      if (state.hoverCellIdx >= grid.cells.length || !grid.cells[state.hoverCellIdx]) {
        state.hoverCellIdx = -1;
      }

      var qm = state.qtyMode;
      var qmLbl = qtyModeLabel(qm);

      /* Update fixed-width shared stage header badges */
      if (stageSigBadge) {
        var sigBadgeTxt;
        if (sigBlobLoading) sigBadgeTxt = "\u03a3S = \u2026";
        else if (qm === "raw") sigBadgeTxt = "Raw S = " + fmtInt(grid.sumSigRaw);
        else if (qm === "sb") sigBadgeTxt = "Max S/B " + fmtQtyCell(grid.maxSig, "sb", false);
        else if (qm === "ssqrtb") sigBadgeTxt = "Max S/\u221aB " + fmtQtyCell(grid.maxSig, "ssqrtb", false);
        else sigBadgeTxt = "\u03a3S = " + fmtYield(grid.sumSig);
        stageSigBadge.textContent = sigBadgeTxt;
        stageSigBadge.title = state.activeSignal ? (state.activeSignal.label + " \u00b7 " + sigBadgeTxt) : sigBadgeTxt;
      }

      updateStageBkgBadge();

      var activeSliceLbl = "";
      for (var sl0 = 0; sl0 < sliceInfo.slices.length; sl0++) {
        if (sliceInfo.slices[sl0].id === state.sliceId) { activeSliceLbl = sliceInfo.slices[sl0].label; break; }
      }
      var orgTag = state.colDim === "compact" ? "Compact Square" : (dimLabel(state.rowDim, data) + " \u00d7 " + dimLabel(state.colDim, data));
      var minTag = (qm === "weighted" && state.minYield > 0) ? ("min \u2265 " + state.minYield) : "";
      stageSummaryEl.textContent = [activeSliceLbl, orgTag, qmLbl, minTag].filter(Boolean).join(" \u00b7 ");

      var shortLumi = state.activeLumiLabel ? state.activeLumiLabel.replace(/\s*\([^)]*\)\s*$/, "") : "";
      sliceMetaText.textContent = filtered.length + " bins" +
        (shortLumi && hasMultiEras ? (" \u00b7 " + shortLumi) : "");

      updateZeroRawBanner();
      updateSignalGradBar();
      renderBkgLegend();
      renderInspector();
      renderTopBinsTable();
      if (state.viewMode === "table") {
        renderYieldTable();
      } else {
        scheduleRender();
      }
      scheduleHistRender();
      updateMinimapHeaderBadge();
      scheduleMinimapRender();
    }

    function computeBinEnabledRaw(bn) {
      var compsAll = activePartitionList(data, state.bkgPartition);
      var useFakeP = state.bkgPartition === "fake" && data.hasFakesPartition;
      var anyOff = false;
      for (var i = 0; i < compsAll.length; i++) {
        if (state.disabledKeys[compsAll[i].key]) { anyOff = true; break; }
      }
      if (!anyOff || compsAll.length === 0) return bn.total_raw;
      var sumR = 0;
      var rMap = useFakeP ? bn.bkg_by_fake_raw : bn.bkg_raw;
      for (var j = 0; j < compsAll.length; j++) {
        if (state.disabledKeys[compsAll[j].key]) continue;
        sumR += (rMap[compsAll[j].key] || 0);
      }
      return Math.round(sumR);
    }

    function findSliceForBin(bn) {
      for (var i = 0; i < sliceInfo.slices.length; i++) {
        var sl = sliceInfo.slices[i];
        var regMatch = sl.region === "ALL" || bn.region === sl.region || (state.includeSidebands && bn.is_sideband && bn.base_region === sl.region);
        var tierMatch = sl.tier === "ALL" || bn.tier === sl.tier;
        if (regMatch && tierMatch) return sl;
      }
      return sliceInfo.slices[sliceInfo.slices.length - 1] || null;
    }

    function updateZeroRawBanner() {
      if (!zeroBannerEl || !state.grid) return;
      var grid = state.grid;
      if (grid.zeroRawBkgCount > 0) {
        var n = grid.zeroRawBkgCount;
        var activeSliceLbl = "";
        for (var i = 0; i < sliceInfo.slices.length; i++) {
          if (sliceInfo.slices[i].id === state.sliceId) { activeSliceLbl = sliceInfo.slices[i].label; break; }
        }
        zeroBannerMsg.textContent = "\u26a0 " + n + (n === 1 ? " bin: 0 raw bkg" : " bins: 0 raw bkg");
        zeroBannerEl.title = n + (n === 1 ? " bin in " : " bins in ") +
          (activeSliceLbl || "active slice") + " " + (n === 1 ? "has" : "have") +
          " 0 raw background events (fit stability risk)";
        pendingZeroJump = { sliceId: state.sliceId };
        zeroBannerJumpBtn.textContent = "Jump";
        zeroBannerEl.classList.add("is-active");
        return;
      }

      /* Also check all other active bins across the dataset so empty bins outside the default slice never go unnoticed */
      var globalZero = 0;
      var firstOffender = null;
      for (var bi = 0; bi < data.bins.length; bi++) {
        var bn = data.bins[bi];
        if (!state.includeSidebands && bn.is_sideband) continue;
        if (computeBinEnabledRaw(bn) === 0) {
          globalZero++;
          if (!firstOffender) firstOffender = bn;
        }
      }
      if (globalZero > 0 && firstOffender) {
        var targetSlice = findSliceForBin(firstOffender);
        var loc = targetSlice ? targetSlice.label : firstOffender.region;
        zeroBannerMsg.textContent = "\u26a0 " + globalZero + " bins (" + loc + "): 0 raw bkg";
        zeroBannerEl.title = globalZero + (globalZero === 1 ? " bin" : " bins") +
          " in other regions (e.g. " + loc + ") " + (globalZero === 1 ? "has" : "have") +
          " 0 raw background events (fit stability risk)";
        pendingZeroJump = { sliceId: targetSlice ? targetSlice.id : state.sliceId };
        zeroBannerJumpBtn.textContent = "Open";
        zeroBannerEl.classList.add("is-active");
      } else {
        pendingZeroJump = null;
        zeroBannerEl.classList.remove("is-active");
      }
    }

    /* ── HiDPI Canvas Sizing & Render Scheduling (60 FPS RAF) ─────────────── */
    var rafPending = false;
    function scheduleRender() {
      if (state.viewMode === "table") {
        updateYieldTableHighlights();
        return;
      }
      if (rafPending) return;
      rafPending = true;
      window.requestAnimationFrame(function () {
        rafPending = false;
        renderBothCanvases();
      });
    }

    function sizeCanvas(canvas, wrap) {
      var rect = wrap.getBoundingClientRect();
      var cssW = Math.max(260, Math.round(rect.width));
      var cssH = state.stageCanvasH || 450;
      var dpr = Math.min(window.devicePixelRatio || 1, 2.5);
      var targetW = Math.round(cssW * dpr);
      var targetH = Math.round(cssH * dpr);
      if (canvas.width !== targetW || canvas.height !== targetH) {
        canvas.width = targetW;
        canvas.height = targetH;
      }
      var ctx = canvas.getContext("2d");
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      return { ctx: ctx, w: cssW, h: cssH };
    }

    function getScales() {
      var grid = state.grid;
      if (!grid) {
        var empty = buildZScale(1, state.logZ);
        return { sigScale: empty, bkgScale: empty };
      }
      var bkgMax = (state.viewMode === "2d" && grid.hasHoverHighlight) ? grid.maxSelBkg : grid.maxBkg;
      var sameUnits = state.qtyMode !== "sb" && state.qtyMode !== "ssqrtb";
      if (state.matchZ && hasSignals && sameUnits) {
        var commonMax = Math.max(grid.maxSig, bkgMax, 1e-6);
        var shared = buildZScale(commonMax, state.logZ);
        return { sigScale: shared, bkgScale: shared };
      }
      return {
        sigScale: buildZScale(grid.maxSig, state.logZ),
        bkgScale: buildZScale(bkgMax, state.logZ)
      };
    }

    function renderBothCanvases() {
      if (!state.grid) return;
      var theme = THEMES[state.theme] || THEMES.cms_light;
      var scales = getScales();

      if (hasSignals) {
        var sSurf = sizeCanvas(sigCanvas, sigWrap);
        if (state.viewMode === "3d") {
          state.sigHits = render3DPanel(sSurf.ctx, sSurf.w, sSurf.h, state.grid, "sig", scales.sigScale, state.cam, theme, state, data, false);
        } else {
          state.sigHits = render2DPanel(sSurf.ctx, sSurf.w, sSurf.h, state.grid, "sig", scales.sigScale, theme, state, data, false);
        }
      }

      var bSurf = sizeCanvas(bkgCanvas, bkgWrap);
      if (state.viewMode === "3d") {
        state.bkgHits = render3DPanel(bSurf.ctx, bSurf.w, bSurf.h, state.grid, "bkg", scales.bkgScale, state.cam, theme, state, data, false);
      } else {
        state.bkgHits = render2DPanel(bSurf.ctx, bSurf.w, bSurf.h, state.grid, "bkg", scales.bkgScale, theme, state, data, false);
      }
    }

    /* ── Smooth Camera Transitions & Lockstep Pointer Controls ────────────── */
    function animateCamera(target) {
      if (state.camAnim) {
        window.cancelAnimationFrame(state.camAnim);
        state.camAnim = null;
      }
      var start = {
        yaw: state.cam.yaw,
        pitch: state.cam.pitch,
        zoom: state.cam.zoom,
        panX: state.cam.panX,
        panY: state.cam.panY
      };
      /* Shortest angular path for yaw */
      var dyaw = ((target.yaw - start.yaw + Math.PI * 3) % (Math.PI * 2)) - Math.PI;
      var t0 = performance.now();
      var dur = 240;

      function step(now) {
        var u = clamp((now - t0) / dur, 0, 1);
        var ease = 1 - Math.pow(1 - u, 3);
        state.cam.yaw = start.yaw + dyaw * ease;
        state.cam.pitch = start.pitch + (target.pitch - start.pitch) * ease;
        state.cam.zoom = start.zoom + (target.zoom - start.zoom) * ease;
        state.cam.panX = start.panX + (target.panX - start.panX) * ease;
        state.cam.panY = start.panY + (target.panY - start.panY) * ease;
        renderBothCanvases();
        if (u < 1) {
          state.camAnim = window.requestAnimationFrame(step);
        } else {
          state.camAnim = null;
        }
      }
      state.camAnim = window.requestAnimationFrame(step);
    }

    function zoomBy(factor) {
      state.cam.zoom = clamp(state.cam.zoom * factor, 0.55, 2.8);
      scheduleRender();
    }

    function attachCanvasInteraction(canvas, panelKind) {
      var dragMode = null; /* "orbit" | "pan" */
      var startX = 0, startY = 0;
      var lastX = 0, lastY = 0;
      var moved = false;

      canvas.addEventListener("contextmenu", function (ev) {
        if (state.viewMode === "3d") ev.preventDefault();
      });

      canvas.addEventListener("pointerdown", function (ev) {
        if (ev.button !== 0 && ev.button !== 2) return;
        if (state.camAnim) {
          window.cancelAnimationFrame(state.camAnim);
          state.camAnim = null;
        }
        startX = lastX = ev.clientX;
        startY = lastY = ev.clientY;
        moved = false;
        if (state.viewMode === "3d") {
          dragMode = (ev.shiftKey || ev.button === 2) ? "pan" : "orbit";
          canvas.classList.add("is-dragging");
        } else {
          dragMode = "click";
        }
        if (canvas.setPointerCapture) {
          try { canvas.setPointerCapture(ev.pointerId); } catch (e) { /* ignore */ }
        }
      });

      canvas.addEventListener("pointermove", function (ev) {
        var rect = canvas.getBoundingClientRect();
        var mx = ev.clientX - rect.left;
        var my = ev.clientY - rect.top;

        if (dragMode === "orbit" || dragMode === "pan") {
          var dx = ev.clientX - lastX;
          var dy = ev.clientY - lastY;
          if (Math.hypot(ev.clientX - startX, ev.clientY - startY) > 4) moved = true;
          lastX = ev.clientX;
          lastY = ev.clientY;

          if (dragMode === "orbit") {
            state.cam.yaw -= dx * 0.0082;
            state.cam.pitch = clamp(state.cam.pitch + dy * 0.0072, 0.09, 1.46);
          } else {
            state.cam.panX += dx;
            state.cam.panY += dy;
          }
          scheduleRender();
          return;
        }

        var hits = panelKind === "sig" ? state.sigHits : state.bkgHits;
        var hitIdx = hitTestItems(hits, mx, my);
        canvas.classList.toggle("is-hovering", hitIdx >= 0);
        if (hitIdx !== state.hoverCellIdx) {
          state.hoverCellIdx = hitIdx;
          if (state.pinnedCellIdx < 0) renderInspector();
          scheduleRender();
        }
      });

      canvas.addEventListener("pointerup", function (ev) {
        var wasDrag = dragMode;
        dragMode = null;
        canvas.classList.remove("is-dragging");
        if (canvas.releasePointerCapture) {
          try { canvas.releasePointerCapture(ev.pointerId); } catch (e) { /* ignore */ }
        }
        if (wasDrag && !moved) {
          var rect = canvas.getBoundingClientRect();
          var mx = ev.clientX - rect.left;
          var my = ev.clientY - rect.top;
          var hits = panelKind === "sig" ? state.sigHits : state.bkgHits;
          var hitIdx = hitTestItems(hits, mx, my);
          if (hitIdx >= 0) {
            state.pinnedCellIdx = state.pinnedCellIdx === hitIdx ? -1 : hitIdx;
          } else {
            state.pinnedCellIdx = -1;
          }
          renderInspector();
          renderTopBinsTable();
          scheduleRender();
        }
      });

      canvas.addEventListener("pointerleave", function () {
        if (dragMode) return;
        canvas.classList.remove("is-hovering");
        if (state.hoverCellIdx !== -1) {
          state.hoverCellIdx = -1;
          if (state.pinnedCellIdx < 0) renderInspector();
          scheduleRender();
        }
      });

      canvas.addEventListener("wheel", function (ev) {
        if (state.viewMode !== "3d") return;
        ev.preventDefault();
        var factor = ev.deltaY < 0 ? 1.09 : 0.917;
        zoomBy(factor);
      }, { passive: false });
    }

    if (hasSignals) attachCanvasInteraction(sigCanvas, "sig");
    attachCanvasInteraction(bkgCanvas, "bkg");

    /* ── Offline 2x HiDPI Multi-Artifact Export & Dimmed Modal ────────────── */
    function triggerCanvasDownload(canvas, filename) {
      function fireHref(href, revokeLater) {
        var link = document.createElement("a");
        link.download = filename;
        link.href = href;
        document.body.appendChild(link);
        link.click();
        document.body.removeChild(link);
        if (revokeLater && typeof URL !== "undefined" && URL.revokeObjectURL) {
          setTimeout(function () { URL.revokeObjectURL(href); }, 4000);
        }
      }
      if (canvas.toBlob && typeof URL !== "undefined" && URL.createObjectURL) {
        canvas.toBlob(function (blob) {
          if (blob) {
            fireHref(URL.createObjectURL(blob), true);
          } else {
            fireHref(canvas.toDataURL("image/png"), false);
          }
        }, "image/png");
      } else {
        fireHref(canvas.toDataURL("image/png"), false);
      }
    }

    function sanitizeFilenamePart(s, maxLen) {
      var out = String(s || "").replace(/[^a-zA-Z0-9_-]+/g, "_").replace(/^_+|_+$/g, "");
      if (maxLen && out.length > maxLen) out = out.slice(0, maxLen);
      return out || "export";
    }

    function collectCellInspectorInfo(cell) {
      if (!cell) return null;
      var singleBin = cell.isSingle ? cell.bins[0] : null;
      var binName = singleBin ? singleBin.bin : cell.displayTitle;
      var attrTags = [];
      if (singleBin) {
        if (singleBin.region !== "All") attrTags.push(singleBin.region);
        if (singleBin.tier !== "All") attrTags.push(singleBin.tier);
        if (singleBin.category !== "All" && singleBin.category !== "all") attrTags.push(prettyCategory(singleBin.category, cap.sideband_short));
        if (singleBin.PTISR !== "all") attrTags.push("pT(ISR) " + singleBin.PTISR);
        if (singleBin.RISR !== "all") attrTags.push("R(ISR) " + singleBin.RISR);
        if (singleBin.Mperp !== "all") attrTags.push("M\u22a5 " + singleBin.Mperp);
        if (singleBin.lephad !== "all") attrTags.push("lep/had " + singleBin.lephad);
        var builtInSkip = { region: 1, tier: 1, category: 1, PTISR: 1, RISR: 1, Mperp: 1, lephad: 1 };
        for (var ak in singleBin.attrs) {
          if (Object.prototype.hasOwnProperty.call(singleBin.attrs, ak) && !builtInSkip[ak]) {
            var av = singleBin.attrs[ak];
            if (av && av !== "all" && av !== "All") {
              attrTags.push(dimLabel(ak, data) + " " + av);
            }
          }
        }
      }
      var fakePct = cell.total_bkg > 1e-12 ? (100 * cell.total_fakes / cell.total_bkg) : 0;
      var sOverSqrtB = cell.total_bkg > 1e-12 ? (cell.sig / Math.sqrt(cell.total_bkg)) : 0;
      var qmExp = state.qtyMode || "weighted";
      var sigTextExp = qmExp === "raw"
        ? fmtInt(cell.sig_raw)
        : (qmExp === "effective"
          ? fmtEff(cell.sig_eff)
          : (fmtYield(cell.sig) + (cap.has_err && cell.sig_err > 1e-4 ? (" \u00b1 " + fmtYield(cell.sig_err)) : "")));
      var bkgTextExp = qmExp === "raw"
        ? fmtInt(cell.total_raw)
        : (qmExp === "effective"
          ? fmtEff(cell.total_eff)
          : (fmtYield(cell.total_bkg) + (cap.has_err && cell.bkg_err > 1e-4 ? (" \u00b1 " + fmtYield(cell.bkg_err)) : "")));

      var useFakeP = state.bkgPartition === "fake" && data.hasFakesPartition;
      var activeComps = activePartitionList(data, state.bkgPartition);
      var activeMap = qmExp === "raw"
        ? (useFakeP ? cell.bkg_by_fake_raw : cell.bkg_raw)
        : (qmExp === "effective"
          ? (useFakeP ? cell.bkg_by_fake_eff : cell.bkg_eff)
          : (useFakeP ? cell.bkg_by_fake : cell.bkg));

      var procItems = [];
      for (var i = 0; i < activeComps.length; i++) {
        var pr = activeComps[i];
        if (state.disabledKeys[pr.key]) continue;
        var pv = activeMap[pr.key] || 0;
        if (pv <= 1e-9 && (qmExp === "raw" ? cell.total_raw > 0 : cell.total_bkg > 1e-9)) continue;
        var pvStr = qmExp === "raw" ? fmtInt(pv) : (qmExp === "effective" ? fmtEff(pv) : fmtYield(pv));
        procItems.push({ label: pr.label, color: pr.color, valStr: pvStr });
      }

      return {
        binName: binName,
        attrTags: attrTags,
        sigLbl: qmExp === "raw" ? "Signal (Raw):" : (qmExp === "effective" ? "Signal (Eff):" : "Signal:"),
        sigText: sigTextExp,
        bkgLbl: qmExp === "raw" ? "Bkg (Raw):" : (qmExp === "effective" ? "Bkg (Eff):" : "Bkg:"),
        bkgText: bkgTextExp,
        isZeroRaw: qmExp === "raw" && cap.has_raw && cell.total_raw === 0,
        sbText: fmtRatio(cell.sig, cell.total_bkg),
        ssbText: cell.total_bkg > 1e-12 ? fmtYield(sOverSqrtB) : (cell.sig > 0 ? "\u221e" : "0"),
        fakeText: state.grid && state.grid.fakesExact ? (fakePct.toFixed(1) + "%") : "\u2014",
        procItems: procItems
      };
    }

    function renderPlotExportCanvas() {
      if (!state.grid) return null;
      var theme = THEMES[state.theme] || THEMES.cms_light;
      var scales = getScales();
      var scaleOut = 2;
      var panelW = 680;
      var panelH = 490;
      var pad = 24;
      var headH = 58;
      var activeIdx = state.pinnedCellIdx >= 0 ? state.pinnedCellIdx : state.hoverCellIdx;
      var activeCell = (activeIdx >= 0 && state.grid.cells[activeIdx]) ? state.grid.cells[activeIdx] : null;
      var inspInfo = activeCell ? collectCellInspectorInfo(activeCell) : null;
      var inspBoxH = inspInfo ? 94 : 0;
      var inspGap = inspInfo ? 14 : 0;
      var cardHeadH = 38;
      var legH = 26;
      var gap = 18;
      var totalW = hasSignals ? (pad * 2 + panelW * 2 + gap) : (pad * 2 + panelW);
      var totalH = pad * 2 + headH + inspBoxH + inspGap + cardHeadH + legH + panelH;
      var fontSans = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";
      var fontMono = "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace";
      var export2d = state.viewMode === "2d";

      var off = document.createElement("canvas");
      off.width = totalW * scaleOut;
      off.height = totalH * scaleOut;
      var ctx = off.getContext("2d");
      ctx.setTransform(scaleOut, 0, 0, scaleOut, 0, 0);

      /* Background */
      ctx.fillStyle = theme.isDark ? "#0d1421" : "#ffffff";
      ctx.fillRect(0, 0, totalW, totalH);

      /* Title & CMS / Lumi header */
      var activeVarPlot = hasVariants ? getActiveVariantObj() : null;
      var exportTitlePlot = activeVarPlot ? (data.title + " \u2014 " + activeVarPlot.label) : data.title;
      ctx.fillStyle = theme.axisTitle;
      ctx.font = "700 18px " + fontSans;
      ctx.textAlign = "left";
      ctx.textBaseline = "top";
      ctx.fillText(exportTitlePlot, pad, pad);

      ctx.fillStyle = theme.tickText;
      ctx.font = "500 12.5px " + fontSans;
      var subLine = [
        data.cms_label,
        stageSummaryEl ? stageSummaryEl.textContent : "",
        state.logZ ? "Log Z" : "Linear Z",
        state.matchZ ? "Shared Scale" : ""
      ].filter(Boolean).join("  \u00b7  ");
      ctx.fillText(subLine, pad, pad + 25);

      if (state.activeLumiLabel) {
        ctx.textAlign = "right";
        ctx.font = "600 13px " + fontSans;
        ctx.fillText(state.activeLumiLabel, totalW - pad, pad + 4);
      }

      /* Highlighted-Bin Top Summary Box (renders exact Row 3 Inspector info cleanly above both plots!) */
      if (inspInfo) {
        var bx = pad;
        var by = pad + headH;
        var bw = totalW - pad * 2;
        var bh = inspBoxH;

        ctx.save();
        drawRoundedRectPath(ctx, bx, by, bw, bh, 9);
        var boxGrad = ctx.createLinearGradient(bx, by, bx + bw * 0.45, by);
        boxGrad.addColorStop(0, theme.isDark ? "rgba(251, 191, 36, 0.16)" : "#fef3c7");
        boxGrad.addColorStop(1, theme.isDark ? "#141e30" : "#ffffff");
        ctx.fillStyle = boxGrad;
        ctx.fill();
        ctx.strokeStyle = theme.isDark ? "rgba(251, 191, 36, 0.55)" : "#f59e0b";
        ctx.lineWidth = 1.4;
        ctx.stroke();

        var curX = bx + 13;
        var r1Y = by + 19;
        /* Row 1: Status pill + Full Bin Code */
        var stTxt = state.pinnedCellIdx >= 0 ? "SELECTED" : "HIGHLIGHTED";
        ctx.font = "800 10px " + fontSans;
        var stW = Math.ceil(ctx.measureText(stTxt).width + 16);
        drawRoundedRectPath(ctx, curX, r1Y - 9, stW, 18, 9);
        ctx.fillStyle = theme.isDark ? "rgba(251, 191, 36, 0.22)" : "#fef3c7";
        ctx.fill();
        ctx.strokeStyle = theme.isDark ? "rgba(251, 191, 36, 0.55)" : "#f59e0b";
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.fillStyle = theme.isDark ? "#fbbf24" : "#b45309";
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(stTxt, curX + stW * 0.5, r1Y + 0.5);
        curX += stW + 9;

        ctx.font = "600 12px " + fontMono;
        var codeMaxW = Math.max(180, bw - (curX - bx) - 16);
        var codeTxt = inspInfo.binName;
        if (ctx.measureText(codeTxt).width > codeMaxW - 14) {
          while (codeTxt.length > 8 && ctx.measureText(codeTxt + "\u2026").width > codeMaxW - 14) {
            codeTxt = codeTxt.slice(0, -1);
          }
          codeTxt += "\u2026";
        }
        var codeW = Math.ceil(ctx.measureText(codeTxt).width + 14);
        drawRoundedRectPath(ctx, curX, r1Y - 10, codeW, 20, 4);
        ctx.fillStyle = theme.isDark ? "#1b283f" : "#f1f5f9";
        ctx.fill();
        ctx.strokeStyle = theme.isDark ? "#263651" : "#d8e1ec";
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.fillStyle = theme.axisTitle;
        ctx.textAlign = "left";
        ctx.fillText(codeTxt, curX + 7, r1Y + 0.5);

        /* Row 2: Full-width Bin Boundary Chips */
        var r2Y = by + 46;
        var tagX = bx + 13;
        var tagLimit = bx + bw - 14;
        ctx.font = "600 11px " + fontSans;
        for (var ti = 0; ti < inspInfo.attrTags.length; ti++) {
          var tStr = inspInfo.attrTags[ti];
          var tw = Math.ceil(ctx.measureText(tStr).width + 14);
          if (tagX + tw > tagLimit) break;
          drawRoundedRectPath(ctx, tagX, r2Y - 9.5, tw, 19, 4);
          ctx.fillStyle = theme.isDark ? "#1b283f" : "#f1f5f9";
          ctx.fill();
          ctx.strokeStyle = theme.isDark ? "#263651" : "#d8e1ec";
          ctx.lineWidth = 1;
          ctx.stroke();
          ctx.fillStyle = theme.isDark ? "#cbd5e1" : "#334155";
          ctx.textAlign = "center";
          ctx.textBaseline = "middle";
          ctx.fillText(tStr, tagX + tw * 0.5, r2Y + 0.5);
          tagX += tw + 6;
        }

        /* Row 3: Key Metrics + Colored Process/Fake Breakdown Pills */
        var r3Y = by + 74;
        var mx = bx + 13;
        var mLimit = bx + bw - 14;
        var mutedTxt = theme.isDark ? "#94a3b8" : "#5b6b82";
        var sigCol = theme.isDark ? "#fb7145" : "#dc4419";
        var bkgCol = theme.isDark ? "#60a5fa" : "#2d5f9a";

        function drawMetricPair(lbl, val, valColor, sub) {
          ctx.textAlign = "left";
          ctx.textBaseline = "middle";
          ctx.font = "500 12px " + fontSans;
          var lw = ctx.measureText(lbl + " ").width;
          ctx.font = "700 12px " + fontSans;
          var vw = ctx.measureText(val).width;
          ctx.font = "500 11px " + fontSans;
          var sw = sub ? ctx.measureText(sub).width : 0;
          if (mx + lw + vw + sw > mLimit) return;
          ctx.font = "500 12px " + fontSans;
          ctx.fillStyle = mutedTxt;
          ctx.fillText(lbl + " ", mx, r3Y);
          mx += lw;
          ctx.font = "700 12px " + fontSans;
          ctx.fillStyle = valColor || theme.axisTitle;
          ctx.fillText(val, mx, r3Y);
          mx += vw;
          if (sub) {
            ctx.font = "500 11px " + fontSans;
            ctx.fillStyle = inspInfo.isZeroRaw && lbl === "Bkg:" ? (theme.isDark ? "#fca5a5" : "#b91c1c") : mutedTxt;
            ctx.fillText(sub, mx, r3Y);
            mx += sw;
          }
          mx += 15;
        }

        if (hasSignals) drawMetricPair(inspInfo.sigLbl, inspInfo.sigText, sigCol, "");
        drawMetricPair(inspInfo.bkgLbl, inspInfo.bkgText, inspInfo.isZeroRaw ? (theme.isDark ? "#fca5a5" : "#b91c1c") : bkgCol, "");
        if (hasSignals) drawMetricPair("S/B:", inspInfo.sbText, theme.axisTitle, "");
        if (hasSignals && state.showSSqrtB) drawMetricPair("S/\u221aB:", inspInfo.ssbText, theme.axisTitle, "");
        if (cap.has_fakes) drawMetricPair("Fake:", inspInfo.fakeText, theme.axisTitle, "");

        for (var pi = 0; pi < inspInfo.procItems.length; pi++) {
          var pItem = inspInfo.procItems[pi];
          ctx.font = "500 11px " + fontSans;
          var plw = ctx.measureText(pItem.label + " ").width;
          ctx.font = "700 11px " + fontSans;
          var pvw = ctx.measureText(pItem.valStr).width;
          var pillW = Math.ceil(16 + plw + pvw + 10);
          if (mx + pillW > mLimit) break;
          drawRoundedRectPath(ctx, mx, r3Y - 9.5, pillW, 19, 9.5);
          ctx.fillStyle = theme.isDark ? "#1b283f" : "#f1f5f9";
          ctx.fill();
          ctx.strokeStyle = theme.isDark ? "#263651" : "#d8e1ec";
          ctx.lineWidth = 1;
          ctx.stroke();

          ctx.fillStyle = pItem.color;
          ctx.fillRect(mx + 7, r3Y - 4, 8, 8);
          ctx.strokeStyle = "rgba(15,23,42,0.28)";
          ctx.lineWidth = 0.7;
          ctx.strokeRect(mx + 7, r3Y - 4, 8, 8);

          ctx.textAlign = "left";
          ctx.textBaseline = "middle";
          ctx.font = "500 11px " + fontSans;
          ctx.fillStyle = theme.isDark ? "#cbd5e1" : "#334155";
          ctx.fillText(pItem.label + " ", mx + 19, r3Y + 0.5);
          ctx.font = "700 11px " + fontSans;
          ctx.fillStyle = theme.axisTitle;
          ctx.fillText(pItem.valStr, mx + 19 + plw, r3Y + 0.5);
          mx += pillW + 6;
        }
        ctx.restore();
      }

      function drawPanelSnapshot(ox, oy, title, badge, panelKind, zScale) {
        ctx.save();
        ctx.strokeStyle = theme.isDark ? "#263651" : "#cbd5e1";
        ctx.lineWidth = 1;
        ctx.fillStyle = theme.bg;
        ctx.fillRect(ox, oy, panelW, cardHeadH + legH + panelH);
        ctx.strokeRect(ox, oy, panelW, cardHeadH + legH + panelH);

        ctx.fillStyle = theme.isDark ? "#1b283f" : "#f4f7fb";
        ctx.fillRect(ox + 0.5, oy + 0.5, panelW - 1, cardHeadH - 1);

        ctx.fillStyle = theme.axisTitle;
        ctx.font = "700 13px " + fontSans;
        ctx.textAlign = "left";
        ctx.textBaseline = "middle";
        ctx.fillText(title, ox + 14, oy + cardHeadH * 0.5);

        ctx.fillStyle = theme.tickText;
        ctx.font = "600 12px " + fontSans;
        ctx.textAlign = "right";
        ctx.fillText(badge, ox + panelW - 14, oy + cardHeadH * 0.5);

        /* Legend strip inside snapshot */
        var ly = oy + cardHeadH;
        ctx.strokeStyle = theme.isDark ? "#263651" : "#e2e8f0";
        ctx.beginPath();
        ctx.moveTo(ox, ly);
        ctx.lineTo(ox + panelW, ly);
        ctx.moveTo(ox, ly + legH);
        ctx.lineTo(ox + panelW, ly + legH);
        ctx.stroke();

        ctx.font = "600 10.5px " + fontSans;
        ctx.textAlign = "left";
        ctx.textBaseline = "middle";
        if (panelKind === "sig") {
          var cHex = state.activeSignal ? state.activeSignal.color : "#D94E28";
          if (export2d) {
            ctx.fillStyle = theme.tickText;
            ctx.fillText("Color scale shown on right colorbar", ox + 14, ly + legH * 0.5);
          } else {
            ctx.fillStyle = theme.tickText;
            ctx.fillText("Low", ox + 14, ly + legH * 0.5);
            var gx0 = ox + 40;
            var gw = 72;
            var grad = ctx.createLinearGradient(gx0, 0, gx0 + gw, 0);
            grad.addColorStop(0, rgbCss(signalBarRgb(0, cHex, theme.isDark)));
            grad.addColorStop(0.5, rgbCss(signalBarRgb(0.5, cHex, theme.isDark)));
            grad.addColorStop(1, rgbCss(signalBarRgb(1, cHex, theme.isDark)));
            ctx.fillStyle = grad;
            ctx.fillRect(gx0, ly + 8, gw, 10);
            ctx.strokeStyle = theme.axis;
            ctx.lineWidth = 0.7;
            ctx.strokeRect(gx0, ly + 8, gw, 10);
            ctx.fillStyle = theme.tickText;
            ctx.fillText("Peak Signal", gx0 + gw + 8, ly + legH * 0.5);
          }
        } else {
          var plist = activePartitionList(data, state.bkgPartition);
          var lx = ox + 14;
          for (var ii = 0; ii < plist.length; ii++) {
            if (lx > ox + panelW - 70) break;
            var dimmed = Boolean(state.disabledKeys[plist[ii].key]) || (state.grid.hasHoverHighlight && state.hoverCompKey !== plist[ii].key);
            ctx.save();
            ctx.globalAlpha = dimmed ? 0.35 : 1.0;
            ctx.fillStyle = plist[ii].color;
            ctx.fillRect(lx, ly + 8, 9, 9);
            ctx.strokeStyle = "rgba(15,23,42,0.35)";
            ctx.lineWidth = 0.7;
            ctx.strokeRect(lx, ly + 8, 9, 9);
            ctx.fillStyle = theme.tickText;
            ctx.fillText(plist[ii].label, lx + 13, ly + legH * 0.5);
            ctx.restore();
            lx += ctx.measureText(plist[ii].label).width + 26;
          }
        }

        ctx.translate(ox, oy + cardHeadH + legH);
        ctx.beginPath();
        ctx.rect(0, 0, panelW, panelH);
        ctx.clip();
        if (export2d) {
          render2DPanel(ctx, panelW, panelH, state.grid, panelKind, zScale, theme, state, data, true);
        } else {
          render3DPanel(ctx, panelW, panelH, state.grid, panelKind, zScale, state.cam, theme, state, data, true);
        }
        ctx.restore();
      }

      var topY = pad + headH + inspBoxH + inspGap;
      var sigSnapTitle = "Signal" + (state.activeSignal ? (" \u2014 " + state.activeSignal.label) : "");
      var bkgSnapTitle = "Background \u2014 " + ((state.bkgPartition === "fake" && data.hasFakesPartition) ? "By Fake Origin" : "By Process");
      if (hasSignals) {
        drawPanelSnapshot(pad, topY, sigSnapTitle, stageSigBadge ? stageSigBadge.textContent : "", "sig", scales.sigScale);
        drawPanelSnapshot(pad + panelW + gap, topY, bkgSnapTitle, stageBkgBadge.textContent, "bkg", scales.bkgScale);
      } else {
        drawPanelSnapshot(pad, topY, bkgSnapTitle, stageBkgBadge.textContent, "bkg", scales.bkgScale);
      }
      return off;
    }

    function renderYieldTableExportCanvas() {
      if (!state.grid) return null;
      if (state.viewMode !== "table" || ytTbody.rows.length === 0) {
        renderYieldTable();
      }
      var theme = THEMES[state.theme] || THEMES.cms_light;
      var isDark = theme.isDark;
      var fontSans = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif";

      /* Resolve live ytThead + ytTbody rows into exact (r, c, rSpan, cSpan) cells */
      var allTrs = [];
      for (var hr = 0; hr < ytThead.rows.length; hr++) allTrs.push({ tr: ytThead.rows[hr], isHead: true });
      for (var br = 0; br < ytTbody.rows.length; br++) allTrs.push({ tr: ytTbody.rows[br], isHead: false });
      if (allTrs.length === 0) return null;

      var occupied = [];
      var placed = [];
      var nCols = 0;
      var rowH = [];

      for (var r = 0; r < allTrs.length; r++) {
        if (!occupied[r]) occupied[r] = [];
        var trInfo = allTrs[r];
        var trEl = trInfo.tr;
        var isSubH = trInfo.isHead && trEl.classList.contains("hf3d-yt-h2");
        rowH.push(isSubH ? 34 : (trInfo.isHead ? 30 : 27));
        var colCursor = 0;
        for (var ci = 0; ci < trEl.cells.length; ci++) {
          while (occupied[r][colCursor]) colCursor++;
          var tdEl = trEl.cells[ci];
          var cs = Math.max(1, tdEl.colSpan || 1);
          var rs = Math.max(1, tdEl.rowSpan || 1);
          for (var rr = r; rr < r + rs; rr++) {
            if (!occupied[rr]) occupied[rr] = [];
            for (var cc = colCursor; cc < colCursor + cs; cc++) occupied[rr][cc] = true;
          }
          if (colCursor + cs > nCols) nCols = colCursor + cs;

          var subLineNodes = tdEl.querySelectorAll(".hf3d-yt-subline");
          var chevEl = tdEl.querySelector(".hf3d-yt-chev");
          var chevTxt = chevEl ? (chevEl.textContent || "").trim() : "";
          var swEl = tdEl.querySelector(".hf3d-swatch");
          var swColor = swEl ? (swEl.style.backgroundColor || swEl.style.background || "") : "";
          var lines = [];
          if (subLineNodes.length > 0) {
            for (var sl = 0; sl < subLineNodes.length; sl++) lines.push(subLineNodes[sl].textContent || "");
          } else {
            var rawTxt = (tdEl.textContent || "").trim();
            if (chevTxt && rawTxt.indexOf(chevTxt) === 0) {
              rawTxt = rawTxt.slice(chevTxt.length).trim();
            }
            var cntEl = tdEl.querySelector(".hf3d-yt-colcnt");
            if (cntEl) {
              var cntTxt = (cntEl.textContent || "").trim();
              if (cntTxt && rawTxt.slice(-cntTxt.length) === cntTxt) {
                rawTxt = rawTxt.slice(0, -cntTxt.length).trim() + " " + cntTxt;
              }
            }
            lines.push(rawTxt);
          }

          placed.push({
            r: r,
            c: colCursor,
            rs: rs,
            cs: cs,
            isHead: trInfo.isHead,
            isSubH: isSubH,
            lines: lines,
            chevTxt: chevTxt,
            swColor: swColor,
            inlineBg: tdEl.style ? tdEl.style.backgroundColor : "",
            isSt1: tdEl.classList.contains("hf3d-yt-st1"),
            isSt2: tdEl.classList.contains("hf3d-yt-st2"),
            isSt3: tdEl.classList.contains("hf3d-yt-st3"),
            isGrpCell: tdEl.classList.contains("hf3d-yt-grp"),
            isBlkStart: tdEl.classList.contains("hf3d-yt-blk-start"),
            isColCollapsed: tdEl.classList.contains("is-col-collapsed") || tdEl.classList.contains("hf3d-yt-col-collapsed"),
            isZero: tdEl.classList.contains("is-zero"),
            isZeroRaw: tdEl.classList.contains("is-zero-raw"),
            isHasZeroInside: tdEl.classList.contains("is-has-zero-inside"),
            isLowEff: tdEl.classList.contains("is-low-eff"),
            isPeak: tdEl.classList.contains("is-peak"),
            isPin: tdEl.classList.contains("is-pin-col"),
            isSigRow: trEl.classList.contains("is-sig-row"),
            isBkgRow: trEl.classList.contains("is-bkg-row"),
            isCompRow: trEl.classList.contains("is-comp-row"),
            isAltGrp: trEl.classList.contains("is-alt-grp"),
            isGrpStart: trEl.classList.contains("is-grp-start")
          });
          colCursor += cs;
        }
      }

      /* Measure natural column widths */
      var mCanvas = document.createElement("canvas");
      var mCtx = mCanvas.getContext("2d");
      var colW = new Array(nCols);
      for (var cw = 0; cw < nCols; cw++) {
        colW[cw] = cw === 0 ? 102 : (cw === 1 ? 118 : (cw === 2 ? 70 : 62));
      }

      for (var p0 = 0; p0 < placed.length; p0++) {
        var it0 = placed[p0];
        if (it0.cs !== 1) continue;
        mCtx.font = (it0.isSubH ? "600 9.5px " : (it0.isHead ? "700 11px " : "600 11.5px ")) + fontSans;
        var maxLW = 0;
        for (var l0 = 0; l0 < it0.lines.length; l0++) {
          var w0 = mCtx.measureText(it0.lines[l0]).width;
          if (w0 > maxLW) maxLW = w0;
        }
        var extra = (it0.chevTxt ? 14 : 0) + (it0.swColor ? 16 : 0) + (it0.isColCollapsed ? 22 : 16);
        var needW = Math.ceil(maxLW + extra);
        if (it0.isColCollapsed && needW < 82) needW = 82;
        if (needW > colW[it0.c]) colW[it0.c] = needW;
      }

      /* Ensure colSpan > 1 top-level headers fit across their spanned columns */
      for (var p1 = 0; p1 < placed.length; p1++) {
        var it1 = placed[p1];
        if (it1.cs <= 1) continue;
        mCtx.font = "700 11px " + fontSans;
        var spanNeed = Math.ceil(mCtx.measureText(it1.lines[0] || "").width + 20);
        var curSpan = 0;
        for (var sc = it1.c; sc < it1.c + it1.cs; sc++) curSpan += colW[sc];
        if (spanNeed > curSpan) {
          var addEach = Math.ceil((spanNeed - curSpan) / it1.cs);
          for (var sc2 = it1.c; sc2 < it1.c + it1.cs; sc2++) colW[sc2] += addEach;
        }
      }

      var colX = new Array(nCols + 1);
      colX[0] = 0;
      for (var cx = 0; cx < nCols; cx++) colX[cx + 1] = colX[cx] + colW[cx];
      var rowY = new Array(rowH.length + 1);
      rowY[0] = 0;
      for (var ry = 0; ry < rowH.length; ry++) rowY[ry + 1] = rowY[ry] + rowH[ry];

      var tblW = colX[nCols];
      var tblH = rowY[rowH.length];
      var pad = 22;
      var headH = 60;
      var totalW = Math.max(680, tblW + pad * 2);
      var totalH = pad * 2 + headH + tblH;
      var scaleOut = 2;
      if (totalW * scaleOut > 14000 || totalH * scaleOut > 14000) {
        scaleOut = Math.max(1, Math.min(14000 / totalW, 14000 / totalH));
      }

      var off = document.createElement("canvas");
      off.width = Math.round(totalW * scaleOut);
      off.height = Math.round(totalH * scaleOut);
      var ctx = off.getContext("2d");
      ctx.setTransform(scaleOut, 0, 0, scaleOut, 0, 0);

      var bgPage = isDark ? "#0d1421" : "#ffffff";
      var bgSurf = isDark ? "#141e30" : "#ffffff";
      var bgAlt = isDark ? "#1b283f" : "#f1f5f9";
      var bgHover = isDark ? "#243552" : "#e8eef6";
      var borderCol = isDark ? "#263651" : "#d8e1ec";
      var borderStrong = isDark ? "#47618a" : "#9fb2c9";
      var textPrimary = isDark ? "#f1f5f9" : "#0f172a";
      var textSec = isDark ? "#cbd5e1" : "#334155";
      var textMuted = isDark ? "#8ea1bd" : "#5b6b82";
      var accentCol = isDark ? "#38bdf8" : "#0068a8";
      var sigCol = isDark ? "#fb7145" : "#dc4419";
      var bkgCol = isDark ? "#60a5fa" : "#2d5f9a";
      var pinBg = isDark ? "rgba(251, 191, 36, 0.18)" : "#fef3c7";
      var pinBorder = isDark ? "#fbbf24" : "#f59e0b";
      var pinFg = isDark ? "#fbbf24" : "#b45309";
      var zeroBg = isDark ? "rgba(239, 68, 68, 0.24)" : "#fee2e2";
      var zeroFg = isDark ? "#fca5a5" : "#b91c1c";
      var zeroBorder = isDark ? "#f87171" : "#ef4444";
      var lowBg = isDark ? "rgba(245, 158, 11, 0.18)" : "#fef3c7";
      var lowFg = isDark ? "#fcd34d" : "#92400e";

      ctx.fillStyle = bgPage;
      ctx.fillRect(0, 0, totalW, totalH);

      /* Top Metadata Banner */
      var activeVarTbl = hasVariants ? getActiveVariantObj() : null;
      var exportTitleTbl = activeVarTbl ? (data.title + " \u2014 " + activeVarTbl.label + " \u2014 Yield Table") : (data.title + " \u2014 Yield Table");
      ctx.textAlign = "left";
      ctx.textBaseline = "top";
      ctx.fillStyle = textPrimary;
      ctx.font = "700 17px " + fontSans;
      ctx.fillText(exportTitleTbl, pad, pad);

      ctx.fillStyle = textMuted;
      ctx.font = "500 12px " + fontSans;
      var tblSub = [
        data.cms_label,
        stageSummaryEl ? stageSummaryEl.textContent : "",
        state.activeSignal ? ("Signal: " + state.activeSignal.label) : ""
      ].filter(Boolean).join("  \u00b7  ");
      ctx.fillText(tblSub, pad, pad + 24);

      ctx.textAlign = "right";
      ctx.fillStyle = textSec;
      ctx.font = "600 12px " + fontSans;
      var rightTop = [state.activeLumiLabel, stageSigBadge ? stageSigBadge.textContent : "", stageBkgBadge ? stageBkgBadge.textContent : ""].filter(Boolean).join("  \u00b7  ");
      ctx.fillText(rightTop, totalW - pad, pad + 4);

      /* Table origin */
      var ox = pad;
      var oy = pad + headH;

      /* Paint cells */
      for (var idx = 0; idx < placed.length; idx++) {
        var cellP = placed[idx];
        var x = ox + colX[cellP.c];
        var y = oy + rowY[cellP.r];
        var w = colX[cellP.c + cellP.cs] - colX[cellP.c];
        var h = rowY[cellP.r + cellP.rs] - rowY[cellP.r];

        /* Fill background */
        var fill = bgSurf;
        if (cellP.isHead) {
          fill = bgAlt;
        } else if (cellP.isGrpCell) {
          fill = cellP.isAltGrp ? bgHover : bgAlt;
        } else if (cellP.isBkgRow && (cellP.isSt2 || cellP.isSt3)) {
          fill = bgAlt;
        } else if (cellP.isColCollapsed) {
          fill = bgSurf;
        }
        ctx.fillStyle = fill;
        ctx.fillRect(x, y, w, h);

        if (cellP.inlineBg && !cellP.isHead && !cellP.isZeroRaw) {
          ctx.fillStyle = cellP.inlineBg;
          ctx.fillRect(x, y, w, h);
        }
        if (cellP.isLowEff) {
          ctx.fillStyle = lowBg;
          ctx.fillRect(x, y, w, h);
        }
        if (cellP.isZeroRaw) {
          ctx.fillStyle = zeroBg;
          ctx.fillRect(x, y, w, h);
        }
        if (cellP.isPin) {
          ctx.fillStyle = pinBg;
          ctx.fillRect(x, y, w, h);
        }

        /* Grid borders */
        ctx.strokeStyle = borderCol;
        ctx.lineWidth = 1;
        ctx.strokeRect(x + 0.5, y + 0.5, w - 1, h - 1);

        if (cellP.isBlkStart) {
          ctx.strokeStyle = borderStrong;
          ctx.lineWidth = 2;
          ctx.beginPath();
          ctx.moveTo(x + 0.5, y);
          ctx.lineTo(x + 0.5, y + h);
          ctx.stroke();
        }
        if (cellP.isSt3) {
          ctx.strokeStyle = borderStrong;
          ctx.lineWidth = 2;
          ctx.beginPath();
          ctx.moveTo(x + w - 0.5, y);
          ctx.lineTo(x + w - 0.5, y + h);
          ctx.stroke();
        }
        if (cellP.isGrpStart && !cellP.isHead) {
          ctx.strokeStyle = borderStrong;
          ctx.lineWidth = 2;
          ctx.beginPath();
          ctx.moveTo(x, y + 0.5);
          ctx.lineTo(x + w, y + 0.5);
          ctx.stroke();
        }
        if (cellP.isZeroRaw || cellP.isHasZeroInside) {
          ctx.strokeStyle = zeroBorder;
          ctx.lineWidth = 1.2;
          ctx.strokeRect(x + 1, y + 1, w - 2, h - 2);
        }
        if (cellP.isPin) {
          ctx.strokeStyle = pinBorder;
          ctx.lineWidth = 2;
          ctx.strokeRect(x + 1.5, y + 1.5, w - 3, h - 3);
        }

        /* Text styling & centered draw */
        var fg = textPrimary;
        var fontWt = "500";
        var fontSz = 11.5;
        var fontStyle = "";
        var alpha = 1.0;

        if (cellP.isHead) {
          fg = cellP.isColCollapsed ? (cellP.isPin ? pinFg : textPrimary) : (cellP.isSubH ? textMuted : textSec);
          fontWt = cellP.isSubH ? "600" : "700";
          fontSz = cellP.isSubH ? 9.5 : 11;
        } else {
          if (cellP.isGrpCell) { fg = textPrimary; fontWt = "700"; }
          if (cellP.isSt3) fontWt = "700";
          if (cellP.isSigRow && (cellP.isSt2 || cellP.isSt3)) { fg = sigCol; fontWt = "700"; }
          if (cellP.isBkgRow && (cellP.isSt2 || cellP.isSt3)) { fg = bkgCol; fontWt = "700"; }
          if (cellP.isCompRow && cellP.isSt2) fontSz = 11;
          if (cellP.isPeak) fontWt = "700";
          if (cellP.isColCollapsed) {
            fg = cellP.isPin ? pinFg : textPrimary;
            fontWt = cellP.isPeak ? "800" : "600";
            if (cellP.isPin) fontWt = "800";
          }
          if (cellP.isZero && !cellP.isPin) { fg = textMuted; fontWt = "500"; alpha = 0.50; }
          if (cellP.isLowEff) { fg = lowFg; fontWt = "700"; alpha = 1.0; }
          if (cellP.isHasZeroInside) { fg = zeroFg; fontWt = "700"; alpha = 1.0; }
          if (cellP.isZeroRaw) { fg = zeroFg; fontWt = "800"; fontStyle = ""; alpha = 1.0; }
        }

        ctx.save();
        ctx.globalAlpha = alpha;
        ctx.fillStyle = fg;
        ctx.font = fontStyle + fontWt + " " + fontSz + "px " + fontSans;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";

        if (cellP.lines.length > 1) {
          var lh = 12;
          var startY = y + h * 0.5 - ((cellP.lines.length - 1) * lh) * 0.5;
          for (var li = 0; li < cellP.lines.length; li++) {
            ctx.fillText(cellP.lines[li], x + w * 0.5, startY + li * lh);
          }
        } else {
          var txt = cellP.lines[0] || "";
          if (cellP.swColor || cellP.chevTxt) {
            var tw2 = ctx.measureText(txt).width;
            var chW = cellP.chevTxt ? 10 : 0;
            var chGap = (cellP.chevTxt && (cellP.swColor || txt)) ? 4 : 0;
            var swSize = cellP.swColor ? 8 : 0;
            var swGap = (cellP.swColor && txt) ? 5 : 0;
            var groupW = chW + chGap + swSize + swGap + tw2;
            var gx = x + (w - groupW) * 0.5;
            if (cellP.chevTxt) {
              ctx.fillStyle = cellP.isPin ? pinFg : textMuted;
              ctx.textAlign = "center";
              ctx.fillText(cellP.chevTxt, gx + chW * 0.5, y + h * 0.5 + 0.5);
              gx += chW + chGap;
            }
            if (cellP.swColor) {
              ctx.fillStyle = cellP.swColor;
              ctx.fillRect(gx, y + (h - swSize) * 0.5, swSize, swSize);
              ctx.strokeStyle = "rgba(15,23,42,0.28)";
              ctx.lineWidth = 0.7;
              ctx.strokeRect(gx, y + (h - swSize) * 0.5, swSize, swSize);
              gx += swSize + swGap;
            }
            ctx.fillStyle = fg;
            ctx.textAlign = "left";
            ctx.fillText(txt, gx, y + h * 0.5 + 0.5);
          } else {
            ctx.fillText(txt, x + w * 0.5, y + h * 0.5 + 0.5);
          }
        }
        ctx.restore();
      }

      /* Outer crisp frame around full table */
      ctx.strokeStyle = borderStrong;
      ctx.lineWidth = 1.2;
      ctx.strokeRect(ox + 0.5, oy + 0.5, tblW - 1, tblH - 1);
      return off;
    }

    function render1DHistExportCanvas(varIdx) {
      if (!decodedBinHists || !state.grid) return null;
      var activeIdx = state.pinnedCellIdx >= 0 ? state.pinnedCellIdx : state.hoverCellIdx;
      var cell = (activeIdx >= 0 && state.grid.cells[activeIdx]) ? state.grid.cells[activeIdx] : null;
      if (!cell) return null;
      var perVar = extractCellHists(decodedBinHists, cell, data, state, sigBuffers);
      if (!perVar || !perVar[varIdx] || !perVar[varIdx].curves || perVar[varIdx].curves.length === 0) return null;
      var vMeta = decodedBinHists.variables[varIdx];
      var theme = THEMES[state.theme] || THEMES.cms_light;
      var W = 760;
      var H = 500;
      var scaleOut = 2;
      var off = document.createElement("canvas");
      off.width = W * scaleOut;
      off.height = H * scaleOut;
      var ctx = off.getContext("2d");
      ctx.setTransform(scaleOut, 0, 0, scaleOut, 0, 0);
      render1DHistCanvas(ctx, W, H, vMeta, perVar[varIdx], cell, state, data, theme, false, true);
      return off;
    }

    function renderContourExportCanvas() {
      if (!hasLimits) return null;
      var mdl = getActiveLimitsModel();
      var resolved = resolveModelLimits(data.limits, mdl, getActiveLimitsId());
      if (!resolved) return null;
      var theme = THEMES[state.theme] || THEMES.cms_light;
      var W = 820;
      var H = 620;
      var scaleOut = 2;
      var off = document.createElement("canvas");
      off.width = W * scaleOut;
      off.height = H * scaleOut;
      var ctx = off.getContext("2d");
      ctx.setTransform(scaleOut, 0, 0, scaleOut, 0, 0);
      renderContourCanvas(
        ctx, W, H,
        data.limits, mdl, getActiveLimitsId(),
        null, state.activeSignal, null,
        data, state, theme, true
      );
      return off;
    }

    /* Dimmed-Backdrop Export Modal DOM */
    var modalTitleSub = el("div", { className: "hf3d-modal-sub", text: "" });
    var modalBodyEl = el("div", { className: "hf3d-modal-body" });
    var modalCountEl = el("span", { text: "" });
    var modalSaveBtn = el("button", {
      type: "button",
      className: "hf3d-btn hf3d-btn-primary",
      text: "Save",
      onClick: function () { runSelectedExports(); }
    });
    var modalCloseBtn = el("button", {
      type: "button",
      className: "hf3d-modal-close",
      "aria-label": "Close export dialog",
      text: "\u00d7",
      onClick: function () { closeExportModal(); }
    });
    var modalCancelBtn = el("button", {
      type: "button",
      className: "hf3d-btn",
      text: "Cancel",
      onClick: function () { closeExportModal(); }
    });
    var modalSelAllBtn = el("button", {
      type: "button",
      className: "hf3d-exp-link",
      text: "Select all",
      onClick: function () { setAllExportChoices(true); }
    });
    var modalSelNoneBtn = el("button", {
      type: "button",
      className: "hf3d-exp-link",
      text: "None",
      onClick: function () { setAllExportChoices(false); }
    });

    var modalCardEl = el("div", {
      className: "hf3d-modal",
      role: "dialog",
      "aria-modal": "true",
      "aria-label": "Export Figures"
    }, [
      el("div", { className: "hf3d-modal-head" }, [
        el("div", null, [
          el("h3", { className: "hf3d-modal-title", text: "Export Figures" }),
          modalTitleSub
        ]),
        modalCloseBtn
      ]),
      modalBodyEl,
      el("div", { className: "hf3d-modal-foot" }, [
        el("div", { className: "hf3d-modal-foot-left" }, [
          modalSelAllBtn,
          el("span", { text: "\u00b7" }),
          modalSelNoneBtn,
          el("span", { text: "\u00b7" }),
          modalCountEl
        ]),
        el("div", { className: "hf3d-modal-foot-right" }, [
          modalCancelBtn,
          modalSaveBtn
        ])
      ])
    ]);
    var modalBackdropEl = el("div", { className: "hf3d-modal-backdrop" }, [modalCardEl]);
    modalBackdropEl.addEventListener("click", function (ev) {
      if (ev.target === modalBackdropEl) closeExportModal();
    });
    modalCardEl.addEventListener("click", function (ev) { ev.stopPropagation(); });
    root.appendChild(modalBackdropEl);

    var currentExportChoices = [];

    function syncExportModalFooter() {
      var nSel = 0;
      var nAvail = 0;
      for (var i = 0; i < currentExportChoices.length; i++) {
        var ch = currentExportChoices[i];
        if (!ch.disabled) nAvail++;
        if (ch.selected && !ch.disabled) nSel++;
        ch.cardEl.classList.toggle("is-selected", ch.selected && !ch.disabled);
        ch.chkEl.checked = ch.selected && !ch.disabled;
      }
      modalCountEl.textContent = nSel + " of " + nAvail + " selected";
      modalSaveBtn.disabled = nSel === 0;
      modalSaveBtn.textContent = nSel > 0 ? ("Save Selected (" + nSel + ")") : "Save Selected";
    }

    function setAllExportChoices(val) {
      for (var i = 0; i < currentExportChoices.length; i++) {
        if (!currentExportChoices[i].disabled) currentExportChoices[i].selected = Boolean(val);
      }
      syncExportModalFooter();
    }

    function closeExportModal() {
      state.exportModalOpen = false;
      modalBackdropEl.classList.remove("is-open");
    }

    function openExportModal() {
      if (!state.grid) return;
      modalBodyEl.innerHTML = "";
      currentExportChoices = [];

      var activeIdx = state.pinnedCellIdx >= 0 ? state.pinnedCellIdx : state.hoverCellIdx;
      var activeCell = (activeIdx >= 0 && state.grid.cells[activeIdx]) ? state.grid.cells[activeIdx] : null;
      var singleBin = (activeCell && activeCell.isSingle && activeCell.bins && activeCell.bins[0]) ? activeCell.bins[0] : null;
      var activeBinName = singleBin ? singleBin.bin : (activeCell ? activeCell.displayTitle : "");
      var isEE = /(?:^|_)ee(?:_|$)/i.test(activeBinName);
      var isMuMu = /(?:^|_)mumu(?:_|$)/i.test(activeBinName);
      var lepSym = isEE ? "e\u00b1" : (isMuMu ? "\u03bc\u00b1" : null);

      var activeVarExp = hasVariants ? getActiveVariantObj() : null;
      modalTitleSub.textContent = [
        activeVarExp ? activeVarExp.label : "",
        stageSummaryEl ? stageSummaryEl.textContent : "",
        state.activeSignal ? state.activeSignal.label : "",
        state.activeLumiLabel
      ].filter(Boolean).join(" \u00b7 ");

      function addChoice(id, name, desc, badge, disabled, defaultOn, runFn) {
        var chk = el("input", { type: "checkbox" });
        chk.disabled = Boolean(disabled);
        chk.checked = Boolean(defaultOn && !disabled);
        var card = el("label", {
          className: "hf3d-exp-card" + (disabled ? " is-disabled" : (defaultOn ? " is-selected" : "")),
          "data-export-id": id
        }, [
          chk,
          el("div", { className: "hf3d-exp-text" }, [
            el("div", { className: "hf3d-exp-name", text: name }),
            el("div", { className: "hf3d-exp-desc", text: desc, title: desc })
          ]),
          el("span", { className: "hf3d-exp-badge", text: badge })
        ]);
        var entry = { id: id, selected: Boolean(defaultOn && !disabled), disabled: Boolean(disabled), cardEl: card, chkEl: chk, run: runFn };
        chk.addEventListener("change", function () {
          if (entry.disabled) return;
          entry.selected = Boolean(chk.checked);
          syncExportModalFooter();
        });
        currentExportChoices.push(entry);
        modalBodyEl.appendChild(card);
      }

      var varSlug = activeVarExp ? ("_" + sanitizeFilenamePart(activeVarExp.id, 20)) : "";
      var sliceSlug = sanitizeFilenamePart(state.sliceId, 36);
      var binPart = activeBinName ? sanitizeFilenamePart(activeBinName, 88) : "";
      var binSlug = binPart ? ("_" + binPart) : "";
      var plotSlug = !binPart
        ? sliceSlug
        : (binPart.toLowerCase().indexOf(sliceSlug.toLowerCase()) === 0 ? binPart : (sliceSlug + "_" + binPart));

      /* 1. Current Yield Table */
      var nActiveBins = 0;
      for (var bi = 0; bi < state.grid.cells.length; bi++) {
        if (state.grid.cells[bi]) nActiveBins++;
      }
      var nCollapsedBlks = 0;
      var colPrefix = String(state.colDim) + "::";
      for (var ck in state.collapsedColGroups) {
        if (Object.prototype.hasOwnProperty.call(state.collapsedColGroups, ck) && ck.indexOf(colPrefix) === 0) nCollapsedBlks++;
      }
      var tblDesc = [
        qtyModeLabel(state.qtyMode),
        nActiveBins + " bins",
        nCollapsedBlks > 0 ? (nCollapsedBlks + " collapsed group" + (nCollapsedBlks > 1 ? "s" : "")) : "all columns expanded",
        activeCell ? "highlighted bin shown" : ""
      ].filter(Boolean).join(" \u00b7 ");
      addChoice(
        "table",
        "Yield Table",
        tblDesc,
        "PNG",
        false,
        true,
        function () {
          var c = renderYieldTableExportCanvas();
          if (c) triggerCanvasDownload(c, "hepfig_yield_table" + varSlug + "_" + sliceSlug + ".png");
        }
      );

      /* 2. 3D (or 2D) Plot View with highlighted bin & top inspector summary box */
      var is2dNow = state.viewMode === "2d";
      var plotDesc = [
        hasSignals ? "Side-by-side Signal & Background" : "Background view",
        state.logZ ? "Log Z" : "Linear Z",
        activeCell ? "includes highlighted bin & top summary box" : "no bin selected"
      ].join(" \u00b7 ");
      addChoice(
        "plot3d",
        is2dNow ? "2D Plot View" : "3D Plot View",
        plotDesc,
        "PNG",
        false,
        true,
        function () {
          var c = renderPlotExportCanvas();
          if (c) triggerCanvasDownload(c, "hepfig_" + (is2dNow ? "2d" : "3d") + varSlug + "_" + plotSlug + ".png");
        }
      );

      /* 2b. 95% CL Exclusion Contour Plane (when limits present for active model) */
      if (hasLimits) {
        var limMdl = getActiveLimitsModel();
        var limRes = resolveModelLimits(data.limits, limMdl, getActiveLimitsId());
        if (limRes) {
          var actLimE = limRes.activeEntry;
          var actLimPt = lookupLimitPoint(actLimE.mData, state.signalKey, state.mParent, state.deltaM);
          var cDesc = [
            limMdl,
            actLimE.curve.label + " (" + actLimE.mData.n_excluded + " excl.)",
            limRes.curvesForModel.length > 1 ? (limRes.curvesForModel.length + " curves overlaid") : "",
            (state.mParent !== null && state.deltaM !== null)
              ? ("m=" + state.mParent + ", \u0394m=" + state.deltaM + (actLimPt ? (", r=" + fmtRVal(actLimPt.r)) : ""))
              : ""
          ].filter(Boolean).join(" \u00b7 ");
          addChoice(
            "contour",
            "Exclusion Contour (95% CL)",
            cDesc,
            "PNG",
            false,
            true,
            function () {
              var c = renderContourExportCanvas();
              if (c) triggerCanvasDownload(c, "hepfig_contour_" + sanitizeFilenamePart(limMdl, 24) + varSlug + ".png");
            }
          );
        }
      }

      /* 3+. Individual 1D In-Bin Distributions (e.g. eta and pT) */
      if (histVarsMeta.length > 0) {
        var perVarCheck = (decodedBinHists && activeCell)
          ? extractCellHists(decodedBinHists, activeCell, data, state, sigBuffers)
          : null;
        for (var vi = 0; vi < histVarsMeta.length; vi++) {
          (function (vIdx) {
            var vm = (decodedBinHists && decodedBinHists.variables[vIdx]) ? decodedBinHists.variables[vIdx] : histVarsMeta[vIdx];
            var vName = vm.label || vm.key;
            if (lepSym && vm.key === "eta") vName = lepSym + " \u03b7";
            else if (lepSym && vm.key === "pt") vName = lepSym + " pT";
            var hasData = Boolean(perVarCheck && perVarCheck[vIdx] && perVarCheck[vIdx].curves && perVarCheck[vIdx].curves.length > 0);
            var hDesc;
            if (!activeCell) {
              hDesc = "Select a bin first to export this 1D distribution";
            } else if (binHistsLoading) {
              hDesc = "Loading distribution data\u2026";
            } else if (!hasData) {
              hDesc = "No entries in active slice / eras for this bin";
            } else {
              var flowParts = [];
              if (state.histShowUF) flowParts.push("UF");
              if (state.histShowOF) flowParts.push("OF");
              hDesc = [
                state.histLogY ? "Log Y" : "Linear Y",
                state.histNorm ? "Normalized" : "Weighted",
                flowParts.length > 0 ? flowParts.join("+") : null,
                activeBinName
              ].filter(Boolean).join(" \u00b7 ");
            }
            addChoice(
              "hist_" + vm.key,
              vName + " Distribution (1D)",
              hDesc,
              "PNG",
              !hasData,
              hasData,
              function () {
                var c = render1DHistExportCanvas(vIdx);
                if (c) triggerCanvasDownload(c, "hepfig_" + sanitizeFilenamePart(vm.key, 16) + varSlug + binSlug + ".png");
              }
            );
          })(vi);
        }
      }

      syncExportModalFooter();
      state.exportModalOpen = true;
      modalBackdropEl.classList.add("is-open");
    }

    function runSelectedExports() {
      var queue = [];
      for (var i = 0; i < currentExportChoices.length; i++) {
        var ch = currentExportChoices[i];
        if (ch.selected && !ch.disabled) queue.push(ch);
      }
      if (queue.length === 0) return;

      modalSaveBtn.disabled = true;
      modalSaveBtn.textContent = "Saving\u2026";
      for (var q = 0; q < queue.length; q++) {
        (function (item, delay) {
          setTimeout(function () { item.run(); }, delay);
        })(queue[q], q * 180);
      }
      setTimeout(function () {
        closeExportModal();
      }, queue.length * 180 + 160);
    }

    /* ── Wire Controls & Global Listeners ─────────────────────────────────── */
    selRowDim.addEventListener("change", function () {
      var prevRow = state.rowDim;
      var nextRow = selRowDim.value;
      if (nextRow === state.colDim && state.colDim !== "compact") {
        state.colDim = prevRow;
        selColDim.value = prevRow;
      }
      state.rowDim = nextRow;
      state.pinnedCellIdx = -1;
      state.hoverCellIdx = -1;
      syncOptionsDot();
      recomputeAndRender();
    });

    selColDim.addEventListener("change", function () {
      var prevCol = state.colDim;
      var nextCol = selColDim.value;
      if (nextCol === state.rowDim && nextCol !== "compact") {
        var swapTarget = null;
        if (prevCol !== "compact" && prevCol !== nextCol) {
          swapTarget = prevCol;
        } else {
          for (var diS = 0; diS < axisDims.length; diS++) {
            if (axisDims[diS].key !== nextCol) {
              swapTarget = axisDims[diS].key;
              break;
            }
          }
        }
        if (swapTarget) {
          state.rowDim = swapTarget;
          selRowDim.value = swapTarget;
        }
      }
      state.colDim = nextCol;
      state.pinnedCellIdx = -1;
      state.hoverCellIdx = -1;
      syncOptionsDot();
      recomputeAndRender();
    });

    selTopSort.addEventListener("change", function () {
      state.topSort = selTopSort.value;
      renderTopBinsTable();
    });

    function movePinnedByArrow(dx, dy) {
      var grid = state.grid;
      if (!grid || grid.nx === 0 || grid.ny === 0) return;
      var startIdx = (state.pinnedCellIdx >= 0 && grid.cells[state.pinnedCellIdx])
        ? state.pinnedCellIdx
        : ((state.hoverCellIdx >= 0 && grid.cells[state.hoverCellIdx]) ? state.hoverCellIdx : -1);

      var targetIdx = -1;
      if (state.viewMode === "table") {
        var visCols = buildVisibleTableCols(grid);
        if (visCols.length === 0) return;

        function pickInVisCol(rowY, vcIdx, preferRight, preferExactX) {
          var v = visCols[vcIdx];
          if (!v) return -1;
          if (!v.collapsed) {
            var idx0 = rowY * grid.nx + v.start;
            return grid.cells[idx0] ? idx0 : -1;
          }
          if (preferExactX >= v.start && preferExactX < v.start + v.count) {
            var exactIdx = rowY * grid.nx + preferExactX;
            if (grid.cells[exactIdx]) return exactIdx;
          }
          if (preferRight) {
            for (var xr = v.start + v.count - 1; xr >= v.start; xr--) {
              if (grid.cells[rowY * grid.nx + xr]) return rowY * grid.nx + xr;
            }
          } else {
            for (var xl = v.start; xl < v.start + v.count; xl++) {
              if (grid.cells[rowY * grid.nx + xl]) return rowY * grid.nx + xl;
            }
          }
          return -1;
        }

        if (startIdx < 0) {
          for (var ry0 = 0; ry0 < grid.ny && targetIdx < 0; ry0++) {
            for (var vc0 = 0; vc0 < visCols.length && targetIdx < 0; vc0++) {
              targetIdx = pickInVisCol(ry0, vc0, false, -1);
            }
          }
        } else {
          var curX = startIdx % grid.nx;
          var curY = Math.floor(startIdx / grid.nx);
          var curVc = 0;
          for (var vi = 0; vi < visCols.length; vi++) {
            if (curX >= visCols[vi].start && curX < visCols[vi].start + visCols[vi].count) {
              curVc = vi;
              break;
            }
          }
          var nVc = curVc + dx;
          var nY = curY + dy;
          while (nVc >= 0 && nVc < visCols.length && nY >= 0 && nY < grid.ny) {
            var candT = pickInVisCol(nY, nVc, dx < 0, dy !== 0 ? curX : -1);
            if (candT >= 0) {
              targetIdx = candT;
              break;
            }
            if (dy !== 0) {
              for (var dT = 1; dT < visCols.length; dT++) {
                if (nVc - dT >= 0) {
                  var cL = pickInVisCol(nY, nVc - dT, true, -1);
                  if (cL >= 0) { targetIdx = cL; break; }
                }
                if (nVc + dT < visCols.length) {
                  var cR = pickInVisCol(nY, nVc + dT, false, -1);
                  if (cR >= 0) { targetIdx = cR; break; }
                }
              }
              if (targetIdx >= 0) break;
            }
            nVc += dx;
            nY += dy;
          }
        }
      } else {
        if (startIdx < 0) {
          for (var i0 = 0; i0 < grid.cells.length; i0++) {
            if (grid.cells[i0]) { targetIdx = i0; break; }
          }
        } else {
          var curX3 = startIdx % grid.nx;
          var curY3 = Math.floor(startIdx / grid.nx);
          var nx = curX3 + dx;
          var ny = curY3 + dy;
          while (nx >= 0 && nx < grid.nx && ny >= 0 && ny < grid.ny) {
            var cand = ny * grid.nx + nx;
            if (grid.cells[cand]) {
              targetIdx = cand;
              break;
            }
            if (dy !== 0) {
              for (var dist = 1; dist < grid.nx; dist++) {
                if (nx - dist >= 0 && grid.cells[ny * grid.nx + (nx - dist)]) {
                  targetIdx = ny * grid.nx + (nx - dist);
                  break;
                }
                if (nx + dist < grid.nx && grid.cells[ny * grid.nx + (nx + dist)]) {
                  targetIdx = ny * grid.nx + (nx + dist);
                  break;
                }
              }
              if (targetIdx >= 0) break;
            }
            nx += dx;
            ny += dy;
          }
        }
      }

      if (targetIdx >= 0 && targetIdx !== state.pinnedCellIdx) {
        state.pinnedCellIdx = targetIdx;
        renderInspector();
        renderTopBinsTable();
        updateYieldTableHighlights();
        scrollCellIntoTable(targetIdx);
        scheduleRender();
      }
    }

    /* Silent keyboard navigation (Arrow keys to move between bins, Tab to expand/collapse selected row, Esc to unpin) */
    document.addEventListener("keydown", function (ev) {
      var ae = document.activeElement;
      var tag = ae && ae.tagName ? ae.tagName.toUpperCase() : "";
      var inFormField = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || (ae && ae.isContentEditable);

      if (ev.key === "Escape") {
        if (state.exportModalOpen) {
          closeExportModal();
        } else if (state.optionsOpen) {
          setOptionsOpen(false);
        } else if (state.pinnedCellIdx >= 0) {
          state.pinnedCellIdx = -1;
          renderInspector();
          renderTopBinsTable();
          updateYieldTableHighlights();
          scheduleRender();
        }
        return;
      }

      if (inFormField || state.optionsOpen || state.exportModalOpen || ev.ctrlKey || ev.metaKey || ev.altKey) return;

      if (hasVariants) {
        if (ev.key >= "1" && ev.key <= "9") {
          var vNumIdx = parseInt(ev.key, 10) - 1;
          if (vNumIdx >= 0 && vNumIdx < data.variants.length) {
            ev.preventDefault();
            setActiveVariant(data.variants[vNumIdx].id);
            return;
          }
        } else if (ev.key === "[") {
          ev.preventDefault();
          stepVariant(-1);
          return;
        } else if (ev.key === "]") {
          ev.preventDefault();
          stepVariant(1);
          return;
        }
      }

      if (ev.key === "ArrowLeft") {
        ev.preventDefault();
        movePinnedByArrow(-1, 0);
      } else if (ev.key === "ArrowRight") {
        ev.preventDefault();
        movePinnedByArrow(1, 0);
      } else if (ev.key === "ArrowUp") {
        ev.preventDefault();
        movePinnedByArrow(0, -1);
      } else if (ev.key === "ArrowDown") {
        ev.preventDefault();
        movePinnedByArrow(0, 1);
      } else if (ev.code === "Space" || ev.key === " ") {
        ev.preventDefault();
        if (ae && (tag === "BUTTON" || tag === "SUMMARY") && typeof ae.blur === "function") {
          ae.blur();
        }
        setViewMode(state.viewMode === "table" ? "3d" : "table");
      } else if (ev.key === "Enter" || ev.key === "c" || ev.key === "C") {
        if (state.viewMode === "table" && state.pinnedCellIdx >= 0 && state.grid && state.grid.cells[state.pinnedCellIdx]) {
          ev.preventDefault();
          if (ae && (tag === "BUTTON" || tag === "SUMMARY") && typeof ae.blur === "function") {
            ae.blur();
          }
          toggleColGroupForCell(state.pinnedCellIdx);
        }
      } else if (ev.key === "Tab") {
        if (state.viewMode === "table" && state.pinnedCellIdx >= 0 && state.grid && state.grid.cells[state.pinnedCellIdx]) {
          var isRatioT = hasSignals && (state.qtyMode === "sb" || state.qtyMode === "ssqrtb");
          var compsNow = activePartitionList(data, state.bkgPartition);
          var hasEnabledNow = false;
          for (var ciT = 0; ciT < compsNow.length; ciT++) {
            if (!state.disabledKeys[compsNow[ciT].key]) { hasEnabledNow = true; break; }
          }
          if (isRatioT || hasEnabledNow) {
            ev.preventDefault();
            var grpKeyT = state.grid.yGroups[state.grid.cells[state.pinnedCellIdx].iy];
            if (state.expandedGroups[grpKeyT]) delete state.expandedGroups[grpKeyT];
            else state.expandedGroups[grpKeyT] = true;
            renderYieldTable();
            scrollCellIntoTable(state.pinnedCellIdx);
          }
        }
      }
    });

    /* Responsive ResizeObserver (width-gated for stageWrap; full size-gated for minimap canvas wrap) */
    var lastObservedStageW = 0;
    var lastObservedMmW = 0;
    var lastObservedMmH = 0;
    if (typeof ResizeObserver !== "undefined") {
      var ro = new ResizeObserver(function () {
        var curW = Math.round(stageWrap.getBoundingClientRect().width);
        if (Math.abs(curW - lastObservedStageW) < 1) return;
        lastObservedStageW = curW;
        syncStageHeight();
        scheduleRender();
        scheduleHistRender();
        scheduleMinimapRender();
      });
      ro.observe(stageWrap);
      if (hasLimits && mmCanvasWrap) {
        var roMm = new ResizeObserver(function () {
          if (!state.minimapOpen) return;
          var rMm = mmCanvasWrap.getBoundingClientRect();
          var mw = Math.round(rMm.width);
          var mh = Math.round(rMm.height);
          if (Math.abs(mw - lastObservedMmW) < 1 && Math.abs(mh - lastObservedMmH) < 1) return;
          lastObservedMmW = mw;
          lastObservedMmH = mh;
          scheduleMinimapRender();
        });
        roMm.observe(mmCanvasWrap);
      }
    } else {
      window.addEventListener("resize", function () {
        syncStageHeight();
        scheduleRender();
        scheduleHistRender();
        scheduleMinimapRender();
      });
    }

    /* Initial Boot */
    syncSlicePills();
    syncOptionsDot();
    syncSignalControls();
    if (hasLimits) syncMinimapVisibility();
    syncStageHeight();
    setViewMode(state.viewMode, true);
    recomputeAndRender();

    /* Asynchronously decode initial variant's or single-ID's gzipped binary blobs */
    if (data.variants.length > 0 && state.activeVariantId && variantById[state.activeVariantId]) {
      ensureVariantDataLoaded(variantById[state.activeVariantId]);
    } else {
      if (data.signalBlobGz) {
        decodeSignalBlobGz(data.signalBlobGz).then(function (decoded) {
          decodedSigBlob = decoded;
          sigBlobLoading = false;
          loadActiveSignalArray(state.activeSignal);
          recomputeAndRender(getCurrentPinnedBinName());
        }, function () {
          sigBlobLoading = false;
          recomputeAndRender(getCurrentPinnedBinName());
        });
      }
      if (data.binHistsGz) {
        decodeBinHistsGz(data.binHistsGz).then(function (decodedH) {
          decodedBinHists = decodedH;
          binHistsLoading = false;
          scheduleHistRender();
        }, function () {
          binHistsLoading = false;
          scheduleHistRender();
        });
      }
    }
  }

  function initAll() {
    var nodes = document.querySelectorAll(".hf3d-root:not([data-hf3d-ready])");
    for (var i = 0; i < nodes.length; i++) {
      mountViewer(nodes[i]);
    }
  }

  window.__hepfigYields3dInit = initAll;

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", initAll);
  } else {
    initAll();
  }
})();
