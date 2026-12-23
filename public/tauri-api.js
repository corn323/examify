/*
 * Compatibility bridge: exposes the same `window.api` surface the Electron
 * preload provided, backed by Tauri commands and events. Runs as a plain
 * script before the frontend boots, and does nothing in a browser.
 */
(function () {
  var tauri = window.__TAURI__;
  if (!tauri || !tauri.core) return;

  var ALLOWED_EVENTS = ['ocr:progress', 'window:maximized'];

  function detectPlatform() {
    var ua = navigator.userAgent;
    if (/Mac/i.test(ua)) return 'darwin';
    if (/Win/i.test(ua)) return 'win32';
    if (/Linux/i.test(ua)) return 'linux';
    return 'unknown';
  }

  function toBase64(bytes) {
    var chunk = 0x8000;
    var parts = [];
    for (var i = 0; i < bytes.length; i += chunk) {
      parts.push(String.fromCharCode.apply(null, bytes.subarray(i, i + chunk)));
    }
    return btoa(parts.join(''));
  }

  function fromBase64(text) {
    var binary = atob(text);
    var bytes = new Uint8Array(binary.length);
    for (var i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
    return bytes;
  }

  function toBytes(value) {
    if (value instanceof ArrayBuffer) return new Uint8Array(value);
    if (ArrayBuffer.isView(value)) return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
    return null;
  }

  function encode(value) {
    const bytes = toBytes(value);
    if (bytes) return { $bytes: toBase64(bytes) };
    if (Array.isArray(value)) return value.map(encode);
    if (value && typeof value === 'object') {
      var output = {};
      for (var key in value) {
        if (Object.prototype.hasOwnProperty.call(value, key)) output[key] = encode(value[key]);
      }
      return output;
    }
    return value;
  }

  function decode(value) {
    if (Array.isArray(value)) return value.map(decode);
    if (value && typeof value === 'object') {
      if (typeof value.$bytes === 'string' && Object.keys(value).length === 1) return fromBase64(value.$bytes);
      var output = {};
      for (var key in value) {
        if (Object.prototype.hasOwnProperty.call(value, key)) output[key] = decode(value[key]);
      }
      return output;
    }
    return value;
  }

  function invoke(channel, input) {
    if (channel === 'ocr:recognize' && input) {
      var pixels = toBytes(input.pixels);
      if (pixels && typeof input.taskId === 'string' && /^[\x20-\x7e]{1,100}$/.test(input.taskId)) {
        return tauri.core
          .invoke('ocr_recognize_raw', pixels, {
            headers: {
              'x-task-id': input.taskId,
              'x-width': String(input.width),
              'x-height': String(input.height),
            },
          })
          .then(decode);
      }
    }
    return tauri.core
      .invoke('api_invoke', { channel: channel, payload: encode(input === undefined ? null : input) })
      .then(decode);
  }

  function on(event, listener) {
    if (ALLOWED_EVENTS.indexOf(event) === -1) throw new Error('不允許訂閱事件：' + String(event));
    var unlisten = tauri.event.listen('api:event', function (message) {
      var payload = message.payload || {};
      if (payload.event === event) listener(payload.payload);
    });
    return function () {
      unlisten.then(function (dispose) {
        dispose();
      });
    };
  }

  window.api = { platform: detectPlatform(), invoke: invoke, on: on };

  function markDragRegions() {
    var bar = document.querySelector('.topbar');
    if (!bar) return;
    var interactive = 'a, button, input, select, textarea, [role="button"], .window-controls';
    function mark(element) {
      if (!element || element.nodeType !== 1 || element.matches(interactive)) return;
      if (!element.hasAttribute('data-tauri-drag-region')) {
        element.setAttribute('data-tauri-drag-region', '');
      }
    }
    mark(bar);
    Array.prototype.forEach.call(bar.children, function (child) {
      if (child.matches(interactive)) return;
      mark(child);
      Array.prototype.forEach.call(child.children, function (grandchild) {
        if (!grandchild.matches(interactive)) mark(grandchild);
      });
    });
  }

  // The topbar is rendered by Vue long after DOMContentLoaded, and it can be
  // replaced on navigation, so keep the drag regions in sync instead of
  // scanning once.
  function watchDragRegions() {
    markDragRegions();
    var scheduled = false;
    var observer = new MutationObserver(function () {
      if (scheduled) return;
      scheduled = true;
      requestAnimationFrame(function () {
        scheduled = false;
        markDragRegions();
      });
    });
    observer.observe(document.documentElement, { childList: true, subtree: true });
  }

  function openExternal(url) {
    if (!/^https?:\/\//i.test(url)) return;
    tauri.core.invoke('open_external_url', { url: url });
  }

  document.addEventListener(
    'click',
    function (event) {
      var target = event.target;
      var anchor = target && target.closest ? target.closest('a[href]') : null;
      if (!anchor) return;
      var href = anchor.getAttribute('href') || '';
      if (!/^https?:\/\//i.test(href)) return;
      event.preventDefault();
      openExternal(href);
    },
    true,
  );

  var nativeOpen = window.open;
  window.open = function (url) {
    if (typeof url === 'string' && /^https?:\/\//i.test(url)) {
      openExternal(url);
      return null;
    }
    return nativeOpen.apply(window, arguments);
  };

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', watchDragRegions);
  } else {
    watchDragRegions();
  }
})();
