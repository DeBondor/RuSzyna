// SPDX-License-Identifier: MPL-2.0
//! What every control and every needle of a cab is called and what it is for, in English and in Polish. One line for each, so that
//! they are easy to find and to correct.

use rsz_input::{Language, Text};
use rsz_vehicle_def::cab::Control;

use super::text::{Texts, texts as t};

/// The key of the text of a control for the translations, with `.name` and `.description` after it.
pub fn control_key(control: Control) -> String {
    let key = control.key();
    format!("cab.control.{}", key.trim_end_matches(':'))
}

/// What a control is called and what it is for. Those of a family have their number after the name.
pub fn control_text(control: Control, language: Language) -> Text {
    control_texts(control).in_language(language)
}

/// The name of a control with its number, if there are several.
pub fn control_name(control: Control, language: Language) -> String {
    use Control as C;
    let name = control_text(control, language).name;
    match control {
        // these are numbered from 0 also in the files
        C::Universal(number) | C::SpeedButton(number) => format!("{name} {number}"),
        C::InverterEnableButton(number)
        | C::InverterDisableButton(number)
        | C::InverterToggleButton(number)
        | C::RelayResetButton(number)
        | C::WiperSwitch(number)
        | C::WiperCutOffSwitch(number)
        | C::WiperDrive(number)
        | C::WiperReducer(number) => format!("{name} {}", number.saturating_add(1)),
        _ => name.to_owned(),
    }
}

#[rustfmt::skip]
fn control_texts(control: Control) -> Texts {
    use Control as C;
    match control {
        // the controllers
        C::JointCtrl => t("Power and brake lever", "Nastawnik jazdy i hamowania", "Forward from the middle it drives, back from the middle it brakes.", "Od środka do przodu napędza, od środka do tyłu hamuje."),
        C::MainCtrl => t("Master controller", "Nastawnik jazdy", "Sets how hard the motors pull; at 0 the train coasts.", "Ustala, jak mocno ciągną silniki; na pozycji 0 pociąg jedzie z rozpędu."),
        C::ScndCtrl => t("Second controller", "Nastawnik bocznikowania", "Weakens the field of the motors to go faster once the master controller is at its end.", "Osłabia pole silników, by jechać szybciej, gdy nastawnik jazdy jest już na końcu."),
        C::DirKey => t("Reverser", "Nastawnik kierunku", "Chooses forward or back; the controller must be at 0 to move it.", "Wybiera jazdę do przodu lub do tyłu; rusza się tylko przy nastawniku na 0."),
        C::DirForwardButton => t("Forward button", "Przycisk kierunku: do przodu", "Sets the direction forward, out of neutral.", "Ustawia kierunek do przodu, z położenia neutralnego."),
        C::DirNeutralButton => t("Neutral button", "Przycisk kierunku: neutralny", "Puts the direction back to neutral.", "Przywraca kierunek neutralny."),
        C::DirBackwardButton => t("Backward button", "Przycisk kierunku: do tyłu", "Sets the direction back, out of neutral.", "Ustawia kierunek do tyłu, z położenia neutralnego."),
        C::ShuntModePower => t("Shunting power slider", "Suwak mocy manewrowej", "Sets the power smoothly while the shunting mode is on.", "Płynnie ustala moc, gdy włączony jest tryb manewrowy."),
        C::AutoRelaySwitch => t("Automatic start switch", "Przełącznik rozruchu samoczynnego", "Lets the vehicle go through the steps of the start by itself.", "Pozwala pojazdowi samemu przechodzić stopnie rozruchu."),
        C::MaxCurrentSwitch => t("High start switch", "Przełącznik wysokiego rozruchu", "Raises the current at which the motors are protected, to start a heavy train.", "Podnosi prąd, przy którym działa zabezpieczenie silników, by ruszyć ciężki pociąg."),
        C::TempomatSwitch => t("Cruise control switch", "Włącznik tempomatu", "Switches on the device which keeps the speed by itself.", "Włącza urządzenie, które samo utrzymuje prędkość."),
        C::TempomatOffSwitch => t("Cruise control off", "Wyłącznik tempomatu", "Switches the cruise control off.", "Wyłącza tempomat."),
        C::SpeedIncButton => t("Set speed up", "Prędkość zadana: więcej", "Raises the speed the cruise control keeps.", "Zwiększa prędkość utrzymywaną przez tempomat."),
        C::SpeedDecButton => t("Set speed down", "Prędkość zadana: mniej", "Lowers the speed the cruise control keeps.", "Zmniejsza prędkość utrzymywaną przez tempomat."),
        C::SpeedCtrlPowerIncButton => t("Cruise power up", "Moc tempomatu: więcej", "Lets the cruise control use more power.", "Pozwala tempomatowi użyć większej mocy."),
        C::SpeedCtrlPowerDecButton => t("Cruise power down", "Moc tempomatu: mniej", "Lets the cruise control use less power.", "Ogranicza moc, której używa tempomat."),
        C::SpeedButton(_) => t("Speed button", "Przycisk prędkości", "Sets the cruise control to a fixed speed at once.", "Od razu ustawia tempomat na stałą prędkość."),
        C::DistanceCounterSwitch => t("Train length counter", "Licznik długości pociągu", "Tells when the whole train has passed the place where you pressed it.", "Powie, gdy cały pociąg minie miejsce, w którym go naciśnięto."),

        // the brakes
        C::BrakeCtrl => t("Train brake handle", "Zawór maszynisty", "Brakes and releases the whole train through the air pipe.", "Hamuje i luzuje cały pociąg przez przewód z powietrzem."),
        C::LocalBrake => t("Locomotive brake handle", "Zawór hamulca dodatkowego", "Brakes this vehicle only, quickly and without the train.", "Hamuje tylko ten pojazd, szybko i bez udziału pociągu."),
        C::ManualBrake => t("Hand brake", "Hamulec ręczny", "Holds the standing vehicle without air; it must be off before you go.", "Trzyma stojący pojazd bez powietrza; przed jazdą trzeba go zwolnić."),
        C::AlarmChain => t("Emergency brake handle", "Rączka hamulca bezpieczeństwa", "Lets the air out of the brake pipe at once and stops the train.", "Natychmiast wypuszcza powietrze z przewodu i zatrzymuje pociąg."),
        C::BrakeProfileSwitch => t("Brake setting switch", "Nastawiacz hamulca", "Chooses how quickly the brakes act: goods, passenger or rapid.", "Wybiera szybkość działania hamulców: towarowa, osobowa lub pospieszna."),
        C::BrakeProfileGSwitch => t("Goods brake switch", "Nastawiacz hamulca towarowego", "Switches between the slow brake of goods trains and the passenger one.", "Przełącza między wolnym hamulcem towarowym a osobowym."),
        C::BrakeProfileRSwitch => t("Rapid brake switch", "Nastawiacz hamulca pospiesznego", "Switches on the stronger brake for high speeds.", "Włącza silniejszy hamulec do jazdy z dużą prędkością."),
        C::BrakeOpModeSwitch => t("Brake mode switch", "Przełącznik trybu hamulca", "Chooses whether air alone brakes or electricity helps.", "Wybiera, czy hamuje samo powietrze, czy pomaga elektryczność."),
        C::ReleaserButton => t("Brake releaser", "Odluźniacz", "Releases the brake of the locomotive while the train stays braked.", "Luzuje hamulec lokomotywy, gdy pociąg nadal hamuje."),
        C::SpringBrakeToggleButton => t("Parking brake button", "Przycisk hamulca postojowego", "Applies the spring brake which holds the standing train, or releases it.", "Załącza lub zwalnia hamulec sprężynowy trzymający stojący pociąg."),
        C::SpringBrakeOnButton => t("Parking brake: apply", "Hamulec postojowy: załącz", "Applies the spring brake which holds the standing train.", "Załącza hamulec sprężynowy trzymający stojący pociąg."),
        C::SpringBrakeOffButton => t("Parking brake: release", "Hamulec postojowy: zwolnij", "Releases the spring brake.", "Zwalnia hamulec sprężynowy."),
        C::UniversalBrake1Button => t("Brake button 1", "Przycisk hamulca 1", "Does what this vehicle gives it, such as filling the pipe with more pressure.", "Działa tak, jak przewidziano w tym pojeździe, na przykład podnosi ciśnienie w przewodzie."),
        C::UniversalBrake2Button => t("Brake button 2", "Przycisk hamulca 2", "Does what this vehicle gives it, such as unlocking the brake pipe.", "Działa tak, jak przewidziano w tym pojeździe, na przykład odblokowuje przewód."),
        C::UniversalBrake3Button => t("Brake button 3", "Przycisk hamulca 3", "Does what this vehicle gives it, such as the brake against slipping.", "Działa tak, jak przewidziano w tym pojeździe, na przykład hamuje przeciwpoślizgowo."),
        C::EpBrakeButton => t("Electric brake control", "Sterowanie hamulcem EP", "Lets electricity carry the brake command, so that all cars brake at once.", "Przesyła rozkaz hamowania elektrycznie, więc wszystkie wagony hamują naraz."),
        C::AntislipButton => t("Anti-slip brake", "Hamulec przeciwpoślizgowy", "Brakes the wheels lightly to stop them spinning.", "Lekko przyhamowuje koła, by przestały buksować."),
        C::SandButton => t("Sanding button", "Przycisk piasecznicy", "Strews sand on the rails for a better grip.", "Sypie piasek na szyny dla lepszej przyczepności."),
        C::AutoSandAllowSwitch => t("Automatic sanding switch", "Przełącznik samoczynnej piasecznicy", "Lets the vehicle strew sand by itself when the wheels slip.", "Pozwala pojazdowi samemu sypać piasek podczas poślizgu."),
        C::SignallingSwitch => t("Braking lamps switch", "Przełącznik sygnalizacji hamowania", "Switches on the lamps which show that the cars brake.", "Włącza lampki pokazujące, że wagony hamują."),

        // the main circuit
        C::MainSwitch => t("Line breaker switch", "Przełącznik wyłącznika szybkiego", "Connects the vehicle with the high voltage, or starts the engine of a diesel.", "Łączy pojazd z wysokim napięciem, a w spalinowym uruchamia silnik."),
        C::MainOnButton => t("Line breaker: close", "Wyłącznik szybki: załącz", "Hold it for a moment to connect the high voltage, or to start the engine of a diesel.", "Przytrzymaj chwilę, by załączyć wysokie napięcie, a w spalinowym uruchomić silnik."),
        C::MainOffButton => t("Line breaker: open", "Wyłącznik szybki: wyłącz", "Disconnects the high voltage at once, or stops the engine of a diesel.", "Natychmiast odłącza wysokie napięcie, a w spalinowym zatrzymuje silnik."),
        C::MainBSwitch => t("Second engine switch", "Przełącznik drugiego silnika", "Starts and stops the engine of the second vehicle.", "Uruchamia i zatrzymuje silnik drugiego pojazdu."),
        C::MainBOnButton => t("Second engine: start", "Drugi silnik: uruchom", "Hold it to start the engine of the second vehicle.", "Przytrzymaj, by uruchomić silnik drugiego pojazdu."),
        C::MainBOffButton => t("Second engine: stop", "Drugi silnik: zatrzymaj", "Stops the engine of the second vehicle.", "Zatrzymuje silnik drugiego pojazdu."),
        C::MainCSwitch => t("Third engine switch", "Przełącznik trzeciego silnika", "Starts and stops the engine of the third vehicle.", "Uruchamia i zatrzymuje silnik trzeciego pojazdu."),
        C::MainCOnButton => t("Third engine: start", "Trzeci silnik: uruchom", "Hold it to start the engine of the third vehicle.", "Przytrzymaj, by uruchomić silnik trzeciego pojazdu."),
        C::MainCOffButton => t("Third engine: stop", "Trzeci silnik: zatrzymaj", "Stops the engine of the third vehicle.", "Zatrzymuje silnik trzeciego pojazdu."),
        C::IgnitionKey => t("Ignition key", "Kluczyk rozrusznika", "Hold it turned to start the engine.", "Przytrzymaj przekręcony, by uruchomić silnik."),
        C::StlinOffButton => t("Line contactors: open", "Styczniki liniowe: wyłącz", "Takes the current off the motors without opening the line breaker.", "Odcina prąd od silników bez wyłączania wyłącznika szybkiego."),
        C::FuseButton => t("Motor relay reset", "Odblokowanie przekaźnika silników", "Resets the protection of the motors after too high a current; put the controller at 0 first.", "Odblokowuje zabezpieczenie silników po zbyt dużym prądzie; najpierw ustaw nastawnik na 0."),
        C::ConverterFuseButton => t("Converter relay reset", "Odblokowanie przekaźnika przetwornicy", "Resets the protection of the converter; switch the converter off first.", "Odblokowuje zabezpieczenie przetwornicy; najpierw ją wyłącz."),
        C::RelayResetButton(_) => t("Relay reset button", "Przycisk odblokowania przekaźników", "Resets the protections this vehicle gives it.", "Odblokowuje zabezpieczenia przypisane mu w tym pojeździe."),
        C::EmergencyMotorsSwitch => t("Damaged motors switch", "Odłącznik uszkodzonych silników", "Goes on with only a part of the motors.", "Pozwala jechać dalej tylko na części silników."),
        C::EmergencyExcitationSwitch => t("Emergency excitation", "Wzbudzenie awaryjne", "Feeds the generator another way when its regulator has failed.", "Zasila prądnicę inną drogą, gdy zawiódł jej regulator."),
        C::InverterEnableButton(_) => t("Inverter on", "Falownik: włącz", "Switches a motor inverter on.", "Włącza falownik silników."),
        C::InverterDisableButton(_) => t("Inverter off", "Falownik: wyłącz", "Switches a motor inverter off.", "Wyłącza falownik silników."),
        C::InverterToggleButton(_) => t("Inverter switch", "Przełącznik falownika", "Switches a motor inverter on or off.", "Włącza lub wyłącza falownik silników."),
        C::NextCurrentSwitch => t("Current of the other unit", "Prąd drugiego członu", "While held, the meters show the motors of the coupled unit.", "Dopóki trzymasz, amperomierze pokazują silniki sprzęgniętego członu."),

        // the electrics
        C::BatterySwitch => t("Battery switch", "Przełącznik baterii", "Switches on the low voltage, which everything in the cab needs first.", "Włącza niskie napięcie, którego najpierw potrzebuje wszystko w kabinie."),
        C::BatteryOnSwitch => t("Battery: on", "Bateria: włącz", "Switches on the low voltage, which everything in the cab needs first.", "Włącza niskie napięcie, którego najpierw potrzebuje wszystko w kabinie."),
        C::BatteryOffSwitch => t("Battery: off", "Bateria: wyłącz", "Switches the low voltage off, last of all.", "Wyłącza niskie napięcie, na samym końcu."),
        C::CabActivationSwitch => t("Cab key", "Stacyjka kabiny", "Makes this cab the one the train is driven from.", "Sprawia, że pociąg prowadzi się z tej kabiny."),
        C::ConverterSwitch => t("Converter switch", "Przełącznik przetwornicy", "Starts the converter, which feeds the devices from the high voltage and charges the battery.", "Uruchamia przetwornicę, która zasila urządzenia z wysokiego napięcia i ładuje baterię."),
        C::ConverterLocalSwitch => t("Converter of this unit", "Przetwornica tego członu", "Lets the converter of this very vehicle work.", "Pozwala pracować przetwornicy właśnie tego pojazdu."),
        C::ConverterOffSwitch => t("Converter: off", "Przetwornica: wyłącz", "Stops the converter.", "Wyłącza przetwornicę."),
        C::CompressorSwitch => t("Compressor switch", "Przełącznik sprężarki", "Starts the compressor, which makes the air for the brakes.", "Uruchamia sprężarkę, która daje powietrze dla hamulców."),
        C::CompressorLocalSwitch => t("Compressor of this unit", "Sprężarka tego członu", "Lets the compressor of this very vehicle work.", "Pozwala pracować sprężarce właśnie tego pojazdu."),
        C::CompressorListSwitch => t("Compressor mode switch", "Przełącznik trybu sprężarki", "Chooses when the compressors work.", "Wybiera, kiedy pracują sprężarki."),
        C::TrainHeatingSwitch => t("Train heating switch", "Przełącznik ogrzewania pociągu", "Sends current for the heating to the coaches.", "Podaje wagonom prąd do ogrzewania."),
        C::TractionModeSwitch => t("Power source switch", "Przełącznik źródła zasilania", "Chooses the wire or the diesel generator; the line breaker must be open.", "Wybiera sieć lub agregat spalinowy; wyłącznik szybki musi być otwarty."),
        C::GensetSwitch => t("Generator set switch", "Przełącznik agregatu", "Starts and stops the diesel generator.", "Uruchamia i zatrzymuje agregat spalinowy."),
        C::GensetOnButton => t("Generator set: start", "Agregat: uruchom", "Starts the diesel generator.", "Uruchamia agregat spalinowy."),
        C::GensetOffButton => t("Generator set: stop", "Agregat: zatrzymaj", "Stops the diesel generator.", "Zatrzymuje agregat spalinowy."),

        // the pantographs
        C::PantFrontSwitch => t("Front pantograph switch", "Przełącznik przedniego pantografu", "Raises and lowers the front pantograph, which takes the current from the wire.", "Podnosi i opuszcza przedni pantograf, który pobiera prąd z sieci."),
        C::PantRearSwitch => t("Rear pantograph switch", "Przełącznik tylnego pantografu", "Raises and lowers the rear pantograph, the one usually used.", "Podnosi i opuszcza tylny pantograf, zwykle używany."),
        C::PantFrontOffSwitch => t("Front pantograph: lower", "Przedni pantograf: opuść", "Lowers the front pantograph.", "Opuszcza przedni pantograf."),
        C::PantRearOffSwitch => t("Rear pantograph: lower", "Tylny pantograf: opuść", "Lowers the rear pantograph.", "Opuszcza tylny pantograf."),
        C::PantAllOffSwitch => t("All pantographs: lower", "Wszystkie pantografy: opuść", "Lowers every pantograph at once, in danger too.", "Opuszcza naraz wszystkie pantografy, także w niebezpieczeństwie."),
        C::PantSelectSwitch => t("Pantograph selector", "Wybierak pantografów", "Chooses which pantographs go up.", "Wybiera, które pantografy się podniosą."),
        C::PantSelectedSwitch => t("Selected pantographs switch", "Przełącznik wybranych pantografów", "Raises the selected pantographs.", "Podnosi wybrane pantografy."),
        C::PantSelectedOffSwitch => t("Selected pantographs: lower", "Wybrane pantografy: opuść", "Lowers the selected pantographs.", "Opuszcza wybrane pantografy."),
        C::PantValvesSwitch => t("Pantograph valves switch", "Przełącznik zaworów pantografów", "Carries out what the selector of the pantographs says, or lowers them.", "Wykonuje to, co wskazuje wybierak pantografów, albo je opuszcza."),
        C::PantValvesUpdateButton => t("Pantographs: raise selected", "Pantografy: podnieś wybrane", "Carries out what the selector of the pantographs says.", "Wykonuje to, co wskazuje wybierak pantografów."),
        C::PantValvesOffButton => t("Pantographs: lower", "Pantografy: opuść", "Lowers the pantographs.", "Opuszcza pantografy."),
        C::PantCompressorSwitch => t("Small compressor", "Mała sprężarka pantografów", "Hold it to pump air for the pantographs from the battery, after a long stop.", "Przytrzymaj, by z baterii napompować powietrze do pantografów po długim postoju."),
        C::PantCompressorValveSwitch => t("Pantograph air cock", "Kurek powietrza pantografów", "Joins the pantographs with the main reservoir or with the small compressor.", "Łączy pantografy ze zbiornikiem głównym albo z małą sprężarką."),

        // the diesel engine
        C::FuelPumpSwitch => t("Fuel pump switch", "Przełącznik pompy paliwa", "Gives the diesel engine fuel; without it the engine won't start.", "Podaje paliwo silnikowi; bez niej silnik nie ruszy."),
        C::OilPumpSwitch => t("Oil pump switch", "Przełącznik pompy oleju", "Oils the diesel engine before it starts.", "Smaruje silnik spalinowy przed rozruchem."),
        C::OilFuelPumpSwitch => t("Oil and fuel pump switch", "Przełącznik pomp oleju i paliwa", "Starts both pumps the engine needs.", "Uruchamia obie pompy potrzebne silnikowi."),
        C::WaterPumpBreakerSwitch => t("Water pump breaker", "Bezpiecznik pompy wody", "Lets the water pump have its current.", "Podaje prąd pompie wody."),
        C::WaterPumpSwitch => t("Water pump switch", "Przełącznik pompy wody", "Keeps the cooling water flowing.", "Utrzymuje obieg wody chłodzącej."),
        C::WaterHeaterBreakerSwitch => t("Water heater breaker", "Bezpiecznik podgrzewacza wody", "Lets the water heater have its current.", "Podaje prąd podgrzewaczowi wody."),
        C::WaterHeaterSwitch => t("Water heater switch", "Przełącznik podgrzewacza wody", "Warms a cold engine; the water pump has to run.", "Ogrzewa zimny silnik; musi pracować pompa wody."),
        C::WaterCircuitsLinkSwitch => t("Water circuits valve", "Zawór łączący obiegi wody", "Joins the two water circuits, so that both get warm.", "Łączy oba obiegi wody, by oba się nagrzały."),
        C::CoolingAutoSwitch => t("Automatic cooling switch", "Przełącznik chłodzenia samoczynnego", "Leaves the shutters and the fan to the temperature.", "Pozostawia żaluzje i wentylator temperaturze."),
        C::WaterShuttersSwitch => t("Water shutters switch", "Przełącznik żaluzji wody", "Opens the shutters of the water cooler by hand.", "Ręcznie otwiera żaluzje chłodnicy wody."),
        C::OilShuttersSwitch => t("Oil shutters switch", "Przełącznik żaluzji oleju", "Opens the shutters of the oil cooler by hand.", "Ręcznie otwiera żaluzje chłodnicy oleju."),
        C::RadiatorFanSwitch => t("Radiator fan switch", "Przełącznik wentylatora chłodnic", "Runs the fan of the coolers by hand.", "Ręcznie włącza wentylator chłodnic."),
        C::MotorBlowersFrontSwitch => t("Front motor blower", "Wentylator przednich silników", "Cools the motors of the front bogie.", "Chłodzi silniki przedniego wózka."),
        C::MotorBlowersRearSwitch => t("Rear motor blower", "Wentylator tylnych silników", "Cools the motors of the rear bogie.", "Chłodzi silniki tylnego wózka."),
        C::MotorBlowersAllOffSwitch => t("Motor blowers: off", "Wentylatory silników: wyłącz", "Stops all the blowers of the motors.", "Zatrzymuje wszystkie wentylatory silników."),
        C::CoolingFansSwitch => t("Resistor fans switch", "Przełącznik wentylatorów oporów", "Runs the fans which cool the starting resistors, whatever the current.", "Włącza wentylatory chłodzące opory rozruchowe niezależnie od prądu."),

        // safety
        C::SecurityResetButton => t("Vigilance button", "Przycisk czuwaka", "Press it when its lamp blinks to show that you are awake, or the train will brake.", "Naciśnij, gdy mruga lampka, by pokazać, że czuwasz; inaczej pociąg zahamuje."),
        C::ShpResetButton => t("Track magnet button", "Przycisk SHP", "Press it when the track magnet before a signal lights the lamp.", "Naciśnij, gdy magnes w torze przed semaforem zapali lampkę."),
        C::HornButton => t("Horn lever", "Dźwignia syreny", "Sounds the high tone one way and the low one the other way.", "W jedną stronę daje ton wysoki, w drugą niski."),
        C::HornLowButton => t("Low horn", "Syrena: ton niski", "Sounds the low horn as long as you hold it.", "Trąbi niskim tonem, dopóki trzymasz."),
        C::HornHighButton => t("High horn", "Syrena: ton wysoki", "Sounds the high horn as long as you hold it.", "Trąbi wysokim tonem, dopóki trzymasz."),
        C::WhistleButton => t("Whistle", "Gwizdawka", "Blows the whistle as long as you hold it.", "Gwiżdże, dopóki trzymasz."),
        C::HelperButton => t("Helper's sign", "Wskaźnik pomocnika", "Shows what the driver's helper tells.", "Pokazuje, co przekazuje pomocnik maszynisty."),
        C::MirrorsSwitch => t("Mirrors switch", "Przełącznik lusterek", "Keeps the outside mirrors folded.", "Utrzymuje złożone lusterka zewnętrzne."),

        // the doors
        C::DoorLeftSwitch => t("Left doors switch", "Przełącznik lewych drzwi", "Opens and closes the doors on the left.", "Otwiera i zamyka drzwi po lewej."),
        C::DoorRightSwitch => t("Right doors switch", "Przełącznik prawych drzwi", "Opens and closes the doors on the right.", "Otwiera i zamyka drzwi po prawej."),
        C::DoorLeftOnSwitch => t("Left doors: open", "Lewe drzwi: otwórz", "Opens the doors on the left.", "Otwiera drzwi po lewej."),
        C::DoorRightOnSwitch => t("Right doors: open", "Prawe drzwi: otwórz", "Opens the doors on the right.", "Otwiera drzwi po prawej."),
        C::DoorLeftOffSwitch => t("Left doors: close", "Lewe drzwi: zamknij", "Closes the doors on the left.", "Zamyka drzwi po lewej."),
        C::DoorRightOffSwitch => t("Right doors: close", "Prawe drzwi: zamknij", "Closes the doors on the right.", "Zamyka drzwi po prawej."),
        C::DoorAllOnSwitch => t("All doors: open", "Wszystkie drzwi: otwórz", "Opens the doors on both sides.", "Otwiera drzwi po obu stronach."),
        C::DoorAllOffSwitch => t("All doors: close", "Wszystkie drzwi: zamknij", "Closes the doors on both sides.", "Zamyka drzwi po obu stronach."),
        C::DoorLeftPermitSwitch => t("Left doors permit", "Zezwolenie na lewe drzwi", "Lets the passengers open the doors on the left.", "Pozwala pasażerom otworzyć drzwi po lewej."),
        C::DoorRightPermitSwitch => t("Right doors permit", "Zezwolenie na prawe drzwi", "Lets the passengers open the doors on the right.", "Pozwala pasażerom otworzyć drzwi po prawej."),
        C::DoorPermitPresetSwitch => t("Door permit selector", "Wybierak zezwolenia na drzwi", "Chooses the side on which the doors may be opened.", "Wybiera stronę, po której można otworzyć drzwi."),
        C::DoorSignallingSwitch => t("Door lock switch", "Przełącznik blokady drzwi", "Locks the doors while the train is moving.", "Blokuje drzwi podczas jazdy."),
        C::DoorStepSwitch => t("Door steps switch", "Przełącznik stopni drzwi", "Lets the steps under the doors come out.", "Pozwala wysuwać się stopniom pod drzwiami."),
        C::DoorModeSwitch => t("Door control switch", "Przełącznik sterowania drzwi", "Takes the doors away from the passengers: only you open them.", "Odbiera sterowanie drzwiami pasażerom: otwierasz je tylko ty."),
        C::DepartureSignalButton => t("Departure signal", "Sygnał odjazdu", "Tells the passengers that the doors are about to close.", "Uprzedza pasażerów, że drzwi zaraz się zamkną."),

        // the lights
        C::LightsSwitch => t("Lights selector", "Wybierak świateł", "Chooses the lamps at both ends of the train.", "Wybiera światła na obu końcach pociągu."),
        C::UpperLightSwitch => t("Upper headlight", "Reflektor górny", "Switches the upper headlight.", "Włącza i wyłącza górny reflektor."),
        C::LeftLightSwitch => t("Left headlight", "Reflektor lewy", "Switches the left headlight, in some cabs the red lamp too.", "Włącza i wyłącza lewy reflektor, w niektórych kabinach także czerwone światło."),
        C::RightLightSwitch => t("Right headlight", "Reflektor prawy", "Switches the right headlight, in some cabs the red lamp too.", "Włącza i wyłącza prawy reflektor, w niektórych kabinach także czerwone światło."),
        C::LeftEndSwitch => t("Left red lamp", "Lewe światło czerwone", "Switches the left red lamp, which marks the end of a train.", "Włącza i wyłącza lewe czerwone światło, znak końca pociągu."),
        C::RightEndSwitch => t("Right red lamp", "Prawe światło czerwone", "Switches the right red lamp, which marks the end of a train.", "Włącza i wyłącza prawe czerwone światło, znak końca pociągu."),
        C::RearUpperLightSwitch => t("Rear upper headlight", "Tylny reflektor górny", "Switches the upper headlight at the other end.", "Włącza i wyłącza górny reflektor na drugim końcu."),
        C::RearLeftLightSwitch => t("Rear left headlight", "Tylny reflektor lewy", "Switches the left headlight at the other end.", "Włącza i wyłącza lewy reflektor na drugim końcu."),
        C::RearRightLightSwitch => t("Rear right headlight", "Tylny reflektor prawy", "Switches the right headlight at the other end.", "Włącza i wyłącza prawy reflektor na drugim końcu."),
        C::RearLeftEndSwitch => t("Rear left red lamp", "Tylne lewe światło czerwone", "Switches the left red lamp at the other end.", "Włącza i wyłącza lewe czerwone światło na drugim końcu."),
        C::RearRightEndSwitch => t("Rear right red lamp", "Tylne prawe światło czerwone", "Switches the right red lamp at the other end.", "Włącza i wyłącza prawe czerwone światło na drugim końcu."),
        C::DimHeadlightsSwitch => t("Headlight dimmer", "Przyciemnianie reflektorów", "Dims the headlights so as not to dazzle others.", "Przyciemnia reflektory, by nie oślepiać innych."),
        C::ModernDimmerSwitch => t("Headlight dimmer", "Przełącznik jasności reflektorów", "Goes from no light through dimmed ones to the high beam.", "Przechodzi od zgaszonych przez przyciemnione do świateł długich."),
        C::InstrumentLightSwitch => t("Instrument lights", "Oświetlenie przyrządów", "Lights the meters.", "Podświetla wskaźniki."),
        C::DashboardLightSwitch => t("Desk light", "Oświetlenie pulpitu", "Lights the desk.", "Oświetla pulpit."),
        C::TimetableLightSwitch => t("Timetable light", "Oświetlenie rozkładu jazdy", "Lights the timetable.", "Oświetla rozkład jazdy."),
        C::CabLightSwitch => t("Cab light", "Oświetlenie kabiny", "Lights the cab; put it out at night to see the track.", "Oświetla kabinę; w nocy zgaś, by widzieć tor."),
        C::CabLightDimSwitch => t("Cab light dimmer", "Przyciemnianie kabiny", "Makes the light of the cab weaker.", "Osłabia światło w kabinie."),
        C::CompartmentLightsSwitch => t("Coach lights", "Oświetlenie przedziałów", "Lights the coaches for the passengers.", "Oświetla wagony dla pasażerów."),
        C::CompartmentLightsOnSwitch => t("Coach lights: on", "Oświetlenie przedziałów: włącz", "Lights the coaches for the passengers.", "Oświetla wagony dla pasażerów."),
        C::CompartmentLightsOffSwitch => t("Coach lights: off", "Oświetlenie przedziałów: wyłącz", "Puts out the lights of the coaches.", "Gasi światła w wagonach."),

        // the radio
        C::RadioSwitch => t("Radio switch", "Włącznik radia", "Switches on the radio, by which the dispatcher calls you.", "Włącza radio, przez które wzywa cię dyżurny."),
        C::RadioOnSwitch => t("Radio: on", "Radio: włącz", "Switches on the radio, by which the dispatcher calls you.", "Włącza radio, przez które wzywa cię dyżurny."),
        C::RadioOffSwitch => t("Radio: off", "Radio: wyłącz", "Switches the radio off.", "Wyłącza radio."),
        C::RadioFuseSwitch => t("Radio fuse", "Bezpiecznik radia", "Gives the radio its current.", "Podaje radiu prąd."),
        C::RadioFuseOnSwitch => t("Radio fuse: in", "Bezpiecznik radia: włącz", "Gives the radio its current.", "Podaje radiu prąd."),
        C::RadioFuseOffSwitch => t("Radio fuse: out", "Bezpiecznik radia: wyłącz", "Cuts the radio off.", "Odcina radiu prąd."),
        C::RadioChannelSwitch => t("Radio channel", "Kanał radia", "Chooses the channel; each line has its own.", "Wybiera kanał; każda linia ma swój."),
        C::RadioChannelPrevSwitch => t("Channel down", "Kanał: niżej", "Goes to the channel before.", "Przełącza na poprzedni kanał."),
        C::RadioChannelNextSwitch => t("Channel up", "Kanał: wyżej", "Goes to the next channel.", "Przełącza na następny kanał."),
        C::RadioStopSwitch => t("Radio-stop button", "Przycisk Radiostop", "Stops all trains around by radio. Only in danger.", "Zatrzymuje przez radio wszystkie pociągi w okolicy. Tylko w niebezpieczeństwie."),
        C::RadioTestSwitch => t("Radio-stop test", "Test Radiostopu", "Tries out the radio-stop of this vehicle, on channel 10.", "Sprawdza Radiostop tego pojazdu, na kanale 10."),
        C::RadioCall1Switch => t("Call 1", "Zew 1", "Calls the driver of a train.", "Wzywa maszynistę pociągu."),
        C::RadioCall3Switch => t("Call 3", "Zew 3", "Calls the dispatcher.", "Wzywa dyżurnego ruchu."),
        C::RadioVolumeSwitch => t("Radio volume", "Głośność radia", "Makes the radio louder or quieter.", "Zmienia głośność radia."),
        C::RadioVolumePrevSwitch => t("Radio quieter", "Radio: ciszej", "Makes the radio quieter.", "Ścisza radio."),
        C::RadioVolumeNextSwitch => t("Radio louder", "Radio: głośniej", "Makes the radio louder.", "Pogłaśnia radio."),
        C::FmRadioSwitch => t("Broadcast receiver", "Odbiornik radiowy", "Switches on the receiver with the music.", "Włącza odbiornik z muzyką."),
        C::FmRadioVolumeSwitch => t("Receiver volume", "Głośność odbiornika", "Makes the music louder or quieter.", "Zmienia głośność muzyki."),
        C::FmRadioTuneSwitch => t("Receiver tuning", "Strojenie odbiornika", "Looks for a station.", "Szuka stacji."),
        C::FmRadioScale => t("Receiver scale", "Skala odbiornika", "Shows where the receiver is tuned to.", "Pokazuje, na co nastrojony jest odbiornik."),

        // the rest
        C::WipersSwitch => t("Wipers switch", "Przełącznik wycieraczek", "Chooses how fast the wipers go.", "Wybiera szybkość wycieraczek."),
        C::WiperSwitch(_) => t("Wiper switch", "Przełącznik wycieraczki", "Chooses how fast this wiper goes.", "Wybiera szybkość tej wycieraczki."),
        C::WiperCutOffSwitch(_) => t("Wiper cut-off", "Odcięcie wycieraczki", "Cuts this wiper off its drive.", "Odłącza tę wycieraczkę od napędu."),
        C::WiperDrive(_) => t("Wiper handle", "Rączka wycieraczki", "Hold it to move the wiper by hand.", "Przytrzymaj, by ręcznie poruszyć wycieraczką."),
        C::WiperReducer(_) => t("Wiper air valve", "Zawór wycieraczki", "Lets less or more air to this wiper: the more, the faster it goes.", "Dopuszcza mniej lub więcej powietrza do tej wycieraczki: im więcej, tym szybciej chodzi."),
        C::CouplingDisconnectSwitch => t("Front uncoupling", "Rozprzęganie z przodu", "Uncouples the vehicle ahead of the cab.", "Odczepia pojazd przed kabiną."),
        C::CouplingDisconnectBackSwitch => t("Rear uncoupling", "Rozprzęganie z tyłu", "Uncouples the vehicle behind.", "Odczepia pojazd z tyłu."),
        C::Universal(_) => t("Cab fitting", "Element wyposażenia kabiny", "Something of the cab which does nothing to the train, such as a window or a blind.", "Coś z wyposażenia, co nie wpływa na pociąg, na przykład okno lub roleta."),

        // the meters
        C::MainCtrlAct => t("Start position marker", "Wskaźnik pozycji rozruchu", "Shows how far the start has really come.", "Pokazuje, do którego stopnia naprawdę doszedł rozruch."),
        C::Tachometer | C::TachometerB | C::TachometerSteady | C::TachometerDigital => t("Speedometer", "Prędkościomierz", "Shows the speed in km/h, measured at the wheels.", "Pokazuje prędkość w km/h, mierzoną na kołach."),
        C::TotalCurrent | C::TotalCurrentB => t("Total current", "Amperomierz prądu całkowitego", "Shows all the current taken for driving.", "Pokazuje cały prąd pobierany na jazdę."),
        C::Current1 | C::Current1B => t("Motor current 1", "Amperomierz silników 1", "Shows the current of the first group of motors; too much trips the protection.", "Pokazuje prąd pierwszej grupy silników; zbyt duży wyłączy zabezpieczenie."),
        C::Current2 | C::Current2B => t("Motor current 2", "Amperomierz silników 2", "Shows the current of the second group of motors.", "Pokazuje prąd drugiej grupy silników."),
        C::Current3 | C::Current3B => t("Motor current 3", "Amperomierz silników 3", "Shows the current of the third group of motors.", "Pokazuje prąd trzeciej grupy silników."),
        C::SecondUnitTotalCurrent => t("Total current of the second unit", "Prąd całkowity drugiego członu", "Shows all the current of the coupled unit.", "Pokazuje cały prąd sprzęgniętego członu."),
        C::SecondUnitCurrent1 => t("Second unit current 1", "Prąd 1 drugiego członu", "Shows the first group of motors of the coupled unit.", "Pokazuje pierwszą grupę silników sprzęgniętego członu."),
        C::SecondUnitCurrent2 => t("Second unit current 2", "Prąd 2 drugiego członu", "Shows the second group of motors of the coupled unit.", "Pokazuje drugą grupę silników sprzęgniętego członu."),
        C::SecondUnitCurrent3 => t("Second unit current 3", "Prąd 3 drugiego członu", "Shows the third group of motors of the coupled unit.", "Pokazuje trzecią grupę silników sprzęgniętego członu."),
        C::BrakeCylinderPressure | C::BrakeCylinderPressureB => t("Brake cylinder pressure", "Manometr cylindrów hamulcowych", "Shows how hard this vehicle brakes; 0 means released.", "Pokazuje, jak mocno hamuje ten pojazd; 0 to hamulec zluzowany."),
        C::BrakePipePressure | C::BrakePipePressureB => t("Brake pipe pressure", "Manometr przewodu głównego", "Shows the air which holds the brakes off: 5 bar released, less brakes.", "Pokazuje powietrze trzymające hamulce w zluzowaniu: 5 barów to luz, mniej to hamowanie."),
        C::MainPipePressure => t("Main pipe pressure", "Manometr przewodu zasilającego", "Shows the air sent along the train from the main reservoir.", "Pokazuje powietrze podawane wzdłuż pociągu ze zbiornika głównego."),
        C::ControlReservoirPressure => t("Brake valve pressure", "Manometr zbiornika sterującego", "Shows the pressure the brake valve is set to.", "Pokazuje ciśnienie nastawione zaworem maszynisty."),
        C::PantographPressureCntrl => t("Control air pressure", "Manometr powietrza rozrządu", "Shows the air which works the devices and the pantographs.", "Pokazuje powietrze poruszające aparaty i pantografy."),
        C::PantographPressure => t("Pantograph air pressure", "Manometr pantografów", "Shows the air which raises the pantographs; about 3.5 bar is needed.", "Pokazuje powietrze podnoszące pantografy; trzeba około 3,5 bara."),
        C::SpringBrakePressure => t("Parking brake pressure", "Manometr hamulca postojowego", "Shows the air which holds the spring brake off.", "Pokazuje powietrze trzymające hamulec sprężynowy w zluzowaniu."),
        C::EpBrakeForce => t("Electric brake demand", "Wskaźnik hamulca EP", "Shows how hard the electric brake control asks to brake.", "Pokazuje, jak mocno każe hamować sterowanie EP."),
        C::MainReservoirPressure | C::MainReservoirPressureB => t("Main reservoir pressure", "Manometr zbiornika głównego", "Shows the store of air for the brakes; fill it before you go.", "Pokazuje zapas powietrza dla hamulców; napełnij go przed jazdą."),
        C::OilPressure => t("Oil pressure", "Ciśnienie oleju", "Shows whether the engine is oiled.", "Pokazuje, czy silnik jest smarowany."),
        C::OilPressB => t("Second engine oil pressure", "Ciśnienie oleju drugiego silnika", "Shows whether the engine of the second vehicle is oiled.", "Pokazuje, czy smarowany jest silnik drugiego pojazdu."),
        C::GensetFuelLevel => t("Generator fuel", "Paliwo agregatu", "Shows the fuel left for the generator set.", "Pokazuje pozostałe paliwo agregatu."),
        C::OilTemperature => t("Oil temperature", "Temperatura oleju", "Shows how hot the oil of the engine is.", "Pokazuje temperaturę oleju w silniku."),
        C::Water1Temperature => t("Water temperature", "Temperatura wody", "Shows how warm the engine is; a cold one must not be started.", "Pokazuje, jak ciepły jest silnik; zimnego nie wolno uruchamiać."),
        C::Water2Temperature => t("Second circuit temperature", "Temperatura drugiego obiegu", "Shows the water of the second cooling circuit.", "Pokazuje wodę drugiego obiegu chłodzenia."),
        C::Water1TempB => t("Second engine water", "Woda drugiego silnika", "Shows how warm the engine of the second vehicle is.", "Pokazuje, jak ciepły jest silnik drugiego pojazdu."),
        C::ClockSeconds => t("Clock seconds", "Sekundnik zegara", "Shows the seconds.", "Pokazuje sekundy."),
        C::EngineVoltage => t("Motor voltage", "Woltomierz silników", "Shows the voltage at the motors.", "Pokazuje napięcie na silnikach."),
        C::HighVoltage => t("High voltage", "Woltomierz sieci", "Shows the voltage of the wire; about 3000 V when a pantograph touches it.", "Pokazuje napięcie sieci; około 3000 V, gdy dotyka jej pantograf."),
        C::LowVoltage => t("Low voltage", "Woltomierz niskiego napięcia", "Shows the battery; it falls when the converter doesn't work.", "Pokazuje baterię; spada, gdy nie pracuje przetwornica."),
        C::EngineRevolutions1 => t("Engine speed", "Obrotomierz silnika", "Shows how fast the engine turns.", "Pokazuje, jak szybko obraca się silnik."),
        C::EngineRevolutions2 => t("Second engine speed", "Obrotomierz drugiego silnika", "Shows how fast the second engine turns.", "Pokazuje, jak szybko obraca się drugi silnik."),
        C::EngineRevolutions3 => t("Third engine speed", "Obrotomierz trzeciego silnika", "Shows how fast the third engine turns.", "Pokazuje, jak szybko obraca się trzeci silnik."),
        C::ClutchPressure => t("Clutch pressure", "Ciśnienie sprzęgła", "Shows how far the clutch is in.", "Pokazuje, jak mocno zaciśnięte jest sprzęgło."),
        C::MainGearStatus => t("Gearbox gauge", "Wskaźnik skrzyni biegów", "Shows whether a gear is in.", "Pokazuje, czy bieg jest włączony."),
        C::Odometer => t("Distance counter", "Licznik kilometrów", "Counts the kilometres of the vehicle's life.", "Liczy kilometry przebiegu pojazdu."),
        C::HeatingVoltage => t("Heating voltage", "Napięcie ogrzewania", "Shows the voltage sent to heat the coaches.", "Pokazuje napięcie podawane na ogrzewanie wagonów."),
        C::HeatingCurrent => t("Heating current", "Prąd ogrzewania", "Shows the current taken from the line.", "Pokazuje prąd pobierany z sieci."),
        // a steam locomotive
        C::SteamRegulator => t("Regulator", "Przepustnica", "Lets the steam from the boiler to the cylinders: how hard the locomotive pulls.", "Wpuszcza parę z kotła do cylindrów: od niej zależy siła pociągowa."),
        C::SteamReverser => t("Reversing screw", "Nawrotnica", "Chooses the direction and the cut-off: far out for a start, near the middle at speed to save steam.", "Wybiera kierunek i napełnienie: przy ruszaniu daleko od środka, w biegu bliżej, by oszczędzać parę."),
        C::SteamCocks => t("Cylinder cocks", "Kurki cylindrowe", "Open for a start they let the water out of the cylinders.", "Otwarte przy ruszaniu wypuszczają wodę z cylindrów."),
        C::SteamBlower => t("Blower", "Dmuchawka", "Draws the fire while the engine uses no steam, and keeps the flames out of the cab.", "Ciągnie ogień, gdy maszyna nie pobiera pary, i nie pozwala płomieniom buchnąć do budki."),
        C::SteamDampers => t("Dampers", "Klapy popielnika", "Let the air under the grate; shut they hold the fire back.", "Wpuszczają powietrze pod ruszt; zamknięte przyduszają ogień."),
        C::SteamFireDoor => t("Firehole door", "Drzwiczki paleniska", "Ajar they clear black smoke; wide open they cool the firebox.", "Uchylone rozjaśniają czarny dym; szeroko otwarte studzą palenisko."),
        C::SteamFiring => t("Coal", "Szufla z węglem", "Sets how much coal goes onto the grate; an even bed of some 12 cm burns best.", "Ustala, ile węgla leci na ruszt; najlepiej pali się równa warstwa około 12 cm."),
        C::SteamLiveInjector => t("Live steam injector", "Inżektor na parę świeżą", "Feeds the boiler with cold water, also standing still.", "Zasila kocioł zimną wodą, także na postoju."),
        C::SteamExhaustInjector => t("Exhaust steam injector", "Inżektor na parę odlotową", "Feeds the boiler with water warmed by the exhaust steam, while the engine works.", "Zasila kocioł wodą ogrzaną parą odlotową, gdy maszyna pracuje."),
        C::SteamBlowdown => t("Blow-down valve", "Zawór odmulający", "Lets water out of a boiler which is too full.", "Wypuszcza wodę z przepełnionego kotła."),
        C::SteamRake => t("Rake", "Pogrzebacz", "Held it takes the clinker off the grate.", "Trzymany wygarnia żużel z rusztu."),
        C::SteamFiremanSwitch => t("Fireman", "Palacz", "With the fireman at work the fire and the water look after themselves.", "Gdy pracuje palacz, nie musisz pilnować ognia ani wody."),
        C::BoilerPressure => t("Boiler pressure", "Manometr kotła", "Shows the steam there is; at the red line the safety valves blow.", "Pokazuje zapas pary; przy czerwonej kresce otwierają się zawory bezpieczeństwa."),
        C::SteamChestPressure => t("Steam chest pressure", "Manometr skrzyni suwakowej", "Shows how much of the pressure of the boiler the regulator lets through.", "Pokazuje, ile z ciśnienia kotła przepuszcza przepustnica."),
        C::WaterGlass => t("Water glass", "Wodowskaz", "Shows the water in the boiler: empty, the crown of the firebox burns through.", "Pokazuje wodę w kotle: gdy jej braknie, przepali się strop skrzyni ogniowej."),
        C::Superheat => t("Superheat", "Przegrzanie pary", "Shows how much hotter the steam in the cylinders is than in the boiler.", "Pokazuje, o ile para w cylindrach jest gorętsza niż w kotle."),
        C::SteamTemperature => t("Steam temperature", "Termometr pary", "Shows the steam in the steam chests.", "Pokazuje temperaturę pary w skrzyniach suwakowych."),
        C::TenderWater => t("Water in the tender", "Woda w tendrze", "Shows the water left for the injectors.", "Pokazuje wodę, która została dla inżektorów."),
        C::TenderCoal => t("Coal in the tender", "Węgiel w tendrze", "Shows the coal left for the fire.", "Pokazuje węgiel, który został do palenia."),
    }
}
