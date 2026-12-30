//! Colour that has been painted onto a mesh by hand. It lies on the points, over the colour of
//! whatever material the faces have; between the points one colour goes over into the other.

use std::sync::LazyLock;

/// Red, green and blue as a screen shows them, and how much they cover of what is below: 0 is
/// nothing, 255 all of it.
pub type Coat = [u8; 4];

/// Nothing has been painted there.
pub(crate) const BARE: Coat = [0; 4];

/// How much light the colours are, from 0 to 1. Rounded, for the last digits depend on the
/// computer.
struct Lights {
    of: [f64; 256],
    /// Up to here the light belongs to this one and not to the next.
    ends: [f64; 255],
}

static LIGHTS: LazyLock<Lights> = LazyLock::new(|| {
    let rounded = |shown: f64| (light_of(shown / 255.0) * 1e9).round() / 1e9;
    Lights {
        of: std::array::from_fn(|value| rounded(value as f64)),
        ends: std::array::from_fn(|value| rounded(value as f64 + 0.5)),
    }
});

/// From what a screen shows, both from 0 to 1.
pub(crate) fn light_of(shown: f64) -> f64 {
    match shown <= 0.04045 {
        true => shown / 12.92,
        false => ((shown + 0.055) / 1.055).powf(2.4),
    }
}

fn shown_by(light: f64) -> u8 {
    // Never more than 255 of them.
    LIGHTS.ends.partition_point(|&end| end < light) as u8
}

/// Several coats, each as heavy as it counts. Light is what adds up, and what covers nothing
/// has no colour to add.
#[derive(Clone, Copy, Default)]
struct Mix {
    light: [f64; 3],
    cover: f64,
    weight: f64,
}

impl Mix {
    fn add(&mut self, [red, green, blue, cover]: Coat, weight: f64) {
        let cover = f64::from(cover) / 255.0 * weight;
        for (sum, value) in self.light.iter_mut().zip([red, green, blue]) {
            *sum += LIGHTS.of[usize::from(value)] * cover;
        }
        self.cover += cover;
        self.weight += weight;
    }

    fn coat(&self) -> Coat {
        let cover = (self.cover / self.weight).clamp(0.0, 1.0);
        // Also if it is no number.
        let whole = (cover * 255.0).round() as u8;
        if whole == 0 {
            return BARE;
        }
        let [red, green, blue] = self.color();
        [red, green, blue, whole]
    }

    /// Also of so little paint that it would count as none.
    fn color(&self) -> [u8; 3] {
        self.light.map(|light| shown_by(light / self.cover))
    }
}

pub(crate) fn mixed(coats: impl IntoIterator<Item = (Coat, f64)>) -> Coat {
    let mut mix = Mix::default();
    for (coat, weight) in coats {
        mix.add(coat, weight);
    }
    mix.coat()
}

/// `share` of the way from `a` to `b`.
pub(crate) fn between(a: Coat, b: Coat, share: f64) -> Coat {
    match a == b {
        true => a,
        false => mixed([(a, 1.0 - share), (b, share)]),
    }
}

/// Lays paint over it, from 0 for none to 1 for so much that nothing below can be seen.
pub(crate) fn painted(below: Coat, [red, green, blue]: [u8; 3], strength: f64) -> Coat {
    if strength <= 0.0 {
        return below;
    }
    // What was there shows through the new paint.
    let mut mix = Mix::default();
    mix.add([red, green, blue, 255], strength);
    mix.add(below, 1.0 - strength);
    let [red, green, blue] = mix.color();
    // Rounded up: with little paint at a time it would never cover everything.
    let cover = f64::from(below[3]) + strength * f64::from(255 - below[3]);
    [red, green, blue, cover.ceil() as u8]
}

/// Takes some of it off, from 0 for nothing to 1 for all.
pub(crate) fn wiped([red, green, blue, cover]: Coat, strength: f64) -> Coat {
    // Rounded down, or the last bit of it would stay for ever.
    match (f64::from(cover) * (1.0 - strength.max(0.0))).floor() as u8 {
        0 => BARE,
        left => [red, green, blue, left],
    }
}

/// What can be seen where it lies on something of that colour.
pub(crate) fn over(below: [u8; 3], [red, green, blue, cover]: Coat) -> [u8; 3] {
    let share = f64::from(cover) / 255.0;
    let paint = ([red, green, blue, 255], share);
    let [red, green, blue] = below;
    let [red, green, blue, _] = mixed([paint, ([red, green, blue, 255], 1.0 - share)]);
    [red, green, blue]
}

/// So that what looks the same is the same.
pub(crate) fn cleaned(coat: Coat) -> Coat {
    if coat[3] == 0 { BARE } else { coat }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Coat = [255, 0, 0, 255];
    const BLUE: Coat = [0, 0, 255, 255];

    #[test]
    fn every_colour_is_its_own_light() {
        for value in 0..=255 {
            assert_eq!(shown_by(LIGHTS.of[usize::from(value)]), value);
            let coat = [value, 255 - value, 7, 200];
            assert_eq!(mixed([(coat, 0.3), (coat, 0.7)]), coat);
        }
        assert_eq!((shown_by(-1.0), shown_by(2.0)), (0, 255));
    }

    #[test]
    fn light_is_mixed_and_not_the_numbers() {
        // Half of the light is far more than half of the number.
        assert_eq!(between(RED, BLUE, 0.5), [188, 0, 188, 255]);
        assert_eq!(between(RED, BLUE, 0.0), RED);
        assert_eq!(between(RED, BLUE, 1.0), BLUE);
    }

    #[test]
    fn what_is_bare_adds_no_black() {
        assert_eq!(between(RED, BARE, 0.5), [255, 0, 0, 128]);
        assert_eq!(between(RED, BARE, 1.0), BARE);
        assert_eq!(mixed([]), BARE);
        assert_eq!(mixed([(RED, 0.0)]), BARE);
        assert_eq!(mixed([(RED, f64::NAN)]), BARE);
        // Mean value coordinates may be negative in a dent.
        assert_eq!(mixed([(RED, 1.5), (BLUE, -0.5)])[3], 255);
    }

    #[test]
    fn what_is_below_shows_through() {
        for value in 0..=255 {
            let below = [value, 7, 255 - value];
            assert_eq!(over(below, BARE), below);
            assert_eq!(over(below, RED), [255, 0, 0]);
        }
        assert_eq!(over([0, 0, 255], [255, 0, 0, 128]), [188, 0, 187]);
    }

    #[test]
    fn paint_covers_and_can_be_wiped_off() {
        let blue = [0, 0, 255];
        assert_eq!(painted(BARE, blue, 1.0), BLUE);
        assert_eq!(painted(RED, blue, 1.0), BLUE);
        assert_eq!(painted(RED, blue, 0.0), RED);
        assert_eq!(painted(BARE, blue, 0.5), [0, 0, 255, 128]);
        assert_eq!(painted(RED, blue, 0.5), between(RED, BLUE, 0.5));
        assert_eq!(painted(BARE, blue, 0.001), [0, 0, 255, 1]);
        assert_eq!(wiped(BLUE, 1.0), BARE);
        assert_eq!(wiped(BLUE, 0.0), BLUE);
        assert_eq!(wiped(BLUE, 0.5), [0, 0, 255, 127]);
        // Little by little it gets there as well.
        let (mut thick, mut thin) = (BARE, BLUE);
        for _ in 0..300 {
            (thick, thin) = (painted(thick, blue, 0.05), wiped(thin, 0.05));
        }
        assert_eq!((thick, thin), (BLUE, BARE));
    }
}
