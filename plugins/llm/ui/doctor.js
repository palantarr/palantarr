// The assistant's panel on the Doctor page: on request, the failing checks
// explained in plain English (their messages redacted of secrets first).

// The host API's element helper (palantarr.el), set as a screen connects.
let el;

class DoctorExplain extends HTMLElement {
  connectedCallback() {
    el = this.palantarr.el;
    this.out = el('div', { class: 'pre-wrap text-md mt-8' });
    this.button = el('button', { class: 'btn btn-xs', type: 'button', text: 'Explain the problems', onclick: () => this.explain() });
    this.replaceChildren(el('div', { class: 'flex gap-8 items-center' }, [
      this.button,
      el('span', { class: 'muted text-sm', text: 'The assistant reads the failing checks (secrets taken out) and suggests fixes.' }),
    ]), this.out);
  }

  async explain() {
    this.button.disabled = true;
    this.out.textContent = 'Thinking…';
    try {
      const r = await this.palantarr.call('POST', 'doctor');
      this.out.replaceChildren(el('div', { text: r.summary }), r.connection
        ? el('div', { class: 'muted text-xs mt-6', text: `By ${r.connection} (${r.model}). Check before acting on it.` })
        : null);
    } catch (e) {
      this.out.textContent = `Couldn't explain: ${e.message || e}`;
    } finally {
      this.button.disabled = false;
    }
  }
}

customElements.define('palantarr-doctor-explain', DoctorExplain);
