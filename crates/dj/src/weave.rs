//! Several songs at once, as one that changes all the time: the voice of one over the drums of
//! another, the bass of a third. Every eight bars the parts change hands. There is never more than
//! one voice and one bass, and one deck keeps the time, heard or not.

use crate::{
    action::{Side, WeaveState, DECKS},
    grid::BAR,
    knob::Knob,
    mix::deep_note,
    rig::{Rig, TICK},
    study::{BASS, DRUMS, REST, VOICE},
    tape::PARTS,
};

/// Beats between two changes.
const PHRASE: f64 = 32.0;
/// How long before a change it is decided, so that who comes in is already up to speed.
const EARLY: f64 = 4.0;
/// How energetic each phrase should be, over and over.
const ARC: [f32; 8] = [0.75, 0.9, 0.55, 1.0, 0.8, 0.95, 0.5, 1.0];
/// How much each part adds to the energy.
const WEIGHT: [f32; PARTS] = [0.15, 0.36, 0.29, 0.2];
/// Furthest a song is stretched for all its parts, and for its drums.
const STRAIN: (f64, f64) = (0.16, 0.3);
/// Semitones by which a song is moved to fit in.
const MOST_SHIFT: i32 = 3;
/// Places in a song that are remembered, so that the same bars do not come again and again.
const REMEMBERED: usize = 3;

/// Makes up for a crossfader in the middle.
const OPEN: f32 = std::f32::consts::SQRT_2;

/// Whose voice, drums, bass and music are heard.
type Scene = [Option<Side>; PARTS];

/// Parts of a deck as bits.
type Mask = usize;
const MASKS: usize = 1 << PARTS;

/// What a song can lend.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fit {
    All,
    /// Its tempo is far off, or its key is.
    Drums,
    Nothing,
}

#[derive(Clone, Copy, Debug)]
struct Guest {
    fit: Fit,
    split: bool,
    semitones: f32,
}

/// Where in a song it would play certain parts, as a beat, and how good that is.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    beat: f64,
    score: f32,
}

pub struct Weave {
    scene: Scene,
    next: Option<Scene>,
    /// Where those come in that are not heard yet.
    places: [f64; DECKS],
    /// Beat of the leading deck at which it changes.
    until: f64,
    count: usize,
    seed: u32,
    /// Phrases since each deck was heard.
    rested: [f32; DECKS],
    /// Phrases for which the same voice has been heard.
    sings: f32,
    used: [[f64; REMEMBERED]; DECKS],
}

impl Weave {
    pub fn state(&self, beat: f64) -> WeaveState {
        WeaveState {
            parts: self.scene,
            left: (self.until - beat).max(0.0),
        }
    }

    fn goal(&self) -> f32 {
        ARC[self.count % ARC.len()]
    }

    fn luck(&mut self) -> u32 {
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        self.seed >> 8
    }
}

fn mask_of(scene: &Scene, side: Side) -> Mask {
    let bits = scene.iter().enumerate();
    bits.filter(|(_, who)| **who == Some(side))
        .map(|(part, _)| 1 << part)
        .sum()
}

fn has(mask: Mask, part: usize) -> bool {
    mask & (1 << part) != 0
}

impl Rig {
    pub fn weave(&mut self, on: bool) {
        if !on {
            return self.end_weave(false);
        }
        let songs = self.decks[..self.count].iter();
        let songs = songs.filter(|deck| deck.track().is_some()).count();
        if self.weave.is_some() || songs < 2 {
            return;
        }
        if self.run.as_ref().is_some_and(|run| run.has_entered()) {
            self.finish_run();
        } else {
            self.cancel_mix();
        }
        self.let_drop_go();
        self.plan = None;
        let was_playing = self.front();
        let first = |rig: &Self| (0..rig.count).find(|side| rig.decks[*side].track().is_some());
        let Some(lead) = was_playing.or_else(|| first(self)) else {
            return;
        };
        if was_playing.is_none() {
            // It begins where something happens.
            let deck = &mut self.decks[lead];
            let best = deck.track().and_then(|track| track.best());
            if let Some(at) = best {
                deck.jump(at);
            }
            self.play(lead);
        }
        self.crown(lead);
        let beat = self.decks[lead].lead().map_or(0.0, |lead| lead.beat);
        let until = ((beat + 1.0) / BAR).ceil() * BAR;
        let mut weave = Weave {
            scene: [Some(lead); PARTS],
            next: None,
            places: [0.0; DECKS],
            until,
            count: 0,
            seed: 0x2545_f491 ^ (beat.abs() as u32).wrapping_mul(2_654_435_761),
            rested: [2.0; DECKS],
            sings: 0.0,
            used: [[f64::MIN; REMEMBERED]; DECKS],
        };
        weave.rested[lead] = 0.0;
        self.weave = Some(weave);
        // Everybody has to come through, and nobody should get quieter.
        self.fader.set = 0.5;
        self.decks[lead].mix.gain.set = OPEN;
        if was_playing.is_none() {
            // Nobody has heard the first song yet, so there is nothing to change.
            self.change_scene(None);
        }
    }

    /// One song goes on alone. With `now`, there is no time to do it nicely.
    pub fn end_weave(&mut self, now: bool) {
        let Some(weave) = self.weave.take() else {
            return;
        };
        // The one whose music is heard already, unless it is about to run down.
        let promises = |side: Side| {
            let deck = &self.decks[side];
            let study = deck.track().and_then(|track| track.study());
            let ahead = study.map_or(1.0, |study| study.loudness(deck.at(), deck.at() + 15.0));
            let known = [(REST, 1.4), (BASS, 1.2)];
            let mut known = known
                .iter()
                .filter(|(part, _)| weave.scene[*part] == Some(side));
            ahead * known.next().map_or(1.0, |(_, weight)| *weight)
        };
        let heard = weave.scene.into_iter().flatten();
        let heard = heard.filter(|side| self.decks[*side].playing);
        let kept = heard.max_by(|a, b| promises(*a).total_cmp(&promises(*b)));
        let kept = kept.unwrap_or(self.leader);
        let seconds = if now { 0.4 } else { 1.6 };
        for (side, deck) in self.decks.iter_mut().enumerate() {
            deck.rack.throw = 0.0;
            if side == kept {
                deck.mix.ease();
            } else if deck.playing {
                deck.fade_out(seconds);
                deck.rest_later();
            } else {
                deck.mix.reset();
            }
        }
        self.extras.riser.rest();
        self.crown(kept);
        self.homing = Some(32.0);
        self.fader.set = (kept % 2) as f32;
    }

    /// What each song can do here. The one that leads can do everything.
    fn guests(&self) -> [Guest; DECKS] {
        let none = Guest {
            fit: Fit::Nothing,
            split: false,
            semitones: 0.0,
        };
        let leader = &self.decks[self.leader];
        let lead = leader.lead();
        let key = leader.track().and_then(|track| track.key);
        let key = key.map(|key| key.shifted(leader.semitones.round() as i32));
        std::array::from_fn(|side| {
            let Some(deck) = self.decks.get(side).filter(|_| side < self.count) else {
                return none;
            };
            let (Some(track), Some(lead)) = (deck.track(), lead) else {
                return none;
            };
            let split = track.stems.get().is_some();
            if side == self.leader {
                return Guest {
                    fit: Fit::All,
                    split,
                    semitones: deck.semitones,
                };
            }
            let has_beat = deck.grid().is_some_and(|grid| !grid.is_empty());
            let strain = (deck.matched(lead) - 1.0).abs();
            if !has_beat || strain > STRAIN.1 || deck.is_fading() {
                return none;
            }
            let shift = match (track.key, key) {
                (Some(own), Some(other)) => own.shift_to(other),
                _ => 0,
            };
            let fits = strain <= STRAIN.0 && shift.abs() <= MOST_SHIFT;
            Guest {
                // Without the parts there are no drums without the rest.
                fit: match (fits, split) {
                    (true, _) => Fit::All,
                    (false, true) => Fit::Drums,
                    (false, false) => Fit::Nothing,
                },
                split,
                semitones: if fits { shift as f32 } else { 0.0 },
            }
        })
    }

    /// How well a stretch of a song serves for certain parts, 0 to about 1.
    fn serves(&self, side: Side, mask: Mask, beat: f64) -> f32 {
        let deck = &self.decks[side];
        let (Some(track), Some(grid)) = (deck.track(), deck.grid()) else {
            return 0.0;
        };
        let (from, to) = (grid.time_of(beat), grid.time_of(beat + PHRASE));
        if to > track.end || from < track.start - 0.5 {
            return 0.0;
        }
        let energy = track.section_at(from).map_or(0.5, |part| part.energy);
        let Some(study) = track.study() else {
            return 0.7 * energy;
        };
        // The weakest of them counts, in the weaker half of the phrase.
        let middle = (from + to) / 2.0;
        let there = (0..PARTS)
            .filter(|part| has(mask, *part))
            .map(|part| {
                let first = study.presence(part, from, middle);
                first.min(study.presence(part, middle, to))
            })
            .fold(1.0f32, f32::min);
        // A singer who takes a breath is still a singer.
        let there = if mask == 1 << VOICE {
            (there * 1.4).min(1.0)
        } else {
            there
        };
        there * (0.7 + 0.3 * energy)
    }

    /// The best stretch of a song for these parts.
    fn place_for(&self, side: Side, mask: Mask, used: &[f64; REMEMBERED]) -> Place {
        let deck = &self.decks[side];
        let (Some(track), Some(grid)) = (deck.track(), deck.grid()) else {
            return Place::default();
        };
        let mut best = Place::default();
        for part in &track.sections {
            let from = (grid.beat_at(part.from) / BAR).round() * BAR;
            let to = grid.beat_at(part.to);
            let mut beat = from;
            while beat + BAR < to {
                let score = self.serves(side, mask, beat);
                let again = used.iter().any(|used| (used - beat).abs() < PHRASE / 2.0);
                let score = if again { score * 0.75 } else { score };
                if score > best.score {
                    best = Place { beat, score };
                }
                beat += PHRASE / 2.0;
            }
        }
        best
    }

    /// The song of the leading deck does not last for another phrase after this beat.
    fn runs_out(&self, beat: f64) -> bool {
        let deck = &self.decks[self.leader];
        let end = deck.track().zip(deck.grid());
        end.is_some_and(|(track, grid)| grid.time_of(beat + PHRASE + BAR) > track.end)
    }

    /// Thinks of the next phrase, which begins on this beat of the leading deck. Returns who plays
    /// what, and where in their songs. `anew` says that nobody has to go on where they are.
    fn compose(&mut self, goal: f32, beat: f64, anew: bool) -> Option<(Scene, [Place; DECKS])> {
        let mut weave = self.weave.take()?;
        let guests = self.guests();
        let runs_out = self.runs_out(beat);
        let mut table = [[Place::default(); MASKS]; DECKS];
        for (side, guest) in guests.iter().enumerate() {
            let current = mask_of(&weave.scene, side);
            for (mask, slot) in table[side].iter_mut().enumerate().skip(1) {
                let possible = match guest.fit {
                    Fit::Nothing => false,
                    Fit::Drums => mask == 1 << DRUMS,
                    // Without the parts, voice and music come together, and so do drums and bass.
                    Fit::All => {
                        guest.split
                            || (has(mask, VOICE) == has(mask, REST)
                                && has(mask, DRUMS) == has(mask, BASS))
                    }
                };
                if !possible {
                    continue;
                }
                // The one that keeps the time stays where it is for as long as it can. Who is heard
                // already just goes on, if there is enough to come.
                let is_clock = side == self.leader && !runs_out;
                let here = Place {
                    beat: self.beat_then(side, beat),
                    score: self.serves(side, mask, self.beat_then(side, beat)),
                };
                let stays = is_clock || (current != 0 && here.score > 0.45);
                *slot = if stays && !anew {
                    here
                } else {
                    self.place_for(side, mask, &weave.used[side])
                };
            }
        }

        let mut best: Option<(f32, Scene)> = None;
        let sides = |none: bool| {
            let all = (0..DECKS).map(Some);
            all.chain(none.then_some(None))
        };
        for voice in sides(true) {
            for drums in sides(true) {
                for bass in sides(true) {
                    for rest in sides(true) {
                        let scene = [voice, drums, bass, rest];
                        let score = rate(&weave, &scene, goal, &guests, &table);
                        let luck = (weave.luck() % 1000) as f32 / 1000.0;
                        let score = score + luck * 0.12;
                        if best.is_none_or(|(most, _)| score > most) {
                            best = Some((score, scene));
                        }
                    }
                }
            }
        }
        self.weave = Some(weave);
        let scene = best.filter(|(score, _)| *score > 0.2)?.1;
        let places = std::array::from_fn(|side| table[side][mask_of(&scene, side)]);
        Some((scene, places))
    }

    /// Beat of a song when the leading deck gets to `beat`.
    fn beat_then(&self, side: Side, beat: f64) -> f64 {
        let deck = &self.decks[side];
        let (Some(grid), Some(lead)) = (deck.grid(), self.decks[self.leader].lead()) else {
            return 0.0;
        };
        grid.beat_at(deck.at()) + (beat - lead.beat) * deck.fold(lead)
    }

    pub fn step_weave(&mut self) {
        let Some(weave) = &self.weave else { return };
        let (until, planned) = (weave.until, weave.next.is_some());
        let leader = &self.decks[self.leader];
        let Some(lead) = leader.lead().filter(|_| leader.playing) else {
            // It was stopped by hand, or its song is over.
            return self.end_weave(true);
        };
        let left = until - lead.beat;
        if left > EARLY || self.drop.as_ref().is_some_and(|drop| drop.is_urgent()) {
            return;
        }
        if !planned {
            self.prepare();
        }
        let step = lead.pace * TICK;
        self.lead_over(left, step);
        // A moment early, so that the first beat is already whole.
        if left <= 0.03 {
            self.change_scene(None);
        }
    }

    /// Decides about the next phrase, and brings those who come in to where they have to be.
    fn prepare(&mut self) {
        let Some(weave) = &self.weave else { return };
        let (until, goal) = (weave.until, weave.goal());
        let made = self.compose(goal, until, false);
        let Some(weave) = &mut self.weave else { return };
        let Some((scene, places)) = made else {
            // Nothing fits, so it stays as it is.
            weave.next = Some(weave.scene);
            return;
        };
        weave.next = Some(scene);
        weave.places = places.map(|place| place.beat);
        let old = weave.scene;
        for (side, place) in places.into_iter().enumerate() {
            let is_new = mask_of(&scene, side) != 0 && mask_of(&old, side) == 0;
            if is_new && side != self.leader {
                self.bring_in(side, place.beat, until);
            }
        }
    }

    /// Starts a deck that nobody hears yet, so that it is at `place` when the leading deck is at
    /// `beat`.
    fn bring_in(&mut self, side: Side, place: f64, beat: f64) {
        let Some(lead) = self.lead_for(side) else {
            return;
        };
        self.tune(side);
        let deck = &mut self.decks[side];
        let from = place - (beat - lead.beat) * deck.fold(lead);
        if let Some(at) = deck.grid().map(|grid| grid.time_of(from)) {
            deck.jump(at);
        }
        deck.play(Some(lead));
        deck.mix.gain.jump(0.0);
    }

    /// Makes a song fit to the one that leads.
    fn tune(&mut self, side: Side) {
        let semitones = self.guests()[side].semitones;
        let deck = &mut self.decks[side];
        (deck.sync, deck.lock, deck.semitones) = (true, true, semitones);
    }

    /// The last bar before a change.
    fn lead_over(&mut self, left: f64, step: f64) {
        let Some(weave) = &self.weave else { return };
        let Some(next) = weave.next else { return };
        let old = weave.scene;
        let grows = density(&next) > density(&old) + 0.05;
        if grows {
            let way = (1.0 - left / EARLY).clamp(0.0, 1.0) as f32;
            self.extras.riser.at = 0.65 * way;
            self.extras.riser.hiss = 0.8;
        }
        for (side, deck) in self.decks.iter_mut().enumerate() {
            let mask = mask_of(&old, side);
            let stays = mask_of(&next, side);
            // A singer who leaves does so with an echo.
            let sings_last = mask == 1 << VOICE && stays & 1 == 0;
            deck.rack.throw = if sings_last && (0.1..1.2).contains(&left) {
                0.7
            } else {
                0.0
            };
            // One beat without drums before others take over.
            if has(mask, DRUMS) && !has(stays, DRUMS) && left <= 1.0 && left + step > 1.0 {
                let split = deck
                    .track()
                    .is_some_and(|track| track.stems.get().is_some());
                if split {
                    deck.mix.parts[DRUMS].set = 0.0;
                } else {
                    deck.mix.bands[0].set = 0.0;
                }
            }
        }
    }

    /// The parts change hands. `strike` is given when it comes out of silence: seconds until the
    /// first beat.
    fn change_scene(&mut self, strike: Option<f64>) {
        let Some(weave) = &self.weave else { return };
        let made = match (weave.next, strike) {
            (Some(next), None) => Some(next),
            _ => {
                let goal = if strike.is_some() { 1.0 } else { weave.goal() };
                let beat = self.decks[self.leader].lead().map_or(0.0, |lead| lead.beat);
                let made = self.compose(goal, beat, strike.is_some());
                made.map(|(scene, places)| {
                    if let Some(weave) = &mut self.weave {
                        weave.places = places.map(|place| place.beat);
                    }
                    scene
                })
            }
        };
        let guests = self.guests();
        let Some(weave) = &self.weave else { return };
        let (old, places, until) = (weave.scene, weave.places, weave.until);
        let scene = made.unwrap_or(old);
        let moved = self.move_clock(&scene, &places, until, strike);
        let beat = self.decks[self.leader].lead().map_or(0.0, |lead| lead.beat);
        let Some(weave) = &mut self.weave else { return };
        weave.sings = if scene[VOICE] == old[VOICE] {
            weave.sings + 1.0
        } else {
            0.0
        };
        weave.scene = scene;
        weave.next = None;
        weave.count += 1;
        weave.until = PHRASE
            + if moved || strike.is_some() {
                (beat / BAR).round() * BAR
            } else {
                until.max(beat - 1.0)
            };
        for side in 0..DECKS {
            weave.rested[side] += 1.0;
            if mask_of(&scene, side) != 0 {
                weave.rested[side] = 0.0;
                weave.used[side].rotate_right(1);
                weave.used[side][0] = places[side];
            }
        }
        let grows = density(&scene) > density(&old) + 0.05;

        for (side, guest) in guests.into_iter().enumerate().take(self.count) {
            let mask = mask_of(&scene, side);
            let was = mask_of(&old, side);
            if side != self.leader && mask != 0 {
                self.move_to(side, places[side], strike.is_some(), was == 0);
            }
            let balance = self.balance(side, mask, &scene);
            let deck = &mut self.decks[side];
            deck.rack.throw = 0.0;
            if mask == 0 && side != self.leader {
                // Nobody hears it, so it can rest until it is wanted again.
                if deck.playing {
                    deck.fade_out(0.03);
                    deck.rest_later();
                }
                continue;
            }
            for (knob, value) in hands(deck, mask, guest.split, balance) {
                knob.rush(value);
            }
        }
        self.extras.riser.rest();
        if grows && strike.is_none() {
            let note = deep_note(self.decks[self.leader].track().map(|track| &**track));
            self.extras.impact(0.35, 0.3, note, 0);
            self.extras.fall(0.4, 1.5);
        }
    }

    /// The leading deck goes somewhere else only if its song is nearly over, or out of silence.
    /// Returns whether it did.
    fn move_clock(
        &mut self,
        scene: &Scene,
        places: &[f64; DECKS],
        until: f64,
        strike: Option<f64>,
    ) -> bool {
        let is_heard = mask_of(scene, self.leader) != 0;
        let must = self.runs_out(until);
        if !must && !(strike.is_some() && is_heard) {
            return false;
        }
        let deck = &mut self.decks[self.leader];
        let place = deck.grid().zip(deck.track()).map(|(grid, track)| {
            let best = grid.beat_at(track.best().unwrap_or(track.start));
            let beat = if is_heard { places[self.leader] } else { best };
            grid.time_of((beat / BAR).round() * BAR)
        });
        let Some(place) = place else { return false };
        match strike {
            Some(until) => deck.strike(place - until * deck.speed(), None),
            None => deck.jump(place),
        }
        true
    }

    /// Goes to a place in the song, unless it is there anyway.
    fn move_to(&mut self, side: Side, place: f64, strike: bool, is_new: bool) {
        let Some(lead) = self.lead_for(side) else {
            return;
        };
        if is_new {
            self.tune(side);
        }
        let deck = &mut self.decks[side];
        let Some(grid) = deck.grid() else { return };
        let here = grid.beat_at(deck.at());
        let is_there = (here - place).abs() < 2.0 && deck.playing;
        if is_there && !strike {
            return;
        }
        let at = grid.time_of(if is_there { here } else { place });
        if strike || !deck.playing {
            if is_new {
                deck.mix.reset();
            }
            deck.strike(at, Some(lead));
        } else {
            deck.jump(at);
        }
        deck.align(lead);
    }

    /// Levels of the parts of a deck, so that a voice stands on the music of another song as it
    /// stands on its own.
    fn balance(&self, side: Side, mask: Mask, scene: &Scene) -> f32 {
        let music = scene[REST].or(scene[DRUMS]).filter(|other| *other != side);
        let (Some(other), true) = (music, has(mask, VOICE)) else {
            return 1.0;
        };
        let level = |side: Side, part: usize| {
            let deck = &self.decks[side];
            let (track, grid) = (deck.track()?, deck.grid()?);
            let from = deck.at();
            let to = grid.time_of(grid.beat_at(from) + PHRASE);
            Some(track.study()?.level(part, from, to))
        };
        let music = [DRUMS, BASS, REST]
            .into_iter()
            .filter_map(|part| level(scene[part].unwrap_or(other), part));
        let power = music.map(|level| level * level).sum::<f32>().sqrt();
        let voice = level(side, VOICE).unwrap_or(0.0);
        if voice < 1e-3 || power < 1e-3 {
            return 1.0;
        }
        // Two thirds of the music around it.
        (0.66 * power / voice).clamp(0.75, 1.5)
    }

    /// The weave after a drop: everything there is, from the best places.
    pub fn drop_weave(&mut self, until: f64) {
        self.change_scene(Some(until));
    }
}

/// How full a scene is, 0 to 1.
fn density(scene: &Scene) -> f32 {
    let parts = scene.iter().zip(WEIGHT);
    parts
        .filter(|(who, _)| who.is_some())
        .map(|(_, weight)| weight)
        .sum()
}

/// How good a scene would be. 0 or less is not possible.
fn rate(
    weave: &Weave,
    scene: &Scene,
    goal: f32,
    guests: &[Guest; DECKS],
    table: &[[Place; MASKS]; DECKS],
) -> f32 {
    let mut quality = 1.0f32;
    let mut songs = 0;
    let mut rested = 0.0f32;
    for side in 0..DECKS {
        let mask = mask_of(scene, side);
        if mask == 0 {
            continue;
        }
        let place = table[side][mask];
        if guests[side].fit == Fit::Nothing || place.score < 0.3 {
            return 0.0;
        }
        quality = quality.min(place.score);
        songs += 1;
        rested = rested.max(weave.rested[side].min(3.0));
    }
    // Something has to carry it.
    if scene[REST].is_none() && (scene[VOICE].is_none() || scene[DRUMS].is_none()) {
        return 0.0;
    }
    if scene[DRUMS].is_none() && scene[BASS].is_some() {
        return 0.0;
    }
    let changes = scene.iter().zip(&weave.scene).filter(|(a, b)| a != b);
    let changes = match changes.count() {
        0 => -0.6,
        1 => 0.05,
        2 => 0.2,
        3 => 0.12,
        _ => -0.1,
    };
    let together = match songs {
        1 => -0.55,
        2 => 0.1,
        _ => 0.16,
    };
    let sung = if scene[VOICE].is_some() { 0.22 } else { 0.0 };
    // Nobody should sing for ever, and nobody should be silent for ever.
    let sung = if scene[VOICE] == weave.scene[VOICE] {
        sung - 0.16 * weave.sings
    } else {
        sung
    };
    // A bass knows its own chords best.
    let bass = if scene[BASS].is_some() && scene[BASS] == scene[REST] {
        0.12
    } else {
        0.0
    };
    let energy = -1.1 * (density(scene) - goal).abs();
    1.0 + 0.7 * quality + changes + together + sung + bass + energy + 0.07 * rested
}

/// The controls of the mix layer that make a deck play only these parts, and their values.
fn hands(
    deck: &mut crate::deck::Deck,
    mask: Mask,
    split: bool,
    voice: f32,
) -> impl Iterator<Item = (&mut Knob, f32)> {
    let on = |part: usize| if has(mask, part) { 1.0 } else { 0.0 };
    let parts = if split {
        [on(VOICE) * voice, on(DRUMS), on(BASS), on(REST)]
    } else {
        [1.0; PARTS]
    };
    let bands = if split {
        [1.0; 3]
    } else {
        let high = on(DRUMS).max(on(REST) * 0.7);
        [on(BASS), on(REST), high]
    };
    let gain = if mask == 0 { 0.0 } else { OPEN };
    let layer = &mut deck.mix;
    let parts = layer.parts.iter_mut().zip(parts);
    let bands = layer.bands.iter_mut().zip(bands);
    parts.chain(bands).chain([(&mut layer.gain, gain)])
}
