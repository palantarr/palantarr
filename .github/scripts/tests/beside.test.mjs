// tools/beside.mjs: the plugins of lifted repositories put back into a copy
// of this checkout, so one workspace builds them with the rest.
import { test } from "node:test";
import assert from "node:assert/strict";
import { withDependencies, withEntries, withImages } from "../../../tools/beside.mjs";

test("the workspace gains what the lifted manifests take from theirs, and keeps its own", () => {
  const own = '[workspace]\n\n[workspace.dependencies]\npalantarr-sdk = { path = "crates/sdk" }\nurl = "2"\n\n[profile.dev]\n';
  const theirs = '\n[workspace.dependencies]\npalantarr-sdk = { git = "x", rev = "1" }\npalantarr-client = { path = "crates/client" }\nurl = "3"\nzip = "9"\n';
  assert.equal(
    withDependencies(own, [theirs, theirs]),
    '[workspace]\n\n[workspace.dependencies]\npalantarr-client = { path = "crates/client" }\nzip = "9"\npalantarr-sdk = { path = "crates/sdk" }\nurl = "2"\n\n[profile.dev]\n',
  );
});

test("the store lists them, and their images are built", () => {
  const own = "version: 1\nplugins:\n  - id: shelf\n    name: Shelf\n";
  const merged = withEntries(own, ["signer: {}\nplugins:\n  - id: shelf\n    name: Theirs\n\n  - id: acme\n    name: Acme\n"]);
  assert.equal(merged, "version: 1\nplugins:\n  - id: shelf\n    name: Shelf\n\n  - id: acme\n    name: Acme\n");
  const bake = (plugins, devices) => `variable "PLUGINS" {\n  default = [${plugins}]\n}\nvariable "DEVICE_PLUGINS" {\n  default = [${devices}]\n}\n`;
  assert.equal(withImages(bake('\n    "shelf",\n  ', '"shelf"'), [bake('\n    "acme",\n  ', "")]), bake('"shelf", "acme"', '"shelf"'));
});
