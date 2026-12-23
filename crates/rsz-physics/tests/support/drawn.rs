// SPDX-License-Identifier: MPL-2.0
//! What the dice of the original gave a vehicle: ours are others, so a vehicle which is compared is put down again as the
//! individual the original drew.

use rsz_physics::VehicleDefinition;
use rsz_physics::vehicle::Individual;

/// The individual by the values of the original, by their names there. An error names the value which isn't there.
pub fn individual(
    definition: &VehicleDefinition,
    value: &dyn Fn(&str) -> Option<f64>,
) -> Result<Individual, String> {
    let of = |name: &str| value(name).ok_or_else(|| format!("the original wrote no {name}"));
    let brakes = &definition.fiz.brakes;
    let mut brake_delay_factors = [1.0; 4];
    for (index, factor) in brake_delay_factors.iter_mut().enumerate().skip(1) {
        if brakes.delays[index] != 0.0 {
            *factor = of(&format!("brakes.config.delays.{index}"))? / brakes.delays[index];
        }
    }
    Ok(Individual {
        brake_delay_factors,
        pipe_high_pressure: of("brakes.config.pipeHighPressure")?,
        pipe_low_pressure: of("brakes.config.pipeLowPressure")?,
        lever_ratios: [brakes.cylinders.lever_ratio[1], brakes.cylinders.lever_ratio[2]],
    })
}
