/* Кастомизация Discord: цвета и снег.
   Запускается до загрузки страницы (initialization_script),
   настройки приходят из Rust в константу CFG. */
(() => {
  'use strict';

  const CFG = __RC_SETTINGS__;
  const PLATFORM = '__RC_PLATFORM__';
  const IS_TOP = (() => {
    try {
      return window.top === window;
    } catch (_) {
      return false;
    }
  })();
  const STYLE_ID = 'rc-theme';
  const CUSTOM_ID = 'rc-custom';
  const CANVAS_ID = 'rc-snow';

  const BASE = {
    accent: '#5865f2',
    bgPrimary: '#313338',
    bgSecondary: '#2b2d31',
    bgTertiary: '#1e1f22',
    text: '#dbdee1',
    muted: '#949ba4',
  };

  const PRESETS = {
    discord: {
      name: 'Discord',
      accent: '#5865f2',
      bgPrimary: '#313338',
      bgSecondary: '#2b2d31',
      bgTertiary: '#1e1f22',
      text: '#dbdee1',
    },
    amoled: {
      name: 'AMOLED',
      accent: '#5865f2',
      bgPrimary: '#000000',
      bgSecondary: '#0a0a0a',
      bgTertiary: '#000000',
      text: '#f2f3f5',
    },
    midnight: {
      name: 'Полночь',
      accent: '#7289da',
      bgPrimary: '#131a2a',
      bgSecondary: '#0d1422',
      bgTertiary: '#080d17',
      text: '#dbe4ff',
    },
    nord: {
      name: 'Nord',
      accent: '#88c0d0',
      bgPrimary: '#2e3440',
      bgSecondary: '#2b303b',
      bgTertiary: '#242933',
      text: '#eceff4',
    },
    sakura: {
      name: 'Сакура',
      accent: '#f472b6',
      bgPrimary: '#2b1f2a',
      bgSecondary: '#231a22',
      bgTertiary: '#1a121a',
      text: '#ffe4f1',
    },
  };

  const GRADIENTS = {
    dawn: 'linear-gradient(135deg, #ff9a9e 0%, #fad0c4 45%, #fbc2eb 100%)',
    ocean: 'linear-gradient(135deg, #2e3192 0%, #1bffff 100%)',
    sunset: 'linear-gradient(135deg, #ff512f 0%, #dd2476 100%)',
    forest: 'linear-gradient(135deg, #134e5e 0%, #71b280 100%)',
    graphite: 'linear-gradient(135deg, #232526 0%, #414345 100%)',
  };

  const PATTERNS = {
    dots: {
      image: 'radial-gradient(rgba(255,255,255,0.16) 1.5px, transparent 1.5px)',
      size: '24px 24px',
    },
    diag: {
      image:
        'repeating-linear-gradient(45deg, rgba(255,255,255,0.10) 0 2px, transparent 2px 16px)',
      size: 'auto',
    },
    lines: {
      image:
        'repeating-linear-gradient(90deg, rgba(255,255,255,0.10) 0 1px, transparent 1px 26px)',
      size: 'auto',
    },
  };

  // Слои глубины: дальние — мельче, бледнее и медленнее, ближние — крупнее.
  const LAYERS = {
    far: { scale: 0.7, speed: 0.55, alpha: 0.45, soft: 0.85 },
    mid: { scale: 1.15, speed: 1.0, alpha: 0.7, soft: 0.6 },
    near: { scale: 1.9, speed: 1.55, alpha: 0.95, soft: 0.35 },
  };

  let state = CFG || {};
  let flakes = [];
  let raf = 0;
  let canvas = null;
  let ctx = null;
  let last = 0;
  let width = 0;
  let height = 0;
  let sprites = {};
  let spriteColor = '';
  let panelBaseline = null;
  const mouse = { x: 0, y: 0, active: false };

  const modsOn = () => state.modsEnabled !== false;

  function color(value, fallback) {
    return /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(value || '') ? String(value) : fallback;
  }

  function rgb(hex) {
    let h = color(hex, '#000000').slice(1);
    if (h.length === 3) h = h.split('').map((c) => c + c).join('');
    const n = parseInt(h, 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  }

  function rgba(hex, alpha) {
    const [r, g, b] = rgb(hex);
    return `rgba(${r}, ${g}, ${b}, ${alpha})`;
  }

  function shade(hex, amount) {
    const parts = rgb(hex).map((channel) => {
      const value = Math.round(channel * (1 + amount));
      return Math.max(0, Math.min(255, value));
    });
    return '#' + parts.map((v) => v.toString(16).padStart(2, '0')).join('');
  }

  function colors() {
    const c = state.colors || {};
    return {
      accent: color(c.accent, BASE.accent),
      bgPrimary: color(c.bgPrimary, BASE.bgPrimary),
      bgSecondary: color(c.bgSecondary, BASE.bgSecondary),
      bgTertiary: color(c.bgTertiary, BASE.bgTertiary),
      text: color(c.text, BASE.text),
      muted: color(c.muted, BASE.muted),
    };
  }

  function bubbles() {
    const b = state.bubbles || {};
    return {
      enabled: !!b.enabled,
      radius: Math.max(2, Math.min(24, Number(b.radius) || 12)),
      opacity: Math.max(0.2, Math.min(1, Number(b.opacity) || 0.85)),
      color: color(b.color, '#2b2d31'),
    };
  }

  function autoNight() {
    const n = state.autoNight || {};
    return {
      enabled: !!n.enabled,
      from: Math.max(0, Math.min(23, Number(n.from) || 22)),
      to: Math.max(0, Math.min(23, Number(n.to) || 7)),
      preset: PRESETS[n.preset] ? n.preset : 'midnight',
    };
  }

  /// Цвета с учётом авто-ночного режима.
  function effectiveColors() {
    const base = colors();
    const night = autoNight();
    if (!night.enabled) return base;
    const hour = new Date().getHours();
    const dark =
      night.from <= night.to
        ? hour >= night.from && hour < night.to
        : hour >= night.from || hour < night.to;
    if (!dark) return base;
    const preset = PRESETS[night.preset];
    return {
      accent: base.accent,
      bgPrimary: preset.bgPrimary,
      bgSecondary: preset.bgSecondary,
      bgTertiary: preset.bgTertiary,
      text: preset.text,
      muted: base.muted,
    };
  }

  function snow() {    const s = state.snow || {};
    return {
      enabled: !!s.enabled,
      style: s.style === 'classic' ? 'classic' : 'telegram',
      density: Math.max(10, Math.min(600, Number(s.density) || 120)),
      speed: Math.max(0.1, Math.min(4, Number(s.speed) || 1)),
      size: Math.max(0.4, Math.min(4, Number(s.size) || 1.6)),
      wind: Math.max(0, Math.min(2, Number(s.wind) || 0.6)),
      color: color(s.color, '#ffffff'),
    };
  }

  function custom() {
    const c = state.custom || {};
    const bg = typeof c.background === 'string' ? c.background.trim() : '';
    return {
      css: typeof c.css === 'string' ? c.css : '',
      background: /^(https?:\/\/|data:image\/)/i.test(bg) ? bg : '',
      dim: Math.max(0, Math.min(0.85, Number(c.dim) || 0)),
      blur: Math.max(0, Math.min(30, Number(c.blur) || 0)),
      gradient: GRADIENTS[c.gradient] ? c.gradient : '',
      pattern: PATTERNS[c.pattern] ? c.pattern : '',
    };
  }

  function customCss(c) {
    const chunks = [];
    if (c.css.trim()) chunks.push(c.css);
    return chunks.join('\n');
  }

  function applyCustom() {
    let el = document.getElementById(CUSTOM_ID);
    if (!el) {
      el = document.createElement('style');
      el.id = CUSTOM_ID;
    }
    if (!el.isConnected) (document.head || document.documentElement).appendChild(el);
    const text = modsOn() ? customCss(custom()) : '';
    if (el.textContent !== text) el.textContent = text;
  }

  function css(c) {
    const hover = rgba(c.accent, 0.12);
    const active = rgba(c.accent, 0.2);
    const selected = rgba(c.accent, 0.26);
    return `
:root, body, .theme-dark, .theme-light, .theme-darker, .theme-midnight {
  --rc-accent: ${c.accent} !important;
  --brand-experiment: ${c.accent} !important;
  --brand-experiment-560: ${c.accent} !important;
  --brand-experiment-530: ${c.accent} !important;
  --brand-500: ${c.accent} !important;
  --brand-560: ${c.accent} !important;
  --brand-530: ${c.accent} !important;
  --text-link: ${c.accent} !important;
  --link-text: ${c.accent} !important;
  --button-filled-brand-background: ${c.accent} !important;
  --button-filled-brand-background-hover: ${c.accent} !important;
  --button-filled-brand-text: #ffffff !important;

  --background-primary: ${c.bgPrimary} !important;
  --background-secondary: ${c.bgSecondary} !important;
  --background-secondary-alt: ${c.bgSecondary} !important;
  --background-tertiary: ${c.bgTertiary} !important;
  --background-accent: ${c.bgTertiary} !important;
  --background-floating: ${c.bgTertiary} !important;
  --background-code: ${c.bgTertiary} !important;
  --bg-base-primary: ${c.bgPrimary} !important;
  --bg-base-secondary: ${c.bgSecondary} !important;
  --bg-base-tertiary: ${c.bgTertiary} !important;
  --background-base-lowest: ${c.bgTertiary} !important;
  --background-base-low: ${c.bgSecondary} !important;
  --background-base-lower: ${c.bgSecondary} !important;
  --background-surface-high: ${c.bgPrimary} !important;
  --background-surface-higher: ${c.bgSecondary} !important;
  --background-surface-highest: ${c.bgTertiary} !important;

  --background-modifier-hover: ${hover} !important;
  --background-modifier-active: ${active} !important;
  --background-modifier-selected: ${selected} !important;

  --text-normal: ${c.text} !important;
  --text-default: ${c.text} !important;
  --header-primary: ${c.text} !important;
  --header-secondary: ${c.muted} !important;
  --channels-default: ${c.muted} !important;
  --interactive-normal: ${c.muted} !important;
  --text-muted: ${c.muted} !important;
  --text-secondary: ${c.muted} !important;
  --rc-scroll: ${c.bgTertiary};
}

::-webkit-scrollbar-thumb { background: ${c.bgTertiary} !important; }

/* Элементы Discord рисуют фон не только через переменные, поэтому
   перекрашиваем самые заметные поверхности точечно. */
[class*="authBox"] { background-color: ${c.bgPrimary} !important; }
[class*="button_"][class*="primary_"] { background-color: ${c.accent} !important; }
[class*="button_"][class*="primary_"]:hover { background-color: ${shade(c.accent, -0.14)} !important; }
[class*="button_"][class*="secondary_"] { background-color: ${c.bgSecondary} !important; }
[class*="lookFilled"][class*="colorBrand"] { background-color: ${c.accent} !important; }
[class*="lookFilled"][class*="colorBrand"]:hover { background-color: ${shade(c.accent, -0.14)} !important; }
[class*="lookOutlined"][class*="colorBrand"] { color: ${c.accent} !important; border-color: ${c.accent} !important; }
[class*="selected"][class*="modeSelected"],
[class*="containerDefault"][class*="selected"] { background-color: ${selected} !important; }
` +
      chatBackgroundCss(custom()) +
      bubblesCss(bubbles()) +
      fontCss(Number(state.fontScale) || 100);
  }

  /// Фон чата в стиле Telegram: узор → затемнение → градиент или фото,
  /// плюс размытие через псевдоэлемент за содержимым.
  function chatBackgroundCss(bg) {
    if (!bg.image && !bg.gradient) return '';
    const layers = [];
    const sizes = [];
    if (bg.pattern) {
      layers.push(PATTERNS[bg.pattern].image);
      sizes.push(PATTERNS[bg.pattern].size);
    }
    layers.push(`linear-gradient(rgba(0, 0, 0, ${bg.dim}), rgba(0, 0, 0, ${bg.dim}))`);
    sizes.push('cover');
    if (bg.image) {
      layers.push(`url("${bg.image.replace(/["\\]/g, '')}")`);
    } else {
      // bg.gradient — ключ пресета, в CSS нужен сам градиент.
      layers.push(GRADIENTS[bg.gradient] || GRADIENTS.graphite);
    }
    sizes.push('cover');

    return `
[class*="chatContent"], [class*="messagesWrapper"] {
  background-color: transparent !important;
  position: relative;
  isolation: isolate;
}
[class*="chatContent"]::before, [class*="messagesWrapper"]::before {
  content: "";
  position: absolute;
  inset: -40px;
  z-index: -1;
  pointer-events: none;
  background-image: ${layers.join(', ')} !important;
  background-size: ${sizes.join(', ')} !important;
  background-position: center !important;
  background-repeat: ${layers.map(() => 'no-repeat').join(', ')} !important;
  filter: blur(${bg.blur}px);
}`;
  }

  /// Пузыри сообщений поверх фона.
  function bubblesCss(b) {
    if (!b.enabled) return '';
    const [r, g, blue] = rgb(b.color);
    const fill = `rgba(${r}, ${g}, ${blue}, ${b.opacity})`;
    return `
li[id^="chat-messages-"] > div[class*="message"],
[class*="messageListItem"] > div[class*="message"] {
  background-color: ${fill} !important;
  border-radius: ${b.radius}px !important;
  padding: 4px 10px !important;
  margin: 1px 10px !important;
}`;
  }

  /// Размер текста сообщений.
  function fontCss(scale) {
    const s = Math.max(0.85, Math.min(1.3, (Number(scale) || 100) / 100));
    if (Math.abs(s - 1) < 0.001) return '';
    return `
[class*="messageContent"], [class*="markup"] {
  font-size: calc(1rem * ${s.toFixed(3)}) !important;
}`;
  }

  function applyTheme() {
    let el = document.getElementById(STYLE_ID);
    if (!el) {
      el = document.createElement('style');
      el.id = STYLE_ID;
    }
    if (!el.isConnected) (document.head || document.documentElement).appendChild(el);
    const text = modsOn() ? css(effectiveColors()) : '';
    if (el.textContent !== text) el.textContent = text;
  }

  /* --- Снег --- */

  // Мягкая снежинка рисуется один раз в маленький canvas и потом
  // масштабируется — так эффект остаётся дешёвым при сотнях частиц.
  function sprite(layer) {
    const s = snow();
    const key = s.color + '|' + layer;
    if (spriteColor !== s.color) {
      sprites = {};
      spriteColor = s.color;
    }
    if (sprites[key]) return sprites[key];

    const size = 64;
    const c = document.createElement('canvas');
    c.width = size;
    c.height = size;
    const g = c.getContext('2d');
    const center = size / 2;
    const [r, gr, b] = rgb(s.color);
    const gradient = g.createRadialGradient(center, center, 0, center, center, center);
    const solid = LAYERS[layer].soft;
    gradient.addColorStop(0, `rgba(${r}, ${gr}, ${b}, 1)`);
    gradient.addColorStop(solid, `rgba(${r}, ${gr}, ${b}, 0.85)`);
    gradient.addColorStop(1, `rgba(${r}, ${gr}, ${b}, 0)`);
    g.fillStyle = gradient;
    g.fillRect(0, 0, size, size);

    sprites[key] = c;
    return c;
  }

  function resize() {
    if (!canvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    width = window.innerWidth;
    height = window.innerHeight;
    canvas.width = Math.max(1, Math.floor(width * dpr));
    canvas.height = Math.max(1, Math.floor(height * dpr));
    if (ctx) ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    spawn();
  }

  function ensureCanvas() {
    if (!canvas) {
      canvas = document.createElement('canvas');
      canvas.id = CANVAS_ID;
      canvas.setAttribute('aria-hidden', 'true');
      canvas.style.cssText =
        'position:fixed;inset:0;width:100%;height:100%;pointer-events:none;z-index:2147483000;';
      ctx = canvas.getContext('2d');
      window.addEventListener('resize', resize, { passive: true });
      window.addEventListener(
        'pointermove',
        (event) => {
          mouse.x = event.clientX;
          mouse.y = event.clientY;
          mouse.active = true;
        },
        { passive: true }
      );
      window.addEventListener('pointerleave', () => {
        mouse.active = false;
      });
    }
    if (!canvas.isConnected) document.documentElement.appendChild(canvas);
    resize();
  }

  function spawn() {
    const s = snow();
    const total = s.density;
    const far = Math.round(total * 0.45);
    const mid = Math.round(total * 0.35);
    const near = Math.max(0, total - far - mid);
    flakes = [];

    const add = (count, layer) => {
      const conf = LAYERS[layer];
      for (let i = 0; i < count; i += 1) {
        flakes.push({
          layer,
          x: Math.random() * width,
          y: Math.random() * height,
          r: (0.7 + Math.random() * 0.9) * s.size * conf.scale,
          phase: Math.random() * Math.PI * 2,
          swaySpeed: 0.5 + Math.random() * 1.1,
          swayAmp: 10 + Math.random() * 18,
          alpha: conf.alpha * (0.75 + Math.random() * 0.25),
          vx: 0,
          vy: 0,
        });
      }
    };

    add(far, 'far');
    add(mid, 'mid');
    add(near, 'near');
  }

  function drawClassic(c) {
    ctx.fillStyle = c.color;
    for (const f of flakes) {
      ctx.globalAlpha = f.alpha;
      ctx.beginPath();
      ctx.arc(f.x, f.y, f.r, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.globalAlpha = 1;
  }

  function frame(now) {
    if (!canvas || !ctx) return;
    if (!canvas.isConnected) document.documentElement.appendChild(canvas);

    const s = snow();
    const dt = Math.min(0.05, last ? (now - last) / 1000 : 0.016);
    last = now;

    ctx.clearRect(0, 0, width, height);

    const pushRadius = 120;
    for (const f of flakes) {
      const conf = LAYERS[f.layer];
      f.phase += f.swaySpeed * dt;

      // Курсор мягко разгоняет снежинки — как в Telegram.
      if (mouse.active) {
        const dx = f.x - mouse.x;
        const dy = f.y - mouse.y;
        const dist2 = dx * dx + dy * dy;
        if (dist2 < pushRadius * pushRadius) {
          const dist = Math.sqrt(dist2) || 1;
          const force = (1 - dist / pushRadius) * 900;
          f.vx += (dx / dist) * force * dt;
          f.vy += (dy / dist) * force * dt;
        }
      }

      const damping = Math.exp(-1.8 * dt);
      f.vx *= damping;
      f.vy *= damping;

      f.x += (Math.sin(f.phase) * f.swayAmp * 0.5 + 16 * s.wind) * dt + f.vx * dt;
      f.y += 26 * s.speed * conf.speed * dt + f.vy * dt;

      if (f.y - f.r > height) {
        f.y = -f.r;
        f.x = Math.random() * width;
        f.vx = 0;
        f.vy = 0;
      }
      if (f.x < -30) f.x = width + 30;
      if (f.x > width + 30) f.x = -30;

      if (s.style === 'classic') continue;

      const image = sprite(f.layer);
      const size = f.r * 3.4;
      ctx.globalAlpha = f.alpha;
      ctx.drawImage(image, f.x - size / 2, f.y - size / 2, size, size);
    }

    if (s.style === 'classic') drawClassic(s);
    else ctx.globalAlpha = 1;

    raf = requestAnimationFrame(frame);
  }

  function startSnow() {
    ensureCanvas();
    if (!raf) {
      last = 0;
      raf = requestAnimationFrame(frame);
    }
  }

  function stopSnow() {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
    if (canvas) {
      canvas.remove();
      canvas = null;
      ctx = null;
    }
    flakes = [];
    sprites = {};
  }

  function apply(next) {
    state = next || {};
    if (!modsOn()) {
      stopSnow();
      const el = document.getElementById(STYLE_ID);
      if (el) el.textContent = '';
      const customEl = document.getElementById(CUSTOM_ID);
      if (customEl) customEl.textContent = '';
      return;
    }
    applyTheme();
    applyCustom();
    if (snow().enabled) startSnow();
    else stopSnow();
  }

  /* --- Демонстрация экрана: свой захват вместо WebView2 --- */

  function tauriInvoke(command, args) {
    const api = window.__TAURI__ && window.__TAURI__.core;
    if (api && api.invoke) return api.invoke(command, args);
    const internals = window.__TAURI_INTERNALS__;
    if (internals && internals.invoke) return internals.invoke(command, args);
    return Promise.reject(new Error('IPC недоступен'));
  }

  function showCaptureBadge(onStop) {
    let badge = document.getElementById('rc-capture-badge');
    if (badge) return badge;
    badge = document.createElement('button');
    badge.id = 'rc-capture-badge';
    badge.type = 'button';
    badge.textContent = 'Rustcord: идёт демонстрация экрана · остановить';
    badge.style.cssText =
      'position:fixed;left:50%;bottom:18px;transform:translateX(-50%);' +
      'z-index:2147483001;padding:9px 16px;border:none;border-radius:999px;cursor:pointer;' +
      'background:#f23f43;color:#fff;font:600 12.5px/1 "Segoe UI",system-ui,sans-serif;' +
      'box-shadow:0 6px 20px rgba(0,0,0,.45);';
    badge.addEventListener('click', (event) => {
      event.preventDefault();
      event.stopPropagation();
      onStop();
    });
    document.documentElement.appendChild(badge);
    return badge;
  }

  // Discord просит getDisplayMedia — отдаём canvas-поток, который наполняется
  // кадрами из Rust. Для Discord это обычный MediaStream.
  // Звук захватывается только если пользователь явно включил его в панели
  // (по умолчанию выключен, чтобы не мешать играм и не нагружать ПК).
  // Discord создаёт RTCPeerConnection до нашего вмешательства не может:
  // скрипт внедряется раньше. Запоминаем соединения, чтобы потом поднять
  // битрейт звука демонстрации — иначе Opus душит музыку.
  // Принудительно включает стерео и максимальный битрейт Opus в SDP.
  const SHARE_OPUS_MAX_BITRATE = 510000;
  const SHARE_OPUS_PARAMS =
    'stereo=1;sprop-stereo=1;maxaveragebitrate=' + SHARE_OPUS_MAX_BITRATE;

  function rewriteOpusSdp(sdp) {
    if (!sdp) return sdp;
    const lines = sdp.split(/\r\n/);
    const opus = new Set();
    for (const line of lines) {
      const m = /^a=rtpmap:(\d+) opus\/48000\/2/i.exec(line);
      if (m) opus.add(m[1]);
    }
    if (!opus.size) return sdp;
    const extra = SHARE_OPUS_PARAMS;
    const seen = new Set();
    for (let i = 0; i < lines.length; i += 1) {
      const m = /^a=fmtp:(\d+) (.*)$/.exec(lines[i]);
      if (!m || !opus.has(m[1])) continue;
      seen.add(m[1]);
      const kept = m[2]
        .split(';')
        .map((p) => p.trim())
        .filter((p) => p && !/^(stereo|sprop-stereo|maxaveragebitrate)=/i.test(p));
      kept.push(extra);
      lines[i] = 'a=fmtp:' + m[1] + ' ' + kept.join(';');
    }
    for (const pt of opus) {
      if (seen.has(pt)) continue;
      const idx = lines.findIndex((l) => new RegExp('^a=rtpmap:' + pt + ' ').test(l));
      if (idx >= 0) lines.splice(idx + 1, 0, 'a=fmtp:' + pt + ' ' + extra);
    }
    return lines.join('\r\n');
  }

  function installPeerConnectionPatch() {
    const Original = window.RTCPeerConnection;
    if (!Original || Original.__rcPatched) return;
    const Patched = function (...args) {
      const pc = new Original(...args);
      try {
        const list = (window.__RC_PCS__ = window.__RC_PCS__ || []);
        list.push(pc);
        if (list.length > 8) list.shift();
      } catch (_) {}

      try {
        const wrapDescription = (value) => {
          if (value && typeof value === 'object' && typeof value.sdp === 'string') {
            const sdp = rewriteOpusSdp(value.sdp);
            if (sdp !== value.sdp) {
              try {
                return new RTCSessionDescription({ type: value.type, sdp });
              } catch (_) {
                return { type: value.type, sdp };
              }
            }
          }
          return value;
        };
        const patchMethod = (name, wrapsResult) => {
          const original = pc[name].bind(pc);
          pc[name] = function (...args) {
            if (args[0] && typeof args[0] === 'object' && typeof args[0].sdp === 'string') {
              args[0] = wrapDescription(args[0]);
            }
            const result = original(...args);
            return wrapsResult ? Promise.resolve(result).then(wrapDescription) : result;
          };
        };
        patchMethod('createOffer', true);
        patchMethod('createAnswer', true);
        patchMethod('setLocalDescription', false);
        patchMethod('setRemoteDescription', false);
      } catch (_) {}

      return pc;
    };
    Patched.prototype = Original.prototype;
    Object.setPrototypeOf(Patched, Original);
    Patched.__rcPatched = true;
    window.RTCPeerConnection = Patched;
  }

  const shareAudioTracks = new Set();

  function boostShareAudioBitrate() {
    const list = window.__RC_PCS__ || [];
    for (const pc of list) {
      if (!pc || !pc.getSenders) continue;
      for (const sender of pc.getSenders()) {
        const track = sender && sender.track;
        if (!track || track.kind !== 'audio' || !shareAudioTracks.has(track.id)) continue;
        try {
          track.contentHint = 'music';
          const params = sender.getParameters();
          if (!params.encodings || !params.encodings.length) continue;
          const target = SHARE_OPUS_MAX_BITRATE;
          for (const encoding of params.encodings) {
            if (!encoding.maxBitrate || encoding.maxBitrate < target) {
              encoding.maxBitrate = target;
            }
          }
          sender
            .setParameters(params)
            .then(() => {
              try {
                const log = (window.__RC_SHARE__ = window.__RC_SHARE__ || { events: [] });
                log.audioBitrate = target;
                if (!log.bitrateLogged) {
                  log.bitrateLogged = true;
                  log.events.push('audio bitrate ↑');
                }
              } catch (_) {}
            })
            .catch(() => {});
        } catch (_) {}
      }
    }
  }

  function screenConfig() {
    const s = state.screen || {};
    return {
      width: Math.max(640, Math.min(1920, Number(s.width) || 1152)),
      fps: Math.max(10, Math.min(40, Number(s.fps) || 30)),
      quality: Math.max(40, Math.min(90, Number(s.quality) || 62)),
    };
  }

  function toBytes(frame) {
    return frame instanceof Uint8Array
      ? frame
      : frame instanceof ArrayBuffer
        ? new Uint8Array(frame)
        : new Uint8Array(frame);
  }

  function shareLog(event, extra) {
    try {
      const log = (window.__RC_SHARE__ = window.__RC_SHARE__ || { events: [], frames: 0 });
      log.events.push(new Date().toISOString().slice(11, 23) + ' ' + event + (extra ? ' ' + extra : ''));
      if (log.events.length > 80) log.events.shift();
    } catch (_) {}
  }

  function installScreenShareShim() {
    const devices = navigator.mediaDevices;
    if (!devices || devices.__rcShim) return;
    devices.__rcShim = true;

    devices.getDisplayMedia = async function getDisplayMedia(options) {
      shareLog('getDisplayMedia called');
      const canvas = document.createElement('canvas');
      canvas.width = 1280;
      canvas.height = 720;
      const context = canvas.getContext('2d', { alpha: false });
      context.fillStyle = '#000';
      context.fillRect(0, 0, canvas.width, canvas.height);
      window.__RC_LAST_CANVAS__ = canvas;

      const cfg = screenConfig();
      try {
        await tauriInvoke('begin_screen_capture', {
          width: cfg.width,
          fps: cfg.fps,
          quality: cfg.quality,
        });
        shareLog('armed', cfg.width + 'x' + cfg.fps + ' q' + cfg.quality);
      } catch (err) {
        shareLog('arm failed', String(err));
      }

      // Rust готовит первый кадр асинхронно. Discord не любит трек, который
      // ещё не отдал ни одного кадра, поэтому ждём первый и сразу рисуем.
      let firstFrame = null;
      for (let attempt = 0; attempt < 60 && !firstFrame; attempt += 1) {
        try {
          firstFrame = await tauriInvoke('capture_frame');
        } catch (_) {
          await new Promise((resolve) => setTimeout(resolve, 50));
        }
      }
      if (firstFrame) {
        try {
          const bitmap = await createImageBitmap(
            new Blob([toBytes(firstFrame)], { type: 'image/jpeg' })
          );
          canvas.width = bitmap.width;
          canvas.height = bitmap.height;
          context.drawImage(bitmap, 0, 0);
          if (bitmap.close) bitmap.close();
          shareLog('first frame', canvas.width + 'x' + canvas.height);
        } catch (err) {
          shareLog('first frame decode failed', String(err));
        }
      } else {
        shareLog('no frames from rust');
      }

      const stream = canvas.captureStream(cfg.fps);
      const track = stream.getVideoTracks()[0];
      let audioContext = null;
      let audioDestination = null;
      let audioBoostTimer = 0;
      let audioStarted = false;
      let running = true;
      shareLog('stream created', track ? track.readyState : 'нет трека');

      // Discord ждёт «экранный» трек: без displaySurface он может показать чёрный кадр.
      try {
        track.contentHint = 'detail';
        const original = track.getSettings.bind(track);
        track.getSettings = () => ({
          ...original(),
          displaySurface: 'monitor',
          width: canvas.width,
          height: canvas.height,
          frameRate: cfg.fps,
        });
      } catch (_) {}

      // Системный звук: WASAPI loopback в Rust → PCM в страницу → Web Audio →
      // дорожка в тот же MediaStream, который уходит в Discord.
      // По умолчанию выключен (state.shareAudio === true включает вручную).
      if (options && options.audio && state.shareAudio === true) {
        try {
          const format = await tauriInvoke('audio_start');
          audioStarted = true;
          const rate = format[0];
          const channels = format[1];
          shareLog('system audio', rate + ' Hz, ' + channels + ' ch');

          audioContext = new AudioContext({ sampleRate: rate });
          audioDestination = audioContext.createMediaStreamDestination();
          audioDestination.stream.getAudioTracks().forEach((track2) => {
            track2.contentHint = 'music';
            shareAudioTracks.add(track2.id);
            stream.addTrack(track2);
          });
          if (state.audioHq !== false) {
            boostShareAudioBitrate();
            audioBoostTimer = setInterval(boostShareAudioBitrate, 1000);
          }

          const delaySec = Math.max(-0.12, Math.min(0.3, (Number(state.audioDelayMs) || 0) / 1000));
          const baseLead = Math.max(0.04, 0.1 + delaySec);
          shareLog('audio lead', Math.round(baseLead * 1000) + ' ms');

          let playAt = audioContext.currentTime + baseLead;
          const pullAudio = async () => {
            while (running) {
              try {
                const chunk = await tauriInvoke('audio_pull', { maxBytes: 8192 });
                if (!running || !audioContext) break;
                const bytes = toBytes(chunk);
                try {
                  const log = (window.__RC_SHARE__ = window.__RC_SHARE__ || { events: [], frames: 0 });
                  log.audioBytes = (log.audioBytes || 0) + bytes.byteLength;
                  log.audioPulls = (log.audioPulls || 0) + 1;
                  if (bytes.byteLength < 2) log.audioEmpty = (log.audioEmpty || 0) + 1;
                  if (log.audioBytes && !log.audioLogged) {
                    log.audioLogged = true;
                    log.events.push('audio flowing');
                  }
                } catch (_) {}
                if (bytes.byteLength >= 2) {
                  const samples = new Int16Array(
                    bytes.buffer,
                    bytes.byteOffset,
                    bytes.byteLength >> 1
                  );
                  try {
                    if (samples.length % channels !== 0) {
                      const log = window.__RC_SHARE__ || {};
                      log.audioOdd = (log.audioOdd || 0) + 1;
                    }
                  } catch (_) {}
                  const frames = Math.floor(samples.length / channels);
                  if (frames > 0) {
                    const buffer = audioContext.createBuffer(channels, frames, rate);
                    for (let channel = 0; channel < channels; channel += 1) {
                      const data = buffer.getChannelData(channel);
                      for (let i = 0; i < frames; i += 1) {
                        data[i] = samples[i * channels + channel] / 32768;
                      }
                    }
                    const source = audioContext.createBufferSource();
                    source.buffer = buffer;
                    source.connect(audioDestination);
                    if (playAt < audioContext.currentTime + 0.02) {
                      try {
                        const log = window.__RC_SHARE__ || {};
                        log.audioResets = (log.audioResets || 0) + 1;
                      } catch (_) {}
                      playAt = audioContext.currentTime + baseLead;
                    }
                    source.start(playAt);
                    playAt += buffer.duration;
                    try {
                      const log = window.__RC_SHARE__ || {};
                      log.audioLeadMs = Math.round((playAt - audioContext.currentTime) * 1000);
                    } catch (_) {}
                  }
                }
              } catch (err) {
                shareLog('audio pull failed', String(err));
                await new Promise((resolve) => setTimeout(resolve, 200));
              }
              await new Promise((resolve) => setTimeout(resolve, 20));
            }
          };
          pullAudio();
        } catch (err) {
          shareLog('audio start failed', String(err));
          // Запасной вариант: тихая дорожка, чтобы Discord не считал поток неполным.
          try {
            audioContext = new AudioContext();
            audioDestination = audioContext.createMediaStreamDestination();
            const oscillator = audioContext.createOscillator();
            const gain = audioContext.createGain();
            gain.gain.value = 0;
            oscillator.connect(gain);
            gain.connect(audioDestination);
            oscillator.start();
            audioDestination.stream
              .getAudioTracks()
              .forEach((audioTrack) => stream.addTrack(audioTrack));
            shareLog('silent audio added');
          } catch (_) {}
        }
      }
      const stopCapture = () => {
        if (!running) return;
        running = false;
        shareLog('stop', 'track=' + track.readyState + ' draws=' + draws + ' maxGap=' + Math.round(maxGap));
        tauriInvoke('end_screen_capture').catch(() => {});
        if (audioStarted) {
          audioStarted = false;
          tauriInvoke('audio_stop').catch(() => {});
        }
        if (audioBoostTimer) {
          clearInterval(audioBoostTimer);
          audioBoostTimer = 0;
        }
        shareAudioTracks.clear();
        if (audioContext) {
          try {
            audioContext.close();
          } catch (_) {}
          audioContext = null;
        }
        try {
          track.stop();
        } catch (_) {}
        const badge = document.getElementById('rc-capture-badge');
        if (badge && badge.isConnected) badge.remove();
      };

      const badge = showCaptureBadge(stopCapture);
      track.addEventListener('ended', stopCapture);

      // 1) Фетчер: забирает только новые кадры (по счётчику Rust) и декодирует их.
      let latestBitmap = null;
      let lastSeq = -1;

      const fetcher = async () => {
        while (running) {
          try {
            const seq = await tauriInvoke('capture_frames');
            if (seq !== lastSeq) {
              lastSeq = seq;
              const frame = await tauriInvoke('capture_frame');
              const bitmap = await createImageBitmap(
                new Blob([toBytes(frame)], { type: 'image/jpeg' })
              );
              if (latestBitmap && latestBitmap.close) latestBitmap.close();
              latestBitmap = bitmap;
            }
          } catch (err) {
            const message = String((err && err.message) || err);
            if (!/не готов|not ready/i.test(message)) shareLog('fetch error', message);
          }
          await new Promise((resolve) => setTimeout(resolve, 6));
        }
      };

      // 2) Отрисовка по таймеру с компенсацией дрейфа — ровная сетка кадров.
      const frameMs = 1000 / cfg.fps;
      let nextAt = performance.now();
      let lastDrawAt = 0;
      let draws = 0;
      let maxGap = 0;

      const drawer = () => {
        if (!running) return;
        if (track.readyState === 'ended') {
          stopCapture();
          return;
        }
        if (latestBitmap) {
          if (canvas.width !== latestBitmap.width || canvas.height !== latestBitmap.height) {
            canvas.width = latestBitmap.width;
            canvas.height = latestBitmap.height;
          }
          context.drawImage(latestBitmap, 0, 0);
          const now = performance.now();
          if (lastDrawAt) maxGap = Math.max(maxGap, now - lastDrawAt);
          lastDrawAt = now;
          draws += 1;
          try {
            const log = (window.__RC_SHARE__ = window.__RC_SHARE__ || { events: [], frames: 0 });
            log.draws = draws;
            log.maxGap = Math.round(maxGap);
          } catch (_) {}
        }
        nextAt += frameMs;
        let delay = nextAt - performance.now();
        if (delay < 0) {
          nextAt = performance.now();
          delay = 0;
        }
        setTimeout(drawer, delay);
      };

      fetcher();
      drawer();

      if (badge) badge.title = 'Демонстрация идёт';
      return stream;
    };
  }

  /* --- Панель настроек внутри настроек Discord --- */

  const PANEL_ID = 'rc-panel-host';
  const ENTRY_ID = 'rc-settings-entry';
  const SECTION_ICONS = {
    'Цвета':
      '<svg viewBox="0 0 24 24"><path d="M12 3c-4.97 0-9 4.03-9 9s4.03 9 9 9c.83 0 1.5-.67 1.5-1.5 0-.39-.15-.74-.39-1.01-.23-.26-.38-.61-.38-.99 0-.83.67-1.5 1.5-1.5H16c2.76 0 5-2.24 5-5 0-4.42-4.03-8-9-8zm-5.5 9c-.83 0-1.5-.67-1.5-1.5S5.67 9 6.5 9 8 9.67 8 10.5 7.33 12 6.5 12zm3-4C8.67 8 8 7.33 8 6.5S8.67 5 9.5 5s1.5.67 1.5 1.5S10.33 8 9.5 8zm5 0c-.83 0-1.5-.67-1.5-1.5S13.67 5 14.5 5s1.5.67 1.5 1.5S15.33 8 14.5 8zm3 4c-.83 0-1.5-.67-1.5-1.5S16.67 9 17.5 9s1.5.67 1.5 1.5-.67 1.5-1.5 1.5z"/></svg>',
    'Снег':
      '<svg viewBox="0 0 24 24"><path d="M22 11h-4.17l3.24-3.24-1.41-1.42L15 11h-2V9l4.66-4.66-1.42-1.41L13 6.17V2h-2v4.17L7.76 2.93 6.34 4.34 11 9v2H9L4.34 6.34 2.93 7.76 6.17 11H2v2h4.17l-3.24 3.24 1.41 1.42L9 13h2v2l-4.66 4.66 1.42 1.41L11 17.83V22h2v-4.17l3.24 3.24 1.42-1.41L13 15v-2h2l4.66 4.66 1.41-1.42L17.83 13H22v-2z"/></svg>',
    'Прочее':
      '<svg viewBox="0 0 24 24"><path d="M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z"/></svg>',
    'Фон чата':
      '<svg viewBox="0 0 24 24"><path d="M21 19V5c0-1.1-.9-2-2-2H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2zM8.5 13.5l2.5 3.01L14.5 12l4.5 6H5l3.5-4.5z"/></svg>',
    'Пузыри сообщений':
      '<svg viewBox="0 0 24 24"><path d="M20 2H4c-1.1 0-2 .9-2 2v18l4-4h14c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2z"/></svg>',
    'Текст и ночь':
      '<svg viewBox="0 0 24 24"><path d="M2.5 4v3h5v12h3V7h5V4h-13zm19 5h-9v3h3v7h3v-7h3V9z"/></svg>',
    'Свой CSS':
      '<svg viewBox="0 0 24 24"><path d="M9.4 16.6L4.8 12l4.6-4.6L8 6l-6 6 6 6 1.4-1.4zm5.2 0l4.6-4.6-4.6-4.6L16 6l6 6-6 6-1.4-1.4z"/></svg>',
    'Демонстрация экрана':
      '<svg viewBox="0 0 24 24"><path d="M21 3H3c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h5v2h8v-2h5c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm0 14H3V5h18v12z"/></svg>',
  };

  const ENTRY_ICON =
    '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3c-4.97 0-9 4.03-9 9s4.03 9 9 9c.83 0 1.5-.67 1.5-1.5 0-.39-.15-.74-.39-1.01-.23-.26-.38-.61-.38-.99 0-.83.67-1.5 1.5-1.5H16c2.76 0 5-2.24 5-5 0-4.42-4.03-8-9-8zm-5.5 9c-.83 0-1.5-.67-1.5-1.5S5.67 9 6.5 9 8 9.67 8 10.5 7.33 12 6.5 12zm3-4C8.67 8 8 7.33 8 6.5S8.67 5 9.5 5s1.5.67 1.5 1.5S10.33 8 9.5 8zm5 0c-.83 0-1.5-.67-1.5-1.5S13.67 5 14.5 5s1.5.67 1.5 1.5S15.33 8 14.5 8zm3 4c-.83 0-1.5-.67-1.5-1.5S16.67 9 17.5 9s1.5.67 1.5 1.5-.67 1.5-1.5 1.5z"/></svg>';

  function ensureEntryStyle() {
    if (document.getElementById('rc-entry-style')) return;
    const el = document.createElement('style');
    el.id = 'rc-entry-style';
    el.textContent =
      '#' + ENTRY_ID + ' { display: flex; align-items: center; gap: 10px; }' +
      '#' + ENTRY_ID + ' .rc-entry-icon { width: 24px; height: 24px; display: flex;' +
      ' align-items: center; justify-content: center; flex: 0 0 auto;' +
      ' color: var(--interactive-normal, #b5bac1); }' +
      '#' + ENTRY_ID + ' .rc-entry-icon svg { width: 20px; height: 20px; fill: currentColor; }' +
      '#' + ENTRY_ID + ' .rc-entry-label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }';
    (document.head || document.documentElement).appendChild(el);
  }

  function findSettingsNav() {
    // Актуальный Discord: настройки — это [role=dialog], внутри свой nav.
    const dialog = document.querySelector('[role="dialog"], [aria-modal="true"]');
    if (dialog) {
      const nav = dialog.querySelector('nav');
      if (nav) return nav;
    }
    return (
      document.querySelector('[class*="standardSidebar"] nav') ||
      document.querySelector('[class*="sidebarRegion"] nav') ||
      document.querySelector('nav[class*="sidebar"]')
    );
  }

  function findSettingsList(nav) {
    // В nav лежит скроллируемый контейнер со списком пунктов; добавлять
    // элемент в сам nav нельзя — он окажется за пределами видимой области.
    let best = nav;
    let bestCount = 0;
    for (const child of nav.children) {
      const count = child.querySelectorAll('div[class*="item"]').length;
      if (count > bestCount) {
        best = child;
        bestCount = count;
      }
    }
    return best;
  }

  function buildEntry(template) {
    const entry = template.cloneNode(false);
    entry.id = ENTRY_ID;
    entry.className = String(template.className)
      .split(/\s+/)
      .filter((name) => name && !/selected|active|disabled/i.test(name))
      .join(' ');
    entry.removeAttribute('aria-current');
    entry.setAttribute('role', 'button');
    entry.setAttribute('tabindex', '0');
    entry.innerHTML =
      '<span class="rc-entry-icon">' + ENTRY_ICON + '</span>' +
      '<span class="rc-entry-label">Rustcord</span>';
    entry.addEventListener('click', (event) => {
      event.preventDefault();
      event.stopPropagation();
      openPanel();
    });
    return entry;
  }

  function ensureEntry() {
    const nav = findSettingsNav();
    if (!nav) return;
    ensureEntryStyle();

    // Клик по другому пункту настроек — закрываем нашу панель.
    if (!nav.__rcWatched) {
      nav.__rcWatched = true;
      nav.addEventListener(
        'click',
        (event) => {
          const target = event.target;
          if (target && target.closest && target.closest('#' + ENTRY_ID)) return;
          const host = document.getElementById(PANEL_ID);
          if (host && host.__rcClose) host.__rcClose();
        },
        true
      );
    }

    // Первый настоящий пункт настроек — по нему определяем список и место вставки.
    const template = nav.querySelector('div[class*="item"]');
    if (!template) return;
    const list = template.parentElement || nav;

    const existing = document.getElementById(ENTRY_ID);
    if (existing) {
      const navRect = nav.getBoundingClientRect();
      const rect = existing.getBoundingClientRect();
      const inside =
        rect.top >= navRect.top && rect.bottom <= navRect.bottom && rect.height > 0;
      if (existing.parentElement === list && inside) return;
      existing.remove();
    }

    // Сразу после первого пункта — видно без прокрутки и не ломает список.
    list.insertBefore(buildEntry(template), template.nextSibling);
  }

  function panelStyles() {
    return `
      :host { all: initial; }
      .wrap {
        position: absolute; inset: 0; overflow-y: auto;
        background: var(--background-primary, #313338);
        color: var(--text-normal, #dbdee1);
        font: 14px/1.4 "gg sans", "Segoe UI", system-ui, sans-serif;
      }
      .wrap.overlay {
        position: fixed; background: rgba(0, 0, 0, 0.6);
        display: flex; align-items: center; justify-content: center; padding: 40px;
      }
      .inner { max-width: 720px; margin: 0 auto; padding: 60px 40px 96px; }
      .wrap.overlay .inner {
        background: var(--background-primary, #313338); border-radius: 12px;
        padding: 28px 32px; max-height: 100%; overflow-y: auto;
      }
      h1 { margin: 0 0 6px; font-size: 20px; font-weight: 600; color: var(--header-primary, #f2f3f5); }
      .desc { margin: 0 0 20px; color: var(--text-muted, #949ba4); font-size: 14px; }
      h2 {
        display: flex; align-items: center; gap: 8px;
        margin: 28px 0 10px; font-size: 12px; font-weight: 700; letter-spacing: 0.02em;
        text-transform: uppercase; color: var(--header-secondary, #b5bac1);
      }
      .h2-icon { display: inline-flex; width: 16px; height: 16px; flex: 0 0 auto; }
      .h2-icon svg { width: 16px; height: 16px; fill: currentColor; }
      .group {
        background: var(--background-secondary, #2b2d31);
        border-radius: 8px; padding: 2px 16px;
      }
      .row { display: flex; align-items: center; justify-content: space-between; gap: 16px; padding: 12px 0; }
      .row + .row { border-top: 1px solid var(--background-modifier-accent, hsla(0, 0%, 100%, 0.06)); }
      .label { font-size: 15px; color: var(--header-primary, #f2f3f5); }
      .hint { margin-top: 2px; font-size: 12px; color: var(--text-muted, #949ba4); }
      .stack { padding: 12px 0; }
      .stack .label { margin-bottom: 8px; }

      input[type="color"] {
        width: 40px; height: 26px; padding: 0; border: none; border-radius: 4px;
        background: none; cursor: pointer;
      }
      input[type="color"]::-webkit-color-swatch-wrapper { padding: 0; }
      input[type="color"]::-webkit-color-swatch { border: none; border-radius: 4px; }

      input[type="range"] {
        -webkit-appearance: none; width: 180px; height: 8px; border-radius: 4px;
        background: var(--background-modifier-accent, #4e5058); outline: none; cursor: pointer;
      }
      input[type="range"]::-webkit-slider-thumb {
        -webkit-appearance: none; width: 18px; height: 18px; border-radius: 50%;
        background: #fff; box-shadow: 0 1px 3px rgba(0, 0, 0, 0.35);
      }

      .switch {
        -webkit-appearance: none; appearance: none; position: relative;
        width: 40px; height: 24px; border-radius: 12px; cursor: pointer;
        background: var(--background-modifier-accent, #72767d); transition: background 0.15s;
        flex: 0 0 auto;
      }
      .switch::after {
        content: ""; position: absolute; top: 4px; left: 4px; width: 16px; height: 16px;
        border-radius: 50%; background: #fff; transition: transform 0.15s;
        box-shadow: 0 1px 2px rgba(0, 0, 0, 0.3);
      }
      .switch:checked { background: var(--status-positive, #23a55a); }
      .switch:checked::after { transform: translateX(16px); }

      select {
        background: var(--background-tertiary, #1e1f22);
        color: var(--text-normal, #dbdee1);
        border: none; border-radius: 4px; padding: 8px 10px; font: inherit; cursor: pointer;
        min-width: 150px;
      }

      input[type="url"], input[type="text"] {
        background: var(--background-tertiary, #1e1f22);
        color: var(--text-normal, #dbdee1);
        border: none; border-radius: 4px; padding: 9px 10px; font: inherit; width: 280px;
      }
      textarea {
        width: 100%; min-height: 110px; resize: vertical;
        background: var(--background-tertiary, #1e1f22);
        color: var(--text-normal, #dbdee1);
        border: none; border-radius: 4px; padding: 10px;
        font: 12.5px/1.5 Consolas, monospace;
      }

      .presets-row { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; margin: 0 0 8px; }
      .presets { display: flex; flex-wrap: wrap; gap: 8px; margin: 0; }
      .ghost {
        background: none; border: none; padding: 6px 4px; font: inherit; font-size: 13px;
        color: var(--text-link, #00a8fc); cursor: pointer; margin-left: auto;
      }
      .ghost:hover { text-decoration: underline; }
      .chip {
        display: flex; align-items: center; gap: 7px; padding: 6px 12px 6px 8px;
        background: var(--background-secondary-alt, #232428);
        border: 1px solid transparent; border-radius: 999px;
        color: var(--text-normal, #dbdee1); font: inherit; cursor: pointer;
      }
      .chip:hover { background: var(--background-modifier-hover, #35373c); }
      .chip.active { border-color: var(--brand-500, #5865f2); }
      .chip .dots { display: flex; gap: 3px; }
      .chip .dots b {
        width: 11px; height: 11px; border-radius: 50%; display: block;
        border: 1px solid rgba(255, 255, 255, 0.15);
      }

      .tabs {
        display: flex; gap: 24px; margin: 0 0 20px;
        border-bottom: 1px solid var(--background-modifier-accent, hsla(0, 0%, 100%, 0.06));
      }
      .tab-btn {
        position: relative; background: none; border: none; padding: 0 0 12px;
        font: inherit; font-size: 16px; color: var(--interactive-normal, #b5bac1); cursor: pointer;
      }
      .tab-btn:hover { color: var(--interactive-hover, #dbdee1); }
      .tab-btn.active { color: var(--interactive-active, #fff); }
      .tab-btn.active::after {
        content: ""; position: absolute; left: 0; right: 0; bottom: -1px;
        height: 2px; border-radius: 1px; background: var(--brand-500, #5865f2);
      }
      .tab { display: none; }
      .tab.active { display: block; }

      .footer {
        display: flex; align-items: center; gap: 10px; margin-top: 28px;
        padding: 16px 0 0; border-top: 1px solid var(--background-modifier-accent, hsla(0, 0%, 100%, 0.06));
      }
      .status { flex: 1; font-size: 12.5px; color: var(--text-muted, #949ba4); }
      button {
        font: inherit; border: none; border-radius: 3px; padding: 9px 18px;
        cursor: pointer; font-weight: 500;
      }
      .primary { background: var(--brand-500, #5865f2); color: #fff; }
      .primary:hover { background: var(--brand-560, #4752c4); }
      .secondary { background: var(--background-modifier-accent, #4e5058); color: #fff; }
      .secondary:hover { background: var(--background-modifier-hover, #5d6069); }
    `;
  }

  function panelMarkup() {
    return (
      '<style>' + panelStyles() + '</style>' +
      '<div class="wrap" id="wrap"><div class="inner">' +
      '<h1>Rustcord</h1>' +
      '<p class="desc">Оформление, снег и демонстрация экрана. Изменения видно сразу, сохраняются кнопкой.</p>' +

      '<div class="tabs" id="p-tabs">' +
      '<button type="button" class="tab-btn active" data-tab="look">Внешний вид</button>' +
      '<button type="button" class="tab-btn" data-tab="chat">Чат</button>' +
      '<button type="button" class="tab-btn" data-tab="stream">Демонстрация</button>' +
      '<button type="button" class="tab-btn" data-tab="net">Сеть</button>' +
      '</div>' +

      '<section class="tab active" data-tab-panel="look">' +
      '<div class="presets-row"><div class="presets" id="p-presets"></div>' +
      '<button type="button" class="ghost" id="p-reset-colors">Сбросить к пресету</button></div>' +

      '<h2>Цвета</h2>' +
      '<div class="group">' +
      '<div class="row"><div><div class="label">Акцент</div><div class="hint">Кнопки, ссылки, выделение</div></div>' +
      '<input id="p-accent" type="color"></div>' +
      '<div class="row"><div class="label">Основной фон</div><input id="p-bg1" type="color"></div>' +
      '<div class="row"><div class="label">Фон панелей</div><input id="p-bg2" type="color"></div>' +
      '<div class="row"><div class="label">Сайдбар и поля</div><input id="p-bg3" type="color"></div>' +
      '<div class="row"><div class="label">Текст</div><input id="p-text" type="color"></div>' +
      '</div>' +

      '<h2>Снег</h2>' +
      '<div class="group">' +
      '<div class="row"><div class="label">Снегопад</div><input class="switch" id="p-snow" type="checkbox"></div>' +
      '<div class="row"><div class="label">Стиль</div><select id="p-style">' +
      '<option value="telegram">Как в Telegram</option><option value="classic">Классика</option></select></div>' +
      '<div class="row"><div class="label">Плотность</div><input id="p-density" type="range" min="20" max="400" step="10"></div>' +
      '<div class="row"><div class="label">Скорость</div><input id="p-speed" type="range" min="0.2" max="3" step="0.1"></div>' +
      '<div class="row"><div class="label">Цвет снега</div><input id="p-snowcolor" type="color"></div>' +
      '</div>' +

      '<h2>Прочее</h2>' +
      '<div class="group">' +
      '<div class="row"><div class="label">Кастомизация включена</div>' +
      '<input class="switch" id="p-mods" type="checkbox"></div>' +
      '<div class="row"><div class="label">Масштаб интерфейса</div>' +
      '<input id="p-zoom" type="range" min="80" max="125" step="5"></div>' +
      '</div>' +
      '</section>' +

      '<section class="tab" data-tab-panel="chat">' +
      '<h2>Фон чата</h2>' +
      '<div class="group">' +
      '<div class="row"><div class="label">Градиент</div><select id="p-gradient">' +
      '<option value="">нет</option><option value="dawn">Рассвет</option><option value="ocean">Океан</option>' +
      '<option value="sunset">Закат</option><option value="forest">Лес</option><option value="graphite">Графит</option>' +
      '</select></div>' +
      '<div class="row"><div class="label">Узор</div><select id="p-pattern">' +
      '<option value="">нет</option><option value="dots">Точки</option><option value="diag">Диагональ</option>' +
      '<option value="lines">Линии</option></select></div>' +
      '<div class="row"><div><div class="label">Своя картинка</div><div class="hint">Ссылка https://…</div></div>' +
      '<input id="p-bg" type="url" placeholder="https://..."></div>' +
      '<div class="row"><div class="label">Размытие</div><input id="p-blur" type="range" min="0" max="30" step="1"></div>' +
      '<div class="row"><div class="label">Затемнение</div><input id="p-dim" type="range" min="0" max="85" step="5"></div>' +
      '</div>' +

      '<h2>Пузыри сообщений</h2>' +
      '<div class="group">' +
      '<div class="row"><div class="label">Включить пузыри</div>' +
      '<input class="switch" id="p-bubbles" type="checkbox"></div>' +
      '<div class="row"><div class="label">Цвет пузырей</div><input id="p-bubble-color" type="color"></div>' +
      '<div class="row"><div class="label">Скругление</div><input id="p-radius" type="range" min="2" max="24" step="1"></div>' +
      '<div class="row"><div class="label">Прозрачность</div><input id="p-bubble-opacity" type="range" min="20" max="100" step="5"></div>' +
      '</div>' +

      '<h2>Текст и ночь</h2>' +
      '<div class="group">' +
      '<div class="row"><div class="label">Размер текста</div><input id="p-font" type="range" min="85" max="130" step="5"></div>' +
      '<div class="row"><div class="label">Авто-ночь</div><input class="switch" id="p-night" type="checkbox"></div>' +
      '<div class="row"><div class="label">Ночь с</div><select id="p-night-from"></select></div>' +
      '<div class="row"><div class="label">до</div><select id="p-night-to"></select></div>' +
      '<div class="row"><div class="label">Ночная тема</div><select id="p-night-preset">' +
      '<option value="amoled">AMOLED</option><option value="midnight">Полночь</option><option value="nord">Nord</option>' +
      '</select></div>' +
      '</div>' +

      '<h2>Свой CSS</h2>' +
      '<div class="group"><div class="stack">' +
      '<textarea id="p-css" spellcheck="false"></textarea></div></div>' +
      '</section>' +

      '<section class="tab" data-tab-panel="stream">' +
      '<h2>Демонстрация экрана</h2>' +
      '<div class="group">' +
      '<div class="row"><div class="label">Качество</div><select id="p-screen">' +
      '<option value="1024,30,60">1024×576 · 30 fps</option>' +
      '<option value="1152,30,62">1152×648 · 30 fps</option>' +
      '<option value="1280,30,65">1280×720 · ~27 fps</option>' +
      '<option value="1600,30,70">1600×900 · ~17 fps</option>' +
      '</select></div>' +
      '<div class="row"><div><div class="label">Захватывать системный звук</div>' +
      '<div class="hint">По умолчанию выключено — не мешает играм</div></div>' +
      '<input class="switch" id="p-share-audio" type="checkbox"></div>' +
      '<div class="row"><div class="label">Задержка звука, мс</div>' +
      '<input id="p-audio-delay" type="range" min="-120" max="300" step="10"></div>' +
      '<div class="row"><div class="label">Высокое качество (стерео, 510 кбит/с)</div>' +
      '<input class="switch" id="p-audio-hq" type="checkbox"></div>' +
      '</div>' +
      '<p class="hint">Звук по умолчанию выключен. При включении захватывается системный звук в высоком качестве; для музыки выключи в Discord Krisp и AGC.</p>' +
      '</section>' +

      '<section class="tab" data-tab-panel="net">' +
      '<h2>Прокси</h2>' +
      '<div class="group">' +
      '<div class="row"><div><div class="label">Использовать прокси</div>' +
      '<div class="hint">Применяется после перезапуска клиента</div></div>' +
      '<input class="switch" id="p-proxy" type="checkbox"></div>' +
      '<div class="row"><div><div class="label">Адрес</div>' +
      '<div class="hint">socks5://user:pass@host:port или http://host:port</div></div>' +
      '<input id="p-proxy-url" type="text" placeholder="socks5://user:pass@host:port"></div>' +
      '<div class="row"><div><div class="label">Исключения</div>' +
      '<div class="hint">Через запятую: .local, 192.168.*</div></div>' +
      '<input id="p-proxy-bypass" type="text" placeholder=".local, 192.168.*"></div>' +
      '</div>' +
      '<p class="hint">Поддерживаются прокси с логином и паролем (в адресе: user:pass@host:port). ' +
      'Сохрани настройки и перезапусти клиент.</p>' +
      '<div class="footer" style="border-top:none;margin-top:8px;padding-top:8px">' +
      '<span class="status" id="p-net-status"></span>' +
      '<button class="secondary" id="p-restart">Перезапустить клиент</button>' +
      '</div>' +
      '</section>' +

      '<div class="footer"><span class="status" id="p-status"></span>' +
      '<button class="secondary" id="p-close">Закрыть</button>' +
      '<button class="primary" id="p-save">Применить</button></div>' +
      '</div></div>'
    );
  }

  function ensurePanel() {
    let host = document.getElementById(PANEL_ID);
    if (host) return host;

    host = document.createElement('div');
    host.id = PANEL_ID;
    host.style.cssText = 'position:absolute;inset:0;z-index:5;display:none;';
    document.documentElement.appendChild(host);

    const root = host.attachShadow({ mode: 'open' });
    root.innerHTML = panelMarkup();

    root.querySelectorAll('h2').forEach((heading) => {
      const label = heading.textContent.trim();
      const icon = SECTION_ICONS[label];
      if (!icon) return;
      heading.innerHTML = '<span class="h2-icon">' + icon + '</span><span>' + label + '</span>';
    });

    if (PLATFORM !== 'windows') {
      const streamPanel = root.querySelector('[data-tab-panel="stream"]');
      if (streamPanel) {
        const note = document.createElement('p');
        note.className = 'hint';
        note.textContent =
          'На Linux: демонстрация экрана в X11 — напрямую, в Wayland (Hyprland) — через grim ' +
          '(pacman -S grim). Системный звук (по умолчанию выключен) — PulseAudio/PipeWire.';
        streamPanel.insertBefore(note, streamPanel.firstChild);
      }
    }

    const q = (id) => root.getElementById(id);
    let savedOnce = false;
    let previewTimer = 0;

    const hourOptions = Array.from({ length: 24 }, (_, hour) => {
      const label = String(hour).padStart(2, '0') + ':00';
      return '<option value="' + hour + '">' + label + '</option>';
    }).join('');
    q('p-night-from').innerHTML = hourOptions;
    q('p-night-to').innerHTML = hourOptions;

    const close = () => {
      unmountPanel(host);
      if (!savedOnce && panelBaseline) apply(panelBaseline);
      panelBaseline = null;
      savedOnce = false;
    };
    host.__rcClose = close;
    q('p-close').onclick = close;
    root.getElementById('wrap').addEventListener('click', (event) => {
      if (event.target && event.target.id === 'wrap') close();
    });

    const buildNext = () => {
      const colorsState = state.colors || {};
      const snowState = state.snow || {};
      return {
        modsEnabled: q('p-mods').checked,
        zoom: Number(q('p-zoom').value) / 100,
        fontScale: Number(q('p-font').value),
        colors: {
          preset: 'custom',
          accent: q('p-accent').value,
          bgPrimary: q('p-bg1').value,
          bgSecondary: q('p-bg2').value,
          bgTertiary: q('p-bg3').value,
          text: q('p-text').value,
          muted: colorsState.muted || '#949ba4',
        },
        snow: {
          enabled: q('p-snow').checked,
          style: q('p-style').value,
          density: Number(q('p-density').value),
          speed: Number(q('p-speed').value),
          size: snowState.size || 1.6,
          wind: snowState.wind || 0.6,
          color: q('p-snowcolor').value,
        },
        custom: {
          background: q('p-bg').value.trim(),
          css: q('p-css').value,
          dim: Number(q('p-dim').value) / 100,
          blur: Number(q('p-blur').value),
          gradient: q('p-gradient').value,
          pattern: q('p-pattern').value,
        },
        bubbles: {
          enabled: q('p-bubbles').checked,
          radius: Number(q('p-radius').value),
          opacity: Number(q('p-bubble-opacity').value) / 100,
          color: q('p-bubble-color').value,
        },
        autoNight: {
          enabled: q('p-night').checked,
          from: Number(q('p-night-from').value),
          to: Number(q('p-night-to').value),
          preset: q('p-night-preset').value,
        },
        screen: (() => {
          const parts = q('p-screen').value.split(',').map(Number);
          return {
            width: parts[0] || 1152,
            fps: parts[1] || 30,
            quality: parts[2] || 62,
          };
        })(),
        shareAudio: q('p-share-audio').checked,
        audioDelayMs: Number(q('p-audio-delay').value),
        audioHq: q('p-audio-hq').checked,
        proxy: {
          enabled: q('p-proxy').checked,
          url: q('p-proxy-url').value.trim(),
          bypass: q('p-proxy-bypass').value.trim(),
        },
      };
    };

    const applyPreview = () => apply(buildNext());

    const schedulePreview = (event) => {
      const target = event && event.target;
      if (target && target.type === 'color') {
        root.querySelectorAll('.chip').forEach((chip) => chip.classList.remove('active'));
      }
      window.clearTimeout(previewTimer);
      previewTimer = window.setTimeout(applyPreview, 120);
    };

    root.querySelectorAll('input, select, textarea').forEach((el) => {
      el.addEventListener('input', schedulePreview);
      el.addEventListener('change', schedulePreview);
    });

    const presetsBox = q('p-presets');
    Object.entries(PRESETS).forEach(([key, preset]) => {
      const chip = document.createElement('button');
      chip.type = 'button';
      chip.className = 'chip';
      chip.dataset.preset = key;
      chip.innerHTML =
        '<span class="dots">' +
        '<b style="background:' + preset.accent + '"></b>' +
        '<b style="background:' + preset.bgSecondary + '"></b>' +
        '<b style="background:' + preset.bgPrimary + '"></b>' +
        '</span>' +
        preset.name;
      chip.addEventListener('click', () => {
        q('p-accent').value = preset.accent;
        q('p-bg1').value = preset.bgPrimary;
        q('p-bg2').value = preset.bgSecondary;
        q('p-bg3').value = preset.bgTertiary;
        q('p-text').value = preset.text;
        host.dataset.activePreset = key;
        markActivePreset(root, key);
        applyPreview();
      });
      presetsBox.appendChild(chip);
    });

    q('p-reset-colors').onclick = () => {
      const key = host.dataset.activePreset || 'discord';
      const preset = PRESETS[key] || PRESETS.discord;
      q('p-accent').value = preset.accent;
      q('p-bg1').value = preset.bgPrimary;
      q('p-bg2').value = preset.bgSecondary;
      q('p-bg3').value = preset.bgTertiary;
      q('p-text').value = preset.text;
      markActivePreset(root, key);
      applyPreview();
      q('p-status').textContent = 'Цвета сброшены к пресету';
    };

    const tabButtons = Array.from(root.querySelectorAll('.tab-btn'));
    tabButtons.forEach((button) => {
      button.addEventListener('click', () => {
        tabButtons.forEach((b) => b.classList.toggle('active', b === button));
        root.querySelectorAll('.tab').forEach((panel) => {
          panel.classList.toggle('active', panel.dataset.tabPanel === button.dataset.tab);
        });
      });
    });

    q('p-save').onclick = async () => {
      const next = buildNext();
      const statusEl = q('p-status');      try {
        if (!window.__TAURI__ || !window.__TAURI__.core) throw new Error('ipc off');
        await window.__TAURI__.core.invoke('save_settings', { settings: next });
        statusEl.textContent = 'Сохранено ✓';
      } catch (err) {
        try {
          localStorage.setItem('rustcord.settings', JSON.stringify(next));
        } catch (_) {}
        statusEl.textContent = 'Применено локально (не сохранено на диск)';
      }
      savedOnce = true;
      apply(next);
    };

    q('p-restart').onclick = async () => {
      const statusEl = q('p-net-status');
      statusEl.textContent = 'Перезапускаю…';
      try {
        if (window.__TAURI__ && window.__TAURI__.core) {
          await window.__TAURI__.core.invoke('save_settings', { settings: buildNext() });
          await window.__TAURI__.core.invoke('restart_client');
        }
      } catch (err) {
        statusEl.textContent = 'Ошибка: ' + String(err);
      }
    };

    return host;
  }

  function findSettingsContent() {
    const nav = findSettingsNav();
    if (!nav) return null;

    // Идём от навигации вверх и ищем первый крупный соседний блок —
    // это и есть область контента настроек Discord.
    let node = nav;
    while (node && node.parentElement && node !== document.body) {
      const parent = node.parentElement;
      for (const sibling of parent.children) {
        if (sibling === node || sibling.contains(nav)) continue;
        const rect = sibling.getBoundingClientRect();
        if (rect.width > 300 && rect.height > 250) {
          return sibling;
        }
      }
      node = parent;
    }
    return null;
  }

  function mountPanel(host) {
    const content = findSettingsContent();
    const wrapEl = host.shadowRoot.getElementById('wrap');
    host.style.display = 'block';

    if (!content) {
      // Настройки Discord не найдены — показываем поверх, как раньше.
      host.style.cssText = 'position:fixed;inset:0;z-index:2147483200;display:block;';
      wrapEl.classList.add('overlay');
      return;
    }

    content.appendChild(host);
    host.style.cssText = 'position:absolute;inset:0;z-index:5;display:block;';
    wrapEl.classList.remove('overlay');

    host.__rcPrev = Array.from(content.children).filter((el) => el !== host);
    host.__rcPrev.forEach((el) => {
      el.style.display = 'none';
    });
    content.style.position = 'relative';
  }

  function unmountPanel(host) {
    host.style.display = 'none';
    (host.__rcPrev || []).forEach((el) => {
      if (el && el.style) el.style.display = '';
    });
    host.__rcPrev = null;
    if (host.parentElement && host.parentElement !== document.documentElement) {
      document.documentElement.appendChild(host);
    }
    host.style.cssText = 'position:absolute;inset:0;z-index:5;display:none;';
  }

  function markActivePreset(root, presetKey) {
    const accent = String((root.getElementById('p-accent') || {}).value || '').toLowerCase();
    const bg1 = String((root.getElementById('p-bg1') || {}).value || '').toLowerCase();
    root.querySelectorAll('.chip').forEach((chip) => {
      const preset = PRESETS[chip.dataset.preset];
      const matches = presetKey
        ? chip.dataset.preset === presetKey
        : !!preset &&
          preset.accent.toLowerCase() === accent &&
          preset.bgPrimary.toLowerCase() === bg1;
      chip.classList.toggle('active', matches);
    });
  }

  function openPanel() {
    const host = ensurePanel();
    const root = host.shadowRoot;
    const q = (id) => root.getElementById(id);
    const c = state.colors || {};
    const s = state.snow || {};
    const cu = state.custom || {};

    q('p-mods').checked = state.modsEnabled !== false;
    q('p-accent').value = color(c.accent, BASE.accent);
    q('p-bg1').value = color(c.bgPrimary, BASE.bgPrimary);
    q('p-bg2').value = color(c.bgSecondary, BASE.bgSecondary);
    q('p-bg3').value = color(c.bgTertiary, BASE.bgTertiary);
    q('p-text').value = color(c.text, BASE.text);
    q('p-snow').checked = !!s.enabled;
    q('p-style').value = s.style === 'classic' ? 'classic' : 'telegram';
    q('p-density').value = Number(s.density) || 120;
    q('p-speed').value = Number(s.speed) || 1;
    q('p-snowcolor').value = color(s.color, '#ffffff');
    q('p-zoom').value = Math.round((Number(state.zoom) || 1) * 100);
    q('p-gradient').value = cu.gradient || '';
    q('p-pattern').value = cu.pattern || '';
    q('p-blur').value = Math.round(Number(cu.blur) || 0);
    const dimValue = Number(cu.dim);
    q('p-dim').value = Math.round((Number.isFinite(dimValue) ? dimValue : 0.35) * 100);

    const bub = state.bubbles || {};
    q('p-bubbles').checked = !!bub.enabled;
    q('p-bubble-color').value = color(bub.color, '#2b2d31');
    q('p-radius').value = Math.round(Number(bub.radius) || 12);
    const bubbleOpacity = Number(bub.opacity);
    q('p-bubble-opacity').value = Math.round(
      (Number.isFinite(bubbleOpacity) ? bubbleOpacity : 0.85) * 100
    );

    q('p-font').value = Math.round(Number(state.fontScale) || 100);

    const night = state.autoNight || {};
    q('p-night').checked = !!night.enabled;
    q('p-night-from').value = String(Number.isFinite(Number(night.from)) ? Number(night.from) : 22);
    q('p-night-to').value = String(Number.isFinite(Number(night.to)) ? Number(night.to) : 7);
    q('p-night-preset').value = night.preset || 'midnight';

    const screen = state.screen || {};
    const screenValue = [
      screen.width || 1152,
      screen.fps || 30,
      screen.quality || 62,
    ].join(',');
    const screenSelect = q('p-screen');
    screenSelect.value = Array.from(screenSelect.options).some((o) => o.value === screenValue)
      ? screenValue
      : '1152,30,62';
    q('p-share-audio').checked = state.shareAudio === true;
    q('p-audio-delay').value = String(Number(state.audioDelayMs) || 0);
    q('p-audio-hq').checked = state.audioHq !== false;

    const proxy = state.proxy || {};
    q('p-proxy').checked = !!proxy.enabled;
    q('p-proxy-url').value = proxy.url || '';
    q('p-proxy-bypass').value = proxy.bypass || '';

    q('p-bg').value = /^https?:\/\//i.test(cu.background || '') ? cu.background : '';
    q('p-css').value = cu.css || '';
    q('p-status').textContent = '';

    panelBaseline = JSON.parse(JSON.stringify(state));
    markActivePreset(root);
    const activeChip = root.querySelector('.chip.active');
    host.dataset.activePreset = activeChip ? activeChip.dataset.preset : 'discord';

    mountPanel(host);
  }

  // Вызывается из Rust при сохранении настроек — без перезагрузки страницы.
  if (IS_TOP) {
    window.__RC_APPLY__ = apply;
    window.__RC_OPEN_PANEL__ = openPanel;
  }

  // Нативные штуки: хоткеи mute/deafen, уведомления, счётчик непрочитанных.
  function installNativeBridge() {
    const invokeNative = (command, args) => {
      const api = window.__TAURI__ && window.__TAURI__.core;
      return api ? api.invoke(command, args) : Promise.reject(new Error('ipc'));
    };

    window.__RC_TOGGLE__ = (action) => {
      const patterns =
        action === 'mute'
          ? [/отключить микрофон/i, /включить микрофон/i, /^mute$/i, /^unmute$/i, /mute microphone/i]
          : [/отключить звук/i, /включить звук/i, /^deafen$/i, /^undeafen$/i, /наушник/i];
      const nodes = document.querySelectorAll('button[aria-label], [role="button"][aria-label]');
      for (const node of nodes) {
        const label = node.getAttribute('aria-label') || '';
        if (patterns.some((re) => re.test(label))) {
          node.click();
          return label;
        }
      }
      return null;
    };

    // Уведомления Discord -> системные (Windows toast / Linux).
    try {
      const NativeNotification = function (title, options) {
        const opts = options || {};
        invokeNative('native_notify', {
          title: String(title || ''),
          body: String(opts.body || ''),
        }).catch(() => {});
        this.title = title;
        this.body = opts.body || '';
        this.onclick = null;
        this.onclose = null;
      };
      NativeNotification.permission = 'granted';
      NativeNotification.requestPermission = () => Promise.resolve('granted');
      NativeNotification.prototype.close = function () {};
      window.Notification = NativeNotification;
    } catch (_) {}

    // «(5) Discord» в заголовке -> подсказка трея.
    let lastCount = -1;
    window.setInterval(() => {
      const match = /^\((\d+)\)/.exec(document.title || '');
      const count = match ? parseInt(match[1], 10) : 0;
      if (count !== lastCount) {
        lastCount = count;
        invokeNative('set_unread', { count }).catch(() => {});
      }
    }, 4000);
  }

  function boot() {
    if (!IS_TOP) {
      // Во фреймах нужен только перехват демонстрации экрана.
      if (PLATFORM === 'windows') installScreenShareShim();
      return;
    }
    apply(state);
    installPeerConnectionPatch();
    installNativeBridge();
    if (PLATFORM === 'windows') installScreenShareShim();
    // Discord пересоздаёт узлы при навигации внутри SPA — возвращаем свои элементы.
    window.setInterval(() => {
      if (!modsOn()) return;
      applyTheme();
      applyCustom();
      if (!canvas && snow().enabled) startSnow();
    }, 3000);

    // Пункт «Rustcord» в левом меню настроек Discord.
    window.setInterval(() => {
      if (!modsOn()) return;
      ensureEntry();
      // Пока открыты настройки, снег не должен сыпаться поверх окна.
      if (canvas) {
        canvas.style.display = findSettingsNav() ? 'none' : '';
      }
    }, 800);

    document.addEventListener(
      'keydown',
      (event) => {
        if (event.key !== 'Escape') return;
        const host = document.getElementById(PANEL_ID);
        if (host && host.style.display !== 'none') {
          if (host.__rcClose) host.__rcClose();
          else host.style.display = 'none';
        }
      },
      true
    );
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', boot, { once: true });
  } else {
    boot();
  }
})();
