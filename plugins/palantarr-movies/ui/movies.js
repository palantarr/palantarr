// The movies plugin's screens, through the host API (`this.palantarr`).
//
//   palantarr-movie-releases  a film's Releases (item.action): the managers'
//                             shared screen (releases.js)
//   palantarr-movie-file-tags: what its files are (item.action), the managers'
//     shared screen (file-tags.js)

customElements.define('palantarr-movie-releases', class extends HTMLElement {
  async connectedCallback() {
    (await this.palantarr.module('releases.js')).show(this, 'palantarr-movies');
  }
});

customElements.define('palantarr-movie-file-tags', class extends HTMLElement {
  async connectedCallback() {
    (await this.palantarr.module('file-tags.js')).show(this, 'palantarr-movies');
  }
});
