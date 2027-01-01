// The games plugin's screens, through the host API (`this.palantarr`).
//
//   palantarr-game-releases  a game's Releases (item.action): the managers'
//                            shared screen (releases.js)
//   palantarr-game-file-tags: what its files are (item.action), the managers'
//     shared screen (file-tags.js)
//   palantarr-game-copies: its other copies, to open one of them instead
//     (item.action), the managers' shared screen (copies.js)

customElements.define('palantarr-game-releases', class extends HTMLElement {
  async connectedCallback() {
    (await this.palantarr.module('releases.js')).show(this, 'palantarr-games');
  }
});

customElements.define('palantarr-game-file-tags', class extends HTMLElement {
  async connectedCallback() {
    (await this.palantarr.module('file-tags.js')).show(this, 'palantarr-games');
  }
});

customElements.define('palantarr-game-copies', class extends HTMLElement {
  async connectedCallback() {
    (await this.palantarr.module('copies.js')).show(this, 'palantarr-games');
  }
});
