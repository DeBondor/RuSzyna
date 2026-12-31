// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driverhints_def.h
//! What the assistant can tell somebody to do, and what can stand in the way, in English and in Polish.

use rsz_input::{Language, Text};

use super::text::{Texts, texts as t};

macro_rules! told {
    ($(#[$meta:meta])* $enum:ident $prefix:literal { $($(#[$value_meta:meta])* $value:ident $key:literal $english:literal $polish:literal $english_why:literal $polish_why:literal;)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $enum { $($(#[$value_meta])* $value,)* }

        impl $enum {
            /// All of them.
            pub const ALL: &'static [Self] = &[$(Self::$value,)*];

            /// The key of its text for the translations, with `.name` and `.description` after it.
            pub fn key(self) -> &'static str {
                match self { $(Self::$value => concat!($prefix, $key),)* }
            }

            /// What to do or what is wrong, and why.
            pub fn text(self, language: Language) -> Text {
                let texts: Texts = match self { $(Self::$value => t($english, $polish, $english_why, $polish_why),)* };
                texts.in_language(language)
            }
        }
    };
}

told! {
    /// A step on the way from a cold vehicle to a moving one.
    Step "cab.step." {
        /// The vigilance device waits for its button.
        AnswerVigilance "answer_vigilance" "Press the vigilance button" "Naciśnij przycisk czuwaka" "The lamp blinks to ask whether you are awake; without an answer the train brakes." "Lampka pyta, czy czuwasz; bez odpowiedzi pociąg zahamuje.";
        /// The cab signal waits for its button.
        AnswerCabSignal "answer_cab_signal" "Answer the track magnet" "Potwierdź sygnał SHP" "The train passed a magnet in the track, as before every signal." "Pociąg minął magnes w torze, jak przed każdym semaforem.";
        /// The radio-stop holds the brakes.
        EndRadioStop "end_radio_stop" "Switch the radio off to end the radio-stop" "Wyłącz radio, by zakończyć Radiostop" "The radio-stop keeps the brakes on until the radio has been switched off and on." "Radiostop trzyma hamulce, dopóki radio nie zostanie wyłączone i włączone.";
        /// The battery.
        SwitchBatteryOn "battery_on" "Switch the battery on" "Włącz baterię" "Everything in the cab needs the low voltage first." "Wszystko w kabinie potrzebuje najpierw niskiego napięcia.";
        /// The cab.
        ActivateCab "activate_cab" "Activate the cab" "Aktywuj kabinę" "The train obeys the active cab only." "Pociąg słucha tylko aktywnej kabiny.";
        /// The fuse of the radio.
        PutRadioFuseIn "radio_fuse_in" "Put the radio fuse in" "Włącz bezpiecznik radia" "Without it the radio has no current." "Bez niego radio nie ma prądu.";
        /// The radio.
        SwitchRadioOn "radio_on" "Switch the radio on" "Włącz radio" "The dispatcher calls you by it, and it stops the train in danger." "Przez nie wzywa cię dyżurny i ono zatrzyma pociąg w niebezpieczeństwie.";
        /// The oil pump.
        SwitchOilPumpOn "oil_pump_on" "Switch the oil pump on" "Włącz pompę oleju" "The engine must be oiled before it turns." "Silnik trzeba nasmarować, zanim się obróci.";
        /// Until there is oil.
        WaitForOil "wait_for_oil" "Wait for the oil pressure" "Poczekaj na ciśnienie oleju" "The oil pump is filling the engine." "Pompa oleju napełnia silnik.";
        /// The breaker of the water pump.
        CloseWaterPumpBreaker "water_pump_breaker_on" "Switch the breaker of the water pump on" "Włącz bezpiecznik pompy wody" "The pump needs its current." "Pompa potrzebuje prądu.";
        /// The water pump.
        SwitchWaterPumpOn "water_pump_on" "Switch the water pump on" "Włącz pompę wody" "The heater burns out without flowing water." "Bez przepływu wody podgrzewacz się spali.";
        /// The breaker of the heater.
        CloseHeaterBreaker "heater_breaker_on" "Switch the breaker of the water heater on" "Włącz bezpiecznik podgrzewacza wody" "The heater needs its current." "Podgrzewacz potrzebuje prądu.";
        /// The heater.
        SwitchHeaterOn "heater_on" "Switch the water heater on" "Włącz podgrzewacz wody" "The engine is too cold to be started." "Silnik jest za zimny, by go uruchomić.";
        /// The two water circuits.
        LinkWaterCircuits "link_water_circuits" "Join the water circuits" "Połącz obiegi wody" "Then the heater warms both of them." "Wtedy podgrzewacz ogrzeje oba.";
        /// Until the engine is warm.
        WaitForWarmth "wait_for_warmth" "Wait until the engine is warm" "Poczekaj, aż silnik się nagrzeje" "A cold engine would be damaged by the start." "Zimny silnik uszkodziłby się przy rozruchu.";
        /// The fuel pump.
        SwitchFuelPumpOn "fuel_pump_on" "Switch the fuel pump on" "Włącz pompę paliwa" "Without fuel the engine won't start." "Bez paliwa silnik nie ruszy.";
        /// To the engine room.
        GoToEngineRoom "go_to_engine_room" "Go to the engine room" "Idź do przedziału maszynowego" "The devices for the next step are there and not in the cab." "Tam, a nie w kabinie, są urządzenia do następnego kroku.";
        /// Back to the cab.
        GoToCab "go_to_cab" "Go back to the cab" "Wróć do kabiny" "The rest is done from the driver's seat." "Resztę robi się z fotela maszynisty.";
        /// The cock of the pantographs to the small compressor.
        SetPantographsToSmallCompressor "pantographs_to_small_compressor" "Set the pantograph cock to the small compressor" "Przestaw kurek pantografów na małą sprężarkę" "The main reservoir is empty after the long stop, so the pantographs need air of their own." "Po długim postoju zbiornik główny jest pusty, więc pantografy potrzebują własnego powietrza.";
        /// The small compressor.
        PumpPantographs "pump_pantographs" "Hold the button of the small compressor" "Trzymaj przycisk małej sprężarki" "It pumps air from the battery until the pantographs can rise." "Pompuje powietrze z baterii, aż pantografy będą mogły się podnieść.";
        /// The valve of all pantographs.
        OpenPantographValve "open_pantograph_valve" "Open the valve of the pantographs" "Otwórz zawór pantografów" "It lets the air to the pantographs." "Wpuszcza powietrze do pantografów.";
        /// A pantograph up.
        RaisePantograph "raise_pantograph" "Raise a pantograph" "Podnieś pantograf" "It takes the high voltage from the wire." "Pobiera wysokie napięcie z sieci.";
        /// Until it touches the wire.
        WaitForVoltage "wait_for_voltage" "Wait for the voltage of the wire" "Poczekaj na napięcie z sieci" "The pantograph is rising to the wire." "Pantograf podnosi się do sieci.";
        /// The cock of the pantographs back.
        SetPantographsToMainReservoir "pantographs_to_main_reservoir" "Set the pantograph cock back to the main reservoir" "Przestaw kurek pantografów z powrotem na zbiornik główny" "The compressor has filled it; the air of the small one would leak out and the pantographs would drop." "Sprężarka już go napełniła; powietrze z małej by uciekło i pantografy by opadły.";
        /// The controllers to 0.
        PutControllersToZero "controllers_to_zero" "Put the controllers to 0" "Ustaw nastawniki na 0" "The next step only works without power." "Następny krok działa tylko bez zadanej mocy.";
        /// A diesel to idle.
        SetIdle "set_idle" "Set the controller to idling" "Ustaw nastawnik na bieg jałowy" "The engine starts only with some fuel." "Silnik ruszy tylko z odrobiną paliwa.";
        /// The reverser.
        SetDirection "set_direction" "Set the reverser forward" "Ustaw kierunek do przodu" "Without a direction the motors stay cut off." "Bez kierunku silniki pozostają odcięte.";
        /// The converter off for the reset of its relay.
        SwitchConverterOff "converter_off" "Switch the converter off" "Wyłącz przetwornicę" "Its relay can be reset only then." "Dopiero wtedy da się odblokować jej przekaźnik.";
        /// Its relay.
        ResetConverterRelay "reset_converter_relay" "Reset the relay of the converter" "Odblokuj przekaźnik przetwornicy" "It tripped, and holds the line breaker open." "Zadziałał i nie pozwala załączyć wyłącznika szybkiego.";
        /// The relays of the main circuit.
        ResetMotorRelays "reset_motor_relays" "Reset the relays of the motors" "Odblokuj przekaźniki silników" "One tripped and keeps the motors cut off." "Któryś zadziałał i odcina silniki.";
        /// The lever of the hold coil back.
        FeedHoldCoil "feed_hold_coil" "Put the lever of the line breaker back on" "Przestaw dźwignię wyłącznika szybkiego z powrotem" "While it is off the breaker can't be closed." "Dopóki jest wyłączona, wyłącznika nie da się załączyć.";
        /// The boiler gets water.
        FeedBoiler "feed_boiler" "Open the injector" "Otwórz inżektor" "There is too little water over the firebox." "Nad skrzynią ogniową jest za mało wody.";
        /// The fire gets coal.
        PutCoalOn "put_coal_on" "Put coal on the fire" "Dorzuć węgla" "The bed on the grate is too thin to raise steam." "Warstwa na ruszcie jest za cienka, by dać parę.";
        /// The dampers.
        OpenDampers "open_dampers" "Open the dampers" "Otwórz klapy popielnika" "The fire needs its air." "Ogień potrzebuje powietrza.";
        /// The blower.
        OpenBlower "open_blower" "Open the blower" "Otwórz dmuchawkę" "Standing still only the blower draws the fire." "Na postoju ogień ciągnie tylko dmuchawka.";
        /// Until there is steam.
        RaiseSteam "raise_steam" "Wait for steam" "Poczekaj na parę" "The boiler has to get near its working pressure." "Ciśnienie w kotle musi się zbliżyć do roboczego.";
        /// The cylinder cocks for a start.
        OpenCocks "open_cocks" "Open the cylinder cocks" "Otwórz kurki cylindrowe" "Water left in the cylinders has to get out before they work." "Zanim cylindry zaczną pracować, musi z nich zejść woda.";
        /// The screw all the way out.
        SetFullGear "set_full_gear" "Wind the reverser all the way out" "Wykręć nawrotnicę do końca" "A start needs steam over most of the stroke." "Przy ruszaniu para musi działać przez większość skoku.";
        /// The regulator.
        OpenRegulator "open_regulator" "Open the regulator a little" "Otwórz lekko przepustnicę" "Too much at once and the wheels slip." "Zbyt dużo naraz i koła wpadną w poślizg.";
        /// The cocks once the train rolls.
        ShutCocks "shut_cocks" "Shut the cylinder cocks" "Zamknij kurki cylindrowe" "The cylinders are dry now, and the cocks only waste steam." "Cylindry są już suche, a kurki tylko marnują parę.";
        /// The cut-off on the way.
        ShortenCutOff "shorten_cut_off" "Wind the reverser towards the middle" "Skręć nawrotnicę ku środkowi" "At speed the steam does more work shut in early." "W biegu para odcięta wcześniej wykona więcej pracy.";
        /// Until the main circuit is ready.
        WaitForMainCircuit "wait_for_main_circuit" "Wait until the main circuit is ready" "Poczekaj na gotowość obwodu głównego" "It gets ready by itself in some seconds." "Sam będzie gotowy za kilka sekund.";
        /// The line breaker, or the engine.
        CloseLineBreaker "close_line_breaker" "Close the line breaker" "Załącz wyłącznik szybki" "It connects the high voltage. Hold the control until its lamp tells it is closed." "Załącza wysokie napięcie. Trzymaj, aż lampka pokaże załączenie.";
        /// The button of the line breaker let go.
        LetGoOfLineBreaker "let_go_of_line_breaker" "Let go of the button" "Puść przycisk" "The line breaker closes as you let go." "Wyłącznik załączy się, gdy puścisz przycisk.";
        /// The engine started.
        StartEngine "start_engine" "Start the engine" "Uruchom silnik" "Hold the control until the engine fires." "Trzymaj, aż silnik zaskoczy.";
        /// Until the engine runs.
        WaitForEngine "wait_for_engine" "Wait until the engine runs" "Poczekaj, aż silnik ruszy" "The starter is turning it." "Rozrusznik go obraca.";
        /// The local switch of the converter.
        SwitchLocalConverterOn "local_converter_on" "Switch the converter of this unit on" "Włącz przetwornicę tego członu" "Its own switch holds it off." "Zatrzymuje ją jej własny przełącznik.";
        /// The converter.
        SwitchConverterOn "converter_on" "Switch the converter on" "Włącz przetwornicę" "It charges the battery and feeds the compressor." "Ładuje baterię i zasila sprężarkę.";
        /// Until the converter has run up.
        WaitForConverter "wait_for_converter" "Wait until the converter has run up" "Poczekaj na rozbieg przetwornicy" "The compressor started too soon would trip its relay." "Zbyt wcześnie włączona sprężarka wyzwoliłaby jej przekaźnik.";
        /// The compressor.
        SwitchCompressorOn "compressor_on" "Switch the compressor on" "Włącz sprężarkę" "The brakes need air, also to be released." "Hamulce potrzebują powietrza, także do luzowania.";
        /// Until there is air.
        WaitForAir "wait_for_air" "Wait until the main reservoir is full" "Poczekaj na napełnienie zbiornika głównego" "The compressor is pumping; about 5 bar is enough to go on." "Sprężarka pompuje; do dalszych kroków wystarczy około 5 barów.";
        /// The blowers.
        SwitchBlowersOn "blowers_on" "Switch the motor blowers on" "Włącz wentylatory silników" "The motors would get too hot without them." "Bez nich silniki by się przegrzały.";
        /// The contactors not held open.
        ReleaseContactors "release_contactors" "Let the line contactors work" "Włącz styczniki liniowe" "Their switch keeps the motors cut off." "Ich przełącznik odcina silniki.";
        /// The fuse of the electropneumatic brake.
        SwitchEpBrakeOn "ep_brake_on" "Switch the electric brake control on" "Włącz sterowanie hamulcem EP" "The cars brake and release together by it." "Dzięki niemu wagony hamują i luzują razem.";
        /// The alarm chain put back.
        PutAlarmChainBack "alarm_chain_back" "Put the emergency brake handle back" "Odstaw rączkę hamulca bezpieczeństwa" "It lets all the air out of the brake pipe." "Wypuszcza całe powietrze z przewodu hamulcowego.";
        /// The independent brake while the train brake is filled.
        ApplyLocomotiveBrake "apply_locomotive_brake" "Apply the brake of the locomotive" "Zahamuj hamulcem lokomotywy" "It holds the train while the other brakes are being released." "Przytrzyma pociąg, gdy będą się luzować pozostałe hamulce.";
        /// The pipe unlocked by the handle.
        UnlockBrakePipe "unlock_brake_pipe" "Unlock the brake pipe" "Odblokuj przewód hamulcowy" "It was locked when the pressure fell; this position or button opens it again." "Zablokował się przy spadku ciśnienia; to położenie lub przycisk otwiera go ponownie.";
        /// The train brake released.
        ReleaseTrainBrake "release_train_brake" "Release the train brake" "Zluzuj hamulec pociągu" "The handle in the running position fills the brake pipe up to 5 bar." "Rękojeść w położeniu jazdy napełnia przewód do 5 barów.";
        /// Until the brakes are off.
        WaitForBrakes "wait_for_brakes" "Wait until the brakes are released" "Poczekaj na zluzowanie hamulców" "The air has to reach the last car." "Powietrze musi dojść do ostatniego wagonu.";
        /// The parking brake released.
        ReleaseParkingBrake "release_parking_brake" "Release the parking brake" "Zwolnij hamulec postojowy" "It holds the standing train with a spring." "Trzyma stojący pociąg sprężyną.";
        /// The hand brake released.
        ReleaseHandBrake "release_hand_brake" "Release the hand brake" "Zwolnij hamulec ręczny" "Somebody turned it on for the night; turn it back to the end." "Ktoś zaciągnął go na noc; odkręć go do końca.";
        /// The hand brake of another vehicle released, from the ground beside it.
        ReleaseOtherHandBrake "release_other_hand_brake" "Release the hand brake of another vehicle" "Zwolnij hamulec ręczny innego pojazdu" "Get out, walk along the train to the vehicle whose hand brake is on, and turn it back to the end." "Wysiądź, przejdź wzdłuż pociągu do pojazdu z zaciągniętym hamulcem ręcznym i odkręć go do końca.";
        /// The brake cylinders of the locomotive emptied by hand.
        UseReleaser "use_releaser" "Hold the brake releaser" "Przytrzymaj odluźniacz" "The brake pipe is full, but the brake of the locomotive lets go slowly or not at all: the releaser empties its cylinders." "Przewód hamulcowy jest pełny, ale hamulec lokomotywy luzuje powoli albo wcale: odluźniacz opróżnia jego cylindry.";
        /// The doors closed.
        CloseDoors "close_doors" "Close the doors" "Zamknij drzwi" "Nobody may fall out, and some trains won't start with open doors." "Nikt nie może wypaść, a niektóre pociągi nie ruszą z otwartymi drzwiami.";
        /// The brake of the locomotive released.
        ReleaseLocomotiveBrake "release_locomotive_brake" "Release the brake of the locomotive" "Zluzuj hamulec lokomotywy" "It is the last thing which holds the train." "To ostatnia rzecz, która trzyma pociąg.";
        /// A gear engaged.
        SelectGear "select_gear" "Engage a gear" "Włącz bieg" "The gearbox is in neutral, and the engine turns for nothing." "Skrzynia biegów jest na luzie i silnik kręci się na darmo.";
        /// Power.
        GivePower "give_power" "Give some power" "Dodaj mocy" "Move the controller one position and watch the current." "Przestaw nastawnik o jedną pozycję i patrz na prąd.";
        /// Until the train pulls.
        WaitForMovement "wait_for_movement" "Wait, the train is starting" "Poczekaj, pociąg rusza" "The motors are pulling; more power now would only trip the protection." "Silniki ciągną; więcej mocy teraz tylko wyzwoliłoby zabezpieczenie.";
        /// It moves.
        Drive "drive" "Drive" "Jedź" "The train is moving. Mind the signals, and press the vigilance button when its lamp blinks." "Pociąg jedzie. Patrz na semafory i naciskaj czuwak, gdy mruga jego lampka.";
        /// Everything is ready.
        Ready "ready" "Ready" "Gotowe" "The vehicle is ready to go." "Pojazd jest gotowy do jazdy.";
        /// Nothing helps.
        Stuck "stuck" "This can't be solved from here" "Stąd nie da się tego rozwiązać" "See what stands in the way." "Zobacz, co stoi na przeszkodzie.";
    }
}

told! {
    /// Why a control doesn't do what it is for.
    Obstacle "cab.obstacle." {
        /// The cab hasn't got the control.
        NotInThisCab "not_in_this_cab" "This cab hasn't got it" "Nie ma tego w tej kabinie" "Look in the engine room or in the other cab." "Poszukaj w przedziale maszynowym lub w drugiej kabinie.";
        /// What is needed is neither in this cab nor in the engine room of this vehicle.
        DeviceElsewhere "device_elsewhere" "The switch is in another vehicle" "Przełącznik jest w innym pojeździe" "Neither this cab nor its engine room has it: look in the next car of the unit." "Nie ma go w tej kabinie ani w przedziale maszynowym: szukaj w następnym wagonie zespołu.";
        /// No vehicle of the train under the control of the cab has a battery to be switched on.
        BatteryElsewhere "battery_elsewhere" "The battery is in another vehicle" "Bateria jest w innym pojeździe" "This car gets its voltage from the rest of its unit: it can't be driven without that." "Ten wagon dostaje napięcie z reszty swojego zespołu i sam nie pojedzie.";
        /// The low voltage is missing.
        NoBattery "no_battery" "The battery is off" "Bateria jest wyłączona" "Switch the battery on first." "Najpierw włącz baterię.";
        /// The cab isn't active.
        CabInactive "cab_inactive" "The cab isn't active" "Kabina nie jest aktywna" "Activate the cab first." "Najpierw aktywuj kabinę.";
        /// The engine room.
        InEngineRoom "in_engine_room" "You are in the engine room" "Jesteś w przedziale maszynowym" "This is worked from the driver's seat." "To obsługuje się z fotela maszynisty.";
        /// Prepared for hauling.
        HauledDead "hauled_dead" "The vehicle is prepared for hauling" "Pojazd jest przygotowany do holowania" "It can't be driven until that is ended." "Nie da się go prowadzić, dopóki się tego nie cofnie.";
        /// No voltage of the wire.
        NoHighVoltage "no_high_voltage" "There is no high voltage" "Brak wysokiego napięcia" "Raise a pantograph under a live wire." "Podnieś pantograf pod siecią pod napięciem.";
        /// A pantograph is up and the wire dead, or missing.
        DeadWire "dead_wire" "The wire has no voltage here" "Sieć jest tu bez napięcia" "The pantograph is up but takes nothing: there is no wire above, or its power is off." "Pantograf jest podniesiony, ale niczego nie pobiera: nad pojazdem nie ma sieci albo jest wyłączona.";
        /// Not enough air for the pantographs.
        NoPantographAir "no_pantograph_air" "The pantographs have no air" "Pantografy nie mają powietrza" "Pump it with the small compressor." "Napompuj je małą sprężarką.";
        /// The line breaker is open.
        LineBreakerOpen "line_breaker_open" "The line breaker is open" "Wyłącznik szybki jest otwarty" "Close it first." "Najpierw go załącz.";
        /// The engine stands.
        EngineStopped "engine_stopped" "The engine doesn't run" "Silnik nie pracuje" "Start it first." "Najpierw go uruchom.";
        /// The engine is cold.
        EngineCold "engine_cold" "The engine is too cold" "Silnik jest za zimny" "Warm it with the water heater." "Ogrzej go podgrzewaczem wody.";
        /// No fuel.
        NoFuel "no_fuel" "The fuel pump stands" "Pompa paliwa stoi" "Switch the fuel pump on." "Włącz pompę paliwa.";
        /// No oil.
        NoOil "no_oil" "The engine has no oil pressure" "Silnik nie ma ciśnienia oleju" "Switch the oil pump on and wait." "Włącz pompę oleju i poczekaj.";
        /// The controllers aren't at 0.
        ControllersNotAtZero "controllers_not_at_zero" "A controller isn't at 0" "Nastawnik nie stoi na 0" "Put both controllers to 0." "Ustaw oba nastawniki na 0.";
        /// No direction.
        NoDirection "no_direction" "No direction is set" "Nie ustawiono kierunku" "Set the reverser." "Ustaw nastawnik kierunku.";
        /// The relay of the converter.
        ConverterRelay "converter_relay" "The relay of the converter tripped" "Zadziałał przekaźnik przetwornicy" "Switch the converter off and reset its relay." "Wyłącz przetwornicę i odblokuj jej przekaźnik.";
        /// The converter doesn't work.
        ConverterOff "converter_off" "The converter doesn't work" "Przetwornica nie pracuje" "Switch it on and give it a second." "Włącz ją i daj jej chwilę.";
        /// The ground relay.
        GroundRelay "ground_relay" "The ground relay tripped" "Zadziałał przekaźnik różnicowy" "Controllers to 0, direction set, then reset it." "Nastawniki na 0, kierunek ustawiony, potem go odblokuj.";
        /// The overload relay of the motors.
        MotorRelay "motor_relay" "The relay of the motors tripped" "Zadziałał przekaźnik nadmiarowy silników" "They took too much current. Controllers to 0, then reset it." "Wzięły za duży prąd. Nastawniki na 0, potem go odblokuj.";
        /// The voltage is out of its limits.
        WrongVoltage "wrong_voltage" "The voltage is too high or too low" "Napięcie jest za wysokie lub za niskie" "Its relay holds the line breaker open." "Przekaźnik napięciowy nie pozwala załączyć wyłącznika.";
        /// Too little steam.
        NoSteam "no_steam" "There is too little steam" "Za mało pary" "The fire has to raise the pressure of the boiler." "Ogień musi podnieść ciśnienie w kotle.";
        /// Too little water in the boiler.
        NoWater "no_water" "There is too little water in the boiler" "Za mało wody w kotle" "The injector feeds it from the tender." "Zasila go inżektor z tendra.";
        /// The main circuit isn't ready.
        MainCircuitNotReady "main_circuit_not_ready" "The main circuit isn't ready yet" "Obwód główny nie jest jeszcze gotowy" "Wait some seconds." "Poczekaj kilka sekund.";
        /// The camshaft is on its way.
        CamshaftNotAtZero "camshaft_not_at_zero" "The camshaft hasn't come back yet" "Wał kułakowy jeszcze nie wrócił" "Wait until it stands at 0." "Poczekaj, aż stanie na 0.";
        /// The lever of the hold coil is off.
        HoldCoilOff "hold_coil_off" "The lever of the line breaker is off" "Dźwignia wyłącznika szybkiego jest wyłączona" "Put it back on." "Przestaw ją z powrotem.";
        /// The pressure switch cuts the motors off.
        PressureSwitch "pressure_switch" "The brakes cut the motors off" "Hamulce odcinają silniki" "Release the brakes and fill the brake pipe." "Zluzuj hamulce i napełnij przewód hamulcowy.";
        /// The contactors are held open.
        ContactorsOff "contactors_off" "The line contactors are switched off" "Styczniki liniowe są wyłączone" "Let their switch go." "Puść ich przełącznik.";
        /// An interlock.
        WaitsForConverter "waits_for_converter" "The motors wait for the converter" "Silniki czekają na przetwornicę" "Switch the converter of this unit on." "Włącz przetwornicę tego członu.";
        /// Too little air.
        NoAir "no_air" "There isn't enough air" "Brakuje powietrza" "Switch the compressor on and wait." "Włącz sprężarkę i poczekaj.";
        /// The hand brake.
        HandBrake "hand_brake" "The hand brake is on" "Hamulec ręczny jest zaciągnięty" "Turn it off." "Odkręć go.";
        /// The parking brake.
        ParkingBrake "parking_brake" "The parking brake is on" "Hamulec postojowy jest załączony" "Release it." "Zwolnij go.";
        /// The doors are free to open.
        DoorsPermitted "doors_permitted" "The passengers may open the doors" "Pasażerowie mogą otwierać drzwi" "The motors get nothing until that permit is taken back." "Silniki nic nie dostaną, póki nie cofniesz tego zezwolenia.";
        /// The brakes of the vehicle.
        BrakesOn "brakes_on" "The brakes are on" "Hamulce hamują" "Release the train brake and the one of the locomotive." "Zluzuj hamulec pociągu i lokomotywy.";
        /// The brakes of another vehicle hold.
        OtherVehicleBrakes "other_vehicle_brakes" "The brake of another vehicle is on" "Hamuje inny pojazd w pociągu" "Go along the train: a hand brake may be on." "Obejdź pociąg: gdzieś może być zaciągnięty hamulec ręczny.";
        /// The alarm chain.
        AlarmChain "alarm_chain" "The emergency brake handle is pulled" "Rączka hamulca bezpieczeństwa jest zerwana" "Put it back." "Odstaw ją.";
        /// The vigilance device brakes.
        VigilanceBrakes "vigilance_brakes" "The vigilance device brakes the train" "Czuwak hamuje pociąg" "Press its button." "Naciśnij jego przycisk.";
        /// The radio-stop.
        RadioStop "radio_stop" "The radio-stop brakes the train" "Radiostop hamuje pociąg" "Standing still, switch the radio off and on." "Po zatrzymaniu wyłącz i włącz radio.";
        /// The brake pipe is locked.
        BrakePipeLocked "brake_pipe_locked" "The brake pipe is locked" "Przewód hamulcowy jest zablokowany" "Unlock it with the brake handle or its button." "Odblokuj go zaworem maszynisty lub przyciskiem.";
        /// The brake handle is cut off.
        HandleCutOff "handle_cut_off" "The brake handle is cut off" "Zawór maszynisty jest odcięty" "Move it to the running position." "Ustaw go w położeniu jazdy.";
        /// The doors are open.
        DoorsOpen "doors_open" "The doors are open" "Drzwi są otwarte" "Close them." "Zamknij je.";
        /// The doors are locked by the speed.
        DoorsLocked "doors_locked" "The doors are locked" "Drzwi są zablokowane" "They open only when the train stands." "Otworzą się dopiero na postoju.";
        /// The passengers work the doors.
        DoorsNotRemote "doors_not_remote" "The driver doesn't work these doors" "Tych drzwi nie obsługuje maszynista" "The passengers or the conductor open and close them." "Otwierają je i zamykają pasażerowie albo konduktor.";
        /// The selector sets the lights.
        LightsBySelector "lights_by_selector" "The selector sets the lights" "Światłami steruje wybierak" "The single switches do nothing here." "Pojedyncze przełączniki nic tu nie robią.";
        /// The radio has no power.
        RadioOff "radio_off" "The radio is off" "Radio jest wyłączone" "Switch it on; its fuse has to be in." "Włącz je; bezpiecznik musi być włączony.";
        /// There is a selector of the pantographs.
        PantographsBySelector "pantographs_by_selector" "The selector sets the pantographs" "Pantografami steruje wybierak" "Use the selector." "Użyj wybieraka.";
        /// It works by itself.
        Automatic "automatic" "It works by itself" "Działa samoczynnie" "Its switch does nothing in this vehicle." "Przełącznik nic nie robi w tym pojeździe.";
        /// Off the rails.
        Derailed "derailed" "The vehicle is off the rails" "Pojazd jest wykolejony" "It can't go on." "Nie może jechać dalej.";
        /// The motors are damaged.
        MotorsDamaged "motors_damaged" "The motors are damaged" "Silniki są uszkodzone" "They may be cut off in the engine room." "Można je odłączyć w przedziale maszynowym.";
        /// It can only be switched without the line breaker.
        LineBreakerClosed "line_breaker_closed" "The line breaker is closed" "Wyłącznik szybki jest załączony" "Open it for this." "Do tego trzeba go otworzyć.";
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn keys_differ_and_texts_are_whole_sentences() {
        let steps = Step::ALL.iter().map(|step| {
            (
                step.key(),
                step.text(Language::Polish),
                step.text(Language::English),
            )
        });
        let obstacles = Obstacle::ALL.iter().map(|known| {
            (
                known.key(),
                known.text(Language::Polish),
                known.text(Language::English),
            )
        });
        let mut keys = BTreeSet::new();
        for (key, polish, english) in steps.chain(obstacles) {
            assert!(keys.insert(key), "{key} is there twice");
            for text in [polish, english] {
                assert!(!text.name.is_empty() && !text.name.ends_with('.'), "{key}");
                assert!(text.description.ends_with('.'), "{key}");
            }
        }
    }
}
