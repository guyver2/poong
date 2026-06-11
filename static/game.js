(() => {
  'use strict';

  const canvas = document.getElementById('game-canvas');
  const ctx = canvas.getContext('2d');
  const playerNameEl = document.getElementById('player-name');
  const playerCountEl = document.getElementById('player-count');
  const identityDot = document.getElementById('identity-dot');
  const connectionDot = document.getElementById('connection-dot');
  const joinError = document.getElementById('join-error');
  const contextPanel = document.getElementById('context-panel');
  const contextToggle = document.getElementById('context-toggle');
  const sheetBackdrop = document.getElementById('sheet-backdrop');
  const scoreboardEl = document.getElementById('scoreboard');
  const activityFeedEl = document.getElementById('activity-feed');

  let playerId = sessionStorage.getItem('poong_player_id');
  let selfEdge = 0;
  let heldDir = 0;
  let ws = null;
  let lastState = null;
  let prevState = null;
  let lastFrameTime = performance.now();
  let inputInterval = null;
  let stateTimeout = null;
  let reconnectTimer = null;
  let connecting = false;
  const keys = { left: false, right: false };
  const MAX_PLAYERS = 32;

  canvas.setAttribute('tabindex', '0');

  function updatePlayerCount(state) {
    if (!playerCountEl || !state?.players) return;
    playerCountEl.textContent = `${state.players.length}/${MAX_PLAYERS}`;
  }

  function escapeHtml(text) {
    return String(text)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  function formatScore(score) {
    return score > 0 ? `+${score}` : String(score);
  }

  function renderLeaderboard(state) {
    if (!scoreboardEl) return;
    const players = [...(state.players || [])].sort(
      (a, b) => b.score - a.score || a.name.localeCompare(b.name),
    );
    if (!players.length) {
      scoreboardEl.innerHTML = '<div class="score-empty">No players yet</div>';
      return;
    }
    scoreboardEl.innerHTML = players
      .map((player, index) => {
        const rankClass = index === 0 ? ' score-row--first' : '';
        return `<div class="score-row${rankClass}"><span class="score-dot" style="background:${escapeHtml(player.color)}"></span><span class="score-name">${escapeHtml(player.name)}</span><span class="score-val${player.score < 0 ? ' score-val-negative' : ''}">${formatScore(player.score)}</span></div>`;
      })
      .join('');
  }

  function renderScoreLog(state) {
    if (!activityFeedEl) return;
    const events = state.score_log || [];
    if (!events.length) {
      activityFeedEl.innerHTML = '<div class="activity-empty">No goals yet</div>';
      return;
    }
    activityFeedEl.innerHTML = [...events]
      .reverse()
      .map(
        (event) =>
          `<div class="activity-row log-row"><span class="log-player" style="color:${escapeHtml(event.scorer_color)}">${escapeHtml(event.scorer_name)}</span><span class="log-delta log-delta--plus">+1</span><span class="log-sep">/</span><span class="log-player" style="color:${escapeHtml(event.defender_color)}">${escapeHtml(event.defender_name)}</span><span class="log-delta log-delta--minus">−1</span></div>`,
      )
      .join('');
  }

  function updateSidePanel(state) {
    updatePlayerCount(state);
    renderLeaderboard(state);
    renderScoreLog(state);
  }

  function resizeCanvas() {
    const wrap = canvas.parentElement;
    const pad = 16;
    const w = Math.max(240, wrap.clientWidth - pad);
    const h = Math.max(240, wrap.clientHeight - pad);
    canvas.width = w;
    canvas.height = h;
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

  function showError(msg) {
    joinError.hidden = false;
    joinError.textContent = msg;
    connectionDot.classList.add('error');
  }

  function clearError() {
    joinError.hidden = true;
    joinError.textContent = '';
    connectionDot.classList.remove('error');
  }

  async function join() {
    const res = await fetch('/join', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ player_id: playerId || null }),
    });
    if (!res.ok) {
      let msg = 'Could not join';
      try {
        const err = await res.json();
        msg = err.error || msg;
      } catch (_) {}
      showError(msg);
      return null;
    }
    const data = await res.json();
    playerId = data.player_id;
    sessionStorage.setItem('poong_player_id', playerId);
    playerNameEl.textContent = data.name;
    identityDot.style.background = data.color;
    selfEdge = data.edge;
    clearError();
    return data;
  }

  function resetStateTimer() {
    if (stateTimeout) clearTimeout(stateTimeout);
    stateTimeout = setTimeout(() => {
      if (!lastState || !lastState.vertices || lastState.vertices.length === 0) {
        scheduleReconnect(true);
      }
    }, 4000);
  }

  function polygonLocalBounds(verts, rot) {
    const cos = Math.cos(rot);
    const sin = Math.sin(rot);
    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    for (const [x, y] of verts) {
      const lx = cos * x + sin * y;
      const ly = sin * x - cos * y;
      minX = Math.min(minX, lx);
      maxX = Math.max(maxX, lx);
      minY = Math.min(minY, ly);
      maxY = Math.max(maxY, ly);
    }
    return { minX, maxX, minY, maxY, width: maxX - minX, height: maxY - minY };
  }

  // POV camera: rotate the shared world so this player's edge is horizontal at the
  // bottom of the screen and the arena interior is above (canvas Y-down coords).
  function buildCamera(state, edge, w, h) {
    const verts = state.vertices;
    const n = verts.length;
    const v0 = verts[edge];
    const v1 = verts[(edge + 1) % n];

    const tx = v1[0] - v0[0];
    const ty = v1[1] - v0[1];
    const mx = (v0[0] + v1[0]) / 2;
    const my = (v0[1] + v1[1]) / 2;

    const inLen = Math.hypot(mx, my) || 1;
    const inx = -mx / inLen;
    const iny = -my / inLen;

    // Align edge tangent with +X after scale(scale, -scale).
    let rot = Math.atan2(ty, tx);
    const inwardScreenY = Math.sin(rot) * inx - Math.cos(rot) * iny;
    if (inwardScreenY > 0) rot += Math.PI;

    const bounds = polygonLocalBounds(verts, rot);
    const marginSide = 0.04;
    const marginTop = 0.06;
    const marginBottom = 0.08;
    const availW = w * (1 - 2 * marginSide);
    const availH = h * (1 - marginTop - marginBottom);
    const scale = Math.min(availW / bounds.width, availH / bounds.height);

    const cos = Math.cos(rot);
    const sin = Math.sin(rot);
    const centerX = (bounds.minX + bounds.maxX) / 2;

    const originX = w / 2 - scale * centerX;
    const originY = h * (1 - marginBottom) - scale * bounds.maxY;
    const tangentScreenX = scale * (cos * tx + sin * ty);
    const inputFlip = tangentScreenX >= 0 ? 1 : -1;

    return { rot, scale, originX, originY, inputFlip };
  }

  function currentDir() {
    const raw = keys.left && !keys.right ? -1 : keys.right && !keys.left ? 1 : 0;
    if (!raw || !lastState) return raw;
    const cam = buildCamera(lastState, selfEdge, canvas.width, canvas.height);
    return raw * cam.inputFlip;
  }

  function sendInput(dir) {
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: 'input', dir }));
    }
  }

  function startInputLoop() {
    if (inputInterval) return;
    inputInterval = setInterval(() => {
      const dir = currentDir();
      if (dir !== 0) sendInput(dir);
    }, 50);
  }

  function stopInputLoop() {
    if (inputInterval) {
      clearInterval(inputInterval);
      inputInterval = null;
    }
  }

  function updateInput() {
    const dir = currentDir();
    if (dir !== heldDir) {
      heldDir = dir;
      sendInput(dir);
    }
    if (dir !== 0) startInputLoop();
    else stopInputLoop();
  }

  function onKeyDown(e) {
    if (e.key === 'ArrowLeft' || e.key === 'a' || e.key === 'A') {
      e.preventDefault();
      keys.left = true;
      updateInput();
    }
    if (e.key === 'ArrowRight' || e.key === 'd' || e.key === 'D') {
      e.preventDefault();
      keys.right = true;
      updateInput();
    }
  }

  function onKeyUp(e) {
    if (e.key === 'ArrowLeft' || e.key === 'a' || e.key === 'A') {
      keys.left = false;
      updateInput();
    }
    if (e.key === 'ArrowRight' || e.key === 'd' || e.key === 'D') {
      keys.right = false;
      updateInput();
    }
  }

  window.addEventListener('keydown', onKeyDown);
  window.addEventListener('keyup', onKeyUp);

  function closeWs() {
    if (ws) {
      ws.onclose = null;
      ws.onerror = null;
      ws.onmessage = null;
      ws.close();
      ws = null;
    }
  }

  async function connectWs() {
    if (!playerId) return;
    closeWs();

    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    ws = new WebSocket(`${proto}://${location.host}/ws?player_id=${playerId}`);
    ws.onopen = () => {
      connectionDot.classList.add('connected');
      connectionDot.title = 'Connected';
      sendInput(heldDir);
      resetStateTimer();
    };
    ws.onclose = () => {
      connectionDot.classList.remove('connected');
      connectionDot.title = 'Reconnecting…';
      scheduleReconnect(false);
    };
    ws.onerror = () => {
      connectionDot.classList.add('error');
    };
    ws.onmessage = (ev) => {
      try {
        prevState = lastState;
        lastState = JSON.parse(ev.data);
        if (lastState.self_edge !== undefined) selfEdge = lastState.self_edge;
        updateSidePanel(lastState);
        clearError();
        resetStateTimer();
      } catch (_) {}
    };
  }

  function scheduleReconnect(forceRejoin) {
    if (reconnectTimer) return;
    reconnectTimer = setTimeout(async () => {
      reconnectTimer = null;
      if (connecting) return;
      connecting = true;
      try {
        if (forceRejoin || !playerId) {
          await join();
        }
        await connectWs();
      } catch (e) {
        showError('Connection lost — retrying…');
        scheduleReconnect(true);
      } finally {
        connecting = false;
      }
    }, 1500);
  }

  function sameId(a, b) {
    return String(a).toLowerCase() === String(b).toLowerCase();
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

    if (!lastState || !lastState.vertices || lastState.vertices.length === 0) {
      ctx.fillStyle = '#7a82a8';
      ctx.font = '16px monospace';
      ctx.textAlign = 'center';
      ctx.fillText('Connecting…', w / 2, h / 2);
      return;
    }

    const sides = lastState.sides;
    const verts = lastState.vertices;
    const cam = buildCamera(lastState, selfEdge, w, h);

    ctx.save();
    ctx.translate(cam.originX, cam.originY);
    ctx.rotate(cam.rot);
    ctx.scale(cam.scale, -cam.scale);

    ctx.beginPath();
    ctx.moveTo(verts[0][0], verts[0][1]);
    for (let i = 1; i < verts.length; i++) ctx.lineTo(verts[i][0], verts[i][1]);
    ctx.closePath();
    ctx.strokeStyle = '#2e3350';
    ctx.lineWidth = 0.025;
    ctx.stroke();
    ctx.fillStyle = 'rgba(15, 17, 23, 0.5)';
    ctx.fill();

    for (const pad of lastState.paddles || []) {
      const player = (lastState.players || []).find((p) => sameId(p.id, pad.player_id));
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
      const halfFrac = lastState.paddle_half_frac ?? 0.125;
      const hw = len * halfFrac;
      const thick = len * (lastState.paddle_thickness_frac ?? 0.03);
      ctx.fillStyle = player.color;
      ctx.beginPath();
      ctx.moveTo(px - (dx / len) * hw, py - (dy / len) * hw);
      ctx.lineTo(px + (dx / len) * hw, py + (dy / len) * hw);
      ctx.lineTo(px + (dx / len) * hw + nx * thick, py + (dy / len) * hw + ny * thick);
      ctx.lineTo(px - (dx / len) * hw + nx * thick, py - (dy / len) * hw + ny * thick);
      ctx.closePath();
      ctx.fill();
    }

    for (const ball of lastState.balls || []) {
      let bx = ball.x;
      let by = ball.y;
      if (prevState && prevState.tick !== lastState.tick) {
        const pb = (prevState.balls || []).find((b) => sameId(b.owner_id, ball.owner_id));
        if (pb) {
          bx = lerp(pb.x, ball.x, alpha);
          by = lerp(pb.y, ball.y, alpha);
        }
      }
      const owner = (lastState.players || []).find((p) => sameId(p.id, ball.owner_id));
      const ballRadius = lastState.ball_radius ?? 0.014;
      ctx.beginPath();
      ctx.arc(bx, by, ballRadius, 0, Math.PI * 2);
      ctx.fillStyle = owner ? owner.color : '#5b8dee';
      ctx.fill();
      ctx.fillStyle = '#f0f4ff';
      ctx.beginPath();
      ctx.arc(bx, by, ballRadius * 0.35, 0, Math.PI * 2);
      ctx.fill();
    }

    ctx.restore();

    ctx.fillStyle = 'rgba(91, 141, 238, 0.15)';
    ctx.fillRect(0, h - 8, w, 8);
  }

  async function init() {
    try {
      const data = await join();
      if (data) await connectWs();
    } catch (e) {
      showError('Cannot reach server');
      scheduleReconnect(true);
    }
    canvas.focus();
    draw();
  }

  init();
})();
