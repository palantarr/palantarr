// The store's instructions for installing a listing by hand.
import { test } from "node:test";
import assert from "node:assert/strict";
import { instructions } from "../ui/install.js";

const listing = (extra = {}) => ({
  id: "fetcher-integration",
  name: "Fetcher",
  versions: [{ version: "0.2.0", image: "ghcr.io/o/palantarr-plugin-fetcher-integration:main", values: "https://example.com/values.yaml" }],
  ...extra,
});

test("the chart and a compose service, at the newest version's image", () => {
  const how = instructions(listing());
  assert.equal(how.version, "0.2.0");
  assert.equal(
    how.helm,
    [
      "kubectl create secret generic palantarr-plugin-fetcher-integration-token \\",
      '  --from-literal=plugin-token="$(kubectl exec deploy/palantarr-server -- palantarr-server plugin-token fetcher-integration)"',
      "helm upgrade --install palantarr-plugin-fetcher-integration oci://ghcr.io/palantarr/charts/palantarr-plugin \\",
      "  -f https://example.com/values.yaml \\",
      "  --set image.repository=ghcr.io/o/palantarr-plugin-fetcher-integration --set image.tag=main \\",
      "  --set pluginToken.existingSecret=palantarr-plugin-fetcher-integration-token \\",
      "  --set serverUrl=http://palantarr-server:8081",
    ].join("\n"),
  );
  assert.match(how.compose, /^ {2}plugin-fetcher-integration:\n {4}image: ghcr.io\/o\/palantarr-plugin-fetcher-integration:main\n/);
  assert.equal(how.local, false);
});

test("each registers with its own token, which the server derives for its id", () => {
  const how = instructions(listing());
  assert.match(
    how.compose,
    / {6}PALANTARR_PLUGIN_TOKEN: \$\{PALANTARR_PLUGIN_TOKEN_FETCHER_INTEGRATION:\?in \.env: docker compose exec server palantarr-server plugin-token fetcher-integration\}\n/,
  );
  // Updated, its Secret is there already.
  const update = instructions(listing(), { kind: "helm", name: "fetch", namespace: "media" });
  assert.doesNotMatch(update.helm, /create secret/);
  assert.match(update.helm, /--set pluginToken.existingSecret=fetch-token/);
});

test("an upstream that usually runs locally gets a network policy peer to fill in", () => {
  const how = instructions(listing({ upstream: "local" }));
  assert.equal(how.local, true);
  const lines = how.helm.split("\n");
  assert.equal(lines.at(-2), "  --set serverUrl=http://palantarr-server:8081 \\");
  assert.equal(lines.at(-1), "  --set 'networkPolicy.upstreams[0].ipBlock.cidr=192.168.1.0/24'  # where its upstream runs: its address or network");
  // Compose has no network policies.
  assert.doesNotMatch(how.compose, /upstreams/);
});

test("a place a newer SDK names adds nothing", () => {
  const how = instructions(listing({ upstream: "unknown" }));
  assert.equal(how.local, false);
  assert.doesNotMatch(how.helm, /upstreams/);
});

test("an update keeps the release, namespace or service it was installed as", () => {
  const helm = instructions(listing(), { kind: "helm", name: "fetch", namespace: "media" });
  assert.match(helm.helm, /^helm upgrade --install fetch oci:\/\/ghcr.io\/palantarr\/charts\/palantarr-plugin -n media \\/);
  assert.equal(helm.release, "fetch");
  const compose = instructions(listing(), { kind: "compose", name: "fetcher" });
  assert.equal(compose.service, "fetcher");
  assert.match(compose.compose, /PALANTARR_PLUGIN_URL: http:\/\/fetcher:8080/);
});

test("an image without a tag is at latest; no image, no instructions", () => {
  const how = instructions(listing({ versions: [{ version: "1", image: "registry.example:5000/fetcher" }] }));
  assert.match(how.helm, /--set image.repository=registry.example:5000\/fetcher --set image.tag=latest/);
  assert.equal(instructions(listing({ versions: [{ version: "1", wasm: "x" }] })), null);
  assert.equal(instructions(listing({ versions: [] })), null);
});
