//! Built-in extensions that run inside web pages, as user scripts Servo
//! injects into every page: the pop-up blocker and neon controls.
//! (Smooth scrolling is done natively, see `smooth_scroll.rs`.)

use crate::settings::Settings;

/// Everything that decides which scripts are needed, to notice changes.
pub fn signature(s: &Settings) -> (bool, u8, bool, bool) {
    (
        s.block_popups,
        s.popup_level,
        s.neon_controls,
        s.offer_passwords,
    )
}

/// The scripts for the current settings.
pub fn scripts(s: &Settings) -> Vec<String> {
    let mut out = Vec::new();
    if s.block_popups {
        out.push(POPUPS.replace("__LEVEL__", &s.popup_level.min(1).to_string()));
    }
    if s.neon_controls {
        out.push(NEON_CONTROLS.to_string());
    }
    if s.offer_passwords && crate::storage::mode() == crate::storage::Mode::Normal {
        out.push(PASSWORD_CAPTURE.to_string());
    }
    out
}

/// Sign-in forms: when one is sent, keep its username and password in the
/// page and tell Lumox (the request carries nothing; Lumox reads the page).
const PASSWORD_CAPTURE: &str = r#"(function () {
  if (window.__lumoxPw) return;
  window.__lumoxPw = true;
  function grab(scope) {
    scope = scope || document;
    var pw = scope.querySelector ? scope.querySelector('input[type=password]') : null;
    if (!pw || !pw.value) return;
    var inputs = Array.prototype.slice.call(scope.querySelectorAll('input'));
    var user = '';
    for (var i = inputs.indexOf(pw) - 1; i >= 0; i--) {
      var t = (inputs[i].type || 'text').toLowerCase();
      if ((t === 'text' || t === 'email' || t === 'tel') && inputs[i].value) { user = inputs[i].value; break; }
    }
    window.__lumoxPending = JSON.stringify({ site: location.hostname, user: user, pass: pw.value });
    new Image().src = 'https://lumox.internal/pw?t=' + Date.now();
  }
  document.addEventListener('submit', function (e) { grab(e.target); }, true);
  document.addEventListener('click', function (e) {
    var b = e.target && e.target.closest && e.target.closest('button, input[type=submit]');
    if (b) grab(b.form || b.closest('form') || document);
  }, true);
  document.addEventListener('keydown', function (e) {
    if (e.key === 'Enter' && e.target && e.target.type === 'password') grab(e.target.form || document);
  }, true);
})();"#;

/// Pop-up blocker. Standard: `window.open` only works within a second of a
/// real click or key press. Strict: scripts can't open windows at all.
const POPUPS: &str = r#"(function () {
  if (window.__lumoxPopups) return;
  window.__lumoxPopups = true;
  var level = __LEVEL__;
  var lastGesture = 0;
  ['click', 'mousedown', 'pointerdown', 'keydown', 'touchend'].forEach(function (type) {
    window.addEventListener(type, function (e) {
      if (e.isTrusted !== false) lastGesture = Date.now();
    }, true);
  });
  var realOpen = window.open;
  window.open = function () {
    if (level === 1 || Date.now() - lastGesture > 1000) {
      console.warn('Lumox blocked a pop-up' + (arguments[0] ? ': ' + arguments[0] : ''));
      return null;
    }
    return realOpen.apply(window, arguments);
  };
})();"#;

/// Neon controls: on pages with no styling of their own, give buttons,
/// fields, checkboxes, selects and sliders the liquid-glass look.
const NEON_CONTROLS: &str = r#"(function () {
  if (window.__lumoxNeon) return;
  window.__lumoxNeon = true;
  function apply() {
    var styled = document.querySelector('link[rel~="stylesheet"], style') ||
      document.querySelectorAll('[style]').length > 3;
    if (styled || !document.head) return;
    var css = [
      'button, input[type=button], input[type=submit], input[type=reset] {',
      '  background: #0a0a0d; color: #f4f4f5; border: 1px solid #8b5cf6; border-radius: 999px;',
      '  padding: 6px 16px; font: 500 13px system-ui, sans-serif; cursor: pointer;',
      '  box-shadow: 0 0 14px #8b5cf655, inset 0 1px 0 #ffffff22; }',
      'button:hover, input[type=button]:hover, input[type=submit]:hover {',
      '  border-color: #22d3ee; box-shadow: 0 0 18px #22d3ee66, inset 0 1px 0 #ffffff33; }',
      'input:not([type]), input[type=text], input[type=search], input[type=email], input[type=url],',
      'input[type=password], input[type=number], input[type=tel], textarea, select {',
      '  background: #0a0a0d; color: #f4f4f5; border: 1px solid #ffffff26; border-radius: 12px;',
      '  padding: 7px 12px; font: 14px system-ui, sans-serif; outline: none; }',
      'input:focus, textarea:focus, select:focus {',
      '  border-color: #8b5cf6; box-shadow: 0 0 0 1px #8b5cf6, 0 0 16px #8b5cf655; }',
      'input[type=checkbox], input[type=radio] { accent-color: #8b5cf6; }',
      'input[type=range] { accent-color: #22d3ee; }',
      'progress, meter { accent-color: #8b5cf6; }'
    ].join('\n');
    var style = document.createElement('style');
    style.setAttribute('data-lumox', 'neon-controls');
    style.textContent = css;
    document.head.appendChild(style);
    scrollbar();
  }
  // Lumox's neon scrollbar: a slim gradient capsule on the right that glows
  // while the page scrolls or the pointer is near it, and can be dragged.
  function scrollbar() {
    if (!document.body || document.getElementById('__lumox_sb')) return;
    var track = document.createElement('div');
    track.id = '__lumox_sb';
    track.style.cssText = 'position:fixed;top:4px;right:2px;bottom:4px;width:12px;z-index:2147483647;';
    var thumb = document.createElement('div');
    thumb.style.cssText = 'position:absolute;right:2px;width:4px;border-radius:999px;opacity:.45;' +
      'background:linear-gradient(180deg,#22d3ee,#8b5cf6,#ec4899);' +
      'box-shadow:0 0 10px #8b5cf666;transition:width .25s,opacity .35s,box-shadow .25s;';
    track.appendChild(thumb);
    document.body.appendChild(track);
    var root = document.scrollingElement || document.documentElement;
    var idle = 0, dragging = false, startY = 0, startTop = 0;
    function lit(on) {
      thumb.style.opacity = on ? '1' : '.45';
      thumb.style.width = on ? '6px' : '4px';
      thumb.style.boxShadow = on ? '0 0 14px #8b5cf6, 0 0 28px #22d3ee66' : '0 0 10px #8b5cf666';
    }
    function layout() {
      var view = window.innerHeight, full = root.scrollHeight;
      if (full <= view + 1) { track.style.display = 'none'; return; }
      track.style.display = 'block';
      var h = track.clientHeight;
      var th = Math.max(36, view / full * h);
      var top = root.scrollTop / (full - view) * (h - th);
      thumb.style.height = th + 'px';
      thumb.style.top = top + 'px';
    }
    window.addEventListener('scroll', function () {
      layout(); lit(true);
      clearTimeout(idle);
      idle = setTimeout(function () { if (!dragging) lit(false); }, 900);
    }, { passive: true });
    window.addEventListener('resize', layout);
    track.addEventListener('mouseenter', function () { lit(true); });
    track.addEventListener('mouseleave', function () { if (!dragging) lit(false); });
    track.addEventListener('mousedown', function (e) {
      e.preventDefault();
      var rect = thumb.getBoundingClientRect();
      if (e.clientY < rect.top || e.clientY > rect.bottom) {
        var h = track.clientHeight, th = thumb.offsetHeight;
        var f = (e.clientY - track.getBoundingClientRect().top - th / 2) / Math.max(1, h - th);
        root.scrollTop = f * (root.scrollHeight - window.innerHeight);
      }
      dragging = true; startY = e.clientY; startTop = root.scrollTop;
    });
    window.addEventListener('mousemove', function (e) {
      if (!dragging) return;
      var h = track.clientHeight, th = thumb.offsetHeight;
      var ratio = (root.scrollHeight - window.innerHeight) / Math.max(1, h - th);
      root.scrollTop = startTop + (e.clientY - startY) * ratio;
    });
    window.addEventListener('mouseup', function () { if (dragging) { dragging = false; lit(false); } });
    layout();
    setInterval(layout, 1000);
  }
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', apply);
  } else {
    apply();
  }
})();"#;
