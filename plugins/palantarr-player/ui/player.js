// <palantarr-player>: HTML5 <video>/<audio> component viewer. Plays files as
// they are over short-lived Range grant URLs, or as their media server
// converts them where the browser can't, turns .srt sidecars to WebVTT,
// syncs playback progress, and docks audio playback to the shell bottom bar.

const STYLE = `
.player-stage { display: flex; flex-direction: column; gap: 12px; padding: 12px; height: 100%; }
.player-audio { width: 100%; }
.player-audio-stage { flex: 1 1 auto; display: flex; align-items: center; justify-content: center; padding: 20px 12px; min-height: 360px; }
.player-audio-card { width: min(560px, 100%); display: flex; flex-direction: column; align-items: center; gap: 14px; padding: 24px 20px; border-radius: 12px; background: var(--bg-surface, #13161c); border: 1px solid var(--border, #22262d); text-align: center; }
.player-audio-art { --w: 200px; --sit: 0.5; width: 200px; height: 200px; border-radius: 10px; object-fit: cover; border: 1px solid var(--border, #22262d); background: var(--bg-elevated, #1a1f29); }
.player-audio-fallback { display: flex; align-items: center; justify-content: center; font-size: 3.25rem; color: var(--fg-muted, #9aa3b2); }
.player-audio-info { display: flex; flex-direction: column; gap: 4px; max-width: 100%; }
.player-audio-title { margin: 0; font-size: 1.15rem; }
.player-video { width: 100%; max-height: 74vh; background: #000; border-radius: 6px; }
.player-meta { display: flex; flex-direction: column; gap: 6px; padding: 10px 14px; border-radius: 6px; background: var(--surface, #13161c); border: 1px solid var(--border, #22262d); }
.player-meta-head { display: flex; align-items: baseline; flex-wrap: wrap; gap: 8px; }
.player-meta-overview { margin: 0; font-size: 0.9rem; line-height: 1.5; color: var(--muted, #9aa3b2); max-width: 82ch; }
`;

class PalantarrPlayerElement extends HTMLElement {
  connectedCallback() {
    this._host = this.palantarr;
    if (!this._host) return;
    this._host.injectStyle('palantarr-player', STYLE);
    this._saver = this._host.progressSaver(this._host.saveItemProgress, (msg) => this._host.toast(msg, true));
    this._render();
  }

  disconnectedCallback() {
    if (this._timer) clearInterval(this._timer);
    this._letGo();
    if (this._over) this._over();
    for (const url of this._blobs || []) URL.revokeObjectURL(url);
    this._blobs = [];
  }

  /** Lets go of the track playing now. */
  _letGo() {
    this._media = null;
    if (this._detach) this._detach();
    this._detach = null;
  }

  async _render() {
    const host = this._host;
    const { el } = host;
    this._blobs = [];
    const loading = host.viewerLoading('Fetching media assets…');
    this.replaceChildren(loading.node);

    try {
      const [{ assets = [] }, saved, srtMod, streamMod, sessionMod] = await Promise.all([
        host.itemAssets(),
        host.savedProgress(() => host.itemProgress(), () => this._render()),
        host.module('srt.js'),
        host.module('stream.js'),
        host.module('session.js'),
      ]);
      this._saveProgress = saved.saving ? this._saver : () => Promise.resolve();
      const playable = streamMod.tracks(assets);
      if (!playable.length) {
        this.replaceChildren(el('div', { class: 'notice m-12' }, 'No directly playable video or audio assets found for this item.'));
        return;
      }
      const subs = assets.filter((a) => a.role === 'subtitle' || /\.(srt|vtt)$/i.test(a.filename || ''));
      const ways = (file) => streamMod.ways(assets, file);
      await this._mountPlayer(playable, subs, saved.items, { srtMod, streamMod, sessionMod, ways }, loading.update);
      if (saved.notice) this.prepend(saved.notice);
    } catch (err) {
      this.replaceChildren(host.failed('Could not start player', err, () => this._render()));
    }
  }

  _partFor(asset) {
    const pid = asset && asset.part_id;
    const parts = (this._host && this._host.context && this._host.context.parts) || [];
    if (!pid || !Array.isArray(parts)) return null;
    for (const p of parts) {
      if (p && p.id === pid) return { parent: null, part: p };
      for (const child of (p && p.parts) || []) {
        if (child && child.id === pid) return { parent: p, part: child };
      }
    }
    return null;
  }

  _assetLabel(asset) {
    const hit = this._partFor(asset);
    if (hit) {
      const season = hit.parent && hit.parent.number != null ? `S${String(hit.parent.number).padStart(2, '0')} · ` : '';
      return `${season}${hit.part.label}`;
    }
    const name = asset.filename || asset.id;
    return asset.kind ? `${asset.kind[0].toUpperCase()}${asset.kind.slice(1)} · ${name}` : name;
  }

  _metaPanel(asset) {
    const ctx = (this._host && this._host.context) || {};
    const { el } = this._host;
    const hit = this._partFor(asset);
    const heading = hit
      ? [
          hit.parent && hit.parent.number != null ? `Season ${hit.parent.number}` : (hit.parent && hit.parent.label),
          hit.part.label,
        ].filter(Boolean).join(' · ')
      : (ctx.title || asset.filename || '');
    const sub = hit
      ? [ctx.title, hit.part.released].filter(Boolean).join(' · ')
      : [ctx.subtitle, asset.filename].filter(Boolean).join(' · ');
    const overview = (hit && hit.part.overview) || ctx.overview || '';
    if (!heading && !overview) return null;
    return el('div', { class: 'player-meta' }, [
      el('div', { class: 'player-meta-head' }, [
        heading ? el('strong', {}, heading) : null,
        sub ? el('span', { class: 'muted text-xs' }, sub) : null,
      ]),
      overview ? el('p', { class: 'player-meta-overview' }, overview) : null,
    ]);
  }

  async _mountPlayer(playable, subs, progressItems, { srtMod, streamMod, sessionMod, ways }, setStep) {
    const host = this._host;
    const { el } = host;
    // Applied once, to the saved track only: every other track starts at 0.
    const length = streamMod.lengthOf(playable);
    let resume = srtMod.resumePoint(progressItems, length);
    let active = playable[resume ? resume.track : 0];
    this._rate = this._rate || 1;
    const stage = el('div', { class: 'player-stage' });
    const statusBar = el('div', { class: 'muted text-xs', hidden: '' }, '');
    const errorBox = el('div');

    // Each step and its bytes: on the loading view until the player is up,
    // then on its status line.
    let mounted = false;
    let stepText = '';
    const step = (msg, loaded = 0, total = 0) => {
      if (!mounted) {
        setStep(msg, loaded, total);
        return;
      }
      if (msg) stepText = msg;
      const got = loaded > 0 ? ` ${host.bytes(loaded)}${total > 0 ? ` / ${host.bytes(total)}` : ''}` : '';
      statusBar.hidden = false;
      statusBar.textContent = stepText + got;
    };

    const buildAudioArt = (ctx) => {
      const fallback = () => el('div', { class: 'player-audio-art player-audio-fallback', 'aria-hidden': 'true' }, '♪');
      return host.picture(srtMod.audioArtwork(ctx), { of: ctx.title, class: 'player-audio-art', cover: 1, alt: ctx.title || '', instead: fallback });
    };

    // A track's load, its failure shown in place of the player with a Retry.
    const play = (asset, from) => loadTrack(asset, from).catch((err) => {
      if (this._over) this._over();
      this.replaceChildren(host.failed(`Could not load ${this._assetLabel(asset)}`, err, () => play(asset, from)));
    });

    // `at`: the second to go on from, of a track that was playing already;
    // `retried`: since its address went.
    const loadTrack = async (asset, { at = 0, retried = false } = {}) => {
      active = asset;
      if (this._timer) clearInterval(this._timer);
      errorBox.replaceChildren();
      this._letGo();
      // Not let go of between tracks: a phone keeps the app running for it.
      if (this._over) this._over(true);
      const { file, converted } = ways(asset);
      const source = (this._convert && converted) || file;
      step(source === file ? `Preparing stream for ${this._assetLabel(asset)}…` : `Waiting for the server to convert ${this._assetLabel(asset)}…`);

      const { url } = await host.assetGrantUrl(source.id);
      const isAudio = /^audio\//i.test(asset.content_type || '');
      const media = el(isAudio ? 'audio' : 'video', {
        controls: '',
        autoplay: '',
        playsinline: '',
        class: isAudio ? 'player-audio' : 'player-video',
      });
      media.playbackRate = this._rate;
      this._media = media;
      const here = () => media.currentTime || at;

      media.addEventListener('waiting', () => {
        statusBar.hidden = false;
        statusBar.textContent = 'Buffering…';
      });
      media.addEventListener('stalled', () => {
        statusBar.hidden = false;
        statusBar.textContent = 'Stream stalled — waiting for data…';
      });
      media.addEventListener('canplay', () => { statusBar.hidden = true; });
      media.addEventListener('playing', () => { statusBar.hidden = true; errorBox.replaceChildren(); });
      const failed = ({ code, message }) => {
        if (this._media !== media) return;
        const next = streamMod.onFailure({
          code, converted: source !== file, canConvert: !!converted, played: media.currentTime, retried: retried && media.currentTime - at < 10,
        });
        if (next === 'convert') {
          this._convert = true;
          play(asset, { at: here() });
          return;
        }
        if (next === 'again') {
          play(asset, { at: here(), retried: true });
          return;
        }
        const reasons = { 1: 'Playback aborted', 2: 'Network error while streaming', 3: 'Media decode error', 4: 'Unsupported media format or source' };
        statusBar.hidden = true;
        if (this._over) this._over();
        errorBox.replaceChildren(host.failed('Playback error', new Error(message || reasons[code] || 'Playback failed'), () => play(asset, { at: here() })));
      };
      media.addEventListener('error', () => failed(media.error || {}));

      const activeIdx = playable.indexOf(active);
      media.addEventListener('loadedmetadata', () => {
        media.playbackRate = this._rate;
        // Its sound alone: a picture this browser can't decode.
        if (!isAudio && source === file && converted && !media.videoWidth) {
          failed({ code: 3 });
          return;
        }
        const start = at || srtMod.resumeSeconds(resume, activeIdx, media.duration);
        resume = null;
        if (start > 2 && start < media.duration - 5) media.currentTime = start;
      }, { once: true });

      const report = (finished) => {
        // What comes with the media has no place in it to keep.
        if (activeIdx >= length) return;
        const dur = Number.isFinite(media.duration) ? media.duration : 0;
        this._saveProgress({
          finished: !!finished,
          position: finished ? 1 : srtMod.progressPosition(activeIdx, length, media.currentTime, dur),
          cursor: srtMod.progressCursor(activeIdx, media.currentTime, length),
        });
      };
      media.addEventListener('pause', () => report(false));
      media.addEventListener('ended', () => {
        if (activeIdx < length - 1) play(playable[activeIdx + 1]);
        else report(true);
      });
      this._timer = setInterval(() => { if (!media.paused && !media.ended) report(false); }, 15000);

      this._detach = await streamMod.attach(media, source, url, () => host.module('hls.js'), failed);

      if (!isAudio && subs.length) {
        const missing = [];
        for (const [n, sub] of subs.entries()) {
          step(`Loading subtitle track ${n + 1} of ${subs.length}…`);
          try {
            const subGrant = await host.assetGrantUrl(sub.id);
            const raw = new TextDecoder().decode(await host.fetchWithProgress(subGrant.url, (loaded, total) => step(null, loaded, total)));
            const vtt = /\.srt$/i.test(sub.filename || '') || !raw.trimStart().startsWith('WEBVTT')
              ? srtMod.srtToVtt(raw)
              : raw;
            const blobUrl = URL.createObjectURL(new Blob([vtt], { type: 'text/vtt' }));
            this._blobs.push(blobUrl);
            media.appendChild(el('track', {
              kind: 'subtitles',
              label: sub.language || sub.filename || 'Subtitles',
              srclang: sub.language || 'en',
              src: blobUrl,
            }));
          } catch (err) {
            missing.push([sub.filename || sub.id, err]);
          }
        }
        if (missing.length) {
          const names = missing.map(([name]) => name).join(', ');
          errorBox.replaceChildren(host.failed(`Could not load subtitles (${names})`, missing[0][1], () => play(asset, { at: here() })));
        }
      }

      const skip = (by) => { media.currentTime = srtMod.clampSeek(media.currentTime, by, media.duration); };
      const ctx = host.context || {};
      const track = (n) => (playable[n] ? () => play(playable[n]) : null);
      this._over = sessionMod.present(media, {
        title: ctx.title || this._assetLabel(asset),
        artist: playable.length > 1 ? this._assetLabel(asset) : ctx.subtitle,
        // As the page loads it, which isn't always the path it's given by.
        artwork: el('img', { src: srtMod.audioArtwork(ctx) || '' }).src,
      }, { seek: skip, previous: track(activeIdx - 1), next: track(activeIdx + 1) });

      const controls = [
        el('button', {
          class: 'btn btn-xs',
          type: 'button',
          'aria-label': 'Skip back 15 seconds',
          onclick: () => skip(-15),
        }, '↺ -15s'),
        el('button', {
          class: 'btn btn-xs',
          type: 'button',
          'aria-label': 'Skip forward 30 seconds',
          onclick: () => skip(30),
        }, '+30s ↻'),
        el('select', {
          class: 'field-input field-compact',
          'aria-label': 'Playback speed',
          onchange: (e) => {
            const nextRate = Number(e.target.value) || 1;
            this._rate = nextRate;
            media.playbackRate = nextRate;
          },
        }, srtMod.PLAYBACK_RATES.map((r) => el('option', { value: String(r), selected: r === this._rate ? '' : null }, srtMod.formatRate(r)))),
      ];
      if (!isAudio && document.pictureInPictureEnabled) {
        controls.push(el('button', {
          class: 'btn btn-xs',
          type: 'button',
          title: 'A window of its own, over everything else',
          onclick: () => {
            const done = document.pictureInPictureElement ? document.exitPictureInPicture() : media.requestPictureInPicture();
            done.catch((err) => host.toast(`Could not pop out: ${err.message || err}`, true));
          },
        }, 'Pop out'));
      }
      if (converted) {
        controls.push(el('select', {
          class: 'field-input field-compact',
          'aria-label': 'How it plays',
          onchange: (e) => {
            this._convert = e.target.value === 'converted';
            play(asset, { at: here() });
          },
        }, [
          el('option', { value: 'file', selected: source === file ? '' : null }, 'As it is'),
          el('option', { value: 'converted', selected: source === file ? null : '' }, 'Converted'),
        ]));
      }
      if (playable.length > 1) {
        controls.push(
          el('button', {
            class: 'btn btn-xs',
            type: 'button',
            disabled: activeIdx <= 0 ? '' : null,
            onclick: () => { if (activeIdx > 0) play(playable[activeIdx - 1]); },
          }, '← Prev'),
          el('select', {
            class: 'field-input field-compact',
            'aria-label': 'Select track',
            onchange: (e) => {
              const next = playable[Number(e.target.value)];
              if (next) play(next);
            },
          }, playable.map((a, idx) => el('option', { value: String(idx), selected: a === active ? '' : null }, this._assetLabel(a)))),
          el('button', {
            class: 'btn btn-xs',
            type: 'button',
            disabled: activeIdx >= playable.length - 1 ? '' : null,
            onclick: () => { if (activeIdx < playable.length - 1) play(playable[activeIdx + 1]); },
          }, 'Next →'),
        );
      }

      const meta = this._metaPanel(asset);
      const toolbar = el('div', { class: 'flex gap-8 items-center flex-wrap' }, controls);
      if (isAudio) {
        const trackSub = [ctx.subtitle, playable.length > 1 ? this._assetLabel(asset) : asset.filename].filter(Boolean).join(' · ');
        const audioStage = el('div', { class: 'player-audio-stage' }, [
          el('div', { class: 'player-audio-card' }, [
            buildAudioArt(ctx),
            el('div', { class: 'player-audio-info' }, [
              el('h2', { class: 'player-audio-title' }, ctx.title || this._assetLabel(asset)),
              trackSub ? el('div', { class: 'muted text-sm' }, trackSub) : null,
            ]),
            media,
            toolbar,
            statusBar,
            errorBox,
          ]),
        ]);
        stage.replaceChildren(audioStage, ...(meta ? [meta] : []));
      } else {
        stage.replaceChildren(
          toolbar,
          statusBar,
          errorBox,
          media,
          ...(meta ? [meta] : []),
        );
      }
      this.replaceChildren(stage);
      mounted = true;
    };

    await loadTrack(active);
  }
}

if (!customElements.get('palantarr-player')) {
  customElements.define('palantarr-player', PalantarrPlayerElement);
}
