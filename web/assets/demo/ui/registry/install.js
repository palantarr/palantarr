// How to install or update a listing's newest version by hand: the generic
// plugin chart, or a compose service. For the store (store.js), which loads
// it with `palantarr.module('install.js')`.

// An upstream that usually runs on the local network or in the cluster: the
// chart's network policies let a plugin reach only the public internet, so
// it's given as a peer, a private range to replace.
const LOCAL_PEER = "  --set 'networkPolicy.upstreams[0].ipBlock.cidr=192.168.1.0/24'  # where its upstream runs: its address or network";

/** `l`'s newest version as a Helm command and a compose service, or null
 *  without an image. When `install` is known, uses its real Helm
 *  release/namespace or Compose service name. `local`: its upstream usually
 *  runs locally, so the Helm command names one to allow. Either registers
 *  with its own token, derived for its id by the server: a new Helm install
 *  makes the Secret holding it first. */
export function instructions(l, install) {
  const v = (l.versions || [])[0];
  if (!v || !v.image) return null;
  const at = v.image.lastIndexOf(':');
  const [repo, tag] = at > v.image.lastIndexOf('/') ? [v.image.slice(0, at), v.image.slice(at + 1)] : [v.image, 'latest'];
  const release = (install && install.kind === 'helm' && install.name) || `palantarr-plugin-${l.id}`;
  const ns = install && install.kind === 'helm' && install.namespace ? ` -n ${install.namespace}` : '';
  const service = (install && install.kind === 'compose' && install.name) || `plugin-${l.id}`;
  const local = l.upstream === 'local';
  const secret = `${release}-token`;
  const derive = `palantarr-server plugin-token ${l.id}`;
  const helm = [
    ...(install ? [] : [
      `kubectl${ns} create secret generic ${secret} \\`,
      `  --from-literal=plugin-token="$(kubectl${ns} exec deploy/palantarr-server -- ${derive})"`,
    ]),
    `helm upgrade --install ${release} oci://ghcr.io/palantarr/charts/palantarr-plugin${ns} \\`,
    ...(v.values ? [`  -f ${v.values} \\`] : []),
    `  --set image.repository=${repo} --set image.tag=${tag} \\`,
    `  --set pluginToken.existingSecret=${secret} \\`,
    `  --set serverUrl=http://palantarr-server:8081${local ? ' \\' : ''}`,
    ...(local ? [LOCAL_PEER] : []),
  ].join('\n');
  const compose = [
    `  ${service}:`,
    `    image: ${v.image}`,
    '    restart: unless-stopped',
    '    depends_on: [server]',
    '    environment:',
    '      PALANTARR_SERVER_URL: http://server:8081',
    `      PALANTARR_PLUGIN_TOKEN: \${PALANTARR_PLUGIN_TOKEN_${l.id.replace(/-/g, '_').toUpperCase()}:?in .env: docker compose exec server ${derive}}`,
    `      PALANTARR_PLUGIN_URL: http://${service}:8080`,
    '      PALANTARR_INSTALL_SOURCE: compose',
    `      PALANTARR_INSTALL_NAME: ${service}`,
  ].join('\n');
  return { version: v.version, helm, compose, release, ns, service, local };
}
