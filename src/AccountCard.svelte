<script lang="ts">
  import { Gem, ScanQrCode } from '@lucide/svelte';
  import type { LibrarySync } from './models';
  import { t } from './i18n.svelte';
  import { reveal } from './motion';
  import Avatar from './Avatar.svelte';
  import { scrollList } from './scroll';
  let {
    collapsed,
    account,
    cloud,
    syncing,
    login,
    logout,
    sync,
  }: {
    collapsed: boolean;
    account: string;
    cloud: LibrarySync;
    syncing: boolean;
    login: () => void;
    logout: () => void;
    sync: () => void;
  } = $props();
  let open = $state(false);
  let trigger: HTMLButtonElement;
  function watch(root: HTMLElement) {
    let timer: number | undefined;
    const close = () => {
      window.clearTimeout(timer);
      open = false;
    };
    const enter = (e: PointerEvent) => {
      window.clearTimeout(timer);
      if (e.pointerType === 'mouse' && account) open = true;
    };
    const leave = (e: PointerEvent) => {
      // Allow passing through the small gap between the trigger and the card.
      if (e.pointerType !== 'touch') timer = window.setTimeout(close, 130);
    };
    const outside = (e: Event) => {
      if (!root.contains(e.target as Node)) close();
    };
    function key(e: KeyboardEvent) {
      if (e.key === 'Escape' && open) {
        e.preventDefault();
        close();
        if (root.contains(document.activeElement)) trigger.focus();
      }
    }
    root.addEventListener('pointerenter', enter);
    root.addEventListener('pointerleave', leave);
    window.addEventListener('blur', close);
    window.addEventListener('keydown', key, true);
    window.addEventListener('focusin', outside);
    window.addEventListener('pointerdown', outside, true);
    return () => {
      window.clearTimeout(timer);
      root.removeEventListener('pointerenter', enter);
      root.removeEventListener('pointerleave', leave);
      window.removeEventListener('blur', close);
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('focusin', outside);
      window.removeEventListener('pointerdown', outside, true);
    };
  }
  $effect(() => {
    if (!account) open = false;
  });
</script>

<div class={['account-anchor', { collapsed }]} {@attach watch}>
  <button
    class="user"
    aria-label={account || t('login')}
    bind:this={trigger}
    aria-expanded={account ? open : undefined}
    aria-haspopup={account ? 'dialog' : undefined}
    onclick={() => (account ? (open = true) : login())}
  >
    {#if account}<Avatar url={cloud.avatar} name={cloud.name} size={28} />{:else}<span class="user-icon">
        <ScanQrCode size={17} />
      </span>{/if}
    <span class="ellipsis">{account || t('login')}</span>
  </button>

  {#if open && account}
    <div class="bridge">
      <div
        class="panel account-card"
        {@attach scrollList}
        role="dialog"
        aria-label={t('account')}
        in:reveal={{ dy: 7, scale: 0.98, duration: 170 }}
        out:reveal={{ dy: 4, scale: 0.99, duration: 100 }}
      >
        <div class="profile">
          <Avatar url={cloud.avatar} name={account} size={52} />
          <div class="identity">
            <h2 class="ellipsis">{account}</h2>
            <span
              class={[
                'tier',
                { badge: cloud.membership === 'green' || cloud.membership === 'super' },
                cloud.membership,
              ]}
            >
              {#if cloud.membership === 'green' || cloud.membership === 'super'}<Gem size={14} />{/if}
              {t(cloud.membership)}
            </span>
          </div>
        </div>
        <dl>
          {#each [[t('likes'), cloud.favoritesTotal || cloud.favorites.length], [t('mine'), cloud.playlists.length], [t('collected'), cloud.collected.length]] as [label, count]}
            <div>
              <dt>{label}</dt>
              <dd>{syncing && !count ? '…' : count}</dd>
            </div>
          {/each}
        </dl>
        <div class="profile-actions">
          <button
            class="pill subtle"
            onclick={() => {
              open = false;
              logout();
            }}
          >
            {t('signOut')}
          </button>
          <button class="pill main" disabled={syncing} onclick={() => sync()}>
            {t(syncing ? 'syncing' : 'sync')}
          </button>
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .account-anchor {
    position: absolute;
    left: 0;
    right: 40px;
    top: calc(50% - 18.5px);
    transition:
      top 320ms var(--ease),
      left 320ms var(--ease),
      right 320ms var(--ease);
    min-width: 0;
  }
  .account-anchor.collapsed {
    left: calc(50% - 18px);
    right: calc(50% - 18px);
    top: calc(50% - 40px);
  }
  .user .ellipsis {
    transition: opacity 160ms var(--ease);
  }
  .collapsed .user {
    gap: 0;
    padding-right: 4px;
  }
  .collapsed .user .ellipsis {
    opacity: 0;
  }
  .bridge {
    position: absolute;
    left: 0;
    bottom: 100%;
    padding-bottom: 10px;
    z-index: 12;
  }
  .account-card {
    width: min(296px, calc(100vw - 32px));
    max-height: calc(100vh - var(--dock-space) - 12px);
    overflow: auto;
    overscroll-behavior: contain;
    padding: 20px;
    transform-origin: bottom left;
  }
  .profile,
  .profile-actions {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .identity {
    min-width: 0;
  }
  .profile .tier {
    font-size: 12px;
  }
  .profile-actions {
    justify-content: space-between;
    flex-wrap: wrap;
  }
  dl {
    padding: 16px 0;
    margin: 16px 0;
    border-block: 1px solid var(--line);
    display: flex;
  }
  dl div {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    display: flex;
    flex-direction: column-reverse;
    align-items: center;
    justify-content: flex-end;
    gap: 3px;
    text-align: center;
  }
  dl div + div {
    border-left: 1px solid var(--line);
  }
  dt {
    font-size: 12px;
    color: var(--muted);
  }
  dd {
    margin: 0;
    font-size: 19px;
    font-weight: 650;
  }
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 10px;
    font-weight: 720;
    color: #14754f;
  }
  .badge.super {
    color: #925516;
  }
  @media (max-width: 350px), (max-height: 410px) {
    .account-card {
      padding: 14px;
      border-radius: 20px;
    }
    dl {
      margin: 11px 0;
      padding: 11px 0;
    }
  }
  :global([data-dark='true']) .badge {
    color: #83e0ae;
  }
  :global([data-dark='true']) .badge.super {
    color: #ffca86;
  }
  .user {
    gap: 6px;
    color: var(--ink);
    height: 37px;
    min-width: 0;
    width: 100%;
    justify-content: flex-start;
    padding: 0 5px 0 4px;
    font-size: 13px;
    font-weight: 500;
    border-radius: 24px;
    background: var(--hover);
  }
  .user:hover {
    background: var(--rail);
  }
  .user-icon {
    flex-shrink: 0;
    display: grid;
    place-items: center;
    width: 27px;
    height: 27px;
    border-radius: 50%;
    background: var(--surface);
    color: var(--ink);
  }
</style>
