use super::key::{Combo, Key, Mods};
use std::collections::HashMap;

/// Which bindings a key press sets off.
pub struct Matcher<A> {
    bindings: HashMap<Key, Vec<(Mods, Vec<A>)>>,
}

impl<A> Default for Matcher<A> {
    fn default() -> Self {
        Self {
            bindings: HashMap::new(),
        }
    }
}

impl<A> Matcher<A> {
    pub fn bind(&mut self, combo: Combo, action: A) {
        let bindings = self.bindings.entry(combo.key).or_default();
        match bindings.iter_mut().find(|(mods, _)| *mods == combo.mods) {
            Some((_, actions)) => actions.push(action),
            None => bindings.push((combo.mods, vec![action])),
        }
    }

    pub fn combos(&self) -> impl Iterator<Item = Combo> + '_ {
        self.bindings.iter().flat_map(|(key, bindings)| {
            bindings.iter().map(|(mods, _)| Combo {
                mods: *mods,
                key: *key,
            })
        })
    }

    /// Every binding of `key` whose modifiers are held. Players hold Shift or Ctrl all the time,
    /// so extra ones do not matter, unless they make up a more specific binding.
    pub fn matching(&self, key: Key, held: Mods) -> Vec<(Combo, &[A])> {
        let Some(bindings) = self.bindings.get(&key) else {
            return Vec::new();
        };
        let fits = |mods: &Mods| held.contains(*mods);
        bindings
            .iter()
            .filter(|(mods, _)| {
                let outdone = bindings
                    .iter()
                    .any(|(other, _)| other != mods && other.contains(*mods) && fits(other));
                fits(mods) && !outdone
            })
            .map(|(mods, actions)| (Combo { mods: *mods, key }, actions.as_slice()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matcher(bindings: &[(&str, u32)]) -> Matcher<u32> {
        let mut matcher = Matcher::default();
        for (combo, action) in bindings {
            matcher.bind(Combo::parse(combo).unwrap(), *action);
        }
        matcher
    }

    fn press(matcher: &Matcher<u32>, combo: &str) -> Vec<u32> {
        let combo = Combo::parse(combo).unwrap();
        let mut fired: Vec<u32> = matcher
            .matching(combo.key, combo.mods)
            .iter()
            .flat_map(|(_, actions)| actions.iter().copied())
            .collect();
        fired.sort();
        fired
    }

    #[test]
    fn all_modifiers_are_needed_and_extra_ones_ignored() {
        let matcher = matcher(&[("KeyA", 1), ("Ctrl+KeyB", 2)]);
        assert_eq!(press(&matcher, "KeyA"), [1]);
        assert_eq!(press(&matcher, "Shift+KeyA"), [1]);
        assert!(press(&matcher, "KeyB").is_empty());
        assert_eq!(press(&matcher, "Ctrl+Shift+KeyB"), [2]);
        assert!(press(&matcher, "KeyC").is_empty());
    }

    #[test]
    fn the_most_specific_binding_wins() {
        let matcher = matcher(&[("KeyA", 1), ("Ctrl+KeyA", 2), ("Ctrl+Shift+KeyA", 3)]);
        assert_eq!(press(&matcher, "Alt+KeyA"), [1]);
        assert_eq!(press(&matcher, "Ctrl+Alt+KeyA"), [2]);
        assert_eq!(press(&matcher, "Ctrl+Shift+KeyA"), [3]);
    }

    #[test]
    fn equally_specific_bindings_all_fire() {
        let matcher = matcher(&[("Ctrl+KeyA", 1), ("Shift+KeyA", 2)]);
        assert_eq!(press(&matcher, "Ctrl+Shift+KeyA"), [1, 2]);
    }

    #[test]
    fn one_key_can_hold_several_actions() {
        let matcher = matcher(&[("Mouse4", 1), ("Mouse4", 2)]);
        assert_eq!(press(&matcher, "Mouse4"), [1, 2]);
        assert_eq!(matcher.combos().count(), 1);
    }
}
