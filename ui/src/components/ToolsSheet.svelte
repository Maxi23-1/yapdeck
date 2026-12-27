<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import Modal from "./Modal.svelte";
  import ToolsCard from "./ToolsCard.svelte";

  /** `retry` repeats what could not be done without the download. */
  let { retry, onclose }: { retry: () => void; onclose: () => void } = $props();

  function ready() {
    // Closing takes the sheet away, and what it was to repeat with it.
    const again = retry;
    onclose();
    again();
  }
</script>

<Modal title={t("tools.title")} width={480} {onclose}>
  <ToolsCard bare onready={ready} />
</Modal>
