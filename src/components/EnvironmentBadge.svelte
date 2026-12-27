<script lang="ts">
  import { environmentName, environmentTag } from "../lib/environment";
  import { tr } from "../lib/i18n.svelte";

  let { environment }: { environment: string } = $props();
</script>

<span class={["env-badge", environment]} title={tr("Environment: {name}", { name: environmentName(environment) })}>
  {environmentTag(environment)}
</span>

<style>
  .env-badge {
    --env: var(--text-muted);
    flex-shrink: 0;
    max-width: 90px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 1px 5px;
    border-radius: 5px;
    font-size: 9.5px;
    font-weight: 700;
    line-height: 1.3;
    letter-spacing: 0.03em;
    background: color-mix(in srgb, var(--env) 18%, transparent);
    color: color-mix(in srgb, var(--env) 60%, var(--text-primary));
  }

  .env-badge.production {
    background: #c62828;
    color: #fff;
  }

  .env-badge.staging {
    --env: #d97706;
  }

  .env-badge.development {
    --env: #0f9d58;
  }
</style>
