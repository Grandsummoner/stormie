//! The chip's temperature from what its own sensor reads, and the values that were measured
//! when it was made.

/// Readings from the factory, all 16 bits and taken at 3.3 V.
#[derive(Debug, Clone, Copy)]
pub struct Factory {
    /// The sensor at 30 and at 110 degrees.
    pub cold: u16,
    pub hot: u16,
    /// The chip's fixed voltage, which tells what the supply is now.
    pub reference: u16,
}

/// Degrees Celsius. None if the readings make no sense.
pub fn celsius(sensor: u16, reference: u16, factory: Factory) -> Option<i32> {
    if reference == 0 || factory.hot <= factory.cold {
        return None;
    }
    // What the sensor would have read with the supply at 3.3 V.
    let at_factory_supply = u32::from(sensor) * u32::from(factory.reference) / u32::from(reference);
    let above_cold = at_factory_supply as i32 - i32::from(factory.cold);
    let degrees = 30 + above_cold * 80 / i32::from(factory.hot - factory.cold);
    (-40..=150).contains(&degrees).then_some(degrees)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACTORY: Factory = Factory {
        cold: 12_000,
        hot: 16_000,
        reference: 24_000,
    };

    #[test]
    fn between_and_beyond_the_factory_readings() {
        assert_eq!(celsius(12_000, 24_000, FACTORY), Some(30));
        assert_eq!(celsius(14_000, 24_000, FACTORY), Some(70));
        assert_eq!(celsius(16_000, 24_000, FACTORY), Some(110));
    }

    #[test]
    fn a_lower_supply_is_allowed_for() {
        // Every reading is a tenth higher.
        assert_eq!(celsius(15_400, 26_400, FACTORY), Some(70));
    }

    #[test]
    fn nonsense_is_refused() {
        assert_eq!(celsius(0, 24_000, FACTORY), None);
        assert_eq!(celsius(14_000, 0, FACTORY), None);
    }
}
