//! Descriptions of effects and their parameters, used by the app to draw controls.

use serde::Serialize;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Scale {
    Linear,
    Log,
}

#[derive(Serialize, Clone, Copy, Debug)]
pub struct ParamSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub step: f32,
    pub unit: &'static str,
    pub scale: Scale,
    /// When not empty, the value is an index into this list.
    pub choices: &'static [&'static str],
}

#[derive(Serialize, Clone, Copy, Debug)]
pub struct EffectSpec {
    pub kind: &'static str,
    pub name: &'static str,
    /// One short plain sentence.
    pub about: &'static str,
    pub group: &'static str,
    pub params: &'static [ParamSpec],
}

impl ParamSpec {
    pub(crate) const fn new(
        id: &'static str,
        name: &'static str,
        range: (f32, f32),
        default: f32,
        step: f32,
        unit: &'static str,
    ) -> Self {
        Self {
            id,
            name,
            min: range.0,
            max: range.1,
            default,
            step,
            unit,
            scale: Scale::Linear,
            choices: &[],
        }
    }

    pub(crate) const fn log(mut self) -> Self {
        self.scale = Scale::Log;
        self
    }

    pub(crate) const fn percent(id: &'static str, name: &'static str, default: f32) -> Self {
        Self::new(id, name, (0.0, 100.0), default, 1.0, "%")
    }

    pub(crate) const fn choice(
        id: &'static str,
        name: &'static str,
        choices: &'static [&'static str],
        default: f32,
    ) -> Self {
        let mut spec = Self::new(id, name, (0.0, choices.len() as f32 - 1.0), default, 1.0, "");
        spec.choices = choices;
        spec
    }

    pub(crate) fn is_choice(&self) -> bool {
        !self.choices.is_empty()
    }

    /// Limits a value to the range; choices are rounded and anything not finite becomes the default.
    pub(crate) fn sanitize(&self, value: f32) -> f32 {
        if !value.is_finite() {
            return self.default;
        }
        let value = value.clamp(self.min, self.max);
        if self.is_choice() {
            value.round()
        } else {
            value
        }
    }
}
