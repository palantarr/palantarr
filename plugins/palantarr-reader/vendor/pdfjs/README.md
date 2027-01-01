# PDF.js

[PDF.js](https://mozilla.github.io/pdf.js/) by Mozilla, Apache-2.0 licence:
the reader plugin's PDF view renders pages onto `<canvas>` with it so PDFs
work inside sandboxed frames without relying on a browser PDF plugin.

| | |
|---|---|
| Package | `pdfjs-dist` 5.4.149, from the npm registry |
| Integrity | `sha512-Xe8/1FMJEQPUVSti25AlDpwpUm2QAVmNOpFP0SIahaPIOKBKICaefbzogLdwey3XGGoaP4Lb9wqiw2e9Jqp0LA==` |
| Files | `build/pdf.min.mjs`, `build/pdf.worker.min.mjs`, unchanged |

To update: `npm pack pdfjs-dist@<version>`, check its integrity, copy the two
files, and update this table.
