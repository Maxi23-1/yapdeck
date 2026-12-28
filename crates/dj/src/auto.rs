//! The DJ who does it all alone.

use crate::{
    action::Side,
    blend::Style,
    grid::BAR,
    mix::Places,
    rig::{Rig, TICK},
};
use yapdeck_beat::Label;

/// Beats that make a phrase. What begins or ends does so there.
const PHRASE: f64 = 32.0;
/// With highlights, a song is heard for this long, in seconds.
const LEAST: f64 = 55.0;
/// Or only for this long, if its strong part is over and nothing much follows.
const PEAK: f64 = 28.0;
const MOST: f64 = 110.0;

pub struct Plan {
    /// Which decks it is about, and how often something was loaded onto them by then.
    decks: [(Side, u32); 2],
    style: Style,
    beats: f64,
    /// Beat of the old song at which it begins.
    from: f64,
    places: Places,
}

impl Rig {
    /// Has a song that nobody has heard yet.
    fn is_fresh(&self, side: Side) -> bool {
        let deck = &self.decks[side];
        deck.track().is_some() && !deck.playing && !deck.ended && self.played[side] == 0.0
    }

    /// The fresh deck that has waited the longest, so that songs come in the order they were
    /// loaded in.
    fn next_up(&self) -> Option<Side> {
        let fresh = (0..self.count).filter(|side| self.is_fresh(*side));
        fresh.min_by_key(|side| self.loads[*side])
    }

    /// Where the next song should go: a silent deck, rather on the other side of the crossfader.
    fn free_deck(&self, playing: Option<Side>) -> Option<Side> {
        let is_free = |side: &Side| !self.decks[*side].playing && !self.is_fresh(*side);
        let from = playing.unwrap_or(self.leader);
        let free = (0..self.count).filter(is_free);
        free.min_by_key(|side| (side % 2 == from % 2, *side != from, *side))
    }

    pub fn step_auto(&mut self) {
        self.auto.wants = None;
        self.auto.leaves = None;
        let is_busy = self.drop.as_ref().is_some_and(|drop| drop.is_urgent());
        if !self.auto.on || self.run.is_some() || self.weave.is_some() || is_busy {
            return;
        }
        let mut playing = (0..self.count).filter(|side| self.decks[*side].playing);
        let (old, more) = (playing.next(), playing.next());
        if more.is_some() {
            return;
        }
        let next = self.next_up();
        let fresh = (0..self.count).filter(|side| self.is_fresh(*side)).count();
        if fresh < self.count / 2 {
            self.auto.wants = self.free_deck(old);
        }
        let Some(new) = next else { return };
        let Some(old) = old else {
            // The last one is over, or none has begun yet.
            self.fader.set = (new % 2) as f32;
            return self.play(new);
        };
        let decks = [old, new].map(|side| (side, self.loads[side]));
        if self.plan.as_ref().is_none_or(|plan| plan.decks != decks) {
            self.plan = self.make_plan(old, new);
        }
        let (Some(plan), Some(lead)) = (&self.plan, self.decks[old].lead()) else {
            return;
        };
        let grid = self.decks[old].grid();
        self.auto.leaves = grid.map(|grid| grid.time_of(plan.from));
        let left = plan.from - lead.beat;
        if left <= lead.pace * TICK {
            let (style, beats, places) = (plan.style, plan.beats, plan.places);
            // Late, because it was switched on near the end: at the next bar then.
            let wait = if left < -0.5 {
                BAR - lead.beat.rem_euclid(BAR)
            } else {
                left.max(0.0)
            };
            self.begin(old, new, style, beats, wait, places);
        }
    }

    /// The end of a part at which a song is left. None if there is none that fits.
    fn exit(&self, old: Side) -> Option<f64> {
        let deck = &self.decks[old];
        let track = deck.track()?;
        let now = deck.at();
        let mut parts = track.sections.windows(2);
        if !self.auto.highlights {
            // What only runs down at the end is left to the next song.
            let is_end = |label: Label| label == Label::Outro;
            return parts
                .find(|pair| is_end(pair[1].label) && !is_end(pair[0].label))
                .map(|pair| pair[1].from)
                .filter(|from| *from > track.end * 0.6);
        }
        let began = now - self.played[old];
        let strong = track.strong();
        let after = |from: f64, least: f64| {
            let heard = from - began;
            from > now + 4.0 && (least..MOST).contains(&heard)
        };
        // It leaves when a strong part is over, or at any change if there is none.
        let calmer = parts.find(|pair| {
            let left = pair[1].energy / pair[0].energy.max(0.01);
            let is_over = pair[0].energy >= strong && left < 0.7;
            let least = if is_over { PEAK } else { LEAST };
            left < 0.93 && after(pair[1].from, least)
        });
        calmer.map(|pair| pair[1].from).or_else(|| {
            let mut any = track.sections.iter().map(|part| part.from);
            any.find(|from| after(*from, LEAST))
        })
    }

    fn make_plan(&mut self, old: Side, new: Side) -> Option<Plan> {
        const BEFORE: f64 = 12.0;
        let exit = self.exit(old);
        let end = self.decks[old].track()?.end;
        let style = match self.auto.style {
            Some(style) => style,
            None => self.pick_style(old, new, exit.unwrap_or(end) - BEFORE),
        };
        let beats = style.beats();
        let places = self.find_places(old, new, style, beats, self.auto.highlights);
        let deck = &self.decks[old];
        let (track, grid) = (deck.track()?, deck.grid()?);
        // The last bar line that leaves room for all of it.
        let last = ((grid.beat_at(track.end) - beats) / BAR).floor() * BAR;
        // One that overlaps begins early, so that the new song has taken over when the part is over.
        let lead = if style.overlaps() { beats / 2.0 } else { beats };
        let leaving = |at: f64| (grid.beat_at(at) / BAR).round() * BAR - lead;
        let here = grid.beat_at(deck.at());
        let from = match exit.map(leaving) {
            Some(from) => (from.max(here) / BAR).round() * BAR,
            None => {
                // The last phrase of the song that still has room.
                let start = track
                    .sections
                    .last()
                    .map_or(0.0, |part| grid.beat_at(part.from));
                let line = (start / BAR).round() * BAR;
                let phrase = line + ((last - line) / PHRASE * 4.0).floor() * PHRASE / 4.0;
                phrase.max((here / BAR).ceil() * BAR)
            }
        };
        Some(Plan {
            decks: [old, new].map(|side| (side, self.loads[side])),
            style,
            beats,
            from: from.min(last),
            places,
        })
    }
}
