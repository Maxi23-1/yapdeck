//! Who sings, who plays and how fast: all sensible ways to give the songs their parts, the most
//! promising ones first.

use crate::{
    chance::share,
    fit::{shift_cost, Harmony, MOST_SHIFT},
    study::{Details, BASS, DRUMS, REST},
    view::View,
    wish::{Preset, Speed, Taste, Voices},
    Source,
};
use std::collections::HashMap;

/// How far the speed of music and of a voice may be changed before everybody hears it, as the
/// logarithm of the ratio. A voice that is slowed down suffers more than one that is hurried.
const MUSIC_ROOM: f32 = 0.115;
const VOICE_ROOM: [f32; 2] = [0.14, 0.17];
/// The same for songs that are to be heard together, whatever it takes. Any two songs can meet
/// within this, if one of them may count twice as fast.
pub const WIDE_ROOM: f32 = 0.18;

const SHIFTS: usize = 2 * MOST_SHIFT as usize + 1;

/// A song, counted in one way.
pub struct Player<'a> {
    pub song: usize,
    pub view: View<'a>,
    /// Beats in a minute, at its own speed.
    pub bpm: f64,
    /// Whether it has drums and a bass that can carry somebody else.
    pub plays: bool,
    /// Whether there is a stretch of each of its parts that another song can use.
    pub offers: [bool; 4],
}

impl Player<'_> {
    /// Whether it has anything that a voice can be sung over.
    pub fn has_tones(&self) -> bool {
        self.offers[REST] || self.offers[BASS]
    }
}

/// All songs, with everything that was worked out about them and their pairs.
pub struct Stage<'a> {
    pub sources: &'a [Source],
    details: Vec<&'a Details>,
    /// Those that are treated as if nobody was singing in them.
    silent: Vec<bool>,
    pub players: Vec<Player<'a>>,
    harmony: HashMap<(usize, usize, i32), Harmony>,
    /// How good the best places of a pair are, for every difference in pitch.
    table: HashMap<(usize, usize), [f32; SHIFTS]>,
}

impl<'a> Stage<'a> {
    pub fn new(sources: &'a [Source], details: Vec<&'a Details>, taste: &Taste) -> Self {
        let nobody = taste.voices == Some(Voices::None);
        let silent = details
            .iter()
            .zip(taste.muted)
            .map(|(details, muted)| nobody || muted || !details.sings)
            .collect();
        Self {
            sources,
            details,
            silent,
            players: Vec::new(),
            harmony: HashMap::new(),
            table: HashMap::new(),
        }
    }

    pub fn sings(&self, song: usize) -> bool {
        !self.silent[song]
    }

    /// The song, with `times` beats counted for each of its own.
    pub fn player(&mut self, song: usize, times: f32) -> usize {
        let is = |player: &Player| player.song == song && player.view.times == times;
        if let Some(at) = self.players.iter().position(is) {
            return at;
        }
        let sings = !self.silent[song];
        let view = View::new(&self.sources[song].song, self.details[song], times, sings);
        self.players.push(Player {
            song,
            bpm: view.bpm(),
            plays: plays(&view),
            offers: std::array::from_fn(|part| view.offers(part)),
            view,
        });
        self.players.len() - 1
    }

    /// Works out how a voice goes with some music, for all differences in pitch.
    pub fn meet(&mut self, voice: usize, music: usize) -> [f32; SHIFTS] {
        if let Some(known) = self.table.get(&(voice, music)) {
            return *known;
        }
        let (a, b) = (&self.players[voice].view, &self.players[music].view);
        let mut values = [0.0; SHIFTS];
        for (value, by) in values.iter_mut().zip(-MOST_SHIFT..) {
            if voice == music && by != 0 {
                continue;
            }
            let harmony = Harmony::new(a, b, by);
            *value = harmony.best(a, b);
            self.harmony.insert((voice, music, by), harmony);
        }
        self.table.insert((voice, music), values);
        values
    }

    /// The harmony of a voice over some music, once the two have met.
    pub fn harmony(&self, voice: usize, music: usize, by: i32) -> Option<&Harmony> {
        self.harmony.get(&(voice, music, by))
    }
}

fn plays(view: &View) -> bool {
    let share = |x: &[bool]| x.iter().filter(|x| **x).count() as f32 / x.len().max(1) as f32;
    share(&view.has_drums) > 0.3 && share(&view.has_bass) > 0.25
}

/// What a song has to do in a stretch with one tempo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub player: usize,
    /// Logarithm of the change of its speed.
    pub off: f32,
    /// To be together is worth more than to sound untouched.
    pub wide: bool,
}

impl Seat {
    pub fn can_play(&self) -> bool {
        self.off.abs() <= if self.wide { WIDE_ROOM } else { MUSIC_ROOM }
    }

    pub fn can_sing(&self) -> bool {
        self.wide && self.off.abs() <= WIDE_ROOM
            || (-VOICE_ROOM[0]..=VOICE_ROOM[1]).contains(&self.off)
    }

    /// Whether its drums can only join if every beat of them is cut out and set in on its own.
    pub fn is_cut(&self) -> bool {
        self.wide && !self.can_play()
    }
}

/// A stretch with one tempo.
#[derive(Clone, Debug, PartialEq)]
pub struct Act {
    pub bpm: f64,
    /// One for each song.
    pub seats: Vec<Seat>,
}

/// Who does what in some of the sections.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    pub act: usize,
    pub voice: Option<usize>,
    pub music: usize,
    pub drums: usize,
}

#[derive(Clone, Debug)]
pub struct Cast {
    pub acts: Vec<Act>,
    pub scenes: Vec<Scene>,
    /// Between two scenes of a medley, where the one before may still sing.
    pub bridges: Vec<Scene>,
    /// Semitones for each song.
    pub shifts: Vec<i32>,
    /// Songs that are too fast or too slow for a part of their own.
    pub pieces: Vec<usize>,
    pub score: f32,
}

impl Cast {
    pub fn player(&self, act: usize, song: usize) -> usize {
        self.acts[act].seats[song].player
    }
}

/// How much a change of speed hurts, 1 where it begins to be heard.
pub fn strain(off: f32, sings: bool) -> f32 {
    let room = match (sings, off < 0.0) {
        (false, _) => 0.10,
        (true, true) => 0.12,
        (true, false) => 0.145,
    };
    (off / room).powi(2)
}

/// How much every song is needed for its music and for its voice, 0 to 1.
type Needs = Vec<[f32; 2]>;

/// The tempo that hurts least, and how the beats of each song are counted there. `together` for
/// songs that must all be able to keep up with it.
pub fn tempo(
    own: &[f64],
    needs: &[[f32; 2]],
    wanted: Option<(f64, f64)>,
    together: bool,
) -> (f64, Vec<f32>) {
    /// A song that hurts more than this is better left out than allowed to spoil the others.
    const MOST: f32 = 2.0;
    let seat = |bpm: f64, song: usize| -> (f32, f32, f32) {
        [1.0f32, 2.0, 0.5]
            .into_iter()
            .map(|times| {
                let off = (bpm / (own[song] * f64::from(times))).ln() as f32;
                let count = if times == 1.0 { 0.0 } else { 0.12 };
                let [music, voice] = needs[song];
                let hurts = music * strain(off, false) + voice * strain(off, true);
                (hurts + count * (music + voice), times, off)
            })
            .min_by(|a, b| {
                let far = |x: &(f32, f32, f32)| (x.0, x.2.abs());
                let (a, b) = (far(a), far(b));
                a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
            })
            .unwrap_or((0.0, 1.0, 0.0))
    };
    let cost = |bpm: f64| -> f32 {
        (0..own.len())
            .map(|song| {
                let most = MOST * needs[song][0].max(needs[song][1]);
                let (hurts, _, off) = seat(bpm, song);
                if together {
                    let is_lost = most > 0.0 && off.abs() > WIDE_ROOM - 0.004;
                    hurts + if is_lost { 50.0 } else { 0.0 }
                } else {
                    hurts.min(most)
                }
            })
            .sum()
    };
    let best = |from: f64, to: f64, more: &dyn Fn(f64) -> f32| -> f64 {
        let steps = ((to / from).ln() / 0.004).ceil().max(1.0) as usize;
        (0..=steps)
            .map(|n| from * (to / from).powf(n as f64 / steps as f64))
            .map(|bpm| (cost(bpm) + more(bpm), bpm))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(120.0, |x| x.1)
    };
    let mut bpm = best(62.0, 182.0, &|_| 0.0);
    if let Some((goal, room)) = wanted {
        let pull = |bpm: f64| 40.0 * (bpm / goal).ln().abs() as f32;
        bpm = best(bpm * (-room).exp(), bpm * room.exp(), &pull);
    }
    // What is hardly changed is better not changed at all, and music before voices.
    let part = |song: usize| needs[song][0] + 0.5 * needs[song][1];
    let near = (0..own.len())
        .filter(|song| part(*song) > 0.0)
        .map(|song| (seat(bpm, song), song))
        .filter(|(seat, _)| seat.2.abs() < 0.022)
        .max_by(|a, b| part(a.1).total_cmp(&part(b.1)));
    if let Some(((_, times, _), song)) = near {
        let exact = own[song] * f64::from(times);
        // Not if that is where another one cannot follow.
        if !together || cost(exact) < cost(bpm) + 25.0 {
            bpm = exact;
        }
    }
    (bpm, (0..own.len()).map(|song| seat(bpm, song).1).collect())
}

fn orders(count: usize) -> Vec<Vec<usize>> {
    let mut all = vec![Vec::new()];
    for _ in 0..count {
        all = all
            .into_iter()
            .flat_map(|order: Vec<usize>| {
                let left = (0..count).filter(|song| !order.contains(song));
                left.map(|song| [&order[..], &[song]].concat())
                    .collect::<Vec<_>>()
            })
            .collect();
    }
    all
}

/// Who sings over whom, before anybody has thought about tempo.
#[derive(Clone, Debug, PartialEq)]
struct Pairs(Vec<(Option<usize>, usize)>);

/// `tones` are the songs that have anything to sing over, even if it is only a piano.
fn pairs(
    order: &[usize],
    voices: Voices,
    taste: &Taste,
    sings: &[bool],
    plays: &[bool],
    tones: &[bool],
) -> Pairs {
    let someone = sings.iter().any(|x| *x);
    // Where nobody sings, an instrument carries the melody.
    let singers: Vec<usize> = order
        .iter()
        .copied()
        .filter(|song| !someone || sings[*song])
        .collect();
    if taste.preset == Preset::Medley {
        let own = order
            .iter()
            .map(|song| (sings[*song].then_some(*song), *song));
        return Pairs(own.collect());
    }
    let band = |singer: usize, at: usize| -> usize {
        let place = order.iter().position(|song| *song == singer).unwrap_or(0);
        let others: Vec<usize> = (1..order.len())
            .map(|n| order[(place + n) % order.len()])
            .collect();
        // Another song without drums or a bass still has chords, and can borrow the rest. A song
        // over itself is the very last resort.
        let mut good: Vec<usize> = others.iter().copied().filter(|song| plays[*song]).collect();
        if good.is_empty() {
            good.extend(others.iter().copied().filter(|song| tones[*song]));
        }
        match good.is_empty() {
            false => good[at % good.len()],
            true if tones[singer] => singer,
            true => others[at % others.len()],
        }
    };
    let mut list: Vec<(Option<usize>, usize)> = match voices {
        Voices::One => {
            let singer = singers[0];
            (0..order.len().max(3) - 1)
                .map(|n| (Some(singer), band(singer, n)))
                .collect()
        }
        _ => {
            let count = singers.len().max(2);
            (0..count)
                .map(|n| {
                    let singer = singers[n % singers.len()];
                    (Some(singer), band(singer, n / singers.len()))
                })
                .collect()
        }
    };
    // Nobody is forgotten only because others play better.
    for song in order.iter().copied().filter(|song| tones[*song]) {
        let singer = singers[list.len() % singers.len()];
        let is_in = |pair: &(Option<usize>, usize)| pair.0 == Some(song) || pair.1 == song;
        if !list.iter().any(is_in) && singer != song {
            list.push((Some(singer), song));
        }
    }
    // Whoever has nothing to sing over but itself does so only if the others would be lost.
    let mixed: Vec<_> = list
        .iter()
        .copied()
        .filter(|(voice, music)| *voice != Some(*music))
        .collect();
    let lead = taste.lead.filter(|song| sings[*song]);
    let begins = mixed.first().and_then(|pair| pair.0);
    if !mixed.is_empty() && (lead.is_none() || begins == lead) {
        list = mixed;
    }
    Pairs(list)
}

/// Every sensible cast, the most promising one first.
pub fn casts(stage: &mut Stage, taste: &Taste) -> Vec<Cast> {
    let count = stage.sources.len();
    let first: Vec<usize> = (0..count).map(|song| stage.player(song, 1.0)).collect();
    let own: Vec<f64> = first.iter().map(|at| stage.players[*at].bpm).collect();
    let plays: Vec<bool> = first.iter().map(|at| stage.players[*at].plays).collect();
    let tones: Vec<bool> = first
        .iter()
        .map(|at| stage.players[*at].has_tones())
        .collect();
    let sings: Vec<bool> = (0..count).map(|song| stage.sings(song)).collect();
    let lead = taste.lead.filter(|song| sings[*song]);

    let several = sings.iter().filter(|x| **x).count() > 1;
    let wanted: Vec<Voices> = match taste.voices {
        None if taste.is_woven() && several => vec![Voices::Turns],
        Some(Voices::None) | None => vec![Voices::Turns, Voices::One],
        Some(voices) => vec![voices],
    };
    let mut lists: Vec<Pairs> = Vec::new();
    for order in orders(count) {
        for voices in &wanted {
            let list = pairs(&order, *voices, taste, &sings, &plays, &tones);
            let begins = list.0.first().and_then(|pair| pair.0);
            let is_fine = lead.is_none() || begins == lead;
            if is_fine && !lists.contains(&list) {
                lists.push(list);
            }
        }
    }

    let goal = match (taste.tempo, taste.preset) {
        (Some(Speed::Slow), _) => Some((84.0, 0.10)),
        (Some(Speed::Middle), _) => Some((110.0, 0.10)),
        (Some(Speed::Fast), _) => Some((140.0, 0.10)),
        (None, Preset::Chill) => Some((84.0, 0.09)),
        _ => None,
    };
    let mut casts: Vec<Cast> = Vec::new();
    for Pairs(list) in lists {
        // Songs that each keep their own tempo are never heard together.
        let ways: &[bool] = if taste.preset != Preset::Medley {
            &[false]
        } else {
            &[false, true]
        };
        for changes in ways.iter().copied() {
            if let Some(cast) = seat(stage, taste, &list, &own, &plays, goal, changes) {
                let same = |other: &Cast| {
                    other.scenes == cast.scenes
                        && other.bridges == cast.bridges
                        && other.acts == cast.acts
                };
                if !casts.iter().any(same) {
                    casts.push(cast);
                }
            }
        }
    }
    casts.sort_by(|a, b| b.score.total_cmp(&a.score));
    casts
}

/// Finds the tempos for a list of pairs, and gives other parts to songs that cannot keep up.
fn seat(
    stage: &mut Stage,
    taste: &Taste,
    list: &[(Option<usize>, usize)],
    own: &[f64],
    plays: &[bool],
    goal: Option<(f64, f64)>,
    changes: bool,
) -> Option<Cast> {
    let count = own.len();
    let is_medley = taste.preset == Preset::Medley;
    let wide = !is_medley;
    let tones: Vec<bool> = (0..count)
        .map(|song| {
            stage
                .players
                .iter()
                .any(|x| x.song == song && x.has_tones())
        })
        .collect();
    let drums: Vec<bool> = (0..count)
        .map(|song| {
            stage
                .players
                .iter()
                .any(|x| x.song == song && x.offers[DRUMS])
        })
        .collect();
    let needs = |list: &[(Option<usize>, usize)]| -> Needs {
        let mut needs = vec![[0.0f32; 2]; count];
        for (voice, music) in list {
            needs[*music][0] = 1.0;
            if let Some(voice) = voice {
                // The melody of an instrument is as delicate as any other music.
                let part = usize::from(stage.sings(*voice));
                needs[*voice][part] = needs[*voice][part].max(1.0);
            }
        }
        if let Some(beat) = taste.beat {
            needs[beat][0] = needs[beat][0].max(0.8);
        }
        needs
    };
    let mut tempos: Vec<(f64, Vec<f32>)> = Vec::new();
    if changes {
        let mut alone: Vec<usize> = Vec::new();
        for pair in list {
            let found = tempo(own, &needs(&[*pair]), goal, false);
            let off = |song: usize| (found.0 / (own[song] * f64::from(found.1[song]))).ln() as f32;
            let keeps_up = |song: usize, sings: bool| {
                let seat = Seat {
                    player: song,
                    off: off(song),
                    wide,
                };
                if sings {
                    seat.can_sing()
                } else {
                    seat.can_play()
                }
            };
            let (voice, music) = (pair.0.unwrap_or(pair.1), pair.1);
            if keeps_up(voice, stage.sings(voice)) && keeps_up(music, false) {
                tempos.push(found);
                continue;
            }
            // Too far apart to be heard at once, so both get their own time.
            let next = if alone.contains(&voice) { music } else { voice };
            alone.push(next);
            tempos.push(tempo(own, &needs(&[(Some(next), next)]), goal, false));
        }
    } else {
        tempos.push(tempo(own, &needs(list), goal, wide));
    }
    let mut acts: Vec<Act> = Vec::new();
    let mut act_of: Vec<usize> = Vec::new();
    for (bpm, times) in tempos {
        // Nobody needs a tempo that is almost the one before.
        if let Some(last) = acts.last().filter(|act| (act.bpm / bpm).ln().abs() < 0.035) {
            if last
                .seats
                .iter()
                .zip(&times)
                .all(|(seat, times)| stage.players[seat.player].view.times == *times)
            {
                act_of.push(acts.len() - 1);
                continue;
            }
        }
        let seats = (0..count)
            .map(|song| {
                let player = stage.player(song, times[song]);
                let off = (bpm / stage.players[player].bpm).ln() as f32;
                Seat { player, off, wide }
            })
            .collect();
        acts.push(Act { bpm, seats });
        act_of.push(acts.len() - 1);
    }
    if changes && acts.len() < 2 {
        return None;
    }

    let mut scenes: Vec<Scene> = Vec::new();
    for (n, (voice, music)) in list.iter().enumerate() {
        let act = if changes { act_of[n] } else { 0 };
        let seats = &acts[act].seats;
        let keeps_up = |song: usize| {
            if stage.sings(song) {
                seats[song].can_sing()
            } else {
                seats[song].can_play()
            }
        };
        let carries = |song: usize| plays[song] && seats[song].can_play();
        let mut voice = voice.filter(|song| keeps_up(*song));
        let mut music = *music;
        if !seats[music].can_play() {
            let others = || (0..count).filter(|song| Some(*song) != voice && !is_medley);
            let helps = |song: &usize| tones[*song] && seats[*song].can_play();
            // Whoever sings can also play for itself, if nobody else can.
            music = others()
                .find(|song| carries(*song))
                .or_else(|| others().find(helps))
                .or_else(|| voice.filter(|song| carries(*song)))
                .or_else(|| (0..count).find(|song| carries(*song)))
                .or_else(|| (0..count).find(|song| seats[*song].can_play()))?;
        }
        if voice.is_none() && !is_medley {
            let free = |song: &usize| keeps_up(*song) && Some(*song) != taste.lead;
            let singers = || (0..count).filter(|song| stage.sings(*song)).filter(free);
            let singer = singers().find(|song| *song != music);
            voice = singer
                .or_else(|| (0..count).find(|song| *song != music && keeps_up(*song)))
                .or_else(|| singers().next());
        }
        let beat = taste.beat.filter(|song| seats[*song].can_play());
        // Chords without a beat get one from whoever sings, or from anybody else.
        let lent = || {
            let has = |song: &usize| drums[*song] && seats[*song].can_play();
            Some(music)
                .filter(has)
                .or_else(|| voice.filter(has))
                .or_else(|| (0..count).find(has))
        };
        scenes.push(Scene {
            act,
            voice,
            music,
            drums: beat.or_else(lent).unwrap_or(music),
        });
    }
    if taste.voices == Some(Voices::One) || taste.lead.is_some() && list.len() == 1 {
        let first = scenes.first().and_then(|scene| scene.voice);
        scenes.retain(|scene| scene.voice == first);
    }

    // In a medley, whoever goes may sing on while the next one comes in.
    let mut bridges = Vec::new();
    if is_medley {
        for pair in scenes.windows(2) {
            let (last, next) = (pair[0], pair[1]);
            let singer = last
                .voice
                .filter(|song| stage.sings(*song) && acts[next.act].seats[*song].can_sing());
            bridges.push(Scene {
                act: next.act,
                voice: singer,
                ..next
            });
        }
    }

    let all = || scenes.iter().chain(&bridges);
    let mut used = vec![false; count];
    for scene in all() {
        for song in [scene.music, scene.drums].into_iter().chain(scene.voice) {
            used[song] = true;
        }
    }
    // With three songs, one can lend its drums to the other two.
    if taste.beat.is_none() && !is_medley {
        for (n, scene) in scenes.iter_mut().enumerate() {
            // Drums can be cut into beats, so they get along with any tempo.
            let mut free: Vec<usize> = (0..count)
                .filter(|song| Some(*song) != scene.voice && *song != scene.music)
                .filter(|song| drums[*song])
                .collect();
            free.sort_by_key(|song| used[*song]);
            let chance = 0.25 + 0.4 * taste.chaos;
            let wants = |song: usize| {
                !used[song] || share(&[taste.seed, 31, n as u64, song as u64]) < chance
            };
            if let Some(song) = free.first().copied().filter(|song| wants(*song)) {
                scene.drums = song;
                used[song] = true;
            }
        }
    }
    let alone = matches!(taste.voices, Some(Voices::One | Voices::None));
    let pieces: Vec<usize> = (0..count)
        .filter(|song| !alone && !used[*song] && stage.sings(*song))
        .collect();

    let mut cast = Cast {
        acts,
        scenes,
        bridges,
        shifts: vec![0; count],
        pieces,
        score: 0.0,
    };
    tune(stage, taste, &mut cast, &used);

    let score = |scene: &Scene| -> f32 {
        let seats = &cast.acts[scene.act].seats;
        let sings = |song: usize| stage.sings(song);
        let mut score = match scene.voice {
            Some(song) => {
                let pair = (seats[song].player, seats[scene.music].player);
                let by = cast.shifts[song] - cast.shifts[scene.music];
                let harmony = stage
                    .table
                    .get(&pair)
                    .map_or(0.5, |values| values[(by + MOST_SHIFT) as usize]);
                // A song over itself is no mashup.
                let own = if song == scene.music && !is_medley {
                    0.25
                } else {
                    0.0
                };
                harmony - own - 0.12 * strain(seats[song].off, sings(song))
            }
            None => 0.35,
        };
        score -= 0.10 * strain(seats[scene.music].off, false);
        if scene.drums != scene.music {
            score -= 0.05 * strain(seats[scene.drums].off, false);
        }
        if !plays[scene.music] {
            score -= 0.1;
        }
        score
    };
    let mean = cast.scenes.iter().map(score).sum::<f32>() / cast.scenes.len().max(1) as f32;
    let missing = used.iter().filter(|used| !**used).count() as f32;
    let singers = |cast: &Cast| {
        let mut singers: Vec<usize> = cast.scenes.iter().filter_map(|scene| scene.voice).collect();
        singers.sort_unstable();
        singers.dedup();
        singers.len()
    };
    let both = singers(&cast).min(3) as f32 * 0.04;
    let turns = cast.acts.windows(2).map(|pair| {
        // To slow down takes the wind out of everything.
        let step = (pair[1].bpm / pair[0].bpm).ln() as f32;
        let down = if step < 0.0 { 0.03 } else { 0.0 };
        down + if is_medley { step.abs() * 0.15 } else { 0.04 }
    });
    let turns = turns.sum::<f32>();
    let begins = cast.scenes.first().and_then(|scene| scene.voice);
    let luck = share(&[taste.seed, 7, begins.map_or(9, |song| song as u64)]) * 0.07;
    cast.score = mean + both + luck - turns - 0.16 * missing;
    Some(cast)
}

/// Moves the songs up or down until they go together, by as little as possible.
fn tune(stage: &mut Stage, taste: &Taste, cast: &mut Cast, used: &[bool]) {
    let most = 2 + (taste.chaos * 3.0).round() as i32;
    let mut ties: Vec<(usize, usize, [f32; SHIFTS])> = Vec::new();
    for scene in cast.scenes.iter().chain(&cast.bridges) {
        let Some(voice) = scene.voice else { continue };
        let seats = &cast.acts[scene.act].seats;
        let values = stage.meet(seats[voice].player, seats[scene.music].player);
        // The voice may take its own chords along, over the drums of the other one.
        stage.meet(seats[voice].player, seats[voice].player);
        ties.push((voice, scene.music, values));
    }
    ties.retain(|(voice, music, _)| voice != music);
    let count = used.len();
    let keys: Vec<_> = stage.sources.iter().map(|source| source.song.key).collect();
    let sure: Vec<f32> = stage
        .sources
        .iter()
        .map(|source| source.song.key_sure.clamp(0.0, 1.0))
        .collect();
    let weight = 1.0 / ties.len().max(1) as f32;
    let mut shifts = vec![0; count];
    let mut best = (f32::MIN, shifts.clone());
    'all: loop {
        let mut score = 0.0;
        for (voice, music, values) in &ties {
            let by: i32 = shifts[*voice] - shifts[*music];
            if by.abs() > MOST_SHIFT {
                score = f32::MIN;
                break;
            }
            score += weight * values[(by + MOST_SHIFT) as usize];
            if let (Some(a), Some(b)) = (keys[*voice], keys[*music]) {
                let apart = a
                    .shifted(shifts[*voice])
                    .distance(b.shifted(shifts[*music]));
                score +=
                    weight * 0.08 * sure[*voice].min(sure[*music]) * (1.0 - apart / 2.0).max(0.0);
            }
        }
        // One scene leads into the next, so their music should be related.
        for pair in cast.scenes.windows(2) {
            let (a, b) = (pair[0].music, pair[1].music);
            if let (Some(x), Some(y)) = (keys[a], keys[b]) {
                let apart = x.shifted(shifts[a]).distance(y.shifted(shifts[b]));
                score += 0.03 * sure[a].min(sure[b]) * (1.0 - apart / 2.0).max(0.0);
            }
        }
        for song in (0..count).filter(|song| used[*song]) {
            score -= 0.8 * shift_cost(shifts[song], stage.sings(song));
        }
        if score > best.0 {
            best = (score, shifts.clone());
        }
        // The next combination, like the wheels of a counter.
        for song in 0..count {
            if used[song] && shifts[song] != -most {
                // 0, 1, -1, 2, -2 and so on.
                shifts[song] = if shifts[song] > 0 {
                    -shifts[song]
                } else {
                    1 - shifts[song]
                };
                continue 'all;
            }
            shifts[song] = 0;
        }
        break;
    }
    cast.shifts = best.1;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn both(bpm: [f64; 2], needs: [[f32; 2]; 2]) -> (f64, [f32; 2]) {
        let (tempo, times) = tempo(&bpm, &needs, None, false);
        let off = [0, 1].map(|n| (tempo / (bpm[n] * f64::from(times[n]))).ln() as f32);
        (tempo, off)
    }

    #[test]
    fn tempos_meet_where_it_hurts_least() {
        let over = [[0.0, 1.0], [1.0, 0.0]];
        let swap = [[1.0, 1.0], [1.0, 1.0]];
        // Close ones leave the music as it is.
        assert!((both([126.0, 128.0], over).0 - 128.0).abs() < 0.01);
        // One counts twice as fast.
        assert!((both([70.0, 140.0], over).0 - 140.0).abs() < 0.01);
        // Both give in, the voice more than the music.
        let (bpm, off) = both([100.0, 112.0], over);
        assert!((100.0..112.0).contains(&bpm) && off[0].abs() > off[1].abs());
        // Never both of them strained: one of two that are too far apart stays as it is.
        for (a, b) in [(90.0, 128.0), (90.0, 124.0), (100.0, 140.0)] {
            for needs in [over, swap] {
                let (bpm, off) = both([a, b], needs);
                assert!(
                    off[0].abs().min(off[1].abs()) < 0.03,
                    "{a} {b}: {bpm} {off:?}"
                );
            }
        }
    }

    #[test]
    fn any_two_songs_can_meet() {
        for a in (60..180).step_by(3) {
            for b in (60..180).step_by(3) {
                let own = [f64::from(a), f64::from(b)];
                for goal in [None, Some((84.0, 0.1)), Some((140.0, 0.1))] {
                    let (bpm, times) = tempo(&own, &[[1.0, 1.0]; 2], goal, true);
                    for (own, times) in own.iter().zip(times) {
                        let off = (bpm / (own * f64::from(times))).ln() as f32;
                        assert!(off.abs() <= WIDE_ROOM, "{a} {b} {goal:?}: {bpm} {off}");
                    }
                }
            }
        }
    }

    #[test]
    fn there_are_as_many_orders_as_there_should_be() {
        assert_eq!(orders(4).len(), 24);
        assert!(orders(3).contains(&vec![2, 0, 1]));
    }
}
