// SPDX-License-Identifier: MPL-2.0
// Made by fields/generate.py: the members of the structures of the physics of MaSzyna, for reflect.h
BEGIN(physics::Atp) F(config) F(shp) F(etcs) F(demand) END
BEGIN(physics::Vehicle::AtpOrdersFollowed) F(pantographsDown) END
BEGIN(physics::Atp::Config) F(shp) F(etcsLevel1) F(etcsLevel2) F(antennaLocation) F(tractionCutOff) F(etcsTrainInterface)
    F(maxSpeed) END
BEGIN(physics::EtcsOnboard) BASE(physics::AtpUnit) F(config) F(powered) F(powerUpTimer) F(clock) F(mode) F(level) F(storedLevel)
    F(start) F(acks) F(driverId) F(trainRunningNumber) F(train) F(entered) F(brakeRegime) F(trainDataValid) F(radioBlockCentre)
    F(radio) F(radioTimer) F(authorityRequested) F(staffResponsible) F(odometer) F(speed) F(measuredAcceleration) F(acceleration)
    F(cab) F(hasAuthority) F(authority) F(staticProfile) F(gradients) F(modeAreas) F(restrictions) F(crossings)
    F(trackConditions) F(hasTransition) F(transition) F(transitionAckDue) F(transitionAckFrom) F(overrideActive) F(overrideFrom)
    F(overrideTimer) F(postTripFrom) F(farthest) F(runaway) F(postTripBack) F(supervisor) F(supervisorDirty) F(preparedTargets)
    F(supervision) F(brakes) F(serviceForAcknowledgement) F(lastRadio) F(contactLost) F(emergencyStopped)
    F(emergencyForAcknowledgement) F(modeAreaAsked) F(test) F(messages) F(messageCounter) F(informationSound)
    F(timeToIndicationTarget) END
BEGIN(physics::AtpDemand) F(emergencyBrake) F(serviceBrake) F(tractionCutOff) F(lowerPantographs) END
BEGIN(physics::AtpUnit) END
BEGIN(physics::EtcsOnboard::Config) F(level1) F(level2) F(nationalSystem) F(tractionCutOff) F(maxSpeed) F(trainInterface)
    F(antenna) END
BEGIN(physics::EtcsOnboard::Asked) F(kind) F(since) END
BEGIN(physics::EtcsTrainData) F(category) F(length) F(brakePercentage) F(maxSpeed) F(axleLoad) F(airtight) F(loadingGauge) END
BEGIN(physics::EtcsOnboard::StaffResponsible) F(speed) F(distance) F(from) END
BEGIN(physics::EtcsMovementAuthority) F(endOfAuthority) F(targetSpeed) F(releaseSpeed) F(dangerPoint) F(received) END
BEGIN(physics::EtcsSpeedStep) F(start) F(speed) END
BEGIN(physics::EtcsGradientStep) F(start) F(gradient) END
BEGIN(physics::EtcsModeArea) F(mode) F(start) F(length) F(speed) END
BEGIN(physics::EtcsSpeedRestriction) F(start) F(length) F(speed) F(id) END
BEGIN(physics::EtcsOnboard::Crossing) F(crossing) F(passing) F(passingFrom) END
BEGIN(physics::EtcsTrackConditions) F(conditions) F(front) F(tractionInForce) END
BEGIN(physics::EtcsLevelTransition) F(level) F(at) F(rbc) F(acknowledgeWindow) F(alternatives) END
BEGIN(physics::EtcsSupervisor) F(model) F(curves) END
BEGIN(physics::EtcsTarget) F(kind) F(location) F(speed) F(release) END
BEGIN(physics::EtcsSupervision) F(status) F(monitoring) F(targetMonitoring) F(serviceBrake) F(emergencyBrake) F(warning)
    F(permitted) F(warningSpeed) F(sbi) F(ebi) F(targetSpeed) F(targetLocation) F(targetDistance) F(releaseSpeed)
    F(indicationDistance) F(timeToIndication) END
BEGIN(physics::EtcsOnboard::Brakes) F(service) F(emergency) F(tractionCutOff) F(supervisionService) END
BEGIN(physics::EtcsOnboard::TestState) F(result) F(phase) F(timer) F(firstPassed) F(secondPassed) END
BEGIN(physics::EtcsOnboard::StoredMessage) F(shown) F(until) F(endAt) F(confirm) END
BEGIN(physics::EtcsLevelCrossing) F(id) F(start) F(length) F(isProtected) F(speed) F(stopArea) END
BEGIN(physics::EtcsTrackConditions::Stored) F(condition) F(phase) F(endedAt) END
BEGIN(physics::EtcsBrakeModel) F(train) F(tractionCutOff) END
BEGIN(physics::EtcsSupervisor::Curve) F(target) F(curve) END
BEGIN(physics::EtcsTextMessage) F(id) F(code) F(important) F(acknowledge) END
BEGIN(physics::EtcsTrackCondition) F(kind) F(start) F(length) F(value) END
BEGIN(physics::EtcsBrakingCurve) F(points) F(foot) F(footSpeed) END
BEGIN(physics::EtcsBrakingCurve::Point) F(location) F(speed) END
