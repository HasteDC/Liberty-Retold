use std::collections::HashMap;

/** The ramps and curves of all effects in one list of numbers, each only once. The first number belongs to none. */
#[derive(Default)]
pub(crate) struct ParticleCurves {
    words: Vec<u32>,
    known: HashMap<Vec<u32>, u32>,
}

impl ParticleCurves {
    /** Adds a ramp or a curve and returns where it is. */
    pub fn add(&mut self, words: Vec<u32>) -> u32 {
        if self.words.is_empty() {
            self.words.push(0);
        }
        *self.known.entry(words).or_insert_with_key(|words| {
            let place = self.words.len() as u32;
            self.words.extend_from_slice(words);
            place
        })
    }

    pub fn words(&self) -> &[u32] {
        &self.words
    }
}

#[cfg(test)]
mod tests {
    use super::ParticleCurves;

    #[test]
    fn equal_curves_share_their_place() {
        let mut curves = ParticleCurves::default();
        let first = curves.add(vec![4, 1, 0, 7]);
        let second = curves.add(vec![0, 1, 0, 7]);
        assert_eq!(first, 1);
        assert_eq!(second, 5);
        assert_eq!(curves.add(vec![4, 1, 0, 7]), first);
        assert_eq!(curves.words(), [0, 4, 1, 0, 7, 0, 1, 0, 7]);
    }
}
