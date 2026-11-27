//! Built-in extensions that run inside web pages, as user scripts Servo
//! injects into every page: the pop-up blocker and neon controls.
//! (Smooth scrolling is done natively, see `smooth_scroll.rs`.)

use crate::settings::Settings;

/// Everything that decides which scripts are needed, to notice changes.
pub fn signature(s: &Settings) -> (bool, u8, bool) {
    (s.block_popups, s.popup_level, s.neon_controls)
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
    out
}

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
  }
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', apply);
  } else {
    apply();
  }
})();"#;
