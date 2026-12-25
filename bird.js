// The bird is a small mesh: points, and triangles between them. Pull a point and the triangles follow.
(() => {
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const svg = document.querySelector('#kus');
  const names = 'http://www.w3.org/2000/svg';
  const faces = [...svg.querySelectorAll('.yuzler polygon')].map((node) => {
    const keys = node.dataset.k.split(',').map(Number);
    const at = node.getAttribute('points').split(' ').map((p) => p.split(',').map(Number));
    return { node, keys, at, color: [1, 3, 5].map((i) => parseInt(node.getAttribute('fill').slice(i, i + 2), 16)) };
  });
  const home = [];
  for (const face of faces) face.keys.forEach((key, i) => (home[key] = face.at[i]));
  const now = home.map((p) => [...p]);
  const area = (a, b, c) => (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
  for (const face of faces) face.area = area(...face.keys.map((k) => home[k]));

  // The eye sits inside the triangle 2-4-5 and keeps its place in it.
  const eye = svg.querySelector('.goz');
  const [pupil, glint] = eye.children;
  const inside = [2, 4, 5];
  const whole = area(...inside.map((k) => home[k]));
  const share = inside.map((_, i) => area(...inside.map((k, j) => (i === j ? [590, 350] : home[k]))) / whole);
  let look = [16, -18];

  const marks = svg.querySelector('.uclar');
  const dots = {};
  home.forEach((p, key) => {
    if (p[1] > 1000) return; // The bottom row stays: the bird has to stand on something.
    const [dot, target] = [document.createElementNS(names, 'circle'), document.createElementNS(names, 'circle')];
    dot.setAttribute('class', key === 16 ? 'nokta ornek' : 'nokta');
    dot.setAttribute('r', 13);
    target.setAttribute('class', 'hedef');
    target.setAttribute('r', 46);
    target.dataset.key = key;
    marks.append(dot, target);
    dots[key] = [dot, target];
  });

  function draw() {
    for (const face of faces) {
      const at = face.keys.map((k) => now[k]);
      face.node.setAttribute('points', at.map((p) => p.map((v) => v.toFixed(1)).join()).join(' '));
      // Stretched faces catch more light; a face turned inside out goes dark.
      const grown = area(...at) / face.area;
      const light = grown < 0 ? 0.42 : Math.max(0.72, Math.min(1.12, 0.86 + 0.14 * grown));
      const color = `rgb(${face.color.map((v) => Math.min(255, Math.round(v * light))).join()})`;
      face.node.setAttribute('fill', color);
      face.node.setAttribute('stroke', color);
    }
    const x = share.reduce((sum, w, i) => sum + w * now[inside[i]][0], 0);
    const y = share.reduce((sum, w, i) => sum + w * now[inside[i]][1], 0);
    pupil.setAttribute('cx', x);
    pupil.setAttribute('cy', y);
    glint.setAttribute('cx', x + look[0]);
    glint.setAttribute('cy', y + look[1]);
    for (const key in dots) {
      for (const mark of dots[key]) {
        mark.setAttribute('cx', now[key][0]);
        mark.setAttribute('cy', now[key][1]);
      }
    }
  }

  const [hint, back] = document.querySelectorAll('.tut .kusta');
  const changed = () => {
    dots[16][0].classList.remove('ornek');
    hint.hidden = true;
    back.hidden = false;
  };
  const move = (key, x, y) => {
    now[key] = [Math.max(-60, Math.min(1500, x)), Math.max(20, Math.min(980, y))];
    changed();
    draw();
  };
  const place = (event) => {
    const p = new DOMPoint(event.clientX, event.clientY).matrixTransform(svg.getScreenCTM().inverse());
    return [p.x, p.y];
  };
  let held = null;
  marks.addEventListener('pointerdown', (event) => {
    const key = event.target.dataset.key;
    if (key === undefined) return;
    event.preventDefault();
    const [x, y] = place(event);
    held = { key, by: [now[key][0] - x, now[key][1] - y] };
    marks.setPointerCapture(event.pointerId);
    svg.classList.add('cekiliyor');
    dots[key][0].classList.add('secili');
  });
  // A finger on a corner pulls the corner; anywhere else it scrolls the page.
  marks.addEventListener('touchstart', (event) => event.preventDefault(), { passive: false });
  marks.addEventListener('pointermove', (event) => {
    if (!held) return;
    const [x, y] = place(event);
    move(held.key, x + held.by[0], y + held.by[1]);
  });
  const drop = () => {
    if (!held) return;
    svg.classList.remove('cekiliyor');
    dots[held.key][0].classList.remove('secili');
    held = null;
  };
  for (const name of ['pointerup', 'pointercancel']) marks.addEventListener(name, drop);
  svg.addEventListener('keydown', (event) => {
    const way = { ArrowLeft: [-24, 0], ArrowRight: [24, 0], ArrowUp: [0, -24], ArrowDown: [0, 24] }[event.key];
    if (!way) return;
    event.preventDefault();
    move(16, now[16][0] + way[0], now[16][1] + way[1]);
  });
  back.addEventListener('click', () => {
    const from = now.map((p) => [...p]);
    const start = performance.now();
    const step = (time) => {
      const t = calm ? 1 : Math.min(1, Math.max(0, time - start) / 650);
      // Goes a little past its place and settles.
      const s = t === 1 ? 1 : 1 - Math.exp(-6 * t) * Math.cos(9 * t);
      now.forEach((p, i) => (now[i] = p.map((_, a) => from[i][a] + (home[i][a] - from[i][a]) * s)));
      draw();
      if (t < 1) requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
    back.hidden = true;
    hint.hidden = false;
    svg.focus({ preventScroll: true });
  });
  draw();

  // The wall behind: the banner's triangles, a little brighter where the pointer is.
  const fields = [...document.querySelectorAll('.zemin')].map((canvas) => ({ canvas, light: null, goal: null }));
  const random = (n) => { const v = Math.sin(n * 127.1 + 11.7) * 43758.5453; return v - Math.floor(v); };
  const [near, far] = [[0x2f, 0x6d, 0x62], [0x11, 0x34, 0x3a]];
  function paint(field) {
    const { canvas, light } = field;
    const [w, h] = [canvas.clientWidth, canvas.clientHeight];
    const scale = Math.min(devicePixelRatio, 2);
    canvas.width = Math.round(w * scale);
    canvas.height = Math.round(h * scale);
    const c = canvas.getContext('2d');
    c.scale(scale, scale);
    c.lineWidth = 1;
    const cell = Math.max(110, Math.min(190, w / 9));
    const [cols, rows] = [Math.ceil(w / cell) + 2, Math.ceil(h / cell) + 2];
    const at = (x, y) => [(x - 0.6 + (random(x * 31 + y * 57) - 0.5) * 0.85) * cell, (y - 0.6 + (random(x * 73 + y * 19 + 5) - 0.5) * 0.85) * cell];
    for (let y = 0; y < rows; y += 1) {
      for (let x = 0; x < cols; x += 1) {
        const [a, b, d, e] = [at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)];
        const cut = random(x * 11 + y * 3) > 0.5;
        (cut ? [[a, b, e], [a, e, d]] : [[a, b, d], [b, e, d]]).forEach((tri, i) => {
          const mx = (tri[0][0] + tri[1][0] + tri[2][0]) / 3;
          const my = (tri[0][1] + tri[1][1] + tri[2][1]) / 3;
          const down = Math.max(0, Math.min(1, 0.55 * (mx / w) + 0.6 * (my / h)));
          let shade = 1 + (random(x * 17 + y * 41 + i * 7) - 0.5) * 0.2;
          if (light) shade += 0.42 * Math.exp(-(((mx - light[0]) ** 2 + (my - light[1]) ** 2) / (2 * 190 ** 2)));
          c.fillStyle = c.strokeStyle = `rgb(${near.map((v, k) => Math.round((v + (far[k] - v) * down) * shade)).join()})`;
          c.beginPath();
          tri.forEach((p) => c.lineTo(...p));
          c.closePath();
          c.fill();
          c.stroke();
        });
      }
    }
  }
  fields.forEach(paint);
  addEventListener('resize', () => fields.forEach(paint));

  if (!calm && matchMedia('(hover: hover)').matches) {
    let waiting = 0;
    const follow = () => {
      waiting = 0;
      for (const field of fields) {
        if (!field.goal) continue;
        field.light ??= field.goal;
        field.light = field.light.map((v, i) => v + (field.goal[i] - v) * 0.14);
        paint(field);
        if (Math.hypot(field.goal[0] - field.light[0], field.goal[1] - field.light[1]) > 1) waiting ||= requestAnimationFrame(follow);
        else field.goal = null;
      }
    };
    addEventListener('pointermove', (event) => {
      for (const field of fields) {
        const box = field.canvas.getBoundingClientRect();
        if (event.clientY < box.top || event.clientY > box.bottom) continue;
        field.goal = [event.clientX - box.left, event.clientY - box.top];
        waiting ||= requestAnimationFrame(follow);
      }
      if (svg.getBoundingClientRect().bottom < 0) return;
      const [x, y] = place(event);
      const [dx, dy] = [x - pupil.cx.baseVal.value, y - pupil.cy.baseVal.value];
      const length = Math.hypot(dx, dy) || 1;
      const reach = Math.min(24, length / 6);
      look = [(dx / length) * reach, (dy / length) * reach];
      if (!held) draw();
    }, { passive: true });
  }

  const broken = document.querySelector('.kirik');
  broken.addEventListener('click', () => broken.classList.toggle('tamam'));
})();
