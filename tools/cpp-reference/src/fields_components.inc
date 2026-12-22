// SPDX-License-Identifier: MPL-2.0
// Made by fields/generate.py: the members of the structures of the physics of MaSzyna, for reflect.h
BEGIN(physics::cooling_fan) BASE(physics::basic_device) F(speed) F(sustain_time) F(min_start_velocity) F(revolutions)
    F(stop_timer) END
BEGIN(physics::st43::DieselElectricCircuit) BASE(physics::GroupedCircuit) F(generator) F(regulator) F(weakening) END
BEGIN(physics::st44::MainCircuit) BASE(physics::DieselElectricMainCircuit) F(excitation) F(motors) F(setPower)
    F(setPowerEmergency) F(motorCount) F(stage) F(revolutions) F(settingsList) F(listLine) END
BEGIN(physics::sp32::DieselElectricCircuit) BASE(physics::GroupedCircuit) F(alternator) F(regulator) F(voltageRelays) END
BEGIN(physics::sm41::DieselElectricCircuit) BASE(physics::GroupedCircuit) F(generator) F(excitation) F(shunting) F(ownConfig)
    F(slipLatched) F(oneGroup) END
BEGIN(physics::SeriesMotorGroups) F(config) F(fieldTemperatures) F(armatureCurrents) F(groupFieldShares) F(bridgeCurrent)
    F(bridgeTimer) F(currents) F(temperatures) F(tripped) F(slipVoltages) F(slipping) F(lastVoltage) END
BEGIN(physics::ConsistBrakeBlending) F(lastEdDemand) F(figures) F(distribution) F(log) F(logTime) F(logInactiveTime) F(logCount)
    F(logUnavailable) END
BEGIN(physics::Wipers) F(config) F(arms) F(motions) F(selector) F(selectors) F(cutOff) F(handleHeld) END
BEGIN(physics::LowVoltageSupply) F(config) F(batteryOn) F(batteryVoltage) F(power110vAvailable) F(power24vAvailable)
    F(power24vVoltage) END
BEGIN(physics::TrainHeating) F(config) F(on) F(allow) END
BEGIN(physics::LineBreaker) F(config) F(closed) F(initCountdown) END
BEGIN(physics::LineContactors) F(config) F(closed) F(forcedOpen) F(lastSwitchTime) END
BEGIN(physics::ProtectionRelays) F(config) F(noVoltage) F(overvoltage) F(ground) F(pressureSwitch) F(pipeTripped) END
BEGIN(physics::PowerConverter) F(config) F(allow) F(allowLocal) F(running) F(overloaded) F(startDelayTimer) END
BEGIN(physics::PantographCircuit) F(config) F(presets) F(frontVoltage) F(rearVoltage) F(supplyVoltage) F(allDown) END
BEGIN(physics::PantographAir) F(config) F(valve) F(volume) F(pressure) F(compressorRunning) F(connectedToMainReservoir)
    F(pressureSwitchActive) F(pressureLockActive) END
BEGIN(physics::TrainPipe) F(reservoir) F(pressure) F(couplersPending) END
BEGIN(physics::AirSupply) F(config) F(compressor) F(mainReservoirPressure) F(compressedVolume) END
BEGIN(physics::Braking) F(distributor) F(driverValve) F(independentValve) F(config) F(actualPressure) F(universalButtonPressed)
    F(loadSetting) F(controlReservoirPressure) F(emergencyValve) F(pipeLock) F(cylinderPressure) F(cylinderPressureRate)
    F(independentCylinderPressure) F(pipeCylinderPressure) F(equivalentPipePressure) F(pipeLimiterPressure) F(reservoirAir)
    F(brakeFlow) F(pipeFlow) F(driverValveFlow) F(independentValveFlow) F(status) F(alarmChain) F(delaySetting)
    F(cutOutByInspector) F(operatingMode) F(unitForce) F(antiSlipTimer) F(electrodynamic) F(blending) F(emuDynamic) F(holding)
    F(spring) F(handlePosition) F(handlePositionReal) F(handleCapPosition) F(handlePositionSmooth) F(independentPosition)
    F(independentPositionEim) F(handBrakePosition) END
BEGIN(physics::Vehicle::diesel_electric_dynamic_brake) F(source) F(max_force) F(max_power) F(fade_low) F(fade_high) F(rate)
    F(blending) F(level) F(force) END
BEGIN(physics::Vehicle::load_attributes) F(name) F(offset_min) END
BEGIN(physics::fuel_pump) BASE(physics::basic_device) END
BEGIN(physics::oil_pump) BASE(physics::basic_device) F(pressure_minimum) F(pressure_maximum) F(resource_amount)
    F(pressure_target) F(pressure) END
BEGIN(physics::genset_device) BASE(physics::basic_device) F(power) F(voltage_nominal) F(revolutions_idle) F(revolutions_max)
    F(start_time) F(spinup_time) F(traction_share) F(fuel_rate) F(fuel_capacity) F(timer) F(is_cranking) F(target) F(fuel_level)
    F(fault) F(revolutions) F(voltage) F(output) F(fuel_flow) F(fuel_used) END
BEGIN(physics::water_pump) BASE(physics::basic_device) F(breaker) END
BEGIN(physics::water_heater) F(config) F(breaker) F(is_enabled) F(is_active) F(is_damaged) END
BEGIN(physics::door_data) F(open_control) F(open_rate) F(open_delay) F(close_control) F(close_rate) F(close_delay) F(type)
    F(range) F(range_out) F(foldHold) F(step_type) F(step_rate) F(step_range) F(has_lock) F(has_warning) F(has_autowarning)
    F(auto_duration) F(auto_velocity) F(auto_include_remote) F(permit_needed) F(closure_signal) F(permit_presets) F(voltage)
    F(lock_enabled) F(step_enabled) F(remote_only) F(permit_preset) F(instances) F(is_locked) F(doorLockSpeed) END
BEGIN(physics::basic_light) BASE(physics::basic_device) F(dimming) F(intensity) END
BEGIN(physics::Vehicle::dimPosition) F(isOff) F(isDimmed) F(isHighBeam) END
BEGIN(physics::ShuntCurrentRelay) F(config) F(blocked) F(pending) F(timer) END
BEGIN(physics::DieselGenerator) F(config) F(excitation) F(field) F(loadRegulator) F(filteredPower) F(lastPosition) F(lastCurrent)
    F(lastEmergency) END
BEGIN(physics::ExcitationProtection) F(config) F(overspeedTripped) F(securityBraking) END
BEGIN(physics::WheelsetAdhesion) F(config) F(slip) F(loads) F(forces) END
BEGIN(physics::MotorDisconnector) F(config) F(on) F(normalAxles) F(normal) F(generatorPositions) END
BEGIN(physics::DieselGovernor) F(config) F(maxRpm) F(maxGeneratorPower) F(engaged) F(integral) F(rack) F(setRevolutions) F(boost)
    F(shaftPower) F(primed) END
BEGIN(physics::DieselElectricCircuitSlot) F(circuit) END
BEGIN(physics::ShuntResistanceRelay) F(config) F(timer) END
BEGIN(physics::DieselCooling) F(config) F(engineWater) F(oil) F(oilWater) F(fanRpm) F(fanPower) F(engineShutters) F(oilShutters)
    END
BEGIN(physics::Vehicle::EngineGuardConfig) F(oilExcitationPressure) F(waterLoadOff) F(oilLoadOff) F(loadOffHysteresis)
    F(overspeedRpm) F(auxiliaryCubic) F(auxiliaryLinear) F(compressorPower) F(compressorLightShare) F(starterFluxA)
    F(starterFluxB) F(starterResistance) F(starterBatteryEmf) F(crankingMoment) F(crankingOilFactor) F(starterTimeLimit) END
BEGIN(physics::Vehicle::CoolingSwitches) F(automatic) F(waterShutters) F(oilShutters) F(fan) END
BEGIN(physics::Vehicle::RoadSimpleState) F(active) F(demand) F(way) F(limits) F(acceleration) END
BEGIN(physics::basic_device) F(start_type) F(is_enabled) F(is_disabled) F(is_active) END
BEGIN(physics::GroupedCircuit) F(motor) F(groups) F(config) F(last) F(shaftPower) F(excited) F(idleCauses) F(blowersMissing) END
BEGIN(physics::st43::CompoundGenerator) F(config) F(fieldCurrent) F(shuntCurrent) F(temperature) END
BEGIN(physics::st43::FieldRegulator) F(config) F(contact) END
BEGIN(physics::st43::FieldWeakeningRelays) F(config) F(stage) F(timer) F(firstDrop) F(held) END
BEGIN(physics::DieselElectricMainCircuit) END
BEGIN(physics::st44::SelectiveExcitation) F(config) F(output) F(fieldCurrent) F(exciterVoltage) F(stabilising) F(core) F(setting)
    F(signal) F(emf) END
BEGIN(physics::st44::TractionCircuit) F(config) F(currents) F(moments) F(temperatures) F(generatorTemperature) F(voltage)
    F(current) F(emf) F(slipping) END
BEGIN(physics::sp32::RectifiedAlternator) F(config) END
BEGIN(physics::sp32::FieldRegulator) F(config) F(contact) END
BEGIN(physics::sp32::FieldVoltageRelays) F(config) F(stage) F(sinceChange) F(lowTime) END
BEGIN(physics::sm41::ExciterRegulation) F(config) F(stroke) F(effectiveStroke) F(coilCurrent) F(excitation) F(separateCurrent)
    F(shuntCurrent) F(seriesExcitation) F(feedbackVoltage) F(voltage) F(shuntBranchCurrent) END
BEGIN(physics::sm41::FieldShuntSequence) F(config) F(pickedUp) F(running) F(closed) F(timer) F(nextTimer) F(heat) F(tripped) END
BEGIN(physics::sm41::DieselElectricCircuit::OwnConfig) F(slipResetPosition) F(oneGroupRack) END
BEGIN(physics::SeriesMotorGroups::Config) F(groups) F(inSeries) F(fieldShares) F(overcurrent) F(slipVoltage) F(byBogie)
    F(fieldShuntResistance) F(leadResistance) F(bridgeResistance) F(bridgeCurrent) F(bridgeDelay) F(blowersSpeed) END
BEGIN(physics::ConsistBrakeBlending::Distribution) F(saturated) F(ed) F(ep) F(maxEp) END
BEGIN(physics::Wipers::Config) F(schemes) F(positions) F(defaultPosition) F(angle) F(angles) F(drive) F(control) F(minPressure)
    F(manualStrokeTime) F(cabWipers) END
BEGIN(physics::Wipers::Arm) F(position) F(returning) F(outTimer) F(parkTimer) F(workingPosition) F(handle) END
BEGIN(physics::WiperMotion) F(strokeOut) F(strokeBack) F(atEnd) F(atPark) F(movedByAir) END
BEGIN(physics::LowVoltageSupply::Config) F(nominalBatteryVoltage) F(batteryStart) F(batteryButtonImpulse) F(batteryButtonHeld)
    F(batteryButtonHoldTime) END
BEGIN(physics::TrainHeating::Config) F(switchImpulse) F(power) F(engineRpm) END
BEGIN(physics::LineBreaker::Config) F(initTime) F(start) F(jointStart) F(pantographsRequireIt) F(closesOnlyAtNoPower)
    F(emergencyOffPressure) END
BEGIN(physics::LineContactors::Config) F(switchType) F(interlock) END
BEGIN(physics::ProtectionRelays::Config) F(groundStart) F(hasPressureSwitch) F(pressureSwitchWatchesCylinders) F(pipeOff)
    F(pipeOn) F(excitationOnly) END
BEGIN(physics::PowerConverter::Config) F(start) F(startDelay) F(overloadRelayStart) F(overloadRelayOffWithLineBreaker)
    F(switchType) END
BEGIN(physics::basic_pantograph) F(valve) F(is_active) F(voltage) END
BEGIN(physics::PantographCircuit::Config) F(switchType) END
BEGIN(physics::PantographAir::Config) F(compressorStart) F(compressorPower) F(autoValve) END
BEGIN(physics::basic_valve) BASE(physics::basic_device) F(solenoid) F(spring) END
BEGIN(physics::AirSupply::Config) F(mainReservoirVolume) F(leakRate) END
BEGIN(physics::AirCompressor) F(config) F(running) F(allow) F(allowLocal) F(governorLock) F(powerTime) F(listPosition) END
BEGIN(physics::Braking::Config) F(kind) F(subsystem) F(distributorType) F(distributorSize) F(distributorParameters)
    F(driverValveType) F(independentValveType) F(independentTraxx) F(driverValveSettings) F(localKind) F(pressureTable)
    F(antiSlipType) F(universalButtonActions) F(maxForce) F(maxCylinderPressure) F(pressureToForce) F(trackBrakeForce) F(method)
    F(blocksPerAxle) F(maxPressureMass) F(pipeHighPressure) F(pipeLowPressure) F(pipePressureRange) F(cylinderVolume)
    F(valveVolume) F(cylinders) F(rapidRatio) F(rapidSpeed) F(rapidOnSpeed) F(rapidOffSpeed) F(pipeSection)
    F(emergencyCutsOffDriverValve) F(delays) F(handlePositions) F(hasHandBrake) F(availableDelays) F(availableOperatingModes) END
BEGIN(physics::EmergencyValve) F(onPressure) F(offPressure) F(open) F(area) F(flow) END
BEGIN(physics::PipeLock) F(onPressure) F(offPressure) F(unlockHandlePosition) F(locked) F(unlockPressed) END
BEGIN(physics::ElectrodynamicBrake) F(type) F(ammeters) F(splitFromPneumatic) F(controllerPositions) F(controllerPosition)
    F(resistance) F(resistance1) F(resistance2) F(on) F(emuWorking) F(resistorFansRunning) F(resistorFansSustain)
    F(resistorFansTimer) F(resistorPassiveMaxCurrent) END
BEGIN(physics::BrakeBlending) F(maxSpeed) F(minSpeed) F(referenceSpeed) F(maxDeceleration) F(epCorrection) F(epCorrectionTime)
    F(loadCorrection) F(minEdDemand) F(edForceFactor) F(edFirstDelay) F(edNextDelay) F(epCorrectionTimer) F(edDelayTimer) END
BEGIN(physics::EmuDynamicBrake) F(checkedCoupler) F(epMaxSpeed) F(epMinCurrent) F(epDelay) END
BEGIN(physics::HoldingBrake) F(deceleration) F(releaseDelay) F(releaseTimer) END
BEGIN(physics::SpringBrake) F(cylinder) F(activate) F(shutOff) F(release) F(isReady) F(isActive) F(pressure)
    F(pneumaticConnection) F(maxSetPressure) F(resetPressure) F(minForcePressure) F(maxForce) F(pressureOn) F(pressureOff)
    F(valveOffArea) F(valveOnArea) F(valvePneumaticArea) F(controlCouplings) F(releasesParking) F(releasesParkingWithDoorOpen)
    F(cutsOffDrive) F(driveEmergencySpeed) END
BEGIN(physics::ShpUnit) BASE(physics::AtpUnit) F(cabSignal) END
BEGIN(physics::water_heater::heater_config_t) F(temp_min) F(temp_max) END
BEGIN(physics::ShuntCurrentRelay::Config) F(currentBlock) F(currentRelease) F(delay) F(speedHysteresis) END
BEGIN(physics::DieselGenerator::Config) F(tables) F(emergencyTables) F(motorCircuitRes) F(windingRes) F(excitationTime)
    F(fieldTime) F(loadRegulatorTime) END
BEGIN(physics::ExcitationProtection::Config) F(overspeed) F(securityBraking) END
BEGIN(physics::WheelsetAdhesion::Config) F(enabled) F(dry) F(wet) F(sandMu0Add) F(referenceCreep) F(couplerHeight) F(pivotHeight)
    F(pivotBase) F(bogieBase) F(speedA) F(speedB) F(speedC) END
BEGIN(physics::MotorDisconnector::Config) F(poweredAxles) F(rows) F(rowCount) END
BEGIN(physics::DieselGovernor::Config) F(enabled) F(inertia) F(gain) F(integralTime) F(rackTime) F(generatorEfficiency)
    F(auxiliaryPower) F(fullLoad) F(turboTime) F(boostRatio) F(crankingRpm) F(crankingTime) F(droop) F(deadBand) F(fillSteps)
    F(partFills) F(partLoad) F(auxiliaryCubicPower) F(auxiliaryQuadraticPower) F(compressorPower) F(compressorIdleShare) END
BEGIN(physics::ShuntResistanceRelay::Config) F(pickUp) F(dropOut) F(delay) F(leastCurrent) END
BEGIN(physics::DieselCooling::Config) F(enabled) F(waterShare) F(oilShare) F(fuelHeat) F(engineCapacity) F(oilCapacity)
    F(oilWaterCapacity) F(engineRadiator) F(oilRadiator) F(exchanger) F(waterFlow) F(oilFlow) F(fanFlow) F(naturalFlow)
    F(ramFlow) F(fanRpm) F(fanPower) F(fanTime) F(ratedRpm) F(waterShutterTemperature) F(waterFanFullTemperature)
    F(oilShutterTemperature) F(oilFanFullTemperature) F(shutterHysteresis) F(engineLoss) F(oilLoss) F(heaterPower) END
BEGIN(physics::SeriesMotor) F(config) END
BEGIN(physics::GroupedCircuit::Config) F(schedule) F(idleWithoutBlowers) F(idleOnTemperature) F(idleOnSecurity)
    F(idlePipePressure) END
BEGIN(physics::SeriesMotorGroups::Result) F(current) F(voltage) F(moments) END
BEGIN(physics::GroupedCircuit::Protections) F(overcurrent) F(waterTemperature) F(oilTemperature) F(pipePressure) F(security) END
BEGIN(physics::st43::CompoundGenerator::Config) F(enabled) F(ratedSpeed) F(gearRatio) F(gearEfficiency) F(emfResidual)
    F(emfSaturation) F(emfKnee) F(emfSlope) F(shuntTurns) F(seriesTurns) F(armatureResistance) F(armatureTemperature)
    F(brushDrop) F(fieldResistance) F(fieldTemperature) F(fieldTime) F(dampingResistance) F(fixedResistance) F(startResistance1)
    F(startResistance2) F(groupOutResistance) F(fieldVoltage) F(fieldVoltageSpeed) F(shuntResistance) F(shuntTime)
    F(constantLoss) F(temperatureRise) F(ratedCurrent) F(thermalTime) F(magnetisation) F(armatureReactionSquare)
    F(windingsFollowArmature) F(shuntWindingResistance) F(shuntOpenResistance) F(seriesWindingResistance) F(ironLoss)
    F(heatResistance) END
BEGIN(physics::st43::FieldRegulator::Config) F(steps) F(travelTime) F(rackBand) F(rackDeadBand) F(slipSpeed) F(firstPosition) END
BEGIN(physics::st43::FieldWeakeningRelays::Config) F(stagePlates) F(blockPlate) F(dropCurrent) F(dropDelay) F(returnCurrent) END
BEGIN(physics::st44::SelectiveExcitation::Config) F(enabled) F(currentRatio) F(slope) F(settingA) F(settingB)
    F(settingFromPosition) F(lowSettings) F(regulatingShare) F(regulatorFromPosition) F(regulatorTime) F(regulatorDeadBand)
    F(outputMin) F(outputMax) F(outputBias) F(gain) F(time) F(stabilisingGain) F(stabilisingTime) F(magnetisingTurns)
    F(demagnetisingTurns) F(demagnetisingCurrent) F(exciterEmf) F(exciterAT) F(exciterRpm) F(exciterRatio) F(exciterResistance)
    F(fieldResistance) F(fieldTime) F(emfA) F(emfB) F(emfC) F(generatorRpm) F(emergencyLow) F(emergencyHigh)
    F(emergencyLowPositions) END
BEGIN(physics::st44::TractionCircuit::Config) F(enabled) F(fluxA) F(fluxB) F(fluxC) F(fieldShare) F(shuntResistance)
    F(armatureResistance) F(fieldResistance) F(inductance) F(brushDrop) F(constantLoss) F(minLossRpm) F(generatorResistance)
    F(generatorBrushDrop) F(generatorConstantLoss) F(generatorRpm) F(motorCapacity) F(motorTime) F(generatorCapacity)
    F(generatorConductance) F(slipRelayVoltage) F(slipRelayReturn) END
BEGIN(physics::sp32::RectifiedAlternator::Config) F(enabled) F(ratedSpeed) F(gearRatio) F(maxVoltage) F(efficiency) F(limit) END
BEGIN(physics::sp32::FieldRegulator::Config) F(plates) F(travelTime) F(rackBand) F(rackDeadBand) F(slipSpeed) F(firstPosition)
    F(speedBand) F(currentLimit) F(boostProtection) END
BEGIN(physics::sp32::FieldVoltageRelays::Config) F(onVoltage) F(offVoltage) F(stageDelay) F(offDelay) END
BEGIN(physics::sm41::ExciterRegulation::Config) F(gearRatio) F(ratedSpeed) F(magnetisation) F(armatureResistance)
    F(separateResistance) F(shuntResistance) F(shuntTurns) F(seriesConductance) F(fieldTime) F(rectifierDrop) F(potentiometer)
    F(separateSeriesResistor) F(slipResistor) F(shuntSeriesResistor) F(feedbackResistor) F(shuntOpenResistor) F(efficiency)
    F(batteryVoltage) F(balanceCurrent) F(travelTime) F(compliance) F(pileMinResistance) F(pileMaxResistance) F(tachoFlux)
    F(tachoResistance) F(steps) END
BEGIN(physics::sm41::FieldShuntSequence::Config) F(pickupCurrent) F(returnShare) F(delay) F(nextDelay) F(tripCurrent) F(tripTime)
    F(thermalTime) F(tripCurrentOneGroup) F(resetHeat) F(enginePosition) END
BEGIN(physics::WiperScheme) F(mask) F(strokeTime) F(interval) F(outBackDelay) END
BEGIN(physics::AirCompressor::Config) F(minPressure) F(maxPressure) F(minPressureCabA) F(maxPressureCabA) F(minPressureCabB)
    F(maxPressureCabB) F(cabDependent) F(speed) F(supply) F(startDelay) F(tankValve) F(start) F(list) F(listPositions)
    F(listDefaultPosition) F(listWraps) END
BEGIN(physics::DriverValveSettings) F(automaticOverload) F(manualOverload) F(genericParameter1) F(genericParameter2)
    F(overloadMaxPressure) F(overloadPressureDecrease) END
BEGIN(physics::BrakeCylinders) F(count) F(radius) F(stroke) F(leverRatio) F(springForce) F(slackAdjusterForce)
    F(riggingEfficiency) END
BEGIN(physics::basic_door) F(open_permit) F(local_open) F(local_close) F(remote_open) F(remote_close) F(auto_timer)
    F(close_delay) F(open_delay) F(position) F(fold) F(step_position) F(is_closed) F(is_door_closed) F(is_closing) F(is_opening)
    F(is_open) F(step_folding) F(step_unfolding) END
BEGIN(physics::dieselelectric::GeneratorPoint) F(current) F(voltage) END
BEGIN(physics::polach::Parameters) F(mu0) F(kA) F(kS) F(A) F(B) END
BEGIN(physics::DieselGovernor::FullLoadPoint) F(rpm) F(fuelMoment) F(airMoment) F(friction) END
BEGIN(physics::DieselGovernor::FillStep) F(noLoadRpm) F(rackStop) END
BEGIN(physics::DieselGovernor::PartLoadPoint) F(rpm) F(moments) F(consumption) END
BEGIN(physics::SeriesMotor::Config) F(fluxSaturation) F(fluxKnee) F(fluxSlope) F(armatureReaction) F(resistance)
    F(resistanceTemperature) F(fieldShare) F(brushDrop) F(idleLoss) F(ironLossShare) F(loadLoss) F(ratedSpeed) F(ratedCurrent)
    F(inductance) F(temperatureRise) F(thermalTime) F(froelichSlope) F(froelichBend) F(fluxResidual) F(fieldTemperatureRise) END
BEGIN(physics::CurvePoint) F(x) F(y) END
BEGIN(physics::sp32::RectifiedAlternator::LimitPoint) F(current) F(voltage) END
BEGIN(physics::sm41::ExciterRegulation::Step) F(contactors) F(excited) F(tapResistance) F(biasCurrent) END
BEGIN(physics::MotorDisconnector::Row) F(rpm) F(genPower) F(umax) F(imax) END
