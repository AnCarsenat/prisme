// The browser simulator's page: loads the WebAssembly build of Pr1sme (tools/websim), draws its
// frames on the canvas, and gives it the keyboard, the pointer, the keypad, the time and the
// saved files. No external requests; the files stay in this browser's localStorage.

import init, { Simulator, keypad } from './pkg/prisme_websim.js';

const STORE = 'pr1sme-sim-files-v1';
const WASM = 'pkg/prisme_websim_bg.wasm';
// Keypad keys that repeat while held (arrows, Backspace), by HP key code.
const REPEATS = new Set([2, 7, 8, 12, 19]);
// Shift and Alpha: held down, they hold for every key pressed meanwhile (a finger on one, another
// on the keys), so they go down and up instead of being tapped.
const MODIFIERS = new Set([36, 41]);
const NAMES = { '▲': 'Up', '▼': 'Down', '◀': 'Left', '▶': 'Right', '⌫': 'Backspace', '␣': 'Space',
  '÷': 'Divide', '×': 'Multiply', '−': 'Minus', '+': 'Plus', '+/−': 'Negate', '( )': 'Parentheses' };

const $ = (id) => document.getElementById(id);
const calc = $('calc');
const canvas = $('screen');
const ctx = canvas.getContext('2d');
const overlay = $('overlay');

let sim = null;
let dead = false;
let timer = null;
let raf = null;
let saveTimer = null;
let resetting = false;

function say(text, { progress = null, button = null } = {}) {
  overlay.hidden = false;
  $('overlay-text').textContent = text;
  $('bar').hidden = progress === null;
  if (progress !== null) $('bar-fill').style.width = `${Math.round(progress * 100)}%`;
  const b = $('overlay-btn');
  b.hidden = button === null;
  if (button) {
    b.textContent = button.label;
    b.onclick = button.run;
  }
}

function storeNote(text) {
  const n = $('store-note');
  n.textContent = text;
  n.hidden = false;
}

// ---- Running ---------------------------------------------------------------------------

function kick() {
  if (raf === null && !dead && sim) {
    clearTimeout(timer);
    timer = null;
    raf = requestAnimationFrame(run);
  }
}

function crash(err) {
  dead = true;
  console.error('Pr1sme simulator stopped:', err);
  say('The simulator stopped on an error (the details are in the browser console). Reload the page to start again; your files are as they were last saved.');
}

function run() {
  raf = null;
  if (dead || !sim) return;
  let wait;
  try {
    const d = new Date();
    wait = sim.step(performance.now(), d.getFullYear(), d.getMonth() + 1, d.getDate(), d.getHours(), d.getMinutes());
    const frame = sim.take_frame();
    if (frame) ctx.putImageData(new ImageData(new Uint8ClampedArray(frame.buffer, frame.byteOffset, frame.length), 320, 240), 0, 0);
    const log = sim.take_log();
    if (log) for (const line of log.split('\n')) console.info(line);
    canvas.classList.toggle('asleep', sim.asleep());
    const stopped = sim.stopped();
    if (stopped) {
      say(`${stopped} There is no HP OS in a browser.`, { button: { label: 'Start Pr1sme again', run: restart } });
    }
    if (sim.files_changed()) scheduleSave();
  } catch (err) {
    crash(err);
    return;
  }
  if (wait >= 0) timer = setTimeout(kick, wait);
}

function restart() {
  overlay.hidden = true;
  sim.restart();
  calc.focus({ preventScroll: true });
  kick();
}

// ---- Files -----------------------------------------------------------------------------

function scheduleSave() {
  if (saveTimer === null) saveTimer = setTimeout(save, 400);
}

function save() {
  clearTimeout(saveTimer);
  saveTimer = null;
  if (resetting || dead || !sim) return;
  try {
    localStorage.setItem(STORE, sim.save_files());
  } catch (err) {
    storeNote('Your files cannot be saved in this browser (storage full or turned off): they last until this page is closed.');
  }
}

addEventListener('pagehide', () => {
  if (saveTimer !== null) save();
});

function loadSaved() {
  try {
    return localStorage.getItem(STORE);
  } catch (err) {
    storeNote('This browser does not let the page keep files: they last until this page is closed.');
    return null;
  }
}

$('reset').addEventListener('click', () => {
  if (!confirm('Erase the files the simulator saved in this browser, and start it again from the example files?')) return;
  resetting = true;
  try {
    localStorage.removeItem(STORE);
  } catch (err) { /* nothing was saved */ }
  location.reload();
});

// ---- Size ------------------------------------------------------------------------------

// The screen at 2x (or 1.5x, sharp on 2x screens) with the keypad under it, as on the
// calculator, when that fits the window's height; on a wide but short window the keypad goes
// beside the screen; on a narrow one the screen takes the width.
function fit() {
  const layout = calc.parentElement;
  const avail = layout.parentElement.clientWidth - 48;
  const room = innerHeight - 90;
  const keypadH = 450;
  let scale = 1;
  let landscape = false;
  const portrait = [2, 1.5].find((c) => 320 * c + 36 <= avail && 240 * c + keypadH + 80 <= room);
  if (portrait) {
    scale = portrait;
  } else if (avail >= 640 + 360 + 22 + 36 && room >= 480 + 40) {
    scale = 2;
    landscape = true;
  } else {
    scale = [2, 1.5].find((c) => 320 * c + 36 <= avail) ?? 1;
  }
  calc.style.setProperty('--scale', scale);
  calc.classList.toggle('landscape', landscape);
  layout.classList.toggle('landscape', landscape);
}
addEventListener('resize', fit);
fit();

// ---- Keyboard --------------------------------------------------------------------------

calc.addEventListener('keydown', (e) => {
  if (!sim || dead || e.isComposing || e.metaKey) return;
  // AltGr reports Ctrl and Alt together: its character is meant, not a Ctrl shortcut.
  const ctrl = e.ctrlKey && !e.altKey;
  if (sim.key(e.key, ctrl, e.shiftKey)) {
    e.preventDefault();
    kick();
  }
});
function focused(on) {
  calc.classList.toggle('focused', on);
  $('focus-hint').textContent = on ? 'Your keyboard types into the calculator' : 'Click here to use your keyboard';
}
calc.addEventListener('focusin', () => focused(true));
calc.addEventListener('focusout', () => focused(false));

// ---- The keypad ------------------------------------------------------------------------

function buildKeypad() {
  const pad = $('keypad');
  for (const line of keypad().split('\n')) {
    if (!line) continue;
    const [code, label, shift, alpha, row, col, span, kind] = line.split('\t');
    const b = document.createElement('button');
    b.type = 'button';
    b.tabIndex = -1;
    b.className = `k-${kind}`;
    if (code === '41') b.classList.add('k-shift');
    if (code === '36') b.classList.add('k-alpha');
    b.style.gridRow = row;
    b.style.gridColumn = `${col} / span ${span}`;
    const main = document.createElement('span');
    main.textContent = label;
    b.append(main);
    if (shift) {
      const s = document.createElement('span');
      s.className = 'lg lg-s';
      s.textContent = shift;
      b.append(s);
    }
    if (alpha) {
      const a = document.createElement('span');
      a.className = 'lg lg-a';
      a.textContent = alpha;
      b.append(a);
    }
    let aria = NAMES[label] || label;
    if (shift) aria += `, Shift: ${shift}`;
    if (alpha) aria += `, Alpha: ${alpha}`;
    b.setAttribute('aria-label', aria);
    const n = Number(code);
    let repeat = null;
    let held = false;
    const stop = () => {
      clearTimeout(repeat);
      clearInterval(repeat);
      repeat = null;
      b.classList.remove('down');
      if (held) {
        held = false;
        if (sim && !dead) { sim.release(n); kick(); }
      }
    };
    b.addEventListener('pointerdown', (e) => {
      if (e.button !== 0 || !sim || dead) return;
      e.preventDefault(); // keep the keyboard focus on the calculator
      calc.focus({ preventScroll: true });
      b.classList.add('down');
      if (MODIFIERS.has(n)) {
        held = true;
        sim.press(n);
      } else {
        sim.tap(n);
      }
      kick();
      if (REPEATS.has(n)) {
        repeat = setTimeout(() => {
          repeat = setInterval(() => { sim.tap(n); kick(); }, 80);
        }, 400);
      }
    });
    for (const ev of ['pointerup', 'pointerleave', 'pointercancel']) b.addEventListener(ev, stop);
    // Keyboard users reach the keys by the calculator's focus; a click without a pointer
    // (assistive technology) still presses the key.
    b.addEventListener('click', (e) => {
      if (e.detail === 0 && sim && !dead) { sim.tap(n); kick(); }
    });
    pad.append(b);
  }
}

// ---- Touch and mouse on the screen -----------------------------------------------------

const fingers = new Map();
let pinchLast = null;

function local(e) {
  const r = canvas.getBoundingClientRect();
  return { x: e.clientX - r.left, y: e.clientY - r.top, w: r.width, h: r.height };
}

function pinchStep() {
  const [a, b] = [...fingers.values()];
  const sx = Math.abs(a.x - b.x);
  const sy = Math.abs(a.y - b.y);
  const dist = Math.hypot(sx, sy);
  if (pinchLast && pinchLast.dist > 0 && dist > 0) {
    sim.pinch((a.x + b.x) / 2, (a.y + b.y) / 2, a.w, a.h, dist / pinchLast.dist, sx, sy, sx - pinchLast.sx, sy - pinchLast.sy);
    kick();
  }
  pinchLast = { dist, sx, sy };
}

canvas.addEventListener('pointerdown', (e) => {
  if (!sim || dead || (e.pointerType === 'mouse' && e.button !== 0)) return;
  e.preventDefault();
  calc.focus({ preventScroll: true });
  canvas.setPointerCapture(e.pointerId);
  const p = local(e);
  fingers.set(e.pointerId, p);
  if (fingers.size === 1) {
    sim.touch(p.x, p.y, p.w, p.h, 0);
  } else if (fingers.size === 2) {
    // A second finger: the first one's touch ends, a pinch begins.
    const [first] = fingers.values();
    sim.touch(first.x, first.y, first.w, first.h, 2);
    pinchLast = null;
    pinchStep();
  }
  kick();
});

canvas.addEventListener('pointermove', (e) => {
  if (!sim || dead || !fingers.has(e.pointerId)) return;
  const p = local(e);
  fingers.set(e.pointerId, p);
  if (fingers.size === 1) {
    sim.touch(p.x, p.y, p.w, p.h, 1);
    kick();
  } else if (fingers.size === 2) {
    pinchStep();
  }
});

function lift(e) {
  if (!sim || dead || !fingers.has(e.pointerId)) return;
  const p = local(e);
  const alone = fingers.size === 1 && pinchLast === null;
  fingers.delete(e.pointerId);
  if (alone) {
    sim.touch(p.x, p.y, p.w, p.h, 2);
    kick();
  }
  if (fingers.size === 0) pinchLast = null;
}
canvas.addEventListener('pointerup', lift);
canvas.addEventListener('pointercancel', lift);

canvas.addEventListener('wheel', (e) => {
  if (!sim || dead || e.deltaY === 0) return;
  e.preventDefault();
  const p = local(e);
  sim.pinch(p.x, p.y, p.w, p.h, e.deltaY < 0 ? 1.25 : 0.8, 0, 0, 0, 0);
  kick();
}, { passive: false });

calc.addEventListener('pointerdown', () => calc.focus({ preventScroll: true }));

// ---- Loading ---------------------------------------------------------------------------

async function fetchWasm() {
  const r = await fetch(WASM);
  if (!r.ok) throw new Error(`${WASM}: HTTP ${r.status}`);
  // With compression the length is the compressed one: show the megabytes instead.
  const total = r.headers.get('Content-Encoding') ? 0 : Number(r.headers.get('Content-Length')) || 0;
  if (!r.body) return new Uint8Array(await r.arrayBuffer());
  const reader = r.body.getReader();
  const parts = [];
  let got = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    parts.push(value);
    got += value.length;
    if (total) say('Loading the simulator…', { progress: Math.min(1, got / total) });
    else say(`Loading the simulator… ${(got / 1048576).toFixed(1)} MB`);
  }
  const bytes = new Uint8Array(got);
  let at = 0;
  for (const p of parts) {
    bytes.set(p, at);
    at += p.length;
  }
  return bytes;
}

async function start() {
  if (typeof WebAssembly !== 'object') {
    say('This browser cannot run WebAssembly, which the simulator needs.');
    return;
  }
  say('Loading the simulator…', { progress: 0 });
  try {
    const bytes = await fetchWasm();
    say('Starting Pr1sme…');
    await init({ module_or_path: bytes });
    const dark = matchMedia('(prefers-color-scheme: dark)').matches;
    sim = new Simulator(dark, loadSaved() ?? undefined);
    buildKeypad();
  } catch (err) {
    dead = true;
    console.error('Pr1sme simulator:', err);
    say('The simulator could not be loaded. Check your connection and reload the page.');
    return;
  }
  overlay.hidden = true;
  calc.focus({ preventScroll: true });
  kick();
}

start();
