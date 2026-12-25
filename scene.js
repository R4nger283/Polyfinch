// Models made in Polyfinch, drawn with plain WebGL in the bird's colours. Drag to turn.
(() => {
  const canvas = document.querySelector('#sahne');
  const hero = canvas.parentElement;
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
    gl.linkProgram(p);
    return p;
  };
  const uniform = (p, name) => gl.getUniformLocation(p, name);
  // `flat` presses the model onto the ground along the light: that is its shadow.
  const solid = program(
    `attribute vec3 position, normal; uniform mat4 view; uniform float size, flat_; varying vec3 n;
     void main() { vec3 p = position * size; p.xy += vec2(.62, .22) * p.z * flat_; p.z *= 1. - flat_;
       p.z += flat_ * .002; n = normal; gl_Position = view * vec4(p, 1.); }`,
    `uniform float flat_; varying vec3 n;
     void main() { if (flat_ > .5) { gl_FragColor = vec4(.02, .08, .09, .5); return; }
       vec3 m = normalize(n); float key = max(dot(m, normalize(vec3(-.62, -.22, 1.))), 0.);
       float sky = .5 + .5 * m.z; float back = max(dot(m, normalize(vec3(.8, -.6, .1))), 0.);
       // Belly where the light falls, wing where it does not, a little of the crown from behind.
       vec3 c = mix(vec3(.07, .36, .37), vec3(.99, .935, .84), smoothstep(.02, .95, .30 * sky + .82 * key));
       c += vec3(.36, .66, .55) * back * back * .3;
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

  const models = {};
  let shown = null;
  let grown = 1;
  // Files that work from a folder on the disk too: a script, not a request.
  window.polyfinchModel = (id, text) => {
    const bytes = Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
    const buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, bytes, gl.STATIC_DRAW);
    models[id] = { buffer, count: bytes.length / 12 };
    if (wanted === id) appear(id);
  };
  let wanted = '';
  const appear = (id) => {
    shown = models[id];
    grown = calm ? 1 : 0;
    hero.classList.add('hazir');
    draw();
  };
  const choose = (id) => {
    wanted = id;
    for (const button of document.querySelectorAll('[data-model]')) {
      button.setAttribute('aria-pressed', String(button.dataset.model === id));
    }
    if (models[id]) return appear(id);
    const script = document.createElement('script');
    script.src = `${base}models/${id}.js`;
    document.head.append(script);
  };

  let turn = -0.62;
  let lift = 0.36;
  let speed = calm ? 0 : 0.0022;
  let waiting = 0;
  let last = 0;
  const draw = () => { waiting ||= requestAnimationFrame(frame); };

  function camera(width, height) {
    const narrow = width < 900;
    const tall = narrow ? 400 : Math.min(height, 860);
        const [ct, st, cl, sl] = [Math.cos(turn), Math.sin(turn), Math.cos(lift), Math.sin(lift)];
    const right = [ct, st, 0];
    const forward = [-st * cl, ct * cl, -sl];
    const up = [-st * sl, ct * sl, cl];
    const far = 4.3;
    const middle = [0, 0, 0.42];
    const eye = middle.map((v, i) => v - forward[i] * far);
    const dot = (a) => -(a[0] * eye[0] + a[1] * eye[1] + a[2] * eye[2]);
    const ratio = height / width;
    const focal = Math.min(4.7 * (tall / height), 5.7 / ratio);
    // The words are on the left (or above, on a phone), so the model goes to the other side.
    const [sx, sy] = narrow ? [0, 1 - (2 * (height - 56 - 210)) / height] : [0.36, 0.04];
    const [n, f] = [0.1, 40];
    const [a, b] = [(f + n) / (f - n), (-2 * f * n) / (f - n)];
    const row = (i) => [right[i] * focal * ratio + forward[i] * sx, up[i] * focal + forward[i] * sy, forward[i] * a, forward[i]];
    const d = dot(forward);
    return new Float32Array([
      ...row(0), ...row(1), ...row(2),
      dot(right) * focal * ratio + d * sx, dot(up) * focal + d * sy, d * a + b, d,
    ]);
  }

  function frame(now) {
    waiting = 0;
    const step = Math.min(now - last, 40) / 16.7;
    last = now;
    const scale = Math.min(devicePixelRatio, 2);
    const [width, height] = [canvas.clientWidth, canvas.clientHeight];
    if (canvas.width !== Math.round(width * scale) || canvas.height !== Math.round(height * scale)) {
      canvas.width = Math.round(width * scale);
      canvas.height = Math.round(height * scale);
    }
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.clearColor(...ground, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
    gl.enable(gl.DEPTH_TEST);
    const view = camera(width, height);
    gl.useProgram(lines);
    gl.uniformMatrix4fv(uniform(lines, 'view'), false, view);
    gl.uniform3fv(uniform(lines, 'ground'), ground);
    gl.bindBuffer(gl.ARRAY_BUFFER, matBuffer);
    gl.enableVertexAttribArray(0);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 24, 0);
    gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 24, 12);
    gl.drawArrays(gl.LINES, 0, mat.length / 6);
    if (shown) {
      grown = Math.min(1, grown + 0.045 * step);
      const size = 1 - (1 - grown) ** 3;
      gl.useProgram(solid);
      gl.uniformMatrix4fv(uniform(solid, 'view'), false, view);
      gl.uniform1f(uniform(solid, 'size'), size);
      gl.bindBuffer(gl.ARRAY_BUFFER, shown.buffer);
      gl.vertexAttribPointer(0, 3, gl.SHORT, true, 12, 0);
      gl.vertexAttribPointer(1, 3, gl.BYTE, true, 12, 8);
      gl.uniform1f(uniform(solid, 'flat_'), 1);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
      gl.enable(gl.STENCIL_TEST);
      gl.stencilFunc(gl.EQUAL, 0, 255);
      gl.stencilOp(gl.KEEP, gl.KEEP, gl.INCR);
      gl.depthMask(false);
      gl.drawArrays(gl.TRIANGLES, 0, shown.count);
      gl.depthMask(true);
      gl.disable(gl.STENCIL_TEST);
      gl.disable(gl.BLEND);
      gl.uniform1f(uniform(solid, 'flat_'), 0);
      gl.drawArrays(gl.TRIANGLES, 0, shown.count);
    }
    turn += speed * step;
    if ((speed !== 0 && seen) || grown < 1) draw();
  }

  let seen = true;
  new IntersectionObserver(([entry]) => {
    seen = entry.isIntersecting;
    if (seen) draw();
  }).observe(canvas);
  let held = null;
  canvas.addEventListener('pointerdown', (event) => {
    held = [event.clientX, event.clientY];
    speed = 0;
    canvas.setPointerCapture(event.pointerId);
    hero.classList.add('tutuldu');
  });
  canvas.addEventListener('pointermove', (event) => {
    if (!held) return;
    turn -= (event.clientX - held[0]) * 0.008;
    lift = Math.max(0.04, Math.min(1.45, lift + (event.clientY - held[1]) * 0.006));
    held = [event.clientX, event.clientY];
    draw();
  });
  for (const name of ['pointerup', 'pointercancel']) canvas.addEventListener(name, () => (held = null));
  canvas.addEventListener('keydown', (event) => {
    const way = { ArrowLeft: [0.12, 0], ArrowRight: [-0.12, 0], ArrowUp: [0, 0.08], ArrowDown: [0, -0.08] }[event.key];
    if (!way) return;
    event.preventDefault();
    speed = 0;
    turn += way[0];
    lift = Math.max(0.04, Math.min(1.45, lift + way[1]));
    draw();
  });
  for (const button of document.querySelectorAll('[data-model]')) {
    button.addEventListener('click', () => choose(button.dataset.model));
  }
  addEventListener('resize', draw);
  // The first model is fetched when the reader gets near it.
  const near = new IntersectionObserver(([entry]) => {
    if (!entry.isIntersecting) return;
    near.disconnect();
    if (!wanted) choose('rocket');
  }, { rootMargin: '900px' });
  near.observe(canvas);
})();
