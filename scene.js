// The first screen: the bird, then models made in Polyfinch. They slide past behind the words.
// The bird is a drawing (bird.js); the models are drawn here with plain WebGL. Drag a model to turn it.
(() => {
  const hero = document.querySelector('#giris');
  const canvas = document.querySelector('#sahne');
  const wall = hero.querySelector('.duvar');
  const bird = hero.querySelector('.kus');
  const gl = canvas.getContext('webgl', { antialias: true, stencil: true, alpha: false });
  if (!gl) return hero.classList.add('cizilemedi');
  const base = document.currentScript?.src.replace(/scene\.js.*$/, '') ?? '';
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;

  const program = (vertex, fragment) => {
    const p = gl.createProgram();
    for (const [type, text] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
      const s = gl.createShader(type);
      gl.shaderSource(s, 'precision highp float;' + text);
      gl.compileShader(s);
      gl.attachShader(p, s);
    }
    gl.bindAttribLocation(p, 0, 'position');
    gl.bindAttribLocation(p, 1, 'normal');
    gl.bindAttribLocation(p, 2, 'redGreen');
    gl.bindAttribLocation(p, 3, 'blue');
    gl.linkProgram(p);
    return p;
  };
  const uniform = (p, name) => gl.getUniformLocation(p, name);
  // `flat` presses the model onto the ground along the light: that is its shadow.
  const solid = program(
    `attribute vec3 position, normal; attribute vec2 redGreen; attribute float blue;
     uniform mat4 view; uniform float size, flat_; varying vec3 n, color;
     void main() { vec3 p = position * size; p.xy += vec2(.62, .22) * p.z * flat_; p.z *= 1. - flat_;
       p.z += flat_ * .002; n = normal; color = vec3(redGreen, blue); gl_Position = view * vec4(p, 1.); }`,
    `uniform float flat_; varying vec3 n, color;
     void main() { if (flat_ > .5) { gl_FragColor = vec4(.02, .08, .09, .5); return; }
       vec3 m = normalize(n); float key = max(dot(m, normalize(vec3(-.62, -.22, 1.))), 0.);
       float sky = .5 + .5 * m.z; float back = max(dot(m, normalize(vec3(.8, -.6, .1))), 0.);
       // Warm where the light falls, the green of the ground where it does not.
       vec3 c = color * mix(vec3(.34, .50, .52), vec3(1.05, 1.02, .97), smoothstep(.02, .95, .30 * sky + .82 * key));
       c += (.25 + .75 * color) * vec3(.36, .66, .55) * back * back * .3;
       gl_FragColor = vec4(c, 1.); }`,
  );
  const lines = program(
    `attribute vec3 position; attribute vec3 normal; uniform mat4 view; varying vec3 c; varying vec2 g;
     void main() { c = normal; g = position.xy; gl_Position = view * vec4(position, 1.); }`,
    `varying vec3 c; varying vec2 g; uniform vec3 ground;
     void main() { gl_FragColor = vec4(mix(c, ground, smoothstep(1.2, 5.5, length(g))), 1.); }`,
  );

  const ground = [0x0f / 255, 0x32 / 255, 0x36 / 255];
  const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const mat = [];
  for (let i = -36; i <= 36; i += 1) {
    const at = i / 4;
    for (const flip of [0, 1]) {
      const color = i === 0 ? rgb(flip ? '#fb9f4d' : '#73ddbf') : rgb(i % 4 ? '#164247' : '#1f5a5c');
      // In short pieces: a line that reaches behind the camera is not drawn everywhere.
      for (let part = -9; part < 9; part += 0.5) {
        for (const end of [part, part + 0.5]) mat.push(...(flip ? [end, at, 0] : [at, end, 0]), ...color);
      }
    }
  }
  const matBuffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, matBuffer);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(mat), gl.STATIC_DRAW);

  const buttons = [...hero.querySelectorAll('[data-slide]')];
  const slides = buttons.map((button) => ({ id: button.dataset.slide, buffer: null, count: 0, turn: -0.62, lift: 0.36, asked: false }));
  // Files that work from a folder on the disk too: a script, not a request.
  window.polyfinchModel = (id, text) => {
    const bytes = Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
    const slide = slides.find((s) => s.id === id);
    slide.buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, slide.buffer);
    gl.bufferData(gl.ARRAY_BUFFER, bytes, gl.STATIC_DRAW);
    slide.count = bytes.length / 12;
    draw();
  };
  const ready = (i) => i === 0 || slides[i].buffer !== null;
  const load = (i) => {
    if (i === 0 || slides[i].asked) return;
    slides[i].asked = true;
    const script = document.createElement('script');
    script.src = `${base}models/${slides[i].id}.js?2`;
    script.onerror = () => (slides[i].asked = false);
    document.head.append(script);
  };

  // `at` runs over the slides like a number line; slide 0 comes again after the last one.
  let at = 0;
  let trip = null;
  let spin = calm ? 0 : 0.0022;
  let waiting = 0;
  let last = 0;
  const draw = () => { waiting ||= requestAnimationFrame(frame); };
  const count = slides.length;
  const wrap = (i) => ((i % count) + count) % count;
  const away = (i) => wrap(i - at + count / 2) - count / 2;
  const current = () => wrap(Math.round(trip ? trip.to : at));

  // The models stand where the bird sits, on every screen size.
  let spot = null;
  const measure = () => {
    const [box, page] = [bird.getBoundingClientRect(), wall.getBoundingClientRect()];
    const [width, height] = [page.width, page.height];
    const x = box.left - page.left + box.width * 0.51;
    const y = box.top - page.top + box.height * 0.49;
    spot = { width, height, sx: (2 * x) / width - 1, sy: 1 - (2 * y) / height, focal: (4.7 * Math.min(box.height * 1.46, box.width * 1.34)) / height };
  };

  function camera({ turn, lift }) {
    const { width, height, sx, sy, focal } = spot;
    const [ct, st, cl, sl] = [Math.cos(turn), Math.sin(turn), Math.cos(lift), Math.sin(lift)];
    const right = [ct, st, 0];
    const forward = [-st * cl, ct * cl, -sl];
    const up = [-st * sl, ct * sl, cl];
    const middle = [0, 0, 0.42];
    const eye = middle.map((v, i) => v - forward[i] * 4.3);
    const dot = (a) => -(a[0] * eye[0] + a[1] * eye[1] + a[2] * eye[2]);
    const ratio = height / width;
    const [n, f] = [0.1, 40];
    const [a, b] = [(f + n) / (f - n), (-2 * f * n) / (f - n)];
    const row = (i) => [right[i] * focal * ratio + forward[i] * sx, up[i] * focal + forward[i] * sy, forward[i] * a, forward[i]];
    const d = dot(forward);
    return new Float32Array([
      ...row(0), ...row(1), ...row(2),
      dot(right) * focal * ratio + d * sx, dot(up) * focal + d * sy, d * a + b, d,
    ]);
  }

  function paint(slide) {
    const view = camera(slide);
    gl.useProgram(lines);
    gl.uniformMatrix4fv(uniform(lines, 'view'), false, view);
    gl.uniform3fv(uniform(lines, 'ground'), ground);
    gl.bindBuffer(gl.ARRAY_BUFFER, matBuffer);
    gl.enableVertexAttribArray(0);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 24, 0);
    gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 24, 12);
    gl.drawArrays(gl.LINES, 0, mat.length / 6);
    if (!slide.buffer) return;
    gl.useProgram(solid);
    gl.uniformMatrix4fv(uniform(solid, 'view'), false, view);
    gl.uniform1f(uniform(solid, 'size'), 1);
    gl.bindBuffer(gl.ARRAY_BUFFER, slide.buffer);
    gl.vertexAttribPointer(0, 3, gl.SHORT, true, 12, 0);
    gl.vertexAttribPointer(1, 3, gl.BYTE, true, 12, 8);
    gl.enableVertexAttribArray(2);
    gl.enableVertexAttribArray(3);
    gl.vertexAttribPointer(2, 2, gl.UNSIGNED_BYTE, true, 12, 6);
    gl.vertexAttribPointer(3, 1, gl.UNSIGNED_BYTE, true, 12, 11);
    gl.uniform1f(uniform(solid, 'flat_'), 1);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    gl.enable(gl.STENCIL_TEST);
    gl.stencilFunc(gl.EQUAL, 0, 255);
    gl.stencilOp(gl.KEEP, gl.KEEP, gl.INCR);
    gl.depthMask(false);
    gl.drawArrays(gl.TRIANGLES, 0, slide.count);
    gl.depthMask(true);
    gl.disable(gl.STENCIL_TEST);
    gl.disable(gl.BLEND);
    gl.uniform1f(uniform(solid, 'flat_'), 0);
    gl.drawArrays(gl.TRIANGLES, 0, slide.count);
    gl.disableVertexAttribArray(2);
    gl.disableVertexAttribArray(3);
  }

  function frame(now) {
    waiting = 0;
    const step = Math.min(now - last, 40) / 16.7;
    last = now;
    if (trip) {
      trip.start ??= now;
      const t = calm ? 1 : Math.min(1, (now - trip.start) / 950);
      at = trip.from + (trip.to - trip.from) * (t < 0.5 ? 4 * t ** 3 : 1 - (2 - 2 * t) ** 3 / 2);
      if (t === 1) {
        at = wrap(trip.to);
        trip = null;
        hero.classList.remove('geciyor');
        rest();
      }
    }
    const shift = away(0);
    wall.style.visibility = Math.abs(shift) >= 1 ? 'hidden' : '';
    wall.style.transform = shift === 0 ? 'none' : `translateX(${shift * 100}%)`;
    if (shift !== 0) {
      const scale = Math.min(devicePixelRatio, 2);
      const [w, h] = [Math.round(spot.width * scale), Math.round(spot.height * scale)];
      if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
      gl.disable(gl.SCISSOR_TEST);
      gl.clearColor(...ground, 1);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
      gl.enable(gl.DEPTH_TEST);
      gl.enable(gl.SCISSOR_TEST);
      slides.forEach((slide, i) => {
        const x = Math.round(away(i) * w);
        if (i === 0 || Math.abs(x) >= w) return;
        gl.viewport(x, 0, w, h);
        gl.scissor(Math.max(0, x), 0, w - Math.abs(x), h);
        paint(slide);
        slide.turn += spin * step;
      });
    }
    if (seen && (trip || (shift !== 0 && spin !== 0))) draw();
  }

  // Every three seconds the next one. It waits while somebody is busy with the bird or a model.
  let timer = 0;
  let stopped = calm;
  let busyUntil = 0;
  let seen = true;
  let held = null;
  const rest = (wait = 3000) => {
    clearTimeout(timer);
    const next = wrap(current() + 1);
    load(next);
    if (stopped) return;
    timer = setTimeout(() => {
      const left = busyUntil - performance.now();
      if (held || left > 0) return rest(Math.max(400, left));
      if (!seen || document.hidden || !ready(next)) return rest(500);
      go(next, 1);
    }, wait);
  };
  const busy = (time) => (busyUntil = Math.max(busyUntil, performance.now() + time));
  function go(i, way) {
    const from = at;
    let far = wrap(i - from);
    if (!way && far > count / 2) far -= count;
    if (Math.abs(far) < 0.001) return;
    clearTimeout(timer);
    if (i !== 0) Object.assign(slides[i], { turn: -0.62, lift: 0.36 });
    spin = calm ? 0 : 0.0022;
    trip = { from, to: from + far, start: null };
    hero.classList.toggle('kaydi', i !== 0);
    hero.classList.add('geciyor');
    wall.inert = i !== 0;
    canvas.tabIndex = i === 0 ? -1 : 0;
    buttons.forEach((button, k) => button.setAttribute('aria-pressed', String(k === i)));
    draw();
  }
  buttons.forEach((button, i) => button.addEventListener('click', () => {
    load(i);
    busy(9000);
    go(i);
  }));
  const pause = hero.querySelector('.dur');
  const mark = () => hero.classList.toggle('durdu', stopped);
  pause.addEventListener('click', () => {
    stopped = !stopped;
    busyUntil = 0;
    const other = pause.dataset.other;
    pause.dataset.other = pause.title;
    pause.title = other;
    pause.setAttribute('aria-label', other);
    mark();
    rest(600);
  });
  if (stopped) {
    [pause.title, pause.dataset.other] = [pause.dataset.other, pause.title];
    pause.setAttribute('aria-label', pause.title);
  }
  mark();

  bird.addEventListener('pointermove', (event) => busy(event.buttons || event.target.dataset.key ? 9000 : 0));
  bird.addEventListener('pointerdown', () => busy(9000));
  bird.addEventListener('keydown', () => busy(9000));
  canvas.addEventListener('pointerdown', (event) => {
    if (current() === 0) return;
    held = [event.clientX, event.clientY];
    spin = 0;
    canvas.setPointerCapture(event.pointerId);
  });
  const turnBy = (x, y) => {
    const slide = slides[current()];
    slide.turn += x;
    slide.lift = Math.max(0.04, Math.min(1.45, slide.lift + y));
    busy(9000);
    draw();
  };
  canvas.addEventListener('pointermove', (event) => {
    if (!held) return;
    turnBy((held[0] - event.clientX) * 0.008, (event.clientY - held[1]) * 0.006);
    held = [event.clientX, event.clientY];
  });
  for (const name of ['pointerup', 'pointercancel']) canvas.addEventListener(name, () => (held = null));
  canvas.addEventListener('keydown', (event) => {
    const way = { ArrowLeft: [0.12, 0], ArrowRight: [-0.12, 0], ArrowUp: [0, 0.08], ArrowDown: [0, -0.08] }[event.key];
    if (!way) return;
    event.preventDefault();
    spin = 0;
    turnBy(...way);
  });
  new IntersectionObserver(([entry]) => {
    seen = entry.intersectionRatio > 0.25;
    if (seen) draw();
  }, { threshold: [0, 0.25, 0.5] }).observe(hero);
  addEventListener('resize', () => {
    measure();
    draw();
  });
  measure();
  document.fonts?.ready.then(measure);
  // A little longer the first time: the bird has to put itself together.
  addEventListener('load', () => rest(4000));
})();
