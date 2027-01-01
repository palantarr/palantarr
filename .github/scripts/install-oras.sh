#!/usr/bin/env bash
# oras, pinned by checksum, into /usr/local/bin: pushes the Wasm components
# as OCI artifacts, and resolves their digests for a release's index.
{
set -euo pipefail
curl -sSLo /tmp/oras.tar.gz https://github.com/oras-project/oras/releases/download/v1.2.2/oras_1.2.2_linux_amd64.tar.gz
echo "bff970346470e5ef888e9f2c0bf7f8ee47283f5a45207d6e7a037da1fb0eae0d  /tmp/oras.tar.gz" | sha256sum -c -
tar -xzf /tmp/oras.tar.gz -C /usr/local/bin oras
exit
}
