'use strict';
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const SVG = 'http://www.w3.org/2000/svg';

// ---- Download button for this visitor's system (the architecture of a Mac can't be told, so it goes to the list).
const ua = navigator.userAgent;
const phone = /Android|iPhone|iPad|Mobile/.test(ua);
const os = phone ? '' : /Windows/.test(ua) ? 'win' : /Macintosh/.test(ua) ? 'mac' : '';
if (os === 'win') {
  const first = $('.files li[data-os=win]');
  first.classList.add('mine');
  $('#get').textContent = 'Download for Windows';
  $('#get').href = $('a', first).href;
} else if (os === 'mac') $('#get').textContent = 'Download for Mac';

// ---- Every merge publishes a release, so the links follow the newest one. The page's own links are the fallback, also
// for a file that isn't in the newest release yet (the Mac files arrive after the Windows ones).
const REPO = 'jahedul-hasan-edu/git-baba';
fetch(`https://api.github.com/repos/${REPO}/releases/latest`)
  .then((r) => (r.ok ? r.json() : null))
  .then((release) => {
    const version = /^v(\d+\.\d+\.\d+)$/.exec(release?.tag_name ?? '')?.[1];
    if (!version) return;
    const names = new Set(release.assets.map((a) => a.name));
    for (const a of $$('.files a')) {
      const name = a.href.split('/').pop().replace(/\d+\.\d+\.\d+/, version);
      if (names.has(name)) a.href = `https://github.com/${REPO}/releases/download/v${version}/${name}`;
    }
    for (const e of $$('[data-version]')) e.textContent = version;
    if (os === 'win') $('#get').href = $('.files .mine a').href;
  })
  .catch(() => undefined);

// ---- The page is a branch: one commit per section, drawn as you scroll.
const main = $('main');
const rail = $('.rail');
const [bg, fg] = $$('path', rail);
const dots = $$('.node').map((section) => {
  const c = document.createElementNS(SVG, 'circle');
  c.setAttribute('r', 10);
  rail.append(c);
  return { section, c };
});
let yours = null;
let total = 0;
let spans = [];
function layout() {
  const narrow = innerWidth <= 820;
  const x = narrow ? 14 : 34;
  const top = main.getBoundingClientRect().top;
  const ys = dots.map(({ section }) => {
    const r = $('h1,h2', section).getBoundingClientRect();
    return r.top - top + Math.min(r.height / 2, 28);
  });
  dots.forEach(({ c }, i) => { c.setAttribute('cx', x); c.setAttribute('cy', ys[i]); c.setAttribute('r', narrow ? 7 : 10); });
  const d = `M${x} ${ys[0]}V${ys[ys.length - 1]}`;
  bg.setAttribute('d', d);
  fg.setAttribute('d', d);
  total = fg.getTotalLength();
  spans = ys;
  fg.style.strokeDasharray = total;
  if (yours) {
    // Your commit branches off the line beside the demo and joins it again.
    const a = ys[1] + 70, b = ys[2] - 70, side = narrow ? 12 : 30, mid = (a + b) / 2;
    $('path', yours).setAttribute('d', `M${x} ${a}C${x} ${a + 50} ${x + side} ${a + 20} ${x + side} ${a + 80}V${b - 80}C${x + side} ${b - 20} ${x} ${b - 50} ${x} ${b}`);
    const c = $('circle', yours);
    c.setAttribute('cx', x + side); c.setAttribute('cy', mid); c.setAttribute('r', narrow ? 7 : 10);
  }
  draw();
}
function draw() {
  const y = Math.max(innerHeight * 0.62 - main.getBoundingClientRect().top, spans[0] + 1);
  const end = scrollY + innerHeight >= document.documentElement.scrollHeight - 4;
  const reach = end ? Infinity : y;
  fg.style.strokeDashoffset = Math.max(0, total - (reach - spans[0]));
  dots.forEach(({ c }, i) => c.classList.toggle('on', spans[i] <= reach));
}
addEventListener('scroll', draw, { passive: true });
new ResizeObserver(layout).observe(main);
layout();

// ---- The demo repository.
const FILES = [
  { name: 'src/cart.ts', add: 2, on: true, diff: [' export function total(lines) {', '-  return lines.reduce((s, l) => s + l.price, 0);', '+  return lines.reduce((s, l) => s + l.price * l.qty, 0);', ' }', '+export const count = (lines) => lines.length;'] },
  { name: 'src/checkout.ts', add: 1, on: false, diff: [' const order = {', '   total: total(cart),', '+  currency: "USD",', ' };'] },
  { name: 'README.md', add: 1, on: false, diff: [' # Acme Storefront', '+Run `npm start` to open the shop.'] },
];
let files = FILES.map((f) => ({ ...f }));
let selected = 0;
let ahead = 0;
const list = $('#d-list');
const msg = $('#d-msg');
const commitButton = $('#d-commit');
const pushButton = $('#d-push');
const toast = $('#d-toast');
const plural = (n, w) => `${n} ${w}${n === 1 ? '' : 's'}`;

function render() {
  list.replaceChildren(...files.map((f, i) => {
    const li = document.createElement('li');
    li.className = i === selected ? 'sel' : '';
    const box = document.createElement('input');
    box.type = 'checkbox';
    box.checked = f.on;
    box.setAttribute('aria-label', `Stage ${f.name}`);
    box.addEventListener('change', () => { f.on = box.checked; status(); });
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = f.name;
    const n = document.createElement('span');
    n.textContent = `+${f.add}`;
    b.append(n);
    b.addEventListener('click', () => {
      selected = i;
      $$('li', list).forEach((x, k) => x.classList.toggle('sel', k === i));
      diff();
    });
    li.append(box, b);
    return li;
  }));
  diff();
  status();
}
function diff() {
  const f = files[selected];
  $('#d-diff').replaceChildren(...(f ? f.diff : [' Nothing left to commit.']).map((line) => {
    const s = document.createElement('span');
    s.textContent = line;
    s.className = line[0] === '+' ? 'a' : line[0] === '-' ? 'r' : '';
    return s;
  }));
}
function status() {
  const n = files.filter((f) => f.on).length;
  $('.d-count').textContent = files.length ? `${n} of ${files.length} staged` : 'No changes';
  commitButton.disabled = !n || !msg.value.trim();
  commitButton.textContent = n ? `Commit ${plural(n, 'file')}` : 'Commit';
  $('.ahead').textContent = ahead ? `${plural(ahead, 'commit')} to push` : '';
  pushButton.disabled = !ahead;
}
msg.addEventListener('input', status);
msg.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !commitButton.disabled) commitButton.click(); });
commitButton.addEventListener('click', () => {
  const text = msg.value.trim();
  files = files.filter((f) => !f.on);
  selected = 0;
  ahead++;
  msg.value = '';
  if (!yours) {
    yours = document.createElementNS(SVG, 'g');
    yours.setAttribute('class', 'yours');
    yours.append(document.createElementNS(SVG, 'path'), document.createElementNS(SVG, 'circle'));
    $('path', yours).style.stroke = 'var(--blue)';
    rail.append(yours);
    layout();
  }
  toast.textContent = `Committed “${text}”. It’s the blue dot beside this demo.`;
  render();
  if (!files.length) pushButton.focus();
});
pushButton.addEventListener('click', () => {
  const n = ahead;
  pushButton.disabled = true;
  toast.textContent = 'Pushing main…';
  setTimeout(() => {
    ahead -= n;
    toast.textContent = `Pushed ${plural(n, 'commit')}. That’s all there is to it.`;
    if (!files.length) {
      files = FILES.map((f) => ({ ...f }));
      toast.textContent += ' The demo is ready to go again.';
    }
    render();
  }, 900);
});
render();

// ---- Conflict block.
const box = $('#conflict');
box.addEventListener('click', (e) => {
  const b = e.target.closest('button');
  if (!b) return;
  const take = b.dataset.take;
  $('.ours', box).classList.toggle('off', take === 'theirs');
  $('.theirs', box).classList.toggle('off', take === 'ours');
  $$('button', box).forEach((x) => { x.hidden = take ? !!x.dataset.take : !x.dataset.take; });
  $('[role=status]', box).textContent = { ours: 'Kept current.', theirs: 'Took incoming.', both: 'Kept both.' }[take] ?? '';
  $('button:not([hidden])', box).focus();
});

// ---- The film plays by itself only when it is on screen and motion is welcome.
const video = $('video');
if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
  let mine = false;
  new IntersectionObserver(([e]) => {
    if (e.isIntersecting && video.paused && !video.dataset.seen) { mine = true; video.dataset.seen = '1'; video.play().catch(() => {}); }
    else if (!e.isIntersecting && mine && !video.paused) { video.pause(); delete video.dataset.seen; }
  }, { threshold: 0.5 }).observe(video);
}
