/// An original sound that ships with the app, synthesised on demand.
pub struct StarterSound {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    /// Renders the sound in mono at the given sample rate.
    pub render: fn(sample_rate: f32) -> Vec<f32>,
}

pub fn starter_sounds() -> &'static [StarterSound] {
    &[]
}
