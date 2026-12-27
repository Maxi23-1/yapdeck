<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import Modal from "./Modal.svelte";
  import ToolsCard from "./ToolsCard.svelte";

  /** `retry` repeats what could not be done without the download. */
  let { retry, onclose }: { retry: () => void; onclose: () => void } = $props();
</script>

<Modal title={t("tools.title")} width={480} {onclose}>
  <ToolsCard bare onready={() => (onclose(), retry())} />
</Modal>
