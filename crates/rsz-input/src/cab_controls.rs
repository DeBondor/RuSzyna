// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/drivermouseinput.cpp (default_bindings)
//! Which commands a click on a control of the cab gives.

use crate::command::Command as C;

type Entry = (&'static str, Option<C>, Option<C>);

/// The control as the `.mmd` of a cab names it, then what the left and the right mouse button do.
#[rustfmt::skip]
static CONTROLS: &[Entry] = &[
    ("jointctrl", Some(C::JointControllerSet), None),
    ("mainctrl", Some(C::MasterControllerSet), None),
    ("dynamicbrakectrl", Some(C::DynamicBrakeControllerSet), None),
    ("scndctrl", Some(C::SecondControllerSet), None),
    ("shuntmodepower", Some(C::SecondControllerIncrease), Some(C::SecondControllerDecrease)),
    ("tempomat_sw", Some(C::TempomatToggle), None),
    ("tempomatoff_sw", Some(C::TempomatToggle), None),
    ("dirkey", Some(C::ReverserIncrease), Some(C::ReverserDecrease)),
    ("dirforward_bt", Some(C::ReverserForward), None),
    ("dirneutral_bt", Some(C::ReverserNeutral), None),
    ("dirbackward_bt", Some(C::ReverserBackward), None),
    ("brakectrl", Some(C::TrainBrakeSet), None),
    ("localbrake", Some(C::IndependentBrakeSet), None),
    ("manualbrake", Some(C::ManualBrakeIncrease), Some(C::ManualBrakeDecrease)),
    ("alarmchain", Some(C::AlarmChainToggle), None),
    ("alarmchainon", Some(C::AlarmChainEnable), None),
    ("alarmchainoff", Some(C::AlarmChainDisable), None),
    ("brakeprofile_sw", Some(C::BrakeActingSpeedIncrease), Some(C::BrakeActingSpeedDecrease)),
    ("brakeprofileg_sw", Some(C::BrakeActingSpeedSetCargo), Some(C::BrakeActingSpeedSetPassenger)),
    ("brakeprofiler_sw", Some(C::BrakeActingSpeedSetRapid), Some(C::BrakeActingSpeedSetPassenger)),
    ("brakeopmode_sw", Some(C::TrainBrakeOperationModeIncrease), Some(C::TrainBrakeOperationModeDecrease)),
    ("maxcurrent_sw", Some(C::MotorOverloadRelayThresholdToggle), None),
    ("emergencymotors_sw", Some(C::EmergencyMotorsToggle), None),
    ("emergencyexcitation_sw", Some(C::EmergencyExcitationToggle), None),
    ("coolingauto_sw", Some(C::CoolingAutomaticToggle), None),
    ("watershutters_sw", Some(C::WaterShuttersToggle), None),
    ("oilshutters_sw", Some(C::OilShuttersToggle), None),
    ("radiatorfan_sw", Some(C::RadiatorFanToggle), None),
    ("autorelay_sw", Some(C::NotchingRelayToggle), None),
    ("waterpumpbreaker_sw", Some(C::WaterPumpBreakerToggle), None),
    ("waterpump_sw", Some(C::WaterPumpToggle), None),
    ("waterheaterbreaker_sw", Some(C::WaterHeaterBreakerToggle), None),
    ("waterheater_sw", Some(C::WaterHeaterToggle), None),
    ("fuelpump_sw", Some(C::FuelPumpToggle), None),
    ("oilpump_sw", Some(C::OilPumpToggle), None),
    ("oilfuelpump_sw", Some(C::OilFuelPumpToggle), None),
    ("tractionmode_sw", Some(C::TractionModeToggle), None),
    ("genset_sw", Some(C::GensetToggle), None),
    ("genset_on_bt", Some(C::GensetEnable), None),
    ("genset_off_bt", Some(C::GensetDisable), None),
    ("motorblowersfront_sw", Some(C::MotorBlowersToggleFront), None),
    ("motorblowersrear_sw", Some(C::MotorBlowersToggleRear), None),
    ("motorblowersalloff_sw", Some(C::MotorBlowersDisableAll), None),
    ("coolingfans_sw", Some(C::CoolingFansToggle), None),
    ("main_off_bt", Some(C::LineBreakerOpen), None),
    ("main_on_bt", Some(C::LineBreakerClose), None),
    ("mainb_off_bt", Some(C::LineBreakerOpenB), None),
    ("mainb_on_bt", Some(C::LineBreakerCloseB), None),
    ("mainc_off_bt", Some(C::LineBreakerOpenC), None),
    ("mainc_on_bt", Some(C::LineBreakerCloseC), None),
    ("security_reset_bt", Some(C::AlerterAcknowledge), None),
    ("shp_reset_bt", Some(C::CabSignalAcknowledge), None),
    ("releaser_bt", Some(C::IndependentBrakeBailOff), None),
    ("springbraketoggle_bt", Some(C::SpringBrakeToggle), None),
    ("springbrakeon_bt", Some(C::SpringBrakeEnable), None),
    ("springbrakeoff_bt", Some(C::SpringBrakeDisable), None),
    ("universalbrake1_bt", Some(C::UniversalBrakeButton1), None),
    ("universalbrake2_bt", Some(C::UniversalBrakeButton2), None),
    ("universalbrake3_bt", Some(C::UniversalBrakeButton3), None),
    ("epbrake_bt", Some(C::EpBrakeControlToggle), None),
    ("epbrakeon_bt", Some(C::EpBrakeControlEnable), None),
    ("epbrakeoff_bt", Some(C::EpBrakeControlDisable), None),
    ("sand_bt", Some(C::SandboxActivate), None),
    ("antislip_bt", Some(C::WheelSpinBrakeActivate), None),
    ("horn_bt", Some(C::HornHighActivate), Some(C::HornLowActivate)),
    ("hornlow_bt", Some(C::HornLowActivate), None),
    ("hornhigh_bt", Some(C::HornHighActivate), None),
    ("whistle_bt", Some(C::WhistleActivate), None),
    ("fuse_bt", Some(C::MotorOverloadRelayReset), None),
    ("converterfuse_bt", Some(C::ConverterOverloadRelayReset), None),
    ("relayreset1_bt", Some(C::UniversalRelayReset1), None),
    ("relayreset2_bt", Some(C::UniversalRelayReset2), None),
    ("relayreset3_bt", Some(C::UniversalRelayReset3), None),
    ("stlinoff_bt", Some(C::MotorConnectorsOpen), None),
    ("doorleftpermit_sw", Some(C::DoorPermitLeft), None),
    ("doorrightpermit_sw", Some(C::DoorPermitRight), None),
    ("doorpermitpreset_sw", Some(C::DoorPermitPresetActivateNext), Some(C::DoorPermitPresetActivatePrevious)),
    ("door_left_sw", Some(C::DoorToggleLeft), None),
    ("door_right_sw", Some(C::DoorToggleRight), None),
    ("doorlefton_sw", Some(C::DoorOpenLeft), None),
    ("doorrighton_sw", Some(C::DoorOpenRight), None),
    ("doorleftoff_sw", Some(C::DoorCloseLeft), None),
    ("doorrightoff_sw", Some(C::DoorCloseRight), None),
    ("doorallon_sw", Some(C::DoorOpenAll), None),
    ("dooralloff_sw", Some(C::DoorCloseAll), None),
    ("doorstep_sw", Some(C::DoorStepToggle), None),
    ("doormode_sw", Some(C::DoorModeToggle), None),
    ("mirrors_sw", Some(C::MirrorsToggle), None),
    ("departure_signal_bt", Some(C::DepartureAnnounce), None),
    ("upperlight_sw", Some(C::HeadlightToggleUpper), None),
    ("leftlight_sw", Some(C::HeadlightToggleLeft), None),
    ("rightlight_sw", Some(C::HeadlightToggleRight), None),
    ("dimheadlights_sw", Some(C::HeadlightsDimToggle), None),
    ("moderndimmer_sw", Some(C::ModernLightDimmerIncrease), Some(C::ModernLightDimmerDecrease)),
    ("leftend_sw", Some(C::RedMarkerToggleLeft), None),
    ("rightend_sw", Some(C::RedMarkerToggleRight), None),
    ("lights_sw", Some(C::LightsPresetActivateNext), Some(C::LightsPresetActivatePrevious)),
    ("rearupperlight_sw", Some(C::HeadlightToggleRearUpper), None),
    ("rearleftlight_sw", Some(C::HeadlightToggleRearLeft), None),
    ("rearrightlight_sw", Some(C::HeadlightToggleRearRight), None),
    ("rearleftend_sw", Some(C::RedMarkerToggleRearLeft), None),
    ("rearrightend_sw", Some(C::RedMarkerToggleRearRight), None),
    ("compressor_sw", Some(C::CompressorToggle), None),
    ("compressorlocal_sw", Some(C::CompressorToggleLocal), None),
    ("compressorlist_sw", Some(C::CompressorPresetActivateNext), Some(C::CompressorPresetActivatePrevious)),
    ("converter_sw", Some(C::ConverterToggle), None),
    ("converterlocal_sw", Some(C::ConverterToggleLocal), None),
    ("converteroff_sw", Some(C::ConverterDisable), None),
    // the table of the original leaves these two out
    ("ignitionkey", Some(C::LineBreakerToggle), None),
    ("autosandallow_sw", Some(C::AutoSandboxToggle), None),
    ("main_sw", Some(C::LineBreakerToggle), None),
    ("mainb_sw", Some(C::LineBreakerToggleB), None),
    ("mainc_sw", Some(C::LineBreakerToggleC), None),
    ("radio_sw", Some(C::RadioToggle), None),
    ("radioon_sw", Some(C::RadioEnable), None),
    ("radiooff_sw", Some(C::RadioDisable), None),
    ("radiofuse_sw", Some(C::RadioFuseToggle), None),
    ("radiofuseon_sw", Some(C::RadioFuseEnable), None),
    ("radiofuseoff_sw", Some(C::RadioFuseDisable), None),
    ("radiochannel_sw", Some(C::RadioChannelIncrease), Some(C::RadioChannelDecrease)),
    ("radiochannelprev_sw", Some(C::RadioChannelDecrease), None),
    ("radiochannelnext_sw", Some(C::RadioChannelIncrease), None),
    ("radiostop_sw", Some(C::RadioStopSend), None),
    ("radiostopon_sw", Some(C::RadioStopEnable), None),
    ("radiostopoff_sw", Some(C::RadioStopDisable), None),
    ("radiotest_sw", Some(C::RadioStopTest), None),
    ("radiocall1_sw", Some(C::RadioCall1Send), None),
    ("radiocall3_sw", Some(C::RadioCall3Send), None),
    ("radiovolume_sw", Some(C::RadioVolumeIncrease), Some(C::RadioVolumeDecrease)),
    ("radiovolumeprev_sw", Some(C::RadioVolumeDecrease), None),
    ("radiovolumenext_sw", Some(C::RadioVolumeIncrease), None),
    ("fmradio_sw", Some(C::FmRadioToggle), None),
    ("fmradiovolume_sw", Some(C::FmRadioVolumeIncrease), Some(C::FmRadioVolumeDecrease)),
    ("fmradiotune_sw", Some(C::FmRadioTuneIncrease), Some(C::FmRadioTuneDecrease)),
    ("pantfront_sw", Some(C::PantographToggleFront), None),
    ("pantrear_sw", Some(C::PantographToggleRear), None),
    ("pantfrontoff_sw", Some(C::PantographLowerFront), None),
    ("pantrearoff_sw", Some(C::PantographLowerRear), None),
    ("pantalloff_sw", Some(C::PantographLowerAll), None),
    ("pantselected_sw", Some(C::PantographToggleSelected), None),
    ("pantselectedoff_sw", Some(C::PantographLowerSelected), None),
    ("pantselect_sw", Some(C::PantographSelectNext), Some(C::PantographSelectPrevious)),
    ("pantvalves_sw", Some(C::PantographValvesUpdate), Some(C::PantographValvesOff)),
    ("pantvalvesupdate_bt", Some(C::PantographValvesUpdate), None),
    ("pantvalvesoff_bt", Some(C::PantographValvesOff), None),
    ("pantcompressor_sw", Some(C::PantographCompressorActivate), None),
    ("pantcompressorvalve_sw", Some(C::PantographCompressorValveToggle), None),
    ("trainheating_sw", Some(C::HeatingToggle), None),
    ("signalling_sw", Some(C::MuBrakingIndicatorToggle), None),
    ("door_signalling_sw", Some(C::DoorLockToggle), None),
    ("nextcurrent_sw", Some(C::MuCurrentIndicatorOtherSourceActivate), None),
    ("distancecounter_sw", Some(C::DistanceCounterActivate), None),
    ("instrumentlight_sw", Some(C::InstrumentLightToggle), None),
    ("dashboardlight_sw", Some(C::DashboardLightToggle), None),
    ("dashboardlighton_sw", Some(C::DashboardLightEnable), None),
    ("dashboardlightoff_sw", Some(C::DashboardLightDisable), None),
    ("timetablelight_sw", Some(C::TimetableLightToggle), None),
    ("timetablelighton_sw", Some(C::TimetableLightEnable), None),
    ("timetablelightoff_sw", Some(C::TimetableLightDisable), None),
    ("cablight_sw", Some(C::InteriorLightToggle), None),
    ("cablightdim_sw", Some(C::InteriorLightDimToggle), None),
    ("compartmentlights_sw", Some(C::CompartmentLightsToggle), None),
    ("compartmentlightson_sw", Some(C::CompartmentLightsEnable), None),
    ("compartmentlightsoff_sw", Some(C::CompartmentLightsDisable), None),
    ("battery_sw", Some(C::BatteryToggle), None),
    ("batteryon_sw", Some(C::BatteryEnable), None),
    ("batteryoff_sw", Some(C::BatteryDisable), None),
    ("cabactivation_sw", Some(C::CabActivationToggle), None),
    ("couplingdisconnect_sw", Some(C::OccupiedCarCouplingDisconnect), None),
    ("couplingdisconnectback_sw", Some(C::OccupiedCarCouplingDisconnectBack), None),
    ("universal0", Some(C::GenericToggle0), None),
    ("universal1", Some(C::GenericToggle1), None),
    ("universal2", Some(C::GenericToggle2), None),
    ("universal3", Some(C::GenericToggle3), None),
    ("universal4", Some(C::GenericToggle4), None),
    ("universal5", Some(C::GenericToggle5), None),
    ("universal6", Some(C::GenericToggle6), None),
    ("universal7", Some(C::GenericToggle7), None),
    ("universal8", Some(C::GenericToggle8), None),
    ("universal9", Some(C::GenericToggle9), None),
    ("universal10", Some(C::GenericToggle10), None),
    ("universal11", Some(C::GenericToggle11), None),
    ("universal12", Some(C::GenericToggle12), None),
    ("universal13", Some(C::GenericToggle13), None),
    ("universal14", Some(C::GenericToggle14), None),
    ("universal15", Some(C::GenericToggle15), None),
    ("universal16", Some(C::GenericToggle16), None),
    ("universal17", Some(C::GenericToggle17), None),
    ("universal18", Some(C::GenericToggle18), None),
    ("universal19", Some(C::GenericToggle19), None),
    ("universal20", Some(C::GenericToggle20), None),
    ("universal21", Some(C::GenericToggle21), None),
    ("universal22", Some(C::GenericToggle22), None),
    ("universal23", Some(C::GenericToggle23), None),
    ("universal24", Some(C::GenericToggle24), None),
    ("universal25", Some(C::GenericToggle25), None),
    ("universal26", Some(C::GenericToggle26), None),
    ("universal27", Some(C::GenericToggle27), None),
    ("universal28", Some(C::GenericToggle28), None),
    ("universal29", Some(C::GenericToggle29), None),
    ("speedinc_bt", Some(C::SpeedControlIncrease), None),
    ("speeddec_bt", Some(C::SpeedControlDecrease), None),
    ("speedctrlpowerinc_bt", Some(C::SpeedControlPowerIncrease), None),
    ("speedctrlpowerdec_bt", Some(C::SpeedControlPowerDecrease), None),
    ("speedbutton0", Some(C::SpeedControlButton0), None),
    ("speedbutton1", Some(C::SpeedControlButton1), None),
    ("speedbutton2", Some(C::SpeedControlButton2), None),
    ("speedbutton3", Some(C::SpeedControlButton3), None),
    ("speedbutton4", Some(C::SpeedControlButton4), None),
    ("speedbutton5", Some(C::SpeedControlButton5), None),
    ("speedbutton6", Some(C::SpeedControlButton6), None),
    ("speedbutton7", Some(C::SpeedControlButton7), None),
    ("speedbutton8", Some(C::SpeedControlButton8), None),
    ("speedbutton9", Some(C::SpeedControlButton9), None),
    ("inverterenable1_bt", Some(C::InverterEnable1), None),
    ("inverterenable2_bt", Some(C::InverterEnable2), None),
    ("inverterenable3_bt", Some(C::InverterEnable3), None),
    ("inverterenable4_bt", Some(C::InverterEnable4), None),
    ("inverterenable5_bt", Some(C::InverterEnable5), None),
    ("inverterenable6_bt", Some(C::InverterEnable6), None),
    ("inverterenable7_bt", Some(C::InverterEnable7), None),
    ("inverterenable8_bt", Some(C::InverterEnable8), None),
    ("inverterenable9_bt", Some(C::InverterEnable9), None),
    ("inverterenable10_bt", Some(C::InverterEnable10), None),
    ("inverterenable11_bt", Some(C::InverterEnable11), None),
    ("inverterenable12_bt", Some(C::InverterEnable12), None),
    ("inverterdisable1_bt", Some(C::InverterDisable1), None),
    ("inverterdisable2_bt", Some(C::InverterDisable2), None),
    ("inverterdisable3_bt", Some(C::InverterDisable3), None),
    ("inverterdisable4_bt", Some(C::InverterDisable4), None),
    ("inverterdisable5_bt", Some(C::InverterDisable5), None),
    ("inverterdisable6_bt", Some(C::InverterDisable6), None),
    ("inverterdisable7_bt", Some(C::InverterDisable7), None),
    ("inverterdisable8_bt", Some(C::InverterDisable8), None),
    ("inverterdisable9_bt", Some(C::InverterDisable9), None),
    ("inverterdisable10_bt", Some(C::InverterDisable10), None),
    ("inverterdisable11_bt", Some(C::InverterDisable11), None),
    ("inverterdisable12_bt", Some(C::InverterDisable12), None),
    ("invertertoggle1_bt", Some(C::InverterToggle1), None),
    ("invertertoggle2_bt", Some(C::InverterToggle2), None),
    ("invertertoggle3_bt", Some(C::InverterToggle3), None),
    ("invertertoggle4_bt", Some(C::InverterToggle4), None),
    ("invertertoggle5_bt", Some(C::InverterToggle5), None),
    ("invertertoggle6_bt", Some(C::InverterToggle6), None),
    ("invertertoggle7_bt", Some(C::InverterToggle7), None),
    ("invertertoggle8_bt", Some(C::InverterToggle8), None),
    ("invertertoggle9_bt", Some(C::InverterToggle9), None),
    ("invertertoggle10_bt", Some(C::InverterToggle10), None),
    ("invertertoggle11_bt", Some(C::InverterToggle11), None),
    ("invertertoggle12_bt", Some(C::InverterToggle12), None),
    ("wipers_sw", Some(C::WiperSwitchIncrease), Some(C::WiperSwitchDecrease)),
    ("wiper1_sw", Some(C::Wiper1SwitchIncrease), Some(C::Wiper1SwitchDecrease)),
    ("wiper1cutoff_sw", Some(C::Wiper1CutoffToggle), None),
    ("wiper1drive", Some(C::Wiper1Handle), None),
    ("wiper2_sw", Some(C::Wiper2SwitchIncrease), Some(C::Wiper2SwitchDecrease)),
    ("wiper2cutoff_sw", Some(C::Wiper2CutoffToggle), None),
    ("wiper2drive", Some(C::Wiper2Handle), None),
    ("wiper3_sw", Some(C::Wiper3SwitchIncrease), Some(C::Wiper3SwitchDecrease)),
    ("wiper3cutoff_sw", Some(C::Wiper3CutoffToggle), None),
    ("wiper3drive", Some(C::Wiper3Handle), None),
    ("wiper4_sw", Some(C::Wiper4SwitchIncrease), Some(C::Wiper4SwitchDecrease)),
    ("wiper4cutoff_sw", Some(C::Wiper4CutoffToggle), None),
    ("wiper4drive", Some(C::Wiper4Handle), None),
    ("wiper1reducer", Some(C::Wiper1ReducerIncrease), Some(C::Wiper1ReducerDecrease)),
    ("wiper2reducer", Some(C::Wiper2ReducerIncrease), Some(C::Wiper2ReducerDecrease)),
    ("wiper3reducer", Some(C::Wiper3ReducerIncrease), Some(C::Wiper3ReducerDecrease)),
    ("wiper4reducer", Some(C::Wiper4ReducerIncrease), Some(C::Wiper4ReducerDecrease)),
    // a steam locomotive, which the C++ has no controls for
    ("steamblower", Some(C::SteamBlowerIncrease), Some(C::SteamBlowerDecrease)),
    ("steamdampers", Some(C::SteamDampersIncrease), Some(C::SteamDampersDecrease)),
    ("steamfiredoor", Some(C::SteamFireDoorIncrease), Some(C::SteamFireDoorDecrease)),
    ("steamfiring", Some(C::SteamFiringIncrease), Some(C::SteamFiringDecrease)),
    ("steaminjector1", Some(C::SteamLiveInjectorIncrease), Some(C::SteamLiveInjectorDecrease)),
    ("steaminjector2", Some(C::SteamExhaustInjectorIncrease), Some(C::SteamExhaustInjectorDecrease)),
    ("steamblowdown", Some(C::SteamBlowdownIncrease), Some(C::SteamBlowdownDecrease)),
    ("steamregulator", Some(C::MasterControllerSet), None),
    ("steamreverser", Some(C::SecondControllerSet), None),
    ("steamcocks_sw", Some(C::SteamCocksToggle), None),
    ("steamrake_bt", Some(C::SteamRakeActivate), None),
    ("steamfireman_sw", Some(C::SteamFiremanToggle), None),
];

/// The commands the left and the right mouse button give on a control. `label` is the name the control has in the `.mmd`,
/// with or without its colon.
pub fn cab_control(label: &str) -> Option<[Option<C>; 2]> {
    let label = label.strip_suffix(':').unwrap_or(label);
    let (_, left, right) = CONTROLS.iter().find(|(name, ..)| *name == label)?;
    Some([*left, *right])
}

/// The names of all controls a click works on.
pub fn cab_control_names() -> impl Iterator<Item = &'static str> {
    CONTROLS.iter().map(|(name, ..)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Response;

    #[test]
    fn controls_give_the_commands_of_the_cpp() {
        // two of them are our own, and the twelve of the steam locomotive
        assert_eq!(CONTROLS.len(), 279);
        assert_eq!(
            cab_control("mainctrl:"),
            Some([Some(C::MasterControllerSet), None])
        );
        assert_eq!(
            cab_control("dirkey"),
            Some([Some(C::ReverserIncrease), Some(C::ReverserDecrease)])
        );
        assert_eq!(
            cab_control("horn_bt:"),
            Some([Some(C::HornHighActivate), Some(C::HornLowActivate)])
        );
        assert_eq!(
            cab_control("universal29:"),
            Some([Some(C::GenericToggle29), None])
        );
        assert_eq!(cab_control("ashtray:"), None);
        // the C++ gives convertertoggle here, with a note to change it: a button to switch it off which switches it on
        assert_eq!(
            cab_control("converteroff_sw:"),
            Some([Some(C::ConverterDisable), None])
        );
        // the C++ gives alarmchainenable here too, so that the brake could never be let go
        assert_eq!(
            cab_control("alarmchainoff:"),
            Some([Some(C::AlarmChainDisable), None])
        );
    }

    #[test]
    fn names_are_unique_and_every_control_does_something() {
        let mut names: Vec<_> = cab_control_names().collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CONTROLS.len());
        for (name, left, right) in CONTROLS {
            assert!(left.is_some(), "{name}");
            for command in [left, right].into_iter().flatten() {
                assert_ne!(command.info().response, Response::Order, "{name}");
            }
        }
    }
}
