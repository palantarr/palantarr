// The comics plugin's screens, through the host API (`this.palantarr`).
//
//   palantarr-comic-releases  a comic's Releases (item.action): the managers'
//                             shared screen (releases.js)
//   palantarr-comic-file-tags: what its files are (item.action), the managers'
//     shared screen (file-tags.js)

customElements.define('palantarr-comic-releases', class extends HTMLElement {
  async connectedCallback() {
    (await this.palantarr.module('releases.js')).show(this, 'palantarr-comics');
  }
});

customElements.define('palantarr-comic-file-tags', class extends HTMLElement {
  async connectedCallback() {
    (await this.palantarr.module('file-tags.js')).show(this, 'palantarr-comics');
  }
});
