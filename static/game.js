(() => {
  'use strict';

  const canvas = document.getElementById('game-canvas');
  const ctx = canvas.getContext('2d');
  const playerNameEl = document.getElementById('player-name');
  const identityDot = document.getElementById('identity-dot');
  const connectionDot = document.getElementById('connection-dot');
  const joinError = document.getElementById('join-error');
  const contextPanel = document.getElementById('context-panel');
  const contextToggle = document.getElementById('context-toggle');
  const sheetBackdrop = document.getElementById('sheet-backdrop');

  let playerId = localStorage.getItem('poong_player_id');
  let selfEdge = 0;
  let heldDir = 0;
  let ws = null;
  let lastState = null;
  let prevState = null;
  let lastFrameTime = performance.now();
  const keys = { left: false, right: false };

  function resizeCanvas() {
    const wrap = canvas.parentElement;
    const size = Math.min(wrap.clientWidth - 32, wrap.clientHeight - 32, 900);
    canvas.width = size;
    canvas.height = size * 0.85;
  }

  window.addEventListener('resize', resizeCanvas);
  resizeCanvas();

  contextToggle.addEventListener('click', () => {
    const open = contextPanel.classList.toggle('open');
    contextToggle.setAttribute('aria-expanded', String(open));
    sheetBackdrop.hidden = !open;
    sheetBackdrop.classList.toggle('visible', open);
  });

  sheetBackdrop.addEventListener('click', () => {
    contextPanel.classList.remove('open');
    sheetBackdrop.hidden = true;
    sheetBackdrop.classList.remove('visible');
    contextToggle.setAttribute('aria-expanded', 'false');
  });

  function connectSse() {
    const es = new EventSource('/events');
    es.onopen = () => {};
    es.onerror = () => {};
    return es;
  }

  async function join() {
    const res = await fetch('/join', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ player_id: playerId || null }),
    });
    if (!res.ok) {
      const err = await res.json();
      joinError.hidden = false;
      joinError.textContent = err.error || 'Could not join';
      connectionDot.classList.add('error');
      return null;
    }
    const data = await res.json();
    playerId = data.player_id;
    localStorage.setItem('poong_player_id', playerId);
    playerNameEl.textContent = data.name;
    identityDot.style.background = data.color;
    selfEdge = data.edge;
    joinError.hidden = true;
    return data;
  }

  function sendInput(dir) {
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: 'input', dir }));
    }
  }

  function updateInput() {
    const dir = keys.left && !keys.right ? -1 : keys.right && !keys.left ? 1 : 0;
    if (dir !== heldDir) {
      heldDir = dir;
      sendInput(dir);
    }
  }

  window.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowLeft' || e.key === 'a') {
      e.preventDefault();
      keys.left = true;
      updateInput();
    }
    if (e.key === 'ArrowRight' || e.key === 'd') {
      e.preventDefault();
      keys.right = true;
      updateInput();
    }
  });

  window.addEventListener('keyup', (e) => {
    if (e.key === 'ArrowLeft' || e.key === 'a') {
      keys.left = false;
      updateInput();
    }
    if (e.key === 'ArrowRight' || e.key === 'd') {
      keys.right = false;
      updateInput();
    }
  });

  function connectWs() {
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    ws = new WebSocket(`${proto}://${location.host}/ws?player_id=${playerId}`);
    ws.onopen = () => {
      connectionDot.classList.add('connected');
      connectionDot.title = 'Connected';
    };
    ws.onclose = () => {
      connectionDot.classList.remove('connected');
      connectionDot.title = 'Reconnecting…';
      setTimeout(connectWs, 2000);
    };
    ws.onmessage = (ev) => {
      try {
        prevState = lastState;
        lastState = JSON.parse(ev.data);
        if (lastState.self_edge !== undefined) selfEdge = lastState.self_edge;
      } catch (_) {}
    };
  }

  function edgeAngle(edge, sides, vertices) {
    if (vertices && vertices.length > edge) {
      const v0 = vertices[edge];
      const v1 = vertices[(edge + 1) % sides];
      return Math.atan2((v0[1] + v1[1]) / 2, (v0[0] + v1[0]) / 2);
    }
    return -Math.PI / 2 + (2 * Math.PI * edge) / sides + Math.PI / sides;
  }

  function rotate(x, y, angle) {
    const c = Math.cos(angle);
    const s = Math.sin(angle);
    return [x * c - y * s, x * s + y * c];
  }

  function lerp(a, b, t) {
    return a + (b - a) * t;
  }

  function draw() {
    requestAnimationFrame(draw);
    const now = performance.now();
    const alpha = Math.min(1, (now - lastFrameTime) / (1000 / 30));
    lastFrameTime = now;

    const w = canvas.width;
    const h = canvas.height;
    ctx.fillStyle = '#1e2235';
    ctx.fillRect(0, 0, w, h);

    if (!lastState) {
      ctx.fillStyle = '#7a82a8';
      ctx.font = '16px monospace';
      ctx.textAlign = 'center';
      ctx.fillText('Connecting…', w / 2, h / 2);
      return;
    }

    const sides = lastState.sides;
    const rot = -(edgeAngle(selfEdge, sides, lastState.vertices) + Math.PI / 2);
    const scale = Math.min(w, h) * 0.42;

    ctx.save();
    ctx.translate(w / 2, h * 0.52);
    ctx.rotate(rot);
    ctx.scale(scale, scale);

    // Polygon outline
    const verts = lastState.vertices;
    if (verts && verts.length > 0) {
      ctx.beginPath();
      ctx.moveTo(verts[0][0], verts[0][1]);
      for (let i = 1; i < verts.length; i++) ctx.lineTo(verts[i][0], verts[i][1]);
      ctx.closePath();
      ctx.strokeStyle = '#2e3350';
      ctx.lineWidth = 0.025;
      ctx.stroke();
      ctx.fillStyle = 'rgba(15, 17, 23, 0.5)';
      ctx.fill();
    }

    // Paddles
    for (const pad of lastState.paddles || []) {
      const player = (lastState.players || []).find((p) => p.id === pad.player_id);
      if (!player) continue;
      const e0 = verts[player.edge];
      const e1 = verts[(player.edge + 1) % sides];
      const px = e0[0] + (e1[0] - e0[0]) * pad.t;
      const py = e0[1] + (e1[1] - e0[1]) * pad.t;
      const dx = e1[0] - e0[0];
      const dy = e1[1] - e0[1];
      const len = Math.hypot(dx, dy) || 1;
      const nx = -dy / len;
      const ny = dx / len;
      const hw = 0.09;
      ctx.fillStyle = player.color;
      ctx.beginPath();
      ctx.moveTo(px - (dx / len) * hw, py - (dy / len) * hw);
      ctx.lineTo(px + (dx / len) * hw, py + (dy / len) * hw);
      ctx.lineTo(px + (dx / len) * hw + nx * 0.04, py + (dy / len) * hw + ny * 0.04);
      ctx.lineTo(px - (dx / len) * hw + nx * 0.04, py - (dy / len) * hw + ny * 0.04);
      ctx.closePath();
      ctx.fill();
    }

    // Balls
    for (const ball of lastState.balls || []) {
      let bx = ball.x;
      let by = ball.y;
      if (prevState && prevState.tick !== lastState.tick) {
        const pb = (prevState.balls || []).find((b) => b.owner_id === ball.owner_id);
        if (pb) {
          bx = lerp(pb.x, ball.x, alpha);
          by = lerp(pb.y, ball.y, alpha);
        }
      }
      const owner = (lastState.players || []).find((p) => p.id === ball.owner_id);
      ctx.beginPath();
      ctx.arc(bx, by, 0.028, 0, Math.PI * 2);
      ctx.fillStyle = owner ? owner.color : '#5b8dee';
      ctx.fill();
      ctx.fillStyle = '#f0f4ff';
      ctx.beginPath();
      ctx.arc(bx, by, 0.01, 0, Math.PI * 2);
      ctx.fill();
    }

    ctx.restore();

    // Own paddle hint at bottom
    ctx.fillStyle = 'rgba(91, 141, 238, 0.15)';
    ctx.fillRect(0, h - 8, w, 8);
  }

  async function init() {
    connectSse();
    const data = await join();
    if (data) connectWs();
    draw();
  }

  init();
})();
