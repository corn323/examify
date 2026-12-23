/*
 * Applies the saved theme before the app renders, so the first paint never
 * flashes the wrong colors. Kept as an external script so the production CSP
 * does not need 'unsafe-inline' for scripts.
 */
;(function () {
  var theme = 'dark'
  try {
    var query = new URLSearchParams(location.search).get('theme')
    theme = query === 'light' || query === 'dark' ? query : localStorage.getItem('app_theme') || 'dark'
  } catch {
    // Storage can be unavailable (private mode); the dark default stays.
  }
  document.documentElement.dataset.theme = theme === 'light' ? 'light' : 'dark'
})()
