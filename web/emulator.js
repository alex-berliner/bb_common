// The browser half of the HAL's web backend (hal/src/web): copies the panel to the canvas, and
// hands it the buttons and console lines. ?game=<name> picks one of games.json.

const $ = (id) => document.getElementById(id);

// A hidden page's timers all but stop. Stop the game's clock with them, or it would race through
// everything it missed when the page comes back.
const realNow = performance.now.bind(performance);
let lost = 0;
let hiddenAt = document.hidden ? realNow() : null;
performance.now = () => (hiddenAt ?? realNow()) - lost;
document.addEventListener('visibilitychange', () => {
  if (document.hidden) {
    hiddenAt ??= realNow();
  } else if (hiddenAt !== null) {
    lost += realNow() - hiddenAt;
    hiddenAt = null;
  }
});

// Buttons in the order of the HAL's Key: name, label, class, x, y, width, height.
const BUTTONS = [
  ['up', '', 'dir', 40, 22, 34, 36],
  ['down', '', 'dir', 40, 84, 34, 36],
  ['left', '', 'dir', 8, 54, 36, 34],
  ['right', '', 'dir', 70, 54, 36, 34],
  ['A', 'A', 'cap', 276, 52, 38, 38],
  ['B', 'B', 'cap', 240, 88, 38, 38],
  ['X', 'X', 'cap', 240, 16, 38, 38],
  ['Y', 'Y', 'cap', 204, 52, 38, 38],
  ['select', '', 'small', 127, 98, 20, 20],
  ['start', '', 'small', 167, 98, 20, 20],
];
const KEYS = [
  ['KeyW', 'KeyS', 'KeyA', 'KeyD', 'KeyZ', 'KeyX', 'KeyC', 'KeyV', 'KeyQ', 'KeyE'],
  ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Comma', 'Period', 'Slash', 'KeyM', 'ShiftRight', 'Enter'],
];

let game = null;
// What holds each button down: pointers and keys, so letting go of one leaves the other's press.
const holders = [0, 1].map(() => BUTTONS.map(() => new Set()));
const elements = [[], []];

// Directions go by the page: up is up on the screen for both seats. The seat on the far side of
// the screen sits facing the other way, so to its game that is down.
const turned = () => $('device').classList.contains('turned');
const wired = (seat, i) => (i < 4 && (seat === 1) !== turned() ? i ^ 1 : i);

function hold(seat, i, who, down) {
  const set = holders[seat][i];
  if (down) set.add(who); else set.delete(who);
  elements[seat][i].classList.toggle('down', set.size > 0);
  game?.bb_keys(seat, holders[seat].reduce((bits, s, n) => bits | (s.size > 0) << wired(seat, n), 0));
}

function releaseAll() {
  holders.forEach((seat, s) => seat.forEach((set, i) => {
    set.clear();
    hold(s, i, null, false);
  }));
}

function deck(seat) {
  const el = document.createElement('div');
  el.className = seat ? 'deck far' : 'deck near';
  BUTTONS.forEach(([name, label, cls, x, y, w, h], i) => {
    const b = document.createElement('button');
    b.className = cls;
    b.textContent = label;
    b.tabIndex = -1;
    b.ariaLabel = `${seat ? 'Far' : 'Near'} seat ${name}`;
    for (const [k, v] of Object.entries({ x, y, w, h })) b.style.setProperty(`--${k}`, v);
    b.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      b.setPointerCapture(e.pointerId);
      hold(seat, i, e.pointerId, true);
    });
    for (const end of ['pointerup', 'pointercancel', 'lostpointercapture']) {
      b.addEventListener(end, (e) => hold(seat, i, e.pointerId, false));
    }
    b.addEventListener('contextmenu', (e) => e.preventDefault());
    elements[seat][i] = b;
    el.append(b);
  });
  const hub = document.createElement('i');
  hub.className = 'hub';
  el.prepend(hub);
  for (const [text, x] of [['SELECT', 112], ['START', 152]]) {
    const s = document.createElement('span');
    s.textContent = text;
    s.style.setProperty('--x', x);
    s.style.setProperty('--y', 82);
    el.append(s);
  }
  return el;
}
$('device').prepend(deck(1));
$('device').append(deck(0));

function onKey(e, down) {
  if (e.target.matches('input, select') || e.ctrlKey || e.metaKey || e.altKey) return;
  KEYS.forEach((codes, seat) => {
    const i = codes.indexOf(e.code);
    if (i < 0) return;
    e.preventDefault();
    if (!e.repeat) hold(seat, i, e.code, down);
  });
}
addEventListener('keydown', (e) => onKey(e, true));
addEventListener('keyup', (e) => onKey(e, false));
addEventListener('blur', releaseAll);

function say(line) {
  const log = $('log');
  const atEnd = log.scrollTop + log.clientHeight >= log.scrollHeight - 4;
  log.append(`${line}\n`);
  while (log.childNodes.length > 500) log.firstChild.remove();
  if (atEnd) log.scrollTop = log.scrollHeight;
}

$('turn').onclick = () => {
  releaseAll(); // what is held would change meaning
  $('device').classList.toggle('turned');
};
$('restart').onclick = () => location.reload();
$('talk').onclick = () => {
  const open = $('console').toggleAttribute('hidden') === false;
  $('talk').ariaExpanded = open;
  if (open) $('line').focus();
};
$('console').querySelector('form').onsubmit = (e) => {
  e.preventDefault();
  const line = $('line').value;
  $('line').value = '';
  say(`> ${line}`);
  game?.bb_line(line);
};
// Footer buttons give the keyboard back to the game.
document.querySelector('footer').addEventListener('click', (e) => {
  if (e.target.matches('button') && e.target.id !== 'talk') e.target.blur();
});

async function main() {
  const games = await (await fetch('games.json')).json();
  const asked = new URLSearchParams(location.search).get('game');
  const name = games.includes(asked) ? asked : games[0];
  for (const g of games) $('game').append(new Option(g, g, g === name, g === name));
  $('game').hidden = games.length < 2;
  $('game').onchange = () => { location.search = `?game=${encodeURIComponent($('game').value)}`; };

  // The local server (tools/web_server.py) says which build it has; a plain host has no /events.
  let build = null;
  new EventSource(`events?game=${encodeURIComponent(name)}`).onmessage = (e) => {
    if (build !== null && e.data !== build) location.reload();
    build = e.data;
  };

  const mod = await import(`./games/${name}/game.js`);
  const { memory } = await mod.default();
  game = mod;
  window.bb = mod; // for poking at from the browser's own console
  document.title = mod.bb_product() || name;

  const canvas = $('panel').getContext('2d');
  let shown = -1;
  let light = -1;
  const frame = () => {
    const writes = mod.bb_writes();
    if (writes !== shown) {
      shown = writes;
      canvas.putImageData(new ImageData(new Uint8ClampedArray(memory.buffer, mod.bb_panel(), 320 * 480 * 4), 320, 480), 0, 0);
    }
    if (mod.bb_backlight() !== light) {
      light = mod.bb_backlight();
      $('panel').style.filter = `brightness(${light}%)`;
    }
    for (let line; (line = mod.bb_log()) !== undefined;) say(line);
    requestAnimationFrame(frame);
  };
  frame();
}
main().catch((e) => {
  $('console').hidden = false;
  say(`Could not start the game: ${e.message}`);
});
