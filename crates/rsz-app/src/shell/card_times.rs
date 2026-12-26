// SPDX-License-Identifier: MPL-2.0
//! How long the card works on the pictures, for whoever measures.

/// The times of the card in some frames.
#[derive(Default)]
pub(super) struct CardTimes {
    whole: Vec<f32>,
    passes: std::collections::BTreeMap<&'static str, Vec<f32>>,
}

impl CardTimes {
    pub fn add(&mut self, times: Option<&rsz_render::Times>) {
        let Some(times) = times else { return };
        self.whole.push(times.whole);
        for pass in &times.passes {
            self.passes.entry(pass.name).or_default().push(pass.milliseconds);
        }
    }

    /// The middle one of the whole frames, and of each pass, the longest first.
    fn medians(&mut self) -> (f32, Vec<(&'static str, f32)>) {
        let count = self.whole.len();
        let middle = |times: &mut Vec<f32>| {
            // a pass which isn't in every frame took no time in the others
            times.resize(times.len().max(count), 0.0);
            times.sort_by(f32::total_cmp);
            times.get(times.len() / 2).copied().unwrap_or_default()
        };
        let whole = middle(&mut self.whole);
        let mut passes: Vec<_> = self
            .passes
            .iter_mut()
            .map(|(name, times)| (*name, middle(times)))
            .collect();
        passes.sort_by(|a, b| b.1.total_cmp(&a.1));
        (whole, passes)
    }

    /// The middle one of the whole frames, and a line with the passes which take long enough to matter.
    pub fn tell(&mut self) -> (f32, String) {
        let (whole, passes) = self.medians();
        let passes = passes.iter().filter(|(_, time)| *time >= 0.02);
        let passes: Vec<String> = passes.map(|(name, time)| format!("{name} {time:.2}")).collect();
        (whole, passes.join(", "))
    }
}
