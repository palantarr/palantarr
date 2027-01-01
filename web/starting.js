// Until the app has drawn anything, the page says "Loading…" itself. If the
// app's files don't load (signed out, a proxy in the way, a deploy midway) or
// it stops as it starts, nothing of its own can say so: this does, with a
// Reload. A classic script, so that it runs before app.js's module.
(() => {
  const stopped = (why, error) => {
    const starting = document.getElementById('starting');
    if (!starting) return;
    console.error(`The app didn't start: ${why}`, error);
    const reload = document.createElement('button');
    reload.type = 'button';
    reload.className = 'btn btn-xs';
    reload.textContent = 'Reload';
    reload.addEventListener('click', () => location.reload());
    const notice = document.createElement('div');
    notice.className = 'notice viewer-error';
    notice.append(`The app didn't start: ${why}`, reload);
    starting.replaceWith(notice);
    const doctor = document.getElementById('doctor-label');
    if (doctor) doctor.textContent = 'Not checked';
  };
  // A file's failure doesn't bubble: caught on its way down.
  window.addEventListener('error', (e) => {
    const { tagName, type } = e.target || {};
    if (tagName === 'SCRIPT' && type === 'module') stopped("its files didn't load (signed out, or the server is away?)", e);
    else if (!tagName) stopped(e.message, e.error);
  }, true);
  window.addEventListener('unhandledrejection', (e) => stopped(String((e.reason && e.reason.message) || e.reason), e.reason));
})();
