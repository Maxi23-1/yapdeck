//! All decks, the mixer between them, and what sounds next to them. The hands that help are in
//! files of their own: [`crate::mix`], [`crate::drop`], [`crate::weave`] and [`crate::auto`].

use crate::{
    action::{Action, AutoState, BlendState, DeckState, DropKind, Side, State, DECKS, LOUDEST},
    auto::Plan,
    bin::{Bin, Waste},
    blend::Hands,
    choose::Set,
    deck::{ramp, Deck, Lead},
    drop::Drop,
    extras::Extras,
    fx::EFFECTS,
    grid::Grid,
    knob::Knob,
    look::Look,
    mix::{put, Run},
    player::Player,
    sampler::Sampler,
    tone::Ceiling,
    weave::Weave,
    Frame, Track, BLOCK, RATE,
};
use std::sync::Arc;
use yapdeck_studio::Pcm;

/// Seconds in a block.
pub const TICK: f64 = BLOCK as f64 / RATE as f64;
/// Seconds in which the decks make room for a finished recording.
const MAKE_ROOM: f64 = 0.9;

pub struct Rig {
    /// Two, or four from the moment somebody asks for them.
    pub decks: Vec<Deck>,
    /// How many of them are in use.
    pub count: usize,
    /// The deck that the others follow.
    pub leader: Side,
    pub fader: Knob,
    sharp: bool,
    master: Knob,
    quantize: bool,
    pub run: Option<Run>,
    pub auto: AutoState,
    pub plan: Option<Plan>,
    pub set: Set,
    /// Beats that are left until the leading song has its own tempo again.
    pub homing: Option<f64>,
    pub drop: Option<Drop>,
    pub drop_kind: DropKind,
    pub weave: Option<Weave>,
    pub extras: Extras,
    pub sampler: Sampler,
    mashup: Player,
    ceiling: Ceiling,
    ears: Ceiling,
    level: f32,
    /// Seconds each deck has been heard since it came in.
    pub played: [f64; DECKS],
    grids: [u32; DECKS],
    /// Goes up with every song that is loaded. Which number each deck got.
    pub loads: [u32; DECKS],
    loaded: u32,
    bin: Bin,
}

impl Default for Rig {
    fn default() -> Self {
        Self::new()
    }
}

impl Rig {
    pub fn new() -> Self {
        let mut decks = Vec::with_capacity(DECKS);
        decks.extend(Self::two_decks());
        Self {
            decks,
            count: 2,
            leader: 0,
            fader: Knob::new(0.5),
            sharp: false,
            master: Knob::new(1.0),
            quantize: true,
            run: None,
            auto: AutoState::default(),
            plan: None,
            set: Set::default(),
            homing: None,
            drop: None,
            drop_kind: DropKind::default(),
            weave: None,
            extras: Extras::new(),
            sampler: Sampler::default(),
            mashup: Player::new(),
            ceiling: Ceiling::new(),
            ears: Ceiling::new(),
            level: 0.0,
            played: [0.0; DECKS],
            grids: [0; DECKS],
            loads: [0; DECKS],
            loaded: 0,
            bin: Bin::new(),
        }
    }

    pub fn two_decks() -> Vec<Deck> {
        vec![Deck::new(), Deck::new()]
    }

    /// Makes room for C and D with decks that were made before, as that takes a moment.
    pub fn add_decks(&mut self, mut decks: Vec<Deck>) {
        if self.decks.len() < DECKS {
            self.decks.append(&mut decks);
        }
        self.bin.put(Waste::Decks(decks));
    }

    fn set_count(&mut self, count: usize) {
        let count = if count > 2 { DECKS } else { 2 };
        while self.decks.len() < count {
            self.decks.push(Deck::new());
        }
        if count < self.count {
            if self
                .run
                .as_ref()
                .is_some_and(|run| run.old.max(run.new) >= count)
            {
                self.cancel_mix();
            }
            if self.weave.is_some() {
                self.end_weave(true);
            }
            if self.drop.is_some() {
                self.let_drop_go();
            }
            for deck in &mut self.decks[count..] {
                deck.fade_out(0.2);
            }
        }
        self.count = count;
        self.plan = None;
        if self.leader >= count {
            self.leader = 0;
            self.hand_over();
        }
    }

    pub fn load(&mut self, deck: Side, track: Arc<Track>) {
        if deck >= self.count {
            return;
        }
        self.leave_run(deck);
        self.decks[deck].load(track);
        self.decks[deck].sync = true;
        self.loaded += 1;
        self.loads[deck] = self.loaded;
        self.forget(deck);
    }

    /// Takes the song off a deck. What plays of it fades out in a moment.
    pub fn unload(&mut self, deck: Side) {
        if deck < self.count {
            self.leave_run(deck);
            self.decks[deck].unload();
            self.forget(deck);
        }
    }

    /// A deck gets another song, or none, so a way to or from it is over.
    fn leave_run(&mut self, deck: Side) {
        match &self.run {
            Some(run) if run.old == deck && run.has_entered() => self.finish_run(),
            Some(run) if run.old == deck || run.new == deck => self.cancel_mix(),
            _ => {}
        }
        if self.drop.is_some() && self.leader == deck {
            self.let_drop_go();
        }
    }

    fn forget(&mut self, deck: Side) {
        self.played[deck] = 0.0;
        self.plan = None;
        self.grids[deck] += 1;
        if self.leader == deck {
            self.hand_over();
        }
    }

    /// Another deck sets the pace from now on, at the speed it has.
    fn hand_over(&mut self) {
        if let Some(next) = self.loudest(|side| side != self.leader) {
            self.leader = next;
        }
    }

    /// The deck that is heard most, of those that play.
    pub fn front(&self) -> Option<Side> {
        self.loudest(|_| true)
    }

    fn loudest(&self, which: impl Fn(Side) -> bool) -> Option<Side> {
        let level = |side: Side| {
            let deck = &self.decks[side];
            // Somebody who is turned up has not taken over.
            let volume = deck.volume.set.min(1.0);
            let share = self.shares(self.fader.set)[side % 2] * volume * deck.mix.gain.set;
            // Of two that are equal, the one that sets the pace.
            share + if side == self.leader { 0.05 } else { 0.0 }
        };
        let playing = |side: &Side| self.decks[*side].playing && which(*side);
        let sides = (0..self.count).filter(playing);
        sides.max_by(|a, b| level(*a).total_cmp(&level(*b)))
    }

    pub fn is_busy(&self) -> bool {
        self.decks.iter().any(Deck::is_busy)
            || !self.sampler.is_empty()
            || !self.extras.is_silent()
            || self.mashup.is_busy()
    }

    /// Something is being played, as opposed to ringing out.
    pub fn is_playing(&self) -> bool {
        self.decks.iter().any(|deck| deck.playing)
            || !self.sampler.is_empty()
            || self.mashup.is_playing()
    }

    /// Things that are done with, for somebody who has the time to take them apart.
    pub fn waste(&mut self) -> impl Iterator<Item = Waste> + '_ {
        let decks = self.decks.iter_mut().flat_map(|deck| deck.bin.empty());
        self.bin.empty().chain(decks)
    }

    /// The deck that is followed, if it goes round by itself.
    pub fn lead_for(&self, deck: Side) -> Option<Lead> {
        let leader = &self.decks[self.leader];
        (deck != self.leader && leader.playing)
            .then(|| leader.lead())
            .flatten()
    }

    fn is_alone(&self, deck: Side) -> bool {
        let mut decks = self.decks.iter().enumerate();
        !decks.any(|(side, other)| side != deck && other.playing && !other.is_fading())
    }

    pub fn play(&mut self, deck: Side) {
        if self.is_alone(deck) {
            self.leader = deck;
        }
        let lead = self.lead_for(deck);
        self.decks[deck].play(lead);
        self.mashup.pause(true);
    }

    pub fn act(&mut self, action: Action) {
        use Action::*;
        let quantize = self.quantize;
        if deck_of(&action).is_some_and(|deck| deck >= self.count) {
            return;
        }
        // Whoever turns a knob while the button mixes keeps it.
        if let Some(run) = &mut self.run {
            match action {
                Fader { .. } => run.take(|taken| taken.fader = true),
                Band { deck, band, .. } if band < 3 => {
                    run.take(|taken| taken.bands[deck][band] = true);
                }
                Sweep { deck, .. } => run.take(|taken| taken.sweep[deck] = true),
                Part { deck, part, .. } if part < 4 => {
                    run.take(|taken| taken.parts[deck][part] = true);
                }
                _ => {}
            }
        }
        match action {
            Decks { count } => self.set_count(count),
            Fader { value } => self.fader.set = value.clamp(0.0, 1.0),
            Sharp { on } => self.sharp = on,
            Master { value } => self.master.set = value.clamp(0.0, 2.0),
            Quantize { on } => self.quantize = on,
            Mix { style, beats, to } => self.start_mix(style, beats, to),
            CancelMix => self.cancel_mix(),
            Drop { down, kind } => self.drop_button(down, kind),
            Weave { on } => self.weave(on),
            Auto { on } => {
                self.auto.on = on;
                self.plan = None;
            }
            Highlights { on } => {
                self.auto.highlights = on;
                self.plan = None;
            }
            AutoStyle { style } => {
                self.auto.style = style;
                self.plan = None;
            }
            StopPads => self.sampler.stop_all(),
            Calm => self.calm(),
            Play { deck } | Toggle { deck }
                if !self.decks[deck].playing || self.decks[deck].is_fading() =>
            {
                self.let_through(deck);
                self.play(deck);
            }
            Hot { deck, index } => {
                let is_set = |slot: &Option<f64>| slot.is_some();
                if self.decks[deck].cues.get(index).is_some_and(is_set) {
                    self.let_through(deck);
                    if self.is_alone(deck) {
                        self.leader = deck;
                    }
                }
                let lead = self.lead_for(deck);
                self.decks[deck].press_hot(index, quantize, lead);
            }
            Unload { deck } => self.unload(deck),
            MatchKey { deck } => self.match_key(deck),
            Sync { deck, on } => {
                self.decks[deck].sync = on;
                if on && self.decks[deck].playing {
                    if let Some(lead) = self.lead_for(deck) {
                        self.decks[deck].align(lead);
                    }
                }
            }
            TurnGrid { deck, beats } => self.correct(deck, |grid| grid.turned(beats)),
            ShiftGrid { deck, by } => self.correct(deck, |grid| grid.shifted(by.clamp(-1.0, 1.0))),
            PaceGrid { deck, twice } => self.correct(deck, |grid| {
                let next = grid.bpm() * if twice { 2.0 } else { 0.5 };
                if (40.0..=250.0).contains(&next) {
                    grid.at_pace(twice)
                } else {
                    grid.clone()
                }
            }),
            other => self.act_on_deck(other, quantize),
        }
        // Whoever plays a deck wants to hear that one.
        if self.mashup.is_playing()
            && self
                .decks
                .iter()
                .any(|deck| deck.playing && !deck.is_fading())
        {
            self.mashup.pause(true);
        }
    }

    /// Silence, without tidying anything up. Automatic mixing ends too, or it would start again.
    pub fn stop(&mut self) {
        self.auto.on = false;
        self.plan = None;
        self.cancel_mix();
        self.calm();
        self.sampler.stop_all();
        self.mashup.pause(true);
        self.decks.iter_mut().for_each(Deck::pause);
    }

    fn act_on_deck(&mut self, action: Action, quantize: bool) {
        use Action::*;
        let Some(target) = deck_of(&action).and_then(|deck| self.decks.get_mut(deck)) else {
            return;
        };
        match action {
            Pause { .. } | Toggle { .. } => target.pause(),
            Cue { down: true, .. } => target.press_cue(quantize),
            Cue { down: false, .. } => target.release_cue(),
            ClearHot { index, .. } => {
                if let Some(slot) = target.cues.get_mut(index) {
                    *slot = None;
                }
            }
            Cues { cues, .. } => {
                for (slot, cue) in target.cues.iter_mut().zip(cues) {
                    *slot = cue.filter(|at| at.is_finite());
                }
            }
            Tempo { value, .. } => {
                target.tempo = value.clamp(0.25, 4.0);
                target.sync = false;
                self.homing = None;
            }
            Lock { on, .. } => target.lock = on,
            Pitch { semitones, .. } => target.semitones = semitones.clamp(-12.0, 12.0),
            Bend { by, .. } => target.bend = by.clamp(-0.5, 0.5),
            Seek { at, .. } => target.jump_in_time(at, quantize),
            Skip { beats, .. } => target.skip(beats),
            Loop {
                beats: Some(beats), ..
            } => target.start_loop(beats, quantize),
            Loop { beats: None, .. } | Roll { beats: None, .. } => target.end_loop(),
            LoopSize { beats, .. } => target.resize_loop(beats),
            Roll {
                beats: Some(beats), ..
            } => target.roll(beats),
            Touch { .. } => target.touch(),
            Drag { by, .. } => target.drag(by),
            LetGo { slip, speed, .. } => target.let_go(slip, speed),
            Brake { .. } => target.brake(1.1),
            Spin { .. } => target.spin_back(0.95),
            Reverse { on: true, .. } => target.reverse(),
            Scratch { on: true, .. } => target.scratch(),
            Reverse { .. } | Scratch { .. } => target.end_trick(),
            Effect {
                effect, on, amount, ..
            } => target.rack.set(effect, on, amount),
            EffectBeats { beats, .. } => target.rack.beats = beats.clamp(0.0625, 4.0),
            Volume { value, .. } => target.volume.set = value.clamp(0.0, LOUDEST),
            Band { band, value, .. } => {
                if let Some(knob) = target.bands.get_mut(band) {
                    knob.set = value.clamp(0.0, 2.0);
                }
            }
            Sweep { value, .. } => target.sweep.set = value.clamp(-1.0, 1.0),
            Part { part, value, .. } => {
                if let Some(knob) = target.parts.get_mut(part) {
                    knob.set = value.clamp(0.0, LOUDEST);
                }
            }
            Trim { value, .. } => {
                let own = target.track().map_or(1.0, |track| track.gain);
                target.gain.set = own * value.clamp(0.0, 4.0);
            }
            Preview { on, .. } => target.preview = on,
            _ => {}
        }
    }

    /// Puts a look on a deck, or takes off the one it has.
    pub fn wear(&mut self, deck: Side, look: Option<Box<Look>>) {
        if deck >= self.count {
            if let Some(look) = look {
                self.bin.put(Waste::Look(look));
            }
            return;
        }
        let follows = self.decks[deck].sync && self.lead_for(deck).is_some();
        self.decks[deck].wear(look, follows);
        if !follows {
            self.homing = None;
        }
    }

    fn correct(&mut self, deck: Side, change: impl Fn(&Grid) -> Grid) {
        let target = &mut self.decks[deck];
        let Some(grid) = target.grid().map(change) else {
            return;
        };
        if let Some(track) = target.track() {
            track.set_grid(grid.clone());
        }
        target.set_grid(grid);
        self.grids[deck] += 1;
        self.plan = None;
    }

    fn calm(&mut self) {
        self.let_drop_go();
        self.end_weave(false);
        self.extras.riser.rest();
        for deck in &mut self.decks {
            deck.rack.off();
            deck.end_loop();
            deck.end_trick();
            deck.bend = 0.0;
            put(deck, Hands::PLAIN, false);
        }
    }

    /// Moves a song to a key that fits the one everybody hears.
    fn match_key(&mut self, deck: Side) {
        let Some(own) = self.decks[deck].track().and_then(|track| track.key) else {
            return;
        };
        let key = |side: Side| {
            let other = &self.decks[side];
            let key = other.track()?.key?;
            Some(key.shifted(other.semitones.round() as i32))
        };
        let mut others = (0..self.count).filter(|side| *side != deck);
        let heard = self.loudest(|side| side != deck);
        let other = heard.and_then(key).or_else(|| others.find_map(key));
        if let Some(other) = other {
            self.decks[deck].semitones = own.shift_to(other) as f32;
        }
    }

    // Finished recordings

    /// Plays a finished recording from a moment on. The decks fade out.
    pub fn play_mashup(&mut self, pcm: Arc<Pcm>, at: f64) {
        self.make_room();
        self.mashup.play(pcm, at, &mut self.bin);
    }

    pub fn pause_mashup(&mut self, paused: bool) {
        if !paused {
            self.make_room();
        }
        self.mashup.pause(paused);
    }

    /// Ends it and lets go of it.
    pub fn stop_mashup(&mut self) {
        self.mashup.stop(&mut self.bin);
    }

    fn make_room(&mut self) {
        self.auto.on = false;
        self.plan = None;
        self.cancel_mix();
        self.let_drop_go();
        self.end_weave(true);
        for deck in &mut self.decks {
            deck.fade_out(MAKE_ROOM);
        }
    }

    // Sound

    /// Plays one of the user's sounds, on the next beat if `on_beat` and something plays.
    pub fn play_pad(&mut self, pad: String, pcm: Arc<Pcm>, gain: f32, on_beat: bool) {
        let lead = self.front().and_then(|side| self.decks[side].lead());
        let wait = match lead.filter(|_| on_beat) {
            Some(lead) => {
                // Half beats are close enough to feel direct.
                let left = (1.0 - (lead.beat * 2.0).rem_euclid(1.0)) / 2.0;
                if left > 0.44 {
                    0
                } else {
                    (left / lead.pace * f64::from(RATE)) as usize
                }
            }
            None => 0,
        };
        self.sampler.play(pad, pcm, gain, wait);
    }

    /// The next block for everybody, and the one for your headphones.
    pub fn render(&mut self, main: &mut [Frame; BLOCK], ears: &mut [Frame; BLOCK]) {
        self.step_auto();
        self.step_run();
        self.step_weave();
        self.step_drop();
        self.go_home();
        main.fill([0.0; 2]);
        ears.fill([0.0; 2]);

        if !self.decks[self.leader].playing {
            self.hand_over();
        }
        let leads: [Option<Lead>; DECKS] = std::array::from_fn(|side| {
            if side < self.decks.len() {
                self.lead_for(side)
            } else {
                None
            }
        });
        let (from, to) = self.fader.glide();
        let (from, to) = (self.shares(from), self.shares(to));
        let mut any_preview = false;
        for (side, deck) in self.decks.iter_mut().enumerate() {
            if deck.sync && deck.playing {
                if let Some(lead) = leads[side] {
                    // The tempo slider shows what the deck does, and stays there when it is let go.
                    deck.tempo = deck.matched(lead);
                }
            }
            deck.render(leads[side]);
            let volume = deck.volume.glide();
            let dry = deck.dry.glide();
            if !deck.is_busy() {
                continue;
            }
            if deck.playing {
                self.played[side] += TICK;
            }
            if deck.preview {
                any_preview = true;
                add(ears, &deck.block, 1.0, 1.0);
            }
            let first = from[side % 2] * volume.0 * deck.level.0;
            let last = to[side % 2] * volume.1 * deck.level.1;
            ramp(&mut deck.block, first, last);
            let peak = peak(&deck.block);
            deck.peak = deck.peak.max(peak);
            add(main, &deck.block, dry.0, dry.1);
            let pulse = deck.pulse();
            deck.rack.ring(&deck.block, main, pulse);
        }
        self.extras.render(main, &mut self.bin);
        self.mashup.render(main, &mut self.bin);
        self.sampler.render(main);
        let (first, last) = self.master.glide();
        ramp(main, first, last);
        self.ceiling.process(main);
        self.level = self.level.max(peak(main));
        // What is previewed stands out from what everybody hears.
        let (under, over) = if any_preview { (0.4, 0.85) } else { (1.0, 0.0) };
        for (ear, frame) in ears.iter_mut().zip(main.iter()) {
            *ear = [0, 1].map(|side| frame[side] * under + ear[side] * over);
        }
        self.ears.process(ears);
    }

    /// Nobody presses play to hear nothing: if this deck would be the only one, the crossfader
    /// comes over.
    fn let_through(&mut self, deck: Side) {
        let alone = self.is_alone(deck) && self.run.is_none();
        if alone && self.shares(self.fader.set)[deck % 2] < 0.2 {
            self.fader.set = (deck % 2) as f32;
        }
    }

    /// How much of each side the crossfader lets through.
    fn shares(&self, at: f32) -> [f32; 2] {
        if self.sharp {
            return [((1.0 - at) / 0.04).min(1.0), (at / 0.04).min(1.0)];
        }
        let angle = at * std::f32::consts::FRAC_PI_2;
        [angle.cos().max(0.0), angle.sin()]
    }

    /// How everything stands. Starts a new measurement of the levels.
    pub fn state(&mut self) -> State {
        let grids = self.grids;
        let mut decks: [DeckState; DECKS] = Default::default();
        for (side, (state, deck)) in decks.iter_mut().zip(&mut self.decks).enumerate() {
            *state = describe(deck, grids[side]);
        }
        let beat = self.decks[self.leader].lead().map_or(0.0, |lead| lead.beat);
        State {
            decks,
            count: self.count,
            late: 0.0,
            fader: self.fader.set,
            sharp: self.sharp,
            master: self.master.set,
            level: std::mem::take(&mut self.level),
            quantize: self.quantize,
            blend: self.run.as_ref().map(|run| BlendState {
                style: run.style,
                from: run.old,
                to: run.new,
                at: (run.done / run.beats).clamp(0.0, 1.0),
                wait: (-run.done).max(0.0),
                beats: run.beats,
            }),
            auto: self.auto,
            tension: self.drop.as_ref().and_then(Drop::tension),
            landing: self.drop.as_ref().and_then(Drop::landing),
            drop_kind: self.drop_kind,
            weave: self.weave.as_ref().map(|weave| weave.state(beat)),
            mashup: self.mashup.state(),
            pads: self.sampler.pads(),
        }
    }
}

fn add(out: &mut [Frame], block: &[Frame], from: f32, to: f32) {
    let step = (to - from) / block.len() as f32;
    for (n, (out, frame)) in out.iter_mut().zip(block).enumerate() {
        let gain = from + step * n as f32;
        out[0] += frame[0] * gain;
        out[1] += frame[1] * gain;
    }
}

fn peak(block: &[Frame]) -> f32 {
    let samples = block.iter().flatten();
    samples.fold(0.0f32, |peak, x| peak.max(x.abs()))
}

/// The deck that an action is about, if it is about one.
fn deck_of(action: &Action) -> Option<Side> {
    use Action::*;
    match *action {
        Play { deck }
        | Pause { deck }
        | Toggle { deck }
        | Cue { deck, .. }
        | Hot { deck, .. }
        | ClearHot { deck, .. }
        | Cues { deck, .. }
        | Sync { deck, .. }
        | Tempo { deck, .. }
        | Lock { deck, .. }
        | Pitch { deck, .. }
        | MatchKey { deck }
        | Bend { deck, .. }
        | Seek { deck, .. }
        | Skip { deck, .. }
        | Loop { deck, .. }
        | LoopSize { deck, .. }
        | Roll { deck, .. }
        | Touch { deck }
        | Drag { deck, .. }
        | LetGo { deck, .. }
        | Brake { deck }
        | Spin { deck }
        | Reverse { deck, .. }
        | Scratch { deck, .. }
        | Effect { deck, .. }
        | EffectBeats { deck, .. }
        | Volume { deck, .. }
        | Band { deck, .. }
        | Sweep { deck, .. }
        | Part { deck, .. }
        | Trim { deck, .. }
        | Preview { deck, .. }
        | Unload { deck }
        | TurnGrid { deck, .. }
        | ShiftGrid { deck, .. }
        | PaceGrid { deck, .. } => Some(deck),
        Decks { .. }
        | Fader { .. }
        | Sharp { .. }
        | Master { .. }
        | Quantize { .. }
        | Mix { .. }
        | CancelMix
        | Drop { .. }
        | Weave { .. }
        | Auto { .. }
        | Highlights { .. }
        | AutoStyle { .. }
        | StopPads
        | Calm => None,
    }
}

fn describe(deck: &mut Deck, grid: u32) -> DeckState {
    let seconds = |frame: i64| frame as f64 / f64::from(RATE);
    let track = deck.track().cloned();
    let at = deck.at();
    let beats = deck.grid().cloned();
    let own = track.as_ref().map_or(1.0, |track| track.gain);
    DeckState {
        at,
        ghost: deck.ghost(),
        playing: deck.playing,
        touched: deck.is_touched(),
        speed: if deck.playing || deck.is_touched() {
            deck.speed()
        } else {
            0.0
        },
        tempo: deck.tempo,
        bpm: beats.as_ref().map_or(0.0, Grid::bpm),
        beat: beats.as_ref().map_or(0.0, |grid| grid.beat_at(at)),
        sync: deck.sync,
        lock: deck.lock,
        semitones: deck.semitones,
        cue: deck.cue,
        cues: deck.cues,
        looped: deck
            .looped
            .map(|looped| (seconds(looped.from), seconds(looped.to))),
        loop_beats: deck.loop_beats,
        volume: deck.volume.set,
        bands: deck.bands.map(|band| band.set),
        sweep: deck.sweep.set,
        parts: deck.parts.map(|part| part.set),
        trim: deck.gain.set / own.max(1e-6),
        preview: deck.preview,
        effects: EFFECTS.map(|effect| (deck.rack.is_on(effect), deck.rack.amount(effect))),
        effect_beats: deck.rack.beats,
        level: std::mem::take(&mut deck.peak),
        split: track
            .as_ref()
            .is_some_and(|track| track.stems.get().is_some()),
        track: track.map(|track| track.id.clone()),
        grid,
        look: deck.look().and_then(|look| look.id.clone()),
        chain: deck.look().is_some_and(Look::has_effects),
    }
}
