// The TV plugin's screens, through the host API (`this.palantarr`).
//
//   palantarr-series-releases  a series' Releases (item.action), of a season
//                              or one of its episodes: the managers' shared
//                              screen (releases.js)
//   palantarr-series-file-tags: what its files are (item.action), the managers'
//     shared screen (file-tags.js)

const PART = [
  { name: 'season', label: 'Season', required: true },
  { name: 'episode', label: 'Episode' },
];

customElements.define('palantarr-series-releases', class extends HTMLElement {
  async connectedCallback() {
    (await this.palantarr.module('releases.js')).show(this, 'palantarr-tv', PART);
  }
});

customElements.define('palantarr-series-file-tags', class extends HTMLElement {
  async connectedCallback() {
    (await this.palantarr.module('file-tags.js')).show(this, 'palantarr-tv');
  }
});
