// The other requests plugin's button on an item: asks for it, and says what
// came of it.

class OtherAsk extends HTMLElement {
  connectedCallback() {
    this.draw();
  }

  draw() {
    const { el, context: item } = this.palantarr;
    this.replaceChildren(el('button', { type: 'button', class: 'btn', text: `Ask for ${item.title}`, onclick: () => this.ask(item) }));
  }

  async ask({ plugin, media_type, item_id, title }) {
    const host = this.palantarr;
    this.replaceChildren(host.el('span', { class: 'muted', text: 'Asking…' }));
    try {
      const { status } = await host.call('POST', 'asks', { body: { plugin, media_type, item_id, title } });
      this.replaceChildren(host.el('span', { text: `Asked for: ${status}` }));
    } catch (error) {
      this.replaceChildren(host.failed("Couldn't ask for it", error, () => this.draw()));
    }
  }
}

customElements.define('x-other-ask', OtherAsk);
