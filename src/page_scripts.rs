//! Built-in extensions that run inside web pages, as user scripts Servo
//! injects into every page: the pop-up blocker and neon controls.
//! (Smooth scrolling is done natively, see `smooth_scroll.rs`.)

use crate::settings::Settings;

/// Everything that decides which scripts are needed, to notice changes.
pub fn signature(s: &Settings) -> String {
    format!(
        "{}{}{}{}|{}{}|{}|{}{:?}|{}{}",
        s.block_popups,
        s.popup_level,
        s.neon_controls,
        s.offer_passwords,
        s.dark_mode,
        s.dark_off_sites,
        s.block_cookie_banners,
        s.zapper,
        s.zapped,
        s.user_scripts_on,
        serde_json::to_string(&s.user_scripts).unwrap_or_default(),
    )
}

/// The scripts for the current settings.
/// A built-in extension (or a user script) was turned off or changed: pages
/// already open keep running the old script until they reload. Turning one
/// on needs no reload (Lumox runs it in open pages right away).
pub fn needs_reload(old: &Settings, new: &Settings) -> bool {
    let script_gone = |o: &crate::settings::UserScriptEntry| {
        o.enabled
            && !new.user_scripts.iter().any(|n| {
                n.enabled
                    && n.code == o.code
                    && n.matches == o.matches
                    && n.run_at_end == o.run_at_end
            })
    };
    (old.block_popups && (!new.block_popups || old.popup_level != new.popup_level))
        || (old.neon_controls && !new.neon_controls)
        || (old.offer_passwords && !new.offer_passwords)
        || (old.dark_mode && (!new.dark_mode || old.dark_off_sites != new.dark_off_sites))
        || (old.block_cookie_banners && !new.block_cookie_banners)
        || (old.zapper && (!new.zapper || old.zapped.iter().any(|z| !new.zapped.contains(z))))
        || (old.user_scripts_on
            && (!new.user_scripts_on || old.user_scripts.iter().any(script_gone)))
}

pub fn scripts(s: &Settings) -> Vec<String> {
    // Always: uncaught errors for DevTools, and the camera / microphone prompt.
    let mut out = vec![
        crate::devtools::ERROR_REPORTER.to_string(),
        MEDIA_GATE.to_string(),
        ADOPTED_SHEETS.to_string(),
        ICE_SERVERS.to_string(),
        CERT_PAGE.to_string(),
        NET_ERROR_PAGE.to_string(),
        TRACK_SHIMS.to_string(),
        VIDEO_SAVER.to_string(),
    ];
    if s.autofill {
        out.push(
            FRAME_AUTOFILL
                .replace("__CARD_FILL__", crate::CARD_FILL_JS)
                .replace("__LOGIN_FILL__", crate::AUTOFILL_JS),
        );
    }
    if s.block_popups {
        out.push(POPUPS.replace("__LEVEL__", &s.popup_level.min(1).to_string()));
    }
    if s.neon_controls {
        out.push(NEON_CONTROLS.to_string());
    }
    if s.offer_passwords && crate::storage::mode() == crate::storage::Mode::Normal {
        out.push(PASSWORD_CAPTURE.to_string());
    }
    if s.dark_mode {
        let off: Vec<String> = s
            .dark_off_sites
            .split([',', ' ', ';', '\n'])
            .map(|h| h.trim().trim_start_matches("www.").to_lowercase())
            .filter(|h| !h.is_empty())
            .collect();
        out.push(DARK_MODE.replace(
            "__OFF__",
            &serde_json::to_string(&off).unwrap_or("[]".into()),
        ));
    }
    if s.block_cookie_banners {
        out.push(COOKIE_BANNERS.to_string());
    }
    if s.zapper && !s.zapped.is_empty() {
        let mut map: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
        for (host, sel) in &s.zapped {
            map.entry(host.as_str()).or_default().push(sel.as_str());
        }
        out.push(ZAPPED.replace(
            "__MAP__",
            &serde_json::to_string(&map).unwrap_or("{}".into()),
        ));
    }
    if s.user_scripts_on {
        for script in s
            .user_scripts
            .iter()
            .filter(|u| u.enabled && !u.code.trim().is_empty())
        {
            out.push(user_script(script));
        }
    }
    out
}

/// Wrap a user script: run only on matching addresses, at start or when the
/// document is ready, with small Greasemonkey helpers (GM_addStyle, GM_setValue,
/// GM_getValue, GM_info) and errors kept to the console.
fn user_script(u: &crate::settings::UserScriptEntry) -> String {
    let patterns: Vec<String> = u
        .matches
        .split([',', '\n'])
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    let name = serde_json::to_string(&u.name).unwrap_or("\"\"".into());
    // Run-once guard per script (name + code), so two scripts that share a
    // name ("My script") both run.
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in u.name.bytes().chain(u.code.bytes()) {
        hash = (hash ^ b as u64).wrapping_mul(0x100000001b3);
    }
    let guard = format!("\"__lumoxUS{hash:x}\"");
    format!(
        r#"(function(){{var P={pats},N={name},G={guard};
function rx(p){{if(p==='*'||p==='<all_urls>')return /.*/;if(!/[\/*]/.test(p))p='*://*.'+p.replace(/^\*\./,'')+'/*';
return new RegExp('^'+p.replace(/[.+?^${{}}()|[\]\\]/g,'\\$&').replace(/\*/g,'.*')+'$');}}
var u=location.href,ok=P.length===0||P.some(function(p){{try{{var r=rx(p);return r.test(u)||r.test(u.replace('://','://www.'));}}catch(e){{return false;}}}});
if(!ok||window[G])return;window[G]=1;
var GM_info={{script:{{name:N}},scriptHandler:'Lumox'}};
function GM_addStyle(css){{var s=document.createElement('style');s.textContent=css;(document.head||document.documentElement).appendChild(s);return s;}}
function GM_setValue(k,v){{try{{localStorage.setItem('__lumoxgm_'+N+k,JSON.stringify(v));}}catch(e){{}}}}
function GM_getValue(k,d){{try{{var v=localStorage.getItem('__lumoxgm_'+N+k);return v===null?d:JSON.parse(v);}}catch(e){{return d;}}}}
var unsafeWindow=window;
function run(){{try{{
{code}
}}catch(e){{console.error('[Lumox user script '+N+']',e);}}}}
{start}}})();"#,
        pats = serde_json::to_string(&patterns).unwrap_or("[]".into()),
        name = name,
        code = u.code,
        start = if u.run_at_end {
            "if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',run);else run();"
        } else {
            "run();"
        },
    )
}

/// Dark mode for every site: pages that are light get a dark palette (dark
/// surfaces, light text, violet links); pages that are already dark, and sites
/// on the off list, are left alone. Pictures and video keep their colours.
const DARK_MODE: &str = r#"(function () {
  if (window.__lumoxDark) return;
  window.__lumoxDark = true;
  var OFF = __OFF__, host = location.hostname.replace(/^www\./, '');
  if (OFF.some(function (h) { return host === h || host.slice(-h.length - 1) === '.' + h; })) return;
  function lum(c) {
    var m = c && c.match(/rgba?\(([\d.]+),\s*([\d.]+),\s*([\d.]+)(?:,\s*([\d.]+))?/);
    if (!m || (m[4] !== undefined && +m[4] < 0.1)) return null;
    return (0.2126 * m[1] + 0.7152 * m[2] + 0.0722 * m[3]) / 255;
  }
  function apply() {
    if (!document.body || document.getElementById('__lumox_dark')) return;
    var bg = lum(getComputedStyle(document.body).backgroundColor);
    if (bg === null) bg = lum(getComputedStyle(document.documentElement).backgroundColor);
    if (bg !== null && bg < 0.35) return;           // already dark
    var s = document.createElement('style');
    s.id = '__lumox_dark';
    s.textContent =
      'html,body{background:#0b0b10!important;color:#e4e4e7!important}' +
      'body *:not(img):not(video):not(canvas):not(svg):not(svg *):not(picture):not(iframe){' +
      'background-color:transparent!important;color:inherit!important;border-color:#ffffff1f!important;' +
      'text-shadow:none!important;box-shadow:none!important}' +
      'header,nav,aside,footer,dialog,[role=dialog],[role=menu],table,pre,code,blockquote{background-color:#12111a!important}' +
      'input,textarea,select,button{background-color:#16151f!important;color:#e4e4e7!important;border:1px solid #ffffff26!important}' +
      'a,a *{color:#a78bfa!important}a:visited,a:visited *{color:#c4b5fd!important}' +
      'mark{background:#8b5cf655!important}';
    (document.head || document.documentElement).appendChild(s);
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', apply); else apply();
})();"#;

/// Cookie banners: click "reject" / "only necessary" where a known consent
/// tool or a clear button offers it, then hide what's left of the banner.
const COOKIE_BANNERS: &str = r#"(function () {
  if (window.__lumoxCookies) return;
  window.__lumoxCookies = true;
  var REJECT = ['#onetrust-reject-all-handler', '#CybotCookiebotDialogBodyButtonDecline',
    '#didomi-notice-disagree-button', '.qc-cmp2-summary-buttons button[mode=secondary]',
    '#truste-consent-required', '.osano-cm-denyAll', '[data-testid=uc-deny-all-button]',
    '.cky-btn-reject', '#cmplz-cookiebanner-container .cmplz-deny', '.fc-cta-do-not-consent',
    '.sp_choice_type_REJECT_ALL', '#cookie-law-info-bar #wt-cli-reject-btn'];
  var HIDE = '#onetrust-banner-sdk,#onetrust-consent-sdk,#CybotCookiebotDialog,#didomi-host,' +
    '.qc-cmp2-container,#truste-consent-track,.osano-cm-window,#usercentrics-root,.cky-consent-container,' +
    '#cmplz-cookiebanner-container,.fc-consent-root,.cc-window,.cookie-banner,#cookie-banner,' +
    '#cookieConsent,.cookie-consent,#cookie-notice,.cookie-notice,#gdpr-cookie-message,[id^=sp_message_container]';
  var WORDS = /^\s*(reject all|reject|decline|decline all|refuse|refuse all|deny|only necessary|necessary only|use necessary cookies only|continue without accepting)\s*$/i;
  var done = false;
  function report() { if (!done) { done = true; new Image().src = 'https://lumox.internal/cookie?t=' + Date.now(); } }
  function tryReject() {
    for (var i = 0; i < REJECT.length; i++) {
      var b = document.querySelector(REJECT[i]);
      if (b && b.offsetParent !== null) { b.click(); report(); return true; }
    }
    var boxes = document.querySelectorAll('[id*=cookie i],[class*=cookie i],[id*=consent i],[class*=consent i],[id*=gdpr i],[aria-label*=cookie i]');
    for (var j = 0; j < boxes.length; j++) {
      var btns = boxes[j].querySelectorAll('button,a,[role=button]');
      for (var k = 0; k < btns.length; k++) {
        if (WORDS.test(btns[k].textContent || '')) { btns[k].click(); report(); return true; }
      }
    }
    return false;
  }
  function hide() {
    if (document.getElementById('__lumox_cookies')) return;
    var s = document.createElement('style');
    s.id = '__lumox_cookies';
    s.textContent = HIDE + '{display:none!important}html,body{overflow:auto!important}';
    (document.head || document.documentElement).appendChild(s);
    if (document.querySelector(HIDE)) report();
  }
  var tries = 0;
  function tick() { tries++; if (!tryReject() && tries < 12) setTimeout(tick, 700); else setTimeout(hide, 400); }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', tick); else tick();
})();"#;

/// Elements hidden with the element zapper, per site.
const ZAPPED: &str = r#"(function () {
  var Z = __MAP__, host = location.hostname.replace(/^www\./, ''), sels = [];
  Object.keys(Z).forEach(function (h) { if (host === h || host.slice(-h.length - 1) === '.' + h) sels = sels.concat(Z[h]); });
  if (!sels.length) return;
  function add() {
    if (document.getElementById('__lumox_zapped')) return;
    var s = document.createElement('style');
    s.id = '__lumox_zapped';
    s.textContent = sels.map(function (x) { return x + '{display:none!important}'; }).join('\n');
    (document.head || document.documentElement).appendChild(s);
  }
  if (document.head) add(); else document.addEventListener('DOMContentLoaded', add);
})();"#;

/// Sign-in forms: when one is sent, keep its username and password in the
/// page and tell Lumox (the request carries nothing; Lumox reads the page).
const PASSWORD_CAPTURE: &str = r#"(function () {
  if (window.__lumoxPw) return;
  window.__lumoxPw = true;
  // Told to Lumox through the console (Lumox takes these messages; they
  // never show in DevTools or leave the PC). A console message goes out at
  // once, even when the sign-in navigates away straight after; an image
  // request was cancelled with the page.
  var send = console.debug.bind(console);
  var sent = '';
  function tell(kind, data) {
    var text = kind + ':' + JSON.stringify(data);
    if (text === sent) return;
    sent = text;
    try { send('__lumox_dt__:' + text); } catch (e) {}
  }
  function login(scope) {
    var pw = scope.querySelector ? scope.querySelector('input[type=password]') : null;
    if (!pw || !pw.value) return;
    var inputs = Array.prototype.slice.call(scope.querySelectorAll('input'));
    var user = '';
    for (var i = inputs.indexOf(pw) - 1; i >= 0; i--) {
      var t = (inputs[i].type || 'text').toLowerCase();
      if ((t === 'text' || t === 'email' || t === 'tel') && inputs[i].value) { user = inputs[i].value; break; }
    }
    tell('pw', { s: location.hostname, u: user, p: pw.value });
  }
  function card(scope) {
    function q(sel) { return scope.querySelector ? scope.querySelector(sel) : null; }
    var num = q('[autocomplete=cc-number],[name*=cardnumber i],[name*=card_number i],[name*=card-number i],[name*=ccnumber i],[id*=cardnumber i],[id*=card-number i]');
    if (!num || !num.value) return;
    var digits = num.value.replace(/[\s-]/g, '');
    if (!/^\d{12,19}$/.test(digits)) return;
    var nameEl = q('[autocomplete=cc-name],[name*=cardholder i],[name*=ccname i],[id*=cardholder i],[name*=nameoncard i]');
    var m = '', y = '';
    var exp = q('[autocomplete=cc-exp],[name*=expiry i]:not([name*=month i]):not([name*=year i]),[name*=exp-date i],[name=expiration],[id*=expiry i]');
    if (exp && exp.tagName !== 'SELECT' && exp.value) {
      var parts = exp.value.split(/\s*[\/\-]\s*|\s+/);
      m = parts[0] || ''; y = parts[1] || '';
    } else {
      var me = q('[autocomplete=cc-exp-month],[name*=month i],[id*=month i]');
      var ye = q('[autocomplete=cc-exp-year],[name*=year i],[id*=year i]');
      m = me ? me.value : ''; y = ye ? ye.value : '';
    }
    tell('card', { s: location.hostname, n: nameEl ? nameEl.value : '', num: digits, m: m, y: y });
  }
  function grab(scope) {
    scope = scope || document;
    login(scope);
    card(scope);
  }
  document.addEventListener('submit', function (e) { grab(e.target); }, true);
  document.addEventListener('click', function (e) {
    var b = e.target && e.target.closest && e.target.closest('button, input[type=submit], [role=button]');
    if (b) grab(b.form || b.closest('form') || document);
  }, true);
  document.addEventListener('keydown', function (e) {
    var t = e.target;
    if (e.key === 'Enter' && t && t.tagName === 'INPUT') grab(t.form || document);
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
      // Nothing over a fullscreen video or game.
      if (document.fullscreenElement || full <= view + 1) { track.style.display = 'none'; return; }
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
    document.addEventListener('fullscreenchange', layout);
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

/// Camera and microphone: Servo starts capturing without asking, so Lumox
/// wraps getUserMedia to ask first (once per site, remembered like other
/// permissions). The answer comes back through `window.__lumoxPermAnswer`.
const MEDIA_GATE: &str = r#"(function () {
  var MD = window.MediaDevices;
  if (window.__lumoxMediaGate || !MD || !MD.prototype.getUserMedia) return;
  Object.defineProperty(window, '__lumoxMediaGate', { value: true });
  // Captured before any page script runs, so a page can't read the request
  // ids (they're random) or answer its own prompt.
  var debug = console.debug.bind(console), original = MD.prototype.getUserMedia, waiting = Object.create(null);
  var callOriginal = Function.prototype.call.bind(original);
  function newId() {
    var a = new Uint32Array(2);
    crypto.getRandomValues(a);
    return (a[0] & 0x1fffff) * 4294967296 + a[1];
  }
  Object.defineProperty(window, '__lumoxPermAnswer', {
    value: function (id, allowed) {
      var w = waiting[id];
      if (typeof w !== 'function') return;
      delete waiting[id];
      w(allowed);
    }
  });
  // Patched on the prototype so MediaDevices.prototype.getUserMedia.call(...)
  // can't skip the prompt.
  MD.prototype.getUserMedia = function (c) {
    var self = this;
    c = c || {};
    var wants = [];
    if (c.video) wants.push('camera');
    if (c.audio) wants.push('microphone');
    if (!wants.length) return callOriginal(self, c);
    var id = newId();
    return new Promise(function (resolve, reject) {
      waiting[id] = function (allowed) {
        if (allowed) callOriginal(self, c).then(resolve, reject);
        else reject(new DOMException('Permission denied', 'NotAllowedError'));
      };
      debug('__lumox_dt__:perm:' + id + ':' + wants.join(','));
    });
  };
})();"#;

/// Servo 0.8 has no constructable stylesheets, so scripts that set
/// `document.adoptedStyleSheets` (GitHub, Lit components) throw. This shims
/// `new CSSStyleSheet()` + `replaceSync` and mirrors adopted sheets into
/// `<style>` elements.
const ADOPTED_SHEETS: &str = r#"(function () {
  if (window.__lumoxAdopted) return;
  window.__lumoxAdopted = true;
  try { if ('adoptedStyleSheets' in Document.prototype) return; } catch (e) { return; }
  var Native = window.CSSStyleSheet, works = false;
  try { new Native(); works = true; } catch (e) {}
  function Sheet() {
    if (works) { var n = new Native(); n.__lumoxText = ''; return n; }
    this.__lumoxText = ''; this.cssRules = [];
  }
  if (!works) Sheet.prototype = Object.create(Native ? Native.prototype : Object.prototype);
  var P = works ? Native.prototype : Sheet.prototype;
  P.replaceSync = function (t) { this.__lumoxText = String(t); refresh(this); };
  P.replace = function (t) { this.replaceSync(t); return Promise.resolve(this); };
  if (!works) window.CSSStyleSheet = Sheet;
  var hosts = [];
  function refresh(sheet) {
    hosts.forEach(function (h) {
      if ((h.__lumoxSheets || []).indexOf(sheet) >= 0) render(h);
    });
  }
  function render(host) {
    var root = host === document ? document.head || document.documentElement : host;
    (host.__lumoxStyles || []).forEach(function (s) { s.remove(); });
    host.__lumoxStyles = (host.__lumoxSheets || []).map(function (sh) {
      var el = document.createElement('style');
      el.setAttribute('data-lumox-adopted', '');
      el.textContent = sh.__lumoxText || '';
      root.appendChild(el);
      return el;
    });
  }
  function define(proto) {
    if (!proto) return;
    Object.defineProperty(proto, 'adoptedStyleSheets', {
      configurable: true,
      get: function () { return this.__lumoxSheets || (this.__lumoxSheets = []); },
      set: function (v) {
        this.__lumoxSheets = Array.prototype.slice.call(v || []);
        if (hosts.indexOf(this) < 0) hosts.push(this);
        render(this);
      }
    });
  }
  define(Document.prototype);
  define(window.ShadowRoot && ShadowRoot.prototype);
})();"#;

/// Servo hands WebRTC's ICE servers to GStreamer as written, but GStreamer
/// only accepts `stun://host:port` and `turn://user:pass@host:port`, so
/// standard `stun:host:port` / `turn:host?transport=tcp` entries were
/// dropped ("has no host") and calls only connected on the same network.
const ICE_SERVERS: &str = r#"(function () {
  var Native = window.RTCPeerConnection;
  if (!Native || Native.__lumoxIce) return;
  function fix(url, user, pass) {
    var m = /^(stuns?|turns?):(\/\/)?(?:[^@\/]*@)?([^?\/]+?)(?::(\d+))?(\?.*)?$/i.exec(String(url).trim());
    if (!m) return url;
    var scheme = m[1].toLowerCase(), host = m[3], tls = /s$/.test(scheme);
    var port = m[4] || (tls ? '5349' : '3478'), query = m[5] || '';
    if (scheme.indexOf('turn') === 0) {
      var auth = user ? encodeURIComponent(user) + ':' + encodeURIComponent(pass || '') + '@' : '';
      return scheme + '://' + auth + host + ':' + port + query;
    }
    return scheme + '://' + host + ':' + port;
  }
  function config(c) {
    if (!c || !c.iceServers) return c;
    var out = {}; for (var k in c) out[k] = c[k];
    out.iceServers = c.iceServers.map(function (s) {
      var urls = s.urls !== undefined ? s.urls : s.url;
      var list = (Array.isArray(urls) ? urls : [urls]).filter(Boolean).map(function (u) { return fix(u, s.username, s.credential); });
      var copy = {}; for (var k in s) copy[k] = s[k];
      copy.urls = list; delete copy.url;
      return copy;
    });
    return out;
  }
  // Reflect.construct keeps subclasses (class X extends RTCPeerConnection) working.
  function Wrapped(c, extra) {
    var args = extra === undefined ? [config(c)] : [config(c), extra];
    return Reflect.construct(Native, args, new.target || Native);
  }
  Wrapped.prototype = Native.prototype;
  Object.setPrototypeOf(Wrapped, Native);
  Wrapped.__lumoxIce = true;
  if (Native.prototype.setConfiguration) {
    var set = Native.prototype.setConfiguration;
    Native.prototype.setConfiguration = function (c) { return set.call(this, config(c)); };
  }
  window.RTCPeerConnection = Wrapped;
  if (window.webkitRTCPeerConnection) window.webkitRTCPeerConnection = Wrapped;
})();"#;

/// Autofill inside frames (Stripe, Braintree, Adyen… put card fields in a
/// frame of their own; some sign-ins too). Lumox's own fill scripts only
/// reach the top page, so in frames this reports focused card and sign-in
/// fields, with the frame's origin, and fills them when Lumox sends the
/// details. Lumox sends them only to that origin (postMessage's target
/// origin), after it has checked it: a payment provider or the page's own
/// site for cards, the saved login's site for passwords.
const FRAME_AUTOFILL: &str = r#"(function () {
  if (window === window.top || window.__lumoxFrameFill) return;
  window.__lumoxFrameFill = true;
  var CARD = '[autocomplete=cc-number],[autocomplete=cc-name],[autocomplete=cc-exp],[name*=cardnumber i],[name*=card_number i],[name*=card-number i],[name*=ccnumber i],[id*=cardnumber i],[id*=card-number i],[data-fieldtype=encryptedCardNumber]';
  var LOGIN = 'input[type=password],input[autocomplete~=username],input[type=email],input[name*=user i],input[name*=login i]';
  function report(kind, f) {
    var r = f.getBoundingClientRect();
    new Image().src = 'https://lumox.internal/' + kind + '?frame=1&origin=' + encodeURIComponent(location.origin) +
      '&x=' + r.left + '&y=' + r.top + '&w=' + r.width + '&h=' + r.height + '&t=' + Date.now();
  }
  document.addEventListener('focusin', function (e) {
    var f = e.target;
    if (!f || !f.matches || f.value) return;
    if (f.matches(CARD)) { window.__lumoxCardField = f; report('ccfield', f); }
    else if (f.matches(LOGIN)) report('pwfield', f);
  }, true);
  var cardFill = __CARD_FILL__;
  var loginFill = __LOGIN_FILL__;
  window.addEventListener('message', function (e) {
    var d = e.data;
    if (e.source !== window.top || !d || typeof d !== 'object' || !d.__lumoxFill) return;
    try {
      if (d.__lumoxFill === 'card') cardFill(d.n, d.num, d.m, d.y);
      else if (d.__lumoxFill === 'login') loginFill(d.u, d.p);
    } catch (err) {}
  });
})();"#;

/// Servo decodes every <video> on a page at once, in full (GitHub's home page
/// has about 20 looping 4K videos: gigabytes of decoded frames, then a crash).
/// Keep muted or paused videos that are far off screen unloaded, and load
/// them again as they come near. A video that's playing with sound is never
/// touched, nor one showing a camera or stream (srcObject).
const VIDEO_SAVER: &str = r#"(function () {
  if (window.__lumoxVideoSaver) return;
  window.__lumoxVideoSaver = true;
  var busy = false;
  function sources(v) {
    var list = [v];
    var kids = v.querySelectorAll('source');
    for (var i = 0; i < kids.length; i++) list.push(kids[i]);
    return list;
  }
  function near(v) {
    var r = v.getBoundingClientRect();
    var h = window.innerHeight || 800, w = window.innerWidth || 1200;
    if (r.width === 0 && r.height === 0) return false;
    return r.bottom > -h && r.top < h * 2 && r.right > -w && r.left < w * 2;
  }
  function park(v) {
    if (v.__lumoxParked || v.srcObject) return;
    if (!v.paused && !v.muted && v.volume > 0) return;
    var had = false;
    sources(v).forEach(function (el) {
      var src = el.getAttribute('src');
      if (src && src.indexOf('blob:') !== 0) {
        el.setAttribute('data-lumox-src', src);
        el.removeAttribute('src');
        had = true;
      }
    });
    if (!had) return;
    v.__lumoxParked = true;
    v.__lumoxWasPlaying = !v.paused || v.autoplay;
    try { v.load(); } catch (e) {}
  }
  function wake(v) {
    if (!v.__lumoxParked) return;
    v.__lumoxParked = false;
    sources(v).forEach(function (el) {
      var src = el.getAttribute('data-lumox-src');
      if (src) {
        el.setAttribute('src', src);
        el.removeAttribute('data-lumox-src');
      }
    });
    try { v.load(); } catch (e) {}
    if (v.__lumoxWasPlaying) {
      try { var p = v.play(); if (p && p.catch) p.catch(function () {}); } catch (e) {}
    }
  }
  var queued = false;
  function check() {
    queued = false;
    busy = true;
    try {
      var vids = document.getElementsByTagName('video');
      for (var i = 0; i < vids.length; i++) {
        var v = vids[i];
        if (near(v)) wake(v); else park(v);
      }
    } finally { busy = false; }
  }
  function soon() {
    if (queued) return;
    queued = true;
    setTimeout(check, 120);
  }
  window.addEventListener('scroll', soon, { passive: true, capture: true });
  window.addEventListener('resize', soon);
  try {
    new MutationObserver(function (records) {
      if (busy) return;
      for (var i = 0; i < records.length; i++) {
        var r = records[i];
        if (r.type === 'attributes') { soon(); return; }
        for (var k = 0; k < r.addedNodes.length; k++) {
          var n = r.addedNodes[k];
          if (n.nodeType === 1 && (n.tagName === 'VIDEO' || n.tagName === 'SOURCE' || (n.getElementsByTagName && n.getElementsByTagName('video').length))) {
            // Straight away for new videos, before they start loading.
            check();
            return;
          }
        }
      }
    }).observe(document.documentElement || document, { childList: true, subtree: true, attributes: true, attributeFilter: ['src'] });
  } catch (e) {}
  document.addEventListener('DOMContentLoaded', check);
  window.addEventListener('load', check);
  setInterval(check, 2000);
})();"#;

/// MediaStreamTrack methods Servo doesn't have yet (getSettings, stop…),
/// which camera and mic pages call straight after getUserMedia and then
/// stop with an error. Only added where missing. stop() can't release the
/// device, but marks the track ended and silences it.
const TRACK_SHIMS: &str = r#"(function () {
  var T = window.MediaStreamTrack;
  if (!T || !T.prototype) return;
  var P = T.prototype;
  function def(name, fn) {
    if (typeof P[name] === 'function') return;
    try { Object.defineProperty(P, name, { value: fn, configurable: true, writable: true }); } catch (e) {}
  }
  def('getSettings', function () {
    var s = { deviceId: 'default', groupId: 'default' };
    if (this.kind === 'audio') {
      s.sampleRate = 48000; s.channelCount = 1;
      s.echoCancellation = false; s.autoGainControl = false; s.noiseSuppression = false;
    } else if (this.kind === 'video') {
      s.width = 640; s.height = 480; s.frameRate = 30; s.aspectRatio = 4 / 3; s.facingMode = 'user';
    }
    return s;
  });
  def('getCapabilities', function () { return {}; });
  def('getConstraints', function () { return {}; });
  def('applyConstraints', function () { return Promise.resolve(); });
  def('stop', function () {
    try { this.enabled = false; } catch (e) {}
    try { Object.defineProperty(this, 'readyState', { value: 'ended', configurable: true }); } catch (e) {}
  });
})();"#;

/// Servo's plain "Could not load the requested page: <reason>" page, restyled
/// as a Lumox page with the reason and a Try again button.
pub const NET_ERROR_PAGE: &str = r##"(function () {
  function run() {
    var body = document.body;
    if (!body || document.getElementById('__lumox_neterr')) return false;
    var text = (body.textContent || '').trim();
    var m = text.match(/^Could not load the requested page:\s*([\s\S]{0,400})$/);
    if (!m || body.querySelectorAll('*').length > 12) return false;
    var reason = m[1].trim();
    var host = location.hostname || 'this site';
    var secure = location.protocol === 'https:';
    var title = 'This page couldn’t load';
    var says = 'Lumox couldn’t reach <b class="h"></b>.';
    if (/connect/i.test(reason) && secure) {
      says = 'Lumox couldn’t open a secure connection to <b class="h"></b>. The site may be down, or its certificate may not be valid for this address.';
    } else if (/dns|resolve|lookup|not known/i.test(reason)) {
      title = 'This site can’t be found';
      says = 'Lumox couldn’t find <b class="h"></b>. Check the address for typos.';
    } else if (/timed? ?out/i.test(reason)) {
      says = '<b class="h"></b> took too long to answer.';
    }
    document.title = host + ' · couldn’t load';
    var root = document.createElement('div');
    root.id = '__lumox_neterr';
    root.innerHTML = '<style>' +
      'html,body{margin:0;min-height:100%;background:#050507!important;color:#e4e4e7;font-family:Inter,"Segoe UI Variable","Segoe UI",system-ui,sans-serif}' +
      'body>*:not(#__lumox_neterr){display:none!important}' +
      '#__lumox_neterr .glow{position:fixed;left:50%;top:60px;width:760px;height:340px;border-radius:50%;transform:translate(-50%,0);background:radial-gradient(closest-side,#8b5cf640,#22d3ee14 55%,#05050700);pointer-events:none}' +
      '#__lumox_neterr main{position:relative;max-width:600px;margin:0 auto;padding:120px 24px 60px;display:flex;flex-direction:column;gap:22px}' +
      '#__lumox_neterr .icon{width:72px;height:72px;border-radius:22px;display:grid;place-items:center;background:#8b5cf61f;border:1px solid #8b5cf666;box-shadow:0 0 40px #8b5cf644}' +
      '#__lumox_neterr h1{margin:0;font-size:34px;font-weight:600;letter-spacing:-.02em;color:#fafafa}' +
      '#__lumox_neterr p{margin:0;font-size:15px;line-height:1.6;color:#a1a1aa}' +
      '#__lumox_neterr b{color:#fafafa;font-weight:600}' +
      '#__lumox_neterr .code{font:12px "JetBrains Mono",Consolas,monospace;color:#c4b5fd;padding:10px 14px;border-radius:12px;background:#0b0a10;border:1px solid #ffffff12}' +
      '#__lumox_neterr button{all:unset;cursor:pointer;display:inline-flex;align-items:center;height:42px;padding:0 22px;border-radius:999px;font:600 14px Inter,"Segoe UI",sans-serif;color:#fff;background:linear-gradient(90deg,#8b5cf6,#6366f1 55%,#22d3ee);box-shadow:0 0 22px #8b5cf666;align-self:flex-start}' +
      '#__lumox_neterr button:hover{box-shadow:0 0 0 1px #c4b5fd,0 0 30px #8b5cf699}' +
      '</style><div class="glow"></div><main>' +
      '<div class="icon"><svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="#a78bfa" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M2 8.5a15 15 0 0 1 20 0M5 12a10 10 0 0 1 14 0M8.5 15.5a5 5 0 0 1 7 0"/><path d="M12 19h.01"/><path d="M3 3l18 18"/></svg></div>' +
      '<div style="display:flex;flex-direction:column;gap:10px"><h1></h1><p class="says"></p></div>' +
      '<div class="code"></div>' +
      '<button type="button">Try again</button>' +
      '</main>';
    root.querySelector('h1').textContent = title;
    root.querySelector('.says').innerHTML = says;
    var h = root.querySelector('.h');
    if (h) h.textContent = host;
    root.querySelector('.code').textContent = 'Error: ' + reason;
    root.querySelector('button').addEventListener('click', function () { location.reload(); });
    body.appendChild(root);
    return true;
  }
  if (!run()) document.addEventListener('DOMContentLoaded', run);
})();"##;

/// Servo's certificate-error page is unstyled ("client error (Connect)", two
/// grey buttons and the raw certificate). Restyle it as a Lumox warning,
/// keeping Servo's own buttons (and what they do), and tell Lumox the page
/// isn't secure so the padlock and DevTools say so.
pub const CERT_PAGE: &str = r##"(function () {
  function run() {
    var buttons = Array.prototype.slice.call(document.querySelectorAll('button'));
    var allow = buttons.filter(function (b) { return /allow certificate/i.test(b.textContent); })[0];
    var back = buttons.filter(function (b) { return /go back/i.test(b.textContent); })[0];
    // The certificate: Servo prints it as one long base64 run, in a <pre>
    // or straight in the page's text.
    var certText = '';
    var walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT, null);
    var node;
    while ((node = walker.nextNode())) {
      var m = node.nodeValue.replace(/-----[A-Z ]+-----/g, '').replace(/\s+/g, '').match(/[A-Za-z0-9+\/=]{200,}/);
      if (m) { certText = m[0]; break; }
    }
    // Only Servo's own page: a tiny page with its "Go back" and "Allow
    // certificate" buttons, titled "Certificate error" or holding a
    // certificate, so ordinary pages are left alone.
    var small = document.body && document.body.querySelectorAll('*').length < 40;
    var isServoPage = buttons.length <= 3 && small &&
      (document.title.trim() === 'Certificate error' || certText.length >= 200);
    if (!allow || !back || !isServoPage || document.getElementById('__lumox_cert')) return false;
    try { console.debug('__lumox_dt__:certerror'); } catch (e) {}
    var reason = '';
    var p = document.querySelector('p');
    if (p) reason = p.textContent.trim();
    var host = location.hostname || 'this site';
    var cert = certText.replace(/(.{64})/g, '$1\n').trim();
    document.title = 'Certificate error';
    var root = document.createElement('div');
    root.id = '__lumox_cert';
    root.innerHTML = '<style>' +
      'html,body{margin:0;min-height:100%;background:#050507!important;color:#e4e4e7;font-family:Inter,"Segoe UI Variable","Segoe UI",system-ui,sans-serif}' +
      'body>*:not(#__lumox_cert){display:none!important}' +
      '#__lumox_cert .glow{position:fixed;left:50%;top:60px;width:760px;height:340px;border-radius:50%;transform:translate(-50%,0);background:radial-gradient(closest-side,#f8717140,#f59e0b14 55%,#05050700);pointer-events:none}' +
      '#__lumox_cert main{position:relative;max-width:600px;margin:0 auto;padding:120px 24px 60px;display:flex;flex-direction:column;gap:22px}' +
      '#__lumox_cert .icon{width:72px;height:72px;border-radius:22px;display:grid;place-items:center;background:#f871711f;border:1px solid #f8717166;box-shadow:0 0 40px #f8717144}' +
      '#__lumox_cert h1{margin:0;font-size:34px;font-weight:600;letter-spacing:-.02em;color:#fafafa}' +
      '#__lumox_cert p{margin:0;font-size:15px;line-height:1.6;color:#a1a1aa}' +
      '#__lumox_cert b{color:#fafafa;font-weight:600}' +
      '#__lumox_cert ul{margin:0;padding:16px 18px 16px 34px;border-radius:16px;background:#0b0a10;border:1px solid #ffffff12;color:#a1a1aa;font-size:13.5px;line-height:1.9}' +
      '#__lumox_cert .row{display:flex;gap:10px;flex-wrap:wrap;align-items:center}' +
      '#__lumox_cert .row button{all:unset;cursor:pointer;display:inline-flex;align-items:center;height:42px;padding:0 22px;border-radius:999px;font:600 14px Inter,"Segoe UI",sans-serif}' +
      '#__lumox_cert .row button.go{color:#fff;background:linear-gradient(90deg,#8b5cf6,#6366f1 55%,#22d3ee);box-shadow:0 0 22px #8b5cf666}' +
      '#__lumox_cert .row button.go:hover{box-shadow:0 0 0 1px #c4b5fd,0 0 30px #8b5cf699}' +
      '#__lumox_cert details{border-radius:16px;border:1px solid #ffffff12;background:#0b0a10;padding:12px 16px}' +
      '#__lumox_cert summary{cursor:pointer;color:#a1a1aa;font-size:13.5px}' +
      '#__lumox_cert details[open] summary{margin-bottom:12px}' +
      '#__lumox_cert .risk{display:flex;flex-direction:column;gap:12px;align-items:flex-start}' +
      '#__lumox_cert .risk button{color:#fca5a5;border:1px solid #f8717166;background:#f871710f}' +
      '#__lumox_cert .risk button:hover{background:#f8717126}' +
      '#__lumox_cert pre{margin:0;max-height:160px;overflow:auto;white-space:pre-wrap;word-break:break-all;font:11px/1.5 "JetBrains Mono",Consolas,monospace;color:#71717a}' +
      '#__lumox_cert .code{font:12px "JetBrains Mono",Consolas,monospace;color:#fca5a5}' +
      '</style><div class="glow"></div><main>' +
      '<div class="icon"><svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="#f87171" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3l8 3v6c0 4.5-3.4 8.3-8 9-4.6-.7-8-4.5-8-9V6z"/><path d="M9.5 9.5l5 5M14.5 9.5l-5 5"/></svg></div>' +
      '<div style="display:flex;flex-direction:column;gap:10px"><h1>This connection isn’t private</h1>' +
      '<p>Lumox couldn’t confirm that this is really <b class="h"></b>. Someone could be trying to read what you send, like passwords or card numbers.</p></div>' +
      '<ul><li>The site’s certificate may have <b>expired</b> or been <b>revoked</b></li><li>It may be issued for a <b>different address</b></li><li>It may be <b>self-signed</b> or from an issuer Windows doesn’t trust</li><li>Or something on your network is intercepting the connection</li></ul>' +
      '<div class="row slot-back"></div>' +
      '<details><summary>Advanced</summary><div class="risk"><p style="font-size:13.5px">Only continue if you know this site and trust the network you’re on. Lumox allows it for now, not permanently.</p><div class="row slot-allow"></div><span class="code"></span><pre></pre></div></details>' +
      '</main>';
    root.querySelector('.h').textContent = host;
    root.querySelector('.code').textContent = reason ? 'Error: ' + reason : '';
    root.querySelector('pre').textContent = cert ? '-----BEGIN CERTIFICATE-----\n' + cert + '\n-----END CERTIFICATE-----' : '';
    back.textContent = 'Go back to safety'; back.className = 'go';
    allow.textContent = 'Continue to ' + host + ' (unsafe)';
    root.querySelector('.slot-back').appendChild(back);
    root.querySelector('.slot-allow').appendChild(allow);
    // Keep Servo's own nodes (its buttons' code may look them up) but out of
    // sight, bare text included.
    var body = document.body || document.documentElement;
    var keep = document.createElement('div');
    keep.hidden = true;
    keep.id = '__lumox_cert_orig';
    while (body.firstChild) keep.appendChild(body.firstChild);
    body.appendChild(keep);
    body.appendChild(root);
    return true;
  }
  if (!run()) document.addEventListener('DOMContentLoaded', run);
})();"##;
