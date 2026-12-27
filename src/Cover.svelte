<script lang="ts">
  import { api } from './bridge';
  import type { Track } from './models';
  import logo from '../src-tauri/icons/windnote.svg';
  let { track, size = 42 }: { track?: Track; size?: number } = $props();
  let url = $state('');
  let hue = $derived(
    Array.from(track?.album || track?.title || 'W').reduce((n, c) => (7 * n + c.charCodeAt(0)) % 360, 0),
  );
  $effect(() => {
    const item = track;
    let stopped = false;
    url = '';
    if (item?.hasCover) {
      api
        .cover(item.id)
        .then((src) => {
          if (!stopped) url = src;
        })
        .catch(() => {});
    } else if (item?.albumMid && /^[A-Za-z0-9]{1,64}$/.test(item.albumMid)) {
      url =
        'https://y.gtimg.cn/music/photo_new/T002R' +
        (size > 130 ? '500x500' : '150x150') +
        'M000' +
        item.albumMid +
        '.jpg';
    }
    return () => {
      stopped = true;
    };
  });
</script>

<div class={['cover', { idle: !track }]} style:--size={size + 'px'} style:--hue={hue} aria-hidden="true">
  {#if url}
    <img
      src={url}
      alt=""
      referrerpolicy="no-referrer"
      draggable="false"
      onerror={() => {
        url = '';
      }}
    />
  {:else}
    <div class="record"><i></i></div>
    {#if !track}<img class="logo" src={logo} alt="" />{/if}
  {/if}
</div>

<style>
  .cover {
    width: var(--size);
    height: var(--size);
    max-width: 100%;
    aspect-ratio: 1;
    flex-shrink: 0;
    position: relative;
    overflow: hidden;
    border-radius: 18%;
    display: grid;
    place-items: center;
    background: linear-gradient(136deg, hsl(var(--hue) 44% 83%), hsl(calc(var(--hue) + 35) 43% 61%));
  }
  .cover:after {
    content: '';
    position: absolute;
    inset: 0;
    box-shadow: inset 0 0 0 1px #2b16030d;
    border-radius: inherit;
    pointer-events: none;
  }
  .cover.idle {
    background: linear-gradient(145deg, #f6e9cc, #dfc596);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    animation: appear 220ms ease;
  }
  .record {
    position: absolute;
    width: 86%;
    aspect-ratio: 1;
    border-radius: 50%;
    right: -8%;
    bottom: 7%;
    display: grid;
    place-items: center;
    box-shadow: -2px 4px 10px #0003;
    background:
      repeating-radial-gradient(transparent 0 3%, #ffffff18 3% 3.55%),
      repeating-conic-gradient(
        from 12deg,
        #17171a 0deg,
        #4b4a48 28deg,
        #151518 52deg,
        #18181a 92deg,
        #3c3b41 122deg,
        #17171a 170deg
      );
  }
  .record i {
    width: 43%;
    aspect-ratio: 1;
    border-radius: 50%;
    background: radial-gradient(circle, #151517 0 6%, hsl(var(--hue) 55% 75%) 7%);
  }
  .idle .record {
    width: 89%;
    right: -22%;
    bottom: 5%;
  }
  .idle .record i {
    background: #f6e0b0;
  }
  .logo {
    width: 32%;
    height: 32%;
    position: absolute;
    right: 6%;
    top: 34%;
  }
</style>
