<script lang="ts">
  import { onMount } from "svelte";
  import type { MixerProgram, MixerView } from "../lib/api";
  import { call } from "../lib/bridge";
  import { t } from "../lib/i18n.svelte";
  import { openMenu } from "../lib/menu.svelte";
  import { PALETTE } from "../lib/palette";
  import { app, attempt, chooseNoise, saveSettings, toggleHearSelf, toast, trySettings, watchLevels } from "../lib/state.svelte";
  import AppIcon, { forgetIcons, programColor } from "../components/AppIcon.svelte";
  import EffectSheet from "../components/EffectSheet.svelte";
  import Fader from "../components/Fader.svelte";
  import Icon, { type IconName } from "../components/Icon.svelte";
  import Invite from "../components/Invite.svelte";
  import Select from "../components/Select.svelte";
  import Strip from "../components/Strip.svelte";
  import Yapper from "../components/Yapper.svelte";

  const SYSTEM = "system";

  let view = $state.raw<MixerView | null>(null);

  /** The program whose effect is being chosen. */
  let picking = $state<string | null>(null);
  const picked = $derived(view?.programs.find((program) => program.id === picking));

  onMount(() => {
    const unwatch = watchLevels();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let busy = false;
    let gone = false;

    async function poll() {
      clearTimeout(timer);
      if (busy || gone || document.hidden) return;
      busy = true;
      try {
        view = fall(await call("mixer"));
      } catch {
        view ??= { supported: true, master: null, programs: [] };
      }
      busy = false;
      const quiet = !view.master?.level && view.programs.every((program) => program.level < 0.005);
      if (!gone) timer = setTimeout(poll, quiet ? 150 : 50);
    }

    poll();
    document.addEventListener("visibilitychange", poll);
    return () => {
      gone = true;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", poll);
      unwatch();
      forgetIcons();
    };
  });

  /** Meters jump up at once and come down slowly. */
  function fall(next: MixerView): MixerView {
    const before = new Map(view?.programs.map((program) => [program.id, program.level]));
    const ease = (now: number, last = 0) => Math.max(now, last * 0.72);
    return {
      ...next,
      master: next.master && { ...next.master, level: ease(next.master.level, view?.master?.level) },
      programs: next.programs.map((program) => ({ ...program, level: ease(program.level, before.get(program.id)) })),
    };
  }

  const voice = $derived(app.currentVoice ?? app.voices[0]);
  const micColor = $derived(app.voice.on && voice ? voice.color : PALETTE[4]);
  const talking = $derived(app.voice.on ? app.levels.voice : app.levels.mic);
  const unheard = $derived(app.settings.route === "off" || (app.settings.route === "direct" && !app.mic.attached));
  const outputs = $derived([
    { value: null as string | null, label: t("mixer.outputDefault") },
    ...app.devices.outputs.map((device) => ({ value: device.id as string | null, label: device.name })),
  ]);

  const nameOf = (program: MixerProgram) => (program.id === SYSTEM ? t("mixer.system") : program.name);
  const share = ({ id, name }: MixerProgram, level: number | null) => call("share_program", { id, name, level });
  const noiseMenu = () =>
    (["off", "light", "balanced", "strong"] as const).map((noiseFilter) => ({
      label: t(`noise.${noiseFilter}`),
      checked: app.settings.noiseFilter === noiseFilter,
      run: () => {
        chooseNoise(noiseFilter);
        if (noiseFilter === "strong") call("has_strong_filter").then((has) => has || toast(t("noise.fetching"))).catch(() => {});
      },
    }));
  const quietly = (work: Promise<unknown>) => void work.catch(() => {});

  function wheel(event: WheelEvent) {
    const list = event.currentTarget as HTMLElement;
    if (event.ctrlKey || Math.abs(event.deltaX) > Math.abs(event.deltaY) || list.scrollWidth <= list.clientWidth) return;
    event.preventDefault();
    list.scrollLeft += document.documentElement.dir === "rtl" ? -event.deltaY : event.deltaY;
  }
</script>

{#snippet mute(on: boolean, name: string, icons: [IconName, IconName], run: () => void, both = false)}
  <button class={{ both }} aria-pressed={on} aria-label="{on ? t('mixer.unmute') : t('mixer.mute')}: {name}" title={on ? t("mixer.unmute") : t("mixer.mute")} onclick={run}>
    <Icon name={icons[on ? 1 : 0]} size={18} />
  </button>
{/snippet}

{#if view}
  <div class="page">
    <div class="own">
      <header>
        <h1>{t("mixer.title")}</h1>
        {#if unheard}
          <div class="notice">
            <Icon name="warning" />
            <span>{t("mixer.notConnected")}</span>
            <button class="btn small main" onclick={() => ((app.settingsSection = "audio"), (app.page = "settings"))}>{t("mic.fix")}</button>
          </div>
        {:else}
          <p class="dim">{t("mixer.about")}</p>
        {/if}
      </header>
      <div class="strips" data-tour="mixer.own">
        {#if view.master}
          {const master = $derived(view.master)}
          <Strip single name={t("mixer.master")} color={PALETTE[11]}>
            {#snippet tile()}<Icon name="speaker" size={22} />{/snippet}
            <Fader
              value={master.volume}
              level={master.level}
              muted={master.muted}
              icon="headphones"
              heading={t("mixer.you")}
              label={t("mixer.volumeYou", { name: t("mixer.master") })}
              onsend={(volume) => quietly(call("set_master", { volume, muted: null }))}
              onchange={(volume) => attempt(call("set_master", { volume, muted: null }))}
            />
            {#snippet foot()}
              {@render mute(master.muted, t("mixer.master"), ["speaker", "speakerOff"], () => attempt(call("set_master", { volume: null, muted: !master.muted })))}
            {/snippet}
          </Strip>
        {/if}

        <Strip name={t("mixer.mic")} color={micColor}>
          {#snippet tile()}
            {#if voice}<span class="face"><Yapper look={voice.look} color={micColor} open={app.mixer.micMuted ? 0 : talking * 2.2} /></span>{:else}<Icon name="mic" size={22} />{/if}
          {/snippet}
          <Invite on={app.voice.hearSelf} level={talking} icon="ear" heading={t("mixer.you")} label={t("voice.hearSelf")} onclick={() => toggleHearSelf()} />
          <Fader
            value={app.settings.voiceVolume}
            max={4}
            level={talking}
            muted={app.mixer.micMuted}
            icon="people"
            heading={t("mixer.others")}
            label={t("mixer.volumeOthers", { name: t("mixer.mic") })}
            onsend={(voiceVolume) => trySettings({ voiceVolume })}
            onchange={(voiceVolume) => saveSettings({ voiceVolume })}
          />
          {#snippet foot()}
            <button class={{ lit: app.settings.noiseFilter !== "off" }} aria-haspopup="menu" aria-label="{t('noise.title')}: {t(`noise.${app.settings.noiseFilter}`)}" title={t("noise.title")} onclick={(event) => openMenu(event, noiseMenu)}><Icon name="noise" size={18} /></button>
            {@render mute(app.mixer.micMuted, t("mixer.mic"), ["mic", "micOff"], () => attempt(call("mute_mic", { on: !app.mixer.micMuted })))}
          {/snippet}
        </Strip>

        <Strip name={t("mixer.sounds")} color="var(--accent)">
          {#snippet tile()}<Icon name="grid" size={22} />{/snippet}
          <Fader
            value={app.settings.monitorVolume}
            max={5}
            level={app.levels.monitor}
            muted={app.mixer.soundsMuted}
            icon="headphones"
            heading={t("mixer.you")}
            label={t("mixer.volumeYou", { name: t("mixer.sounds") })}
            onsend={(monitorVolume) => trySettings({ monitorVolume })}
            onchange={(monitorVolume) => saveSettings({ monitorVolume })}
          />
          <Fader
            value={app.settings.micVolume}
            max={5}
            level={app.levels.sounds}
            muted={app.mixer.soundsMuted}
            icon="people"
            heading={t("mixer.others")}
            label={t("mixer.volumeOthers", { name: t("mixer.sounds") })}
            onsend={(micVolume) => trySettings({ micVolume })}
            onchange={(micVolume) => saveSettings({ micVolume })}
          />
          {#snippet foot()}
            {@render mute(app.mixer.soundsMuted, t("mixer.sounds"), ["speaker", "speakerOff"], () => attempt(call("mute_sounds", { on: !app.mixer.soundsMuted })), true)}
          {/snippet}
        </Strip>
      </div>
    </div>

    <div class="apps">
      {#if view.programs.length}
        <header>
          <h2>{t("mixer.apps")}</h2>
          <p class="dim">{t("mixer.shareHint")}</p>
        </header>
        <div class="strips scroll" data-tour="mixer.apps" onwheel={wheel}>
          {#each view.programs as program (program.id)}
            {const name = $derived(nameOf(program))}
            {const system = $derived(program.id === SYSTEM)}
            <Strip {name} single={system} idle={!program.active} color={system ? PALETTE[11] : programColor(program.id)}>
              {#snippet tile()}{#if system}<Icon name="bell" size={22} />{:else}<AppIcon id={program.id} name={program.name} />{/if}{/snippet}
              <Fader
                value={program.volume}
                max={system ? 1 : 5}
                level={program.level}
                muted={program.muted}
                icon="headphones"
                heading={t("mixer.you")}
                label={t("mixer.volumeYou", { name })}
                onsend={(volume) => quietly(call("set_program_volume", { id: program.id, volume }))}
                onchange={(volume) => attempt(call("set_program_volume", { id: program.id, volume }))}
              />
              {#if program.shared !== null}
                <Fader
                  value={program.shared}
                  max={5}
                  level={program.level}
                  icon="people"
                  heading={t("mixer.others")}
                  label={t("mixer.volumeOthers", { name })}
                  onsend={(level) => quietly(share(program, level))}
                  onchange={(level) => attempt(share(program, level))}
                />
              {:else if !system}
                <Invite icon="people" heading={t("mixer.others")} label={t("mixer.share")} onclick={() => attempt(share(program, 1))} />
              {/if}
              {#snippet foot()}
                {@render mute(program.muted, name, ["speaker", "speakerOff"], () => attempt(call("set_program_muted", { id: program.id, muted: !program.muted })))}
                {#if !system}
                  {const effect = $derived(app.voices.find((voice) => voice.id === program.effect))}
                  <button class={{ fx: effect }} style:background={effect?.color} aria-haspopup="dialog" aria-label={t("mixer.effectFor", { name })} title={t("mixer.effectFor", { name })} onclick={() => (picking = program.id)}>
                    {#if effect}<span class="creature"><Yapper look={effect.look} color={effect.color} open={program.level * 1.6} /></span>{:else}<Icon name="wand" size={18} />{/if}
                  </button>
                {/if}
                {#if program.shared !== null}
                  <button aria-label={t("mixer.unshare")} title={t("mixer.unshare")} onclick={() => attempt(share(program, null))}><Icon name="close" /></button>
                {/if}
              {/snippet}
              {#snippet extra()}
                {#if !system}
                  <Select label={t("mixer.output")} value={program.output} options={outputs} onchange={(output) => attempt(call("set_program_output", { id: program.id, output }))} />
                {/if}
              {/snippet}
            </Strip>
          {/each}
        </div>
      {:else}
        <div class="empty">
          <Icon name={view.supported ? "headphones" : "info"} size={34} />
          {#if view.supported}
            <h2>{t("mixer.none")}</h2>
            <p class="dim">{t("mixer.noneAbout")}</p>
          {:else}
            <p class="dim">{t("mixer.onlyWindows")}</p>
          {/if}
        </div>
      {/if}
    </div>
  </div>
{/if}

{#if picked}
  <EffectSheet title={t("mixer.effectFor", { name: nameOf(picked) })} about={t("mixer.effectAbout")} value={picked.effect} level={picked.level} onchange={(voice) => attempt(call("set_program_effect", { id: picked.id, voice }))} onclose={() => (picking = null)} />
{/if}

<style>
  .creature {
    display: block;
    align-self: end;
    width: 28px;
    height: 28px;
  }
  .page {
    display: flex;
    flex: 1;
    gap: 20px;
    min-width: 0;
    padding: 4px 12px 12px;
  }
  .own,
  .apps {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .own {
    flex: 0 1 auto;
  }
  .apps {
    flex: 1;
  }
  header {
    display: flex;
    flex-direction: column;
    flex: none;
    height: 74px;
    padding: 2px 10px 0;
    /* The strips decide how wide the group is, not this text. */
    width: 0;
    min-width: 100%;
  }
  header h2 {
    line-height: 29px;
  }
  header p {
    margin-top: 3px;
    font-size: 13px;
    line-height: 1.3;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    text-wrap: pretty;
  }
  .notice {
    display: flex;
    align-items: center;
    gap: 9px;
    margin-top: 5px;
    font-size: 13px;
    font-weight: 560;
    line-height: 1.2;
    color: var(--bad);
  }
  .strips {
    display: flex;
    flex: 1;
    gap: 8px;
    min-height: 0;
  }
  .own .strips > :global(*) {
    flex-shrink: 0;
  }
  .scroll {
    overflow: auto hidden;
    margin-inline-end: -12px;
    padding-inline-end: 12px;
    border-start-start-radius: 24px;
    border-end-start-radius: 24px;
  }
  .face {
    align-self: end;
    width: 34px;
  }
  .empty {
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 8px;
    flex: 1;
    margin-top: 74px;
    padding: 24px;
    border-radius: 24px;
    background: var(--pane);
    text-align: center;
  }
  .empty > :global(svg) {
    margin-bottom: 6px;
    color: var(--faint);
  }
  .empty p {
    max-width: 38ch;
  }
</style>
