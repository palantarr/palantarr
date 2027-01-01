// <palantarr-reader>: native browser reader for CBZ (HTTP Range ZIP), EPUB
// (HTTP Range OPF/spine chapters with safe HTML + images, CSS multi-column
// pagination, and distraction-free Reader mode), PDF (rendered page by page
// with the vendored PDF.js), and
// image page sets (comics/manga with LTR/RTL toggle) with progress sync.

const SAFE_EPUB_TAGS = new Set([
  'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'P', 'DIV', 'SECTION', 'ARTICLE', 'HEADER', 'FOOTER',
  'BLOCKQUOTE', 'EM', 'STRONG', 'I', 'B', 'U', 'S', 'SMALL', 'SUP', 'SUB', 'BR', 'HR',
  'UL', 'OL', 'LI', 'DL', 'DT', 'DD', 'FIGURE', 'FIGCAPTION', 'PRE', 'CODE', 'SPAN',
  'TABLE', 'THEAD', 'TBODY', 'TR', 'TH', 'TD', 'CITE', 'Q', 'ABBR',
]);

/** How long scrolling rests before where it got to is kept. */
const SCROLLED_MS = 400;

const STYLE = `
/* All of its frame; in the app's page, what the viewer's head leaves. */
palantarr-reader { display: flex; flex-direction: column; height: 100vh; flex: 1 1 0; min-height: 0; }
.reader-stage { display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; flex: 1; min-height: 0; box-sizing: border-box; }
.reader-canvas { flex: 1; min-height: 0; display: flex; justify-content: center; align-items: center; overflow: auto; }
.reader-canvas.spread { gap: 8px; }
.reader-canvas:focus-visible, .reader-epub-viewport:focus-visible { outline: 1px solid var(--border); outline-offset: -1px; }
.reader-canvas.spread.rtl { flex-direction: row-reverse; }
.reader-page-img { height: 100%; max-height: 100%; max-width: 100%; width: auto; object-fit: contain; }
.reader-canvas.spread .reader-page-img { max-width: calc(50% - 4px); }
.reader-epub-viewport { flex: 1; min-height: 0; overflow: auto; padding: 8px 12px; }
.reader-epub-viewport.paginated { overflow: hidden; flex: 1; min-height: 0; }
.reader-epub-body { max-width: 68ch; margin: 0 auto; line-height: 1.7; }
.reader-epub-viewport.paginated .reader-epub-body { max-width: none; margin: 0; height: 100%; column-fill: auto; transition: transform 0.15s ease-out; }
.reader-epub-img { display: block; width: auto; height: auto; max-width: 100%; max-height: calc(100vh - 96px); margin: 0.75rem auto; object-fit: contain; break-inside: avoid; background: #fff; }
.reader-epub-body.reader-epub-cover-page { display: flex; align-items: center; justify-content: center; width: 100%; height: 100%; max-width: none; margin: 0; }
.reader-epub-body.reader-epub-cover-page .reader-epub-img { margin: 0; max-width: 100%; max-height: 100%; }
`;

class PalantarrReaderElement extends HTMLElement {
  connectedCallback() {
    this._host = this.palantarr;
    this._chapterUrls = [];
    this._pageUrls = [];
    if (!this._host) return;
    this._host.injectStyle('palantarr-reader', STYLE);
    this._saver = this._host.progressSaver(this._host.saveItemProgress, (msg) => this._host.toast(msg, true));
    this._render();
  }

  disconnectedCallback() {
    if (this._onKey) document.removeEventListener('keydown', this._onKey);
    if (this._onResize) window.removeEventListener('resize', this._onResize);
    if (this._pdfDoc) {
      this._pdfDoc.destroy().catch((err) => console.warn('[palantarr-reader] Closing the PDF failed:', err));
      this._pdfDoc = null;
    }
    if (this._workerUrl) {
      URL.revokeObjectURL(this._workerUrl);
      this._workerUrl = null;
    }
    for (const u of this._pageUrls || []) URL.revokeObjectURL(u);
    this._pageUrls = [];
    this._revokeChapterUrls();
  }

  _revokeChapterUrls() {
    for (const u of this._chapterUrls || []) URL.revokeObjectURL(u);
    this._chapterUrls = [];
  }

  async _render() {
    const host = this._host;
    const { el } = host;
    const loading = host.viewerLoading('Fetching item assets…');
    this.replaceChildren(loading.node);

    try {
      const [{ assets = [] }, progress, zipMod] = await Promise.all([
        host.itemAssets(),
        host.savedProgress(() => host.itemProgress(), () => this._render()),
        // Plugin modules load from blobs, so can't import each other: one object.
        Promise.all([host.module('zip.js'), host.module('book.js')]).then((mods) => Object.assign({}, ...mods)),
      ]);
      const report = ({ step, loaded, total }) => loading.update(step, loaded, total);
      this._saveProgress = progress.saving ? this._saver : () => Promise.resolve();
      const saved = this._savedCursor(progress.items);
      const docAsset = assets.find((a) => /cbz|comicbook\+zip|epub\+zip|pdf/i.test(a.content_type || a.filename || ''));
      if (docAsset) {
        loading.update(`Preparing access URL for ${docAsset.filename || 'document'}…`);
        const { url } = await host.assetGrantUrl(docAsset.id);
        const ct = String(docAsset.content_type || '').toLowerCase();
        const name = String(docAsset.filename || '').toLowerCase();
        if (ct.includes('pdf') || name.endsWith('.pdf')) {
          await this._mountPdf(url, saved, zipMod, report);
        } else if (ct.includes('epub') || name.endsWith('.epub')) {
          await this._mountEpub(url, saved, zipMod, report);
        } else {
          await this._mountCbz(url, saved, zipMod, report);
        }
        if (progress.notice) this.prepend(progress.notice);
        return;
      }
      const images = assets.filter((a) => /^image\//i.test(a.content_type || ''));
      if (images.length) {
        loading.update(`Found ${images.length} page image(s); loading page ${saved.index + 1}…`);
        await this._mountImages(images, saved, zipMod);
        if (progress.notice) this.prepend(progress.notice);
        return;
      }
      this.replaceChildren(el('div', { class: 'notice m-12' }, 'No supported CBZ, EPUB, PDF, or image asset found for this item.'));
    } catch (err) {
      this.replaceChildren(host.failed('Could not open document', err, () => this._render()));
    }
  }

  /** Where to open: page or chapter `index`, `at` how far into the chapter
   *  (book.js's readingUnits), and whether a place is `kept` already. */
  _savedCursor(items) {
    const latest = Array.isArray(items) && items[0];
    if (!latest) return { index: 0, at: 0, kept: false };
    if (latest.finished || !latest.cursor) return { index: 0, at: 0, kept: true };
    const [index, at] = String(latest.cursor).split(':').map(Number);
    const whole = (n) => (Number.isInteger(n) && n >= 0 ? n : 0);
    return { index: whole(index), at: whole(at), kept: true };
  }

  /** Keeps the place: `read` of page or chapter `index` (0 to 1) is behind,
   *  of `total`, `at` how far into the chapter the page shown starts. Kept
   *  when the reader goes somewhere, never for opening or turning a screen:
   *  the place reached last is the one that stands between devices. */
  _saveCursor({ index, total, read = 1, at }) {
    const position = Math.min(1, Math.max(0, (index + read) / total));
    this._saveProgress({ finished: index + read >= total, position, cursor: at === undefined ? String(index) : `${index}:${at}` });
  }

  async _mountPdf(url, saved, zipMod, onProgress) {
    const host = this._host;
    const { el } = host;
    onProgress({ step: 'Loading PDF engine…', loaded: 0, total: 0 });
    const [pdfjs, workerSource] = await Promise.all([
      host.module('pdf.js'),
      host.moduleSource('pdf.worker.js'),
    ]);
    if (this._workerUrl) URL.revokeObjectURL(this._workerUrl);
    this._workerUrl = URL.createObjectURL(new Blob([workerSource], { type: 'text/javascript' }));
    pdfjs.GlobalWorkerOptions.workerSrc = this._workerUrl;

    onProgress({ step: 'Downloading PDF…', loaded: 0, total: 0 });
    const bytes = await host.fetchWithProgress(url, (loaded, total) => onProgress({ step: 'Downloading PDF…', loaded, total }));

    onProgress({ step: 'Opening PDF document…', loaded: 0, total: 0 });
    const pdfDoc = await pdfjs.getDocument({ data: bytes, isEvalSupported: false }).promise;
    this._pdfDoc = pdfDoc;
    if (!pdfDoc.numPages) {
      this.replaceChildren(el('div', { class: 'notice m-12' }, 'PDF contains no pages.'));
      return;
    }

    const renderScale = Math.min(2, window.devicePixelRatio || 1.5) * 1.5;
    await this._mountImagePages(pdfDoc.numPages, saved, 'Page ', async (i, setStatus) => {
      setStatus(`Rendering Page ${i + 1} / ${pdfDoc.numPages}…`);
      const page = await pdfDoc.getPage(i + 1);
      const viewport = page.getViewport({ scale: renderScale });
      const canvas = document.createElement('canvas');
      canvas.width = Math.max(1, Math.floor(viewport.width));
      canvas.height = Math.max(1, Math.floor(viewport.height));
      const ctx = canvas.getContext('2d', { alpha: false });
      await page.render({ canvasContext: ctx, viewport }).promise;
      page.cleanup();
      const blob = await new Promise((resolve, reject) => {
        canvas.toBlob((b) => (b ? resolve(b) : reject(new Error('Failed to encode PDF page'))), 'image/png');
      });
      const blobUrl = URL.createObjectURL(blob);
      this._pageUrls.push(blobUrl);
      return { src: blobUrl, alt: `Page ${i + 1}` };
    }, zipMod);
  }

  /** Turns the page by `keys` (what each does), the focus staying where it
   *  is; in the toolbar, `bar`, arrows move along its buttons instead. A
   *  button clicked, not pressed by a key, leaves the focus on `page`. */
  _turnedBy(bar, keys, page) {
    this._onKey = (e) => {
      const turn = Object.hasOwn(keys, e.key) && keys[e.key];
      if (!turn || e.altKey || e.ctrlKey || e.metaKey || (e.key.startsWith('Arrow') && bar.contains(e.target))) return;
      e.preventDefault();
      turn();
    };
    document.addEventListener('keydown', this._onKey);
    bar.addEventListener('click', (e) => { if (e.detail) page.focus(); });
  }

  async _mountImagePages(total, saved, labelPrefix, loadPage, zipMod) {
    const { el } = this._host;
    let idx = Math.min(saved.index, total - 1);
    let kept = saved.kept ? idx : -1;
    let rtl = zipMod.defaultReadingDirection(this._host.context, this._host.mediaType) === 'rtl';
    let twoPage = false;
    let userPickedSpread = false;
    let loadToken = 0;
    const cache = new Map();
    const inflight = new Map();

    const getPage = (i, setStatus) => {
      if (cache.has(i)) return Promise.resolve(cache.get(i));
      if (inflight.has(i)) return inflight.get(i);
      const p = Promise.resolve().then(() => loadPage(i, setStatus)).then((res) => {
        cache.set(i, res);
        inflight.delete(i);
        return res;
      }, (err) => {
        inflight.delete(i);
        throw err;
      });
      inflight.set(i, p);
      return p;
    };

    const prefetch = (from) => {
      const ahead = twoPage ? [from + 2, from + 3] : [from + 1, from + 2];
      for (const n of ahead) {
        if (n >= 0 && n < total && !cache.has(n) && !inflight.has(n)) {
          getPage(n, () => {}).catch((err) => console.warn(`[palantarr-reader] Prefetch page ${n + 1} failed:`, err));
        }
      }
    };

    const imgA = el('img', { class: 'reader-page-img', alt: '' });
    const imgB = el('img', { class: 'reader-page-img', alt: '', hidden: '' });
    const canvas = el('div', { class: 'reader-canvas', tabindex: '0', role: 'group', 'aria-label': 'Page' }, [imgA, imgB]);
    const status = el('span', { class: 'muted text-sm' }, '');
    const errorBox = el('div');
    const leftBtn = el('button', { class: 'btn btn-xs', type: 'button' }, '');
    const rightBtn = el('button', { class: 'btn btn-xs', type: 'button' }, '');
    const spreadBtn = el('button', { class: 'btn btn-xs', type: 'button' }, '');
    const dirBtn = el('button', { class: 'btn btn-xs', type: 'button' }, '');

    const showPageError = (pageNum, err) => {
      errorBox.replaceChildren(this._host.failed(`Could not load ${labelPrefix}${pageNum}`, err, () => show(idx)));
    };

    const autoCheckSpread = () => {
      if (userPickedSpread || total <= 1 || !imgA.naturalWidth || !imgA.naturalHeight) return;
      const canvasH = canvas.clientHeight || window.innerHeight;
      const canvasW = canvas.clientWidth || window.innerWidth;
      const singleW = Math.min(canvasW, (imgA.naturalWidth / imgA.naturalHeight) * canvasH);
      const wantTwo = zipMod.shouldDefaultTwoPage(canvasW, singleW);
      if (wantTwo !== twoPage) {
        twoPage = wantTwo;
        syncControls();
        show(idx);
      }
    };

    imgA.onload = autoCheckSpread;
    imgA.onerror = () => showPageError(idx + 1, new Error('Image failed to decode or stream'));
    imgB.onerror = () => showPageError(idx + 2, new Error('Image failed to decode or stream'));

    const stepSize = () => (twoPage ? 2 : 1);

    const syncControls = () => {
      leftBtn.textContent = rtl ? '← Next' : '← Prev';
      rightBtn.textContent = rtl ? 'Prev →' : 'Next →';
      spreadBtn.textContent = twoPage ? '2 Pages' : '1 Page';
      spreadBtn.title = 'Toggle single-page or two-page spread view';
      dirBtn.textContent = rtl ? 'Manga (RTL)' : 'Comic (LTR)';
      dirBtn.title = 'Toggle reading direction (Left-to-Right / Right-to-Left)';
      canvas.classList.toggle('spread', twoPage);
      canvas.classList.toggle('rtl', rtl);
    };

    const show = async (next) => {
      const token = ++loadToken;
      idx = Math.max(0, Math.min(total - 1, next));
      const indices = zipMod.spreadIndices(idx, total, twoPage);
      errorBox.replaceChildren();
      status.textContent = `Loading ${labelPrefix}${indices.map((n) => n + 1).join('–')} / ${total}…`;
      try {
        const loaded = await Promise.all(indices.map((n, pos) =>
          getPage(n, (stepText) => { if (token === loadToken && pos === 0 && stepText) status.textContent = stepText; }),
        ));
        if (token !== loadToken) return;
        imgA.src = loaded[0].src;
        imgA.alt = loaded[0].alt;
        if (loaded[1]) {
          imgB.hidden = false;
          imgB.src = loaded[1].src;
          imgB.alt = loaded[1].alt;
          status.textContent = `${labelPrefix}${indices[0] + 1}–${indices[1] + 1} / ${total}`;
        } else {
          imgB.hidden = true;
          imgB.removeAttribute('src');
          status.textContent = `${labelPrefix}${indices[0] + 1} / ${total}`;
        }
        // The first page shown, which is there however many are at once.
        if (idx !== kept) {
          kept = idx;
          this._saveCursor({ index: idx, total, read: indices.length });
        }
        prefetch(idx);
      } catch (err) {
        if (token !== loadToken) return;
        status.textContent = `${labelPrefix}${idx + 1} / ${total} (failed)`;
        showPageError(idx + 1, err);
      }
    };

    leftBtn.onclick = () => show(idx + (rtl ? stepSize() : -stepSize()));
    rightBtn.onclick = () => show(idx + (rtl ? -stepSize() : stepSize()));
    spreadBtn.onclick = () => { userPickedSpread = true; twoPage = !twoPage; syncControls(); show(idx); };
    dirBtn.onclick = () => { rtl = !rtl; syncControls(); };
    syncControls();

    const bar = el('div', { class: 'flex gap-8 items-center flex-wrap' }, [leftBtn, status, rightBtn, spreadBtn, dirBtn]);
    this._turnedBy(bar, {
      ArrowRight: () => rightBtn.onclick(),
      ArrowLeft: () => leftBtn.onclick(),
      PageDown: () => show(idx + stepSize()),
      PageUp: () => show(idx - stepSize()),
    }, canvas);
    this._onResize = autoCheckSpread;
    window.addEventListener('resize', this._onResize);

    this.replaceChildren(el('div', { class: 'reader-stage' }, [
      bar,
      errorBox,
      canvas,
    ]));
    if (document.hasFocus()) canvas.focus();
    await show(idx);
  }

  async _mountCbz(url, saved, zipMod, onProgress) {
    const { el, bytes, readWithProgress } = this._host;
    const archive = await zipMod.openRemoteZip(url, { onProgress, readWithProgress });
    const pages = zipMod.comicPageEntries(archive.entries);
    if (!pages.length) {
      this.replaceChildren(el('div', { class: 'notice m-12' }, 'No image pages found in CBZ archive.'));
      return;
    }
    await this._mountImagePages(pages.length, saved, 'Page ', async (i, setStatus) => {
      const label = `Downloading Page ${i + 1} / ${pages.length}`;
      setStatus(`${label} (${bytes(pages[i].compSize)})…`);
      const data = await archive.readEntry(pages[i], (loaded, total) => setStatus(`${label}: ${bytes(loaded)} / ${bytes(total)}…`));
      const blobUrl = URL.createObjectURL(new Blob([data], { type: zipMod.imageMimeType(pages[i].name) }));
      this._pageUrls.push(blobUrl);
      return { src: blobUrl, alt: pages[i].name };
    }, zipMod);
  }

  async _mountImages(images, saved, zipMod) {
    const host = this._host;
    await this._mountImagePages(images.length, saved, 'Page ', async (i, setStatus) => {
      const label = `Downloading Page ${i + 1} / ${images.length}`;
      setStatus(`${label}…`);
      const { url } = await host.assetGrantUrl(images[i].id);
      const data = await host.fetchWithProgress(url, (loaded, total) => setStatus(`${label}: ${host.bytes(loaded)}${total ? ` / ${host.bytes(total)}` : ''}…`));
      const blobUrl = URL.createObjectURL(new Blob([data], { type: images[i].content_type || 'application/octet-stream' }));
      this._pageUrls.push(blobUrl);
      return { src: blobUrl, alt: images[i].filename || `Page ${i + 1}` };
    }, zipMod);
  }

  async _sanitizeEpubNode(node, chapterPath, byName, archive, zipMod) {
    if (node.nodeType === 3) return document.createTextNode(node.nodeValue || '');
    if (node.nodeType !== 1) return null;
    const tag = node.tagName.toUpperCase();

    if (tag === 'IMG' || tag === 'IMAGE') {
      const raw = node.getAttribute('src')
        || node.getAttribute('href')
        || node.getAttribute('xlink:href')
        || node.getAttributeNS('http://www.w3.org/1999/xlink', 'href');
      const resolved = zipMod.resolveZipPath(chapterPath, raw);
      const entry = resolved && byName.get(resolved);
      if (!entry) return null;
      const bytes = await archive.readEntry(entry);
      const blobUrl = URL.createObjectURL(new Blob([bytes], { type: zipMod.imageMimeType(entry.name) }));
      this._chapterUrls.push(blobUrl);
      const img = document.createElement('img');
      img.className = 'reader-epub-img';
      img.src = blobUrl;
      img.alt = node.getAttribute('alt') || '';
      return img;
    }

    if (tag === 'SVG') {
      const innerImg = node.querySelector('image');
      if (innerImg) return this._sanitizeEpubNode(innerImg, chapterPath, byName, archive, zipMod);
      return null;
    }

    if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'LINK' || tag === 'META' || tag === 'TITLE') return null;

    const out = SAFE_EPUB_TAGS.has(tag) ? document.createElement(tag.toLowerCase()) : document.createDocumentFragment();
    for (const child of Array.from(node.childNodes)) {
      const clean = await this._sanitizeEpubNode(child, chapterPath, byName, archive, zipMod);
      if (clean) out.appendChild(clean);
    }
    return out;
  }

  async _mountEpub(url, saved, zipMod, onProgress) {
    const { el, bytes, readWithProgress } = this._host;
    const archive = await zipMod.openRemoteZip(url, { onProgress, readWithProgress });
    const byName = new Map(archive.entries.map((e) => [e.name, e]));
    const containerEntry = byName.get('META-INF/container.xml');
    if (!containerEntry) throw new Error('EPUB missing META-INF/container.xml');
    const td = new TextDecoder('utf-8');
    onProgress({ step: 'Reading EPUB spine & table of contents…', loaded: 0, total: 0 });
    const opfPath = zipMod.parseContainerOpfPath(td.decode(await archive.readEntry(containerEntry)));
    const opfEntry = opfPath && byName.get(opfPath);
    if (!opfEntry) throw new Error('EPUB OPF package document not found');
    const chapters = zipMod.parseEpubSpine(td.decode(await archive.readEntry(opfEntry)), opfPath)
      .filter((p) => byName.has(p));
    if (!chapters.length) throw new Error('EPUB has no readable spine chapters');

    let idx = Math.min(saved.index, chapters.length - 1);
    // How far into the chapter the reader is, whatever the screen's size,
    // the text's and the layout; the page shown is the one holding it.
    let at = saved.at;
    let units = { count: 0, at: () => null };
    let parts = [];
    let page = 0;
    let pageStep = 1;
    let totalPages = 1;
    let scrolledTo = 0;
    let paginated = true;
    let twoPage = zipMod.shouldDefaultTwoPage(window.innerWidth, 520);
    let userPickedSpread = false;
    let readerMode = false;
    let fontRem = 1.05;
    let cachedHtml = '';
    const chapterCache = new Map();

    const body = el('article', { class: 'reader-epub-body' });
    const viewport = el('div', { class: 'reader-epub-viewport', tabindex: '0', role: 'group', 'aria-label': 'Page' }, body);
    const errorBox = el('div');
    const status = el('span', { class: 'muted text-sm' }, '');
    const prevBtn = el('button', { class: 'btn btn-xs', type: 'button' }, '← Prev');
    const nextBtn = el('button', { class: 'btn btn-xs', type: 'button' }, 'Next →');
    const layoutBtn = el('button', { class: 'btn btn-xs', type: 'button' }, '');
    const spreadBtn = el('button', { class: 'btn btn-xs', type: 'button' }, '');
    const modeBtn = el('button', { class: 'btn btn-xs', type: 'button' }, '');
    const smallerBtn = el('button', { class: 'btn btn-xs', type: 'button', title: 'Smaller text' }, 'A-');
    const largerBtn = el('button', { class: 'btn btn-xs', type: 'button', title: 'Larger text' }, 'A+');

    const syncButtons = () => {
      layoutBtn.textContent = paginated ? 'Paginated' : 'Scroll';
      spreadBtn.textContent = twoPage ? '2 Pages' : '1 Page';
      spreadBtn.hidden = !paginated;
      modeBtn.textContent = readerMode ? 'Reader mode' : 'Book mode';
      viewport.classList.toggle('paginated', paginated);
      body.style.fontSize = `${fontRem.toFixed(2)}rem`;
    };

    /** Where the nth thing read in the chapter is drawn. */
    const boxOf = (n) => {
      const { part, offset } = units.at(n);
      const node = parts[part];
      if (node.nodeType !== Node.TEXT_NODE) return node.getBoundingClientRect();
      const range = document.createRange();
      range.setStart(node, offset);
      range.setEnd(node, offset + 1);
      return range.getBoundingClientRect();
    };
    const pageOf = (n) => (n < units.count ? Math.floor((boxOf(n).left - body.getBoundingClientRect().left + 2) / pageStep) : totalPages - 1);
    const cover = () => body.classList.contains('reader-epub-cover-page');

    /** Lays the chapter out as the screen and the text are now, and shows
     *  the page the reader is at; at its end, for `at` past it all. */
    const layOut = () => {
      const paged = paginated && !cover();
      if (!paged) {
        for (const p of ['columnWidth', 'columnGap', 'transform']) body.style[p] = '';
        totalPages = 1;
        page = 0;
        status.textContent = cover() && paginated ? `Ch ${idx + 1}/${chapters.length} · Cover` : `Chapter ${idx + 1} / ${chapters.length}`;
        const top = viewport.getBoundingClientRect().top;
        if (at >= units.count) viewport.scrollTop = viewport.scrollHeight;
        else viewport.scrollTop = at ? viewport.scrollTop + boxOf(at).top - top : 0;
        scrolledTo = viewport.scrollTop;
        return;
      }
      viewport.scrollTop = 0;
      const gap = 40;
      const vw = Math.max(280, viewport.clientWidth - 24);
      if (!userPickedSpread) {
        twoPage = zipMod.shouldDefaultTwoPage(vw, 520);
        spreadBtn.textContent = twoPage ? '2 Pages' : '1 Page';
      }
      body.style.columnWidth = `${twoPage ? Math.max(220, Math.floor((vw - gap) / 2)) : vw}px`;
      body.style.columnGap = `${gap}px`;
      pageStep = vw + gap;
      totalPages = Math.max(1, Math.round((body.scrollWidth + gap) / pageStep));
      showPage(Math.max(0, Math.min(totalPages - 1, pageOf(at))));
    };

    const showPage = (n) => {
      page = n;
      body.style.transform = `translateX(${-page * pageStep}px)`;
      status.textContent = `Ch ${idx + 1}/${chapters.length} · ${twoPage ? 'Spread' : 'Page'} ${page + 1}/${totalPages}`;
    };

    /** The reader has gone to what's shown: that's their place, kept. */
    const arrived = () => {
      let read = 1;
      if (cover()) {
        at = 0;
      } else if (paginated) {
        at = zipMod.firstReached(units.count, (n) => pageOf(n) >= page);
        read = (page + 1) / totalPages;
      } else {
        const { top } = viewport.getBoundingClientRect();
        at = zipMod.firstReached(units.count, (n) => boxOf(n).top >= top - 1);
        const end = viewport.scrollTop + viewport.clientHeight;
        read = end >= viewport.scrollHeight - 2 ? 1 : end / viewport.scrollHeight;
      }
      this._saveCursor({ index: idx, total: chapters.length, read, at });
    };

    const turnTo = (n) => { showPage(n); arrived(); };

    const renderChapterContent = async () => {
      this._revokeChapterUrls();
      errorBox.replaceChildren();
      const doc = new DOMParser().parseFromString(cachedHtml, 'text/html');
      if (readerMode) {
        const text = (doc.body && (doc.body.innerText || doc.body.textContent)) || '';
        const paras = text.split(/\n{2,}/).map((p) => p.trim()).filter(Boolean);
        body.replaceChildren(...(paras.length
          ? paras.map((p) => el('p', {}, p))
          : [el('p', { class: 'muted text-sm' }, '(No text in this chapter — switch to Book mode to view images.)')]));
      } else {
        const root = doc.body || doc.documentElement;
        const frag = document.createDocumentFragment();
        if (root) {
          for (const child of Array.from(root.childNodes)) {
            const clean = await this._sanitizeEpubNode(child, chapters[idx], byName, archive, zipMod);
            if (clean) frag.appendChild(clean);
          }
        }
        body.replaceChildren(frag);
      }
      const imgs = Array.from(body.querySelectorAll('img'));
      const isCoverOnly = !readerMode && imgs.length === 1 && !(body.textContent || '').trim();
      body.classList.toggle('reader-epub-cover-page', isCoverOnly);
      if (isCoverOnly) body.replaceChildren(imgs[0]);
      if (imgs.length) {
        await Promise.all(imgs.map((im) => im.complete ? null : new Promise((r) => { im.onload = im.onerror = r; })));
      }
      parts = [];
      const read = document.createTreeWalker(body, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
      while (read.nextNode()) if (read.currentNode.nodeType === Node.TEXT_NODE || read.currentNode.tagName === 'IMG') parts.push(read.currentNode);
      units = zipMod.readingUnits(parts.map((n) => (n.nodeType === Node.TEXT_NODE ? n.data : null)));
      layOut();
    };

    /** Opens chapter `nextIdx`, `to` so far into it; gone to by the reader,
     *  or `opening` where they were. */
    const loadChapter = async (nextIdx, to = 0, opening = false) => {
      idx = Math.max(0, Math.min(chapters.length - 1, nextIdx));
      at = to;
      errorBox.replaceChildren();
      try {
        if (chapterCache.has(idx)) {
          cachedHtml = chapterCache.get(idx);
        } else {
          const label = `Loading Chapter ${idx + 1} / ${chapters.length}`;
          status.textContent = `${label}…`;
          cachedHtml = td.decode(await archive.readEntry(byName.get(chapters[idx]), (loaded, total) => {
            status.textContent = `${label}: ${bytes(loaded)} / ${bytes(total)}…`;
          }));
          chapterCache.set(idx, cachedHtml);
        }
        await renderChapterContent();
        if (!opening || !saved.kept) arrived();
        const next = idx + 1;
        if (next < chapters.length && !chapterCache.has(next)) {
          // Ahead of the reader: a failure is logged, and met again (shown,
          // with a Retry) when the chapter is opened.
          archive.readEntry(byName.get(chapters[next]))
            .then((b) => chapterCache.set(next, td.decode(b)))
            .catch((err) => console.warn(`[palantarr-reader] Prefetch of chapter ${next + 1} failed:`, err));
        }
      } catch (err) {
        status.textContent = `Chapter ${idx + 1} / ${chapters.length} (failed)`;
        errorBox.replaceChildren(this._host.failed(`Could not load Chapter ${idx + 1}`, err, () => loadChapter(idx, to, opening)));
      }
    };

    const step = (delta) => {
      if (!paginated) {
        loadChapter(idx + delta, 0);
        return;
      }
      if (delta > 0) {
        if (page + 1 < totalPages) turnTo(page + 1);
        else if (idx + 1 < chapters.length) loadChapter(idx + 1, 0);
      } else if (delta < 0) {
        if (page > 0) turnTo(page - 1);
        else if (idx > 0) loadChapter(idx - 1, Infinity);
      }
    };

    prevBtn.onclick = () => step(-1);
    nextBtn.onclick = () => step(1);
    layoutBtn.onclick = () => { paginated = !paginated; syncButtons(); layOut(); };
    spreadBtn.onclick = () => { userPickedSpread = true; twoPage = !twoPage; syncButtons(); layOut(); };
    modeBtn.onclick = () => { readerMode = !readerMode; syncButtons(); renderChapterContent(); };
    smallerBtn.onclick = () => { fontRem = Math.max(0.8, fontRem - 0.1); syncButtons(); layOut(); };
    largerBtn.onclick = () => { fontRem = Math.min(1.6, fontRem + 0.1); syncButtons(); layOut(); };

    const on = () => step(1);
    const back = () => step(-1);
    const bar = el('div', { class: 'flex gap-8 items-center flex-wrap' }, [prevBtn, status, nextBtn, layoutBtn, spreadBtn, modeBtn, smallerBtn, largerBtn]);
    this._turnedBy(bar, { ArrowRight: on, PageDown: on, ArrowLeft: back, PageUp: back }, viewport);
    this._onResize = layOut;
    let scrolling;
    viewport.addEventListener('scroll', () => {
      if (paginated || Math.abs(viewport.scrollTop - scrolledTo) < 2) return;
      clearTimeout(scrolling);
      scrolling = setTimeout(() => { if (!paginated && this.isConnected) { scrolledTo = viewport.scrollTop; arrived(); } }, SCROLLED_MS);
    });
    window.addEventListener('resize', this._onResize);

    syncButtons();
    this.replaceChildren(el('div', { class: 'reader-stage' }, [
      bar,
      errorBox,
      viewport,
    ]));
    if (document.hasFocus()) viewport.focus();
    await loadChapter(idx, at, true);
  }
}

if (!customElements.get('palantarr-reader')) {
  customElements.define('palantarr-reader', PalantarrReaderElement);
}
