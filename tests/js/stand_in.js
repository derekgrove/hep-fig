/* A small stand-in for a browser, enough to run the scripts of a yields report in Node.

   It has elements, texts, classes, clicks and keys, and it knows what the style sheet hides. It has no layout, and of a drawing it
   keeps only the texts: whether a page looks right can only be seen in a browser. */
"use strict";
const fs = require("fs"), vm = require("vm");

/* A selector such as "tr.is-sig-row td, [data-part]" as tests, for each alternative { own, around }: a test of the element itself
   and those of the elements around it. A state such as ":hover" never holds. */
const compiled = new Map();
function compile(selector) {
  if (!compiled.has(selector)) compiled.set(selector, selector.split(",").map((path) => {
    const [own, ...around] = path.trim().split(/\s+/).reverse().map(compileStep);
    return { own, around };
  }));
  return compiled.get(selector);
}
function compileStep(step) {
  const pieces = step.match(/^[a-z0-9]+|\.[\w-]+|\[[^\]]+\]/g) || [];
  if (!pieces.length || pieces.join("") !== step) return () => false;
  const tests = pieces.map((piece) => {
    const cls = piece.slice(1), tag = piece.toUpperCase();
    if (piece[0] === ".") return (node) => node.classes.has(cls);
    if (piece[0] !== "[") return (node) => node.tagName === tag;
    const [, name, , value] = piece.match(/\[([\w-]+)(="(.*)")?\]/);
    return (node) => name in node.attributes && (value === undefined || node.attributes[name] === value);
  });
  return tests.length === 1 ? tests[0] : (node) => tests.every((test) => test(node));
}

const ALIAS = { rowspan: "rowSpan", colspan: "colSpan" };
const SIZES = ["clientWidth", "clientHeight", "offsetWidth", "offsetHeight", "offsetLeft", "offsetTop", "scrollWidth", "scrollHeight"];

class Element {
  constructor(tag) {
    Object.assign(this, { tagName: tag.toUpperCase(), nodes: [], parentNode: null, classes: new Set(), attributes: {}, listeners: {} });
    Object.assign(this, { title: "", value: "", checked: false, disabled: false, selectedIndex: -1, dataset: {} });
    this.style = { setProperty() {} };
    for (const name of SIZES) this[name] = 900;
  }

  /* `nodes` holds elements and strings, `children` only the elements. That list is kept until the nodes change. */
  get nodes() { return this.ownNodes; }
  set nodes(nodes) {
    this.ownNodes = nodes;
    this.ownChildren = null;
  }
  get children() { return this.ownChildren = this.ownChildren || this.nodes.filter((node) => node instanceof Element); }
  get firstChild() { return this.nodes[0] || null; }
  get textContent() { return this.nodes.map((node) => (node instanceof Element ? node.textContent : node)).join(""); }
  set textContent(text) { this.replaceChildren(text); }
  set innerHTML(text) { this.replaceChildren(text); }
  insert(at, added) {
    for (const node of added) if (node instanceof Element) { node.remove(); node.parentNode = this; }
    const own = added.map((node) => (node instanceof Element ? node : String(node)));
    this.nodes = [...this.nodes.slice(0, at), ...own, ...this.nodes.slice(at)];
  }
  append(...added) { this.insert(this.nodes.length, added); }
  appendChild(node) { this.append(node); }
  after(...added) { this.parentNode.insert(this.parentNode.nodes.indexOf(this) + 1, added); }
  replaceChildren(...added) {
    for (const node of this.children) node.parentNode = null;
    this.nodes = [];
    this.append(...added);
  }
  remove() {
    if (this.parentNode) this.parentNode.nodes = this.parentNode.nodes.filter((node) => node !== this);
    this.parentNode = null;
  }

  setAttribute(name, value) {
    this.attributes[name] = String(value);
    if (name.startsWith("data-")) this.dataset[name.slice(5)] = String(value);
    else this[ALIAS[name] || name] = name === "disabled" ? true : value;
  }
  get className() { return [...this.classes].join(" "); }
  set className(names) { this.classes = new Set(names.split(" ")); }
  get classList() {
    const { classes } = this, toggle = (name, on = !classes.has(name)) => { on ? classes.add(name) : classes.delete(name); };
    return { toggle, add: (name) => toggle(name, true), remove: (name) => toggle(name, false) };
  }

  matches(selector) { return compile(selector).some((path) => this.fits(path)); }
  fits({ own, around }) {
    let node = this;
    return own(node) && around.every((test) => {
      do node = node.parentNode; while (node && !test(node));
      return node;
    });
  }
  closest(selector) { return this.matches(selector) ? this : this.parentNode && this.parentNode.closest(selector); }
  contains(node) { return node === this || !!node && this.contains(node.parentNode); }
  querySelectorAll(selector) {
    const paths = compile(selector), found = [];
    const visit = (parent) => {
      for (const node of parent.children) {
        if (paths.some((path) => node.fits(path))) found.push(node);
        visit(node);
      }
    };
    visit(this);
    return found;
  }
  querySelector(selector) { return this.querySelectorAll(selector)[0] || null; }
  get rows() { return this.tagName === "TABLE" ? this.querySelectorAll("tr") : this.children; }
  get tHead() { return this.querySelector("thead"); }

  addEventListener(type, listener) { (this.listeners[type] = this.listeners[type] || []).push(listener); }
  dispatch(type, details = {}) {
    const event = { type, target: this, preventDefault() {}, ...details };
    for (let node = this; node; node = node.parentNode) for (const listener of node.listeners[type] || []) listener(event);
  }
  click() { if (!this.disabled) this.dispatch("click"); }

  getBoundingClientRect() { return { left: 0, top: 0, right: 900, bottom: 900, width: 900, height: 900 }; }
  getContext() { return this.pen = this.pen || newPen(); }
}

/* The pen of a canvas takes every drawing call. It remembers the texts since the last clearing. All letters are 6 pixels wide. */
function newPen() {
  const own = {
    texts: [],
    clearRect() { own.texts = []; },
    fillText(text) { own.texts.push(text); },
    measureText: (text) => ({ width: 6 * text.length })
  };
  const pen = new Proxy(own, { get: (_, name) => (name in own ? own[name] : () => pen) });
  return pen;
}

/* The rules for `display` in a style sheet, without those for other screens. The first one that fits an element decides: a rule
   with more classes stands before one with fewer, a later one before an earlier one. */
function displayRules(css) {
  const plain = css.replace(/\/\*.*?\*\//gs, "").replace(/@[^{}]*\{([^{}]*\{[^{}]*\})*[^{}]*\}/g, ""), rules = [];
  for (const [, selectors, text] of plain.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const display = text.match(/(?:^|[;\s])display:\s*([\w-]+)/);
    if (display) for (const selector of selectors.split(",")) rules.push({ selector, isHidden: display[1] === "none" });
  }
  const weight = ({ selector }) => (selector.match(/[.[]/g) || []).length;
  return rules.reverse().sort((a, b) => weight(b) - weight(a));
}

/* Runs the scripts of a page. Returns its document, with `shown(selector, place)`: the elements in a place that fit and that no
   style hides. */
function openPage(file) {
  const html = fs.readFileSync(file, "utf8"), make = (tag, more) => Object.assign(new Element(tag), more);
  const [, loader, id, textContent] = html.match(/<script>(.*?)<\/script>\s*<script type="application\/json" id="(.*?)">(.*?)<\/script>/s);
  const head = make("head"), body = make("body"), document = make("html"), holder = make("script", { id, textContent });
  document.append(head, body);
  body.append(make("div", { className: html.match(/<div class="([^"]*)" data-theme/)[1] }), holder);

  let css = "", rules = [];
  Object.assign(document, {
    head, body, activeElement: body, readyState: "loading", problems: [],
    createElement: (tag) => make(tag),
    getElementById: (wanted) => (wanted === holder.id && holder.parentNode ? holder : null),
    shown(selector, place = document) {
      if (css !== head.textContent) rules = displayRules(css = head.textContent);        /* the page unpacks its style sheet first */
      const isHidden = (node) => (rules.find((rule) => node.matches(rule.selector)) || {}).isHidden, known = new Map([[null, true]]);
      const isShown = (node) => {
        if (!known.has(node)) known.set(node, !isHidden(node) && isShown(node.parentNode));
        return known.get(node);
      };
      return place.querySelectorAll(selector).filter(isShown);
    }
  });
  const window = vm.createContext({
    document, atob, Blob, Response, DecompressionStream, TextDecoder, performance, setTimeout,
    console: { error: (problem) => document.problems.push(problem) },
    CSS: { supports: (feature) => !feature.includes(":open") },
    ResizeObserver: class { observe() {} },
    requestAnimationFrame: (draw) => draw(),
    addEventListener() {}, innerWidth: 1440, innerHeight: 900, devicePixelRatio: 1
  });
  window.window = window;
  body.appendChild = (script) => vm.runInContext(script.textContent, window);
  vm.runInContext(loader, window);
  document.dispatch("DOMContentLoaded");
  return document;
}

module.exports = { openPage };
