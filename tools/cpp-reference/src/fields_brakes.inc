// SPDX-License-Identifier: MPL-2.0
// Made by fields/generate.py: the members of the structures of the physics of MaSzyna, for reflect.h
BEGIN(TCoupling) F(SpringKB) F(DmaxB) F(FmaxB) F(SpringKC) F(DmaxC) F(FmaxC) F(beta) F(CouplerType) F(AutomaticCouplingFlag)
    F(AllowedFlag) F(PowerFlag) F(PowerCoupling) F(AutomaticCouplingAllowed) F(CouplingFlag) F(ConnectedNr) F(CForce) F(Dist)
    F(CheckCollision) F(stretch_duration) F(broken) F(adapter_length) F(adapter_height) F(adapter_type) F(power_high)
    F(power_110v) F(power_24v) F(physics) F(physics_state) F(collision) F(crush) F(closing) F(hit_handled) F(hit_force)
    F(hit_duration) F(since_crush) F(crush_monitored) F(contact) F(inside_reported) F(sounds) F(Render) F(control_type) END
// left out, pointers: Connected, met
BEGIN(TWest) BASE(TBrake) F(LBP) F(dVP) F(EPS) F(TareM) F(LoadM) F(TareBP) F(LoadC) END
BEGIN(TESt3AL2) BASE(TESt3) F(ImplsRes) F(TareM) F(LoadM) F(TareBP) F(LoadC) END
BEGIN(TESt4R) BASE(TESt) F(RapidStatus) F(ImplsRes) F(RapidTemp) END
BEGIN(TEStED) BASE(TLSt) F(Miedzypoj) F(Nozzles) F(Zamykajacy) F(Przys_blok) F(TareM) F(LoadM) F(TareBP) F(LoadC) END
BEGIN(TEStEP1) BASE(TEStEP2) END
BEGIN(TEStEP2) BASE(TLSt) F(TareM) F(LoadM) F(TareBP) F(LoadC) F(EPS) END
BEGIN(TLSt) BASE(TESt4R) F(rapidOnSpeed) F(rapidOffSpeed) F(rapidStage) F(LBP) F(RM) F(EDFlag) END
BEGIN(TCV1) BASE(TBrake) F(BVM) F(CntrlRes) END
BEGIN(TCV1L_TR) BASE(TCV1) F(ImplsRes) F(LBP) END
BEGIN(TKE) BASE(TBrake) F(ImplsRes) F(CntrlRes) F(Brak2Res) F(RapidStatus) F(BVM) F(TareM) F(LoadM) F(TareBP) F(LoadC) F(RM)
    F(LBP) F(DiscFriction) END
BEGIN(TNESt3) BASE(TBrake) F(CntrlRes) F(Miedzypoj) F(Przekladniki) F(PrzekRapid) F(PrzekPoslizg) F(PrzekED) F(PrzekCiagly)
    F(PrzekPZZ) F(Nozzles) F(BVM) F(Zamykajacy) F(Przys_blok) F(RapidStatus) F(RapidStaly) F(LoadC) F(TareM) F(LoadM) F(TareBP)
    F(HBG300) F(Podskok) F(autom) F(LBP) END
BEGIN(TESt3) BASE(TESt) END
BEGIN(TESt) BASE(TBrake) F(CntrlRes) F(BVM) END
BEGIN(TBrake) F(BrakeCyl) F(BrakeRes) F(ValveRes) F(BCN) F(BCM) F(BCA) F(BrakeDelays) F(BrakeDelayFlag) F(FM) F(Material)
    F(WeatherFactor) F(MaxBP) F(BA) F(NBpA) F(SizeBR) F(SizeBC) F(DCV) F(ASBP) F(RV) F(UniversalFlag) F(BrakeStatus) F(SoundFlag)
    END
BEGIN(TDriverHandle) F(AutoOvrld) F(ManualOvrld) F(ManualOvrldActive) F(UniversalFlag) F(i_bcpno) F(Time) F(TimeEP) F(Sounds) END
BEGIN(TFV4a) BASE(TDriverHandle) F(CP) F(TP) F(RP) END
BEGIN(TFV4aM) BASE(TDriverHandle) F(CP) F(TP) F(RP) F(XP) F(RedAdj) F(Fala) END
BEGIN(TMHZ_EN57) BASE(TDriverHandle) F(CP) F(TP) F(RP) F(RedAdj) F(Fala) F(UnbrakeOverPressure) F(OverloadMaxPressure)
    F(OverloadPressureDecrease) END
BEGIN(TMHZ_K5P) BASE(TDriverHandle) F(CP) F(TP) F(RedAdj) F(Fala) F(UnbrakeOverPressure) F(OverloadMaxPressure)
    F(OverloadPressureDecrease) F(FillingStrokeFactor) END
BEGIN(TMHZ_6P) BASE(TDriverHandle) F(CP) F(TP) F(RedAdj) F(Fala) F(UnbrakeOverPressure) F(OverloadMaxPressure)
    F(OverloadPressureDecrease) F(FillingStrokeFactor) END
BEGIN(TM394) BASE(TDriverHandle) F(CP) F(RedAdj) END
BEGIN(TH14K1) BASE(TDriverHandle) F(CP) F(RedAdj) END
BEGIN(TSt113) BASE(TH14K1) F(EPS) END
BEGIN(KnorrD2) BASE(TDriverHandle) F(equalisingPressure) F(timePressure) F(regulatorAdjustment) END
BEGIN(Ttest) BASE(TDriverHandle) F(CP) END
BEGIN(TFD1) BASE(TDriverHandle) F(MaxBP) F(BP) F(Speed) END
BEGIN(TH1405) BASE(TDriverHandle) F(MaxBP) F(BP) END
BEGIN(TFVel6) BASE(TDriverHandle) F(EPS) F(CP) END
BEGIN(TFVE408) BASE(TDriverHandle) F(EPS) F(CP) END
BEGIN(TPrzeciwposlizg) BASE(TRura) F(Poslizg) END
BEGIN(TRapid) BASE(TPrzekladnik) F(RapidStatus) F(RapidMult) F(DN) F(DL) END
BEGIN(TPrzekCiagly) BASE(TPrzekladnik) F(Mult) END
BEGIN(TPrzek_PZZ) BASE(TPrzekladnik) F(LBP) END
BEGIN(TPrzekZalamany) BASE(TPrzekladnik) END
BEGIN(TPrzekED) BASE(TRura) F(MaxP) END
BEGIN(TBrakeCyl) BASE(TReservoir) END
BEGIN(THeater) F(Grate) F(Boiler) END
BEGIN(TGrateType) F(FuelType) F(GrateSurface) F(FuelTransportSpeed) F(IgnitionTemperature) F(MaxTemperature) END
BEGIN(TBoilerType) F(BoilerVolume) F(BoilerHeatSurface) F(SuperHeaterSurface) F(MaxWaterVolume) F(MinWaterVolume) F(MaxPressure)
    END
BEGIN(TPowerCable) F(PowerTrans) F(SteamPressure) END
BEGIN(TCurrentCollector) F(CollectorsNo) F(MinH) F(MaxH) F(CSW) F(MinV) F(MaxV) F(OVP) F(InsetV) F(MinPress) F(MaxPress)
    F(FakePower) F(PhysicalLayout) F(PantographType) END
BEGIN(TAccumulator) F(MaxCapacity) F(RechargeSource) END
BEGIN(TDimension) F(W) F(L) F(H) END
BEGIN(TSecuritySystem) F(vigilance_enabled) F(cabsignal_enabled) F(radiostop_enabled) F(cabsignal_active) F(pressed) F(enabled)
    F(is_sifa) F(separate_acknowledge) F(cabsignal_lock) F(vigilance_suspended) F(neutral) F(vigilance_timer) F(alert_timer)
    F(press_timer) F(stand_timer) F(velocity) F(power) F(cabactive) F(AwareDelay) F(AwareMinSpeed) F(SoundSignalDelay)
    F(EmergencyBrakeDelay) F(MaxHoldTime) F(CabDependent) F(AwareOffInShuntMode) F(StandAwareDelay) F(StandMaxSpeed)
    F(MagnetLocation) END
BEGIN(TMotorParameters) F(mfi) F(mIsat) F(mfi0) F(fi) F(Isat) F(fi0) F(AutoSwitch) END
BEGIN(TTransmision) F(NToothM) F(NToothW) F(Ratio) F(Efficiency) END
BEGIN(TCommand) F(Command) F(Text) F(Argument) F(Value1) F(Value2) F(couplings) F(Location) END
BEGIN(TTrackShape) F(R) F(Len) F(dHtrack) F(dHrail) F(uneven_curvature) F(uneven_cross) F(buckle_curvature) END
BEGIN(TTrackParam) F(Width) F(friction) F(friction_dry) F(CategoryFlag) F(QualityFlag) F(DamageFlag) F(Velmax) F(snow)
    F(snow_density) END
// left out, pointers: Name
BEGIN(TTractionParam) F(TractionVoltage) F(TractionFreq) F(TractionMaxCurrent) F(TractionResistivity) END
BEGIN(TWeatherParam) F(rain) F(snow) F(temperature) F(wind_along) F(wind_across) F(air_density) END
BEGIN(TLocation) F(X) F(Y) F(Z) END
BEGIN(TReservoir) F(Cap) F(Vol) F(dVol) END
BEGIN(TPrzekladnik) BASE(TReservoir) F(BrakeRes) F(Next) END
BEGIN(TFricMat) END
BEGIN(TRura) BASE(TPrzekladnik) END
BEGIN(TBrakePressure) F(PipePressureVal) F(BrakePressureVal) F(FlowSpeedVal) F(BrakeType) END
BEGIN(TUniversalCtrl) F(mode) F(MinCtrlVal) F(MaxCtrlVal) F(SetCtrlVal) F(SpeedUp) F(SpeedDown) F(ReturnPosition)
    F(NextPosFastInc) F(PrevPosFastDec) END
BEGIN(TScheme) F(Relay) F(R) F(Bn) F(Mn) F(AutoSwitch) F(ScndAct) END
BEGIN(TDEScheme) F(RPM) F(GenPower) F(Umax) F(Imax) END
BEGIN(TFFScheme) F(v) F(freq) END
BEGIN(TMPTRelay) F(Iup) F(Idown) END
BEGIN(TShuntScheme) F(Umin) F(Umax) F(Pmin) F(Pmax) END
