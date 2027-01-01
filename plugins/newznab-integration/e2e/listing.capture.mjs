// The listing's picture: public-domain films, as two made-up indexers
// answer a search.
// Beside: demo-films-music
import { listing } from '@palantarr/e2e/listing';

const DAY = 864e5;
const item = (title, size, days) => `<item><title>${title}</title><guid isPermaLink="false">${title}</guid><link>https://indexer.example/get/${title}</link>`
  + `<pubDate>${new Date(Date.now() - days * DAY).toUTCString()}</pubDate><enclosure url="https://indexer.example/get/${title}" length="${size}" type="application/x-nzb"/>`
  + `<newznab:attr name="category" value="2040"/><newznab:attr name="size" value="${size}"/><newznab:attr name="grabs" value="${days * 3}"/></item>`;
const feed = (...items) => `<?xml version="1.0" encoding="UTF-8"?><rss version="2.0" xmlns:newznab="http://www.newznab.com/DTD/2010/feeds/attributes/"><channel>${items.join('')}</channel></rss>`;
const caps = '<?xml version="1.0" encoding="UTF-8"?><caps><server title="made-up"/><searching><search available="yes" supportedParams="q"/></searching><categories><category id="2000" name="Movies"/></categories></caps>';
const GB = 1e9;
const answering = (found) => ({ query }) => (query.get('t') === 'caps' ? caps : found);

listing('newznab-integration', {
  settings: (upstream) => ({
    indexers: ['North Shelf', 'Harbour Index'].map((name, i) => ({ name, url: `${upstream}/${i + 1}/api`, api_key: 'made-up', protocol: 'nzb', enabled: true })),
  }),
  answers: {
    'GET /1/api': answering(feed(item('The.General.1926.1080p.BluRay.x264', 6.1 * GB, 12), item('The.General.1926.720p.WEB.x264', 2.4 * GB, 40))),
    'GET /2/api': answering(feed(item('The.General.1926.2160p.BluRay.x265', 14.8 * GB, 5), item('The.General.1926.DVDRip.x264', 1.1 * GB, 210))),
  },
}, async ({ search }) => {
  await search('the general 1926', ['The.General.1926.2160p.BluRay.x265', 'The.General.1926.720p.WEB.x264'], 'newznab-integration-search');
});
