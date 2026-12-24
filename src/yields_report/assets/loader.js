/* Unpacks the page: style, scripts and metadata first, then each data stream when the viewer asks for it. */
(function () {
  "use strict";
  var page;
  function say(text) {
    var root = document.querySelector(".yr-root"), p = document.createElement("p");
    p.className = "yr-boot"; p.setAttribute("role", "alert"); p.textContent = text;
    root.innerHTML = ""; root.appendChild(p);
  }
  function damaged(what) { say("This page is damaged (" + what + "). Copy it again or make it again with hep-fig yields-report."); }
  function bytesOf(b64) {
    var text = atob(b64), bytes = new Uint8Array(text.length);
    for (var i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);
    return new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer().then(function (b) { return new Uint8Array(b); });
  }
  function unpack(b64) {
    return Promise.resolve(b64).then(bytesOf).catch(function () { throw new Error("its data cannot be unpacked"); });
  }
  function part(name) {
    var b64 = page[name]; delete page[name];
    return unpack(b64).then(function (bytes) { return new TextDecoder().decode(bytes); });
  }
  function stream(run, name) {
    var b64 = page.runs[run][name]; delete page.runs[run][name];
    return unpack(b64);
  }
  function add(tag, parent, text) { var node = document.createElement(tag); node.textContent = text; parent.appendChild(node); }
  function start() {
    var root = document.querySelector(".yr-root"), holder = document.getElementById("hep-fig-page");
    var isRecent = typeof DecompressionStream !== "undefined" && CSS.supports("selector(:is(a))");
    if (!isRecent) return say("This browser is too old for this page. It needs Chrome 88, Firefox 113, Safari 16.4 or newer.");
    try { page = JSON.parse(holder.textContent); holder.remove(); } catch (e) { return damaged("its data block is incomplete"); }
    Promise.all(["css", "data", "viewer", "meta"].map(part)).then(function (text) {
      add("style", document.head, text[0]);
      add("script", document.body, text[1]);
      add("script", document.body, text[2]);
      root.innerHTML = "";
      window.HepFigReport.mount(root, window.HepFigData.open(JSON.parse(text[3]), stream));
    }).catch(function (e) { damaged(e.message); });
  }
  // The script may stand before the data: then it still runs when the file was cut in the middle of them.
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start); else start();
})();
