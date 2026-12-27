use std::cell::{Cell, RefCell};
use std::rc::Rc;

use liberty_graphics::RenderPipeline;

use super::{FxEasing, FxKeys, IFxCardCurve, IFxTimedKey};

struct Key<TCurve> {
    time: f32,
    curve: Rc<TCurve>,
}

impl<TCurve> IFxTimedKey for Key<TCurve> {
    fn time(&self) -> f32 {
        self.time
    }
}

pub(crate) struct FxCurveRamp<TCurve> {
    keys: RefCell<Vec<Key<TCurve>>>,
    easing: Cell<FxEasing>,
    /** Where the ramp is on the graphics card, once it was needed there. */
    card_place: Cell<Option<u32>>,
}

impl<TCurve> FxCurveRamp<TCurve> {
    pub fn new() -> FxCurveRamp<TCurve> {
        FxCurveRamp {
            keys: RefCell::new(Vec::new()),
            easing: Cell::new(FxEasing::Smooth),
            card_place: Cell::new(None),
        }
    }

    pub fn set_easing(&self, value: FxEasing) {
        self.easing.set(value);
        self.card_place.set(None);
    }

    pub fn key_count(&self) -> i32 {
        self.keys.borrow().len() as i32
    }

    pub fn clear(&self) {
        self.keys.borrow_mut().clear();
        self.card_place.set(None);
    }

    pub fn add_key(&self, parameter: f32, curve: Rc<TCurve>) {
        self.card_place.set(None);
        FxKeys::insert(
            &mut self.keys.borrow_mut(),
            Key {
                time: parameter,
                curve,
            },
        );
    }

    pub fn get_key_curve(&self, index: i32) -> Rc<TCurve> {
        self.keys.borrow()[index as usize].curve.clone()
    }

    pub(crate) fn find(&self, parameter: f32) -> (bool, i32) {
        let keys = self.keys.borrow();
        let last = keys.len() as i32 - 1;
        if parameter <= keys[0].time || last == 0 {
            return (false, 0);
        }
        if parameter >= keys[last as usize].time {
            return (false, last);
        }
        let mut index = 0;
        while index < last {
            if parameter < keys[index as usize + 1].time {
                break;
            }
            index += 1;
        }
        (self.easing.get() != FxEasing::Step, index)
    }

    pub(crate) fn ease(&self, fraction: f32, lower_sample: f32, upper_sample: f32) -> f32 {
        match self.easing.get() {
            FxEasing::EaseIn => return fraction * fraction,
            FxEasing::EaseOut => return 1.0 - (1.0 - fraction) * (1.0 - fraction),
            FxEasing::Smooth => return fraction * ((3.0 - (fraction + fraction)) * fraction),
            FxEasing::InRising => {
                return if upper_sample < lower_sample {
                    fraction * fraction
                } else {
                    1.0 - (1.0 - fraction) * (1.0 - fraction)
                };
            }
            FxEasing::InFalling => {
                return if lower_sample < upper_sample {
                    fraction * fraction
                } else {
                    1.0 - (1.0 - fraction) * (1.0 - fraction)
                };
            }
            _ => {}
        }
        fraction
    }

    pub(crate) fn weight(
        &self,
        lower: i32,
        parameter: f32,
        lower_sample: f32,
        upper_sample: f32,
    ) -> f32 {
        let (lower_time, upper_time) = {
            let keys = self.keys.borrow();
            (keys[lower as usize].time, keys[lower as usize + 1].time)
        };
        self.ease(
            (parameter - lower_time) / (upper_time - lower_time),
            lower_sample,
            upper_sample,
        )
    }
}

impl<TCurve: IFxCardCurve> FxCurveRamp<TCurve> {
    /** Where the ramp is on the graphics card. It is put there when it is first asked for. */
    pub fn card_place(&self, pipeline: &mut RenderPipeline) -> u32 {
        if let Some(place) = self.card_place.get() {
            return place;
        }
        let keys = self.keys.borrow();
        let mut words = vec![self.easing.get().0, keys.len() as u32];
        for key in keys.iter() {
            let curve = pipeline.add_particle_curve(key.curve.card_words());
            words.extend([key.time.to_bits(), curve]);
        }
        let place = pipeline.add_particle_curve(words);
        self.card_place.set(Some(place));
        place
    }
}
