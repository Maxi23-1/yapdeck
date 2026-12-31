//! The button that goes from one song to another.

use crate::{
    action::{Side, DECKS},
    blend::{Hands, Picture, Stage, Style},
    choose::Match,
    deck::{Deck, Lead},
    grid::{fold, BAR},
    rig::{Rig, TICK},
    study::BASS,
    tape::PARTS,
    Track, RATE,
};

/// Beats over which a song goes back to its own tempo after it was mixed in.
const HOMING: f64 = 48.0;

pub struct Run {
    pub style: Style,
    pub old: Side,
    pub new: Side,
    pub beats: f64,
    /// Beats since it began, below 0 while it waits.
    pub done: f64,
    /// Beat of the old song at which it begins.
    origin: f64,
    /// Beats a second.
    pace: f64,
    places: Places,
    entered: bool,
    landed: bool,
    old_landed: bool,
    arrived: bool,
    stage: Stage,
    /// Where the crossfader stood, as a way from the old song to the new one.
    from: f32,
    taken: Taken,
    before: Option<Picture>,
}

/// Where the songs come in, in seconds.
#[derive(Clone, Copy, Debug)]
pub struct Places {
    pub entry: f64,
    pub best: f64,
    old_best: f64,
}

/// Controls that the user took over.
#[derive(Clone, Copy, Default)]
pub struct Taken {
    pub fader: bool,
    pub bands: [[bool; 3]; DECKS],
    pub sweep: [bool; DECKS],
    pub parts: [[bool; PARTS]; DECKS],
}

impl Run {
    pub fn take(&mut self, change: impl FnOnce(&mut Taken)) {
        change(&mut self.taken);
    }

    /// Both are on the same side of the crossfader, which then cannot help.
    fn shares_side(&self) -> bool {
        self.old % 2 == self.new % 2
    }

    pub fn has_entered(&self) -> bool {
        self.entered
    }

    /// Seconds from the start of the block that ends now until a moment between 0 and 1. `None` if
    /// it is not reached yet.
    fn reaches(&self, at: f64, step: f64) -> Option<f64> {
        let due = at * self.beats;
        (self.done + 1e-9 >= due).then_some((due - self.done + step) / self.pace)
    }
}

/// A deep note that goes with a song, in hertz.
pub fn deep_note(track: Option<&Track>) -> f32 {
    let tonic = track.and_then(|track| track.key).map_or(7, |key| key.tonic);
    let hertz = 32.703 * 2f32.powf(f32::from(tonic) / 12.0);
    if hertz < 40.0 {
        hertz * 2.0
    } else {
        hertz
    }
}

impl Rig {
    /// How well the song on a deck goes with the one that plays, which is left at `at`.
    fn compare(&self, old: Side, new: Side, at: f64) -> Option<Match> {
        let (a, b) = (self.decks[old].track()?, self.decks[new].track()?);
        let lead = self.decks[old].lead()?;
        let speed = self.decks[new].matched(lead);
        let keys_fit = match (a.key, b.key) {
            (Some(a), Some(b)) => {
                let turned = |key: yapdeck_beat::Key, deck: Side| {
                    key.shifted(self.decks[deck].semitones.round() as i32)
                };
                turned(a, old).fits(turned(b, new))
            }
            _ => true,
        };
        let sings = |track: &Track, at: f64| track.sung(at, at + 8.0) > 0.35;
        let energy = |track: &Track, at: f64| track.section_at(at).map_or(0.5, |part| part.energy);
        let has_beat = |deck: Side| self.decks[deck].grid().is_some_and(|grid| !grid.is_empty());
        let best = b.best();
        let waits = |track: &Track, from: f64| track.best().is_some_and(|best| best > from + 8.0);
        Some(Match {
            sure: a.sure.min(b.sure) > 0.35 && has_beat(old) && has_beat(new),
            strain: speed - 1.0,
            keys_fit,
            split: a.stems.get().is_some() && b.stems.get().is_some(),
            sung: [
                sings(a, at),
                sings(b, b.start),
                best.is_some_and(|at| sings(b, at)),
            ],
            drops: [waits(b, b.start), waits(a, a.start)],
            rise: energy(b, best.unwrap_or(b.start)) - energy(a, at),
        })
    }

    pub fn pick_style(&mut self, old: Side, new: Side, at: f64) -> Style {
        match self.compare(old, new, at) {
            Some(songs) => self.set.choose(songs),
            None => Style::Echo,
        }
    }

    /// The deck that goes best with the one that plays, those that wait first.
    fn pick_deck(&self, old: Side) -> Option<Side> {
        let cost = |side: Side| {
            let deck = &self.decks[side];
            let heard = if self.played[side] > 0.0 { 2.0 } else { 0.0 };
            let busy = if deck.playing { 3.0 } else { 0.0 };
            let songs = self.compare(old, side, self.decks[old].at());
            let fit = songs.map_or(2.0, |songs| {
                let key = if songs.keys_fit { 0.0 } else { 0.8 };
                (songs.strain.abs() * 8.0).min(1.6) + key
            });
            fit + heard + busy
        };
        let has_song = |side: &Side| *side != old && self.decks[*side].track().is_some();
        let sides = (0..self.count).filter(has_song);
        sides.min_by(|a, b| cost(*a).total_cmp(&cost(*b)))
    }

    /// Where the new song should come in, so that its best part arrives when it should.
    pub fn find_places(
        &self,
        old: Side,
        new: Side,
        style: Style,
        beats: f64,
        highlights: bool,
    ) -> Places {
        let deck = &self.decks[new];
        let old_track = self.decks[old].track();
        let old_best = old_track.and_then(|track| track.best()).unwrap_or(0.0);
        let at = |entry: f64, best: f64| Places {
            entry,
            best,
            old_best,
        };
        let (Some(track), Some(grid)) = (deck.track(), deck.grid()) else {
            return at(0.0, 0.0);
        };
        // The user has already chosen a place.
        if (deck.at() - track.start).abs() > 0.4 {
            return at(deck.at(), deck.at());
        }
        if grid.is_empty() {
            return at(track.start, track.start);
        }
        let bar = |beat: f64| (beat / BAR).ceil() * BAR;
        let first = grid.time_of(bar(grid.beat_at(track.start) - 0.1)).max(0.0);
        let Some(best) = track.best() else {
            return at(first, first);
        };
        let best = grid.snap(best, 1.0);
        // Nobody wants to wait for an intro that has neither drums nor bass.
        let groove = track.groove(grid, first).unwrap_or(first);
        if style.lands().is_some() || style == Style::DoubleDrop {
            return at(best, best);
        }
        if !style.overlaps() {
            let place = if highlights || style.is_showy() {
                best
            } else {
                groove
            };
            return at(place, place);
        }
        let lead = self.decks[old].lead();
        let ratio = lead.map_or(1.0, |lead| fold(grid.pace_at(track.start), lead.pace));
        let before = |place: f64, beats: f64| {
            let beat = grid.beat_at(place) - beats * ratio;
            grid.time_of((beat / BAR).round() * BAR).max(first)
        };
        let from = before(best, beats);
        if from > first + 24.0 && !highlights {
            // Its bass is there when that of the old one leaves.
            at(before(groove, beats * style.swaps()), best)
        } else {
            at(from, best)
        }
    }

    pub fn start_mix(&mut self, style: Option<Style>, beats: Option<f64>, to: Option<Side>) {
        if let Some(run) = &mut self.run {
            // Pressed again: on the next beat.
            if run.done < 0.0 {
                let left = (-run.done).rem_euclid(1.0);
                run.origin += run.done + left;
                run.done = -left;
            }
            return;
        }
        self.end_weave(true);
        let playing = self.front();
        let old = playing.unwrap_or(self.leader);
        let to = to.filter(|to| {
            let has_song = |deck: &Deck| deck.track().is_some();
            *to < self.count && *to != old && has_song(&self.decks[*to])
        });
        let Some(new) = to.or_else(|| self.pick_deck(old)) else {
            return;
        };
        if playing.is_none() {
            // Nothing to come from, so it just begins.
            self.fader.set = (new % 2) as f32;
            return self.play(new);
        }
        // One that plays already stays where it is.
        let both = self.decks[new].playing;
        let blends = |style: &Style| {
            matches!(
                style,
                Style::Smooth | Style::Filter | Style::Singer | Style::Loop
            )
        };
        let style = match style {
            _ if !both => style,
            Some(style) if blends(&style) => Some(style),
            _ => Some(Style::Filter),
        };
        let at = self.decks[old].at();
        let style = style.unwrap_or_else(|| self.pick_style(old, new, at));
        let beats = beats.unwrap_or(style.beats()).clamp(1.0, 64.0);
        let mut places = self.find_places(old, new, style, beats, self.auto.highlights);
        if both {
            places.entry = self.decks[new].at();
        }
        let wait = self.wait_for_phrase(old, beats);
        self.begin(old, new, style, beats, wait, places);
        if let (true, Some(run)) = (both, &mut self.run) {
            run.entered = true;
        }
    }

    /// Beats until a way of this length should begin, so that it ends where a phrase does.
    fn wait_for_phrase(&self, old: Side, beats: f64) -> f64 {
        const LEAST: f64 = 0.03;
        let deck = &self.decks[old];
        let (Some(lead), Some(track), Some(grid)) = (deck.lead(), deck.track(), deck.grid()) else {
            return LEAST;
        };
        if grid.is_empty() || track.sure < 0.2 {
            return LEAST;
        }
        let until = |step: f64, line: f64| (line - lead.beat - LEAST).rem_euclid(step) + LEAST;
        let phrase = track
            .section_at(grid.time_of(lead.beat))
            .map_or(0.0, |part| (grid.beat_at(part.from) / BAR).round() * BAR);
        let step = if beats >= 16.0 { 16.0 } else { 8.0 };
        let wait = until(step, phrase - beats);
        let left = grid.beat_at(track.pcm.duration()) - lead.beat;
        if wait + beats > left {
            until(BAR, phrase)
        } else {
            wait
        }
    }

    pub fn begin(
        &mut self,
        old: Side,
        new: Side,
        style: Style,
        beats: f64,
        wait: f64,
        places: Places,
    ) {
        self.let_drop_go();
        let deck = &self.decks[old];
        let beat = deck.lead().map_or(0.0, |lead| lead.beat);
        // Not further than the old song goes.
        let left = match (deck.track(), deck.grid()) {
            (Some(track), Some(grid)) => grid.beat_at(track.pcm.duration()) - beat - wait,
            _ => 0.0,
        };
        let beats = if beats > left && style.old_lands().is_none() {
            (left / BAR).floor().max(1.0) * BAR
        } else {
            beats
        };
        let split = [old, new].iter().all(|side| {
            let track = self.decks[*side].track();
            track.is_some_and(|track| track.stems.get().is_some())
        });
        let pace = deck.pace().max(0.5);
        let sings = |side: Side, from: f64, seconds: f64| {
            let track = self.decks[side].track();
            track.is_some_and(|track| track.sung(from, from + seconds) > 0.35)
        };
        let stage = Stage {
            split,
            old_sings: sings(old, deck.at() + wait / pace, beats / pace),
            new_sings: sings(new, places.best, 12.0),
            new_deep: self.decks[new].track().is_none_or(|track| {
                let from = places.entry + beats * style.swaps() / pace;
                let study = track.study();
                study.is_none_or(|study| study.presence(BASS, from, from + 2.0) > 0.3)
            }),
        };
        let from = if old.is_multiple_of(2) {
            self.fader.set
        } else {
            1.0 - self.fader.set
        };
        self.set.remember(style);
        self.crown(old);
        self.decks[new].sync = style != Style::Fade;
        self.run = Some(Run {
            style,
            old,
            new,
            beats,
            done: -wait,
            origin: beat + wait,
            pace,
            places,
            entered: false,
            landed: false,
            old_landed: false,
            arrived: false,
            stage,
            from: if old % 2 == new % 2 { 0.0 } else { from },
            taken: Taken::default(),
            before: None,
        });
        self.plan = None;
    }

    pub fn cancel_mix(&mut self) {
        let Some(run) = self.run.take() else { return };
        if run.entered {
            self.decks[run.new].pause();
            self.decks[run.new].rest_later();
        }
        self.extras.riser.rest();
        self.decks[run.old].end_loop();
        for deck in &mut self.decks {
            put(deck, Hands::PLAIN, false);
        }
        if run.entered {
            self.fader.set = (run.old % 2) as f32;
        }
    }

    pub fn step_run(&mut self) {
        let Some(mut run) = self.run.take() else {
            return;
        };
        let (old, new) = (run.old, run.new);
        let has_song = |side: Side| self.decks[side].track().is_some();
        if !has_song(old) || !has_song(new) {
            self.run = Some(run);
            return self.cancel_mix();
        }
        // The old song is the clock, but not while it is being stopped.
        let slows = run.before.is_some_and(|before| before.brake || before.spin);
        let clock = &self.decks[old];
        if !slows && clock.playing && !clock.is_touched() {
            if let Some(lead) = clock.lead() {
                run.pace = lead.pace.max(0.5);
                let done = lead.beat - run.origin;
                if (done - run.done).abs() < 0.5 {
                    run.done = done;
                }
            }
        }
        // Everything is done in the block in which its moment lies, so that the first beat of a
        // song is whole.
        let step = run.pace * TICK;
        run.done += step;
        if run.done <= 0.0 {
            self.run = Some(run);
            return;
        }
        let at = (run.done / run.beats).clamp(0.0, 1.0);

        if let Some(until) = run.style.old_lands().and_then(|at| run.reaches(at, step)) {
            if !std::mem::replace(&mut run.old_landed, true) {
                let deck = &mut self.decks[old];
                let place = run.places.old_best;
                deck.strike(place - until * deck.speed(), None);
                let beat = deck.lead().map_or(0.0, |lead| lead.beat);
                run.origin = beat - (run.done - step);
            }
        }
        if let Some(until) = run.reaches(run.style.entry(), step) {
            if !std::mem::replace(&mut run.entered, true) {
                self.played[new] = 0.0;
                self.enter(&run, until);
            }
        }
        if let Some(until) = run.style.lands().and_then(|at| run.reaches(at, step)) {
            if !std::mem::replace(&mut run.landed, true) {
                self.land(&run, until);
            }
        }
        if let Some(until) = run.reaches(run.style.arrives(), step) {
            if !std::mem::replace(&mut run.arrived, true) {
                self.arrive(&run, until);
            }
        }
        let now = run.style.picture(at, run.stage);
        self.follow(&mut run, now, step);
        run.before = Some(now);
        self.run = Some(run);
        if at >= 1.0 {
            self.finish_run();
        }
    }

    /// The new song begins to play. Its place is heard in `until` seconds.
    fn enter(&mut self, run: &Run, until: f64) {
        let (style, new) = (run.style, run.new);
        // It starts on its own beat, at a tempo that does not break the flow if it can be helped.
        let lead = Lead {
            beat: 0.0,
            pace: run.pace,
        };
        let deck = &mut self.decks[new];
        deck.mix.reset();
        let speed = deck.matched(lead);
        if style.overlaps() {
            deck.jump(run.places.entry - until * speed);
            return self.play(new);
        }
        let is_close = style != Style::Fade && (speed - 1.0).abs() < 0.09;
        deck.sync = false;
        deck.tempo = if is_close { speed } else { deck.home() };
        let speed = deck.tempo;
        if style == Style::Tape {
            // At full speed just when its first beat comes.
            let left = (run.beats - run.done) / run.pace + TICK;
            deck.jump(run.places.entry - left * speed / 2.0);
            return deck.start_up(left);
        }
        deck.jump(run.places.entry - until * speed);
        deck.play(None);
    }

    /// The new song goes to its best part, after it only lent some of it.
    fn land(&mut self, run: &Run, until: f64) {
        let mut lead = self.lead_for(run.new);
        let deck = &mut self.decks[run.new];
        let home = deck.home();
        if run.style == Style::Epic && (deck.speed() / home - 1.0).abs() > 0.09 {
            // Out of silence, nobody misses the old tempo, and the song is itself at once.
            (deck.sync, deck.tempo) = (false, home);
            lead = None;
        }
        let place = run.places.best - until * deck.speed();
        if run.style == Style::Epic {
            deck.strike(place, lead);
        } else {
            deck.jump(place);
        }
    }

    fn arrive(&mut self, run: &Run, until: f64) {
        let Some(arrival) = run.style.arrival() else {
            return;
        };
        let note = deep_note(self.decks[run.new].track().map(|track| &**track));
        let wait = (until * f64::from(RATE)) as usize;
        self.extras.impact(arrival.level, arrival.deep, note, wait);
        if arrival.fall > 0.0 {
            self.extras.fall(0.6 * arrival.level, arrival.fall);
        }
    }

    /// Puts the hands where the picture wants them.
    fn follow(&mut self, run: &mut Run, now: Picture, step: f64) {
        let (old, new) = (run.old, run.new);
        let last = now.fader >= 1.0;
        let fader = now.fader.max(run.from);
        let mut hands = [now.old, now.new];
        let place = if run.shares_side() {
            let angle = fader * std::f32::consts::FRAC_PI_2;
            hands[0].gain *= angle.cos().max(0.0);
            hands[1].gain *= angle.sin();
            (old % 2) as f32
        } else if old.is_multiple_of(2) {
            fader
        } else {
            1.0 - fader
        };
        if !run.taken.fader {
            if last || run.style == Style::Chop {
                self.fader.rush(place);
            } else {
                self.fader.set = place;
            }
        }
        for (side, hands) in [old, new].into_iter().zip(hands) {
            let deck = &mut self.decks[side];
            for (band, knob) in deck.bands.iter_mut().enumerate() {
                if !run.taken.bands[side][band] {
                    knob.set = hands.bands[band];
                }
            }
            if !run.taken.sweep[side] {
                deck.sweep.set = hands.sweep;
            }
            for (part, knob) in deck.parts.iter_mut().enumerate() {
                if !run.taken.parts[side][part] {
                    knob.set = hands.parts[part];
                }
            }
            deck.mix.gain.set = hands.gain;
            deck.dry.set = hands.dry;
            deck.rack.throw = hands.echo;
            deck.rack.wash = hands.wash;
        }
        // Whoever else plays leaves with the old song.
        for (side, deck) in self.decks.iter_mut().enumerate() {
            if side != old && side != new && deck.playing {
                deck.mix.gain.set = 1.0 - fader;
            }
        }
        let new_track = self.decks[new].track();
        self.extras.riser.hertz = deep_note(new_track.map(|track| &**track)) * 8.0;
        self.extras.riser.at = now.noise;
        self.extras.riser.tone = now.tone;
        let (rate, gain) = now.snare;
        let before = run.done - step;
        if let Some(wait) = next_stroke(before, run.done, f64::from(rate), run.pace) {
            let study = self.decks[old].track().and_then(|track| track.study());
            let own = study.and_then(|study| study.snare.as_ref());
            self.extras.snare(own, gain, 1.0, wait);
        }
        let was = |read: fn(&Picture) -> bool| run.before.as_ref().is_some_and(read);
        let deck = &mut self.decks[old];
        if now.brake && !was(|before| before.brake) {
            deck.brake(run.style.stops_in() / run.pace);
        }
        if now.spin && !was(|before| before.spin) {
            deck.spin_back(0.95);
        }
        if now.roll != run.before.and_then(|before| before.roll) {
            match now.roll {
                Some(beats) => deck.roll(beats),
                None => deck.end_loop(),
            }
        }
    }

    /// The old song is gone: its deck is tidied up for the next one.
    pub fn finish_run(&mut self) {
        let Some(run) = self.run.take() else { return };
        self.extras.riser.rest();
        self.fader.set = (run.new % 2) as f32;
        for (side, deck) in self.decks.iter_mut().enumerate() {
            if side != run.new && deck.playing {
                deck.pause();
                deck.semitones = 0.0;
            }
            if side != run.new {
                deck.sync = true;
                deck.rest_later();
            }
            let gain = deck.mix.gain.set;
            put(deck, Hands::PLAIN, side == run.new);
            if side != run.new {
                // What still fades out does so at the level it had.
                deck.mix.gain.set = gain;
            }
        }
        self.crown(run.new);
        self.homing = Some(HOMING);
    }

    /// This deck sets the pace from now on, at the speed it has.
    pub fn crown(&mut self, side: Side) {
        self.leader = side;
        self.homing = None;
        let deck = &mut self.decks[side];
        let speed = deck.speed();
        deck.sync = false;
        if deck.playing && (0.25..4.0).contains(&speed) {
            deck.tempo = speed;
        }
    }

    /// After it was mixed in, a song returns to its own tempo so slowly that nobody notices.
    pub fn go_home(&mut self) {
        let Some(left) = &mut self.homing else { return };
        let deck = &mut self.decks[self.leader];
        let step = deck.pace().max(0.5) * TICK;
        let home = deck.home();
        if *left <= step || !deck.playing || deck.sync {
            if deck.playing && !deck.sync {
                deck.tempo = home;
            }
            self.homing = None;
            return;
        }
        deck.tempo += (home - deck.tempo) * step / *left;
        *left -= step;
    }
}

/// Frames until the next of `rate` strokes in a beat, if there is one between two moments.
pub fn next_stroke(from: f64, to: f64, rate: f64, pace: f64) -> Option<usize> {
    if rate <= 0.0 {
        return None;
    }
    let next = (from * rate).ceil() / rate;
    (next < to).then(|| ((next - from) / pace * f64::from(RATE)) as usize)
}

/// Sets the controls that a way between songs moves.
pub fn put(deck: &mut Deck, hands: Hands, now: bool) {
    let set = |knob: &mut crate::knob::Knob, value: f32| {
        if now {
            knob.rush(value);
        } else {
            knob.set = value;
        }
    };
    for (knob, value) in deck.bands.iter_mut().zip(hands.bands) {
        set(knob, value);
    }
    for (knob, value) in deck.parts.iter_mut().zip(hands.parts) {
        set(knob, value);
    }
    set(&mut deck.sweep, hands.sweep);
    set(&mut deck.mix.gain, hands.gain);
    set(&mut deck.dry, hands.dry);
    deck.rack.throw = hands.echo;
    deck.rack.wash = hands.wash;
}
