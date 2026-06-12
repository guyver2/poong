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
  let stateRecvTime = performance.now();
  let predictedSelfT = null;
  let lastFrameTime = performance.now();
  let inputInterval = null;
  let stateTimeout = null;
  let reconnectTimer = null;
  let connecting = false;
  const keys = { left: false, right: false };
  const touch = { left: false, right: false };
  const mobileQuery = window.matchMedia('(max-width: 700px)');
  const MAX_PLAYERS = 32;
  // Mirror of server-side config (src/config.rs) used for client-side prediction.
  const TICK_MS = 16;
  const NETWORK_EVERY = 2;
  const NET_INTERVAL_MS = TICK_MS * NETWORK_EVERY;
  const PADDLE_SPEED = 0.013;
  const PADDLE_HALF_FRAC = 0.125;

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
    // On mobile, reserve the lower part of the screen for thumbs so the arena
    // (and the player's paddle) sits higher up and stays visible above them.
    const isMobile = mobileQuery.matches;
    const marginSide = 0.04;
    const marginTop = isMobile ? 0.04 : 0.06;
    const marginBottom = isMobile ? 0.42 : 0.08;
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
    const left = keys.left || touch.left;
    const right = keys.right || touch.right;
    const raw = left && !right ? -1 : right && !left ? 1 : 0;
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

  // Touch / pointer controls: hold the left or right half of the arena to steer.
  const activePointers = new Map();

  function sideForClientX(clientX) {
    const rect = canvas.getBoundingClientRect();
    return clientX < rect.left + rect.width / 2 ? 'left' : 'right';
  }

  function refreshTouchState() {
    let left = false;
    let right = false;
    for (const side of activePointers.values()) {
      if (side === 'left') left = true;
      else right = true;
    }
    touch.left = left;
    touch.right = right;
    updateInput();
  }

  function onPointerDown(e) {
    if (!mobileQuery.matches) return;
    e.preventDefault();
    try {
      canvas.setPointerCapture(e.pointerId);
    } catch (_) {}
    activePointers.set(e.pointerId, sideForClientX(e.clientX));
    refreshTouchState();
  }

  function onPointerMove(e) {
    if (!activePointers.has(e.pointerId)) return;
    const side = sideForClientX(e.clientX);
    if (activePointers.get(e.pointerId) !== side) {
      activePointers.set(e.pointerId, side);
      refreshTouchState();
    }
  }

  function onPointerUp(e) {
    if (activePointers.delete(e.pointerId)) refreshTouchState();
  }

  canvas.addEventListener('pointerdown', onPointerDown);
  canvas.addEventListener('pointermove', onPointerMove);
  canvas.addEventListener('pointerup', onPointerUp);
  canvas.addEventListener('pointercancel', onPointerUp);

  mobileQuery.addEventListener('change', () => {
    activePointers.clear();
    refreshTouchState();
    resizeCanvas();
  });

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
        stateRecvTime = performance.now();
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
    // Frame delta drives local paddle prediction; cap it so a backgrounded tab
    // (large gap) doesn't fling the paddle on resume.
    const frameDtMs = Math.min(50, now - lastFrameTime);
    lastFrameTime = now;
    // Time-based factor for interpolating remote entities between the two most
    // recent snapshots (snapshots arrive every NET_INTERVAL_MS).
    const alpha = Math.min(1, Math.max(0, (now - stateRecvTime) / NET_INTERVAL_MS));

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

    // Client-side prediction for the local paddle: advance it locally by the
    // input we're sending so it responds instantly, then gently reconcile to the
    // authoritative server position to correct any drift.
    const halfFrac = lastState.paddle_half_frac ?? PADDLE_HALF_FRAC;
    const minT = halfFrac;
    const maxT = 1 - halfFrac;
    const selfPad = (lastState.paddles || []).find((p) => sameId(p.player_id, playerId));
    const selfPlayer = (lastState.players || []).find((p) => sameId(p.id, playerId));
    if (selfPad && selfPlayer) {
      const se0 = verts[selfPlayer.edge];
      const se1 = verts[(selfPlayer.edge + 1) % sides];
      const sLen = Math.hypot(se1[0] - se0[0], se1[1] - se0[1]) || 1;
      const serverT = selfPad.t;
      if (predictedSelfT === null || Math.abs(predictedSelfT - serverT) > 0.34) {
        predictedSelfT = serverT;
      } else {
        const stepPerMs = PADDLE_SPEED / sLen / TICK_MS;
        predictedSelfT += currentDir() * stepPerMs * frameDtMs;
        predictedSelfT += (serverT - predictedSelfT) * 0.15;
      }
      predictedSelfT = Math.min(maxT, Math.max(minT, predictedSelfT));
    }

    for (const pad of lastState.paddles || []) {
      const player = (lastState.players || []).find((p) => sameId(p.id, pad.player_id));
      if (!player) continue;
      const e0 = verts[player.edge];
      const e1 = verts[(player.edge + 1) % sides];
      let t = pad.t;
      if (sameId(pad.player_id, playerId) && predictedSelfT !== null) {
        t = predictedSelfT;
      } else if (prevState && prevState.tick !== lastState.tick) {
        const pp = (prevState.paddles || []).find((p) => sameId(p.player_id, pad.player_id));
        if (pp) t = lerp(pp.t, pad.t, alpha);
      }
      const px = e0[0] + (e1[0] - e0[0]) * t;
      const py = e0[1] + (e1[1] - e0[1]) * t;
      const dx = e1[0] - e0[0];
      const dy = e1[1] - e0[1];
      const len = Math.hypot(dx, dy) || 1;
      const nx = -dy / len;
      const ny = dx / len;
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
        const pb = (prevState.balls || []).find((b) => sameId(b.id, ball.id));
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
