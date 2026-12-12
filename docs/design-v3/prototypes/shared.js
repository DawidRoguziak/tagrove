/* Tagrove Design System v3.1 — Interactive Prototype Engine
 * Manages live 8-theme switching (4 palettes x Light/Dark, default: indigo + dark),
 * Reduced Motion, Universal Smart Tooltip Engine (450ms/100ms/600ms warmup),
 * Disclosures, Sliders, Segmented Controls (w/ arrow keys), Switches, Escape Layer Stack,
 * Tagrove SVG logos, GPUI 16 color presets, upgraded toasts, and synthetic artwork.
 */

window.TagroveV3 = (() => {
  const PALETTES = {
    indigo: {
      name: 'Indigo & Amber',
      frame: ['#818CF8', '#4F46E5'],
      tag: ['#FBBF24', '#D97706'],
      swatches: ['#5558E6', '#F59E0B', '#161820']
    },
    primer: {
      name: 'Primer',
      frame: ['#58A6FF', '#0969DA'],
      tag: ['#56D364', '#1A7F37'],
      swatches: ['#1F6FEB', '#3FB950', '#161B22']
    },
    obsidian: {
      name: 'Obsidian',
      frame: ['#60A5FA', '#1D4ED8'],
      tag: ['#FB7185', '#BE123C'],
      swatches: ['#3B66F5', '#FB7185', '#08080B']
    },
    'teal-coral': {
      name: 'Teal & Coral',
      frame: ['#2DD4BF', '#0F766E'],
      tag: ['#FB7185', '#BE123C'],
      swatches: ['#14B8A6', '#FB7185', '#151D22']
    }
  };

  /* Canonical 16 GPUI ColorPicker PRESETS (media_tagger_client::controls::color_picker::PRESETS) */
  const COLOR_PRESETS = [
    '#EF4444', '#F97316', '#EAB308', '#84CC16',
    '#22C55E', '#14B8A6', '#06B6D4', '#3B82F6',
    '#6366F1', '#A855F7', '#EC4899', '#92400E',
    '#FFFFFF', '#D1D5DB', '#6B7280', '#000000'
  ];

  function contrastText(hex) {
    const clean = String(hex || '').replace('#', '').slice(0, 6);
    if (clean.length !== 6) return '#FFFFFF';
    const r = parseInt(clean.slice(0, 2), 16) / 255;
    const g = parseInt(clean.slice(2, 4), 16) / 255;
    const b = parseInt(clean.slice(4, 6), 16) / 255;
    const lin = (c) => (c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4));
    const L = 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
    return L > 0.36 ? '#111318' : '#FFFFFF';
  }

  function logoSvg(paletteKey, size = 20) {
    const p = PALETTES[paletteKey] || PALETTES.indigo;
    const uid = `tg-${paletteKey}-${Math.random().toString(36).slice(2, 7)}`;
    return `
      <svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 512 512" fill="none" aria-hidden="true">
        <defs>
          <linearGradient id="${uid}-f" x1="72" y1="88" x2="360" y2="376" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stop-color="${p.frame[0]}"/>
            <stop offset="100%" stop-color="${p.frame[1]}"/>
          </linearGradient>
          <linearGradient id="${uid}-t" x1="242" y1="204" x2="444" y2="412" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stop-color="${p.tag[0]}"/>
            <stop offset="100%" stop-color="${p.tag[1]}"/>
          </linearGradient>
          <mask id="${uid}-m">
            <rect width="512" height="512" fill="white"/>
            <path d="M254 208h92c9 0 17.6 3.6 24 10l64 64c13.2 13.2 13.2 34.8 0 48l-68 68c-13.2 13.2-34.8 13.2-48 0l-64-64c-6.4-6.4-10-15-10-24v-92c0-5.5 4.5-10 10-10Z" fill="black" stroke="black" stroke-width="26" stroke-linejoin="round"/>
          </mask>
        </defs>
        <g mask="url(#${uid}-m)">
          <rect x="74" y="90" width="284" height="284" rx="56" stroke="url(#${uid}-f)" stroke-width="22"/>
          <g transform="translate(64 88) scale(0.22)">
            <path fill="url(#${uid}-f)" fill-rule="evenodd" d="M276 256h204l-56 168H276a84 84 0 1 1 0-168Zm0 55a29 29 0 1 0 0 58 29 29 0 0 0 0-58ZM544 256h204a84 84 0 1 1 0 168H600l-56-168Zm204 55a29 29 0 1 0 0 58 29 29 0 0 0 0-58ZM428 468l84-28 84 28v224a84 84 0 1 1-168 0V468Zm84 195a29 29 0 1 0 0 58 29 29 0 0 0 0-58Z"/>
          </g>
        </g>
        <path fill="url(#${uid}-t)" fill-rule="evenodd" d="M254 208h92c9 0 17.6 3.6 24 10l64 64c13.2 13.2 13.2 34.8 0 48l-68 68c-13.2 13.2-34.8 13.2-48 0l-64-64c-6.4-6.4-10-15-10-24v-92c0-5.5 4.5-10 10-10Zm40 42a18 18 0 1 0 0 36 18 18 0 0 0 0-36Z"/>
      </svg>`;
  }

  /* ========================================================================
     THEME & PREFERENCE STATE (Default: indigo + dark)
     ======================================================================== */
  function getState() {
    const params = new URLSearchParams(window.location.search);
    return {
      palette: params.get('palette') || localStorage.getItem('tg_v3_palette') || 'indigo',
      mode: params.get('mode') || localStorage.getItem('tg_v3_mode') || 'dark',
      reducedMotion: localStorage.getItem('tg_v3_reduced_motion') === 'true'
    };
  }

  function applyState(next = {}) {
    const state = { ...getState(), ...next };
    if (!PALETTES[state.palette]) state.palette = 'indigo';
    if (state.mode !== 'light' && state.mode !== 'dark') state.mode = 'dark';

    document.documentElement.setAttribute('data-palette', state.palette);
    document.documentElement.setAttribute('data-mode', state.mode);
    document.documentElement.setAttribute('data-reduced-motion', String(state.reducedMotion));

    localStorage.setItem('tg_v3_palette', state.palette);
    localStorage.setItem('tg_v3_mode', state.mode);
    localStorage.setItem('tg_v3_reduced_motion', String(state.reducedMotion));

    document.querySelectorAll('[data-brand-logo]').forEach((el) => {
      const size = Number(el.getAttribute('data-brand-logo')) || 20;
      el.innerHTML = logoSvg(state.palette, size);
    });

    const palSel = document.getElementById('proto-palette-select');
    if (palSel) palSel.value = state.palette;
    const modeBtn = document.getElementById('proto-mode-btn');
    if (modeBtn) modeBtn.textContent = state.mode === 'dark' ? 'Dark' : 'Light';
    const rmBtn = document.getElementById('proto-rm-btn');
    if (rmBtn) {
      rmBtn.classList.toggle('is-on', state.reducedMotion);
      rmBtn.textContent = state.reducedMotion ? 'Motion: Off' : 'Motion: On';
    }

    window.dispatchEvent(new CustomEvent('tagrove:theme', { detail: state }));
  }

  /* ========================================================================
     ESCAPE LAYER STACK (Mirrors GPUI ui::layers top-layer dismiss)
     ======================================================================== */
  const layerStack = [];

  function registerLayer(id, onDismiss) {
    unregisterLayer(id);
    layerStack.push({ id, onDismiss });
  }

  function unregisterLayer(id) {
    const idx = layerStack.findIndex((l) => l.id === id);
    if (idx !== -1) layerStack.splice(idx, 1);
  }

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && layerStack.length > 0) {
      const top = layerStack[layerStack.length - 1];
      e.preventDefault();
      top.onDismiss();
    }
  });

  /* ========================================================================
     UNIVERSAL SMART TOOLTIP ENGINE
     450ms cold / 100ms warm / 600ms cooldown / 90ms fade+3px slide /
     0ms instant dismiss on pointerdown, wheel, keydown / 200ms focus-visible
     ======================================================================== */
  const TIP_TIMING = {
    cold: 450,
    warm: 100,
    cooldown: 600,
    focus: 200,
    exit: 70,
    gap: 6,
    margin: 8
  };

  let tipEl = null;
  let tipTarget = null;
  let tipVisible = false;
  let tipLiveMode = false;
  let tipTimer = null;
  let tipExitTimer = null;
  let tipLastClosedAt = 0;
  let tipPointerDown = false;
  let tipKeyboardModality = false;
  let tipMounted = false;

  function ensureTipPortal() {
    if (tipEl) return tipEl;
    tipEl = document.createElement('div');
    tipEl.className = 'tg-tooltip';
    tipEl.setAttribute('role', 'tooltip');
    tipEl.setAttribute('aria-hidden', 'true');
    document.body.appendChild(tipEl);
    return tipEl;
  }

  function upgradeNativeTitle(el) {
    if (!el || el.nodeType !== 1) return;
    if (el.hasAttribute('title')) {
      const raw = el.getAttribute('title');
      if (raw && !el.hasAttribute('data-tip')) {
        el.setAttribute('data-tip', raw);
      }
      el.removeAttribute('title');
    }
  }

  function findTipOwner(node) {
    if (!node || node.nodeType !== 1) return null;
    const owner = node.closest('[data-tip], [title]');
    if (!owner) return null;
    upgradeNativeTitle(owner);
    const label = owner.getAttribute('data-tip');
    return label && label.trim() ? owner : null;
  }

  function readTipSpec(el) {
    return {
      label: (el.getAttribute('data-tip') || '').trim(),
      desc: (el.getAttribute('data-tip-desc') || '').trim(),
      kbd: (el.getAttribute('data-tip-kbd') || '').trim(),
      pos: el.getAttribute('data-tip-pos') || 'bottom',
      mono: el.getAttribute('data-tip-mono') === 'true'
    };
  }

  function escapeHtml(str) {
    return str
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;');
  }

  function renderTipContent(spec) {
    const portal = ensureTipPortal();
    portal.classList.toggle('has-desc', Boolean(spec.desc));
    portal.classList.toggle('is-mono', Boolean(spec.mono));
    const kbdHtml = spec.kbd ? `<span class="tg-tooltip-kbd">${escapeHtml(spec.kbd)}</span>` : '';
    const descHtml = spec.desc ? `<div class="tg-tooltip-desc">${escapeHtml(spec.desc)}</div>` : '';
    portal.innerHTML = `<div class="tg-tooltip-row"><span class="tg-tooltip-label">${escapeHtml(spec.label)}</span>${kbdHtml}</div>${descHtml}`;
  }

  function positionTip(el, preferredPos = 'bottom') {
    const portal = ensureTipPortal();
    const rect = el.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const gap = TIP_TIMING.gap;
    const m = TIP_TIMING.margin;

    // Measure naturally off-screen if needed
    portal.style.left = '0px';
    portal.style.top = '0px';
    const w = portal.offsetWidth;
    const h = portal.offsetHeight;

    const fits = {
      bottom: rect.bottom + gap + h + m <= vh,
      top: rect.top - gap - h - m >= 0,
      right: rect.right + gap + w + m <= vw,
      left: rect.left - gap - w - m >= 0
    };
    const flip = { bottom: 'top', top: 'bottom', right: 'left', left: 'right' };
    let pos = preferredPos;
    if (!fits[pos] && fits[flip[pos]]) {
      pos = flip[pos];
    }

    let left = 0;
    let top = 0;
    if (pos === 'bottom') {
      top = rect.bottom + gap;
      left = rect.left + (rect.width - w) / 2;
    } else if (pos === 'top') {
      top = rect.top - gap - h;
      left = rect.left + (rect.width - w) / 2;
    } else if (pos === 'right') {
      left = rect.right + gap;
      top = rect.top + (rect.height - h) / 2;
    } else {
      left = rect.left - gap - w;
      top = rect.top + (rect.height - h) / 2;
    }

    left = Math.max(m, Math.min(vw - w - m, left));
    top = Math.max(m, Math.min(vh - h - m, top));

    portal.setAttribute('data-pos', pos);
    portal.style.left = `${Math.round(left)}px`;
    portal.style.top = `${Math.round(top)}px`;
  }

  function isWarm() {
    return tipVisible || (Date.now() - tipLastClosedAt) < TIP_TIMING.cooldown;
  }

  function clearTipTimers() {
    if (tipTimer) { clearTimeout(tipTimer); tipTimer = null; }
    if (tipExitTimer) { clearTimeout(tipExitTimer); tipExitTimer = null; }
  }

  function openTip(el, warm = false) {
    if (!el || !document.contains(el)) return;
    const spec = readTipSpec(el);
    if (!spec.label) return;
    clearTipTimers();

    const portal = ensureTipPortal();
    portal.classList.remove('is-exiting');
    portal.classList.toggle('is-warm', warm);
    renderTipContent(spec);
    positionTip(el, spec.pos);

    if (!tipVisible) {
      // Force initial offset frame so 90ms fade + 3px slide plays cleanly
      portal.classList.remove('is-visible');
      void portal.offsetWidth;
    }
    portal.classList.add('is-visible');
    portal.setAttribute('aria-hidden', 'false');
    tipVisible = true;
    tipTarget = el;
  }

  function hideTooltip(instant = true) {
    clearTipTimers();
    tipLiveMode = false;
    if (!tipEl) return;
    if (tipVisible) {
      tipLastClosedAt = Date.now();
    }
    tipVisible = false;
    tipTarget = null;
    tipEl.setAttribute('aria-hidden', 'true');

    const reduced = document.documentElement.getAttribute('data-reduced-motion') === 'true';
    if (instant || reduced) {
      tipEl.classList.remove('is-visible', 'is-exiting', 'is-warm');
      return;
    }
    tipEl.classList.remove('is-visible');
    tipEl.classList.add('is-exiting');
    tipExitTimer = setTimeout(() => {
      if (tipEl) tipEl.classList.remove('is-exiting', 'is-warm');
    }, TIP_TIMING.exit);
  }

  function refreshTooltip(el) {
    if (!tipVisible || !el || el !== tipTarget) return;
    const spec = readTipSpec(el);
    if (!spec.label) {
      hideTooltip(true);
      return;
    }
    renderTipContent(spec);
    positionTip(el, spec.pos);
  }

  function showLiveTooltip(el, label, desc = '', pos) {
    if (!el) return;
    clearTipTimers();
    tipLiveMode = true;
    const spec = {
      label: String(label || '').trim(),
      desc: String(desc || '').trim(),
      kbd: '',
      pos: pos || el.getAttribute('data-tip-pos') || 'top',
      mono: false
    };
    if (!spec.label) return;
    const portal = ensureTipPortal();
    portal.classList.remove('is-exiting');
    portal.classList.add('is-warm');
    renderTipContent(spec);
    positionTip(el, spec.pos);
    portal.classList.add('is-visible');
    portal.setAttribute('aria-hidden', 'false');
    tipVisible = true;
    tipTarget = el;
  }

  function initTooltips() {
    if (tipMounted) return;
    tipMounted = true;

    // Proactively strip any legacy title attributes already in DOM
    document.querySelectorAll('[title]').forEach(upgradeNativeTitle);

    document.addEventListener('pointerover', (e) => {
      if (tipPointerDown && !tipLiveMode) return;
      const owner = findTipOwner(e.target);
      if (!owner) return;
      if (owner === tipTarget && (tipVisible || tipTimer)) return;
      clearTipTimers();
      const warm = isWarm();
      tipTarget = owner;
      tipTimer = setTimeout(() => {
        if (!tipPointerDown && tipTarget === owner) {
          openTip(owner, warm);
        }
      }, warm ? TIP_TIMING.warm : TIP_TIMING.cold);
    });

    document.addEventListener('pointerout', (e) => {
      if (tipLiveMode) return;
      if (!tipTarget) return;
      const next = e.relatedTarget ? findTipOwner(e.relatedTarget) : null;
      if (next === tipTarget) return;
      if (tipVisible) {
        hideTooltip(false);
      } else {
        clearTipTimers();
        tipTarget = null;
      }
    });

    document.addEventListener('pointerdown', () => {
      tipKeyboardModality = false;
      tipPointerDown = true;
      if (!tipLiveMode) hideTooltip(true);
    }, true);

    const clearPointerHeld = () => {
      tipPointerDown = false;
      if (tipLiveMode) hideTooltip(true);
    };
    window.addEventListener('pointerup', clearPointerHeld, true);
    window.addEventListener('pointercancel', clearPointerHeld, true);

    document.addEventListener('wheel', () => hideTooltip(true), { capture: true, passive: true });
    document.addEventListener('scroll', () => {
      if (tipVisible && !tipLiveMode) hideTooltip(true);
    }, { capture: true, passive: true });

    document.addEventListener('keydown', () => {
      tipKeyboardModality = true;
      hideTooltip(true);
    }, true);

    document.addEventListener('focusin', (e) => {
      if (!tipKeyboardModality) return;
      const owner = findTipOwner(e.target);
      if (!owner) return;
      if (owner.matches && !owner.matches(':focus-visible')) return;
      clearTipTimers();
      tipTarget = owner;
      tipTimer = setTimeout(() => {
        if (tipTarget === owner && document.activeElement === owner) {
          openTip(owner, false);
        }
      }, TIP_TIMING.focus);
    });

    document.addEventListener('focusout', () => {
      if (tipVisible || tipTimer) hideTooltip(true);
    });

    window.addEventListener('blur', () => hideTooltip(true));
  }

  /* ========================================================================
     DOCKED NON-OVERLAPPING PROTOTYPE BAR
     ======================================================================== */
  function mountProtoBar(currentPage) {
    document.body.classList.add('has-proto-bar');
    const collapsed = localStorage.getItem('tg_v3_proto_collapsed') === 'true';
    document.body.classList.toggle('proto-bar-collapsed', collapsed);

    const bar = document.createElement('div');
    bar.className = `proto-bar${collapsed ? ' is-collapsed' : ''}`;
    bar.innerHTML = `
      <div class="proto-bar-group">
        <button id="proto-collapse-btn" class="proto-pill-btn" type="button"
          data-tip="${collapsed ? 'Expand prototype bar' : 'Collapse prototype bar'}"
          data-tip-pos="top"
          style="font-weight:600;color:var(--text-primary);">${collapsed ? 'v3 ▸' : 'Tagrove v3.1'}</button>
        <div class="proto-bar-group proto-bar-collapsible">
          <a href="index.html" class="${currentPage === 'index' ? 'is-current' : ''}">Design Kit</a>
          <a href="gallery.html" class="${currentPage === 'gallery' ? 'is-current' : ''}">Gallery</a>
          <a href="lightbox.html" class="${currentPage === 'lightbox' ? 'is-current' : ''}">Lightbox</a>
          <a href="settings.html" class="${currentPage === 'settings' ? 'is-current' : ''}">Settings</a>
        </div>
      </div>
      <div class="proto-bar-group proto-bar-collapsible">
        <select id="proto-palette-select" class="proto-select" aria-label="Palette" data-tip="Switch color palette" data-tip-pos="top">
          <option value="indigo">Indigo & Amber</option>
          <option value="primer">Primer</option>
          <option value="obsidian">Obsidian</option>
          <option value="teal-coral">Teal & Coral</option>
        </select>
        <button id="proto-mode-btn" class="proto-pill-btn" type="button" data-tip="Toggle Light / Dark mode" data-tip-pos="top">Dark</button>
        <button id="proto-rm-btn" class="proto-pill-btn" type="button" data-tip="Toggle Reduced Motion (0ms transitions)" data-tip-pos="top">Motion: On</button>
      </div>
    `;
    document.body.appendChild(bar);

    const collapseBtn = bar.querySelector('#proto-collapse-btn');
    collapseBtn.addEventListener('click', () => {
      const next = !bar.classList.contains('is-collapsed');
      bar.classList.toggle('is-collapsed', next);
      document.body.classList.toggle('proto-bar-collapsed', next);
      localStorage.setItem('tg_v3_proto_collapsed', String(next));
      collapseBtn.textContent = next ? 'v3 ▸' : 'Tagrove v3.1';
      collapseBtn.setAttribute('data-tip', next ? 'Expand prototype bar' : 'Collapse prototype bar');
      hideTooltip(true);
      window.dispatchEvent(new Event('resize'));
    });

    bar.querySelector('#proto-palette-select').addEventListener('change', (e) => {
      applyState({ palette: e.target.value });
    });
    bar.querySelector('#proto-mode-btn').addEventListener('click', () => {
      const cur = getState().mode;
      applyState({ mode: cur === 'dark' ? 'light' : 'dark' });
    });
    bar.querySelector('#proto-rm-btn').addEventListener('click', () => {
      applyState({ reducedMotion: !getState().reducedMotion });
    });

    initTooltips();
  }

  /* ========================================================================
     SHARED CONTROL INITIALIZERS (Segmented, Switches, Disclosures, Sliders, Popovers)
     ======================================================================== */
  function initSegmented(container, onChange) {
    if (!container) return;
    const indicator = container.querySelector('.segmented-indicator');
    const buttons = Array.from(container.querySelectorAll('.segmented-btn'));

    function position(btn, instant = false) {
      if (!indicator || !btn) return;
      if (instant) indicator.style.transition = 'none';
      indicator.style.width = `${btn.offsetWidth}px`;
      indicator.style.transform = `translateX(${btn.offsetLeft - 2}px)`;
      if (instant) {
        indicator.getBoundingClientRect();
        indicator.style.transition = '';
      }
    }

    function activate(btn, emit = true, instant = false) {
      buttons.forEach((b) => {
        const active = b === btn;
        b.classList.toggle('is-active', active);
        b.setAttribute('aria-pressed', String(active));
        b.tabIndex = active ? 0 : -1;
      });
      position(btn, instant);
      if (emit && onChange) onChange(btn.dataset.value, btn);
    }

    const initial = buttons.find((b) => b.classList.contains('is-active')) || buttons[0];
    if (initial) {
      requestAnimationFrame(() => activate(initial, false, true));
    }

    buttons.forEach((btn, idx) => {
      btn.addEventListener('click', () => activate(btn, true, false));
      btn.addEventListener('keydown', (e) => {
        if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
          e.preventDefault();
          const next = buttons[(idx + 1) % buttons.length];
          next.focus();
          activate(next, true, false);
        } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
          e.preventDefault();
          const prev = buttons[(idx - 1 + buttons.length) % buttons.length];
          prev.focus();
          activate(prev, true, false);
        }
      });
    });

    const reposition = () => {
      const cur = buttons.find((b) => b.classList.contains('is-active'));
      if (cur) position(cur, true);
    };
    window.addEventListener('resize', reposition);
    window.addEventListener('tagrove:theme', reposition);
    if (document.fonts && document.fonts.ready) {
      document.fonts.ready.then(reposition);
    }

    return {
      setValue(val, emit = false) {
        const found = buttons.find((b) => b.dataset.value === val);
        if (found) activate(found, emit, false);
      },
      reposition
    };
  }

  function initSwitches(root = document) {
    root.querySelectorAll('.switch').forEach((sw) => {
      if (sw.dataset.bound) return;
      sw.dataset.bound = '1';
      if (!sw.hasAttribute('role')) sw.setAttribute('role', 'switch');
      const toggle = () => {
        if (sw.disabled || sw.getAttribute('aria-disabled') === 'true') return;
        const next = sw.getAttribute('aria-checked') !== 'true';
        sw.setAttribute('aria-checked', String(next));
        sw.dispatchEvent(new CustomEvent('switch:change', { detail: next }));
      };
      sw.addEventListener('click', toggle);
      sw.addEventListener('keydown', (e) => {
        if (e.key === ' ' || e.key === 'Enter') {
          e.preventDefault();
          toggle();
        }
      });
    });
  }

  function setDisclosure(el, open) {
    if (!el) return;
    el.classList.toggle('is-open', Boolean(open));
    const trigger = el.querySelector(':scope > .disclosure-trigger');
    if (trigger) trigger.setAttribute('aria-expanded', String(Boolean(open)));
    el.dispatchEvent(new CustomEvent('disclosure:change', { detail: { open: Boolean(open) } }));
  }

  function initDisclosures(root = document) {
    root.querySelectorAll('[data-disclosure]').forEach((el) => {
      if (el.dataset.bound) return;
      el.dataset.bound = '1';
      const trigger = el.querySelector(':scope > .disclosure-trigger');
      if (!trigger) return;
      trigger.setAttribute('aria-expanded', String(el.classList.contains('is-open')));
      trigger.addEventListener('click', () => {
        setDisclosure(el, !el.classList.contains('is-open'));
      });
    });
  }

  function updateSliderFill(slider) {
    const min = Number(slider.min || 0);
    const max = Number(slider.max || 100);
    const val = Number(slider.value || 0);
    const pct = max > min ? ((val - min) / (max - min)) * 100 : 0;
    slider.style.setProperty('--slider-pct', `${Math.max(0, Math.min(100, pct))}%`);
  }

  function initSliders(root = document) {
    root.querySelectorAll('.slider').forEach((slider) => {
      updateSliderFill(slider);
      if (slider.dataset.sliderBound) return;
      slider.dataset.sliderBound = '1';
      slider.addEventListener('input', () => {
        updateSliderFill(slider);
        const liveLabel = slider.getAttribute('data-slider-label');
        if (liveLabel) {
          const unit = slider.getAttribute('data-slider-unit') || '';
          const desc = slider.getAttribute('data-tip-desc') || '';
          const text = `${liveLabel} · ${slider.value}${unit ? ` ${unit}` : ''}`;
          slider.setAttribute('data-tip', text);
          showLiveTooltip(slider, text, desc, slider.getAttribute('data-tip-pos') || 'bottom');
        }
      });
    });
  }

  function initPopover(trigger, panel, opts = {}) {
    if (!trigger || !panel) return null;
    const layerId = opts.id || `popover-${Math.random().toString(36).slice(2, 7)}`;

    function close() {
      if (!panel.classList.contains('is-open')) return;
      panel.classList.remove('is-open');
      trigger.setAttribute('aria-expanded', 'false');
      unregisterLayer(layerId);
      if (opts.onClose) opts.onClose();
    }

    function open() {
      if (panel.classList.contains('is-open')) return;
      hideTooltip(true);
      panel.classList.add('is-open');
      trigger.setAttribute('aria-expanded', 'true');
      registerLayer(layerId, close);
      if (opts.onOpen) opts.onOpen();
    }

    trigger.addEventListener('click', (e) => {
      e.stopPropagation();
      if (panel.classList.contains('is-open')) close();
      else open();
    });

    document.addEventListener('click', (e) => {
      if (panel.classList.contains('is-open') && !panel.contains(e.target) && !trigger.contains(e.target)) {
        close();
      }
    });

    return { open, close, isOpen: () => panel.classList.contains('is-open') };
  }

  /* ========================================================================
     UPGRADED TOAST NOTIFICATIONS (Semantic icons, warning tone, max-3 cap)
     ======================================================================== */
  const TOAST_ICONS = {
    info: '<svg class="toast-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6"><circle cx="8" cy="8" r="6"/><path d="M8 7v4M8 5h.01"/></svg>',
    success: '<svg class="toast-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7"><circle cx="8" cy="8" r="6"/><path d="m5.5 8.2 1.7 1.7 3.3-3.5"/></svg>',
    warning: '<svg class="toast-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6"><path d="M8 2.2 14 13H2L8 2.2Z"/><path d="M8 6.5v3M8 11.2h.01"/></svg>',
    danger: '<svg class="toast-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6"><circle cx="8" cy="8" r="6"/><path d="m6 6 4 4M10 6l-4 4"/></svg>'
  };

  let toastContainer;
  function toast(message, tone = 'info') {
    if (!toastContainer) {
      toastContainer = document.createElement('div');
      toastContainer.className = 'toast-stack';
      document.body.appendChild(toastContainer);
    }
    while (toastContainer.children.length >= 3) {
      toastContainer.firstElementChild.remove();
    }
    const safeTone = TOAST_ICONS[tone] ? tone : 'info';
    const el = document.createElement('div');
    el.className = `toast ${safeTone}`;
    el.innerHTML = `${TOAST_ICONS[safeTone]}<span>${escapeHtml(String(message))}</span>`;
    toastContainer.appendChild(el);
    setTimeout(() => {
      const reduced = document.documentElement.getAttribute('data-reduced-motion') === 'true';
      if (reduced) {
        el.remove();
        return;
      }
      el.style.opacity = '0';
      el.style.transform = 'translateY(6px)';
      el.style.transition = 'opacity 100ms ease-in, transform 100ms ease-in';
      setTimeout(() => el.remove(), 110);
    }, 2600);
  }

  /* ========================================================================
     SYNTHETIC OFFLINE ARTWORK (Zero external URLs, zero private media)
     ======================================================================== */
  const ART_PRESETS = [
    { name: 'Alpine Moonrise', sky: ['#1B314C', '#436486'], sun: '#F2E7CA', m1: '#15253A', m2: '#0B1522', fg: '#1E2D3D', glow: 'rgba(242,231,202,0.28)' },
    { name: 'Desert Dusk', sky: ['#2B1B3D', '#C25B4A'], sun: '#FFD08A', m1: '#5C2C3B', m2: '#2A1421', fg: '#190C16', glow: 'rgba(255,190,110,0.3)' },
    { name: 'Nordic Fjord', sky: ['#122634', '#2F6673'], sun: '#B4F0E0', m1: '#163847', m2: '#0D222D', fg: '#08151D', glow: 'rgba(130,235,210,0.22)' },
    { name: 'Autumn Ridge', sky: ['#3D281E', '#B86B35'], sun: '#FFE2B3', m1: '#6E3721', m2: '#3B1C14', fg: '#21100C', glow: 'rgba(255,180,95,0.25)' },
    { name: 'Glacier Mist', sky: ['#243447', '#89A7BF'], sun: '#FFFFFF', m1: '#3E556B', m2: '#243547', fg: '#15212E', glow: 'rgba(255,255,255,0.26)' },
    { name: 'Neon Rain', sky: ['#121329', '#3B1E54'], sun: '#FF5D8F', m1: '#1D1A3D', m2: '#0E0D24', fg: '#090818', glow: 'rgba(255,93,143,0.3)' },
    { name: 'Pine Valley', sky: ['#172B26', '#4E7A69'], sun: '#E5F2D9', m1: '#1F3F36', m2: '#112620', fg: '#0A1713', glow: 'rgba(229,242,217,0.22)' },
    { name: 'Coastal Fog', sky: ['#2A313D', '#6F7B8F'], sun: '#E2E8F0', m1: '#3C4657', m2: '#232A36', fg: '#141921', glow: 'rgba(226,232,240,0.22)' },
    { name: 'Crimson Horizon', sky: ['#21111B', '#8C2D46'], sun: '#FF9E9E', m1: '#4A192B', m2: '#260D17', fg: '#14070D', glow: 'rgba(255,120,140,0.28)' },
    { name: 'Cobalt Twilight', sky: ['#0F1B3D', '#2F55A4'], sun: '#C7DCFF', m1: '#162959', m2: '#0B1633', fg: '#060C1F', glow: 'rgba(150,195,255,0.28)' },
    { name: 'Sandstone Mesa', sky: ['#3B291E', '#D4945B'], sun: '#FFF0CC', m1: '#8F4D28', m2: '#4F2816', fg: '#29140B', glow: 'rgba(255,220,160,0.25)' },
    { name: 'Emerald Aurora', sky: ['#0C1C26', '#184E59'], sun: '#7CF5C7', m1: '#113038', m2: '#091D24', fg: '#061318', glow: 'rgba(92,245,190,0.3)' }
  ];

  function artworkSvg(index, seedOffset = 0) {
    const p = ART_PRESETS[(index + seedOffset) % ART_PRESETS.length];
    const uid = `art-${index}-${seedOffset}`;
    const sunX = 110 + ((index * 53) % 180);
    const sunY = 58 + ((index * 29) % 52);
    const ridgeShift = (index * 19) % 40;
    return `
      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300" preserveAspectRatio="xMidYMid slice" style="width:100%;height:100%;display:block;">
        <defs>
          <linearGradient id="${uid}-sky" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stop-color="${p.sky[0]}"/>
            <stop offset="100%" stop-color="${p.sky[1]}"/>
          </linearGradient>
          <radialGradient id="${uid}-glow" cx="50%" cy="50%" r="50%">
            <stop offset="0%" stop-color="${p.glow}"/>
            <stop offset="100%" stop-color="transparent"/>
          </radialGradient>
        </defs>
        <rect width="400" height="300" fill="url(#${uid}-sky)"/>
        <circle cx="${sunX}" cy="${sunY}" r="76" fill="url(#${uid}-glow)"/>
        <circle cx="${sunX}" cy="${sunY}" r="${12 + (index % 7)}" fill="${p.sun}" opacity="0.92"/>
        <path d="M0 215 Q ${90 + ridgeShift} ${140 - (index % 25)} 200 ${178 + (index % 15)} T 400 165 L 400 300 L 0 300 Z" fill="${p.m1}"/>
        <path d="M0 245 Q ${130 - ridgeShift} ${175 + (index % 20)} 240 ${215 - (index % 18)} T 400 205 L 400 300 L 0 300 Z" fill="${p.m2}"/>
        <path d="M0 272 Q 160 ${240 + (index % 15)} 300 264 T 400 258 L 400 300 L 0 300 Z" fill="${p.fg}"/>
      </svg>`;
  }

  /* Auto-init shared progressive widgets on DOMContentLoaded */
  function autoInit() {
    initTooltips();
    initDisclosures();
    initSliders();
    initSwitches();
  }
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', autoInit);
  } else {
    autoInit();
  }

  return {
    PALETTES,
    COLOR_PRESETS,
    contrastText,
    logoSvg,
    getState,
    applyState,
    mountProtoBar,
    initTooltips,
    refreshTooltip,
    showLiveTooltip,
    hideTooltip,
    initSegmented,
    initSwitches,
    initDisclosures,
    setDisclosure,
    initSliders,
    updateSliderFill,
    initPopover,
    registerLayer,
    unregisterLayer,
    toast,
    artworkSvg,
    ART_PRESETS
  };
})();
