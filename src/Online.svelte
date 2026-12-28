<script lang="ts">
  import type { QQProfile } from './bridge';
  import { onMount } from 'svelte';
  import { ScanQrCode, RefreshCw, LoaderCircle } from '@lucide/svelte';
  import { api } from './bridge';
  import { t } from './i18n.svelte';
  import Modal from './Modal.svelte';
  let { close, signedIn }: { close: () => void; signedIn: (profile: QQProfile) => void } = $props();
  let box: HTMLDivElement;
  let loading = $state(true),
    failed = $state(false),
    stopped = false;
  let handle: number | undefined;
  let observer: ResizeObserver;
  let checking = false;
  let opened = false;
  let authorized = false;
  let started = 0;
  async function check() {
    if (stopped || checking || failed) return;
    checking = true;
    window.clearTimeout(handle);
    try {
      const status = await api.loginStatus(box.getBoundingClientRect());
      if (stopped) return;
      if (status.signedIn) {
        stopped = true;
        authorized = true;
        signedIn(status);
        return;
      }
      if (status.login) {
        loading = false;
        opened = true;
      }
      if (!opened && performance.now() - started > 24000) {
        failed = true;
        await api.closeLogin();
        return;
      }
      if (opened && !status.login && status.ready && status.guest) {
        loading = true;
        opened = false;
        started = performance.now();
      }
    } catch {
      if (!stopped) failed = true;
    } finally {
      checking = false;
      if (!stopped && !failed) handle = window.setTimeout(check, loading ? 180 : 650);
    }
  }
  async function start() {
    failed = false;
    loading = true;
    opened = false;
    started = performance.now();
    try {
      await api.login();
      if (!stopped) await check();
    } catch {
      failed = true;
    }
  }
  async function retry() {
    failed = false;
    loading = true;
    await api.closeLogin().catch(() => {});
    if (!stopped) await start();
  }
  onMount(() => {
    void start();
    observer = new ResizeObserver(() => {
      if (opened) void check();
    });
    observer.observe(document.documentElement);
    return () => {
      stopped = true;
      observer?.disconnect();
      window.clearTimeout(handle);
      if (!authorized) void api.closeLogin().catch(() => {});
    };
  });
</script>

<Modal title={t('login')} {close} wide>
  <p><ScanQrCode size={17} />{t('scanWith')}</p>
  <div class="portal" bind:this={box}>
    {#if failed}
      <span>{t('loginFailed')}</span><button class="pill main" onclick={retry}>
        <RefreshCw size={16} />{t('tryAgain')}
      </button>
    {:else if loading}
      <LoaderCircle class="loader" size={26} /><span>{t('loginWait')}</span>
    {/if}
  </div>
</Modal>

<style>
  .portal {
    width: 100%;
    height: min(440px, calc(100vh - 116px));
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 17px;
    color: #605d5a;
    font-size: 14px;
  }
  p {
    font-size: 13px;
    color: #57534f;
    margin: 1px auto 8px;
    display: flex;
    gap: 8px;
    align-items: center;
  }
</style>
