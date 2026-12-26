//! Starter sounds, synthesised from scratch when the app first runs.

mod cartoon;
mod drums;
mod loudness;
mod music;
mod scenes;
mod track;

/// An original sound that ships with the app: no samples, no third-party audio.
pub struct StarterSound {
    pub id: &'static str,
    pub name: &'static str,
    pub emoji: &'static str,
    pub category: &'static str,
    /// Renders the sound in mono at the given sample rate.
    pub render: fn(sample_rate: f32) -> Vec<f32>,
}

const fn sound(
    id: &'static str,
    name: &'static str,
    emoji: &'static str,
    category: &'static str,
    render: fn(f32) -> Vec<f32>,
) -> StarterSound {
    StarterSound { id, name, emoji, category, render }
}

static SOUNDS: &[StarterSound] = &[
    sound("air-horn", "Air horn", "📯", "Reactions", music::air_horn),
    sound("bonk", "Bonk", "🔨", "Cartoon", cartoon::bonk),
    sound("boing", "Boing", "🐸", "Cartoon", cartoon::boing),
    sound("sad-trombone", "Sad trombone", "🎺", "Reactions", music::sad_trombone),
    sound("rimshot", "Ba-dum-tss", "🥁", "Drums", drums::rimshot),
    sound("drum-roll", "Drum roll", "🪘", "Drums", drums::drum_roll),
    sound("crickets", "Crickets", "🦗", "Reactions", scenes::crickets),
    sound("dramatic-sting", "Dun dun duuun", "😱", "Suspense", music::dramatic_sting),
    sound("level-up", "Level up", "⭐", "Games", music::level_up),
    sound("wrong", "Wrong answer", "❌", "Games", music::wrong_buzzer),
    sound("ding", "Ding", "🔔", "Games", music::ding),
    sound("record-scratch", "Record scratch", "💿", "Reactions", cartoon::record_scratch),
    sound("heartbeat", "Heartbeat", "💓", "Suspense", scenes::heartbeat),
    sound("laser", "Laser", "🔫", "Games", cartoon::laser),
    sound("slide-whistle", "Slide whistle fall", "🛝", "Cartoon", cartoon::slide_whistle),
    sound("applause", "Applause", "👏", "Reactions", scenes::applause),
    sound("whoopee-cushion", "Whoopee cushion", "💨", "Cartoon", cartoon::whoopee_cushion),
    sound("deep-boom", "Deep boom", "💥", "Suspense", drums::deep_boom),
];

pub fn starter_sounds() -> &'static [StarterSound] {
    SOUNDS
}
