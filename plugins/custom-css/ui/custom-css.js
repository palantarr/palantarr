// Per-user Custom CSS editor (`settings.section` fill).

// The host API's element helper (palantarr.el), set as a screen connects.
let el;

const PREVIEW_LINK_ID = 'palantarr-custom-css-preview';

function applyPreviewCss(cssText) {
  removePreviewCss();
  if (!cssText || !cssText.trim()) return;
  const blob = new Blob([cssText], { type: 'text/css' });
  const url = URL.createObjectURL(blob);
  const link = document.createElement('link');
  link.id = PREVIEW_LINK_ID;
  link.rel = 'stylesheet';
  link.href = url;
  link.dataset.blobUrl = url;
  document.head.appendChild(link);
}

function removePreviewCss() {
  const existing = document.getElementById(PREVIEW_LINK_ID);
  if (existing) {
    if (existing.dataset.blobUrl) {
      URL.revokeObjectURL(existing.dataset.blobUrl);
    }
    existing.remove();
  }
}

function utf8Bytes(str) {
  return new TextEncoder().encode(str).length;
}

class CustomCssSettings extends HTMLElement {
  connectedCallback() {
    el = this.palantarr.el;
    this.draw();
  }

  disconnectedCallback() {
    removePreviewCss();
  }

  async draw() {
    const host = this.palantarr;
    this.replaceChildren(el('div', { class: 'muted', text: 'Loading Custom CSS settings…' }));

    let data;
    try {
      data = await host.call('GET', 'mine');
    } catch (e) {
      this.replaceChildren(host.failed("Couldn't load Custom CSS settings", e, () => this.draw()));
      return;
    }

    const maxBytes = Number(data.max_bytes) || 32768;
    const allowUserCss = data.allow_user_css !== false;
    const adminCss = typeof data.admin_css === 'string' ? data.admin_css : '';
    const initialCss = typeof data.css === 'string' ? data.css : '';

    const root = el('div', { class: 'flex flex-col gap-12' });

    if (adminCss) {
      root.append(
        el('div', { class: 'muted text-sm' }, [
          `Site-wide admin CSS is active (${utf8Bytes(adminCss)} bytes). Your personal CSS below layers on top of it.`,
        ])
      );
    }

    if (!allowUserCss) {
      root.append(
        el('div', {
          class: 'notice',
          text: 'Per-user Custom CSS is currently disabled by your administrator.',
        })
      );
      this.replaceChildren(root);
      return;
    }

    const textarea = el('textarea', {
      class: 'field-input code-input',
      rows: '10',
      spellcheck: 'false',
      placeholder: ':root {\n  --accent-primary: #7c3aed;\n}',
    });
    textarea.value = initialCss;

    const counter = el('span', { class: 'muted text-sm' });
    const status = el('span', { class: 'muted text-sm' });
    const previewBox = el('input', { type: 'checkbox' });

    const updateCounter = () => {
      const size = utf8Bytes(textarea.value);
      counter.textContent = `${size.toLocaleString()} / ${maxBytes.toLocaleString()} bytes`;
      counter.classList.toggle('text-err', size > maxBytes);
      saveBtn.disabled = size > maxBytes;
      if (previewBox.checked && size <= maxBytes) {
        applyPreviewCss(textarea.value);
      }
    };

    textarea.addEventListener('input', updateCounter);
    previewBox.addEventListener('change', () => {
      if (previewBox.checked) {
        applyPreviewCss(textarea.value);
      } else {
        removePreviewCss();
      }
    });

    const saveBtn = el('button', {
      class: 'btn btn-primary btn-xs',
      type: 'button',
      text: 'Save CSS',
      onclick: async () => {
        status.textContent = 'Saving…';
        try {
          const res = await host.call('POST', 'mine', { body: { css: textarea.value } });
          status.textContent = `Saved (${res.bytes} bytes).`;
          if (previewBox.checked) applyPreviewCss(res.css || '');
          await host.refreshStyles();
        } catch (e) {
          status.textContent = `Save failed: ${e.message}`;
        }
      },
    });

    const resetBtn = el('button', {
      class: 'btn btn-xs',
      type: 'button',
      text: 'Reset',
      onclick: async () => {
        status.textContent = 'Resetting…';
        try {
          await host.call('POST', 'mine/reset');
          textarea.value = '';
          removePreviewCss();
          previewBox.checked = false;
          updateCounter();
          status.textContent = 'Custom CSS cleared.';
          await host.refreshStyles();
        } catch (e) {
          status.textContent = `Reset failed: ${e.message}`;
        }
      },
    });

    const controls = el('div', { class: 'flex items-center gap-10 flex-wrap' }, [
      saveBtn,
      resetBtn,
      el('label', { class: 'inline-flex items-center gap-6 text-sm' }, [
        previewBox,
        el('span', { text: 'Live preview' }),
      ]),
      counter,
      status,
    ]);

    root.append(
      el('div', {
        class: 'muted text-sm',
        text: 'Add custom CSS rules (for example overriding :root design tokens). Null bytes and HTML <script>/<style> tags are rejected.',
      }),
      textarea,
      controls
    );

    this.replaceChildren(root);
    updateCounter();
  }
}

if (!customElements.get('palantarr-custom-css')) {
  customElements.define('palantarr-custom-css', CustomCssSettings);
}
