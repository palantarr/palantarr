// The listing's pictures: the answers its tests recorded, with downloads
// under way.
import { listing, recorded } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));
const { queue } = answers['GET /api?apikey=recorded&mode=queue&output=json'].body;
const slots = [
  ['Nosferatu.1922.1080p.BluRay.x264', 'Downloading', 64, 4300, '0:02:10'],
  ['The.General.1926.1080p.BluRay.x264', 'Queued', 0, 6100, '0:11:40'],
  ['Frankenstein.1910.720p.WEB.x264', 'Queued', 0, 800, '0:12:55'],
].map(([filename, status, percentage, mb, timeleft], index) => ({
  ...queue.slots[0], index, nzo_id: `made-up-${index}`, filename, status, percentage: `${percentage}`,
  mb: `${mb}`, mbleft: `${mb * (1 - percentage / 100)}`, size: `${mb / 1000} GB`, sizeleft: `${(mb * (1 - percentage / 100)) / 1000} GB`, timeleft,
}));
const busy = { queue: { ...queue, status: 'Downloading', speed: '11.9 M', kbpersec: '12186.00', noofslots: slots.length, noofslots_total: slots.length, timeleft: '0:12:55', slots } };

listing('sabnzbd-integration', {
  settings: (upstream) => ({ url: upstream, apiKey: 'recorded' }),
  answers: { ...answers, 'GET /api?apikey=recorded&mode=queue&output=json': busy, 'GET /api?apikey=recorded&limit=1&mode=queue&output=json': busy },
}, async ({ view, widget }) => {
  await view(['activity', 'activity', 'palantarr-activity'], ['Nosferatu'], 'sabnzbd-integration-downloads');
  await widget('SABnzbd', [], 'sabnzbd-integration-speed-widget');
});
