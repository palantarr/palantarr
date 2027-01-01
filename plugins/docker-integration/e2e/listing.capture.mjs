// The listing's picture: the answers its tests recorded, over made-up
// containers whose labels say how each is shown.
import { listing, recorded } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));
const ALL = 'GET /containers/json?all=1';
const [container] = answers[ALL].body;
const containers = [
  ['photos', 'Media', 'Albums and backups', 'running', 'Up 3 weeks (healthy)'], ['radio', 'Media', 'Stations and recordings', 'running', 'Up 3 weeks'],
  ['recipes', 'Home', 'What to cook', 'running', 'Up 5 days'], ['heating', 'Home', 'Rooms and schedules', 'running', 'Up 5 days'],
  ['backups', 'Machines', "Last night's run", 'exited', 'Exited (0) 6 hours ago'], ['printer', 'Machines', 'Queue and ink', 'running', 'Up 12 hours'],
].map(([name, group, description, State, Status], i) => ({
  ...container, Id: `${i}`.repeat(64), Names: [`/${name}`], State, Status,
  Labels: {
    'palantarr.dashboard.enable': 'true', 'palantarr.dashboard.name': name[0].toUpperCase() + name.slice(1), 'palantarr.dashboard.group': group,
    'palantarr.dashboard.description': description, 'palantarr.dashboard.href': `https://${name}.example`,
  },
}));

listing('docker-integration', {
  settings: (upstream) => ({ url: upstream }),
  answers: { ...answers, [ALL]: containers },
}, async ({ view }) => {
  await view(['dashboard', 'services', 'palantarr-dashboard'], ['Photos', 'Printer'], 'docker-integration-services');
});
