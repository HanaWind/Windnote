<script lang="ts">
  import { api } from './bridge';
  import { t, errorText } from './i18n.svelte';
  import { clock } from './models';
  import Modal from './Modal.svelte';
  import { LoaderCircle } from '@lucide/svelte';
  let { id, close }: { id: number; close: () => void } = $props();
</script>

<Modal title={t('audioInfo')} {close}>
  {#await api.audioInfo(id)}
    <div class="flex"><LoaderCircle size={16} class="loader" />{t('loading')}</div>
  {:then info}
    <dl>
      {#each [[t('fileName'), info.fileName], [t('trackTitle'), info.title], [t('artist'), info.artist], [t('albumName'), info.album], [t('time'), clock(info.duration)], [t('bitRate'), info.bitrate && info.bitrate + ' kbps'], [t('sampleRate'), info.sampleRate && info.sampleRate + ' Hz'], [t('bitDepth'), info.bitDepth && info.bitDepth + ' bit']] as [label, value]}
        <div>
          <dt>{label}</dt>
          <dd>{value ?? '—'}</dd>
        </div>
      {/each}
    </dl>
  {:catch error}
    <p class="danger">{errorText(error)}</p>
  {/await}
</Modal>

<style>
  dl {
    margin: 0;
    font-size: 13px;
    line-height: 1.55;
  }
  dl div {
    display: grid;
    grid-template-columns: min(96px, 36%) minmax(0, 1fr);
    gap: 8px;
    padding: 9px 0;
  }
  dl div + div {
    border-top: 1px solid var(--line);
  }
  dt {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
    font-weight: 550;
    user-select: text;
    cursor: text;
  }
</style>
