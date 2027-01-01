// The listing's pictures: the answers its tests recorded, over a made-up
// cluster of three nodes.
import { listing, recorded } from '@palantarr/e2e/listing';

const answers = recorded(new URL('../tests/upstream/answers', import.meta.url));
const { body: nodes } = answers['GET /api/v1/nodes'];
const { body: ingresses } = answers['GET /apis/networking.k8s.io/v1/ingresses'];
const named = (item, name, more) => ({ ...item, ...more, metadata: { ...item.metadata, name, ...more?.metadata } });
const NODES = ['oak', 'rowan', 'willow'];
const USED = { oak: ['6200m', '14200Mi'], rowan: ['11800m', '20900Mi'], willow: ['2100m', '9300Mi'] };
const TILES = [
  ['photos', 'Media', 'Albums and backups'], ['radio', 'Media', 'Stations and recordings'], ['recipes', 'Home', 'What to cook'],
  ['heating', 'Home', 'Rooms and schedules'], ['backups', 'Machines', "Last night's run"], ['printer', 'Machines', 'Queue and ink'],
].map(([name, group, description]) => named(ingresses.items[0], name, {
  metadata: { annotations: { 'palantarr.io/dashboard-name': name[0].toUpperCase() + name.slice(1), 'palantarr.io/dashboard-group': group, 'palantarr.io/dashboard-description': description } },
  spec: { rules: [{ ...ingresses.items[0].spec.rules[0], host: `${name}.example` }], tls: [{ hosts: [`${name}.example`] }] },
}));

listing('kubernetes-integration', {
  settings: (upstream) => ({ inCluster: false, apiUrl: upstream, token: 'recorded', clusterName: 'Home' }),
  answers: {
    ...answers,
    'GET /api/v1/nodes': { ...nodes, items: NODES.map((name) => named(nodes.items[0], name)) },
    'GET /apis/networking.k8s.io/v1/ingresses': { ...ingresses, items: TILES },
    'GET /apis/metrics.k8s.io/v1beta1/nodes': { items: NODES.map((name) => ({ metadata: { name }, usage: { cpu: USED[name][0], memory: USED[name][1] } })) },
  },
}, async ({ view, widget }) => {
  await view(['dashboard', 'services', 'palantarr-dashboard'], ['Photos', 'Printer'], 'kubernetes-integration-services');
  await widget('Cluster status', [], 'kubernetes-integration-nodes-widget');
});
