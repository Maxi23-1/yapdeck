import streamDeck from "@elgato/streamdeck";
import { PlaySound } from "./actions/play";
import { StopAll } from "./actions/stop";
import { HearMyself, VoiceEffects } from "./actions/switches";
import { ChooseVoice } from "./actions/voice";
import { ChangeVolume } from "./actions/volume";
import { deck, type Pairing } from "./deck";
import { keepInspectorUpToDate } from "./inspector";

// The newer behaviour needs Stream Deck 7.1.
streamDeck.settings.useLegacySettingsBehavior = true;

for (const action of [
  new PlaySound(),
  new StopAll(),
  new ChooseVoice(),
  new VoiceEffects(),
  new HearMyself(),
  new ChangeVolume(),
]) {
  streamDeck.actions.registerAction(action);
}
keepInspectorUpToDate();
deck.on("moved", (pairing) => void streamDeck.settings.setGlobalSettings<Pairing>(pairing));

await streamDeck.connect();
const { address, key } = await streamDeck.settings.getGlobalSettings<Partial<Pairing>>();
if (address && key) deck.pair({ address, key });
