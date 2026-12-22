// SPDX-License-Identifier: MPL-2.0
// Made by fields/generate.py: the members of the structures of the physics of MaSzyna, for reflect.h
BEGIN(steam::detailed::locomotive) F(steam_engine) F(steam_boiler) F(tender_water) F(tender_coal) F(sand) F(m_parameters) END
BEGIN(steam::detailed::locomotive_output) F(rim_force) F(torque) F(friction_torque) F(indicated_power) F(rim_power)
    F(crank_angle) F(weighshaft_angle) F(die_block) F(boiler_pressure) F(saturation_temperature) F(water_mass) F(water_volume)
    F(water_level) F(steam_dryness) F(regulator_flow) F(auxiliary_flow) F(safety_valve_flow) F(feed_flow) F(safety_valves_open)
    F(fusible_plug_melted) F(evaporation_power) F(lagging_loss) F(fuel_on_grate) F(fuel_layer) F(clinker) F(burn_rate)
    F(firing_rate) F(excess_air) F(unburnt_loss) F(fire_power) F(adiabatic_temperature) F(firebox_temperature)
    F(smokebox_temperature) F(air_flow) F(gas_flow) F(smokebox_vacuum) F(superheater_metal_temperature) F(chest_pressure)
    F(steam_temperature) F(exhaust_pressure) F(exhaust_temperature) F(exhaust_dryness) F(nozzle_flow) F(nozzle_velocity)
    F(cocks_flow) F(cylinder_wall_loss) F(chamber_pressures) F(wall_temperatures) F(tender_water) F(tender_coal) F(sand)
    F(locomotive_mass) F(tender_mass) END
BEGIN(steam::detailed::engine) F(crank) F(chest) F(exhaust) F(chambers) F(wall_temperature) F(block_temperature) F(m_parameters)
    F(m_gears) F(m_mid_gear) F(m_front_area) F(m_back_area) F(m_clearance) F(m_crank_offset) F(m_superheater_surface)
    F(m_die_block) END
BEGIN(steam::detailed::boiler) F(mass) F(energy) F(pressure) F(water_volume) F(dryness) F(line) F(fuel_mass) F(clinker_mass)
    F(superheater_temperature) F(air_flow) F(safety_valves_open) F(fusible_plug_melted) F(last) F(m_parameters) F(m_air_need) END
BEGIN(steam::detailed::parameters) F(boiler) F(superheater) F(regulator) F(draught) F(fuel) F(cylinders) F(valve_gear)
    F(auxiliaries) F(ambient) F(wheel_diameter) END
BEGIN(steam::detailed::control_volume) F(mass) F(energy) F(volume) F(steam) F(specific_volume) END
BEGIN(steam::detailed::valve_gear) F(m_geometry) F(m_link) F(m_unknowns) F(m_solved) F(m_crank) F(m_weighshaft) END
BEGIN(steam::detailed::saturated) F(temperature) F(liquid_volume) F(vapour_volume) F(liquid_energy) F(vapour_energy)
    F(liquid_enthalpy) F(vapour_enthalpy) F(liquid_entropy) F(vapour_entropy) END
BEGIN(steam::detailed::boiler_output) F(fire) F(air_flow) F(blower_flow) F(safety_valve_flow) F(dryness_taken) F(enthalpy_taken)
    F(heat_to_water) F(heat_lost) F(level) F(smokebox_vacuum) END
BEGIN(steam::detailed::boiler_parameters) F(working_pressure) F(volume) F(water_volume_normal) F(water_volume_min)
    F(water_volume_max) F(water_surface) F(steel_mass) F(steel_heat) F(grate_area) F(firebox_surface) F(tube_length) F(tubes)
    F(tube_bore) F(flues) F(flue_bore) F(safety_valves) F(safety_valve_seat) F(safety_valve_spring) F(safety_valve_blowdown)
    F(lagging_transmittance) F(lagging_surface) END
BEGIN(steam::detailed::superheater_parameters) F(elements) F(pipe_outer) F(pipe_bore) F(passes) F(steam_section) F(steam_path)
    F(pipe_mass) F(pipe_heat) F(steam_volume) END
BEGIN(steam::detailed::regulator_parameters) F(main_valve) F(lift) F(pilot_valve) F(pilot_travel) F(steam_pipe)
    F(steam_chest_volume) END
BEGIN(steam::detailed::draught_parameters) F(nozzle_area) F(chimney_throat) F(chimney_top) F(exhaust_volume) F(grate_resistance)
    F(bed_resistance) F(ashpan_resistance) F(damper_area) F(gas_inertia) F(blower_flow) F(diffuser_efficiency) END
BEGIN(steam::detailed::fuel_parameters) F(heating_value) F(carbon) F(hydrogen) F(oxygen) F(sulphur) F(ash) F(bulk_density)
    F(flame_emissivity) F(secondary_air) F(unburnt_loss) END
BEGIN(steam::detailed::cylinder_parameters) F(bore) F(stroke) F(crank) F(connecting_rod) F(front_rod) F(back_rod) F(clearance)
    F(crank_angle) F(reciprocating_mass) F(relief_pressure) F(drain_cock) F(wall_mass) F(wall_heat) END
BEGIN(steam::detailed::valve_gear_parameters) F(return_crank) F(return_crank_angle) F(eccentric_rod) F(link_x) F(link_y)
    F(link_foot) F(link_foot_setback) F(link_radius) F(radius_rod) F(radius_rod_tail) F(combination_lever_upper)
    F(combination_lever_lower) F(valve_height) F(valve_centre) F(union_link) F(crosshead_arm) F(weighshaft_x) F(weighshaft_y)
    F(lifting_arm) F(lifting_link) F(reach_rod_arm) F(screw_forward) F(screw_reverse) F(steam_lap) F(exhaust_lap) F(port_width)
    F(port_length) F(port_discharge) END
BEGIN(steam::detailed::auxiliary_parameters) F(injector_flow) F(air_pump_flow) F(generator_flow) F(tender_water) F(tender_coal)
    F(feed_temperature) F(empty_mass) F(crew_mass) F(tender_empty_mass) F(sand_capacity) F(sanding_rate) END
BEGIN(steam::detailed::ambient_parameters) F(pressure) F(temperature) END
BEGIN(steam::detailed::fluid) F(pressure) F(temperature) F(dryness) F(enthalpy) END
BEGIN(steam::detailed::valve_gear::geometry) F(crank) F(connecting_rod) F(return_crank) F(return_crank_angle) F(eccentric_rod)
    F(link_x) F(link_y) F(link_foot) F(link_foot_setback) F(link_radius) F(radius_rod) F(radius_rod_tail) F(lever_upper)
    F(lever_lower) F(valve_height) F(valve_centre) F(union_link) F(crosshead_arm) F(weighshaft_x) F(weighshaft_y) F(lifting_arm)
    F(lifting_link) F(steam_lap) F(exhaust_lap) F(port_width) END
BEGIN(steam::detailed::combustion) F(layer) F(burnt) F(consumed) F(firing_rate) F(unburnt_loss) F(excess_air) F(monoxide_loss)
    F(fire_heat) F(gas_flow) F(adiabatic_temperature) F(firebox_exit_temperature) F(firebox_heat) F(tube_heat) F(flue_heat)
    F(superheater_heat) F(smokebox_temperature) F(tube_pressure_drop) F(tube_share) END
