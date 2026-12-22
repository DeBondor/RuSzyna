// SPDX-License-Identifier: MPL-2.0
// Made by fields/generate.py: the members of the structures of the physics of MaSzyna, for reflect.h
BEGIN(physics::Vehicle) F(CategoryFlag) F(TypeName) F(EngineType) F(EnginePowerSource) F(HeatingPowerSource) F(Power)
    F(LightPower) F(EpForce) F(Dim) F(Cx) F(Floor) F(WheelDiameterL) F(WheelDiameterT) F(TrackW) F(AxleInertialMoment)
    F(AxleArangement) F(BearingType) F(SandCapacity) F(wipers) F(lowVoltage) F(trainHeating) F(lineBreaker) F(lineContactors)
    F(protection) F(converter) F(pantographs) F(pantographCircuit) F(pantographAir) F(brakePipe) F(mainPipe) F(air) F(brakes)
    F(TurboTest) F(MainCtrlPosNo) F(LightsPosNo) F(LightsWrap) F(Lights) F(LightsCabLight) F(maxTachoSpeed)
    F(HideDirStatusWhenMoving) F(HideDirStatusSpeed) F(isDoubleClickForMeasureNeeded) F(DistanceCounterDoublePressPeriod)
    F(ShuntMode) F(SecuritySystem) F(atp) F(EmergencyBrakeWarningSignal) F(Horn3Supply) F(UniCtrlList)
    F(UniCtrlIntegratedBrakeCtrl) F(RList) F(RlistSize) F(MotorParam) F(Transmision) F(NominalVoltage) F(CircuitRes) F(IminLo)
    F(IminHi) F(nmax) F(CtrlDelay) F(CtrlDownDelay) F(BackwardsBranchesAllowed) F(CoupledCtrl) F(HasCamshaft) F(DEDynamicBrake)
    F(RVentnmax) F(RVentSpeed) F(diesel) F(torqueConverter) F(retarder) F(ShuntModeAllow) F(DElist) F(Vadd) F(RelayType)
    F(inductionMotor) F(LoadAttributes) F(OverLoadFactor) F(LoadSpeed) F(UnLoadSpeed) F(MirrorMaxShift) F(MirrorVelClose)
    F(ScndS) F(ScndCtrlResistiveLock) F(SpeedCtrlUnit) F(SpeedCtrlValue) F(Name) F(Couplers) F(Neighbours) F(TrackEnds)
    F(derailment_monitor) F(derailment_reported) F(Odometer) F(EnergyMeter) F(Vel) F(EnginePower) F(Ff) F(FStand)
    F(SandDoseManual) F(SandDoseAuto) F(SandDoseAutoAllow) F(Sand) F(FuelPump) F(OilPump) F(Genset) F(WaterPump) F(WaterHeater)
    F(MotorBlowers) F(Doors) F(DoorsOpenWithPermitAfter) F(TUHEX_StageActual) F(TUHEX_Active) F(DamageFlag) F(equipmentFaults)
    F(CommandIn) F(RunningShape) F(RunningTrack) F(DirActive) F(DirAbsolute) F(CabActive) F(AutomaticCabActivation)
    F(InactiveCabFlag) F(LastSwitchingTime) F(enrot) F(Im) F(Itot) F(TotalCurrent) F(Imax) F(EngineVoltage) F(MainCtrlActualPos)
    F(ScndCtrlActualPos) F(FuseFlag) F(LouvresOpenPressure) F(ResistorsFlag) F(RventRot) F(PowerCircuits) F(eimic)
    F(eim_localbrake) F(EIMCtrlType) F(SpeedCtrlAutoTurnOffFlag) F(LoadType) F(LastLoadChangeTime) F(DoubleTr)
    F(CompartmentLights) F(sleep_brakes) F(TotalMassxg) F(dimPositions) F(modernDimmerDefaultPosition) F(refR) F(refG) F(refB)
    F(dimMultiplier) F(normMultiplier) F(highDimMultiplier) F(highMultiplier) F(AIHintPantUpIfIdle) F(OffTrack)
    F(pushed_off_monitor) F(atpOrders) F(atpPersonDriving) F(eimicReal) F(chkPath) F(SystemPowerSource) F(AlterHeatPowerSource)
    F(LightPowerSource) F(AlterLightPowerSource) F(CentreOfGravity) F(UniversalResetButtonFlag) F(LightsDefPos) F(ScndInMain)
    F(UniCtrlListSize) F(UniCtrlIntegratedBrakePNCtrl) F(UniCtrlNoPowerPos) F(u) F(FastSerialCircuit) F(TUHEX_Sum) F(TUHEX_Diff)
    F(TUHEX_MinIw) F(TUHEX_MaxIw) F(TUHEX_Sum1) F(TUHEX_Sum2) F(TUHEX_Sum3) F(TUHEX_Stages) F(RVentType) F(RVentCutOff)
    F(RVentMinI) F(Trafo) F(engagedownspeed) F(engageupspeed) F(AnalogCtrl) F(AnMainCtrl) F(Flat) F(Vhyp) F(FFlist) F(FFListSize)
    F(FFEDlist) F(FFEDListSize) F(modernWpierListSize) F(MPTRelay) F(SST) F(PowerCorRatio) F(Ftmax) F(SpeedCtrlButtons)
    F(SpeedCtrlDelay) F(Front) F(nrot_eps) F(dL) F(FTrain) F(FTotal) F(Ntotal) F(TUHEX_ResChange)
    F(ReleaserEnabledOnlyAtNoPowerPos) F(RunningTraction) F(Mw) F(Fw) F(s_CAtestebrake) F(eimic_step_progress)
    F(EIMCtrlAdditionalZeros) F(SpeedCtrlTimer) F(eimicSpeedCtrlIntegral) F(PulseForce) F(PulseForceTimer) F(PulseForceCount)
    F(LoadQuantity) F(FrictConst1) F(dragConst) F(runningWeather) F(brakeWeather) F(FrictConst2s) F(FrictConst2d) F(iProblem)
    F(modernDimmerCanCycle) F(m_plc) F(vmax) F(trainType) F(totalMass) F(ft) F(scndCtrlPosNo) F(slippingWheels) F(nAxles)
    F(speedCtrl) F(nrotValue) F(aDist) F(sandDose) F(wheelDiameter) F(collisionDerail) F(autoRelayFlag) F(bDist) F(rMin)
    F(physicActivation) F(waterCircuitsLink) F(enableModernDimmerValue) F(mred) F(delayCtrlFlag) F(crushreportsValue) F(epFuse)
    F(imaxHi) F(initialCtrlDelay) F(accSVBased) F(derailCause) F(nPoweredAxles) F(motorOverloadRelayHighThreshold)
    F(doorsPermitLightBlinking) F(mainCtrlMaxDirChangePos) F(derailAcceleration) F(derailmentreportsValue) F(cabMaster)
    F(pulleeMode) F(imin) F(speedCtrlTypeTime) F(eimCtrlEmergency) F(eimicSpeedCtrlValue) F(newSpeed) F(aiHintPantstate)
    F(uniCtrlValStep) F(imaxLo) F(autoRelayType) F(shuntRelay) F(dieselGenerator) F(excitationProtection) F(wheelsetAdhesion)
    F(motorDisconnector) F(dieselGovernor) F(dieselMainCircuit) F(wheelsetForceShares) F(wheelsetForceShared)
    F(wheelsetForceDivisor) F(circuitBlewFuse) F(shuntResistanceRelay) F(dieselCooling) F(engineGuard) F(loadShed)
    F(engineOverspeed) F(emergencyExcitation) F(coolingSwitches) F(starterCurrent) F(crankingTime) F(fieldShuntSwitch) F(aiFlag)
    F(eimCtrlMainEmergency) F(eAngleValue) F(aiHintShuntPantstate) F(aiHintLocalBrakeAccFactor) F(derailSide) F(hornSupply)
    F(uniCtrlIntegratedLocalBrakeCtrl) F(windingRes) F(brakingForce) F(derailOutcome) F(derailedBy) F(derailVelocity)
    F(departureSignalOn) F(emptyMass) F(tractionModeSetting) F(motorMoment) F(travelSpeed) F(location) F(offsetTrackH)
    F(offsetTrackV) F(accS) F(accN) F(accVert) F(distCounter) F(moveLength) F(roadSimple) F(wheelFlat) F(truckHunting)
    F(derailmentDistance) F(insideConsist) F(couplerPhysics) F(inactiveCabPantsCheck) F(eimicAnalog) F(actFlowSpeed) F(maxLoad)
    F(eventFlag) F(soundFlag) F(loadAmount) F(loadStatus) F(loadTypeChange) F(litLights) F(signalling) F(radio) F(radioFuse)
    F(rventForceOn) F(anPos) F(mirrorForbidden) F(radioStopFlag) F(mainCtrlPos) F(scndCtrlPos) F(lightsPos) F(cabOccupied)
    F(warningSignal) F(modernDimmerPosition) END
BEGIN(neighbour_data) F(vehicle_end) F(distance) F(off_track) F(own_share) F(other_share) F(other_length) END
// left out, pointers: vehicle
BEGIN(track_end_contact) F(stop) F(gap) F(touching) F(speed) F(worst) F(vehicle_crush) F(reported) F(pending) END
BEGIN(engine_generator) F(revolutions_min) F(revolutions_max) F(voltage_min) F(voltage_max) F(revolutions) F(voltage) END
// left out, pointers: engine_revolutions
BEGIN(DieselEngine) F(maxMoment) F(maxMomentRevolutions) F(maxRevolutionsMoment) F(maxRevolutions) F(nominalFill) F(momentTable)
    F(speedMaxRevolutionsTable) F(standingMoment) F(cutoffRevolutions) F(minRevolutions) F(hydraulicMinRevolutions)
    F(hydraulicMinRevolutionsFactor) F(retarderRevolutions) F(governorAcceleration) F(fullEngageMinVelocity)
    F(converterReleaseVelocity) F(shaftInertia) F(revolutionsDecreaseRate) F(nominalFuelConsumptionRate) F(fuelConsumption)
    F(specificFuelConsumption) F(idleFuelConsumption) F(clutchDiameter) F(clutchMaxForce) F(clutchFriction) F(smokeDelay) F(fill)
    F(clutchState) F(clutchPressure) F(automaticGearShift) F(startupRequested) F(ignitionRequested) F(spinningUp)
    F(firingCountdown) F(clutchSlip) F(previousRevolutions) F(torque) F(power) F(governorMinRevolutions)
    F(governorMaxRevolutions) F(fuelConsumptionActual) F(fuelConsumedTotal) F(heat) END
BEGIN(TorqueConverter) F(present) F(maxTorqueRatio) F(couplingPoint) F(lockupTorque) F(lockupRate) F(unlockRate)
    F(fillRateIncrease) F(fillRateDecrease) F(torqueInIn) F(torqueInOut) F(torqueOutOut) F(lockupSpeed) F(unlockSpeed) F(table)
    F(fill) F(lockedUp) F(torqueIn) F(torqueOut) F(torqueRatio) F(request) F(revolutionsIn) F(revolutionsOut) END
BEGIN(Retarder) F(present) F(placement) F(torqueInIn) F(maxTorque) F(maxPower) F(fillRateIncrease) F(fillRateDecrease)
    F(minVelocity) F(engageVelocity) F(hasClutch) F(clutchSpeed) F(withIndividual) F(fill) F(torque) F(request) F(revolutions)
    F(clutchActive) END
BEGIN(InductionMotor) F(motor) F(converter) F(traction) F(braking) F(maxPowerTable) F(inverterCount) F(inverterRatio)
    F(inverterControlCouplings) F(logForce) F(state) F(forceShare) F(inverterFrequency) F(inverters) END
BEGIN(speed_control) F(IsActive) F(Start) F(ManualStateOverride) F(BrakeIntervention) F(BrakeInterventionBraking)
    F(BrakeInterventionUnbraking) F(Standby) F(Parking) F(InitialPower) F(FullPowerVelocity) F(StartVelocity) F(VelocityStep)
    F(PowerStep) F(MinPower) F(MaxPower) F(MinVelocity) F(MaxVelocity) F(DesiredVelocity) F(DesiredPower) F(Offset) F(FactorPpos)
    F(FactorPneg) F(FactorIpos) F(FactorIneg) F(BrakeInterventionVel) F(PowerUpSpeed) F(PowerDownSpeed) END
BEGIN(derailment::monitor) F(m_overturning) F(m_climbing) END
BEGIN(odometer::reading) F(km) F(start) F(source) F(guess) F(shown) END
BEGIN(derail_motion::body) F(m_active) F(m_reason) F(m_shape) F(m_pivot) F(m_lever) F(m_reach) F(m_tipangle) F(m_gyration)
    F(m_position) F(m_front) F(m_axis) F(m_yawrate) F(m_yawgyration) F(m_scatter) F(m_time) F(m_reversals) F(m_trip) F(m_ends)
    F(m_origin) F(m_line) F(m_fallspeed) F(m_grounded) F(firm) F(m_lateral) F(m_grade) F(m_pitch) F(m_cross) F(m_side)
    F(m_tipping) F(m_tiprate) F(m_guided) F(m_guideacceleration) F(m_guidespeed) F(m_outward) F(m_guidetime) F(m_speed)
    F(m_travelled) F(m_pose) END
BEGIN(collision::pushed_monitor) F(m_climbing) F(m_lifted) END
BEGIN(weather_physics::brake_state) F(water) F(ice) END
BEGIN(plc::basic_controller) F(m_elements) F(m_elementnames) F(m_timerhandles) F(m_programfilename) F(m_program) F(m_accumulator)
    F(m_popstack) F(m_updateaccumulator) F(m_updaterate) END
BEGIN(power_coupling) F(current) F(voltage) F(is_local) F(is_live) END
BEGIN(coupler_physics::end_parameters) F(buffers) F(draw_gear) F(slack) F(buffers_unloading) F(draw_gear_unloading) F(damping)
    F(link_stiffness) F(crush_force) F(solid_restitution) F(link) END
BEGIN(coupler_physics::pair_state) F(draw_gear) F(buffers) F(elongation) F(gap) F(stop) F(stop_force) END
BEGIN(collision::end_definition) F(peak) F(plateau) F(onset) F(densify) F(hardening) F(ceiling) F(limit) F(crash_zone)
    F(anticlimber) F(buffer_height) F(buffers) END
BEGIN(collision::contact_energy) F(m_absorbed) F(m_crushed) F(m_inside) END
BEGIN(bufferstop::installation) F(stop) F(now) F(track) F(end) F(source) END
BEGIN(bufferstop::notice) F(vehicle) F(track) F(result) F(velocity) END
BEGIN(EngineHeat) F(cooling) F(auxiliary_water_circuit) F(fan_speed) F(fan_stages) F(kw) F(kv) F(kfe) F(kfs) F(kfo) F(kfo2)
    F(water) F(water_aux) F(oil) F(engine) F(PA) F(rpmw) F(rpmwz) F(zaluzje1) F(rpmw2) F(rpmwz2) F(zaluzje2) F(Te) F(Ts) F(To)
    F(Tsr) F(Twy) F(Tsr2) F(Twy2) F(temperatura1) F(temperatura2) F(powerfactor) F(engine_max_temp) F(engine_is_hot) END
BEGIN(InductionMotorWinding) F(currentPerSlip) F(maxSlipFrequency) F(polePairs) F(voltsPerHertz) F(torquePerCurrent)
    F(fieldCurrentRatio) END
BEGIN(InductionMotorConverter) F(maxLinkVoltage) F(brakingLinkVoltage) F(voltageDrop) F(noLoadCurrent) F(voltsPerHertz)
    F(brakingVoltsPerHertz) END
BEGIN(InductionMotorTraction) F(startingForce) F(forceDropPerSpeed) F(maxPower) F(maxCurrent) END
BEGIN(InductionMotorBraking) F(maxForce) F(maxPower) F(offSpeed) F(fullSpeed) F(cylinderPressureGain) F(maxEpDeceleration) END
BEGIN(InductionMotorState) F(absoluteMaxForce) F(maxForce) F(fullForce) F(force) F(forceDemand) F(slipShare) F(slipFrequency)
    F(supplyFrequency) F(criticalFrequency) F(linkVoltage) F(voltage) F(flux) F(torqueCurrent) F(fieldCurrent) F(torque)
    F(lineCurrent) F(currentLimit) F(powerLimit) F(mechanicalPower) F(electricalPower) F(efficiency) END
BEGIN(Inverter) F(Freal) F(Request) F(IsActive) F(Activate) F(Error) F(Failure_Drive) F(Failure_Const) END
BEGIN(derailment::stretch) F(m_distance) END
BEGIN(derail_motion::vehicle_shape) F(length) F(width) F(height) F(centre_of_gravity) F(contact_spacing) F(base) F(flexibility)
    F(roll_centre) F(mass) END
BEGIN(derail_motion::scatter) F(departure) F(yaw) F(yaw_rate) F(friction_front) F(friction_rear) F(dig_in) F(dig_in_time)
    F(dig_in_friction) F(dig_in_side) END
BEGIN(derail_motion::body::end_load) F(force) F(along) F(across) END
BEGIN(derail_motion::pose) F(position) F(front) F(left) F(up) F(crushed_front) F(crushed_rear) END
BEGIN(road_motion::Demand) F(speed) F(acceleration) F(power) END
BEGIN(road_motion::Limits) F(acceleration) F(drive) F(power) F(braking) F(speed) END
BEGIN(coupler_physics::spring_curve) F(stiffness) F(travel) F(progression) END
BEGIN(coupler_physics::link_strength) F(yield) F(ultimate) F(hardening) F(breakable) END
BEGIN(coupler_physics::hysteresis) F(force) F(deflection) END
BEGIN(bufferstop::definition) F(type) F(setback) F(height) F(buffer_energy) F(buffer_stroke) F(absorber_force) F(absorber_stroke)
    F(elements) F(runout) F(body_mass) F(frame) F(demolish) F(stiffness) F(restitution) END
BEGIN(bufferstop::state) F(absorber) F(slid) F(crush) F(demolished) F(overrun) F(climbed) F(peak_force) F(absorbed) F(elastic)
    F(sliding) END
BEGIN(EngineHeat::fluid_circuit_t) F(config) F(is_cold) F(is_warm) F(is_hot) F(is_flowing) END
BEGIN(collision::crush_curve) F(peak) F(plateau) F(onset) F(densify) F(hardening) F(ceiling) F(limit) END
BEGIN(EngineHeat::fluid_circuit_t::circuit_config_t) F(temp_min) F(temp_max) F(temp_cooling) F(temp_cooling_off) F(temp_flow)
    F(shutters) END
BEGIN(door_wings::fold_state) F(begun) F(opening) F(hold_done) F(hold_left) F(rock) F(times) F(rocking) END
BEGIN(door_wings::fold_times) F(open) F(close) F(hold) END
BEGIN(door_wings::fold_rocking) F(amplitude) F(frequency) F(phase) END
