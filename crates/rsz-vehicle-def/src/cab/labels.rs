// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/setup.cpp
//! The names of the controls, the indicators and the lamps of a cab, with their keys in the `.mmd`.

/// An enum whose values are keys of the `.mmd`, and families of keys with a number in them.
macro_rules! labels {
    (
        $(#[$meta:meta])*
        $enum:ident { $($name:ident $key:literal,)* }
        $( $(#[$family_meta:meta])* $family:ident $before:literal $after:literal $first:literal..$end:literal, )*
        $( ; later { $($late:ident $late_key:literal,)* } )?
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
        pub enum $enum {
            $( #[doc = concat!("`", $key, "`")] $name, )*
            $( $(#[$family_meta])* $family(u8), )*
            // behind the families, for the numbers of those before to stay in what was saved
            $( $( #[doc = concat!("`", $late_key, "`")] $late, )* )?
        }

        impl $enum {
            /// All of them.
            pub fn all() -> Vec<Self> {
                let mut all = vec![$(Self::$name,)*];
                $( all.extend(($first..$end).map(|number: u8| Self::$family(number - $first))); )*
                $( all.extend([$(Self::$late,)*]); )?
                all
            }

            /// The one with that key, in lower case.
            pub fn from_key(key: &str) -> Option<Self> {
                match key {
                    $( $key => return Some(Self::$name), )*
                    $( $( $late_key => return Some(Self::$late), )* )?
                    _ => {}
                }
                $(
                    if let Some(number) = numbered(key, $before, $after)
                        && ($first..$end).contains(&number)
                    {
                        return Some(Self::$family(number - $first));
                    }
                )*
                None
            }

            /// Its key.
            pub fn key(self) -> String {
                match self {
                    $( Self::$name => $key.to_owned(), )*
                    $( Self::$family(number) => format!("{}{}{}", $before, u16::from(number) + $first, $after), )*
                    $( $( Self::$late => $late_key.to_owned(), )* )?
                }
            }
        }
    };
}

/// The number between the two parts of a key, written as numbers are.
fn numbered(key: &str, before: &str, after: &str) -> Option<u8> {
    let digits = key.strip_prefix(before)?.strip_suffix(after)?;
    let number = digits.parse().ok()?;
    (digits == format!("{number}")).then_some(number)
}

labels! {
    /// A control of a cab which the driver moves, or an indicator which only shows. Those in families count from 0.
    Control {
        JointCtrl "jointctrl:",
        MainCtrl "mainctrl:",
        ScndCtrl "scndctrl:",
        DirKey "dirkey:",
        BrakeCtrl "brakectrl:",
        LocalBrake "localbrake:",
        AlarmChain "alarmchain:",
        BrakeProfileSwitch "brakeprofile_sw:",
        BrakeProfileGSwitch "brakeprofileg_sw:",
        BrakeProfileRSwitch "brakeprofiler_sw:",
        BrakeOpModeSwitch "brakeopmode_sw:",
        MaxCurrentSwitch "maxcurrent_sw:",
        EmergencyMotorsSwitch "emergencymotors_sw:",
        EmergencyExcitationSwitch "emergencyexcitation_sw:",
        CoolingAutoSwitch "coolingauto_sw:",
        WaterShuttersSwitch "watershutters_sw:",
        OilShuttersSwitch "oilshutters_sw:",
        RadiatorFanSwitch "radiatorfan_sw:",
        AutoRelaySwitch "autorelay_sw:",
        MainOffButton "main_off_bt:",
        MainOnButton "main_on_bt:",
        MainBSwitch "mainb_sw:",
        MainBOffButton "mainb_off_bt:",
        MainBOnButton "mainb_on_bt:",
        MainCSwitch "mainc_sw:",
        MainCOffButton "mainc_off_bt:",
        MainCOnButton "mainc_on_bt:",
        SecurityResetButton "security_reset_bt:",
        ShpResetButton "shp_reset_bt:",
        ReleaserButton "releaser_bt:",
        SpringBrakeOnButton "springbrakeon_bt:",
        SpringBrakeOffButton "springbrakeoff_bt:",
        UniversalBrake1Button "universalbrake1_bt:",
        UniversalBrake2Button "universalbrake2_bt:",
        UniversalBrake3Button "universalbrake3_bt:",
        EpBrakeButton "epbrake_bt:",
        SandButton "sand_bt:",
        AutoSandAllowSwitch "autosandallow_sw:",
        AntislipButton "antislip_bt:",
        HornButton "horn_bt:",
        HornLowButton "hornlow_bt:",
        HornHighButton "hornhigh_bt:",
        WhistleButton "whistle_bt:",
        HelperButton "helper_bt:",
        FuseButton "fuse_bt:",
        ConverterFuseButton "converterfuse_bt:",
        StlinOffButton "stlinoff_bt:",
        DoorPermitPresetSwitch "doorpermitpreset_sw:",
        DoorLeftSwitch "door_left_sw:",
        DoorRightSwitch "door_right_sw:",
        DoorLeftOnSwitch "doorlefton_sw:",
        DoorRightOnSwitch "doorrighton_sw:",
        DoorLeftOffSwitch "doorleftoff_sw:",
        DoorRightOffSwitch "doorrightoff_sw:",
        DoorAllOnSwitch "doorallon_sw:",
        DepartureSignalButton "departure_signal_bt:",
        UpperLightSwitch "upperlight_sw:",
        LeftLightSwitch "leftlight_sw:",
        RightLightSwitch "rightlight_sw:",
        DimHeadlightsSwitch "dimheadlights_sw:",
        LeftEndSwitch "leftend_sw:",
        RightEndSwitch "rightend_sw:",
        LightsSwitch "lights_sw:",
        ModernDimmerSwitch "moderndimmer_sw:",
        RearUpperLightSwitch "rearupperlight_sw:",
        RearLeftLightSwitch "rearleftlight_sw:",
        RearRightLightSwitch "rearrightlight_sw:",
        RearLeftEndSwitch "rearleftend_sw:",
        RearRightEndSwitch "rearrightend_sw:",
        CompressorSwitch "compressor_sw:",
        CompressorLocalSwitch "compressorlocal_sw:",
        CompressorListSwitch "compressorlist_sw:",
        ConverterSwitch "converter_sw:",
        ConverterLocalSwitch "converterlocal_sw:",
        ConverterOffSwitch "converteroff_sw:",
        MainSwitch "main_sw:",
        WaterPumpBreakerSwitch "waterpumpbreaker_sw:",
        WaterPumpSwitch "waterpump_sw:",
        WaterHeaterBreakerSwitch "waterheaterbreaker_sw:",
        WaterHeaterSwitch "waterheater_sw:",
        Water1TempB "water1tempb:",
        WaterCircuitsLinkSwitch "watercircuitslink_sw:",
        FuelPumpSwitch "fuelpump_sw:",
        OilPumpSwitch "oilpump_sw:",
        OilFuelPumpSwitch "oilfuelpump_sw:",
        TractionModeSwitch "tractionmode_sw:",
        GensetSwitch "genset_sw:",
        GensetOnButton "genset_on_bt:",
        GensetOffButton "genset_off_bt:",
        OilPressB "oilpressb:",
        MotorBlowersFrontSwitch "motorblowersfront_sw:",
        MotorBlowersRearSwitch "motorblowersrear_sw:",
        MotorBlowersAllOffSwitch "motorblowersalloff_sw:",
        RadioChannelSwitch "radiochannel_sw:",
        RadioChannelPrevSwitch "radiochannelprev_sw:",
        RadioChannelNextSwitch "radiochannelnext_sw:",
        RadioStopSwitch "radiostop_sw:",
        RadioTestSwitch "radiotest_sw:",
        RadioCall1Switch "radiocall1_sw:",
        RadioCall3Switch "radiocall3_sw:",
        RadioVolumeSwitch "radiovolume_sw:",
        RadioVolumePrevSwitch "radiovolumeprev_sw:",
        RadioVolumeNextSwitch "radiovolumenext_sw:",
        RadioOnSwitch "radioon_sw:",
        RadioOffSwitch "radiooff_sw:",
        RadioFuseOnSwitch "radiofuseon_sw:",
        RadioFuseOffSwitch "radiofuseoff_sw:",
        PantAllOffSwitch "pantalloff_sw:",
        PantSelectedSwitch "pantselected_sw:",
        PantSelectedOffSwitch "pantselectedoff_sw:",
        PantValvesSwitch "pantvalves_sw:",
        PantCompressorSwitch "pantcompressor_sw:",
        PantCompressorValveSwitch "pantcompressorvalve_sw:",
        TrainHeatingSwitch "trainheating_sw:",
        SignallingSwitch "signalling_sw:",
        DoorSignallingSwitch "door_signalling_sw:",
        NextCurrentSwitch "nextcurrent_sw:",
        InstrumentLightSwitch "instrumentlight_sw:",
        DashboardLightSwitch "dashboardlight_sw:",
        TimetableLightSwitch "timetablelight_sw:",
        CabLightDimSwitch "cablightdim_sw:",
        CompartmentLightsSwitch "compartmentlights_sw:",
        CompartmentLightsOnSwitch "compartmentlightson_sw:",
        CompartmentLightsOffSwitch "compartmentlightsoff_sw:",
        BatterySwitch "battery_sw:",
        BatteryOnSwitch "batteryon_sw:",
        BatteryOffSwitch "batteryoff_sw:",
        CabActivationSwitch "cabactivation_sw:",
        DistanceCounterSwitch "distancecounter_sw:",
        PantValvesUpdateButton "pantvalvesupdate_bt:",
        PantValvesOffButton "pantvalvesoff_bt:",
        WipersSwitch "wipers_sw:",
        TempomatSwitch "tempomat_sw:",
        TempomatOffSwitch "tempomatoff_sw:",
        SpeedIncButton "speedinc_bt:",
        SpeedDecButton "speeddec_bt:",
        SpeedCtrlPowerIncButton "speedctrlpowerinc_bt:",
        SpeedCtrlPowerDecButton "speedctrlpowerdec_bt:",
        DoorLeftPermitSwitch "doorleftpermit_sw:",
        DoorRightPermitSwitch "doorrightpermit_sw:",
        DoorAllOffSwitch "dooralloff_sw:",
        DoorStepSwitch "doorstep_sw:",
        DirForwardButton "dirforward_bt:",
        DirNeutralButton "dirneutral_bt:",
        DirBackwardButton "dirbackward_bt:",
        DoorModeSwitch "doormode_sw:",
        CoolingFansSwitch "coolingfans_sw:",
        PantFrontSwitch "pantfront_sw:",
        PantRearSwitch "pantrear_sw:",
        PantFrontOffSwitch "pantfrontoff_sw:",
        PantRearOffSwitch "pantrearoff_sw:",
        RadioSwitch "radio_sw:",
        RadioFuseSwitch "radiofuse_sw:",
        CabLightSwitch "cablight_sw:",
        SpringBrakeToggleButton "springbraketoggle_bt:",
        CouplingDisconnectSwitch "couplingdisconnect_sw:",
        CouplingDisconnectBackSwitch "couplingdisconnectback_sw:",
        MirrorsSwitch "mirrors_sw:",
        ManualBrake "manualbrake:",
        PantSelectSwitch "pantselect_sw:",
        FmRadioSwitch "fmradio_sw:",
        FmRadioVolumeSwitch "fmradiovolume_sw:",
        FmRadioTuneSwitch "fmradiotune_sw:",
        FmRadioScale "fmradioscale:",
        MainCtrlAct "mainctrlact:",
        Tachometer "tachometer:",
        TachometerB "tachometerb:",
        TachometerSteady "tachometern:",
        TachometerDigital "tachometerd:",
        Current1 "hvcurrent1:",
        Current1B "hvcurrent1b:",
        Current2 "hvcurrent2:",
        Current2B "hvcurrent2b:",
        Current3 "hvcurrent3:",
        Current3B "hvcurrent3b:",
        TotalCurrent "hvcurrent:",
        TotalCurrentB "hvcurrentb:",
        BrakeCylinderPressure "brakepress:",
        BrakeCylinderPressureB "brakepressb:",
        BrakePipePressure "pipepress:",
        BrakePipePressureB "pipepressb:",
        MainPipePressure "scndpress:",
        ControlReservoirPressure "limpipepress:",
        PantographPressureCntrl "cntrlpress:",
        SpringBrakePressure "springbrakepress:",
        EpBrakeForce "epctrlvalue:",
        MainReservoirPressure "compressor:",
        MainReservoirPressureB "compressorb:",
        OilPressure "oilpress:",
        GensetFuelLevel "gensetfuellevel:",
        OilTemperature "oiltemp:",
        Water1Temperature "water1temp:",
        Water2Temperature "water2temp:",
        PantographPressure "pantpress:",
        SecondUnitCurrent1 "hvbcurrent1:",
        SecondUnitCurrent2 "hvbcurrent2:",
        SecondUnitCurrent3 "hvbcurrent3:",
        SecondUnitTotalCurrent "hvbcurrent:",
        ClockSeconds "clock_seconds:",
        EngineVoltage "evoltage:",
        HighVoltage "hvoltage:",
        LowVoltage "lvoltage:",
        EngineRevolutions1 "enrot1m:",
        EngineRevolutions2 "enrot2m:",
        EngineRevolutions3 "enrot3m:",
        ClutchPressure "engageratio:",
        MainGearStatus "maingearstatus:",
        IgnitionKey "ignitionkey:",
        Odometer "distcounter:",
        ShuntModePower "shuntmodepower:",
        HeatingVoltage "heatingvoltage:",
        HeatingCurrent "heatingcurrent:",
    }
    /// `universal0:` to `universal29:`
    Universal "universal" ":" 0..30,
    /// `inverterenable1_bt:` to `inverterenable12_bt:`
    InverterEnableButton "inverterenable" "_bt:" 1..13,
    /// `inverterdisable1_bt:` to `inverterdisable12_bt:`
    InverterDisableButton "inverterdisable" "_bt:" 1..13,
    /// `invertertoggle1_bt:` to `invertertoggle12_bt:`
    InverterToggleButton "invertertoggle" "_bt:" 1..13,
    /// `speedbutton0:` to `speedbutton9:`
    SpeedButton "speedbutton" ":" 0..10,
    /// `relayreset1_bt:` to `relayreset3_bt:`
    RelayResetButton "relayreset" "_bt:" 1..4,
    /// `wiper1_sw:` to `wiper4_sw:`
    WiperSwitch "wiper" "_sw:" 1..5,
    /// `wiper1cutoff_sw:` to `wiper4cutoff_sw:`
    WiperCutOffSwitch "wiper" "cutoff_sw:" 1..5,
    /// `wiper1drive:` to `wiper4drive:`
    WiperDrive "wiper" "drive:" 1..5,
    /// `wiper1reducer:` to `wiper4reducer:`
    WiperReducer "wiper" "reducer:" 1..5,
    // those of a steam locomotive are RuSzyna's own: the original has none
    ; later {
        SteamRegulator "steamregulator:",
        SteamReverser "steamreverser:",
        SteamCocks "steamcocks_sw:",
        SteamBlower "steamblower:",
        SteamDampers "steamdampers:",
        SteamFireDoor "steamfiredoor:",
        SteamFiring "steamfiring:",
        SteamLiveInjector "steaminjector1:",
        SteamExhaustInjector "steaminjector2:",
        SteamBlowdown "steamblowdown:",
        SteamRake "steamrake_bt:",
        SteamFiremanSwitch "steamfireman_sw:",
        BoilerPressure "boilerpress:",
        SteamChestPressure "steamchestpress:",
        WaterGlass "waterglass:",
        Superheat "superheat:",
        SteamTemperature "steamtemp:",
        TenderWater "tenderwater:",
        TenderCoal "tendercoal:",
    }
}

labels! {
    /// A lamp of a cab. Those in families count from 0.
    Lamp {
        MaxFt "i-maxft:",
        MaxFtt "i-maxftt:",
        Radio "i-radio:",
        RadioMessage "i-radiomessage:",
        RadioStop "i-radiostop:",
        ManualBrake "i-manual_brake:",
        DoorBlocked "i-door_blocked:",
        DoorBlockedOff "i-door_blockedoff:",
        Slippery "i-slippery:",
        Contactors "i-contactors:",
        ConvOvld "i-conv_ovld:",
        Converter "i-converter:",
        ConverterOff "i-converteroff:",
        ConverterAOff "i-converteraoff:",
        ConverterB "i-converterb:",
        ConverterBOff "i-converterboff:",
        DiffRelay "i-diff_relay:",
        DiffRelay2 "i-diff_relay2:",
        MotorOvld "i-motor_ovld:",
        TrainControl "i-train_controll:",
        BrakeDelayR "i-brake_delay_r:",
        MainBreaker "i-mainbreaker:",
        MainBreakerB "i-mainbreakerb:",
        MainBreakerOff "i-mainbreakeroff:",
        MainBreakerBOff "i-mainbreakerboff:",
        MainBreakerReady "i-mainbreakerready:",
        MainBreakerBlinking "i-mainbreakerblinking:",
        VentOvld "i-vent_ovld:",
        CompOvld "i-comp_ovld:",
        OilOverheat "i-oil_overheat:",
        LoadOff "i-loadoff:",
        WaterOverheat "i-water_overheat:",
        WaterAuxOverheat "i-wateraux_overheat:",
        EngineOverheat "i-engine_overheat:",
        Resistors "i-resistors:",
        NoResistors "i-no_resistors:",
        NoResistorsB "i-no_resistors_b:",
        HighCurrent "i-highcurrent:",
        VentTrim "i-vent_trim:",
        MotorBlowers "i-motorblowers:",
        CoolingFans "i-coolingfans:",
        LouvresClosed "i-louvresclosed:",
        Tempomat "i-tempomat:",
        DistanceCounter "i-distancecounter:",
        TrainHeating "i-trainheating:",
        SecurityAware "i-security_aware:",
        SecurityCabSignal "i-security_cabsignal:",
        SecurityAwareCabSignal "i-security_aware_cabsignal:",
        DoorLeft "i-door_left:",
        DoorRight "i-door_right:",
        DepartureSignal "i-departure_signal:",
        Reserve "i-reserve:",
        Scnd "i-scnd:",
        HydroLockup "i-hydrolockup:",
        Braking "i-braking:",
        BrakingOff "i-brakingoff:",
        DynamicBrake "i-dynamicbrake:",
        BrakeProfileG "i-brakeprofileg:",
        BrakeProfileP "i-brakeprofilep:",
        BrakeProfileR "i-brakeprofiler:",
        SpringBrakeActive "i-springbrakeactive:",
        SpringBrakeInactive "i-springbrakeinactive:",
        BrakingEzt "i-braking-ezt:",
        BrakingEzt2 "i-braking-ezt2:",
        Compressor "i-compressor:",
        CompressorB "i-compressorb:",
        CompressorOff "i-compressoroff:",
        CompressorBOff "i-compressorboff:",
        FuelPumpOff "i-fuelpumpoff:",
        OilPump "i-oilpump:",
        Genset "i-genset:",
        GensetStart "i-gensetstart:",
        GensetB "i-gensetb:",
        GensetFuel "i-gensetfuel:",
        TractionGenset "i-tractiongenset:",
        TractionCatenary "i-tractioncatenary:",
        VoltBrake "i-voltbrake:",
        ResistorsB "i-resistorsb:",
        ContactorsB "i-contactorsb:",
        ConvOvldB "i-conv_ovldb:",
        HVoltageB "i-hvoltageb:",
        Malfunction "i-malfunction:",
        MalfunctionB "i-malfunctionb:",
        Forward "i-forward:",
        Backward "i-backward:",
        Neutral "i-neutral:",
        UpperLight "i-upperlight:",
        LeftLight "i-leftlight:",
        RightLight "i-rightlight:",
        LeftEnd "i-leftend:",
        RightEnd "i-rightend:",
        RearUpperLight "i-rearupperlight:",
        RearLeftLight "i-rearleftlight:",
        RearRightLight "i-rearrightlight:",
        RearLeftEnd "i-rearleftend:",
        RearRightEnd "i-rearrightend:",
        DashboardLight "i-dashboardlight:",
        TimetableLight "i-timetablelight:",
        CabActivated "i-cabactived:",
        AklVents "i-aklvents:",
        CompressorAny "i-compressorany:",
        EdEnabled "i-edenabled",
        Doors "i-doors:",
        DoorPermitLeft "i-doorpermit_left:",
        DoorPermitRight "i-doorpermit_right:",
        DoorPermitAny "i-doorpermit_any:",
        DoorStep "i-doorstep:",
        MainPipeLock "i-mainpipelock:",
        Battery "i-battery:",
        CabLight "i-cablight:",
        CompartmentLights "i-compartmentlights:",
        InstrumentLight "i-instrumentlight:",
        InstrumentLightM "i-instrumentlight_m:",
        InstrumentLightC "i-instrumentlight_c:",
        InstrumentLightA "i-instrumentlight_a:",
        InstrumentLightL "i-instrumentlight_l:",
    }
    /// `i-scnd1:` to `i-scnd4:`
    ScndStep "i-scnd" ":" 1..5,
    /// `i-gear1:` and `i-gear2:`
    Gear "i-gear" ":" 1..3,
    /// `i-universal0:` to `i-universal9:`
    Universal "i-universal" ":" 0..10,
}

impl Control {
    /// There is one of it in a cab: a later definition takes the place of an earlier one, unless it is marked as its
    /// duplicate. The others can be defined as often as one likes, and all of them work.
    pub fn is_single(self) -> bool {
        use Control as C;
        #[rustfmt::skip]
        let many = matches!(
            self,
            C::DoorModeSwitch | C::CoolingFansSwitch | C::PantFrontSwitch | C::PantRearSwitch | C::PantFrontOffSwitch
                | C::PantRearOffSwitch | C::RadioSwitch | C::RadioFuseSwitch | C::CabLightSwitch | C::SpringBrakeToggleButton
                | C::CouplingDisconnectSwitch | C::CouplingDisconnectBackSwitch | C::MirrorsSwitch | C::ManualBrake
                | C::PantSelectSwitch | C::FmRadioSwitch | C::FmRadioVolumeSwitch | C::FmRadioTuneSwitch | C::FmRadioScale
                | C::Tachometer | C::TachometerB | C::TachometerSteady | C::TachometerDigital | C::Current1 | C::Current1B
                | C::Current2 | C::Current2B | C::Current3 | C::Current3B | C::TotalCurrent | C::TotalCurrentB
                | C::OilPressure | C::GensetFuelLevel | C::OilTemperature | C::Water1Temperature | C::Water2Temperature
                | C::HighVoltage | C::EngineRevolutions1 | C::EngineRevolutions2 | C::EngineRevolutions3 | C::ClutchPressure
                | C::Odometer | C::ShuntModePower | C::HeatingVoltage | C::HeatingCurrent | C::WaterGlass | C::Superheat
                | C::SteamTemperature | C::TenderWater | C::TenderCoal
        );
        !(many || self.is_pressure())
    }

    /// The gauge of a pressure, whose scale is given for one of ten units: for 0.1 MPa and not for 1 MPa.
    pub fn is_pressure(self) -> bool {
        matches!(
            self,
            Self::BrakeCylinderPressure
                | Self::BrakeCylinderPressureB
                | Self::BrakePipePressure
                | Self::BrakePipePressureB
                | Self::MainPipePressure
                | Self::ControlReservoirPressure
                | Self::PantographPressureCntrl
                | Self::SpringBrakePressure
                | Self::EpBrakeForce
                | Self::MainReservoirPressure
                | Self::MainReservoirPressureB
                | Self::PantographPressure
                | Self::BoilerPressure
                | Self::SteamChestPressure
        )
    }
}

impl Lamp {
    /// There is one of it in a cab, as [`Control::is_single`] says.
    pub fn is_single(self) -> bool {
        !matches!(
            self,
            Self::Doors
                | Self::DoorPermitLeft
                | Self::DoorPermitRight
                | Self::DoorPermitAny
                | Self::DoorStep
                | Self::MainPipeLock
                | Self::Battery
                | Self::CabLight
                | Self::CompartmentLights
        )
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_key_gives_its_control_and_its_lamp() {
        let controls = Control::all();
        let lamps = Lamp::all();
        assert!(
            controls
                .iter()
                .all(|control| Control::from_key(&control.key()) == Some(*control))
        );
        assert!(
            lamps
                .iter()
                .all(|lamp| Lamp::from_key(&lamp.key()) == Some(*lamp))
        );
        let keys: BTreeSet<String> = controls
            .iter()
            .map(|control| control.key())
            .chain(lamps.iter().map(|lamp| lamp.key()))
            .collect();
        assert_eq!(keys.len(), controls.len() + lamps.len());
    }

    #[test]
    fn a_family_has_its_numbers_and_no_others() {
        assert_eq!(Control::from_key("universal29:"), Some(Control::Universal(29)));
        assert_eq!(Control::from_key("universal30:"), None);
        assert_eq!(Control::from_key("universal07:"), None);
        assert_eq!(
            Control::from_key("inverterenable1_bt:"),
            Some(Control::InverterEnableButton(0))
        );
        assert_eq!(Control::from_key("inverterenable0_bt:"), None);
        assert_eq!(
            Control::from_key("wiper2cutoff_sw:"),
            Some(Control::WiperCutOffSwitch(1))
        );
        assert_eq!(
            Control::from_key("wiper4reducer:"),
            Some(Control::WiperReducer(3))
        );
        assert_eq!(Lamp::from_key("i-scnd:"), Some(Lamp::Scnd));
        assert_eq!(Lamp::from_key("i-scnd4:"), Some(Lamp::ScndStep(3)));
        // the only key without a colon
        assert_eq!(Lamp::from_key("i-edenabled"), Some(Lamp::EdEnabled));
    }
}
